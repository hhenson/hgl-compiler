//! What Cargo and the program read for a crate's Rust sources, found in the
//! sources themselves with the parser that `test_pack/changed.rs` uses.
//!
//! A walk starts at the file that Cargo compiles and follows each module and
//! each `include!`. It takes what those files embed and, for the driver's
//! tests, what they open below their crate's own folder. A build script says
//! the rest. What the walk cannot tell is an error and never left out.

use std::collections::{BTreeMap, BTreeSet};

use proc_macro2::{TokenStream, TokenTree};
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{Attribute, Expr, Lit, Meta, Pat, Token};

use super::{Tree, parent, resolve};

/// The macros that read a file when the crate is compiled.
const EMBEDS: [&str; 3] = ["include", "include_bytes", "include_str"];

/// What a build script joins to a path that names no file or folder of the
/// repository by itself: the script, and the text or the variable.
const ACCOUNTED: &[(&str, &str)] = &[
    // The folders of `CARRIED` and the folder of the shared tables, each
    // written out in full where the script gives it its name.
    ("crates/hgl_rust/build.rs", "directory"),
    ("crates/hgl_rust/build.rs", "cases"),
    // Its output.
    ("crates/hgl_rust/build.rs", "runtime_files.rs"),
];

/// The arguments of a macro or an attribute.
type List<T> = Punctuated<T, Token![,]>;

/// The files that Cargo reads to compile `entry` of the crate in `krate`, the
/// file itself too. With `tests`, those of its unit tests and what they open.
pub(super) fn compiled(tree: &Tree, krate: &str, entry: &str, tests: bool) -> BTreeSet<String> {
    let mut walk = Walk {
        tree,
        krate,
        tests,
        inputs: BTreeSet::new(),
        walked: BTreeSet::new(),
    };
    walk.file(entry, true);
    walk.inputs
}

struct Walk<'a> {
    tree: &'a Tree,
    krate: &'a str,
    tests: bool,
    inputs: BTreeSet<String>,
    walked: BTreeSet<String>,
}

impl Walk<'_> {
    /// Walk one file. `owns_folder` says that its modules lie beside it, as
    /// those of `lib.rs` and `mod.rs` do, and not in a folder of its name.
    fn file(&mut self, path: &str, owns_folder: bool) {
        self.inputs.insert(path.to_owned());
        if !self.walked.insert(path.to_owned()) {
            return;
        }
        let syntax = parsed(self.tree, path);
        if left_out(&syntax.attrs, self.tests) {
            return;
        }
        let folder = parent(path).to_owned();
        let below = if owns_folder {
            folder.clone()
        } else {
            path.trim_end_matches(".rs").to_owned()
        };
        let mut file = File {
            walk: self,
            path,
            folder,
            below,
            inline: false,
            places: BTreeMap::new(),
        };
        file.visit_file(&syntax);
    }
}

fn parsed(tree: &Tree, path: &str) -> syn::File {
    syn::parse_file(&tree.text(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// Whether a `cfg` holds, or `None` where that depends on more than `test`.
fn holds(predicate: &Meta, tests: bool) -> Option<bool> {
    match predicate {
        Meta::Path(name) if name.is_ident("test") => Some(tests),
        Meta::List(list) => {
            let parts = list.parse_args_with(List::<Meta>::parse_terminated).ok()?;
            let parts: Vec<_> = parts.iter().map(|part| holds(part, tests)).collect();
            if list.path.is_ident("not") {
                return parts.first()?.map(|holds| !holds);
            }
            // One part that is `decides` settles the whole; else all have to be known.
            let decides = if list.path.is_ident("all") {
                false
            } else if list.path.is_ident("any") {
                true
            } else {
                return None;
            };
            if parts.contains(&Some(decides)) {
                Some(decides)
            } else if parts.contains(&None) {
                None
            } else {
                Some(!decides)
            }
        }
        _ => None,
    }
}

/// Whether an item is compiled in no build of this kind, whatever the platform.
fn left_out(attributes: &[Attribute], tests: bool) -> bool {
    attributes.iter().any(|attribute| {
        if !attribute.path().is_ident("cfg") {
            return false;
        }
        let Meta::List(list) = &attribute.meta else {
            return false;
        };
        let predicate = list.parse_args::<Meta>().ok();
        predicate.and_then(|predicate| holds(&predicate, tests)) == Some(false)
    })
}

/// The file that `#[path]` gives a module.
fn given_path(attributes: &[Attribute], file: &str) -> Option<String> {
    for attribute in attributes {
        if attribute.path().is_ident("cfg_attr")
            && let Meta::List(list) = &attribute.meta
        {
            let given = list.tokens.to_string();
            assert!(
                !given.contains("path"),
                "{file}: this check does not read a module's path in cfg_attr({given})"
            );
        }
        if attribute.path().is_ident("path")
            && let Meta::NameValue(given) = &attribute.meta
        {
            return text_of(&given.value);
        }
    }
    None
}

/// The text of a string literal.
fn text_of(expression: &Expr) -> Option<String> {
    match expression {
        Expr::Lit(literal) => match &literal.lit {
            Lit::Str(text) => Some(text.value()),
            _ => None,
        },
        Expr::Group(group) => text_of(&group.expr),
        _ => None,
    }
}

/// The string literal that a macro takes first.
fn first_text(tokens: TokenStream) -> Option<String> {
    let arguments = List::<Expr>::parse_terminated.parse2(tokens).ok()?;
    text_of(arguments.first()?)
}

/// A macro's own name, without the path to it.
fn macro_name(called: &syn::Macro) -> String {
    let last = called.path.segments.last();
    last.map(|last| last.ident.to_string()).unwrap_or_default()
}

/// A file that a macro names.
enum Named {
    Here(String),
    /// Written by the build script, whose own inputs count.
    Generated,
}

struct File<'a, 'walk> {
    walk: &'walk mut Walk<'a>,
    path: &'walk str,
    folder: String,
    /// Where the files of its modules are.
    below: String,
    /// Inside a module that is written out in this file.
    inline: bool,
    /// The variables that hold a path of the repository.
    places: BTreeMap<String, String>,
}

impl File<'_, '_> {
    fn module(&mut self, item: &syn::ItemMod) {
        let name = item.ident.to_string();
        let name = name.trim_start_matches("r#");
        let given = given_path(&item.attrs, self.path);
        if item.content.is_some() {
            let below = format!("{}/{}", self.below, given.as_deref().unwrap_or(name));
            let below = std::mem::replace(&mut self.below, below);
            let inline = std::mem::replace(&mut self.inline, true);
            visit::visit_item_mod(self, item);
            (self.below, self.inline) = (below, inline);
        } else if let Some(given) = given {
            let folder = if self.inline {
                &self.below
            } else {
                &self.folder
            };
            let file = resolve(folder, &given).expect("a module of the repository");
            self.walk.file(&file, true);
        } else {
            let file = format!("{}/{name}.rs", self.below);
            if self.walk.tree.exists(&file) {
                self.walk.file(&file, false);
            } else {
                self.walk
                    .file(&format!("{}/{name}/mod.rs", self.below), true);
            }
        }
    }

    fn embed(&mut self, kind: &str, tokens: TokenStream) {
        let shown = tokens.to_string();
        let arguments = List::<Expr>::parse_terminated.parse2(tokens).ok();
        let first = arguments.as_ref().and_then(List::first);
        match first.and_then(|first| self.named(first)) {
            Some(Named::Here(file)) if kind == "include" => self.walk.file(&file, true),
            Some(Named::Here(file)) => {
                self.walk.inputs.insert(file);
            }
            Some(Named::Generated) => {}
            None => panic!(
                "{}: cannot tell what {kind}!({shown}) reads. Give it a literal, or a concat! \
                 of CARGO_MANIFEST_DIR or OUT_DIR and literals.",
                self.path
            ),
        }
    }

    fn named(&self, expression: &Expr) -> Option<Named> {
        if let Some(name) = text_of(expression) {
            return resolve(&self.folder, &name).map(Named::Here);
        }
        let Expr::Macro(joined) = expression else {
            return None;
        };
        if macro_name(&joined.mac) != "concat" {
            return None;
        }
        let tokens = joined.mac.tokens.clone();
        let pieces = List::<Expr>::parse_terminated.parse2(tokens).ok()?;
        let (mut start, mut rest) = (None, String::new());
        for (i, piece) in pieces.iter().enumerate() {
            match piece {
                Expr::Macro(read) if i == 0 && macro_name(&read.mac) == "env" => {
                    start = Some(first_text(read.mac.tokens.clone())?);
                }
                piece => rest.push_str(&text_of(piece)?),
            }
        }
        match start.as_deref() {
            Some("OUT_DIR") => Some(Named::Generated),
            Some("CARGO_MANIFEST_DIR") => {
                resolve(self.walk.krate, rest.trim_start_matches('/')).map(Named::Here)
            }
            Some(_) => None,
            None => resolve(&self.folder, &rest).map(Named::Here),
        }
    }

    /// The path of the repository that an expression makes from the crate's
    /// own folder. Where a part is known only when the test runs, that is the
    /// folder before it.
    fn place(&self, expression: &Expr) -> Option<String> {
        match expression {
            Expr::Group(inner) => self.place(&inner.expr),
            Expr::Paren(inner) => self.place(&inner.expr),
            Expr::Reference(inner) => self.place(&inner.expr),
            Expr::Try(inner) => self.place(&inner.expr),
            Expr::Path(name) => {
                let name = name.path.get_ident()?.to_string();
                self.places.get(&name).cloned()
            }
            Expr::Macro(read) if ["env", "path"].contains(&macro_name(&read.mac).as_str()) => {
                let variable = first_text(read.mac.tokens.clone())?;
                (variable == "CARGO_MANIFEST_DIR").then(|| self.walk.krate.to_owned())
            }
            // `Path::new(…)` and `PathBuf::from(…)`.
            Expr::Call(call) if call.args.len() == 1 => {
                let Expr::Path(function) = &*call.func else {
                    return None;
                };
                let function = function.path.segments.last()?.ident.to_string();
                ["from", "new"]
                    .contains(&function.as_str())
                    .then(|| self.place(call.args.first()?))?
            }
            Expr::MethodCall(call) => {
                let place = self.place(&call.receiver)?;
                match call.method.to_string().as_str() {
                    "join" => match text_of(call.args.first()?) {
                        Some(name) => resolve(&place, &name),
                        None => Some(place),
                    },
                    "as_path" | "canonicalize" | "clone" | "expect" | "to_owned"
                    | "to_path_buf" | "unwrap" => Some(place),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Take a file that a test opens, or all of a folder.
    fn open(&mut self, place: &str) {
        if self.walk.tree.exists(place) {
            let files = self.walk.tree.files(place);
            self.walk.inputs.extend(files);
        }
    }

    /// A text that leads out of the crate and is no part of a path read above.
    fn text(&mut self, text: &str) {
        if self.walk.tests
            && text.starts_with("../")
            && let Some(place) = resolve(self.walk.krate, text)
        {
            self.open(&place);
        }
    }

    /// The parser leaves what a macro is given as it is written.
    fn tokens(&mut self, tokens: TokenStream) {
        let tokens: Vec<_> = tokens.into_iter().collect();
        let mut i = 0;
        while let Some(token) = tokens.get(i) {
            match token {
                TokenTree::Ident(name) => {
                    let name = name.to_string();
                    let called = match (tokens.get(i + 1), tokens.get(i + 2)) {
                        (Some(TokenTree::Punct(mark)), Some(TokenTree::Group(given)))
                            if mark.as_char() == '!' =>
                        {
                            Some(given.stream())
                        }
                        _ => None,
                    };
                    if let Some(given) = called
                        && EMBEDS.contains(&name.as_str())
                    {
                        self.embed(&name, given);
                        i += 2;
                    } else if let Some(place) = self.places.get(&name).cloned() {
                        self.open(&place);
                    }
                }
                TokenTree::Group(group) => self.tokens(group.stream()),
                TokenTree::Literal(literal) => {
                    if let Ok(text) = syn::parse_str::<syn::LitStr>(&literal.to_string()) {
                        self.text(&text.value());
                    }
                }
                TokenTree::Punct(_) => {}
            }
            i += 1;
        }
    }
}

impl<'ast> Visit<'ast> for File<'_, '_> {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !left_out(&item.attrs, self.walk.tests) {
            self.module(item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !left_out(&item.attrs, self.walk.tests) {
            let outer = std::mem::take(&mut self.places);
            visit::visit_item_fn(self, item);
            self.places = outer;
        }
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        if !left_out(&item.attrs, self.walk.tests) {
            let outer = std::mem::take(&mut self.places);
            visit::visit_impl_item_fn(self, item);
            self.places = outer;
        }
    }

    fn visit_item_const(&mut self, item: &'ast syn::ItemConst) {
        if !left_out(&item.attrs, self.walk.tests) {
            visit::visit_item_const(self, item);
        }
    }

    fn visit_item_static(&mut self, item: &'ast syn::ItemStatic) {
        if !left_out(&item.attrs, self.walk.tests) {
            visit::visit_item_static(self, item);
        }
    }

    fn visit_macro(&mut self, called: &'ast syn::Macro) {
        let name = macro_name(called);
        if EMBEDS.contains(&name.as_str()) {
            self.embed(&name, called.tokens.clone());
        } else {
            self.tokens(called.tokens.clone());
        }
    }

    /// A variable that holds a path is no input. Each use of it says which is.
    fn visit_local(&mut self, local: &'ast syn::Local) {
        let name = match &local.pat {
            Pat::Ident(name) => Some(name.ident.to_string()),
            _ => None,
        };
        let place = match &local.init {
            Some(init) if self.walk.tests && name.is_some() => self.place(&init.expr),
            _ => None,
        };
        if let (Some(name), Some(place)) = (&name, place) {
            self.places.insert(name.clone(), place);
            return;
        }
        visit::visit_local(self, local);
        if let Some(name) = name {
            self.places.remove(&name);
        }
    }

    fn visit_expr(&mut self, expression: &'ast Expr) {
        if self.walk.tests
            && let Some(place) = self.place(expression)
        {
            self.open(&place);
            if let Expr::MethodCall(call) = expression {
                let made = call.args.iter().filter(|given| text_of(given).is_none());
                made.for_each(|given| self.visit_expr(given));
            }
            return;
        }
        visit::visit_expr(self, expression);
    }

    fn visit_lit_str(&mut self, text: &'ast syn::LitStr) {
        self.text(&text.value());
    }
}

/// The files that the build script `script` of the crate in `krate` names.
/// Where it names a folder, those are the files with an ending that it names
/// too. Each text or variable that it joins to a path has to name something
/// by itself or to be in [`ACCOUNTED`], so no input is only made up of parts.
pub(super) fn named_by_build_script(tree: &Tree, krate: &str, script: &str) -> BTreeSet<String> {
    let mut names = ScriptNames::default();
    names.visit_file(&parsed(tree, script));
    let found = |name: &str| {
        let places = [resolve("", name), resolve(krate, name)];
        let places = places.into_iter().flatten();
        places
            .filter(|place| tree.exists(place))
            .collect::<Vec<_>>()
    };
    for joined in &names.joined {
        assert!(
            joined.chars().all(|c| c == '.' || c == '/')
                || !found(joined).is_empty()
                || ACCOUNTED.contains(&(script, joined.as_str())),
            "{script} joins `{joined}` to a path, which names nothing by itself: write the \
             whole path from the repository's root, or say in ACCOUNTED what it is"
        );
    }
    let endings: Vec<_> = names
        .texts
        .iter()
        .filter(|text| {
            text.len() > 1
                && text.starts_with(['.', '_'])
                && text
                    .chars()
                    .all(|c| c.is_alphanumeric() || "._".contains(c))
                && text.contains(char::is_alphanumeric)
        })
        .collect();
    let mut inputs = BTreeSet::new();
    // A text without a letter or a figure, such as "" or ".", names no place.
    let texts = names.texts.iter();
    let texts = texts.filter(|text| text.contains(char::is_alphanumeric));
    for place in texts.flat_map(|text| found(text)) {
        let folder = tree.is_folder(&place);
        inputs.extend(tree.files(&place).into_iter().filter(|file| {
            !folder || endings.is_empty() || endings.iter().any(|end| file.ends_with(*end))
        }));
    }
    inputs
}

/// The string literals of a build script, and what it joins to a path.
#[derive(Default)]
struct ScriptNames {
    texts: Vec<String>,
    joined: Vec<String>,
}

impl ScriptNames {
    fn tokens(&mut self, tokens: TokenStream) {
        for token in tokens {
            match token {
                TokenTree::Group(group) => self.tokens(group.stream()),
                TokenTree::Literal(literal) => {
                    if let Ok(text) = syn::parse_str::<syn::LitStr>(&literal.to_string()) {
                        self.texts.push(text.value());
                    }
                }
                TokenTree::Ident(_) | TokenTree::Punct(_) => {}
            }
        }
    }
}

impl<'ast> Visit<'ast> for ScriptNames {
    fn visit_lit_str(&mut self, text: &'ast syn::LitStr) {
        self.texts.push(text.value());
    }

    fn visit_macro(&mut self, called: &'ast syn::Macro) {
        self.tokens(called.tokens.clone());
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        let given = call.args.first();
        let text = given.and_then(text_of);
        // `push` is a list's too, so there only a text is surely a path's part.
        if call.method == "join" || (call.method == "push" && text.is_some()) {
            let mut given = given;
            while let Some(Expr::Reference(inner)) = given {
                given = Some(&inner.expr);
            }
            let variable = match given {
                Some(Expr::Path(name)) => name.path.get_ident().map(ToString::to_string),
                _ => None,
            };
            let joined = text.or(variable);
            self.joined
                .push(joined.unwrap_or_else(|| "an expression".into()));
        }
        visit::visit_expr_method_call(self, call);
    }
}

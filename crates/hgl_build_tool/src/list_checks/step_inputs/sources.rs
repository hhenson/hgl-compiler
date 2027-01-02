//! What Cargo and the program read for a crate's Rust sources, found in the
//! sources themselves with the parser that `test_pack/changed.rs` uses.
//!
//! A walk starts at the file that Cargo compiles and follows each module and
//! each `include!`. It takes what those files embed and, for the driver's
//! tests, what they open below their crate's own folder. A build script says
//! the rest. What the walk cannot tell is an error and never left out.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use proc_macro2::{TokenStream, TokenTree};
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{Attribute, Expr, Lit, Meta, Pat, Token};

use super::{Tree, parent, resolve};
use crate::includes::{self, first_text, last_name, plain, text_of};

/// The macros that read a file when the crate is compiled.
const EMBEDS: [&str; 3] = ["include", "include_bytes", "include_str"];

/// `hgl_test_paths::fixture!`, which embeds a file named from the root.
const FIXTURE: &str = "fixture";

/// The file that defines [`FIXTURE`].
const FIXTURE_SOURCE: &str = "crates/hgl_test_paths/src/lib.rs";

/// Whether a macro of this name reads a file when the crate is compiled.
fn embeds(name: &str) -> bool {
    name == FIXTURE || EMBEDS.contains(&name)
}

/// The functions that read what their first argument names, or ask about it.
const READS: [&str; 13] = [
    "canonicalize",
    "copy",
    "exists",
    "is_dir",
    "is_file",
    "metadata",
    "open",
    "read",
    "read_dir",
    "read_link",
    "read_to_string",
    "symlink_metadata",
    "try_exists",
];

/// These operations inspect a path without reading a directory's children.
const PROBES: &[&str] = &[
    "exists",
    "is_dir",
    "is_file",
    "is_symlink",
    "metadata",
    "symlink_metadata",
    "try_exists",
];

/// The methods that change a path in a way that this check does not follow.
const CHANGES: [&str; 5] = [
    "extend",
    "set_extension",
    "set_file_name",
    "with_extension",
    "with_file_name",
];

/// The methods that give the path that they are called on.
const KEEPS: [&str; 9] = [
    "as_path",
    "canonicalize",
    "clone",
    "display",
    "expect",
    "to_owned",
    "to_path_buf",
    "to_string",
    "unwrap",
];

/// The variables of a build script that hold a path which this check cannot
/// tell: the script and the variable. Whoever adds one sees to it that the
/// script writes out each file or folder that it stands for, whole.
const ACCOUNTED: &[(&str, &str)] = &[
    // The folders of `CARRIED` and what is found below them.
    ("crates/hgl_rust/build.rs", "directory"),
    ("crates/hgl_rust/build.rs", "path"),
];

/// The folders of which a source reads only the files with some endings: the
/// source, the folder and the endings. Of any other it counts as reading all.
/// One without an ending only names the folder, in a message say.
const SIFTED: &[(&str, &str, &[&str])] = &[
    (
        // Its tests are written to a repository of their own.
        "crates/hgl_build_tool/tests/scripts.rs",
        "runtime/hgraph/tests",
        &[],
    ),
    (
        "crates/hgl_cli/tests/rule_table.rs",
        "runtime/hgraph",
        &[".cpp", ".h"],
    ),
    (
        "crates/hgl_cli/tests/rule_table.rs",
        "runtime/rust",
        &[".rs"],
    ),
    (
        "crates/hgl_hgraph_driver/src/hgraph/sdk/preparation.rs",
        "runtime/hgraph",
        &[],
    ),
    (
        "crates/hgl_rust/build.rs",
        "runtime/hgraph/tests",
        &["_cases.inc"],
    ),
    (AUDIT, "runtime/rust/io/src", &[".rs"]),
    (AUDIT, "runtime/rust/src", &[".rs"]),
];

/// The engine's helper that reads the sources of the crate whose test calls it.
const AUDIT: &str = "runtime/rust/tests/common/source_audit.rs";

/// The sources that more programs compile than use, with the function that opens
/// files. They are read only by a program that names it in another module.
const ON_CALL: &[(&str, &str)] = &[(AUDIT, "unsafe_stays_in")];

/// The files that `source` reads of `place`, a file or a folder.
fn sifted(tree: &Tree, source: &str, place: &str) -> Vec<String> {
    let mut rows = SIFTED.iter();
    let row = rows.find(|(by, folder, _)| *by == source && *folder == place);
    let mut files = tree.files(place);
    if let Some((_, _, endings)) = row {
        files.retain(|file| endings.iter().any(|ending| file.ends_with(ending)));
    }
    files
}

/// The arguments of a macro or an attribute.
type List<T> = Punctuated<T, Token![,]>;

/// The files that Cargo reads to compile `entry` of the crate in `krate`, the
/// file itself too. With `tests`, those of its unit tests and what they open.
pub(super) fn compiled(tree: &Tree, krate: &str, entry: &str, tests: bool) -> BTreeSet<String> {
    inputs(tree, krate, entry, tests, None)
}

/// Follow the program's modules and reads into a particular repository folder.
pub(super) fn cross_tree_inputs(
    tree: &Tree,
    krate: &str,
    entry: &str,
    tests: bool,
    folder: &str,
) -> BTreeSet<String> {
    inputs(tree, krate, entry, tests, Some(folder))
}

fn inputs(
    tree: &Tree,
    krate: &str,
    entry: &str,
    tests: bool,
    reads_from: Option<&str>,
) -> BTreeSet<String> {
    let mut found = walk(tree, krate, entry, tests, reads_from);
    found.reads.append(&mut found.modules);
    found.reads
}

/// What a walk finds. A file can be both.
pub(super) struct Found {
    /// The Rust files that are compiled as modules, and the entry itself.
    pub(super) modules: BTreeSet<String>,
    /// The files that the program embeds or opens, or takes in by `include!`.
    pub(super) reads: BTreeSet<String>,
}

/// Like [`cross_tree_inputs`], with the modules apart from what is read.
pub(super) fn walk(
    tree: &Tree,
    krate: &str,
    entry: &str,
    tests: bool,
    reads_from: Option<&str>,
) -> Found {
    let mut walk = Walk {
        tree,
        krate,
        tests,
        reads_from,
        found: Found {
            modules: BTreeSet::new(),
            reads: BTreeSet::new(),
        },
        on_call: BTreeMap::new(),
    };
    walk.file(entry, true);
    let Walk {
        mut found, on_call, ..
    } = walk;
    for ((source, function), files) in on_call {
        let calls = |module: &String| {
            module != source
                && tree.text(module).contains(function)
                && names(tree, module).contains(function)
        };
        if found.modules.iter().any(calls) {
            found.reads.extend(files);
        }
    }
    found
}

/// The names that the code of `file` has, and not its comments and texts.
pub(super) fn names(tree: &Tree, file: &str) -> BTreeSet<String> {
    fn gather(tokens: TokenStream, names: &mut BTreeSet<String>) {
        for token in tokens {
            match token {
                TokenTree::Ident(name) => {
                    names.insert(plain(&name));
                }
                TokenTree::Group(group) => gather(group.stream(), names),
                TokenTree::Punct(_) | TokenTree::Literal(_) => {}
            }
        }
    }
    let tokens = tree.text(file).parse::<TokenStream>();
    let tokens = tokens.unwrap_or_else(|error| panic!("{file}: {error}"));
    let mut names = BTreeSet::new();
    gather(tokens, &mut names);
    names
}

struct Walk<'a> {
    tree: &'a Tree,
    krate: &'a str,
    tests: bool,
    reads_from: Option<&'a str>,
    found: Found,
    /// What each source of [`ON_CALL`] opens, by its row.
    on_call: BTreeMap<(&'static str, &'static str), BTreeSet<String>>,
}

impl Walk<'_> {
    /// Walk one file. `owns_folder` says that its modules lie beside it, as
    /// those of `lib.rs` and `mod.rs` do, and not in a folder of its name.
    fn file(&mut self, path: &str, owns_folder: bool) {
        if !self.found.modules.insert(path.to_owned()) {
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
        if is_named(attribute.path(), "cfg_attr")
            && let Meta::List(list) = &attribute.meta
        {
            let given = list.tokens.to_string();
            assert!(
                !given.contains("path"),
                "{file}: this check does not read a module's path in cfg_attr({given})"
            );
        }
        if is_named(attribute.path(), "path")
            && let Meta::NameValue(given) = &attribute.meta
        {
            return text_of(&given.value);
        }
    }
    None
}

/// Whether Rust text names the module `name`: as a part of a path, or anywhere in an import.
/// It reads tokens, so neither layout nor a macro hides one, and a comment or a string is none.
/// A path into another crate that has such a part counts too: this may say yes too often.
pub(super) fn uses_module(text: &str, name: &str) -> bool {
    let tokens = text.parse::<TokenStream>();
    has_module(
        tokens.unwrap_or_else(|error| panic!("{error}")),
        name,
        false,
    )
}

/// [`uses_module`] for the tokens of one group. `import` is whether the group is in a `use`.
fn has_module(tokens: TokenStream, name: &str, import: bool) -> bool {
    let tokens: Vec<_> = tokens.into_iter().collect();
    let colon = |index: usize| match tokens.get(index) {
        Some(TokenTree::Punct(mark)) => mark.as_char() == ':',
        _ => false,
    };
    let in_path = |index: usize| {
        let before = index >= 2 && colon(index - 2) && colon(index - 1);
        before || colon(index + 1) && colon(index + 2)
    };
    let mut importing = import;
    for (index, token) in tokens.iter().enumerate() {
        let found = match token {
            TokenTree::Ident(word) => {
                importing |= word == "use";
                plain(word) == name && (importing || in_path(index))
            }
            TokenTree::Group(group) => has_module(group.stream(), name, importing),
            TokenTree::Punct(mark) => {
                importing &= import || mark.as_char() != ';';
                false
            }
            TokenTree::Literal(_) => false,
        };
        if found {
            return true;
        }
    }
    false
}

fn is_named(path: &syn::Path, name: &str) -> bool {
    path.get_ident().is_some_and(|given| plain(given) == name)
}

/// A file that a macro names.
enum Named {
    Here(String),
    /// Written by the build script, whose own inputs count.
    Generated,
}

/// A path of the repository that an expression makes.
#[derive(Clone)]
struct Place {
    path: String,
    /// Whether that is all of it. If not, it is the folder before a part that is
    /// known only when the program runs.
    whole: bool,
}

impl Place {
    fn whole(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            whole: true,
        }
    }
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
    places: BTreeMap<String, Place>,
}

impl File<'_, '_> {
    fn module(&mut self, item: &syn::ItemMod) {
        let name = plain(&item.ident);
        let given = given_path(&item.attrs, self.path);
        if item.content.is_some() {
            let below = format!("{}/{}", self.below, given.as_deref().unwrap_or(&name));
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
        if kind == FIXTURE {
            return self.fixture(tokens);
        }
        let shown = tokens.to_string();
        let arguments = List::<Expr>::parse_terminated.parse2(tokens.clone()).ok();
        if let Some(first) = arguments.as_ref().and_then(List::first) {
            self.messages(first);
        }
        match self.named(tokens.clone()) {
            Some(Named::Here(file)) => {
                if kind == "include" {
                    self.walk.file(&file, true);
                }
                self.walk.found.reads.insert(file);
            }
            Some(Named::Generated) => {}
            None if self.walk.reads_from.is_some() && self.embed_folder(&tokens) => {}
            None => panic!(
                "{}: cannot tell what {kind}!({shown}) reads. Give it a literal, or a concat! \
                 of CARGO_MANIFEST_DIR or OUT_DIR and literals.",
                self.path
            ),
        }
    }

    /// Read the messages of each `env!` in the path that a macro embeds: one can
    /// embed a file of its own.
    fn messages(&mut self, expression: &Expr) {
        match expression {
            Expr::Group(group) => self.messages(&group.expr),
            Expr::Macro(read) => {
                let tokens = read.mac.tokens.clone();
                let arguments = List::<Expr>::parse_terminated.parse2(tokens);
                let arguments = arguments.iter().flatten();
                match last_name(&read.mac.path).as_str() {
                    "concat" => arguments.for_each(|piece| self.messages(piece)),
                    "env" => (arguments.skip(1))
                        .filter(|message| text_of(message).is_none())
                        .for_each(|message| self.visit_expr(message)),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    /// Take the file that `fixture!` names, which is one literal. A macro of a
    /// crate's own can have the same name and take more, in a syntax of its
    /// own, so what follows the literal is read token by token.
    fn fixture(&mut self, tokens: TokenStream) {
        let shown = tokens.to_string();
        let mut rest = tokens.into_iter();
        let file = match rest.next() {
            Some(TokenTree::Literal(name)) => syn::parse_str::<syn::LitStr>(&name.to_string())
                .ok()
                .and_then(|name| resolve("", &name.value())),
            _ => None,
        };
        let Some(file) = file else {
            panic!(
                "{}: cannot tell what {FIXTURE}!({shown}) reads. Give it a literal.",
                self.path
            );
        };
        self.walk.found.reads.insert(file);
        self.tokens(rest.collect());
    }

    /// A macro may supply the filename after a fixed directory in concat!.
    fn embed_folder(&mut self, tokens: &TokenStream) -> bool {
        let mut tokens = tokens.clone().into_iter();
        let (
            Some(TokenTree::Ident(name)),
            Some(TokenTree::Punct(bang)),
            Some(TokenTree::Group(parts)),
        ) = (tokens.next(), tokens.next(), tokens.next())
        else {
            return false;
        };
        if name != "concat" || bang.as_char() != '!' {
            return false;
        }
        let Some(TokenTree::Literal(first)) = parts.stream().into_iter().next() else {
            return false;
        };
        let Ok(first) = syn::parse_str::<syn::LitStr>(&first.to_string()) else {
            return false;
        };
        let prefix = first.value();
        let Some(folder) = prefix
            .strip_suffix('/')
            .and_then(|folder| resolve(&self.folder, folder))
        else {
            return false;
        };
        self.open(&folder);
        true
    }

    fn named(&self, given: TokenStream) -> Option<Named> {
        let given = includes::included(given)?;
        let folder: &str = match given.base {
            includes::Base::Out => return Some(Named::Generated),
            includes::Base::Package => self.walk.krate,
            includes::Base::Beside => &self.folder,
        };
        resolve(folder, &given.path).map(Named::Here)
    }

    /// The path of the repository that an expression makes from the crate's
    /// own folder. Where the last part is known only when the test runs, that is
    /// the folder before it. What is joined to such a path is an error, as no
    /// folder can be told for it: the part itself may lead up, as `../..` does.
    fn place(&self, expression: &Expr) -> Option<Place> {
        match expression {
            Expr::Group(inner) => self.place(&inner.expr),
            Expr::Paren(inner) => self.place(&inner.expr),
            Expr::Reference(inner) => self.place(&inner.expr),
            Expr::Try(inner) => self.place(&inner.expr),
            Expr::Path(name) => {
                let name = plain(name.path.get_ident()?);
                self.places.get(&name).cloned()
            }
            Expr::Macro(read) if ["env", "path"].contains(&last_name(&read.mac.path).as_str()) => {
                let variable = first_text(read.mac.tokens.clone())?;
                (variable == "CARGO_MANIFEST_DIR").then(|| Place::whole(self.walk.krate))
            }
            Expr::Lit(_) if self.walk.reads_from.is_some() => {
                let text = text_of(expression)?;
                (!text.contains(char::is_whitespace))
                    .then(|| resolve("", &text))?
                    .map(Place::whole)
            }
            // `Path::new(…)` and `PathBuf::from(…)`.
            Expr::Call(call) => {
                let Expr::Path(function) = &*call.func else {
                    return None;
                };
                match last_name(&function.path).as_str() {
                    "workspace" if call.args.is_empty() && self.walk.reads_from.is_some() => {
                        Some(Place::whole(""))
                    }
                    "from" | "new" if call.args.len() == 1 => {
                        let given = call.args.first()?;
                        let mut names = function.path.segments.iter().rev().skip(1);
                        let owner = names.next().map(|name| plain(&name.ident));
                        self.beside(owner.as_deref(), given)
                            .map(Place::whole)
                            .or_else(|| self.place(given))
                    }
                    _ => None,
                }
            }
            Expr::MethodCall(call) => {
                // A copied word, such as `"runtime".to_string()`, is no path.
                if text_of(&call.receiver).is_some_and(|text| !text.contains('/')) {
                    return None;
                }
                let place = self.place(&call.receiver)?;
                match plain(&call.method).as_str() {
                    "join" => match text_of(call.args.first()?) {
                        name if !place.whole => panic!(
                            "{}: cannot tell which path join({}) makes: a part before it, \
                             below `{}`, is known only when the program runs. Write that part \
                             as a literal, or join the two parts in one.",
                            self.path,
                            name.map_or("..".to_owned(), |name| format!("{name:?}")),
                            place.path
                        ),
                        Some(name)
                            if name == "../.."
                                && place.path == self.walk.krate
                                && self.walk.reads_from.is_some() =>
                        {
                            Some(Place::whole(""))
                        }
                        Some(name) => resolve(&place.path, &name).map(Place::whole),
                        None => Some(Place {
                            whole: false,
                            ..place
                        }),
                    },
                    method => KEEPS.contains(&method).then_some(place),
                }
            }
            _ => None,
        }
    }

    /// The path that `Path::new("src")` makes of a text. Cargo and the packed
    /// runner start a test in its crate's own folder.
    fn beside(&self, owner: Option<&str>, given: &Expr) -> Option<String> {
        self.walk.reads_from?;
        if !matches!(owner, Some("Path" | "PathBuf")) {
            return None;
        }
        let text = text_of(given).filter(|text| text.contains(char::is_alphanumeric))?;
        resolve(self.walk.krate, &text).filter(|place| self.walk.tree.exists(place))
    }

    /// The same path where it is written for a macro, as in `vec![Path::new("src")]`.
    fn beside_in_macro(&self, tokens: &[TokenTree]) -> Option<String> {
        let [
            TokenTree::Ident(owner),
            TokenTree::Punct(_),
            TokenTree::Punct(_),
            TokenTree::Ident(made),
            TokenTree::Group(given),
            ..,
        ] = tokens
        else {
            return None;
        };
        if !["from", "new"].contains(&plain(made).as_str()) {
            return None;
        }
        let given = syn::parse2::<Expr>(given.stream()).ok()?;
        self.beside(Some(&plain(owner)), &given)
    }

    /// Take a file that a test opens, or all of a folder.
    fn open(&mut self, place: &str) {
        let place = match self.walk.reads_from {
            None => place,
            Some(folder) if Path::new(place).starts_with(folder) => place,
            // A named parent directory may be walked recursively. An empty
            // path here is the workspace handle from which paths are built.
            Some(folder) if !place.is_empty() && Path::new(folder).starts_with(place) => folder,
            Some(_) => return,
        };
        if self.walk.tree.exists(place) {
            let files = sifted(self.walk.tree, self.path, place);
            let mut shared = ON_CALL.iter();
            match shared.find(|(source, _)| *source == self.path) {
                Some(row) => self.walk.on_call.entry(*row).or_default().extend(files),
                None => self.walk.found.reads.extend(files),
            }
        }
    }

    /// A text that leads out of the crate and is no part of a path read above.
    fn text(&mut self, text: &str) {
        if let Some(folder) = self.walk.reads_from {
            for command in shell_commands(text) {
                self.command_text(command, folder);
            }
            return;
        }
        if self.walk.tests
            && text.starts_with("../")
            && let Some(place) = resolve(self.walk.krate, text)
        {
            self.open(&place);
        }
    }

    fn command_text(&mut self, text: &str, folder: &str) {
        // Command strings can contain paths among other arguments.
        let mut arguments = text.split_whitespace();
        let program = arguments
            .next()
            .map(|word| word.rsplit('/').next().unwrap());
        let command = arguments.clone().next().is_some();
        if program == Some("find") {
            // Starting paths precede the expression, whose operands can
            // be patterns. Only the starting paths imply a tree walk.
            let starts = arguments
                .skip_while(|arg| matches!(*arg, "-H" | "-L" | "-P"))
                .take_while(|arg| !arg.starts_with(['-', '!', '(', ';', '|', '&']));
            for start in starts {
                let start = start.trim_matches(['\'', '"']);
                if let Some(place) = resolve("", start) {
                    self.open(&place);
                }
            }
        } else if program == Some("grep")
            && let Some(words) = shlex::split(text)
        {
            self.grep_inputs(words.iter().skip(1).map(String::as_str));
            return;
        }
        let words = text.split(|c: char| !c.is_alphanumeric() && !"/_.-".contains(c));
        for word in words {
            let word = word.replacen("runtime/engine/tests", "runtime/rust/tests", 1);
            for root in ["", self.walk.krate] {
                // A word alone, such as `runtime` or the prefix `runtime/`, is
                // more often no path.
                if word.trim_end_matches('/').contains('/')
                    && let Some(place) = resolve(root, &word)
                    && (Path::new(&place).starts_with(folder)
                        || (command && Path::new(folder).starts_with(&place)))
                {
                    self.open(&place);
                }
            }
        }
    }

    /// Grep takes an implicit pattern unless -e or -f supplied one.
    fn grep_inputs<'a>(&mut self, arguments: impl Iterator<Item = &'a str>) {
        let mut arguments = arguments.peekable();
        let mut recursive = false;
        let mut explicit_pattern = false;
        while let Some(option) = arguments.next_if(|arg| arg.starts_with('-') && *arg != "-") {
            match option {
                "--recursive" | "--dereference-recursive" => recursive = true,
                "--regexp" | "--file" => {
                    explicit_pattern = true;
                    if let Some(path) = arguments.next()
                        && option == "--file"
                    {
                        self.grep_file(path);
                    }
                }
                "--" => break,
                long if long.starts_with("--") => {
                    let (name, value) = long.split_once('=').unwrap_or((long, ""));
                    match name {
                        "--regexp" => explicit_pattern = true,
                        "--file" => {
                            explicit_pattern = true;
                            self.grep_file(value);
                        }
                        "--exclude-from" => {
                            let path = if value.is_empty() {
                                arguments.next().unwrap_or_default()
                            } else {
                                value
                            };
                            self.grep_file(path);
                        }
                        "--after-context" | "--before-context" | "--context" | "--max-count"
                        | "--exclude" | "--exclude-dir" | "--include" | "--binary-files"
                        | "--directories" | "--devices" | "--label"
                            if !long.contains('=') =>
                        {
                            arguments.next();
                        }
                        _ => {}
                    }
                }
                short => {
                    let short = &short[1..];
                    for (index, flag) in short.char_indices() {
                        match flag {
                            'r' | 'R' => recursive = true,
                            'e' | 'f' | 'A' | 'B' | 'C' | 'D' | 'd' | 'm' => {
                                explicit_pattern |= matches!(flag, 'e' | 'f');
                                let attached = &short[index + flag.len_utf8()..];
                                let value = if attached.is_empty() {
                                    arguments.next().unwrap_or_default()
                                } else {
                                    attached
                                };
                                if flag == 'f' {
                                    self.grep_file(value);
                                }
                                break;
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        if !explicit_pattern {
            arguments.next();
        }
        for path in arguments {
            if let Some(place) = resolve("", path)
                && (recursive || !self.walk.tree.is_folder(&place))
            {
                self.open(&place);
            }
        }
    }

    fn grep_file(&mut self, path: &str) {
        if let Some(place) = resolve("", path)
            && !self.walk.tree.is_folder(&place)
        {
            self.open(&place);
        }
    }

    /// Find the operand of a metadata probe before visiting it as a read.
    fn probe_operand(expression: &Expr) -> Option<&Expr> {
        match expression {
            Expr::MethodCall(call)
                if call.args.is_empty() && PROBES.contains(&plain(&call.method).as_str()) =>
            {
                Some(&call.receiver)
            }
            Expr::Call(call) if call.args.len() == 1 => {
                let Expr::Path(function) = &*call.func else {
                    return None;
                };
                PROBES
                    .contains(&last_name(&function.path).as_str())
                    .then_some(call.args.first())?
            }
            _ => None,
        }
    }

    /// Visit computations in a known path without treating the path as a read.
    fn visit_path_parts(&mut self, expression: &Expr) {
        match expression {
            Expr::Group(group) => self.visit_path_parts(&group.expr),
            Expr::Paren(paren) => self.visit_path_parts(&paren.expr),
            Expr::Reference(reference) => self.visit_path_parts(&reference.expr),
            Expr::Try(attempt) => self.visit_path_parts(&attempt.expr),
            Expr::MethodCall(call) => {
                self.visit_path_parts(&call.receiver);
                for argument in &call.args {
                    if text_of(argument).is_none() {
                        self.visit_expr(argument);
                    }
                }
            }
            Expr::Call(call) => {
                for argument in &call.args {
                    self.visit_path_parts(argument);
                }
            }
            // `env!` takes a message after the variable, which a macro can make.
            Expr::Macro(read) => {
                let tokens = read.mac.tokens.clone();
                let arguments = List::<Expr>::parse_terminated.parse2(tokens);
                for argument in arguments.iter().flatten() {
                    if text_of(argument).is_none() {
                        self.visit_expr(argument);
                    }
                }
            }
            _ => {}
        }
    }

    /// The parser leaves what a macro is given as it is written.
    fn tokens(&mut self, tokens: TokenStream) {
        let tokens: Vec<_> = tokens.into_iter().collect();
        let mut i = 0;
        while let Some(token) = tokens.get(i) {
            if let Some(place) = self.beside_in_macro(&tokens[i..]) {
                self.open(&place);
            }
            match token {
                TokenTree::Ident(name) => {
                    let name = plain(name);
                    let called = match (tokens.get(i + 1), tokens.get(i + 2)) {
                        (Some(TokenTree::Punct(mark)), Some(TokenTree::Group(given)))
                            if mark.as_char() == '!' =>
                        {
                            Some(given.stream())
                        }
                        _ => None,
                    };
                    if let Some(given) = called
                        && embeds(&name)
                    {
                        self.embed(&name, given);
                        i += 2;
                    } else if let Some(place) = self.places.get(&name).cloned() {
                        self.open(&place.path);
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
    fn visit_attribute(&mut self, attribute: &'ast Attribute) {
        if self.walk.reads_from.is_some()
            && attribute.path().is_ident("doc")
            && matches!(&attribute.meta, Meta::NameValue(doc) if matches!(doc.value, Expr::Lit(_)))
        {
            return;
        }
        visit::visit_attribute(self, attribute);
    }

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

    /// The rules of `hgl_test_paths::fixture!` name no file: each call does.
    /// Its attributes are read, and any other macro of that name whole.
    fn visit_item_macro(&mut self, item: &'ast syn::ItemMacro) {
        let named = item.ident.as_ref().is_some_and(|name| name == FIXTURE);
        if named && self.path == FIXTURE_SOURCE {
            for attribute in &item.attrs {
                self.visit_attribute(attribute);
            }
        } else {
            visit::visit_item_macro(self, item);
        }
    }

    fn visit_macro(&mut self, called: &'ast syn::Macro) {
        let name = last_name(&called.path);
        if embeds(&name) {
            self.embed(&name, called.tokens.clone());
        } else {
            self.tokens(called.tokens.clone());
        }
    }

    /// Under another name a macro that embeds would go unseen.
    fn visit_use_rename(&mut self, renamed: &'ast syn::UseRename) {
        let name = plain(&renamed.ident);
        assert!(
            !embeds(&name),
            "{}: this check does not follow {name}! under another name",
            self.path
        );
    }

    /// What `cfg_attr` adds, such as `doc = include_str!("…")`.
    fn visit_meta_list(&mut self, list: &'ast syn::MetaList) {
        self.tokens(list.tokens.clone());
    }

    /// A variable that holds a path is no input. Each use of it says which is.
    fn visit_local(&mut self, local: &'ast syn::Local) {
        let name = match &local.pat {
            Pat::Ident(name) => Some(plain(&name.ident)),
            _ => None,
        };
        let place = match &local.init {
            Some(init) if (self.walk.tests || self.walk.reads_from.is_some()) && name.is_some() => {
                self.place(&init.expr)
            }
            _ => None,
        };
        if let (Some(name), Some(place)) = (&name, place) {
            if let Some(init) = &local.init {
                self.visit_path_parts(&init.expr);
            }
            self.places.insert(name.clone(), place);
            return;
        }
        visit::visit_local(self, local);
        if let Some(name) = name {
            self.places.remove(&name);
        }
    }

    fn visit_expr(&mut self, expression: &'ast Expr) {
        if self.walk.reads_from.is_some()
            && let Some(operand) = Self::probe_operand(expression)
            && let Some(place) = self.place(operand)
        {
            let place = &place.path;
            if self.walk.tree.exists(place) && !self.walk.tree.is_folder(place) {
                self.open(place);
            }
            self.visit_path_parts(operand);
            return;
        }
        if (self.walk.tests || self.walk.reads_from.is_some())
            && !matches!(expression, Expr::Lit(_))
            && let Some(place) = self.place(expression)
        {
            self.open(&place.path);
            self.visit_path_parts(expression);
            return;
        }
        visit::visit_expr(self, expression);
    }

    fn visit_stmt(&mut self, statement: &'ast syn::Stmt) {
        if self.walk.reads_from.is_some()
            && let syn::Stmt::Expr(expression, Some(_)) = statement
            && !matches!(expression, Expr::Lit(_))
            && self.place(expression).is_some()
        {
            self.visit_path_parts(expression);
            return;
        }
        visit::visit_stmt(self, statement);
    }

    fn visit_lit_str(&mut self, text: &'ast syn::LitStr) {
        self.text(&text.value());
    }
}

/// The files that the build script `script` of the crate in `krate` names: each
/// path that it joins or reads, and each text that is a path from the root or
/// from the crate's folder. A path that this check cannot tell is an error,
/// unless [`ACCOUNTED`] has its variable.
pub(super) fn named_by_build_script(tree: &Tree, krate: &str, script: &str) -> BTreeSet<String> {
    let mut names = Script {
        krate,
        known: BTreeMap::new(),
        bound: Vec::new(),
        texts: Vec::new(),
        places: BTreeSet::new(),
        unknown: BTreeSet::new(),
    };
    names.visit_file(&parsed(tree, script));
    for unknown in &names.unknown {
        assert!(
            ACCOUNTED.contains(&(script, unknown.as_str())),
            "{script}: cannot tell which path `{unknown}` makes. Join texts to \
             CARGO_MANIFEST_DIR, or say in ACCOUNTED where the script writes it out"
        );
    }
    // A text without a letter or a figure, such as "" or ".", names no place.
    let texts = names.texts.iter();
    let texts = texts.filter(|text| text.contains(char::is_alphanumeric));
    let places = texts.flat_map(|text| [resolve("", text), resolve(krate, text)]);
    let places = places.flatten().filter(|place| tree.exists(place));
    let mut inputs = BTreeSet::new();
    for place in places.chain(names.places.iter().cloned()) {
        if !tree.is_folder(&place) {
            // Also a file that is not there: the script would read it if it were.
            inputs.insert(place);
            continue;
        }
        inputs.extend(sifted(tree, script, &place));
    }
    inputs
}

/// Split command lists at unquoted control operators. Shlex splits each
/// command into words afterwards, including quoted and escaped arguments.
fn shell_commands(text: &str) -> impl Iterator<Item = &str> {
    let mut quote = None;
    let mut escaped = false;
    let mut follows_redirect = false;
    let mut offset = 0;
    text.split(move |character: char| {
        offset += character.len_utf8();
        let after_redirect = std::mem::take(&mut follows_redirect);
        if std::mem::take(&mut escaped) {
            return false;
        }
        match (quote, character) {
            (Some(open), close) if open == close => quote = None,
            (None, '\'' | '"') => quote = Some(character),
            (None | Some('"'), '\\') => escaped = true,
            (None, '<' | '>') => follows_redirect = true,
            // Descriptor duplication and combined output redirections
            // use an ampersand without starting a new command.
            (None, '&') if after_redirect || text[offset..].starts_with('>') => {}
            (None, ';' | '|' | '&' | '\n') => return true,
            _ => {}
        }
        false
    })
}

/// What an expression of a build script holds.
#[derive(Clone)]
enum Value {
    Text(String),
    /// A path from the root of the repository, which itself is "".
    Place(String),
    /// Below Cargo's output folder.
    Output,
    /// A file that is open, so that its path has been taken already.
    Opened,
}

struct Script<'a> {
    krate: &'a str,
    /// What the variables of the function hold.
    known: BTreeMap<String, Value>,
    /// Each name that the function binds, as often as it does.
    bound: Vec<String>,
    texts: Vec<String>,
    places: BTreeSet<String>,
    /// The variables, or other expressions, that make a path which cannot be told.
    unknown: BTreeSet<String>,
}

/// The names that a function binds: its parameters, and those of each pattern.
struct Bound(Vec<String>);

impl<'ast> Visit<'ast> for Bound {
    fn visit_pat_ident(&mut self, name: &'ast syn::PatIdent) {
        self.0.push(plain(&name.ident));
        visit::visit_pat_ident(self, name);
    }
}

impl Script<'_> {
    fn value(&self, expression: &Expr) -> Option<Value> {
        match expression {
            Expr::Lit(_) => text_of(expression).map(Value::Text),
            Expr::Group(inner) => self.value(&inner.expr),
            Expr::Paren(inner) => self.value(&inner.expr),
            Expr::Reference(inner) => self.value(&inner.expr),
            Expr::Try(inner) => self.value(&inner.expr),
            Expr::Path(name) => self.known.get(&plain(name.path.get_ident()?)).cloned(),
            Expr::Macro(read) if last_name(&read.mac.path) == "env" => {
                self.variable(&first_text(read.mac.tokens.clone())?)
            }
            Expr::Macro(read) if last_name(&read.mac.path) == "concat" => {
                concatenated(&read.mac).map(Value::Text)
            }
            Expr::Call(call) if call.args.len() == 1 => {
                let Expr::Path(function) = &*call.func else {
                    return None;
                };
                if ends_with(&function.path, "File", "open") {
                    return Some(Value::Opened);
                }
                let given = self.value(&call.args[0])?;
                match (last_name(&function.path).as_str(), given) {
                    ("from" | "new", given) => Some(given),
                    ("var" | "var_os", Value::Text(name)) => self.variable(&name),
                    _ => None,
                }
            }
            Expr::MethodCall(call) if plain(&call.method) == "join" => {
                let Value::Text(name) = self.value(call.args.first()?)? else {
                    return None;
                };
                match self.value(&call.receiver)? {
                    // Cargo runs the script in the crate's folder.
                    Value::Text(folder) => {
                        let folder = joined(self.krate, &folder)?;
                        joined(&folder, &name).map(Value::Place)
                    }
                    Value::Place(folder) => joined(&folder, &name).map(Value::Place),
                    Value::Output => Some(Value::Output),
                    Value::Opened => None,
                }
            }
            Expr::MethodCall(call) if plain(&call.method) == "open" => {
                has_options(&call.receiver).then_some(Value::Opened)
            }
            Expr::MethodCall(call) if KEEPS.contains(&plain(&call.method).as_str()) => {
                self.value(&call.receiver)
            }
            _ => None,
        }
    }

    fn variable(&self, name: &str) -> Option<Value> {
        match name {
            "CARGO_MANIFEST_DIR" => Some(Value::Place(self.krate.to_owned())),
            "OUT_DIR" => Some(Value::Output),
            _ => None,
        }
    }

    /// Take what `made` holds. `false` is that this cannot be told, with
    /// `part` as what to name in the error.
    fn take(&mut self, made: &Expr, part: Option<&Expr>) -> bool {
        let place = match self.value(made) {
            Some(Value::Text(name)) => joined(self.krate, &name),
            Some(Value::Place(place)) => Some(place),
            Some(Value::Output) => return true,
            // No path, so where one is wanted this check has read the script wrongly.
            Some(Value::Opened) | None => None,
        };
        let Some(place) = place else {
            self.unknown.insert(shown(part));
            return false;
        };
        self.places.insert(place);
        true
    }
}

/// Whether a path ends in `owner::name`.
fn ends_with(path: &syn::Path, owner: &str, name: &str) -> bool {
    let mut last = path.segments.iter().rev().map(|part| plain(&part.ident));
    last.next().as_deref() == Some(name) && last.next().as_deref() == Some(owner)
}

/// Whether an expression is the standard library's options to open a file,
/// written out from `OpenOptions::new()` or `File::options()` on.
fn has_options(expression: &Expr) -> bool {
    match expression {
        Expr::MethodCall(call) => has_options(&call.receiver),
        Expr::Call(call) => matches!(&*call.func, Expr::Path(function)
            if ends_with(&function.path, "OpenOptions", "new")
                || ends_with(&function.path, "File", "options")),
        _ => false,
    }
}

/// The text of a `concat!` of string literals.
fn concatenated(called: &syn::Macro) -> Option<String> {
    let pieces = List::<Expr>::parse_terminated.parse2(called.tokens.clone());
    pieces.ok()?.iter().map(text_of).collect()
}

/// `resolve`, with "" for the root itself.
fn joined(folder: &str, name: &str) -> Option<String> {
    // The added folder keeps the root from being no path at all.
    let place = resolve(&format!("root/{folder}"), name)?;
    let place = place.strip_prefix("root")?;
    match place.strip_prefix('/') {
        Some(place) => Some(place.to_owned()),
        None => place.is_empty().then(String::new),
    }
}

/// A variable's name or a text, to name an expression in an error.
fn shown(expression: Option<&Expr>) -> String {
    match expression {
        Some(Expr::Reference(inner)) => shown(Some(&inner.expr)),
        Some(Expr::Path(name)) => last_name(&name.path),
        Some(other) => text_of(other).unwrap_or_else(|| "an expression".into()),
        None => "an expression".into(),
    }
}

impl<'ast> Visit<'ast> for Script<'_> {
    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        let mut bound = Bound(Vec::new());
        bound.visit_item_fn(item);
        let known = std::mem::take(&mut self.known);
        let bound = std::mem::replace(&mut self.bound, bound.0);
        visit::visit_item_fn(self, item);
        (self.known, self.bound) = (known, bound);
    }

    /// A variable is followed where its function binds the name only here and
    /// never changes it. An open file stays one, also where it is `mut`.
    fn visit_local(&mut self, local: &'ast syn::Local) {
        visit::visit_local(self, local);
        if let (Pat::Ident(name), Some(init)) = (&local.pat, &local.init)
            && let Some(value) = self.value(&init.expr)
            && (name.mutability.is_none() || matches!(value, Value::Opened))
        {
            let name = plain(&name.ident);
            if self.bound.iter().filter(|bound| **bound == name).count() == 1 {
                self.known.insert(name, value);
            }
        }
    }

    fn visit_expr(&mut self, expression: &'ast Expr) {
        if let Expr::MethodCall(call) = expression
            && plain(&call.method) == "join"
        {
            // The root alone is only where a path begins.
            let root =
                matches!(self.value(expression), Some(Value::Place(place)) if place.is_empty());
            if root || self.take(expression, call.args.first()) {
                return;
            }
        }
        visit::visit_expr(self, expression);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        let given = call.args.first();
        let method = plain(&call.method);
        if CHANGES.contains(&method.as_str()) {
            self.unknown.insert(shown(given));
        } else if method == "open" && given.is_some() {
            // `OpenOptions`, which takes the path last.
            self.take(&call.args[0], given);
        } else if method == "metadata" && matches!(self.value(&call.receiver), Some(Value::Opened))
        {
            // Of a file that is open: its path was taken there.
        } else if given.is_none() && READS.contains(&method.as_str()) {
            // A path's own, such as `path.read_dir()`. With an argument, `read`
            // and `read_to_string` fill it from a file that is open already.
            self.take(&call.receiver, Some(&call.receiver));
        } else if method == "push" {
            // Also a list's and a text's: a tuple or a character is no path.
            let other = match given {
                Some(Expr::Tuple(_)) => true,
                Some(Expr::Lit(literal)) => !matches!(literal.lit, Lit::Str(_)),
                _ => false,
            };
            if !other {
                self.unknown.insert(shown(given));
            }
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let Expr::Path(function) = &*call.func
            && READS.contains(&last_name(&function.path).as_str())
            && let Some(given) = call.args.first()
        {
            let taken = usize::from(self.take(given, Some(given)));
            let rest = call.args.iter().skip(taken);
            rest.for_each(|given| self.visit_expr(given));
            return;
        }
        visit::visit_expr_call(self, call);
    }

    /// A function that reads and is handed on, as in `names.map(fs::read)`, or
    /// another program, which can read anything.
    fn visit_expr_path(&mut self, name: &'ast syn::ExprPath) {
        let last = last_name(&name.path);
        let mut segments = name.path.segments.iter();
        if segments.any(|part| plain(&part.ident) == "Command") {
            self.unknown.insert("Command".into());
        } else if READS.contains(&last.as_str()) && !self.bound.contains(&last) {
            self.unknown.insert(last);
        }
    }

    /// Under another name a function that reads would go unseen.
    fn visit_use_rename(&mut self, renamed: &'ast syn::UseRename) {
        let name = plain(&renamed.ident);
        if name == "Command" || READS.contains(&name.as_str()) {
            self.unknown.insert(name);
        }
    }

    fn visit_lit_str(&mut self, text: &'ast syn::LitStr) {
        self.texts.push(text.value());
    }

    fn visit_expr_macro(&mut self, called: &'ast syn::ExprMacro) {
        // A `concat!` is one text, and its pieces name nothing.
        if last_name(&called.mac.path) == "concat"
            && let Some(text) = concatenated(&called.mac)
        {
            self.texts.push(text);
            return;
        }
        visit::visit_expr_macro(self, called);
    }

    fn visit_macro(&mut self, called: &'ast syn::Macro) {
        let arguments = List::<Expr>::parse_terminated.parse2(called.tokens.clone());
        match arguments {
            Ok(arguments) => {
                for argument in &arguments {
                    self.visit_expr(argument);
                }
            }
            Err(_) => self.tokens(called.tokens.clone()),
        }
    }
}

impl Script<'_> {
    /// A macro whose arguments are no list of expressions.
    fn tokens(&mut self, tokens: TokenStream) {
        for token in tokens {
            match token {
                TokenTree::Group(group) => self.tokens(group.stream()),
                TokenTree::Literal(literal) => {
                    if let Ok(text) = syn::parse_str::<syn::LitStr>(&literal.to_string()) {
                        self.texts.push(text.value());
                    }
                }
                TokenTree::Ident(name) => {
                    let name = plain(&name);
                    let made = ["join", "push"].contains(&name.as_str());
                    if made || [&READS[..], &CHANGES[..]].concat().contains(&name.as_str()) {
                        self.unknown.insert(name);
                    }
                }
                TokenTree::Punct(_) => {}
            }
        }
    }
}

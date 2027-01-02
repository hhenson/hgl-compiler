//! Finds the tests that embed a changed program in HGL (#5927). `include_str!` and
//! `fixture!` name the file in the test's source, so no list is kept of these tests.
//! The list in [`super::inputs`] holds those that open a program when they run.
//!
//! A test reads a program where its body names the file, or names a constant, a function or
//! a macro of its own file that does. A constant or function with a visibility, as
//! `pub(crate)` or `pub(super)`, counts in the whole crate (a visible function of another
//! file at its calls, so a local of the same name does not match). Names are compared
//! without their modules, so a test can be found too many.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use syn::visit::{self, Visit};
use walkdir::WalkDir;

use super::Result;

/// The lines on which the names of the tests stand, by the file that holds them.
pub(in crate::test_pack) type Places = BTreeMap<PathBuf, BTreeSet<usize>>;

/// The tests in `crates/` that embed a program of this NUL-delimited diff.
pub(in crate::test_pack) fn readers(source: &Path, diff: &[u8]) -> Result<Places> {
    let programs: BTreeSet<&Path> = diff
        .split(|&byte| byte == 0)
        .filter_map(|path| std::str::from_utf8(path).ok())
        .filter(|path| path.ends_with(".hgl"))
        .map(Path::new)
        .collect();
    let mut places = Places::new();
    if programs.is_empty() {
        return Ok(places);
    }
    let crates = source.join("crates");
    if !crates.is_dir() {
        return Ok(places);
    }
    for krate in fs::read_dir(crates)? {
        let krate = krate?.path();
        let mut texts = Vec::new();
        for folder in ["src", "tests"].map(|name| krate.join(name)) {
            if !folder.is_dir() {
                continue;
            }
            for entry in WalkDir::new(folder) {
                let entry = entry?;
                let rust = entry.path().extension().is_some_and(|of| of == "rs");
                if rust && entry.file_type().is_file() {
                    let text = fs::read_to_string(entry.path())?;
                    texts.push((entry.into_path(), text));
                }
            }
        }
        in_crate(source, &programs, &texts, &mut places)?;
    }
    Ok(places)
}

/// Add the tests among the files of one crate.
fn in_crate(
    source: &Path,
    programs: &BTreeSet<&Path>,
    texts: &[(PathBuf, String)],
    places: &mut Places,
) -> Result<()> {
    let files: Vec<_> = programs
        .iter()
        .filter_map(|path| path.file_name()?.to_str())
        .collect();
    let mut shared = BTreeSet::<String>::new();
    let mut shared_functions = BTreeSet::<String>::new();
    // A constant or function found in one file can be read in a file that came before it.
    loop {
        let known = shared.len() + shared_functions.len();
        for (path, text) in texts {
            // Most files name no changed program, and are not parsed.
            let mut words = files
                .iter()
                .copied()
                .chain(shared.iter().map(String::as_str))
                .chain(shared_functions.iter().map(String::as_str));
            if !words.any(|word| text.contains(word)) {
                continue;
            }
            // A file that does not parse is no source of a compiled test.
            let Ok(syntax) = syn::parse_file(text) else {
                continue;
            };
            let folder = path.strip_prefix(source)?.parent();
            let mut found = Readers {
                folder: folder.ok_or("a source file without a folder")?,
                programs,
                names: shared.clone(),
                functions: shared_functions.clone(),
                shared: BTreeSet::new(),
                shared_functions: BTreeSet::new(),
                tests: BTreeSet::new(),
            };
            loop {
                let names = found.names.len();
                found.visit_file(&syntax);
                if found.names.len() == names {
                    break;
                }
            }
            if !found.tests.is_empty() {
                places.insert(path.canonicalize()?, found.tests);
            }
            shared.extend(found.shared);
            shared_functions.extend(found.shared_functions);
        }
        if shared.len() + shared_functions.len() == known {
            return Ok(());
        }
    }
}

/// What reads one of the programs in a file.
struct Readers<'a> {
    /// The file's folder, from the root of the repository.
    folder: &'a Path,
    programs: &'a BTreeSet<&'a Path>,
    /// The constants, functions and macros that read one.
    names: BTreeSet<String>,
    /// Visible helper functions from other files that read one, matched at call sites.
    functions: BTreeSet<String>,
    /// The constants among them that other files can name.
    shared: BTreeSet<String>,
    /// The functions among them that other files can call.
    shared_functions: BTreeSet<String>,
    /// The lines of the names of the tests that read one.
    tests: BTreeSet<usize>,
}

impl Readers<'_> {
    /// Whether what `walk` visits reads one of the programs.
    fn reads(&self, walk: impl FnOnce(&mut Body<'_>)) -> bool {
        let mut body = Body {
            file: self,
            found: false,
        };
        walk(&mut body);
        body.found
    }

    fn constant(&mut self, name: &syn::Ident, visibility: &syn::Visibility) {
        self.names.insert(name.to_string());
        if !matches!(visibility, syn::Visibility::Inherited) {
            self.shared.insert(name.to_string());
        }
    }

    /// A macro can make a test of any name that it is given.
    fn given_names(&mut self, tokens: TokenStream) {
        for token in tokens {
            match token {
                TokenTree::Group(group) => self.given_names(group.stream()),
                TokenTree::Ident(name) => {
                    self.tests.insert(name.span().start().line);
                }
                TokenTree::Punct(_) | TokenTree::Literal(_) => {}
            }
        }
    }
}

impl<'ast> Visit<'ast> for Readers<'_> {
    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !self.reads(|body| visit::visit_item_fn(body, item)) {
            return;
        }
        let name = &item.sig.ident;
        if item.attrs.iter().any(|attr| attr.path().is_ident("test")) {
            self.tests.insert(name.span().start().line);
        } else {
            self.names.insert(name.to_string());
            if !matches!(item.vis, syn::Visibility::Inherited) {
                self.shared_functions.insert(name.to_string());
            }
        }
    }

    fn visit_item_const(&mut self, item: &'ast syn::ItemConst) {
        if self.reads(|body| visit::visit_item_const(body, item)) {
            self.constant(&item.ident, &item.vis);
        }
    }

    fn visit_item_static(&mut self, item: &'ast syn::ItemStatic) {
        if self.reads(|body| visit::visit_item_static(body, item)) {
            self.constant(&item.ident, &item.vis);
        }
    }

    fn visit_item_macro(&mut self, item: &'ast syn::ItemMacro) {
        if !self.reads(|body| body.visit_macro(&item.mac)) {
            return;
        }
        // `macro_rules!` has a name. Any other macro between items is a call.
        if let Some(name) = &item.ident {
            self.names.insert(name.to_string());
        } else {
            self.given_names(item.mac.tokens.clone());
        }
    }
}

/// The inside of one item.
struct Body<'a> {
    file: &'a Readers<'a>,
    found: bool,
}

impl Body<'_> {
    fn name(&mut self, name: &str) {
        self.found |= self.file.names.contains(name);
    }

    fn call_name(&mut self, name: &str) {
        self.found |= self.file.functions.contains(name);
    }

    /// Read the arguments of the macro `name`.
    fn call(&mut self, name: &str, arguments: TokenStream) {
        self.name(name);
        let folder = match name {
            "include_str" | "include_bytes" => Some(self.file.folder),
            // `hgl_test_paths::fixture!` takes a path from the root.
            "fixture" => Some(Path::new("")),
            _ => None,
        };
        if let Some(folder) = folder
            && let Some(TokenTree::Literal(text)) = arguments.clone().into_iter().next()
            && let Ok(text) = syn::parse_str::<syn::LitStr>(&text.to_string())
        {
            let path = place(folder, &text.value());
            self.found |= self.file.programs.contains(path.as_path());
        }
        self.tokens(arguments);
    }

    /// Read the tokens of a macro, which are not parsed.
    fn tokens(&mut self, tokens: TokenStream) {
        let mut tokens = tokens.into_iter().peekable();
        while let Some(token) = tokens.next() {
            match token {
                TokenTree::Group(group) => self.tokens(group.stream()),
                TokenTree::Ident(name) => {
                    let name = name.to_string();
                    let bang = |next: &TokenTree| matches!(next, TokenTree::Punct(mark) if mark.as_char() == '!');
                    if tokens.next_if(bang).is_some()
                        && let Some(TokenTree::Group(arguments)) = tokens.peek()
                    {
                        self.call(&name, arguments.stream());
                        tokens.next();
                    } else {
                        self.name(&name);
                        if matches!(
                            tokens.peek(),
                            Some(TokenTree::Group(group))
                                if group.delimiter() == Delimiter::Parenthesis
                        ) {
                            self.call_name(&name);
                        }
                    }
                }
                TokenTree::Punct(_) | TokenTree::Literal(_) => {}
            }
        }
    }
}

impl<'ast> Visit<'ast> for Body<'_> {
    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        let mut callee = call.func.as_ref();
        while let syn::Expr::Paren(paren) = callee {
            callee = paren.expr.as_ref();
        }
        if let syn::Expr::Path(path) = callee
            && let Some(last) = path.path.segments.last()
        {
            self.call_name(&last.ident.to_string());
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_path(&mut self, path: &'ast syn::ExprPath) {
        if let Some(last) = path.path.segments.last() {
            self.name(&last.ident.to_string());
        }
        visit::visit_expr_path(self, path);
    }

    fn visit_macro(&mut self, called: &'ast syn::Macro) {
        if let Some(last) = called.path.segments.last() {
            self.call(&last.ident.to_string(), called.tokens.clone());
        }
    }
}

/// The path from the root that `name` has in `folder`.
fn place(folder: &Path, name: &str) -> PathBuf {
    let mut path = folder.to_owned();
    for part in Path::new(name).components() {
        match part {
            Component::ParentDir => {
                path.pop();
            }
            Component::Normal(part) => path.push(part),
            _ => {}
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names of the functions that stand on the lines found in `file`.
    fn names(source: &Path, places: &Places, file: &str) -> Result<Vec<String>> {
        let path = source.join(file).canonicalize()?;
        let text = fs::read_to_string(&path)?;
        let lines: Vec<_> = text.lines().collect();
        let places = places.get(&path).into_iter().flatten();
        let name = |line: &usize| {
            let (_, rest) = lines[line - 1].split_once("fn ").unwrap();
            rest.split_once('(').unwrap().0.to_owned()
        };
        Ok(places.map(name).collect())
    }

    /// #5927: each of these programs, changed alone, leads to the test that embeds it.
    #[test]
    fn a_changed_program_leads_to_the_tests_that_embed_it() -> Result<()> {
        let source = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
            .join("../..")
            .canonicalize()?;
        for (program, file, test) in [
            (
                "crates/hgl_rust_driver/tests/goldens/graph_code/graph_code.hgl",
                "crates/hgl_rust/src/tests/graph_code.rs",
                "the_program_that_cargo_runs_is_written_whole",
            ),
            (
                "crates/hgl_cli/tests/fixtures/demo.copied_continuation.hgl",
                "crates/hgl_rust_driver/src/tests.rs",
                "the_commands_limits_reach_lowering",
            ),
            (
                "crates/hgl_cli/tests/hgraph/fixtures/services/examples.services.wire.hgl",
                "crates/hgl_lower/tests/lower/services/plans.rs",
                "the_plan_of_wire",
            ),
            // By a constant of another file.
            (
                "crates/hgl_cli/tests/hgraph/fixtures/services/examples.services.desk.hgl",
                "crates/hgl_lower/tests/lower/services/plans.rs",
                "the_plan_of_desk",
            ),
            // By a visible helper function of another file.
            (
                "crates/hgl_cli/tests/hgraph/part_equality/comparisons.hgl",
                "crates/hgl_cli/tests/hgraph/part_equality.rs",
                "a_field_loop_reports_each_distinct_part_at_one_site",
            ),
            // #6064: embedded golden files need no row in `inputs::READERS`.
            (
                "crates/hgl_rust_driver/tests/goldens/candidates/grades.hgl",
                "crates/hgl_rust/src/tests/candidates.rs",
                "a_candidate_of_a_module_that_is_not_imported",
            ),
            (
                "crates/hgl_rust_driver/tests/goldens/book.hgl",
                "crates/hgl_rust/src/tests/composites.rs",
                "a_nullable_struct_can_hold_a_list_and_a_nullable",
            ),
        ] {
            let found = readers(&source, format!("{program}\0").as_bytes())?;
            let found = names(&source, &found, file)?;
            assert!(
                found.iter().any(|name| name == test),
                "{program}: {found:?}"
            );
            let other = "the_plan_of_the_model";
            assert!(!found.iter().any(|name| name == other), "{program}");
        }
        assert!(readers(&source, b"README.md\0")?.is_empty());
        Ok(())
    }

    #[test]
    fn each_way_to_embed_a_program_is_found() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().canonicalize()?;
        let folder = source.join("crates/sample/tests");
        fs::create_dir_all(&folder)?;
        // `a.rs` is read before the file that has its constant or helper, or after it.
        fs::write(
            folder.join("a.rs"),
            "#[test]\nfn by_a_shared_constant() { f(b::SHARED) }\n\
             #[test]\nfn by_a_shared_function() { f(b::source()) }\n\
             #[test]\nfn by_a_shared_function_in_a_macro() { assert!(!b::source().is_empty()) }\n\
             #[test]\nfn of_a_local_of_that_name() { let source = 1; f(source) }\n\
             #[test]\nfn of_another() { f(OTHER) }\n",
        )?;
        fs::write(
            folder.join("b.rs"),
            r#"
pub(crate) const SHARED: (&str, &str) = ("m", include_str!("../in/m.hgl"));
pub(super) fn source() -> &'static str { include_str!("../in/m.hgl") }
const OTHER: &str = include_str!("m.hgl");
fn text() -> &'static str { hgl_test_paths::fixture!("crates/sample/in/m.hgl") }
macro_rules! given { () => { include_str!("../in/m.hgl") }; }
#[test]
fn by_itself() { f(include_str!("../in/m.hgl")) }
#[test]
fn in_a_macro() { assert!(f(include_str!("../in/m.hgl"))) }
mod inner {
    #[test]
    fn by_a_function() { f(super::text()) }
}
#[test]
fn by_a_macro() { f(given!()) }
#[test]
fn of_none() { f(OTHER) }
"#,
        )?;
        let found = readers(&source, b"crates/sample/in/m.hgl\0")?;
        let of = |file| names(&source, &found, file);
        assert_eq!(
            of("crates/sample/tests/a.rs")?,
            [
                "by_a_shared_constant",
                "by_a_shared_function",
                "by_a_shared_function_in_a_macro",
            ]
        );
        assert_eq!(
            of("crates/sample/tests/b.rs")?,
            ["by_itself", "in_a_macro", "by_a_function", "by_a_macro"]
        );
        Ok(())
    }
}

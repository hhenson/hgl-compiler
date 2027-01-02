//! Select Cargo targets before linking an automatic pull request's pack (#4900).
//! Cargo supplies the roots, including explicit test targets. Follow modules
//! from every root, since a path can name a file in another package.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use serde::Deserialize;
use syn::punctuated::Punctuated;
use syn::visit::Visit;

use super::{Result, changed, list_checks};

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    manifest_path: PathBuf,
    targets: Vec<Target>,
}

#[derive(Deserialize)]
struct Target {
    name: String,
    kind: Vec<String>,
    test: bool,
    src_path: PathBuf,
}

/// The test programs that hold unit tests which left their crate's `src`, so
/// that an edit of a test does not compile the crate again (#5592): the crate's
/// folder and the program's root. A change of the crate's source selects them
/// with its library (#5601), and no other integration program.
const UNIT_PROGRAMS: &[(&str, &str)] = &[("crates/hgl_lower", "tests/lower/main.rs")];

/// Whether the program at `root` of the crate in `folder` holds unit tests of
/// the crate's source. Each path may be absolute.
pub(super) fn holds_unit_tests(folder: &Path, root: &Path) -> bool {
    // `ends_with` compares whole parts of a path.
    UNIT_PROGRAMS
        .iter()
        .any(|(krate, program)| folder.ends_with(krate) && root.ends_with(program))
}

/// Each command holds only the switches for its packages and targets.
pub(super) struct Plan {
    /// Cargo invocations with compatible target switches.
    pub(super) commands: Vec<Vec<String>>,
    /// Archive names to check against Cargo's actual output.
    pub(super) expected: BTreeSet<String>,
}

/// An error here requests a workspace build, before any links start.
pub(super) fn plan(source: &Path, base: &str) -> Result<Plan> {
    // Include removals, mode changes and both ends of a rename, unlike
    // the changed-case plan which only needs surviving edited lines.
    let diff = crate::output(Command::new("git").args([
        "diff",
        "--name-only",
        "-z",
        "--no-renames",
        base,
        "HEAD",
        "--",
    ]))?;
    let files = changed_sources(source, std::str::from_utf8(&diff.stdout)?)?;
    let metadata = crate::output(Command::new("cargo").args([
        "metadata",
        "--locked",
        "--no-deps",
        "--format-version=1",
    ]))?;
    let workspace: Metadata = serde_json::from_slice(&metadata.stdout)?;
    let mut required = list_checks::pack_programs(source, base)?;
    // STATIC already uses the SDK harness. Keep the consumer of fixtures and
    // checked documents independent of that overlap if the list checks move.
    let run_by_sdk: [&[u8]; 3] = [
        b"crates/hgl_cli/tests/hgraph/fixtures/",
        b"docs/cheat-sheet/",
        b"examples/",
    ];
    if diff
        .stdout
        .split(|b| *b == 0)
        .any(|path| run_by_sdk.iter().any(|place| path.starts_with(place)))
    {
        required.insert("hgl_cli-test-hgraph".into());
    }
    required.extend(changed::inputs::readers(&diff.stdout).map(|reader| reader.program.into()));
    let crate_tests = changed::case_limit()? != 0;
    workspace.select(source, &files, required, |file| {
        Ok(crate_tests && changed::edits_source(source, base, file)?)
    })
}

fn changed_sources(source: &Path, diff: &str) -> Result<BTreeSet<PathBuf>> {
    let mut files = BTreeSet::new();
    let pins = list_checks::pin_paths()?;
    for name in diff.split_terminator('\0') {
        let path = Path::new(name);
        if matches!(
            path.file_name().and_then(|s| s.to_str()),
            Some("Cargo.toml" | "Cargo.lock" | "build.rs")
        ) {
            return Err(format!("build input changed: {name}").into());
        }
        let parts: Vec<_> = name.split('/').collect();
        match parts.as_slice() {
            ["crates", _, "src" | "tests", ..] if name.ends_with(".rs") => {
                let file = source.join(path);
                if file.is_symlink() || !file.is_file() {
                    return Err(format!("cannot place {name}").into());
                }
                files.insert(file.canonicalize()?);
            }
            ["docs", "releases", ..] => return Err("release cut".into()),
            ["README.md"] | ["docs" | "examples", ..] => {}
            _ if pins.iter().any(|input| match input.strip_suffix("/**") {
                Some(dir) => path.starts_with(dir),
                None => input == name,
            }) => {}
            ["crates", _, "tests", ..] if !name.ends_with(".rs") => {}
            _ => return Err(format!("unknown input: {name}").into()),
        }
    }
    Ok(files)
}

// Only skip a production file after its owner is known. An item macro
// or an unfamiliar attribute might generate tests, even without #[test].
#[derive(Default)]
struct PossibleTests(bool);

impl<'ast> Visit<'ast> for PossibleTests {
    fn visit_item_macro(&mut self, _: &'ast syn::ItemMacro) {
        self.0 = true;
    }

    fn visit_attribute(&mut self, attr: &'ast syn::Attribute) {
        if ![
            "doc", "allow", "deny", "warn", "expect", "forbid", "cfg", "path", "inline", "must_use",
        ]
        .iter()
        .any(|name| attr.path().is_ident(*name))
        {
            self.0 = true;
        }
    }
}

fn may_hold_tests(source: &Path, file: &Path) -> Result<bool> {
    let relative = file.strip_prefix(source)?;
    if relative.iter().nth(2).is_none_or(|dir| dir != "src") {
        return Ok(true);
    }
    let mut tests = PossibleTests::default();
    tests.visit_file(&syn::parse_file(&fs::read_to_string(file)?)?);
    Ok(tests.0)
}

// Cargo applies the union of target switches to all named packages.
// Batch links together unless that would build a target we left out
// (e.g. another package's test of the same name).
#[derive(Default)]
struct Batch {
    packages: Vec<String>,
    selected: BTreeSet<Vec<String>>,
    excluded: BTreeSet<Vec<String>>,
}

impl Batch {
    fn command(self) -> Vec<String> {
        self.packages
            .into_iter()
            .chain(self.selected.into_iter().flatten())
            .collect()
    }
}

impl Metadata {
    /// A file for which `edits_source` holds also selects the library or binary
    /// that owns it, for the unit tests near the change (#5287), and the
    /// programs of `UNIT_PROGRAMS` in that crate.
    fn select(
        &self,
        source: &Path,
        files: &BTreeSet<PathBuf>,
        mut expected: BTreeSet<String>,
        edits_source: impl Fn(&Path) -> Result<bool>,
    ) -> Result<Plan> {
        let mut missing = files.clone();
        let mut needed = expected.clone();
        let mut groups = Vec::<Batch>::new();
        for package in &self.packages {
            let dir = package
                .manifest_path
                .parent()
                .ok_or("missing crate directory")?;
            let prefix = dir
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or("unknown package layout")?;
            let mut batch = Batch::default();
            // The library and the binaries come first: they tell whether the
            // change edits source of the crate.
            let is_unit = |kind: &String| matches!(kind.as_str(), "lib" | "bin");
            let (units, others): (Vec<_>, Vec<_>) = package
                .targets
                .iter()
                .partition(|target| target.kind.iter().any(is_unit));
            let mut source_edited = false;
            for target in units.into_iter().chain(others) {
                let [kind] = target.kind.as_slice() else {
                    return Err("ambiguous Cargo target".into());
                };
                let id = format!("{prefix}-{kind}-{}", target.name);
                let mut selected = needed.remove(&id);
                if target.test && !files.is_empty() {
                    let unit = is_unit(kind);
                    for (path, module) in modules(source, &target.src_path)? {
                        if !files.contains(&path) {
                            continue;
                        }
                        missing.remove(&path);
                        let edited = unit
                            && !module.test
                            && path.starts_with(dir.join("src"))
                            && edits_source(&path)?;
                        source_edited |= edited;
                        selected =
                            selected || edited || kind == "test" || may_hold_tests(source, &path)?;
                    }
                    selected |= source_edited && holds_unit_tests(dir, &target.src_path);
                }
                let switch = match kind.as_str() {
                    "lib" => vec!["--lib".into()],
                    "bin" | "test" | "example" => vec![format!("--{kind}"), target.name.clone()],
                    _ if !selected => continue,
                    _ => return Err(format!("unknown target kind {kind}").into()),
                };
                if selected {
                    expected.insert(id);
                    batch.selected.insert(switch);
                } else {
                    batch.excluded.insert(switch);
                }
            }
            if batch.selected.is_empty() {
                continue;
            }
            batch.packages.extend(["-p".into(), package.name.clone()]);
            if let Some(group) = groups.iter_mut().find(|group| {
                group.selected.is_disjoint(&batch.excluded)
                    && group.excluded.is_disjoint(&batch.selected)
            }) {
                group.packages.extend(batch.packages);
                group.selected.extend(batch.selected);
                group.excluded.extend(batch.excluded);
            } else {
                groups.push(batch);
            }
        }
        if !missing.is_empty() || !needed.is_empty() {
            return Err(
                format!("unplaced sources {missing:?} or missing harnesses {needed:?}").into(),
            );
        }
        let commands = groups.into_iter().map(Batch::command).collect();
        Ok(Plan { commands, expected })
    }
}

/// A source file's place in its program.
#[derive(Clone, Default)]
pub(super) struct Module {
    /// The names from the root, as in the path of a test.
    pub(super) path: Vec<String>,
    /// Whether the module is compiled for tests alone.
    pub(super) test: bool,
}

impl Module {
    fn child(&self, name: &str, attrs: &[syn::Attribute]) -> Self {
        let mut path = self.path.clone();
        path.push(name.into());
        Self {
            path,
            test: self.test || attrs.iter().any(|attr| cfg_test(&attr.meta)),
        }
    }
}

/// Whether a `cfg` holds only in a test build.
pub(super) fn cfg_test(meta: &syn::Meta) -> bool {
    fn needs_test(condition: &syn::Meta) -> bool {
        let syn::Meta::List(list) = condition else {
            return condition.path().is_ident("test");
        };
        let parts = list
            .parse_args_with(Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated)
            .unwrap_or_default();
        if list.path.is_ident("all") {
            parts.iter().any(needs_test)
        } else {
            list.path.is_ident("any") && !parts.is_empty() && parts.iter().all(needs_test)
        }
    }
    let syn::Meta::List(list) = meta else {
        return false;
    };
    list.path.is_ident("cfg")
        && list
            .parse_args::<syn::Meta>()
            .is_ok_and(|it| needs_test(&it))
}

/// The modules that a walk from a program's root found.
#[derive(Default)]
pub(super) struct Modules {
    pub(super) files: BTreeMap<PathBuf, Module>,
    /// The first module that could not be followed. Those beside it are in
    /// `files` all the same.
    pub(super) error: Option<Box<dyn std::error::Error>>,
}

/// The source files of the program with this root. An error where one of its
/// modules cannot be followed.
fn modules(source: &Path, root: &Path) -> Result<BTreeMap<PathBuf, Module>> {
    let Modules { files, error } = known_modules(source, root);
    error.map_or(Ok(files), Err)
}

/// The source files of the program with this root, as far as they are known.
pub(super) fn known_modules(source: &Path, root: &Path) -> Modules {
    let mut modules = Modules::default();
    if let Err(error) = collect(source, root, true, Module::default(), &mut modules) {
        modules.error.get_or_insert(error);
    }
    modules
}

/// Where an item file stands when [`collect_in`] walks its children.
#[derive(Clone, Copy)]
enum Scope<'a> {
    /// A module file: `owns_dir` says whether `mod name;` looks beside it.
    Module(bool),
    /// A literal `include!`: `mod` and `#[path]` keep the enclosing module's folders,
    /// while a nested `include!` resolves beside the included file itself.
    Included { dir: &'a Path, path_dir: &'a Path },
}

// Roots, mod.rs and files loaded by #[path] own their containing directory.
// A conventional foo.rs instead looks for children under foo/.
fn collect(
    source: &Path,
    file: &Path,
    owns_dir: bool,
    module: Module,
    modules: &mut Modules,
) -> Result<()> {
    collect_in(source, file, Scope::Module(owns_dir), module, modules)
}

fn collect_in(
    source: &Path,
    file: &Path,
    scope: Scope<'_>,
    module: Module,
    modules: &mut Modules,
) -> Result<()> {
    let file = file
        .canonicalize()
        .map_err(|e| format!("{}: {e}", file.display()))?;
    let ambiguous =
        || -> Box<dyn std::error::Error> { format!("ambiguous module {}", file.display()).into() };
    if !file.starts_with(source) {
        return Err(ambiguous());
    }
    if let Some(known) = modules.files.get(&file) {
        // A file that is a test's in one place and source in another is source.
        if module.test || !known.test {
            return Err(ambiguous());
        }
        modules.error.get_or_insert_with(ambiguous);
    }
    modules.files.insert(file.clone(), module.clone());
    let text = fs::read_to_string(&file)?;
    // Skip leaf files without parsing their function bodies.
    static MODULE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\b(mod|include)\b").unwrap());
    if !MODULE.is_match(&text) {
        return Ok(());
    }
    let parent = file.parent().ok_or("missing module parent")?;
    let owned;
    let (dir, path_dir) = match scope {
        Scope::Module(owns_dir) => {
            owned = if owns_dir {
                parent.to_owned()
            } else {
                file.with_extension("")
            };
            (owned.as_path(), parent)
        }
        Scope::Included { dir, path_dir } => (dir, path_dir),
    };
    let syntax = syn::parse_file(&text)?;
    children(
        source,
        &syntax.items,
        dir,
        (path_dir, parent),
        &module,
        modules,
    );
    Ok(())
}

// A macro can declare a module shared with a different root. Even if
// that other root accounts for the changed file, we cannot drop this one.
// Inline module bodies are safe when their own tokens contain no file modules.
fn unresolved_modules(tokens: TokenStream) -> bool {
    let mut tokens = tokens.into_iter();
    while let Some(token) = tokens.next() {
        match token {
            TokenTree::Group(group) if unresolved_modules(group.stream()) => return true,
            TokenTree::Ident(word) if word == "include" => return true,
            TokenTree::Ident(word) if word == "mod" => {
                let mut name = tokens.next();
                if matches!(&name, Some(TokenTree::Punct(p)) if p.as_char() == '$') {
                    name = tokens.next();
                }
                if !matches!(name, Some(TokenTree::Ident(_))) {
                    return true;
                }
                let Some(TokenTree::Group(body)) = tokens.next() else {
                    return true;
                };
                if body.delimiter() != Delimiter::Brace || unresolved_modules(body.stream()) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// The file that an item macro includes, as the macro names it. None for any other macro,
/// and for an `include!` of a computed path.
fn included(mac: &syn::Macro) -> Option<String> {
    let path: Vec<_> = mac.path.segments.iter().map(|part| &part.ident).collect();
    let known = match path.as_slice() {
        [name] => *name == "include",
        [root, name] => (*root == "std" || *root == "core") && *name == "include",
        _ => false,
    };
    let file = known.then(|| mac.parse_body::<syn::LitStr>().ok())??;
    Some(file.value())
}

/// Follow each module among `items`. One that fails leaves the others known.
/// The two folders are that of a `#[path]` and that of the file itself, which
/// differ within an inline module.
fn children(
    source: &Path,
    items: &[syn::Item],
    dir: &Path,
    (path_dir, file_dir): (&Path, &Path),
    parent: &Module,
    modules: &mut Modules,
) {
    for item in items {
        if let Err(error) = child(source, item, dir, (path_dir, file_dir), parent, modules) {
            modules.error.get_or_insert(error);
        }
    }
}

fn child(
    source: &Path,
    item: &syn::Item,
    dir: &Path,
    (path_dir, file_dir): (&Path, &Path),
    parent: &Module,
    modules: &mut Modules,
) -> Result<()> {
    // The items of an included file stand in this module: `mod` and `#[path]` keep the
    // enclosing module's folders, while a nested `include!` resolves beside the included file.
    if let syn::Item::Macro(item) = item
        && let Some(file) = included(&item.mac)
    {
        let mut module = parent.clone();
        module.test |= item.attrs.iter().any(|attr| cfg_test(&attr.meta));
        return collect_in(
            source,
            &file_dir.join(file),
            Scope::Included { dir, path_dir },
            module,
            modules,
        );
    }
    if let syn::Item::Macro(item) = item
        && (item
            .mac
            .path
            .segments
            .last()
            .is_some_and(|segment| segment.ident == "include")
            || unresolved_modules(item.mac.tokens.clone()))
    {
        return Err("macro may load an external module".into());
    }
    let syn::Item::Mod(module) = item else {
        return Ok(());
    };
    let mut explicit = None;
    for attr in &module.attrs {
        if attr.path().is_ident("cfg_attr") {
            return Err("conditional module attributes".into());
        }
        if attr.path().is_ident("path") {
            let syn::Meta::NameValue(value) = &attr.meta else {
                return Err("unknown module path".into());
            };
            let syn::Expr::Lit(literal) = &value.value else {
                return Err("computed module path".into());
            };
            let syn::Lit::Str(path) = &literal.lit else {
                return Err("non-string module path".into());
            };
            explicit = Some(path_dir.join(path.value()));
        }
    }
    let name = module.ident.to_string();
    let place = parent.child(&name, &module.attrs);
    let default = dir.join(name.trim_start_matches("r#"));
    if let Some((_, items)) = &module.content {
        let child = explicit.unwrap_or(default);
        children(source, items, &child, (&child, file_dir), &place, modules);
    } else if let Some(path) = explicit {
        collect(source, &path, true, place, modules)?;
    } else {
        let flat = default.with_extension("rs");
        let nested = default.join("mod.rs");
        match (flat.is_file(), nested.is_file()) {
            (true, false) => collect(source, &flat, false, place, modules)?,
            (false, true) => collect(source, &nested, true, place, modules)?,
            _ => return Err(format!("cannot resolve {}", default.display()).into()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // #4900: use the real roots and shared helper, including the driver's
    // cross-package #[path]. The tester has the sources but no Cargo.
    #[test]
    fn every_root_of_a_shared_module_is_selected() -> Result<()> {
        let source = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
            .join("../..")
            .canonicalize()?;
        let package = |name: &str, paths: &[&str]| {
            let dir = source.join("crates").join(name);
            Package {
                name: name.into(),
                manifest_path: dir.join("Cargo.toml"),
                targets: paths
                    .iter()
                    .map(|path| Target {
                        name: Path::new(path)
                            .file_stem()
                            .unwrap()
                            .to_str()
                            .unwrap()
                            .into(),
                        kind: vec!["test".into()],
                        test: true,
                        src_path: dir.join(path),
                    })
                    .collect(),
            }
        };
        let manifest: toml::Value = toml::from_str(&fs::read_to_string(
            source.join("crates/hgl_analyser/Cargo.toml"),
        )?)?;
        let mut roots: Vec<_> = manifest["test"]
            .as_array()
            .unwrap()
            .iter()
            .map(|test| test["path"].as_str().unwrap())
            .collect();
        // Cargo also discovers top-level tests without a manifest entry.
        roots.push("tests/endpoint_capture.rs");
        let analyser = package("hgl_analyser", &roots);
        let mut expected: BTreeSet<_> = analyser
            .targets
            .iter()
            .filter(|target| target.src_path.parent().unwrap().ends_with("analyser"))
            .map(|target| format!("hgl_analyser-test-{}", target.name))
            .collect();
        expected.insert("hgl_analyser-test-endpoint_capture".into());
        expected.insert("hgl_driver-test-shared_core".into());
        let workspace = Metadata {
            packages: vec![analyser, package("hgl_driver", &["tests/shared_core.rs"])],
        };
        for path in ["mod.rs", "groups.rs"] {
            let files = changed_sources(
                &source,
                &format!("crates/hgl_analyser/tests/analyser/common/{path}\0"),
            )?;
            let plan = workspace.select(&source, &files, BTreeSet::new(), |_| Ok(true))?;
            assert_eq!(plan.expected, expected);
        }
        let files = changed_sources(
            &source,
            "crates/hgl_analyser/tests/analyser/aggregate_candidates.rs\0",
        )?;
        let plan = workspace.select(&source, &files, BTreeSet::new(), |_| Ok(true))?;
        assert_eq!(
            plan.expected,
            BTreeSet::from(["hgl_analyser-test-analyser_calls".into()])
        );
        Ok(())
    }

    #[test]
    fn a_direct_owner_does_not_hide_a_macro_owner() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().canonicalize()?;
        let dir = source.join("crates/sample/tests");
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("shared.rs"), "#[test] fn shared() {}")?;
        fs::write(dir.join("direct.rs"), "mod shared;")?;
        let workspace = Metadata {
            packages: vec![Package {
                name: "sample".into(),
                manifest_path: source.join("crates/sample/Cargo.toml"),
                targets: ["direct", "indirect"]
                    .into_iter()
                    .map(|name| Target {
                        name: name.into(),
                        kind: vec!["test".into()],
                        test: true,
                        src_path: dir.join(format!("{name}.rs")),
                    })
                    .collect(),
            }],
        };
        let files = changed_sources(&source, "crates/sample/tests/shared.rs")?;
        for indirect in [
            "macro_rules! load { () => { mod shared; } } load!();",
            r#"include!(concat!("shared", ".rs"));"#,
            r#"macro_rules! load { () => { include!("shared.rs"); } } load!();"#,
            r#"other::include!("shared.rs");"#,
        ] {
            fs::write(dir.join("indirect.rs"), indirect)?;
            assert!(
                workspace
                    .select(&source, &files, BTreeSet::new(), |_| Ok(true))
                    .is_err(),
                "{indirect}"
            );
        }
        // #5959: a literal `include!` is followed, so it is one more owner.
        for indirect in [
            r#"include!("shared.rs");"#,
            r#"std::include!("shared.rs");"#,
            r#"::core::include!("shared.rs");"#,
            r#"mod inner { include!("shared.rs"); }"#,
        ] {
            fs::write(dir.join("indirect.rs"), indirect)?;
            let plan = workspace.select(&source, &files, BTreeSet::new(), |_| Ok(true))?;
            let both = ["sample-test-direct", "sample-test-indirect"];
            assert_eq!(
                plan.expected,
                BTreeSet::from(both.map(String::from)),
                "{indirect}"
            );
        }
        Ok(())
    }

    /// #5959: what an included file declares is known as the compiler places it:
    /// `mod` and `#[path]` resolve in the enclosing module's folders, while a nested
    /// `include!` resolves beside the included file itself.
    #[test]
    fn the_modules_of_an_included_file_are_followed() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().canonicalize()?;
        fs::create_dir_all(source.join("made/nested"))?;
        fs::create_dir_all(source.join("outer/nested"))?;
        for (path, text) in [
            (
                "root.rs",
                "mod outer { include!(\"made/all.inc\"); }\n\
                 #[cfg(test)]\ninclude!(\"made/checks.inc\");",
            ),
            (
                "made/all.inc",
                "pub mod one { pub fn f() {} }\nmod two;\ninclude!(\"more.inc\");",
            ),
            ("outer/two.rs", "pub fn f() {}"),
            ("made/two.rs", "pub fn wrong() {}"),
            ("made/more.inc", "#[path = \"nested/three.rs\"]\nmod three;"),
            ("outer/more.inc", "mod wrong;"),
            ("outer/nested/three.rs", "pub fn f() {}"),
            ("made/nested/three.rs", "pub fn wrong() {}"),
            ("made/checks.inc", "fn f() {}"),
        ] {
            fs::write(source.join(path), text)?;
        }
        let found = modules(&source, &source.join("root.rs"))?;
        let found: Vec<_> = found
            .iter()
            .map(|(file, module)| {
                let file = file.strip_prefix(&source).unwrap().to_str().unwrap();
                (file, module.path.join("::"), module.test)
            })
            .collect();
        let expected = [
            ("made/all.inc", "outer", false),
            ("made/checks.inc", "", true),
            ("made/more.inc", "outer", false),
            ("outer/nested/three.rs", "outer::three", false),
            ("outer/two.rs", "outer::two", false),
            ("root.rs", "", false),
        ];
        assert_eq!(
            found,
            expected.map(|(file, path, test)| (file, path.into(), test))
        );
        Ok(())
    }

    /// The workspace members in `Cargo.toml`, with the targets that Cargo finds in each.
    /// The tester has the sources but no Cargo.
    fn workspace_packages(source: &Path) -> Result<Metadata> {
        let files = |dir: PathBuf| -> Result<Vec<PathBuf>> {
            if !dir.is_dir() {
                return Ok(Vec::new());
            }
            let entries = fs::read_dir(dir)?.collect::<std::io::Result<Vec<_>>>()?;
            Ok(entries.into_iter().map(|entry| entry.path()).collect())
        };
        let root: toml::Value = toml::from_str(&fs::read_to_string(source.join("Cargo.toml"))?)?;
        let mut dirs = Vec::new();
        for member in root["workspace"]["members"].as_array().unwrap() {
            let member = member.as_str().unwrap();
            if let Some(prefix) = member.strip_suffix("/*") {
                dirs.extend(files(source.join(prefix))?);
            } else {
                dirs.push(source.join(member));
            }
        }
        let mut packages = Vec::new();
        for dir in dirs {
            let manifest_path = dir.join("Cargo.toml");
            if !manifest_path.is_file() {
                continue;
            }
            let manifest: toml::Value = toml::from_str(&fs::read_to_string(&manifest_path)?)?;
            let package = manifest["package"]["name"].as_str().unwrap();
            let mut roots = BTreeMap::new();
            let lib = manifest.get("lib");
            let lib_path = lib
                .and_then(|table| table.get("path"))
                .and_then(toml::Value::as_str)
                .unwrap_or("src/lib.rs");
            let lib_name = lib
                .and_then(|table| table.get("name"))
                .and_then(toml::Value::as_str)
                .unwrap_or(package);
            let lib_test = lib
                .and_then(|table| table.get("test"))
                .and_then(toml::Value::as_bool)
                .unwrap_or(true);
            roots.insert(dir.join(lib_path), ("lib", lib_name.to_owned(), lib_test));
            roots.insert(dir.join("src/main.rs"), ("bin", package.to_owned(), true));
            for (kind, place, default_test) in [
                ("bin", "src/bin", true),
                ("test", "tests", true),
                ("bench", "benches", true),
                ("example", "examples", false),
            ] {
                for path in files(dir.join(place))? {
                    let name = path.file_stem().unwrap().to_str().unwrap().to_owned();
                    let root = if path.is_dir() {
                        path.join("main.rs")
                    } else {
                        path
                    };
                    if root.extension().is_some_and(|end| end == "rs") {
                        roots.insert(root, (kind, name, default_test));
                    }
                }
                let listed = manifest.get(kind).and_then(toml::Value::as_array);
                for target in listed.into_iter().flatten() {
                    let text = |key: &str| target.get(key).and_then(toml::Value::as_str);
                    let Some(name) = text("name") else {
                        continue;
                    };
                    let root = if let Some(path) = text("path") {
                        dir.join(path)
                    } else {
                        let flat = dir.join(place).join(format!("{name}.rs"));
                        let nested = dir.join(place).join(name).join("main.rs");
                        if flat.is_file() {
                            flat
                        } else if nested.is_file() {
                            nested
                        } else if kind == "bin" {
                            dir.join("src/main.rs")
                        } else {
                            flat
                        }
                    };
                    let harness = target
                        .get("harness")
                        .and_then(toml::Value::as_bool)
                        .unwrap_or(true);
                    let fallback = if kind == "bench" {
                        harness
                    } else {
                        default_test
                    };
                    let test = target
                        .get("test")
                        .and_then(toml::Value::as_bool)
                        .unwrap_or(fallback);
                    roots.insert(root, (kind, name.to_owned(), test));
                }
            }
            let targets = roots
                .into_iter()
                .filter(|(path, _)| path.is_file())
                .map(|(src_path, (kind, name, test))| Target {
                    name,
                    kind: vec![kind.into()],
                    test,
                    src_path,
                })
                .collect();
            packages.push(Package {
                name: package.into(),
                manifest_path,
                targets,
            });
        }
        Ok(Metadata { packages })
    }

    /// #5959: one program whose modules cannot be followed makes each Rust edit link the
    /// whole workspace. So every tested root across all workspace members can be, and an
    /// edit of the lexer links one.
    #[test]
    fn an_edit_of_the_lexer_links_its_own_tests_alone() -> Result<()> {
        let source = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
            .join("../..")
            .canonicalize()?;
        let workspace = workspace_packages(&source)?;
        let roots = workspace
            .packages
            .iter()
            .flat_map(|package| &package.targets)
            .filter(|target| target.test);
        let unknown: Vec<_> = roots
            .clone()
            .filter_map(|target| {
                Some((&target.src_path, modules(&source, &target.src_path).err()?))
            })
            .collect();
        assert!(unknown.is_empty(), "{unknown:#?}");
        // Cover included generated graphs and runtime bench/example targets with `test = true`.
        for name in ["printed_once", "listed_enums", "table", "pair", "trial"] {
            assert!(roots.clone().any(|target| target.name == name), "{name}");
        }
        let files = changed_sources(&source, "crates/hgl_lexer/src/lib.rs\0")?;
        let plan = workspace.select(&source, &files, BTreeSet::new(), |_| Ok(true))?;
        assert_eq!(
            plan.expected,
            BTreeSet::from(["hgl_lexer-lib-hgl_lexer".into()])
        );
        println!("{} of {} programs", plan.expected.len(), roots.count());
        Ok(())
    }

    #[test]
    fn production_edits_need_a_harness_only_for_possible_tests() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().canonicalize()?;
        let dir = source.join("crates/sample");
        fs::create_dir_all(dir.join("src"))?;
        let file = dir.join("src/lib.rs");
        let workspace = library(&dir, &[]);
        // Without the tests of the changed crate (#5287).
        for (text, needed) in [
            ("//! A comment.\npub fn f() {}", false),
            ("#[cfg(test)] mod tests { #[test] fn f() {} }", true),
            ("generate_tests!();", true),
            ("#[custom] fn f() {}", true),
        ] {
            fs::write(&file, text)?;
            let files = changed_sources(&source, "crates/sample/src/lib.rs")?;
            for (crate_tests, needed) in [(false, needed), (true, true)] {
                let plan =
                    workspace.select(&source, &files, BTreeSet::new(), |_| Ok(crate_tests))?;
                assert_eq!(
                    plan.expected.contains("sample-lib-sample"),
                    needed,
                    "{text}"
                );
            }
        }
        Ok(())
    }

    /// A package `sample` of one library and these integration programs.
    fn library(dir: &Path, tests: &[&str]) -> Metadata {
        let target = |kind: &str, name: &str, path: String| Target {
            name: name.into(),
            kind: vec![kind.into()],
            test: true,
            src_path: dir.join(path),
        };
        let mut targets = vec![target("lib", "sample", "src/lib.rs".into())];
        targets.extend(
            tests
                .iter()
                .map(|name| target("test", name, format!("tests/{name}.rs"))),
        );
        Metadata {
            packages: vec![Package {
                name: "sample".into(),
                manifest_path: dir.join("Cargo.toml"),
                targets,
            }],
        }
    }

    // #5287: the unit tests near a changed source file, and no others.
    #[test]
    fn a_source_file_without_tests_selects_its_library_alone() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().canonicalize()?;
        let dir = source.join("crates/sample");
        fs::create_dir_all(dir.join("src/values"))?;
        fs::create_dir_all(dir.join("tests"))?;
        for (path, text) in [
            ("src/lib.rs", "mod values;\n#[cfg(test)]\nmod helpers;"),
            ("src/values.rs", "mod calls;"),
            ("src/values/calls.rs", "pub fn f() {}"),
            ("src/helpers.rs", "pub fn help() {}"),
            ("tests/whole.rs", "#[test] fn whole() {}"),
        ] {
            fs::write(dir.join(path), text)?;
        }
        let workspace = library(&dir, &["whole"]);
        for (path, crate_tests, expected) in [
            ("src/values/calls.rs", true, Some("sample-lib-sample")),
            ("src/values/calls.rs", false, None),
            ("src/helpers.rs", true, None),
            ("tests/whole.rs", true, Some("sample-test-whole")),
        ] {
            let files = changed_sources(&source, &format!("crates/sample/{path}"))?;
            let plan = workspace.select(&source, &files, BTreeSet::new(), |_| Ok(crate_tests))?;
            assert_eq!(
                plan.expected,
                BTreeSet::from_iter(expected.map(String::from)),
                "{path}"
            );
        }
        // The change removed the file's only test, or some of its source.
        let files = changed_sources(&source, "crates/sample/src/values/calls.rs")?;
        for (removed, expected) in [("-#[test]\n-fn t() {}\n", 0), ("-fn g() {}\n", 1)] {
            let patch = format!("@@ -2,2 +1,0 @@\n{removed}");
            let plan = workspace.select(&source, &files, BTreeSet::new(), |file| {
                changed::patch_edits_source(&fs::read_to_string(file)?, patch.as_bytes())
            })?;
            assert_eq!(plan.expected.len(), expected, "{removed}");
        }
        let modules = modules(&source, &dir.join("src/lib.rs"))?;
        assert_eq!(
            modules[&dir.join("src/values/calls.rs")].path,
            ["values", "calls"]
        );
        Ok(())
    }

    /// #5601: unit tests that left `src` still run for a change of the source.
    #[test]
    fn a_source_file_selects_the_program_that_holds_its_unit_tests() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().canonicalize()?;
        for (krate, both) in [("hgl_lower", true), ("sample", false)] {
            let dir = source.join("crates").join(krate);
            fs::create_dir_all(dir.join("src"))?;
            fs::create_dir_all(dir.join("tests/lower"))?;
            fs::write(dir.join("src/lib.rs"), "pub fn f() {}")?;
            for program in ["tests/lower/main.rs", "tests/whole.rs"] {
                fs::write(dir.join(program), "#[test] fn whole() {}")?;
            }
            let mut workspace = library(&dir, &["lower/main", "whole"]);
            // The order in which Cargo names the targets does not matter.
            workspace.packages[0].targets.reverse();
            let files = changed_sources(&source, &format!("crates/{krate}/src/lib.rs"))?;
            for source_edited in [true, false] {
                let plan =
                    workspace.select(&source, &files, BTreeSet::new(), |_| Ok(source_edited))?;
                let mut expected = BTreeSet::new();
                if source_edited {
                    expected.insert(format!("{krate}-lib-sample"));
                }
                if source_edited && both {
                    expected.insert(format!("{krate}-test-lower/main"));
                }
                assert_eq!(plan.expected, expected, "{krate} {source_edited}");
            }
        }
        Ok(())
    }

    /// A renamed program would leave the selection without a word.
    #[test]
    fn every_program_of_unit_tests_has_its_source() {
        let root = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../..");
        for (krate, program) in UNIT_PROGRAMS {
            assert!(
                root.join(krate).join(program).is_file(),
                "{krate} {program}"
            );
        }
    }

    /// The tests nearest to a change run first, by the path of its module. So a
    /// module of the program has the path of one of the source, or is below it.
    /// Another name for a nested one would put its tests last (#5601).
    #[test]
    fn a_program_of_unit_tests_names_its_modules_as_the_source_does() -> Result<()> {
        let root = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
            .join("../..")
            .canonicalize()?;
        for (krate, program) in UNIT_PROGRAMS {
            let krate = root.join(krate);
            let places: BTreeSet<_> = modules(&root, &krate.join("src/lib.rs"))?
                .into_values()
                .filter(|module| !module.test)
                .map(|module| module.path)
                .collect();
            for (file, module) in modules(&root, &krate.join(program))? {
                // The root and the shared helpers hold no test.
                let Some(first) = module.path.first().filter(|name| *name != "support") else {
                    continue;
                };
                let parent = &module.path[..module.path.len() - 1];
                assert!(
                    places.contains(&module.path)
                        || (!parent.is_empty() && places.contains(parent)),
                    "{}: no source for {first}",
                    file.display()
                );
            }
        }
        Ok(())
    }

    #[test]
    fn the_lexer_root_declares_modules_but_no_tests() -> Result<()> {
        let source = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
            .join("../..")
            .canonicalize()?;
        let files = changed_sources(&source, "crates/hgl_lexer/src/lib.rs")?;
        assert!(!may_hold_tests(&source, files.first().unwrap())?);
        Ok(())
    }

    #[test]
    fn pin_data_is_known_without_claiming_a_rust_module() -> Result<()> {
        let pins = "crates/hgl_hgraph/ci/unsupported_cases.toml";
        assert!(changed_sources(Path::new("."), pins)?.is_empty());
        assert!(changed_sources(Path::new("."), "crates/hgl_hgraph/ci/other.toml").is_err());
        Ok(())
    }

    #[test]
    fn unrelated_libraries_and_same_named_tests_stay_out() -> Result<()> {
        let package = |name: &str| Package {
            name: name.into(),
            manifest_path: Path::new(name).join("Cargo.toml"),
            targets: [("lib", name), ("test", "shared"), ("test", "other")]
                .into_iter()
                .map(|(kind, name)| Target {
                    name: name.into(),
                    kind: vec![kind.into()],
                    test: true,
                    src_path: PathBuf::new(),
                })
                .collect(),
        };
        let workspace = Metadata {
            packages: vec![package("one"), package("two")],
        };
        let required = BTreeSet::from([
            "one-lib-one".into(),
            "one-test-shared".into(),
            "two-test-other".into(),
        ]);
        let plan = workspace.select(Path::new("."), &BTreeSet::new(), required, |_| Ok(true))?;
        assert_eq!(plan.commands[0], ["-p", "one", "--lib", "--test", "shared"]);
        assert_eq!(plan.commands[1], ["-p", "two", "--test", "other"]);
        Ok(())
    }

    #[test]
    fn uncertain_inputs_require_the_whole_workspace() {
        for path in [
            "Cargo.lock",
            "crates/x/Cargo.toml",
            "crates/x/build.rs",
            "crates/x/tests/missing.rs",
            "unknown",
            "docs/releases/note.md",
        ] {
            assert!(changed_sources(Path::new("."), path).is_err(), "{path}");
        }
        let workspace = Metadata { packages: vec![] };
        let files = BTreeSet::from([PathBuf::from("unclaimed.rs")]);
        assert!(
            workspace
                .select(Path::new("."), &files, BTreeSet::new(), |_| Ok(true))
                .is_err()
        );
    }
}

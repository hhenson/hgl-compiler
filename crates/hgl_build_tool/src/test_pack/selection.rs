//! Select Cargo targets before linking an automatic pull request's pack (#4900).
//! Cargo supplies the roots, including explicit test targets. Follow modules
//! from every root, since a path can name a file in another package.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use serde::Deserialize;
use syn::visit::Visit;

use super::{Result, list_checks};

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

/// Each command holds only the switches for its packages and targets.
pub(super) struct Plan {
    /// Cargo invocations with compatible target switches.
    pub(super) commands: Vec<Vec<String>>,
    /// Archive names to check against Cargo's actual output.
    pub(super) expected: BTreeSet<String>,
}

/// What a pull request's pack holds.
pub(super) struct Choice {
    /// The programs to build, or why it has to be the whole workspace's: the
    /// error names the file that caused it.
    pub(super) programs: Result<Plan>,
    /// The changed packages that have documentation tests.
    pub(super) docs: Vec<String>,
}

/// Choose from what differs between `base` and the checkout, before any links start.
pub(super) fn choose(source: &Path, base: &str) -> Result<Choice> {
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
    let diff = std::str::from_utf8(&diff.stdout)?;
    let metadata = crate::output(Command::new("cargo").args([
        "metadata",
        "--locked",
        "--no-deps",
        "--format-version=1",
    ]))?;
    let workspace: Metadata = serde_json::from_slice(&metadata.stdout)?;
    Ok(Choice {
        programs: workspace.plan(source, base, diff),
        docs: workspace.documented(source, diff)?,
    })
}

/// The programs that the changed files need whatever Rust modules they are.
fn readers(diff: &str) -> BTreeSet<String> {
    let mut programs = BTreeSet::new();
    for name in diff.split_terminator('\0') {
        // STATIC already uses the SDK harness. Keep the fixture consumer
        // independent of that overlap if the list checks move.
        if name.starts_with("crates/hgl_cli/tests/hgraph/fixtures/") {
            programs.insert("hgl_cli-test-hgraph".into());
        }
        programs.extend(list_checks::runtime_programs(name));
    }
    programs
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
            ["crates", _, "src" | "tests", ..] | ["runtime", "rust", ..]
                if name.ends_with(".rs") =>
            {
                let file = source.join(path);
                if file.is_symlink() || !file.is_file() {
                    return Err(format!("cannot place {name}").into());
                }
                files.insert(file.canonicalize()?);
            }
            ["docs", "releases", ..] => return Err(format!("release cut: {name}").into()),
            ["README.md"] | ["docs" | "examples", ..] => {}
            _ if pins.iter().any(|input| match input.strip_suffix("/**") {
                Some(dir) => path.starts_with(dir),
                None => input == name,
            }) => {}
            ["crates", _, "tests", ..] if !name.ends_with(".rs") => {}
            // `readers` gives the programs that take it in (#5379).
            ["runtime", ..] if !list_checks::runtime_programs(name).is_empty() => {}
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
    // A crate of the runtime lies deeper than one of `crates/`.
    let mut folders = relative.iter();
    if folders.find(|dir| *dir == "src" || *dir == "tests") != Some("src".as_ref()) {
        return Ok(true);
    }
    let mut tests = PossibleTests::default();
    let syntax = syn::parse_file(&fs::read_to_string(file)?)
        .map_err(|error| format!("{}: {error}", relative.display()))?;
    tests.visit_file(&syntax);
    Ok(tests.0)
}

/// The first words of a fence whose code rustdoc compiles.
const COMPILED: [&str; 7] = [
    "",
    "compile_fail",
    "ignore",
    "no_run",
    "rust",
    "should_panic",
    "standalone_crate",
];

/// Whether a documentation comment of `text` has a fence with Rust code.
fn holds_doc_test(text: &str) -> bool {
    let mut open = false;
    for line in text.lines().map(str::trim_start) {
        let doc = line.strip_prefix("///");
        let Some(doc) = doc.or_else(|| line.strip_prefix("//!")) else {
            open = false;
            continue;
        };
        let Some(info) = doc.trim_start().strip_prefix("```") else {
            continue;
        };
        let word = info.split([',', ' ']).next().unwrap_or_default();
        if !open && COMPILED.contains(&word) {
            return true;
        }
        open = !open;
    }
    false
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
    /// An error here requests a workspace build.
    fn plan(&self, source: &Path, base: &str, diff: &str) -> Result<Plan> {
        let files = changed_sources(source, diff)?;
        let mut required = list_checks::pack_programs(source, base)?;
        required.extend(readers(diff));
        self.select(source, &files, required)
    }

    /// The packages with documentation tests whose library is changed (#5379).
    fn documented(&self, source: &Path, diff: &str) -> Result<Vec<String>> {
        let changed: Vec<_> = diff
            .split_terminator('\0')
            .map(|name| source.join(name))
            .collect();
        let mut packages = Vec::new();
        for package in &self.packages {
            let dir = package
                .manifest_path
                .parent()
                .ok_or("missing crate directory")?;
            let (src, script) = (dir.join("src"), dir.join("build.rs"));
            let library = package.targets.iter().any(|target| target.kind == ["lib"]);
            let touched = changed.iter().any(|file| {
                file.starts_with(&src) || *file == script || *file == package.manifest_path
            });
            if !library || !touched {
                continue;
            }
            for entry in walkdir::WalkDir::new(&src) {
                let entry = entry?;
                if entry.path().extension().is_some_and(|end| end == "rs")
                    && holds_doc_test(&fs::read_to_string(entry.path())?)
                {
                    packages.push(package.name.clone());
                    break;
                }
            }
        }
        Ok(packages)
    }

    fn select(
        &self,
        source: &Path,
        files: &BTreeSet<PathBuf>,
        mut expected: BTreeSet<String>,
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
            for target in &package.targets {
                let [kind] = target.kind.as_slice() else {
                    return Err("ambiguous Cargo target".into());
                };
                let id = format!("{prefix}-{kind}-{}", target.name);
                let mut selected = needed.remove(&id);
                // Cargo's tests leave these out, and clippy compiles them: a
                // change of one is known and needs no program.
                let untested = !target.test && matches!(kind.as_str(), "bench" | "example");
                if (target.test || untested) && !files.is_empty() {
                    let mut modules = BTreeSet::new();
                    collect(source, &target.src_path, true, &mut modules)?;
                    for path in files.intersection(&modules) {
                        missing.remove(path);
                        selected = selected
                            || target.test && (kind == "test" || may_hold_tests(source, path)?);
                    }
                }
                let switch = match kind.as_str() {
                    "lib" => vec!["--lib".into()],
                    "bin" | "test" | "example" | "bench" => {
                        vec![format!("--{kind}"), target.name.clone()]
                    }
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
        let missing: Vec<_> = missing
            .iter()
            .map(|file| file.strip_prefix(source).unwrap_or(file))
            .collect();
        if !missing.is_empty() || !needed.is_empty() {
            return Err(
                format!("unplaced sources {missing:?} or missing harnesses {needed:?}").into(),
            );
        }
        let commands = groups.into_iter().map(Batch::command).collect();
        Ok(Plan { commands, expected })
    }
}

// Roots, mod.rs and files loaded by #[path] own their containing directory.
// A conventional foo.rs instead looks for children under foo/.
fn collect(
    source: &Path,
    file: &Path,
    owns_dir: bool,
    modules: &mut BTreeSet<PathBuf>,
) -> Result<()> {
    let file = file
        .canonicalize()
        .map_err(|e| format!("{}: {e}", file.display()))?;
    if !file.starts_with(source) || !modules.insert(file.clone()) {
        return Err(format!("ambiguous module {}", file.display()).into());
    }
    let text = fs::read_to_string(&file)?;
    // Skip leaf files without parsing their function bodies.
    static MODULE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\b(mod|include)\b").unwrap());
    if !MODULE.is_match(&text) {
        return Ok(());
    }
    let parent = file.parent().ok_or("missing module parent")?;
    let dir = if owns_dir {
        parent.to_owned()
    } else {
        file.with_extension("")
    };
    // The error of a child names each file from the root to it.
    let named = |error: &dyn std::fmt::Display| {
        let shown = file.strip_prefix(source).unwrap_or(&file);
        format!("{}: {error}", shown.display())
    };
    let syntax = syn::parse_file(&text).map_err(|error| named(&error))?;
    children(source, &syntax.items, &dir, parent, modules).map_err(|error| named(&error).into())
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

fn children(
    source: &Path,
    items: &[syn::Item],
    dir: &Path,
    path_dir: &Path,
    modules: &mut BTreeSet<PathBuf>,
) -> Result<()> {
    for item in items {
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
            continue;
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
        let default = dir.join(name.trim_start_matches("r#"));
        if let Some((_, items)) = &module.content {
            let child = explicit.unwrap_or(default);
            children(source, items, &child, &child, modules)?;
        } else if let Some(path) = explicit {
            collect(source, &path, true, modules)?;
        } else {
            let flat = default.with_extension("rs");
            let nested = default.join("mod.rs");
            match (flat.is_file(), nested.is_file()) {
                (true, false) => collect(source, &flat, false, modules)?,
                (false, true) => collect(source, &nested, true, modules)?,
                _ => return Err(format!("cannot resolve {}", default.display()).into()),
            }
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
            let plan = workspace.select(&source, &files, BTreeSet::new())?;
            assert_eq!(plan.expected, expected);
        }
        let files = changed_sources(
            &source,
            "crates/hgl_analyser/tests/analyser/aggregate_candidates.rs\0",
        )?;
        let plan = workspace.select(&source, &files, BTreeSet::new())?;
        assert_eq!(
            plan.expected,
            BTreeSet::from(["hgl_analyser-test-analyser_calls".into()])
        );
        Ok(())
    }

    /// #5379: a runtime file builds what takes it in, and no other program.
    #[test]
    fn a_runtime_file_selects_the_programs_that_take_it_in() -> Result<()> {
        let source = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
            .join("../..")
            .canonicalize()?;
        let header = "runtime/hgraph/include/hglrt/endpoints.h\0";
        assert!(changed_sources(&source, header)?.is_empty());
        let programs = readers(header);
        assert!(programs.contains("hgl_hgraph-lib-hgl_hgraph"));
        for other in ["hgl_analyser", "hgl_lower", "hgl_rust-", "hgl_value_rules"] {
            assert!(!programs.iter().any(|name| name.starts_with(other)));
        }
        let cases = readers("runtime/hgraph/tests/text_cases.inc\0");
        assert!(cases.contains("hgl_value_rules-lib-hgl_value_rules"));
        assert!(cases.contains("hgl_rust-lib-hgl_rust"));

        // A Rust file is also followed to the targets that have it as a module.
        let engine = source.join("runtime/rust");
        let target = |kind: &str, name: &str, test, path: &str| Target {
            name: name.into(),
            kind: vec![kind.into()],
            test,
            src_path: engine.join(path),
        };
        let workspace = Metadata {
            packages: vec![Package {
                name: "hgl_engine".into(),
                manifest_path: engine.join("Cargo.toml"),
                targets: vec![
                    target("test", "window", true, "tests/window.rs"),
                    target("bench", "table", true, "benches/table.rs"),
                    target("bench", "decisions", false, "benches/decisions.rs"),
                ],
            }],
        };
        for (path, expected) in [
            ("tests/window.rs", Some("rust-test-window")),
            ("benches/table/updates.rs", Some("rust-bench-table")),
            ("benches/decisions/typed.rs", None),
        ] {
            let files = changed_sources(&source, &format!("runtime/rust/{path}\0"))?;
            let plan = workspace.select(&source, &files, BTreeSet::new())?;
            let expected: BTreeSet<_> = expected.into_iter().map(str::to_owned).collect();
            assert_eq!(plan.expected, expected, "{path}");
        }
        Ok(())
    }

    /// #5379: no other change builds documentation tests.
    #[test]
    fn documentation_tests_are_those_of_a_changed_library() -> Result<()> {
        let source = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
            .join("../..")
            .canonicalize()?;
        let package = |name: &str, folder: &str| {
            let dir = source.join(folder);
            Package {
                name: name.into(),
                manifest_path: dir.join("Cargo.toml"),
                targets: vec![Target {
                    name: name.into(),
                    kind: vec!["lib".into()],
                    test: true,
                    src_path: dir.join("src/lib.rs"),
                }],
            }
        };
        let workspace = Metadata {
            packages: vec![
                package("hgl_engine", "runtime/rust"),
                package("hgl_lexer", "crates/hgl_lexer"),
                package("hgl_lower", "crates/hgl_lower"),
            ],
        };
        for (diff, expected) in [
            ("crates/hgl_lexer/src/lexer.rs\0", &["hgl_lexer"][..]),
            ("runtime/rust/Cargo.toml\0", &["hgl_engine"]),
            ("crates/hgl_lower/src/lib.rs\0", &[]),
            (
                "crates/hgl_lexer/tests/corpus.rs\0runtime/rust/net/src/lib.rs\0",
                &[],
            ),
        ] {
            assert_eq!(workspace.documented(&source, diff)?, expected, "{diff}");
        }
        Ok(())
    }

    #[test]
    fn a_fence_of_another_language_is_no_documentation_test() {
        for (text, expected) in [
            ("/// ```\n/// f();\n/// ```", true),
            ("    //! ```compile_fail,E0277\n", true),
            ("/// ```text\n/// a --> b\n/// ```\nfn f() {}", false),
            ("// ```\n", false),
        ] {
            assert_eq!(holds_doc_test(text), expected, "{text}");
        }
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
            r#"std::include!("shared.rs");"#,
            r#"::core::include!("shared.rs");"#,
        ] {
            fs::write(dir.join("indirect.rs"), indirect)?;
            assert!(
                workspace.select(&source, &files, BTreeSet::new()).is_err(),
                "{indirect}"
            );
        }
        Ok(())
    }

    #[test]
    fn production_edits_need_a_harness_only_for_possible_tests() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().canonicalize()?;
        let dir = source.join("crates/sample");
        fs::create_dir_all(dir.join("src"))?;
        let file = dir.join("src/lib.rs");
        let workspace = Metadata {
            packages: vec![Package {
                name: "sample".into(),
                manifest_path: dir.join("Cargo.toml"),
                targets: vec![Target {
                    name: "sample".into(),
                    kind: vec!["lib".into()],
                    test: true,
                    src_path: file.clone(),
                }],
            }],
        };
        for (text, needed) in [
            ("//! A comment.\npub fn f() {}", false),
            ("#[cfg(test)] mod tests { #[test] fn f() {} }", true),
            ("generate_tests!();", true),
            ("#[custom] fn f() {}", true),
        ] {
            fs::write(&file, text)?;
            let files = changed_sources(&source, "crates/sample/src/lib.rs")?;
            let plan = workspace.select(&source, &files, BTreeSet::new())?;
            assert_eq!(
                plan.expected.contains("sample-lib-sample"),
                needed,
                "{text}"
            );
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
        let plan = workspace.select(Path::new("."), &BTreeSet::new(), required)?;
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
            "runtime/new/file.txt",
            "runtime/rust/Cargo.toml",
        ] {
            // The pack's last line gives this error, so it names the file.
            let error = changed_sources(Path::new("."), path).unwrap_err();
            assert!(error.to_string().contains(path), "{path}: {error}");
        }
        let workspace = Metadata { packages: vec![] };
        let files = BTreeSet::from([PathBuf::from("unclaimed.rs")]);
        assert!(
            workspace
                .select(Path::new("."), &files, BTreeSet::new())
                .is_err()
        );
    }
}

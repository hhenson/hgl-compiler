//! #4899: a build step that starts by path starts for each file that it reads.
//!
//! The filters of `recipe.toml` name folders and files. These tests find what
//! the steps compile, embed or run in the sources themselves ([`sources`]), and
//! fail when one of those files is in no pattern of the step. The nightly and
//! release runs start every step.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use regex::Regex;
use toml::Value;
use walkdir::WalkDir;

use super::runtime_readers::{READERS, covers, takes_in};
use crate::test_pack::changed::inputs::{self, Reader};
use crate::test_pack::selection::known_modules;
use crate::workspace::Workspace;

mod sources;

/// The crate whose tests `hgl-rust-cargo` runs.
const DRIVER: &str = "crates/hgl_rust_driver";

/// A tree of files. Each path in and out of it is from its root.
struct Tree(PathBuf);

impl Tree {
    /// This repository, or its packed sources.
    fn repository() -> Self {
        let tool = hgl_test_paths::path!("CARGO_MANIFEST_DIR");
        Self(tool.join("../..").canonicalize().unwrap())
    }

    fn text(&self, path: &str) -> String {
        fs::read_to_string(self.0.join(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
    }

    fn table(&self, path: &str) -> Value {
        toml::from_str(&self.text(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
    }

    fn exists(&self, path: &str) -> bool {
        self.0.join(path).exists()
    }

    fn is_folder(&self, path: &str) -> bool {
        self.0.join(path).is_dir()
    }

    /// The file `path`, or every file below the folder `path`.
    fn files(&self, path: &str) -> Vec<String> {
        WalkDir::new(self.0.join(path))
            .into_iter()
            .map(Result::unwrap)
            .filter(|entry| !entry.file_type().is_dir())
            .map(|entry| {
                let path = entry.path().strip_prefix(&self.0).unwrap();
                path.to_str().unwrap().to_owned()
            })
            .collect()
    }
}

/// What `expression` captures first, at each place in `text`.
fn captures(expression: &str, text: &str) -> Vec<String> {
    let expression = Regex::new(expression).unwrap();
    let found = expression.captures_iter(text);
    found.map(|found| found[1].to_owned()).collect()
}

/// The path that `name` has from the root when it is read in `folder`, or
/// `None` if it leaves the tree or is the root itself.
fn resolve(folder: &str, name: &str) -> Option<String> {
    let mut parts = Vec::new();
    for part in Path::new(folder).join(name).components() {
        match part {
            Component::Normal(part) => parts.push(part.to_str()?.to_owned()),
            Component::ParentDir => drop(parts.pop()?),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The folder of a file.
fn parent(file: &str) -> &str {
    file.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// The patterns of a filter. `*` stays within one folder, as in the builder,
/// which takes them as Git's `:(top,glob)` does.
struct Filter(Vec<Regex>);

impl Filter {
    fn new(patterns: &Value) -> Self {
        let patterns = patterns.as_array().unwrap().iter();
        let regex = |pattern: &Value| {
            let escaped = regex::escape(pattern.as_str().unwrap());
            let regex = escaped
                .replace(r"\*\*/", "(?:.+/)?")
                .replace(r"\*\*", ".+")
                .replace(r"\*", "[^/]*");
            Regex::new(&format!("^{regex}$")).unwrap()
        };
        Self(patterns.map(regex).collect())
    }

    fn has(&self, path: &str) -> bool {
        self.0.iter().any(|pattern| pattern.is_match(path))
    }

    /// Fail with every one of `inputs` that starts no step of this filter.
    fn covers(&self, name: &str, inputs: &BTreeSet<String>) {
        assert!(!inputs.is_empty());
        let missing: Vec<_> = inputs.iter().filter(|path| !self.has(path)).collect();
        assert!(
            missing.is_empty(),
            "`paths` of {name} lacks what the step reads: {missing:#?}"
        );
    }
}

fn step<'a>(plan: &'a Value, name: &str) -> &'a Value {
    let mut steps = plan["step"].as_array().unwrap().iter();
    steps
        .find(|step| step["name"].as_str() == Some(name))
        .unwrap_or_else(|| panic!("the step {name}"))
}

/// Every path that one of the two files names in a filter or in `inert`. A changed path that is
/// not among them starts every step.
fn known(build: &Value, tests: &Value) -> Filter {
    let steps = [build, tests].map(|plan| plan["step"].as_array().unwrap());
    let filters = steps.into_iter().flatten().filter_map(|s| s.get("paths"));
    let filters = filters.chain([&build["inert"]]).map(Filter::new);
    Filter(filters.flat_map(|filter| filter.0).collect())
}

/// The folders of the workspace's crates that `root` is built from: its own
/// dependencies, optionally its dev-dependencies, and their dependencies.
fn workspace_crates(tree: &Tree, root: &str, include_dev: bool) -> BTreeSet<String> {
    let workspace = tree.table("Cargo.toml");
    let shared = workspace["workspace"]["dependencies"].as_table().unwrap();
    let mut found = BTreeSet::new();
    let mut open = vec![root.to_owned()];
    while let Some(folder) = open.pop() {
        if !found.insert(folder.clone()) {
            continue;
        }
        let manifest = tree.table(&format!("{folder}/Cargo.toml"));
        // A crate also has dependencies for one platform, in tables of their own.
        let platforms = manifest.get("target").and_then(Value::as_table);
        let tables = platforms.into_iter().flat_map(|all| all.values());
        for table in tables.chain([&manifest]) {
            let mut kinds = vec!["dependencies", "build-dependencies"];
            if include_dev && folder == root {
                kinds.push("dev-dependencies");
            }
            for kind in kinds {
                let Some(uses) = table.get(kind).and_then(Value::as_table) else {
                    continue;
                };
                for (name, given) in uses {
                    let own = given.get("path").and_then(Value::as_str);
                    let of_workspace = || shared.get(name)?.get("path")?.as_str();
                    let used = match own {
                        Some(path) => resolve(&folder, path),
                        None => of_workspace().and_then(|path| resolve("", path)),
                    };
                    open.extend(used);
                }
            }
        }
    }
    found
}

/// The folders of the workspace's crates that the driver's tests are built
/// from: its own dependencies, those for its tests too, and theirs.
fn driver_crates(tree: &Tree) -> BTreeSet<String> {
    workspace_crates(tree, DRIVER, true)
}

/// The build scripts of a crate: those that its manifest names, or `build.rs`.
fn build_scripts(tree: &Tree, folder: &str, manifest: &Value) -> Vec<String> {
    let names = match manifest["package"].get("build") {
        Some(Value::Boolean(false)) => Vec::new(),
        Some(Value::String(name)) => vec![name.as_str()],
        Some(Value::Array(names)) => names.iter().map(|name| name.as_str().unwrap()).collect(),
        _ if tree.exists(&format!("{folder}/build.rs")) => vec!["build.rs"],
        _ => Vec::new(),
    };
    let names = names.into_iter();
    names.map(|name| resolve(folder, name).unwrap()).collect()
}

/// What Cargo reads for the library of the crate in `folder`. With `tests`, for
/// its unit tests, and what they read when they run.
fn crate_inputs(tree: &Tree, folder: &str, tests: bool) -> BTreeSet<String> {
    let path = format!("{folder}/Cargo.toml");
    let manifest = tree.table(&path);
    let library = manifest.get("lib").and_then(|lib| lib.get("path"));
    let library = library.map_or("src/lib.rs", |path| path.as_str().unwrap());
    let library = resolve(folder, library).unwrap();
    let mut inputs = sources::compiled(tree, folder, &library, tests);
    inputs.insert(path);
    for script in build_scripts(tree, folder, &manifest) {
        inputs.extend(sources::compiled(tree, folder, &script, false));
        inputs.extend(sources::named_by_build_script(tree, folder, &script));
    }
    inputs
}

/// The file that holds the test `test` of `program`, by its name in the pack: a library, a
/// binary or an integration test. None where no module of the program has a plain test of
/// that name, as one that is ignored.
fn file_of_test(tree: &Tree, program: &str, test: &str) -> Option<String> {
    let (krate, target) = program.split_once('-').unwrap();
    let (kind, target) = target.split_once('-').unwrap();
    let krate = match krate {
        "rust" => "runtime/rust".to_owned(),
        "io" => "runtime/rust/io".to_owned(),
        _ => format!("crates/{krate}"),
    };
    let root = match kind {
        "lib" => format!("{krate}/src/lib.rs"),
        "bin" => format!("{krate}/src/main.rs"),
        _ => {
            let manifest = tree.table(&format!("{krate}/Cargo.toml"));
            let tests = manifest.get("test").and_then(Value::as_array);
            let given = tests.into_iter().flatten().find_map(|test| {
                let named = test.get("name")?.as_str()? == target;
                named.then(|| test.get("path")?.as_str())?
            });
            let file = format!("{krate}/tests/{target}.rs");
            match given {
                Some(path) => resolve(&krate, path)?,
                None if tree.exists(&file) => file,
                None => format!("{krate}/tests/{target}/main.rs"),
            }
        }
    };
    let (module, name) = test.rsplit_once("::").unwrap_or(("", test));
    let module: Vec<_> = module.split("::").filter(|part| !part.is_empty()).collect();
    // A module written out in its parent's file has no file of its own: follow the
    // remaining segments through its inline `mod` items.
    let files = known_modules(&tree.0, &tree.0.join(root)).files;
    files.iter().find_map(|(path, found)| {
        let prefix: Vec<_> = found.path.iter().map(String::as_str).collect();
        let tail = module.strip_prefix(prefix.as_slice())?;
        let file = path.strip_prefix(&tree.0).unwrap().to_str().unwrap();
        let syntax = syn::parse_file(&tree.text(file)).ok()?;
        has_plain_test(&syntax.items, tail, name).then(|| file.to_owned())
    })
}

/// Whether `items` holds a plain `#[test]` function at inline module path `tail` with `name`.
fn has_plain_test(items: &[syn::Item], tail: &[&str], name: &str) -> bool {
    match tail.split_first() {
        Some((first, rest)) => items.iter().any(|item| {
            matches!(
                item,
                syn::Item::Mod(module)
                    if module.ident == first
                        && module
                            .content
                            .as_ref()
                            .is_some_and(|(_, inner)| has_plain_test(inner, rest, name))
            )
        }),
        None => items.iter().any(|item| {
            matches!(
                item,
                syn::Item::Fn(function)
                    if function.sig.ident == name && is_plain_test(&function.attrs)
            )
        }),
    }
}

/// Whether `attrs` marks a test that runs without `--include-ignored`.
fn is_plain_test(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| attr.path().is_ident("test"))
        && !attrs.iter().any(|attr| meta_ignores(&attr.meta))
}

/// Whether `meta` is `ignore` or a `cfg_attr` whose attributes include one.
fn meta_ignores(meta: &syn::Meta) -> bool {
    if meta.path().is_ident("ignore") {
        return true;
    }
    if meta.path().is_ident("cfg_attr")
        && let syn::Meta::List(list) = meta
        && let Ok(args) = list.parse_args_with(
            syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
        )
    {
        // The first entry of `cfg_attr` is its predicate; the rest are attributes.
        return args.iter().skip(1).any(meta_ignores);
    }
    false
}

/// #5637: each test in `inputs::READERS` is there and needs no Cargo, and `test-changed`
/// starts for each file that it reads, and for each program that a test embeds (#5927).
#[test]
fn the_changed_tests_start_for_each_file_they_read() {
    let tree = Tree::repository();
    let mut inputs = BTreeSet::new();
    for Reader {
        program,
        test,
        inputs: read,
    } in inputs::READERS
    {
        let file = file_of_test(&tree, program, test);
        assert!(file.is_some(), "{program} has no plain test {test}");
        for path in *read {
            let files = tree.files(path.trim_end_matches('/'));
            assert!(!files.is_empty(), "{path}");
            inputs.extend(files);
        }
    }
    let embeds =
        Regex::new(r#"\b(include_str|include_bytes|fixture)!\(\s*"([^"]+\.hgl)""#).unwrap();
    for file in tree.files("crates") {
        if !file.ends_with(".rs") {
            continue;
        }
        for found in embeds.captures_iter(&tree.text(&file)) {
            let folder = if &found[1] == "fixture" {
                ""
            } else {
                parent(&file)
            };
            // A change of the pinned submodules is planned by their own checks. A text
            // within a test can name a file that is not there.
            let path = resolve(folder, &found[2]);
            inputs.extend(path.filter(|path| !path.starts_with("spec/") && tree.exists(path)));
        }
    }
    assert!(inputs.contains("docs/cheat-sheet/language.hgl"));
    let plan = tree.table("tests.toml");
    let filter = Filter::new(&step(&plan, "test-changed")["paths"]);
    filter.covers("test-changed", &inputs);
}

/// #5927: a test is found by its name in any program of its crate, and in a `mod.rs`.
#[test]
fn a_reader_is_found_in_each_kind_of_program() {
    let tree = Tree::repository();
    let (rust, lower, tool) = (
        "hgl_rust-lib-hgl_rust",
        "hgl_lower-test-lower",
        "hgl_build_tool-bin-hgl_build_tool",
    );
    for (program, test, file) in [
        (
            rust,
            "tests::the_golden_is_what_is_written_but_for_its_nodes",
            Some("crates/hgl_rust/src/tests/mod.rs"),
        ),
        (
            rust,
            "tests::renamed::the_golden_is_what_is_written_but_for_its_nodes",
            None,
        ),
        (
            rust,
            "tests::graph_code::the_program_that_cargo_runs_is_written_whole",
            Some("crates/hgl_rust/src/tests/graph_code.rs"),
        ),
        (
            lower,
            "services::plans::the_plan_of_wire",
            Some("crates/hgl_lower/tests/lower/services/plans.rs"),
        ),
        (lower, "services::renamed::the_plan_of_wire", None),
        (
            "hgl_cli-test-hgl_rust",
            "a_test_is_not_run_past_a_limit_of_the_command",
            Some("crates/hgl_cli/tests/hgl_rust.rs"),
        ),
        (
            tool,
            "test_pack::changed::inputs::tests::a_changed_file_names_the_tests_that_read_it",
            Some("crates/hgl_build_tool/src/test_pack/changed/inputs.rs"),
        ),
        (
            tool,
            "test_pack::changed::inputs::other::a_changed_file_names_the_tests_that_read_it",
            None,
        ),
        (
            "rust-lib-hgl_engine",
            "memory::tests::unsafe_stays_in_memory_and_stored",
            Some("runtime/rust/src/memory/tests.rs"),
        ),
        (
            "io-lib-hgl_io",
            "unsafe_stays_in_kernel",
            Some("runtime/rust/io/src/lib.rs"),
        ),
        (
            "hgl_rust_driver-lib-hgl_rust_driver",
            "tests::generated::record_fixtures_match_hgraph",
            None,
        ),
        (
            "hgl_cli-test-documents",
            "hgl_test_accepts_the_sources_of_every_document",
            None,
        ),
    ] {
        assert_eq!(
            file_of_test(&tree, program, test).as_deref(),
            file,
            "{test}"
        );
    }

    let sample = syn::parse_file(
        r#"
        #[test]
        #[should_panic]
        fn panicking() {}

        #[ignore = "slow"]
        #[test]
        fn ignored_above() {}

        #[cfg_attr(not(feature = "nightly"), ignore = "nightly")]
        #[test]
        fn cfg_ignored_above() {}

        mod inner {
            #[test]
            fn nested() {}
        }
        "#,
    )
    .unwrap();
    assert!(has_plain_test(&sample.items, &[], "panicking"));
    assert!(!has_plain_test(&sample.items, &[], "ignored_above"));
    assert!(!has_plain_test(&sample.items, &[], "cfg_ignored_above"));
    assert!(has_plain_test(&sample.items, &["inner"], "nested"));
    assert!(!has_plain_test(&sample.items, &["other"], "nested"));
    assert!(!has_plain_test(&sample.items, &[], "nested"));
}

#[test]
fn the_rust_driver_step_starts_for_each_file_it_reads() {
    let tree = Tree::repository();
    let crates = driver_crates(&tree);
    assert!(crates.contains("crates/hgl_rust"), "{crates:?}");
    let mut inputs = BTreeSet::new();
    for folder in &crates {
        inputs.extend(crate_inputs(&tree, folder, folder == DRIVER));
    }
    let plan = tree.table("recipe.toml");
    let driver = step(&plan, "hgl-rust-cargo");
    inputs.extend(named_by_command(&tree, driver["run"].as_str().unwrap()));
    // One of each kind, so that a search that finds nothing fails.
    for known in [
        "crates/hgl_cli/tests/hgraph/fixtures/values/demo.compound_null_tests.hgl",
        "crates/hgl_lower/src/lib.rs",
        "crates/hgl_rust/build.rs",
        "crates/hgl_rust_driver/src/tests/packs.rs",
        "crates/hgl_rust_driver/tests/goldens/desk.hgl",
        "examples/pricing/pricing.hgl",
        "runtime/hgraph/tests/tenor_cases.inc",
        "runtime/rust/alloc_count/src/lib.rs",
        "runtime/rust/ci/passing_cases.toml",
        "runtime/rust/src/lib.rs",
        "runtime/rust/test_host/src/lib.rs",
        "runtime/rust/tests/common/mod.rs",
        "rust-toolchain.toml",
        "scripts/pack/run-rust-driver-tests",
        "spec/hgl_core/hgl/core/core.hgl",
    ] {
        assert!(inputs.contains(known), "{known} was not found as an input");
    }
    // Nor does it take more than the step reads.
    for other in [
        "crates/hgl_analyser/src/tests/mod.rs",
        "crates/hgl_program/src/body/goldens/types.hgl",
        "examples/pricing/README.md",
    ] {
        assert!(!inputs.contains(other), "{other} was found as an input");
    }
    Filter::new(&driver["paths"]).covers("hgl-rust-cargo", &inputs);

    // #5593: the step runs the program of `test-programs`, which each of its builds has.
    let programs = step(&plan, "test-programs");
    assert_eq!(driver.get("on"), programs.get("on"));
    assert!(programs.get("paths").is_none(), "test-programs has `paths`");
    let needs = driver["needs"].as_array().unwrap();
    let needed = needs
        .iter()
        .any(|n| n.as_str() == Some("step:test-programs"));
    assert!(needed, "{needs:?}");
}

/// #3003: `engine-miri` runs on Linux only, for every input of `hgl_engine` and its workspace
/// dependencies, and leaves out unrelated crates and documents.
#[test]
fn the_engine_miri_step_starts_for_each_file_it_reads() {
    let tree = Tree::repository();
    let pin = tree.text("runtime/rust/miri-nightly");
    let lines: Vec<_> = pin.lines().collect();
    assert_eq!(lines.len(), 1, "miri-nightly holds one line: {pin:?}");
    assert!(
        lines[0].starts_with("nightly-"),
        "miri-nightly names a nightly: {:?}",
        lines[0]
    );

    let plan = tree.table("recipe.toml");
    let miri = step(&plan, "engine-miri");
    assert_eq!(
        miri["platforms"].as_array().unwrap(),
        &[Value::from("linux")]
    );

    let crates = workspace_crates(&tree, "runtime/rust", true);
    assert!(crates.contains("crates/hgl_value_rules"), "{crates:?}");
    let mut inputs = BTreeSet::from([
        "runtime/rust/miri-nightly".to_owned(),
        "runtime/rust/tests/baseline/keys.hgl".to_owned(),
        "runtime/hgraph/tests/value_cases.inc".to_owned(),
    ]);
    for folder in &crates {
        inputs.extend(crate_inputs(&tree, folder, folder == "runtime/rust"));
    }
    inputs.extend(sources::compiled(
        &tree,
        "runtime/rust",
        "runtime/rust/benches/table.rs",
        true,
    ));
    for path in plan["inert"].as_array().unwrap() {
        let path = path.as_str().unwrap();
        if path.starts_with("runtime/rust/") {
            inputs.insert(path.to_owned());
        }
    }
    let filter = Filter::new(&miri["paths"]);
    filter.covers("engine-miri", &inputs);

    for other in [
        "crates/hgl_lexer/src/lib.rs",
        "docs/rules.md",
        "runtime/hgraph/src/made.cpp",
        "runtime/rust/io/src/lib.rs",
        "runtime/rust/net/src/lib.rs",
    ] {
        assert!(!filter.has(other), "engine-miri should not match {other}");
    }
}

/// #5510: before it lands, a change of the Rust target runs what main runs for it, and one
/// that can alter the C++ is compared with its base. A landing group does neither.
#[test]
fn the_steps_of_a_rust_target_change_match_main() {
    let tree = Tree::repository();
    let plan = tree.table("recipe.toml");
    let (main, cases) = (step(&plan, "hgl-rust-cargo"), step(&plan, "pr-rust-cases"));
    let compare = step(&plan, "pr-compare-emit");
    let main_on = ["main", "nightly", "release", "workflow-dispatch"].map(Value::from);
    assert_eq!(main["on"], Value::Array(main_on.to_vec()));
    let (main, own) = (main.as_table().unwrap(), cases.as_table().unwrap());
    assert!(main.keys().eq(own.keys()));
    for (key, value) in main {
        if !["name", "on", "paths", "env", "run", "needs"].contains(&key.as_str()) {
            assert_eq!(value, &own[key], "{key}");
        }
    }
    for (name, value) in main["env"].as_table().unwrap() {
        assert_eq!(value, &own["env"][name], "{name}");
    }
    // Main runs the packed program and this step builds its own. Each runs every ignored test of
    // the driver's library with the same jobs, and here the filters follow.
    let packed = tree.text("scripts/pack/run-rust-driver-tests");
    let run = own["run"].as_str().unwrap();
    assert!(packed.contains("/hgl_rust_driver-lib-hgl_rust_driver\n"));
    assert!(run.contains("\nset -- --locked --offline -p hgl_rust_driver --lib "));
    let jobs = "CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=$jobs";
    for line in ["jobs=${CARGO_BUILD_JOBS:-1}", "cargo fetch --locked"] {
        for commands in [packed.as_str(), run] {
            assert!(commands.lines().any(|own| own == line), "{line}");
        }
    }
    let last = format!("{jobs} \"$work/$program\" --ignored --skip \"$only\"");
    assert!(packed.lines().any(|line| line == last), "{last}");
    let last = format!("{jobs} cargo test \"$@\" -- --ignored $cases");
    assert_eq!(run.lines().next_back(), Some(last.as_str()));

    // The engine's own tests start no step of these: they reach no case.
    // Nor does one that no filter knows yet need a pattern: it starts every step.
    let engine_tests = inert_engine_tests(&plan);
    let known = known(&plan, &tree.table("tests.toml"));
    assert!(!engine_tests.is_empty());
    for path in &engine_tests {
        assert_eq!(rust_cases(&tree, &[path]), "none\n", "{path}");
    }
    for (step, folders) in [
        (
            cases,
            &[
                "runtime/rust",
                "crates/hgl_rust",
                "crates/hgl_rust_driver",
                "crates/hgl_lower",
            ][..],
        ),
        (compare, &["crates/hgl_lower", "crates/hgl_hgraph"]),
    ] {
        let name = step["name"].as_str().unwrap();
        assert_eq!(
            step["on"],
            Value::Array(vec![crate::pr_steps::OCCASION.into()])
        );
        let run = step["run"].as_str().unwrap();
        assert!(run.starts_with(&format!("set -eu\nif {}; then\n", crate::pr_steps::GROUP)));
        let files = folders.iter().flat_map(|folder| tree.files(folder));
        // #3003: the pin of Miri's nightly reaches no case either.
        let files = files.filter(|path| {
            known.has(path) && !engine_tests.contains(path) && path != "runtime/rust/miri-nightly"
        });
        Filter::new(&step["paths"]).covers(name, &files.collect());
    }
}

/// The standalone tests of the Rust engine, which `inert` of recipe.toml names one by one.
fn inert_engine_tests(build: &Value) -> BTreeSet<String> {
    let paths = build["inert"].as_array().unwrap().iter();
    paths
        .filter_map(Value::as_str)
        .filter(|path| path.starts_with("runtime/rust/"))
        .map(str::to_owned)
        .collect()
}

/// What `scripts/rust-cases-of-change` prints for these changed paths.
fn rust_cases(tree: &Tree, paths: &[&str]) -> String {
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    let mut script = Command::new("/bin/sh")
        .arg(tree.0.join("scripts/rust-cases-of-change"))
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = script.stdin.take().unwrap();
    writeln!(input, "{}", paths.join("\n")).unwrap();
    drop(input);
    let output = script.wait_with_output().unwrap();
    assert!(output.status.success(), "{paths:?}");
    String::from_utf8(output.stdout).unwrap()
}

/// #5510: a change leaves out a case of the Rust target only where it cannot reach it. What is
/// said to reach none is no input of the step that runs them all.
#[test]
fn a_change_runs_each_rust_case_that_it_can_reach() {
    let tree = Tree::repository();
    let maps = "crates/hgl_rust_driver/src/tests/generated/maps.rs";
    let list = "runtime/rust/ci/passing_cases.toml";
    let engine_test = "runtime/rust/tests/graph/main.rs";
    for (paths, expected) in [
        (&[maps][..], "tests::generated::maps::\n"),
        (
            &[list, maps, list],
            "tests::generated::maps::\ntests::packs::\n",
        ),
        (&[engine_test, list], "tests::packs::\n"),
        (&[engine_test, "docs/architecture.md"], "none\n"),
        // Nothing printed: every case.
        (&[list, "crates/hgl_lower/src/lib.rs"], ""),
        (&["runtime/rust/src/lib.rs", maps], ""),
        (&["crates/hgl_rust_driver/src/tests/generated.rs"], ""),
        (
            &["crates/hgl_rust_driver/src/tests/generated/inventory.rs"],
            "",
        ),
        (
            &["crates/hgl_rust_driver/src/tests/generated/new/part.rs"],
            "",
        ),
        (&["crates/hgl_rust_driver/tests/goldens/maps.hgl"], ""),
        (&["spec/hgl_core"], ""),
        (&["a-new-file"], ""),
        (&[], ""),
    ] {
        assert_eq!(rust_cases(&tree, paths), expected, "{paths:?}");
    }

    let plan = tree.table("recipe.toml");
    let inputs = Filter::new(&step(&plan, "hgl-rust-cargo")["paths"]);
    let folders = ["crates", "docs", "examples", "runtime", "scripts"];
    let files = folders.iter().flat_map(|folder| tree.files(folder));
    // Main's script for the packed program is no input of the step for a single change.
    let inputs: Vec<_> = files
        .filter(|path| inputs.has(path) && path != "scripts/pack/run-rust-driver-tests")
        .collect();
    assert!(inputs.iter().any(|path| path == list));
    // One run for the many that reach every case is no proof for each, so each of a folder that
    // the script names is asked for alone.
    let named = [
        "docs/",
        "scripts/",
        "runtime/rust/benches/",
        "runtime/rust/ci/",
        "runtime/rust/tests/",
    ];
    let tests = [
        "crates/hgl_build_tool/",
        "crates/hgl_rust/",
        "crates/hgl_lower/src/",
    ];
    for path in &inputs {
        if named
            .iter()
            .chain(&tests)
            .any(|folder| path.starts_with(folder))
        {
            assert_ne!(rust_cases(&tree, &[path]), "none\n", "{path}");
        }
    }

    // A module's filter names its tests alone, as long as no other file uses it. Any other path
    // below the folder runs every case.
    let folder = "crates/hgl_rust_driver/src/tests/generated/";
    // A fixture beside the sources is no Rust, and may not even have tokens.
    let mut readers = tree.files("crates/hgl_rust_driver/src");
    readers.retain(|path| path.ends_with(".rs"));
    let mut modules = 0;
    for file in tree.files(folder) {
        let name = file.strip_prefix(folder).unwrap().strip_suffix(".rs");
        let Some(name) = name.filter(|name| !name.contains('/')) else {
            continue;
        };
        if rust_cases(&tree, &[&file]).is_empty() {
            continue;
        }
        modules += 1;
        for reader in readers.iter().filter(|reader| **reader != file) {
            let text = tree.text(reader);
            assert!(!sources::uses_module(&text, name), "{reader} uses {name}");
        }
    }
    assert!(modules > 0);
}

#[test]
fn each_way_to_use_a_module_is_found() {
    for used in [
        "maps::helper();",
        "    let made = maps::helper();",
        "run(maps::helper)",
        "super::maps::helper();",
        "use super::maps;",
        "use super::maps::helper;",
        "use super::{hooks, maps};",
        "use crate::tests::generated::{\n    hooks,\n    maps as other,\n};",
        "use super :: maps as other; other::helper();",
        "use maps as other;",
        "fn test() { super /* here */ ::\n maps :: helper() }",
        "use super as parent; parent::maps::helper();",
        "assert!(r#maps::helper());",
    ] {
        assert!(sources::uses_module(used, "maps"), "{used}");
    }
    for other in [
        "// maps::helper is not used",
        "    /// As `super::maps::helper`.",
        "mod maps;",
        "use super::*;",
        "bitmaps::helper();",
        "use super::hooks; let maps = maps(0);",
        "run(\"maps::a_case\");",
        "text(\"test maps::a_case\")",
        "format!(\"bench.maps::{test}\")",
    ] {
        assert!(!sources::uses_module(other, "maps"), "{other}");
    }
}

/// The commands of the eight runtime steps and of each build step that they
/// need or unpack.
fn runtime_commands(build: &Value, tests: &Value) -> Vec<String> {
    let mut open: Vec<_> = super::runtime_steps(build, tests)
        .into_iter()
        .map(|(_, _, step)| step)
        .collect();
    let mut seen = BTreeSet::new();
    let mut commands = Vec::new();
    while let Some(next) = open.pop() {
        if !seen.insert(next["name"].as_str().unwrap()) {
            continue;
        }
        let run = next["run"].as_str().unwrap();
        // No runtime test needs another test, so each name is a build step's.
        let needs = next.get("needs").and_then(Value::as_array);
        let needs = needs.into_iter().flatten().filter_map(Value::as_str);
        let needed = needs.filter_map(|need| need.strip_prefix("step:"));
        open.extend(needed.map(|name| step(build, name)));
        let unpacked = captures(r"artifacts/([\w-]+)/", run);
        open.extend(unpacked.iter().map(|name| step(build, name)));
        commands.push(run.to_owned());
    }
    commands
}

/// What the commands name of the repository. A folder counts only with its
/// path: `runtime` alone is also a folder of the tester's pack.
fn named_by_command(tree: &Tree, command: &str) -> Vec<String> {
    let words = captures(r"([\w./-]+)", command).into_iter();
    let places = words.filter_map(|word| resolve("", &word));
    places
        .filter(|place| tree.exists(place) && (place.contains('/') || !tree.is_folder(place)))
        .flat_map(|place| tree.files(&place))
        .collect()
}

#[test]
fn the_runtime_steps_start_for_each_file_they_read() {
    let tree = Tree::repository();
    let (build, tests) = (tree.table("recipe.toml"), tree.table("tests.toml"));
    let mut inputs: BTreeSet<_> = ["recipe.toml", "tests.toml", "rust-toolchain.toml"]
        .map(str::to_owned)
        .into();
    for command in runtime_commands(&build, &tests) {
        inputs.extend(named_by_command(&tree, &command));
    }

    // The scripts among them, the one that installs the SDK, and those that
    // these take in from their own folder.
    let named = inputs.iter().filter(|path| path.starts_with("scripts/"));
    let mut open: Vec<_> = named.cloned().collect();
    open.push("scripts/provision-hgraph-sdk.sh".to_owned());
    let mut read = BTreeSet::new();
    while let Some(script) = open.pop() {
        if read.insert(script.clone()) {
            let used = captures(r"\$here/([\w./-]+\.sh)", &tree.text(&script)).into_iter();
            open.extend(used.filter_map(|name| resolve(parent(&script), &name)));
        }
    }
    inputs.extend(read);

    // What CMake reads above its own folder. `HGRAPH_${pin}` is each file with that beginning.
    let top: Vec<_> = fs::read_dir(&tree.0)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    let above = Regex::new(r"/\.\./\.\./([\w./-]+)(\$\{)?").unwrap();
    for file in tree.files("runtime/hgraph") {
        if !file.ends_with(".cmake") && !file.ends_with("CMakeLists.txt") {
            continue;
        }
        for found in above.captures_iter(&tree.text(&file)) {
            if found.get(2).is_some() {
                let pins = top.iter().filter(|name| name.starts_with(&found[1]));
                inputs.extend(pins.cloned());
            } else {
                inputs.insert(found[1].to_owned());
            }
        }
    }

    // The reader of the SDK's stamp, which the script compiles where no build has.
    let reader = "crates/hgl_build_tool/check-sdk-stamp";
    for name in captures(r"\$here/([\w./-]+\.rs)", &tree.text(reader)) {
        let program = resolve(parent(reader), &name).unwrap();
        inputs.extend(sources::compiled(&tree, parent(reader), &program, false));
    }

    for known in [
        "HGRAPH_COMMIT",
        "HGRAPH_SOURCE_TREE",
        "HGRAPH_TAG",
        reader,
        "crates/hgl_stamp_and_path/src/sdk_stamp.rs",
        "runtime/hgraph/CMakeLists.txt",
        "scripts/hgraph-dependencies.sh",
        "scripts/pack/pack-runtime",
        "scripts/pack/with-sdk",
    ] {
        assert!(inputs.contains(known), "{known} was not found as an input");
    }
    for (name, _, step) in super::runtime_steps(&build, &tests) {
        Filter::new(&step["paths"]).covers(&name, &inputs);
    }
}

/// #5141: keep the native gates and their integration step on the same inputs.
#[test]
fn the_native_gates_only_exclude_standalone_rust_tests() {
    let tree = Tree::repository();
    let (build, tests) = (tree.table("recipe.toml"), tree.table("tests.toml"));
    let paths = &step(&tests, "gate-core")["paths"];
    let gate = Filter::new(paths);
    for prefix in ["", "macos-"] {
        for name in ["gate-core", "gate-sdk", "sdk-integration"] {
            let name = format!("{prefix}{name}");
            assert_eq!(&step(&tests, &name)["paths"], paths, "{name}");
        }
        for name in ["sdk-full", "sdk-integration-full", "sdk-sanitize-full"] {
            assert!(
                step(&tests, &format!("{prefix}{name}"))
                    .get("paths")
                    .is_none()
            );
        }
    }
    assert!(step(&tests, "check-lists").get("paths").is_none());
    assert!(
        step(&tests, "macos-core-cases-sanitize")
            .get("paths")
            .is_none()
    );

    let excluded = inert_engine_tests(&build);
    assert!(!excluded.is_empty());
    for path in &excluded {
        assert!(
            path.starts_with("runtime/rust/tests/")
                && !path.starts_with("runtime/rust/tests/baseline/")
                && !path.starts_with("runtime/rust/tests/common/")
                && !path.contains('*'),
            "{path}"
        );
        assert!(tree.exists(path) && !tree.is_folder(path), "{path}");
        assert!(
            !gate.has(path),
            "{path} is both a gate input and an exclusion"
        );
    }
    let known = known(&build, &tests);
    let changed = Filter::new(&step(&tests, "test-changed")["paths"]);
    for path in tree.files("runtime/rust") {
        assert!(
            gate.has(&path)
                || excluded.contains(&path)
                // #3003: pins Miri's nightly toolchain alone, and does not affect native gates.
                || path == "runtime/rust/miri-nightly"
                || !known.has(&path),
            "{path} is known to the planner but does not start the native gates"
        );
        // #5418: an edited test of the engine runs before it lands.
        assert!(
            !path.ends_with(".rs") || changed.has(&path) || !known.has(&path),
            "{path} is known to the planner but does not start `test-changed`"
        );
    }
    for path in [
        "runtime/rust/tests/graph/new_test.rs",
        "unknown-input/new-file",
        ".gitignore",
    ] {
        assert!(!known.has(path), "{path}");
    }

    // The Rust pack embeds what its build script names, including whole folders.
    let carried =
        sources::named_by_build_script(&tree, "crates/hgl_rust", "crates/hgl_rust/build.rs");
    assert!(carried.contains("runtime/rust/tests/common/mod.rs"));
    gate.covers("native gates", &carried);

    // Follow the SDK harness, packed Core verifier and CLI entry point.
    let mut read = BTreeSet::new();
    for (krate, entry, tests) in [
        ("crates/hgl_cli", "tests/hgraph.rs", true),
        ("crates/hgl_cli", "src/main.rs", false),
        ("crates/hgl_build_tool", "src/main.rs", false),
        ("crates/hgl_hgraph", "build.rs", false),
        ("crates/hgl_hgraph_driver", "build.rs", false),
    ] {
        read.extend(sources::cross_tree_inputs(
            &tree,
            krate,
            &format!("{krate}/{entry}"),
            tests,
            "runtime/rust/tests",
        ));
    }
    assert!(read.contains("runtime/rust/tests/baseline/hgraph.txt"));
    for path in read {
        assert!(!excluded.contains(&path), "native pack reads {path}");
    }

    // Shell commands can name a Rust test directory independently of the readers.
    let named = Regex::new(r"runtime/(?:rust|engine)/tests(?:/[\w.-]+)*").unwrap();
    for reader in tree.files("scripts") {
        // It compares the changed paths with these and reads none of them (#5510).
        if reader == "scripts/rust-cases-of-change" {
            continue;
        }
        let Ok(source) = fs::read_to_string(tree.0.join(&reader)) else {
            continue;
        };
        for line in source.lines().map(str::trim_start) {
            if line.starts_with("//") || line.starts_with('#') {
                continue;
            }
            for path in named.find_iter(line) {
                let path = path
                    .as_str()
                    .replacen("runtime/engine/", "runtime/rust/", 1);
                let folder = format!("{path}/");
                assert!(
                    excluded
                        .iter()
                        .all(|excluded| *excluded != path && !excluded.starts_with(&folder)),
                    "{reader} names {path}, which reaches a native gate exclusion"
                );
            }
        }
    }
}

/// A path that no filter knows starts every step, so each of these also has to
/// be known.
#[test]
fn the_filters_leave_out_what_the_steps_cannot_see() {
    let tree = Tree::repository();
    let (build, tests) = (tree.table("recipe.toml"), tree.table("tests.toml"));
    let known = known(&build, &tests);
    let driver = Filter::new(&step(&build, "hgl-rust-cargo")["paths"]);
    let runtime = Filter::new(&step(&build, "runtime-plain")["paths"]);
    for path in ["Cargo.toml", "crates/hgl_cli/Cargo.toml"] {
        assert!(driver.has(path), "hgl-rust-cargo: {path}");
        assert!(!runtime.has(path), "the runtime steps: {path}");
    }
    for path in [
        "crates/hgl_analyser/src/tests/mod.rs",
        "crates/hgl_analyser/src/values/candidates/tests/mod.rs",
        "crates/hgl_analyser/tests/analyser/expected_calls.rs",
        "crates/hgl_hgraph/build.rs",
        "crates/hgl_lower/src/tests/operations.rs",
        "crates/hgl_lower/src/tests/service_bodies.rs",
        "crates/hgl_parser/tests/total.rs",
        "crates/hgl_program/src/body/tests/mod.rs",
        "crates/hgl_rust/src/tests/maps.rs",
        "examples/pricing/README.md",
        "runtime/rust/net/src/lib.rs",
        "runtime/rust/tests/baseline/branches.hgl",
        "runtime/rust/tests/graph/main.rs",
        "scripts/check-doc-browser.mjs",
        "scripts/pack/keep-runtime",
    ] {
        assert!(tree.exists(path), "{path} is gone: name another");
        assert!(known.has(path), "{path}");
        assert!(!driver.has(path), "hgl-rust-cargo: {path}");
        assert!(!runtime.has(path), "the runtime steps: {path}");
    }
    for new in ["crates/hgl_parser/build.rs", "scripts/new-script.sh"] {
        assert!(!known.has(new), "{new}");
    }
}

/// #5379: a changed file that a document's case reads starts the steps that run
/// the case, and the step that they need.
#[test]
fn the_document_steps_start_for_each_file_a_case_reads() {
    let tests = Tree::repository().table("tests.toml");
    let documents = crate::test_pack::DOCUMENTS.iter();
    let read: BTreeSet<_> = documents
        .flat_map(|document| {
            document
                .reads
                .iter()
                // Any file of a folder, also in a folder of its own, filtered by
                // the effective selection predicate (`Document::reads`).
                .flat_map(|file| ["new.hgl", "a/b", "page.md"].map(|new| file.replace("**", new)))
                .filter(move |path| document.reads(path))
        })
        .collect();
    assert!(!read.contains("docs/cheat-sheet/page.md"));
    assert!(read.contains("docs/cheat-sheet/new.hgl"));
    assert!(read.contains("docs/cheat-sheet/a/b"));
    assert!(read.contains("examples/pricing/page.md"));
    for name in [
        "check-changed-fixtures",
        "run-changed-fixtures",
        "macos-run-changed-fixtures",
        "gate-changed-fixtures",
        "macos-gate-changed-fixtures",
    ] {
        let filter = Filter::new(&step(&tests, name)["paths"]);
        filter.covers(name, &read);
        for other in ["README.md", "docs/rules.md", "examples/README.md"] {
            assert!(!filter.has(other), "{name}: {other}");
        }
    }
}

/// The files that the build scripts of these libraries did put into them, by the
/// library's own list and not by what its script names.
fn packed_into_libraries() -> BTreeMap<&'static str, BTreeSet<String>> {
    let hgraph = hgl_hgraph::runtime::FILES.iter();
    // A generated workspace has three of the folders under another name.
    let rust = hgl_rust::runtime::FILES.iter().map(|(path, _)| {
        path.replacen("runtime/engine/", "runtime/rust/", 1)
            .replacen("runtime/test_host/", "runtime/rust/test_host/", 1)
            .replacen("runtime/value_rules/", "crates/hgl_value_rules/", 1)
    });
    BTreeMap::from([
        (
            "hgl_hgraph",
            hgraph
                .map(|(path, _)| format!("runtime/hgraph/{path}"))
                .collect(),
        ),
        ("hgl_rust", rust.collect()),
    ])
}

/// What a library gives of the files that its build script carries: the library,
/// the names of its items and the files. A program that has such a name takes
/// them in, though no source of its own says where they are.
const CARRIED: &[(&str, &[&str], &str)] = &[
    ("hgl_hgraph", &["FILES"], "runtime/**"),
    (
        "hgl_hgraph",
        // Each of these asks the headers what the library declares.
        &[
            "declares_enum",
            "provides",
            "transpile",
            "transpile_entries",
            "transpile_for",
            "transpile_for_debugger",
            "transpile_project",
            "transpile_with_positions",
        ],
        "runtime/hgraph/include/**",
    ),
    ("hgl_rust", &["FILES"], "runtime/**"),
];

/// The files of `runtime/` that each test program of the workspace takes in, by
/// its name in a pack. A Rust file that is only its module is none of them.
fn runtime_reads(tree: &Tree) -> BTreeMap<String, BTreeSet<String>> {
    let workspace = Workspace::of_tree(&tree.0).unwrap();
    let inside = |path: &Path| {
        let path = path.strip_prefix(&tree.0).unwrap();
        path.to_str().unwrap().to_owned()
    };
    let walk = |folder: &str, entry: &str, tests| {
        sources::walk(tree, folder, entry, tests, Some("runtime"))
    };
    let carried = packed_into_libraries();
    for (library, files) in &carried {
        let gone: Vec<_> = files.iter().filter(|file| !tree.exists(file)).collect();
        assert!(
            gone.is_empty(),
            "{library} has files of no source: {gone:?}"
        );
    }
    for package in &workspace.packages {
        if carried.contains_key(package.name.as_str()) {
            continue;
        }
        let folder = inside(package.folder().unwrap());
        let manifest = tree.table(&format!("{folder}/Cargo.toml"));
        for script in build_scripts(tree, &folder, &manifest) {
            let files = walk(&folder, &script, false).reads;
            let files: Vec<_> = files.iter().filter(|f| f.starts_with("runtime/")).collect();
            assert!(
                files.is_empty(),
                "{script} takes in {files:?}: add its library to `packed_into_libraries`"
            );
        }
    }
    // Each source with the names of its code.
    let mut named = BTreeMap::<String, BTreeSet<String>>::new();
    let mut takes = BTreeMap::new();
    for package in &workspace.packages {
        let folder = inside(package.folder().unwrap());
        for target in package.targets.iter().filter(|target| target.test) {
            let found = walk(&folder, &inside(&target.src_path), true);
            let mut reads = found.reads;
            if target.kind == ["lib"] {
                let own = carried.get(package.name.as_str());
                reads.extend(own.into_iter().flatten().cloned());
            }
            reads.extend(given_by_libraries(
                tree,
                &found.modules,
                &carried,
                &mut named,
            ));
            reads.retain(|path| path.starts_with("runtime/"));
            takes.insert(package.program(target).unwrap(), reads);
        }
    }
    takes
}

/// The carried files that a program of these `modules` has from a library. One
/// module can import or wrap what another one calls, so the library and its item
/// count wherever in the program each has its name.
fn given_by_libraries(
    tree: &Tree,
    modules: &BTreeSet<String>,
    carried: &BTreeMap<&str, BTreeSet<String>>,
    named: &mut BTreeMap<String, BTreeSet<String>>,
) -> BTreeSet<String> {
    let mut given = BTreeSet::new();
    let has = |name: &str| {
        modules
            .iter()
            .any(|module| tree.text(module).contains(name))
    };
    // Most programs name no such library: their sources are not lexed.
    if !CARRIED.iter().any(|(library, ..)| has(library)) {
        return given;
    }
    let mut names = BTreeSet::new();
    for module in modules {
        let own = named
            .entry(module.clone())
            .or_insert_with(|| sources::names(tree, module));
        names.extend(own.iter().cloned());
    }
    for (library, items, files) in CARRIED {
        if names.contains(*library) && items.iter().any(|item| names.contains(*item)) {
            let files = carried[library].iter().filter(|path| covers(files, path));
            given.extend(files.cloned());
        }
    }
    given
}

/// #5379: a changed file of `runtime/` builds the programs that take it in, by
/// the list in `runtime_readers.rs`. A file that is missing there would leave its
/// program out of a pull request's pack, and one too many builds it for nothing.
#[test]
fn each_program_that_takes_in_a_runtime_file_is_listed() {
    let tree = Tree::repository();
    let mut takes = runtime_reads(&tree);
    let files = tree.files("runtime");

    // This one joins the folders of a list, which the walk does not follow.
    let corpus = tree.text("crates/hgl_format/tests/corpus.rs");
    assert!(corpus.contains(r#""crates", "runtime"];"#));
    let programs = files.iter().filter(|path| path.ends_with(".hgl"));
    takes.insert(
        "hgl_format-test-corpus".to_owned(),
        programs.cloned().collect(),
    );

    let rows: BTreeMap<_, _> = READERS.iter().copied().collect();
    assert_eq!(rows.len(), READERS.len(), "a program has two rows");
    let unknown: Vec<_> = rows
        .keys()
        .filter(|program| !takes.contains_key(**program))
        .collect();
    assert!(unknown.is_empty(), "no test programs: {unknown:?}");
    let mut wrong = BTreeMap::new();
    for (program, taken) in &takes {
        let patterns = rows.get(program.as_str()).copied().unwrap_or_default();
        let covered = |path: &str| takes_in(patterns, path);
        let missing: Vec<_> = taken.iter().filter(|path| !covered(path)).collect();
        let other: Vec<_> = files
            .iter()
            .filter(|path| covered(path) && !taken.contains(*path))
            .collect();
        let empty: Vec<_> = patterns
            .iter()
            .filter(|pattern| match pattern.strip_prefix('!') {
                Some(path) => !tree.exists(path),
                None => !taken.iter().any(|path| covers(pattern, path)),
            })
            .collect();
        if !(missing.is_empty() && other.is_empty() && empty.is_empty()) {
            wrong.insert(program, (missing, other, empty));
        }
    }
    assert!(
        wrong.is_empty(),
        "READERS in runtime_readers.rs differs from the sources. For each program: the files \
         that it takes in and the list lacks, those that it does not take in, and the patterns \
         of no file: {wrong:#?}"
    );
}

/// #5379: each way in which a program takes in a file, apart from its modules.
#[test]
fn a_module_that_is_also_read_is_found_as_both() {
    let library = r#"
        mod inner;
        mod read;
        const TEXT: &str = include_str!("read.rs");
        const MADE: &str = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../extra/",
            "in.txt",
        ));
        #[test]
        fn opens() {
            for folder in vec![Path::new("shared").to_path_buf()] {}
        }
    "#;
    let (_root, tree) = crate_with(library, "");
    for file in ["inner.rs", "read.rs"] {
        fs::write(tree.0.join("a/src").join(file), "").unwrap();
    }
    let found = sources::walk(&tree, "a", "a/src/lib.rs", true, Some("extra"));
    assert_eq!(
        Vec::from_iter(found.modules),
        ["a/src/inner.rs", "a/src/lib.rs", "a/src/read.rs"]
    );
    assert_eq!(
        Vec::from_iter(found.reads),
        ["a/src/read.rs", "extra/in.txt"]
    );
    let found = sources::walk(&tree, "a", "a/src/lib.rs", true, Some("a"));
    assert!(found.reads.contains("a/shared/part.rs"));
    assert!(!found.reads.contains("a/src/inner.rs"));

    fs::write(
        tree.0.join("a/src/inner.rs"),
        r##"
            use one::{two as r#three}; // four
            fn f() { five!("six", seven::EIGHT) }
        "##,
    )
    .unwrap();
    let names = sources::names(&tree, "a/src/inner.rs");
    for name in ["one", "three", "EIGHT"] {
        assert!(names.contains(name), "{names:?}");
    }
    assert!(!names.contains("four") && !names.contains("six"));
}

/// #5379: a helper in one module can call what another one imports.
#[test]
fn a_library_named_in_another_module_still_gives_its_files() {
    let (_root, tree) = crate_with("mod inner;", "");
    let inner = tree.0.join("a/src/inner.rs");
    let modules = BTreeSet::from(["a/src/lib.rs", "a/src/inner.rs"].map(str::to_owned));
    let header = "runtime/hgraph/include/hglrt/one.h".to_owned();
    let carried = BTreeMap::from([
        ("hgl_hgraph", BTreeSet::from([header.clone()])),
        ("hgl_rust", BTreeSet::new()),
    ]);
    for (library, other, given) in [
        (
            "pub use hgl_hgraph::runtime;",
            "fn f() { runtime::provides(\"x\"); }",
            true,
        ),
        (
            "pub use hgl_hgraph::runtime;",
            "// It provides nothing.",
            false,
        ),
        ("mod inner;", "fn f() { provides(\"x\"); }", false),
    ] {
        fs::write(tree.0.join("a/src/lib.rs"), library).unwrap();
        fs::write(&inner, other).unwrap();
        let found = given_by_libraries(&tree, &modules, &carried, &mut BTreeMap::new());
        assert_eq!(found.contains(&header), given, "{library} {other}");
    }
}

/// A tree with the crate `a`, whose library and build script are as given.
fn crate_with(library: &str, script: &str) -> (tempfile::TempDir, Tree) {
    let root = tempfile::tempdir().unwrap();
    for (path, text) in [
        (
            "a/Cargo.toml",
            "[package]\nname = \"a\"\nbuild = \"make.rs\"\n",
        ),
        ("a/make.rs", script),
        ("a/src/lib.rs", library),
        ("a/src/inner/leaf.rs", ""),
        (
            "a/shared/part.rs",
            "const C: &str = include_str!(\"c.txt\");",
        ),
        ("extra/in.txt", ""),
        ("extra/other.txt", ""),
        ("in.txt", ""),
    ] {
        let path = root.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let tree = Tree(root.path().to_owned());
    (root, tree)
}

#[test]
fn each_way_to_name_an_input_is_found() {
    let library = r##"
        #[path = "../shared/part.rs"]
        mod part;
        mod inner { mod leaf; }
        #[cfg(all(test, unix))]
        mod tests;
        #[cfg(test)]
        mod written_out { const T: &str = include_str!("not_compiled.txt"); }
        const A: &str = include_str! ("a.txt");
        const B: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/data/b.bin"));
        const D: &[&str] = &wrapped![include_str!("d.txt")];
        const E: &[&str] = &wrapped![r#include_str!("e.txt")];
        const F: &str = r#include_str!("f.txt");
        #[cfg_attr(unix, doc = include_str!("g.txt"))]
        const G: &str = hgl_test_paths::fixture!("extra/other.txt");
        const H: &[&str] = &wrapped![fixture!("extra/new.txt")];
        #[doc = include_str!("h.txt")]
        macro_rules! fixture { () => { include_str!("i.txt") }; }
        include!(concat!(env!("OUT_DIR"), "/made.rs"));
    "##;
    // The script reads the joined file, and neither `in.txt` nor all of `extra`.
    let script = r#"
        fn main() {
            let here = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("set"));
            let root = here.join("..");
            println!("{}", root.join("extra").join("in.txt").display());
            let ending = ".rs";
        }
    "#;
    let (_root, tree) = crate_with(library, script);
    let found: Vec<_> = crate_inputs(&tree, "a", false).into_iter().collect();
    assert_eq!(
        found,
        [
            "a/Cargo.toml",
            "a/data/b.bin",
            "a/make.rs",
            "a/shared/c.txt",
            "a/shared/part.rs",
            "a/src/a.txt",
            "a/src/d.txt",
            "a/src/e.txt",
            "a/src/f.txt",
            "a/src/g.txt",
            "a/src/h.txt",
            "a/src/i.txt",
            "a/src/inner/leaf.rs",
            "a/src/lib.rs",
            "extra/in.txt",
            "extra/new.txt",
            "extra/other.txt",
        ]
    );
}

#[test]
fn the_native_reader_follows_external_modules_and_reads() {
    let library = r#"
        #[path = "../../extra/reader.rs"]
        mod reader;
        fn contents() {
            let file = workspace().join("extra").join("in.txt");
            fs::read(file);
            Command::new("sh").args(["-c", "cat extra/command.txt"]);
        }
    "#;
    let (_root, tree) = crate_with(library, "");
    fs::write(tree.0.join("extra/reader.rs"), "").unwrap();
    fs::write(tree.0.join("extra/command.txt"), "").unwrap();
    let found = sources::cross_tree_inputs(&tree, "a", "a/src/lib.rs", false, "extra");
    assert!(found.contains("extra/reader.rs"));
    assert!(found.contains("extra/in.txt"));
    assert!(found.contains("extra/command.txt"));
    assert!(!found.contains("extra/other.txt"));

    fs::create_dir(tree.0.join("extra/nested")).unwrap();
    fs::write(tree.0.join("extra/nested/input.txt"), "").unwrap();
    for (body, reads_child) in [
        (r#"collect(&workspace().join("extra"));"#, true),
        (
            r#"Command::new("sh").args(["-c", "find extra -type f -exec cat {} +"]);"#,
            true,
        ),
        (
            r#"Command::new("sh").args(["-c", "grep extra README.md"]);"#,
            false,
        ),
        (
            r#"Command::new("sh").args(["-c", "grep -r marker extra"]);"#,
            true,
        ),
        (
            r#"Command::new("sh").args(["-c", "grep -r extra README.md"]);"#,
            false,
        ),
        (
            r#"Command::new("sh").args(["-c", "grep -r 'match extra here' README.md"]);"#,
            false,
        ),
        (
            r#"Command::new("sh").args(["-c", "grep -rn marker extra"]);"#,
            true,
        ),
        (
            r#"Command::new("sh").args(["-c", "grep -r marker 2>&1 extra"]);"#,
            true,
        ),
        (
            r#"Command::new("sh").args(["-c", "grep -r marker &>log extra"]);"#,
            true,
        ),
        (
            r#"Command::new("sh").args(["-c", "grep marker README.md & cat extra/nested/input.txt"]);"#,
            true,
        ),
        (
            r#"Command::new("sh").args(["-c", "grep -r -n marker extra"]);"#,
            true,
        ),
        (
            r#"Command::new("sh").args(["-c", "grep -R -e marker extra"]);"#,
            true,
        ),
        (
            r#"Command::new("sh").args(["-c", "grep 'extra/nested/input.txt' README.md;cat extra/nested/input.txt"]);"#,
            true,
        ),
        (
            r#"Command::new("sh").args(["-c", "grep 'marker'; grep -r marker extra"]);"#,
            true,
        ),
        (
            r#"Command::new("sh").args(["-c", "grep --regexp='marker; cat extra/nested/input.txt' README.md"]);"#,
            false,
        ),
        (
            r#"Command::new("sh").args(["-c", "grep -f extra/nested/input.txt README.md"]);"#,
            true,
        ),
        (
            r#"Command::new("sh").args(["-c", "grep -nfextra/nested/input.txt README.md"]);"#,
            true,
        ),
        (
            r#"Command::new("sh").args(["-c", "grep --file extra/nested/input.txt README.md"]);"#,
            true,
        ),
        (
            r#"Command::new("sh").args(["-c", "grep --file=extra/nested/input.txt README.md"]);"#,
            true,
        ),
        (
            r#"Command::new("sh").args(["-c", "grep -eextra/nested/input.txt README.md"]);"#,
            false,
        ),
        (
            r#"Command::new("sh").args(["-c", "find a -name extra"]);"#,
            false,
        ),
        (r#"workspace().join("extra").is_dir();"#, false),
        (r#"fs::metadata(workspace().join("extra"));"#, false),
        (r#"workspace().join("extra");"#, false),
        (
            r#"workspace().join({ fs::read(workspace().join("extra/nested/input.txt")); "out" });"#,
            true,
        ),
        (
            r#"workspace().join({ fs::read(workspace().join("extra/nested/input.txt")); "out" }).is_dir();"#,
            true,
        ),
        (
            r#"let path = workspace().join({ fs::read(workspace().join("extra/nested/input.txt")); "out" });"#,
            true,
        ),
    ] {
        let library = format!("fn contents() {{ {body} }}");
        fs::write(tree.0.join("a/src/lib.rs"), library).unwrap();
        let found = sources::cross_tree_inputs(&tree, "a", "a/src/lib.rs", false, "extra/nested");
        assert_eq!(
            found.contains("extra/nested/input.txt"),
            reads_child,
            "{body}"
        );
        assert!(!found.contains("extra/other.txt"), "{body}");
    }
}

#[test]
fn a_build_input_that_is_not_there_yet_is_found() {
    for read in [
        r#"fs::read(Path::new("../extra").join("new"))"#,
        r#"OpenOptions::new().read(true).open("../extra/new")"#,
        r#"File::options().read(true).open(concat!("../ext", "ra/new"))"#,
        r#"Path::new("../extra/new").exists()"#,
        r#"Path::new("../extra/new").metadata()"#,
        r#"let file = File::open("../extra/new")?; file.metadata()?"#,
        r#"let mut file = File::options().open("../extra/new")?; file.metadata()?"#,
    ] {
        let script = format!("fn main() {{ {read}; }}");
        let (_root, tree) = crate_with("", &script);
        let found = crate_inputs(&tree, "a", false);
        assert!(found.contains("extra/new"), "{read}: {found:?}");
    }
}

/// A path that is known only when the script runs, in each way to make one.
#[test]
fn a_build_input_that_cannot_be_told_is_refused() {
    for made in [
        r#"root.join("extra").join(name)"#,
        r#"root.join(format!("{name}.txt"))"#,
        r#"fs::read(format!("../extra/{name}"))"#,
        r#"OpenOptions::new().read(true).open(name)"#,
        r#"names.map(fs::read_to_string)"#,
        r#"name.read_dir()"#,
        r#"name.metadata()"#,
        r#"fs::read(open("../extra/in.txt"))"#,
        r#"open("../extra/in.txt").metadata()"#,
        r#"let path = files.open("../extra/in.txt"); fs::read(path)"#,
        r#"files.open("../extra/in.txt").metadata()"#,
        r#"Command::new("cat").arg("../extra/in.txt")"#,
        r#"path.push(name)"#,
        r#"println!("{}", root.join(name).display())"#,
        r#"Path::new("../extra/in.txt").with_file_name(name)"#,
    ] {
        let script = format!("fn main() {{ {made}; }}");
        let (_root, tree) = crate_with("", &script);
        let search = std::panic::AssertUnwindSafe(|| crate_inputs(&tree, "a", false));
        assert!(std::panic::catch_unwind(search).is_err(), "{made}");
    }
}

/// A name that a macro adds can lead out of the folder before it, as `../in.txt`
/// does, so neither reader takes that folder for the file.
#[test]
fn a_fixture_that_cannot_be_told_is_refused() {
    for call in [
        r#"fixture!($name)"#,
        r#"fixture!(concat!("extra/", $name))"#,
    ] {
        let library = format!("macro_rules! text {{ ($name:literal) => {{ {call} }}; }}");
        let (_root, tree) = crate_with(&library, "fn main() {}");
        for folder in [None, Some("extra")] {
            let search = std::panic::AssertUnwindSafe(|| match folder {
                None => sources::compiled(&tree, "a", "a/src/lib.rs", false),
                Some(folder) => {
                    sources::cross_tree_inputs(&tree, "a", "a/src/lib.rs", false, folder)
                }
            });
            let refused = std::panic::catch_unwind(search).unwrap_err();
            let said = refused.downcast_ref::<String>().unwrap();
            assert!(said.contains("cannot tell what fixture!"), "{said}");
        }
    }
}

/// The real `fixture!` takes one literal, a crate's own can take more.
#[test]
fn all_that_a_macro_named_fixture_is_given_is_read() {
    let library = r#"
        macro_rules! fixture {
            ($name:literal, $text:expr) => { $text };
            ($name:literal; $text:expr) => { $text };
        }
        const A: &str = fixture!("Cargo.toml", include_str!("data.txt"));
        const B: &[&str] = &wrapped![fixture!("Cargo.toml", include_str!("more.txt"))];
        const C: &str = fixture!("Cargo.toml"; include_str!("last.txt"));
    "#;
    let (_root, tree) = crate_with(library, "fn main() {}");
    for found in [
        sources::compiled(&tree, "a", "a/src/lib.rs", false),
        sources::cross_tree_inputs(&tree, "a", "a/src/lib.rs", false, "extra"),
    ] {
        assert!(found.contains("a/src/data.txt"), "{found:?}");
        assert!(found.contains("a/src/more.txt"), "{found:?}");
        assert!(found.contains("a/src/last.txt"), "{found:?}");
    }
}

/// The name of a fixture is a path, also where it looks like a command.
#[test]
fn the_name_of_a_fixture_is_no_command() {
    let library = r#"const A: &str = fixture!("cat extra/in.txt");"#;
    let (_root, tree) = crate_with(library, "fn main() {}");
    let found = sources::cross_tree_inputs(&tree, "a", "a/src/lib.rs", false, "extra");
    assert!(found.contains("cat extra/in.txt"), "{found:?}");
    assert!(!found.contains("extra/in.txt"), "{found:?}");
}

#[test]
fn a_fixture_inside_a_path_is_found() {
    let base = r#"Path::new(env!("CARGO_MANIFEST_DIR"))"#;
    let fixture = r#"hgl_test_paths::fixture!("extra/name.txt")"#;
    for body in [
        format!("let p = {base}.join({fixture});"),
        format!("fs::read({base}.join({fixture}));"),
        format!("fs::read(&{base}.join({fixture}));"),
        format!("let p = Path::new(env!(\"CARGO_MANIFEST_DIR\", {fixture}));"),
        format!("fs::read(Path::new(env!(\"CARGO_MANIFEST_DIR\", {fixture})).join(\"in.txt\"));"),
    ] {
        let (_root, tree) = crate_with(&format!("fn t() {{ {body} }}"), "fn main() {}");
        for found in [
            sources::compiled(&tree, "a", "a/src/lib.rs", true),
            sources::cross_tree_inputs(&tree, "a", "a/src/lib.rs", true, "extra"),
        ] {
            assert!(found.contains("extra/name.txt"), "{body}: {found:?}");
        }
    }
}

/// The message of an `env!` can embed a file, also in the path of another.
#[test]
fn a_file_in_the_message_of_env_is_found() {
    let library = r#"
        const A: &str = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR", include_str!("message.txt")),
            "/data.txt"
        ));
    "#;
    let (_root, tree) = crate_with(library, "fn main() {}");
    for found in [
        sources::compiled(&tree, "a", "a/src/lib.rs", false),
        sources::cross_tree_inputs(&tree, "a", "a/src/lib.rs", false, "extra"),
    ] {
        assert!(found.contains("a/src/message.txt"), "{found:?}");
        assert!(found.contains("a/data.txt"), "{found:?}");
    }
}

/// What stands after a part that only the program knows lies in no folder that
/// can be told. The part alone counts as all of the folder before it.
#[test]
fn a_path_after_a_part_that_cannot_be_told_is_refused() {
    let base = r#"Path::new(env!("CARGO_MANIFEST_DIR"))"#;
    let found = |folder: Option<&str>, body: &str| {
        let (_root, tree) = crate_with(&format!("fn t() {{ {body} }}"), "fn main() {}");
        fs::create_dir(tree.0.join("a/data")).unwrap();
        fs::write(tree.0.join("a/data/in.txt"), "").unwrap();
        match folder {
            None => sources::compiled(&tree, "a", "a/src/lib.rs", true),
            Some(folder) => sources::cross_tree_inputs(&tree, "a", "a/src/lib.rs", true, folder),
        }
    };
    let all = found(
        None,
        &format!("fs::read({base}.join(\"data\").join(name));"),
    );
    assert!(all.contains("a/data/in.txt"), "{all:?}");
    for body in [
        format!("fs::read({base}.join(name).join(\"in.txt\"));"),
        format!("fs::read({base}.join(name).to_path_buf().join(\"in.txt\"));"),
        format!("let p = {base}.join(name); fs::read(p.join(\"in.txt\"));"),
        format!("let p = {base}.join(fixture!(\"extra/name.txt\")).join(\"in.txt\");"),
        // Of two such parts the first can lead to another folder, and the last name a file there.
        format!("fs::read({base}.join(\"data\").join(dir).join(file));"),
        format!("let p = {base}.join(\"data\").join(dir); fs::read(p.join(&file));"),
        // The part itself can lead to another folder.
        format!(
            "let name = \"../../extra\"; fs::read({base}.join(\"data\").join(name).join(\"in.txt\"));"
        ),
    ] {
        for folder in [None, Some("extra")] {
            let search = std::panic::AssertUnwindSafe(|| found(folder, &body));
            let refused = std::panic::catch_unwind(search).unwrap_err();
            let said = refused.downcast_ref::<String>().unwrap();
            assert!(said.contains("cannot tell which path"), "{body}: {said}");
        }
    }
}

/// Only the rules of the real `fixture!` are passed over, not its attributes.
#[test]
fn the_definition_of_fixture_is_passed_over_in_its_own_file_alone() {
    let rules = r#"
        #[doc = include_str!("api.md")]
        macro_rules! fixture { ($path:literal) => { include_str!($path) }; }
    "#;
    let (_root, tree) = crate_with(rules, "fn main() {}");
    let own = "crates/hgl_test_paths/src/lib.rs";
    fs::create_dir_all(tree.0.join(parent(own))).unwrap();
    fs::write(tree.0.join(own), rules).unwrap();
    let found = sources::compiled(&tree, "crates/hgl_test_paths", own, false);
    assert!(
        found.contains("crates/hgl_test_paths/src/api.md"),
        "{found:?}"
    );

    let other = || sources::compiled(&tree, "a", "a/src/lib.rs", false);
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(other)).is_err());
}

#[test]
#[should_panic(expected = "cannot tell what include_str!")]
fn an_embed_that_cannot_be_read_is_refused() {
    let library = "macro_rules! text { ($name:literal) => { include_str!($name) }; }";
    let (_root, tree) = crate_with(library, "fn main() {}");
    crate_inputs(&tree, "a", false);
}

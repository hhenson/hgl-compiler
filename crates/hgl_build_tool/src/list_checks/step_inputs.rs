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

use super::runtime_readers::{READERS, covers};

mod sources;

/// The crate whose tests `hgl-rust-cargo` builds and runs.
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

/// The folders of the workspace's crates that the driver's tests are built
/// from: its own dependencies, those for its tests too, and theirs.
fn driver_crates(tree: &Tree) -> BTreeSet<String> {
    let workspace = tree.table("Cargo.toml");
    let shared = workspace["workspace"]["dependencies"].as_table().unwrap();
    let mut found = BTreeSet::new();
    let mut open = vec![DRIVER.to_owned()];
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
            if folder == DRIVER {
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

#[test]
fn the_rust_driver_step_starts_for_each_file_it_reads() {
    let tree = Tree::repository();
    let crates = driver_crates(&tree);
    assert!(crates.contains("crates/hgl_rust"), "{crates:?}");
    let mut inputs = BTreeSet::new();
    for folder in &crates {
        inputs.extend(crate_inputs(&tree, folder, folder == DRIVER));
    }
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
    let plan = tree.table("recipe.toml");
    let filter = Filter::new(&step(&plan, "hgl-rust-cargo")["paths"]);
    filter.covers("hgl-rust-cargo", &inputs);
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

    let inert = Filter::new(&build["inert"]);
    let excluded: BTreeSet<_> = build["inert"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .filter(|path| path.starts_with("runtime/rust/"))
        .collect();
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
    let steps = [&build, &tests].map(|plan| plan["step"].as_array().unwrap());
    let filters = steps.into_iter().flatten().filter_map(|s| s.get("paths"));
    let known: Vec<_> = filters.map(Filter::new).collect();
    let is_known = |path: &str| inert.has(path) || known.iter().any(|filter| filter.has(path));
    for path in tree.files("runtime/rust") {
        assert!(
            gate.has(&path) || excluded.contains(path.as_str()) || !is_known(&path),
            "{path} is known to the planner but does not start the native gates"
        );
    }
    for path in [
        "runtime/rust/tests/graph/new_test.rs",
        "unknown-input/new-file",
        ".gitignore",
    ] {
        assert!(!is_known(path), "{path}");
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
        assert!(
            !excluded.contains(path.as_str()),
            "native pack reads {path}"
        );
    }

    // Shell commands can name a Rust test directory independently of the readers.
    let named = Regex::new(r"runtime/(?:rust|engine)/tests(?:/[\w.-]+)*").unwrap();
    for reader in tree.files("scripts") {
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
                    excluded.iter().all(
                        |&excluded| excluded != path.as_str() && !excluded.starts_with(&folder)
                    ),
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
    let steps = [&build, &tests].map(|plan| plan["step"].as_array().unwrap());
    let filters = steps.into_iter().flatten().filter_map(|s| s.get("paths"));
    let known: Vec<_> = filters.chain([&build["inert"]]).map(Filter::new).collect();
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
        assert!(known.iter().any(|filter| filter.has(path)), "{path}");
        assert!(!driver.has(path), "hgl-rust-cargo: {path}");
        assert!(!runtime.has(path), "the runtime steps: {path}");
    }
    for new in ["crates/hgl_parser/build.rs", "scripts/new-script.sh"] {
        assert!(!known.iter().any(|filter| filter.has(new)), "{new}");
    }
}

/// The folders of the workspace's crates.
fn members(tree: &Tree) -> Vec<String> {
    let workspace = tree.table("Cargo.toml");
    let members = workspace["workspace"]["members"].as_array().unwrap();
    let mut folders = Vec::new();
    for member in members.iter().map(|member| member.as_str().unwrap()) {
        let Some(parent) = member.strip_suffix("/*") else {
            folders.push(member.to_owned());
            continue;
        };
        for entry in fs::read_dir(tree.0.join(parent)).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            folders.push(format!("{parent}/{name}"));
        }
    }
    folders.retain(|folder| tree.exists(&format!("{folder}/Cargo.toml")));
    folders
}

/// The test programs that Cargo builds of the crate in `folder`, each by its
/// name in a pack, with the file that it starts from.
fn test_programs(tree: &Tree, folder: &str) -> BTreeMap<String, String> {
    let manifest = tree.table(&format!("{folder}/Cargo.toml"));
    let package = manifest["package"]["name"].as_str().unwrap();
    let prefix = folder.rsplit('/').next().unwrap();
    let mut programs = BTreeMap::new();
    let library = format!("{folder}/src/lib.rs");
    if tree.exists(&library) {
        programs.insert(format!("{prefix}-lib-{package}"), library);
    }
    // The kinds, where Cargo looks for each, and whether it tests one unasked.
    for (kind, place, tested) in [
        ("bin", "src/bin", true),
        ("test", "tests", true),
        ("example", "examples", false),
        ("bench", "benches", false),
    ] {
        let mut found = BTreeMap::new();
        let main = format!("{folder}/src/main.rs");
        if kind == "bin" && tree.exists(&main) {
            found.insert(package.to_owned(), main);
        }
        let place = format!("{folder}/{place}");
        for entry in fs::read_dir(tree.0.join(&place)).into_iter().flatten() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            let main = format!("{place}/{name}/main.rs");
            if let Some(stem) = name.strip_suffix(".rs") {
                found.insert(stem.to_owned(), format!("{place}/{name}"));
            } else if tree.exists(&main) {
                found.insert(name, main);
            }
        }
        let given = manifest.get(kind).and_then(Value::as_array);
        let mut asked = BTreeMap::new();
        for target in given.into_iter().flatten() {
            let name = target["name"].as_str().unwrap();
            if let Some(path) = target.get("path").and_then(Value::as_str) {
                let path = resolve(folder, path).unwrap();
                found.retain(|_, entry| *entry != path);
                found.insert(name.to_owned(), path);
            }
            asked.insert(name, target.get("test").and_then(Value::as_bool));
        }
        for (name, entry) in found {
            if asked
                .get(name.as_str())
                .copied()
                .flatten()
                .unwrap_or(tested)
            {
                programs.insert(format!("{prefix}-{kind}-{name}"), entry);
            }
        }
    }
    programs
}

/// Whether a source of the crate in `folder` names a place in the runtime.
fn names_the_runtime(tree: &Tree, folder: &str) -> bool {
    let place = Regex::new(r#"runtime/(hgraph|rust)\b|join\("runtime"\)"#).unwrap();
    let sources = tree.files(folder).into_iter();
    let mut sources = sources.filter(|path| path.ends_with(".rs"));
    sources.any(|path| {
        let text = tree.text(&path);
        let mut code = text.lines().map(str::trim_start);
        code.any(|line| !line.starts_with("//") && place.is_match(line))
    })
}

/// #5379: a changed file of `runtime/` builds the programs that take it in, by
/// the list in `runtime_readers.rs`. A program that is missing there would be
/// left out of a pull request's pack, and a row too many builds one for nothing.
#[test]
fn each_program_that_takes_in_a_runtime_file_is_listed() {
    let tree = Tree::repository();
    let mut takes = BTreeMap::<String, BTreeSet<String>>::new();
    for folder in members(&tree) {
        // A crate of the runtime can name its own files without that folder.
        let own = folder.starts_with("runtime/");
        if !own && !names_the_runtime(&tree, &folder) {
            continue;
        }
        let manifest = tree.table(&format!("{folder}/Cargo.toml"));
        for (program, entry) in test_programs(&tree, &folder) {
            let read = |entry: &str, tests| {
                sources::cross_tree_inputs(&tree, &folder, entry, tests, "runtime")
            };
            let mut taken = read(&entry, true);
            if program.contains("-lib-") {
                for script in build_scripts(&tree, &folder, &manifest) {
                    taken.extend(read(&script, false));
                }
            }
            // The selection finds a runtime crate's own Rust files by their modules.
            let inside = format!("{folder}/");
            taken.retain(|path| {
                path.starts_with("runtime/")
                    && !(own && path.starts_with(&inside) && path.ends_with(".rs"))
            });
            takes.insert(program, taken);
        }
    }

    // This one joins the folders of a list, which the walk does not follow.
    let corpus = tree.text("crates/hgl_format/tests/corpus.rs");
    assert!(corpus.contains(r#""crates", "runtime"];"#));
    let programs = tree.files("runtime").into_iter();
    takes.insert(
        "hgl_format-test-corpus".to_owned(),
        programs.filter(|path| path.ends_with(".hgl")).collect(),
    );

    let rows: BTreeMap<_, _> = READERS.iter().copied().collect();
    assert_eq!(rows.len(), READERS.len(), "a program has two rows");
    let mut missing = BTreeMap::new();
    for (program, taken) in &takes {
        let patterns = rows.get(program.as_str()).copied().unwrap_or_default();
        let listed = |path: &&String| patterns.iter().any(|pattern| covers(pattern, path));
        let left: Vec<_> = taken.iter().filter(|path| !listed(path)).collect();
        if !left.is_empty() {
            missing.insert(program, left);
        }
    }
    assert!(
        missing.is_empty(),
        "READERS in runtime_readers.rs lacks what these programs take in: {missing:#?}"
    );
    for (program, patterns) in rows {
        let taken = takes.get(program);
        for pattern in patterns {
            assert!(
                taken.is_some_and(|taken| taken.iter().any(|path| covers(pattern, path))),
                "READERS in runtime_readers.rs: {program} takes in nothing of {pattern}"
            );
        }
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
        include!(concat!(env!("OUT_DIR"), "/made.rs"));
    "##;
    // The file read is the joined one, and neither `in.txt` nor all of `extra`.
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
            "a/src/inner/leaf.rs",
            "a/src/lib.rs",
            "extra/in.txt",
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

#[test]
#[should_panic(expected = "cannot tell what include_str!")]
fn an_embed_that_cannot_be_read_is_refused() {
    let library = "macro_rules! text { ($name:literal) => { include_str!($name) }; }";
    let (_root, tree) = crate_with(library, "fn main() {}");
    crate_inputs(&tree, "a", false);
}

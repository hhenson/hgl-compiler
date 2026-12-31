//! #4899: a build step that starts by path starts for each file that it reads.
//!
//! The filters of `recipe.toml` name folders and files. These tests find what
//! the steps compile, embed or run in the sources themselves, and fail when
//! one of those files is in no pattern of the step. What a program opens under
//! a name that it makes when it runs is not found here. The nightly and release
//! runs start every step.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use regex::Regex;
use toml::Value;
use walkdir::WalkDir;

/// The crate whose tests `hgl-rust-cargo` builds and runs.
const DRIVER: &str = "crates/hgl_rust_driver";

/// The repository's root.
fn root() -> PathBuf {
    let tool = hgl_test_paths::path!("CARGO_MANIFEST_DIR");
    tool.join("../..").canonicalize().unwrap()
}

fn text(path: &str) -> String {
    fs::read_to_string(root().join(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn table(path: &str) -> Value {
    toml::from_str(&text(path)).unwrap()
}

/// What `expression` captures first, at each place in `text`.
fn captures(expression: &str, text: &str) -> Vec<String> {
    let expression = Regex::new(expression).unwrap();
    let found = expression.captures_iter(text);
    found.map(|found| found[1].to_owned()).collect()
}

/// The path that `name` has from the repository's root when it is read in
/// `directory`, or `None` if it leaves the repository or is the root itself.
fn resolve(directory: &str, name: &str) -> Option<String> {
    let mut parts = Vec::new();
    for part in Path::new(directory).join(name).components() {
        match part {
            Component::Normal(part) => parts.push(part.to_str()?.to_owned()),
            Component::ParentDir => drop(parts.pop()?),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The directory of a file, both from the repository's root.
fn parent(file: &str) -> &str {
    file.rsplit_once('/').map_or("", |(directory, _)| directory)
}

/// The file `path`, or every file below the directory `path`.
fn files(path: &str) -> Vec<String> {
    let root = root();
    WalkDir::new(root.join(path))
        .into_iter()
        .map(Result::unwrap)
        .filter(|entry| !entry.file_type().is_dir())
        .map(|entry| {
            let path = entry.path().strip_prefix(&root).unwrap();
            path.to_str().unwrap().to_owned()
        })
        .collect()
}

/// The patterns of a filter. `*` stays within one folder here, so a pattern
/// never counts for more than the builder takes it for.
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

    /// The filter of the step `name` of `recipe.toml`.
    fn of(name: &str) -> Self {
        let plan = table("recipe.toml");
        Self::new(&step(&plan, name)["paths"])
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
            "recipe.toml: `paths` of {name} lacks what the step reads: {missing:#?}"
        );
    }
}

fn step<'a>(plan: &'a Value, name: &str) -> &'a Value {
    let mut steps = plan["step"].as_array().unwrap().iter();
    steps
        .find(|step| step["name"].as_str() == Some(name))
        .unwrap_or_else(|| panic!("the step {name}"))
}

/// The directories of the workspace's crates that the driver's tests are built
/// from: its own dependencies, those for its tests too, and theirs.
fn driver_crates() -> BTreeSet<String> {
    let workspace = table("Cargo.toml");
    let shared = workspace["workspace"]["dependencies"].as_table().unwrap();
    let mut found = BTreeSet::new();
    let mut open = vec![DRIVER.to_owned()];
    while let Some(directory) = open.pop() {
        if !found.insert(directory.clone()) {
            continue;
        }
        let manifest = table(&format!("{directory}/Cargo.toml"));
        // A crate also has dependencies for one platform, in tables of their own.
        let platforms = manifest.get("target").and_then(Value::as_table);
        let tables = platforms.into_iter().flat_map(|all| all.values());
        for table in tables.chain([&manifest]) {
            let mut kinds = vec!["dependencies", "build-dependencies"];
            if directory == DRIVER {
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
                        Some(path) => resolve(&directory, path),
                        None => of_workspace().and_then(|path| resolve("", path)),
                    };
                    open.extend(used);
                }
            }
        }
    }
    found
}

/// The files and folders of the modules that `file` declares for its own unit
/// tests alone. Cargo does not compile them for a crate that uses this one.
fn test_modules(file: &str, source: &str) -> Vec<String> {
    let module = Regex::new(r"^(?:pub(?:\([^)]*\))? )?mod (\w+);").unwrap();
    let stem = file.strip_suffix(".rs").unwrap();
    let (directory, name) = stem.rsplit_once('/').unwrap();
    let below = if ["lib", "main", "mod"].contains(&name) {
        directory
    } else {
        stem
    };
    let mut found = Vec::new();
    let mut lines = source.lines().map(str::trim);
    while lines.by_ref().any(|line| line == "#[cfg(test)]") {
        let mut place = None;
        for line in lines.by_ref() {
            if let Some(path) = captures(r#"^#\[path = "([^"]+)"\]"#, line).pop() {
                place = resolve(directory, path.strip_suffix(".rs").unwrap());
            } else if let Some(name) = module.captures(line) {
                found.push(place.unwrap_or_else(|| format!("{below}/{}", &name[1])));
                break;
            } else if !line.starts_with("#[") && !line.starts_with("//") {
                break;
            }
        }
    }
    found
}

/// The files of a crate's `src` that the driver's tests are compiled from.
fn compiled(directory: &str) -> BTreeMap<String, String> {
    let sources = files(&format!("{directory}/src"));
    let read = |path: String| {
        let source = text(&path);
        (path, source)
    };
    let mut sources: BTreeMap<_, _> = sources.into_iter().map(read).collect();
    if directory != DRIVER {
        let rust = sources.iter().filter(|(path, _)| path.ends_with(".rs"));
        let tests: Vec<_> = rust
            .flat_map(|(path, source)| test_modules(path, source))
            .collect();
        sources.retain(|path, _| {
            !tests.iter().any(|module| {
                let rest = path.strip_prefix(module.as_str());
                rest.is_some_and(|rest| rest == ".rs" || rest.starts_with('/'))
            })
        });
    }
    sources
}

/// The files that Rust sources name for the compiler: what they embed and the
/// modules that they keep elsewhere.
fn embedded(file: &str, source: &str) -> Vec<String> {
    let names = r#"(?:include(?:_str|_bytes)?!\(|#\[path =)\s*"([^"]+)""#;
    let names = captures(names, source).into_iter();
    names
        .map(|name| resolve(parent(file), &name).unwrap_or_else(|| panic!("{file}: {name}")))
        .collect()
}

/// The files that the build script of the crate `directory` names. Where it
/// names a folder, those are the files with an ending that it names too.
fn named_by_build_script(directory: &str, script: &str) -> Vec<String> {
    let literals = captures(r#""([^"\\\n]+)""#, script);
    let ending = Regex::new(r"^[._][\w.]+$").unwrap();
    let endings: Vec<_> = literals
        .iter()
        .filter(|name| ending.is_match(name))
        .collect();
    let mut found = Vec::new();
    for name in &literals {
        for path in [resolve("", name), resolve(directory, name)] {
            let Some(path) = path.filter(|path| root().join(path).exists()) else {
                continue;
            };
            let folder = root().join(&path).is_dir();
            found.extend(files(&path).into_iter().filter(|file| {
                !folder || endings.is_empty() || endings.iter().any(|end| file.ends_with(*end))
            }));
        }
    }
    found
}

#[test]
fn the_rust_driver_step_starts_for_each_file_it_reads() {
    let mut inputs = BTreeSet::new();
    let mut scripts = 0;
    let crates = driver_crates();
    assert!(crates.contains("crates/hgl_rust"), "{crates:?}");
    for directory in &crates {
        inputs.insert(format!("{directory}/Cargo.toml"));
        let script = format!("{directory}/build.rs");
        if root().join(&script).exists() {
            inputs.extend(named_by_build_script(directory, &text(&script)));
            inputs.insert(script);
            scripts += 1;
        }
        for (file, source) in compiled(directory) {
            if file.ends_with(".rs") {
                inputs.extend(embedded(&file, &source));
            }
            // The driver's tests open folders of the repository from their crate's own.
            if directory == DRIVER {
                let names = captures(r#""((?:\.\./)+[^"\n]+)""#, &source).into_iter();
                let paths = names.filter_map(|name| resolve(directory, &name));
                let there = paths.filter(|path| root().join(path).exists());
                inputs.extend(there.flat_map(|path| files(&path)));
            }
            inputs.insert(file);
        }
    }
    assert!(scripts > 0, "no build script");
    // One of each kind, so that a search that finds nothing fails.
    for known in [
        "crates/hgl_cli/tests/hgraph/fixtures/values/demo.compound_null_tests.hgl",
        "crates/hgl_lower/src/lib.rs",
        "examples/pricing/README.md",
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
    Filter::of("hgl-rust-cargo").covers("hgl-rust-cargo", &inputs);
}

/// The other seven filters are the same (`runtime_builds_and_tests_follow_the_same_inputs`).
#[test]
fn the_runtime_steps_start_for_each_file_they_read() {
    let plan = table("recipe.toml");
    let mut inputs: BTreeSet<_> = ["recipe.toml", "tests.toml", "rust-toolchain.toml"]
        .map(str::to_owned)
        .into();

    // The scripts that the steps run, the one that installs their SDK, and
    // those that these take in from their own folder.
    let mut scripts = vec!["scripts/provision-hgraph-sdk.sh".to_owned()];
    for name in ["hgraph-sdk", "runtime-plain", "runtime-sanitize"] {
        let run = step(&plan, name)["run"].as_str().unwrap();
        scripts.extend(captures(r"(scripts/[\w./-]+)", run));
    }
    while let Some(script) = scripts.pop() {
        if inputs.insert(script.clone()) {
            let used = captures(r"\$here/([\w./-]+\.sh)", &text(&script)).into_iter();
            scripts.extend(used.filter_map(|name| resolve(parent(&script), &name)));
        }
    }

    // What CMake reads above its own folder. `HGRAPH_${pin}` is each file with that beginning.
    let top: Vec<_> = fs::read_dir(root())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    let above = Regex::new(r"/\.\./\.\./([\w./-]+)(\$\{)?").unwrap();
    for file in files("runtime/hgraph") {
        if !file.ends_with(".cmake") && !file.ends_with("CMakeLists.txt") {
            continue;
        }
        for found in above.captures_iter(&text(&file)) {
            if found.get(2).is_some() {
                inputs.extend(
                    top.iter()
                        .filter(|name| name.starts_with(&found[1]))
                        .cloned(),
                );
            } else {
                inputs.insert(found[1].to_owned());
            }
        }
    }

    // The reader of the SDK's stamp, which the script compiles where no build has.
    // Of a library it names `lib.rs` alone, whose modules lie beside it.
    let reader = "crates/hgl_build_tool/check-sdk-stamp";
    for name in captures(r"\$here/([\w./-]+\.rs)", &text(reader)) {
        let program = resolve(parent(reader), &name).unwrap();
        if program.ends_with("/lib.rs") {
            inputs.extend(files(parent(&program)));
        }
        inputs.insert(program);
    }

    for known in [
        "HGRAPH_COMMIT",
        "HGRAPH_SOURCE_TREE",
        "HGRAPH_TAG",
        reader,
        "crates/hgl_stamp_and_path/src/sdk_stamp.rs",
        "scripts/hgraph-dependencies.sh",
        "scripts/pack/pack-runtime",
        "scripts/pack/with-sdk",
    ] {
        assert!(inputs.contains(known), "{known} was not found as an input");
    }
    Filter::of("runtime-plain").covers("the runtime steps", &inputs);
}

/// A path that no filter knows starts every step, so each of these also has to
/// be known.
#[test]
fn the_filters_leave_out_what_the_steps_cannot_see() {
    let (build, tests) = (table("recipe.toml"), table("tests.toml"));
    let steps = [&build, &tests].map(|plan| plan["step"].as_array().unwrap());
    let mut known: Vec<_> = steps
        .into_iter()
        .flatten()
        .filter_map(|step| step.get("paths"))
        .map(Filter::new)
        .collect();
    known.push(Filter::new(&build["inert"]));
    let driver = Filter::of("hgl-rust-cargo");
    let runtime = Filter::of("runtime-plain");
    for (path, starts_driver) in [
        ("Cargo.toml", true),
        ("crates/hgl_cli/Cargo.toml", true),
        ("crates/hgl_rust/src/nodes/values.rs", true),
        (
            "crates/hgl_analyser/tests/analyser/expected_calls.rs",
            false,
        ),
        ("crates/hgl_hgraph/build.rs", false),
        ("crates/hgl_lower/src/tests/service_bodies.rs", false),
        ("crates/hgl_parser/tests/total.rs", false),
        ("runtime/rust/net/src/lib.rs", false),
        ("runtime/rust/tests/graph/main.rs", false),
        ("scripts/check-doc-browser.mjs", false),
        ("scripts/pack/keep-runtime", false),
    ] {
        assert!(root().join(path).exists(), "{path} is gone: name another");
        assert!(known.iter().any(|filter| filter.has(path)), "{path}");
        assert_eq!(driver.has(path), starts_driver, "hgl-rust-cargo: {path}");
        assert!(!runtime.has(path), "the runtime steps: {path}");
    }
    let unknown = "scripts/new-script.sh";
    assert!(!known.iter().any(|filter| filter.has(unknown)));
}

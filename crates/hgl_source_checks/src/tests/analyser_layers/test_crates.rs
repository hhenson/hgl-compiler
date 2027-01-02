//! The crates that the tests of a stage are built from (#5591).
//!
//! Lowering is the largest crate of the workspace and comes after the analyser. A
//! test of an earlier stage that depends on it, also through another crate, waits
//! for it to compile. Cargo builds only what the manifests name, so they are all
//! that this reads.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use toml::{Table, Value};

/// Each crate whose tests are held, and the crates that they must not build.
const HELD: [(&str, &[&str]); 5] = [
    ("hgl_program", &["hgl_lower", "hgl_driver"]),
    ("hgl_analyser", &["hgl_lower", "hgl_driver"]),
    ("hgl_runner", &["hgl_lower", "hgl_driver"]),
    ("hgl_inputs", &["hgl_lower", "hgl_driver"]),
    ("hgl_lower", &["hgl_driver"]),
];

/// The root of the workspace, where its manifest is.
fn root() -> PathBuf {
    hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../..")
}

/// The manifest in `folder`.
fn manifest(folder: &Path) -> Table {
    let path = folder.join("Cargo.toml");
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.parse()
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The folders of our crates that `own`, the manifest in `folder`, depends on, for
/// any platform. `tests` adds the dependencies that only its tests have.
fn uses(own: &Table, folder: &Path, workspace: &Table, tests: bool) -> Vec<PathBuf> {
    let mut kinds = vec!["dependencies", "build-dependencies"];
    if tests {
        kinds.push("dev-dependencies");
    }
    let platforms = own.get("target").and_then(Value::as_table);
    let platforms = platforms.into_iter().flat_map(Table::values);
    let tables = platforms.filter_map(Value::as_table).chain([own]);
    let mut found = Vec::new();
    for table in tables {
        for kind in &kinds {
            let given = table.get(*kind).and_then(Value::as_table);
            for (name, value) in given.into_iter().flatten() {
                let inherited = value.get("workspace").and_then(Value::as_bool) == Some(true);
                let (value, base) = if inherited {
                    (&workspace["workspace"]["dependencies"][name], root())
                } else {
                    (value, folder.to_path_buf())
                };
                // One without a path is from elsewhere, and uses no crate of ours.
                if let Some(path) = value.get("path").and_then(Value::as_str) {
                    let path = base.join(path);
                    // One spelling for each folder, so that none counts twice.
                    let path = path.canonicalize();
                    found.push(path.unwrap_or_else(|e| panic!("{name}: {e}")));
                }
            }
        }
    }
    found
}

/// The names of our crates that the tests of `own`, the manifest in `folder`, build.
fn built_for_tests(own: &Table, folder: &Path, workspace: &Table) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut visited = BTreeSet::new();
    let mut open = uses(own, folder, workspace, true);
    while let Some(folder) = open.pop() {
        if visited.insert(folder.clone()) {
            let own = manifest(&folder);
            let name = own["package"]["name"].as_str().expect("a package's name");
            names.insert(name.to_owned());
            open.extend(uses(&own, &folder, workspace, false));
        }
    }
    names
}

/// `cargo test -p hgl_source_checks` runs this test.
#[test]
fn the_tests_of_a_stage_do_not_build_a_later_one() {
    let workspace = manifest(&root());
    let mut problems = Vec::new();
    for (name, later) in HELD {
        let folder = root().join("crates").join(name);
        let built = built_for_tests(&manifest(&folder), &folder, &workspace);
        // Each of them reads source text, so a search that finds nothing is broken.
        assert!(built.contains("hgl_source"), "{name}: {built:?}");
        for later in later.iter().filter(|later| built.contains(**later)) {
            problems.push(format!("the tests of {name} build {later}"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn a_later_stage_is_found_however_it_is_named() {
    let workspace = manifest(&root());
    let folder = root().join("crates/hgl_analyser");
    for (table, line) in [
        ("dev-dependencies", "hgl_lower.workspace = true"),
        // The driver brings lowering along.
        ("dev-dependencies", "hgl_driver.workspace = true"),
        (
            "dev-dependencies",
            "other = { package = \"hgl_lower\", path = \"../hgl_lower\" }",
        ),
        ("build-dependencies", "hgl_lower.workspace = true"),
        (
            "target",
            "\"cfg(unix)\".dev-dependencies.hgl_lower.workspace = true",
        ),
    ] {
        let mut own = manifest(&folder);
        own.entry(table)
            .or_insert_with(|| Value::Table(Table::new()))
            .as_table_mut()
            .expect("a table")
            .extend(line.parse::<Table>().expect("TOML"));
        let built = built_for_tests(&own, &folder, &workspace);
        assert!(built.contains("hgl_lower"), "{table}: {line}");
    }
}

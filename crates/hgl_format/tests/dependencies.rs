//! The formatter stands beside the analyser, and not after it: it may use only
//! the crates that make the syntax tree, and reaches the analyser through none.
//!
//! This holds the layers of the compiler to `docs/architecture.md`. A crate
//! that a manifest does not name cannot be used, so the manifests are all
//! there is to read.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use toml::{Table, Value};

/// All that `hgl_format` may depend on.
const ALLOWED: [&str; 4] = ["hgl_diagnostics", "hgl_lexer", "hgl_parser", "hgl_source"];

/// The crates that a manifest depends on: the name of each package, with
/// its directory if a path leads to it. Two of one name are two crates.
type Dependencies = BTreeSet<(String, Option<PathBuf>)>;

/// The root of the workspace, where its manifest is.
fn root() -> PathBuf {
    hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../..")
}

/// The manifest in `directory`.
fn manifest(directory: &Path) -> Table {
    let path = directory.join("Cargo.toml");
    let text =
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    text.parse().expect("a manifest is TOML")
}

/// Every crate that `manifest`, in `directory`, depends on, for any platform
/// and for a build script too. What only the tests use is left out. An entry
/// with `workspace = true` is the one of `workspace`, the root's manifest.
fn dependencies(manifest: &Table, directory: &Path, workspace: &Table) -> Dependencies {
    let mut tables = vec![manifest];
    if let Some(Value::Table(targets)) = manifest.get("target") {
        tables.extend(targets.values().filter_map(Value::as_table));
    }
    tables
        .into_iter()
        .flat_map(|table| ["dependencies", "build-dependencies"].map(|name| table.get(name)))
        .flatten()
        .filter_map(Value::as_table)
        .flatten()
        .map(|(name, value)| {
            let inherited = value.get("workspace").and_then(Value::as_bool) == Some(true);
            let (value, directory) = if inherited {
                (&workspace["workspace"]["dependencies"][name], root())
            } else {
                (value, directory.to_path_buf())
            };
            // `other = { package = "hgl_analyser" }` renames a crate.
            let package = value.get("package").and_then(Value::as_str);
            let path = value.get("path").and_then(Value::as_str);
            let path = path.map(|path| {
                let path = directory.join(path);
                // One spelling for each directory, so that none counts twice.
                path.canonicalize()
                    .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
            });
            (package.unwrap_or(name).to_string(), path)
        })
        .collect()
}

/// The names of the crates that `direct` leads to by a path, at any remove.
fn reached(direct: &Dependencies, workspace: &Table) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut visited = BTreeSet::new();
    let mut left = direct.clone();
    while let Some((name, directory)) = left.pop_first() {
        // One without a path is from elsewhere, and uses no crate of ours.
        if let Some(directory) = directory
            && visited.insert(directory.clone())
        {
            found.insert(name);
            left.extend(dependencies(&manifest(&directory), &directory, workspace));
        }
    }
    found
}

/// What is wrong with the dependencies of `own`, a manifest of `hgl_format`.
fn problems(own: &Table, workspace: &Table) -> Vec<String> {
    let mut problems = Vec::new();
    let direct = dependencies(own, &root().join("crates/hgl_format"), workspace);
    let names: Vec<&str> = direct.iter().map(|(name, _)| name.as_str()).collect();
    if names != ALLOWED {
        problems.push(format!("hgl_format depends on {names:?}, not {ALLOWED:?}"));
    }
    // A crate that uses the analyser brings it along.
    if reached(&direct, workspace).contains("hgl_analyser") {
        problems.push("hgl_format reaches hgl_analyser".to_string());
    }
    problems
}

#[test]
fn the_formatter_uses_only_the_crates_below_it() {
    let directory = root().join("crates/hgl_format");
    let (own, workspace) = (manifest(&directory), manifest(&root()));
    assert_eq!(problems(&own, &workspace), [""; 0]);
    // The search follows the manifests: only the lexer names this one.
    let direct = dependencies(&own, &directory, &workspace);
    assert!(reached(&direct, &workspace).contains("hgl_value_rules"));
}

#[test]
fn a_dependency_on_the_analyser_is_found() {
    let own = manifest(&root().join("crates/hgl_format"));
    // Two names that a crate could inherit: the analyser, and `hgl_doc`,
    // which uses it.
    let mut workspace = manifest(&root());
    let aliases = "names = { package = \"hgl_analyser\", path = \"crates/hgl_analyser\" }
        pages = { package = \"hgl_doc\", path = \"crates/hgl_doc\" }";
    workspace["workspace"]["dependencies"]
        .as_table_mut()
        .expect("a table")
        .extend(aliases.parse::<Table>().expect("TOML"));
    for (table, line) in [
        ("dependencies", "hgl_analyser.workspace = true"),
        ("dependencies", "hgl_doc.workspace = true"),
        ("dependencies", "names.workspace = true"),
        ("dependencies", "pages.workspace = true"),
        (
            "dependencies",
            "other = { package = \"hgl_analyser\", path = \"../hgl_analyser\" }",
        ),
        // Two crates of one name, of which one is ours.
        (
            "dependencies",
            "ours = { package = \"hgl_doc\", path = \"../hgl_doc\" }
            theirs = { package = \"hgl_doc\", version = \"1\" }",
        ),
        ("build-dependencies", "hgl_analyser.workspace = true"),
        ("target", "unix.dependencies.hgl_analyser.workspace = true"),
    ] {
        let mut own = own.clone();
        own.entry(table)
            .or_insert_with(|| Value::Table(Table::new()))
            .as_table_mut()
            .expect("a table")
            .extend(line.parse::<Table>().expect("TOML"));
        assert_eq!(problems(&own, &workspace).len(), 2, "{table}: {line}");
    }
}

//! The formatter stands beside the analyser, and not after it: it may use only
//! the crates that make the syntax tree, and reaches the analyser through none.
//!
//! This holds the layers of the compiler to `docs/architecture.md`. A crate
//! that a manifest does not name cannot be used, so the manifests are all
//! there is to read.

use std::collections::BTreeSet;
use std::fs;

use toml::{Table, Value};

/// All that `hgl_format` may depend on.
const ALLOWED: [&str; 4] = ["hgl_diagnostics", "hgl_lexer", "hgl_parser", "hgl_source"];

/// Every crate a manifest depends on, for any platform and for a build
/// script too. What only the tests use is left out.
fn dependencies(manifest: &str) -> BTreeSet<String> {
    let manifest: Table = manifest.parse().expect("a manifest is TOML");
    let mut tables = vec![&manifest];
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
            // `other = { package = "hgl_analyser" }` renames a crate.
            let package = value.get("package").and_then(Value::as_str);
            package.unwrap_or(name).to_string()
        })
        .collect()
}

/// The manifest of a crate of the workspace; `None` for one from elsewhere.
fn manifest(name: &str) -> Option<String> {
    let crates = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("..");
    fs::read_to_string(crates.join(name).join("Cargo.toml")).ok()
}

/// The crates of the workspace that `manifest` reaches, at any remove.
fn reached(manifest_text: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut left = dependencies(manifest_text);
    while let Some(name) = left.pop_first() {
        if let Some(next) = manifest(&name)
            && found.insert(name)
        {
            left.extend(dependencies(&next));
        }
    }
    found
}

/// What is wrong with the dependencies of a manifest of `hgl_format`.
fn problems(manifest_text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let direct = dependencies(manifest_text);
    if direct != BTreeSet::from(ALLOWED.map(str::to_string)) {
        problems.push(format!("hgl_format depends on {direct:?}, not {ALLOWED:?}"));
    }
    // A crate that uses the analyser brings it along.
    if reached(manifest_text).contains("hgl_analyser") {
        problems.push("hgl_format reaches hgl_analyser".to_string());
    }
    problems
}

#[test]
fn the_formatter_uses_only_the_crates_below_it() {
    let own = manifest("hgl_format").expect("the crate's manifest");
    assert_eq!(problems(&own), [""; 0]);
    // The search follows the manifests: only the lexer names this one.
    assert!(reached(&own).contains("hgl_value_rules"));
}

#[test]
fn a_dependency_on_the_analyser_is_found() {
    let own = manifest("hgl_format").expect("the crate's manifest");
    let added = |line: &str| own.replace("[dependencies]\n", &format!("[dependencies]\n{line}\n"));
    for manifest in [
        added("hgl_analyser.workspace = true"),
        // `hgl_doc` uses the analyser.
        added("hgl_doc.workspace = true"),
        added("names = { package = \"hgl_analyser\", path = \"../hgl_analyser\" }"),
        format!("{own}\n[build-dependencies]\nhgl_analyser.workspace = true\n"),
        format!("{own}\n[target.'cfg(unix)'.dependencies]\nhgl_analyser.workspace = true\n"),
    ] {
        assert_eq!(problems(&manifest).len(), 2, "{manifest}");
    }
}

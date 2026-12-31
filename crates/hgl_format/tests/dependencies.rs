//! The formatter stands below the analyser: of the workspace's crates it may
//! use only those that make the syntax tree.
//!
//! This holds the layers of the compiler to `docs/architecture.md`. A crate
//! that this one does not name cannot be used in it, so the manifest is all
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

fn manifest() -> String {
    let path = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("Cargo.toml");
    fs::read_to_string(path).expect("the crate's manifest")
}

#[test]
fn the_formatter_uses_only_the_crates_below_it() {
    assert_eq!(
        dependencies(&manifest()),
        BTreeSet::from(ALLOWED.map(str::to_string)),
        "hgl_format works from the syntax tree alone (docs/architecture.md)"
    );
}

#[test]
fn a_dependency_on_the_analyser_is_found() {
    let plain = manifest().replace(
        "[dependencies]\n",
        "[dependencies]\nhgl_analyser.workspace = true\n",
    );
    for added in [
        plain,
        manifest() + "\n[build-dependencies]\nhgl_analyser.workspace = true\n",
        manifest() + "\n[target.'cfg(unix)'.dependencies]\nhgl_analyser.workspace = true\n",
        manifest() + "\n[build-dependencies]\nnames = { package = \"hgl_analyser\" }\n",
    ] {
        let found = dependencies(&added);
        assert!(found.contains("hgl_analyser"), "{found:?}");
    }
}

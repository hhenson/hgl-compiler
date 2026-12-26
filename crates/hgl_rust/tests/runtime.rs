//! What `hgl` carries for a generated program, against this repository's own
//! manifests.

use std::fs;
use std::path::Path;

use hgl_rust::runtime::{CRATES, ENGINE, FILES, OLDEST_RUST, TEST_HOST, VALUE_RULES};

fn read(path: &str) -> toml::Table {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let text = fs::read_to_string(root.join(path)).unwrap();
    text.parse().unwrap()
}

/// The program is built with no network, from what `hgl` carries. So a carried
/// crate depends on carried ones only: the driver writes each manifest from
/// [`CRATES`], and nothing is vendored.
#[test]
fn the_carried_crates_have_the_dependencies_their_manifests_name() {
    for (carried, manifest) in [
        (ENGINE, "runtime/rust/Cargo.toml"),
        (TEST_HOST, "runtime/rust/test_host/Cargo.toml"),
        (VALUE_RULES, "crates/hgl_value_rules/Cargo.toml"),
    ] {
        let read = read(manifest);
        assert_eq!(read["package"]["name"].as_str(), Some(carried.name));
        let uses: Vec<&str> = read
            .get("dependencies")
            .and_then(toml::Value::as_table)
            .into_iter()
            .flat_map(toml::Table::keys)
            .map(String::as_str)
            .collect();
        assert_eq!(uses, carried.uses, "{manifest}: change `CRATES` with it");
        assert!(
            uses.iter()
                .all(|used| CRATES.iter().any(|carried| carried.name == *used)),
            "{manifest}: `hgl` carries no other crate"
        );
        // #3580: allow only the declared, dependency-free switches. A
        // default feature could change the behaviour of a generated build.
        let features = read.get("features").map(|value| value.as_table().unwrap());
        assert_eq!(features.map_or(0, toml::Table::len), carried.features.len());
        for feature in carried.features {
            assert_ne!(*feature, "default");
            assert!(read["features"][*feature].as_array().unwrap().is_empty());
        }
        for table in ["build-dependencies", "target"] {
            assert!(!read.contains_key(table), "{manifest} has [{table}]");
        }
        let root = format!("{}/src/lib.rs", carried.directory);
        assert!(FILES.iter().any(|(path, _)| *path == root), "{root}");
    }
}

#[test]
fn the_oldest_rust_is_the_one_this_repository_pins() {
    let pinned = read("rust-toolchain.toml");
    assert_eq!(pinned["toolchain"]["channel"].as_str(), Some(OLDEST_RUST));
}

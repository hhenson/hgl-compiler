use super::*;

#[test]
fn only_a_passing_line_names_a_test() {
    assert_eq!(passing("test a::b ... ok"), Some("a::b"));
    assert_eq!(passing("test a::b ... ok\r"), Some("a::b"));
    assert_eq!(passing("test a::b ... FAILED"), None);
    assert_eq!(passing("test a::b ... ignored, nightly"), None);
    assert_eq!(passing("test result: ok. 1 passed"), None);
}

#[test]
fn a_check_that_matches_no_test_is_missing() {
    let wanted = ["a", "renamed", "twice", "twice"];
    let passed = vec!["twice".to_string(), "a".to_string()];
    assert_eq!(missing(wanted.into_iter(), passed), ["renamed", "twice"]);
}

#[test]
fn each_check_is_named_once_and_in_a_crate_that_is_here() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut seen = BTreeSet::new();
    for check in STATIC.iter().chain(PINS) {
        let manifest = crates.join(check.krate).join("Cargo.toml");
        assert!(manifest.is_file(), "no crate {}", check.krate);
        for test in check.tests {
            assert!(seen.insert((check.krate, test)), "{test} is named twice");
        }
    }
}

/// `tests.toml` names the paths of the pins' step by hand, so it is held to
/// the command's (#2764).
#[test]
fn the_release_recipe_selects_the_pins_checks_by_the_same_paths() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests.toml");
    let recipe: toml::Table = std::fs::read_to_string(path).unwrap().parse().unwrap();
    let steps = recipe["step"].as_array().unwrap();
    let step = steps
        .iter()
        .find(|step| step["name"].as_str() == Some("check-lists-pins"))
        .expect("tests.toml has the pins' step");
    let named: BTreeSet<&str> = step["paths"]
        .as_array()
        .unwrap()
        .iter()
        .map(|path| path.as_str().unwrap().trim_end_matches("/**"))
        .collect();
    assert_eq!(
        named,
        checkout::PIN_PATHS.iter().copied().collect::<BTreeSet<_>>()
    );
}

#[test]
fn a_layer_table_that_rose_above_the_bases_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let table = root.path().join(LAYER_TABLE);
    std::fs::create_dir_all(table.parent().unwrap()).unwrap();
    std::fs::write(&table, "[counts]\nlargest = 2\n").unwrap();
    let holds = |base| layers_hold(root.path(), base).unwrap();
    assert!(holds(Some("[counts]\nlargest = 2\n")));
    assert!(!holds(Some("[counts]\nlargest = 1\n")));
    // Nothing to compare with is not a pass.
    assert!(!holds(None));
}

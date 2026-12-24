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

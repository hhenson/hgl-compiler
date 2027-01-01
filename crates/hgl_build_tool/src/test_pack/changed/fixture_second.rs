//! A test from a second edited source file in the same harness.

#[test]
fn new_case() {
    assert!(!std::path::Path::new("fail-changed-case").exists());
}

//! A test from a second edited source file in the same harness.

#[test]
fn new_case() {
    if std::path::Path::new("crash-changed-case").exists() {
        std::process::abort();
    }
    if std::path::Path::new("exit-changed-case").exists() {
        std::process::exit(0);
    }
    assert!(!std::path::Path::new("fail-changed-case").exists());
}

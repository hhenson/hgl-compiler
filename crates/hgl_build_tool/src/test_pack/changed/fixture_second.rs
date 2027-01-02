//! A test from a second edited source file in the same harness.

#[test]
fn new_case() {
    if std::path::Path::new("crash-changed-case").exists() {
        std::process::abort();
    }
    if std::path::Path::new("exit-changed-case").exists() {
        std::process::exit(0);
    }
    if let Ok(after) = std::fs::read_to_string("nested-changed-case") {
        // The output is that of the outer harness. The inner one can fail.
        let name = "test_pack::changed::fixture_second::new_case";
        std::process::Command::new(std::env::current_exe().unwrap())
            .current_dir("inner")
            .env("RUSTC_BOOTSTRAP", "1")
            .args(["-Z", "unstable-options", "--format=json", "--exact", name])
            .status()
            .unwrap();
        if after == "exit" {
            std::process::exit(0);
        }
    }
    assert!(!std::path::Path::new("fail-changed-case").exists());
}

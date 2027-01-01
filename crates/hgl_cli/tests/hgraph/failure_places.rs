//! Assemble the failure-place program for the SDK runner and packed checks.

/// ERR-17.1-2: use the pinned rank example without catching the failures.
pub(super) fn source() -> String {
    let spec = include_str!("../../../../spec/hgl_spec/spec/language/errors-and-diagnostics.md");
    let (_, example) = spec
        .split_once("module examples.first_failure\n")
        .expect("the first failure example");
    let (example, _) = example.split_once("```").expect("end of module");
    let rank =
        &example[example.find("fn pass(").unwrap()..example.find("test first_failure").unwrap()];
    hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/audit.failure_places.hgl")
        .replace("# Insert the rank example here.", rank)
}

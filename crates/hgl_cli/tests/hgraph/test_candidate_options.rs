//! GEN-6 and TST-1 on the C++ SDK: a test's candidates conflict in
//! option kind, which its rejection case expects, and an application
//! of the same module still runs on production (#1940).

use super::{hgl_in, scratch, sdk_named, text, write};

/// GEN-6 and TST-1: conflicting test candidates report one option kind
/// error during test analysis, and an application still uses production.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn test_candidate_option_conflicts_do_not_affect_an_application() {
    if !sdk_named() {
        return;
    }
    let root = scratch("test-candidate-option-kind");
    let file = write(
        &root,
        "taste.hgl",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/test_candidate_option_kind.hgl"),
    );
    // TST-13: `hgl check` checks the case as `hgl test` does, and its
    // annotation meets the option kind error (#1940).
    let checked = hgl_in(&["check", "--json", &file], &[], &[]);
    assert_eq!(checked.status.code(), Some(0), "{}", text(&checked.stdout));
    let report: serde_json::Value = serde_json::from_slice(&checked.stdout).unwrap();
    assert!(
        report["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| { entry["code"] == "impl.option_kind" && entry["expected"] == true }),
        "{report}"
    );
    let tests = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let outcomes = text(&tests.stdout);
    assert!(tests.status.success(), "{outcomes}{}", text(&tests.stderr));
    assert!(
        outcomes.contains("rejection cases: 1 passed, 0 failed"),
        "{outcomes}"
    );

    let app = write(
        &root,
        "taste.app.hgl",
        r#"application demo.taste.app
use demo.test_candidate_option_kind::{taste}
fn present(const values: list<i64>) -> i64 {
    for value in values { yield 1s: value }
}
eval present(values: [taste(7)])
"#,
    );
    let run = hgl_in(&["run", &file, &app, "--target", "hgraph"], &[], &[]);
    let stdout = text(&run.stdout);
    assert!(run.status.success(), "{stdout}{}", text(&run.stderr));
    assert!(stdout.contains("  0\n"), "{stdout}");
    assert!(
        stdout.contains("ran demo.taste.app on hgraph: 1 publication\n"),
        "{stdout}"
    );
}

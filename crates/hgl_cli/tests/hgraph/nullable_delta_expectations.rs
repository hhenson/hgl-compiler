//! Runs nullable delta expectation fixtures on the hgraph SDK.

use super::{hgl_in, scratch, sdk_named, text, write};

/// TST-5, TST-6, TYPE-16: expected null deltas occupy publication cells.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn nullable_delta_expectations_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("nullable-delta-expectations");
    let file = write(
        &root,
        "demo.nullable_delta_expectations.hgl",
        hgl_test_paths::fixture!(
            "crates/hgl_cli/tests/hgraph/fixtures/demo.nullable_delta_expectations.hgl"
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{stdout}{}",
        text(&output.stderr)
    );
    for (status, name) in [
        ("passed ", "scalar_null"),
        ("passed ", "atomic_null"),
        ("FAILED ", "scalar_silence_is_null"),
        ("FAILED ", "scalar_null_is_silence"),
        ("FAILED ", "atomic_silence_is_null"),
        ("FAILED ", "atomic_null_is_silence"),
        ("not run", "scalar_payload"),
    ] {
        let row = format!("{status}  executable  demo.nullable_delta_expectations::{name}\n");
        let (_, after) = stdout
            .split_once(&row)
            .unwrap_or_else(|| panic!("missing {row}{stdout}"));
        if status == "FAILED " {
            let reason = after.lines().next().unwrap_or_default();
            assert!(reason.contains("the traces differ at "), "{stdout}");
        }
    }
    assert!(
        stdout.contains("the hgraph target does not write a payload cell in an expectation of a delta result yet"),
        "{stdout}"
    );
    assert!(
        stdout.ends_with("executable cases: 2 passed, 4 failed, 1 not run\n"),
        "{stdout}"
    );
}

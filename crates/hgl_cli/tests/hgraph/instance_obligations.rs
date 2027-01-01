//! GEN-7's instance obligations through the hgraph target: uses of a
//! selected result judged in the instance (hgl-compiler#681, #734).

use super::{hgl_in, scratch, sdk_named, text, write};

const SOURCE: &str = hgl_test_paths::fixture!(
    "crates/hgl_cli/tests/hgraph/fixtures/full/types/demo.instance_obligations.hgl"
);

/// GEN-7: the declarations admit the uses their instances decide, and
/// the program checks.
#[test]
fn selected_result_uses_check() {
    let root = scratch("instance-obligations-check");
    let source = write(&root, "demo.instance_obligations.hgl", SOURCE);
    let output = hgl_in(&["check", &source], &[], &[]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
}

/// GEN-6d, GEN-7a, EXPR-7: the required operator supplies a field type and
/// its selected candidate supplies the field's value on hgraph (#2767).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn required_result_field_runs() {
    if !sdk_named() {
        return;
    }
    let root = scratch("required-result-field");
    let source = write(&root, "demo.instance_obligations.hgl", SOURCE);
    let output = hgl_in(&["test", &source, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.lines().any(|line| {
            line.starts_with("passed")
                && line.ends_with("demo.instance_obligations::required_result_field")
        }),
        "{stdout}"
    );
}

//! GEN-7's instance obligations through the hgraph target: uses of a
//! selected result judged in the instance (hgl-compiler#681, #734).

use super::{hgl_in, scratch, sdk_named, text, write};

const SOURCE: &str =
    include_str!("../../../hgl_hgraph/tests/fixtures/demo.instance_obligations.hgl");

/// GEN-7: the declarations admit the uses their instances decide, and
/// the program checks.
#[cfg(feature = "nightly")]
#[test]
fn selected_result_uses_check() {
    let root = scratch("instance-obligations-check");
    let source = write(&root, "demo.instance_obligations.hgl", SOURCE);
    let output = hgl_in(&["check", &source], &[], &[]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
}

/// GEN-7, I1 and I3: each instance runs with its selected candidates'
/// results: `outer(5)` with 5, `chained` with 4.0 and 7, `product` with
/// 8.75 and 20.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn selected_result_uses_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("instance-obligations-sdk");
    let source = write(&root, "demo.instance_obligations.hgl", SOURCE);
    let output = hgl_in(&["test", &source, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 3 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

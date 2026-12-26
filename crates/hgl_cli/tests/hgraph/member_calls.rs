//! GEN-19b, the member read written as a call, on the hgraph SDK.

use super::{hgl_in, scratch, sdk_named, text, write};

/// GEN-19b, GEN-19c, CTRL-12 and TIME-9: a member read written as a call
/// and a loop over field names, each of a quote with one valid field.
/// GEN-7e, GEN-8, GEN-8c: the call with its generic arguments written, in
/// an instance, and with a name each instance gives.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn written_member_reads_of_a_partly_valid_struct_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("member-calls");
    let file = write(
        &root,
        "member_calls.hgl",
        include_str!("../fixtures/demo.member_calls.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.contains("executable cases: 15 passed, 0 failed, 0 not run"),
        "{stdout}"
    );
}

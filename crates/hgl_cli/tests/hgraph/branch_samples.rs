//! What a reader outside a temporal `if` or `switch` gets as a branch is
//! selected (hgl-compiler#2276).

use crate::{hgl_in, scratch, sdk_named, text, write};

/// CTRL-2, CTRL-13, CTRL-14, CTRL-15, EXPR-7, TIME-3, TIME-9, TIME-10, TYPE-11,
/// END-6: a change of branch gives the held result once, also over the
/// connection the old branch gave, and a repeated selector gives nothing. A
/// branch may give a part of an inner result (hgl-compiler#2631).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_new_branch_samples_the_held_result_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("branch-samples");
    let file = write(
        &root,
        "demo.branch_samples.hgl",
        include_str!("../fixtures/demo.branch_samples.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 16 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

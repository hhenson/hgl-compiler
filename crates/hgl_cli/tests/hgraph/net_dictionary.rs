//! TIME-7 net changes of a dictionary `out` that is read whole between its
//! writes, on the native hgraph target (hgl-compiler#1505).

use super::{hgl_in, scratch, sdk_named, text, write};

/// TIME-7, SET-1: a whole read of `out` in a `when` keeps its writes unstaged.
/// A fresh key written, read and removed in one evaluation is seen by the read
/// between, and wakes no reader of the dictionary or of its keys.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_key_read_and_removed_in_one_evaluation_is_no_change_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("net-dictionary");
    let file = write(
        &root,
        "demo.net_dictionary.hgl",
        include_str!("../fixtures/demo.net_dictionary.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 4 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

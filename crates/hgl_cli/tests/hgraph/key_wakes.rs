//! SET-1, TIME-7, TIME-10, MAP-10: the keys of a dictionary given for another
//! publish their change of membership alone, and a key without a value reaches
//! each copy of its row in the cycle it comes or goes in, on the native hgraph
//! target (hgl-compiler#2060, hgl-compiler#2507).

use super::{hgl_in, scratch, sdk_named, text, write};

/// The cases of `demo.key_wakes.hgl`, each with the rule's own trace.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn keys_wake_a_reader_for_their_changes_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("key-wakes");
    let file = write(
        &root,
        "demo.key_wakes.hgl",
        include_str!("../fixtures/demo.key_wakes.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 33 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

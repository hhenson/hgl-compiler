//! TIME-3, FN-20, CTRL-2, TIME-10: a node runs no check and no handler where
//! hgraph evaluates it and no input it subscribes to ticked, was sampled or
//! lost its value, on the native hgraph target (hgl-compiler#2053,
//! hgl-compiler#2089, hgl-compiler#2899).

use super::{hgl_in, scratch, sdk_named, text, write};

/// The cases of `demo.wake_guard.hgl`, each with the rule's own trace.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_node_runs_only_for_a_wake_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("wake-guard");
    let file = write(
        &root,
        "demo.wake_guard.hgl",
        include_str!("../fixtures/demo.wake_guard.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(
        stdout.ends_with("executable cases: 122 passed, 0 failed, 0 not run\n"),
        "{stdout}{}",
        text(&output.stderr)
    );
}

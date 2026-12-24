//! TIME-3, TIME-11, END-4: an active input's loss of its value wakes the node,
//! ahead of a due alarm, whatever the input's type, on the native hgraph
//! target (hgl-compiler#1708).

use super::{hgl_in, scratch, sdk_named, text, write};

/// The cases of `demo.active_losses.hgl`, each with the rule's own trace.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_active_inputs_loss_wakes_its_node_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("active-losses");
    let file = write(
        &root,
        "demo.active_losses.hgl",
        include_str!("../fixtures/demo.active_losses.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(
        stdout.ends_with("executable cases: 24 passed, 0 failed, 0 not run\n"),
        "{stdout}{}",
        text(&output.stderr)
    );
}

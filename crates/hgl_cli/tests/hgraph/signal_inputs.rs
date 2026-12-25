//! What reaches a `signal` input, on the native hgraph target: a call's
//! argument, a `null` that leaves it out and an eval's trace (TYPE-12,
//! UNIT-8, TST-5; hgl-compiler#725, #1286, #1295, #1306).

use super::{hgl_in, scratch, sdk_named, text, write};

/// TST-5: "The eval's entry (TST-8) replays those ticks as publications of a
/// `bool` and connects the signal to them". UNIT-8: writing `null` for an
/// optional one "is equivalent to omission". TYPE-12: any connection is one,
/// so an operator's result and an `if` of two producers are (CTRL-13).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn signal_inputs_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("signal-inputs");
    let file = write(
        &root,
        "demo.signal_inputs.hgl",
        include_str!("../fixtures/demo.signal_inputs.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 12 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

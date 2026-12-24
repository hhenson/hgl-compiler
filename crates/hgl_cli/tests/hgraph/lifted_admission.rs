//! FN-11, FN-12, core's LIFT-11: a lifted helper waits while a part of an
//! argument, however deep, is valid and not all valid, on the native hgraph
//! target (hgl-compiler#1608).

use super::{hgl_in, scratch, sdk_named, text, write};

/// The cases of `demo.lifted_admission.hgl`, each with the rule's own trace.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn lifted_calls_wait_for_every_part_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("lifted-admission");
    let file = write(
        &root,
        "demo.lifted_admission.hgl",
        include_str!("../fixtures/demo.lifted_admission.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(
        stdout.ends_with("executable cases: 18 passed, 0 failed, 0 not run\n"),
        "{stdout}{}",
        text(&output.stderr)
    );
}

//! `requires T is Shape` (GEN-3e), run on the SDK: a T given where a parent is
//! expected, and the candidate each instance selects.

use super::{hgl_in, scratch, sdk_named, text, write};

/// GEN-3e, GEN-7d, GEN-7e: a T that is a `Shape` is one in a call, a result, a
/// list, a loop over fields and over a pack's keys, a node and a graph; and a
/// body checked for every `Shape` selects the candidate of its own type.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_type_that_is_a_struct_runs_as_one_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("requires-parent");
    let file = write(
        &root,
        "demo.requires_parent.hgl",
        include_str!("../fixtures/demo.requires_parent.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 1 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

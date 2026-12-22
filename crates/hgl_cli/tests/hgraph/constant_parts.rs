//! A field or an entry of a constant, and a membership in a set of pack
//! keys, on the native hgraph target (FN-1, GEN-3, GEN-17a,
//! hgl-compiler#2396, hgl-compiler#2405).

use super::{hgl_in, scratch, sdk_named, text, write};

/// FN-1: "a field of, or an entry at a constant index of, a constant" is
/// a constant. The instance, the tuple's element and the `switch` case
/// that it selects are the ones the program runs. GEN-3: so is the
/// candidate that a membership of constants admits.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_part_of_a_constant_selects_what_runs() {
    if !sdk_named() {
        return;
    }
    let root = scratch("constant-parts");
    let file = write(
        &root,
        "demo.constant_parts.hgl",
        include_str!("../fixtures/demo.constant_parts.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(
        stdout.ends_with("executable cases: 4 passed, 0 failed, 0 not run\n"),
        "{stdout}{}",
        text(&output.stderr)
    );
}

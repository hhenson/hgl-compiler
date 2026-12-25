//! The candidate or the definition a call takes for what it writes, and for
//! the types of its instance, run on the hgraph target (hgl-compiler#2657).

use super::{hgl_in, scratch, sdk_named, text, write};

/// GEN-5, GEN-6g, GEN-7e, GEN-8c, FN-4: an operator given by name, a
/// candidate's own brace default, a value written after the operator's name,
/// a literal a written generic types, and an operand only its place types.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_call_takes_the_candidate_it_writes_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("written-selection");
    let file = write(
        &root,
        "demo.written_selection.hgl",
        include_str!("../fixtures/demo.written_selection.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(
        stdout.contains("executable cases: 17 passed, 0 failed, 0 not run"),
        "{stdout}{}",
        text(&output.stderr)
    );
}

//! A function with a plain result given where the function type marks its
//! result `ref`, on the native hgraph target (FN-16, FN-17b,
//! hgl-compiler#2381).

use super::{hgl_in, scratch, sdk_named, text, write};

/// FN-16: the mark is "no part of the type (TYPE-12): a caller and the
/// type checker see the T after it". The result of a function that marks
/// none designates the function's own output, which the caller reads,
/// passes on, or gives to a `ref` parameter as it ticks.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_plain_result_runs_where_a_ref_result_is_taken() {
    if !sdk_named() {
        return;
    }
    let root = scratch("result-marks");
    let file = write(
        &root,
        "demo.result_marks.hgl",
        include_str!("../fixtures/demo.result_marks.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(
        stdout.ends_with("executable cases: 6 passed, 0 failed, 0 not run\n"),
        "{stdout}{}",
        text(&output.stderr)
    );
}

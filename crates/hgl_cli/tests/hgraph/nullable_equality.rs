//! `==` and `!=` of two connections of one nullable type, compared whole
//! in a graph, through the ordinary emit and SDK drivers.

use super::{hgl_in, scratch, sdk_named, text, write};

/// TYPE-14, TYPE-15 and OPS-2: a graph compares two nullable scalar
/// connections whole on each publication of either, as a lifted `eq_<T>`
/// does: two nullables are equal where both hold nothing or both hold
/// equal values, a silent input reads as null, and a retained value is
/// read as it is.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn graph_nullable_equalities_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("graph-nullable-equality");
    let file = write(
        &root,
        "demo.graph_nullable_equality.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/demo.graph_nullable_equality.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 2 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

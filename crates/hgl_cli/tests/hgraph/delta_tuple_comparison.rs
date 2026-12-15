//! A nullable tuple compared with a tuple literal, run on the SDK.

use super::super::{hgl_in, scratch, sdk_named, text, write};

/// TYPE-14, TYPE-16, OPS-2: a delta's tuple property (`tuple<str?, i64?>?`)
/// and a nullable tuple compare with a tuple literal on either side, and
/// with an explicitly typed `tuple<str?, i64?>` operand (#1742).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_nullable_tuple_compares_with_a_tuple_literal_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("delta-tuple-comparison");
    let file = write(
        &root,
        "demo.delta_tuple_comparison.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/demo.delta_tuple_comparison.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(stdout.contains("rejection cases: 1 passed, 0 failed\n"));
    assert!(
        stdout.ends_with("executable cases: 14 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// OPS-2, TYPE-14: a nullable tuple holding a type with a program's `eq_`
/// or `compare_` compared with a tuple literal is written part by part, so
/// the declared equality decides, for `==` and `!=` alike (#1742, #1748).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_declared_part_equality_decides_a_fitted_tuple_comparison_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("delta-declared-part-equality");
    let file = write(
        &root,
        "demo.declared_part_equality.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/demo.declared_part_equality.hgl"),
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
        stdout.ends_with("executable cases: 6 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

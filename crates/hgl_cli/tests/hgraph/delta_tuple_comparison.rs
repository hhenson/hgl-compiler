//! A nullable tuple compared with a tuple literal, run on the SDK.

use super::{hgl_in, scratch, sdk_named, text, write};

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
        stdout.ends_with("executable cases: 11 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// OPS-2: a nullable tuple that holds a type with a program's `eq_` is not
/// compared by C++ equality, which would not call it, for `==` and `!=`
/// alike (#1748); one that holds none still is.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_declared_equality_is_not_bypassed_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("declared-equality");
    let file = write(
        &root,
        "demo.declared_equality.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/demo.declared_equality.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(output.status.code(), Some(2), "{stdout}");
    for case in [
        "declined_equal",
        "declined_not_equal",
        "declined_through_a_field_equal",
        "declined_through_a_field_not_equal",
    ] {
        assert!(
            stdout.contains(&format!(
                "not run  executable  demo.declared_equality::{case}\n"
            )),
            "{stdout}"
        );
    }
    assert!(
        stdout.contains("a declared `eq_` or `compare_` yet\n"),
        "{stdout}"
    );
    for case in ["written", "written_beside_an_eq_of_two_types"] {
        assert!(
            stdout.contains(&format!(
                "passed   executable  demo.declared_equality::{case}\n"
            )),
            "{stdout}"
        );
    }
    assert!(
        stdout.ends_with("executable cases: 2 passed, 0 failed, 4 not run\n"),
        "{stdout}"
    );
}

//! EXPR-35, IDX-10: run the bracket spelling of Core’s slice comparisons.

use super::{hgl_in, scratch, sdk_named, text, write};

/// Every case of `source` passes, the rejections its comments expect among
/// them.
fn passes(name: &str, source: &str) {
    if !sdk_named() {
        return;
    }
    let root = scratch(name);
    let file = write(&root, &format!("{name}.hgl"), source);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let said = text(&output.stdout) + &text(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{said}");
    let summary = format!(
        "{} passed, 0 failed, 0 not run",
        source.matches("\ntest ").count()
    );
    assert!(said.contains(&summary), "{said}");
    let rejections = source.matches("# expect-error").count();
    assert!(
        said.contains(&format!("rejection cases: {rejections} passed, 0 failed")),
        "{said}"
    );
}

/// Core's own tests of `slice`, which call it by name. Two of them compare
/// 9,360 slices with Python's.
const CORES_SLICES: &str =
    include_str!("../../../../spec/hgl_core/tests/core_conformance/slices.hgl");

/// EXPR-35, IDX-10: the slices that call core's `slice`. Core's tests run with
/// their one call in the comparison with Python's written in brackets.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn called_slices_run_on_the_sdk() {
    passes(
        "demo.called_slices",
        include_str!("../fixtures/demo.called_slices.hgl"),
    );
    let (by_name, in_brackets) = ("slice(row, begin, end, step)", "row[begin:end:step]");
    assert_eq!(CORES_SLICES.matches(by_name).count(), 1);
    passes(
        "core_conformance.slices",
        &CORES_SLICES.replace(by_name, in_brackets),
    );
    passes(
        "examples.slices",
        include_str!("../../../hgl_parser/tests/fixtures/slices/slices.hgl"),
    );
}

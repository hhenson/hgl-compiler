//! EXPR-35, IDX-10: run the bracket spelling of Core’s slice comparisons.

use super::{fixtures, write};

/// Core's own tests of `slice`, which call it by name. Two of them compare
/// 9,360 slices with Python's.
const CORES_SLICES: &str =
    hgl_test_paths::fixture!("spec/hgl_core/tests/core_conformance/slices.hgl");

/// EXPR-35, IDX-10: the slices that call core's `slice`. Core's tests run with
/// their one call in the comparison with Python's written in brackets.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn called_slices_run_on_the_sdk() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "demo.called_slices.hgl",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.called_slices.hgl"),
    );
    let (by_name, in_brackets) = ("slice(row, begin, end, step)", "row[begin:end:step]");
    assert_eq!(CORES_SLICES.matches(by_name).count(), 1);
    write(
        root.path(),
        "core_conformance.slices.hgl",
        &CORES_SLICES.replace(by_name, in_brackets),
    );
    write(
        root.path(),
        "examples.slices.hgl",
        hgl_test_paths::fixture!("crates/hgl_parser/tests/fixtures/slices/slices.hgl"),
    );
    // GEN-21h: a connection supplies the sequence or the bounds.
    write(
        root.path(),
        "demo.graph_slices.hgl",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.graph_slices.hgl"),
    );
    write(
        root.path(),
        "examples.composition_slices.hgl",
        hgl_test_paths::fixture!("crates/hgl_parser/tests/fixtures/slices/composition_slices.hgl"),
    );
    fixtures::run(root.path(), false);
}

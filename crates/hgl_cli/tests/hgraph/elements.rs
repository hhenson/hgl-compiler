//! `x[i]` of a `str`, of a `bytes` and of a window in a graph on the native
//! hgraph target (EXPR-7, GEN-19d, GEN-19e, GEN-21a condition 7; #2935). The
//! octets of a `bytes` in several blocks are in `octets`.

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

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn elements_run_on_the_sdk() {
    passes(
        "demo.elements",
        include_str!("../fixtures/demo.elements.hgl"),
    );
}

/// EXPR-35: the slices that call nothing, of a tuple and of a fixed list.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn slices_run_on_the_sdk() {
    passes("demo.slices", include_str!("../fixtures/demo.slices.hgl"));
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

/// GEN-21h: slices of a connection, and by one: the children put together, and
/// the lifted call that waits for the parts written.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn graph_slices_run_on_the_sdk() {
    passes(
        "demo.graph_slices",
        include_str!("../fixtures/demo.graph_slices.hgl"),
    );
    passes(
        "examples.composition_slices",
        include_str!("../../../hgl_parser/tests/fixtures/slices/composition_slices.hgl"),
    );
}

/// The specification's own two modules of an index, as hgl_spec `5f1436755` has them.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn the_specifications_elements_run_on_the_sdk() {
    passes(
        "examples.elements",
        include_str!("../fixtures/examples.elements.hgl"),
    );
    passes(
        "examples.composition_elements",
        include_str!("../fixtures/examples.composition_elements.hgl"),
    );
}

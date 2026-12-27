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

/// EXPR-35, IDX-10: the slices that call core's `slice`, those that Python's
/// were compared with among them.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn called_slices_run_on_the_sdk() {
    passes(
        "demo.called_slices",
        include_str!("../fixtures/demo.called_slices.hgl"),
    );
    passes(
        "examples.slices",
        include_str!("../fixtures/examples.slices.hgl"),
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

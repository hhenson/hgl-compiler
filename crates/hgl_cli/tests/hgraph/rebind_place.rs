//! EXPR-15: an assignment into a field of a `var` that holds a connection
//! rebinds the `var` to a new connection, and a `let` that took it before
//! keeps the one it took (#944). Run on the C++ SDK.

use super::{hgl_in, scratch, sdk_named, text, write};

/// EXPR-15: the issue's `adjusted` gives 102, not 202; a nested field, a
/// tuple position, a compound assignment and an ordinary value rebind the
/// same way; and the other field keeps its own ticks.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_field_assignment_rebinds_the_var_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("rebind-place");
    let file = write(
        &root,
        "demo.rebind_place.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/demo.rebind_place.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(stdout.contains("rejection cases: 0 passed, 0 failed\n"));
    assert!(
        stdout.ends_with("executable cases: 7 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// EXPR-2, CTRL-4, CTRL-11, CTRL-14: compile and run both capture orders
/// and both orders of a nullable comparison that rebinds its operand.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn graph_operands_capture_at_their_evaluation_point() {
    if !sdk_named() {
        return;
    }
    let root = scratch("ordered-bindings");
    let file = write(
        &root,
        "demo.ordered_bindings.hgl",
        include_str!("../fixtures/demo.ordered_bindings.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 3 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

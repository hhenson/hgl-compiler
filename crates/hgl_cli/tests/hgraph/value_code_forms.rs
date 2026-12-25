//! Value code that the native hgraph target once declined (#2661): an arm
//! that returns inside a value (CTRL-10, CTRL-5), and an endpoint operation on
//! an input an anonymous function captures (FN-14, TIME-9).

use super::{hgl_in, scratch, sdk_named, text, write};

/// Runs the `count` tests of the fixture `source`.
fn runs(name: &str, source: &str, count: usize) {
    if !sdk_named() {
        return;
    }
    let root = scratch(name);
    let file = write(&root, &format!("demo.{name}.hgl"), source);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(
        stdout.ends_with(&format!(
            "executable cases: {count} passed, 0 failed, 0 not run\n"
        )),
        "{stdout}{}",
        text(&output.stderr)
    );
}

/// CTRL-10, CTRL-5: a block or an `if` read as a value whose arm returns.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn values_with_an_arm_that_returns_run_on_the_sdk() {
    runs(
        "returning_values",
        include_str!("../fixtures/demo.returning_values.hgl"),
        4,
    );
}

/// FN-14, TIME-9, TIME-5: `valid`, `modified` and the other operations on a
/// captured input, in a handler and in `stop`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn operations_on_captured_inputs_run_on_the_sdk() {
    runs(
        "captured_endpoints",
        include_str!("../fixtures/demo.captured_endpoints.hgl"),
        15,
    );
}

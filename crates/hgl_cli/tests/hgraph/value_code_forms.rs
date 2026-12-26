//! Value code that the native hgraph target once declined (#2661): an arm
//! that returns inside a value (CTRL-10, CTRL-5), an endpoint operation on
//! an input an anonymous function captures (FN-14, TIME-9), and an assignment
//! to a position or an entry of `out` (TIME-7, GEN-20), and an optional window
//! or atomic input (UNIT-8, TYPE-14), and a lifted helper that takes a format
//! pattern (FN-6, FMT-3), and a graph's direct call of an anonymous function
//! that a connection reaches (FN-7).

use super::formatting::run_test_case;
use super::{argument, hgl_in, scratch, sdk_named, text, write};

/// Runs the `count` tests of the fixture `source`.
fn runs(name: &str, source: &str, count: usize) {
    if !sdk_named() {
        return;
    }
    let root = scratch(name);
    let file = write(&root, &format!("demo.{name}.hgl"), source);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    let stderr = text(&output.stderr);
    assert!(output.status.success(), "{stdout}{stderr}");
    assert!(
        stdout.ends_with(&format!(
            "executable cases: {count} passed, 0 failed, 0 not run\n"
        )),
        "{stdout}{stderr}"
    );
}

/// CTRL-10, CTRL-5: a block or an `if` read as a value whose arm returns.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn values_with_an_arm_that_returns_run_on_the_sdk() {
    runs(
        "returning_values",
        include_str!("../fixtures/demo.returning_values.hgl"),
        5,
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

/// TIME-7, GEN-20, EXPR-3: `out[i] = v` and `out[key] = v`, alone and on a
/// longer path; the failures of an index and of a write after an `invalidate`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn places_in_out_run_on_the_sdk() {
    runs(
        "places_in_out",
        include_str!("../fixtures/demo.places_in_out.hgl"),
        21,
    );
}

/// UNIT-8, TYPE-14, TST-5: an optional window or atomic input is never valid
/// where it is left out or given `null`, and is the input itself where a
/// connection or a trace is given.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn optional_windows_and_atomics_run_on_the_sdk() {
    runs(
        "left_out_inputs",
        include_str!("../fixtures/demo.left_out_inputs.hgl"),
        18,
    );
}

/// FN-6, FMT-3, DBG-1: a lifted call of a helper whose pattern is a constant,
/// and the lines `debug_print` writes of connections it has no graph
/// candidate for (#1570).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn lifted_patterns_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("lifted_patterns");
    let source = include_str!("../fixtures/demo.lifted_patterns.hgl");
    let file = write(&root, "demo.lifted_patterns.hgl", source);
    let kept = root.join("build");
    let arguments = ["test", &file, "--target", "hgraph", "--keep"];
    let kept_at = argument(&kept);
    let output = hgl_in(&[&arguments[..], &[&kept_at]].concat(), &[], &[]);
    let stdout = text(&output.stdout);
    let stderr = text(&output.stderr);
    assert!(output.status.success(), "{stdout}{stderr}");
    assert!(
        stdout.contains("executable cases: 8 passed, 0 failed, 0 not run\n"),
        "{stdout}{stderr}"
    );
    let results = root.join("results");
    for (case, expected) in [
        ("sinks", "a 1\nb 1\na 2\nb 2\n"),
        ("a_list", "v [1]\nv [2]\n"),
        (
            "two_dates",
            "book [7] on 2026-01-05\nbook [9] on 2026-01-05\nbook [9] on 2026-01-06\n",
        ),
    ] {
        let output = run_test_case(&kept, &results, "demo.lifted_patterns", case);
        assert!(output.status.success(), "{case}: {}", text(&output.stderr));
        assert_eq!(text(&output.stdout), expected, "{case}");
    }
}

/// FN-7: a graph's direct call of an anonymous function that is given a
/// connection is composed as a `fn` is (#1587).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn direct_calls_in_a_graph_run_on_the_sdk() {
    runs(
        "direct_graph_calls",
        include_str!("../fixtures/demo.direct_graph_calls.hgl"),
        22,
    );
}

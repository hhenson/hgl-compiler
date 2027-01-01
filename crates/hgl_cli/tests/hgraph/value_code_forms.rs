//! Check the lines printed by lifted format patterns on the hgraph SDK.

use super::formatting::printed_cases;
use super::sdk_named;

/// FN-6, FMT-3, DBG-1: a lifted call of a helper whose pattern is a constant,
/// and the lines `debug_print` writes of connections it has no graph
/// candidate for (#1570).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn lifted_patterns_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let source = hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.lifted_patterns.hgl");
    let run = printed_cases("lifted_patterns", "demo.lifted_patterns", source, 8);
    for (case, expected) in [
        ("sinks", "a 1\nb 1\na 2\nb 2\n"),
        ("a_list", "v [1]\nv [2]\n"),
        (
            "two_dates",
            "book [7] on 2026-01-05\nbook [9] on 2026-01-05\nbook [9] on 2026-01-06\n",
        ),
    ] {
        assert_eq!(run(case), expected, "{case}");
    }
}

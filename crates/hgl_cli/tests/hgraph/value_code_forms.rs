//! Check the lines printed by lifted format patterns on the hgraph SDK.

use super::formatting::run_test_case;
use super::{argument, hgl_in, scratch, sdk_named, text, write};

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

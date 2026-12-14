//! The ordinary empty tuple, its type and its packs, run on the SDK.

use super::{hgl_in, scratch, sdk_named, text, write};

/// EXPR-8 and GEN-10: `()` and `tuple<>` behave as ordinary values and
/// pack bindings where the hgraph target runs them, and a struct that
/// takes a type pack holds the tuple the pack makes (#1689).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn empty_tuple_cases_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("empty-tuples");
    let file = write(
        &root,
        "demo.empty_tuples.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/demo.empty_tuples.hgl"),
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
        stdout.ends_with("executable cases: 4 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

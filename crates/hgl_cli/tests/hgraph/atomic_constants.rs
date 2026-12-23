//! An ordinary struct wired as the constant of an `atomic` connection, run
//! on the hgraph target (FN-3, TYPE-9, hgl-compiler#2374).

use super::{hgl_in, scratch, sdk_named, text, write};

/// FN-3, TYPE-9, hgl-compiler#2374: a constructor, a constant, a `const`
/// parameter, a keyed literal and a call, given to a graph, a node, a result,
/// a binding, a branch and an operator where an `atomic` is expected.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_atomic_constant_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("atomic-constants");
    let file = write(
        &root,
        "src/demo.atomic_constants.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/demo.atomic_constants.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 6 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

//! Traces, constant connections and reads of the temporal forms that the
//! hgraph target once declined, run on it (hgl-compiler#2659).

use super::{hgl_in, scratch, sdk_named, text, write};

/// TST-5, TYPE-9, TYPE-16, EXPR-7, TIME-7, FN-3: a trace of a collection of
/// atomics or of structs (#1429, #1602), a position of an atomic tuple or list
/// (#1404), an endpoint with no child (#1173), and a constant connection of a
/// null, a growing list or a struct (#449, #818).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn traces_constants_and_positions_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("temporal-forms");
    for (name, program) in [
        (
            "demo.atomic_traces.hgl",
            include_str!("../fixtures/demo.atomic_traces.hgl"),
        ),
        (
            "demo.atomic_positions.hgl",
            include_str!("../fixtures/demo.atomic_positions.hgl"),
        ),
        (
            "demo.no_child.hgl",
            include_str!("../fixtures/demo.no_child.hgl"),
        ),
        (
            "demo.constant_connections.hgl",
            include_str!("../fixtures/demo.constant_connections.hgl"),
        ),
    ] {
        write(&root, name, program);
    }
    let root = root.to_str().expect("a scratch path is UTF-8");
    let output = hgl_in(&["test", root, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    let passed = "executable cases: 23 passed, 0 failed, 0 not run\n";
    assert!(
        output.status.success() && stdout.ends_with(passed),
        "{stdout}{}",
        text(&output.stderr)
    );
}

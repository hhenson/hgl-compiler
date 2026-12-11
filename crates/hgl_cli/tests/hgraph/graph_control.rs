//! Exercise lowered graph selections and composition loops on the hgraph SDK.

use super::{hgl_in, scratch, sdk_named, text, write};

/// CTRL-4, CTRL-13, CTRL-14 and CTRL-15: run the issue's two traces and
/// check that a selected switch field can tick without its sibling.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn selection_outputs_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("selection-outputs");
    for (name, source) in [
        (
            "audit.multiple_bindings.hgl",
            include_str!("../../../hgl_hgraph/tests/fixtures/audit.multiple_bindings.hgl"),
        ),
        (
            "audit.var_and_value.hgl",
            include_str!("../../../hgl_hgraph/tests/fixtures/audit.var_and_value.hgl"),
        ),
    ] {
        write(&root, name, source);
    }
    let output = hgl_in(
        &["test", &root.to_string_lossy(), "--target", "hgraph"],
        &[],
        &[],
    );
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 18 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// CTRL-15 and FN-19: run the original nonlocal loop, a rebound source
/// local and an ordered fitted pack on hgraph.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn fixed_list_loop_sources_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("fixed-list-loop-sources");
    let file = write(
        &root,
        "audit.loop_nonlocal.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/audit.loop_nonlocal.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 3 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// CTRL-5, CTRL-15: select the first pass, a later pass, or the graph tail.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn temporal_loop_returns_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("temporal-loop-returns");
    let file = write(
        &root,
        "audit.temporal_loop_return.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/audit.temporal_loop_return.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 5 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// CTRL-2, CTRL-6, FN-9, ERR-5: a wiring-time miss raises `switch.unmatched`
/// when its temporal arm is selected. A default handles a miss in that arm.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn wiring_switch_in_a_temporal_arm_runs_on_selection() {
    if !sdk_named() {
        return;
    }
    let root = scratch("wiring-switch-in-temporal-arm");
    let file = write(
        &root,
        "audit.wiring_switch_in_temporal_arm.hgl",
        r#"module audit.wiring_switch_in_temporal_arm
fn partial(open: bool, const choice: i64) -> i64 {
    if open {
        switch choice { case 1: return 10 }
    }
    return 0
}

fn with_default(open: bool, const choice: i64) -> i64 {
    if open {
        switch choice {
            case 1: return 10
            default: return 20
        }
    }
    return 0
}

test unselected_miss {
    assert eval partial(open: [false], choice: 2) == [0]
}

test selected_arm {
    assert eval partial(open: [false, true, false], choice: 1) == [0, 10, 0]
    assert raises("switch.unmatched") { eval partial(open: [false, true], choice: 2) }
}

test selected_default {
    assert eval with_default(open: [false, true, false], choice: 2) == [0, 20, 0]
}
"#,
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
        stdout.ends_with("executable cases: 3 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

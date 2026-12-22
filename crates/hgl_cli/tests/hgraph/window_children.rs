//! Compiler integration for the hgraph representation of window children.

#[cfg(feature = "nightly")]
use super::argument;
use super::{hgl_in, scratch, sdk_named, text, write};

const PROGRAM: &str = include_str!("../fixtures/demo.window_children.hgl");

/// TYPE-11, TYPE-12 and TYPE-16: all five parent shapes and their deltas emit.
#[cfg(feature = "nightly")]
#[test]
fn temporal_window_children_emit() {
    let root = scratch("window-children-emit");
    let file = write(&root, "window_children.hgl", PROGRAM);
    let output = hgl_in(
        &["emit", "--out", &argument(&root.join("cpp")), &file],
        &[],
        &[],
    );
    assert!(output.status.success(), "{}", text(&output.stderr));
}

/// TYPE-11, TYPE-12, TYPE-16, END-9 and CTRL-2 on the pinned hgraph SDK.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn temporal_window_children_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("window-children");
    let file = write(&root, "window_children.hgl", PROGRAM);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.contains("executable cases: 9 passed, 0 failed, 0 not run"),
        "{stdout}"
    );
}

/// TYPE-11, CTRL-2, END-3, END-4, END-9 and MAP-10. Distinguish samples
/// from arrivals and discard history and exits on a clear or fresh producer.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn mapped_windows_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("mapped-windows");
    let file = write(
        &root,
        "mapped_windows.hgl",
        include_str!("../fixtures/demo.mapped_windows.hgl"),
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
        stdout.contains("executable cases: 37 passed, 0 failed, 0 not run"),
        "{stdout}"
    );
}

/// END-4, END-9, TYPE-11. Invalidate the producer's composite output and
/// reuse it directly, in a list position and through a keyed map slot.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn composite_window_invalidation_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("window-invalidation");
    let file = write(
        &root,
        "window_invalidation.hgl",
        include_str!("../fixtures/demo.window_invalidation.hgl"),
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
        stdout.contains("executable cases: 7 passed, 0 failed, 0 not run"),
        "{stdout}"
    );
}

/// TIME-7, TYPE-11 (#2307): a value assigned to a window's place arrives.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_value_assigned_to_a_window_place_arrives_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("window-places");
    let program = include_str!("../fixtures/demo.window_places.hgl");
    let file = write(&root, "window_places.hgl", program);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    let passed = "executable cases: 6 passed, 0 failed, 0 not run";
    assert!(stdout.contains(passed), "{stdout}{}", text(&output.stderr));
}

#[path = "map_children.rs"]
mod map_children;

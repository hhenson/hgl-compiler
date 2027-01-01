//! Compiler integration for the hgraph representation of window children.

#[cfg(feature = "nightly")]
use super::{argument, hgl_in, scratch, text, write};

#[cfg(feature = "nightly")]
const PROGRAM: &str = hgl_test_paths::fixture!(
    "crates/hgl_cli/tests/hgraph/fixtures/full/validity/demo.window_children.hgl"
);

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

#[path = "map_children.rs"]
mod map_children;

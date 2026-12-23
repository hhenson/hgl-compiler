//! Runs generic structs applied to an atomic struct on the hgraph SDK
//! (hgl-compiler#2593).

use super::{hgl_in, scratch, sdk_named, text, write};

/// TYPE-3, TYPE-9, TYPE-16, CSVC-7: `Box<atomic<Order>>` is published, read
/// whole and by its delta, wired by field and held in other forms, beside a
/// `Box<Order>` in the same program; and a `request` of a struct is
/// answered.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn generic_structs_of_an_atomic_struct_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("atomic-arguments");
    let file = write(
        &root,
        "atomic_arguments.hgl",
        include_str!("../fixtures/demo.atomic_arguments.hgl"),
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
        stdout.contains("executable cases: 4 passed, 0 failed, 0 not run"),
        "{stdout}"
    );
}

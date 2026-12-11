//! A temporal dictionary of atomic structs, `dict<K, atomic<S>>`, run on the
//! hgraph target (TYPE-9, TYPE-16, hgl-compiler#1224).

use super::{hgl_in, scratch, sdk_named, text, write};

/// TYPE-9, TYPE-16, TIME-7, hgl-compiler#1224: a temporal dictionary of
/// atomic structs builds and runs: published by delta and whole, an entry
/// read, its delta the whole struct, writes in one evaluation one change,
/// nested, and fed by a source to `map`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_dictionary_of_atomic_structs_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("atomic-struct-dict");
    let file = write(
        &root,
        "src/demo.atomic_struct_dict.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/demo.atomic_struct_dict.hgl"),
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
        stdout.ends_with("executable cases: 8 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

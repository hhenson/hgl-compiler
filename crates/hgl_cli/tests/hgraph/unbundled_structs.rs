//! Runs atomic collections of structs with no nominal bundle on the hgraph
//! SDK (#2906).

use super::{hgl_in, scratch, sdk_named, text, write};

/// TYPE-9: an atomic collection or tuple of a struct that hgraph has no
/// bundle of, for a field, for no field, for its generic parameters or for
/// holding itself (TYPE-6), compiles and crosses a connection whole: hgraph
/// registers a collection by its name, which the struct's own name is part
/// of, and a tuple by the scalar each position is.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn atomic_collections_of_unbundled_structs_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("unbundled-structs");
    let file = write(
        &root,
        "demo.unbundled_structs.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/demo.unbundled_structs.hgl"),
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

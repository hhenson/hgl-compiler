//! Runs the tuple-field struct regression on the hgraph SDK (#1815).

use super::{hgl_in, scratch, sdk_named, text, write};

/// TYPE-3, TYPE-9, TYPE-14, GEN-10: a struct with a tuple field, concrete
/// or of a type pack, is a node's result, an eval's trace, a hook's input
/// read by position and whole, an atomic struct's whole value, a pack
/// struct's nested tuple with a present and a null position packed and read
/// back whole, and a window's held value; its ordinary value is unchanged.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn tuple_fields_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("tuple-fields");
    let file = write(
        &root,
        "demo.tuple_fields.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/demo.tuple_fields.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    for name in [
        "a_struct_with_a_tuple_field_is_published",
        "a_pack_struct_with_a_tuple_field_is_published",
        "nested_positions_are_published",
        "a_pack_struct_whose_fields_hold_no_pack_is_published",
        "tuple_fields_are_read_by_position_and_whole",
        "an_atomic_struct_with_a_tuple_field",
        "a_pack_struct_with_a_nested_tuple_round_trips_whole",
        "a_window_holds_structs_with_tuple_fields",
        "ordinary_values_are_unchanged",
    ] {
        assert!(
            stdout.contains(&format!("passed   executable  demo.tuple_fields::{name}\n")),
            "{stdout}"
        );
    }
    assert!(
        stdout.ends_with("executable cases: 9 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

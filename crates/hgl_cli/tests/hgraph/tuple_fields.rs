//! Runs the tuple-field struct regression on the hgraph SDK (#1815).

use super::{hgl_in, scratch, sdk_named, text, write};

/// TYPE-3, TYPE-9, TYPE-14, GEN-10: a struct with a tuple field, concrete
/// or of a type pack, is a node's result, an eval's trace, a hook's input
/// read by position and whole, an atomic struct's whole value, a pack
/// struct's nested tuple with a present and a null position packed and read
/// back whole, a window's held value, and a window position of a generic
/// struct's tuple, of a pack and of a type parameter, beside a concrete one,
/// held in another struct (TYPE-11); its ordinary value is unchanged. A
/// struct holding a computed window maximum, which is no temporal value,
/// still compiles.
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
        "a_parameter_after_the_pack_is_published",
        "a_value_parameter_after_the_pack",
        "an_empty_pack_struct_is_published",
        "a_window_position_keeps_its_extent",
        "a_held_struct_keeps_its_window_extents",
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
        stdout.ends_with("executable cases: 14 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// GEN-10: a struct whose type pack takes no type is named as the analyser
/// writes it, `Tagged`, in a trace's value and its delta, and one with a
/// parameter after its pack with its arguments as written, though the C++
/// template takes the pack last (#2368).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn pack_structs_are_named_as_written_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("empty-pack-name");
    let file = write(
        &root,
        "demo.empty_pack.hgl",
        concat!(
            "module demo.empty_pack\n",
            "\n",
            "struct Tagged<...Ts> { value: i64 }\n",
            "\n",
            "fn tag(size: i64) -> Tagged {\n",
            "    when { return Tagged(value: size) }\n",
            "}\n",
            "\n",
            "test a_mismatch_names_the_struct {\n",
            "    assert eval tag(size: [1]) == [Tagged(value: 2)]\n",
            "}\n",
            "\n",
            "struct Labelled<...Ts, U> { value: U }\n",
            "\n",
            "fn mark(size: i64) -> Labelled<str, bool, i64> {\n",
            "    when { return Labelled<str, bool, i64>(value: size) }\n",
            "}\n",
            "\n",
            "test a_mismatch_names_the_arguments_in_order {\n",
            "    assert eval mark(size: [1]) == [Labelled<str, bool, i64>(value: 2)]\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.contains(
            "the eval has delta<demo.empty_pack::Tagged>(value: 1), holding demo.empty_pack::Tagged(value: 1), and the trace written out has demo.empty_pack::Tagged(value: 2)"
        ),
        "{stdout}"
    );
    assert!(
        stdout.contains("demo.empty_pack::Labelled<str, bool, i64>(value: 2)"),
        "{stdout}"
    );
}

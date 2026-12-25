//! A struct that is a connection and has a dictionary or a set as a field, run
//! on the hgraph target (TYPE-9, hgl-compiler#2834).

use super::{hgl_in, scratch, sdk_named, text, write};

/// Asserts that the `cases` tests of `program` all pass on hgraph.
fn runs(name: &str, program: &str, cases: usize) {
    if !sdk_named() {
        return;
    }
    let root = scratch(name);
    let file = write(&root, &format!("{name}.hgl"), program);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    let passed = format!("executable cases: {cases} passed, 0 failed, 0 not run");
    assert!(stdout.contains(&passed), "{stdout}{}", text(&output.stderr));
}

/// TYPE-9, TYPE-16, TIME-7, TIME-9, END-4: the field's own ticks, delta, writes
/// and invalidation, in a hook.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_dictionary_or_a_set_field_ticks_alone_on_the_sdk() {
    runs(
        "demo.keyed_fields",
        include_str!("../fixtures/demo.keyed_fields.hgl"),
        15,
    );
}

/// TYPE-9, EXPR-7, EXPR-15: the field as a connection in a graph.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_dictionary_field_is_a_connection_on_the_sdk() {
    runs(
        "demo.keyed_field_graphs",
        include_str!("../fixtures/demo.keyed_field_graphs.hgl"),
        8,
    );
}

/// TYPE-9, SVC-5: such a struct in each place of a temporal value.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_struct_with_keyed_fields_is_written_in_each_place_on_the_sdk() {
    runs(
        "demo.keyed_field_places",
        include_str!("../fixtures/demo.keyed_field_places.hgl"),
        14,
    );
}

/// TYPE-1, TYPE-9: composite keys and entries of such a field.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn the_keys_and_entries_of_a_field_run_on_the_sdk() {
    runs(
        "demo.keyed_field_kinds",
        include_str!("../fixtures/demo.keyed_field_kinds.hgl"),
        19,
    );
}

/// FN-1, NUM-2: such a struct as a node's configuration, held wrapped where
/// it holds a result, which hgraph cannot hash.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_struct_with_keyed_fields_configures_a_node_on_the_sdk() {
    runs(
        "demo.keyed_field_configuration",
        include_str!("../fixtures/demo.keyed_field_configuration.hgl"),
        9,
    );
}

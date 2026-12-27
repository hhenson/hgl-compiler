//! Temporal forms that are one endpoint, as parts of others: a result, an
//! enum and an atomic in a list or a dictionary, keys that have parts, and a
//! list of sets, run on the hgraph target (TYPE-9, hgl-compiler#2642).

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

/// TYPE-1, EXPR-7, MAP-9, SVC-5: a key that is an enum, a struct, a tuple or a
/// list, read, wired, mapped and subscribed with.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn keys_with_parts_and_enum_entries_run_on_the_sdk() {
    runs(
        "demo.keyed_forms",
        include_str!("../fixtures/demo.keyed_forms.hgl"),
        8,
    );
}

/// TYPE-13, TYPE-14, FILT-6: a nullable result, and results in a list and a
/// dictionary.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn results_in_other_forms_run_on_the_sdk() {
    runs(
        "demo.result_forms",
        include_str!("../fixtures/demo.result_forms.hgl"),
        4,
    );
}

/// TYPE-9, TYPE-16: `atomic<V?>`, and an atomic in a list and a dictionary,
/// each published whole.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn atomics_in_other_forms_run_on_the_sdk() {
    runs(
        "demo.atomic_forms",
        include_str!("../fixtures/demo.atomic_forms.hgl"),
        7,
    );
}

/// TYPE-9, TIME-7: a list whose positions are sets or dictionaries.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn sets_and_dictionaries_in_a_list_run_on_the_sdk() {
    runs(
        "demo.nested_collections",
        include_str!("../fixtures/demo.nested_collections.hgl"),
        3,
    );
}

/// TIME-7, SET-1: writes that cancel in one evaluation give no tick.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn cancelled_writes_of_each_leaf_are_silent_on_the_sdk() {
    runs(
        "demo.staged_leaves",
        include_str!("../fixtures/demo.staged_leaves.hgl"),
        11,
    );
}

/// TIME-7, TYPE-16: a list position dropped and given again in one evaluation
/// is a new one.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_list_position_given_again_is_new_on_the_sdk() {
    runs(
        "demo.resized_lists",
        include_str!("../fixtures/demo.resized_lists.hgl"),
        13,
    );
}

/// TIME-7, TIME-9, TYPE-16: a list asks each position by its own form.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_list_asks_its_positions_by_their_forms_on_the_sdk() {
    runs(
        "demo.list_positions",
        include_str!("../fixtures/demo.list_positions.hgl"),
        11,
    );
}

/// ERR-12, TYPE-14: a nullable struct refined in a graph.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_nullable_struct_refines_in_a_graph_on_the_sdk() {
    runs(
        "demo.nullable_payloads",
        include_str!("../fixtures/demo.nullable_payloads.hgl"),
        3,
    );
}

/// TYPE-3, TYPE-9, TYPE-16, hgl-compiler#2778 (part 1): `atomic<Shape>`,
/// `dict<str, atomic<Shape>>`, `atomic<Box>` with an abstract field, and
/// `atomic<Round>` converted to `atomic<Shape>`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn atomic_abstract_structs_run_on_the_sdk() {
    runs(
        "demo.atomic_abstract",
        include_str!("../fixtures/demo.atomic_abstract.hgl"),
        8,
    );
}

/// TYPE-3, TYPE-9 (#3854): nominal leaves through ordinary conversions,
/// fields, collections and a parent whose own delta cannot be written.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn abstract_bundle_boundaries_run_on_the_sdk() {
    runs(
        "demo.abstract_boundaries",
        include_str!("../fixtures/demo.abstract_boundaries.hgl"),
        9,
    );
}

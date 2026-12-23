//! A temporal dictionary whose entries are structs or lists, `dict<K, S>` and
//! `dict<K, list<V>>`, run on the hgraph target (TYPE-9, hgl-compiler#2708).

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

/// TYPE-9, TYPE-16, TIME-1, TIME-7, TIME-9: an entry published whole and in
/// part, removed and given again, read whole and by its parts, traced, wired
/// and mapped.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_dictionary_of_structs_or_lists_runs_on_the_sdk() {
    runs(
        "demo.composite_entries",
        include_str!("../fixtures/demo.composite_entries.hgl"),
        27,
    );
}

/// TYPE-9, TYPE-10, TYPE-11, TYPE-14: a window, an optional part, an atomic, a
/// fixed list and another struct, list or dictionary inside or around an entry.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn the_parts_of_a_struct_or_list_entry_run_on_the_sdk() {
    runs(
        "demo.composite_entry_parts",
        include_str!("../fixtures/demo.composite_entry_parts.hgl"),
        23,
    );
}

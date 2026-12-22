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

/// TIME-1, TYPE-9, TYPE-11 (#2235): a loop's items are values.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_loop_over_atomics_and_windows_binds_values_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("loop-items");
    let program = include_str!("../fixtures/demo.loop_items.hgl");
    let file = write(&root, "loop_items.hgl", program);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    let passed = "executable cases: 6 passed, 0 failed, 0 not run";
    assert!(stdout.contains(passed), "{stdout}{}", text(&output.stderr));
}

/// TYPE-9, TYPE-11, ERR-14 (#2402): a value read whole holds values.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_atomic_or_a_window_inside_a_value_is_its_value_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("inner-values");
    let program = include_str!("../fixtures/demo.inner_values.hgl");
    let file = write(&root, "inner_values.hgl", program);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    let passed = "executable cases: 7 passed, 0 failed, 0 not run";
    assert!(stdout.contains(passed), "{stdout}{}", text(&output.stderr));
}

/// TYPE-9, TIME-1, TIME-7 (#2433): a struct's atomic field is one endpoint.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_field_of_an_atomic_struct_is_one_endpoint_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("atomic-fields");
    let program = include_str!("../fixtures/demo.atomic_fields.hgl");
    let file = write(&root, "atomic_fields.hgl", program);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    let passed = "executable cases: 11 passed, 0 failed, 0 not run";
    assert!(stdout.contains(passed), "{stdout}{}", text(&output.stderr));
}

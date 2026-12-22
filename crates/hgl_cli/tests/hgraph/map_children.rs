//! A map's entries while their children have no value (hgl_core#640, #678).

use crate::{argument, hgl_in, scratch, sdk_named, text, write};

const START: &str = include_str!("../fixtures/demo.map_child_start.hgl");
const ROUTES: &str = include_str!("../fixtures/demo.map_child_routes.hgl");
const CHANGES: &str = include_str!("../fixtures/demo.map_child_changes.hgl");
const CLEAR: &str = include_str!("../fixtures/demo.map_child_clear.hgl");
const CLEAR_ROUTES: &str = include_str!("../fixtures/demo.map_child_clear_routes.hgl");

/// MAP-10, SET-1, CTRL-2: a child's dictionary has a writer that passes its
/// keys on, and so has a branch that can follow a map's silent result.
#[test]
fn a_dictionary_of_a_child_or_branch_has_its_own_writer() {
    let root = scratch("map-child-routes-emit");
    let file = write(&root, "demo.map_child_routes.hgl", ROUTES);
    let out = root.join("cpp");
    let emitted = hgl_in(&["emit", &file, "--out", &argument(&out)], &[], &[]);
    assert!(emitted.status.success(), "{}", text(&emitted.stderr));
    // The module is long enough to be written in several files.
    let mut files: Vec<_> = std::fs::read_dir(out.join("modules"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension().is_some_and(|found| found == "cpp")
                && path.to_string_lossy().contains("map_child_routes")
        })
        .collect();
    files.sort();
    let cpp: String = files
        .iter()
        .map(|path| std::fs::read_to_string(path).unwrap())
        .collect();
    let body = |graph: &str| {
        let start = format!("namespace n_::{graph}_hgl");
        let (_, body) = cpp.split_once(&start).unwrap();
        body.split_once("}  // namespace n_::").unwrap().0
    };
    let nested = body("nested");
    assert!(
        nested.contains("::hglrt::keyed_map_child_result<true>("),
        "{nested}"
    );
    let mixed = body("mixed");
    assert_eq!(
        mixed
            .matches("return ::hglrt::selected_dictionary(")
            .count(),
        2,
        "{mixed}"
    );
}

/// MAP-5, MAP-7, MAP-8, MAP-10, SET-1, TIME-3, TIME-7, TIME-9, TIME-10,
/// TYPE-11, END-7, END-9, CTRL-2: a key enters as its child starts and leaves
/// as it stops, and only what a child publishes gives the dictionary a value.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn entries_without_a_value_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("map-children");
    let start = write(&root, "demo.map_child_start.hgl", START);
    let routes = write(&root, "demo.map_child_routes.hgl", ROUTES);
    let output = hgl_in(&["test", &start, &routes, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.contains("executable cases: 62 passed, 0 failed, 0 not run"),
        "{stdout}"
    );
}

/// MAP-8, MAP-10, SET-1, TIME-7, TIME-9, TIME-10, END-5, END-7, CTRL-2: an
/// entry that loses its value is in the delta as removed and one that had none
/// is not, and a dictionary that takes the place of another leaves nothing of it.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn entries_that_lose_a_value_or_their_source_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("map-child-changes");
    let changes = write(&root, "demo.map_child_changes.hgl", CHANGES);
    let output = hgl_in(&["test", &changes, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.contains("executable cases: 20 passed, 0 failed, 0 not run"),
        "{stdout}"
    );
}

/// MAP-5, MAP-7, MAP-8, MAP-10, SET-1, FN-16, TIME-1, TIME-3, TIME-7, TIME-9,
/// TIME-10, TYPE-11, END-4, END-5, END-7: a live child that clears its value
/// keeps its key, and the readers and maps that follow it keep their state.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_cleared_entry_keeps_its_key_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("map-child-clear");
    let clear = write(&root, "demo.map_child_clear.hgl", CLEAR);
    let routes = write(&root, "demo.map_child_clear_routes.hgl", CLEAR_ROUTES);
    let output = hgl_in(&["test", &clear, &routes, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.contains("executable cases: 20 passed, 0 failed, 0 not run"),
        "{stdout}"
    );
}

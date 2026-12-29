//! A map's entries while their children have no value (hgl_core#640, #678).

use crate::{argument, hgl_in, scratch, text, write};

const ROUTES: &str = include_str!("fixtures/map_children/demo.map_child_routes.hgl");

/// MAP-10, SET-1, CTRL-2, FN-9: a child's dictionary has a writer that passes
/// its keys on, as do branches composed before the run or on selection.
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
        mixed.matches("::hglrt::selected_dictionary(").count(),
        2,
        "{mixed}"
    );
    let deferred = body("maybe");
    assert!(
        deferred.contains("::hglrt::deferred_composer("),
        "{deferred}"
    );
    assert!(
        deferred.contains("::hglrt::selected_child_result("),
        "{deferred}"
    );
}

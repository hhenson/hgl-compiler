//! A native `map` of a function that gives no result (MAP-10, #3149), built and
//! run on hgraph.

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
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    let passed = format!("executable cases: {cases} passed, 0 failed, 0 not run");
    assert!(stdout.contains(&passed), "{stdout}");
}

/// MAP-1, MAP-2, MAP-5 to MAP-10, FN-11, FN-14: a child for each key or
/// position, which starts, is updated, goes and comes back with fresh state,
/// under each join and the keys given, inside another map and in a branch. Its
/// failure fails the run.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn children_with_no_result_run_on_the_sdk() {
    runs(
        "demo.map_no_result",
        include_str!("../fixtures/demo.map_no_result.hgl"),
        13,
    );
}

/// MAP-7, MAP-10, SVC-3, SVC-13, SVC-51, FN-17: the children subscribe, request
/// and publish, over keys that come and go during the run.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn clients_in_children_with_no_result_run_on_the_sdk() {
    runs(
        "demo.map_no_result_services",
        include_str!("../fixtures/demo.map_no_result_services.hgl"),
        8,
    );
}

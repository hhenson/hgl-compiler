//! `if T is Round` (CTRL-16, hgl-compiler#2779), run on the SDK: each instance
//! is written with the branch its type selects.

use super::{hgl_in, scratch, sdk_named, text, write};

/// CTRL-16: the branch in a value function, a node, a graph, a pass over the
/// fields of a struct, and with a pack's member, there in each pass over its
/// keys too. The modules are those the analyser is tested with.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_test_of_a_type_runs_the_branch_it_selects_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("type-tests");
    let files = [
        (
            "is_tests.types.hgl",
            include_str!("../../../hgl_analyser/tests/analyser/fixtures/is_tests.types.hgl"),
        ),
        (
            "is_tests.bodies.hgl",
            include_str!("../../../hgl_analyser/tests/analyser/fixtures/is_tests.bodies.hgl"),
        ),
        (
            "is_tests.conditions.hgl",
            include_str!("../../../hgl_analyser/tests/analyser/fixtures/is_tests.conditions.hgl"),
        ),
    ]
    .map(|(name, module)| write(&root, name, module));
    let [types, bodies, conditions] = &files;
    let output = hgl_in(
        &["test", types, bodies, conditions, "--target", "hgraph"],
        &[],
        &[],
    );
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 3 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

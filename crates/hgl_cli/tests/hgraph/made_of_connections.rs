//! Values written out with connections in a graph (TYPE-5, TYPE-7, EXPR-8,
//! EXPR-9, EXPR-15, EXPR-17, EXPR-33) on the native hgraph target (#2658).

use super::{hgl_in, scratch, sdk_named, text, write};

/// Runs the `count` tests of the fixture `source`, each with its rule's trace.
fn runs(name: &str, source: &str, count: usize) {
    if !sdk_named() {
        return;
    }
    let root = scratch(name);
    let file = write(&root, &format!("demo.{name}.hgl"), source);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(
        stdout.ends_with(&format!(
            "executable cases: {count} passed, 0 failed, 0 not run\n"
        )),
        "{stdout}{}",
        text(&output.stderr)
    );
}

/// A struct, a tuple, a list, a set and a dictionary written out, an
/// element of a list assigned, and an enum's constructor.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn values_made_of_connections_run_on_the_sdk() {
    runs(
        "made_of_connections",
        include_str!("../fixtures/demo.made_of_connections.hgl"),
        36,
    );
}

/// EXPR-33, GEN-4a: a program's own candidate of `make_set_` and of
/// `make_dict_`, where the literal selects it.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_programs_candidates_make_the_literals_on_the_sdk() {
    runs(
        "made_by_candidates",
        include_str!("../fixtures/demo.made_by_candidates.hgl"),
        5,
    );
}

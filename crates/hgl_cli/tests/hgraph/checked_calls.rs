//! Calls that check clean, on the native hgraph target (#2660): a default a
//! candidate takes from its operator (GEN-6g, #1298), a `map` whose child
//! takes a `T?` (MAP-2, #1562), a requirement beside a type pack (GEN-16,
//! #1780), a `T` forwarded to a `T?` (TYPE-14, #788), a nullable operand in a
//! generic candidate (ERR-12, #588) and a lifted call that a constant selects
//! the instance of (GEN-2, #745).

use super::{hgl_in, scratch, sdk_named, text, write};

/// Runs the `count` tests of the fixture `source`.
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

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_operators_defaults_run_on_the_sdk() {
    runs(
        "inherited_defaults",
        include_str!("../fixtures/demo.inherited_defaults.hgl"),
        10,
    );
}

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn children_of_a_nullable_parameter_run_on_the_sdk() {
    runs(
        "nullable_children",
        include_str!("../fixtures/demo.nullable_children.hgl"),
        5,
    );
}

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn requirements_patterns_and_nullables_run_on_the_sdk() {
    runs(
        "checked_calls",
        include_str!("../fixtures/demo.checked_calls.hgl"),
        4,
    );
}

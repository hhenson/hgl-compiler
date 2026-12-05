//! FN-15: Calls with two `var` parameters bound to the same place and
//! `list<bool>` element mutation execute on the C++ SDK.

use super::{hgl_in, scratch, sdk_named, text, write};

/// Exact examples from issue #1005 (`audit.pvar_alias` and `audit.pvar_bit`).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn issue_1005_examples_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("issue-1005-examples");
    let alias = write(
        &root,
        "audit.pvar_alias.hgl",
        concat!(
            "module audit.pvar_alias\n",
            "const fn both(var a:i64,var b:i64) {a=11\n",
            "b=22}\n",
            "const fn changed()->i64 {var x=0\n",
            "both(x,x)\n",
            "return x}\n",
            "test copyout {assert changed()==22}\n",
        ),
    );
    let bit = write(
        &root,
        "audit.pvar_bit.hgl",
        concat!(
            "module audit.pvar_bit\n",
            "const fn set_flag(var v:bool) { v=true }\n",
            "const fn updated()->bool {var a=[false]\n",
            "set_flag(a[0])\n",
            " return a[0]}\n",
            "test changed { assert updated() }\n",
        ),
    );
    for file in [&alias, &bit] {
        let output = hgl_in(&["test", file, "--target", "cpp"], &[], &[]);
        let stdout = text(&output.stdout);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{file}: {stdout}{}",
            text(&output.stderr)
        );
        assert!(stdout.contains("rejection cases: 0 passed, 0 failed\n"));
        assert!(
            stdout.ends_with("executable cases: 1 passed, 0 failed, 0 not run\n"),
            "{file}: {stdout}"
        );
    }
}

/// Overlapping-place, parameter-order writeback, failure-preservation,
/// and `list<bool>` element mutation cases.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn shared_var_places_and_bool_list_elements_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("var-places");
    let file = write(
        &root,
        "demo.var_places.hgl",
        include_str!("../../../hgl_cpp/tests/fixtures/demo.var_places.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "cpp"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(stdout.contains("rejection cases: 0 passed, 0 failed\n"));
    assert!(
        stdout.ends_with("executable cases: 5 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

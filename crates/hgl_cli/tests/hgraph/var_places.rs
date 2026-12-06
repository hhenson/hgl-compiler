//! FN-15, EXPR-3: calls with two `var` parameters bound to the same
//! place, `list<bool>` element mutation, a field of an abstract struct
//! assigned and a dictionary's entry given to a `var` parameter execute on
//! the C++ SDK.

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
        let output = hgl_in(&["test", file, "--target", "hgraph"], &[], &[]);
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
        include_str!("../../../hgl_hgraph/tests/fixtures/demo.var_places.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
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

/// EXPR-3, FN-15: the examples of issue #943, a field of an abstract
/// struct assigned and a dictionary's entry given to a `var` parameter,
/// and the forms around them: a value copied before or after the field
/// is assigned is as it was, a missing entry fails with
/// `value.missing_key`, and entries under one dictionary write back in
/// parameter order.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn abstract_fields_and_dictionary_entries_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("mutable-places");
    let field = write(
        &root,
        "audit.var_abstract.hgl",
        concat!(
            "module audit.var_abstract\n",
            "abstract struct Base { x: i64 }\n",
            "struct Concrete : Base { y: i64 }\n",
            "const fn updated(input: Base) -> i64 {\n",
            "    var value: Base = input\n",
            "    value.x = 6\n",
            "    return value.x\n",
            "}\n",
            "test observed { assert updated(Concrete(x: 4, y: 5)) == 6 }\n",
        ),
    );
    let entry = write(
        &root,
        "audit.var_dictionary.hgl",
        concat!(
            "module audit.var_dictionary\n",
            "const fn bump(var item: i64) { item += 2 }\n",
            "const fn updated() -> i64 {\n",
            "    var values: dict<str, i64> = [\"k\": 4]\n",
            "    values[\"new\"] = 8\n",
            "    bump(values[\"k\"])\n",
            "    return values[\"k\"]\n",
            "}\n",
            "test observed { assert updated() == 6 }\n",
        ),
    );
    let forms = write(
        &root,
        "demo.mutable_places.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/demo.mutable_places.hgl"),
    );
    for (file, cases) in [(&field, 1), (&entry, 1), (&forms, 2)] {
        let output = hgl_in(&["test", file, "--target", "hgraph"], &[], &[]);
        let stdout = text(&output.stdout);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{file}: {stdout}{}",
            text(&output.stderr)
        );
        assert!(stdout.contains("rejection cases: 0 passed, 0 failed\n"));
        assert!(
            stdout.ends_with(&format!(
                "executable cases: {cases} passed, 0 failed, 0 not run\n"
            )),
            "{file}: {stdout}"
        );
    }
}

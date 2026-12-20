//! Value-code `any` and `any?` end-to-end on the hgraph C++ target
//! (hgl-compiler#1296; TYPE-1, TYPE-8, TYPE-14).

use super::{hgl_in, scratch, sdk_named, text, write};

const SOURCE: &str = concat!(
    "module audit.pany_values\n",
    "\n",
    "struct Holder {\n",
    "    v: any\n",
    "    o: any? = null\n",
    "}\n",
    "\n",
    "const fn same(p: any) -> bool => p == p\n",
    "const fn eq_any(a: any, b: any) -> bool => a == b\n",
    "const fn ne_any(a: any, b: any) -> bool => a != b\n",
    "const fn is_one(a: any) -> bool => a == 1\n",
    "const fn one_is(a: any) -> bool => 1 == a\n",
    "const fn is_missing(p: any? = null) -> bool => p == null\n",
    "const fn present_one() -> any? {\n",
    "    let x: any? = 1\n",
    "    return x\n",
    "}\n",
    "const fn any_is_null(p: any) -> bool => p == null\n",
    "const fn as_opt(p: any) -> any? => p\n",
    "const fn rebind() -> bool {\n",
    "    var x: any = 1\n",
    "    let first = x == 1\n",
    "    x = \"hi\"\n",
    "    return first && x == \"hi\" && x != 1\n",
    "}\n",
    "const fn copy_isolation() -> bool {\n",
    "    var xs: list<i64> = [1, 2]\n",
    "    let boxed: any = xs\n",
    "    xs[0] = 99\n",
    "    return boxed == [1, 2] && boxed != xs\n",
    "}\n",
    "const fn containers() -> bool {\n",
    "    let items: list<any> = [1, 1.0, \"hi\", true]\n",
    "    let entries: dict<str, any> = [\"i\": 1, \"f\": 1.0]\n",
    "    let pair: tuple<any, any> = (1, \"hi\")\n",
    "    let h = Holder(v: 1)\n",
    "    return items[0] == 1 && items[0] != items[1] && entries[\"i\"] != entries[\"f\"] && pair[0] == 1 && h.v == 1 && h.o == null\n",
    "}\n",
    "const fn unstable_set() -> set<any> => [1.0]\n",
    "const fn unstable_dict() -> dict<any, i64> => [1.0: 7]\n",
    "const fn stable_keys() -> bool {\n",
    "    let d: dict<any, i64> = [1: 10, \"1\": 20, true: 30]\n",
    "    return d[1] == 10 && d[\"1\"] == 20 && d[true] == 30\n",
    "}\n",
    "const fn box_item(items: list<i64>, idx: i64) -> any => items[idx]\n",
    "const fn eval_order_fails_left_first() -> bool {\n",
    "    let items: list<i64> = [1]\n",
    "    return box_item(items, 5) == (1 // 0)\n",
    "}\n",
    "const fn type_of(p: any) -> str => convert<str>(type(p))\n",
    "\n",
    "test issue_1296_programs {\n",
    "    assert same(1) == true\n",
    "    assert is_missing() == true\n",
    "    assert is_missing(1) == false\n",
    "    assert present_one() != null\n",
    "    assert any_is_null(1) == false\n",
    "    assert as_opt(1) != null\n",
    "}\n",
    "\n",
    "test exact_type_and_equality {\n",
    "    assert eq_any(1, 1) == true\n",
    "    assert eq_any(1, 1.0) == false\n",
    "    assert ne_any(1, 1.0) == true\n",
    "    assert eq_any(1, true) == false\n",
    "    assert eq_any(0, 0.0) == false\n",
    "    assert eq_any(\"1\", 1) == false\n",
    "    assert eq_any(0.0, -0.0) == true\n",
    "    assert eq_any(0.0 / 0.0, 0.0 / 0.0) == false\n",
    "    assert eq_any([1, 2], [1, 2]) == true\n",
    "    assert eq_any([1], [1.0]) == false\n",
    "    assert is_one(1) == true\n",
    "    assert is_one(1.0) == false\n",
    "    assert one_is(1) == true\n",
    "    assert one_is(1.0) == false\n",
    "    assert type_of(1) == \"any\"\n",
    "}\n",
    "\n",
    "test ownership_and_containers {\n",
    "    assert rebind() == true\n",
    "    assert copy_isolation() == true\n",
    "    assert containers() == true\n",
    "    assert stable_keys() == true\n",
    "}\n",
    "\n",
    "test unstable_keys_fail {\n",
    "    assert raises(\"key.unstable\") { let _s = unstable_set() }\n",
    "    assert raises(\"key.unstable\") { let _d = unstable_dict() }\n",
    "    assert raises(\"value.index_out_of_range\") { let _b = eval_order_fails_left_first() }\n",
    "}\n",
);

/// TYPE-1, TYPE-8, TYPE-14: value-code `any` and `any?` compile and execute
/// on the hgraph C++ SDK.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn any_and_nullable_any_run_in_value_code_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("any-values-sdk");
    let source = write(&root, "audit.pany_values.hgl", SOURCE);
    let output = hgl_in(&["test", &source, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 4 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

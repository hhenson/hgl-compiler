//! Nullable structs with optional, nested-struct and atomic-struct fields
//! through the hgraph SDK driver (TYPE-14, TYPE-15, TYPE-16, #1234).

use super::{hgl_in, scratch, sdk_named, text, write};

/// TYPE-14, TYPE-15, TYPE-16: a nullable of a struct with optional fields,
/// nested struct fields (including nested optionals) and atomic struct fields
/// replays, records, tests against null, refines and applies partial field
/// deltas on the hgraph SDK (#1234).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_nullable_struct_with_optional_and_nested_fields_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("nullable_struct_compound");
    let file = write(
        &root,
        "src/audit/nullable_struct_compound.hgl",
        concat!(
            "module audit.nullable_struct_compound\n",
            "enum Side { buy, sell }\n",
            "struct Tagged {\n",
            "    amount: i64\n",
            "    tag: i64?\n",
            "    side: Side?\n",
            "}\n",
            "struct Nested {\n",
            "    id: i64\n",
            "    inner: Tagged\n",
            "    note: str?\n",
            "}\n",
            "struct Wrapped {\n",
            "    inner: atomic<Tagged>\n",
            "    size: i64\n",
            "}\n",
            "fn hold_tagged(value: Tagged?) -> Tagged? => value\n",
            "fn hold_nested(value: Nested?) -> Nested? => value\n",
            "fn hold_wrapped(value: Wrapped?) -> Wrapped? => value\n",
            "fn read_tag(value: Tagged?) -> i64 {\n",
            "    when value != null {\n",
            "        if value.tag != null { return value.tag }\n",
            "        return -1\n",
            "    }\n",
            "}\n",
            "fn drive_tagged() -> Tagged? {\n",
            "    yield 0s: Tagged(amount: 10, tag: 42, side: Side.buy)\n",
            "    yield 1s: delta<Tagged>(tag: delta<i64?>())\n",
            "    yield 1s: delta<Tagged>(side: delta<Side?>(value: Side.sell))\n",
            "    yield 1s: null\n",
            "    yield 1s: Tagged(amount: 20, tag: null, side: null)\n",
            "}\n",
            "fn drive_nested() -> Nested? {\n",
            "    yield 0s: Nested(id: 1, inner: Tagged(amount: 10, tag: 42, side: Side.buy), note: \"a\")\n",
            "    yield 1s: delta<Nested>(inner: delta<Tagged>(amount: 11, tag: delta<i64?>()))\n",
            "    yield 1s: delta<Nested>(note: delta<str?>())\n",
            "    yield 1s: null\n",
            "    yield 1s: Nested(id: 2, inner: Tagged(amount: 20, tag: null, side: null), note: \"b\")\n",
            "}\n",
            "fn drive_wrapped() -> Wrapped? {\n",
            "    yield 0s: Wrapped(inner: Tagged(amount: 1, tag: 2, side: Side.buy), size: 5)\n",
            "    yield 1s: delta<Wrapped>(inner: Tagged(amount: 9, tag: null, side: Side.sell))\n",
            "    yield 1s: null\n",
            "}\n",
            "test tagged_replay {\n",
            "    assert eval hold_tagged(value: [Tagged(amount: 4, tag: 7, side: Side.buy), null, Tagged(amount: 6, tag: null, side: null)]) == [Tagged(amount: 4, tag: 7, side: Side.buy), null, Tagged(amount: 6, tag: null, side: null)]\n",
            "}\n",
            "test tagged_refine {\n",
            "    assert eval read_tag(value: [Tagged(amount: 4, tag: 7, side: Side.buy), null, Tagged(amount: 6, tag: null, side: null)]) == [7, _, -1]\n",
            "}\n",
            "test tagged_deltas {\n",
            "    assert eval drive_tagged() == [\n",
            "        0s: Tagged(amount: 10, tag: 42, side: Side.buy),\n",
            "        1s: Tagged(amount: 10, tag: null, side: Side.buy),\n",
            "        2s: Tagged(amount: 10, tag: null, side: Side.sell),\n",
            "        3s: null,\n",
            "        4s: Tagged(amount: 20, tag: null, side: null),\n",
            "    ]\n",
            "}\n",
            "test nested_replay {\n",
            "    assert eval hold_nested(value: [Nested(id: 1, inner: Tagged(amount: 4, tag: 7, side: Side.buy), note: \"x\"), null, Nested(id: 2, inner: Tagged(amount: 5, tag: null, side: null), note: null)]) == [Nested(id: 1, inner: Tagged(amount: 4, tag: 7, side: Side.buy), note: \"x\"), null, Nested(id: 2, inner: Tagged(amount: 5, tag: null, side: null), note: null)]\n",
            "}\n",
            "test nested_deltas {\n",
            "    assert eval drive_nested() == [\n",
            "        0s: Nested(id: 1, inner: Tagged(amount: 10, tag: 42, side: Side.buy), note: \"a\"),\n",
            "        1s: Nested(id: 1, inner: Tagged(amount: 11, tag: null, side: Side.buy), note: \"a\"),\n",
            "        2s: Nested(id: 1, inner: Tagged(amount: 11, tag: null, side: Side.buy), note: null),\n",
            "        3s: null,\n",
            "        4s: Nested(id: 2, inner: Tagged(amount: 20, tag: null, side: null), note: \"b\"),\n",
            "    ]\n",
            "}\n",
            "test wrapped_deltas {\n",
            "    assert eval drive_wrapped() == [\n",
            "        0s: Wrapped(inner: Tagged(amount: 1, tag: 2, side: Side.buy), size: 5),\n",
            "        1s: Wrapped(inner: Tagged(amount: 9, tag: null, side: Side.sell), size: 5),\n",
            "        2s: null,\n",
            "    ]\n",
            "}\n",
            "test wrapped_replay {\n",
            "    assert eval hold_wrapped(value: [Wrapped(inner: Tagged(amount: 1, tag: 2, side: Side.buy), size: 5), null]) == [Wrapped(inner: Tagged(amount: 1, tag: 2, side: Side.buy), size: 5), null]\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert_eq!(
        stdout,
        "passed   executable  audit.nullable_struct_compound::tagged_replay\n\
         passed   executable  audit.nullable_struct_compound::tagged_refine\n\
         passed   executable  audit.nullable_struct_compound::tagged_deltas\n\
         passed   executable  audit.nullable_struct_compound::nested_replay\n\
         passed   executable  audit.nullable_struct_compound::nested_deltas\n\
         passed   executable  audit.nullable_struct_compound::wrapped_deltas\n\
         passed   executable  audit.nullable_struct_compound::wrapped_replay\n\
         rejection cases: 0 passed, 0 failed\n\
         executable cases: 7 passed, 0 failed, 0 not run\n"
    );
}

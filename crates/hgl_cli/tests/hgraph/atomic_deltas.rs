//! Deltas of a nullable composite atomic on the native hgraph target.

use super::{argument, hgl_in, scratch, sdk_named, text, write};

/// TYPE-16: `delta<atomic<W?>>` with composite W (list, struct, tuple)
/// builds and executes in C++, keeping a published null distinct from
/// no change in a struct's field and a tuple's position.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn atomic_nullable_composite_deltas_run_on_hgraph() {
    if !sdk_named() {
        return;
    }
    let root = scratch("atomic-nullable-composite-deltas");
    write(
        &root,
        "src/demo.atomic-deltas.hgl",
        concat!(
            "module demo.atomic_deltas\n",
            "struct Quote { bid: i64 }\n",
            "struct Page {\n",
            "    lines: atomic<list<i64>?>\n",
            "    quote: atomic<Quote?>\n",
            "    title: str\n",
            "}\n",
            "const fn own_null() -> delta<atomic<list<i64>?>> => delta<atomic<list<i64>?>>()\n",
            "const fn own_value() -> delta<atomic<list<i64>?>> => delta<atomic<list<i64>?>>(value: [1, 2])\n",
            "const fn own_bare() -> delta<atomic<list<i64>?>> => [1, 2]\n",
            "const fn page_unchanged() -> delta<Page> => delta<Page>()\n",
            "const fn page_null() -> delta<Page> => delta<Page>(lines: delta<atomic<list<i64>?>>())\n",
            "const fn page_bare() -> delta<Page> => delta<Page>(lines: [1, 2], quote: Quote(bid: 7))\n",
            "const fn tup_unchanged() -> delta<tuple<atomic<list<i64>?>, str>> => (null, null)\n",
            "const fn tup_null() -> delta<tuple<atomic<list<i64>?>, str>> => (delta<atomic<list<i64>?>>(), null)\n",
            "const fn tup_bare() -> delta<tuple<atomic<list<i64>?>, str>> => ([3, 4], \"ok\")\n",
            "test atomic_nullable_deltas {\n",
            "    assert own_null().value == null\n",
            "    assert own_value().value == [1, 2]\n",
            "    assert own_bare() == own_value()\n",
            "    assert own_null() != own_value()\n",
            "    assert delta<atomic<list<i64>?>>(value: null) == own_null()\n",
            "    assert page_unchanged().lines == null\n",
            "    assert page_null().lines != null\n",
            "    assert page_null().lines == own_null()\n",
            "    assert page_unchanged().lines != own_null()\n",
            "    let p_null_lines = page_null().lines\n",
            "    assert p_null_lines != null && p_null_lines.value == null\n",
            "    let p_bare = page_bare()\n",
            "    assert p_bare.lines == own_value()\n",
            "    assert p_bare.quote == delta<atomic<Quote?>>(value: Quote(bid: 7))\n",
            "    assert tup_unchanged()[0] == null\n",
            "    assert tup_null()[0] != null\n",
            "    assert tup_null()[0] == own_null()\n",
            "    assert tup_bare()[0] == delta<atomic<list<i64>?>>(value: [3, 4])\n",
            "    assert tup_bare()[1] == \"ok\"\n",
            "    let pair_d: delta<atomic<tuple<i64, str>?>> = delta<atomic<tuple<i64, str>?>>(value: (5, \"hi\"))\n",
            "    assert pair_d.value == (5, \"hi\")\n",
            "    assert delta<atomic<tuple<i64, str>?>>().value == null\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &argument(&root), "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 1 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

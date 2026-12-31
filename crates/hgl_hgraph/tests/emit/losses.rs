//! A delta that takes a part of a nullable struct, whose parts are endpoints.

use super::emit_with;

/// TYPE-9, TYPE-16i, #1605: a delta that removes a part of a nullable struct is
/// written wherever one of the struct is: returned, given to `out` by an arm,
/// widened from the struct's own delta (TYPE-16g), of a struct inside the
/// nullable, yielded, and as a trace cell.
#[test]
fn a_removal_of_a_part_of_a_nullable_is_written() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Pair {\n    a: i64\n    tag: i64?\n}\n",
                "struct Outer {\n    pair: Pair\n    n: i64\n}\n",
                "struct Own {\n    note: Pair?\n    n: i64\n}\n",
                "fn gone(x: i64) -> Pair? { when { return delta<Pair?>(value: delta<Pair>(removed: {\"a\",})) } }\n",
                "fn wide(x: i64) -> Pair? { when { return delta<Pair>(removed: {\"a\",}) } }\n",
                "fn deep(x: i64) -> Outer? { when { return delta<Outer>(pair: delta<Pair>(removed: {\"a\",})) } }\n",
                "fn chosen(x: i64) -> Pair? { inject out\n",
                "    when { out = if x > 1 { delta<Pair>(a: 1) } else { delta<Pair>(removed: {\"a\",}) } } }\n",
                "fn inside(x: i64) -> list<Own> {\n",
                "    when { return delta<list<Own>>(updated: {0: delta<Own>(note: delta<Pair>(removed: {\"a\",}))}) } }\n",
                "fn drive() -> Pair? { yield 0s: delta<Pair>(removed: {\"a\",}) }\n",
                "fn optional(x: i64) -> Pair? { when { return delta<Pair>(removed: {\"tag\",}) } }\n",
                "fn own(x: i64) -> Pair { when { return delta<Pair>(removed: {\"a\",}) } }\n",
                "fn kept(x: Pair?) -> Pair? => x\n",
                "test cell { assert eval kept(x: [delta<Pair>(removed: {\"a\",})]) == [_] }\n",
                "const A: str = \"a\"\n",
                "const ALIAS: str = A\n",
                "const ALL: set<str> = {\"a\",}\n",
                "fn named(x: i64) -> Pair? { when { return delta<Pair?>(value: delta<Pair>(removed: {A,})) } }\n",
                "fn aliased(x: i64) -> Pair? { when { return delta<Pair>(removed: {ALIAS,}) } }\n",
                "fn all(x: i64) -> Pair? { when { return delta<Pair>(removed: ALL) } }\n",
                "fn generic<const K: str>(x: i64) -> Pair? { when { return delta<Pair>(removed: {K,}) } }\n",
                "fn instance(x: i64) -> Pair? => generic<\"a\">(x)\n",
                "fn paired(x: i64) -> tuple<Pair?, i64> { when { return (delta<Pair>(removed: {\"a\",}), null) } }\n",
                "fn live(x: str) -> Pair? { when { return delta<Pair>(removed: {x,}) } }\n",
                "fn own_named(x: i64) -> Pair { when { return delta<Pair>(removed: {A,}) } }\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    assert_eq!(emitted.blocked("cell"), None);
}

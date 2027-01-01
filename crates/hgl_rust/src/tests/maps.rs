//! `map` over dictionaries as text (`graphs::maps`). The driver's `generated::maps`
//! compiles and runs programs of it.

use crate::tests::module;

/// A node, and `source` after it.
fn written(source: &str) -> (String, Vec<String>) {
    module(&format!(
        "module m
fn above(x: i64, const low: i64) -> i64 {{ when valid(x) {{ if x > low {{ return x }} }} }}
{source}"
    ))
}

/// Each of `parts` is in `text`.
fn holds(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// FN-3, MAP-2, MAP-9, EXPR-2: the arguments are taken in the order written, and the member
/// has its own entry, the key and the value of a setting.
#[test]
fn a_map_has_a_closure_for_its_member() {
    let (text, said) = written(
        "fn placed(key: str, x: i64, y: i64) -> i64 => x + y
fn sums(xs: dict<str, i64>, y: i64) -> dict<str, i64> => map(placed, y: y, x: xs)
fn highs(xs: dict<str, i64>, const low: i64) -> dict<str, i64> => map(above, xs, low)
",
    );
    assert_eq!(said, [""; 0]);
    let sums = "    let member2 = y;
    let member1 = xs;
    let temp0 = wiring.map(const { &::hgl_engine::NodeDesc { name: \"map\", at: crate::at(4) } }, \
::hgl_engine::Join::Inner, (member1, ), |wiring, (member1, )| {
        let member0 = wiring.key::<::hgl_engine::types::Str>();
        let member2 = wiring.outer(member2);
        let result = { let Some(_graph) = wiring.enter_graph(crate::at(4)) else { return wiring.silent::<i64>(); }; crate::placed(wiring, member0, member1, member2) };
        wiring.owned(result)
    });
    if wiring.failure().is_some() {
";
    let highs = "|wiring, (member0, )| {
        let result = crate::above(wiring, member0, member1);
";
    holds(&text, &[sums, highs]);
}

/// FN-3, FN-14, FN-17: a function written in place is one of its own in that of the graph,
/// with what it captures after its parameters.
#[test]
fn a_function_written_in_place_takes_what_it_captures() {
    let (text, said) = written(
        "fn scaled(xs: dict<str, i64>, y: i64, const low: i64) -> dict<str, i64> =>
    map(fn(x: i64) => above(x, low) + y, xs)
",
    );
    assert_eq!(said, [""; 0]);
    let head = "fn anonymous0(wiring: &mut Wiring, x: Wire<i64>, ";
    assert_eq!(text.matches(head).count(), 1, "{text}");
    holds(
        &text,
        &[
            "let result = { let Some(_graph) = wiring.enter_graph(",
            "}; anonymous0(wiring, member0, member",
        ],
    );
}

/// FN-14, CTRL-7: a branch in such a function brings a captured `let` into its own wiring.
#[test]
fn a_branch_in_a_function_written_in_place_brings_a_captured_let() {
    let (text, said) = written(
        "fn offset(xs: dict<str, i64>, c: bool, y: i64) -> dict<str, i64> {
    let k = y + 1
    return map(fn(x: i64) => if c { x } else { x + k }, xs)
}
",
    );
    assert_eq!(said, [""; 0]);
    holds(&text, &["fn anonymous0(", "let k = wiring.outer(k);"]);
}

/// MAP-5: all literal joins take the same keys from one split dictionary.
#[test]
fn one_split_uses_its_own_keys_for_every_literal_join() {
    let (text, said) = written(
        "fn echo(x: i64) -> i64 => x
fn pick(d: dict<str, i64>) -> dict<str, i64> => map{join: .left}(echo, d)
fn either(d: dict<str, i64>) -> dict<str, i64> => map{join: .outer}(echo, d)
fn common(d: dict<str, i64>) -> dict<str, i64> => map{join: .inner}(echo, d)
",
    );
    assert_eq!(said, [""; 0]);
    assert_eq!(
        text.matches("Join::Inner, (member0, )").count(),
        3,
        "{text}"
    );
}

/// MAP-5: the join that the source says, of two dictionaries.
#[test]
fn a_join_is_that_of_the_source() {
    let (text, said) = written(
        "fn first(x: i64, y: i64) -> i64 { when valid([]) { return 1 } }
fn inner(xs: dict<str, i64>, ys: dict<str, i64>) -> dict<str, i64> => map(first, xs, ys)
fn outer(xs: dict<str, i64>, ys: dict<str, i64>) -> dict<str, i64> => map{join: .outer}(first, xs, ys)
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "Join::Inner, (member0, member1, )",
            "Join::Outer, (member0, member1, )",
        ],
    );
}

/// MAP-2, MAP-5: a set is split as the dictionary of its members, and explicit keys are
/// the first split of a left join, which the member does not have.
#[test]
fn sets_and_keys_are_splits() {
    let (text, said) = written(
        "fn same(x: i64) -> i64 => x
fn both(x: i64, y: i64) -> i64 => x + y
fn three(x: i64, y: i64, z: i64) -> i64 => x + y + z
fn members(xs: set<i64>) -> dict<i64, i64> => map(same, xs)
fn keyed(xs: dict<str, i64>, ks: set<str>) -> dict<str, i64> => map{keys: ks}(same, xs)
fn left(xs: dict<str, i64>, ys: dict<str, i64>) -> dict<str, i64> => map{join: .left}(both, xs, ys)
fn many(xs: dict<str, i64>) -> dict<str, i64> => map(three, xs, xs, xs)
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "    let member0 = xs;\n    let member0 = wiring.members(member0);\n",
            "    let member1 = ks;\n    let member1 = wiring.members(member1);\n    let member0 = xs;\n",
            "Join::Left, (member1, member0, ), |wiring, (_, member0, )|",
            "Join::Left, (member0, member1, ), |",
            "Join::Inner, (member0, member1, member2, ), |",
        ],
    );
}

/// TYPE-5, MAP-2, MAP-10: an entry, a result and what all share can have parts or be a
/// collection, and a function can give nothing.
#[test]
fn a_member_has_and_gives_any_connection() {
    let (text, said) = written(
        "struct Quote { bid: i64 }
fn bid(q: Quote) -> i64 => q.bid
fn quoted(x: i64) -> Quote { when valid(x) { return Quote(bid: x) } }
fn found(x: i64, book: dict<str, i64>) -> i64 { when { return x + len(book) } }
fn check(x: i64) { when { let quotient = 7 // x } }
fn row(x: i64) -> dict<i64, i64> { inject out
    when { out[x] = x } }
fn size(xs: dict<i64, i64>) -> i64 { when { return len(xs) } }
fn bids(xs: dict<str, Quote>) -> dict<str, i64> => map(bid, xs)
fn quotes(xs: dict<str, i64>) -> dict<str, Quote> => map(quoted, xs)
fn shared(xs: dict<str, i64>, book: dict<str, i64>) -> dict<str, i64> => map(found, xs, book)
fn checks(xs: dict<str, i64>) { map(check, xs) }
fn rows(xs: dict<str, i64>) -> dict<str, dict<i64, i64>> => map(row, xs)
fn sizes(xs: dict<str, dict<i64, i64>>) -> dict<str, i64> => map(size, xs)
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "let member0 = wiring.entry_parts(member0);",
            "wiring.owned_parts::<::hgl_engine::composite::Both<",
            "let member1 = wiring.outer(member1);",
            "crate::check(wiring, member0);\n        wiring.silent::<()>()\n",
            "-> Wire<::hgl_engine::Dict<::hgl_engine::types::Str, ::hgl_engine::Dict<i64, i64>>>",
        ],
    );
}

/// MAP-6, MAP-9: a list that grows is split by position, and each join has the shortest,
/// the longest or the first.
#[test]
fn lists_are_split_by_position() {
    let (text, said) = written(
        "fn placed(key: i64, x: i64) -> i64 => key + x
fn both(x: i64, y: i64) -> i64 => x + y
fn listed(xs: list<i64>) -> list<i64> => map(placed, xs)
fn longest(xs: list<i64>, ys: list<i64>) -> list<i64> => map{join: .outer}(both, xs, ys)
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "xs: Wire<::hgl_engine::Dict<i64, i64>>",
            "wiring.map_positions(const",
            "let member0 = wiring.key::<i64>();",
            "Join::Outer, (member0, member1, ), |",
        ],
    );
}

/// TST-5, TYPE-16e: the trace of a list gives a new size or a count to reduce it by, and a
/// result is held to the size that a change names.
#[test]
fn a_trace_gives_the_size_of_a_list() {
    let (text, said) = written(
        "fn same(x: i64) -> i64 => x
fn listed(xs: list<i64>) -> list<i64> => map(same, xs)
test sized {
    assert eval listed([[1, 2], delta<list<i64>>(updated: {2: 5}), delta<list<i64>>(size_modified: -2)])
        == [[1, 2], [1, 2, 5], delta<list<i64>>(removed: {1, 2}, size_modified: 1)]
}
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "ListEdit::Whole(vec![1, 2])",
            "updated: vec![(2, 5)], removed: vec![], size_modified: None }",
            "updated: vec![], removed: vec![], size_modified: Some(-2) }",
            "updated: vec![], removed: vec![1, 2], size_modified: Some(1) }",
        ],
    );
}

/// MAP-7: over a fixed list it is wiring, a pass for each position, with its element, the
/// position, what all share and what the function captures (MAP-2, MAP-9, FN-14).
#[test]
fn a_fixed_list_is_wired_by_position() {
    let (text, said) = written(
        "fn twice(x: i64) -> i64 => x * 2
fn placed(key: i64, x: i64, by: i64) -> i64 => key * by + x
fn pair(x: i64) -> list<i64, 2> { when { return [x, x] } }
fn check(x: i64) { when { let quotient = 7 // x } }
fn doubled(xs: list<i64, 2>) -> list<i64, 2> => map(twice, xs)
fn placing(xs: list<i64, 2>, by: i64) -> list<i64, 2> => map(placed, xs, by)
fn pairs(xs: list<i64, 3>) -> list<list<i64, 2>, 3> => map(pair, xs)
fn captured(xs: list<i64, 2>, by: i64, const more: i64) -> list<i64, 2> =>
    map(fn(x: i64) => x + by + more, xs)
fn checks(xs: list<i64, 2>) { map(check, xs) }
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "let member0: &[Wire<i64>; 2] = xs;",
            "wiring.each_position::<_, 2>(|wiring, position| {",
            "let member0 = member0[position];",
            "wiring.replay::<i64>(vec![(0, position as i64)]);",
            "wiring.each_position::<_, 3>(",
            "crate::check(wiring, member0);",
        ],
    );
    assert_eq!(text.matches("wiring.each_position::<").count(), 5, "{text}");
}

/// EXPR-2, MAP-5: a written join is evaluated once, also over a fixed list, where it changes
/// nothing. One that can fail or print is refused and not left out. A literal does neither.
#[test]
fn a_join_of_a_fixed_list_is_not_left_out() {
    let (text, said) = written(
        "fn same(x: i64) -> i64 => x
fn known(xs: list<i64, 2>) -> list<i64, 2> => map{join: .outer}(same, xs)
",
    );
    assert_eq!(said, [""; 0]);
    holds(&text, &["wiring.each_position::<_, 2>("]);

    let (text, said) = written(
        "const fn choose(n: i64) -> Join {
    let quotient = 7 // n
    return .left
}
fn same(x: i64) -> i64 => x
fn check(x: i64) { when { let quotient = 7 // x } }
fn picked(xs: list<i64, 2>, const n: i64) -> list<i64, 2> => map{join: choose(n)}(same, xs)
fn checked(xs: list<i64, 2>, const n: i64) { map{join: choose(n)}(check, xs) }
",
    );
    for line in [9, 10] {
        let refused = format!("{line}: a `map` whose join is not known in the source");
        assert!(said.contains(&refused), "{refused}\n{said:?}");
    }
    assert!(!text.contains("each_position"), "{text}");
}

/// EXPR-17: a comprehension over a range is wiring too, a pass for each position. MAP-5,
/// EXPR-9: `keys` that are written out are a source that publishes once.
#[test]
fn a_comprehension_is_wired_and_literal_keys_publish_once() {
    let (text, said) = written(
        "fn twice(x: i64) -> i64 => x * 2
fn pairs(xs: list<i64, 2>) -> list<i64, 2> => [for i in 0..<2: twice(xs[i])]
fn only(xs: dict<i64, i64>) -> dict<i64, i64> => map{keys: {1, 2}}(twice, xs)
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "::hgl_engine::composite::place_of(2, ",
            "::hgl_engine::composite::collected::<_, 2>(passes_",
            "wiring.replay_edits::<::hgl_engine::Set<i64>>(vec![(0, \
             ::hgl_engine::collections::SetEdit::Whole(vec![1, 2]))])",
        ],
    );
}

/// Each form that is not written is named where it stands.
#[test]
fn the_other_maps_are_named() {
    let (_, said) = written(
        "fn same(x: i64) -> i64 => x
fn five(a: i64, b: i64, c: i64, d: i64, e: i64) -> i64 => a + b + c + d + e
fn many(xs: dict<str, i64>) -> dict<str, i64> => map(five, xs, xs, xs, xs, xs)
fn total(rows: dict<str, dict<i64, i64>>) -> i64 { when { return len(rows) } }
fn long(xs: list<list<i64>>) -> i64 { when { return len(xs) } }
fn rows(xs: list<i64>) -> list<list<i64, 2>> => map(pair, xs)
fn pair(x: i64) -> list<i64, 2> { when { return [x, x] } }
",
    );
    assert_eq!(
        said,
        [
            "5: a `map` over more than 4 collections, its `keys` among them",
            "6: the type `dict<str, dict<i64, i64>>` of the input `rows`",
            "7: the type `list<list<i64>>` of the input `xs`",
            "8: the type `list<list<i64, 2>>`",
        ]
    );
}

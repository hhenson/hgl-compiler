//! Nodes with a `ref` input or a `ref` result, by the record that both targets give.

use super::*;

/// FN-16, TIME-10, END-4, END-10, CTRL-2, CTRL-13, MAP-2, MAP-10: two inputs to choose from,
/// a repeat, a result that is cleared, an entry that leaves and comes back, a reference that is
/// given to a `ref` parameter, in a branch and in a member, what a branch gives of one, a part
/// of an input, and a timer. The test `references_on_the_sdk` of `hgl_cli` holds hgraph to the
/// same file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn references_have_one_record_on_both_targets() {
    matches_its_record("references/references.txt");
}

/// FN-16, END-10, TYPE-5 (#6048, #6050): independent struct fields keep their own reference
/// tracking, so a `ref` reader of `quote.bid` keeps following `price` even when `quote.ask`
/// comes from a key selection or a branch and changes alone.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn independent_struct_fields_keep_their_reference() {
    let source = "module m
struct Quote {
    bid: i64
    ask: i64
}
fn follow(x: i64) -> i64 { when { return x } }
fn saved(take: bool, ref x: i64) -> ref i64 { when modified(take) { return x } }
fn bid(take: bool, quote: Quote) -> i64 => follow(saved(take, quote.bid))
fn mixed_key(take: bool, price: i64, k: str, book: dict<str, Quote>) -> i64 =>
    bid(take, Quote(bid: price, ask: book[k].ask))
fn mixed_branch(take: bool, on: bool, price: i64, a: i64, b: i64) -> i64 =>
    bid(take, Quote(bid: price, ask: if on { a } else { b }))

test follows_bid_across_ask_changes {
    let q1 = Quote(bid: 1, ask: 10)
    let q2 = Quote(bid: 2, ask: 20)
    assert eval mixed_key(
        [true, _, _, _],
        [100, _, 101, _],
        [\"a\", \"b\", _, \"a\"],
        [{\"a\": q1, \"b\": q2}, _, _, _],
    ) == [100, _, 101, _]
}

test follows_bid_beside_branched_ask {
    assert eval mixed_branch(
        [true, _, _],
        [true, false, _],
        [10, _, 12],
        [1, 2, 3],
        [4, 5, 6],
    ) == [10, _, 12]
}
";
    record(scratch().path(), &[("m.hgl", source)]);
}

/// FN-16, END-10, MAP-8, TIME-10 (#5989, #6050): `saved(take, book[k].bid)` keeps its sampled
/// entry across key switches and expires on removal (#5965 program 3); `map` with explicit
/// `keys`, outer joins and left joins tracks scalar split entry presence (#5965 program 2).
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn dictionary_entries_and_split_presence_preserve_references() {
    let source = "module m
struct Quote {
    bid: i64
    ask: i64
}
fn follow(x: i64) -> i64 { when { return x } }
fn saved(take: bool, ref x: i64) -> ref i64 { when modified(take) { return x } }
fn first_bid(take: bool, k: str, book: dict<str, Quote>) -> i64 => follow(saved(take, book[k].bid))

fn designations(ref data: i64) -> i64 {
    state count: i64 = 0
    when modified(data) && valid([]) {
        count += 1
        return count
    }
}
fn by_keys(ks: set<i64>, items: dict<i64, i64>) -> dict<i64, i64> =>
    map{keys: ks}(designations, items)
fn outer_left(a: dict<i64, i64>, b: dict<i64, i64>) -> dict<i64, i64> =>
    map{join: .outer}(fn(l: i64, r: i64) => designations(l), a, b)
fn left_second(a: dict<i64, i64>, b: dict<i64, i64>) -> dict<i64, i64> =>
    map{join: .left}(fn(l: i64, r: i64) => designations(r), a, b)
fn offers(on: bool, price: i64) -> ref i64 { when modified(on) { return price } }
fn wakes(ref x: i64) -> i64 {
    state count: i64 = 0
    when valid([]) {
        count += 1
        return if valid(x) { count } else { -count }
    }
}
fn followed_left(a: dict<i64, bool>, b: dict<i64, i64>) -> dict<i64, i64> =>
    map{join: .left}(fn(on: bool, price: i64) => follow(offers(on, price)), a, b)
fn direct_left(a: dict<i64, bool>, b: dict<i64, i64>) -> dict<i64, i64> =>
    map{join: .left}(offers, a, b)
fn followed_left_wakes(a: dict<i64, bool>, b: dict<i64, i64>) -> dict<i64, i64> =>
    map{join: .left}(fn(on: bool, price: i64) => wakes(offers(on, price)), a, b)

test saved_selected_entry_field {
    let q1 = Quote(bid: 1, ask: 10)
    let q2 = Quote(bid: 2, ask: 20)
    assert eval first_bid(
        [true, _, _, _, _],
        [\"a\", \"b\", _, _, _],
        [
            {\"a\": q1, \"b\": q2},
            _,
            delta<dict<str, Quote>>(updated: {\"a\": delta<Quote>(ask: 11)}),
            delta<dict<str, Quote>>(updated: {\"a\": delta<Quote>(bid: 5)}),
            delta<dict<str, Quote>>(removed: {\"a\",}),
        ],
    ) == [1, _, _, 5, _]
}

test explicit_keys_counts_designations {
    assert eval by_keys(
        [{1, 2}, _, _, _, _],
        [
            {2: 20},
            delta<dict<i64, i64>>(updated: {2: 25}),
            delta<dict<i64, i64>>(updated: {1: 10}),
            delta<dict<i64, i64>>(removed: {1,}),
            delta<dict<i64, i64>>(updated: {1: 30}),
        ],
    ) == [
        {2: 1},
        _,
        delta<dict<i64, i64>>(updated: {1: 1}),
        _,
        delta<dict<i64, i64>>(updated: {1: 2}),
    ]
}

test outer_and_left_join_designations {
    assert eval outer_left(
        [
            {:},
            delta<dict<i64, i64>>(updated: {2: 10}),
            delta<dict<i64, i64>>(updated: {1: 5}),
            delta<dict<i64, i64>>(removed: {1,}),
        ],
        [{1: 1}, _, _, _],
    ) == [
        _,
        {2: 1},
        delta<dict<i64, i64>>(updated: {1: 1}),
        _,
    ]

    assert eval left_second(
        [{1: 1}, _, _, _, _],
        [
            {:},
            delta<dict<i64, i64>>(updated: {1: 10}),
            delta<dict<i64, i64>>(updated: {1: 20}),
            delta<dict<i64, i64>>(removed: {1,}),
            delta<dict<i64, i64>>(updated: {1: 30}),
        ],
    ) == [
        _,
        {1: 1},
        _,
        _,
        delta<dict<i64, i64>>(updated: {1: 2}),
    ]

    assert eval direct_left([{1: true}], [{1: 10}]) == [{1: 10}]

    assert eval direct_left(
        [{1: true}, _, _, _, _],
        [
            {:},
            delta<dict<i64, i64>>(updated: {1: 10}),
            delta<dict<i64, i64>>(updated: {1: 15}),
            delta<dict<i64, i64>>(removed: {1,}),
            delta<dict<i64, i64>>(updated: {1: 30}),
        ],
    ) == [
        _,
        {1: 10},
        delta<dict<i64, i64>>(updated: {1: 15}),
        _,
        delta<dict<i64, i64>>(updated: {1: 30}),
    ]

    assert eval followed_left(
        [{1: true}, _, _, _, _],
        [
            {:},
            delta<dict<i64, i64>>(updated: {1: 10}),
            delta<dict<i64, i64>>(updated: {1: 15}),
            delta<dict<i64, i64>>(removed: {1,}),
            delta<dict<i64, i64>>(updated: {1: 30}),
        ],
    ) == [
        _,
        {1: 10},
        delta<dict<i64, i64>>(updated: {1: 15}),
        _,
        delta<dict<i64, i64>>(updated: {1: 30}),
    ]

    assert eval followed_left_wakes(
        [{1: true}, _, _, _, _],
        [
            {:},
            delta<dict<i64, i64>>(updated: {1: 10}),
            delta<dict<i64, i64>>(updated: {1: 15}),
            delta<dict<i64, i64>>(removed: {1,}),
            delta<dict<i64, i64>>(updated: {1: 30}),
        ],
    ) == [
        {1: 1},
        delta<dict<i64, i64>>(updated: {1: 2}),
        _,
        delta<dict<i64, i64>>(updated: {1: 3}),
        delta<dict<i64, i64>>(updated: {1: 4}),
    ]
}
";
    record(scratch().path(), &[("m.hgl", source)]);
}

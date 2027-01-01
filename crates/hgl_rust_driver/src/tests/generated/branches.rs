//! `if` and `switch` over a connection, by the record that both targets give.

use super::*;

/// CTRL-2, CTRL-6, CTRL-7, CTRL-13, CTRL-15, TYPE-16: a branch gives and takes structs,
/// tuples, fixed lists, sets and dictionaries, and an enum selects. A field with no value
/// in the new branch, a dictionary that is left and entered again, one selection in
/// another, and a struct as the result of a run. The test `branch_parts_on_the_sdk` of `hgl_cli` holds hgraph to the same file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn branch_parts_have_one_record_on_both_targets() {
    one_record_on_both_targets(
        include_str!("../../../tests/goldens/branch_parts.hgl"),
        include_str!("../../../tests/goldens/branch_parts.txt"),
    );
}

/// CTRL-4, CTRL-13, CTRL-14, TIME-6, TYPE-7, TYPE-9, TYPE-14: an enum and a nullable in a
/// node and from a branch, several results of one selection, a dictionary of structs and
/// an `atomic` struct as one, and cells of each type. The test `results_on_the_sdk` of
/// `hgl_cli` holds hgraph to the same file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn results_have_one_record_on_both_targets() {
    // ERR-17. The last run of the record fails with nothing that expects it, and is named
    // where it stands.
    let source = include_str!("../../../tests/goldens/results.hgl");
    let directory = scratch();
    let file = directory.path().join("results.hgl");
    let uncaught = "test uncaught { eval beyond([2]) }";
    fs::write(&file, format!("{source}\n{uncaught}\n")).unwrap();
    let (outcomes, record) = recorded(&file, directory.path());
    let (last, others) = outcomes.split_last().unwrap();
    assert!(
        others
            .iter()
            .all(|outcome| matches!(outcome, CaseOutcome::Passed)),
        "{others:?}"
    );
    let last = said(last);
    assert!(
        last.contains("results.hgl:263: value.index_out_of_range"),
        "{last}"
    );
    let expected = include_str!("../../../tests/goldens/results.txt");
    let expected = expected.replacen("target hgraph\n", "target hgl-rust\n", 1);
    assert_eq!(record, expected);
}

/// The other places of such a result: after an early `return` (CTRL-5), in a `var` of
/// which a branch writes one field (CTRL-14), as a `return` with no value, of a struct in a
/// struct, of an enum, and in a graph that fails as it is built (ERR-17). A branch takes a
/// struct whose parent is declared, one from a cast (TIME-9a), a dictionary of structs and
/// an `atomic` struct.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn branch_parts_compile_in_the_other_places() {
    let source = r#"module m
abstract struct Base { id: i64 }
struct Named: Base { name: str }
struct Quote {
    bid: i64
    ask: i64
}
struct Book {
    best: Quote
    last: Quote
}
enum Side { buy = 4, sell, hold }
enum One { only }
fn split(x: i64) -> Quote { when valid(x) { return Quote(bid: x - 1, ask: x + 1) } }
fn bid_of(q: Quote) -> i64 { when valid(q.bid) { return q.bid } }
fn early(ended: bool, q: Quote, x: i64) -> Quote {
    if ended { return q }
    let made = split(x)
    return Quote(ask: made.bid, bid: made.ask)
}
fn early_bid(ended: bool, q: Quote, x: i64) -> i64 => bid_of(early(ended, q, x))
fn written(on: bool, q: Quote, x: i64) -> i64 {
    var last = q
    if on { last.bid = x } else { last = split(last.ask) }
    return last.bid - last.ask
}
fn two_ways(side: Side, on: bool, q: Quote) -> Quote {
    switch side {
        case .sell: { if on { return q } else { return split(q.bid) } }
        case .hold: { return }
        default: { return Quote(bid: q.ask, ask: q.bid) }
    }
}
fn two_ways_bid(side: Side, on: bool, q: Quote) -> i64 {
    let made = two_ways(side, on, q)
    return made.bid
}
fn only(one: One, x: i64) -> i64 {
    switch one { case .only: { return x } }
}
fn known(b: Base, on: bool) -> i64 => if on { b.id } else { 0 - b.id }
fn named(b: Base, on: bool) -> str {
    if b is Named { return if on { b.name } else { "off" } }
    return "none"
}
fn called(on: bool, id: i64, name: str) -> str => named(Named(id: id, name: name), on)
fn cast(on: bool, b: Base, x: i64) -> i64 {
    let it = b as Named
    if it != null { return if on { it.id } else { x } }
    return if on { x } else { 0 - x }
}
fn cast_one(on: bool, x: i64, name: str) -> i64 => cast(on, Named(id: x + 1, name: name), x)
fn deep(on: bool, b: Book) -> Book => if on { b } else { Book(best: b.last, last: b.best) }
fn deep_ask(on: bool, b: Book) -> i64 {
    let made = deep(on, b)
    return made.last.ask
}
fn listed(on: bool, x: i64, y: i64) -> list<tuple<i64, bool>, 2> => if on { [(x, true), (y, false)] } else { [(y, true), (x, false)] }
fn listed_first(on: bool, x: i64, y: i64) -> i64 {
    let made = listed(on, x, y)
    return made[-1][0]
}
fn entry(on: bool, books: dict<str, Quote>) -> i64 {
    return if on { bid_of(books["a"]) } else { 0 }
}
fn whole_value(q: atomic<Quote>) -> i64 { when valid(q) { return q.ask } }
fn atom(on: bool, q: atomic<Quote>) -> i64 => if on { whole_value(q) } else { 0 }
fn side_of(on: bool, a: Side, b: Side, x: i64) -> i64 {
    let side = if on { a } else { b }
    switch side {
        case .buy: { return x }
        case .sell: { return 0 - x }
        case .hold: { return 0 }
    }
}
fn kind(on: bool, b: Base) -> i64 {
    var last = b
    if on {
        if last is Named { return 1 } else { return 2 }
    }
    return 3
}
fn kind_of(on: bool, x: i64, name: str) -> i64 => kind(on, Named(id: 7 // x, name: name))
fn checked(on: bool, b: Base, const check: bool, const skip: bool) -> i64 {
    var last = b
    if on {
        if check && (skip || last is Named) { return 1 } else { return 2 }
    }
    return 3
}
fn checked_of(on: bool, x: i64, name: str, const check: bool, const skip: bool) -> i64 =>
    checked(on, Named(id: 7 // x, name: name), check, skip)
const fn zero() -> i64 => 0
const fn bad() -> i64 => 1 // zero()
fn shifted(x: i64, const by: i64 = bad()) -> Quote => split(x + by)
fn broken(on: bool, x: i64) -> i64 {
    let made = if on { shifted(x) } else { split(x) }
    return made.bid
}
fn compared(on: bool, x: i64) -> dict<i64, i64> { when { return {x: x} } }
fn counted(on: bool, xs: dict<i64, i64>) -> i64 {
    let made = if on { xs } else { compared(on, 4) }
    return made[4]
}
test results {
    assert eval early_bid([true, false], [Quote(bid: 1, ask: 2), _], [5, _]) == [1, 6]
    assert eval written([true, false], [Quote(bid: 1, ask: 2), _], [5, _]) == [3, -2]
    assert eval two_ways_bid([Side.sell, _, Side.hold, Side.buy], [true, false, _, _], [Quote(bid: 1, ask: 2), _, _, _]) == [1, 0, _, 2]
    assert eval only([One.only], [3]) == [3]
    assert eval known([Named(id: 3, name: "a"), _], [true, false]) == [3, -3]
    assert eval called([true, false], [3, _], ["a", _]) == ["a", "off"]
    assert eval deep_ask([true, false], [Book(best: Quote(bid: 1, ask: 2), last: Quote(bid: 3, ask: 4)), _]) == [4, 2]
    assert eval listed_first([true, false], [1, _], [2, _]) == [2, 1]
    assert eval entry([true, false], [{"a": Quote(bid: 1, ask: 2)}, _]) == [1, 0]
    assert eval atom([true, false], [Quote(bid: 1, ask: 2), _]) == [2, 0]
    assert eval side_of([true, false], [Side.buy, _], [Side.sell, _], [7, _]) == [7, -7]
}
test casts { assert eval cast_one([true, false], [3, _], ["a", _]) == [4, 3] }
test fails { assert raises("numeric.division_by_zero") { eval broken([false], [1]) } }
# CTRL-6, CTRL-14, FN-3. A default that no value reaches returns in the graph's type,
# where the selection gives a struct and where the graph does.
fn picked(b: bool, a: Quote, c: Quote, x: i64) -> i64 {
    var q = a
    switch b {
        case true: q = a
        case false: q = c
        default: return x
    }
    return q.bid
}
fn quoted(b: bool, x: i64, y: i64, q: Quote) -> Quote {
    var last = x
    switch b {
        case true: last = x
        case false: last = y
        default: return q
    }
    return Quote(bid: last, ask: last)
}
fn quoted_bid(b: bool, x: i64, y: i64, q: Quote) -> i64 {
    let made = quoted(b, x, y, q)
    return made.bid
}
fn listed_or_none(b: bool, a: list<i64, 2>, c: list<i64, 2>) -> list<i64, 2> {
    var q = a
    switch b {
        case true: q = a
        case false: q = c
        default: { return }
    }
    return q
}
fn nested_or_none(b: bool, a: tuple<list<i64, 2>, bool>) -> tuple<list<i64, 2>, bool> {
    var q = a
    switch b {
        case true: q = a
        case false: q = a
        default: { return }
    }
    return q
}
fn first_listed(b: bool, a: list<i64, 2>, c: list<i64, 2>) -> i64 {
    let made = listed_or_none(b, a, c)
    return made[0]
}
fn first_nested(b: bool, x: i64, y: i64) -> i64 {
    let made = nested_or_none(b, ([x, y], b))
    return made[0][1]
}
test covered {
    assert eval first_listed([true, false], [[1, 2], _], [[3, 4], _]) == [1, 3]
    assert eval first_nested([true, false], [5, _], [6, _]) == [6, 6]
    assert eval picked([true, false], [Quote(bid: 1, ask: 2), _], [Quote(bid: 3, ask: 4), _], [9, _]) == [1, 3]
    assert eval quoted_bid([true, false], [5, _], [6, _], [Quote(bid: 1, ask: 2), _]) == [5, 6]
}
# TYPE-5, CTRL-14. A tuple and a list in a `var`, in a branch of a branch, and handed to
# another graph.
fn turned(on: bool, a: tuple<i64, i64>) -> i64 {
    var last = a
    if on { last = (last[1], last[0]) }
    return last[0]
}
fn chosen(on: bool, a: list<i64, 2>, b: list<i64, 2>) -> list<i64, 2> => if on { a } else { b }
fn inner(on: bool, up: bool, a: list<i64, 2>, b: list<i64, 2>) -> i64 {
    var last = b
    if on {
        if up { last = chosen(up, a, last) } else { last = [last[1], a[1]] }
    }
    let made = chosen(on, last, a)
    return made[0]
}
test stored {
    assert eval turned([true, false], [(1, 2), _]) == [2, 1]
    assert eval inner([true, _, false], [true, false, _], [[1, 2], _, _], [[3, 4], _, _]) == [1, 4, 1]
}
# TIME-2, FN-3. A question of the type alone keeps the producer.
test asked {
    assert eval kind_of([true, false], [7, _], ["a", _]) == [1, 3]
    assert raises("numeric.division_by_zero") { eval kind_of([true], [0], ["a"]) }
}
# EXPR-6, FN-3. A question that is skipped does not.
test skipped {
    assert eval checked_of([true], [0], ["a"], false, false) == [2]
    assert eval checked_of([true], [0], ["a"], true, true) == [1]
    assert eval checked_of([true], [7], ["a"], true, false) == [1]
    assert raises("numeric.division_by_zero") { eval checked_of([true], [0], ["a"], true, false) }
}
"#;
    let directory = scratch();
    record(directory.path(), &[("m.hgl", source)]);
}

/// The other places of one: what follows an early `return` (CTRL-5), a `var` that a
/// branch assigns (CTRL-14), labels of each type and by a constant's name (CTRL-6),
/// ordinary values in a branch (CTRL-7, FN-3), a branch with no result, and a branch
/// whose graph fails as it is built (FN-9, ERR-17).
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn branches_compile_in_the_other_places() {
    let source = "module m
const far: i64 = 9
const sum: i64 = far + 1
const again: i64 = sum
fn doubled(x: i64) -> i64 { when valid(x) { return x * 2 } }
fn early(ended: bool, x: i64) -> i64 {
    if ended { return x }
    let twice = doubled(x)
    return twice + 1
}
fn assigned(route: i64, x: i64, y: i64) -> i64 {
    var last = x
    switch route {
        case 1: last = y
        case far: last = doubled(y)
        case again: last = 0 - y
        default: last = x
    }
    return last
}
fn given_later(on: bool, x: i64) -> i64 {
    var last: i64
    if on { last = doubled(x) } else { last = x }
    return last
}
fn flagged(on: bool, x: i64) -> i64 {
    switch on {
        case true: { return doubled(x) }
        case false: { return x }
    }
}
fn repeated(on: bool, x: i64, const n: i64) -> i64 {
    var last = x
    if on { for k in 0..<n { last = doubled(last) } }
    return last
}
fn named(on: bool, const label: str) -> str => if on { label } else { \"off\" }
fn strict(side: str, x: i64) -> i64 {
    var last = x
    switch side { case \"buy\": last = doubled(x) }
    return last
}
fn check(x: i64) { when { let quotient = 7 // x } }
fn checked(on: bool, x: i64) { if on { check(x) } }
fn left(on: bool, x: i64) {
    if on { return }
    check(x)
}
const fn zero() -> i64 => 0
const fn bad() -> i64 => 1 // zero()
fn shifted(x: i64, const by: i64 = bad()) -> i64 => x + by
fn broken(on: bool, x: i64) -> i64 => if on { shifted(x) } else { x }
fn second(ignored: i64, x: i64) -> i64 => x
fn unread(on: bool, x: i64, y: i64) -> i64 {
    let quotient = 7 // x
    return if on { second(quotient, y) } else { y }
}
fn replaced(on: bool, x: i64, y: i64) -> i64 {
    var last = 7 // x
    if on { last = doubled(y) } else { last = y }
    return last
}
fn again_replaced(on: bool, up: bool, x: i64, y: i64) -> i64 {
    var last = 7 // x
    if on {
        if up { last = y } else { last = doubled(y) }
        last = doubled(last)
    } else { last = y }
    return last
}
fn looped(on: bool, x: i64, y: i64) -> i64 {
    var last = 7 // x
    if on { for i in 0..<1 { last = y } } else { last = y }
    return last
}
fn passes(on: bool, x: i64, y: i64, const n: i64) -> i64 {
    var last = 7 // x
    if on { for i in 0..<n { last = y } } else { last = y }
    return last
}
test results {
    assert eval early([true, false, _], [5, _, 7]) == [5, 11, 15]
    assert eval assigned([1, 9, 10, 3], [10, _, _, _], [20, _, _, _]) == [20, 40, -20, 10]
    assert eval given_later([true, false], [3, _]) == [6, 3]
    assert eval flagged([true, false], [3, _]) == [6, 3]
    assert eval repeated([true, false], [1, _], 2) == [4, 1]
    assert eval named([true, false, true], \"on\") == [\"on\", \"off\", \"on\"]
}
fn empty(route: i64, x: i64) -> i64 {
    switch route { }
    return x
}
fn routed(route: i64, x: i64) {
    switch route {
        case 1: check(x)
        default: check(1)
    }
}
test no_result {
    assert eval empty([_, _], [1, 2]) == [1, 2]
    eval routed([2], [0])
    assert raises(\"numeric.division_by_zero\") { eval routed([1], [0]) }
    eval checked([false], [0])
    assert raises(\"numeric.division_by_zero\") { eval checked([false, true], [0]) }
    eval left([true], [0])
    assert raises(\"numeric.division_by_zero\") { eval left([false], [0]) }
}
# TIME-2, FN-3. An argument that no node reads keeps its producer. A value that
# every branch replaces does not.
test dependencies {
    assert eval unread([true, false], [7, _], [1, _]) == [1, 1]
    assert raises(\"numeric.division_by_zero\") { eval unread([false], [0], [1]) }
    assert eval replaced([true, false], [0, _], [1, _]) == [2, 1]
    assert eval again_replaced([true, _, false], [true, false, _], [0, _, _], [1, _, _]) == [2, 4, 1]
    assert eval looped([true, false], [0, _], [1, _]) == [1, 1]
    assert eval passes([true, false], [0, _], [1, _], 2) == [1, 1]
    assert raises(\"numeric.division_by_zero\") { eval passes([false], [0], [1], 0) }
    assert eval passes([true, false], [7, _], [2, _], 0) == [1, 2]
}
test failures {
    assert eval strict([\"buy\"], [1]) == [2]
    assert raises(\"switch.unmatched\") { eval strict([\"buy\", \"other\"], [1]) }
    assert raises(\"numeric.division_by_zero\") { eval broken([false], [1]) }
}
";
    let directory = scratch();
    record(directory.path(), &[("m.hgl", source)]);
}

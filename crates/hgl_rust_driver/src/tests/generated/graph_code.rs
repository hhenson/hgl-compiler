//! The ordinary code of a graph, which runs once as the graph is built (FN-3).

use super::*;

/// FN-3, CTRL-12, CTRL-15, CTRL-17, EXPR-2, EXPR-3, EXPR-18, ERR-17: statements, settings,
/// loops and ordinary values as connections, and a failure in each, which is that of the first
/// form that fails.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_graph_runs_its_ordinary_code_once() {
    let source = r#"module m
enum Side { buy, sell }
struct Quote {
    bid: i64
    sizes: list<i64, 2>
}
struct Book {
    name: str
    top: Quote
    note: i64?
}
const fn offset(n: i64) -> i64 => n * 10
const fn divided(n: i64) -> i64 => 12 // n
const fn checked(n: i64) -> i64 => 9223372036854775807 + n
const fn lifts(x: i64, sizes: list<i64>, side: Side) -> i64 =>
    if side == .buy { x + sizes[0] } else { x - sizes[1] }

fn scaled(x: f64, const n: i64) -> f64 {
    var factor = 1.0
    for k in 0..<n { factor = factor * 2.0 }
    return x * factor
}
fn moved_by(x: i64, const by: i64) -> i64 => x + by
fn shifted(x: i64) -> i64 => moved_by(x, offset(2) + 1)
fn edited(x: i64, const sizes: list<i64>) -> i64 {
    var held = sizes
    held[0] = 5
    held[1] += held[0]
    var later: i64
    later = held[1]
    var total = x
    for size in held {
        held = [100, 100]
        total = total + size
    }
    return total + later
}
fn booked(x: i64) -> i64 {
    var total = x
    for name, size in ({"a": 1, "bb": 2}) { total = total + size * len(name) }
    return total
}
fn counted(x: i64) -> i64 {
    var left = 3
    var total = x
    while left > 0 {
        total = total + left
        left -= 1
    }
    return total
}
fn summed(xs: list<i64, 3>) -> i64 {
    var total = xs[0]
    for x in xs { total = total + x }
    return total
}
fn rebound(xs: list<i64, 2>, ys: list<i64, 2>) -> i64 {
    var held = xs
    var total = xs[0]
    for x in held {
        held = ys
        total = total + x
    }
    return total + held[0]
}
fn bids(quotes: list<Quote, 2>) -> i64 {
    var total = quotes[0].bid
    for quote in quotes { total = total + quote.sizes[1] }
    return total
}
fn branched(on: bool, x: i64, const n: i64) -> i64 {
    var by = n
    by += 1
    let made = if on { moved_by(x, by) } else { moved_by(x, by + 1) }
    by = 100
    return made + by
}
fn node(x: i64, const side: Side, const sizes: list<i64>, const names: list<str>) -> i64 {
    when { return if side == .buy { x + sizes[1] } else { x + len(names) } }
}
fn nodes(x: i64) -> i64 =>
    node(x, .buy, [1, 2], ["a"]) + node(x, .sell, [1, 2], ["a"]) + node(x, .buy, [1, 3], ["a"])
fn lifted(x: i64) -> i64 => lifts(x, [3, 4], .buy) + lifts(x, [3, 4], .sell)
fn optional(x: i64, const top: i64?) -> i64 => moved_by(x, if top == null { 7 } else { top })
fn tops(x: i64, const n: i64) -> i64 => optional(x, n + 1) + optional(x, null)
fn mapped(items: dict<str, i64>, const n: i64) -> dict<str, i64> =>
    map(moved_by, items, by: n + 1)

fn number(const n: i64) -> i64 => n + 1
fn absent(const n: i64?) -> i64? => n
fn row(const n: i64) -> list<i64, 2> => [n, offset(n)]
fn pair(const n: i64) -> tuple<i64, str> => (n + 1, "p")
fn members(const n: i64) -> set<i64> => {n + 1, n + 1, 3}
fn entries(const n: i64) -> dict<str, i64> => {"a": n + 1}
fn grows(const n: i64) -> list<i64> => [n, n + 1]
fn book(const n: i64) -> Book =>
    Book(name: "b", top: Quote(bid: n + 1, sizes: [n, offset(n)]))
fn whole(const n: i64) -> atomic<Quote> => Quote(bid: n + 1, sizes: [n, 2])

fn fails_in_order(x: i64, const n: i64, const m: i64) -> i64 {
    let first = divided(n)
    return moved_by(x, checked(m))
}
fn fails_by_name(x: i64, const left: i64, const right: i64) -> i64 => x
fn named(x: i64, const n: i64, const m: i64) -> i64 =>
    fails_by_name(x, right: divided(n), left: checked(m))
fn first_of(xs: list<i64, 2>) -> i64 => moved_by(xs[0], checked(1))
fn fails_in_a_list(const n: i64) -> i64 => first_of([n, divided(n)])
fn fails_in_a_loop(x: i64) -> i64 {
    var left = 2
    var total = x
    while divided(left) > 0 { left -= 1 }
    return moved_by(total, checked(1))
}
fn fails_in_a_place(x: i64, const sizes: list<i64>) -> i64 {
    var held = sizes
    held[5] = 1
    return moved_by(x, checked(1))
}

test statements {
    assert eval scaled([1.5, 2.0], 3) == [12.0, 16.0]
    assert eval shifted([1]) == [22]
    assert eval edited([1], [1, 2]) == [20]
    assert eval booked([1, 2]) == [6, 7]
    assert eval counted([1]) == [7]
    assert eval branched([true, false], [1, 2], 3) == [105, 107]
}
test connections {
    assert eval summed([[1, 2, 3]]) == [7]
    assert eval rebound([[1, 2]], [[10, 20]]) == [14]
    assert eval bids([[Quote(bid: 1, sizes: [2, 3]), Quote(bid: 4, sizes: [5, 6])]]) == [10]
}
test settings {
    assert eval nodes([1, 2]) == [9, 12]
    assert eval lifted([10]) == [19]
    assert eval tops([1], 2) == [12]
    assert eval mapped([{"a": 1}], 2) == [{"a": 4}]
}
test constants {
    assert eval number(1) == [2]
    assert eval absent(1) == [1]
    assert eval absent(null) == [null]
    assert eval row(2) == [[2, 20]]
    assert eval pair(1) == [(2, "p")]
    assert eval members(1) == [{2, 3}]
    assert eval entries(1) == [{"a": 2}]
    assert eval grows(1) == [[1, 2]]
    assert eval book(1) == [Book(name: "b", top: Quote(bid: 2, sizes: [1, 10]))]
    assert eval whole(1) == [Quote(bid: 2, sizes: [1, 2])]
}
test failures {
    assert raises("numeric.division_by_zero") { eval fails_in_order([1], 0, 1) }
    assert raises("numeric.division_by_zero") { eval named([1], 0, 1) }
    assert raises("numeric.division_by_zero") { eval fails_in_a_list(0) }
    assert raises("numeric.division_by_zero") { eval fails_in_a_loop([1]) }
    assert raises("value.index_out_of_range") { eval fails_in_a_place([1], [1]) }
}
test uncaught { eval fails_in_order([1], 0, 1) }
"#;
    let directory = scratch();
    let file = directory.path().join("m.hgl");
    fs::write(&file, source).unwrap();
    let (outcomes, _) = recorded(&file, directory.path());
    let (last, others) = outcomes.split_last().unwrap();
    for outcome in others {
        assert!(matches!(outcome, CaseOutcome::Passed), "{outcome:?}");
    }
    // ERR-17.3. The operation that failed, and not the graph that asked for it.
    let line = 1 + source
        .lines()
        .position(|line| line.contains("=> 12 // n"))
        .unwrap();
    let failed = format!("m.hgl:{line}: numeric.division_by_zero, in build");
    assert!(said(last).contains(&failed), "{last:?}");
}

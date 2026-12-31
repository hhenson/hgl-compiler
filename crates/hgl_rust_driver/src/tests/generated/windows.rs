//! Rolling windows between nodes, by the record that both targets give.

use super::*;

/// TYPE-11, TIME-9, END-5, END-9, EXPR-7, COLL-1, ERR-14: by count and by
/// duration, what a node gives and another reads, and each read that fails.
/// The test `rolling_windows_on_the_sdk` of `hgl_cli` holds hgraph to the same
/// file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn rolling_windows_have_one_record_on_both_targets() {
    one_record_on_both_targets(
        include_str!("../../../tests/goldens/windows.hgl"),
        include_str!("../../../tests/goldens/windows.txt"),
    );
}

/// FN-3, UNIT-7, ERR-17, EXPR-2: a graph that gives a window compiles where a
/// default can end it early, a generic node takes its bounds from the call, and
/// an ordinary list is indexed and counted as a window is.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn windows_and_lists_compile_in_the_other_places() {
    let source = "module m
fn held<const N: i64>(x: i64) -> rolling_window<i64, N, 1> { when { return x } }
fn aged(x: i64) -> rolling_window<i64, 5us, 0us> { when { return x } }
const fn step() -> i64 => 1 + 1
const fn offset(x: i64, by: i64 = step()) -> i64 => x + by
fn counted(x: i64) -> rolling_window<i64, 3, 1> => held<3>(offset(x))
fn timed(x: i64) -> rolling_window<i64, 5us, 0us> => aged(offset(x))
fn first(w: rolling_window<i64, 3, 1>) -> i64 { when all_valid(w) { return w[0] } }
fn last(w: rolling_window<i64, 5us, 0us>) -> i64 {
    when modified(w) { if all_valid(w) { return getitem_(key: len(w) - 1, container: w) } }
}
fn both(x: i64) -> i64 => first(counted(x)) + last(timed(x))
const fn nth(values: list<i64>, i: i64) -> i64 => values[i] * len(values)
fn nothing(x: i64) -> i64 => x
test runs { eval both([1, 2]) }
test plain { eval nothing([1]) }
";
    let directory = scratch();
    // Compile both modules in one workspace so the engine is built only once.
    let made = record(
        directory.path(),
        &[("m.hgl", source), ("windows.hgl", ARRIVALS)],
    );
    let (plain, arrivals) = made.split_once("test windows::arrivals\n").unwrap();
    assert!(arrivals.ends_with("passed\n"), "{arrivals}");
    // At 6us the first value leaves the duration window. The exit at 7us
    // empties it, and `last` publishes nothing.
    assert_eq!(
        plain,
        "target hgl-rust\n\
         test m::runs\neval 15\ncell 0 6\ncell 1 7\ncell 6 7\nended\npassed\n\
         test m::plain\neval 16\ncell 0 1\nended\npassed\n"
    );
    assert_eq!(built_by_hand(&directory.path().join("w")), "");
}

/// END-3, END-9, ERR-14, MAP-2. Compare independent windows, windows owned by
/// each member and a window sampled by a member joining on an exit.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn changes_match_the_baseline() {
    let source = include_str!("../../../../../runtime/rust/tests/baseline/windows.hgl");
    let baseline = include_str!("../../../../../runtime/rust/tests/baseline/hgraph.txt");
    let mut expected = String::from("target hgraph");
    for case in baseline.split("\ntest ") {
        if case.starts_with("bench.windows::") {
            expected.push_str("\ntest ");
            expected.push_str(case.trim_end());
        }
    }
    expected.push('\n');
    one_record_on_both_targets(source, &expected);
}

/// TST-16, FN-11, FN-12, TIME-7, TYPE-11. The trace omits exits, the
/// lifted reader waits for the minimum, and a rewrite replaces one arrival.
const ARRIVALS: &str = "module windows
fn pair(x: i64) -> rolling_window<i64, 2> { when { return x } }
fn recent(x: i64) -> rolling_window<i64, 2us, 0us> { when { return x } }
fn size(x: i64) -> i64 => len(pair(x))
const fn total(xs: list<i64>) -> i64 => xs[0] + xs[1]
fn sums(x: i64) -> i64 => total(pair(x))
fn read(w: rolling_window<i64, 2>) -> i64 { when all_valid(w) { return w[0] } }
fn timed(w: rolling_window<i64, 2us, 0us>) -> i64 { when all_valid(w) { return len(w) } }
fn own(x: i64) -> rolling_window<i64, 2, 1> {
    inject out
    when { out = x
        let held: list<i64> = out
        return held[0] + x }
}
fn own_time(x: i64) -> rolling_window<i64, 2us, 0us> {
    inject out
    when { out = x
        return out[0] + x }
}
# TIME-3, END-9. The first arrival expires just as the entry disappears.
fn on_loss(x: i64) -> rolling_window<i64, 2us, 0us> {
    inject out
    when valid([]) {
        if valid(x) { return x }
        out = 9
    }
}
fn watched(book: dict<i64, i64>) -> rolling_window<i64, 2us, 0us> => on_loss(book[1])
# EXPR-2, TIME-7. The index rewrites out after the list has been read.
fn indexed(x: i64) -> rolling_window<i64, 2, 1> {
    inject out
    when {
        out = x
        return out[if x > 0 {
            out = 7
            0
        } else { -1 }]
    }
}
struct Quote { price: i64 }
fn maybe(x: i64) -> rolling_window<i64?, 2, 1> { when { return if x > 0 { x } else { null } } }
fn sets(x: i64) -> rolling_window<set<i64>, 2, 1> { when { return {x, x} } }
fn lists(x: i64) -> rolling_window<list<i64>, 2, 1> { when { return [x] } }
fn dicts(x: i64) -> rolling_window<dict<i64, i64>, 2, 1> { when { return {x: x} } }
fn pairs(x: i64) -> rolling_window<tuple<i64, i64>, 2, 1> { when { return (x, x) } }
fn quotes(x: i64) -> rolling_window<Quote, 2us, 0us> { when { return Quote(price: x) } }
fn snapshots(x: i64) -> i64 =>
    len(maybe(x)) + len(sets(x)) + len(lists(x)) + len(dicts(x)) + len(pairs(x)) + len(quotes(x))
test arrivals {
    assert eval snapshots([0, 2]) == [6, 12, _, 11]
    assert eval pair([2, _, 5]) == [2, _, 5]
    assert eval recent([2, 4, _, 7]) == [2, 4, _, 7]
    assert eval read([2, _, 5, 6]) == [_, _, 2, 5]
    assert eval timed([2, 4, _, 7]) == [1, 2, _, 2, 1]
    assert eval size([2, _, 5]) == [_, _, 2]
    assert eval sums([2, 5, 6]) == [_, 7, 11]
    assert eval own([2, 5, 6]) == [4, 9, 15]
    assert eval own_time([2, 5, _, 6]) == [4, 9, _, 15]
    assert eval watched([{1: 4}, _, _, {:}]) == [4, _, _, 9]
    assert eval indexed([3, -2]) == [3, -2]
}
";

//! Rolling windows between nodes, by the record that both targets give.

use super::*;

/// TYPE-11, TIME-9, END-5, END-9, EXPR-7, COLL-1, ERR-14: by count and by
/// duration, what a node gives and another reads, and each read that fails.
/// The test `rolling_windows_on_the_sdk` of `hgl_cli` holds hgraph to the same
/// file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn rolling_windows_have_one_record_on_both_targets() {
    let source = include_str!("../../../tests/goldens/windows.hgl");
    let directory = scratch();
    let made = record(directory.path(), &[("windows.hgl", source)]);
    let expected = include_str!("../../../tests/goldens/windows.txt").replacen(
        "target hgraph\n",
        "target hgl-rust\n",
        1,
    );
    assert_eq!(made, expected);
    // Nor does Cargo or the compiler warn of anything.
    assert_eq!(built_by_hand(&directory.path().join("w")), "");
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
    let made = record(directory.path(), &[("m.hgl", source)]);
    // At 6us the first value leaves the duration window. The exit at 7us
    // empties it, and `last` publishes nothing.
    assert_eq!(
        made,
        "target hgl-rust\n\
         test m::runs\neval 15\ncell 0 6\ncell 1 7\ncell 6 7\nended\npassed\n\
         test m::plain\neval 16\ncell 0 1\nended\npassed\n"
    );
    assert_eq!(built_by_hand(&directory.path().join("w")), "");
}

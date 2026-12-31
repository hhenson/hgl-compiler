//! `if` and `switch` over a connection, by the record that both targets give.

use super::*;

/// CTRL-2, CTRL-3, CTRL-6, CTRL-13, CTRL-15: with and without `else`, by a text,
/// one in another, back to a branch with state, a selector that repeats its value
/// and an input that has no value yet. The test `branches_on_the_sdk` of `hgl_cli`
/// holds hgraph to the same file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn branches_have_one_record_on_both_targets() {
    one_record_on_both_targets(
        include_str!("../../../tests/goldens/branches.hgl"),
        include_str!("../../../tests/goldens/branches.txt"),
    );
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
    assert_eq!(built_by_hand(&directory.path().join("w")), "");
}

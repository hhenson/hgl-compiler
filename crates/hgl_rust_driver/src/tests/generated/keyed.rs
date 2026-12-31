//! Sets and dictionaries of scalars in nodes and graphs.

use super::*;

/// TIME-7, TIME-10, END-5, END-8, TYPE-16, COLL-1, CTRL-12, TST-5: what a node reads
/// of each and publishes, and a graph that follows one entry. The test
/// `keyed_parts_on_the_sdk` of `hgl_cli` holds hgraph to the same file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn keyed_parts_have_one_record_on_both_targets() {
    one_record_on_both_targets(
        include_str!("../../../tests/goldens/keyed.hgl"),
        include_str!("../../../tests/goldens/keyed.txt"),
    );
}

/// Runs `source` and holds its cells to the assertions in it.
fn passes(source: &str) {
    let directory = scratch();
    record(directory.path(), &[("m.hgl", source)]);
    assert_eq!(built_by_hand(&directory.path().join("w")), "");
}

/// The laws of an evaluation (S1 to S7) on generated code: a write after a removal
/// (END-5) and after an `invalidate` of another key, of the same one and of the
/// whole (END-4, END-11), and a failure between two writes (ERR-5). The hgraph target
/// writes no `invalidate` of an entry, so its record is left out. The analyser takes no
/// `last_modified` of an entry of `out` (TIME-9), so the engine's own test has that law
/// (END-6, `collections`).
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn an_evaluation_keeps_its_laws_in_generated_code() {
    passes(
        "module m
fn restored(id: str, x: i64) -> dict<str, i64> {
    inject out
    when {
        out = delta<dict<str, i64>>(removed: {id,})
        if x > 0 { out[id] = x }
    }
}
fn barred(id: str, other: str) -> dict<str, i64> {
    inject out
    when {
        out[other] = 1
        invalidate(out[id])
        out[other] = 2
    }
}
fn cut(x: i64) -> dict<str, i64> {
    inject out
    when {
        out[\"a\"] = 1
        out[\"b\"] = 6 // x
    }
}
fn emptied(x: i64) -> dict<i64, i64> {
    inject out
    when { if x < 0 { invalidate(out) } else { out[x] = x } }
}
fn alive(book: dict<i64, i64>) -> bool { when valid([]) { return valid(book) } }
fn watched(x: i64) -> bool => alive(emptied(x))
test removed_and_added_again {
    assert eval restored([\"a\", \"a\", \"a\"], [1, 2, 0]) == [
        {\"a\": 1},
        delta<dict<str, i64>>(updated: {\"a\": 2}),
        delta<dict<str, i64>>(removed: {\"a\",}),
    ]
}
test written_beside_an_invalidated_entry {
    assert eval barred([\"x\", \"a\"], [\"a\", \"b\"]) == [
        {\"a\": 2},
        delta<dict<str, i64>>(updated: {\"b\": 2}, removed: {\"a\",}),
    ]
    assert raises(\"value.write_after_invalidate\") { eval barred([\"a\"], [\"a\"]) }
}
test a_failure_between_two_writes {
    assert raises(\"numeric.division_by_zero\") { eval cut([0]) }
}
test the_whole_loses_its_value {
    assert eval watched([1, -1, -1, 2]) == [true, false, _, true]
}
",
    );
}

/// TIME-7, COLL-2, COLL-7, TIME-10, UNIT-7, ERR-17: an input that is passed on gives
/// the change it received, a set in a local is a list of its own, a text is followed
/// by its key, and a graph that gives a dictionary compiles where a default can end
/// it early.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn collections_compile_in_the_other_places() {
    passes(
        "module m
const fn step() -> i64 => 1 + 1
const fn offset(x: i64, by: i64 = step()) -> i64 => x + by
fn relayed(book: dict<i64, i64>, tick: bool) -> dict<i64, i64> {
    when valid(book) { return book }
}
fn knows(book: dict<str, i64>, id: str) -> bool { when { return has(book, id) } }
fn absent(book: dict<str, i64>, id: str) -> bool {
    when { return last_modified(book[id]) == null }
}
fn sum_of(a: i64, b: i64) -> i64 {
    when {
        let held: set<i64> = {a, b}
        var sum = len(held)
        for x in held { sum += x }
        return sum
    }
}
fn outcomes(x: i64) -> i64 {
    when {
        let seen: set<CmpResult> = {CmpResult.less, CmpResult.greater}
        let named: dict<CmpResult, i64> = {CmpResult.less: x}
        return len(seen) + len(named)
    }
}
fn kept(id: i64, x: i64) -> dict<i64, i64> {
    when { return {id: x} }
}
fn early(id: i64, x: i64) -> dict<i64, i64> => kept(id, offset(x))
fn name_of(names: dict<i64, str>, id: i64) -> str => names[id]
test passes_on {
    assert eval relayed([{1: 1}, delta<dict<i64, i64>>(updated: {2: 2}), _], [_, _, true]) == [
        {1: 1},
        delta<dict<i64, i64>>(updated: {2: 2}),
        _,
    ]
}
test reads {
    assert eval knows([{\"a\": 1}], [\"a\", \"b\"]) == [true, false]
    assert eval absent([{\"a\": 1}], [\"a\", \"b\"]) == [false, true]
    assert eval sum_of([1, 1], [2, 1]) == [5, 2]
    assert eval outcomes([1]) == [3]
}
test composes {
    assert eval early([1, 2], [1, 2]) == [{1: 3}, {2: 4}]
    assert eval name_of([{1: \"x\", 2: \"y\"}], [1, 2, 3]) == [\"x\", \"y\", _]
}
",
    );
}

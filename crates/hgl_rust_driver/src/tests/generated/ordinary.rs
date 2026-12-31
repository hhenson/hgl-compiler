//! Ordinary values that hold others, in value functions, hooks and assertions.

use super::*;

/// FN-1, TYPE-5, TYPE-10, TYPE-14, EXPR-7, EXPR-8, OPS-2, OPS-12, UNIT-13, ERR-6: what a
/// value function takes and gives, how two values are compared, and a constant that is
/// computed. The test `ordinary_values_on_the_sdk` of `hgl_cli` holds hgraph to the same
/// file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn ordinary_values_have_one_record_on_both_targets() {
    one_record_on_both_targets(
        include_str!("../../../tests/goldens/ordinary.hgl"),
        include_str!("../../../tests/goldens/ordinary.txt"),
    );
}

/// UNIT-2, UNIT-7, UNIT-13, GEN-2, OPS-2: a struct and a constant of another module, a
/// computed constant that is a default, a generic struct, a dictionary of sets, and a list
/// in a tuple in a list.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn ordinary_values_compile_in_the_other_places() {
    let types = "module types
export struct Rate {
    name: str
    factor: f64
}
export const fn rate(factor: f64) -> Rate => Rate(factor: factor, name: \"r\")
export const HOUSE: Rate = rate(1.0 + 1.0)
";
    let source = "module m
use types as t
struct Box<T> { value: T }
const STEP: i64 = 1 + 1
const fn offset(x: i64, by: i64 = STEP) -> i64 => x + by
const fn boxed(x: i64) -> Box<i64> => Box<i64>(value: x)
const fn opened(b: Box<i64>) -> i64 => b.value
const fn house(x: f64) -> f64 => x * t::HOUSE.factor
const fn groups(a: str, b: str) -> dict<str, set<str>> => {\"g\": {a, b}}
const fn rows(x: i64) -> list<tuple<i64, list<i64>>> => [(x, [x, x + 1]), (0, [])]
const fn last_of(xs: list<tuple<i64, list<i64>>>) -> i64 => xs[0][1][-1]
const fn alike(a: delta<dict<i64, i64>>, b: delta<dict<i64, i64>>) -> bool => a == b
fn repeats(book: dict<i64, i64>) -> bool {
    when { return alike(delta_value(book), delta<dict<i64, i64>>(updated: {2: 2, 1: 1})) }
}
struct Rungs {
    size: i64
    steps: list<i64, 2>
}
fn climbed(x: i64) -> i64 {
    when {
        let rungs = Rungs(size: x, steps: [x, x + 1])
        let first = t::Rate(name: \"a\", factor: 2.0)
        let all: list<Rungs> = [rungs, rungs]
        var sum = rungs.steps[1] + rungs.size + len(first.name)
        for held in all { sum += held.steps[0] }
        return sum
    }
}
fn shifted(x: i64) -> i64 => offset(x)
test values {
    assert offset(1) == 3
    assert opened(boxed(4)) == 4
    assert boxed(4) == boxed(4)
    assert house(3.0) == 6.0
    assert t::rate(2.0) == t::HOUSE
    assert groups(\"a\", \"b\") == groups(\"b\", \"a\")
    assert !(groups(\"a\", \"b\") == groups(\"a\", \"a\"))
    assert rows(2) == rows(2)
    assert last_of(rows(2)) == 3
}
test wired { assert eval shifted([1, 2]) == [3, 4] }
test changes { assert eval repeats([{1: 1, 2: 2}, {1: 1, 2: 3}]) == [true, false] }
test rows_of_a_node { assert eval climbed([1]) == [6] }
";
    let directory = scratch();
    let made = record(directory.path(), &[("types.hgl", types), ("m.hgl", source)]);
    assert_eq!(
        made,
        "target hgl-rust\n\
         test m::values\npassed\n\
         test m::wired\neval 42\ncell 0 3\ncell 1 4\nended\npassed\n\
         test m::changes\neval 43\ncell 0 true\ncell 1 false\nended\npassed\n\
         test m::rows_of_a_node\neval 44\ncell 0 6\nended\npassed\n"
    );
    assert_eq!(built_by_hand(&directory.path().join("w")), "");
}

/// OPS-2, GEN-2, GEN-16: the instance of a generic function of one module calls the `==`
/// of another that it does not import, and Cargo builds the three crates.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn an_instance_calls_a_crate_that_its_module_does_not_import() {
    let lower = "module lower
export const fn same<T>(a: T, b: T) -> bool requires eq_(T, T) -> bool => a == b
";
    let grades = "module grades
export struct Grade {
    label: str
    rank: i64
}
impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank
";
    let client = "module client
use lower::{same}
use grades::{Grade}
const fn graded(label: str, rank: i64) -> tuple<Grade, i64> => (Grade(label: label, rank: rank), 1)
test through {
    assert same(graded(\"a\", 1), graded(\"b\", 1))
    assert !same(graded(\"a\", 1), graded(\"a\", 2))
}
test whole { assert same(Grade(label: \"a\", rank: 1), Grade(label: \"b\", rank: 1)) }
";
    let directory = scratch();
    let files = [
        ("lower.hgl", lower),
        ("grades.hgl", grades),
        ("client.hgl", client),
    ];
    assert_eq!(
        record(directory.path(), &files),
        "target hgl-rust\ntest client::through\npassed\ntest client::whole\npassed\n"
    );
}

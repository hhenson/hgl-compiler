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
    let directory = scratch();
    let files = [
        (
            "lower.hgl",
            include_str!("../../../tests/goldens/callbacks/lower.hgl"),
        ),
        (
            "grades.hgl",
            include_str!("../../../tests/goldens/callbacks/grades.hgl"),
        ),
        (
            "client.hgl",
            include_str!("../../../tests/goldens/callbacks/client.hgl"),
        ),
    ];
    assert_eq!(
        record(directory.path(), &files),
        "target hgl-rust\ntest client::through\npassed\ntest client::whole\npassed\n"
    );
}

/// EXPR-7, EXPR-9, EXPR-18, ERR-6, UNIT-13. Exercise repeated reads and
/// appends at the sizes of #4830, including a snapshot before an append.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn repeated_reads_and_appends_keep_their_values() {
    let limits = (0..1024)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let source = r#"module repeated
const LIMITS: list<i64> = [LIMIT_VALUES]
const fn limit(i: i64) -> i64 => LIMITS[i]
const fn listed(n: i64) -> str {
    var text = ""
    for i in 0..<n { text += "x" }
    let before = text
    text += text
    return before + text
}
const fn total(d: dict<i64, i64>) -> i64 {
    var sum = 0
    for k, v in d { sum += d[k] }
    return sum
}
const fn lookup(d: dict<i64, i64>, i: i64) -> i64 => d[i]
fn held(x: i64) -> rolling_window<i64, 8192, 1> { when { return x } }
fn newest(w: rolling_window<i64, 8192, 1>) -> i64 { when all_valid(w) { return w[-1] } }
export fn latest(x: i64) -> i64 => newest(held(x))
test t { assert limit(-1) == 1023 }
"#
    .replace("LIMIT_VALUES", &limits);
    let directory = scratch();
    let mut output = Checked::from_source(directory.path(), &source).output;
    run_probe(
        directory.path(),
        &mut output,
        r#"
fn main() {
    assert_eq!(repeated::listed(10000).unwrap().as_str(), "x".repeat(30000));
    assert_eq!((0..1024).map(|i| repeated::limit(i).unwrap()).sum::<i64>(), 523776);
    assert_eq!(repeated::limit(-1).unwrap(), 1023);
    let entries = (0..2000).map(|i| (i, i)).collect();
    assert_eq!(repeated::total(entries).unwrap(), 1999000);
    let d = hgl_engine::collections::dict(vec![(1, 2), (1, 3)]);
    assert_eq!(repeated::lookup(d.clone(), 1).unwrap(), 3);
    assert_eq!(repeated::lookup(d, 2).unwrap_err().code, "value.missing_key");

    // END-9, EXPR-7. Each arrival is the newest while the window fills.
    use hgl_engine::{Driver, Next, Run, Wiring};
    let mut wiring = Wiring::new();
    let input = wiring.replay((1..=8192).map(|t| (t - 1, t)).collect());
    let result = repeated::latest(&mut wiring, input);
    wiring.result(result);
    let mut run = Run::start(&wiring.plan().into(), 1, 8193).unwrap();
    for tick in 1..=8192 {
        assert_eq!(run.next(Driver::Simulation), Next::Cycle(tick));
        run.cycle(tick).unwrap();
        assert_eq!(run.root().result::<i64>().unwrap().value(), Some(&tick));
    }
    run.end().unwrap();
}
"#,
    );
}

/// OPS-14, COLL-11. Set insertion order inside a dictionary value is immaterial.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn sets_inside_dictionary_values_compare_by_membership() {
    let source = r#"module m
struct Group { members: set<i64> }
struct Book { entries: dict<str, Group> }
test nested_sets {
    let a = Book(entries: {"x": Group(members: {1, 2})})
    let b = Book(entries: {"x": Group(members: {2, 1})})
    let c = Book(entries: {"x": Group(members: {2, 3})})
    assert a == b
    assert !(a == c)
}
"#;
    let directory = scratch();
    let made = record(directory.path(), &[("m.hgl", source)]);
    assert_eq!(made, "target hgl-rust\ntest m::nested_sets\npassed\n");
}

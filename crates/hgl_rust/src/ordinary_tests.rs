//! Ordinary values that hold others, as text (`nodes::repr`, `nodes::ordinary`), and
//! computed constants. The driver's `generated::ordinary` compiles and runs a program
//! of them.

use crate::tests::{module, written};

/// Asserts that `text` has each of `parts`.
fn holds(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "no `{part}` in\n{text}");
    }
}

/// FN-1, EXPR-7, EXPR-8, OPS-2, TYPE-14: a value function takes and gives a struct, a set
/// and a nullable, and two are compared as their type is.
#[test]
fn a_value_function_holds_and_compares_values_of_parts() {
    let (text, said) = module(
        "module m
struct Quote {
    bid: f64
    ask: f64
}
const fn quote(p: f64) -> Quote => Quote(ask: p + 1.0, bid: p)
const fn best(q: Quote) -> f64 => q.ask
const fn same(a: Quote, b: Quote) -> bool => a == b
const fn alike(a: set<i64>, b: set<i64>) -> bool => a == b
const fn either(b: i64, a: i64?) -> bool => a == b
const fn listed(x: i64) -> list<i64?> => [x, null]
const fn found(book: dict<str, Quote>, id: str) -> f64 => book[id].bid
",
    );
    assert_eq!(said, [""; 0]);
    let quote = "::hgl_engine::composite::Both<f64, ::hgl_engine::composite::Both<f64, ()>>";
    holds(
        &text,
        &[
            &format!(
                "pub fn quote(mut p: f64) -> ::std::result::Result<{quote}, ::hgl_engine::Fault> {{"
            ),
            &format!("pub fn best(mut q: {quote}) -> "),
            "q.rest.first.clone()",
            &format!(
                "let temp3: {quote} = a.clone(); let temp4: {quote} = b.clone(); (temp3 == temp4)"
            ),
            "::hgl_engine::collections::same_members(&temp3, &temp4)",
            "let temp4: ::std::option::Option<i64> = Some(b);",
            "::std::vec::Vec::<::std::option::Option<i64>>::from([",
            "\"value.missing_key\"",
        ],
    );
}

/// OPS-2, OPS-12: a part whose type has an `==` of the program's is given to it.
#[test]
fn a_part_is_compared_by_its_own_equality() {
    let (text, said) = module(
        "module m
struct Grade {
    label: str
    rank: i64
}
impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank
const fn same(a: tuple<Grade, i64>, b: tuple<Grade, i64>) -> bool => a == b
",
    );
    assert_eq!(said, [""; 0]);
    let parts = "(crate::eq_(temp3.first.clone(), temp4.first.clone())? && \
                 (temp3.rest.first == temp4.rest.first))";
    holds(&text, &[parts]);
}

/// UNIT-13: a constant that is computed is a function that keeps its value.
#[test]
fn a_computed_constant_is_kept() {
    let (text, said) = module(
        "module m
const STEP: i64 = 2
const TOTAL: i64 = STEP + 3
const fn total() -> i64 => TOTAL + STEP
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "pub fn TOTAL() -> ::std::result::Result<i64, ::hgl_engine::Fault> {",
            "static HELD: ::std::sync::OnceLock<",
            "crate::TOTAL()?",
            "2_i64",
        ],
    );
    assert!(!text.contains("fn STEP("), "{text}");
}

/// What is left is named where it stands: a field that takes its default, and a call
/// that changes a list.
#[test]
fn every_other_form_of_an_ordinary_value_is_named() {
    let (_, said) = module(
        "module m
struct Point {
    x: i64
    y: i64 = 2
}
const fn point() -> Point => Point(x: 1)
const fn grown(x: i64) -> list<i64> {
    var xs: list<i64> = []
    append(xs, x)
    return xs
}
",
    );
    assert_eq!(
        said,
        [
            "6: a `Typed` expression",
            "9: `Pass::Place` in a call of `append`",
        ]
    );
}

/// UNIT-13, CTRL-10: the statements of a block in an initializer are written.
#[test]
fn a_constant_computed_by_a_block_is_written() {
    let (text, said) = module(
        "module m
const TOTAL: i64 = {
    let step = 1 + 1
    step * 3
}
const fn total() -> i64 => TOTAL
",
    );
    assert_eq!(said, [""; 0]);
    holds(&text, &["let step: i64 = ", "crate::TOTAL()?"]);
}

/// TYPE-5, TYPE-10: a node has a tuple that holds a fixed list in another form than a
/// value function has. What holds such a tuple is named, made here or by a function, and
/// so is a loop over it. A struct that holds a fixed list has one form.
#[test]
fn what_holds_a_tuple_with_a_fixed_list_is_named_in_a_node() {
    let (_, said) = module(
        "module m
const fn made(x: i64) -> list<tuple<i64, list<i64, 2>>> => [(x, [x, x])]
fn kept(x: i64) -> i64 {
    when {
        let r: tuple<i64, list<i64, 2>> = (x, [x, x])
        let xs: list<tuple<i64, list<i64, 2>>> = [r]
        return len(xs)
    }
}
fn walked(x: i64) -> i64 {
    when {
        var sum = 0
        for r in made(x) { sum += r[1][0] }
        return sum
    }
}
fn paired(x: i64) -> i64 {
    when {
        let p: tuple<tuple<i64, list<i64, 2>>, list<i64>> = ((x, [x, x]), [x])
        return p[1][0]
    }
}
",
    );
    let ty = "tuple<i64, list<i64, 2>>";
    assert_eq!(
        said,
        [
            format!("6: the local type `list<{ty}>`"),
            "13: an unsupported collection loop binding".to_owned(),
            format!("19: the local type `tuple<{ty}, list<i64>>`"),
        ]
    );
}

/// OPS-2, GEN-2, GEN-16: an instance of a generic function stands in its own module's
/// crate. One that would call the `==` of a module that imports it is left out, and with
/// it what calls it: the two crates would use each other.
#[test]
fn an_instance_calls_no_module_that_imports_it() {
    let lower = "module lower
export const fn same<T>(a: T, b: T) -> bool requires eq_(T, T) -> bool => a == b
";
    let upper = "module upper
use lower::{same}
struct Grade {
    label: str
    rank: i64
}
impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank
const fn graded(rank: i64) -> tuple<Grade, i64> => (Grade(label: \"a\", rank: rank), 1)
test through { assert same(graded(1), graded(1)) }
test whole { assert same(Grade(label: \"a\", rank: 1), Grade(label: \"b\", rank: 1)) }
test plain { assert same(1, 1) }
test here { assert graded(1) == graded(1) }
";
    let (output, _) = written(&[("lower.hgl", lower), ("upper.hgl", upper)]);
    let blocked = output.tests.iter().map(|test| {
        let form = test.blocked.as_ref();
        form.and_then(|report| report.unsupported_form.as_deref())
    });
    let back = Some("a specialization that calls back into a module that it does not import");
    assert_eq!(blocked.collect::<Vec<_>>(), [back, back, None, None]);
    let made = output.crates.iter().find(|made| made.name == "lower");
    let uses = &made.expect("the crate of `lower`").uses;
    assert!(!uses.iter().any(|used| used == "upper"), "{uses:?}");
}

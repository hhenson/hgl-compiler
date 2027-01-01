//! The crate in which an instance of a generic function stands (GEN-2, FN-17, GEN-16), and
//! functions written in place in value code (FN-14). `crate::homes` has the rule alone, with
//! the circle that stays refused. The driver's `generated::homes` builds and runs the same
//! files.

use super::{module, written};
use crate::Output;

const BASE: &str = include_str!("../../../hgl_rust_driver/tests/goldens/homes/base.hgl");
const MONEY: &str = include_str!("../../../hgl_rust_driver/tests/goldens/homes/money.hgl");
const DESK: &str = include_str!("../../../hgl_rust_driver/tests/goldens/homes/desk.hgl");

/// The text of the crate `name`.
fn krate<'a>(output: &'a Output, name: &str) -> &'a str {
    let path = format!("crates/{name}/src/lib.rs");
    let file = output.files.iter().find(|file| file.path == path);
    &file.unwrap_or_else(|| panic!("no {path}")).text
}

fn holds(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// Whether the crate `name` uses the crate `used`.
fn uses(output: &Output, name: &str, used: &str) -> bool {
    let made = output.crates.iter().find(|made| made.name == name);
    made.unwrap().uses.iter().any(|name| name == used)
}

/// The two programs of #5308: core orders by the `compare_` of the program, and folds by a
/// function of it. Each instance of core on the way stands in the program's crate.
#[test]
fn core_calls_the_program() {
    let (output, said) = written(&[(
        "m.hgl",
        "module m
struct Money { cents: i64 }
impl const fn compare_(lhs: Money, rhs: Money) -> CmpResult => lhs.cents <=> rhs.cents
test less { assert Money(cents: 1) < Money(cents: 2) }

const fn digit(a: i64, b: i64) -> i64 => a * 10 + b
test folded { assert reduce(digit, [1, 2], 0) == 12 }
",
    )]);
    assert_eq!(said, [""; 0]);
    assert!(output.tests.iter().all(|test| test.blocked.is_none()));
    let m = krate(&output, "m");
    holds(
        m,
        &["pub fn core_reduce", "crate::core_reduce", "crate::digit("],
    );
    // A place in a function of core is of core's file, whose lines this crate has no name for.
    let (_, moved) = m.split_once("pub fn core_reduce").unwrap();
    let moved = moved.split("\n}\n").next().unwrap();
    assert!(!moved.contains("crate::at("), "{moved}");
    for file in &output.files {
        assert!(file.path == "crates/m/src/lib.rs" || !file.text.contains("::m::digit"));
    }
}

/// GEN-2: an instance of core that calls core alone stays in core's crate.
#[test]
fn an_instance_that_calls_no_program_stays_in_core() {
    let (output, said) = written(&[(
        "m.hgl",
        "module m
test folded { assert reduce(fn(a: i64, b: i64) => a * 10 + b, [1, 2], 0) == 12 }
",
    )]);
    assert_eq!(said, [""; 0]);
    holds(krate(&output, "m"), &["::core_::reduce"]);
    assert!(!krate(&output, "m").contains("core_reduce"));
}

/// GEN-2, GEN-16, FN-17: `base` imports neither of the others, and `desk` imports both. What
/// calls `money` alone stands there, and what calls a function of `desk` in `desk`. An
/// instance that two modules need is written once.
#[test]
fn each_instance_stands_where_all_that_it_calls_can_be_used() {
    let files = [("base.hgl", BASE), ("money.hgl", MONEY), ("desk.hgl", DESK)];
    let (output, said) = written(&files);
    assert_eq!(said, [""; 0]);
    assert!(output.tests.iter().all(|test| test.blocked.is_none()));
    assert!(uses(&output, "desk", "money") && uses(&output, "desk", "base"));
    // All that `money` calls of `base` stands in `money`.
    for (name, used) in [("base", "money"), ("base", "desk"), ("money", "base")] {
        assert!(!uses(&output, name, used), "{name} uses {used}");
    }
    assert!(!uses(&output, "money", "desk"));
    assert!(!uses(&output, "core_", "money") && !uses(&output, "core_", "desk"));
    let (money, desk) = (krate(&output, "money"), krate(&output, "desk"));
    // `smaller` of two `Money` is of `money`, which two modules call.
    holds(money, &["pub fn base_smaller_", "crate::base_smaller_"]);
    holds(desk, &["::money::base_smaller_"]);
    assert!(!desk.contains("fn base_smaller_"), "{desk}");
    // `applied` is given a function of `desk`.
    holds(desk, &["fn base_applied_", "crate::base_applied_"]);
    // A node of `base` that no module exports, which an instance in another crate wires.
    holds(krate(&output, "base"), &["pub fn kept("]);
}

/// FN-14, FN-17, EXPR-2: a function written in place is a closure, and is given what it
/// captures after its arguments.
#[test]
fn a_function_written_in_place_is_a_closure() {
    let (text, said) = module(
        "module m
const fn once(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)
const fn moved(x: i64, by: i64) -> i64 => once(fn(p) => p * 2 + by, x)
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &["(|mut p: i64, mut by: i64| -> ::std::result::Result<i64, ::hgl_engine::Fault> {"],
    );
}

/// FN-17: a graph and a node that are given a function call it as any other. The
/// declaration itself has no function.
#[test]
fn a_graph_and_a_node_are_given_a_function() {
    let (text, said) = module(
        "module m
const fn twice(x: i64) -> i64 => x * 2
fn apply(f: fn(i64) -> i64, x: i64) -> i64 => f(x)
fn held(f: const fn(i64) -> i64, x: i64) -> i64 { when { return f(x) } }
fn composed(x: i64) -> i64 => apply(fn(p) => p + 1, apply(twice, x))
fn computed(x: i64) -> i64 => held(twice, x)
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &["fn apply_", "crate::apply_", "fn held_", "crate::twice("],
    );
    assert!(!text.contains("fn apply("), "{text}");
}

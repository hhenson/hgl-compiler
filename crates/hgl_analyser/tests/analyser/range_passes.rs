//! A graph's loop over a range of constant bounds (CTRL-16, EXPR-16): its
//! name is a constant in each pass, in the declaration, or in each instance
//! where a bound names a generic value parameter (GEN-7i, GEN-7j).

use crate::common;

use common::{Checked, as_annotated, body, module};
use hgl_analyser::hir::{ExprKind, Stmt, Value, walk_statements};

/// CTRL-16, EXPR-7, EXPR-17, GEN-7i, GEN-7j, GEN-8 (#1277): a tuple's index, a
/// generic argument, a `switch` label, a list's index and the condition of an
/// `if` read the name as a constant, and only a selected branch is checked.
#[test]
fn the_name_of_a_constant_range_is_a_constant_in_each_pass() {
    as_annotated(
        "range_passes.hgl",
        include_str!("fixtures/range_passes.hgl"),
    );
}

/// The integer literals a function's body reads, in order.
fn integers(checked: &Checked, name: &str) -> Vec<i64> {
    let mut found = Vec::new();
    walk_statements(&body(checked, name).statements, &mut |value| {
        if let ExprKind::Literal(Value::Int(value)) = value.kind {
            found.push(value);
        }
    });
    found
}

/// CTRL-15, CTRL-16: each pass composes the branch it selects. A body that
/// reads the name only as an ordinary value stays one loop.
#[test]
fn only_a_body_that_needs_its_passes_is_read_once_for_each() {
    let checked = module(concat!(
        "fn selected(x: i64) -> i64 {\n",
        "    var sum = x\n",
        "    for i in 3..<6 { if i == 4 { sum = sum + i } else { sum = sum + 10 } }\n",
        "    return sum\n",
        "}\n",
        "fn ordinary(x: i64) -> i64 {\n",
        "    var sum = x\n",
        "    for i in 3..<6 { sum = sum + i }\n",
        "    return sum\n",
        "}\n",
        "fn compared(x: i64) -> i64 {\n",
        "    var sum = x\n",
        "    for i in 3..<6 { if x == i { sum = sum + 1 } }\n",
        "    return sum\n",
        "}\n",
        "fn spread<...Ps, ...As, const key: str = \"key\">(\n",
        "    f: const fn(...{Ps}) -> i64, args: ...{As for f without key}) -> i64 {\n",
        "    var sum = 0\n",
        "    for i in 0..<2 {\n",
        "        sum = sum + f(...{for arg in arg_keys(Ps):\n",
        "            if arg == key { \"k\" } else if arg in arg_keys(As) { args[arg] }})\n",
        "    }\n",
        "    return sum\n",
        "}\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(integers(&checked, "selected"), [10, 4, 10]);
    for one_loop in ["ordinary", "compared", "spread"] {
        assert!(
            matches!(
                body(&checked, one_loop).statements.as_slice(),
                [_, Stmt::For { .. }, _]
            ),
            "{one_loop}"
        );
    }
}

/// GEN-4a, CTRL-16: a comparison that a program adds is its own code, which
/// the compiler does not run, so both branches are checked.
#[test]
fn a_comparison_of_the_programs_own_selects_no_branch() {
    let checked = module(concat!(
        "impl const fn lt_(lhs: i64, rhs: i64) -> bool => true\n",
        "fn total(price: f64) -> f64 {\n",
        "    var sum = price\n",
        "    for i in 0..<1 {\n",
        "        if i < 1 { sum = sum + price } else { sum = sum + \"text\" }\n",
        "    }\n",
        "    return sum\n",
        "}\n",
    ));
    let codes: Vec<_> = checked.findings.iter().map(|f| f.code.as_str()).collect();
    assert_eq!(
        codes,
        ["operator/operator.no_candidate"],
        "{}",
        checked.report
    );
}

/// ERR-9: a fault that every pass has is reported once.
#[test]
fn a_fault_of_every_pass_is_reported_once() {
    let checked = module(concat!(
        "fn total(price: f64) -> f64 {\n",
        "    var sum = price\n",
        "    for i in 0..<3 {\n",
        "        if i == 0 { sum = sum + price }\n",
        "        sum = sum + \"text\"\n",
        "    }\n",
        "    return sum\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:19 operator/operator.no_candidate OPS-1"],
        "{}",
        checked.report
    );
}

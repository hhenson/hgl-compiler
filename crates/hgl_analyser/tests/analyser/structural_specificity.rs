//! GEN-5n, GEN-12a (R6): the parameters and the parts of their types are
//! compared one by one. Two different concrete types prefer neither
//! candidate at their place (#2168), and a value written in a type
//! outranks a generic value parameter there (#2416).

use crate::common;

use common::{Checked, module, selected};

/// The operator and two candidates in both orders, before `calls`.
fn either_order(before: &str, [first, second]: [&str; 2], calls: &str) -> [Checked; 2] {
    [(first, second), (second, first)]
        .map(|(one, two)| module(&format!("{before}{one}\n{two}\n{calls}")))
}

#[track_caller]
fn selects(before: &str, candidates: [&str; 2], calls: &str, expected: &[&str]) {
    for checked in either_order(before, candidates, calls) {
        // No GEN-6h warning either: these candidates do not tie.
        assert!(checked.findings.is_empty(), "{}", checked.report);
        assert_eq!(selected(&checked, "calls"), expected);
    }
}

#[track_caller]
fn ambiguous(before: &str, candidates: [&str; 2], calls: &str) {
    for checked in either_order(before, candidates, calls) {
        let errors: Vec<_> = checked
            .findings
            .iter()
            .filter(|finding| !finding.code.starts_with("warning/"))
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(
            errors,
            ["operator/operator.ambiguous"],
            "{}",
            checked.report
        );
    }
}

/// GEN-5e.2, GEN-12a.2: the first candidate is the more specific at `x`,
/// and an `i64` beside an `f64` at `y` takes nothing from it.
#[test]
fn different_concrete_types_leave_another_parameters_advantage() {
    let operator = "operator p<X, Y>(const x: X, const y: Y) -> str\n";
    selects(
        operator,
        [
            "impl const fn p(const x: list<f64, 1>, const y: i64) -> str => \"sized\"",
            "impl const fn p(const x: list<f64>, const y: f64) -> str => \"unsized\"",
        ],
        "const fn calls() -> str => p([1], 2)\n",
        &["p(list<f64, 1>, i64)"],
    );
    selects(
        operator,
        [
            "impl const fn p(const x: f64, const y: i64) -> str => \"mixed\"",
            "impl const fn p<T>(const x: T, const y: f64) -> str => \"generic\"",
        ],
        "const fn calls() -> str => p(1, 2)\n",
        &["p(f64, i64)"],
    );
}

/// The shape of core's `fixed([1], 2)` (hgl_core#677): the sized
/// temporal candidate wins over an unsized value one.
#[test]
fn a_sized_temporal_candidate_keeps_its_advantage() {
    selects(
        "operator fixed<X, Y>(x: X, y: Y) -> str\n",
        [
            "impl fn fixed(x: list<f64, 1>, y: i64) -> str => \"temporal\"",
            "impl const fn fixed(x: list<f64>, y: f64) -> str => \"value\"",
        ],
        "fn calls() -> str => fixed([1], 2)\n",
        &["fixed(list<f64, 1>, i64)"],
    );
}

/// GEN-12a.3: advantages at two places still cross, whatever stands at a
/// third.
#[test]
fn crossed_advantages_stay_ambiguous_beside_different_concrete_types() {
    ambiguous(
        "operator p<X, Y, Z>(x: X, y: Y, z: Z) -> str\n",
        [
            "impl const fn p<T>(x: f64, y: T, z: i64) -> str => \"first\"",
            "impl const fn p<T>(x: T, y: f64, z: f64) -> str => \"second\"",
        ],
        "const fn calls() -> str => p(1, 2, 3)\n",
    );
}

/// GEN-12b.2: a repeated variable decides only where the candidates differ
/// in nothing else, so not beside two different concrete types.
#[test]
fn a_repeated_variable_does_not_decide_beside_different_concrete_types() {
    ambiguous(
        "operator p<A, B, C, D>(a: A, b: B, c: C, d: D) -> str\n",
        [
            "impl const fn p<T>(a: T, b: T, c: f64, d: i64) -> str => \"shared\"",
            "impl const fn p<A, B>(a: A, b: B, c: i64, d: f64) -> str => \"independent\"",
        ],
        "const fn calls() -> str => p(\"a\", \"b\", 1, 2)\n",
    );
}

const VALUES: &str = "const WIDTH: i64 = 2\n\
struct Sc<const k: i64> { v: f64 }\n\
struct P<const a: i64, const b: i64> { v: f64 }\n\
operator pick<T>(x: T) -> str\n";

/// GEN-5n.5: a struct's written argument, given as a number or by a
/// constant's name (GEN-12a.4).
#[test]
fn a_written_struct_argument_outranks_a_generic_value() {
    for (written, name) in [("Sc<1>", "Sc<1>"), ("Sc<WIDTH - 1>", "Sc<1>")] {
        selects(
            VALUES,
            [
                &format!("impl const fn pick(x: {written}) -> str => \"one\""),
                "impl const fn pick<const k: i64>(x: Sc<k>) -> str => \"any\"",
            ],
            "const fn calls() {\n\
             \x20   let one = pick(Sc<1>(v: 0.5))\n\
             \x20   let two = pick(Sc<2>(v: 0.5))\n\
             }\n",
            &[&format!("pick({name})"), "pick(Sc<k>)"],
        );
    }
}

/// GEN-5n.5, GEN-12a.4: the same for a list's size, and the unsized list
/// is less specific than either.
#[test]
fn a_written_size_outranks_a_generic_one_and_no_size() {
    for size in ["2", "WIDTH", "WIDTH * 1"] {
        let written = format!("impl const fn pick(x: list<i64, {size}>) -> str => \"pair\"");
        for (other, name) in [
            ("<const n: i64>(x: list<i64, n>)", "pick(list<i64, n>)"),
            ("<V, const n: i64>(x: list<V, n>)", "pick(list<V, n>)"),
            ("(x: list<i64>)", "pick(list<i64>)"),
        ] {
            for checked in either_order(
                VALUES,
                [
                    &written,
                    &format!("impl const fn pick{other} -> str => \"other\""),
                ],
                "const fn calls() {\n\
                 \x20   let two: list<i64, 2> = [1, 2]\n\
                 \x20   let a = pick(two)\n\
                 \x20   let b = pick([1, 2])\n\
                 \x20   let c = pick([1, 2, 3])\n\
                 }\n",
            ) {
                assert!(checked.findings.is_empty(), "{}", checked.report);
                let found = selected(&checked, "calls");
                assert_ne!(found[0], name);
                assert_eq!(found[0], found[1]);
                assert_eq!(found[2], name);
            }
        }
    }
}

/// GEN-12a.4: "Two that write the value are as specific as each other,
/// whichever way each spells it", and GEN-12a.3: values that cross.
#[test]
fn equal_and_crossed_values_stay_ambiguous() {
    ambiguous(
        VALUES,
        [
            "impl const fn pick(x: list<i64, WIDTH>) -> str => \"name\"",
            "impl const fn pick(x: list<i64, 2>) -> str => \"number\"",
        ],
        "const fn calls() -> str => pick([1, 2])\n",
    );
    ambiguous(
        VALUES,
        [
            "impl const fn pick<const a: i64>(x: P<a, 1>) -> str => \"second\"",
            "impl const fn pick<const b: i64>(x: P<1, b>) -> str => \"first\"",
        ],
        "const fn calls() -> str => pick(P<1, 1>(v: 0.5))\n",
    );
}

/// GEN-12a.1, TYPE-11: a window's size is a part of its type too.
#[test]
fn a_written_window_size_outranks_a_generic_one() {
    selects(
        "operator pick<T>(x: T) -> str\n",
        [
            "impl fn pick(x: rolling_window<f64, 5>) -> str => \"five\"",
            "impl fn pick<const n: i64>(x: rolling_window<f64, n>) -> str => \"any\"",
        ],
        "fn calls(x: rolling_window<f64, 5>) -> str => pick(x)\n",
        &["pick(rolling_window<f64, 5>)"],
    );
}

/// GEN-7, GEN-5l: in a generic body the operand's type is open, so the
/// choice there is provisional. An instance still ranks an exact match
/// (R5) before the structure compared here (R6).
#[test]
fn an_instance_still_prefers_an_exact_match() {
    let checked = module(
        "operator p<X, Y>(x: X, y: Y) -> str\n\
         impl const fn p(x: i64, y: any) -> str => \"any\"\n\
         impl const fn p<T>(x: T, y: i64) -> str => \"exact\"\n\
         const fn body<V>(v: V) -> str => p(1, v)\n\
         const fn exact() -> str => body(2)\n\
         const fn wide() -> str => body(\"a\")\n",
    );
    assert!(!checked.rejected, "{}", checked.report);
    let mut found = common::selected_in_instances(&checked, "body");
    found.sort();
    assert_eq!(found, ["value p<>(i64, any)", "value p<i64>(T, i64)"]);
}

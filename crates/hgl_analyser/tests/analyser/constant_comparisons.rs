//! A comparison or a struct constant read at compile time beside what the
//! program gives when it runs (OPS-2, OPS-14, UNIT-13, GEN-8, TYPE-3, #5275).
//!
//! `Flag<true>` is a type of its own, so a call that has to give one proves
//! what the constant reader makes of its argument. The SDK fixture
//! `full/types/demo.constant_comparisons.hgl` asks the same of the program as
//! it runs.

use crate::common;

use common::module;

const NONE: [&str; 0] = [];

/// What every case declares.
const SHARED: &str = r#"
struct Flag<const B: bool> { value: i64 }
native const fn flag<const B: bool>() -> Flag<B>
"#;

/// Asserts that each of `holds` is true and each of `fails` false as a
/// generic argument of a program with `declarations`.
fn compare(declarations: &str, holds: &[&str], fails: &[&str]) {
    let cases = (holds.iter().map(|one| (one, true))).chain(fails.iter().map(|one| (one, false)));
    let uses: String = cases
        .enumerate()
        .map(|(index, (one, value))| {
            format!("const fn case_{index}() -> Flag<{value}> => flag<({one})>()\n")
        })
        .collect();
    let checked = module(&format!("{SHARED}{declarations}{uses}"));
    assert_eq!(checked.summary(), NONE, "{uses}\n{}", checked.report);
}

/// The codes `text` is rejected with.
fn codes(text: &str) -> Vec<String> {
    let checked = module(text);
    (checked.findings.iter())
        .map(|finding| finding.code.clone())
        .collect()
}

const SHAPES: &str = r#"
abstract struct Shape { area: f64 }
abstract struct Flat : Shape {}
struct Round : Shape { radius: f64 }
struct Square : Flat { side: f64 }
"#;

/// OPS-14: two values of different concrete structs are not equal, and two of
/// one are compared by the fields the parent does not declare too, at any
/// depth.
#[test]
fn constants_of_an_abstract_struct_compare_as_the_structs_they_hold() {
    let declarations = format!(
        "{SHAPES}{}",
        r#"
struct Held {
    shape: Shape
    n: i64
}
const R: Shape = Round(area: 1.0, radius: 2.0)
const SAME: Shape = Round(area: 1.0, radius: 2.0)
const WIDER: Shape = Round(area: 1.0, radius: 3.0)
const S: Shape = Square(area: 1.0, side: 2.0)
const NAMED: Shape = R
const HR: Held = Held(shape: R, n: 1)
const HSAME: Held = Held(shape: Round(area: 1.0, radius: 2.0), n: 1)
const HS: Held = Held(shape: S, n: 1)
const LR: list<Shape> = [R, S]
const LSAME: list<Shape> = [SAME, Square(area: 1.0, side: 2.0)]
const LS: list<Shape> = [S, R]
"#
    );
    compare(
        &declarations,
        &[
            "R == SAME",
            "R == NAMED",
            "R != S",
            "HR == HSAME",
            "LR == LSAME",
            "LR != LS",
        ],
        &["R == S", "R == WIDER", "R != SAME", "HR == HS", "LR == LS"],
    );
}

/// TYPE-3, UNIT-13: a child in the place of its parent leaves the other parts
/// of the constant known, and is itself known.
#[test]
fn a_constant_that_holds_a_child_keeps_its_other_parts() {
    let declarations = format!(
        "{SHAPES}{}",
        r#"
struct Hold {
    s: Shape
    m: Shape?
    n: i64
}
const C: Round = Round(area: 4.0, radius: 2.0)
const HA: Hold = Hold(s: Round(area: 1.0, radius: 2.0), m: C, n: 2)
const HC: Hold = Hold(s: C, m: null, n: 3)
const LA: list<Shape> = [Round(area: 1.0, radius: 2.0), C, Square(area: 9.0, side: 3.0)]
const fn sized(xs: list<i64, HA.n>) -> list<i64, 2> => xs
const fn named(xs: list<i64, HC.n>) -> list<i64, 3> => xs
"#
    );
    compare(
        &declarations,
        &[
            "HA.n == 2",
            "HA.s.area == 1.0",
            "LA[0].area == 1.0",
            "LA[1].area == 4.0",
            "LA[2].area == 9.0",
        ],
        &["LA[0].area == 2.0", "HC.n == 2"],
    );
    for (size, holder) in [(9, "HA"), (2, "HC")] {
        let text = format!(
            "{SHARED}{declarations}const fn bad(xs: list<i64, {holder}.n>) -> list<i64, {size}> => xs\n"
        );
        assert_eq!(codes(&text), ["type/type.mismatch"], "{text}");
    }
}

/// TYPE-3, GEN-8: an inline child is an argument for its parent, and the
/// same one as the constant of its value. Another struct is none.
#[test]
fn an_inline_child_is_an_argument_for_its_parent() {
    let shared = format!(
        "{SHAPES}{}",
        r#"
struct Other { area: f64 }
struct W<const s: Shape> { q: f64 }
const C: Round = Round(area: 1.0, radius: 2.0)
const fn area<const s: Shape>() -> f64 => s.area
const fn inline() -> f64 => area<Round(area: 1.0, radius: 2.0)>() + area<Square(area: 1.0, side: 2.0)>()
const fn one(x: W<C>) -> W<Round(area: 1.0, radius: 2.0)> => x
"#
    );
    let checked = module(&shared);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for bad in [
        "const fn bad() -> f64 => area<Other(area: 1.0)>()",
        "const fn bad(x: W<Round(area: 1.0, radius: 2.0)>) -> W<Round(area: 1.0, radius: 3.0)> => x",
    ] {
        assert_eq!(
            codes(&format!("{shared}{bad}\n")),
            ["type/type.mismatch"],
            "{bad}"
        );
    }
}

/// OPS-2, TYPE-14: the payload of a nullable part has the comparison its type
/// declares, and a null is equal to a null alone.
#[test]
fn a_nullable_part_has_the_declared_comparison_of_its_payload() {
    compare(
        r#"
struct M {
    amount: i64
    note: str
}
impl const fn compare_(a: M, b: M) -> CmpResult =>
    if a.amount == b.amount { .equivalent } else if a.amount < b.amount { .less } else { .greater }
struct Held { m: M? }
const A: Held = Held(m: M(amount: 1, note: "a"))
const B: Held = Held(m: M(amount: 1, note: "b"))
const D: Held = Held(m: M(amount: 2, note: "a"))
const N: Held = Held(m: null)
const LA: list<M?> = [M(amount: 1, note: "a"), null]
const LB: list<M?> = [M(amount: 1, note: "b"), null]
const TA: tuple<M, i64>? = (M(amount: 1, note: "a"), 1)
const TB: tuple<M, i64>? = (M(amount: 1, note: "b"), 1)
const KA: dict<str, M> = {"k": M(amount: 1, note: "a")}
const KB: dict<str, M> = {"k": M(amount: 1, note: "b")}
const Q: M? = M(amount: 1, note: "a")
const LM: list<M> = [M(amount: 1, note: "a")]
const LN: list<M> = [M(amount: 1, note: "b")]
"#,
        &[
            "A == B",
            "A != D",
            "N == N",
            "LA == LB",
            "TA == TB",
            "KA == KB",
            "LM == LN",
            "LM == LM",
            "Q != null",
        ],
        &["A != B", "A == D", "A == N", "Q == null"],
    );
}

/// OPS-2, OPS-3, NUM-5: `<=>` of two scalars has a value, by symbol and by
/// name, in a `compare_` that a comparison of constants selects.
#[test]
fn a_comparison_written_with_the_full_comparison_has_a_value() {
    for body in [
        "lhs.amount <=> rhs.amount",
        "compare_(lhs.amount, rhs.amount)",
    ] {
        compare(
            &format!(
                r#"
struct M {{
    amount: f64
    note: str
}}
impl const fn compare_(lhs: M, rhs: M) -> CmpResult => {body}
const M1: M = M(amount: 1.0, note: "a")
const M2: M = M(amount: 1.0, note: "b")
const M3: M = M(amount: 2.0, note: "a")
const NAN: M = M(amount: 0.0 / 0.0, note: "a")
"#
            ),
            &[
                "M1 == M2",
                "M1 < M3",
                "M3 > M1",
                "M1 != M3",
                "NAN != NAN",
                "(1 <=> 2) == .less",
            ],
            &[
                "M1 == M3",
                "NAN == NAN",
                "NAN < M1",
                "(1 <=> 1) == .greater",
            ],
        );
    }
}

/// GEN-8c: a comparison whose value the compiler does not work out is an
/// error at the argument.
#[test]
fn a_comparison_with_no_value_is_reported_at_the_argument() {
    let text = format!(
        "{SHARED}{}",
        r#"
struct M { at: datetime }
impl const fn compare_(lhs: M, rhs: M) -> CmpResult =>
    if lhs.at + 1s == rhs.at { .equivalent } else { .less }
const M1: M = M(at: @2026-01-01T00:00Z)
const M2: M = M(at: @2026-01-01T00:00Z)
const fn told<const same: bool>() -> bool => same
const fn bad() -> bool => told<(M1 == M2)>()
"#
    );
    assert_eq!(codes(&text), ["type/generic.argument_constant"], "{text}");
}

/// UNIT-13, GEN-13: a struct constant in a written type is the value that the
/// same constant gives a call, and that its fields written out are.
#[test]
fn a_struct_constant_names_one_type_however_it_is_given() {
    let shared = r#"
struct S {
    a: i64
    b: f64
}
struct W<const s: S> { q: i64 }
struct Nest { w: list<W<C>> }
const C: S = S(a: 1, b: 2.0)
const D: S = S(a: 1, b: 3.0)
const fn mk<const s: S>() -> W<s> => W<s>(q: s.a)
const fn by_default<const s: S = C>() -> W<s> => W<s>(q: s.a)
const fn tk<const s: S>(x: W<s>) -> i64 => x.q + s.a
const fn made() -> W<C> => mk<C>()
const fn defaulted() -> W<C> => by_default()
const fn taken(x: W<C>) -> i64 => tk<C>(x) + tk(x)
const fn written(x: W<C>) -> W<S(a: 1, b: 2.0)> => x
const fn bound() -> i64 {
    let v: W<C> = mk<C>()
    return v.q
}
const fn nested() -> Nest => Nest(w: [mk<C>()])
fn graph(x: W<C>) -> i64 => tk<C>(x)
"#;
    let checked = module(shared);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let bad = format!("{shared}const fn bad() -> W<D> => mk<C>()\n");
    assert_eq!(codes(&bad), ["type/type.mismatch"]);
}

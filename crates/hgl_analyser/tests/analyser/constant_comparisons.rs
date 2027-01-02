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
    let text = format!("{declarations}{uses}");
    assert_eq!(checked.summary(), NONE, "{text}\n{}", checked.report);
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
/// name, in a `compare_` that a comparison of constants selects. EXPR-2: its
/// operands, and those of two lists or tuples, are bound by their names.
#[test]
fn a_comparison_written_with_the_full_comparison_has_a_value() {
    for body in [
        "lhs.amount <=> rhs.amount",
        "compare_(lhs.amount, rhs.amount)",
        "compare_(rhs: rhs.amount, lhs: lhs.amount)",
        "compare_(rhs: one(rhs.amount), lhs: one(lhs.amount))",
        "compare_(rhs: (rhs.amount, 0), lhs: (lhs.amount, 0))",
        // GEN-10: positions of one type share the answer for it.
        "compare_((0, 1.0, 0, lhs.amount), (0, 1.0, 0, rhs.amount))",
        "compare_(((0, 0, lhs.amount), 0), ((0, 0, rhs.amount), 0))",
    ] {
        compare(
            &format!(
                r#"
struct M {{
    amount: f64
    note: str
}}
const fn one(amount: f64) -> list<f64> => [amount]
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

/// A comparison, `M1 == M2`, whose value the compiler does not work out, with
/// functions that take it as a generic argument.
const UNREAD: &str = r#"
struct M { at: datetime }
impl const fn compare_(lhs: M, rhs: M) -> CmpResult =>
    if lhs.at + 1s == rhs.at { .equivalent } else { .less }
const M1: M = M(at: @2026-01-01T00:00Z)
const M2: M = M(at: @2026-01-01T00:00Z)
const fn told<const same: bool>() -> bool => same
const fn first<const all: list<bool>>() -> bool => all[0]
"#;

/// GEN-8c: a comparison whose value the compiler does not work out is an
/// error at the argument.
#[test]
fn a_comparison_with_no_value_is_reported_at_the_argument() {
    let text = format!("{SHARED}{UNREAD}");
    for call in [
        "told<(M1 == M2)>()",
        "told(same: M1 == M2)",
        "first<[(M1 == M2)]>()",
        "first(all: [true, M1 == M2])",
    ] {
        let text = format!("{text}const fn bad() -> bool => {call}\n");
        assert_eq!(codes(&text), ["type/generic.argument_constant"], "{text}");
    }
}

/// UNIT-13, GEN-8c: an operation on a constant whose value takes more steps than
/// a read may has no value here, and is made when the program runs. A comparison of one is
/// reported where a `compare_` decides it: one of its struct, or one that the
/// module's tests declare for its type.
#[test]
fn an_operation_on_a_constant_with_no_value_here_is_held() {
    let text = format!(
        "{SHARED}{UNREAD}{}",
        r#"
const fn kept<T>(value: T) -> T => value
const fn slow(value: i64) -> i64 {
    var last = value
    for i in 0..<100_000 { last = value }
    return last
}
const fn counted<const n: i64>() -> i64 => n
const N: i64 = slow(2)
const XS: list<i64> = kept([1, 2])
const K: M = kept(M(at: @2026-01-01T00:00Z))
"#
    );
    for call in [
        "counted<(N + 1)>() == 3",
        "told<(N == 2)>()",
        "told<(N + 1 == 3)>()",
        "told<(XS[0] == 1)>()",
        "first<[(N == 2)]>()",
    ] {
        let text = format!("{text}const fn good() -> bool => {call}\n");
        assert_eq!(codes(&text), NONE, "{text}");
    }
    let declared = "impl const fn compare_(lhs: i64, rhs: i64) -> CmpResult => .less";
    for bad in [
        "const fn bad() -> bool => told<(K == M1)>()\n".to_string(),
        format!("test scoped {{\n    {declared}\n    assert told<(N == 2)>()\n}}\n"),
    ] {
        let text = format!("{text}{bad}");
        assert_eq!(codes(&text), ["type/generic.argument_constant"], "{text}");
    }
}

/// GEN-6f, UNIT-13: a plain `==` of two boxes with no value here is held for the
/// run beside an `eq_` that needs a further argument or option, as it cannot
/// call that one. An `eq_` whose further parameter or option may be left out
/// counts (#5760), and so does one whose generic option has a default or is
/// resolved from the operands (GEN-2b). Its `requires` gives an omitted option no
/// value by a test against a constant (GEN-6f.3), but does by an equality with an
/// option that has one (GEN-3c, #5792). A `var` parameter is always given, also
/// where its type is `bool?` (FN-15, UNIT-8), and a pack can ask for an entry
/// (FN-19).
#[test]
fn a_candidate_that_needs_more_than_two_operands_decides_no_plain_comparison() {
    // CTRL-10, EXPR-6: what is read does not depend on how deep it is written.
    let deep = |guard: bool, source: &str| {
        format!(
            "eq_<const a: bool, const b: bool, const c: bool = {guard}>(lhs: i64, rhs: i64) \
             requires a == ({source}) && b == a"
        )
    };
    let arms = format!("{}b{}", "if c { ".repeat(20), " } else { c }".repeat(20));
    let negated = format!("{}c || b", "!".repeat(40));
    let alternating = |leaf: &str| {
        format!(
            "{}{leaf}{}",
            "if c == c { !(".repeat(12),
            ") } else { b }".repeat(12)
        )
    };
    let [deep_b, deep_c] = [true, false].map(|guard| deep(guard, &arms));
    let [negated_b, negated_c] = [false, true].map(|guard| deep(guard, &negated));
    let [alternating_b, alternating_c] = ["b", "c"].map(|leaf| deep(true, &alternating(leaf)));
    for (candidate, counts) in [
        ("", false),
        ("eq_(lhs: i64, rhs: i64, forced: bool)", false),
        ("eq_{forced: bool}(lhs: i64, rhs: i64)", false),
        ("eq_(lhs: i64, rhs: i64, forced: bool = true)", true),
        ("eq_{forced: bool = true}(lhs: i64, rhs: i64)", true),
        ("eq_(lhs: i64, rhs: i64, forced: bool?)", true),
        ("eq_(lhs: i64, rhs: i64, var forced: bool?)", false),
        ("eq_(lhs: i64, rhs: i64, more: ...i64)", true),
        ("eq_(lhs: i64, rhs: i64, more: ...i64{1:*})", false),
        ("eq_<...Ts{1:*}>(lhs: i64, rhs: i64, more: ...Ts)", false),
        ("eq_<const forced: bool>(lhs: i64, rhs: i64)", false),
        ("eq_<const forced: bool = true>(lhs: i64, rhs: i64)", true),
        ("eq_<const n: i64>(lhs: i64, rhs: Tag<n>)", true),
        // GEN-2b: the parameter that is left out does not say what `n` is.
        (
            "eq_<const n: i64>(lhs: i64, rhs: i64, extra: Tag<n>?)",
            false,
        ),
        (
            "eq_<const forced: bool>(lhs: i64, rhs: i64) requires forced == true",
            false,
        ),
        // GEN-3c: neither option gives the other a value.
        (
            "eq_<const a: bool, const b: bool>(lhs: i64, rhs: i64) requires a == b",
            false,
        ),
        // GEN-3c.1, GEN-8d: the default of `other` gives `forced` its value.
        (
            "eq_<const forced: bool, const other: bool = true>(lhs: i64, rhs: i64) \
             requires forced == other",
            true,
        ),
        // GEN-3c.3: what one equality gives, another can read.
        (
            "eq_<const a: i64, const b: i64, const c: i64 = 3>(lhs: i64, rhs: i64) \
             requires a == b + c && b == c",
            true,
        ),
        (
            "eq_<const a: i64, const b: i64, const c: i64 = 3>(lhs: i64, rhs: i64) \
             requires a == b + c",
            false,
        ),
        // GEN-3c.3: each of `a` and `b` waits for the other.
        (
            "eq_<const a: i64, const b: i64, const c: i64 = 3>(lhs: i64, rhs: i64) \
             requires a == -b + c && b == -a + c",
            false,
        ),
        // EXPR-6: `c || b` is true whatever `b` is, and then gives `a`.
        (
            "eq_<const a: bool, const b: bool, const c: bool = true>(lhs: i64, rhs: i64) \
             requires a == (c || b) && b == a",
            true,
        ),
        // `false || b` reads `b`, which waits for `a`.
        (
            "eq_<const a: bool, const b: bool, const c: bool = false>(lhs: i64, rhs: i64) \
             requires a == (c || b) && b == a",
            false,
        ),
        (
            "eq_<const a: bool, const b: bool, const c: bool = false>(lhs: i64, rhs: i64) \
             requires a == (!c || b) && b == a",
            true,
        ),
        // The value that an equality gives `d` decides too.
        (
            "eq_<const a: bool, const b: bool, const c: bool = false, const d: bool>(lhs: i64, rhs: i64) \
             requires d == !c && a == (d || b) && b == a",
            true,
        ),
        (
            "eq_<const a: bool, const b: bool, const c: bool = false, const d: bool>(lhs: i64, rhs: i64) \
             requires d == !!c && a == (d || b) && b == a",
            false,
        ),
        // CTRL-10: the guard chooses the arm, and only that one is read.
        (
            "eq_<const a: bool, const b: bool, const c: bool = true>(lhs: i64, rhs: i64) \
             requires a == (if c { c } else { b }) && b == a",
            true,
        ),
        (
            "eq_<const a: bool, const b: bool, const c: bool = false>(lhs: i64, rhs: i64) \
             requires a == (if c { c } else { b }) && b == a",
            false,
        ),
        // A read by a known index takes that part alone.
        (
            "eq_<const a: bool, const b: bool, const c: bool = true>(lhs: i64, rhs: i64) \
             requires a == (c, b)[0] && b == a",
            true,
        ),
        (
            "eq_<const a: bool, const b: bool, const c: bool = true>(lhs: i64, rhs: i64) \
             requires a == (c, b)[1] && b == a",
            false,
        ),
        // GEN-3c.3: a part or an arm that an equality passes on keeps its value.
        (
            "eq_<const a: bool, const b: bool, const c: bool = false, const d: bool>(lhs: i64, rhs: i64) \
             requires d == (c, b)[0] && a == (d || b) && b == a",
            false,
        ),
        (
            "eq_<const a: bool, const b: bool, const c: bool = true, const d: bool>(lhs: i64, rhs: i64) \
             requires d == (c, b)[0] && a == (d || b) && b == a",
            true,
        ),
        (
            "eq_<const a: bool, const b: bool, const c: bool = false, const d: bool>(lhs: i64, rhs: i64) \
             requires d == (if c { b } else { c }) && a == (d || b) && b == a",
            false,
        ),
        (
            "eq_<const a: bool, const b: bool, const c: bool = false, const d: bool>(lhs: i64, rhs: i64) \
             requires d == (if c { b } else { !c }) && a == (d || b) && b == a",
            true,
        ),
        // A part of a part is read alone, and so is one of a tuple passed on.
        (
            "eq_<const a: bool, const b: bool, const c: bool = true, const d: bool>(lhs: i64, rhs: i64) \
             requires d == ((c, b), b)[0][0] && a == (d || b) && b == a",
            true,
        ),
        (
            "eq_<const a: bool, const b: bool, const c: bool = false, const d: tuple<bool, bool>>(lhs: i64, rhs: i64) \
             requires d == (c, !c) && a == (d[0] || b) && b == a",
            false,
        ),
        (
            "eq_<const a: bool, const b: bool, const c: bool = false, const d: tuple<bool, bool>>(lhs: i64, rhs: i64) \
             requires d == (c, !c) && a == (d[1] || b) && b == a",
            true,
        ),
        (deep_b.as_str(), false),
        (deep_c.as_str(), true),
        (negated_b.as_str(), false),
        (negated_c.as_str(), true),
        (alternating_b.as_str(), false),
        (alternating_c.as_str(), true),
        // GEN-3c: alternating choices through `given` exhaust the step budget
        // without overflowing the stack.
        (
            "eq_<const a: bool, const b: bool, const c: bool = true, const d: bool, const e: bool>(lhs: i64, rhs: i64) \
             requires a == !(if c == c { b } else { c }) && b == !(if c == c { a } else { c }) \
             && d == !(if c == c { a } else { e }) && e == d",
            true,
        ),
        // GEN-3c: an equality of tuples binds no name inside them.
        (
            "eq_<const a: bool, const b: bool, const c: bool = true>(lhs: i64, rhs: i64) \
             requires (a, b) == (c, c)",
            false,
        ),
    ] {
        let (head, requires) = match candidate.split_once(" requires ") {
            Some((head, condition)) => (head, format!(" requires {condition}")),
            None => (candidate, String::new()),
        };
        let declared = match head {
            "" => String::new(),
            head => format!("impl const fn {head} -> bool{requires} => true\n"),
        };
        let text = format!(
            r#"
struct Tag<const n: i64> {{ v: i64 }}
const fn slow<T>(value: T?) -> T? {{
    var last = value
    for i in 0..<100_000 {{ last = value }}
    return last
}}
const LEFT_NUMBER: i64? = slow<i64>(null)
const RIGHT_TEXT: str? = slow<str>(null)
const LEFT: any? = LEFT_NUMBER
const RIGHT: any? = RIGHT_TEXT
const fn flag<const enabled: bool>() -> bool => enabled
test joined {{
    assert flag<(LEFT == RIGHT)>()
}}
{declared}"#
        );
        let found = codes(&text);
        if counts {
            // Such a candidate can also tie with core's (GEN-6h), a warning.
            let refused = "type/generic.argument_constant".to_string();
            assert!(found.contains(&refused), "{found:?}\n{text}");
        } else {
            assert_eq!(found, NONE, "{text}");
        }
    }
}

/// GEN-3c.1, GEN-8d, GEN-10b.1: a `requires` gives an omitted option that has no
/// default the value of another's default, and the call selects the candidate. So
/// a comparison of constants counts such a candidate too (#5792).
#[test]
fn an_equality_with_a_default_still_gives_an_omitted_option() {
    let text = "operator op(x: i64) -> i64\n\
         impl const fn op<const a: i64, const b: i64 = 3>(x: i64) -> i64 requires a == b => a\n\
         const fn used() -> i64 => op(1)\n";
    assert_eq!(codes(text), NONE, "{text}");
}

/// TYPE-8, OPS-2, GEN-5l: `==` of two `any` with no value here is held for the
/// run beside an `eq_` of two `any?`, which core's outranks. That `eq_` counts
/// where an operand is an `any?`, and so does one of two `any`. A `compare_` of
/// two `any?` decides too, as core's `==` reads it (OPS-12): the comparison has
/// the value it gives, and is refused where that is not worked out (#5766).
#[test]
fn an_equality_of_optional_boxes_decides_no_comparison_of_required_ones() {
    let truth = "bool => true";
    let less = "CmpResult => .less";
    // The reader does not add to a `datetime`, as for `UNREAD`.
    let unread = "CmpResult => if CLOCK + 1s == CLOCK { .equivalent } else { .less }";
    for (operator, ty, result, compared, refused) in [
        ("eq_", "any?", truth, "LEFT == RIGHT", false),
        ("eq_", "any?", truth, "LEFT != RIGHT", false),
        ("ne_", "any?", truth, "LEFT != RIGHT", false),
        ("eq_", "any?", truth, "LEFT == MAYBE", true),
        ("eq_", "any?", truth, "MAYBE == MAYBE", true),
        ("eq_", "any", truth, "LEFT == RIGHT", true),
        ("compare_", "any?", less, "LEFT == RIGHT", false),
        ("compare_", "any?", unread, "LEFT == RIGHT", true),
    ] {
        let text = format!(
            r#"
const fn given<T>(value: T) -> T {{
    var last = value
    for i in 0..<100_000 {{ last = value }}
    return last
}}
const NUMBER: i64 = given<i64>(1)
const TEXT: str = given<str>("a")
const LEFT: any = NUMBER
const RIGHT: any = TEXT
const MAYBE: any? = NUMBER
const CLOCK: datetime = @2026-01-01T00:00Z
const fn flag<const enabled: bool>() -> bool => enabled
test boxes {{
    impl const fn {operator}(lhs: {ty}, rhs: {ty}) -> {result}
    assert flag<({compared})>()
}}
"#
        );
        let found = codes(&text);
        if refused {
            let code = "type/generic.argument_constant".to_string();
            assert!(found.contains(&code), "{found:?}\n{text}");
        } else {
            assert_eq!(found, NONE, "{text}");
        }
    }
}

/// GEN-8c: a part that waits for a generic parameter excuses no other part,
/// and a comparison that waited with it is reported for the call that gives it.
#[test]
fn a_comparison_beside_a_parameter_is_reported() {
    let text = format!("{SHARED}{UNREAD}");
    let outer = |body: &str, given: &str| {
        format!(
            "{text}const fn outer<const b: bool>() -> bool => {body}\n\
             const fn call() -> bool => outer<{given}>()\n"
        )
    };
    for body in ["first<[b, (M1 == M2)]>()", "told<(b && M1 == M2)>()"] {
        let text = outer(body, "true");
        assert_eq!(codes(&text), ["type/generic.argument_constant"], "{text}");
    }
    // EXPR-6: `false &&` does not evaluate the comparison.
    let skipped = outer("told<(b && M1 == M2)>()", "false");
    assert_eq!(codes(&skipped), NONE, "{skipped}");
}

/// GEN-5, OPS-12, TST-1: `<=>` of two scalars has the value of the candidate
/// that its scope selects, which is core's only where none is more specific.
#[test]
fn a_scalar_comparison_has_the_value_of_its_scoped_candidate() {
    let checked = module(&format!(
        "{SHARED}{}",
        r#"
const fn holds(x: Flag<true>) -> bool => true
const fn outside() -> Flag<false> => flag<((2 <=> 1) == .less)>()
test scoped {
    impl const fn compare_(lhs: i64, rhs: i64) -> CmpResult => .less
    assert holds(flag<((2 <=> 1) == .less)>())
    assert holds(flag<(compare_(2, 1) == .less)>())
    assert holds(flag<((2.0 <=> 1.0) == .greater)>())
}
"#
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-5, OPS-12, GEN-8c: `==` and `!=` of two scalars, or of two members of an
/// enum as `<=>` gives one, are not folded where a declared `eq_` or `ne_` is
/// the one selected. The compiler works out none of these, and says so.
#[test]
fn an_equality_of_two_scalars_waits_for_its_scoped_candidate() {
    let unknown = &["type/generic.argument_constant"][..];
    let none = &NONE[..];
    let equal = "impl const fn eq_(lhs: CmpResult, rhs: CmpResult) -> bool => false";
    let unequal = "impl const fn ne_(lhs: CmpResult, rhs: CmpResult) -> bool => false";
    let equal_text = "impl const fn eq_(lhs: str, rhs: str) -> bool => false";
    // GEN-6f: a plain `==` calls no candidate that needs more than its operands.
    let needs_input = "impl const fn eq_(lhs: str, rhs: str, forced: bool) -> bool => forced";
    let needs_option =
        "impl const fn eq_<const forced: bool>(lhs: str, rhs: str) -> bool => forced";
    let has_default =
        "impl const fn eq_<const forced: bool = false>(lhs: str, rhs: str) -> bool => forced";
    let ordered =
        format!("{equal}\n    impl const fn compare_(lhs: i64, rhs: i64) -> CmpResult => .less");
    let same = "(1 <=> 2) == CmpResult.less";
    let other = "(1 <=> 2) != CmpResult.greater";
    for (candidate, comparison, expected) in [
        ("", same, none),
        ("", other, none),
        (equal, same, unknown),
        (equal, other, unknown),
        (equal, "CmpResult.less == CmpResult.less", unknown),
        (ordered.as_str(), same, unknown),
        (equal, "\"a\" == \"a\"", none),
        (unequal, same, none),
        (unequal, other, unknown),
        (equal_text, "\"a\" == \"a\"", unknown),
        (equal_text, "\"a\" != \"b\"", unknown),
        (equal_text, same, none),
        (needs_input, "\"a\" == \"a\"", none),
        (needs_input, "\"a\" != \"b\"", none),
        (needs_option, "\"a\" == \"a\"", none),
        (has_default, "\"a\" == \"a\"", unknown),
    ] {
        let asked = match expected.is_empty() {
            true => format!("holds(flag<({comparison})>())"),
            false => format!("told<({comparison})>()"),
        };
        let text = format!(
            r#"{SHARED}
const fn told<const same: bool>() -> bool => same
const fn holds(x: Flag<true>) -> bool => true
const fn outside() -> Flag<true> => flag<({same} && {other})>()
test scoped {{
    {candidate}
    let direct = {comparison}
    assert {asked}
}}
"#
        );
        assert_eq!(codes(&text), expected, "{text}");
    }
}

/// OPS-14, TST-1: two values of an abstract struct, a list or a tuple are equal
/// where each part is equivalent by its order, which a program can declare
/// apart from the part's `==`. A part with no order, as a nullable one or a
/// dictionary's value, counts by its `==` (OPS-2), and so does a struct with
/// such a field, whatever the order of its other fields.
#[test]
fn an_ordered_part_counts_by_its_order() {
    let checked = module(&format!(
        "{SHARED}{}",
        r#"
abstract struct Base { n: i64 }
struct Child : Base { m: i64 }
abstract struct Named { name: str }
struct Inner { n: i64 }
struct Loose { n: i64? }
struct Holds : Named { inner: Inner }
struct Parts : Named {
    loose: Loose
    counts: dict<str, i64>
}
struct Plain { n: i64 }
struct Outer { inner: Inner }
struct Mixed {
    inner: Inner
    loose: Loose
}
struct Deep : Named { outer: Outer }
struct Blend : Named { mixed: Mixed }
const A: Base = Child(n: 1, m: 1)
const O: Named = Deep(name: "a", outer: Outer(inner: Inner(n: 1)))
const M: Named = Blend(name: "a", mixed: Mixed(inner: Inner(n: 1), loose: Loose(n: 1)))
const H: Named = Holds(name: "a", inner: Inner(n: 1))
const P: Named = Parts(name: "a", loose: Loose(n: 1), counts: {"k": 1})
const L: list<i64> = [1]
const NONE: list<i64> = []
const T: tuple<str, i64> = ("a", 1)
const LA: list<Base> = [A]
const D: dict<str, i64> = {"k": 1}
const S: Plain = Plain(n: 1)
const fn holds(x: Flag<true>) -> bool => true
const fn outside() -> Flag<true> => flag<(A == A && H == H && L == L && T == T && LA == LA && O == O && M == M)>()
test scoped {
    impl const fn compare_(lhs: i64, rhs: i64) -> CmpResult => .less
    assert holds(flag<(A != A)>())
    assert holds(flag<(H != H)>())
    assert holds(flag<(O != O)>())
    assert holds(flag<(M == M)>())
    assert holds(flag<(L != L)>())
    assert holds(flag<(T != T)>())
    assert holds(flag<(LA != LA)>())
    assert holds(flag<(NONE == NONE)>())
    assert holds(flag<(P == P)>())
    assert holds(flag<(D == D)>())
    assert holds(flag<(S == S)>())
}
"#
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-5, OPS-14, TST-1: a `compare_` of a list that a test declares is more
/// specific than core's, and decides `==` of two whatever their lengths, also as
/// a part (OPS-2). One of another element's list does not take them.
#[test]
fn a_scoped_comparison_of_a_collection_decides() {
    for (outcome, same) in [("less", false), ("equivalent", true)] {
        let checked = module(&format!(
            r#"{SHARED}
const L: list<i64> = [1]
const LONGER: list<i64> = [1, 2]
const NONE: list<i64> = []
const T: tuple<list<i64>, str> = ([1], "a")
const U: tuple<list<i64>, i64?> = ([1], 2)
const D: dict<str, list<i64>> = {{"k": [1]}}
const S: list<str> = ["a"]
const fn holds(x: Flag<true>) -> bool => true
const fn outside() -> Flag<true> => flag<(L == L && NONE == NONE && L != LONGER && T == T)>()
test scoped {{
    impl const fn compare_(lhs: list<i64>, rhs: list<i64>) -> CmpResult => .{outcome}
    assert holds(flag<((L == L) == {same})>())
    assert holds(flag<((NONE == NONE) == {same})>())
    assert holds(flag<((L == LONGER) == {same})>())
    assert holds(flag<((L != LONGER) != {same})>())
    assert holds(flag<((T == T) == {same})>())
    assert holds(flag<((U == U) == {same})>())
    assert holds(flag<((D == D) == {same})>())
    assert holds(flag<(S == S)>())
}}
"#
        ));
        assert_eq!(checked.summary(), NONE, "{outcome}\n{}", checked.report);
    }
}

/// TYPE-14, TYPE-18, OPS-2: a list of a `Type` and a `null` is compared by each
/// of its elements, as it is read and where a `compare_` of lists that a test
/// declares holds it with its type, beside a list which that one does take.
#[test]
fn a_list_of_nullable_types_compares_each_element() {
    let cases = [
        ("X == Y", false),
        ("X != Y", true),
        ("X == SAME", true),
        ("X != SAME", false),
        ("X == TURNED", false),
        ("TWO == TWO", true),
        ("TWO == X", false),
    ];
    let declarations = r#"
const X: list<Type?> = [type(1), null]
const Y: list<Type?> = [type(1.0), null]
const SAME: list<Type?> = [type(2), null]
const TURNED: list<Type?> = [null, type(1)]
const TWO: list<Type?> = [type(1), type(1.0)]
const L: list<i64> = [1]
"#;
    let of = |value: bool| {
        (cases.iter().filter(|(_, holds)| *holds == value))
            .map(|(one, _)| *one)
            .collect::<Vec<_>>()
    };
    compare(declarations, &of(true), &of(false));
    let asserts: String = (cases.iter())
        .map(|(one, value)| format!("    assert holds(flag<(({one}) == {value})>())\n"))
        .collect();
    let text = format!(
        "{SHARED}{declarations}const fn holds(x: Flag<true>) -> bool => true\n\
         test scoped {{\n    \
         impl const fn compare_(lhs: list<i64>, rhs: list<i64>) -> CmpResult => .less\n\
         {asserts}    assert holds(flag<(L != L)>())\n}}\n"
    );
    assert_eq!(codes(&text), NONE, "{text}");
}

/// GEN-5, OPS-14, GEN-8c: a `compare_` or an `eq_` can take two lists of
/// different sizes. Where one in scope may, the comparison has no value, and is
/// no guess from their lengths. Two of one size have theirs, but for those that
/// an `eq_` takes, or a `ne_` for `!=`: the compiler works out none that one of
/// these decides, and `!=` is then no negation of `==` (OPS-12). An `eq_` of two
/// lists that needs a further argument takes none of them (GEN-6f, #5792).
#[test]
fn a_scoped_comparison_of_two_sizes_has_no_value() {
    let unknown = &["type/generic.argument_constant"][..];
    let none = &NONE[..];
    let compare = "compare_(lhs: list<i64, 1>, rhs: list<i64, 2>) -> CmpResult => .greater";
    let equal = "eq_(lhs: list<i64, 1>, rhs: list<i64, 2>) -> bool => true";
    let equal_lists = "eq_(lhs: list<i64>, rhs: list<i64>) -> bool => false";
    let needs_more = "eq_(lhs: list<i64>, rhs: list<i64>, forced: bool) -> bool => forced";
    let has_default = "eq_(lhs: list<i64>, rhs: list<i64>, forced: bool = true) -> bool => forced";
    let unequal_lists = "ne_(lhs: list<i64>, rhs: list<i64>) -> bool => true";
    let unequal_sizes = "ne_(lhs: list<i64, 1>, rhs: list<i64, 2>) -> bool => false";
    let unequal_structs = "ne_(lhs: Cell, rhs: Cell) -> bool => true";
    let unequal_parents = "ne_(lhs: Area, rhs: Area) -> bool => true";
    for (candidate, comparison, expected) in [
        (compare, "(ONE <=> TWO) == .greater", unknown),
        (compare, "ONE != TWO", unknown),
        (compare, "ONE == ONE", none),
        (equal, "ONE == TWO", unknown),
        (equal_lists, "L == L", unknown),
        (equal_lists, "S == S", none),
        (needs_more, "L == L", none),
        (has_default, "L == L", unknown),
        (unequal_lists, "L != L", unknown),
        (unequal_lists, "L == L", none),
        (unequal_sizes, "ONE != TWO", unknown),
        (unequal_structs, "CELL != CELL", unknown),
        (unequal_parents, "AREA != AREA", unknown),
        (unequal_parents, "AREA == AREA", none),
    ] {
        let text = format!(
            r#"{SHARED}
const ONE: list<i64, 1> = [1]
const TWO: list<i64, 2> = [1, 2]
const L: list<i64> = [1]
const S: tuple<str, str> = ("a", "b")
struct Cell {{ n: i64 }}
const CELL: Cell = Cell(n: 1)
abstract struct Area {{ n: i64 }}
struct Plot : Area {{}}
const AREA: Area = Plot(n: 1)
const fn told<const same: bool>() -> bool => same
const fn outside() -> Flag<true> => flag<(ONE != TWO)>()
test scoped {{
    impl const fn {candidate}
    assert told<({comparison})>()
}}
"#
        );
        assert_eq!(codes(&text), expected, "{text}");
    }
}

/// OPS-12, GEN-5, GEN-8c: an `eq_` that a program declares can require a
/// `compare_` and answer otherwise. What it requires is not what it gives, so
/// `==`, `!=` and a part that it decides have no value. Where core's `eq_` is
/// selected, its one requirement is the answer.
#[test]
fn an_eq_that_requires_a_compare_is_not_read_from_it() {
    let declarations = r#"
struct Box<T> { value: T }
struct Holder { held: Box<i64> }
const A: Box<i64> = Box<i64>(value: 1)
const B: Box<i64> = Box<i64>(value: 2)
const LA: list<Box<i64>> = [A]
const LB: list<Box<i64>> = [B]
const HA: Holder = Holder(held: A)
const HB: Holder = Holder(held: B)
"#;
    let equal = ["A == B", "LA == LB", "(A, 1) == (B, 1)", "HA == HB"];
    let unequal = ["A != B", "LA != LB", "(A, 1) != (B, 1)", "HA != HB"];
    compare(declarations, &unequal, &equal);
    let decides = "compare_(lhs: Box<i64>, rhs: Box<i64>) -> CmpResult => .equivalent";
    let scoped = format!("{declarations}impl const fn {decides}\n");
    compare(&scoped, &equal, &unequal);
    // Each body gives true for `A` and `B`.
    for (required, body) in [
        (
            "compare_(T, T) -> CmpResult",
            "compare_(lhs.value, rhs.value) != CmpResult.greater",
        ),
        ("eq_(T, T) -> bool", "lhs.value == rhs.value || true"),
    ] {
        for comparison in ["A == B", "A != B", "LA == LB", "LA != LB", "HA == HB"] {
            let text = format!(
                "{SHARED}{declarations}\
                 impl const fn eq_<T>(lhs: Box<T>, rhs: Box<T>) -> bool\n    \
                 requires {required} => {body}\n\
                 const fn bad() -> i64 => flag<({comparison})>().value\n"
            );
            assert_eq!(codes(&text), ["type/generic.argument_constant"], "{text}");
        }
    }
}

/// TYPE-3, OPS-14: a constant is compared as the type it is declared with, also
/// where it, a part of it or a field names a constant of another. Two values of an abstract struct
/// compare by their fields, whatever `compare_` the struct they hold has.
#[test]
fn a_constant_that_names_a_child_compares_as_its_parent() {
    compare(
        &format!(
            "{SHAPES}{}",
            r#"
impl const fn compare_(lhs: Round, rhs: Round) -> CmpResult => lhs.area <=> rhs.area
const C: Round = Round(area: 1.0, radius: 2.0)
const D: Round = Round(area: 1.0, radius: 3.0)
const A: Shape = C
const B: Shape = D
const AGAIN: Shape = A
const M: Round? = C
const X: list<Shape> = [C]
const Y: list<Shape> = [D]
const ROUNDS: list<Round> = [C]
const OTHERS: list<Round> = [D]
struct Holder { shape: Shape }
const HC: Holder = Holder(shape: C)
const HD: Holder = Holder(shape: D)
"#
        ),
        &[
            "C == D",
            "A != B",
            "A == AGAIN",
            "(A, 1) != (B, 1)",
            "M == D",
            "X == X",
            "X != Y",
            "(X, 1) != (Y, 1)",
            "{\"k\": A} != {\"k\": B}",
            "{\"k\": X} == {\"k\": X}",
            "ROUNDS == OTHERS",
            "HC.shape != HD.shape",
            "HC.shape == A",
        ],
        &[
            "A == B",
            "AGAIN == B",
            "C != D",
            "X == Y",
            "{\"k\": A} == {\"k\": B}",
            "{\"k\": X} == {\"k\": Y}",
            "HC == HD",
        ],
    );
}

/// The program that compares two `M` by a `compare_` of the body `body`, beside
/// the module's `declared`, and its codes. It compares them outside the tests and,
/// where there is a `candidate`, in a test beside another that declares it.
fn compared_beside(declared: &str, body: &str, candidate: Option<&str>) -> (String, Vec<String>) {
    let tests = candidate.map(|candidate| {
        format!(
            r#"
test declares {{
    impl const fn {candidate} -> CmpResult => .less
    assert true
}}
test another {{
    assert told<(M1 == M2)>()
}}
"#
        )
    });
    let tests = tests.unwrap_or_default();
    let text = format!(
        r#"{SHARED}
struct M {{
    amount: i64
    note: str
}}
{declared}
impl const fn compare_(lhs: M, rhs: M) -> CmpResult => {body}
const M1: M = M(amount: 1, note: "a")
const M2: M = M(amount: 1, note: "b")
const fn told<const same: bool>() -> bool => same
const fn outside() -> Flag<true> => flag<(M1 == M2)>()
{tests}"#
    );
    let found = codes(&text);
    (text, found)
}

/// GEN-5, TST-1: a candidate that a test declares counts in every test of its
/// module, inside the bodies they call too. A `compare_` body that it may
/// change has no value there, and keeps the one it has outside the tests.
#[test]
fn a_body_that_a_test_candidate_may_change_has_no_value_in_a_test() {
    let unknown = &["type/generic.argument_constant"][..];
    let by_amount = "const fn by_amount(a: i64, b: i64) -> CmpResult => a <=> b";
    for (body, of_i64) in [
        ("lhs.amount <=> rhs.amount", unknown),
        ("by_amount(lhs.amount, rhs.amount)", unknown),
        ("compare_((lhs.amount, 0), (rhs.amount, 0))", unknown),
        (
            "if lhs.amount < rhs.amount { .less } else { .equivalent }",
            unknown,
        ),
        // OPS-12: core has an `eq_` of two `i64` that asks no `compare_`.
        (
            "if lhs.amount == rhs.amount { .equivalent } else { .less }",
            &NONE[..],
        ),
    ] {
        for (scalar, expected) in [("i64", of_i64), ("str", &NONE[..])] {
            let candidate = format!("compare_(lhs: {scalar}, rhs: {scalar})");
            let (text, found) = compared_beside(by_amount, body, Some(&candidate));
            assert_eq!(found, expected, "{text}");
        }
    }
}

/// GEN-6f, TST-1: a candidate that a test declares changes no body whose calls
/// cannot select it: one with a parameter or an option that they do not give and
/// that has no default. It changes one whose call gives what it needs (#5792). The
/// module's own candidate takes `i64?`, so the test's is the more specific one.
#[test]
fn a_test_candidate_changes_only_a_body_that_gives_what_it_needs() {
    let unknown = &["type/generic.argument_constant"][..];
    let none = &NONE[..];
    let plain = ("", "lhs.amount <=> rhs.amount");
    let gives = (
        "impl const fn compare_(lhs: i64?, rhs: i64?, forced: bool = false) -> CmpResult => \
         .equivalent",
        "compare_(lhs.amount, rhs.amount, forced: true)",
    );
    // The constants do not reach the call, whose pack has no value here.
    let packs = (
        "impl const fn compare_(lhs: i64?, rhs: i64?, more: ...bool) -> CmpResult => .less",
        "if lhs.amount == rhs.amount { .equivalent } else { \
         compare_(lhs.amount, rhs.amount, true) }",
    );
    for (declared, body) in [plain, gives, packs] {
        let (text, found) = compared_beside(declared, body, None);
        assert_eq!(found, NONE, "{text}");
    }
    for (of, needs, expected) in [
        (plain, "(lhs: i64, rhs: i64, forced: bool)", none),
        (plain, "{forced: bool}(lhs: i64, rhs: i64)", none),
        (plain, "<const forced: bool>(lhs: i64, rhs: i64)", none),
        (plain, "(lhs: i64, rhs: i64, var forced: bool?)", none),
        (plain, "(lhs: i64, rhs: i64, more: ...i64{1:*})", none),
        (plain, "(lhs: i64, rhs: i64, forced: bool = true)", unknown),
        (plain, "{forced: bool = true}(lhs: i64, rhs: i64)", unknown),
        (
            plain,
            "<const forced: bool = true>(lhs: i64, rhs: i64)",
            unknown,
        ),
        (gives, "(lhs: i64, rhs: i64, forced: bool)", unknown),
        (
            gives,
            "(lhs: i64, rhs: i64, forced: bool, extra: bool = true)",
            unknown,
        ),
        // FN-8: one argument supplies one parameter, in either order.
        (
            gives,
            "(lhs: i64, rhs: i64, forced: bool, extra: bool)",
            none,
        ),
        (
            gives,
            "(lhs: i64, rhs: i64, extra: bool, forced: bool)",
            none,
        ),
        (packs, "(lhs: i64, rhs: i64, a: bool)", unknown),
        (packs, "(lhs: i64, rhs: i64, a: bool, b: bool)", none),
        // FN-8, FN-19: a pack takes entries of its type, as many as it asks for,
        // and a named one takes none that has no name.
        (packs, "(lhs: i64, rhs: i64, more: ...bool{1})", unknown),
        (packs, "(lhs: i64, rhs: i64, more: ...bool{2})", none),
        (packs, "(lhs: i64, rhs: i64, more: ...str{1:*})", none),
        (
            packs,
            "<...Ts>(lhs: i64, rhs: i64, more: ...{Ts}{1:*})",
            none,
        ),
        // FN-18: an argument with no braces gives no brace parameter.
        (gives, "{forced: bool}(lhs: i64, rhs: i64)", none),
    ] {
        let (declared, body) = of;
        let (text, found) = compared_beside(declared, body, Some(&format!("compare_{needs}")));
        assert_eq!(found, expected, "{text}");
    }
}

/// GEN-8c: a comparison inside a list has its value there.
#[test]
fn a_comparison_inside_an_argument_has_a_value() {
    let checked = module(&format!(
        "{SHARED}{}",
        r#"
struct M {
    amount: i64
    note: str
}
impl const fn compare_(lhs: M, rhs: M) -> CmpResult => lhs.amount <=> rhs.amount
const M1: M = M(amount: 1, note: "a")
const M2: M = M(amount: 1, note: "b")
native const fn second<const all: list<bool>>() -> Flag<all[1]>
const fn after_the_name() -> Flag<true> => second<[false, (M1 == M2)]>()
const fn by_name() -> Flag<false> => second(all: [true, M1 != M2])
"#
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-8c, OPS-12, FN-20: a `compare_` that only the typed evaluator can run,
/// here for its `expect` line and its loop, is typed before the calls that
/// need its value. One that fails is the argument's failure (ERR-9).
#[test]
fn a_comparison_that_needs_a_typed_body_has_a_value() {
    let shared = format!(
        "{SHARED}{}",
        r#"
struct M {
    amount: i64
    note: str
}
const fn counted(amount: i64) -> i64 {
    var total = 0
    for step in [1, 2] { total += step * amount }
    return total
}
impl const fn compare_(lhs: M, rhs: M) -> CmpResult
    expect lhs.amount >= 0 raises "numeric.out_of_range"
{
    return counted(lhs.amount) <=> counted(rhs.amount)
}
const M1: M = M(amount: 1, note: "a")
const M2: M = M(amount: 1, note: "b")
const M3: M = M(amount: 2, note: "a")
const BELOW: M = M(amount: -1, note: "a")
"#
    );
    let checked = module(&format!(
        "{shared}{}",
        "const fn equal() -> Flag<true> => flag<(M1 == M2)>()\n\
         const fn named() -> Flag<true> => flag(B: M1 == M2)\n\
         const fn below() -> Flag<true> => flag<(M1 < M3)>()\n\
         const fn apart() -> Flag<false> => flag<(M1 == M3)>()\n"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for call in ["flag<(BELOW == M1)>()", "flag(B: BELOW == M1)"] {
        let text = format!("{shared}const fn bad() -> i64 => {call}.value\n");
        assert_eq!(codes(&text), ["type/constant.failure"], "{text}");
    }
}

/// GEN-8c, OPS-12, GEN-5: a `compare_` may call an operator of the program, as
/// it may a plain `const fn`. The value candidates are typed before the calls
/// that need the comparison's value, so an argument for a parameter that only
/// the candidate has, and an `expect` line, leave it known (#5867).
#[test]
fn a_comparison_whose_body_calls_a_programs_operator_has_a_value() {
    let line = "\n    expect lhs.amount > 0 raises \"numeric.out_of_range\"\n";
    for (further, given) in [("", ""), (", forced: bool = false", ", forced: true")] {
        for line in ["", line] {
            for (rate, holds, fails) in [(0, "M1 == M2", "M1 != M2"), (1, "M1 < M2", "M1 == M2")] {
                let declarations = format!(
                    r#"
operator rated<T>(x: T) -> i64
impl const fn rated(x: i64?{further}) -> i64 => {rate}
struct M {{ amount: i64 }}
impl const fn compare_(lhs: M, rhs: M) -> CmpResult{line} =>
    if rated(lhs.amount{given}) == 0 {{ .equivalent }} else {{ .less }}
const M1: M = M(amount: 1)
const M2: M = M(amount: 2)
"#
                );
                compare(&declarations, &[holds], &[fails]);
            }
        }
    }
}

/// GEN-5, TST-1: a candidate that a test declares may take the call in the
/// body of a `compare_`. The comparison then has no value in a test, and keeps
/// the one it has outside.
#[test]
fn a_test_candidate_of_a_called_operator_leaves_a_comparison_open() {
    let text = format!(
        "{SHARED}{}",
        r#"
operator rated<T>(x: T) -> i64
impl const fn rated(x: i64?) -> i64 => 0
struct M { amount: i64 }
impl const fn compare_(lhs: M, rhs: M) -> CmpResult =>
    if rated(lhs.amount) == 0 { .equivalent } else { .less }
const M1: M = M(amount: 1)
const M2: M = M(amount: 2)
const fn told<const same: bool>() -> bool => same
const fn outside() -> Flag<true> => flag<(M1 == M2)>()
test declares {
    impl const fn rated(x: i64) -> i64 => 1
    assert told<(M1 == M2)>()
}
"#
    );
    assert_eq!(codes(&text), ["type/generic.argument_constant"], "{text}");
}

/// OPS-2, ERR-9: as when the program runs, the first part that differs
/// decides, and a comparison after it that would fail is not made.
#[test]
fn a_comparison_stops_at_the_first_part_that_differs() {
    compare(
        r#"
struct M { amount: i64 }
impl const fn compare_(lhs: M, rhs: M) -> CmpResult =>
    if 6 // rhs.amount > 0 && lhs.amount == rhs.amount { .equivalent } else { .less }
struct Two {
    a: M
    b: M
}
const ONE: M = M(amount: 1)
const TWO: M = M(amount: 2)
const ZERO: M = M(amount: 0)
const LA: list<M> = [ONE, ONE]
const LB: list<M> = [TWO, ZERO]
const TA: tuple<M, M> = (ONE, ONE)
const TB: tuple<M, M> = (TWO, ZERO)
const SA: Two = Two(a: ONE, b: ONE)
const SB: Two = Two(a: TWO, b: ZERO)
"#,
        &["LA != LB", "TA != TB", "SA != SB"],
        &["LA == LB", "TA == TB", "SA == SB"],
    );
}

/// OPS-2, CTRL-12, ERR-9: a dictionary has no order, so where one entry differs
/// and the comparison of another fails there is no one answer, in either order
/// of the entries. Where every other entry is equal the comparison fails.
#[test]
fn a_dictionary_with_a_failing_and_a_different_entry_has_no_value() {
    let text = format!(
        "{SHARED}{}",
        r#"
struct M { amount: i64 }
impl const fn compare_(lhs: M, rhs: M) -> CmpResult =>
    if 6 // rhs.amount > 0 && lhs.amount == rhs.amount { .equivalent } else { .less }
const ONE: M = M(amount: 1)
const TWO: M = M(amount: 2)
const ZERO: M = M(amount: 0)
const ONES: dict<str, M> = {"a": ONE, "b": ONE}
const DIFFERS_FIRST: dict<str, M> = {"a": TWO, "b": ZERO}
const FAILS_FIRST: dict<str, M> = {"a": ZERO, "b": TWO}
const FAILS_ALONE: dict<str, M> = {"a": ONE, "b": ZERO}
"#
    );
    for (other, code) in [
        ("DIFFERS_FIRST", "type/generic.argument_constant"),
        ("FAILS_FIRST", "type/generic.argument_constant"),
        ("FAILS_ALONE", "type/constant.failure"),
    ] {
        let text = format!("{text}const fn bad() -> i64 => flag<(ONES == {other})>().value\n");
        assert_eq!(codes(&text), [code], "{text}");
    }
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
const fn named() -> W<C> => mk(s: C)
const fn named_fields() -> W<C> => mk(s: S(a: 1, b: 2.0))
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

/// UNIT-13, GEN-13: so it is where another generic argument tells that the
/// constant's place is a struct's, in a written type, at a call, and in a
/// field that learns it from the arguments of its own struct.
#[test]
fn a_struct_constant_in_a_dependent_place_names_one_type() {
    let shared = r#"
struct S {
    a: i64
    b: f64
}
struct W<T, const s: T> { q: i64 }
struct Holder<T> { w: W<T, C> }
const C: S = S(a: 1, b: 2.0)
const D: S = S(a: 1, b: 3.0)
const fn mk<const s: S>() -> W<S, s> => W<S, s>(q: s.a)
const fn any_of<T, const s: T>() -> W<T, s> => W<T, s>(q: 1)
const fn inferred<const s: T, T>(x: T) -> W<T, s> => W<T, s>(q: 1)
const fn made() -> W<S, C> => mk<C>()
const fn written(x: W<S, C>) -> W<S, S(a: 1, b: 2.0)> => x
const fn given() -> W<S, C> => any_of<S, C>()
const fn learned(x: S) -> W<S, C> => inferred<C>(x)
const fn bound() -> i64 {
    let v: W<S, C> = mk<C>()
    return v.q
}
const fn field() -> Holder<S> => Holder<S>(w: mk<C>())
const fn named() -> Holder<S> => Holder<S>(w: made())
const fn number() -> W<i64, 3> => any_of<i64, 3>()
"#;
    let checked = module(shared);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for bad in [
        "const fn bad() -> W<S, D> => mk<C>()\n",
        "const fn bad() -> W<S, D> => any_of<S, C>()\n",
        "const fn bad() -> Holder<S> => Holder<S>(w: mk<D>())\n",
    ] {
        assert_eq!(
            codes(&format!("{shared}{bad}")),
            ["type/type.mismatch"],
            "{bad}"
        );
    }
}

/// UNIT-13, TYPE-3, TYPE-14 (#5962): so it is wherever a struct can stand: for
/// a nullable parameter, a constant declared nullable, a field and its
/// default, an atomic field that can be null (TYPE-9), and the entries of a
/// list, a tuple, a set or a dictionary.
#[test]
fn a_struct_constant_below_another_type_names_one_type() {
    let shared = r#"
struct S {
    a: i64
    b: f64
}
struct Hold { p: S? = C }
struct Maybe<const s: S?> { q: i64 }
struct Listed<const s: list<S?>> { q: i64 }
struct Sized<const s: list<S, 2>> { q: i64 }
struct Paired<const s: tuple<S?, i64>> { q: i64 }
struct Keyed<const s: dict<str, S>> { q: i64 }
struct Held<const s: Hold> { q: i64 }
struct Open<T, const s: T> { q: i64 }
struct Around<T> { w: Open<T, C> }
struct Need<const s: S> { q: i64 }
struct Whole { p: atomic<S>? }
struct Kept<const s: Whole> { q: i64 }
struct Plain { p: atomic<S> }
struct Shown<const s: Plain> { q: i64 }
const V: Plain = Plain(p: C)
struct K { n: i64 }
struct Tagged { k: K? }
struct Bag<const s: set<K>> { q: i64 }
struct Group<const s: set<Tagged>> { q: i64 }
const K1: K = K(n: 1)
const K2: K = K(n: 2)
const KS: set<K> = {K1, K(n: 2)}
const W: Whole = Whole(p: C)
const C: S = S(a: 1, b: 2.0)
const D: S = S(a: 1, b: 3.0)
const A: S? = C
const B: S? = S(a: 1, b: 2.0)
const N: S? = null
const XS: list<S?> = [C, null]
const TWO: list<S> = [C, D]
const PAIR: tuple<S?, i64> = (A, 1)
const BOOK: dict<str, S> = {"k": C}
const H: Hold = Hold()
const fn mk<const s: S?>() -> Maybe<s> => Maybe<s>(q: 1)
const fn by_default<const s: S? = C>() -> Maybe<s> => Maybe<s>(q: 1)
const fn pick<const n: i64>() -> Maybe<XS[n]> => Maybe<XS[n]>(q: 1)
const fn around() -> Around<S?> => Around<S?>(w: Open<S?, S(a: 1, b: 2.0)>(q: 1))
const fn null_named(x: Maybe<N>) -> Maybe<null> => x
const fn made() -> Maybe<S(a: 1, b: 2.0)> => mk<C>()
const fn made_nullable() -> Maybe<C> => mk<A>()
const fn named() -> Maybe<B> => mk(s: C)
const fn defaulted() -> Maybe<S(a: 1, b: 2.0)> => by_default()
"#;
    let text = |name: &str, types: [&str; 2]| {
        let [from, to] = types;
        format!("{shared}const fn {name}(x: {from}) -> {to} => x\n")
    };
    let checked = module(shared);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for types in [
        ["Maybe<C>", "Maybe<S(a: 1, b: 2.0)>"],
        ["Maybe<A>", "Maybe<S(a: 1, b: 2.0)>"],
        ["Maybe<B>", "Maybe<A>"],
        ["Listed<XS>", "Listed<[S(a: 1, b: 2.0), null]>"],
        ["Listed<[C, null]>", "Listed<[S(a: 1, b: 2.0), null]>"],
        ["Sized<TWO>", "Sized<[C, S(a: 1, b: 3.0)]>"],
        ["Paired<PAIR>", "Paired<(S(a: 1, b: 2.0), 1)>"],
        ["Paired<(C, 1)>", "Paired<PAIR>"],
        ["Keyed<BOOK>", "Keyed<{\"k\": S(a: 1, b: 2.0)}>"],
        ["Held<H>", "Held<Hold(p: S(a: 1, b: 2.0))>"],
        ["Held<Hold(p: C)>", "Held<H>"],
        ["Open<S?, C>", "Open<S?, S(a: 1, b: 2.0)>"],
        ["Kept<Whole(p: C)>", "Kept<Whole(p: S(a: 1, b: 2.0))>"],
        ["Kept<Whole(p: A)>", "Kept<W>"],
        ["Kept<Whole(p: null)>", "Kept<Whole(p: N)>"],
        ["Shown<Plain(p: C)>", "Shown<Plain(p: S(a: 1, b: 2.0))>"],
        ["Shown<Plain(p: C)>", "Shown<V>"],
        ["Bag<{K1, K2}>", "Bag<{K(n: 2), K(n: 1)}>"],
        ["Bag<KS>", "Bag<{K2, K1}>"],
        ["Group<{Tagged(k: K1),}>", "Group<{Tagged(k: K(n: 1)),}>"],
    ] {
        let checked = module(&text("same", types));
        assert_eq!(checked.summary(), NONE, "{types:?}: {}", checked.report);
    }
    for types in [
        ["Maybe<C>", "Maybe<D>"],
        ["Maybe<C>", "Maybe<null>"],
        ["Listed<XS>", "Listed<[D, null]>"],
        ["Held<H>", "Held<Hold(p: null)>"],
        ["Kept<W>", "Kept<Whole(p: D)>"],
        ["Bag<{K1,}>", "Bag<{K2,}>"],
        ["Group<{Tagged(k: K1),}>", "Group<{Tagged(k: null),}>"],
        // TYPE-14: a constant declared nullable is no value of an `S`.
        ["Need<A>", "Need<A>"],
    ] {
        let found = codes(&text("other", types));
        assert!(
            !found.is_empty() && found.iter().all(|code| code == "type/type.mismatch"),
            "{types:?}: {found:?}"
        );
    }
    let picked = format!("{shared}const fn picked() -> Maybe<C> => pick<0>()\n");
    let checked = module(&picked);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// EXPR-9, UNIT-13 (#5962): folding a named struct constant inside a set or a
/// dictionary can make two entries the same constant. Both entry origins are
/// preserved so `set.duplicate_member` or `dict.duplicate_key` is reported
/// with the first occurrence, without discarding the diagnostic into an
/// unevaluated fallback.
#[test]
fn folding_struct_constants_in_braces_reports_duplicates_with_both_origins() {
    let shared = r#"
struct K { n: i64 }
struct Hold { p: K? }
const K1: K = K(n: 1)
struct Bag<const s: set<K>> { q: i64 }
struct Book<const d: dict<K, i64>> { q: i64 }
const fn use_bag<const s: set<K>>() -> i64 => 1
const fn use_book<const d: dict<K, i64>>() -> i64 => 1
const fn use_hold<const s: set<Hold>>() -> i64 => 1
"#;
    for (tail, expected) in [
        (
            "const fn f(x: Bag<{K1, K(n: 1)}>) -> i64 => x.q\n",
            "type/set.duplicate_member",
        ),
        (
            "const fn f(x: Book<{K1: 1, K(n: 1): 2}>) -> i64 => x.q\n",
            "type/dict.duplicate_key",
        ),
        (
            "const fn f() -> i64 => use_bag<{K1, K(n: 1)}>()\n",
            "type/set.duplicate_member",
        ),
        (
            "const fn f() -> i64 => use_book<{K1: 1, K(n: 1): 2}>()\n",
            "type/dict.duplicate_key",
        ),
        (
            "const fn f() -> i64 => use_bag(s: {K1, K(n: 1)})\n",
            "type/set.duplicate_member",
        ),
        (
            "const fn f() -> i64 => use_book(d: {K1: 1, K(n: 1): 2})\n",
            "type/dict.duplicate_key",
        ),
        (
            "const fn f() -> i64 => use_hold<{Hold(p: K1), Hold(p: K(n: 1))}>()\n",
            "type/set.duplicate_member",
        ),
        (
            "struct DefaultBag<const s: set<K> = {K1, K(n: 1)}> { q: i64 }\n",
            "type/set.duplicate_member",
        ),
        (
            "const fn def_bag<const s: set<K> = {K1, K(n: 1)}>() -> i64 => 1\n",
            "type/set.duplicate_member",
        ),
        (
            "instantiate use_bag<{K1, K(n: 1)}>\n",
            "type/set.duplicate_member",
        ),
        (
            "const KS: set<K> = {K1, K(n: 1)}\nconst fn f(x: Bag<KS>) -> i64 => x.q\n",
            "type/set.duplicate_member",
        ),
        (
            "const KD: dict<K, i64> = {K1: 1, K(n: 1): 2}\nconst fn f(x: Book<KD>) -> i64 => x.q\n",
            "type/dict.duplicate_key",
        ),
        (
            "struct OpenBag<T, const s: set<T>> { q: i64 }\n\
             struct Holder<T> { b: OpenBag<T, {K1, K(n: 1)}> }\n\
             const fn f(x: Holder<K>) -> i64 => x.b.q\n",
            "type/set.duplicate_member",
        ),
        (
            "struct OpenBag<T, const s: set<T>> { q: i64 }\n\
             const fn wrap<T>(x: OpenBag<T, {K1, K(n: 1)}>) -> i64 => x.q\n\
             const fn f(x: OpenBag<K, {K1,}>) -> i64 => wrap<K>(x)\n",
            "type/set.duplicate_member",
        ),
        (
            "operator pick<const s: set<T>, T>(x: T) -> i64\n\
             impl const fn pick<const s: set<T>, T>(x: T) -> i64 => 1\n\
             const fn f() -> i64 => pick<{K1, K(n: 1)}>(K(n: 1))\n",
            "type/set.duplicate_member",
        ),
    ] {
        let checked = module(&format!("{shared}{tail}"));
        let found: Vec<&str> = checked
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(found, [expected], "{tail}:\n{}", checked.report);
        assert!(
            checked.report.contains("first written here"),
            "{tail}:\n{}",
            checked.report
        );
        assert!(
            checked.report.contains("EXPR-9"),
            "{tail}:\n{}",
            checked.report
        );
    }
    // EXPR-9: a named aggregate with two independently duplicated children
    // reports both repeats rather than stopping at the first.
    let two_sets = format!("{shared}const K2: K = K(n: 2)\n");
    for tail in [
        "struct TwoSets<const p: tuple<set<K>, set<K>>> { q: i64 }\n\
         const PAIR: tuple<set<K>, set<K>> = ({K1, K(n: 1)}, {K2, K(n: 2)})\n\
         const fn f(x: TwoSets<PAIR>) -> i64 => x.q\n",
        "struct ListSets<const xs: list<set<K>>> { q: i64 }\n\
         const LIST: list<set<K>> = [{K1, K(n: 1)}, {K2, K(n: 2)}]\n\
         const fn f(x: ListSets<LIST>) -> i64 => x.q\n",
        "struct StructSets {\n    a: set<K>\n    b: set<K>\n}\n\
         struct HeldSets<const s: StructSets> { q: i64 }\n\
         const HELD: StructSets = StructSets(a: {K1, K(n: 1)}, b: {K2, K(n: 2)})\n\
         const fn f(x: HeldSets<HELD>) -> i64 => x.q\n",
    ] {
        let checked = module(&format!("{two_sets}{tail}"));
        let found: Vec<&str> = checked
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(
            found, ["type/set.duplicate_member"; 2],
            "{tail}:\n{}",
            checked.report
        );
    }
    // EXPR-9: an invalid dictionary value does not hide a repeated outer key
    // in the same named dictionary.
    let nested_dict = format!(
        "{two_sets}\
         struct DictOfSets<const d: dict<K, set<K>>> {{ q: i64 }}\n\
         const NESTED: dict<K, set<K>> = {{K1: {{K1, K(n: 1)}}, K(n: 1): {{K(n: 2),}}}}\n\
         const fn f(x: DictOfSets<NESTED>) -> i64 => x.q\n"
    );
    let checked = module(&nested_dict);
    let mut found: Vec<&str> = checked
        .findings
        .iter()
        .map(|finding| finding.code.as_str())
        .collect();
    found.sort_unstable();
    assert_eq!(
        found,
        ["type/dict.duplicate_key", "type/set.duplicate_member"],
        "{}",
        checked.report
    );
}

/// UNIT-13 (#5962): expanding named struct constants within one argument shares
/// the per-argument step budget so repeated references in a collection cannot
/// multiply the bound. Exhausting the budget on a later sibling still preserves
/// EXPR-9 duplicate diagnostics discovered earlier in the same argument.
#[test]
fn struct_constant_materialization_is_bounded_per_argument() {
    let text = "a".repeat(2500);
    let shared = format!(
        r#"
struct Tag {{ text: str }}
struct K {{ n: i64 }}
struct Maybe<const s: Tag?> {{ q: i64 }}
struct Listed<const xs: list<Tag>> {{ q: i64 }}
struct Both<const p: tuple<set<K>, list<Tag>>> {{ q: i64 }}
const BIG: Tag = Tag(text: "{text}")
const K1: K = K(n: 1)
const fn single(x: Maybe<BIG>) -> Maybe<Tag(text: "{text}")> => x
"#
    );
    let checked = module(&shared);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    // Two copies exceed the 4096-step shared budget, so the list is not expanded
    // to two 2500-char copies and retains its named references.
    let over = format!(
        "{shared}const fn pair(x: Listed<[BIG, BIG]>) -> Listed<[Tag(text: \"{text}\"), Tag(text: \"{text}\")]> => x\n"
    );
    assert_eq!(codes(&over), ["type/type.mismatch"]);
    // EXPR-9: a duplicate set member found before a later sibling exhausts the
    // materialization budget is still reported with both entry origins.
    let mixed =
        format!("{shared}const fn mixed(x: Both<({{K1, K(n: 1)}}, [BIG, BIG])>) -> i64 => x.q\n");
    let checked = module(&mixed);
    let found: Vec<&str> = checked
        .findings
        .iter()
        .map(|finding| finding.code.as_str())
        .collect();
    assert_eq!(found, ["type/set.duplicate_member"], "{}", checked.report);
    assert!(
        checked.report.contains("first written here"),
        "{}",
        checked.report
    );
}

/// UNIT-8, OPS-12, GEN-8c: an option that the comparison leaves out has the
/// default that is written, or null where none is (#5750). One that needs its
/// typed body, here for the `expect` line, has no value before the module's
/// defaults are read.
#[test]
fn a_comparison_takes_the_default_of_an_omitted_option() {
    let declared = |option: &str, line: &str| {
        format!(
            r#"
struct Ranked {{ rank: i64 }}
impl const fn compare_(lhs: Ranked, rhs: Ranked, bias: {option}) -> CmpResult{line} =>
    if bias == null {{ .less }} else {{ .equivalent }}
const ONE: Ranked = Ranked(rank: 1)
"#
        )
    };
    compare(&declared("i64? = 1", ""), &["ONE == ONE"], &["ONE != ONE"]);
    compare(
        &declared("i64? = null", ""),
        &["ONE != ONE"],
        &["ONE == ONE"],
    );
    let line = "\n    expect lhs.rank > 0 raises \"numeric.out_of_range\"\n";
    let text = format!(
        "{SHARED}{}const fn bad() -> i64 => flag<(ONE == ONE)>().value\n",
        declared("i64? = 1", line)
    );
    assert_eq!(codes(&text), ["type/generic.argument_constant"], "{text}");
}

/// GEN-4c, GEN-6g, UNIT-8: a parameter in the parentheses inherits its
/// operator's default as an option does. A comparison whose body leaves it out
/// has the value that the default gives, and none where an `expect` line needs
/// the typed body before that is read. It never has the one that null gives.
#[test]
fn a_comparison_reads_a_default_that_its_operator_gives() {
    for (operator, candidate) in [
        ("(rank: i64, bias: i64? = 1)", "(rank: i64, bias: i64?)"),
        ("{bias: i64? = 1}(rank: i64)", "{bias: i64?}(rank: i64)"),
    ] {
        let declared = |line: &str| {
            format!(
                r#"
struct Ranked {{ rank: i64 }}
operator biased{operator} -> bool
impl const fn biased{candidate} -> bool => bias != null
impl const fn compare_(lhs: Ranked, rhs: Ranked) -> CmpResult{line} =>
    if biased(lhs.rank) {{ .equivalent }} else {{ .less }}
const ONE: Ranked = Ranked(rank: 1)
"#
            )
        };
        compare(&declared(""), &["ONE == ONE"], &["ONE != ONE"]);
        let line = "\n    expect lhs.rank > 0 raises \"numeric.out_of_range\"\n";
        let text = format!(
            "{SHARED}{}const fn bad() -> i64 => flag<(ONE == ONE)>().value\n",
            declared(line)
        );
        assert_eq!(codes(&text), ["type/generic.argument_constant"], "{text}");
    }
}

const QUOTE_FIXTURE: &str = r#"
struct Quote {
    venue: str
    price: i64
}
const NORTH: Quote = Quote(venue: "north", price: 150)
const SOUTH: Quote = Quote(venue: "south", price: 150)
const DEAR: Quote = Quote(venue: "north", price: 151)
"#;

const QUOTE_BY_PRICE: &str =
    "impl const fn compare_(lhs: Quote, rhs: Quote) -> CmpResult => lhs.price <=> rhs.price\n";

fn assert_quote_guards<'a>(
    guards: &str,
    cases: impl IntoIterator<Item = (&'a str, bool, bool)>,
    wrap: impl Fn(&str) -> String,
) {
    for (call, by_fields, scoped) in cases {
        for (declared, held) in [(QUOTE_BY_PRICE, scoped), ("", by_fields)] {
            let text = format!("{QUOTE_FIXTURE}{guards}{declared}{}", wrap(call));
            let expected = match held {
                true => &NONE[..],
                false => &["constraint/requires.unmet"][..],
            };
            assert_eq!(codes(&text), expected, "{text}");
        }
    }
}

/// GEN-3, OPS-12: a `requires` compares two structs, and the structs in a
/// list, a tuple or another struct, by the candidate that `==` selects, and by
/// their fields where the program declares none (#5750).
#[test]
fn a_requirement_compares_structs_by_the_declared_candidate() {
    let guards = r#"
struct Held { quote: Quote }
const fn apart<const a: Quote, const b: Quote>() -> bool requires a != b => true
const fn same<const a: Quote, const b: Quote>() -> bool requires a == b => true
const fn south<const a: Quote>() -> bool requires a == SOUTH => true
const fn lists<const a: list<Quote>, const b: list<Quote>>() -> bool requires a == b => true
const fn pairs<const a: tuple<Quote, i64>, const b: tuple<Quote, i64>>() -> bool requires a == b => true
const fn holders<const a: Held, const b: Held>() -> bool requires a == b => true
"#;
    let cases = [
        ("same<NORTH, SOUTH>()", false, true),
        ("south<NORTH>()", false, true),
        ("lists<[NORTH], [SOUTH]>()", false, true),
        ("pairs<(NORTH, 1), (SOUTH, 1)>()", false, true),
        (
            "holders<Held(quote: NORTH), Held(quote: SOUTH)>()",
            false,
            true,
        ),
        ("apart<NORTH, SOUTH>()", true, false),
        ("apart<NORTH, DEAR>()", true, true),
        ("same<NORTH, DEAR>()", false, false),
        ("same<NORTH, NORTH>()", true, true),
    ];
    assert_quote_guards(guards, cases, |call| {
        format!("const fn calls() -> bool => {call}\n")
    });
}

/// GEN-3, OPS-12: a collection held by its name, and one that is a field of a
/// constant, is compared by the candidate for its parts, and is not equal to
/// itself where that says so (#5750).
#[test]
fn a_requirement_compares_a_named_collection_by_its_parts() {
    let declarations = r#"
struct Item { n: i64 }
struct Book { items: list<Item> }
const ITEMS: list<Item> = [Item(n: 1)]
const PAIR: tuple<Item, i64> = (Item(n: 1), 2)
const BOOK: Book = Book(items: [Item(n: 1)])
const fn lists<const a: list<Item>, const b: list<Item>>() -> bool requires a == b => true
const fn pairs<const a: tuple<Item, i64>, const b: tuple<Item, i64>>() -> bool requires a == b => true
"#;
    let never = "impl const fn compare_(lhs: Item, rhs: Item) -> CmpResult => .less\n";
    let by_number =
        "impl const fn compare_(lhs: Item, rhs: Item) -> CmpResult => lhs.n <=> rhs.n\n";
    for call in [
        "lists<ITEMS, ITEMS>()",
        "lists<BOOK.items, BOOK.items>()",
        "lists<ITEMS, BOOK.items>()",
        "pairs<PAIR, PAIR>()",
    ] {
        for (declared, expected) in [
            (never, &["constraint/requires.unmet"][..]),
            (by_number, &NONE[..]),
            ("", &NONE[..]),
        ] {
            let text = format!("{declarations}{declared}const fn calls() -> bool => {call}\n");
            assert_eq!(codes(&text), expected, "{text}");
        }
    }
}

/// GEN-3, TST-1: a `requires` of a module sees a test's `compare_` in a call
/// that a test makes, and not in one that the module makes. One that the test
/// itself declares sees it too (#5750).
#[test]
fn a_requirement_sees_a_tests_candidate_in_a_tests_call_alone() {
    let unmet = &["constraint/requires.unmet"][..];
    let declarations = r#"
struct Quote {
    venue: str
    price: i64
}
const NORTH: Quote = Quote(venue: "north", price: 150)
const SOUTH: Quote = Quote(venue: "south", price: 150)
const fn same<const a: Quote, const b: Quote>() -> bool requires a == b => true
const fn lists<const a: list<Quote>, const b: list<Quote>>() -> bool requires a == b => true
"#;
    let own = "    const fn own<const a: list<Quote>, const b: list<Quote>>() -> bool \
               requires a == b => true\n";
    for (outcome, other, in_module, in_test) in [
        (".equivalent", "SOUTH", unmet, &NONE[..]),
        (".less", "NORTH", &NONE[..], unmet),
    ] {
        let candidate = format!(
            "    impl const fn compare_(lhs: Quote, rhs: Quote) -> CmpResult => {outcome}\n"
        );
        let same = format!("same<NORTH, {other}>()");
        let lists = format!("lists<[NORTH], [{other}]>()");
        for call in [&same, &lists] {
            let text = format!(
                "{declarations}const fn calls() -> bool => {call}\n\
                 test scoped {{\n{candidate}    assert true\n}}\n"
            );
            assert_eq!(codes(&text), in_module, "{text}");
        }
        for call in [same, lists, format!("own<[NORTH], [{other}]>()")] {
            let text =
                format!("{declarations}test scoped {{\n{candidate}{own}    assert {call}\n}}\n");
            assert_eq!(codes(&text), in_test, "{text}");
        }
    }
}

/// GEN-3, OPS-2: a collection of scalars written out in a `requires` is
/// compared by the candidate for its parts (#5769).
#[test]
fn a_requirement_compares_a_written_collection_by_its_parts() {
    let declarations = "const fn only<const N: str>() -> bool requires [N] == [\"a\"] => true\n\
                        const fn calls() -> bool => only<\"b\">()\n";
    let alike = "impl const fn compare_(lhs: str, rhs: str) -> CmpResult => .equivalent\n";
    for (declared, expected) in [(alike, &NONE[..]), ("", &["constraint/requires.unmet"][..])] {
        let text = format!("{declarations}{declared}");
        assert_eq!(codes(&text), expected, "{text}");
    }
}

/// GEN-3, GEN-5: a candidate whose own `requires` compares two structs of its
/// type does not select itself without end.
#[test]
fn a_struct_candidate_that_compares_its_own_type_in_a_requirement_ends() {
    let checked = module(&format!(
        "{SHARED}{}",
        r#"
struct Key { n: i64 }
const KEY: Key = Key(n: 1)
impl const fn compare_<const K: Key = KEY>(lhs: Key, rhs: Key) -> CmpResult
    requires K == KEY => .equivalent
const fn calls() -> i64 => flag<(KEY == KEY)>().value
"#
    ));
    assert!(!checked.report.contains("panicked"), "{}", checked.report);
}

/// GEN-3, OPS-12: a `!=` in a `requires` is the complement of `==` by core's `ne_`
/// alone. One that the program declares has no value here, so the guard that
/// selects it is not taken to hold (#5926).
#[test]
fn a_requirement_asks_the_declared_ne() {
    let unmet = &["constraint/requires.unmet"][..];
    let declarations = r#"
const ONE: list<i64> = [1]
const TWO: list<i64> = [2]
const fn apart<const a: list<i64>, const b: list<i64>>() -> i64 requires a != b => 1
const fn from_one<const a: list<i64>>() -> i64 requires [1] != a => 1
const fn same<const a: list<i64>, const b: list<i64>>() -> i64 requires a == b => 1
"#;
    let of_lists = "impl const fn ne_(lhs: list<i64>, rhs: list<i64>) -> bool => false\n";
    let of_others = "impl const fn ne_(lhs: list<str>, rhs: list<str>) -> bool => false\n";
    for (call, by_core, declared) in [
        ("apart<[1], [2]>()", &NONE[..], unmet),
        ("apart<ONE, TWO>()", &NONE[..], unmet),
        ("from_one<[2]>()", &NONE[..], unmet),
        ("apart<[1], [1]>()", unmet, unmet),
        // `==` selects no `ne_`.
        ("same<[1], [1]>()", &NONE[..], &NONE[..]),
        ("same<[1], [2]>()", unmet, unmet),
    ] {
        for (candidate, expected) in [("", by_core), (of_others, by_core), (of_lists, declared)] {
            let text =
                format!("{declarations}{candidate}test guard {{\n    assert {call} == 1\n}}\n");
            assert_eq!(codes(&text), expected, "{text}");
        }
    }
}

/// GEN-3, UNIT-13: a membership in a `requires`, and its negation, use the
/// equality that `==` uses: of two structs by the declared `compare_`, and by
/// their fields where there is none (#5926).
#[test]
fn a_requirement_membership_uses_the_declared_equality() {
    let guards = r#"
const fn outside<const a: Quote, const b: Quote>() -> i64 requires !(a in {b,}) => 1
const fn within<const a: Quote, const b: Quote>() -> i64 requires a in {DEAR, b} => 1
const fn listed<const a: list<Quote>, const b: list<Quote>>() -> i64 requires a in {b,} => 1
"#;
    let cases = [
        ("outside<NORTH, SOUTH>()", true, false),
        ("outside<NORTH, DEAR>()", true, true),
        ("outside<NORTH, NORTH>()", false, false),
        ("within<NORTH, SOUTH>()", false, true),
        ("within<DEAR, SOUTH>()", true, true),
        ("listed<[NORTH], [SOUTH]>()", false, true),
        ("listed<[NORTH], [DEAR]>()", false, false),
    ];
    assert_quote_guards(guards, cases, |call| {
        format!("test guard {{\n    assert {call} == 1\n}}\n")
    });
}

/// GEN-3, OPS-12, UNIT-13: whole-set `ne_` and `compare_` candidates are
/// selected for `!=` and membership in a `requires`, for literal and named
/// `set<i64>` and `set<str>` constants alike (#5926).
#[test]
fn a_requirement_asks_a_whole_set_candidate() {
    let unmet = &["constraint/requires.unmet"][..];
    let declarations = r#"
const ONE: set<i64> = {1,}
const TWO: set<i64> = {2,}
const ALPHA: set<str> = {"a",}
const BETA: set<str> = {"b",}
const fn apart<const a: set<i64>, const b: set<i64>>() -> i64 requires a != b => 1
const fn from_one<const a: set<i64>>() -> i64 requires {1,} != a => 1
const fn same<const a: set<i64>, const b: set<i64>>() -> i64 requires a == b => 1
const fn apart_str<const a: set<str>, const b: set<str>>() -> i64 requires a != b => 1
const fn outside<const a: set<i64>, const b: set<i64>>() -> i64 requires !(a in {b,}) => 1
const fn within<const a: set<i64>, const b: set<i64>>() -> i64 requires a in {b,} => 1
"#;
    let ne_ints = "impl const fn ne_(lhs: set<i64>, rhs: set<i64>) -> bool => false\n";
    let ne_strs = "impl const fn ne_(lhs: set<str>, rhs: set<str>) -> bool => false\n";
    for (call, by_core, with_int_ne, with_str_ne) in [
        ("apart<{1,}, {2,}>()", &NONE[..], unmet, &NONE[..]),
        ("apart<ONE, TWO>()", &NONE[..], unmet, &NONE[..]),
        ("from_one<{2,}>()", &NONE[..], unmet, &NONE[..]),
        ("apart<{1,}, {1,}>()", unmet, unmet, unmet),
        ("same<{1,}, {1,}>()", &NONE[..], &NONE[..], &NONE[..]),
        ("same<{1,}, {2,}>()", unmet, unmet, unmet),
        (
            "apart_str<{\"a\",}, {\"b\",}>()",
            &NONE[..],
            &NONE[..],
            unmet,
        ),
        ("apart_str<ALPHA, BETA>()", &NONE[..], &NONE[..], unmet),
    ] {
        for (candidate, expected) in [
            ("", by_core),
            (ne_ints, with_int_ne),
            (ne_strs, with_str_ne),
        ] {
            let text =
                format!("{declarations}{candidate}test guard {{\n    assert {call} == 1\n}}\n");
            assert_eq!(codes(&text), expected, "{text}");
        }
    }
    let alike_ints =
        "impl const fn compare_(lhs: set<i64>, rhs: set<i64>) -> CmpResult => .equivalent\n";
    for (call, by_core, scoped) in [
        ("outside<{1,}, {2,}>()", &NONE[..], unmet),
        ("outside<ONE, TWO>()", &NONE[..], unmet),
        ("within<{1,}, {2,}>()", unmet, &NONE[..]),
        ("within<ONE, TWO>()", unmet, &NONE[..]),
    ] {
        for (candidate, expected) in [("", by_core), (alike_ints, scoped)] {
            let text =
                format!("{declarations}{candidate}test guard {{\n    assert {call} == 1\n}}\n");
            assert_eq!(codes(&text), expected, "{text}");
        }
    }
}

/// GEN-3, EXPR-5: a candidate for another type changes no guard: a literal
/// beside a parameter is still read as a value of the parameter's type (#5926).
#[test]
fn a_requirement_reads_a_literal_as_its_parameter_beside_a_candidate() {
    let declarations = r#"
struct Other { n: i64 }
enum Mode { fast, slow }
const fn weights<const w: list<f64>>() -> i64 requires w in {[1, 2], [3]} => 1
const fn exact<const w: list<f64>>() -> i64 requires w == [1, 2] => 1
const fn paced<const m: Mode>() -> i64 requires m in {.slow,} => 1
const fn counted<const n: i64>() -> i64 requires n in {1, 2} && n != 2 => 1
"#;
    let other = "impl const fn compare_(lhs: Other, rhs: Other) -> CmpResult => .less\n";
    for declared in ["", other] {
        for (call, held) in [
            ("weights<[1.0, 2.0]>()", true),
            ("weights<[1.0, 3.0]>()", false),
            ("exact<[1.0, 2.0]>()", true),
            ("paced<Mode.slow>()", true),
            ("paced<Mode.fast>()", false),
            ("counted<1>()", true),
            ("counted<2>()", false),
        ] {
            let text = format!("{declarations}{declared}const fn calls() -> i64 => {call}\n");
            let expected = match held {
                true => &NONE[..],
                false => &["constraint/requires.unmet"][..],
            };
            assert_eq!(codes(&text), expected, "{text}");
        }
    }
}

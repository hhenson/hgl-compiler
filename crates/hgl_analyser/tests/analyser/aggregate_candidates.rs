//! GEN-5l (R5) in the analyser: rank admitted candidates for tuples and
//! collections written directly in a call (EXPR-8, EXPR-9).

use crate::common::{module, selected};

/// GEN-5l, TYPE-8, TYPE-14, TYPE-16: even a bare parameter wins before
/// R6 can prefer a nullable or atomic delta pattern or `any`.
#[test]
fn written_aggregates_prefer_the_exact_candidate() {
    let checked = module(
        r#"operator ph<T>(value: T) -> str
impl const fn ph(value: tuple<i64>) -> str => "tuple"
impl const fn ph(value: tuple<i64>?) -> str => "nullable tuple"

operator pf<T>(value: T) -> str
impl const fn pf<T>(value: list<T>?) -> str => "nullable list"
impl const fn pf<T>(value: list<T>) -> str => "list"

operator pd<T>(value: T) -> str
impl const fn pd<T>(value: T) -> str => "bare"
impl const fn pd<T>(value: T?) -> str => "nullable"

operator pc<T>(value: T) -> str
impl const fn pc<T>(value: delta<atomic<T?>>) -> str => "delta-atomic"
impl const fn pc<T>(value: T) -> str => "bare"

operator pg<T>(value: T) -> str
impl const fn pg<T>(value: list<T>) -> str => "list"
impl const fn pg<T>(value: delta<atomic<list<T>?>>) -> str => "delta-atomic list"

operator take<T>(value: T) -> str
impl const fn take(value: any) -> str => "any"
impl const fn take<T>(value: T) -> str => "bare"

const fn calls() {
    let a = ph((3,))
    let b = pf([1, 2])
    let c = pd((3,))
    let d = pd([1, 2])
    let e = pc((3,))
    let f = pc([1, 2])
    let g = pg([1, 2])
    let h = pd({1, 2})
    let i = pd({"x": 1})
    let j = take(((3,)))
    let k = take([1, 2])
}
"#,
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        [
            "ph(tuple<i64>)",
            "pf(list<T>)",
            "pd(T)",
            "pd(T)",
            "pc(T)",
            "pc(T)",
            "pg(list<T>)",
            "pd(T)",
            "pd(T)",
            "take(T)",
            "take(T)",
        ]
    );
}

/// GEN-5l, EXPR-5, EXPR-9: the candidate supplies the entry type in
/// both calls. Neither the empty list nor a change of precision widens
/// the list itself.
#[test]
fn a_contextual_entry_type_does_not_widen_the_collection() {
    let checked = module(
        r#"operator pick<T>(value: T) -> i64
impl const fn pick(value: list<f64>?) -> i64 => 1
impl const fn pick(value: list<f64>) -> i64 => 2
const fn calls() {
    let a = pick([])
    let b = pick([1])
}
"#,
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        ["pick(list<f64>)", "pick(list<f64>)"]
    );
}

/// GEN-5l, TYPE-10: both list patterns take the sequence exactly. The
/// other argument decides at R5 in either position, before size at R6.
#[test]
fn a_written_extent_does_not_cancel_an_exact_match_elsewhere() {
    let checked = module(
        r#"operator g<A, B>(a: A, b: B) -> str
impl const fn g(a: list<i64>, b: i64) -> str => "unsized, exact"
impl const fn g<const N: i64>(a: list<i64, N>, b: any) -> str => "sized, any"

operator j<A, B>(a: A, b: B) -> str
impl const fn j<const N: i64>(a: any, b: list<i64, N>) -> str => "any, sized"
impl const fn j(a: i64, b: list<i64>) -> str => "exact, unsized"

const fn calls(n: i64) {
    let two: list<i64, 2> = [1, 2]
    let a = g([1, 2], n)
    let b = g(two, n)
    let c = j(n, [1, 2])
    let d = j(n, two)
    let e = g(b: n, a: [1, 2])
}
"#,
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        [
            "g(list<i64>, i64)",
            "g(list<i64>, i64)",
            "j(i64, list<i64>)",
            "j(i64, list<i64>)",
            "g(list<i64>, i64)",
        ]
    );
}

/// GEN-5e: widening the written tuple and widening the first argument
/// are opposing preferences, so neither candidate can win at R6.
#[test]
fn opposing_widenings_remain_ambiguous() {
    let checked = module(
        r#"operator pick<A, B>(a: A, b: B) -> i64
impl const fn pick(a: any, b: tuple<i64>) -> i64 => 1
impl const fn pick(a: i64, b: tuple<i64>?) -> i64 => 2
const fn call(n: i64) -> i64 => pick(n, (3,))
"#,
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:33 operator/operator.ambiguous GEN-5"],
        "{}",
        checked.report
    );
}

/// Check calls of an operator with a candidate for each of `types`, in both
/// declaration orders: the type each call selects, or `None` for a call
/// that is ambiguous.
#[track_caller]
fn labels(types: &[&str], calls: &[(&str, Option<&str>)]) {
    let mut candidates: Vec<_> = types
        .iter()
        .map(|ty| {
            let generic = if ty.contains('T') { "<T>" } else { "" };
            format!("impl const fn label{generic}(v: {ty}) -> i64 => 1\n")
        })
        .collect();
    let functions: String = calls
        .iter()
        .enumerate()
        .map(|(index, (call, _))| format!("const fn call_{index}(n: i64) -> i64 => {call}\n"))
        .collect();
    let ties = calls.iter().filter(|(_, ty)| ty.is_none()).count();
    for _ in 0..2 {
        let checked = module(&format!(
            "operator label<T>(v: T) -> i64\n{}{functions}",
            candidates.concat()
        ));
        checked.assert_ambiguous(ties);
        for (index, (call, expected)) in calls.iter().enumerate() {
            if let Some(expected) = expected {
                // The symbols among its entries, `-1` say, come after it.
                let found = selected(&checked, &format!("call_{index}"));
                assert_eq!(found[0], format!("label({expected})"), "{call}");
            }
        }
        candidates.reverse();
    }
}

/// GEN-5l.2, GEN-5e (#2438): the entries of a tuple written out are
/// compared one by one at R5, after R3 has settled its literals.
#[test]
fn a_tuples_entries_are_compared_as_arguments_are() {
    let whole = "tuple<i64, str>";
    let exact = [
        ("label((1, \"x\"))", Some(whole)),
        ("label((n, \"x\"))", Some(whole)),
    ];
    labels(&[whole, "tuple<any, str>"], &exact);
    labels(&[whole, "tuple<i64?, str>"], &exact);
    // GEN-5h.2 (R3): the `any` candidate keeps the literal an `i64`.
    labels(
        &["tuple<f64, str>", "tuple<any, str>"],
        &[("label((1, \"x\"))", Some("tuple<any, str>"))],
    );
    let (first, second) = ("tuple<T, i64, any>", "tuple<any, any, i64>");
    labels(&[first, second], &[("label((1, 2, 3))", None)]);
    // GEN-5e.4: a candidate that outranks both ends it.
    let third = "tuple<i64, i64, i64>";
    labels(
        &[first, second, third],
        &[("label((1, 2, 3))", Some(third))],
    );
}

/// GEN-5h.4 (R7, #2438): of candidates that differ only in which literals
/// of a value written out they take as an `f64`, the one that takes each.
#[test]
fn the_candidate_that_widens_every_differing_literal_entry_wins() {
    let mixed = "tuple<f64, i64>";
    let real = "tuple<f64, f64>";
    labels(
        &[mixed, real],
        &[
            ("label((1, 1))", Some(real)),
            ("label((1.0, 1))", Some(mixed)),
            ("label((1, 1.0))", Some(real)),
        ],
    );
    let crossed = "tuple<i64, f64>";
    labels(&[mixed, crossed, real], &[("label((1, -1))", Some(real))]);
    labels(&[mixed, crossed], &[("label((1, 1))", None)]);
    let nested = "tuple<list<f64>, f64>";
    labels(
        &["tuple<list<i64>, f64>", "tuple<list<f64>, i64>", nested],
        &[
            ("label(([1, 2], 1))", Some(nested)),
            ("label(([1 + 2], if n > 0 { 1 } else { 2 }))", Some(nested)),
        ],
    );
    // An operand that is no literal keeps its type: `add_(i64, f64)`.
    labels(
        &[mixed, real],
        &[
            ("label((1, n + 1))", Some(real)),
            ("label((1, n * n + 1))", Some(real)),
        ],
    );
    let dictionary = "tuple<dict<str, f64>, f64>";
    labels(
        &[
            "tuple<dict<str, i64>, f64>",
            "tuple<dict<str, f64>, i64>",
            dictionary,
        ],
        &[("label(({\"a\": 1}, 1))", Some(dictionary))],
    );
}

/// GEN-5h.2 (#4394): the field already reads its second entry as a
/// float before either candidate settles the empty list's element.
#[test]
fn a_fixed_float_does_not_force_the_widening_pass() {
    let checked = module(
        r#"struct Mixed<A> {
    items: tuple<list<A>, f64>
}
operator pick<T, N>(v: T, n: N) -> str
impl const fn pick(v: Mixed<str>, n: i64) -> str => "exact int"
impl const fn pick(v: Mixed<str>, n: f64) -> str => "widened float"

const fn calls() {
    let a = pick(Mixed(items: ([], 2)), 1)
    let b = pick(Mixed(items: ([], 2.0)), 1)
}
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(selected(&checked, "calls"), ["pick(Mixed<str>, i64)"; 2]);
}

/// GEN-5h.2, CTRL-10, ERR-12 (#4394): the float candidate would have
/// to widen the fields of the constructor in each of these positions.
#[test]
fn r3_follows_constructor_fields_through_value_tails() {
    let checked = module(
        r#"struct Bounds<L, H> {
    low: L
    high: H
}
operator classify<T>(items: list<T>) -> str
impl const fn classify(items: list<Bounds<f64, f64>>) -> str => "real"
impl const fn classify(items: list<any>) -> str => "any"

const fn calls(c: bool) {
    let a = classify([Bounds(low: 1, high: 2)])
    let b = classify([{ Bounds(low: 1, high: 2) }])
    let d = classify([if c { Bounds(low: 1, high: 2) } else { Bounds(low: 3, high: 4) }])
    let e = classify([if c { Bounds(low: 1, high: 2) }])
}
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(selected(&checked, "calls"), ["classify(list<any>)"; 4]);
}

/// GEN-5h.2, ERR-2 (#4443): R3 sees inferred fields beneath a tag, and
/// it also sees a tagged literal in a collection entry.
#[test]
fn r3_follows_tagged_payloads() {
    let checked = module(
        r#"struct Bounds<L, H> {
    low: L
    high: H
}
operator classify<T>(item: T) -> str
impl const fn classify(item: result<Bounds<i64, i64>, error>) -> str => "whole"
impl const fn classify(item: result<Bounds<f64, f64>, error>) -> str => "real"
impl const fn classify(item: list<result<str, i64>>) -> str => "whole"
impl const fn classify(item: list<result<str, f64>>) -> str => "real"

const fn calls() {
    let a = classify(ok(Bounds(low: 1, high: 2)))
    let b = classify(ok(Bounds(low: 1.0, high: 2.0)))
    let c = classify([err(1)])
    let d = classify([err(1.0)])
}
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        [
            "classify(result<Bounds<i64, i64>, error>)",
            "classify(result<Bounds<f64, f64>, error>)",
            "classify(list<result<str, i64>>)",
            "classify(list<result<str, f64>>)",
        ]
    );
}

/// GEN-5l, GEN-41, ERR-2 (#4443): R5 sees an exact payload and R6
/// prefers the nearer parent where both candidates widen the payload.
#[test]
fn tagged_payloads_supply_exact_and_parent_matches() {
    let checked = module(
        r#"abstract struct Base { count: i64 }
abstract struct Near : Base {}
struct Leaf : Near {}

operator exact<T>(item: T) -> str
impl const fn exact(item: result<str, i64?>) -> str => "nullable"
impl const fn exact(item: result<str, i64>) -> str => "exact"

operator parent<T>(item: T) -> str
impl const fn parent(item: result<Base, error>) -> str => "base"
impl const fn parent(item: result<Near, error>) -> str => "near"

const fn calls() {
    let a = exact(err(1))
    let b = parent(ok(Leaf(count: 1)))
}
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        ["exact(result<str, i64>)", "parent(result<Near, error>)"]
    );
}

/// GEN-5h.2, EXPR-9, CTRL-10 (#4394): fitting square brackets to a
/// dictionary changes how the pair is stored, but its value still
/// needs a widening for the float candidate.
#[test]
fn r3_follows_constructor_fields_in_dictionary_values() {
    let checked = module(
        r#"struct Bounds<L, H> {
    low: L
    high: H
}
operator classify<T>(items: T) -> str
impl const fn classify(items: dict<str, Bounds<f64, f64>>) -> str => "real"
impl const fn classify(items: dict<str, any>) -> str => "any"

const fn calls() {
    let a = classify(["x": { Bounds(low: 1, high: 2) }])
    let b = classify({"x": Bounds(low: 1, high: 2)})
}
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(selected(&checked, "calls"), ["classify(dict<str, any>)"; 2]);
}

/// GEN-5h.2,4: a constructor with inferred generics gives each field
/// its own literal place (#2329).
#[test]
fn r7_compares_written_constructor_fields() {
    let checked = module(
        r#"struct Two<A, B> {
    a: A
    b: B
    fixed: f64
}

operator label<T>(v: T) -> i64
impl const fn label(v: Two<f64, i64>) -> i64 => 1
impl const fn label(v: Two<f64, f64>) -> i64 => 2

const fn calls() {
    let a = label(Two(a: 1, b: 1, fixed: 1))
    let b = label(Two<f64, i64>(a: 1, b: 1, fixed: 1))
}
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        ["label(Two<f64, f64>)", "label(Two<f64, i64>)"]
    );
}

/// GEN-5l.2,6: enum shorthand in a constructor field prefers its exact
/// enum type, including in a tuple written as the field value.
#[test]
fn r5_compares_contextual_constructor_members() {
    let checked = module(
        r#"enum Side { buy, sell }
struct Order<T> { side: T }

operator label<T>(value: T) -> str
impl const fn label(value: Order<Side>) -> str => "exact"
impl const fn label(value: Order<Side?>) -> str => "nullable"
impl const fn label(value: Order<tuple<Side, i64>>) -> str => "exact tuple"
impl const fn label(value: Order<tuple<Side?, i64>>) -> str => "nullable tuple"

const fn calls() {
    let direct = label(Order(side: .buy))
    let nested = label(Order(side: (.buy, 1)))
}
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        ["label(Order<Side>)", "label(Order<tuple<Side, i64>>)"]
    );
}

/// GEN-5h.4, TYPE-14: a null beside a literal in one list takes no part, and
/// a place that holds a null alone has no literal for R7 to compare.
#[test]
fn a_null_entry_leaves_the_choice_to_the_literals_beside_it() {
    let whole = "tuple<f64, list<i64?>>";
    let real = "tuple<f64, list<f64?>>";
    labels(
        &[whole, real],
        &[
            ("label((1, [1, null]))", Some(real)),
            ("label((1, [null, 1]))", Some(real)),
            ("label((1, [null]))", None),
        ],
    );
    labels(
        &["tuple<f64, i64?, i64>", "tuple<f64, f64?, f64>"],
        &[("label((1, null, 1))", None)],
    );
}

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

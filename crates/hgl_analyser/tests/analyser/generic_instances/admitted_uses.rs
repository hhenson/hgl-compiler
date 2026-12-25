//! GEN-7b, GEN-7e, FN-17: a generic body's use of an operator is admitted
//! for every type the body admits, and the instance selects its candidate.

use super::{Callee, Expr, ExprKind, body, called, instance_called_by, module, walk_statements};

/// GEN-7b, GEN-7e: a candidate that takes all the body admits admits the
/// use, though the `requires` of a narrower one is not told there. The
/// instance selects between them (#2318). Two that take every type only
/// between them do not.
#[test]
fn a_general_candidate_admits_a_use_a_narrower_one_may_take() {
    let checked = module(concat!(
        "operator kind<T>(v: T) -> i64\n",
        "impl const fn kind<T>(v: T) -> i64 => 1\n",
        "impl const fn kind<T>(v: list<T>) -> i64 requires T == i64 => 2\n",
        "const fn relay<T>(v: list<T>) -> i64 => kind(v)\n",
        "const fn narrow() -> i64 => relay([1])\n",
        "const fn general() -> i64 => relay([\"a\"])\n",
        "const fn listed<T, U>(v: list<T>, u: U) -> i64 requires U in {i64, str} => pair(v, u)\n",
        "operator pair<A, B>(a: A, b: B) -> i64\n",
        "impl const fn pair<A, B>(a: A, b: B) -> i64 => 1\n",
        "impl const fn pair<A, B>(a: list<A>, b: B) -> i64 requires A == i64 => 2\n",
        "operator step(v: i64) -> i64\n",
        "impl const fn step<const m: i64>(v: i64) -> i64 => 1\n",
        "impl const fn step<const m: i64>(v: i64) -> i64 requires m == 0 => 2\n",
        "const fn optioned<const X: i64>(v: i64) -> i64 => step(v, m: X)\n",
        "const fn given() -> i64 => optioned<1>(5)\n",
        "operator only<T>(v: T) -> i64\n",
        "impl const fn only(v: i64) -> i64 => 1\n",
        "impl const fn only<T>(v: T) -> i64 requires !(T == i64) => 2\n",
        "const fn bare_wrap<U>(value: U) -> i64 => only(value)\n",
    ));
    let rejected: Vec<_> = checked
        .summary()
        .into_iter()
        .filter(|finding| !finding.contains("candidates_tie"))
        .collect();
    assert_eq!(
        rejected,
        ["m.hgl:20:43 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
    for (caller, selected) in [
        ("narrow", "kind(list<T>) <i64>"),
        ("general", "kind(T) <list<str>>"),
    ] {
        let instance = instance_called_by(&checked, body(&checked, caller));
        assert_eq!(called(&checked, &instance), [selected]);
    }
}

/// GEN-7b, GEN-7e, GEN-16: a candidate that takes all the body admits meets
/// a callee's operator requirement, though the `requires` of a narrower one
/// asks an operator of an open type. The instance answers it with its own
/// candidate (#2771). Under a `!` the call that makes the instance is
/// rejected (GEN-7r).
#[test]
fn a_general_candidate_meets_a_requirement_a_narrower_one_may_take() {
    let checked = module(concat!(
        "operator kind<T>(v: T) -> i64\n",
        "impl const fn kind<T>(v: T) -> i64 => 1\n",
        "impl const fn kind<T>(v: list<T>) -> i64 requires add_(T, T) -> T => 2\n",
        "const fn need<T>(v: T) -> i64 requires kind(T) -> i64 => kind(v)\n",
        "const fn relay<U>(v: list<U>) -> i64 => need(v)\n",
        "const fn through<U>(v: list<U>) -> i64 => relay(v)\n",
        "const fn narrow() -> i64 => relay([1])\n",
        "const fn general() -> i64 => relay([true])\n",
        "const fn deep() -> i64 => through([1])\n",
        // Line 11: `kind` takes every type.
        "const fn lacks<T>(v: T) -> i64 requires !(kind(T) -> i64) => 1\n",
        "const fn negated<U>(v: list<U>) -> i64 => lacks(v)\n",
        "const fn asked() -> i64 => negated([1])\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:13:28 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
    for (caller, selected) in [
        ("narrow", "kind(list<T>) <i64>"),
        ("general", "kind(T) <list<bool>>"),
    ] {
        let relay = instance_called_by(&checked, body(&checked, caller));
        let need = instance_called_by(&checked, &relay);
        assert_eq!(called(&checked, &need), [selected]);
    }
    let through = instance_called_by(&checked, body(&checked, "deep"));
    let relay = instance_called_by(&checked, &through);
    let need = instance_called_by(&checked, &relay);
    assert_eq!(called(&checked, &need), ["kind(list<T>) <i64>"]);
}

/// GEN-7b, GEN-7e, FN-17: an operator given as a function under a
/// membership, an equality or a stated requirement is admitted where the
/// declaration is, and the instance selects its candidate (#2317). A
/// listed type without one rejects, and so does a bare parameter.
#[test]
fn an_operator_given_as_a_function_is_settled_by_the_requires() {
    let checked = module(concat!(
        "const fn apply<T>(f: const fn(T, T) -> T, a: T) -> T => f(a, a)\n",
        "const fn member<T>(a: T) -> T requires T in {i64, f64} => apply(add_, a)\n",
        "const fn equal<T>(a: T) -> T requires T == i64 => apply(add_, a)\n",
        "const fn stated<T>(a: T) -> T requires add_(T, T) -> T => apply(add_, a)\n",
        "const fn written<T>(a: T) -> T requires T in {i64, f64} => apply<T>(add_, a)\n",
        "fn composed<T>(f: fn(T, T) -> T, a: T) -> T => f(a, a)\n",
        "fn wired<T>(a: T) -> T requires T in {i64, f64} => composed(add_, a)\n",
        "const fn used() -> i64 => member(2) + equal(2) + stated(2) + written(2)\n",
        "const fn real() -> f64 => member(1.5)\n",
        "fn graph(a: i64) -> i64 => wired(a)\n",
        "const fn lacks<T>(a: T) -> T requires T in {i64, bool} => apply(add_, a)\n",
        "const fn bare<T>(a: T) -> T => apply(add_, a)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:12:65 type/type.mismatch FN-17",
            "m.hgl:13:38 type/type.mismatch FN-17",
        ],
        "{}",
        checked.report
    );
    let instance = instance_called_by(&checked, body(&checked, "real"));
    let mut given = Vec::new();
    walk_statements(&instance.statements, &mut |value: &Expr| {
        if let ExprKind::StaticCallable(callee) = &value.kind {
            given.push(callee.as_ref().clone());
        }
    });
    assert!(
        matches!(&given[..], [Callee::Candidate { .. }]),
        "{given:?}"
    );
}

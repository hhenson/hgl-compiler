//! GEN-3, GEN-4: a typed operator call must satisfy the operator's
//! public requirement, its generic defaults included. A candidate whose
//! public requirement demonstrably fails with the call's resolved types
//! is no candidate for it.

use crate::common;

use common::{body, module, selected};
use hgl_analyser::hir::{ExprKind, Stmt};

/// The witness of the issue: the typed arguments fix `A` to `i64` and
/// `B` to `bool`, so `A == B` fails even though the candidate takes
/// both arguments.
#[test]
fn a_typed_call_rejects_where_the_public_type_equality_fails() {
    let checked = module(concat!(
        "operator pair<A, B>(a: A, b: B) -> i64 requires A == B\n",
        "impl const fn pair<T>(a: i64, b: T) -> i64 => 1\n",
        "const fn invoke(a: i64, b: bool) -> i64 => pair(a, b)\n",
    ));
    assert!(checked.rejected, "{}", checked.report);
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:44 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
}

/// The same-type control: `A == B` holds for `i64`, and the call
/// selects the candidate.
#[test]
fn a_typed_call_keeps_the_same_type_control() {
    let checked = module(concat!(
        "operator pair<A, B>(a: A, b: B) -> i64 requires A == B\n",
        "impl const fn pair<T>(a: i64, b: T) -> i64 => 1\n",
        "const fn invoke(a: i64, b: i64) -> i64 => pair(a, b)\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(
        selected(&checked, "invoke"),
        ["pair(i64, T)"],
        "{}",
        checked.report
    );
}

/// The omitted Boolean takes its default, `false`, so the public
/// requirement fails and the call is excluded, not ambiguous. Changing
/// only the default to `true` makes the ambiguity genuine.
#[test]
fn an_omitted_defaulted_public_requirement_excludes_the_call() {
    let checked = module(concat!(
        "operator fee<A, B, const allowed: bool = false>(qty: A, price: B) -> i64 requires allowed\n",
        "impl const fn fee<T>(qty: T, price: i64) -> i64 => 7\n",
        "impl const fn fee<T>(qty: i64, price: T) -> i64 => 11\n",
        "const fn trial() -> i64 => fee(8, 13)\n",
    ));
    assert!(checked.rejected, "{}", checked.report);
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:28 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );

    let genuine = module(concat!(
        "operator fee<A, B, const allowed: bool = true>(qty: A, price: B) -> i64 requires allowed\n",
        "impl const fn fee<T>(qty: T, price: i64) -> i64 => 7\n",
        "impl const fn fee<T>(qty: i64, price: T) -> i64 => 11\n",
        "const fn trial() -> i64 => fee(8, 13)\n",
    ));
    assert!(genuine.rejected, "{}", genuine.report);
    assert_eq!(
        genuine.summary(),
        [
            "m.hgl:3:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:4:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:5:28 operator/operator.ambiguous GEN-5",
        ],
        "{}",
        genuine.report
    );
}

/// A public value parameter the call writes decides the requirement:
/// `allowed: true` holds where the omitted default, `false`, would not.
#[test]
fn a_written_public_value_parameter_decides_the_requirement() {
    let checked = module(concat!(
        "operator fee<A, B, const allowed: bool = false>(qty: A, price: B) -> i64 requires allowed\n",
        "impl const fn fee<T>(qty: T, price: i64) -> i64 => 7\n",
        "impl const fn fee<T>(qty: i64, price: T) -> i64 => 11\n",
        "const fn trial() -> i64 => fee(8, 13, allowed: true)\n",
    ));
    assert!(checked.rejected, "{}", checked.report);
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:28 operator/operator.ambiguous GEN-5"],
        "{}",
        checked.report
    );
}

/// GEN-10, GEN-16: a public requirement that spells an inferred type pack
/// is tested with the pack's types expanded in place, so with `Ts = (i64,
/// bool)` `tuple<A, ...Ts>` asks for `tuple<str, i64, bool>`, never the nested
/// `tuple<str, tuple<i64, bool>>` (#1841). The same holds in a struct
/// application and in an `each` over the pack.
#[test]
fn a_public_requirement_expands_an_inferred_type_pack() {
    let check = |requirement: &str, taken: &[&str]| {
        let candidates: String = taken
            .iter()
            .map(|taken| format!("impl const fn marked(x: Grade, y: {taken}) -> bool => true\n"))
            .collect();
        module(&format!(
            "struct Grade {{ label: str }}\n\
             struct Packed<T, ...Ps> {{ value: T }}\n\
             operator marked<X, Y>(x: X, y: Y) -> bool\n\
             {candidates}\
             operator describe<A, ...Ts>(a: A, rest: tuple<...Ts>) -> i64 requires {requirement}\n\
             impl const fn describe<A, ...Ts>(a: A, rest: tuple<...Ts>) -> i64 => 31\n\
             const fn use_it(rest: tuple<i64, bool>, a: str) -> i64 => describe(a, rest)\n"
        ))
    };
    let each = "each E in types(Ts) { marked(Grade, tuple<E, A, ...Ts>) }";
    for (requirement, flat, nested) in [
        (
            "marked(Grade, tuple<A, ...Ts>)",
            &["tuple<str, i64, bool>"][..],
            &["tuple<str, tuple<i64, bool>>"][..],
        ),
        (
            "marked(Grade, Packed<A, ...Ts>)",
            &["Packed<str, i64, bool>"],
            &["Packed<str, tuple<i64, bool>>"],
        ),
        (
            each,
            &["tuple<i64, str, i64, bool>", "tuple<bool, str, i64, bool>"],
            &["tuple<i64, str, i64, bool>"],
        ),
    ] {
        let met = check(requirement, flat);
        assert!(met.findings.is_empty(), "{requirement}: {}", met.report);
        let unmet = check(requirement, nested);
        // The call is on the line after the module line, the six fixed
        // lines and the candidates.
        let call = 7 + nested.len();
        assert_eq!(
            unmet.summary(),
            [format!(
                "m.hgl:{call}:59 operator/operator.no_candidate GEN-5"
            )],
            "{requirement}: {}",
            unmet.report
        );
    }
}

/// GEN-6, GEN-10: the declaration check judges a public requirement that
/// spells an inferred type pack with the pack expanded, as a call does, so
/// two candidates it admits still warn that they tie, and two it excludes
/// do not (#1841).
#[test]
fn a_public_requirement_with_a_type_pack_keeps_the_tie_warning() {
    let check = |requirement: &str, taken: &str| {
        module(&format!(
            "struct Grade {{ label: str }}\n\
             struct Packed<T, ...Ps> {{ value: T }}\n\
             operator marked<X, Y>(x: X, y: Y) -> bool\n\
             impl const fn marked(x: Grade, y: {taken}) -> bool => true\n\
             operator describe<A, ...Ts>(a: A, rest: tuple<...Ts>) -> i64 requires {requirement}\n\
             impl const fn describe(a: str, rest: tuple<i64, bool>) -> i64 => 1\n\
             impl const fn describe(a: str, rest: tuple<i64, bool>) -> i64 => 2\n"
        ))
    };
    let ties = |checked: &common::Checked| {
        (checked.findings.iter())
            .filter(|finding| finding.code == "warning/operator.candidates_tie")
            .count()
    };
    for (requirement, flat, nested) in [
        (
            "marked(Grade, tuple<A, ...Ts>)",
            "tuple<str, i64, bool>",
            "tuple<str, tuple<i64, bool>>",
        ),
        (
            "marked(Grade, Packed<A, ...Ts>)",
            "Packed<str, i64, bool>",
            "Packed<str, tuple<i64, bool>>",
        ),
        (
            "each E in types(Ts) { marked(Grade, tuple<A, ...Ts>) }",
            "tuple<str, i64, bool>",
            "tuple<str, tuple<i64, bool>>",
        ),
    ] {
        let tied = check(requirement, flat);
        assert_eq!(ties(&tied), 2, "{requirement}: {}", tied.report);
        let excluded = check(requirement, nested);
        assert_eq!(ties(&excluded), 0, "{requirement}: {}", excluded.report);
    }
}

/// GEN-5 A6, ERR-12, GEN-16: the operator's `requires` is a condition of
/// the candidate, as its own is. `A == str?` keeps `a` whole and
/// `fallback(D)` reads `d`, so the reading that reads `d` alone holds.
/// Declaring `d: i64` or writing the condition on the candidate is the
/// accepting control; an `a: str` fails `A == str?` (#1834).
#[test]
fn a_public_requirement_reads_one_nullable_operand_and_keeps_another_whole() {
    let check = |public: &str, candidate: &str, parameters: &str| {
        module(&format!(
            "operator fallback<T>(x: T) -> bool\n\
             impl const fn fallback(x: i64) -> bool => true\n\
             operator describe<A, D>(a: A, d: D) -> i64{public}\n\
             impl const fn describe<A, D>(a: A, d: D) -> i64{candidate} => 31\n\
             const fn use_it({parameters}) -> i64 => describe(a, d)\n"
        ))
    };
    let condition = " requires A == str? && fallback(D)";
    for (public, candidate, parameters) in [
        (condition, "", "d: i64?, a: str?"),
        (condition, "", "d: i64, a: str?"),
        ("", condition, "d: i64?, a: str?"),
        (
            " requires A == str?",
            " requires fallback(D)",
            "d: i64?, a: str?",
        ),
    ] {
        let checked = check(public, candidate, parameters);
        assert!(
            !checked.rejected,
            "{public} / {candidate}: {}",
            checked.report
        );
    }
    let checked = check(condition, "", "a: str, d: i64?");
    assert!(
        checked
            .findings
            .iter()
            .any(|finding| finding.code == "operator/operator.no_candidate"),
        "{}",
        checked.report
    );
}

/// GEN-2, GEN-5 A6, ERR-12: a public requirement rules out a form of a
/// candidate parameter only where that parameter decides the public
/// generic: the call binds one from its place first, then from the first
/// public parameter that names it. `a` decides `A`, so `b`'s `Y` is read
/// for `fallback(Y)`; a `list<str?>` place decides `A`, so `X` is read.
/// A later `b: Parent` widens the `Child` that `a` decides, so `A ==
/// Parent` does not rule out reading `a: Child?`; with `b: Child` it does.
/// So does a candidate's own `b: Parent`, or a `Y` that `c: Parent`
/// widens. Two public generics on one candidate generic are each told
/// with it: `B == Child` holds once `X` is read, and `B == Child?` with
/// `A == Parent` holds at no reading.
/// A bare `-> A` in a `str?` place does not bind `A`, so `a: X` decides
/// it there and `A == str?` keeps it whole, as on main (#1834).
#[test]
fn a_public_generic_bound_elsewhere_leaves_a_candidate_parameter_read() {
    for (text, accepted) in [
        (
            "operator describe<A>(a: A, b: A) -> i64 requires A == str?\n\
             impl const fn describe<X, Y>(a: X, b: Y) -> i64 requires fallback(Y) => 31\n\
             const fn use_it(a: str?, b: str?) -> i64 => describe(a, b)\n",
            true,
        ),
        (
            "operator describe<A>(a: A) -> list<A> requires A == str?\n\
             impl const fn describe<X>(a: X) -> list<str?> requires fallback(X) => []\n\
             const fn use_it(a: str?) -> list<str?> => describe(a)\n",
            true,
        ),
        (
            "abstract struct Parent {\n    n: i64\n}\n\
             struct Child: Parent {\n    b: bool\n}\n\
             operator describe<A>(a: A, b: A) -> i64 requires A == Parent\n\
             impl const fn describe<X, Y>(a: X, b: Y) -> i64 requires fallback(X) => 31\n\
             const fn use_it(b: Parent, a: Child?) -> i64? => describe(a, b)\n",
            true,
        ),
        (
            "abstract struct Parent {\n    n: i64\n}\n\
             struct Child: Parent {\n    b: bool\n}\n\
             operator describe<A>(a: A, b: A) -> i64 requires A == Parent\n\
             impl const fn describe<X, Y>(a: X, b: Y) -> i64 requires fallback(X) => 31\n\
             const fn use_it(b: Child, a: Child?) -> i64? => describe(a, b)\n",
            false,
        ),
        (
            "abstract struct Parent {\n    n: i64\n}\n\
             struct Child: Parent {\n    b: bool\n}\n\
             operator describe<A>(a: A, b: A) -> i64 requires A == Parent\n\
             impl const fn describe<X>(a: X, b: Parent) -> i64 requires fallback(X) => 31\n\
             const fn use_it(b: Child, a: Child?) -> i64? => describe(a, b)\n",
            true,
        ),
        (
            "abstract struct Parent {\n    n: i64\n}\n\
             struct Child: Parent {\n    b: bool\n}\n\
             operator describe<A, B>(a: A, b: A, c: B) -> i64 requires A == Parent\n\
             impl const fn describe<X, Y>(a: X, b: Y, c: Y) -> i64 requires fallback(X) => 31\n\
             const fn use_it(b: Child, c: Parent, a: Child?) -> i64? => describe(a, b, c)\n",
            true,
        ),
        (
            "abstract struct Parent {\n    n: i64\n}\n\
             struct Child: Parent {\n    b: bool\n}\n\
             operator describe<A, B>(a: A, b: B, c: A) -> i64 requires A == Parent && B == Child\n\
             impl const fn describe<X, Y>(a: X, b: X, c: Y) -> i64 requires fallback(X) => 31\n\
             const fn use_it(c: Parent, a: Child?, b: Child?) -> i64? => describe(a, b, c)\n",
            true,
        ),
        (
            "abstract struct Parent {\n    n: i64\n}\n\
             struct Child: Parent {\n    b: bool\n}\n\
             operator describe<A, B>(a: A, b: B, c: A) -> i64 requires A == Parent && B == Child?\n\
             impl const fn describe<X, Y>(a: X, b: X, c: Y) -> i64 requires fallback(X) => 31\n\
             const fn use_it(c: Parent, a: Child?, b: Child?) -> i64? => describe(a, b, c)\n",
            false,
        ),
        (
            "operator describe<A>(a: A) -> A requires A == str?\n\
             impl const fn describe<X>(a: X) -> str? requires fallback(X) => null\n\
             const fn use_it(a: str?) -> str? => describe(a)\n",
            false,
        ),
    ] {
        let taken = if text.contains("Child") {
            "Child"
        } else {
            "str"
        };
        let fallback = format!(
            "operator fallback<T>(x: T) -> bool\n\
             impl const fn fallback(x: {taken}) -> bool => true\n"
        );
        let checked = module(&format!("{fallback}{text}"));
        if accepted {
            assert!(!checked.rejected, "{text}: {}", checked.report);
        } else {
            assert!(
                checked
                    .findings
                    .iter()
                    .any(|finding| finding.code == "operator/operator.no_candidate"),
                "{text}: {}",
                checked.report
            );
        }
    }
}

/// ERR-15, GEN-5 A6: keeping a publicly read `T?` whole reads no result,
/// so it does not raise the fewest result reads a reading is ranked by.
/// Two arrangements of one result read each are ambiguous, and one that
/// reads no result is taken before one that reads one (#1834).
#[test]
fn a_whole_kept_nullable_reads_no_result() {
    let checked = module(
        "operator describe<A, B, C>(a: A, b: B, c: C) -> i64\n    \
             requires A == str? && ((B == i64 && C == result<bool, error>) || (B == result<i64, error> && C == bool))\n\
         impl const fn describe<X, Y, Z>(a: X, b: Y, c: Z) -> i64 => 31\n\
         const fn use_it(b: result<i64, error>, c: result<bool, error>, a: str?) -> i64 => describe(a, b, c)\n",
    );
    assert!(
        checked
            .findings
            .iter()
            .any(|finding| finding.code == "operator/operator.ambiguous"),
        "{}",
        checked.report
    );
    let checked = module(
        "operator fallback<T>(x: T) -> bool\n\
         impl const fn fallback(x: bool) -> bool => true\n\
         operator describe<A, B, C, D>(a: A, b: B, c: C, d: D) -> i64\n    \
             requires ((A == str && B == str && C == i64) || (A == str? && B == str? && C == result<i64, error>)) && fallback(D)\n\
         impl const fn describe<W, X, Y, Z>(a: W, b: X, c: Y, d: Z) -> i64 => 31\n\
         const fn use_it(c: result<i64, error>, a: str?, b: str?, d: bool?) -> i64 => describe(a, b, c, d)\n",
    );
    assert!(!checked.rejected, "{}", checked.report);
    let [
        Stmt::Return {
            value: Some(call), ..
        },
    ] = body(&checked, "use_it").statements.as_slice()
    else {
        panic!("expected a return of an operator call");
    };
    let ExprKind::Call { arguments, .. } = &call.kind else {
        panic!("expected an operator call, got {:?}", call.kind);
    };
    let raised: Vec<bool> = (arguments.iter())
        .map(|argument| matches!(argument.value.kind, ExprKind::Raised { .. }))
        .collect();
    assert_eq!(raised, [false, false, false, false], "{}", checked.report);
}

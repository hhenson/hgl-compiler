//! GEN-3, GEN-4: a typed operator call must satisfy the operator's
//! public requirement, its generic defaults included. A candidate whose
//! public requirement demonstrably fails with the call's resolved types
//! is no candidate for it.

use crate::common;

use common::{module, selected};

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

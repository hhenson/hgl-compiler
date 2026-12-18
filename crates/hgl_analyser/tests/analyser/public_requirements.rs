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

/// GEN-10, GEN-16: a public requirement that spells an inferred type pack
/// is tested with the pack's types expanded in place, so with `Ts = (i64,
/// bool)` `tuple<A, Ts>` asks for `tuple<str, i64, bool>`, never the nested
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
             operator describe<A, ...Ts>(a: A, rest: tuple<Ts>) -> i64 requires {requirement}\n\
             impl const fn describe<A, ...Ts>(a: A, rest: tuple<Ts>) -> i64 => 31\n\
             const fn use_it(rest: tuple<i64, bool>, a: str) -> i64 => describe(a, rest)\n"
        ))
    };
    let each = "each E in types(Ts) { marked(Grade, tuple<E, A, Ts>) }";
    for (requirement, flat, nested) in [
        (
            "marked(Grade, tuple<A, Ts>)",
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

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

/// Asserts that `text` has one finding, `code`.
fn refused(text: &str, code: &str) {
    let checked = module(text);
    let found: Vec<&str> = checked.findings.iter().map(|f| f.code.as_str()).collect();
    assert_eq!(found, [code], "{text}: {}", checked.report);
}

/// Asserts that `text` has no finding.
fn admitted(text: &str) {
    let checked = module(text);
    assert!(checked.findings.is_empty(), "{text}: {}", checked.report);
}

const NO_CANDIDATE: &str = "operator/operator.no_candidate";

/// An operator of one variadic pack under `requires`, with a candidate
/// that states none, and `rest`.
fn over_pack(requires: &str, rest: &str) -> String {
    format!(
        "operator eachp<...Ts>(items: ...Ts) -> i64 requires {requires}\n\
         impl const fn eachp<...Ts>(items: ...Ts) -> i64 => 1\n{rest}\n"
    )
}

/// GEN-3, GEN-5 (A6), GEN-10: an operator's own `requires` is told of
/// the pack its variadic parameter takes, so a candidate that states no
/// `requires` is refused where the operator's does not hold (#2469).
#[test]
fn an_operators_requires_over_its_pack_is_judged() {
    let call = |arguments: &str| format!("const fn u() -> i64 => eachp({arguments})");
    for (requires, refusing, admitting) in [
        (
            "each T in types(Ts) { T in {i64, f64} }",
            "1, \"a\"",
            "1, 2.0",
        ),
        ("each T in types(Ts) { T == i64 }", "1, \"a\"", "1, 2"),
        ("!(any T in types(Ts) { T == str })", "1, \"a\"", "1, true"),
        (
            "any T in types(Ts) { T in {i64, f64} }",
            "\"b\", \"a\"",
            "\"b\", 1",
        ),
        // An empty pack has no member.
        ("any T in types(Ts) { T == i64 }", "", "1"),
        ("each T in types(Ts) { T == i64 }", "1, 2.0", ""),
    ] {
        refused(&over_pack(requires, &call(refusing)), NO_CANDIDATE);
        admitted(&over_pack(requires, &call(admitting)));
    }
    // The pack beside a generic that a parameter before it decides, and a
    // candidate that names its own pack otherwise.
    for requires in [
        "each T in types(Ts) { T == K }",
        "K == i64 && each T in types(Ts) { T in {i64, f64} }",
    ] {
        let text = |call: &str| {
            format!(
                "operator eachp<K, ...Ts>(first: K, items: ...Ts) -> i64 requires {requires}\n\
                 impl const fn eachp<X, ...Us>(first: X, items: ...Us) -> i64 => 1\n\
                 const fn u() -> i64 => eachp({call})\n"
            )
        };
        refused(&text("1, \"a\""), NO_CANDIDATE);
        admitted(&text("1, 2"));
    }
}

/// GEN-10, GEN-17: a named pack is told with its names.
#[test]
fn an_operators_requires_over_its_named_pack_is_judged() {
    let text = |requires: &str, call: &str| {
        format!(
            "operator n<...Ps>(named: ...{{Ps}}) -> i64 requires {requires}\n\
             impl const fn n<...Ps>(named: ...{{Ps}}) -> i64 => 1\n\
             const fn u() -> i64 => n({call})\n"
        )
    };
    for (requires, refusing, admitting) in [
        (
            "each k in arg_keys(Ps) { Ps[k] == i64 }",
            "a: 1, c: \"s\"",
            "a: 1, c: 2",
        ),
        ("any k in arg_keys(Ps) { k == \"a\" }", "c: 2", "c: 2, a: 1"),
    ] {
        refused(&text(requires, refusing), NO_CANDIDATE);
        admitted(&text(requires, admitting));
    }
}

/// GEN-10, GEN-16: a named requirement that spells the variadic pack
/// takes its types in place (#1888).
#[test]
fn an_operators_requires_spells_its_variadic_pack() {
    let text = |marked: &str| {
        format!(
            "operator marked<X>(x: X) -> bool\n\
             impl const fn marked(x: tuple<{marked}>) -> bool => true\n\
             operator describe<A, ...Ts>(a: A, items: ...Ts) -> i64 requires marked(tuple<A, ...Ts>)\n\
             impl const fn describe<A, ...Ts>(a: A, items: ...Ts) -> i64 => 1\n\
             const fn u() -> i64 => describe(\"s\", 1, true)\n"
        )
    };
    refused(&text("str, str, str"), NO_CANDIDATE);
    admitted(&text("str, i64, bool"));
}

/// GEN-3, GEN-10, GEN-16: a pack that a later tuple splits from another is
/// told to the requirement in either order of the parameters (#1888).
#[test]
fn an_operators_requires_reads_a_pack_a_later_tuple_splits() {
    for (parameters, call) in [
        ("t: tuple<...Us, ...Vs>, u: tuple<...Us>", "t, u"),
        ("u: tuple<...Us>, t: tuple<...Us, ...Vs>", "u, t"),
    ] {
        let text = |marked: &str| {
            format!(
                "struct Grade {{ label: str }}\n\
                 operator marked<X, Y>(x: X, y: Y) -> bool\n\
                 impl const fn marked(x: Grade, y: tuple<{marked}>) -> bool => true\n\
                 operator describe<...Us, ...Vs>({parameters}) -> i64\n    \
                 requires marked(Grade, tuple<...Vs>)\n\
                 impl const fn describe<...Us, ...Vs>({parameters}) -> i64 => 31\n\
                 const fn use_it(t: tuple<i64, bool>, u: tuple<i64>) -> i64 => describe({call})\n"
            )
        };
        refused(&text("str"), NO_CANDIDATE);
        admitted(&text("bool"));
    }
}

/// GEN-3: each pack entry is of the type the candidate takes it as, as a
/// fixed parameter's generic is.
#[test]
fn an_operators_pack_is_of_the_types_the_candidate_takes() {
    let text = |requires: &str, candidate: &str, parameters: &str, call: &str| {
        format!(
            "operator eachp<...Ts>(items: ...Ts) -> i64 requires {requires}\n\
             impl const fn eachp{candidate} -> i64 => 1\n\
             const fn u({parameters}) -> i64 => eachp({call})\n"
        )
    };
    // An `i64` literal that a candidate for `f64` takes (EXPR-5).
    let f64s = "each T in types(Ts) { T == f64 }";
    admitted(&text(f64s, "(items: ...f64)", "", "1, 2.0"));
    refused(
        &text(f64s, "<...Us>(items: ...Us)", "", "1, 2.0"),
        NO_CANDIDATE,
    );
    let pack = "<...Us>(items: ...Us)";
    let nullable = "each T in types(Ts) { T == i64? }";
    admitted(&text(nullable, pack, "a: i64?", "a, a"));
    let value = "each T in types(Ts) { T == i64 }";
    refused(&text(value, pack, "a: i64?", "a, a"), NO_CANDIDATE);
}

/// GEN-7, GEN-16, FN-19: the same holds for a call that forwards a pack,
/// a call a graph makes, and a requirement that names the operator; a
/// candidate so refused ties with none (GEN-5).
#[test]
fn an_operators_requires_over_its_pack_holds_by_every_way_in() {
    let requires = "each T in types(Ts) { T in {i64, f64} }";
    let forwarded = |stated: &str, call: &str| {
        over_pack(
            requires,
            &format!(
                "const fn wrap<...Us>(items: ...Us) -> i64 {stated} => eachp(...items)\n\
                 const fn u() -> i64 => wrap({call})"
            ),
        )
    };
    let stated = "requires each U in types(Us) { U in {i64, f64} }";
    admitted(&forwarded(stated, "1, 2.0"));
    admitted(&forwarded("", "1, 2.0"));
    refused(&forwarded("", "1, \"a\""), NO_CANDIDATE);

    let graph = |ty: &str| over_pack(requires, &format!("fn u(a: {ty}) -> i64 => eachp(a, a)"));
    admitted(&graph("i64"));
    refused(&graph("str"), NO_CANDIDATE);

    let named = |call: &str| {
        over_pack(
            requires,
            &format!(
                "const fn f<A, B>(a: A, b: B) -> i64 requires eachp(A, B) -> i64 => eachp(a, b)\n\
                 const fn u() -> i64 => f({call})"
            ),
        )
    };
    admitted(&named("1, 2.0"));
    refused(&named("1, \"a\""), "constraint/requires.unmet");

    let tied = over_pack(
        requires,
        "impl const fn eachp<...Ts>(items: ...Ts) -> i64 => 2\n\
         const fn u() -> i64 => eachp(\"a\")",
    );
    refused(&tied, NO_CANDIDATE);
}

/// GEN-5i, GEN-5j: a quantified condition of the operator that fails
/// does not count with the types, so the candidate still takes an
/// integer literal as an `i64` and no candidate widens it. A condition
/// on a type that fails beside it does, and the literal is widened.
#[test]
fn an_operators_failed_quantifier_leaves_the_literal_an_i64() {
    let f64s = "each T in types(Ts) { T == f64 }";
    for stated in [format!("requires {f64s}"), String::new()] {
        let text = format!(
            "operator p<...Ts>(xs: ...Ts) -> i64 requires {f64s}\n\
             impl const fn p<...Ts>(xs: ...Ts) -> i64 {stated} => 1\n\
             impl const fn p(xs: ...f64) -> i64 => 2\n\
             const fn u() -> i64 => p(1)\n"
        );
        refused(&text, NO_CANDIDATE);
    }
    // GEN-5j: the public quantifier fails for i64 in both cases.
    // Only the candidate's own type exclusion permits widening.
    let fields = |guard: &str| {
        format!(
            "struct Row {{\n    a: f64\n}}\n\
             operator q<T>(x: T) -> i64 requires each F in field_types(Row) {{ F == T }}\n\
             impl const fn q<T>(x: T) -> i64 {guard} => 1\n\
             impl const fn q(x: f64) -> i64 => 2\n\
             const fn u() -> i64 => q(1)\n"
        )
    };
    refused(&fields(""), NO_CANDIDATE);
    let checked = module(&fields("requires T != i64"));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(selected(&checked, "u"), ["q(f64)"], "{}", checked.report);
    // One that turns on an option too leaves the literal an `i64` (GEN-5j).
    refused(
        "struct Row {\n    a: f64\n}\n\
         operator q<T, const fast: bool = true>(x: T) -> i64\n    \
         requires !(fast && (T == i64 || any F in field_types(Row) { F == str }))\n\
         impl const fn q<T, const fast: bool = true>(x: T) -> i64 => 1\n\
         impl const fn q<const fast: bool = true>(x: f64) -> i64 => 2\n\
         const fn u() -> i64 => q(1)\n",
        NO_CANDIDATE,
    );
    let beside = |requires: &str| {
        format!(
            "operator marked<X>(x: X) -> bool\n\
             impl const fn marked(x: tuple<f64, f64>) -> bool => true\n\
             operator p<K, ...Ts>(k: K, xs: ...Ts) -> i64 requires {requires}\n\
             impl const fn p<K, ...Ts>(k: K, xs: ...Ts) -> i64 => 1\n\
             impl const fn p(k: f64, xs: ...f64) -> i64 => 2\n\
             const fn u() -> i64 => p(1, 1)\n"
        )
    };
    for requires in [
        format!("K == f64 && {f64s}"),
        format!("{f64s} && K == f64"),
        // GEN-5j: negation preserves a decisive type check (#2527).
        "!(K == i64 || each T in types(Ts) { T == i64 })".to_string(),
        format!("!!(K == f64 && {f64s})"),
        "marked(tuple<K, ...Ts>)".to_string(),
    ] {
        admitted(&beside(&requires));
    }
    for requires in [
        format!("K != str && {f64s}"),
        format!("K == f64 || {f64s}"),
        "!(K == i64 && each T in types(Ts) { T == i64 })".to_string(),
    ] {
        refused(&beside(&requires), NO_CANDIDATE);
    }
}

/// GEN-2b, GEN-8b: a pack the call writes is the operator's as written,
/// where the candidate takes its entries as one wider type.
#[test]
fn an_operators_requires_reads_the_pack_the_call_writes() {
    let text = |written: &str| {
        format!(
            "operator p<...Ts>(xs: ...Ts) -> i64 requires any T in types(Ts) {{ T == i64 }}\n\
             impl const fn p<U>(xs: ...U) -> i64 => 1\n\
             const fn u() -> i64 => p<{written}>(1, 2)\n"
        )
    };
    admitted(&text("i64?, i64"));
    refused(&text("i64?, i64?"), NO_CANDIDATE);
    // A forwarded argument is of the type the call writes for it too.
    let forwarded = |written: &str| {
        format!(
            "operator p<...Ts>(xs: ...Ts) -> i64 requires any T in types(Ts) {{ T == i64 }}\n\
             impl const fn p<U>(xs: ...U) -> i64 => 1\n\
             const fn w<...Us>(items: ...Us) -> i64 => p<{written}, ...Us>(1, ...items)\n\
             const fn u() -> i64 => w<i64>(2)\n"
        )
    };
    admitted(&forwarded("i64?"));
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
/// public parameter that names it. A `list<str?>` place decides `A`, so
/// `X` is read. Two public generics on one candidate generic are each told
/// with it: `B == Child` holds once `X` is read, and `B == Child?` with
/// `A == Child` holds at no reading.
/// A bare `-> A` in a `str?` place does not bind `A`, so `a: X` decides
/// it there and `A == str?` keeps it whole, as on main (#1834).
#[test]
fn a_public_generic_bound_elsewhere_leaves_a_candidate_parameter_read() {
    for (text, accepted) in [
        (
            "operator describe<A>(a: A) -> list<A> requires A == str?\n\
             impl const fn describe<X>(a: X) -> list<str?> requires fallback(X) => []\n\
             const fn use_it(a: str?) -> list<str?> => describe(a)\n",
            true,
        ),
        (
            "abstract struct Parent {\n    n: i64\n}\n\
             struct Child: Parent {\n    b: bool\n}\n\
             operator describe<A, B>(a: A, b: B) -> i64 requires A == Child && B == Child\n\
             impl const fn describe<X>(a: X, b: X) -> i64 requires fallback(X) => 31\n\
             const fn use_it(a: Child?, b: Child?) -> i64? => describe(a, b)\n",
            true,
        ),
        (
            "abstract struct Parent {\n    n: i64\n}\n\
             struct Child: Parent {\n    b: bool\n}\n\
             operator describe<A, B>(a: A, b: B) -> i64 requires A == Child && B == Child?\n\
             impl const fn describe<X>(a: X, b: X) -> i64 requires fallback(X) => 31\n\
             const fn use_it(a: Child?, b: Child?) -> i64? => describe(a, b)\n",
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

/// GEN-3, GEN-5 A6: a candidate's `requires` that compares a type written
/// around its generics is judged with the call's types in place, whichever
/// side the written type stands on.
#[test]
fn a_candidates_condition_on_a_composite_type_is_judged() {
    let list = "f<T>(v: list<T>)";
    let pair = "f<A, B>(a: A, b: B)";
    let pack = "f<...Ts>(v: ...Ts)";
    let is = "tuple<i64, str>";
    for (signature, condition, met, unmet) in [
        (list, "list<T> == list<i64>".into(), "[1]", "[\"a\"]"),
        (list, "list<i64> == list<T>".into(), "[1]", "[\"a\"]"),
        (list, "list<T> in {list<i64>}".into(), "[1]", "[\"a\"]"),
        (list, "list<T> != list<str>".into(), "[1]", "[\"a\"]"),
        (list, "T? == i64?".into(), "[1]", "[\"a\"]"),
        (
            list,
            "T in {i64, str} && list<T> == list<i64>".into(),
            "[1]",
            "[\"a\"]",
        ),
        (pair, "list<A> == list<B>".into(), "1, 2", "1, \"a\""),
        (
            pair,
            "dict<A, B> == dict<str, i64>".into(),
            "\"a\", 1",
            "1, 1",
        ),
        (pair, format!("tuple<A, B> == {is}"), "1, \"a\"", "\"a\", 1"),
        (pair, "Box<A> == Box<i64>".into(), "1, 1", "\"a\", 1"),
        (pack, format!("tuple<...Ts> == {is}"), "1, \"a\"", "1"),
        (
            pack,
            format!("tuple<...Ts> in {{{is}}}"),
            "1, \"a\"",
            "\"a\", 1",
        ),
        (
            pack,
            format!("tuple<...Ts> != {is}"),
            "\"a\", 1",
            "1, \"a\"",
        ),
        (
            pack,
            format!("!(tuple<...Ts> == {is})"),
            "\"a\", 1",
            "1, \"a\"",
        ),
        (
            pack,
            "tuple<...list<Ts>> == tuple<list<i64>, list<str>>".into(),
            "1, \"a\"",
            "\"a\", 1",
        ),
    ] {
        let condition: String = condition;
        let checked = module(&format!(
            "struct Box<T> {{ v: T }}\noperator {signature} -> str\n\
             impl const fn {signature} -> str requires {condition} => \"y\"\n\
             const fn met() -> str => f({met})\nconst fn unmet() -> str => f({unmet})\n"
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:6:28 operator/operator.no_candidate GEN-5"],
            "{condition}\n{}",
            checked.report
        );
    }
}

/// GEN-3, GEN-16: the same of a temporal candidate, and of one a function
/// requires; and two candidates are told apart by such a condition.
#[test]
fn a_condition_on_a_composite_type_selects_wherever_it_is_asked() {
    let checked = module(concat!(
        "operator g<T>(v: T) -> str\n",
        "impl fn g<T>(v: T) -> str requires list<T> == list<i64> => \"g\"\n",
        "fn whole(v: i64) -> str => g(v)\n",
        "fn text(v: str) -> str => g(v)\n",
        // Line 6.
        "operator k<T>(v: T) -> i64\n",
        "impl const fn k<T>(v: T) -> i64 requires list<T> == list<i64> => 1\n",
        "const fn asks<T>(v: T) -> i64 requires k(T) -> i64 => k(v)\n",
        "const fn asked() -> i64 => asks(1) + asks(\"a\")\n",
        // Line 10.
        "operator two<...Ts>(v: ...Ts) -> str\n",
        "impl const fn two<...Ts>(v: ...Ts) -> str requires tuple<...Ts> == tuple<i64, str> => \"is\"\n",
        "impl const fn two<...Ts>(v: ...Ts) -> str requires tuple<...Ts> != tuple<i64, str> => \"other\"\n",
        "const fn told() -> str => two(1, \"a\") + two(\"a\", 1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:27 operator/operator.no_candidate GEN-5",
            "m.hgl:9:38 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report
    );
}

/// GEN-3, GEN-5 A6: a candidate whose `requires` this compiler cannot judge,
/// with nothing in it left open by the call, is not taken to admit it: the
/// call is reported, as a function's is.
#[test]
fn a_candidates_requires_that_cannot_be_judged_is_refused() {
    let value = ("const w: str", "x: i64", "op{w: \"v\"}(1)");
    let pack = ("...Ps", "named: ...{Ps}", "op(b: 1)");
    for ((generics, taken, call), condition, refused) in [
        (value, "w == F", true),
        (value, "w != F", true),
        (value, "w in {F}", true),
        (value, "!(w == F)", true),
        (value, "w == \"v\" && w == F", true),
        (pack, "any k in arg_keys(Ps) { k == F }", true),
        (pack, "any k in arg_keys(Ps) { k in {F} }", true),
        // What is told settles the condition without it.
        (value, "w in {F, \"v\"}", false),
        (value, "w == \"v\" || w == F", false),
    ] {
        let checked = module(&format!(
            "const F: str = format(\"{{}}\", 1)\n\
             operator op<{generics}>({taken}) -> i64\n\
             impl const fn op<{generics}>({taken}) -> i64 requires {condition} => 1\n\
             const fn uses() -> i64 => {call}\n"
        ));
        let expected: &[&str] = match refused {
            true => &["m.hgl:5:27 constraint/requires.unmet GEN-3"],
            false => &[],
        };
        assert_eq!(
            checked.summary(),
            expected,
            "{condition}\n{}",
            checked.report
        );
        if refused {
            assert!(checked.findings[0].message.contains("not known to hold"));
        }
    }
}

/// GEN-3, GEN-5, GEN-16: such a candidate is reported only where the call
/// could take it, and through a requirement or a symbol as through a name.
#[test]
fn a_candidate_that_cannot_be_judged_is_reported_where_it_could_be_taken() {
    let checked = module(concat!(
        "const F: str = format(\"{}\", 1)\n",
        // Line 3. The one that is not judged is the more specific.
        "operator near<T, const w: str = \"v\">(x: T) -> i64\n",
        "impl const fn near<T, const w: str = \"v\">(x: T) -> i64 => 1\n",
        "impl const fn near<const w: str = \"v\">(x: i64) -> i64 requires w == F => 2\n",
        "const fn a() -> i64 => near(1)\n",
        "const fn b() -> i64 => near(\"s\")\n",
        // Line 8. It is the more general, and is not the one taken.
        "operator far<T, const w: str = \"v\">(x: T) -> i64\n",
        "impl const fn far<T, const w: str = \"v\">(x: T) -> i64 requires w == F => 1\n",
        "impl const fn far<const w: str = \"v\">(x: i64) -> i64 => 2\n",
        "const fn c() -> i64 => far(1)\n",
        // Line 12. A requirement names the operator.
        "operator asks<T>(x: T) -> i64\n",
        "impl const fn asks<T>(x: T) -> i64 requires near(T) -> i64 => 1\n",
        "const fn d() -> i64 => asks(1)\n",
        "const fn e() -> i64 => asks(\"s\")\n",
        // Line 16.
        "struct S { v: i64 }\n",
        "impl const fn add_<const w: str = \"v\">(lhs: S, rhs: S) -> S requires w == F => lhs\n",
        "const fn g(l: S, r: S) -> S => l + r\n",
    ));
    let lines: Vec<_> = checked
        .summary()
        .iter()
        .map(|line| line.split_once(' ').expect("a place and a code"))
        .map(|(at, code)| (at.split(':').nth(1).unwrap().to_string(), code.to_string()))
        .collect();
    let unmet = |line: &str| {
        (
            line.to_string(),
            "constraint/requires.unmet GEN-3".to_string(),
        )
    };
    assert_eq!(
        lines,
        [unmet("6"), unmet("14"), unmet("18")],
        "{}",
        checked.report
    );
}

/// GEN-3, GEN-18b: a call that gives a function without the law the
/// operator's `requires` asks has no candidate, for a function, an
/// operator and a lambda; a body that states the law may make the call,
/// and one that does not rejects where it is declared (#1399).
#[test]
fn an_operators_law_refuses_a_function_without_it() {
    let checked = module(concat!(
        "operator mirrored<T>(f: const fn(T, T) -> T, a: T) -> T requires commutative(f)\n",
        "impl const fn mirrored<T>(f: const fn(T, T) -> T, a: T) -> T => f(a, a)\n",
        "operator either<T>(f: const fn(T, T) -> T, a: T) -> T\n",
        "    requires commutative(f) || T == i64\n",
        "impl const fn either<T>(f: const fn(T, T) -> T, a: T) -> T => f(a, a)\n",
        "const fn add(a: i64, b: i64) -> i64 => a + b\n",
        "operator plus<T>(a: T, b: T) -> T properties<i64> { associative }\n",
        "impl const fn plus(a: i64, b: i64) -> i64 => a + b\n",
        "operator both<T>(a: T, b: T) -> T properties<i64> { associative, commutative }\n",
        "impl const fn both(a: i64, b: i64) -> i64 => a + b\n",
        "const fn stated<T>(f: const fn(T, T) -> T, a: T) -> T\n",
        "    requires commutative(f) => mirrored(f, a)\n",
        "const HELD: i64 = mirrored(both, 2) + stated(both, 2) + either(add, 2)\n",
        "const A: i64 = mirrored(add, 2)\n",
        "const B: i64 = mirrored(plus, 2)\n",
        "const C: i64 = mirrored(fn(x, y) => x + y, 2)\n",
        "const fn unstated<T>(f: const fn(T, T) -> T, a: T) -> T => mirrored(f, a)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:15:16 operator/operator.no_candidate GEN-5",
            "m.hgl:16:16 operator/operator.no_candidate GEN-5",
            "m.hgl:17:16 operator/operator.no_candidate GEN-5",
            "m.hgl:18:60 operator/operator.no_candidate GEN-5",
        ],
        "{}",
        checked.report
    );
}

/// GEN-6: a candidate whose fixed length the operator's `requires` over
/// that length refuses lies outside it (#689).
#[test]
fn a_candidate_of_a_length_the_operator_refuses_is_outside_its_requires() {
    let written = |length: i64| {
        module(&format!(
            "operator pk<const N: i64>(x: list<i64, N>) -> i64 requires N + 1 == 3\n\
             impl const fn pk(x: list<i64, {length}>) -> i64 => {length}\n"
        ))
    };
    assert_eq!(
        written(3).summary(),
        ["m.hgl:3:15 operator/impl.requires GEN-6"]
    );
    assert!(written(2).findings.is_empty(), "{}", written(2).report);
}

/// GEN-6f, GEN-16: an equality of the operator's `requires` decides a
/// parameter only its result names, whatever candidate answers, so no type
/// need be written at the call (#2256).
#[test]
fn an_operators_equality_decides_a_parameter_only_its_result_names() {
    let boxed = "struct Box<const n: i64> { v: i64 }\n";
    for (before, operator, candidate, call, given) in [
        (
            "",
            "empty<T>(x: i64) -> list<T> requires T == str",
            "impl const fn empty<T>(x: i64) -> list<T> => []",
            "empty(1)",
            "list<str>",
        ),
        // The candidate's own name for it.
        (
            "",
            "o<T>(x: i64) -> list<T> requires T == str",
            "impl const fn o<Q>(x: i64) -> list<Q> => []",
            "o(1)",
            "list<str>",
        ),
        (
            "",
            "o<T>(x: i64) -> T? requires T == str",
            "impl const fn o<T>(x: i64) -> T? => null",
            "o(1)",
            "str?",
        ),
        (
            boxed,
            "o<const n: i64>(x: i64) -> Box<n> requires n == 2",
            "impl const fn o<const n: i64>(x: i64) -> Box<n> => Box<n>(v: x)",
            "o(1)",
            "Box<2>",
        ),
        (
            "",
            "o<T, U>(x: T) -> list<U> requires T == list<U>",
            "impl const fn o<T, U>(x: T) -> list<U> => []",
            "o([1])",
            "list<i64>",
        ),
        (
            "",
            "o<K, ...Ts>(x: ...Ts) -> list<K> requires any X in types(Ts) { X == list<K> }",
            "impl const fn o<K, ...Ts>(x: ...Ts) -> list<K> => []",
            "o(1, [\"a\"])",
            "list<str>",
        ),
        // A candidate for an `f64` still takes the literal.
        (
            "",
            "o<T, U>(x: T) -> list<U> requires T == list<U>",
            "impl const fn o(x: list<f64>) -> list<f64> => x",
            "o([1])",
            "list<f64>",
        ),
    ] {
        let checked = module(&format!(
            "{before}operator {operator}\n{candidate}\n\
             const fn u() -> {given} {{\n    let found = {call}\n    return found\n}}\n"
        ));
        assert!(
            checked.findings.is_empty(),
            "{operator}\n{}",
            checked.report
        );
    }
}

/// GEN-3, GEN-5 A6: the candidate's equality takes the output element
/// type from the argument, and the operator's condition checks that type.
#[test]
fn an_operators_condition_checks_a_type_resolved_by_its_candidate() {
    let check = |result, arguments| {
        module(&format!(
            "operator empty<U, T>(x: U) -> {result} requires T == str\n\
             impl const fn empty<U, T>(x: U) -> list<T> requires T == U => []\n\
             const fn use_empty() -> i64 {{\n    let found = empty({arguments})\n    return 1\n}}\n"
        ))
    };
    let condition = "the operator's requires condition";
    // GEN-6d.4: the plain candidate result can also supply the success of
    // a public fallible result.
    for result in ["list<T>", "result<list<T>, error>"] {
        let refused = check(result, "1");
        assert_eq!(
            refused.summary(),
            ["m.hgl:5:17 operator/operator.no_candidate GEN-5"],
            "{result}: {}",
            refused.report
        );
        assert!(refused.report.contains(condition), "{}", refused.report);

        let admitted = check(result, "\"sample\"");
        assert!(
            admitted.findings.is_empty(),
            "{result}: {}",
            admitted.report
        );
    }

    // GEN-5c.5, GEN-5 A6: listed results come from the public condition.
    let membership = module(concat!(
        "operator empty<U, R>(x: U) -> R requires R in {list<str>, list<bool>}\n",
        "impl const fn empty<U, T>(x: U) -> list<T> requires T == U => []\n",
        "const fn use_empty() -> i64 {\n    let found = empty(1)\n    return 1\n}\n",
    ));
    assert_eq!(
        membership.summary(),
        ["m.hgl:5:17 operator/operator.no_candidate GEN-5"],
        "{}",
        membership.report
    );
    assert!(
        membership.report.contains(condition),
        "{}",
        membership.report
    );

    // GEN-5 A3: an extra argument prevents admission before A6 matters.
    let wrong_arity = check("list<T>", "1, 2");
    assert!(wrong_arity.rejected, "{}", wrong_arity.report);
    assert!(
        !wrong_arity.report.contains(condition),
        "{}",
        wrong_arity.report
    );
}

/// GEN-6f, GEN-16: the same of a temporal candidate and of a requirement;
/// a result place that asks another type, and a condition that names no one
/// type, select nothing.
#[test]
fn an_operators_equality_decides_no_more_than_it_says() {
    let checked = module(concat!(
        "operator o<T>(x: i64) -> list<T> requires T == str\n",
        "impl const fn o<T>(x: i64) -> list<T> => []\n",
        "const fn asks<A>(a: A) -> i64 requires o(A) => 1\n",
        "const fn asked() -> i64 => asks(1)\n",
        "const fn other() -> list<i64> => o(1)\n",
        // Line 7.
        "operator g<T>(x: i64) -> list<T> requires T == str\n",
        "impl fn g<T>(x: i64) -> list<T> { when { return [] } }\n",
        "fn graph(x: i64) -> list<str> {\n    let found = g(x)\n    return found\n}\n",
        // Line 13.
        "operator either<T>(x: i64) -> list<T> requires T == str || T == i64\n",
        "impl const fn either<T>(x: i64) -> list<T> => []\n",
        "const fn open() -> i64 {\n    let found = either(1)\n    return 1\n}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            // GEN-16i: asks deliberately tests availability without calling o.
            "m.hgl:4:40 warning/requires.unused GEN-16i",
            "m.hgl:6:34 operator/operator.no_candidate GEN-5",
            "m.hgl:16:17 operator/operator.no_candidate GEN-5",
        ],
        "{}",
        checked.report
    );
}

/// GEN-3c, GEN-4: an equality of the operator's `requires` takes a type or
/// a length out of an argument's type, and binds what only the result
/// names, as the same equality on the candidate does (#2435).
#[test]
fn an_operators_equality_takes_an_argument_apart() {
    let ap = "operator ap<A, P>(a: A) -> list<P> requires A == list<P, 2>\n";
    let value = "impl const fn ap<A, P>(a: A) -> list<P> => []\n";
    let boxed = concat!(
        "struct Box<const n: i64> { v: i64 }\n",
        "operator sized<A, const n: i64>(a: A) -> Box<n> requires A == list<str, n>\n",
        "impl const fn sized<A, const n: i64>(a: A) -> Box<n> => Box<n>(v: 1)\n",
    );
    for (declared, function) in [
        (
            format!("{ap}{value}"),
            "const fn t(x: list<i64, 2>) -> list<i64> {\n    let made = ap(x)\n",
        ),
        (
            format!("{ap}impl fn ap<A, P>(a: A) -> list<P> {{ when {{ return [] }} }}\n"),
            "fn t(x: list<i64, 2>) -> list<i64> {\n    let made = ap(x)\n",
        ),
        (
            boxed.to_string(),
            "const fn t(x: list<str, 3>) -> Box<3> {\n    let made = sized(x)\n",
        ),
        // The control: the candidate states it.
        (
            "operator ap<A, P>(a: A) -> list<P>\n\
             impl const fn ap<A, P>(a: A) -> list<P> requires A == list<P, 2> => []\n"
                .to_string(),
            "const fn t(x: list<i64, 2>) -> list<i64> {\n    let made = ap(x)\n",
        ),
    ] {
        let checked = module(&format!("{declared}{function}    return made\n}}\n"));
        assert!(
            checked.findings.is_empty(),
            "{declared}{function}{}",
            checked.report
        );
    }
    // Another length, another shape and a place that asks another type.
    for function in [
        "const fn t(x: list<i64, 3>) -> list<i64> => ap(x)\n",
        "const fn t(x: set<i64>) -> list<i64> => ap(x)\n",
        "const fn t(x: list<i64, 2>) -> list<str> => ap(x)\n",
    ] {
        let checked = module(&format!("{ap}{value}{function}"));
        let summary = checked.summary();
        assert!(
            summary.len() == 1 && summary[0].ends_with("operator/operator.no_candidate GEN-5"),
            "{function}{}",
            checked.report
        );
    }
}

/// GEN-3c, GEN-4: the candidate's equality becomes solvable only after
/// the operator supplies the result. An open public slot supplies nothing.
#[test]
fn public_and_candidate_equalities_share_only_resolved_arguments() {
    admitted(concat!(
        "operator o<T>(x: i64) -> list<T> requires T == str\n",
        "impl const fn o<Q, U>(x: i64) -> list<Q> requires U == Q => []\n",
        "const fn t() -> list<str> {\n    let made = o(1)\n    return made\n}\n",
    ));
    for order in ["U, T", "T, U"] {
        admitted(&format!(
            "operator o<T, U>(x: i64) -> list<tuple<{order}>> requires T == str\n\
             impl const fn o<X>(x: i64) -> list<tuple<X, X>> => []\n\
             const fn t() -> list<tuple<str, str>> {{\n    let made = o(1)\n    return made\n}}\n"
        ));
    }
    // GEN-6d: U cannot promise a fixed i64 element at declaration.
    check_candidate_result(
        "operator o<T, const N: i64>(x: i64) -> list<tuple<list<T, 2>, list<i64, N>>> requires T == i64\n\
         impl const fn o<X, U>(x: i64) -> list<tuple<X, X>> requires X == list<U, 2> => []\n",
        false,
    );
    // GEN-6d: both elements are T. Only the public equality fixes it
    // to i64. GEN-2: the occurrence with an open size stays partial.
    for order in ["list<T, 2>, list<T, N>", "list<T, N>, list<T, 2>"] {
        admitted(&format!(
            "operator o<T, const N: i64>(x: i64) -> list<tuple<{order}>> requires T == i64\n\
             impl const fn o<X, U>(x: i64) -> list<tuple<X, X>> requires X == list<U, 2> => []\n\
             const fn t() -> list<tuple<list<i64, 2>, list<i64, 2>>> {{\n    let made = o(1)\n    return made\n}}\n"
        ));
    }
    let public = "operator o<T, U>(x: i64) -> list<tuple<T, U>> requires T == str\n";
    let candidate = "impl const fn o<X, Y>(x: i64) -> list<tuple<X, Y>>";
    let call = "const fn t() -> i64 {\n    let made = o(1)\n    return 1\n}\n";
    refused(&format!("{public}{candidate} => []\n{call}"), NO_CANDIDATE);
    admitted(&format!(
        "{public}{candidate} requires Y == X => []\n{call}"
    ));
}

/// GEN-2d, GEN-3c, GEN-4: an omitted public value whose type spreads a
/// tuple's pack takes its default in the types the call gives the pack,
/// and takes what an equality states before that default.
#[test]
fn a_public_default_is_read_in_the_types_of_a_captured_pack() {
    let source = |default: &str, condition: &str, given: &str| {
        format!(
            "operator o<...Ts, const d: tuple<...Ts> = {default}>(x: tuple<...Ts>) -> i64 requires {condition}\n\
             impl const fn o<...Ts>(x: tuple<...Ts>) -> i64 => 1\n\
             const fn t() -> i64 => o({given})\n"
        )
    };
    admitted(&source("(1, 2)", "d[0] / 2 == 0.5", "(2.5, 3.5)"));
    refused(
        &source("(1, 2)", "d[0] / 2 != 0.5", "(2.5, 3.5)"),
        NO_CANDIDATE,
    );
    admitted(&source("(1, \"a\")", "d == (1, \"b\")", "(2, \"b\")"));
}

/// GEN-2, GEN-31: a repeated pack takes the occurrence whose entries are
/// all known, whichever comes first.
#[test]
fn a_partial_public_capture_does_not_decide_a_repeated_pack() {
    // GEN-6b: the candidate's packs are types that the operator leaves open.
    let source = |public: &str| {
        format!(
            "operator o<T, P, Q>(x: list<tuple<{public}>>) -> i64\n    \
             requires T == str && Q == tuple<T, i64>\n\
             impl const fn o<X, ...Xs>(x: list<tuple<X, tuple<...Xs>, tuple<...Xs>>>) -> i64 => 1\n\
             const fn t() -> i64 => o([])\n"
        )
    };
    admitted(&source("T, P, Q"));
    admitted(&source("T, Q, P"));
}

/// GEN-4, GEN-31: the public condition reads the entries that the
/// candidate's tuple captured, not the candidate's own pack.
#[test]
fn a_public_condition_reads_the_pack_a_candidate_captured() {
    let source = |pair: &str| {
        format!(
            "operator o<K, ...Ts>(x: tuple<...Ts>) -> list<K>\n    \
             requires any X in types(Ts) {{ X == list<K> }}\n\
             impl const fn o<Q, ...Us>(x: tuple<...Us>) -> list<Q> => []\n\
             const fn t(pair: tuple<{pair}>) -> i64 {{\n    \
             let made = o(pair)\n    return 1\n}}\n"
        )
    };
    admitted(&source("i64, list<str>"));
    admitted(&source("list<str>, i64"));
    refused(&source("i64, str"), NO_CANDIDATE);
}

/// GEN-2b: an expression of an open size is as open as the size, so it
/// neither decides a type nor keeps another occurrence from deciding it.
#[test]
fn an_expression_of_an_open_public_size_decides_no_type() {
    for order in ["list<T, N + 1>, list<T, 2>", "list<T, 2>, list<T, N + 1>"] {
        let operator = format!(
            "operator o<T, const N: i64>(x: i64) -> list<tuple<{order}>> requires T == i64\n\
             impl const fn o<X, U>(x: i64) -> list<tuple<X, X>> requires X == list<U, 2> => []\n"
        );
        for (size, codes) in [(2, 0), (3, 1)] {
            let checked = module(&format!(
                "{operator}const fn t() -> list<tuple<list<i64, {size}>, list<i64, {size}>>> {{\n    \
                 let made = o(1)\n    return made\n}}\n"
            ));
            assert_eq!(checked.findings.len(), codes, "{order}\n{}", checked.report);
        }
    }
    refused(
        "operator o<T, V, const N: i64>(x: i64) -> list<tuple<list<V, N + 1>, T>> requires T == i64 && V == i64\n\
         impl const fn o<X, Y, U>(x: i64) -> list<tuple<Y, X>> requires Y == list<U, 2> => []\n\
         const fn t() -> i64 {\n    let made = o(1)\n    return 1\n}\n",
        NO_CANDIDATE,
    );
}

/// GEN-31, GEN-10c: the projected sequence must meet the candidate's bounds.
#[test]
fn public_tuple_capture_respects_candidate_cardinality() {
    let source = |count| {
        format!(
            "operator o<T>(x: i64) -> list<T> requires T == tuple<i64, str>\n\
         impl const fn o<...Ts{{{count}}}>(x: i64) -> list<tuple<...Ts>> => []\n\
         const fn t() -> list<tuple<i64, str>> {{\n    let made = o(1)\n    return made\n}}\n"
        )
    };
    admitted(&source(2));
    refused(&source(3), NO_CANDIDATE);
    // GEN-6b: no pack makes the result's tuple a list.
    refused(
        "operator o<T>(x: i64) -> list<T> requires T == list<str>\n\
         impl const fn o<...Ts>(x: i64) -> list<tuple<...Ts>> => []\n",
        "operator/impl.requires",
    );
}

/// GEN-2d, GEN-31: the equality can capture the pack only once N defaults.
#[test]
fn a_candidate_keeps_the_pack_bound_after_defaults() {
    admitted(concat!(
        "operator o<R>(x: i64) -> R\n",
        "impl const fn o<const N: i64 = 2, ...Ts>(x: i64) -> list<tuple<...Ts>>\n",
        "    requires tuple<...Ts> == tuple<list<i64, N>, str> => []\n",
        "const fn t() -> list<tuple<list<i64, 2>, str>> {\n",
        "    let made = o(1)\n    return made\n}\n",
    ));
}

/// GEN-6b, GEN-7g, GEN-16c, TYPE-9, TYPE-16: neither widening an entire
/// container nor normalizing a nested wrapper determines its type parameter.
#[test]
fn no_arrow_defers_a_widened_or_normalized_input() {
    let checked = module(
        "struct Quote { price: i64 }
struct Box<X> { value: X }
operator label_of<V>(items: list<V>) -> tuple<V, i64>
impl const fn label_of(items: any) -> tuple<any, i64> => (items, 0)
const fn label<T>(v: list<T>) -> tuple<any, i64>
    requires label_of(list<T>) => label_of(v)
operator unpack<V>(b: Box<delta<V>>) -> V
impl const fn unpack(b: Box<delta<set<i64>>>) -> delta<set<i64>> => b.value
const fn change<T>(b: Box<delta<T>>) -> delta<set<i64>>
    requires unpack(Box<delta<T>>) => unpack(b)
operator changes<V>(b: Box<delta<V>>) -> list<V>
impl const fn changes(b: Box<delta<set<i64>>>) -> list<delta<set<i64>>> => [b.value]
operator checked_changes<V>(b: Box<delta<V>>) -> result<list<V>, error>
impl const fn checked_changes(b: Box<delta<set<i64>>>) -> list<delta<set<i64>>> => [b.value]
operator unwrap_item<V>(xs: list<atomic<V>>) -> V
impl fn unwrap_item(xs: list<atomic<Quote>>) -> Quote => Quote(price: 1)
fn item<T>(xs: list<atomic<T>>) -> Quote
    requires unwrap_item(list<atomic<T>>) => unwrap_item(xs)",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-3 and GEN-8: an undecidable reflected requirement must not hide
/// the result parameter the call leaves unresolved.
#[test]
fn an_unbound_reflected_result_is_reported_before_an_undecidable_requirement() {
    let checked = module(
        r#"operator ek<K, R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> dict<K, R>
    requires each arg in arg_keys(As) { As[arg] == Ps[arg] || As[arg] == dict<K, Ps[arg]> }
native impl fn ek<K, R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> dict<K, R>
fn handled(order: f64) -> f64 => order
fn probe(orders: dict<str, f64>) -> i64 {
    let p = ek(handled, orders)
    return 1
}"#,
    );
    let [finding] = checked.findings.as_slice() else {
        panic!("{}", checked.report);
    };
    assert_eq!(finding.code, "type/generic.unresolved");
    assert_eq!(finding.primary, "ek");
    assert!(finding.message.contains("`K`"), "{}", checked.report);
}

/// GEN-3: reflected callback packs and ordinary calls report the same
/// selection failure when the operator's public requirement is false.
#[test]
fn a_false_public_requirement_reports_only_the_operator_name() {
    let declarations = r#"operator app<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> R
    requires each arg in arg_keys(As) { As[arg] == Ps[arg] }
native impl fn app<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> R
fn scaled(price: f64, factor: f64) -> f64 => price * factor
operator same<A, B>(a: A, b: B) -> i64 requires A == B
impl const fn same<A, B>(a: A, b: B) -> i64 => 1
"#;
    for (source, primary) in [
        (
            "fn probe(prices: dict<str, f64>, two: f64) -> f64 => app(scaled, prices, two)",
            "app",
        ),
        ("const fn probe() -> i64 => same(1, true)", "same"),
    ] {
        let checked = module(&format!("{declarations}{source}"));
        let [finding] = checked.findings.as_slice() else {
            panic!("{}", checked.report);
        };
        assert_eq!(finding.code, "operator/operator.no_candidate");
        assert_eq!(finding.primary, primary);
        assert!(finding.message.contains("takes"), "{}", checked.report);
        if primary == "app" {
            assert!(
                finding.message.contains("dict<str, f64>"),
                "{}",
                checked.report
            );
            assert!(
                checked.report.contains("the condition that does not hold"),
                "{}",
                checked.report
            );
        }
    }
}

/// GEN-5i, GEN-5j: when the public quantifier fails, only a candidate
/// excluded by its own type condition leaves the boxed literal free to widen.
#[test]
fn a_type_condition_can_exclude_the_boxed_integer_reading() {
    for value in ["Box(value: 1)", "make_box(1)"] {
        let source = |guard: &str| {
            format!(
                "struct Row {{ a: f64 }}\n\
             struct Box<T> {{ value: T }}\n\
             const fn make_box<T>(value: T) -> Box<T> => Box(value: value)\n\
             operator q<T>(x: Box<T>) -> i64 requires each F in field_types(Row) {{ F == T }}\n\
             impl const fn q<T>(x: Box<T>) -> i64 {guard} => 1\n\
             impl const fn q(x: Box<f64>) -> i64 => 2\n\
             const fn u() -> i64 => q({value})\n"
            )
        };
        refused(&source(""), NO_CANDIDATE);
        let checked = module(&source("requires T != i64"));
        assert!(checked.findings.is_empty(), "{}", checked.report);
        assert_eq!(selected(&checked, "u"), ["q(Box<f64>)"]);
    }
}

/// GEN-6d.1. Check the declaration alone, including its front-end diagnostics.
fn check_candidate_result(text: &str, valid: bool) {
    let checked = module(text);
    assert_eq!(checked.front_end_errors, 0, "{}", checked.report);
    assert_eq!(
        checked.findings.len(),
        usize::from(!valid),
        "{}",
        checked.report
    );
    if !valid {
        assert_eq!(checked.findings[0].code, "operator/impl.result");
    }
}

/// GEN-1.2, GEN-6d.1. A result-only parameter still has one identity.
#[test]
fn repeated_output_parameters_agree_without_a_call() {
    for (ty, value, valid) in [("i64", "x", true), ("str", "\"a\"", false)] {
        check_candidate_result(
            &format!(
                "operator pair<R>(x: i64) -> tuple<R, R>\n\
                 impl const fn pair(x: i64) -> tuple<i64, {ty}> => (x, {value})\n"
            ),
            valid,
        );
    }
}

/// TYPE-14, GEN-1.2, GEN-6d.1. The bare occurrence fixes R even
/// when the nullable occurrence precedes it.
#[test]
fn repeated_nullable_output_uses_the_bare_occurrence() {
    for pattern in ["R?, R", "R, R?"] {
        check_candidate_result(
            &format!(
                "operator pair<R>(x: i64?) -> tuple<{pattern}>\n\
                 impl const fn pair(x: i64?) -> tuple<i64?, i64?> => (x, x)\n"
            ),
            true,
        );
        for (bound, valid) in [("i64", true), ("str", false)] {
            check_candidate_result(
                &format!(
                    "operator pair<T, R>(x: T) -> tuple<{pattern}>\n\
                     impl const fn pair<A>(x: A) -> tuple<A?, i64?> requires A == {bound} => (null, null)\n"
                ),
                valid,
            );
        }
    }
}

/// GEN-3c, GEN-6d.1. The element type can stay open while the list
/// already rules out a scalar result.
#[test]
fn dependent_equalities_constrain_the_candidate_result_shape() {
    for (ty, value, valid) in [("A", "x", true), ("i64", "0", false)] {
        check_candidate_result(
            &format!(
                "operator keep<T, U>(x: T, y: U) -> T\n\
                 impl const fn keep<A, B>(x: A, y: B) -> {ty} requires A == list<B> => {value}\n"
            ),
            valid,
        );
    }
}

/// GEN-6d.1. Compose dependencies on both sides before comparing the results.
#[test]
fn dependent_result_equalities_apply_transitively() {
    for guard in [
        "A == list<B> && B == list<C>",
        "B == list<C> && A == list<B>",
    ] {
        for (result, value, valid) in [
            ("list<B>", "x", true),
            ("list<list<C>>", "[]", true),
            ("list<i64>", "[]", false),
        ] {
            check_keep_result("T", guard, result, value, valid);
        }
    }
}

/// GEN-3c, GEN-6d.1, TYPE-14. B and C can both be `i64?`. Their
/// cycle leaves the payload open, but A must have nullable elements.
#[test]
fn nullable_cycle_preserves_dependent_result_shape() {
    for guard in [
        "A == list<B> && B == C? && C == B?",
        "C == B? && B == C? && A == list<B>",
    ] {
        check_keep_result("T", guard, "i64", "0", false);
        check_keep_result("T", guard, "list<i64>", "[]", false);
        check_keep_result("T", guard, "list<B>", "[]", true);
        check_keep_result("T", guard, "A", "x", true);
    }
}

/// GEN-3c, GEN-6d.1. Two shapes for A also equate their elements.
#[test]
fn repeated_shapes_constrain_nested_result_parameters() {
    for guard in [
        "A == list<B> && A == list<C>",
        "A == list<C> && A == list<B>",
    ] {
        for (result, valid) in [("list<B>", true), ("list<C>", true), ("list<i64>", false)] {
            check_keep_result("T", guard, result, "[]", valid);
        }
    }
}

fn check_keep_result(expected: &str, guard: &str, result: &str, value: &str, valid: bool) {
    check_candidate_result(
        &format!(
            "operator keep<T, U, V>(x: T, y: U, z: V) -> {expected}\n\
             impl const fn keep<A, B, C>(x: A, y: B, z: C) -> {result} requires {guard} => {value}\n"
        ),
        valid,
    );
}

/// GEN-6d.1. Equality preserves the nullable wrapper when it binds C.
#[test]
fn nested_shape_equality_does_not_adapt_a_nullable_parameter() {
    for guard in [
        "A == list<B?> && A == list<C>",
        "A == list<C> && A == list<B?>",
    ] {
        for (result, valid) in [("list<i64>", false), ("list<B?>", true)] {
            check_keep_result("list<V>", guard, result, "[]", valid);
        }
    }
}

/// TYPE-14, GEN-6d.1. B and C can differ by nullability even when
/// B? and C? are the same type.
#[test]
fn equal_nullable_shapes_do_not_equate_their_payloads() {
    for guard in [
        "A == list<B?> && A == list<C?>",
        "A == list<C?> && A == list<B?>",
    ] {
        check_keep_result("list<U>", guard, "list<C>", "[]", false);
        check_keep_result("list<U?>", guard, "list<C?>", "[]", true);
        check_keep_result("T", guard, "list<C?>", "[]", true);
    }
}

/// TYPE-14, GEN-6d.1. The inner B? == C? also holds under the
/// enclosing list and nullable wrappers, in either declaration order.
#[test]
fn nested_nullable_equalities_normalize_from_the_inside_out() {
    let inner = "A == list<B?> && A == list<C?>";
    let outer = "D == list<list<B?>?> && D == list<E?>";
    for guard in [
        format!("{inner} && {outer}"),
        format!("{outer} && {inner}"),
        "D == list<E?> && D == list<list<B?>?> && A == list<C?> && A == list<B?>".to_string(),
    ] {
        for (expected, valid) in [("list<list<V?>?>", true), ("list<list<V>?>", false)] {
            check_candidate_result(
                &format!(
                    "operator keep<T, U, V, W, X>(x: T, y: U, z: V, d: W, e: X) -> {expected}\n\
                     impl const fn keep<A, B, C, D, E>(x: A, y: B, z: C, d: D, e: E) -> list<E?> requires {guard} => []\n"
                ),
                valid,
            );
        }
    }
}

/// GEN-6d, GEN-31 (#5297): a candidate's result gives an operator's pack that
/// only the result names its types, as it gives a type parameter its type.
#[test]
fn a_candidates_result_binds_a_pack_that_only_the_result_names() {
    let equal = "operator o<...Rs>(x: i64) -> list<tuple<...Rs>> requires tuple<...Rs> == tuple<i64, str>\n";
    admitted(&format!(
        "{equal}impl const fn o(x: i64) -> list<tuple<i64, str>> => []
const fn t() -> list<tuple<i64, str>> {{
    let made = o(1)
    return made
}}"
    ));
    admitted(&format!(
        "{equal}impl const fn o<...Zs>(x: i64) -> list<tuple<...Zs>> => []"
    ));
    admitted(
        "operator o<A, ...Rs>(x: A) -> list<tuple<...Rs>>
impl const fn o(x: i64) -> list<tuple<i64, str>> => []",
    );
    admitted(
        "operator o<A, ...Rs>(x: A) -> list<tuple<...Rs>> requires tuple<...Rs> == tuple<A, str>
impl const fn o<B, ...Zs>(x: B) -> list<tuple<...Zs>> requires tuple<...Zs> == tuple<B, str> => []",
    );
    admitted(
        "operator o<A, ...Rs>(x: A) -> tuple<...Rs>
impl const fn o(x: i64) -> tuple<i64, str> => (x, \"a\")",
    );
    // The types it gives are held to the operator's equality and bounds.
    refused(
        &format!("{equal}impl const fn o(x: i64) -> list<tuple<i64, i64>> => []"),
        "operator/impl.requires",
    );
    refused(
        "operator o<...Rs{1}>(x: i64) -> list<tuple<...Rs>>
impl const fn o(x: i64) -> list<tuple<i64, str>> => []",
        "operator/impl.result",
    );
    // A pack that an input names keeps what the input gives it.
    refused(
        "operator o<...Rs>(x: tuple<...Rs>) -> list<tuple<...Rs>>
impl const fn o(x: tuple<i64, i64>) -> list<tuple<i64, str>> => []",
        "operator/impl.result",
    );
}

/// GEN-6d, GEN-31.2 (#5297): a pack that an input resolves counts as the types
/// it holds, so a pack that only the result names takes the rest.
#[test]
fn a_result_only_pack_takes_what_an_input_pack_leaves() {
    admitted(
        "operator widened_row<...As, ...Bs>(x: tuple<...As>) -> tuple<...As, ...Bs>
impl const fn widened_row(x: tuple<i64>) -> tuple<i64, str> => (1, \"a\")",
    );
    for (input, given, result) in [
        ("x: tuple<...As>", "(x: tuple<i64>)", "i64, str"),
        ("x: tuple<...As>", "(x: tuple<i64, bool>)", "i64, bool"),
        ("x: tuple<...As>", "<...Zs>(x: tuple<...Zs>)", "...Zs, str"),
        ("xs: ...As", "(xs: ...i64{2})", "i64, i64, str"),
        ("xs: ...As", "<...Zs>(xs: ...Zs)", "...Zs, str"),
        (
            "f: const fn(...{As}) -> i64",
            "(f: const fn(i64) -> i64)",
            "i64, str",
        ),
    ] {
        admitted(&format!(
            "operator widened_row<...As, ...Bs>({input}) -> list<tuple<...As, ...Bs>>
impl const fn widened_row{given} -> list<tuple<{result}>> => []"
        ));
    }
    // The pack that is left can stand first.
    admitted(
        "operator widened_row<...As, ...Bs>(x: tuple<...As>) -> list<tuple<...Bs, ...As>>
impl const fn widened_row(x: tuple<i64>) -> list<tuple<str, bool, i64>> => []",
    );
    // The result keeps the types that the input gives, and the bounds hold.
    for (bounds, result) in [("", "str, str"), ("", ""), ("{1}", "i64, str, str")] {
        refused(
            &format!(
                "operator widened_row<...As, ...Bs{bounds}>(x: tuple<...As>) -> list<tuple<...As, ...Bs>>
impl const fn widened_row(x: tuple<i64>) -> list<tuple<{result}>> => []"
            ),
            "operator/impl.result",
        );
    }
}

/// GEN-3, GEN-6d, GEN-31 (#5297): the audit batch of `examples/generic-stats`.
#[test]
fn a_call_gives_the_rows_whose_pack_only_the_result_names() {
    admitted(
        "operator opening_rows<...Cells>(label: str) -> list<tuple<str, ...Cells>>
    requires tuple<...Cells> == tuple<str, i64>
impl const fn opening_rows(label: str) -> list<tuple<str, str, i64>> => [(label, \"GBP\", 0)]
const fn audit_batch(label: str) -> list<tuple<str, str, i64>> {
    let rows = opening_rows(label)
    return rows
}",
    );
}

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

/// GEN-7b, GEN-7e, TYPE-8, TYPE-14: a nullable constant given on to an
/// `any?` parameter may be absent, so a candidate that asks whether it is
/// `null`, or whether it equals another, is not told of in the body, and
/// each instance selects (#4551).
#[test]
fn a_nullable_constant_given_on_to_an_optional_box_selects_in_each_instance() {
    let checked = module(concat!(
        "operator pick<T, const A: any?>(x: T) -> i64\n",
        "impl const fn pick<T, const A: any?>(x: T) -> i64 => 1\n",
        "impl const fn pick<const A: any?>(x: i64) -> i64 requires A == null => 2\n",
        "impl const fn pick<const A: any?>(x: str) -> i64 requires A != null => 3\n",
        "const fn chosen<const N: i64?>() -> i64 => pick<i64, N>(0)\n",
        "const fn chosen_text<const N: i64?>() -> i64 => pick<str, N>(\"a\")\n",
        "const fn null_given_on() -> i64 => chosen<null>()\n",
        "const fn value_given_on() -> i64 => chosen<7>()\n",
        "const fn text_null() -> i64 => chosen_text<null>()\n",
        "const fn text_value() -> i64 => chosen_text<7>()\n",
        "operator both<T, const A: any?, const B: any?>(x: T) -> i64\n",
        "impl const fn both<T, const A: any?, const B: any?>(x: T) -> i64 => 1\n",
        "impl const fn both<const A: any?, const B: any?>(x: i64) -> i64 requires A == B => 2\n",
        "const fn pair<const N: i64?, const S: str?>() -> i64 => both<i64, N, S>(0)\n",
        "const fn both_null() -> i64 => pair<null, null>()\n",
        "const fn left_null() -> i64 => pair<null, \"a\">()\n",
        "const fn right_null() -> i64 => pair<7, null>()\n",
        "const fn neither_null() -> i64 => pair<7, \"a\">()\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    for (caller, selected) in [
        ("null_given_on", "pick(i64)"),
        ("value_given_on", "pick(T)"),
        ("text_null", "pick(T)"),
        ("text_value", "pick(str)"),
        ("both_null", "both(i64)"),
        ("left_null", "both(T)"),
        ("right_null", "both(T)"),
        ("neither_null", "both(T)"),
    ] {
        let instance = instance_called_by(&checked, body(&checked, caller));
        let calls = called(&checked, &instance);
        assert!(
            matches!(&calls[..], [call] if call.starts_with(selected)),
            "{caller}: {calls:?}"
        );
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
            "m.hgl:12:65 operator/operator.no_candidate FN-17",
            "m.hgl:13:38 operator/operator.no_candidate FN-17",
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

/// GEN-3b, GEN-7b: the rest of the conjunction can exclude a listed
/// type. With no exclusion the same comparison must fail (#2404).
#[test]
fn a_listed_comparison_uses_only_admissible_types() {
    for exclusion in [" && T != P", " && !(T in {P})", ""] {
        let checked = module(&format!(
            "struct P {{ v: i64 }}\n\
             const fn less<T>(a: T, b: T) -> bool requires T in {{i64, P}}{exclusion} => a < b\n\
             const fn used() -> bool => less(1, 2)\n"
        ));
        if exclusion.is_empty() {
            assert_eq!(checked.judged().len(), 1, "{}", checked.report);
            assert!(checked.report.contains("operator.no_candidate"));
            assert!(checked.report.contains("for `T` = `P`"));
        } else {
            assert!(checked.judged().is_empty(), "{}", checked.report);
        }
    }
}

/// GEN-3b.5, GEN-7b: U affects the comparison only through T != U (#2404).
#[test]
fn a_condition_can_exclude_a_type_through_another_parameter() {
    for (bound, admitted) in [
        (" && U in {P}", true),
        (" && U in {P, i64}", false),
        ("", false),
    ] {
        let checked = module(&format!(
            "struct P {{ v: i64 }}\n\
             const fn less<T, U>(a: T, b: T, u: U) -> bool requires T in {{i64, P}} && T != U{bound} => a < b\n"
        ));
        checked.assert_operator_admission(admitted);
    }
}

/// GEN-7b, GEN-13b: only the condition reads N, but its possible
/// types decide whether P can reach the comparison (#2404, #2425).
#[test]
fn a_condition_only_value_type_can_exclude_an_operand_type() {
    for (types, admitted) in [("i64, f64", true), ("i64, f64, str", false)] {
        let checked = module(&format!(
            "struct P {{ v: i64 }}\n\
             const fn less<T, N>(a: T, b: T) -> bool\n\
             requires T in {{i64, P}} && type(N) in {{{types}}} && (T != P || type(N) == str) => a < b\n"
        ));
        checked.assert_operator_admission(admitted);
        if !admitted {
            assert!(
                checked.report.contains("`type(N)` = `str`"),
                "{}",
                checked.report
            );
        }
    }
}

/// GEN-3b.5, GEN-7b, GEN-7c: a contradiction between parameters that the
/// call does not use refuses no call that another stated fact proves. A
/// condition that rules out the call's own choices still does (#4574).
#[test]
fn a_contradiction_beside_the_call_supplies_no_evidence() {
    for (condition, admitted) in [
        ("U == i64 && U == str && T in {U, f64} && T == f64", true),
        ("U == i64 && U == str && T in {U, f64}", false),
        ("U == i64 && U == str && T in {f64, bool} && T != U", false),
        (
            "U == str && V == i64 && U in {V} && T in {U, f64} && T == f64",
            true,
        ),
        ("U == str && V == i64 && U in {V} && T in {U, f64}", false),
        ("T in {f64} && T != U && U == f64", false),
    ] {
        for (call, code) in [
            ("score(t)", "operator/operator.no_candidate"),
            ("numeric(t)", "constraint/requires.unmet"),
        ] {
            let checked = module(&format!(
                "operator score<X>(x: X) -> i64\n\
                 impl const fn score(x: i64) -> i64 => 1\n\
                 impl const fn score(x: f64) -> i64 => 2\n\
                 const fn numeric<X>(x: X) -> i64 requires X in {{i64, f64}} => 3\n\
                 const fn relay<T, U, V>(t: T, u: U, v: V) -> i64 requires {condition} => {call}\n"
            ));
            let codes: Vec<_> = checked.judging().map(|found| found.code.as_str()).collect();
            let expected: &[&str] = if admitted { &[] } else { &[code] };
            assert_eq!(codes, expected, "{condition}: {call}\n{}", checked.report);
        }
    }
}

/// GEN-3b, GEN-7: the choices of the call's own parameters can prove it
/// where those of a long chain are too many to combine. Where they do not,
/// the report names the limit, not a combination (#4574).
#[test]
fn a_direct_proof_needs_no_combination_of_a_long_chain() {
    // Each parameter is the one before it or an `f64`: V, U0, U1, ..., T.
    let mut names = vec!["V".to_string()];
    names.extend((0..hgl_analyser::INSTANCES.ilog2()).map(|index| format!("U{index}")));
    names.push("T".to_string());
    let links = names
        .windows(2)
        .map(|pair| format!("{} in {{{}, f64}}", pair[1], pair[0]));
    let chain = links.collect::<Vec<_>>().join(" && ");
    for (call, code) in [
        ("score(t)", None),
        ("numeric(t)", None),
        ("single(t)", Some("operator/operator.no_candidate")),
        ("integer(t)", Some("constraint/requires.unmet")),
    ] {
        let checked = module(&format!(
            "operator score<X>(x: X) -> i64\n\
             impl const fn score(x: i64) -> i64 => 1\n\
             impl const fn score(x: f64) -> i64 => 2\n\
             operator single<X>(x: X) -> i64\n\
             impl const fn single(x: i64) -> i64 => 1\n\
             const fn numeric<X>(x: X) -> i64 requires X in {{i64, f64}} => 3\n\
             const fn integer<X>(x: X) -> i64 requires X == i64 => 4\n\
             const fn relay<{}>(t: T) -> i64 requires V in {{i64, f64}} && {chain} => {call}\n",
            names.join(", ")
        ));
        let codes: Vec<_> = checked.judging().map(|found| found.code.as_str()).collect();
        assert_eq!(codes, Vec::from_iter(code), "{call}\n{}", checked.report);
        if code.is_some() {
            assert!(
                checked.report.contains("the analyser's limit"),
                "{call}\n{}",
                checked.report
            );
        }
    }
}

/// GEN-7b, GEN-10h, GEN-13b: the operator reads only the field, and a
/// parameter that its `each` reads can exclude a field type (#2404, #2425).
#[test]
fn a_field_condition_can_exclude_a_type_through_another_parameter() {
    for (parameter, bound, excludes, admitted) in [
        ("N", "type(N) in {i64, f64}", "type(N) == str", true),
        ("N", "type(N) in {i64, f64, str}", "type(N) == str", false),
        ("U", "U in {str}", "F != U", true),
        ("U", "U in {str, f64}", "F != U", false),
    ] {
        let checked = module(&format!(
            "operator shown<T>(value: T) -> i64\n\
             impl const fn shown(value: i64) -> i64 => value\n\
             const fn all_shown<S, {parameter}>(row: S) -> i64\n\
             requires {bound} && each F in field_types(S) {{ F in {{i64, str}} && (F != str || {excludes}) }} {{\n\
                 var total = 0\n\
                 for name, value in row {{ total += shown(value) }}\n\
                 return total\n\
             }}\n"
        ));
        checked.assert_operator_admission(admitted);
    }
}

/// GEN-3b.5, GEN-13b: the known value of N survives a type(N) trial (#2404).
#[test]
fn a_value_equality_still_constrains_a_comparison_under_a_type_bound() {
    for (value, admitted) in [(0, true), (1, false)] {
        let checked = module(&format!(
            "struct P {{ v: i64 }}\n\
             const fn less<T, const N: i64>(a: T, b: T) -> bool\n\
             requires T in {{i64, P}} && N == {value} && type(N) in {{i64, str}} && (T != P || N != 0) => a < b\n"
        ));
        checked.assert_operator_admission(admitted);
    }
}

/// GEN-3b.5, GEN-7b: only surviving options need candidates. If no
/// choice survives, only independent evidence can justify the use (#2404).
#[test]
fn excluded_members_supply_no_evidence() {
    let checked = module(concat!(
        "enum Mode { fast, slow, exact }\n",
        "operator paced(value: i64) -> i64\n",
        "impl const fn paced<const mode: Mode>(value: i64) -> i64 requires mode == .fast => value + 1\n",
        "impl const fn paced<const mode: Mode>(value: i64) -> i64 requires mode == .slow => value + 2\n",
        "const fn trimmed<const M: Mode>(v: i64) -> i64 requires M in {.fast, .slow, .exact} && !(M == .exact) => paced(v, mode: M)\n",
        "const fn empty<const M: Mode>(v: i64) -> i64 requires M in {.fast} && !(M == .fast) => paced(v, mode: M)\n",
        "struct Tag { text: str }\n",
        "const fn none_left<T>(a: T, b: T) -> bool requires T in {Tag} && !(T == Tag) => a < b\n",
        "operator kind<T>(a: T) -> i64\n",
        "impl const fn kind<T>(a: T) -> i64 => 1\n",
        "const fn none_kind<T>(a: T) -> i64 requires T in {Tag} && !(T == Tag) => kind(a)\n",
    ));
    let errors = checked.judged();
    assert_eq!(errors.len(), 2, "{}", checked.report);
    for (error, line) in errors.iter().zip([7, 9]) {
        assert!(error.starts_with(&format!("m.hgl:{line}:")), "{error}");
        assert!(error.contains("operator.no_candidate"), "{error}");
    }
    assert!(
        !checked
            .report
            .contains("which the declaration's `requires` admits")
    );
}

/// GEN-7b, GEN-13b: both uses of N have one type per trial. A bad
/// alternative rejects the declaration even without an instance (#2425).
#[test]
fn a_value_type_membership_checks_every_operator_operand() {
    let checked = module(concat!(
        "const fn numeric<N>() -> bool requires type(N) in {i64, f64} => N < N\n",
        "const fn plus<N>() -> i64 requires type(N) in {i64, str} => N + 1\n",
        "operator same<T>(a: T, b: T) -> bool\n",
        "impl const fn same(a: i64, b: i64) -> bool => true\n",
        "impl const fn same(a: str, b: str) -> bool => true\n",
        "const fn paired<N>() -> bool requires type(N) in {i64, str} => same(N, N)\n",
        "const fn narrowed<N>() -> i64 requires type(N) in {i64, str} && !(type(N) == str) => N + 1\n",
    ));
    assert_eq!(checked.judged().len(), 1, "{}", checked.report);
    assert!(checked.judged()[0].starts_with("m.hgl:3:"));
    assert!(checked.report.contains("operator.no_candidate"));
    assert!(
        checked.report.contains("`type(N)` = `str`"),
        "{}",
        checked.report
    );
}

/// GEN-7b, FN-17: a forwarded function parameter has the same T as its
/// sibling operand. A candidate for just one member is insufficient (#2275).
#[test]
fn a_forwarded_callback_is_specialized_in_each_trial() {
    for implementation in [
        "impl const fn need<T>(f: const fn(T) -> T, a: T) -> T => f(a)",
        "impl const fn need(f: const fn(i64) -> i64, a: i64) -> i64 => f(a)",
    ] {
        let checked = module(&format!(
            "operator need<T>(f: const fn(T) -> T, a: T) -> T\n{implementation}\n\
             const fn relay<T>(f: const fn(T) -> T, a: T) -> T\n\
             requires T in {{i64, f64}} => need(f, a)\n"
        ));
        if implementation.contains("need<T>") {
            assert!(checked.judged().is_empty(), "{}", checked.report);
        } else {
            assert_eq!(checked.judged().len(), 1, "{}", checked.report);
            assert!(
                checked.report.contains("for `T` = `f64`"),
                "{}",
                checked.report
            );
        }
    }
}

/// EXPR-5, EXPR-9, GEN-7e: a fixed public collection gives the literal
/// its reading in the trial and in the selected body (#2228).
#[test]
fn a_listed_call_keeps_the_public_collection_context() {
    for (ty, literal) in [
        ("set<i64>", "[1, 2]"),
        ("set<i64>", "[]"),
        ("list<f64>", "[1, 2]"),
        ("list<i64>", "[]"),
        ("dict<str, i64>", "[]"),
        ("set<i64>", "[true]"),
    ] {
        for form in ["const fn", "fn"] {
            let checked = module(&format!(
                "operator pick<B>(xs: {ty}, b: B) -> i64\n\
                 impl const fn pick(xs: {ty}, b: i64) -> i64 => 1\n\
                 impl const fn pick(xs: {ty}, b: str) -> i64 => 2\n\
                 {form} wrap<T>(t: T) -> i64 requires T in {{i64, str}} => pick({literal}, t)\n\
                 {form} first(t: i64) -> i64 => wrap(t)\n\
                 {form} second(t: str) -> i64 => wrap(t)\n"
            ));
            if literal == "[true]" {
                assert!(
                    checked
                        .judging()
                        .any(|finding| finding.code == "operator/operator.no_candidate"),
                    "{}",
                    checked.report
                );
                continue;
            }
            assert!(
                checked.judged().is_empty(),
                "{ty} {literal}: {}",
                checked.report
            );
            for (caller, member) in [("first", "i64"), ("second", "str")] {
                let instance = instance_called_by(&checked, body(&checked, caller));
                assert_eq!(
                    called(&checked, &instance),
                    [format!("pick({ty}, {member})")]
                );
                let mut readings = Vec::new();
                walk_statements(&instance.statements, &mut |expr| {
                    if let ExprKind::Call {
                        callee: Callee::Candidate { .. },
                        arguments,
                        ..
                    } = &expr.kind
                        && arguments.len() == 2
                    {
                        readings.push(arguments[0].value.ty.to_string());
                    }
                });
                assert_eq!(readings, [ty], "{caller} {literal}");
            }
        }
    }
}

/// GEN-7b: a long prefix of unrelated calls cannot affect the selection
/// replayed for a nested operand, including a failing last trial (#2230).
#[test]
fn repeated_listed_calls_replay_only_their_own_nested_argument() {
    let calls = "    x = pick(x, t)\n".repeat(64);
    for last in ["pick", "limited"] {
        let checked = module(&format!(
            "operator pick<B>(a: i64, b: B) -> i64\n\
             impl const fn pick(a: i64, b: i64) -> i64 => a + b\n\
             impl const fn pick(a: i64, b: str) -> i64 => a\n\
             operator limited<B>(a: i64, b: B) -> i64\n\
             impl const fn limited(a: i64, b: i64) -> i64 => a\n\
             const fn wrap<T>(t: T) -> i64 requires T in {{i64, str}} {{\n\
                 var x: i64 = 0\n{calls}    return {last}(pick(x, t), t)\n}}\n"
        ));
        assert_eq!(
            checked.judged().len(),
            usize::from(last == "limited"),
            "{}",
            checked.report
        );
        if last == "limited" {
            assert!(checked.report.contains("for `T` = `str`"));
        }
    }
}

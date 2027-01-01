//! The sets a `requires` names a type or a constant to be in (GEN-3, GEN-7):
//! how they meet, and what they prove of a call. Part of [`super`].

use super::*;

/// GEN-3, GEN-7 and GEN-17: a name common to two sets keeps its
/// declaration identity when every alternative outside it is disjoint.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn intersecting_open_memberships_establish_a_shared_type() {
    let prefix = concat!(
        "const key: str = \"item\"\n",
        "const other: str = \"other\"\n",
        "const fn require_same<A,B>(a:A,b:B)->i64 requires A == B => 1\n",
        "operator select_same<A,B>(a:A,b:B)->i64\n",
        "impl const fn select_same<X>(a:X,b:X)->i64 => 2\n",
        "const fn relay<T,U,...Ps>(f:const fn(...{Ps})->i64,t:T,u:U,x:Ps[key])->i64\n",
    );
    for (condition, admitted) in [
        ("Ps[key] in {T, f64} && Ps[key] in {T, str}", true),
        ("Ps[key] in {str, T} && Ps[key] in {f64, T}", true),
        (
            "each k in arg_keys(Ps) { Ps[k] in {T, f64} } && Ps[key] in {T, str}",
            true,
        ),
        (
            "Ps[key] in {T, f64, i64} && Ps[key] in {T, i64, str} && Ps[key] in {T, str, f64}",
            true,
        ),
        ("Ps[key] in {T, f64} && Ps[key] in {T, f64}", false),
        ("Ps[key] in {T, f64} && Ps[key] in {U, str}", false),
        ("Ps[key] in {T, str} && Ps[key] in {T, U}", false),
        ("Ps[key] in {T, str} && Ps[other] in {T, f64}", false),
        ("Ps[key] in {T, str} || Ps[key] in {T, f64}", false),
        ("Ps[key] in {T, delta<U>} && Ps[key] in {T, i64}", false),
    ] {
        for (call, code) in [
            (
                "require_same<Ps[key], T>(x, t)",
                "constraint/requires.unmet",
            ),
            ("select_same(x, t)", "operator/operator.no_candidate"),
        ] {
            let checked = module(&format!("{prefix}    requires {condition} => {call}\n"));
            if admitted {
                assert_eq!(checked.summary(), NONE, "{condition}\n{}", checked.report);
            } else {
                assert_eq!(checked.findings.len(), 1, "{condition}\n{}", checked.report);
                assert_eq!(
                    checked.findings[0].code, code,
                    "{condition}\n{}",
                    checked.report
                );
            }
        }
    }
}

/// GEN-3 and GEN-7: T in {U, f64} admits each type of U as well
/// as f64. The proof keeps U and T correlated when the call uses both.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn ordinary_memberships_use_the_domains_of_their_named_alternatives() {
    let prefix = concat!(
        "const fn numeric<V>(x: V) -> i64 requires V in {i64, f64} => 7\n",
        "const fn related<A, B>(x: A, y: B) -> i64 requires A == B || A == f64 => 8\n",
        "const fn equal<A, B>(x: A, y: B) -> i64 requires A == B => 9\n",
        "operator score<X>(x: X) -> i64\n",
        "impl const fn score(x: i64) -> i64 => 1\n",
        "impl const fn score(x: f64) -> i64 => 2\n",
        "const fn relay<T, U, V>(t: T, u: U, v: V) -> i64 requires ",
    );
    for (condition, call, diagnostic) in [
        ("U in {i64, f64} && T in {U, f64}", "numeric(t)", None),
        ("T in {f64, U} && U in {f64, i64}", "score(t)", None),
        ("U in {i64, f64} && T in {U, f64}", "related(t, u)", None),
        (
            "T in {U} && U in {V} && V in {i64, f64}",
            "equal(t, v)",
            None,
        ),
        ("T == i64 && T in {U, f64}", "numeric(u)", None),
        ("T in {U, V} && U in {i64} && V in {f64}", "score(t)", None),
        (
            "T in {U, f64} && V in {f64, i64} && V == U",
            "related(t, v)",
            None,
        ),
        (
            "U in {str, f64} && T in {U, f64}",
            "numeric(t)",
            Some("constraint/requires.unmet"),
        ),
        (
            "T in {U, f64}",
            "score(t)",
            Some("operator/operator.no_candidate"),
        ),
        (
            "V == i64 && T in {U, f64}",
            "numeric(t)",
            Some("constraint/requires.unmet"),
        ),
        (
            "T in {U, f64} && U in {i64, f64}",
            "equal(t, u)",
            Some("constraint/requires.unmet"),
        ),
        (
            "T in {U, str} && U in {i64, f64}",
            "related(t, u)",
            Some("constraint/requires.unmet"),
        ),
        (
            "T in {U, f64} || U in {i64, f64}",
            "score(t)",
            Some("operator/operator.no_candidate"),
        ),
        (
            "U in {T, f64} && T in {U, i64}",
            "numeric(t)",
            Some("constraint/requires.unmet"),
        ),
        (
            "U == i64 && U == str && T in {U, f64}",
            "score(t)",
            Some("operator/operator.no_candidate"),
        ),
        (
            "U == i64 && U == str && T in {U, f64} && T == f64",
            "score(t)",
            None,
        ),
        (
            "T in {U, f64} && U in {V} && V == i64 && U == str",
            "numeric(t)",
            Some("constraint/requires.unmet"),
        ),
        (
            "U == str && V == i64 && U in {V} && T in {U, f64} && T == f64",
            "score(t)",
            None,
        ),
        ("U == i64 && U == str && T == f64", "score(t)", None),
    ] {
        let checked = module(&format!("{prefix}{condition} => {call}\n"));
        if let Some(code) = diagnostic {
            assert_eq!(checked.findings.len(), 1, "{condition}\n{}", checked.report);
            assert_eq!(
                checked.findings[0].code, code,
                "{condition}\n{}",
                checked.report
            );
        } else {
            assert_eq!(checked.summary(), NONE, "{condition}\n{}", checked.report);
        }
    }
}

/// GEN-3, GEN-7: a call uses only the endpoint types of a membership
/// chain. A combination has to extend to a common choice for the middle.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn ordinary_memberships_project_the_omitted_parameters() {
    let declarations = concat!(
        "const fn related<A, B>(x: A, y: B) -> i64 requires A == B || A == f64 => 1\n",
        "const fn relay<T, U, V>(t: T, u: U, v: V) -> i64 requires ",
    );
    for (condition, accepts) in [
        ("V in {i64, f64} && U in {V, f64} && T in {U, f64}", true),
        ("T in {f64, U} && U in {f64, V} && V in {f64, i64}", true),
        // T and V also share a witness if both memberships name U.
        ("U in {i64, f64} && T in {U, f64} && V in {U, i64}", true),
        // Either of these allows the bad pair T = i64, V = f64.
        ("V in {i64, f64} && U in {V, f64} && T in {U, i64}", false),
        ("V in {i64, f64} && U in {i64, f64} && T in {U, f64}", false),
    ] {
        let checked = module(&format!("{declarations}{condition} => related(t, v)\n"));
        if accepts {
            assert_eq!(checked.summary(), NONE, "{condition}\n{}", checked.report);
        } else {
            assert_eq!(checked.findings.len(), 1, "{condition}\n{}", checked.report);
            assert_eq!(checked.findings[0].code, "constraint/requires.unmet");
        }
    }
}

/// GEN-3, GEN-7: a projected proof uses the existing limit. A long set
/// of finite choices outside the call does not consume that budget.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn omitted_membership_trials_respect_the_existing_budget() {
    let middle: Vec<_> = (0..hgl_analyser::INSTANCES.ilog2())
        .map(|i| format!("U{i}"))
        .collect();
    let mut chain = vec!["V in {i64, f64}".to_string()];
    let mut previous = "V";
    for parameter in &middle {
        chain.push(format!("{parameter} in {{{previous}, f64}}"));
        previous = parameter;
    }
    let unrelated = chain.join(" && ").replace('V', "X");
    chain.push(format!("T in {{{previous}, f64}}"));
    let connected = chain.join(" && ");
    let decls = format!(
        "const fn related<A, B>(x: A, y: B) -> i64 requires A == B || A == f64 => 1\n\
         const fn numeric<A>(x: A) -> i64 requires A in {{i64, f64}} => 1\n\
         const fn relay<T, V, X, H, {}>(t: T, v: V) -> i64 requires ",
        middle.join(", ")
    );
    // The direct finite proof suffices without enumerating the whole chain.
    let direct = module(&format!("{decls}{connected} => numeric(t)\n"));
    assert_eq!(direct.summary(), NONE, "{}", direct.report);
    // A genuinely independent chain is absent from the proof of this call.
    let independent = module(&format!(
        "{decls}{unrelated} && V in {{i64, f64}} && H in {{V, f64}} && T in {{H, f64}} => related(t, v)\n"
    ));
    assert_eq!(independent.summary(), NONE, "{}", independent.report);
    // The projected proof needs more assignments than the budget. Never
    // infer success from a truncated enumeration.
    let limited = module(&format!("{decls}{connected} => related(t, v)\n"));
    assert_eq!(limited.findings.len(), 1, "{}", limited.report);
    assert_eq!(limited.findings[0].code, "constraint/requires.unmet");
}

/// GEN-3 and GEN-7: a generic declaration must support each type admitted
/// by all of its conjoined memberships and equalities, in either order.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn ordinary_finite_requirements_intersect() {
    for (condition, accepted) in [
        ("T in {i64, f64} && T in {i64, str}", true),
        ("T in {i64, str} && T in {i64, f64}", true),
        ("T in {str, i64} && T == i64", true),
        ("i64 == T && T in {str, i64}", true),
        ("T in {str, i64} && T in {str, f64}", false),
        ("T == i64 && T == f64", false),
        ("T == f64 && T == i64", false),
    ] {
        let checked = module(&format!(
            "const fn difference<T>(x: T, y: T) -> T requires {condition} => x - y\n"
        ));
        if accepted {
            assert_eq!(checked.summary(), NONE, "{condition}\n{}", checked.report);
        } else {
            assert_eq!(checked.findings.len(), 1, "{condition}\n{}", checked.report);
            assert_eq!(checked.findings[0].code, "operator/operator.no_candidate");
        }
    }
}

/// GEN-3, UNIT-13 and NUM-5: intersect written constant memberships with
/// the same comparison used when the caller supplies its generic value.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn constant_membership_intersections_use_language_equality() {
    let declarations = concat!(
        "const fn zero<const N: f64>(x: i64) -> i64 requires N == 0.0 => x\n",
        "const fn wrap<const M: f64>(x: i64) -> i64",
    );
    for condition in ["M in {0.0} && M in {-0.0}", "M in {-0.0} && M in {0.0}"] {
        let checked = module(&format!(
            "{declarations} requires {condition} => zero<M>(x)\n\
             test signs {{ assert wrap<0.0>(1) == 1\n    assert wrap<-0.0>(2) == 2 }}\n"
        ));
        assert_eq!(checked.summary(), NONE, "{condition}\n{}", checked.report);
    }
    // Though both signs satisfy membership, dividing by each gives a
    // different infinity. A positive-only consumer must reject both orders.
    for condition in ["M in {0.0} && M in {-0.0}", "M in {-0.0} && M in {0.0}"] {
        let checked = module(&format!(
            "const fn positive<const N: f64>(x: i64) -> i64 requires N == 1.0 / 0.0 => x\n\
             const fn wrap<const M: f64>(x: i64) -> i64 requires {condition} => positive<1.0 / M>(x)\n"
        ));
        assert_eq!(checked.findings.len(), 1, "{condition}\n{}", checked.report);
        assert_eq!(checked.findings[0].code, "constraint/requires.unmet");
        assert!(
            checked.report.contains("`M` = `-0.0`"),
            "{}",
            checked.report
        );
    }
    for condition in [
        "M in {0.0} && M in {1.0}",
        "M in {0.0 / 0.0} && M in {0.0 / 0.0}",
    ] {
        let checked = module(&format!(
            "{declarations} requires {condition} => zero<M>(x)\n"
        ));
        assert_eq!(checked.findings.len(), 1, "{condition}\n{}", checked.report);
        assert_eq!(checked.findings[0].code, "constraint/requires.unmet");
        assert!(
            checked.report.contains("no combination satisfies"),
            "{}",
            checked.report
        );
    }
}

/// GEN-3, GEN-7, NUM-5 and UNIT-13: one written zero in a finite
/// membership admits both signed-zero identities, and the body is
/// checked with each of them.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn one_stated_zero_admits_and_checks_both_signed_identities() {
    let declarations = concat!(
        "const fn positive<const N: f64>(x: i64) -> i64 requires N == 1.0 / 0.0 => x\n",
        "const fn zero<const N: f64>(x: i64) -> i64 requires N == 0.0 => x\n",
    );
    // Either written sign admits the other, and 1.0 / -0.0 is not the
    // infinity the callee requires.
    for condition in ["M in {0.0}", "M in {-0.0}"] {
        let checked = module(&format!(
            "{declarations}const fn direct<const M: f64>(x: i64) -> i64 requires {condition} => positive<1.0 / M>(x)\n"
        ));
        assert_eq!(checked.findings.len(), 1, "{condition}\n{}", checked.report);
        assert_eq!(checked.findings[0].code, "constraint/requires.unmet");
        assert!(
            checked.report.contains("`M` = `-0.0`"),
            "{condition}\n{}",
            checked.report
        );
        // A callee that only asks for zero holds for both identities.
        let checked = module(&format!(
            "{declarations}const fn direct<const M: f64>(x: i64) -> i64 requires {condition} => zero<M>(x)\n"
        ));
        assert_eq!(checked.summary(), NONE, "{condition}\n{}", checked.report);
    }
}

/// GEN-3, GEN-7 and GEN-17: carry finite bounds across positive equality
/// chains. A function and an operator can each use the resulting type.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn transitive_ordinary_and_reflected_bounds_prove_calls() {
    let definitions = concat!(
        "const left: str = \"left\"\nconst right: str = \"right\"\n",
        "const fn need_float<X>(x: X) -> X requires X == f64 => x\n",
        "operator pick<X>(x: X) -> X\nimpl const fn pick(x: f64) -> f64 => x\n",
        "const fn proof<T, U, ...P>(f: const fn(...{P}) -> i64, x: T, u: U, y: P[left]) -> f64\n",
    );
    for condition in [
        "T in {f64, i64} && T == U && U == P[left] && U in {str, f64}",
        "U in {str, f64} && P[left] == U && U == T && T in {f64, i64}",
        "T in {f64, i64} && T == P[left] && P[left] == P[right] && P[right] in {str, f64}",
        "P[right] in {str, f64} && P[right] == P[left] && P[left] == T && T in {f64, i64}",
    ] {
        // The wrapper returns a fixed type so its two proof obligations can
        // use different inputs without adding a conversion between them.
        let source = format!(
            "{definitions}    requires {condition} {{\n    let v: T = need_float<T>(x)\n    let w: P[left] = pick(y)\n    return 2.0\n}}\n"
        );
        let checked = module(&source);
        assert_eq!(checked.summary(), NONE, "{condition}\n{}", checked.report);
    }
}

/// GEN-3, GEN-7b, GEN-7c: a set member that names a parameter of the caller
/// is ruled out for a known type that no instance makes it, `list<U>` for an
/// `i64`, and is not told for one that an instance can (#3063).
#[test]
fn a_known_type_is_in_no_set_whose_symbolic_members_it_cannot_be() {
    let cases = [
        // The condition, the types of the two arguments, and whether it holds.
        ("!(A in {B, str})", "i64", "list<U>", true),
        ("!(A in {str, B})", "i64", "list<U>", true),
        ("!(A in {list<B>, str})", "i64", "U", true),
        ("!(A in {B, str})", "list<str>", "list<list<U>>", true),
        ("A in {B, i64}", "i64", "list<U>", true),
        ("!(A in {B, str})", "i64", "U", false),
        ("!(A in {B, str})", "list<i64>", "list<U>", false),
        ("!(A in {B, i64})", "i64", "list<U>", false),
        ("A in {B, str}", "i64", "list<U>", false),
        // GEN-3d, GEN-7b: strip_null(U) can be i64. The outer list
        // still rules out i64, and another alternative can settle the set.
        ("!(A in {strip_null(B), str})", "i64", "U", false),
        ("!(A in {str, list<strip_null(B)>})", "i64", "U", true),
        ("A in {strip_null(B), i64}", "i64", "U", true),
    ];
    for expected in [true, false] {
        let (mut source, mut count) = (String::new(), 0);
        for (index, (asked, a, b, held)) in cases.iter().enumerate() {
            if *held == expected {
                count += 1;
                source += &format!(
                    "operator keep{index}<A, B>(a: A, b: B) -> i64\n\
                     impl const fn keep{index}<A, B>(a: A, b: B) -> i64 requires {asked} => 1\n\
                     const fn outer{index}<U>(n: {a}, xs: {b}) -> i64 => keep{index}(n, xs)\n"
                );
            }
        }
        let checked = module(&source);
        let refused = if expected { 0 } else { count };
        assert_eq!(checked.findings.len(), refused, "{}", checked.report);
        for finding in &checked.findings {
            assert_eq!(finding.code, "operator/operator.no_candidate");
            assert_eq!(finding.rule, "GEN-5");
        }
    }
}

/// GEN-3, GEN-7c: a member that is the caller's own type parameter is not
/// told, and leaves the others to settle the set, in either order.
#[test]
fn a_set_membership_holds_by_a_member_after_an_unknown_one() {
    let call = |condition: &str| {
        format!(
            "const fn inner<A, B>(a: A, b: B) -> i64 requires {condition} => 1\n\
             const fn outer<U>(x: U) -> i64 => inner(1, x)\n"
        )
    };
    assert_body_calls(&[
        (call("A in {B, i64}"), true),
        (call("A in {i64, B}"), true),
        (call("A == B || A == i64"), true),
        (call("A in {f64, B}"), false),
        (call("A in {B, f64}"), false),
        (call("!(A in {B, f64})"), false),
        (
            "const fn inner<const A: i64, const B: i64>() -> i64 requires A in {B, 1} => 1\n\
             const fn outer<const U: i64>() -> i64 => inner<1, U>()\n"
                .to_string(),
            true,
        ),
    ]);
}

/// GEN-3d, GEN-7c: a caller supplies U even where only its instances
/// resolve strip_null(U). Each type the caller admits must work (#3180).
#[test]
fn a_strip_null_alternative_depends_on_the_callers_types() {
    let call = |asked: &str, stated: &str| {
        format!(
            "const fn inner<A, B>(a: A, b: B) -> i64 requires {asked} => 1\n\
             const fn outer<U>(n: i64, x: U) -> i64 {stated} => inner(n, x)\n"
        )
    };
    let positive = "A in {strip_null(B), str}";
    let negative = "!(A in {str, strip_null(B)})";
    assert_body_calls(&[
        (call(positive, "requires U in {i64, i64?}"), true),
        (call(negative, ""), false),
        (call(positive, "requires U in {i64, bool}"), false),
        (call(negative, "requires U in {str, bool?}"), true),
    ]);
}

/// GEN-7c: a call is judged for what the caller's whole `requires` admits,
/// not for a member another conjunct excludes.
#[test]
fn an_excluded_member_is_not_tried() {
    let relay = |inner: &str, outer: &str| {
        format!(
            "const fn inner<T>(x: T) -> i64 requires {inner} => 1\n\
             const fn outer<T>(x: T) -> i64 requires {outer} => inner(x)\n"
        )
    };
    assert_body_calls(&[
        (relay("T == f64", "!T in {i64} && T in {i64, f64}"), true),
        (
            relay("T in {i64, f64}", "T in {i64, f64, str} && T != str"),
            true,
        ),
        (relay("T in {i64, f64}", "T in {i64, f64, str}"), false),
        (relay("T == f64", "T in {i64, f64, str} && T != str"), false),
        (
            "enum M { a, b, c }\n\
             const fn inner<const m: M>(x: i64) -> i64 requires m == .a || m == .b => 1\n\
             const fn outer<const m: M>(x: i64) -> i64 \
             requires m in {.a, .b, .c} && m != .c => inner<m>(x)\n"
                .to_string(),
            true,
        ),
    ]);
    let empty = module(&relay("T == str", "T in {i64} && T != i64"));
    assert!(
        empty
            .report
            .contains("no combination satisfies the stated finite requirements"),
        "{}",
        empty.report
    );
}

fn inferred(source: &str) {
    let checked = module(source);
    assert_eq!(checked.summary(), NONE, "{source}\n{}", checked.report);
}

fn unresolved(source: &str) -> String {
    let checked = module(source);
    assert!(
        checked
            .findings
            .iter()
            .any(|f| f.code == "type/generic.unresolved"),
        "{source}\n{}",
        checked.report
    );
    checked.report
}

/// Proposed GEN-34.1–4, GEN-10b. The unannotated local forces the
/// choice before the return checks it. A place can still ask for the whole.
#[test]
fn membership_prefers_the_pair_element_for_functions_and_candidates() {
    for set in ["P, list<P, 2>", "list<P, 2>, P", "list<P, 2>"] {
        for prefix in [
            "const fn",
            "fn",
            "operator ap<A, P>(a: A) -> list<P>\nimpl const fn",
        ] {
            let phase = if prefix == "fn" { "fn" } else { "const fn" };
            inferred(&format!(
                "{prefix} ap<A, P>(a: A) -> list<P> requires A in {{{set}}} => []\n\
                 {phase} use_pair(pair: list<i64, 2>) -> list<i64> {{\n    let made = ap(pair)\n    return made\n}}\n"
            ));
        }
    }
    inferred(
        "const fn ap<A, P>(a: A) -> list<P> requires A in {P, list<P, 2>} => []\n\
              const fn scalar() -> list<i64> {\n    let made = ap(1)\n    return made\n}\n\
              const fn keep(pair: list<i64, 2>) -> list<list<i64, 2>> => ap(pair)\n",
    );
    for mode in ["each", "any"] {
        inferred(&format!(
            "const fn ap<...As, P>(a: ...As) -> list<P> requires {mode} T in types(As) {{ T in {{list<P, 2>, P}} }} => []\n\
             const fn t(x: list<i64, 2>) -> list<i64> {{\n    let made = ap(x)\n    return made\n}}\n"
        ));
    }
}

/// GEN-3c.2, proposed GEN-34.1. Only positive conjuncts supply types.
#[test]
fn membership_under_negation_or_disjunction_only_tests() {
    for guard in [
        "!(A in {P, list<P, 2>})",
        "A in {P, list<P, 2>} || A == i64",
    ] {
        unresolved(&format!(
            "const fn ap<A, P>(a: A) -> list<P> requires {guard} => []\n\
             const fn t(x: list<i64, 2>) -> i64 {{\n    let made = ap(x)\n    return 1\n}}\n"
        ));
    }
}

/// GEN-3c.1, GEN-7a. The caller knows its own parameter and can
/// supply the list shape through a stated equality in either direction.
#[test]
fn caller_types_are_known_to_equality_inference() {
    for (parameters, input, guard, result) in [
        ("V", "list<V>", "", "V"),
        ("V, W", "V", "requires V == list<W>", "W"),
        ("V, W", "V", "requires list<W> == V", "W"),
    ] {
        inferred(&format!(
            "const fn c<S, U>(x: S) -> list<U> requires S == list<U> => []\n\
             const fn g<{parameters}>(x: {input}) -> list<{result}> {guard} {{\n    let made = c(x)\n    return made\n}}\n\
             const fn t(x: list<i64>) -> list<i64> => g(x)\n"
        ));
    }
    unresolved(
        "const fn c<S, U>(x: S) -> list<U> requires S == list<U> => []\n\
                const fn g<V>(x: V) -> i64 {\n    let made = c(x)\n    return 1\n}\n",
    );
}

/// Proposed GEN-34.8, GEN-7. The best choice must hold throughout
/// the caller's domain, including all possible sizes of a list.
#[test]
fn a_caller_can_exclude_the_more_specific_alternative() {
    let c = "const fn c<S, P>(x: S) -> list<P> requires S in {P, list<P, 2>} => []\n";
    inferred(&format!(
        "{c}\
        const fn g<V>(x: V) -> list<V> requires V in {{i64, f64}} {{\n    let made = c(x)\n    return made\n}}\n\
        const fn pair<V>(x: list<V, 2>) -> list<V> {{\n    let made = c(x)\n    return made\n}}\n\
        const fn explicit<V>(x: V) -> list<V> => c<V, V>(x)\n\
        const fn t() -> list<i64> => g(1)\n"
    ));
    for params in ["<V>(x: V)", "<V, const N: i64>(x: list<V, N>)"] {
        let report = unresolved(&format!(
            "{c}const fn g{params} -> i64 {{\n    let made = c(x)\n    return 1\n}}\n"
        ));
        assert!(report.contains("list<P, 2>"), "{report}");
    }
}

/// Proposed GEN-34.5, GEN-3c. A membership supplies the element,
/// never the size. An equality can then supply the size.
#[test]
fn a_size_is_not_a_second_open_type() {
    let ap = "const fn ap<A, P, const N: i64>(a: A) -> list<P> requires A in {P, list<P, N>}";
    let call =
        "const fn t(x: list<i64, 2>) -> list<i64> {\n    let made = ap(x)\n    return made\n}\n";
    let report = unresolved(&format!("{ap} => []\n{call}"));
    assert!(report.contains("leaves `N` unresolved"), "{report}");
    assert!(
        !report.contains("do not determine a unique type"),
        "{report}"
    );
    inferred(&format!("{ap} && A == list<P, N> => []\n{call}"));
    // GEN-35, MAP-2. Core's reflected callback still supplies its sizes.
    inferred(
        "fn t(prices: list<i64, 2>, costs: list<i64, 2>) -> list<i64, 2> {\n    let made = map(add_, prices, costs)\n    return made\n}\n",
    );
}

/// Proposed GEN-34.5–7. A possible two-type alternative waits. An
/// impossible one cannot delay either of the two list choices.
#[test]
fn only_possible_dictionary_alternatives_delay_inference() {
    inferred(
        "const fn ap<A, B, P, Q>(a: A, b: B) -> list<tuple<P, Q>>\n    requires A in {list<P, 2>, dict<P, Q>} && B in {list<Q, 2>, dict<Q, P>} => []\n\
              const fn t(x: list<i64, 2>, y: list<str, 2>) -> list<tuple<i64, str>> {\n    let made = ap(x, y)\n    return made\n}\n",
    );
    let ap = "const fn ap<A, P, Q>(a: A) -> list<P> requires";
    let call =
        "const fn t(x: dict<i64, str>) -> list<i64> {\n    let made = ap(x)\n    return made\n}\n";
    for set in ["dict<P, Q>", "P, dict<P, Q>"] {
        let membership = format!("A in {{{set}}}");
        unresolved(&format!("{ap} {membership} => []\n{call}"));
        for condition in [
            format!("{membership} && Q == str"),
            format!("Q == str && {membership}"),
        ] {
            inferred(&format!("{ap} {condition} => []\n{call}"));
        }
    }
    for order in ["dict<P, str>, dict<i64, P>", "dict<i64, P>, dict<P, str>"] {
        let report = unresolved(&format!(
            "const fn ap<A, P>(a: A) -> list<P> requires A in {{{order}}} => []\n{call}"
        ));
        assert!(
            report.contains("dict<P, str>") && report.contains("dict<i64, P>"),
            "{report}"
        );
        let checked = module(&format!(
            "operator ap<A, P>(a: A) -> list<P>\n\
             impl const fn ap<A, P>(a: A) -> list<P> requires A in {{{order}}} => []\n{call}"
        ));
        assert!(
            checked
                .findings
                .iter()
                .any(|f| f.code == "operator/operator.no_candidate"),
            "{}",
            checked.report
        );
    }
}

/// Proposed GEN-34.3–6, GEN-3c.3. Only the whole pair survives the
/// shared filter, whichever slot or membership is written first.
#[test]
fn connected_choices_are_checked_before_committing_either_type() {
    for slots in ["P, Q", "Q, P"] {
        for terms in [
            "A in {P, list<P, 2>} && B in {Q}",
            "B in {Q} && A in {P, list<P, 2>}",
        ] {
            inferred(&format!(
                "const fn ap<A, B, {slots}>(a: A, b: B) -> list<tuple<P, Q>> requires {terms} && !(P == Q) => []\n\
                 const fn t(pair: list<i64, 2>) -> list<tuple<list<i64, 2>, i64>> {{\n    let made = ap(pair, 1)\n    return made\n}}\n"
            ));
        }
    }
}

/// GEN-3c.3, proposed GEN-34.3–4: the second membership cannot offer
/// Q until P is known. Its filter forces the first to take the whole.
#[test]
fn a_newly_enabled_membership_can_rule_out_an_earlier_choice() {
    for guard in [
        "A in {P, list<P, 2>} && P in {Q} && !(Q == i64)",
        "!(Q == i64) && P in {Q} && A in {list<P, 2>, P}",
    ] {
        inferred(&format!(
            "const fn ap<A, P, Q>(a: A) -> list<tuple<P, Q>> requires {guard} => []\n\
             const fn t(pair: list<i64, 2>) -> list<tuple<list<i64, 2>, list<i64, 2>>> {{\n    let made = ap(pair)\n    return made\n}}\n"
        ));
    }
}

/// Proposed GEN-34.5: the concrete alternative satisfies the first
/// membership without deciding the type the other membership supplies.
#[test]
fn a_matching_concrete_member_leaves_the_binding_to_a_sibling() {
    for guard in ["A in {i64, P} && B in {P}", "B in {P} && A in {P, i64}"] {
        inferred(&format!(
            "const fn ap<A, B, P>(a: A, b: B) -> list<P> requires {guard} => []\n\
             const fn t() -> list<str> {{\n    let made = ap(1, \"x\")\n    return made\n}}\n"
        ));
    }
}

/// GEN-3c.1, GEN-7a, GEN-7c: use a nested equality only when the pattern
/// needs it. A direct match still supplies the caller's own V.
#[test]
fn caller_equalities_can_supply_a_nested_list_shape() {
    for (pattern, result) in [("list<list<U>>", "W"), ("list<U>", "V")] {
        inferred(&format!(
            "const fn c<S, U>(x: S) -> list<U> requires S == {pattern} => []\n\
             const fn g<V, W>(x: list<V>) -> list<{result}> requires V == list<W> {{\n    let made = c(x)\n    return made\n}}\n"
        ));
    }
    unresolved(
        "const fn c<S, U>(x: S) -> list<U> requires S == list<list<U>> => []\n\
                const fn g<V>(x: list<V>) -> i64 {\n    let made = c(x)\n    return 1\n}\n",
    );
}

/// `ap`, whose `any` takes U from the first argument that `body` fits, and a
/// generic `g` that calls it with `arguments` and keeps the result.
fn first_fitting(body: &str, generics: &str, inputs: &str, call: &str, guard: &str) -> String {
    format!(
        "const fn ap<...As, U>(a: ...As) -> list<U> requires any T in types(As) {{ {body} }} => []\n\
         const fn g<{generics}>({inputs}) -> list<str> {guard} {{\n    let made = {call}\n    return made\n}}\n"
    )
}

/// GEN-10b.1–2, GEN-7a: V can be a list in an instance, and would then come
/// first. What a later argument offers does not decide U (#2484).
#[test]
fn an_any_does_not_pass_over_the_callers_own_type() {
    for (body, later) in [
        ("T == list<U>", "list<str>"),
        ("list<U> == T", "list<str>"),
        ("T in {list<U, 2>, U}", "str"),
        ("T in {list<U, 2>, set<U>}", "set<str>"),
        ("T in {dict<U, i64>, list<U>}", "list<str>"),
    ] {
        let inputs = format!("x: V, y: {later}");
        unresolved(&first_fitting(body, "V", &inputs, "ap(x, y)", ""));
        // The first argument is known to fit, so V is never reached.
        inferred(&first_fitting(body, "V", &inputs, "ap(y, x)", ""));
    }
    // A size that only an instance has is in doubt as a type is.
    unresolved(&first_fitting(
        "T == list<U, 2>",
        "const n: i64",
        "x: list<i64, n>, y: list<str, 2>",
        "ap(x, y)",
        "",
    ));
}

/// GEN-10b.1–2: the same call outside a generic body takes U from the first
/// list, and `g` takes what the call writes (GEN-10b.4, #2484).
#[test]
fn a_call_with_known_or_written_types_is_not_in_doubt() {
    let source = first_fitting("T == list<U>", "V", "x: V, y: list<str>", "[\"a\"]", "");
    inferred(&format!(
        "{source}const fn direct(x: list<i64>, y: list<str>) -> list<i64> {{\n    let made = ap(x, y)\n    return made\n}}\n"
    ));
    // GEN-10: the pack takes every type argument after U.
    inferred(
        "const fn ap<U, ...As>(a: ...As) -> list<U> requires any T in types(As) { T == list<U> } => []\n\
         const fn g<V>(x: V, y: list<str>) -> list<str> {\n    let made = ap<str, V, list<str>>(x, y)\n    return made\n}\n",
    );
}

/// GEN-10b.1–2, GEN-7a: an element that fits in no instance is passed over:
/// by its shape, as V is no type that holds a V, or by what the caller states.
#[test]
fn an_any_passes_over_what_no_instance_makes_fit() {
    for (body, generics, inputs, guard) in [
        (
            "T == dict<str, U>",
            "V",
            "x: list<V, 2>, y: dict<str, str>",
            "",
        ),
        (
            "T == list<U>",
            "V",
            "x: V, y: list<str>",
            "requires V in {i64, f64}",
        ),
        (
            "T == list<U>",
            "V",
            "x: V, y: list<str>",
            "requires V == i64",
        ),
        (
            "T in {list<U>, set<U>}",
            "V",
            "x: V, y: set<str>",
            "requires V in {i64, f64}",
        ),
        // Where the tuple fits it gives the same U as the later one.
        (
            "T == tuple<list<i64>, U>",
            "V",
            "x: tuple<V, str>, y: tuple<list<i64>, str>",
            "",
        ),
        // So does each type that the caller lists, or it cannot fit.
        (
            "T == list<U>",
            "V",
            "x: V, y: list<str>",
            "requires V in {i64, list<str>}",
        ),
        (
            "T == list<U>",
            "V",
            "x: V, y: list<str>",
            "requires V in struct",
        ),
        (
            "T == tuple<list<i64>, U>",
            "V",
            "x: tuple<V, i64>, y: tuple<list<i64>, str>",
            "requires V in struct || V in enum",
        ),
    ] {
        inferred(&first_fitting(body, generics, inputs, "ap(x, y)", guard));
    }
    // One listed type that gives another U leaves it open, and so does a
    // category that the pattern can be of.
    unresolved(&first_fitting(
        "T == list<U>",
        "V",
        "x: V, y: list<str>",
        "ap(x, y)",
        "requires V in {list<i64>, list<str>}",
    ));
    unresolved(&format!(
        "struct Box<T> {{\n    item: T\n}}\n{}",
        first_fitting(
            "T == Box<U>",
            "V",
            "x: V, y: Box<str>",
            "ap(x, y)",
            "requires V in struct",
        )
    ));
    inferred(
        "const fn ap<W, U, ...As>(w: W, a: ...As) -> list<U> requires any T in types(As) { T == dict<U, W> } => []\n\
         const fn g<V>(x: V, y: dict<str, V>) -> list<str> {\n    let made = ap(x, x, y)\n    return made\n}\n",
    );
}

/// GEN-3c.3, GEN-10b: another conjunct excludes what the first tuple would
/// give in any instance, so the later one decides U (#2484).
#[test]
fn a_sibling_conjunct_rules_out_what_an_instance_would_offer() {
    let source = |condition: &str, first: &str| {
        format!(
            "const fn ap<...As, U>(a: ...As) -> list<U> requires any T in types(As) {{ T == tuple<list<i64>, U> }}{condition} => []\n\
             const fn g<V>(x: tuple<V, {first}>, y: tuple<list<i64>, str>) -> list<str> {{\n    let made = ap(x, y)\n    return made\n}}\n"
        )
    };
    inferred(&source(" && !(U == i64)", "i64"));
    unresolved(&source(" && !(U == i64)", "f64"));
    unresolved(&source("", "i64"));
}

/// GEN-3c.3, GEN-10b: V in `list<U>` names no U, but another conjunct lists
/// what U may be, and leaves only what the later list gives (#2484).
#[test]
fn a_sibling_that_lists_one_type_decides_beside_the_callers_own() {
    let source = |sibling: &str| {
        format!(
            "const fn ap<...As, U>(a: ...As) -> list<U> requires any T in types(As) {{ T == list<U> }} && {sibling} => []\n\
             const fn g<V>(x: V, y: list<str>) -> list<str> {{\n    let made = ap(x, y)\n    return made\n}}\n"
        )
    };
    for sibling in [
        "U in {str}",
        "U in {str, i64} && !(U == i64)",
        "U in {str, i64} && U in {f64, str}",
    ] {
        inferred(&source(sibling));
    }
    for sibling in ["U in {str, i64}", "!(U == i64)"] {
        unresolved(&source(sibling));
    }
    let size = |sizes: &str| {
        format!(
            "const fn size<...As, const n: i64>(a: ...As) -> i64 requires any T in types(As) {{ T == list<i64, n> }} && n in {{{sizes}}} => n\n\
             const fn g<V>(x: V, y: list<i64, 2>) -> i64 => size(x, y)\n"
        )
    };
    inferred(&size("2"));
    unresolved(&size("2, 3"));
    // GEN-13, UNIT-13: V can be Z<-0.0>, which `k in {0.0}` admits as well.
    let signed = |written: &str| {
        format!(
            "struct Z<const k: f64> {{\n    v: i64\n}}\n\
             const fn ap<...As, const k: f64>(a: ...As) -> f64 requires any T in types(As) {{ T == Z<k> }} && k in {{{written}}} => k\n\
             const fn g<V>(x: V, y: Z<{written}>) -> f64 => ap(x, y)\n"
        )
    };
    unresolved(&signed("0.0"));
    unresolved(&signed("-0.0"));
    inferred(&signed("1.0"));
}

/// GEN-10a, GEN-7c: a pack that the caller passes on may be empty, and then
/// no element satisfies the `any`, whatever the caller equates. An entry
/// that the call fixes beside it has its type and its key (GEN-17, #2484).
#[test]
fn a_stated_equality_needs_an_element_of_a_forwarded_pack() {
    let source = |view: &str, bounds: &str, entries: &str| {
        format!(
            "const fn need<A, B, ...Ts>(a: A, b: B, x: tuple<...Ts>) -> i64 requires any e in {view}(Ts) {{ A == list<B> }} => 1\n\
             const fn relay<V, W, ...Us{bounds}>(v: V, w: W, x: tuple<{entries}>) -> i64 requires V == list<W> => need(v, w, x)\n"
        )
    };
    for view in ["types", "arg_keys"] {
        for bounds in ["", "{0:3}"] {
            let checked = module(&source(view, bounds, "...Us"));
            assert!(
                (checked.findings.iter()).any(|f| f.code == "constraint/requires.unmet"),
                "{view} {bounds}\n{}",
                checked.report
            );
        }
        inferred(&source(view, "{1:*}", "...Us"));
        inferred(&source(view, "", "i64, ...Us"));
        inferred(&source(view, "", "...Us, i64"));
    }
}

/// GEN-10a: the proof by a stated equality does not walk every combination
/// of nested `any`s, here ten to the eighth (#2484).
#[test]
fn nested_anys_are_not_walked_for_a_stated_equality() {
    let open: String = (0..8)
        .map(|at| format!("any T{at} in types(As) {{ "))
        .collect();
    let close = " }".repeat(8);
    let args = ["v"; 10].join(", ");
    inferred(&format!(
        "const fn need<P, ...As>(p: P, a: ...As) -> i64 requires {open}P == i64{close} => 1\n\
         const fn relay<V, W>(v: V, w: W) -> i64 requires V == list<W> => need(1, {args})\n"
    ));
}

/// GEN-10b.1–2, GEN-7a: a list shape that the caller states for V fits, and
/// so V comes first and gives W, never the later i64, which would not be the
/// result of `g`. The whole `requires` holds by the same equality (#2484).
#[test]
fn an_any_takes_the_shape_the_caller_states() {
    for body in ["T == list<U>", "T in {list<U>, set<U>}"] {
        for (generics, result, guard) in [
            ("V, W", "W", "V == list<W>"),
            ("V", "str", "V == list<str>"),
            ("V", "str", "V in {list<str>}"),
        ] {
            inferred(&format!(
                "const fn ap<...As, U>(a: ...As) -> list<U> requires any T in types(As) {{ {body} }} => []\n\
                 const fn g<{generics}>(x: V, y: list<i64>) -> list<{result}> requires {guard} {{\n    let made = ap(x, y)\n    return made\n}}\n"
            ));
        }
    }
}

/// GEN-2d.2, GEN-10b: a default does not stand in for the size that an
/// instance of the caller would take from V (#2484).
#[test]
fn a_default_does_not_hide_a_witness_in_doubt() {
    unresolved(
        "const fn size<...As, const n: i64 = 2>(a: ...As) -> i64 requires any T in types(As) { T == list<i64, n> } => n\n\
         const fn g<V>(x: V, y: list<i64, 2>) -> i64 => size(x, y)\n",
    );
}

/// MAP-2, GEN-10b: core's `map` takes an argument of the caller's own type
/// whole, before the collection it splits as after it (#2484).
#[test]
fn map_takes_an_argument_of_the_callers_type_in_either_place() {
    for (split, result) in [
        ("dict<str, i64>", "dict<str, i64>"),
        ("list<i64>", "list<i64>"),
        ("list<i64, 2>", "list<i64, 2>"),
    ] {
        for (parameters, arguments) in [("n: i64, v: V", "xs, v"), ("v: V, n: i64", "v, xs")] {
            inferred(&format!(
                "fn beside<V>({parameters}) -> i64 => n\n\
                 fn g<V>(v: V, xs: {split}) -> {result} => map(beside<V>, {arguments})\n"
            ));
        }
    }
    // A set is split for its member type, and V may be a set too: the call is
    // refused until the caller says it is none, wherever V stands.
    let cases: [(&str, &[&str]); 2] = [
        ("", &["operator/operator.no_candidate"]),
        ("requires V in {i64, f64}", &[]),
    ];
    for (guard, expected) in cases {
        let [after, before] = [("k: str, v: V", "ks, v"), ("v: V, k: str", "v, ks")].map(
            |(parameters, arguments)| {
                let checked = module(&format!(
                    "fn beside<V>({parameters}) -> str => k\n\
                     fn g<V>(v: V, ks: set<str>) -> dict<str, str> {guard} => map(beside<V>, {arguments})\n"
                ));
                (checked.findings.iter())
                    .map(|finding| finding.code.as_str().to_owned())
                    .collect::<Vec<_>>()
            },
        );
        assert_eq!(after, expected, "{guard}");
        assert_eq!(before, expected, "{guard}");
    }
}

/// Proposed GEN-34.6–7: two equally good shapes per entry give one
/// binding for the entire pack. Enumerating all paths exhausts the limit.
#[test]
fn identical_dictionary_bindings_share_one_pack_trial() {
    let args = ["x"; 16].join(", ");
    inferred(&format!(
        "const fn ap<...As, P>(xs: ...As) -> list<P>\n    requires each T in types(As) {{ T in {{dict<P, i64>, dict<i64, P>}} }} => []\n\
         const fn t(x: dict<i64, i64>) -> list<i64> {{\n    let made = ap({args})\n    return made\n}}\n"
    ));
}

/// Proposed GEN-34.6–7: dict<Q, Q> loses to dict<Q, i64> for the
/// same binding. The remaining two best alternatives tie.
#[test]
fn a_weaker_dictionary_pattern_cannot_break_a_tie() {
    for alternatives in [
        "dict<P, i64>, dict<Q, i64>, dict<Q, Q>",
        "dict<Q, Q>, dict<Q, i64>, dict<P, i64>",
    ] {
        for guard in [
            format!("A in {{{alternatives}}} && B in {{P, Q}}"),
            format!("B in {{Q, P}} && A in {{{alternatives}}}"),
        ] {
            unresolved(&format!(
                "const fn ap<A, B, P, Q>(a: A, b: B) -> list<tuple<P, Q>> requires {guard} => []\n\
                 const fn t(x: dict<i64, i64>) -> i64 {{\n    let made = ap(x, \"x\")\n    return 1\n}}\n"
            ));
        }
    }
}

/// Proposed GEN-34.3–5: confirming P and matching i64 leave the same
/// state. Charging both at every entry would exceed the witness limit.
#[test]
fn a_fixed_type_and_a_concrete_pack_match_share_one_trial() {
    let args = ["x"; 17].join(", ");
    for guard in [
        "B in {P} && each T in types(As) { T in {i64, P} }",
        "each T in types(As) { T in {P, i64} } && B in {P}",
    ] {
        inferred(&format!(
            "const fn ap<B, P, ...As>(b: B, xs: ...As) -> list<P> requires {guard} => []\n\
             const fn t(x: i64) -> list<i64> {{\n    let made = ap(x, {args})\n    return made\n}}\n"
        ));
    }
}

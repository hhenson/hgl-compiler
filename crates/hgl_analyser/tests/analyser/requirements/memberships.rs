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

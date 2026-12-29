//! The analyser against the rules on named operator requirements: what
//! a declaration requires of its generic parameters is callable in its
//! body, and is tested where a call selects it. Each test cites its
//! rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{Checked, body, check, locals, module, selected_in_instances};
use hgl_analyser::Detail;
use hgl_analyser::hir::{
    Answer, BinaryOperator, Body, Callee, Expr, ExprKind, Stmt, ValueCategory,
};

/// No lines.
const NONE: [&str; 0] = [];

/// GEN-7e, GEN-16d: the fallback justifies the more specific candidate.
/// Keep both selections when recording the evidence for the caller.
#[test]
fn a_stated_requirement_keeps_the_candidate_justified_by_a_fallback() {
    let fallback = "impl const fn p<A, B>(a: A, b: B) -> i64 => 1\n";
    let specific = "impl const fn p<B>(a: i64, b: B) -> i64 requires p(i64, B) -> i64 => 2\n";
    for (candidates, first) in [
        ([fallback, specific], "i64"),
        ([specific, fallback], "i64"),
        ([fallback, specific], "_"),
    ] {
        let checked = module(&format!(
            "operator p<A, B>(a: A, b: B) -> i64\n{}\
             const fn via<A, B>(a: A, b: B) -> i64 requires p(A, B) -> i64 => p(a, b)\n\
             fn wired<A, B>(a: A, b: B) -> i64 requires p(A, B) -> i64 => p(a, b)\n\
             const fn value() -> i64 => via(1, \"x\")\n\
             const fn immediate() -> i64 => p(1, \"x\")\n\
             fn graph(a: i64, b: str) -> i64 => wired(a, b)\n\
             instantiate p<{first}, str>\n\
             test direct {{ assert p(1, \"x\") == 2 }}\n\
             test forwarded {{ assert via(1, \"x\") == 2 }}\n",
            candidates.concat()
        ));
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
        assert_eq!(answers(&checked, "value"), ["p(i64, B) [p(A, B)]"]);
        assert_eq!(answers(&checked, "immediate"), ["p(A, B)"]);
        let instantiated: Vec<_> = checked.modules()[0]
            .instantiation_requests
            .iter()
            .flat_map(|request| &request.requirements)
            .map(|one| answer(&checked, one))
            .collect();
        assert_eq!(instantiated, ["p(A, B)"]);
        assert_eq!(answers(&checked, "graph"), ["p(i64, B) [p(A, B)]"]);
    }
}

/// GEN-16d: a candidate's guard can itself need recursive evidence.
#[test]
fn another_operators_guard_keeps_the_more_specific_answer() {
    let checked = module(concat!(
        "operator only<T>(v: T) -> i64\n",
        "impl const fn only<T>(v: T?) -> i64 => 1\n",
        "impl const fn only<T>(v: T) -> i64 requires only(T) -> i64 => 2\n",
        "operator pick<T>(v: T) -> i64\n",
        "impl const fn pick<T>(v: T) -> i64 requires only(T) -> i64 => only(v)\n",
        "const fn chosen() -> i64 => pick(1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(answers(&checked, "chosen"), ["only(T) [only(T?)]"]);
}

/// GEN-16d, GEN-7e: the repeat can pass through another operator.
#[test]
fn a_mutual_requirement_records_the_remaining_answer() {
    let checked = module(concat!(
        "operator same<T>(l: T, r: T) -> str\n",
        "operator differ<T>(l: T, r: T) -> str\n",
        "impl const fn same<T>(l: T, r: T) -> str => \"base\"\n",
        "impl const fn same<T>(l: list<T>, r: list<T>) -> str\n",
        "    requires differ(list<T>, list<T>) -> str => \"list\"\n",
        "impl const fn differ<T>(l: T, r: T) -> str requires same(T, T) -> str => \"d\"\n",
        "const fn shown<T>(v: T) -> str requires same(T, T) -> str => same(v, v)\n",
        "const fn use_list(v: list<i64>) -> str => shown(v)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(
        answers(&checked, "use_list"),
        ["same(list<T>, list<T>) [differ(T, T) [same(T, T)]]"]
    );
}

/// GEN-16f, GEN-24: counting the candidate that needed the repeat
/// exposes a tie, including when the operator is called directly.
#[test]
fn a_repeat_cannot_hide_an_ambiguous_requirement() {
    let checked = module(concat!(
        "operator p<A, B>(a: A, b: B) -> i64\n",
        "impl const fn p<B>(a: i64, b: B) -> i64 => 1\n",
        "impl const fn p<A>(a: A, b: i64) -> i64 requires p(i64, i64) -> i64 => 2\n",
        "const fn via<A, B>(a: A, b: B) -> i64 requires p(A, B) -> i64 => p(a, b)\n",
        "const fn g() -> i64 => via(1, 2)\n",
        "const fn direct() -> i64 => p(1, 2)\n",
        "const fn untied() -> i64 => via(1, \"x\")\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:48 constraint/requires.cycle GEN-16",
            "m.hgl:7:29 constraint/requires.cycle GEN-16",
        ],
        "{}",
        checked.report
    );
}

/// GEN-15b, GEN-16f: the tie is immaterial if the other arm settles
/// the condition, whichever arm is read first.
#[test]
fn an_independent_alternative_settles_a_tied_repeat() {
    let checked = module(concat!(
        "operator p<A, B>(a: A, b: B) -> i64\n",
        "impl const fn p<B>(a: i64, b: B) -> i64 => 1\n",
        "impl const fn p<A>(a: A, b: i64) -> i64 requires p(i64, i64) -> i64 => 2\n",
        "const fn before<A, B>(a: A, b: B) -> i64 requires A == i64 || p(A, B) -> i64 => 0\n",
        "const fn after<A, B>(a: A, b: B) -> i64 requires (p(A, B) -> i64) || A == i64 => 0\n",
        "const fn both() -> i64 => before(1, 2) + after(1, 2)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-15b, GEN-16f: only a necessary repeat turns a tie into a cycle.
/// A resolved strip_null operand denotes the same repeat as the plain type.
#[test]
fn a_tied_guard_depends_on_the_resolved_repeat_in_either_order() {
    for (guard, cycle) in [
        ("(p(i64, i64) -> i64) || A == i64", false),
        ("A == i64 || (p(i64, i64) -> i64)", false),
        ("(p(A, i64) -> i64) || A == str", true),
        ("(p(strip_null(A), i64) -> i64) || A == str", true),
    ] {
        let checked = module(&format!(
            "operator p<A, B>(a: A, b: B) -> i64\n\
             impl const fn p<B>(a: i64, b: B) -> i64 => 1\n\
             impl const fn p<A>(a: A, b: i64) -> i64 requires {guard} => 2\n\
             const fn direct() -> i64 => p(1, 2)\n"
        ));
        let codes: Vec<_> = checked.findings.iter().map(|f| f.code.as_str()).collect();
        let ambiguous = codes.contains(&"operator/operator.ambiguous");
        let cyclic = codes.contains(&"constraint/requires.cycle");
        assert_eq!((ambiguous, cyclic), (!cycle, cycle), "{guard}: {codes:?}");
    }
}

/// OPS-2, GEN-16d: equality of a recursive field is a separate lookup.
#[test]
fn a_part_comparison_does_not_exclude_the_enclosing_candidate() {
    let checked = module(concat!(
        "struct Link {\n    tail: Link? = null\n    v: i64\n}\n",
        "const fn eq_asked<T>(a: T, b: T) -> bool requires eq_(T, T) -> bool => a == b\n",
        "const fn links_asked(a: Link, b: Link) -> bool => eq_asked(a, b)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-13d: a doubled type can exhaust substitution before the depth limit.
#[test]
fn tuple_growth_in_a_requirement_reports_the_instance_limit() {
    let checked = module(concat!(
        "operator grow<T>(v: T) -> i64\n",
        "impl const fn grow<T>(v: T) -> i64 requires grow(tuple<T, T>) -> i64 => 1\n",
        "const fn call_grow() -> i64 => grow(1)\n",
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/generic.instance_limit");
}

/// GEN-16: answers found while probing a public requirement belong to that probe.
#[test]
fn solver_rollback_discards_public_requirement_answers() {
    let checked = module(concat!(
        "operator inner<T>(x: T) -> T\n",
        "impl const fn inner(x: i64) -> i64 => x\n",
        "operator outer<T>(x: T) -> T requires inner(T) -> T\n",
        "impl const fn outer<T>(x: T) -> T => x\n",
        "operator caller<T>(x: T) -> T\n",
        "impl const fn caller<T>(x: T) -> T requires outer(T) -> T => x\n",
        "const fn checked_call() -> i64 => caller(1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-16: a candidate's own requirement must diagnose the negated cycle
/// GEN-16, GEN-24: a requirement tested during a candidate probe that finds no
/// other candidate leaves its cycle report (`requires.cycle`) intact if
/// seen during an earlier, discarded check of its public contract.
#[test]
fn solver_rollback_reports_the_cycle_after_a_public_probe() {
    let checked = module(concat!(
        "operator spin<T>(x: T) -> bool\n",
        "impl const fn spin<T>(x: T) -> bool requires (!spin(T) -> bool) && T == i64 => true\n",
        "operator outer<T>(x: T) -> T requires (spin(T) -> bool) || T == i64\n",
        "impl const fn outer<T>(x: T) -> T requires spin(T) -> bool => x\n",
        "impl const fn outer(x: i64) -> i64 => x\n",
        "operator caller<T>(x: T) -> T\n",
        "impl const fn caller<T>(x: T) -> T requires outer(T) -> T => x\n",
        "const fn rejected() -> i64 => caller(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:9:31 constraint/requires.cycle GEN-16"],
        "{}",
        checked.report
    );
}

/// GEN-16: replay pairs the verdicts of committed tests after a public probe.
#[test]
fn solver_rollback_discards_tentative_replay_verdicts() {
    let checked = module(concat!(
        "operator check_a<T>(x: T) -> bool\n",
        "operator check_b<T>(x: T) -> bool requires check_a(T) -> bool\n",
        "impl const fn check_a<T>(x: T) -> bool requires T == i64 && check_b(T) -> bool => true\n",
        "impl const fn check_b<T>(x: T) -> bool requires T == i64 && check_a(T) -> bool => true\n",
        "const fn check_replay() -> bool => check_a(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:36 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
}

/// ERR-12 and GEN-16: trying a nullable result for a callback's call
/// must leave the enclosing requirement's candidate intact.
#[test]
fn solver_rollback_keeps_the_candidate_during_a_nullable_probe() {
    let checked = module(concat!(
        "operator zero<T>() -> T\n",
        "impl const fn zero() -> i64 => 0\n",
        "operator make<T>() -> T\n",
        "impl const fn make<T>() -> T requires zero() -> T => zero<T>()\n",
        "operator apply<V>(f: const fn(V) -> V, v: V) -> V\n",
        "impl const fn apply<V>(f: const fn(V) -> V, v: V) -> V => f(v)\n",
        "const fn use_it() -> i64 => apply(fn(a: i64) -> i64 => {\n",
        "    let x: i64? = make()\n",
        "    a\n",
        "}, 1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:9:19 type/generic.unresolved GEN-8"],
        "{}",
        checked.report
    );
}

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

/// GEN-7 and GEN-17: the same-type pairs have candidates. Independent
/// reflected keys also admit mixed pairs, for which no candidate exists.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn explicitly_equal_keys_share_one_trial_type() {
    let definitions = concat!(
        "const a: str = \"a\"\nconst b: str = \"b\"\n",
        "operator pair<X, Y>(x: X, y: Y) -> i64\n",
        "impl const fn pair(x: i64, y: i64) -> i64 => 1\n",
        "impl const fn pair(x: f64, y: f64) -> i64 => 2\n",
        "const fn proof<...P>(cb: const fn(...{P}) -> i64, x: P[a], y: P[b]) -> i64\n",
        "    requires P[a] in {i64, f64} && P[b] in {i64, f64}",
    );
    for (condition, accepted) in [
        (" && P[a] == P[b]", true),
        (" && P[b] == P[a]", true),
        (" && (P[a] == P[b] || P[a] == i64)", false),
        ("", false),
    ] {
        let checked = module(&format!("{definitions}{condition} => pair(x, y)\n"));
        if accepted {
            assert_eq!(checked.summary(), NONE, "{condition}\n{}", checked.report);
        } else {
            assert_eq!(checked.findings.len(), 1, "{condition}\n{}", checked.report);
            assert_eq!(checked.findings[0].code, "operator/operator.no_candidate");
        }
    }
}

/// GEN-3, GEN-7 and GEN-17: substituting a finite key value can join
/// two previously separate equality classes. A different possible key
/// still allows independent types for the fixed keys.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_trial_joins_bounds_that_name_the_same_key() {
    let declarations = concat!(
        "const a: str = \"spot\"\nconst b: str = \"rate\"\n",
        "operator pair<X, Y>(x: X, y: Y) -> i64\n",
        "impl const fn pair(x: i64, y: i64) -> i64 => 1\n",
        "impl const fn pair(x: f64, y: f64) -> i64 => 2\n",
        "const fn proof<...P, const k: str>(cb: const fn(...{P}) -> i64, x: P[a], y: P[b]) -> i64\n",
    );
    for (condition, accepted) in [
        (
            "P[a] in {i64, f64} && P[k] == P[b] && P[k] in {i64, f64} && k in {\"spot\"}",
            true,
        ),
        (
            "k in {\"spot\"} && P[k] in {i64, f64} && P[k] == P[b] && P[a] in {i64, f64}",
            true,
        ),
        (
            "P[a] in {i64, f64} && P[k] == P[b] && P[k] in {i64, f64} && k in {\"spot\", \"other\"}",
            false,
        ),
    ] {
        let checked = module(&format!(
            "{declarations}    requires {condition} => pair(x, y)\n"
        ));
        if accepted {
            assert_eq!(checked.summary(), NONE, "{condition}\n{}", checked.report);
        } else {
            assert_eq!(checked.findings.len(), 1, "{condition}\n{}", checked.report);
            assert_eq!(checked.findings[0].code, "operator/operator.no_candidate");
        }
    }
}

/// GEN-3, GEN-7 and GEN-17: a reflected member's stated type can
/// authorize arithmetic. Every alternative must admit it.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_reflected_members_type_proves_arithmetic() {
    let definitions = concat!(
        "const key: str = \"item\"\n",
        "const fn total<...Ps>(f: const fn(...{Ps}) -> i64, ",
        "a: Ps[key], b: Ps[key]) -> Ps[key]\n",
    );
    for condition in [
        "Ps[key] == i64",
        "Ps[key] in {i64, f64}",
        "each k in arg_keys(Ps) { Ps[k] == i64 }",
    ] {
        let checked = module(&format!("{definitions}    requires {condition} => a + b\n"));
        assert_eq!(checked.summary(), NONE, "{condition}\n{}", checked.report);
    }
    for condition in [
        "Ps[key] in {i64, bool}",
        "Ps[key] != str",
        "any k in arg_keys(Ps) { Ps[k] == i64 }",
    ] {
        let checked = module(&format!("{definitions}    requires {condition} => a + b\n"));
        assert_eq!(checked.findings.len(), 1, "{condition}\n{}", checked.report);
        assert_eq!(checked.findings[0].code, "operator/operator.no_candidate");
    }
    let symbolic = module(concat!(
        "const fn total<const key: str, ...Ps>(f: const fn(...{Ps}) -> i64, ",
        "a: Ps[key], b: Ps[key]) -> Ps[key]\n",
        "    requires Ps[key] in {i64, f64} => a + b\n",
    ));
    assert_eq!(symbolic.summary(), NONE, "{}", symbolic.report);
}

/// GEN-7 and GEN-17: a member's equality and finite membership cooperate
/// whether the finite types are stated for the member or for its type.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn reflected_member_conjuncts_prove_the_same_call_in_either_order() {
    let definitions = concat!(
        "const key: str = \"item\"\n",
        "const fn subtract<T, ...Ps>(f: const fn(...{Ps}) -> i64, ",
        "t: T, a: Ps[key]) -> Ps[key]\n",
    );
    for condition in [
        "Ps[key] in {i64, f64}",
        "Ps[key] in {i64, f64} && Ps[key] == T",
        "Ps[key] == T && Ps[key] in {i64, f64}",
        "T in {i64, f64} && Ps[key] == T",
        "Ps[key] == T && T in {i64, f64}",
    ] {
        let checked = module(&format!("{definitions}    requires {condition} => a - a\n"));
        assert_eq!(checked.summary(), NONE, "{condition}\n{}", checked.report);
    }
}

/// GEN-3, GEN-7 and GEN-17: admit precisely the ordinary trials that can
/// share a type with this reflected member. Both call forms need evidence.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn reflected_members_and_parameters_keep_only_their_common_types() {
    let declarations = concat!(
        "const key: str = \"item\"\n",
        "const fn only_float<X>(x: X) -> X requires X == f64 => x\n",
        "operator pick<X>(x: X) -> X\n",
        "impl const fn pick(x: f64) -> f64 => x\n",
        "const fn caller<T, ...Ps>(f: const fn(...{Ps}) -> i64, t: T, x: Ps[key]) -> ",
    );
    for (result, call, rejected) in [
        (
            "Ps[key]",
            "only_float<Ps[key]>(x)",
            "constraint/requires.unmet",
        ),
        ("Ps[key]", "pick(x)", "operator/operator.no_candidate"),
        ("T", "only_float<T>(t)", "constraint/requires.unmet"),
        ("T", "pick(t)", "operator/operator.no_candidate"),
    ] {
        for (condition, admitted) in [
            (
                "T in {i64, f64} && Ps[key] in {str, f64} && Ps[key] == T",
                true,
            ),
            (
                "T == Ps[key] && Ps[key] in {f64, str} && T in {f64, i64}",
                true,
            ),
            (
                "each k in arg_keys(Ps) { Ps[k] in {str, f64} } && Ps[key] == T && T in {i64, f64}",
                true,
            ),
            (
                "T in {str, f64} && Ps[key] in {str, f64} && Ps[key] == T",
                false,
            ),
            (
                "T in {i64, bool} && Ps[key] in {str, f64} && Ps[key] == T",
                false,
            ),
            ("T in {i64, f64} && Ps[key] in {str, f64}", false),
        ] {
            let checked = module(&format!(
                "{declarations}{result}\n    requires {condition} => {call}\n"
            ));
            if admitted {
                assert_eq!(checked.summary(), NONE, "{condition}\n{}", checked.report);
            } else {
                assert_eq!(checked.findings.len(), 1, "{condition}\n{}", checked.report);
                assert_eq!(
                    checked.findings[0].code, rejected,
                    "{condition}\n{}",
                    checked.report
                );
            }
        }
    }
}

/// GEN-3 and GEN-7: two parameters equated to one member have to agree,
/// even when only one parameter reaches the callee. Distinct keys do not.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn parameters_bounded_through_the_same_member_constrain_each_other() {
    let declarations = concat!(
        "const key: str = \"spot\"\n",
        "const other: str = \"rate\"\n",
        "const fn float<X>(x: X) -> X requires X == f64 => x\n",
        "operator pick<X>(x: X) -> X\n",
        "impl const fn pick(x: f64) -> f64 => x\n",
        "const fn caller<T, U, ...Ps>(f: const fn(...{Ps}) -> i64, x: T, y: U) -> T\n",
    );
    for (call, rejected) in [
        ("float<T>(x)", "constraint/requires.unmet"),
        ("pick(x)", "operator/operator.no_candidate"),
    ] {
        for (condition, admitted) in [
            (
                "T in {i64, f64} && U in {str, f64} && T == Ps[key] && U == Ps[key]",
                true,
            ),
            (
                "Ps[key] == U && Ps[key] == T && U in {str, f64} && T in {i64, f64}",
                true,
            ),
            (
                "T in {i64, f64} && U in {i64, f64} && T == Ps[key] && Ps[key] == U",
                false,
            ),
            (
                "T in {i64, f64} && U in {str, f64} && T == Ps[key] && U == Ps[other]",
                false,
            ),
        ] {
            let checked = module(&format!(
                "{declarations}    requires {condition} => {call}\n"
            ));
            if admitted {
                assert_eq!(checked.summary(), NONE, "{condition}\n{}", checked.report);
            } else {
                assert_eq!(checked.findings.len(), 1, "{condition}\n{}", checked.report);
                assert_eq!(
                    checked.findings[0].code, rejected,
                    "{condition}\n{}",
                    checked.report
                );
            }
        }
    }
}

/// GEN-7 and GEN-10: universal bounds alone do not require the pack to
/// contain a key. An unrelated member cannot invalidate a proof about T.
#[test]
fn only_linked_named_members_constrain_an_ordinary_trial() {
    let definitions = concat!(
        "const key: str = \"item\"\n",
        "const fn float<X>(x: X) -> X requires X == f64 => x\n",
        "const fn caller<T, ...Ps>(f: const fn(...{Ps}) -> i64, t: T) -> T\n",
    );
    let empty_pack = module(&format!(
        "{definitions}    requires T in {{i64, f64}} && each k in arg_keys(Ps) {{ Ps[k] == T && Ps[k] in {{str, f64}} }} => float<T>(t)\n"
    ));
    assert_eq!(empty_pack.findings.len(), 1, "{}", empty_pack.report);
    assert_eq!(empty_pack.findings[0].code, "constraint/requires.unmet");
    let unrelated = module(&format!(
        "{definitions}    requires T in {{f64}} && Ps[key] == bool && Ps[key] == str => float<T>(t)\n"
    ));
    assert_eq!(unrelated.summary(), NONE, "{}", unrelated.report);
}

/// GEN-3, GEN-7 and GEN-17: a key known to be present witnesses the
/// universal for that pack. An ordinary argument can use the resulting
/// intersection even when the call does not itself take a pack member.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_present_key_witnesses_ordinary_finite_requirements() {
    let declarations = concat!(
        "const bid: str = \"bid\"\nconst zero: i64 = 0\n",
        "const fn need<X>(x: X) -> X requires X == f64 => x\n",
        "operator pick<X>(x: X) -> X\nimpl const fn pick(x: f64) -> f64 => x\n",
        "const fn prove<T, ...Ps, ...Qs, const K: str>(p: const fn(...{Ps}) -> i64, ",
        "q: const fn(...{Qs}) -> i64, x: T) -> T\n",
    );
    let each = "each k in arg_keys(Ps) { Ps[k] == T && Ps[k] in {str, f64} }";
    let split =
        "each a in arg_keys(Ps) { Ps[a] in {str, f64} } && each b in arg_keys(Ps) { T == Ps[b] }";
    for (condition, accepted) in [
        (format!("bid in arg_keys(Ps) && {each}"), true),
        (format!("{split} && (K) in arg_keys(Ps)"), true),
        (format!("{each} && zero in arg_keys(Ps)"), true),
        (each.to_owned(), false),
        (format!("bid in arg_keys(Qs) && {each}"), false),
        (
            format!("(bid in arg_keys(Ps) || T == i64) && {each}"),
            false,
        ),
        (
            "bid in arg_keys(Ps) && each k in arg_keys(Ps) { Ps[k] == T && Ps[k] in {i64, f64} }"
                .to_owned(),
            false,
        ),
    ] {
        for (call, code) in [
            ("need<T>(x)", "constraint/requires.unmet"),
            ("pick(x)", "operator/operator.no_candidate"),
        ] {
            let checked = module(&format!(
                "{declarations} requires T in {{i64, f64}} && {condition} => {call}\n"
            ));
            if accepted {
                assert_eq!(checked.summary(), NONE, "{}", checked.report);
            } else {
                assert_eq!(checked.findings.len(), 1, "{}", checked.report);
                assert_eq!(checked.findings[0].code, code, "{}", checked.report);
            }
        }
    }
}

/// GEN-17: a universal's bound key denotes the particular witness, also
/// in the constant argument of a nominal member type.
#[test]
fn a_present_keys_nominal_type_uses_its_own_key() {
    for (key, accepted) in [("bid", true), ("ask", false)] {
        let application = if accepted {
            "const fn shape(bid: Tag<bid>) -> i64 => bid.value\n\
             test concrete { assert relay(shape, Tag<bid>(value: 7)).value == 7 }\n"
        } else {
            ""
        };
        let checked = module(&format!(
            "const bid: str = \"bid\"\nconst ask: str = \"ask\"\n\
             struct Tag<const Name: str> {{ value: i64 }}\n\
             const fn need<X>(x: X) -> X requires X == Tag<bid> => x\n\
             const fn relay<T, ...Ps>(p: const fn(...{{Ps}}) -> i64, x: T) -> T\n\
             requires T in {{Tag<bid>, Tag<ask>}} && {key} in arg_keys(Ps) &&\n\
             each k in arg_keys(Ps) {{ Ps[k] == T && Ps[k] == Tag<k> }} => need<T>(x)\n{application}"
        ));
        if accepted {
            assert_eq!(checked.summary(), NONE, "{}", checked.report);
        } else {
            assert_eq!(checked.findings.len(), 1, "{}", checked.report);
            assert_eq!(checked.findings[0].code, "constraint/requires.unmet");
        }
    }
}

/// GEN-3, GEN-10 and GEN-17: each concrete callback key supplies the
/// constant in a nominal type compared in that pass.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn concrete_reflected_keys_bind_written_nominal_arguments() {
    let schemas = concat!(
        "const bid: str = \"bid\"\nconst ask: str = \"ask\"\n",
        "struct Field<const K: str> { value: i64 }\n",
        "const fn both(bid: Field<bid>, ask: Field<ask>) -> i64 => 1\n",
        "const fn swapped(bid: Field<ask>, ask: Field<bid>) -> i64 => 2\n",
        "const fn one(bid: Field<bid>, ask: Field<bid>) -> i64 => 3\n",
        "const fn empty() -> i64 => 4\n",
    );
    let each = "each k in arg_keys(Ps) { Ps[k] == Field<k> }";
    let any = "any k in arg_keys(Ps) { Ps[k] == Field<k> }";
    for (condition, schema, accepted) in [
        (each, "both", true),
        ("each k in arg_keys(Ps) { Field<k> == Ps[k] }", "both", true),
        (
            "each k in arg_keys(Ps) { Ps[k] in {Field<k>} }",
            "both",
            true,
        ),
        (each, "one", false),
        (any, "one", true),
        (any, "swapped", false),
        (each, "empty", true),
        (any, "empty", false),
    ] {
        let checked = module(&format!(
            "{schemas}const fn inspect<...Ps>(f: const fn(...{{Ps}}) -> i64) -> i64\n\
             requires {condition} => 7\n\
             test observed {{ assert inspect({schema}) == 7 }}\n"
        ));
        if accepted {
            assert_eq!(
                checked.summary(),
                NONE,
                "{condition} / {schema}\n{}",
                checked.report
            );
        } else {
            assert_eq!(checked.findings.len(), 1, "{}", checked.report);
            assert_eq!(checked.findings[0].code, "constraint/requires.unmet");
            assert!(
                !checked.report.contains("not known to hold"),
                "{}",
                checked.report
            );
        }
    }
}

/// GEN-3, GEN-7 and GEN-17: a contradiction in an equality class does
/// not change what an ordinary argument or an independent pack key proves.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_contradictory_reflected_class_only_excludes_related_trials() {
    let definitions = concat!(
        "const a: str = \"a\"\nconst b: str = \"b\"\nconst c: str = \"c\"\n",
        "const fn float<X>(x: X) -> X requires X in {bool, str, f64} => x\n",
        "operator choose<X>(x: X) -> X\nimpl const fn choose(x: f64) -> f64 => x\n",
        "impl const fn choose(x: bool) -> bool => x\nimpl const fn choose(x: str) -> str => x\n",
    );
    for contradiction in [
        "P[a] == bool && P[b] == str && P[a] == P[b]",
        "P[b] == P[a] && P[b] == str && P[a] == bool",
        "key == \"a\" && P[key] == bool && P[b] == str && P[key] == P[b]",
    ] {
        for (ty, condition, accepted) in [
            ("T", "T in {f64}", true),
            ("P[c]", "P[c] == f64", true),
            ("P[a]", "T in {f64}", false),
            ("P[b]", "T in {f64}", false),
            ("T", "T in {f64} && T == P[a]", false),
        ] {
            for (callee, code) in [
                ("float", "constraint/requires.unmet"),
                ("choose", "operator/operator.no_candidate"),
            ] {
                let checked = module(&format!(
                    "{definitions}const fn proof<T, ...P, const key: str>(f: const fn(...{{P}}) -> i64, x: {ty}) -> {ty}\n\
                     requires {condition} && {contradiction} => {callee}(x)\n"
                ));
                if accepted {
                    assert_eq!(checked.summary(), NONE, "{}", checked.report);
                } else {
                    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
                    assert_eq!(checked.findings[0].code, code, "{}", checked.report);
                }
            }
        }
    }
}

/// GEN-3 and GEN-7: sharing a key across two packs does not connect their
/// member types. A value used as a callee argument is still constrained by
/// the reflected facts for that key in each ordinary trial.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn reflected_contradictions_follow_the_pack_and_resolved_key() {
    let declarations = concat!(
        "const a: str = \"spot\"\nconst b: str = \"rate\"\nconst c: str = \"price\"\n",
        "const fn allowed<X>(x: X) -> X requires X in {bool, str, f64} => x\n",
        "operator choose<X>(x: X) -> X\nimpl const fn choose(x: f64) -> f64 => x\n",
        "impl const fn choose(x: bool) -> bool => x\nimpl const fn choose(x: str) -> str => x\n",
    );
    for (ty, extra, accepted) in [
        ("Q[k]", "Q[k] == f64", true),
        ("Q[k]", "Q[k] == f64 && Q[k] == P[k]", false),
        ("P[c]", "P[c] == f64", true),
        ("P[a]", "P[c] == f64", false),
    ] {
        for (callee, code) in [
            ("allowed", "constraint/requires.unmet"),
            ("choose", "operator/operator.no_candidate"),
        ] {
            let checked = module(&format!(
                "{declarations}const fn proof<U, ...Q, ...P, const k: str>(q: const fn(...{{Q}}) -> i64, p: const fn(...{{P}}) -> i64, x: {ty}) -> {ty}\n\
                 requires k == \"spot\" && P[k] == U && U == str && U == bool && {extra} => {callee}(x)\n"
            ));
            if accepted {
                assert_eq!(checked.summary(), NONE, "{}", checked.report);
            } else {
                assert_eq!(checked.findings.len(), 1, "{}", checked.report);
                assert_eq!(checked.findings[0].code, code, "{}", checked.report);
            }
        }
    }
    let key_as_value = module(concat!(
        "const a: str = \"a\"\n",
        "const fn only<const K: str>(x: i64) -> i64 requires K == \"b\" => x\n",
        "const fn proof<...P, const K: str>(f: const fn(...{P}) -> i64, x: i64) -> i64\n",
        "requires K in {\"a\", \"b\"} && P[K] == bool && P[a] == str => only<K>(x)\n",
    ));
    assert_eq!(key_as_value.summary(), NONE, "{}", key_as_value.report);
}

/// GEN-3, GEN-7 and GEN-10: positive constraints on the same reflected key
/// admit their intersection in any conjunction order, for both generic calls
/// and operators, while retaining rejections when a failing type remains or
/// the intersection is empty.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn reflected_member_same_key_constraints_intersect_in_any_order() {
    let helper = concat!(
        "const k: str = \"item\"\n",
        "const other: str = \"other\"\n",
        "const fn num_only<T>(value: T) -> T requires T in {i64, f64} => value\n",
        "const fn pair_only<T>(value: T) -> T requires T == list<i64, 2> => value\n",
    );
    let fn_decl =
        "const fn check<T, ...Ps>(f: const fn(...{Ps}) -> i64, t: T, x: Ps[k]) -> Ps[k]\n";

    // Positive: finite same-key intersections prove both callee requires and operators.
    for condition in [
        "Ps[k] in {str, f64} && Ps[k] in {f64}",
        "Ps[k] in {f64} && Ps[k] in {str, f64}",
        "each a in arg_keys(Ps) { Ps[a] in {str, f64} } && Ps[k] in {f64}",
        "Ps[k] in {f64} && each a in arg_keys(Ps) { Ps[a] in {str, f64} }",
        "each a in arg_keys(Ps) { Ps[a] in {i64, f64} } && Ps[k] in {str, f64}",
        "Ps[k] in {str, f64} && each a in arg_keys(Ps) { Ps[a] in {i64, f64} }",
        "each a in arg_keys(Ps) { Ps[a] in {str, f64} } && each b in arg_keys(Ps) { Ps[b] in {bool, f64} }",
        "each a in arg_keys(Ps) { Ps[a] in {str, f64} && Ps[a] in {bool, f64} }",
        "Ps[k] in {str, bool, f64} && Ps[k] in {str, i64, f64} && Ps[k] in {bool, i64, f64}",
        "Ps[k] in {str, f64} && Ps[k] == f64",
        "Ps[k] == f64 && Ps[k] in {str, f64}",
        "Ps[k] == T && Ps[k] in {str, f64} && Ps[k] in {i64, f64}",
        "Ps[k] in {list<T, 2>, f64} && Ps[k] in {str, f64}",
        "Ps[k] in {str, f64} && Ps[k] in {list<T, 2>, f64}",
    ] {
        let checked_fn = module(&format!(
            "{helper}{fn_decl}    requires {condition} => num_only<Ps[k]>(x)\n"
        ));
        assert_eq!(
            checked_fn.summary(),
            NONE,
            "fn {condition}\n{}",
            checked_fn.report
        );
        let checked_op = module(&format!(
            "{helper}{fn_decl}    requires {condition} => x - x\n"
        ));
        assert_eq!(
            checked_op.summary(),
            NONE,
            "op {condition}\n{}",
            checked_op.report
        );
    }

    // Positive: symbolic key parameter combines universal and explicit bounds in either order.
    for condition in [
        "each a in arg_keys(Ps) { Ps[a] in {str, f64} } && Ps[key] in {f64}",
        "Ps[key] in {f64} && each a in arg_keys(Ps) { Ps[a] in {str, f64} }",
    ] {
        let checked = module(&format!(
            "{helper}const fn sym<const key: str, ...Ps>(f: const fn(...{{Ps}}) -> i64, \
             x: Ps[key]) -> Ps[key]\n    requires {condition} => num_only<Ps[key]>(x)\n"
        ));
        assert_eq!(checked.summary(), NONE, "{condition}\n{}", checked.report);
    }

    // Positive: open size/type pattern narrows a concrete set in either order.
    for condition in [
        "Ps[k] == list<i64, N> && Ps[k] in {list<i64, 2>, str}",
        "Ps[k] in {list<i64, 2>, str} && Ps[k] == list<i64, N>",
        "Ps[k] == list<T, 2> && Ps[k] in {list<i64, 2>, str}",
        "Ps[k] in {list<i64, 2>, str} && Ps[k] == list<T, 2>",
    ] {
        let checked = module(&format!(
            "{helper}const fn sized<T, const N: i64, ...Ps>(f: const fn(...{{Ps}}) -> i64, \
             t: T, x: Ps[k]) -> Ps[k]\n    requires {condition} => pair_only<Ps[k]>(x)\n"
        ));
        assert_eq!(checked.summary(), NONE, "{condition}\n{}", checked.report);
    }

    // Negative: intersection still admits a failing type, is empty/contradictory,
    // mentions an unconstrained type parameter, names a different key, or stands
    // inside disjunction/negation/existential.
    for condition in [
        "Ps[k] in {str, i64, f64} && Ps[k] in {str, f64}",
        "Ps[k] in {str, f64} && Ps[k] in {str, i64, f64}",
        "each a in arg_keys(Ps) { Ps[a] in {str, i64, f64} } && Ps[k] in {str, f64}",
        "Ps[k] in {str, f64} && each a in arg_keys(Ps) { Ps[a] in {str, i64, f64} }",
        "Ps[k] in {str} && Ps[k] in {f64}",
        "Ps[k] in {f64} && Ps[k] in {str}",
        "Ps[k] == str && Ps[k] in {f64}",
        "Ps[k] in {f64} && Ps[k] == str",
        "Ps[k] == i64 && Ps[k] in {str}",
        "Ps[k] == f64 && Ps[k] == str",
        "Ps[k] == str && Ps[k] == f64",
        "Ps[k] in {T, f64} && Ps[k] in {str, f64}",
        "Ps[k] in {str, f64} && Ps[k] in {T, f64}",
        "Ps[k] in {str, f64} && Ps[other] in {f64}",
        "Ps[k] in {str, f64} && (Ps[k] in {f64} || Ps[k] in {bool})",
        "Ps[k] in {str, f64} && !(Ps[k] == str)",
        "Ps[k] in {str, f64} && any a in arg_keys(Ps) { Ps[a] == f64 }",
    ] {
        let checked_fn = module(&format!(
            "{helper}{fn_decl}    requires {condition} => num_only<Ps[k]>(x)\n"
        ));
        assert_eq!(
            checked_fn.findings.len(),
            1,
            "fn {condition}\n{}",
            checked_fn.report
        );
        assert_eq!(
            checked_fn.findings[0].code, "constraint/requires.unmet",
            "fn {condition}\n{}",
            checked_fn.report
        );
        let checked_op = module(&format!(
            "{helper}{fn_decl}    requires {condition} => x - x\n"
        ));
        assert_eq!(
            checked_op.findings.len(),
            1,
            "op {condition}\n{}",
            checked_op.report
        );
        assert_eq!(
            checked_op.findings[0].code, "operator/operator.no_candidate",
            "op {condition}\n{}",
            checked_op.report
        );
    }

    // Open bounds with different type or constant variables stay conservative
    // in both conjunction orders: never admit one order and reject the other.
    let open_helper = concat!(
        "const k: str = \"item\"\n",
        "struct Pair { a: i64\n b: i64 }\n",
        "operator same_type_op<A, B>(a: A, b: B) -> i64\n",
        "impl const fn same_type_op<X>(a: X, b: X) -> i64 => 1\n",
        "const fn struct_only<X>(value: X) -> X requires X in struct => value\n",
    );
    let open_decl = concat!(
        "const fn check<T, U, ...Ps>(f: const fn(...{Ps}) -> i64, ",
        "t: T, u: U, x: Ps[k]) -> Ps[k]\n",
    );
    for condition in [
        "T in struct && Ps[k] == T && Ps[k] == U",
        "T in struct && Ps[k] == U && Ps[k] == T",
        "T in struct && Ps[k] in {T, Pair} && Ps[k] in {U, Pair}",
        "T in struct && Ps[k] in {U, Pair} && Ps[k] in {T, Pair}",
    ] {
        let checked = module(&format!(
            "{open_helper}{open_decl}    requires {condition} => struct_only<Ps[k]>(x)\n"
        ));
        assert_eq!(
            checked.findings.len(),
            1,
            "open struct {condition}\n{}",
            checked.report
        );
        assert_eq!(
            checked.findings[0].code, "constraint/requires.unmet",
            "open struct {condition}\n{}",
            checked.report
        );
    }
    let open_pair_decl = concat!(
        "const fn check_pair<T, U, ...Ps>(f: const fn(...{Ps}) -> i64, ",
        "t: T, u: U, x: Ps[k]) -> i64\n",
    );
    for condition in [
        "Ps[k] == T && Ps[k] == U",
        "Ps[k] == U && Ps[k] == T",
        "Ps[k] in {T, i64} && Ps[k] in {U, i64}",
        "Ps[k] in {U, i64} && Ps[k] in {T, i64}",
    ] {
        let checked = module(&format!(
            "{open_helper}{open_pair_decl}    requires {condition} => same_type_op(x, t)\n"
        ));
        assert_eq!(
            checked.findings.len(),
            1,
            "open op {condition}\n{}",
            checked.report
        );
        assert_eq!(
            checked.findings[0].code, "operator/operator.no_candidate",
            "open op {condition}\n{}",
            checked.report
        );
    }
    let open_list_decl = concat!(
        "const fn check_list<T, U, ...Ps>(f: const fn(...{Ps}) -> i64, ",
        "lt: list<T, 2>, u: U, x: Ps[k]) -> i64\n",
    );
    for condition in [
        "Ps[k] == list<T, 2> && Ps[k] == list<U, 2>",
        "Ps[k] == list<U, 2> && Ps[k] == list<T, 2>",
        "Ps[k] in {list<T, 2>, Pair} && Ps[k] in {list<U, 2>, Pair}",
        "Ps[k] in {list<U, 2>, Pair} && Ps[k] in {list<T, 2>, Pair}",
    ] {
        let checked = module(&format!(
            "{open_helper}{open_list_decl}    requires {condition} => same_type_op(x, lt)\n"
        ));
        assert_eq!(
            checked.findings.len(),
            1,
            "open list {condition}\n{}",
            checked.report
        );
        assert_eq!(
            checked.findings[0].code, "operator/operator.no_candidate",
            "open list {condition}\n{}",
            checked.report
        );
    }
    for condition in [
        "Ps[k] == list<i64, N> && Ps[k] == list<i64, M>",
        "Ps[k] == list<i64, M> && Ps[k] == list<i64, N>",
    ] {
        let checked = module(&format!(
            "{open_helper}const fn check_sizes<const N: i64, const M: i64, ...Ps>(\
             f: const fn(...{{Ps}}) -> i64, ln: list<i64, N>, x: Ps[k]) -> i64\n\
             requires {condition} => same_type_op(x, ln)\n"
        ));
        assert_eq!(
            checked.findings.len(),
            1,
            "open sizes {condition}\n{}",
            checked.report
        );
        assert_eq!(
            checked.findings[0].code, "operator/operator.no_candidate",
            "open sizes {condition}\n{}",
            checked.report
        );
    }

    // Positive controls: same-variable open subset or open bounds alongside a concrete set.
    for condition in [
        "Ps[k] == list<T, 2> && Ps[k] in {list<T, 2>, Pair}",
        "Ps[k] in {list<T, 2>, Pair} && Ps[k] == list<T, 2>",
    ] {
        let checked = module(&format!(
            "{open_helper}{open_list_decl}    requires {condition} => same_type_op(x, lt)\n"
        ));
        assert_eq!(
            checked.summary(),
            NONE,
            "same-var list subset {condition}\n{}",
            checked.report
        );
    }
    for condition in [
        "Ps[k] == list<i64, N> && Ps[k] in {list<i64, N>, Pair}",
        "Ps[k] in {list<i64, N>, Pair} && Ps[k] == list<i64, N>",
    ] {
        let checked = module(&format!(
            "{open_helper}const fn check_sizes<const N: i64, ...Ps>(\
             f: const fn(...{{Ps}}) -> i64, ln: list<i64, N>, x: Ps[k]) -> i64\n\
             requires {condition} => same_type_op(x, ln)\n"
        ));
        assert_eq!(
            checked.summary(),
            NONE,
            "same-var size subset {condition}\n{}",
            checked.report
        );
    }
    for condition in [
        "Ps[k] == T && Ps[k] == T",
        "Ps[k] == T && Ps[k] in {T, str}",
        "Ps[k] in {T, str} && Ps[k] == T",
        "each a in arg_keys(Ps) { Ps[a] in {T, str} } && Ps[k] == T",
        "Ps[k] == T && each a in arg_keys(Ps) { Ps[a] in {T, str} }",
    ] {
        let checked = module(&format!(
            "{open_helper}{open_pair_decl}    requires {condition} => same_type_op(x, t)\n"
        ));
        assert_eq!(
            checked.summary(),
            NONE,
            "same-var open subset {condition}\n{}",
            checked.report
        );
    }
    for condition in [
        "Ps[k] == T && Ps[k] == U && Ps[k] in {i64, f64}",
        "Ps[k] == U && Ps[k] == T && Ps[k] in {i64, f64}",
        "Ps[k] in {i64, f64} && Ps[k] == T && Ps[k] == U",
    ] {
        let checked = module(&format!(
            "{helper}{open_decl}    requires {condition} => num_only<Ps[k]>(x)\n"
        ));
        assert_eq!(
            checked.summary(),
            NONE,
            "open + concrete {condition}\n{}",
            checked.report
        );
    }
}

/// GEN-7, TYPE-9, TYPE-16: an unresolved type that can normalize when its
/// generic parameter is supplied (`delta<T>`, `atomic<T>`, nested lists,
/// nullable wrappers, open function types, open list extents) cannot be
/// discarded as disjoint when intersecting same-key reflected bounds.
/// Genuine structural disjointness still narrows in either conjunction order.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn reflected_member_intersection_keeps_normalizing_open_types() {
    let base = concat!(
        "const k: str = \"size\"\n",
        "const fn allowed<X>(v: X) -> X requires X == str => v\n",
        "const fn allowed_i64_or_str<X>(v: X) -> X requires X in {i64, str} => v\n",
        "const fn allowed_i64<X>(v: X) -> X requires X == i64 => v\n",
        "operator str_op<X>(v: X) -> i64\n",
        "impl const fn str_op(v: str) -> i64 => 1\n",
        "const fn sig_i64(size: i64) -> i64 => 1\n",
        "const fn sig_str(size: str) -> i64 => 1\n",
        "const fn sig_list(size: list<i64>) -> i64 => 1\n",
        "const fn sig_pair(size: list<i64, 2>) -> i64 => 1\n",
        "const fn sig_opt(size: i64?) -> i64 => 1\n",
        "const fn sig_delta(size: delta<delta<list<i64>>?>) -> i64 => 1\n",
        "const fn sig_tuple(size: tuple<i64, str>) -> i64 => 1\n",
    );
    let decl = concat!(
        "const fn demonstration<T, ...P>(f: const fn(...{P}) -> i64, ",
        "t: T, v: P[k]) -> P[k]\n",
    );
    let op_decl = concat!(
        "const fn op_demo<T, ...P>(f: const fn(...{P}) -> i64, ",
        "t: T, v: P[k]) -> i64\n",
    );

    // Unsound narrowing regressions: both conjunction orders must reject at
    // declaration AND with a concrete invocation where the open type
    // normalizes into the concrete set (for both callee requires and operators).
    let nested_delta_call =
        "test actual { let v = demonstration(sig_delta, 2, delta<delta<list<i64>>?>()) }\n";
    let nested_delta_op =
        "test actual { let v = op_demo(sig_delta, 2, delta<delta<list<i64>>?>()) }\n";
    let rejecting_with_calls = [
        (
            "P[k] in {delta<delta<list<T>>?>, str} && P[k] in {delta<delta<list<i64>>?>, str}",
            nested_delta_call,
            nested_delta_op,
        ),
        (
            "P[k] in {delta<delta<list<i64>>?>, str} && P[k] in {delta<delta<list<T>>?>, str}",
            nested_delta_call,
            nested_delta_op,
        ),
        (
            "P[k] in {delta<T>, str} && P[k] in {i64, str}",
            "test actual { assert demonstration(sig_i64, 2, 3) == 3 }\n",
            "test actual { assert op_demo(sig_i64, 2, 3) == 1 }\n",
        ),
        (
            "P[k] in {i64, str} && P[k] in {delta<T>, str}",
            "test actual { assert demonstration(sig_i64, 2, 3) == 3 }\n",
            "test actual { assert op_demo(sig_i64, 2, 3) == 1 }\n",
        ),
        (
            "each a in arg_keys(P) { P[a] in {delta<T>, str} } && P[k] in {i64, str}",
            "test actual { assert demonstration(sig_i64, 2, 3) == 3 }\n",
            "test actual { assert op_demo(sig_i64, 2, 3) == 1 }\n",
        ),
        (
            "P[k] in {i64, str} && each a in arg_keys(P) { P[a] in {delta<T>, str} }",
            "test actual { assert demonstration(sig_i64, 2, 3) == 3 }\n",
            "test actual { assert op_demo(sig_i64, 2, 3) == 1 }\n",
        ),
        (
            "P[k] == delta<T> && P[k] in {i64, str}",
            "test actual { assert demonstration(sig_i64, 2, 3) == 3 }\n",
            "test actual { assert op_demo(sig_i64, 2, 3) == 1 }\n",
        ),
        (
            "P[k] in {i64, str} && P[k] == delta<T>",
            "test actual { assert demonstration(sig_i64, 2, 3) == 3 }\n",
            "test actual { assert op_demo(sig_i64, 2, 3) == 1 }\n",
        ),
        (
            "P[k] in {atomic<T>, str} && P[k] in {i64, str}",
            "test actual { assert demonstration(sig_i64, 2, 3) == 3 }\n",
            "test actual { assert op_demo(sig_i64, 2, 3) == 1 }\n",
        ),
        (
            "P[k] in {i64, str} && P[k] in {atomic<T>, str}",
            "test actual { assert demonstration(sig_i64, 2, 3) == 3 }\n",
            "test actual { assert op_demo(sig_i64, 2, 3) == 1 }\n",
        ),
        (
            "P[k] in {list<delta<T>>, str} && P[k] in {list<i64>, str}",
            "test actual { assert demonstration(sig_list, 2, [3]) == [3] }\n",
            "test actual { assert op_demo(sig_list, 2, [3]) == 1 }\n",
        ),
        (
            "P[k] in {list<i64>, str} && P[k] in {list<delta<T>>, str}",
            "test actual { assert demonstration(sig_list, 2, [3]) == [3] }\n",
            "test actual { assert op_demo(sig_list, 2, [3]) == 1 }\n",
        ),
        (
            "P[k] in {list<atomic<T>>, str} && P[k] in {list<i64>, str}",
            "test actual { assert demonstration(sig_list, 2, [3]) == [3] }\n",
            "test actual { assert op_demo(sig_list, 2, [3]) == 1 }\n",
        ),
        (
            "P[k] in {list<i64>, str} && P[k] in {list<atomic<T>>, str}",
            "test actual { assert demonstration(sig_list, 2, [3]) == [3] }\n",
            "test actual { assert op_demo(sig_list, 2, [3]) == 1 }\n",
        ),
        (
            "P[k] in {list<delta<T>, 2>, str} && P[k] in {list<i64, 2>, str}",
            "test actual { assert demonstration(sig_pair, 2, [3, 4]) == [3, 4] }\n",
            "test actual { assert op_demo(sig_pair, 2, [3, 4]) == 1 }\n",
        ),
        (
            "P[k] in {list<i64, 2>, str} && P[k] in {list<delta<T>, 2>, str}",
            "test actual { assert demonstration(sig_pair, 2, [3, 4]) == [3, 4] }\n",
            "test actual { assert op_demo(sig_pair, 2, [3, 4]) == 1 }\n",
        ),
        (
            "P[k] in {delta<T>?, str} && P[k] in {i64?, str}",
            "test actual { assert demonstration(sig_opt, 2, 3) == 3 }\n",
            "test actual { assert op_demo(sig_opt, 2, 3) == 1 }\n",
        ),
        (
            "P[k] in {i64?, str} && P[k] in {delta<T>?, str}",
            "test actual { assert demonstration(sig_opt, 2, 3) == 3 }\n",
            "test actual { assert op_demo(sig_opt, 2, 3) == 1 }\n",
        ),
        (
            "P[k] in {atomic<T?>, str} && P[k] in {i64?, str}",
            "test actual { assert demonstration(sig_opt, 2, 3) == 3 }\n",
            "test actual { assert op_demo(sig_opt, 2, 3) == 1 }\n",
        ),
        (
            "P[k] in {i64?, str} && P[k] in {atomic<T?>, str}",
            "test actual { assert demonstration(sig_opt, 2, 3) == 3 }\n",
            "test actual { assert op_demo(sig_opt, 2, 3) == 1 }\n",
        ),
        (
            "P[k] in {list<atomic<T?>>, str} && P[k] in {list<i64?>, str}",
            "const fn sig_opt_list(size: list<i64?>) -> i64 => 1\n\
             test actual { assert demonstration(sig_opt_list, 2, [3]) == [3] }\n",
            "const fn sig_opt_list(size: list<i64?>) -> i64 => 1\n\
             test actual { assert op_demo(sig_opt_list, 2, [3]) == 1 }\n",
        ),
        (
            "P[k] in {list<i64?>, str} && P[k] in {list<atomic<T?>>, str}",
            "const fn sig_opt_list(size: list<i64?>) -> i64 => 1\n\
             test actual { assert demonstration(sig_opt_list, 2, [3]) == [3] }\n",
            "const fn sig_opt_list(size: list<i64?>) -> i64 => 1\n\
             test actual { assert op_demo(sig_opt_list, 2, [3]) == 1 }\n",
        ),
        (
            "P[k] in {atomic<delta<T>?>, str} && P[k] in {i64?, str}",
            "test actual { assert demonstration(sig_opt, 2, 3) == 3 }\n",
            "test actual { assert op_demo(sig_opt, 2, 3) == 1 }\n",
        ),
        (
            "P[k] in {i64?, str} && P[k] in {atomic<delta<T>?>, str}",
            "test actual { assert demonstration(sig_opt, 2, 3) == 3 }\n",
            "test actual { assert op_demo(sig_opt, 2, 3) == 1 }\n",
        ),
        (
            "P[k] in {tuple<delta<T>, str>, str} && P[k] in {tuple<i64, str>, str}",
            "test actual { assert demonstration(sig_tuple, 2, (3, \"a\")) == (3, \"a\") }\n",
            "test actual { assert op_demo(sig_tuple, 2, (3, \"a\")) == 1 }\n",
        ),
        (
            "P[k] in {tuple<i64, str>, str} && P[k] in {tuple<delta<T>, str>, str}",
            "test actual { assert demonstration(sig_tuple, 2, (3, \"a\")) == (3, \"a\") }\n",
            "test actual { assert op_demo(sig_tuple, 2, (3, \"a\")) == 1 }\n",
        ),
    ];
    for (condition, fn_call, op_call) in rejecting_with_calls {
        for (label, suffix) in [("decl", ""), ("call", fn_call)] {
            let checked = module(&format!(
                "{base}{decl}    requires {condition} => allowed<P[k]>(v)\n{suffix}"
            ));
            assert_eq!(
                checked.findings.len(),
                1,
                "fn {label} {condition}\n{}",
                checked.report
            );
            assert_eq!(
                checked.findings[0].code, "constraint/requires.unmet",
                "fn {label} {condition}\n{}",
                checked.report
            );
        }
        for (label, suffix) in [("decl", ""), ("call", op_call)] {
            let checked = module(&format!(
                "{base}{op_decl}    requires {condition} => str_op(v)\n{suffix}"
            ));
            assert_eq!(
                checked.findings.len(),
                1,
                "op {label} {condition}\n{}",
                checked.report
            );
            assert_eq!(
                checked.findings[0].code, "operator/operator.no_candidate",
                "op {label} {condition}\n{}",
                checked.report
            );
        }
    }

    // Declaration rejections for additional normalizing/open shapes:
    // `delta<T?>`, `delta<delta<T>>`, `atomic<delta<T>>`, nested `dict`/`result`,
    // tuple pack expansion `tuple<Us>`, and open list size vs unbounded `list<i64>`.
    for condition in [
        "P[k] in {delta<T?>, str} && P[k] in {i64, str}",
        "P[k] in {i64, str} && P[k] in {delta<T?>, str}",
        "P[k] in {atomic<T?>, str} && P[k] in {atomic<list<i64>?>, str}",
        "P[k] in {atomic<list<i64>?>, str} && P[k] in {atomic<T?>, str}",
        "P[k] in {delta<delta<T>>, str} && P[k] in {i64, str}",
        "P[k] in {i64, str} && P[k] in {delta<delta<T>>, str}",
        "P[k] in {atomic<delta<T>>, str} && P[k] in {i64, str}",
        "P[k] in {i64, str} && P[k] in {atomic<delta<T>>, str}",
        "P[k] in {dict<str, delta<T>>, str} && P[k] in {dict<str, i64>, str}",
        "P[k] in {dict<str, i64>, str} && P[k] in {dict<str, delta<T>>, str}",
        "P[k] in {dict<str, atomic<T>>, str} && P[k] in {dict<str, i64>, str}",
        "P[k] in {dict<str, i64>, str} && P[k] in {dict<str, atomic<T>>, str}",
        "P[k] in {result<delta<T>, error>, str} && P[k] in {result<i64, error>, str}",
        "P[k] in {result<i64, error>, str} && P[k] in {result<delta<T>, error>, str}",
    ] {
        let checked = module(&format!(
            "{base}{decl}    requires {condition} => allowed<P[k]>(v)\n"
        ));
        assert_eq!(
            checked.findings.len(),
            1,
            "extra decl {condition}\n{}",
            checked.report
        );
        assert_eq!(
            checked.findings[0].code, "constraint/requires.unmet",
            "extra decl {condition}\n{}",
            checked.report
        );
    }
    for condition in [
        "P[k] in {tuple<...Us>, str} && P[k] in {tuple<i64, str>, str}",
        "P[k] in {tuple<i64, str>, str} && P[k] in {tuple<...Us>, str}",
    ] {
        let checked = module(&format!(
            "{base}const fn pack_tuple<...Us, ...P>(f: const fn(...{{P}}) -> i64, \
             u: tuple<...Us>, v: P[k]) -> P[k]\n    requires {condition} => allowed<P[k]>(v)\n\
             test actual {{ assert pack_tuple(sig_tuple, (2, \"a\"), (3, \"b\")) == (3, \"b\") }}\n"
        ));
        assert_eq!(
            checked.findings.len(),
            1,
            "pack tuple {condition}\n{}",
            checked.report
        );
        assert_eq!(
            checked.findings[0].code, "constraint/requires.unmet",
            "pack tuple {condition}\n{}",
            checked.report
        );
    }
    for condition in [
        "P[k] in {list<i64, N>, str} && P[k] in {list<i64>, str}",
        "P[k] in {list<i64>, str} && P[k] in {list<i64, N>, str}",
    ] {
        let checked = module(&format!(
            "{base}const fn open_extent<N, ...P>(f: const fn(...{{P}}) -> i64, \
             x: list<i64, N>, v: P[k]) -> P[k]\n    requires {condition} => allowed<P[k]>(v)\n"
        ));
        assert_eq!(
            checked.findings.len(),
            1,
            "open extent {condition}\n{}",
            checked.report
        );
        assert_eq!(
            checked.findings[0].code, "constraint/requires.unmet",
            "open extent {condition}\n{}",
            checked.report
        );
    }

    // Positive controls: when the callee handles every type admitted by the
    // intersection, both declaration and concrete calls succeed in either order.
    for condition in [
        "P[k] in {delta<T>, str} && P[k] in {i64, str}",
        "P[k] in {i64, str} && P[k] in {delta<T>, str}",
        "P[k] in {atomic<T>, str} && P[k] in {i64, str}",
        "P[k] in {i64, str} && P[k] in {atomic<T>, str}",
        "P[k] == delta<T> && P[k] in {i64, str}",
        "P[k] in {i64, str} && P[k] == delta<T>",
    ] {
        let checked = module(&format!(
            "{base}{decl}    requires {condition} => allowed_i64_or_str<P[k]>(v)\n\
             test ok {{\n\
                 assert demonstration(sig_i64, 2, 3) == 3\n\
                 assert demonstration(sig_str, \"a\", \"b\") == \"b\"\n\
             }}\n"
        ));
        assert_eq!(
            checked.summary(),
            NONE,
            "either {condition}\n{}",
            checked.report
        );
    }
    for condition in [
        "P[k] in {delta<T>, str} && P[k] == i64",
        "P[k] == i64 && P[k] in {delta<T>, str}",
        "P[k] in {atomic<T>, str} && P[k] == i64",
        "P[k] == i64 && P[k] in {atomic<T>, str}",
    ] {
        let checked = module(&format!(
            "{base}{decl}    requires {condition} => allowed_i64<P[k]>(v)\n\
             test ok {{ assert demonstration(sig_i64, 2, 3) == 3 }}\n"
        ));
        assert_eq!(
            checked.summary(),
            NONE,
            "exact i64 {condition}\n{}",
            checked.report
        );
    }

    // Real disjoint controls: outer constructors that never normalize into the
    // competing concrete type still narrow to `str` in both orders (for both
    // declaration and concrete invocation, and for both callee requires and operators).
    for condition in [
        "P[k] in {list<delta<T>>, str} && P[k] in {i64, str}",
        "P[k] in {i64, str} && P[k] in {list<delta<T>>, str}",
        "P[k] in {list<T>, str} && P[k] in {delta<delta<list<i64>>?>, str}",
        "P[k] in {delta<delta<list<i64>>?>, str} && P[k] in {list<T>, str}",
        "P[k] in {list<atomic<T>>, str} && P[k] in {i64, str}",
        "P[k] in {i64, str} && P[k] in {list<atomic<T>>, str}",
        "P[k] in {delta<list<T>>, str} && P[k] in {i64, str}",
        "P[k] in {i64, str} && P[k] in {delta<list<T>>, str}",
        "P[k] in {atomic<list<T>>, str} && P[k] in {i64, str}",
        "P[k] in {i64, str} && P[k] in {atomic<list<T>>, str}",
        "P[k] in {delta<T>?, str} && P[k] in {i64, str}",
        "P[k] in {i64, str} && P[k] in {delta<T>?, str}",
        "P[k] in {atomic<T?>, str} && P[k] in {i64, str}",
        "P[k] in {i64, str} && P[k] in {atomic<T?>, str}",
        "P[k] in {list<atomic<T?>>, str} && P[k] in {list<i64>, str}",
        "P[k] in {list<i64>, str} && P[k] in {list<atomic<T?>>, str}",
        "P[k] in {atomic<delta<T>?>, str} && P[k] in {i64, str}",
        "P[k] in {i64, str} && P[k] in {atomic<delta<T>?>, str}",
        "P[k] in {atomic<T>, str} && P[k] in {list<i64>, str}",
        "P[k] in {list<i64>, str} && P[k] in {atomic<T>, str}",
        "P[k] in {atomic<T?>, str} && P[k] in {list<i64>?, str}",
        "P[k] in {list<i64>?, str} && P[k] in {atomic<T?>, str}",
        "P[k] in {atomic<T?>, str} && P[k] in {atomic<list<i64>>, str}",
        "P[k] in {atomic<list<i64>>, str} && P[k] in {atomic<T?>, str}",
        "P[k] in {list<delta<T>, 3>, str} && P[k] in {list<i64, 2>, str}",
        "P[k] in {list<i64, 2>, str} && P[k] in {list<delta<T>, 3>, str}",
        "T in {f64, bool} && P[k] in {delta<T>, str} && P[k] in {i64, str}",
        "T in {f64, bool} && P[k] in {i64, str} && P[k] in {delta<T>, str}",
    ] {
        let checked_fn = module(&format!(
            "{base}{decl}    requires {condition} => allowed<P[k]>(v)\n\
             test ok {{ assert demonstration(sig_str, 1.5, \"ok\") == \"ok\" }}\n"
        ));
        assert_eq!(
            checked_fn.summary(),
            NONE,
            "disjoint fn {condition}\n{}",
            checked_fn.report
        );
        let checked_op = module(&format!(
            "{base}{op_decl}    requires {condition} => str_op(v)\n\
             test ok {{ assert op_demo(sig_str, 1.5, \"ok\") == 1 }}\n"
        ));
        assert_eq!(
            checked_op.summary(),
            NONE,
            "disjoint op {condition}\n{}",
            checked_op.report
        );
    }
}

/// GEN-7: a concrete reflected result must recheck its consumers, including
/// a second operator and a local initialized with the first call.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn reflected_results_recheck_consumers_at_the_calls_that_make_them() {
    for body in [
        "=> a - a - \"x\"",
        "=> (a + a) * \"x\"",
        "{ let d = a - a\n    return d - \"x\"\n}",
    ] {
        let checked = module(&format!(
            r#"const item_key: str = "item"
const fn chain<...Ps>(f: const fn(...{{Ps}}) -> i64, a: Ps[item_key]) -> Ps[item_key]
    requires Ps[item_key] in {{i64, f64}} {body}
const fn num(item: i64) -> i64 => item
test check_chain {{ assert chain(num, 3) == 0 }}
"#
        ));
        assert_eq!(checked.findings.len(), 1, "{body}\n{}", checked.report);
        assert_eq!(checked.findings[0].code, "operator/operator.no_candidate");
        assert!(
            checked.report.contains("no `i64` and `str`")
                && checked
                    .report
                    .contains("this call makes the instance `chain<[item: i64]>`"),
            "{body}\n{}",
            checked.report
        );
    }
}

/// GEN-7: diagnostics distinguish missing evidence, insufficient evidence,
/// and reaching the analyser's limit while trying stated alternatives.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn reflected_member_proof_reports_its_failure_reason() {
    let declaration = concat!(
        "const key: str = \"item\"\n",
        "const fn subtract<...Ps>(f: const fn(...{Ps}) -> i64, a: Ps[key]) -> Ps[key]\n",
    );
    let missing = module(&format!(
        "{declaration}    requires Ps[key] != str => a - a\n"
    ));
    assert_eq!(missing.findings[0].code, "operator/operator.no_candidate");
    assert!(
        missing.report.contains("`requires Ps[k] in {i64, f64}`"),
        "{}",
        missing.report
    );

    let equality = module(&format!(
        "{declaration}    requires Ps[key] == str => a - a\n"
    ));
    assert_eq!(equality.findings[0].code, "operator/operator.no_candidate");
    assert!(
        equality.report.contains(r#"`Ps["item"]` = `str`"#),
        "{}",
        equality.report
    );
    assert!(
        !equality.report.contains("a membership authorises"),
        "{}",
        equality.report
    );

    let keys: Vec<_> = (0..8).map(|index| format!("k{index}")).collect();
    let declarations = keys
        .iter()
        .map(|key| format!("const {key}: str = \"{key}\"\n"))
        .collect::<String>();
    let members: Vec<_> = keys.iter().map(|key| format!("Ps[{key}]")).collect();
    let requirements = members
        .iter()
        .map(|member| format!("{member} in {{i64, f64, bool, str}}"))
        .collect::<Vec<_>>()
        .join(" && ");
    let exhausted = module(&format!(
        "{declarations}const fn subtract<...Ps>(f: const fn(...{{Ps}}) -> i64, \
         a: tuple<{}>) -> i64 requires {requirements} => a - a\n",
        members.join(", ")
    ));
    assert_eq!(exhausted.findings[0].code, "operator/operator.no_candidate");
    assert!(
        exhausted.report.contains(&format!(
            "limit of {} combinations",
            hgl_analyser::INSTANCES
        )),
        "{}",
        exhausted.report
    );
}

/// GEN-7 and GEN-17: two reflected keys need independent trial types.
#[test]
fn a_reflected_pack_keeps_distinct_memberships_for_its_keys() {
    let checked = module(concat!(
        "const left: str = \"left\"\n",
        "const right: str = \"right\"\n",
        "operator match_pair<T, U>(a: T, b: U) -> i64\n",
        "impl const fn match_pair(a: i64, b: i64) -> i64 => a + b\n",
        "impl const fn match_pair(a: f64, b: f64) -> i64 => 0\n",
        "const fn broken<...Ps>(f: const fn(...{Ps}) -> i64, a: Ps[left], b: Ps[right]) -> i64\n",
        "    requires Ps[left] in {i64, f64} && Ps[right] in {i64, f64} => match_pair(a, b)\n",
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "operator/operator.no_candidate");
    assert!(
        checked.report.contains(r#"`Ps["left"]` = `i64`"#),
        "{}",
        checked.report
    );
}

#[test]
fn a_type_inequality_tests_the_resolved_argument() {
    // GEN-3: `T != f64` tests a known type as `!(T == f64)` and binds nothing.
    let declaration = "const fn non_float<T>(value: T) -> T requires T != f64 => value\n";
    let accepted = module(&format!(
        "{declaration}const fn good() -> i64 => non_float(7)\n"
    ));
    assert_eq!(accepted.summary(), NONE);

    let rejected = module(&format!(
        "{declaration}const fn bad() -> f64 => non_float(1.0)\n"
    ));
    assert!(
        rejected
            .findings
            .iter()
            .any(|finding| finding.code == "constraint/requires.unmet"),
        "{}",
        rejected.report
    );
}

/// What each statement of `name` that holds a call calls: the name of
/// the operator a requirement names, `candidate` for a candidate
/// selected, and `none` for a call with no callee.
fn callees(checked: &Checked, name: &str) -> Vec<String> {
    fn of(checked: &Checked, value: &Expr, found: &mut Vec<String>) {
        if let ExprKind::Call { callee, .. } = &value.kind {
            found.push(match callee {
                Callee::Required {
                    operator: (module, declaration),
                    ..
                } => checked.program.modules[*module].declarations[*declaration]
                    .name
                    .clone(),
                Callee::Candidate { .. } => "candidate".to_string(),
                Callee::Function { .. } => "function".to_string(),
                Callee::Parameter { .. }
                | Callee::Anonymous(_)
                | Callee::DeferredOperator(_)
                | Callee::DeferredPackCall
                | Callee::DeferredValue
                | Callee::UnreadWithConnection
                | Callee::UnreadWithoutResult
                | Callee::Unread => "none".to_string(),
            });
        }
    }
    let mut found = Vec::new();
    for statement in &body(checked, name).statements {
        match statement {
            Stmt::Declare {
                value: Some(value), ..
            }
            | Stmt::Return {
                value: Some(value), ..
            }
            | Stmt::Expr(value) => of(checked, value, &mut found),
            Stmt::Hook { body, .. } => {
                for statement in body {
                    if let Stmt::Return {
                        value: Some(value), ..
                    } = statement
                    {
                        of(checked, value, &mut found);
                    }
                }
            }
            _ => {}
        }
    }
    found
}

/// The source of each candidate of this module selected in `name`.
fn selected_sources(checked: &Checked, name: &str) -> Vec<String> {
    let mut found = Vec::new();
    hgl_analyser::hir::walk_statements(&body(checked, name).statements, &mut |value| {
        let ExprKind::Call {
            callee:
                Callee::Candidate {
                    module,
                    declaration,
                    ..
                },
            ..
        } = &value.kind
        else {
            return;
        };
        let declared = &checked.program.modules[*module].declarations[*declaration];
        if checked.sources.file(declared.at.file).name() == "m.hgl" {
            let text = checked
                .program
                .source(declared.at.file)
                .expect("analysed file has source text")
                .slice(declared.span());
            found.push(text.to_string());
        }
    });
    found
}

/// GEN-7: "A generic body is checked under its stated requirements".
/// GEN-16: "a named operator requirement tests callability with the
/// supplied types. A result arrow constrains that operator's result
/// type". GEN-15: requirements joined by `&&` all hold. The generics
/// chapter: "A symbol is the call of its identity", so `a + b` is the
/// `add_(a, b)` a requirement names.
#[test]
fn a_generic_body_calls_what_its_requirements_state() {
    let checked = module(concat!(
        "const fn twice<T>(a: T) -> T requires add_(T, T) -> T => add_(a, a)\n",
        "const fn sum<T>(a: T, b: T) -> T requires add_(T, T) -> T => a + b\n",
        "const fn difference<T>(a: T, b: T) -> T\n",
        "    requires sub_(T, T) -> T && (neg_(T) -> T) {\n",
        "    let negated = -b\n",
        "    let whole = sub_(a, b)\n",
        "    return a - negated\n",
        "}\n",
        // A requirement with operands of two types, and of a type that
        // holds the parameter.
        "const fn scaled<T>(a: T, by: f64) -> list<T>\n",
        "    requires mul_(T, f64) -> T && add_(list<T>, list<T>) -> list<T> {\n",
        "    let one = mul_(a, by)\n",
        "    let ones: list<T> = [one]\n",
        // A sequence written out has no type of its own: it is read as
        // the type the requirement supplies in its place.
        "    let pair = [one] + [one]\n",
        "    let joined = add_(rhs: [a], lhs: ones)\n",
        "    return ones + ones\n",
        "}\n",
        // EXPR-2: "Named arguments use the selected public callable's
        // parameter names": the operator's, `lhs` and `rhs`.
        "const fn named<T>(a: T, b: T) -> T requires sub_(T, T) -> T {\n",
        "    let both = sub_(lhs: a, rhs: b)\n",
        "    let mixed = sub_(a, rhs: b)\n",
        "    return sub_(rhs: b, lhs: a)\n",
        "}\n",
        // The parameter may stand in the result alone.
        "operator make<O>() -> O\n",
        "const fn build<T>() -> T requires make() -> T => make()\n",
        // GEN-8: the call may write the operator's generic arguments.
        "const fn built<T>() -> T requires make() -> T => make<T>()\n",
        // With no arrow the requirement says only that the call is
        // admitted: what it gives is not known.
        "const fn loose<T>(a: T) requires add_(T, T) {\n",
        "    let unknown = add_(a, a)\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(callees(&checked, "twice"), ["add_"]);
    assert_eq!(callees(&checked, "sum"), ["add_"]);
    assert_eq!(callees(&checked, "difference"), ["neg_", "sub_", "sub_"]);
    assert_eq!(
        callees(&checked, "scaled"),
        ["mul_", "add_", "add_", "add_"]
    );
    assert_eq!(callees(&checked, "named"), ["sub_", "sub_", "sub_"]);
    assert_eq!(callees(&checked, "build"), ["make"]);
    assert_eq!(callees(&checked, "built"), ["make"]);
    // Each argument is recorded with the operator's parameter it is
    // given to: `sub_(rhs: b, lhs: a)` gives `b` to the second.
    let Some(Stmt::Return {
        value: Some(value), ..
    }) = body(&checked, "named").statements.last()
    else {
        panic!("a return with a value");
    };
    let ExprKind::Call { arguments, .. } = &value.kind else {
        panic!("a call: {:?}", value.kind);
    };
    let given: Vec<Option<usize>> = arguments
        .iter()
        .map(|argument| argument.parameter)
        .collect();
    assert_eq!(given, [Some(1), Some(0)]);
    assert_eq!(
        locals(&checked, "difference")[2..],
        ["negated: T", "whole: T"]
    );
    assert_eq!(
        locals(&checked, "scaled")[2..],
        [
            "one: T",
            "ones: list<T>",
            "pair: list<T>",
            "joined: list<T>"
        ]
    );
    assert_eq!(locals(&checked, "loose")[1..], ["unknown: _"]);
}

/// GEN-7: "choosing a specialization does not authorize unrelated
/// operations". A requirement is the call it names, supplied with the
/// types it names, and no other; one under a disjunction or a negation
/// does not hold for sure (GEN-15). GEN-16: the call is of the type
/// the requirement's arrow states, which is then what is given where
/// another type is expected (EXPR-5).
#[test]
fn a_requirement_is_the_call_it_names_and_no_other() {
    let checked = module(concat!(
        // No requirement.
        "const fn bare<T>(a: T) -> T => add_(a, a)\n",
        // Another operator's.
        "const fn other<T>(a: T) -> T requires sub_(T, T) -> T => add_(a, a)\n",
        // Other types.
        "const fn mixed<T>(a: T, n: i64) -> T requires add_(T, T) -> T => add_(a, n)\n",
        // One of two that may hold.
        "const fn either<T>(a: T) -> T\n",
        "    requires add_(T, T) -> T || sub_(T, T) -> T => add_(a, a)\n",
        // The arrow's type is the call's.
        "const fn wrong<T>(a: T) -> i64 requires add_(T, T) -> T => add_(a, a)\n",
        // Generic arguments the requirement does not agree with.
        "operator make<O>() -> O\n",
        "const fn unlike<T, U>() -> T requires make() -> T => make<U>()\n",
        // Generic arguments that agree in one part and not in another:
        // `make2<T>()` asks for a `tuple<T, _>`.
        "operator make2<A, B>() -> tuple<A, B>\n",
        "const fn parts<T, U>() requires make2() -> tuple<U, T> {\n",
        "    let agreed = make2<U>()\n",
        "    let pair = make2<T>()\n",
        "}\n",
        // A sequence that is not of the type supplied.
        "const fn lists<T>(a: T) -> list<T>\n",
        "    requires add_(list<T>, list<T>) -> list<T> => [a] + [1]\n",
        // A name the operator does not declare is a candidate's option,
        // which the requirement states and leaves out (GEN-7b, condition 5).
        "const fn option<T>(a: T) -> T\n",
        "    requires div_(T, T) -> T => div_(a, a, zero: .fail)\n",
        // A symbol is its call: `+`, `<` and a minus need theirs stated.
        "const fn plus<T>(a: T, b: T) -> T => a + b\n",
        "const fn less<T>(a: T, b: T) -> bool => a < b\n",
        "const fn minus<T>(a: T) -> T => -a\n",
        // OPS-2 gives equality two values of one type. Under OPS-12 its
        // guarded native fallback and `compare_` default do not each take
        // every `T`, so GEN-7 admits this body only with `eq_` stated.
        "const fn same<T>(a: T, b: T) -> bool requires eq_(T, T) -> bool => a == b\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:32 operator/operator.no_candidate GEN-5",
            "m.hgl:3:58 operator/operator.no_candidate GEN-5",
            "m.hgl:4:66 operator/operator.no_candidate GEN-5",
            "m.hgl:6:52 operator/operator.no_candidate GEN-5",
            "m.hgl:7:60 type/type.mismatch EXPR-5",
            "m.hgl:9:54 operator/operator.no_candidate GEN-5",
            "m.hgl:13:16 operator/operator.no_candidate GEN-5",
            "m.hgl:16:55 operator/operator.no_candidate OPS-1",
            "m.hgl:18:33 warning/requires.incomplete GEN-16i",
            "m.hgl:19:40 operator/operator.no_candidate OPS-1",
            "m.hgl:20:43 operator/operator.no_candidate OPS-2",
            "m.hgl:21:33 operator/operator.no_candidate OPS-1",
        ]
    );
}

/// GEN-5: "Match candidates against the requested output before
/// inputs". Two requirements may name one operator with the same types
/// and different results (GEN-16: "A result arrow constrains that
/// operator's result type"): the call is the one that gives what its
/// place expects, whichever is written first.
#[test]
fn a_requirement_is_chosen_by_the_result_asked_for() {
    let checked = module(concat!(
        "operator measure<V, O>(value: V) -> O\n",
        "const fn wide<T>(a: T) -> f64\n",
        "    requires measure(T) -> i64 && measure(T) -> f64 => measure(a)\n",
        "const fn narrow<T>(a: T) -> i64\n",
        "    requires measure(T) -> i64 && measure(T) -> f64 => measure(a)\n",
        "const fn either<T>(a: T) requires measure(T) -> i64 && measure(T) -> f64 {\n",
        "    let real: f64 = measure(a)\n",
        // Nothing is asked for: the two say nothing of the type (GEN-7b,
        // condition 7).
        "    let first = measure(a)\n",
        "}\n",
        // Neither gives a `str`: the first stands, and does not fit.
        "const fn neither<T>(a: T) -> str\n",
        "    requires measure(T) -> i64 && measure(T) -> f64 => measure(a)\n",
    ));
    // The one not chosen states no use (GEN-16i, condition 3).
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:14 warning/requires.unused GEN-16i",
            "m.hgl:6:35 warning/requires.unused GEN-16i",
            "m.hgl:12:56 type/type.mismatch EXPR-5",
        ]
    );
    assert_eq!(locals(&checked, "either")[1..], ["real: f64", "first: _"]);
}

/// GEN-16: "a named operator requirement tests callability with the
/// supplied types. A result arrow constrains that operator's result
/// type". GEN-5: "Match candidates against the requested output before
/// inputs, then check their conditions." A candidate that requires an
/// operation is admitted for the types that have it.
#[test]
fn a_candidates_requirement_is_tested_with_the_calls_types() {
    let checked = module(concat!(
        "operator total<T>(a: T, b: T) -> T\n",
        "impl const fn total<T>(a: T, b: T) -> T requires add_(T, T) -> T => add_(a, b)\n",
        "operator spread<T>(a: T, b: T) -> T\n",
        "impl const fn spread<T>(a: T, b: T) -> T\n",
        "    requires sub_(T, T) -> T && neg_(T) -> T => sub_(a, neg_(b))\n",
        // The arrow constrains the result: an `i64` less an `i64` is no
        // `duration`, and a `datetime` less a `datetime` is one.
        "operator apart<T>(a: T, b: T) -> duration\n",
        "impl const fn apart<T>(a: T, b: T) -> duration\n",
        "    requires sub_(T, T) -> duration => sub_(a, b)\n",
        "const fn uses(x: f64, n: i64, flag: bool, text: str, at: datetime) {\n",
        "    let real = total(x, x)\n",
        "    let whole = total(n, n)\n",
        "    let words = total(text, text)\n",
        "    let both = spread(n, n)\n",
        "    let gap = apart(at, at)\n",
        // A `bool` is not added, a `str` is not subtracted, and two
        // `i64` are not a `duration` apart.
        "    let bad1 = total(flag, flag)\n",
        "    let bad2 = spread(text, text)\n",
        "    let bad3 = apart(n, n)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:16:16 operator/operator.no_candidate GEN-5",
            "m.hgl:17:16 operator/operator.no_candidate GEN-5",
            "m.hgl:18:16 operator/operator.no_candidate GEN-5",
        ]
    );
    assert_eq!(
        locals(&checked, "uses")[5..10],
        [
            "real: f64",
            "whole: i64",
            "words: str",
            "both: i64",
            "gap: duration",
        ]
    );
}

/// GEN-8: an operator's generic value parameter "takes part in the
/// output requested ... and the default where none of them says." A
/// requirement is tested as the call it names would select: with the
/// operator's default in the output requested, and with what the
/// operator requires of its result.
#[test]
fn a_requirement_is_tested_as_its_call_would_select() {
    let checked = module(concat!(
        "operator window<T, const size: i64 = 3>(value: T) -> list<T, size>\n",
        "impl const fn window(value: f64) -> list<f64, 3> => [value, value, value]\n",
        "impl const fn window(value: f64) -> list<f64, 5> =>\n",
        "    [value, value, value, value, value]\n",
        // With no arrow the default says which list: three.
        "operator framed<T>(a: T) -> T\n",
        "impl const fn framed<T>(a: T) -> T requires window(T) => a\n",
        // The arrow says five.
        "operator wide<T>(a: T) -> T\n",
        "impl const fn wide<T>(a: T) -> T requires window(T) -> list<T, 5> => a\n",
        // No candidate gives four.
        "operator odd<T>(a: T) -> T\n",
        "impl const fn odd<T>(a: T) -> T requires window(T) -> list<T, 4> => a\n",
        // TYPE-14: an arrow that is optional still says which list.
        "operator maybe<T>(a: T) -> T\n",
        "impl const fn maybe<T>(a: T) -> T requires window(T) -> list<T, 4>? => a\n",
        // GEN-13: a default the call would take is of its parameter's
        // type as the types resolve it: `2` is no `str`.
        "operator choose<T, const fallback: T = 2>(value: T) -> T\n",
        "impl const fn choose(value: i64) -> i64 => value\n",
        "impl const fn choose(value: str) -> str => value\n",
        "operator chosen<T>(a: T) -> T\n",
        "impl const fn chosen<T>(a: T) -> T requires choose(T) -> T => a\n",
        // GEN-2: an abstract struct widens what an earlier operand
        // decided.
        "abstract struct Shape { id: i64 }\n",
        "struct Round : Shape { radius: f64 }\n",
        "operator same<T, const mode: i64 = 0>(left: T, right: T) -> T\n",
        "impl const fn same(left: Shape, right: Shape) -> Shape => left\n",
        "operator paired<A, B>(a: A, b: B) -> A\n",
        "impl const fn paired<A, B>(a: A, b: B) -> A requires same(A, B) => a\n",
        // The arrow is held to as well as the default: `count` gives an
        // `i64` whatever its `mode`, and so no `str`.
        "operator count<T, const mode: i64 = 0>(value: T) -> i64\n",
        "impl const fn count(value: bool) -> i64 => 1\n",
        "operator texted<T>(a: T) -> T\n",
        "impl const fn texted<T>(a: T) -> T requires count(T) -> str => a\n",
        "operator counted<T>(a: T) -> T\n",
        "impl const fn counted<T>(a: T) -> T requires count(T) -> i64 => a\n",
        "const fn uses(x: f64, text: str, round: Round, shape: Shape) {\n",
        "    let three = framed(x)\n",
        "    let five = wide(x)\n",
        "    let four = odd(x)\n",
        "    let none = maybe(x)\n",
        "    let whole = chosen(1)\n",
        "    let words = chosen(text)\n",
        "    let widened = paired(round, shape)\n",
        "    let no = texted(true)\n",
        "    let yes = counted(true)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:34:16 operator/operator.no_candidate GEN-5",
            "m.hgl:35:16 operator/operator.no_candidate GEN-5",
            "m.hgl:37:17 operator/operator.no_candidate GEN-5",
            "m.hgl:39:14 operator/operator.no_candidate GEN-5",
        ]
    );
    assert_eq!(
        locals(&checked, "uses")[4..],
        [
            "three: f64",
            "five: f64",
            "four: _",
            "none: _",
            "whole: i64",
            "words: _",
            "widened: Round",
            "no: _",
            "yes: bool",
        ]
    );
}

/// GEN-8: an operator's generic value parameter takes "the default
/// where none of them says", and so takes part in what a call requests.
/// GEN-7: a requirement is the call it names as that call asks: one
/// that gives another output than the call requests is not it.
#[test]
fn a_required_call_requests_what_its_defaults_say() {
    let checked = module(concat!(
        "operator window<T, const size: i64 = 3>(value: T) -> list<T, size>\n",
        // The place says five, and so does the requirement.
        "const fn five<T>(value: T) -> list<T, 5>\n",
        "    requires window(T) -> list<T, 5> => window(value)\n",
        // Nothing says the size: the default, three.
        "const fn three<T>(value: T) requires window(T) -> list<T, 3> {\n",
        "    let got = window(value)\n",
        "    let written = window<T, 3>(value)\n",
        "}\n",
        // The requirement is of five, and the call asks for three.
        "const fn other<T>(value: T) requires window(T) -> list<T, 5> {\n",
        "    let got = window(value)\n",
        "    let asked: list<T, 5> = window(value)\n",
        "}\n",
        // With no arrow the requirement is of the bare call, which asks
        // for the default: three, and not five.
        "const fn bare<T>(value: T) requires window(T) {\n",
        "    let got = window(value)\n",
        "    let wide = window<T, 5>(value)\n",
        "}\n",
        // The same holds where a requirement is evidence for a
        // candidate's: `framed` asks for the bare call.
        "operator framed<T>(a: T) -> T\n",
        "impl const fn framed<T>(a: T) -> T requires window(T) => a\n",
        "const fn by_three<T>(value: T) -> T requires window(T) -> list<T, 3> => framed(value)\n",
        "const fn by_bare<T>(value: T) -> T requires window(T) => framed(value)\n",
        "const fn by_five<T>(value: T) -> T requires window(T) -> list<T, 5> => framed(value)\n",
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:10:15 operator/operator.no_candidate GEN-5",
            "m.hgl:15:16 operator/operator.no_candidate GEN-5",
            "m.hgl:21:72 operator/operator.no_candidate GEN-5",
        ]
    );
    assert_eq!(
        locals(&checked, "three")[1..],
        ["got: list<T, 3>", "written: list<T, 3>"]
    );
    assert_eq!(
        locals(&checked, "other")[1..],
        ["got: _", "asked: list<T, 5>"]
    );
    assert_eq!(
        locals(&checked, "bare")[1..],
        ["got: list<T, 3>", "wide: _"]
    );
}

/// GEN-16b: a graph's requirement is tested against temporal and value
/// candidates, a node's and a value function's against value ones alone.
/// So `pass`, a graph, takes the `i64` that only a node answers, and what a
/// graph states makes known what a node's candidate asks (GEN-7b,
/// condition 6).
#[test]
fn a_graphs_requirement_takes_a_temporal_candidate() {
    let checked = module(concat!(
        "operator tick<V>(value: V) -> V\n",
        // A temporal candidate alone for an `i64`; a value one for an
        // `f64`.
        "impl fn tick(value: i64) -> i64 {\n",
        "    when { return value }\n",
        "}\n",
        "impl const fn tick(value: f64) -> f64 => value\n",
        "operator pass<T>(a: T) -> T\n",
        "impl fn pass<T>(a: T) -> T requires tick(T) -> T => tick(a)\n",
        "fn uses(n: i64, x: f64) -> f64 {\n",
        "    let whole = pass(n)\n",
        "    return pass(x)\n",
        "}\n",
        "operator held<T>(a: T) -> T\n",
        "impl fn held<T>(a: T) -> T requires tick(T) -> T {\n",
        "    when { return tick(a) }\n",
        "}\n",
        "fn stated<T>(a: T) -> T requires tick(T) -> T => held(a)\n",
        "fn unstated<T>(a: T) -> T => held(a)\n",
    ));
    assert_eq!(
        checked.judged(),
        ["m.hgl:18:30 operator/operator.no_candidate GEN-5"]
    );
}

/// GEN-16b, condition 5: an anonymous value function of a graph takes a value
/// candidate, whichever kind answers the graph's requirement. An `i64` has
/// both, an `f64` a temporal one alone.
#[test]
fn a_value_function_in_a_graph_takes_a_value_candidate() {
    let checked = module(concat!(
        "operator tick<V>(value: V) -> V\n",
        "impl fn tick(value: i64) -> i64 { when { return value } }\n",
        "impl const fn tick(value: i64) -> i64 => value\n",
        "impl fn tick(value: f64) -> f64 { when { return value } }\n",
        "const fn apply<T>(f: const fn(T) -> T, x: T) -> T => f(x)\n",
        "fn inside<T>(x: T) -> T requires tick(T) -> T => apply(fn(v: T) => tick(v), x)\n",
        "fn outside<T>(x: T) -> T requires tick(T) -> T => tick(x)\n",
        "fn whole(n: i64) -> i64 => inside(n)\n",
        "fn wired(n: i64) -> i64 => outside(n)\n",
        "fn real(x: f64) -> f64 => inside(x)\n",
        "fn wired_real(x: f64) -> f64 => outside(x)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:11:27 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
    assert_eq!(
        selected_in_instances(&checked, "inside"),
        ["value tick<>(i64)"]
    );
    assert_eq!(
        selected_in_instances(&checked, "outside"),
        ["temporal tick<>(i64)", "temporal tick<>(f64)"]
    );
}

/// GEN-7b, condition 5: a call that gives an option the operator itself
/// declares, a generic value parameter or a configuration one, selects its
/// candidate with it in each instance, and not the one that answers the
/// requirement that leaves it out. GEN-16i, condition 2: it is warned of,
/// whatever else a membership lists, and not where one makes it known.
#[test]
fn an_option_of_the_operator_selects_in_each_instance() {
    let checked = module(concat!(
        "enum Mode { fast, slow }\n",
        "operator paced<T, const mode: Mode = .fast>(value: T) -> T\n",
        "impl const fn paced<const mode: Mode>(value: i64) -> i64 requires mode == .fast => value\n",
        "impl const fn paced<const mode: Mode>(value: i64) -> i64 requires mode == .slow => value\n",
        "impl const fn paced<const mode: Mode>(value: f64) -> f64 requires mode == .fast => value\n",
        "const fn named<T>(value: T) -> T requires paced(T) -> T => paced{mode: .slow}(value)\n",
        "const fn placed<T>(value: T) -> T requires paced(T) -> T => paced<T, .slow>(value)\n",
        "const fn exact<T>(value: T) -> T requires paced{mode: .slow}(T) -> T => paced{mode: .slow}(value)\n",
        "const fn beside<T, U>(value: T, u: U) -> T requires paced(T) -> T && U in {i64, str} => paced{mode: .slow}(value)\n",
        "const fn listed<T>(value: T) -> T requires paced(T) -> T && T in {i64} => paced{mode: .slow}(value)\n",
        "const fn plain<T>(value: T) -> T requires paced(T) -> T => paced(value)\n",
        "const fn uses() -> i64 => named(1) + placed(1) + exact(1) + beside(1, 2) + listed(1) + plain(1)\n",
        "const fn lacks() -> f64 => named(1.5)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:60 warning/requires.incomplete GEN-16i",
            "m.hgl:8:61 warning/requires.incomplete GEN-16i",
            "m.hgl:10:89 warning/requires.incomplete GEN-16i",
            "m.hgl:14:28 operator/operator.no_candidate GEN-5",
        ],
        "{}",
        checked.report
    );
    for (function, mode) in [
        ("named", "slow"),
        ("placed", "slow"),
        ("exact", "slow"),
        ("beside", "slow"),
        ("listed", "slow"),
        ("plain", "fast"),
    ] {
        assert_eq!(
            selected_in_instances(&checked, function),
            [format!("value paced<Mode.{mode}>(i64)")],
            "{function}"
        );
    }
}

/// GEN-7: a generic body's call of a candidate that requires an
/// operation of its parameter is admitted where the body's own
/// requirements state that operation, and rejected where they do not.
/// GEN-15: "negation binds before conjunction".
#[test]
fn a_requirement_is_met_by_the_callers_own() {
    let checked = module(concat!(
        "operator total<T>(a: T, b: T) -> T\n",
        "impl const fn total<T>(a: T, b: T) -> T requires add_(T, T) -> T => add_(a, b)\n",
        "const fn stated<T>(a: T) -> T requires add_(T, T) -> T => total(a, a)\n",
        "const fn unstated<T>(a: T) -> T => total(a, a)\n",
        // OPS-12 splits equality between complementary `compare_`
        // conditions, so the caller states `eq_` itself (GEN-7).
        "operator alike<T>(a: T, b: T) -> bool\n",
        "impl const fn alike<T>(a: T, b: T) -> bool requires eq_(T, T) -> bool => a == b\n",
        "const fn compared<T>(a: T, b: T) -> bool\n",
        "    requires eq_(T, T) -> bool => alike(a, b)\n",
        // Two candidates told apart by a requirement and its negation.
        "operator describe<T>(a: T) -> str\n",
        "impl const fn describe<T>(a: T) -> str requires add_(T, T) -> T => \"added\"\n",
        "impl const fn describe<T>(a: T) -> str requires !add_(T, T) -> T => \"kept\"\n",
        "const fn uses(n: i64, flag: bool) {\n",
        "    let added = describe(n)\n",
        "    let kept = describe(flag)\n",
        "}\n",
    ));
    assert_eq!(
        checked.judged(),
        ["m.hgl:5:36 operator/operator.no_candidate GEN-5"]
    );
    assert_eq!(callees(&checked, "stated"), ["none"]);
    assert_eq!(callees(&checked, "compared"), ["none"]);
    assert_eq!(callees(&checked, "uses"), ["candidate", "candidate"]);
}

/// FN-18 and GEN-16: a named requirement supplies the ordinary operands;
/// a brace entry is type-checked in its own configuration slot.
#[test]
fn a_required_operator_accepts_well_typed_configuration() {
    let checked = module(concat!(
        "operator pick<T>{fallback: T? = null}(value: T) -> i64\n",
        "impl const fn pick{fallback: i64?}(value: i64) -> i64 => value\n",
        "impl const fn pick{fallback: bool?}(value: bool) -> i64 => 0\n",
        "const fn configured<T>(value: T) -> i64 requires pick(T) -> i64 =>\n",
        "    pick{fallback: value}(value)\n",
        "const fn bad<T>(value: T) -> i64 requires pick(T) -> i64 =>\n",
        "    pick{fallback: 1}(value)\n",
        "const fn one() -> i64 => configured(1)\n",
        "const fn zero() -> i64 => configured(true)\n",
    ));
    assert_eq!(
        checked.judged(),
        ["m.hgl:8:20 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
    // GEN-7b, condition 5: each instance selects with the option.
    assert_eq!(
        selected_in_instances(&checked, "configured"),
        ["value pick<>(i64?, i64)", "value pick<>(bool?, bool)"]
    );
}

/// GEN-16h: a requirement that names a configuration option says that the
/// operator takes it so, whatever type the operator's own parameter has for
/// every `T`. A membership of the parameter says it too (GEN-7b).
#[test]
fn a_named_configuration_option_is_held_to_its_requirement() {
    let checked = module(concat!(
        "operator pick<T>{fallback: T? = null, exact: bool = false}(value: T) -> i64\n",
        "impl const fn pick{fallback: i64?, exact: bool}(value: i64) -> i64 => value\n",
        "const fn named<T>(value: T) -> i64 requires pick{fallback: i64}(T) -> i64 =>\n",
        "    pick{fallback: 1}(value)\n",
        "const fn listed<T>(value: T) -> i64 requires pick(T) -> i64 && T in {i64} =>\n",
        "    pick{fallback: 1}(value)\n",
        // One option is named, and the other is not and does not fit.
        "const fn partly<T>(value: T) -> i64 requires pick{fallback: i64}(T) -> i64 =>\n",
        "    pick{fallback: 1, exact: 2}(value)\n",
        "const fn unnamed<T>(value: T) -> i64 requires pick{exact: bool}(T) -> i64 =>\n",
        "    pick{fallback: 1}(value)\n",
        "const fn uses() -> i64 => named(1) + listed(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:30 type/type.mismatch EXPR-5",
            "m.hgl:11:20 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
    for function in ["named", "listed"] {
        assert_eq!(
            selected_in_instances(&checked, function),
            ["value pick<>(i64?, bool, i64)"]
        );
    }
    // A candidate's own configuration type, where the operator has another.
    let checked = module(concat!(
        "operator pick<T>{fallback: bool = false}(value: T) -> i64\n",
        "impl const fn pick{fallback: i64}(value: bool) -> i64 => fallback\n",
        "const fn forward<T>(value: T) -> i64 requires pick{fallback: i64}(T) -> i64 =>\n",
        "    pick{fallback: 7}(value)\n",
        "const fn uses() -> i64 => forward(true)\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    assert_eq!(
        selected_in_instances(&checked, "forward"),
        ["value pick<>(i64, bool)"]
    );
}

/// GEN-7, FN-3: "Any body calls an operator; in a runtime body or a
/// value function the call selects a value candidate." A node's hook
/// and a graph's body are checked under their declaration's
/// requirements as a value function's is. FN-6: in a graph the
/// operation is lifted where it is given a connection.
#[test]
fn a_node_and_a_graph_are_checked_under_their_requirements() {
    let checked = module(concat!(
        "fn node_sum<T>(lhs: T, rhs: T) -> T requires add_(T, T) -> T {\n",
        "    when { return add_(lhs, rhs) }\n",
        "}\n",
        "fn graph_sum<T>(lhs: T, rhs: T) -> T requires add_(T, T) -> T {\n",
        "    let sum = lhs + rhs\n",
        "    return sum\n",
        "}\n",
        "fn graph_bare<T>(lhs: T, rhs: T) -> T => add_(lhs, rhs)\n",
        // FN-3: a connection given to a `const` parameter of the
        // operation required is rejected, as at any call.
        "operator freeze<T>(const value: T) -> T\n",
        "fn frozen<T>(x: T) -> T requires freeze(T) -> T => freeze(x)\n",
        // Given no connection, what a required operation gives may be
        // a connection or a value: a temporal candidate or a value one
        // (GEN-5). It is not settled here, and is not judged where a
        // constant is required.
        "operator source<O>() -> O\n",
        "operator width<V>(of: V) -> i64\n",
        "fn sized(value: f64, const size: i64) -> f64 => value\n",
        "fn sourced<T>(price: f64, const sample: T) -> f64\n",
        "    requires source() -> T && width(T) -> i64 {\n",
        "    let made = source()\n",
        "    let wide = width(sample)\n",
        "    return sized(price, wide)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:42 operator/operator.no_candidate GEN-5",
            "m.hgl:11:59 phase/connection.as_constant FN-3",
        ]
    );
    let unsettled: Vec<(&str, ValueCategory)> = body(&checked, "sourced").locals[2..]
        .iter()
        .map(|local| (local.name.as_str(), local.category))
        .collect();
    assert_eq!(
        unsettled,
        [
            ("made", ValueCategory::Unsettled),
            ("wide", ValueCategory::Unsettled),
        ]
    );
    assert_eq!(callees(&checked, "node_sum"), ["add_"]);
    assert_eq!(callees(&checked, "graph_sum"), ["add_"]);
    let sum = &body(&checked, "graph_sum").locals[2];
    assert_eq!(
        (sum.name.as_str(), sum.category),
        ("sum", ValueCategory::Connection)
    );
}

/// An answer as a test reads it: the candidate as `name(types)`, with
/// what answers its own requirements after it in brackets; `stated N`
/// for the enclosing declaration's requirement N; `unread`.
fn answer(checked: &Checked, answer: &Answer) -> String {
    match answer {
        Answer::Candidate {
            module,
            declaration,
            requirements,
            ..
        } => {
            let declared = &checked.program.modules[*module];
            let Some(Detail::Callable(signature)) = declared.details.get(*declaration) else {
                panic!("a candidate has a signature");
            };
            let types: Vec<String> = signature
                .parameters
                .iter()
                .map(|parameter| parameter.ty.to_string())
                .collect();
            let name = &declared.declarations[*declaration].name;
            let own: Vec<String> = requirements
                .iter()
                .map(|own| self::answer(checked, own))
                .collect();
            if own.is_empty() {
                format!("{name}({})", types.join(", "))
            } else {
                format!("{name}({}) [{}]", types.join(", "), own.join(", "))
            }
        }
        Answer::Stated(index) => format!("stated {index}"),
        Answer::Unread => "unread".to_string(),
    }
}

/// What answers the requirements of the callee of each call in `name`,
/// in the order the calls are met; and for a call of what the
/// declaration requires, `requirement N`.
fn answers(checked: &Checked, name: &str) -> Vec<String> {
    answers_in(checked, body(checked, name))
}

fn answers_in(checked: &Checked, body: &Body) -> Vec<String> {
    let mut found = Vec::new();
    hgl_analyser::hir::walk_statements(&body.statements, &mut |value| {
        let ExprKind::Call { callee, .. } = &value.kind else {
            return;
        };
        match callee {
            Callee::Function { requirements, .. } | Callee::Candidate { requirements, .. } => {
                let each: Vec<String> = requirements
                    .iter()
                    .map(|one| answer(checked, one))
                    .collect();
                found.push(each.join(", "));
            }
            Callee::Required { requirement, .. } => {
                found.push(format!("requirement {requirement}"))
            }
            Callee::Parameter { .. }
            | Callee::Anonymous(_)
            | Callee::DeferredOperator(_)
            | Callee::DeferredPackCall
            | Callee::DeferredValue
            | Callee::UnreadWithConnection
            | Callee::UnreadWithoutResult
            | Callee::Unread => found.push("none".to_string()),
        }
    });
    found
}

/// GEN-16: "a named operator requirement tests callability with the
/// supplied types ... it is tested against the operator's value
/// candidates, and holds where one most-specific value candidate takes
/// the types supplied (GEN-5)". A call of a declaration records that
/// candidate for each requirement the declaration states, so that what
/// its body requires is known for that call. GEN-15: requirements
/// joined by `&&` all hold, and each has its answer, in the order
/// written.
#[test]
fn a_call_records_what_answers_each_requirement() {
    let checked = module(concat!(
        "operator fuse<L, R, O>(lhs: L, rhs: R) -> O\n",
        "impl const fn fuse(lhs: i64, rhs: i64) -> i64 => lhs\n",
        "impl const fn fuse(lhs: str, rhs: str) -> str => lhs\n",
        "const fn twice<T>(value: T) -> T requires fuse(T, T) -> T => fuse(value, value)\n",
        "const fn whole() -> i64 => twice(1)\n",
        "const fn text() -> str => twice(\"a\")\n",
        // Two requirements, and the body's calls of each.
        "const fn both<T>(value: T) -> T requires neg_(T) -> T && (fuse(T, T) -> T) =>\n",
        "    fuse(neg_(value), value)\n",
        "const fn uses() -> i64 => both(1)\n",
        // A function that states none has none answered.
        "const fn plain(value: i64) -> i64 => value\n",
        "const fn calls() -> i64 => plain(1)\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(answers(&checked, "twice"), ["requirement 0"]);
    assert_eq!(answers(&checked, "whole"), ["fuse(i64, i64)"]);
    assert_eq!(answers(&checked, "text"), ["fuse(str, str)"]);
    // The call of `fuse` is met before its argument's call of `neg_`.
    assert_eq!(
        answers(&checked, "both"),
        ["requirement 1", "requirement 0"]
    );
    assert_eq!(answers(&checked, "uses"), ["neg_(i64), fuse(i64, i64)"]);
    assert_eq!(answers(&checked, "calls"), [""]);
}

/// GEN-16 and ERR-15: named requirements test the supplied whole types.
/// A result or nullable payload is not read to prove `compare_`, whether
/// the type is direct, in a container, or projected by `field_types`.
#[test]
fn named_requirements_keep_result_and_nullable_operands_whole() {
    let checked = module(concat!(
        "struct Box<T> { value: T }\n",
        "struct WithRes { value: result<i64, error> }\n",
        "struct WithNull { value: i64? }\n",
        "struct WithInt { value: i64 }\n",
        "operator direct_cmp<T>(a: T, b: T) -> str\n",
        "impl const fn direct_cmp<T>(a: T, b: T) -> str\n",
        "    requires compare_(T, T) -> CmpResult => \"positive\"\n",
        "impl const fn direct_cmp<T>(a: T, b: T) -> str\n",
        "    requires !compare_(T, T) => \"negative\"\n",
        "operator box_cmp<T>(a: Box<T>, b: Box<T>) -> str\n",
        "impl const fn box_cmp<T>(a: Box<T>, b: Box<T>) -> str\n",
        "    requires compare_(T, T) -> CmpResult => \"positive\"\n",
        "impl const fn box_cmp<T>(a: Box<T>, b: Box<T>) -> str\n",
        "    requires !compare_(T, T) => \"negative\"\n",
        "operator fields_cmp<S>(a: S, b: S) -> str\n",
        "impl const fn fields_cmp<S>(a: S, b: S) -> str\n",
        "    requires S in struct && each F in field_types(S) {\n",
        "        compare_(F, F) -> CmpResult\n",
        "    } => \"positive\"\n",
        "impl const fn fields_cmp<S>(a: S, b: S) -> str\n",
        "    requires S in struct && each F in field_types(S) {\n",
        "        !compare_(F, F) -> CmpResult\n",
        "    } => \"negative\"\n",
        "const fn no_compare<T>(a: T, b: T) -> bool requires !compare_(T, T) => true\n",
        "const fn whole_result(a: result<i64, error>, b: result<i64, error>) {\n",
        "    let equal = a == b\n",
        "    let unequal = a != b\n",
        "}\n",
        "const fn whole_nullable(a: i64?, b: i64?) {\n",
        "    let equal = a == b\n",
        "    let unequal = a != b\n",
        "}\n",
        "const fn direct_result(a: result<i64, error>, b: result<i64, error>) -> str => direct_cmp(a, b)\n",
        "const fn direct_nullable(a: i64?, b: i64?) -> str => direct_cmp(a, b)\n",
        "const fn direct_integer(a: i64, b: i64) -> str => direct_cmp(a, b)\n",
        "const fn box_result(a: result<i64, error>, b: result<i64, error>) -> str =>\n",
        "    box_cmp(Box(value: a), Box(value: b))\n",
        "const fn box_nullable(a: i64?, b: i64?) -> str =>\n",
        "    box_cmp(Box(value: a), Box(value: b))\n",
        "const fn box_integer(a: i64, b: i64) -> str =>\n",
        "    box_cmp(Box(value: a), Box(value: b))\n",
        "const fn fields_result(a: result<i64, error>, b: result<i64, error>) -> str =>\n",
        "    fields_cmp(WithRes(value: a), WithRes(value: b))\n",
        "const fn fields_nullable(a: i64?, b: i64?) -> str =>\n",
        "    fields_cmp(WithNull(value: a), WithNull(value: b))\n",
        "const fn fields_integer(a: i64, b: i64) -> str =>\n",
        "    fields_cmp(WithInt(value: a), WithInt(value: b))\n",
        "const fn function_result(a: result<i64, error>, b: result<i64, error>) -> bool =>\n",
        "    no_compare(a, b)\n",
        "const fn function_nullable(a: i64?, b: i64?) -> bool => no_compare(a, b)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for name in [
        "direct_result",
        "direct_nullable",
        "box_result",
        "box_nullable",
        "fields_result",
        "fields_nullable",
    ] {
        let selected = selected_sources(&checked, name);
        assert_eq!(selected.len(), 1, "{name}");
        assert!(selected[0].contains("\"negative\""), "{name}");
    }
    for name in ["direct_integer", "box_integer", "fields_integer"] {
        let selected = selected_sources(&checked, name);
        assert_eq!(selected.len(), 1, "{name}");
        assert!(selected[0].contains("\"positive\""), "{name}");
    }
}

/// A positive requirement of a generic function is unanswered for whole
/// result and nullable operands; its answer must not select a payload call.
#[test]
fn a_function_comparison_requirement_does_not_read_operands() {
    let checked = module(concat!(
        "const fn has_compare<T>(a: T, b: T) -> bool\n",
        "    requires compare_(T, T) -> CmpResult => true\n",
        "const fn bad_result(a: result<i64, error>, b: result<i64, error>) -> bool =>\n",
        "    has_compare(a, b)\n",
        "const fn bad_nullable(a: i64?, b: i64?) -> bool => has_compare(a, b)\n",
    ));
    assert_eq!(
        checked
            .judging()
            .map(|finding| finding.code.as_str())
            .collect::<Vec<_>>(),
        ["constraint/requires.unmet", "constraint/requires.unmet"],
        "{}",
        checked.report
    );
    assert_eq!(answers(&checked, "bad_result"), ["unread"]);
    assert_eq!(answers(&checked, "bad_nullable"), ["unread"]);
}

/// OPS-12 and GEN-7: a stated `compare_` supplies the Boolean comparison
/// defaults. Its result arrow also answers an unarrowed callability query,
/// including under the negation of the guarded native fallback (GEN-16).
#[test]
fn a_stated_comparison_requirement_admits_boolean_comparisons() {
    let checked = module(concat!(
        "const fn core_eq<T>(a: T, b: T) -> bool\n",
        "    requires compare_(T, T) -> CmpResult => a == b\n",
        "const fn core_ne<T>(a: T, b: T) -> bool\n",
        "    requires compare_(T, T) -> CmpResult => a != b\n",
        "const fn core_eq_no_arrow<T>(a: T, b: T) -> bool\n",
        "    requires compare_(T, T) => a == b\n",
        "operator my_cmp<L, R>(left: L, right: R) -> CmpResult\n",
        "operator my_eq<T>(a: T, b: T) -> str\n",
        "impl const fn my_eq<T>(a: T, b: T) -> str\n",
        "    requires my_cmp(T, T) -> CmpResult => \"positive\"\n",
        "impl const fn my_eq<T>(a: T, b: T) -> str\n",
        "    requires !my_cmp(T, T) => \"negative\"\n",
        "operator my_ne<T>(a: T, b: T) -> str\n",
        "impl const fn my_ne<T>(a: T, b: T) -> str\n",
        "    requires my_cmp(T, T) -> CmpResult => \"positive\"\n",
        "operator my_lt<T>(a: T, b: T) -> str\n",
        "impl const fn my_lt<T>(a: T, b: T) -> str\n",
        "    requires my_cmp(T, T) -> CmpResult => \"positive\"\n",
        "operator my_le<T>(a: T, b: T) -> str\n",
        "impl const fn my_le<T>(a: T, b: T) -> str\n",
        "    requires my_cmp(T, T) -> CmpResult => \"positive\"\n",
        "operator my_gt<T>(a: T, b: T) -> str\n",
        "impl const fn my_gt<T>(a: T, b: T) -> str\n",
        "    requires my_cmp(T, T) -> CmpResult => \"positive\"\n",
        "operator my_ge<T>(a: T, b: T) -> str\n",
        "impl const fn my_ge<T>(a: T, b: T) -> str\n",
        "    requires my_cmp(T, T) -> CmpResult => \"positive\"\n",
        "const fn use_my_eq<T>(a: T, b: T) -> str\n",
        "    requires my_cmp(T, T) -> CmpResult => my_eq(a, b)\n",
        "const fn use_my_ne<T>(a: T, b: T) -> str\n",
        "    requires my_cmp(T, T) -> CmpResult => my_ne(a, b)\n",
        "const fn use_my_lt<T>(a: T, b: T) -> str\n",
        "    requires my_cmp(T, T) -> CmpResult => my_lt(a, b)\n",
        "const fn use_my_le<T>(a: T, b: T) -> str\n",
        "    requires my_cmp(T, T) -> CmpResult => my_le(a, b)\n",
        "const fn use_my_gt<T>(a: T, b: T) -> str\n",
        "    requires my_cmp(T, T) -> CmpResult => my_gt(a, b)\n",
        "const fn use_my_ge<T>(a: T, b: T) -> str\n",
        "    requires my_cmp(T, T) -> CmpResult => my_ge(a, b)\n",
    ));
    assert_eq!(checked.judged(), NONE, "{}", checked.report);
}

/// GEN-7 and GEN-16: an unarrowed stated requirement does not supply an
/// arbitrary result. A fixed public result such as `compare_`'s is safe;
/// open-result `convert`, `measure` and a bogus `compare_` arrow reject.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn an_unarrowed_requirement_does_not_supply_an_arbitrary_result() {
    let cases = [
        concat!(
            "struct OnlyInt { v: i64 }\n",
            "impl const fn convert(value: OnlyInt) -> i64 => value.v\n",
            "const fn to_str<T>(x: T) -> str requires convert(T) -> str => convert<str>(x)\n",
            "const fn bad_convert<T>(x: T) -> str requires convert(T) => to_str(x)\n",
            "const fn boom_convert(x: OnlyInt) -> str => bad_convert(x)\n",
        ),
        concat!(
            "operator measure<T, R>(x: T) -> R\n",
            "impl const fn measure(x: i64) -> str => \"ok\"\n",
            "const fn needs_i64<T>(x: T) -> i64 requires measure(T) -> i64 => measure(x)\n",
            "const fn bad_caller<T>(x: T) -> i64 requires measure(T) => needs_i64(x)\n",
            "const fn boom() -> i64 => bad_caller(1)\n",
        ),
        concat!(
            "const fn wants_str_cmp<T>(a: T, b: T) -> bool requires compare_(T, T) -> str => true\n",
            "const fn calls_bogus<T>(a: T, b: T) -> bool requires compare_(T, T) => wants_str_cmp(a, b)\n",
            "const fn boom_cmp() -> bool => calls_bogus(1, 2)\n",
        ),
        concat!(
            "struct OnlyInt { v: i64 }\n",
            "impl const fn convert(value: OnlyInt) -> i64 => value.v\n",
            "operator show<T>(x: T) -> str\n",
            "impl const fn show<T>(x: T) -> str requires convert(T) -> str => convert<str>(x)\n",
            "const fn bad_show<T>(x: T) -> str requires convert(T) => show(x)\n",
            "const fn boom_show(x: OnlyInt) -> str => bad_show(x)\n",
        ),
        concat!(
            "abstract struct Shape { id: i64 }\n",
            "struct Circle : Shape { r: i64 }\n",
            "struct Square : Shape { s: i64 }\n",
            "operator join_shape<T>(a: T, b: T) -> T\n",
            "impl const fn join_shape(a: Shape, b: Shape) -> Shape => a\n",
            "const fn needs_circle<A, B>(a: A, b: B) -> A requires join_shape(A, B) -> A => join_shape(a, b)\n",
            "const fn caller<A, B>(a: A, b: B) -> A requires join_shape(A, B) => needs_circle(a, b)\n",
            "const fn boom(c: Circle, s: Square) -> Circle => caller(c, s)\n",
        ),
        concat!(
            "operator join_val<T>(a: T, b: T) -> T\n",
            "impl const fn join_val(a: i64?, b: i64?) -> i64? => null\n",
            "const fn needs_A<A, B>(a: A, b: B) -> list<A> requires join_val(A, B) -> A => [join_val(a, b)]\n",
            "const fn caller<A, B>(a: A, b: B) -> list<A> requires join_val(A, B) => needs_A(a, b)\n",
            "const fn boom(a: i64, b: i64?) -> list<i64> => caller(a, b)\n",
        ),
        concat!(
            "operator box_unwrap<T>(x: T?) -> list<T>\n",
            "impl const fn box_unwrap(x: i64?) -> list<i64> => [0]\n",
            "const fn needs_list<T>(x: T) -> list<T> requires box_unwrap(T) -> list<T> => box_unwrap(x)\n",
            "const fn bad<T>(x: T) -> list<T> requires box_unwrap(T) => needs_list(x)\n",
            "const fn boom(x: i64?) -> list<i64?> => bad(x)\n",
        ),
    ];
    for (index, source) in cases.into_iter().enumerate() {
        let checked = module(source);
        assert!(checked.rejected, "accepted an arbitrary result:\n{source}");
        let expected = if index == 3 {
            "operator/operator.no_candidate"
        } else {
            "constraint/requires.unmet"
        };
        assert!(
            checked
                .findings
                .iter()
                .any(|finding| finding.code == expected),
            "expected {expected}:\n{}\n{source}",
            checked.report
        );
    }
}

/// ERR-12, ERR-15 and GEN-16: a required call cannot materialize implicit
/// reads, so concrete and generic candidates alike take requirement operands
/// whole. A custom error type also keeps ERR-5's propagation check. The probe
/// is the test's own operator, with one candidate for the struct (#1136).
#[test]
fn concrete_requirement_probes_do_not_read_operands() {
    let checked = module(concat!(
        "struct OnlyInt { v: i64 }\n",
        "operator label<T>(value: T) -> str\n",
        "impl const fn label(value: OnlyInt) -> str => \"int\"\n",
        "const fn stringify<T>(x: T) -> str requires label(T) -> str => label(x)\n",
        "const fn nullable(x: OnlyInt?) -> str => stringify(x)\n",
        "const fn fallible(x: result<OnlyInt, error>) -> str => stringify(x)\n",
        "const fn custom_error(x: result<OnlyInt, str>) -> str => stringify(x)\n",
    ));
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect::<Vec<_>>(),
        [
            "constraint/requires.unmet",
            "constraint/requires.unmet",
            "constraint/requires.unmet",
        ],
        "{}",
        checked.report
    );
}

/// OPS-12 and GEN-16: concrete and generic `compare_` candidates alike do
/// not read requirement operands. Whole nullable/result equality still uses
/// the native structural fallback, including mixed numbers and custom errors.
#[test]
fn concrete_comparison_requirements_keep_operands_whole() {
    let checked = module(concat!(
        "struct Grade { score: i64 }\n",
        "impl const fn compare_(lhs: Grade, rhs: Grade) -> CmpResult => CmpResult.equivalent\n",
        "const fn no_cmp<T>(a: T, b: T) -> bool requires !compare_(T, T) => true\n",
        "const fn no_cmp_pair<L, R>(a: L, b: R) -> bool requires !compare_(L, R) => true\n",
        "const fn bytes_whole(a: bytes?, b: bytes?) -> tuple<bool, bool> => (a == b, a != b)\n",
        "const fn bytes_result_whole(a: result<bytes, error>, b: result<bytes, error>) -> tuple<bool, bool> => (a == b, a != b)\n",
        "const fn tenor_result_whole(a: result<tenor, error>, b: result<tenor, error>) -> tuple<bool, bool> => (a == b, a != b)\n",
        "const fn grade_whole(a: Grade?, b: Grade?) -> tuple<bool, bool> => (a == b, a != b)\n",
        "const fn grade_result_whole(a: result<Grade, error>, b: result<Grade, error>) -> tuple<bool, bool> => (a == b, a != b)\n",
        "const fn custom_whole(a: result<Grade, str>, b: result<Grade, str>) -> tuple<bool, bool> => (a == b, a != b)\n",
        "const fn numeric_whole(a: i64?, b: f64?) -> tuple<bool, bool> => (a == b, a != b)\n",
        "const fn numeric_result_whole(a: result<i64, error>, b: result<f64, error>) -> tuple<bool, bool> => (a == b, a != b)\n",
        "const fn no_concrete_compare(\n",
        "    bytes_result: result<bytes, error>, grade_result: result<Grade, error>,\n",
        "    octets: bytes?, grade: Grade?, integer: i64?, float: f64?,\n",
        ") -> bool => no_cmp(octets, octets) && no_cmp(bytes_result, bytes_result)\n",
        "    && no_cmp(grade, grade) && no_cmp(grade_result, grade_result)\n",
        "    && no_cmp_pair(integer, float)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let names = [
        "bytes_whole",
        "bytes_result_whole",
        "tenor_result_whole",
        "grade_whole",
        "grade_result_whole",
        "custom_whole",
        "numeric_whole",
        "numeric_result_whole",
    ];
    for name in names {
        let mut equality = 0;
        hgl_analyser::hir::walk_statements(&body(&checked, name).statements, &mut |value| {
            match &value.kind {
                ExprKind::Binary {
                    operator: BinaryOperator::Equal,
                    ..
                } => equality += 1,
                ExprKind::Call {
                    callee:
                        Callee::Candidate {
                            operator,
                            module,
                            declaration,
                            ..
                        },
                    ..
                } if checked.program.modules[operator.0].declarations[operator.1].name == "eq_" => {
                    let selected = &checked.program.modules[*module].declarations[*declaration];
                    let selected_text = checked
                        .program
                        .source(selected.at.file)
                        .expect("analysed file has source text")
                        .slice(selected.span());
                    assert!(
                        selected_text.starts_with("native impl"),
                        "whole equality must select the native fallback: {selected_text}",
                    );
                    equality += 1;
                }
                _ => {}
            }
        });
        assert_eq!(equality, 1, "{name}");
    }
}

/// ERR-5: ordering a result with a custom error still reports the required
/// propagation type, even where a concrete comparison candidate exists.
#[test]
fn concrete_comparisons_keep_custom_result_error_checks() {
    for ty in ["bytes", "i64"] {
        let checked = module(&format!(
            "const fn bad(a: result<{ty}, str>, b: result<{ty}, str>) -> bool => a < b\n"
        ));
        assert!(checked.rejected);
        assert!(
            checked
                .findings
                .iter()
                .all(|finding| finding.code == "type/result.propagation_type"),
            "{}",
            checked.report
        );
    }
}

/// GEN-7: "A generic body is checked under its stated requirements".
/// Where a call's types name a generic parameter of the declaration it
/// is written in, what that declaration states is the answer: which
/// candidate that is, is known where the declaration is called in turn.
/// A candidate that takes any one type answers for a parameter with
/// nothing stated.
#[test]
fn a_call_in_a_generic_body_is_answered_by_what_the_body_states() {
    let checked = module(concat!(
        "operator fuse<L, R, O>(lhs: L, rhs: R) -> O\n",
        "impl const fn fuse(lhs: i64, rhs: i64) -> i64 => lhs\n",
        "const fn twice<T>(value: T) -> T requires fuse(T, T) -> T => fuse(value, value)\n",
        "const fn outer<U>(value: U) -> U requires neg_(U) -> U && fuse(U, U) -> U =>\n",
        "    twice(value)\n",
        "const fn top() -> i64 => outer(2)\n",
        // Nothing stated, and a candidate for any one type.
        "operator show<T>(value: T) -> str\n",
        "impl const fn show<T>(value: T) -> str => \"\"\n",
        "const fn shown<T>(value: T) -> str requires show(T) -> str => show(value)\n",
        "const fn whatever<U>(value: U) -> str => shown(value)\n",
    ));
    assert_eq!(checked.judged(), NONE);
    assert_eq!(answers(&checked, "outer"), ["stated 1"]);
    assert_eq!(answers(&checked, "top"), ["neg_(i64), fuse(i64, i64)"]);
    assert_eq!(answers(&checked, "whatever"), ["show(T)"]);
}

/// GEN-16: the candidate that answers may state a requirement of its
/// own, which is answered with it: a `fuse` of two lists is the
/// candidate for lists, with the `fuse` of their elements.
#[test]
fn a_candidate_that_answers_has_its_own_requirements_answered() {
    let checked = module(concat!(
        "operator fuse<L, R, O>(lhs: L, rhs: R) -> O\n",
        "impl const fn fuse(lhs: i64, rhs: i64) -> i64 => lhs\n",
        "impl const fn fuse<T>(lhs: list<T>, rhs: list<T>) -> list<T>\n",
        "    requires fuse(T, T) -> T => lhs\n",
        "const fn twice<T>(value: T) -> T requires fuse(T, T) -> T => fuse(value, value)\n",
        "const fn lists() -> list<i64> => twice([1])\n",
        "const fn nested() -> list<list<i64>> => twice([[1]])\n",
        // A call of the operator itself selects the candidate, and
        // records what answers that candidate's requirement.
        "const fn direct(a: list<i64>) -> list<i64> => fuse(a, a)\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        answers(&checked, "lists"),
        ["fuse(list<T>, list<T>) [fuse(i64, i64)]"]
    );
    assert_eq!(
        answers(&checked, "nested"),
        ["fuse(list<T>, list<T>) [fuse(list<T>, list<T>) [fuse(i64, i64)]]"]
    );
    assert_eq!(answers(&checked, "direct"), ["fuse(i64, i64)"]);
}

/// GEN-16: "A requirement names a value operation, whatever declares
/// it ... So what a graph requires is what a node or a value function
/// it calls may require." Core's OPS-9: the temporal candidate of `+`
/// under `{invalid: .identity}` requires a value `add_(T, T) -> T`. A
/// graph that states the same answers it, and a call of that graph
/// selects the value candidate.
#[test]
fn a_graph_answers_a_temporal_candidates_requirement() {
    let checked = module(concat!(
        "fn identity_sum<T>(lhs: T, rhs: T) -> T\n",
        "    requires add_(T, T) -> T => lhs +{invalid: .identity} rhs\n",
        "fn wired(a: f64, b: f64) -> f64 => identity_sum(a, b)\n",
        "fn texts(a: str, b: str) -> str => identity_sum(a, b)\n",
    ));
    assert_eq!(checked.judged(), NONE);
    assert_eq!(answers(&checked, "identity_sum"), ["none"]);
    // TYPE-9: `atomic<f64>` normalizes to `f64` before matching, and a `str`'s
    // to `str`. So core's candidates for an `atomic` take both, and are more
    // specific than those that take a bare variable (GEN-12). The one of a
    // literal's type is asked of the `f64`.
    for (caller, expected, selected) in [
        (
            "wired",
            "add_(f64, f64)",
            "literal_operand(f64), sum_unless_null(T, T) [add_(f64, f64)]",
        ),
        (
            "texts",
            "add_(str, str)",
            "same_operand(T), same_operand(T), sum_unless_null(T, T) [add_(str, str)]",
        ),
    ] {
        let Some(Stmt::Return {
            value: Some(value), ..
        }) = body(&checked, caller).statements.last()
        else {
            panic!("a return with a call");
        };
        let ExprKind::Call {
            callee:
                Callee::Function {
                    module,
                    declaration,
                    generics,
                    requirements,
                    ..
                },
            ..
        } = &value.kind
        else {
            panic!("a call of identity_sum");
        };
        assert_eq!(answers(&checked, caller), [expected]);
        let (_, instance) = crate::common::instance(
            &checked.program,
            (*module, *declaration),
            generics,
            requirements,
            hgl_analyser::InstanceInputs::default(),
        )
        .expect("identity_sum has a body");
        assert_eq!(answers_in(&checked, &instance), [selected]);
    }
}

/// GEN-2 and GEN-3: a positive conjunctive equality supplies an otherwise
/// unresolved generic value at a call. Conjuncts are revisited so a known
/// value can pass through another generic. Explicit arguments still decide
/// first, a default remains a fallback, and negation or disjunction only tests
/// an already-resolved value.
#[test]
fn a_positive_value_equality_binds_a_calls_generic() {
    let checked = module(concat!(
        "const fn pinned<const N: i64 = 4>() -> i64 requires N == 3 => N\n",
        "const fn chained<const N: i64, const M: i64>() -> bool requires N == M && M == 3 => true\n",
        "const fn negated<const N: i64>() -> bool requires !(N == 3) => true\n",
        "const fn either<const N: i64>() -> bool requires N == 3 || N == 4 => true\n",
        "test inferred {\n",
        "    assert pinned() == 3\n",
        "    assert chained()\n",
        "}\n",
        "test explicit { assert pinned<3>() == 3 }\n",
        "test rejected { assert pinned<4>() == 3 }\n",
        "test not_negated { assert negated() }\n",
        "test not_either { assert either() }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:11:24 constraint/requires.unmet GEN-3",
            "m.hgl:12:27 type/generic.unresolved GEN-8",
            "m.hgl:13:26 type/generic.unresolved GEN-8",
        ],
        "{}",
        checked.report
    );
}

/// GEN-3 and GEN-7: a singleton positive type equality also checks the
/// declaration's body and the inferred result of its call.
#[test]
fn a_positive_type_equality_checks_the_declaration_body() {
    let checked = module(concat!(
        "const fn fixed<T>() -> T requires T == i64 => 7\n",
        "test bound {\n",
        "    let inferred = fixed()\n",
        "    assert type(inferred) == type(0)\n",
        "    assert inferred == 7\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-2: positive equalities propagate fallback values and decide a generic
/// before a default does. GEN-8d: a default is "the last thing tried", so
/// what the entries of a written list say of `N` stands before it.
#[test]
fn positive_value_equalities_resolve_default_interactions() {
    let checked = module(concat!(
        "const fn linked<const N: i64, const M: i64 = 3>() -> i64 requires N == M => N\n",
        "const fn sized<const N: i64 = 2>(items: list<i64, N>) -> i64 requires N == 3 => N\n",
        "test linked { assert linked() == 3 }\n",
        "test sized { assert sized([1, 2, 3]) == 3 }\n",
        "test rejected { assert sized([1, 2]) == 2 }\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:24 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-2d.4, GEN-3c, GEN-7c: an equality copies a symbolic Boolean default.
#[test]
fn equality_binds_from_a_symbolic_boolean_default() {
    let checked = module(concat!(
        "struct Box<const flag: bool> { x: i64 }\n",
        "const fn f<const m: bool, const j: bool, const k: bool = if m { true } else { false }>(x: Box<m>) -> i64 requires j == k => 1\n",
        "const fn known<const m: bool>(x: Box<m>) -> i64 => f(x)\n",
        "const fn inverse<const m: bool, const j: bool, const k: bool = if m { false } else { true }>(x: Box<m>) -> i64 requires j == k => 1\n",
        "const fn known_inverse<const m: bool>(x: Box<m>) -> i64 => inverse(x)\n",
        "const fn negated<const m: bool, const j: bool, const k: bool = if !m { true } else { false }>(x: Box<m>) -> i64 requires j == k => 1\n",
        "const fn known_negated<const m: bool>(x: Box<m>) -> i64 => negated(x)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-2 and GEN-3: defaults of generic value parameters are taken together
/// and last of all, so declared order never changes whether a call is
/// admitted or what it resolves. Two defaults an equality ties reject in
/// either declared order, equal defaults resolve a parameter nothing else
/// gives, and a struct type written bare takes its defaults together too.
#[test]
fn generic_value_defaults_are_taken_together_and_last_of_all() {
    let checked = module(concat!(
        "const fn both<const N: i64 = 2, const M: i64 = 3>() -> i64 requires N == M => N\n",
        "const fn swapped<const M: i64 = 3, const N: i64 = 2>() -> i64 requires N == M => N\n",
        "const fn three<const N: i64, const M: i64 = 3, const K: i64 = 4>() -> i64 requires N == M && N == K => N\n",
        "const fn agreed<const N: i64, const M: i64 = 3, const K: i64 = 3>() -> i64 requires N == M && N == K => N\n",
        "struct Pair<const N: i64 = 2, const M: i64 = 3> requires N == M { value: i64 }\n",
        "const fn takes(pair: Pair) -> i64 => pair.value\n",
        "test written { assert both<4>() == 4 }\n",
        "test written_swapped { assert swapped<4>() == 4 }\n",
        "test rejected_both { assert both() == 2 }\n",
        "test rejected_swapped { assert swapped() == 3 }\n",
        "test rejected_three { assert three() == 3 }\n",
        "test defaults_agree { assert agreed() == 3 }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:22 constraint/requires.unmet GEN-3",
            "m.hgl:10:29 constraint/requires.unmet GEN-3",
            "m.hgl:11:32 constraint/requires.unmet GEN-3",
            "m.hgl:12:30 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report
    );
}

/// GEN-2: equality-resolved values are propagated through dependent defaults
/// before contextual arguments take their types.
#[test]
fn positive_value_equalities_recompute_dependent_defaults() {
    let checked = module(concat!(
        "const fn dependent<const N: i64, const M: i64 = N>() -> i64 requires N == 3 => M\n",
        "const fn sized_dependent<const N: i64 = 2, const M: i64 = N>(items: list<i64, M>) -> i64 requires N == 3 => M\n",
        "test dependent { assert dependent() == 3 }\n",
        "test sized { assert sized_dependent([1, 2, 3]) == 3 }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-8d, EXPR-9: a written list says what `M` is, and the dependent
/// default the equality resolves is not taken.
#[test]
fn a_written_list_decides_a_dependent_size_before_its_default() {
    let checked = module(concat!(
        "const fn sized<const N: i64 = 2, const M: i64 = N>(items: list<i64, M>) -> i64 requires N == 3 => M\n",
        "test shorter { assert sized([1, 2]) == 2 }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-8d, EXPR-9: the same where the default follows an equality chain.
#[test]
fn a_written_list_decides_a_chained_size_before_its_default() {
    let checked = module(concat!(
        "const fn chained<const N: i64 = 2, const K: i64, const M: i64 = N>(items: list<i64, M>) -> i64 requires N == K && K == 3 => M\n",
        "test accepted { assert chained([1, 2, 3]) == 3 }\n",
        "test shorter { assert chained([1, 2]) == 2 }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-8d, EXPR-9: each of two written lists says what its own size is.
#[test]
fn each_written_list_decides_its_own_size_before_a_default() {
    let checked = module(concat!(
        "const fn pair<const N: i64 = 2, const M: i64 = N>(a: list<i64, N>, b: list<i64, M>) -> i64 requires N == 3 => M\n",
        "test shorter { assert pair([1, 2, 3], [1, 2]) == 2 }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-3: "A call of a function whose `requires` does not hold with
/// the generic arguments the call resolves is rejected". The condition
/// is a membership of a type, a comparison of a generic value
/// parameter, given or left to its default, or a named operator
/// requirement (GEN-16), and it is reported at the call. Nothing
/// answers the requirement of such a call.
#[test]
fn a_call_that_does_not_meet_its_callees_requires_is_rejected() {
    let checked = module(concat!(
        "enum Mode { fast, slow }\n",
        "const fn twice<T>(value: T) -> T requires add_(T, T) -> T => value + value\n",
        "const fn numeric<T>(value: T) -> T requires T in {i64, f64} => value\n",
        "const fn exact<T>(value: T) -> T requires T == i64 => value\n",
        "const fn pick<const mode: Mode = .fast>(value: i64) -> i64\n",
        "    requires mode == .fast => value\n",
        "const fn eager<const mode: Mode = .slow>(value: i64) -> i64\n",
        "    requires mode == .fast => value\n",
        // Each holds.
        "const fn fine() -> i64 =>\n",
        "    twice(2) + numeric(3) + exact(4) + pick(5) + pick(6, mode: .fast) + eager(7, mode: .fast)\n",
        "const fn real() -> f64 => numeric(1.5)\n",
        // No value `add_` takes two `bool`.
        "const fn neither() -> bool => twice(true)\n",
        "const fn text() -> str => numeric(\"x\")\n",
        "const fn inexact() -> f64 => exact(1.5)\n",
        "const fn slow() -> i64 => pick(1, mode: .slow)\n",
        // The equality decides before the conflicting fallback default.
        "const fn defaulted() -> i64 => eager(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:13:31 constraint/requires.unmet GEN-3",
            "m.hgl:14:27 constraint/requires.unmet GEN-3",
            "m.hgl:15:30 constraint/requires.unmet GEN-3",
            "m.hgl:16:27 constraint/requires.unmet GEN-3",
        ]
    );
    assert_eq!(answers(&checked, "neither"), ["unread"]);
}

/// GEN-3, GEN-10 and GEN-16: `each` checks every captured type, including
/// a named pack's types, and holds over an empty capture. A named
/// requirement asks for a candidate for the current type.
#[test]
fn a_call_checks_each_type_its_pack_requires() {
    let checked = module(concat!(
        "const fn all_i64<...Ts>(items: ...Ts) -> i64 requires each T in types(Ts) { T == i64 } => 0\n",
        "const fn named_i64<...Ts>(items: ...{Ts}) -> i64 requires each T in types(Ts) { T == i64 } => 0\n",
        "operator allowed<T>(x: T) -> T\n",
        "impl const fn allowed(x: i64) -> i64 => x\n",
        "const fn needs_judgment<...Ts>(items: ...Ts) -> i64\n",
        "    requires each T in types(Ts) { T == i64 && allowed(T) -> T } => 0\n",
        "const fn good() -> i64 => all_i64(1, 2)\n",
        "const fn empty() -> i64 => all_i64()\n",
        "const fn good_named() -> i64 => named_i64(an: 1, other: 2)\n",
        "const fn mixed() -> i64 => all_i64(1, true)\n",
        "const fn mixed_named() -> i64 => named_i64(an: 1, other: true)\n",
        "const fn callable() -> i64 => needs_judgment(1)\n",
        "const fn false_member() -> i64 => needs_judgment(1, \"no\")\n",
        "const fn empty_condition() -> i64 => needs_judgment()\n",
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:11:28 constraint/requires.unmet GEN-3",
            "m.hgl:12:34 constraint/requires.unmet GEN-3",
            "m.hgl:14:35 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report
    );
    assert!(
        checked
            .report
            .contains("the `requires` of `needs_judgment` does not hold for this call")
    );
}

/// GEN-7 and GEN-10: a generic caller's stated memberships prove a
/// requirement on a fixed argument or on a member of the captured pack.
#[test]
fn a_generic_body_proves_requirements_on_calls_with_packs() {
    let checked = module(concat!(
        "const fn numeric<T, ...Ts>(value: T, rest: ...Ts) -> i64\n",
        "    requires T in {i64, f64} && each R in types(Ts) { R in {i64, f64} } => 1\n",
        "const fn fixed<U>(value: U) -> i64 requires U in {i64, f64} => numeric(value, 1)\n",
        "const fn packed<U>(value: U) -> i64 requires U in {i64, f64} => numeric(1, value)\n",
        "const fn invalid<U>(value: U) -> i64 requires U in {i64, str} => numeric(1, value)\n",
    ));
    let reports = checked.summary();
    assert_eq!(reports.len(), 1, "{}", checked.report);
    assert!(reports[0].starts_with("m.hgl:6:"), "{}", checked.report);
    assert!(
        reports[0].contains("constraint/requires.unmet GEN-7"),
        "{}",
        checked.report
    );
    assert!(checked.report.contains("`U` = `str`"), "{}", checked.report);
}

/// GEN-3: "and so is an application of a struct whose `requires` does
/// not hold with its arguments": where the struct is constructed, its
/// arguments written or found from its fields (GEN-2), and where a type
/// that applies it is written, at any depth.
#[test]
fn an_application_that_does_not_meet_a_structs_requires_is_rejected() {
    let checked = module(concat!(
        "struct Sized<T> requires T in {i64, f64} { value: T }\n",
        "struct Summed<T> requires add_(T, T) -> T { value: T }\n",
        "const fn made() -> Sized<i64> => Sized(value: 1)\n",
        "const fn written() -> Sized<f64> => Sized<f64>(value: 1.5)\n",
        "const fn summed() -> Summed<i64> => Summed(value: 1)\n",
        "const fn found() -> bool {\n",
        "    let held = Sized(value: \"x\")\n",
        "    return true\n",
        "}\n",
        "const fn given() -> bool {\n",
        "    let held = Sized<str>(value: \"x\")\n",
        "    return true\n",
        "}\n",
        "const fn taken(held: Sized<str>) -> bool => true\n",
        "const fn nested(held: list<Sized<bool>>) -> bool => true\n",
        // A named operator requirement is told where the struct is
        // constructed.
        "const fn unsummed() -> bool {\n",
        "    let held = Summed(value: true)\n",
        "    return true\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:16 constraint/requires.unmet GEN-3",
            "m.hgl:12:16 constraint/requires.unmet GEN-3",
            "m.hgl:15:22 constraint/requires.unmet GEN-3",
            "m.hgl:16:23 constraint/requires.unmet GEN-3",
            "m.hgl:18:16 constraint/requires.unmet GEN-3",
        ]
    );
}

/// GEN-7: "A generic body is checked under its stated requirements". A
/// call there whose types name the body's own generic parameter leaves a
/// named operator requirement of its callee to each instance, whether or
/// not the body states it (GEN-7c, condition 6). A membership the body does
/// not state is not known to hold, and the call rejects where the body is
/// declared
/// (GEN-7: "It is judged once, where it is declared, by what its
/// `requires` states"; hhenson/hgl_spec#144).
#[test]
fn a_call_in_a_generic_body_meets_what_the_body_states() {
    let checked = module(concat!(
        "const fn twice<T>(value: T) -> T requires add_(T, T) -> T => value + value\n",
        "const fn numeric<T>(value: T) -> T requires T in {i64, f64} => value\n",
        "const fn stated<U>(value: U) -> U requires add_(U, U) -> U => twice(value)\n",
        "const fn unstated<U>(value: U) -> U => twice(value)\n",
        "const fn member<U>(value: U) -> U => numeric(value)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            // GEN-16i: `stated` states what `twice` uses.
            "m.hgl:4:44 warning/requires.unused GEN-16i",
            "m.hgl:6:38 constraint/requires.unmet GEN-7",
        ]
    );
}

/// GEN-7c, condition 6, GEN-7r: what a callee, a function or a struct, asks
/// of an operator is judged in each instance, whatever the body's
/// membership or equality lists (#2316, #2785). A listed type that every
/// call rejects is warned of, under a negated requirement too (GEN-16i).
#[test]
fn a_listed_type_answers_a_callees_operator_requirement() {
    let checked = module(concat!(
        "const fn twice<T>(a: T) -> T requires add_(T, T) -> T => a + a\n",
        "struct Sum<T> requires add_(T, T) -> T { v: T }\n",
        "operator mark<T>(v: T) -> i64\n",
        "impl const fn mark(v: i64) -> i64 => 1\n",
        "impl const fn mark(v: str) -> i64 => 2\n",
        "const fn marked<T>(a: T) -> i64 requires mark(T) -> i64 => mark(a)\n",
        "const fn unadded<T>(a: T) -> i64 requires !(add_(T, T) -> T) => 1\n",
        "const fn member<T>(a: T) -> T requires T in {i64, f64} => twice(a)\n",
        "const fn equal<T>(a: T) -> T requires T == i64 => twice(a)\n",
        "const fn through<T>(a: T) -> T requires T in {i64, f64} => member(a)\n",
        "const fn own<T>(a: T) -> i64 requires T in {i64, str} => marked(a)\n",
        "const fn held<T>(a: T) -> T requires T in {i64, f64} => Sum<T>(v: a).v\n",
        "fn wired<T>(a: T) -> T requires T in {i64, f64} => twice(a)\n",
        "const fn used() -> i64 => through(2) + equal(2) + own(\"a\") + held(1)\n",
        // Line 16: each is accepted, and a listed type that every call
        // rejects is warned of (GEN-7c, condition 6, GEN-16i).
        "const fn lacks<T>(a: T) -> T requires T in {i64, bool} => twice(a)\n",
        "const fn bare<T>(a: T) -> T => Sum<T>(v: a).v\n",
        "const fn negated<T>(a: T) -> i64 requires T in {i64, f64} => unadded(a)\n",
        // A body that states the negation meets it.
        "const fn states<T>(a: T) -> i64 requires eq_(T, T) -> bool && !(add_(T, T) -> T) => unadded(a)\n",
        "const fn stating() -> i64 => states(true)\n",
        // Line 21: the instance rejects (GEN-7r).
        "const fn no_sum() -> bool => bare(true)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:16:50 warning/requires.excluded GEN-16i",
            "m.hgl:18:49 warning/requires.excluded GEN-16i",
            "m.hgl:18:54 warning/requires.excluded GEN-16i",
            "m.hgl:19:42 warning/requires.unused GEN-16i",
            "m.hgl:21:30 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7b, GEN-16: a candidate that requires a type to lack an operator
/// takes no type the body says nothing of (#2364), by value and in a graph.
/// A listed type that lacks it, a stated call and the stated negation each
/// admit it, and so does a second candidate that takes every type.
#[test]
fn a_candidates_negated_requirement_is_not_known_of_an_open_type() {
    let checked = module(concat!(
        "operator k<T>(v: T) -> i64\n",
        "impl const fn k<T>(v: T) -> i64 requires !(add_(T, T) -> T) => 2\n",
        "operator g<T>(v: T) -> i64\n",
        "impl fn g<T>(v: T) -> i64 requires !(add_(T, T) -> T) => 2\n",
        "operator w<T>(v: T) -> i64\n",
        "impl const fn w<T>(v: T) -> i64 => 1\n",
        "impl const fn w<T>(v: list<T>) -> i64 requires !(add_(T, T) -> T) => 2\n",
        "const fn listed<U>(v: U) -> i64 requires U in {bool} => k(v)\n",
        "const fn stated<U>(v: U) -> i64 requires k(U) -> i64 => k(v)\n",
        "const fn negated<U>(v: U) -> i64 requires !(add_(U, U) -> U) => k(v)\n",
        "const fn general<U>(v: list<U>) -> i64 => w(v)\n",
        "const fn used() -> i64 => listed(true) + stated(true) + negated(true) + general([1])\n",
        // Line 14: each of these rejects.
        "const fn bare<U>(v: U) -> i64 => k(v)\n",
        "fn wired<U>(v: U) -> i64 => g(v)\n",
        "const fn lacks<U>(v: U) -> i64 requires U in {bool, i64} => k(v)\n",
        // Line 17: so does one that comes to `add_` through another operator.
        "operator mark<T>(v: T) -> i64\n",
        "impl const fn mark<T>(v: T) -> i64 requires add_(T, T) -> T => 1\n",
        "operator n<T>(v: T) -> i64\n",
        "impl const fn n<T>(v: T) -> i64 requires !(mark(T) -> i64) => 2\n",
        "const fn nested<U>(v: U) -> i64 => n(v)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:34 operator/operator.no_candidate GEN-5",
            "m.hgl:15:29 operator/operator.no_candidate GEN-5",
            "m.hgl:16:61 operator/operator.no_candidate GEN-5",
            "m.hgl:21:36 operator/operator.no_candidate GEN-5",
        ],
        "{}",
        checked.report
    );
}

/// GEN-8: "A call may supply its generic arguments as a generic
/// constructor does ... The value a call gives a generic value
/// parameter is a compile-time constant: a literal, an enum member
/// however it is written (TYPE-7), `Zero.nan` or `.nan`, a constant
/// (UNIT-13) ... or a constant expression of those". GEN-3: a
/// `requires` is held to the value however it is written and wherever
/// it is given: after the callee's name or by name, in a call, a
/// construction and a type.
#[test]
fn a_requires_is_held_to_a_generic_value_however_it_is_written() {
    let checked = module(concat!(
        "enum Mode { fast, slow }\n",
        "const SLOW: Mode = .slow\n",
        "const OFF: bool = false\n",
        "const fn pick<const enabled: bool>(value: i64) -> i64 requires enabled == true => value\n",
        "const fn moded<const mode: Mode = .fast>(value: i64) -> i64\n",
        "    requires mode == .fast => value\n",
        "const fn sized<const size: i64>(value: i64) -> i64 requires size in {2, 3} => value\n",
        "const fn named<const label: str>(value: i64) -> i64 requires label == \"a\" => value\n",
        "const fn real<const scale: f64>(value: i64) -> i64 requires scale == 1.5 => value\n",
        "struct Flag<const on: bool> requires on == true { value: i64 }\n",
        "struct Moded<const mode: Mode> requires mode == .fast { value: i64 }\n",
        // Line 13: each of these does not hold.
        "const fn a() -> i64 => pick<false>(1)\n",
        "const fn b() -> i64 => pick(1, enabled: false)\n",
        "const fn c() -> i64 => moded<.slow>(1)\n",
        "const fn d() -> i64 => moded<Mode.slow>(1)\n",
        "const fn e() -> i64 => moded<SLOW>(1)\n",
        "const fn f() -> i64 => moded(1, mode: SLOW)\n",
        "const fn g() -> i64 => sized<4>(1)\n",
        "const fn h() -> i64 => sized<1 + 3>(1)\n",
        "const fn i() -> i64 => named<\"b\">(1)\n",
        "const fn j() -> i64 => real<2.5>(1)\n",
        "const fn k() -> i64 => real(1, scale: 2.5)\n",
        "const fn l() -> i64 => pick<OFF>(1)\n",
        "const fn m(held: Flag<false>) -> i64 => 1\n",
        "const fn n(held: Moded<.slow>) -> i64 => 1\n",
        "const fn o(held: Moded<Mode.slow>) -> i64 => 1\n",
        "const fn p(held: list<Flag<false>>) -> i64 => 1\n",
        "const fn q(held: Moded<SLOW>) -> i64 => 1\n",
        "const fn r() -> i64 {\n",
        "    let held = Flag<false>(value: 1)\n",
        "    return 1\n",
        "}\n",
        "const fn s() -> i64 {\n",
        "    let held = Moded<SLOW>(value: 1)\n",
        "    return 1\n",
        "}\n",
        // Each of these holds.
        "const fn fine(x: Flag<true>, y: Moded<.fast>, z: Moded<Mode.fast>) -> i64 =>\n",
        "    pick<true>(1) + moded<.fast>(1) + moded<Mode.fast>(1) + moded(1) + sized<2>(1)\n",
        "    + named<\"a\">(1) + real<1.5>(1) + Flag<true>(value: 1).value\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:13:24 constraint/requires.unmet GEN-3",
            "m.hgl:14:24 constraint/requires.unmet GEN-3",
            "m.hgl:15:24 constraint/requires.unmet GEN-3",
            "m.hgl:16:24 constraint/requires.unmet GEN-3",
            "m.hgl:17:24 constraint/requires.unmet GEN-3",
            "m.hgl:18:24 constraint/requires.unmet GEN-3",
            "m.hgl:19:24 constraint/requires.unmet GEN-3",
            "m.hgl:20:24 constraint/requires.unmet GEN-3",
            "m.hgl:21:24 constraint/requires.unmet GEN-3",
            "m.hgl:22:24 constraint/requires.unmet GEN-3",
            "m.hgl:23:24 constraint/requires.unmet GEN-3",
            "m.hgl:24:24 constraint/requires.unmet GEN-3",
            "m.hgl:25:18 constraint/requires.unmet GEN-3",
            "m.hgl:26:18 constraint/requires.unmet GEN-3",
            "m.hgl:27:18 constraint/requires.unmet GEN-3",
            "m.hgl:28:18 constraint/requires.unmet GEN-3",
            "m.hgl:29:18 constraint/requires.unmet GEN-3",
            "m.hgl:31:16 constraint/requires.unmet GEN-3",
            "m.hgl:35:16 constraint/requires.unmet GEN-3",
        ]
    );
}

/// GEN-3: a function, and a struct, with no generic parameter may
/// state a `requires` of types it names itself, and a call, a
/// construction and a written type are held to it.
#[test]
fn a_requires_with_no_generic_parameter_is_held_too() {
    let checked = module(concat!(
        "const fn blocked(value: i64) -> i64 requires add_(bool, bool) -> bool => value\n",
        "const fn open(value: i64) -> i64 requires add_(i64, i64) -> i64 => value + value\n",
        "fn node_blocked(value: i64) -> i64 requires add_(bool, bool) -> bool {\n",
        "    when { return value }\n",
        "}\n",
        "struct Shut requires add_(bool, bool) -> bool { value: i64 }\n",
        "struct Ajar requires add_(i64, i64) -> i64 { value: i64 }\n",
        // Line 9.
        "const fn a() -> i64 => blocked(1)\n",
        "const fn b() -> i64 => open(1)\n",
        "fn c(value: i64) -> i64 => node_blocked(value)\n",
        "const fn d() -> i64 => Shut(value: 1).value\n",
        "const fn e() -> i64 => Ajar(value: 1).value\n",
        "const fn f(held: Shut, other: Ajar) -> i64 => 1\n",
        "test g {\n",
        "    let seen = eval node_blocked(value: [1])\n",
        "}\n",
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:9:24 constraint/requires.unmet GEN-3",
            "m.hgl:11:28 constraint/requires.unmet GEN-3",
            "m.hgl:12:24 constraint/requires.unmet GEN-3",
            "m.hgl:14:18 constraint/requires.unmet GEN-3",
            "m.hgl:16:21 constraint/requires.unmet GEN-3",
        ]
    );
}

/// GEN-3, GEN-16: a struct's named operator requirement is told
/// wherever a type that applies it is written: in a function's
/// signature, a struct's field, an operator's and a native function's
/// parameters. GEN-7: where its argument is a generic parameter of the
/// declaration that writes it, it holds where that declaration states
/// it.
#[test]
fn a_structs_operator_requirement_is_told_where_its_type_is_written() {
    let checked = module(concat!(
        "struct Summed<T> requires add_(T, T) -> T { value: T }\n",
        // Each of these holds.
        "const fn whole(held: Summed<i64>) -> i64 => 1\n",
        "const fn stated<U>(held: Summed<U>) -> i64 requires add_(U, U) -> U => 1\n",
        "struct Stated<U> requires add_(U, U) -> U { held: Summed<U> }\n",
        // Line 6: each of these does not, but for the two that name a
        // generic parameter, which an instance judges (GEN-7r, condition 3).
        "const fn flags(held: Summed<bool>) -> i64 => 1\n",
        "const fn unstated<U>(held: Summed<U>) -> i64 => 1\n",
        "struct Holder { held: Summed<bool> }\n",
        "struct Unstated<U> { held: Summed<U> }\n",
        "operator through(held: Summed<bool>) -> bool\n",
        "native const fn outside(held: Summed<bool>) -> bool\n",
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:6:22 constraint/requires.unmet GEN-3",
            "m.hgl:8:23 constraint/requires.unmet GEN-3",
            "m.hgl:10:24 constraint/requires.unmet GEN-3",
            "m.hgl:11:31 constraint/requires.unmet GEN-3",
        ]
    );
}

/// GEN-16, OPS-9: a candidate that gives a `T?` answers no requirement for
/// a type built from the body's parameter, which is never a `?`. So a body
/// that states `add_` of it adds with `.identity` (hgl_core#819, #2771).
#[test]
fn identity_arithmetic_takes_a_type_built_from_the_bodys_parameter() {
    let checked = module(concat!(
        "struct Box<T> { v: T }\n",
        "fn bare<T>(a: T, b: T) -> T\n",
        "    requires add_(T, T) -> T => a +{invalid: .identity} b\n",
        "fn total<T>(a: list<T>, b: list<T>) -> list<T>\n",
        "    requires add_(list<T>, list<T>) -> list<T> => a +{invalid: .identity} b\n",
        "fn boxed<T>(a: Box<T>, b: Box<T>) -> Box<T>\n",
        "    requires add_(Box<T>, Box<T>) -> Box<T> => a +{invalid: .identity} b\n",
    ));
    assert!(!checked.rejected, "{}", checked.report);
}

/// GEN-4, GEN-7b, GEN-16: an operator whose own `requires` is false of the
/// types asked has no candidate for them, whatever the body's parameter
/// stands for, so the negated requirement holds (#2771).
#[test]
fn an_operators_false_requires_refuses_every_candidate_of_an_open_type() {
    let checked = module(concat!(
        "operator mark<A, T>(a: A, v: T) -> i64 requires A in {i64, str}\n",
        "impl const fn mark<A, T>(a: A, v: T) -> i64 => 1\n",
        "const fn need<A, T>(a: A, v: T) -> i64 requires !(mark(A, T) -> i64) => 1\n",
        "const fn relay<U>(v: U) -> i64 => need(true, v)\n",
        "const fn lists<U>(v: list<U>) -> i64 => need(true, v)\n",
        "const fn used() -> i64 => relay(1) + lists([1])\n",
        // Line 8: the operator takes an `i64`, and its candidate every type.
        // The call that makes the instance is rejected (GEN-7r).
        "const fn taken<U>(v: U) -> i64 => need(1, v)\n",
        "const fn asked() -> i64 => taken(true)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:9:28 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-3, GEN-5, GEN-7b, GEN-7c, GEN-16: no `list<U>` is an `i64` or a `str`,
/// whatever U is. So a call of an operator that asks for one of them has no
/// candidate where the body is declared, and a requirement that nothing
/// answers it holds (#2783).
#[test]
fn a_type_built_from_the_bodys_parameter_is_told_apart_from_another() {
    for asked in ["T in {i64, str}", "T == i64", "i64 == T"] {
        let checked = module(&format!(
            "operator mark<T>(v: T) -> i64 requires {asked}\n\
             impl const fn mark<T>(v: T) -> i64 => 1\n\
             const fn need<T>(v: T) -> i64 requires !(mark(T) -> i64) => 1\n\
             const fn bare<U>(v: list<U>) -> i64 => mark(v)\n\
             const fn relay<U>(v: list<U>) -> i64 => need(v)\n\
             const fn used() -> i64 => relay([1])\n"
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:5:40 operator/operator.no_candidate GEN-5"],
            "{asked}: {}",
            checked.report
        );
    }
}

/// GEN-3, GEN-7c: a relation is told false of a caller's type only where no
/// instance makes the two one type: `delta<U>` and the delta of a window of U
/// may each be an `i64` (TYPE-16), and a pack may hold any number of types
/// (GEN-10, GEN-30) (#2783).
#[test]
fn a_type_that_an_instance_can_make_the_other_is_not_told_apart() {
    let source = |other: &str, generics: &str, ty: &str| {
        format!(
            "const fn need<T>(v: T) -> i64 requires T != {other} => 1\n\
             const fn relay<{generics}>(v: {ty}) -> i64 => need(v)\n"
        )
    };
    for (other, generics, ty) in [
        ("i64", "U", "U"),
        ("i64", "U", "delta<U>"),
        ("i64", "U", "delta<rolling_window<U, 5>>"),
        ("list<i64>", "U", "list<U>"),
        ("tuple<i64, str>", "U, V", "tuple<U, V>"),
        ("tuple<i64, str>", "...Us", "tuple<...Us>"),
        ("tuple<list<i64>, str>", "...Us", "tuple<...list<Us>>"),
    ] {
        let checked = module(&source(other, generics, ty));
        let codes: Vec<_> = (checked.findings.iter())
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(
            codes,
            ["constraint/requires.unmet"],
            "{ty} and {other}: {}",
            checked.report
        );
    }
    for (other, generics, ty) in [
        ("i64", "U", "list<U>"),
        ("i64", "U", "U?"),
        ("i64", "U", "delta<set<U>>"),
        ("list<i64>", "U", "list<list<U>>"),
        ("tuple<i64, str>", "U", "tuple<bool, U>"),
        ("list<i64>", "...Us", "tuple<...Us>"),
    ] {
        let checked = module(&source(other, generics, ty));
        assert!(!checked.rejected, "{ty} and {other}: {}", checked.report);
    }
}

/// GEN-7b, GEN-7c: a recursive generic candidate keeps substituted compound
/// types that mention its own generic parameters when checking its `requires`
/// (`!=`, `!(==)`, `==`, and alongside option guards) (#3063).
#[test]
fn a_recursive_candidate_requires_keeps_substituted_compound_types() {
    for guard in ["Box<V> != i64", "!(Box<V> == i64)"] {
        let checked = module(&format!(
            "struct Box<X> {{ value: X }}\n\
             operator depth<V>(value: V, n: i64) -> i64\n\
             impl const fn depth<V>(value: V, n: i64) -> i64 requires {guard} {{\n\
                 if n <= 0 {{ return 1 }}\n\
                 return depth(Box(value: value), n - 1)\n\
             }}\n"
        ));
        assert!(!checked.rejected, "{guard}: {}", checked.report);
    }

    let step = module(concat!(
        "operator step<A, B>(a: A, b: B, n: i64) -> i64\n",
        "impl const fn step<A, B>(a: A, b: B, n: i64) -> i64 requires A == list<B> {\n",
        "    if n <= 0 { return 1 }\n",
        "    let xs: list<B> = [b]\n",
        "    return step(xs, b, n - 1)\n",
        "}\n",
        "const fn used() -> i64 => step([1], 1, 2)\n",
    ));
    assert!(!step.rejected, "{}", step.report);

    // Shadowed parameter name in a non-recursive caller and option guard alongside
    // a recursive compound-type `requires` both remain accepted.
    let combined = module(concat!(
        "enum Mode { fast, slow }\n",
        "struct Box<X> { value: X }\n",
        "operator non_int<V>(value: V) -> i64\n",
        "impl const fn non_int<V>(value: V) -> i64 requires Box<V> != i64 => 1\n",
        "const fn caller<V>(value: V) -> i64 => non_int(value)\n",
        "operator opt_depth<V, const mode: Mode = .fast>(value: V, n: i64) -> i64\n",
        "impl const fn opt_depth<V, const mode: Mode = .fast>(value: V, n: i64) -> i64\n",
        "    requires mode == .fast && Box<V> != i64\n",
        "{\n",
        "    if n <= 0 { return 1 }\n",
        "    return opt_depth(Box(value: value), n - 1)\n",
        "}\n",
    ));
    assert!(!combined.rejected, "{}", combined.report);
}

/// GEN-5, GEN-7b, GEN-7c: preserving symbolic compound types in recursive
/// candidate admission does not admit unmet `requires`, types that an instance
/// can still equate, shadowed unstated parameters, or unsupplied (`NoResult`)
/// parameters (#3063).
#[test]
fn a_recursive_candidate_requires_still_rejects_unmet_and_unsupplied() {
    let unmet_eq = module(concat!(
        "struct Box<X> { value: X }\n",
        "operator bad_eq<V>(value: V, n: i64) -> i64\n",
        "impl const fn bad_eq<V>(value: V, n: i64) -> i64 requires Box<V> == i64 {\n",
        "    if n <= 0 { return 1 }\n",
        "    return bad_eq(Box(value: value), n - 1)\n",
        "}\n",
    ));
    assert_eq!(
        unmet_eq.summary(),
        ["m.hgl:6:12 operator/operator.no_candidate GEN-5"],
        "{}",
        unmet_eq.report
    );

    let unmet_step = module(concat!(
        "operator bad_step<A, B>(a: A, b: B, n: i64) -> i64\n",
        "impl const fn bad_step<A, B>(a: A, b: B, n: i64) -> i64 requires A == list<B> {\n",
        "    if n <= 0 { return 1 }\n",
        "    let xs: list<A> = [a]\n",
        "    return bad_step(xs, b, n - 1)\n",
        "}\n",
    ));
    assert_eq!(
        unmet_step.summary(),
        ["m.hgl:6:12 operator/operator.no_candidate GEN-5"],
        "{}",
        unmet_step.report
    );

    // `list<V>` can still meet `list<i64>` (when `V = i64`), so `V != list<i64>`
    // does not prove `list<V> != list<i64>`.
    let may_meet = module(concat!(
        "operator bad_list<V>(value: V, n: i64) -> i64\n",
        "impl const fn bad_list<V>(value: V, n: i64) -> i64 requires V != list<i64> {\n",
        "    if n <= 0 { return 1 }\n",
        "    return bad_list([value], n - 1)\n",
        "}\n",
    ));
    assert_eq!(
        may_meet.summary(),
        ["m.hgl:5:12 operator/operator.no_candidate GEN-5"],
        "{}",
        may_meet.report
    );

    // Truly unsupplied callee generic parameter in a recursive self-call
    // must stay unknown rather than being confused with the caller's own `U`.
    let unsupplied = module(concat!(
        "operator make<T, U>(x: T, n: i64) -> U?\n",
        "impl const fn make<T, U>(x: T, n: i64) -> U? requires U != i64 {\n",
        "    if n <= 0 { return null }\n",
        "    let ignored = make(x, n - 1)\n",
        "    return null\n",
        "}\n",
    ));
    assert_eq!(
        unsupplied.summary(),
        ["m.hgl:5:19 operator/operator.no_candidate GEN-5"],
        "{}",
        unsupplied.report
    );

    // Shadowed parameter name in a non-recursive caller without stating the bound.
    let shadowed = module(concat!(
        "operator non_int<V>(value: V) -> i64\n",
        "impl const fn non_int<V>(value: V) -> i64 requires V != i64 => 1\n",
        "const fn caller<V>(value: V) -> i64 => non_int(value)\n",
    ));
    assert_eq!(
        shadowed.summary(),
        ["m.hgl:4:40 operator/operator.no_candidate GEN-5"],
        "{}",
        shadowed.report
    );
}

/// GEN-7c, TYPE-9, TYPE-14: a nullable atomic payload can become the
/// same nullable type as the other operand.
#[test]
fn a_nullable_atomic_payload_can_meet_a_nullable_type() {
    for (ty, rejects) in [("i64?", true), ("list<i64>?", false)] {
        for condition in ["A != B?", "B? != A"] {
            let checked = module(&format!(
                "fn keep<A, B>(b: B, a: A) -> i64 requires {condition} => 1\n\
                 fn outer<U>(xs: atomic<U?>, n: {ty}) -> i64 => keep<{ty}, atomic<U?>>(xs, n)\n"
            ));
            assert_eq!(
                checked.findings.len(),
                if rejects { 1 } else { 0 },
                "{}",
                checked.report
            );
            if rejects {
                assert_eq!(checked.findings[0].code, "constraint/requires.unmet");
            }
        }

        let checked = module(&format!(
            "operator keep<A, B>(b: B, a: A) -> i64\n\
             impl fn keep<A, B>(b: B, a: A) -> i64 requires !(A in {{B?, str}}) => 1\n\
             fn outer<U>(xs: atomic<U?>, n: {ty}) -> i64 => keep<{ty}, atomic<U?>>(xs, n)\n"
        ));
        assert_eq!(
            checked.findings.len(),
            if rejects { 1 } else { 0 },
            "{}",
            checked.report
        );
        if rejects {
            assert_eq!(checked.findings[0].code, "operator/operator.no_candidate");
        }
    }
}

/// GEN-7c, TYPE-9, TYPE-14: inferring A and B from the operands must
/// preserve the possible overlap in both kinds of const call.
#[test]
fn inferred_nullable_atomic_arguments_do_not_prove_disjointness() {
    let checked = module(concat!(
        "const fn keep_fn<A, B>(a: A, b: B) -> i64 requires A != B? => 1\n",
        "const fn outer_fn<U>(xs: atomic<U?>, n: i64?) -> i64 => keep_fn(n, xs)\n",
        "operator keep_op<A, B>(a: A, b: B) -> i64\n",
        "impl const fn keep_op<A, B>(a: A, b: B) -> i64 requires !(A in {B?, str}) => 1\n",
        "const fn outer_op<U>(xs: atomic<U?>, n: i64?) -> i64 => keep_op(n, xs)\n",
    ));
    // FN-1 also rejects the atomic input in a value function. Check that
    // the inferred call itself is rejected during declaration checking.
    for (line, code) in [
        ("m.hgl:3:", "constraint/requires.unmet"),
        ("m.hgl:6:", "operator/operator.no_candidate"),
    ] {
        assert!(
            checked
                .findings
                .iter()
                .any(|finding| finding.at.starts_with(line) && finding.code == code),
            "{}",
            checked.report
        );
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

/// GEN-3, GEN-16: a struct's operator requirement that waits for a
/// candidate's own `requires` is told for each instance, and is not
/// refused where the struct is applied with the body's parameter.
#[test]
fn a_structs_requirement_that_waits_for_a_candidate_is_told_per_instance() {
    let checked = module(concat!(
        "operator shown<T>(x: T) -> str\n",
        "impl const fn shown<T>(x: T) -> str requires T == str => \"s\"\n",
        "struct Only<T> requires shown(T) -> str { v: T }\n",
        "struct Outer<T> { held: Only<T>? }\n",
        "const fn holds(held: Outer<str>?) -> i64 => 1\n",
        "const fn lacks(held: Outer<i64>?) -> i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:7:22 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-2: "a generic value parameter that nothing says anything of
/// takes its default". A positive equality supplies a named call's value
/// first, and a construction's (GEN-2d, #1117). Otherwise GEN-3 holds a
/// `requires` to a default, where it names a constant (UNIT-13) or is an
/// expression of constants: for a written type that leaves the parameter out.
#[test]
fn a_requires_is_held_to_a_default_that_names_a_constant() {
    let checked = module(concat!(
        "enum Mode { fast, slow }\n",
        "const SLOW: Mode = .slow\n",
        "const OFF: bool = false\n",
        "const ON: bool = true\n",
        "const TWO: i64 = 2\n",
        "const fn pick<const enabled: bool = OFF>(value: i64) -> i64\n",
        "    requires enabled == true => value\n",
        "const fn keep<const enabled: bool = ON>(value: i64) -> i64\n",
        "    requires enabled == true => value\n",
        "const fn moded<const mode: Mode = SLOW>(value: i64) -> i64\n",
        "    requires mode == .fast => value\n",
        "const fn plus<const size: i64 = TWO + 1>(value: i64) -> i64 requires size == 2 => value\n",
        "struct Flag<const on: bool = OFF> requires on == true { value: i64 }\n",
        "struct Lit<const on: bool = ON> requires on == true { value: i64 }\n",
        "struct Wide<const size: i64 = TWO + 1> requires size == 2 { value: i64 }\n",
        "struct Exact<const size: i64> requires size == 2 { value: i64 }\n",
        // Line 18: these equalities decide before the call defaults.
        "const fn a() -> i64 => pick(1)\n",
        "const fn b() -> i64 => moded(1)\n",
        "const fn c() -> i64 => plus(1)\n",
        // These supplied arguments do not hold. Lines 23 and 24 are the
        // `Flag<true>` and the `Wide<2>` that their `requires` binds.
        "const fn d() -> i64 => plus<TWO + 2>(1)\n",
        "const fn e() -> i64 => plus(1, size: TWO * 2)\n",
        "const fn f() -> i64 => Flag(value: 1).value\n",
        "const fn g() -> i64 => Wide(value: 1).value\n",
        "const fn h() -> i64 => Exact<TWO + 1>(value: 1).value\n",
        "const fn i(held: Flag) -> i64 => 1\n",
        "const fn j(held: Wide) -> i64 => 1\n",
        "const fn k(held: Exact<TWO + 1>) -> i64 => 1\n",
        "struct Holder { held: Flag }\n",
        // Each of these holds.
        "const fn fine(held: Lit, exact: Exact<TWO>, sum: Exact<1 + 1>) -> i64 =>\n",
        "    keep(1) + pick(1, enabled: true) + pick<ON>(1) + plus<TWO>(1) + plus(1, size: TWO)\n",
        "    + Lit(value: 1).value + Flag<ON>(value: 1).value\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:21:24 constraint/requires.unmet GEN-3",
            "m.hgl:22:24 constraint/requires.unmet GEN-3",
            "m.hgl:25:24 constraint/requires.unmet GEN-3",
            "m.hgl:26:18 constraint/requires.unmet GEN-3",
            "m.hgl:27:18 constraint/requires.unmet GEN-3",
            "m.hgl:28:18 constraint/requires.unmet GEN-3",
            "m.hgl:29:23 constraint/requires.unmet GEN-3",
        ]
    );
}

/// GEN-2: "A struct application supplies all or none". A type that
/// writes a struct's generic value is held to what it writes, however
/// that is spelled, and never to the parameter's default; one that
/// writes none is held to the default. Each application in a type is
/// read for itself.
#[test]
fn a_written_argument_of_a_type_is_not_taken_for_the_default() {
    let checked = module(concat!(
        "enum Mode { fast, slow }\n",
        "const SLOW: Mode = .slow\n",
        "const FAST: Mode = .fast\n",
        "const TWO: i64 = 2\n",
        "struct Pick<const mode: Mode = SLOW> requires mode == .fast { value: i64 }\n",
        "struct Wide<const size: i64 = TWO + 1> requires size == 2 { value: i64 }\n",
        // Each of these holds: what is written is what counts.
        "const fn a(held: Pick<Mode.fast>) -> i64 => 1\n",
        "const fn b(held: Pick<.fast>) -> i64 => 1\n",
        "const fn c(held: Pick<FAST>) -> i64 => 1\n",
        "const fn d(held: Wide<TWO>) -> i64 => 1\n",
        "const fn e(held: tuple<Pick<FAST>, Wide<2>>) -> i64 => 1\n",
        // Line 13: each of these does not.
        "const fn f(held: Pick) -> i64 => 1\n",
        "const fn g(held: Pick<Mode.slow>) -> i64 => 1\n",
        "const fn h(held: Pick<SLOW>) -> i64 => 1\n",
        "const fn i(held: Wide) -> i64 => 1\n",
        "const fn j(held: Wide<TWO + 1>) -> i64 => 1\n",
        "const fn k(held: tuple<Pick<FAST>, Pick>) -> i64 => 1\n",
        "const fn l(held: tuple<Pick, Pick<FAST>>) -> i64 => 1\n",
        // TYPE-7: an enum's member "however it is written", its
        // constructor among the ways.
        "const fn m(held: Pick<Mode(\"slow\")>) -> i64 => 1\n",
        "const fn n(held: Pick<Mode(1)>) -> i64 => 1\n",
        "const fn o(held: Pick<(Mode.slow)>) -> i64 => 1\n",
        "const fn p(held: list<Pick<Mode(\"slow\")>>) -> i64 => 1\n",
        "const fn q() -> i64 => Pick<Mode(\"slow\")>(value: 1).value\n",
        "const fn fine(held: Pick<Mode(\"fast\")>, other: Pick<Mode(0)>) -> i64 =>\n",
        "    Pick<Mode(\"fast\")>(value: 1).value\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:13:18 constraint/requires.unmet GEN-3",
            "m.hgl:14:18 constraint/requires.unmet GEN-3",
            "m.hgl:15:18 constraint/requires.unmet GEN-3",
            "m.hgl:16:18 constraint/requires.unmet GEN-3",
            "m.hgl:17:18 constraint/requires.unmet GEN-3",
            "m.hgl:18:18 constraint/requires.unmet GEN-3",
            "m.hgl:19:18 constraint/requires.unmet GEN-3",
            "m.hgl:20:18 constraint/requires.unmet GEN-3",
            "m.hgl:21:18 constraint/requires.unmet GEN-3",
            "m.hgl:22:18 constraint/requires.unmet GEN-3",
            "m.hgl:23:18 constraint/requires.unmet GEN-3",
            "m.hgl:24:24 constraint/requires.unmet GEN-3",
        ]
    );
}

/// UNIT-13: a constant "names one ordinary value". TYPE-7: an enum's
/// member is one "however it is written". A constant of an enum is the
/// member its expression names, read where the constant is declared:
/// `Mode.slow`, `Mode("slow")`, `Mode(1)`, or another constant, which
/// is followed. GEN-3: a `requires` is held to it wherever the constant
/// is given.
#[test]
fn a_requires_is_held_to_a_constant_however_its_value_is_written() {
    let checked = module(concat!(
        "enum Mode { fast, slow }\n",
        "const A: Mode = Mode.slow\n",
        "const B: Mode = Mode(\"slow\")\n",
        "const C: Mode = Mode(1)\n",
        "const D: Mode = A\n",
        "const E: Mode = (Mode.slow)\n",
        "const OFF: bool = false\n",
        "const STILL_OFF: bool = OFF\n",
        "const F1: Mode = Mode.fast\n",
        "const F2: Mode = Mode(\"fast\")\n",
        "const F3: Mode = F1\n",
        "const fn pick<const mode: Mode = .fast>(value: i64) -> i64\n",
        "    requires mode == .fast => value\n",
        "const fn flag<const on: bool>(value: i64) -> i64 requires on == true => value\n",
        "struct Pick<const mode: Mode = A> requires mode == .fast { value: i64 }\n",
        // Line 17: each of these does not hold.
        "const fn a() -> i64 => pick<A>(1)\n",
        "const fn b() -> i64 => pick<B>(1)\n",
        "const fn c() -> i64 => pick<C>(1)\n",
        "const fn d() -> i64 => pick<D>(1)\n",
        "const fn e() -> i64 => pick(1, mode: E)\n",
        "const fn f() -> i64 => flag<STILL_OFF>(1)\n",
        "const fn g(held: Pick<B>) -> i64 => 1\n",
        "const fn h(held: Pick) -> i64 => 1\n",
        // Each of these holds.
        "const fn fine(held: Pick<F2>) -> i64 => pick<F1>(1) + pick<F2>(1) + pick(1, mode: F3)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:17:24 constraint/requires.unmet GEN-3",
            "m.hgl:18:24 constraint/requires.unmet GEN-3",
            "m.hgl:19:24 constraint/requires.unmet GEN-3",
            "m.hgl:20:24 constraint/requires.unmet GEN-3",
            "m.hgl:21:24 constraint/requires.unmet GEN-3",
            "m.hgl:22:24 constraint/requires.unmet GEN-3",
            "m.hgl:23:18 constraint/requires.unmet GEN-3",
            "m.hgl:24:18 constraint/requires.unmet GEN-3",
        ]
    );
}

/// GEN-16 and GEN-3: a requirement holds where a candidate takes the
/// types, and a candidate takes them where its `requires` holds. A test
/// that comes back to a requirement still being tested shows nothing:
/// `text(T?)` requiring `text(T)` with `bytes` for `T` is no candidate
/// for `bytes` (#1073), directly or through another operator. Where
/// another way holds, the call is clean. Each rejection names the
/// candidate the test left out and the requirement that came back to it.
#[test]
fn a_requirement_that_comes_back_to_itself_does_not_hold() {
    let checked = module(concat!(
        "operator text<T>(value: T) -> str\n",
        "impl const fn text(value: i64) -> str => \"i64\"\n",
        "impl const fn text<T>(value: T?) -> str requires text(T) -> str => \"nullable\"\n",
        // Line 5.
        "const fn raw_bytes(value: bytes) -> str => text(value)\n",
        "const fn one(value: i64) -> str => text(value)\n",
        "const fn some(value: i64?) -> str => text(value)\n",
        "operator a<T>(value: T) -> str\n",
        "operator b<T>(value: T) -> str\n",
        "impl const fn a(value: i64) -> str => \"a\"\n",
        // This direct whole-nullable candidate is another way that holds
        // without generic payload inference in the recursive requirement.
        "impl const fn a(value: i64?) -> str => \"a nullable\"\n",
        "impl const fn a<T>(value: T?) -> str requires b(T) -> str => \"a?\"\n",
        "impl const fn b<T>(value: T) -> str requires a(T?) -> str => \"b\"\n",
        // Line 13.
        "const fn mutual(value: bytes) -> str => a(value)\n",
        "const fn mutual_held(value: i64) -> str => b(value)\n",
        "const fn generic<U>(value: U?) -> str requires text(U) -> str => text(value)\n",
        "const fn generic_held(value: i64?) -> str => generic(value)\n",
        // Line 17.
        "const fn generic_raw(value: bytes?) -> str => generic(value)\n",
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:5:44 operator/operator.no_candidate GEN-5, GEN-16",
            "m.hgl:14:41 operator/operator.no_candidate GEN-5, GEN-16",
            "m.hgl:18:47 constraint/requires.unmet GEN-3, GEN-16",
        ],
        "{}",
        checked.report
    );
    for note in [
        "requirement cycle: `text<T>(value: T?) -> str` requires `text(bytes)`, the candidate \
         being tested; it is left out",
        "requirement cycle: `b<T>(value: T) -> str` requires `a(bytes?)`, whose candidate requires \
         `b(bytes)`, the candidate being tested; it is left out",
    ] {
        assert!(checked.report.contains(note), "{}", checked.report);
    }
}

/// GEN-16: testing a requirement tests the `requires` of the candidates
/// it is tested against, and may come back to a candidate whose
/// `requires` it is already testing. With a `!` on the way, the program
/// rejects at the call or the requirement that began the whole test
/// (`requires.cycle`): `first(1)`, whose candidate asks `!second(i64)`,
/// whose candidate asks `!first(i64)`. The declarations reject nothing.
#[test]
fn a_requirement_that_returns_to_itself_under_a_negation_rejects() {
    let checked = module(concat!(
        "operator first<T>(value: T) -> str\n",
        "operator second<T>(value: T) -> str\n",
        "impl const fn first<T>(value: T) -> str requires !second(T) => \"first\"\n",
        "impl const fn second<T>(value: T) -> str requires !first(T) => \"second\"\n",
        // Line 5.
        "const fn one() -> str => first(1)\n",
        "const fn two() -> str => second(1)\n",
        "const fn unannotated() -> str {\n",
        "    let x = first(1)\n",
        "    return x\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:26 constraint/requires.cycle GEN-16",
            "m.hgl:7:26 constraint/requires.cycle GEN-16",
            "m.hgl:9:13 constraint/requires.cycle GEN-16",
        ],
        "{}",
        checked.report
    );
    // GEN-16: "a candidate whose `requires` it is already testing, for
    // a call or for a requirement": the repeat each call reports is the
    // requirement the call itself tests, not one a step on.
    for (finding, name) in checked.findings.iter().zip(["first", "second", "first"]) {
        assert!(
            finding.message.contains(&format!("`{name}`")),
            "{}",
            finding.message
        );
    }
}

/// GEN-15, GEN-16e: a repeat under a `!` rejects where the answer needs
/// it. An `||` with a side that holds, and an `&&` with one that does
/// not, are answered without it, whichever side is written first.
#[test]
fn a_repeat_under_a_negation_rejects_only_where_the_answer_needs_it() {
    let cycle = "constraint/requires.cycle";
    let missing = "operator/operator.no_candidate";
    for (left, joins, right, whole, text) in [
        ("T == i64", "||", "!s(T)", None, Some(cycle)),
        ("T == i64", "&&", "!s(T)", Some(cycle), Some(missing)),
        // Under a `!`, and with a term that settles neither side.
        ("!(T != i64)", "||", "!(s(T))", None, Some(cycle)),
        ("T == i64", "||", "(!s(T) && T != bool)", None, Some(cycle)),
        (
            "T == i64",
            "&&",
            "(!s(T) || T == bool)",
            Some(cycle),
            Some(missing),
        ),
        // Through a second operator.
        ("T == i64", "||", "!second(T)", None, Some(cycle)),
        ("T == i64", "&&", "!second(T)", Some(cycle), Some(missing)),
    ] {
        for (left, right) in [(left, right), (right, left)] {
            for (argument, expected) in [("1", whole), ("\"a\"", text)] {
                let condition = format!("{left} {joins} {right}");
                let checked = module(&format!(
                    "operator s<T>(x: T) -> i64\n\
                     operator second<T>(x: T) -> i64\n\
                     impl const fn second<T>(x: T) -> i64 requires !s(T) => 2\n\
                     impl const fn s<T>(x: T) -> i64 requires {condition} => 1\n\
                     const fn a() -> i64 => s({argument})\n"
                ));
                let codes: Vec<&str> = checked
                    .findings
                    .iter()
                    .map(|finding| finding.code.as_str())
                    .collect();
                let expected: Vec<&str> = expected.into_iter().collect();
                assert_eq!(
                    codes, expected,
                    "{condition}, {argument}\n{}",
                    checked.report
                );
            }
        }
    }
}

/// GEN-16e: one candidate that is answered without the repeat takes back
/// nothing of another that needs it, whichever is declared first.
#[test]
fn a_repeat_another_candidate_needs_is_reported() {
    let settled = "impl const fn s<T>(x: T) -> i64 requires !s(T) || T == i64 => 1\n";
    let needs = "impl const fn s(x: i64) -> i64 requires !s(i64) => 2\n";
    for candidates in [[settled, needs], [needs, settled]] {
        let checked = module(&format!(
            "operator s<T>(x: T) -> i64\n{}const fn a() -> i64 => s(1)\n",
            candidates.concat()
        ));
        let codes: Vec<&str> = checked
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(codes, ["constraint/requires.cycle"], "{}", checked.report);
    }
}

/// GEN-15, GEN-16e: the same where a function or a struct states the
/// requirement, and over the entries of a pack and the fields of a
/// struct (GEN-10): `any` with one that holds and `each` with one that
/// does not are answered without the others.
#[test]
fn a_repeat_a_requirement_does_not_need_is_not_reported_where_it_begins() {
    let shared = concat!(
        "operator s<T>(x: T) -> i64\n",
        "impl const fn s<T>(x: T) -> i64 requires !s(T) => 1\n",
        "struct Two {\n    a: str\n    b: i64\n}\n",
        "struct Text {\n    a: str\n}\n",
        "const fn left<T>(x: T) -> i64 requires !s(T) || T == i64 => 1\n",
        "const fn right<T>(x: T) -> i64 requires T == i64 || !s(T) => 1\n",
        "struct Box<T> requires !s(T) || T == i64 {\n    x: T\n}\n",
        "const fn some<S>(x: S) -> i64 requires any T in field_types(S) { !s(T) || T == i64 } => 1\n",
        "const fn every<S>(x: S) -> i64 requires each T in field_types(S) { !s(T) && T == i64 } => 1\n",
        "const fn packed<...Ts>(xs: ...Ts) -> i64 requires any T in types(Ts) { !s(T) || T == i64 } => 1\n",
    );
    for (call, expected) in [
        ("left(1)", None),
        ("right(1)", None),
        ("Box(x: 1).x", None),
        ("some(Two(a: \"a\", b: 1))", None),
        ("packed(\"a\", 1)", None),
        (
            "every(Two(a: \"a\", b: 1))",
            Some("constraint/requires.unmet"),
        ),
        ("left(\"a\")", Some("constraint/requires.cycle")),
        ("right(\"a\")", Some("constraint/requires.cycle")),
        ("some(Text(a: \"a\"))", Some("constraint/requires.cycle")),
        ("packed(\"a\", \"b\")", Some("constraint/requires.cycle")),
    ] {
        let checked = module(&format!("{shared}const fn a() -> i64 => {call}\n"));
        let codes: Vec<&str> = checked
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect();
        let expected: Vec<&str> = expected.into_iter().collect();
        assert_eq!(codes, expected, "{call}\n{}", checked.report);
    }
}

/// GEN-16: a `!` over the test the repeat comes back to is not on the
/// way from the repeated candidate's `requires` to the repeat: `first`
/// requires `!second`, `second` requires `third`, and `third` requires
/// `second`. The repeat does not hold (#1073), so `third` and `second`
/// take no `i64`, `!second` holds, and `first(1)` is admitted.
#[test]
fn a_negation_before_the_cycle_does_not_reject() {
    let checked = module(concat!(
        "operator first<T>(value: T) -> str\n",
        "operator second<T>(value: T) -> str\n",
        "operator third<T>(value: T) -> str\n",
        "impl const fn first<T>(value: T) -> str requires !second(T) => \"first\"\n",
        "impl const fn second<T>(value: T) -> str requires third(T) => \"second\"\n",
        "impl const fn third<T>(value: T) -> str requires second(T) => \"third\"\n",
        // Line 7.
        "const fn one() -> str => first(1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-16: where a test of a requirement begun at a requirement comes
/// back to itself with a negation on the way, the program rejects at
/// the requirement that began the whole test, not at one tested on the
/// way.
#[test]
fn a_requirement_begun_at_a_requirement_rejects_there() {
    let checked = module(concat!(
        "operator first<T>(value: T) -> str\n",
        "operator second<T>(value: T) -> str\n",
        "impl const fn first<T>(value: T) -> str requires !second(T) => \"first\"\n",
        "impl const fn second<T>(value: T) -> str requires !first(T) => \"second\"\n",
        "const fn probe<T>(value: T) -> str requires first(T) => \"probe\"\n",
        // Line 6.
        "const fn ask() -> str => probe(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:45 constraint/requires.cycle GEN-16"],
        "{}",
        checked.report
    );
}

/// GEN-16: a declaration whose requirement cycles rejects once, at the
/// requirement, whatever calls of it: the cycle of `probe(1)` and the
/// one of `probe("x")` are reported at the one requirement, and neither
/// call reports `requires.unmet` beside it.
#[test]
fn a_cycling_requirement_rejects_once_across_its_calls() {
    let checked = module(concat!(
        "operator first<T>(value: T) -> str\n",
        "operator second<T>(value: T) -> str\n",
        "impl const fn first<T>(value: T) -> str requires !second(T) => \"first\"\n",
        "impl const fn second<T>(value: T) -> str requires !first(T) => \"second\"\n",
        "const fn probe<T>(value: T) -> str requires first(T) => \"probe\"\n",
        // Line 6.
        "const fn ask_one() -> str => probe(1)\n",
        "const fn ask_two() -> str => probe(\"x\")\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:45 constraint/requires.cycle GEN-16"],
        "{}",
        checked.report
    );
}

/// GEN-16: no repeat where the result asked for differs: the call asks
/// a `str` of `tag`, and the candidate's requirement asks a `bool`,
/// which the candidate does not give, so its `requires` is not tested
/// again and the negation holds. The call is clean.
#[test]
fn a_repeat_that_asks_another_result_is_no_repeat() {
    let checked = module(concat!(
        "operator tag<T, R>(value: T) -> R\n",
        "impl const fn tag(value: i64) -> str requires !(tag(i64) -> bool) => \"ok\"\n",
        // Line 3.
        "const fn demo() -> str => tag(1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-16: each check finds its own cycle: two calls of one cycling
/// declaration in one body each report `requires.cycle` at the call,
/// and nothing beside it.
#[test]
fn each_self_negating_call_reports_its_own_cycle() {
    let checked = module(concat!(
        "operator self_op<T>(value: T) -> str\n",
        "impl const fn self_op<T>(value: T) -> str requires !self_op(T) => \"x\"\n",
        // Line 3.
        "const fn ask() -> str {\n",
        "    let one = self_op(1)\n",
        "    return self_op(2)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:15 constraint/requires.cycle GEN-16",
            "m.hgl:6:12 constraint/requires.cycle GEN-16",
        ],
        "{}",
        checked.report
    );
}

/// GEN-16: a declaration whose requirement cycles, called twice in one
/// body, reports the cycle once at the requirement, and neither call
/// reports `requires.unmet` beside it.
#[test]
fn two_calls_of_one_cycling_declaration_report_once() {
    let checked = module(concat!(
        "operator first<T>(value: T) -> str\n",
        "operator second<T>(value: T) -> str\n",
        "impl const fn first<T>(value: T) -> str requires !second(T) => \"first\"\n",
        "impl const fn second<T>(value: T) -> str requires !first(T) => \"second\"\n",
        "const fn probe<T>(value: T) -> str requires first(T) => \"probe\"\n",
        // Line 6.
        "const fn ask() -> str {\n",
        "    let one = probe(1)\n",
        "    return probe(\"x\")\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:45 constraint/requires.cycle GEN-16"],
        "{}",
        checked.report
    );
}

/// GEN-16: a struct application checks its `requires` for the written
/// type and for the constructor, and reports the one cycle once, at
/// the requirement.
#[test]
fn a_typed_struct_constructor_reports_the_cycle_once() {
    let checked = module(concat!(
        "operator first<T>(value: T) -> str\n",
        "operator second<T>(value: T) -> str\n",
        "impl const fn first<T>(value: T) -> str requires !second(T) => \"first\"\n",
        "impl const fn second<T>(value: T) -> str requires !first(T) => \"second\"\n",
        "struct Box<T> requires first(T) { x: T }\n",
        // Line 6.
        "const fn make() -> Box<i64> => Box<i64>(x: 1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:24 constraint/requires.cycle GEN-16"],
        "{}",
        checked.report
    );
}

/// GEN-10: a repeat through a `field_types` view counts, and where that
/// flips a requirement tested on the way — `b(i64, i64)` holds with the
/// repeat left out and ties and fails with it counted — the program
/// rejects at each call written (`requires.cycle`), not with the call's
/// own verdict. The cycle of `second()` comes back to its own
/// requirement `b(i64, i64)` through `a`'s view; the one of `first()`
/// comes back to `a(R, R)` through `b`'s candidate.
#[test]
fn a_repeat_through_field_types_that_flips_a_way_requirement_rejects() {
    let checked = module(concat!(
        "struct R {\n",
        "    x: i64\n",
        "}\n",
        "operator a<A, B>(x: A, y: B) -> str\n",
        "operator b<A, B>(x: A, y: B) -> str\n",
        "impl const fn a<A>(x: A, y: R) -> str\n",
        "    requires each T in field_types(R) { b(T, T) -> str } => \"a2\"\n",
        "impl const fn b<B>(x: i64, y: B) -> str => \"b1\"\n",
        "impl const fn b<A>(x: A, y: i64) -> str requires a(R, R) -> str => \"b2\"\n",
        "const fn second() -> str => b(1, 2)\n",
        "const fn first() -> str => a(R(x: 1), R(x: 2))\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:11:29 constraint/requires.cycle GEN-10",
            "m.hgl:12:28 constraint/requires.cycle GEN-10",
        ],
        "{}",
        checked.report
    );
}

/// GEN-10: with a second, unconditional `a` candidate the calls reject
/// as a tie today; under the ruling they still reject, and the report
/// becomes the cycle (`requires.cycle` at the call written).
#[test]
fn a_repeat_through_field_types_with_a_second_candidate_rejects() {
    let checked = module(concat!(
        "struct R {\n",
        "    x: i64\n",
        "}\n",
        "operator a<A, B>(x: A, y: B) -> str\n",
        "operator b<A, B>(x: A, y: B) -> str\n",
        "impl const fn a<B>(x: R, y: B) -> str => \"a1\"\n",
        "impl const fn a<A>(x: A, y: R) -> str\n",
        "    requires each T in field_types(R) { b(T, T) -> str } => \"a2\"\n",
        "impl const fn b<B>(x: i64, y: B) -> str => \"b1\"\n",
        "impl const fn b<A>(x: A, y: i64) -> str requires a(R, R) -> str => \"b2\"\n",
        "const fn second() -> str => b(1, 2)\n",
        "const fn first() -> str => a(R(x: 1), R(x: 2))\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:12:29 constraint/requires.cycle GEN-10",
            "m.hgl:13:28 constraint/requires.cycle GEN-10",
        ],
        "{}",
        checked.report
    );
}

/// GEN-16: a repeat through no view is left out, and where that flips a
/// requirement tested on the way — `a(R, R)` holds with the repeat of
/// `b` left out (`a1` alone) and ties and fails with it counted — the
/// program rejects at each call written (`requires.cycle`). The two
/// calls contradict each other without the rejection: each is accepted
/// because its test finds the other's requirement tied.
#[test]
fn a_repeat_through_no_view_that_flips_a_way_requirement_rejects() {
    let checked = module(concat!(
        "struct R {\n",
        "    x: i64\n",
        "}\n",
        "operator a<A, B>(x: A, y: B) -> str\n",
        "operator b<A, B>(x: A, y: B) -> str\n",
        "impl const fn a<B>(x: R, y: B) -> str => \"a1\"\n",
        "impl const fn a<A>(x: A, y: R) -> str requires b(i64, i64) -> str => \"a2\"\n",
        "impl const fn b<B>(x: i64, y: B) -> str => \"b1\"\n",
        "impl const fn b<A>(x: A, y: i64) -> str requires a(R, R) -> str => \"b2\"\n",
        "const fn first() -> str => a(R(x: 1), R(x: 2))\n",
        "const fn second() -> str => b(1, 2)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:11:28 constraint/requires.cycle GEN-16",
            "m.hgl:12:29 constraint/requires.cycle GEN-16",
        ],
        "{}",
        checked.report
    );
}

/// GEN-10: the other direction stays accepted: a repeat through the
/// view that counts flips nothing on the way. `show(n)` comes back to
/// itself through `show`'s `each` over the fields, which holds, and the
/// struct candidate takes the call; the nullable candidate's own repeat
/// has nothing tested on the way to it.
#[test]
fn a_repeat_that_flips_the_other_way_stays() {
    let checked = module(concat!(
        "struct Node {\n",
        "    value: i64\n",
        "    next: Node?\n",
        "}\n",
        "operator show<T>(value: T) -> str\n",
        "impl const fn show(value: i64) -> str => \"i\"\n",
        "impl const fn show<T>(value: T?) -> str requires show(T) -> str => \"n\"\n",
        "impl const fn show<S>(value: S) -> str\n",
        "    requires S in struct && each T in field_types(S) { show(T) -> str } => \"s\"\n",
        "const fn shown(n: Node) -> str => show(n)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-10g, GEN-16d: a test call can reach the same value candidate
/// through two nullable fields. Its value-only lookup must still see
/// the struct candidate, and must still check the other field.
#[test]
fn a_mutual_field_repeat_from_a_test_call_holds() {
    let checked = module(concat!(
        "struct Link {\n    turn: Knot?\n    strand: str\n}\n",
        "struct Knot { loopback: Link? }\n",
        "operator weave<T>(v: T) -> i64\n",
        "impl const fn weave(v: str) -> i64 => 4\n",
        "impl const fn weave<U>(v: U?) -> i64 requires weave(U) -> i64 => 7\n",
        "impl const fn weave<S>(v: S) -> i64\n",
        "    requires S in struct && each F in field_types(S) { weave(F) -> i64 } => 19\n",
        "test woven { assert weave(Link(turn: Knot(loopback: null), strand: \"k\")) == 19 }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-16: a repeat left out that fails nothing on the way keeps its
/// verdict, and the report names the candidate left out and the
/// requirement that came back to it: `same` and `differ` are each
/// written from the other, and neither is declared for `P`. `same(P, P)`
/// rejects (`operator.no_candidate`), a requirement of it rejects
/// (`requires.unmet`), each with the note, and a second identical call
/// reports the note again. A generic function may test `!same(T, T)`
/// and take another candidate, so `pick(1)` is `"same"`, `differ(1, 2)`
/// holds, and `pick(P(x: 1))` is `"none"`, with no diagnostic.
#[test]
fn a_repeat_left_out_that_fails_nothing_on_the_way_stays() {
    let checked = module(concat!(
        "struct P {\n",
        "    x: i64\n",
        "}\n",
        "operator same<T>(l: T, r: T) -> bool\n",
        "operator differ<T>(l: T, r: T) -> bool\n",
        "impl const fn same<T>(l: T, r: T) -> bool requires differ(T, T) -> bool => !differ(l, r)\n",
        "impl const fn differ<T>(l: T, r: T) -> bool requires same(T, T) -> bool => !same(l, r)\n",
        "impl const fn same(l: i64, r: i64) -> bool => l == r\n",
        "operator pick<T>(value: T) -> str\n",
        "impl const fn pick<T>(value: T) -> str requires same(T, T) -> bool => \"same\"\n",
        "impl const fn pick<T>(value: T) -> str requires !same(T, T) => \"none\"\n",
        "const fn has_same<T>(value: T) -> bool requires same(T, T) -> bool => true\n",
        "const fn one() -> str => pick(1)\n",
        "const fn differ_one() -> bool => differ(1, 2)\n",
        "const fn picked() -> str => pick(P(x: 1))\n",
        "const fn direct() -> bool => same(P(x: 1), P(x: 1))\n",
        "const fn has_one() -> bool => has_same(P(x: 1))\n",
        "const fn again() -> bool => same(P(x: 1), P(x: 1))\n",
        "const fn differed() -> bool => differ(P(x: 1), P(x: 2))\n",
        "test answers {\n",
        "    assert pick(1) == \"same\"\n",
        "    assert differ(1, 2)\n",
        "    assert !differ(2, 2)\n",
        "    assert pick(P(x: 1)) == \"none\"\n",
        "}\n",
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:17:30 operator/operator.no_candidate GEN-5, GEN-16",
            "m.hgl:18:31 constraint/requires.unmet GEN-3, GEN-16",
            "m.hgl:19:29 operator/operator.no_candidate GEN-5, GEN-16",
            "m.hgl:20:32 operator/operator.no_candidate GEN-5, GEN-16",
        ],
        "{}",
        checked.report
    );
    // GEN-16: "the report ... names that candidate and the requirement
    // that came back to it". The note of `direct()` and `again()` names
    // `same<T>`; the one of `has_one()` names it too; `differed()` names
    // `differ<T>`.
    assert!(
        checked.report.contains(
            "requirement cycle: `same<T>(l: T, r: T) -> bool` requires `differ(P, P)`, whose \
             candidate requires `same(P, P)`, the candidate being tested; it is left out"
        ),
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains(
            "requirement cycle: `differ<T>(l: T, r: T) -> bool` requires `same(P, P)`, whose \
             candidate requires `differ(P, P)`, the candidate being tested; it is left out"
        ),
        "{}",
        checked.report
    );
}

/// GEN-16: a candidate whose requirement is its own, `show(list<T>)` in
/// `show<T>`'s `requires`, does not answer it: `show([1, 2])` rejects
/// (`operator.no_candidate`), and the report names the candidate left
/// out and the requirement that came back to it, which are one.
#[test]
fn a_candidate_that_asks_itself_is_named_left_out() {
    let checked = module(concat!(
        "operator show<T>(value: T) -> str\n",
        "impl const fn show<T>(value: list<T>) -> str requires show(list<T>) -> str => \"many\"\n",
        "const fn shown() -> str => show([1, 2])\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:28 operator/operator.no_candidate GEN-5, GEN-16"],
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains(
            "requirement cycle: `show<T>(value: list<T>) -> str` requires `show(list<i64>)`, the \
             candidate being tested; it is left out"
        ),
        "{}",
        checked.report
    );
}

/// GEN-16: three requirements in a cycle, `one` requiring `two`, `two`
/// requiring `three`, `three` requiring `one`: `two(1)` rejects
/// (`operator.no_candidate`), and the report names the candidate left
/// out, `two<T>`, and the three requirements from its `requires` back to
/// it, in order.
#[test]
fn a_three_step_cycle_names_each_requirement_in_order() {
    let checked = module(concat!(
        "operator one<T>(value: T) -> bool\n",
        "operator two<T>(value: T) -> bool\n",
        "operator three<T>(value: T) -> bool\n",
        "impl const fn one<T>(value: T) -> bool requires two(T) -> bool => true\n",
        "impl const fn two<T>(value: T) -> bool requires three(T) -> bool => true\n",
        "impl const fn three<T>(value: T) -> bool requires one(T) -> bool => true\n",
        // Line 7, m.hgl line 8 after the harness's `module m`.
        "const fn asked() -> bool => two(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:8:29 operator/operator.no_candidate GEN-5, GEN-16"],
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains(
            "requirement cycle: `two<T>(value: T) -> bool` requires `three(i64)`, whose candidate \
             requires `one(i64)`, whose candidate requires `two(i64)`, the candidate being \
             tested; it is left out"
        ),
        "{}",
        checked.report
    );
}

/// GEN-16: a rejection whose test met no repeat gains no note, even in
/// a body right after one that did: the records a whole test leaves
/// behind name that test's cycle alone. `need_str(1)` tests a pure
/// equality, which begins no whole test, and its `requires.unmet` says
/// nothing of the `same(P, P)` cycle the earlier statement reports.
#[test]
fn a_plain_requires_after_a_cycle_does_not_carry_its_note() {
    let checked = module(concat!(
        "operator same<T>(l: T, r: T) -> bool\n",
        "impl const fn same<T>(l: T, r: T) -> bool requires differ(T, T) -> bool => true\n",
        "operator differ<T>(l: T, r: T) -> bool\n",
        "impl const fn differ<T>(l: T, r: T) -> bool requires same(T, T) -> bool => true\n",
        "struct P {\n",
        "    x: i64\n",
        "}\n",
        "const fn need_str<T>(v: T) -> bool requires T == str => true\n",
        "const fn both() -> bool {\n",
        "    let a = same(P(x: 1), P(x: 1))\n",
        "    return need_str(1)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:11:13 operator/operator.no_candidate GEN-5, GEN-16",
            "m.hgl:12:12 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report
    );
    // The cycle is named once, in the first report; the second says
    // nothing of it.
    assert!(
        checked.report.contains(
            "requirement cycle: `same<T>(l: T, r: T) -> bool` requires `differ(P, P)`, whose \
             candidate requires `same(P, P)`, the candidate being tested; it is left out"
        ),
        "{}",
        checked.report
    );
    assert_eq!(
        checked.report.matches("requirement cycle").count(),
        1,
        "{}",
        checked.report
    );
}

/// GEN-16 and EXPR-5: the flip check's runs are held to the construct's
/// reread allowance like the test they replay, and report nothing of
/// their own where they pass the bound: a call whose judging spent
/// about half its allowance rejects for the cycle alone, not for a
/// `reading.limit` its check's runs crossed. The nested comparison
/// tried as each candidate's parameter spends the allowance. Two wraps
/// spend it: since Core #199's OPS-12 defaults, a list `==` also tests
/// `!compare_(list, list)`, so each wrap reads more candidates than it
/// did, and four would cross the bound.
#[test]
fn a_flip_checked_call_that_spent_its_allowance_reports_the_cycle_alone() {
    let nested = (0..2).fold("true == false".to_string(), |held, _| {
        format!("[{held}] == [true]")
    });
    let text = format!(
        "struct R {{\n    x: i64\n}}\n\
         operator a<A, B>(x: A, y: B) -> str\n\
         operator b<A, B>(x: A, y: B) -> str\n\
         impl const fn a<B>(x: R, y: B) -> str => \"a1\"\n\
         impl const fn a<A>(x: A, y: R) -> str requires b(i64, i64) -> str => \"a2\"\n\
         impl const fn b<B>(x: bool, y: B) -> str => \"b1\"\n\
         impl const fn b<A>(x: A, y: i64) -> str requires a(R, R) -> str => \"b2\"\n\
         const fn first() -> str => a(R(x: 1), R(x: 2))\n\
         const fn second() -> str => b({nested}, 2)\n"
    );
    let checked = module(&text);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:11:28 constraint/requires.cycle GEN-16",
            "m.hgl:12:29 constraint/requires.cycle GEN-16",
        ],
        "{}",
        checked.report
    );
}

/// GEN-16 and the requirement-answer cache: two candidates of one call
/// can state the same requirement, one plain and one under a negation.
/// The plain test's answer is not read under the negation: the negated
/// test descends again, so a repeat it meets on the way is seen with the
/// negation on the way, and the program rejects with `requires.cycle`
/// in either declaration order of the candidates. The negation is read
/// at the requirement site, so a zero-operand requirement (`branch()`,
/// whose operands alone say nothing) is covered too.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_negated_requirement_is_not_answered_by_an_unnegated_sibling() {
    for zero_operand in [false, true] {
        let (operator, plain, negated, branch, outer) = if zero_operand {
            (
                "operator branch() -> bool\n",
                "impl const fn middle(x: i64) -> bool requires branch() -> bool => true\n",
                "impl const fn middle(x: i64) -> bool requires !(branch() -> bool) => true\n",
                "impl const fn branch() -> bool requires middle(i64) -> bool => true\n",
                "const fn outer(x: i64) -> bool requires middle(i64) -> bool => true\n",
            )
        } else {
            (
                "operator branch<T>(x: T) -> bool\n",
                "impl const fn middle<T>(x: T) -> bool requires branch(T) -> bool => true\n",
                "impl const fn middle<T>(x: T) -> bool requires !(branch(T) -> bool) => true\n",
                "impl const fn branch<T>(x: T) -> bool requires middle(T) -> bool => true\n",
                "const fn outer<T>(x: T) -> bool requires middle(T) -> bool => true\n",
            )
        };
        for negated_first in [false, true] {
            let (first, second) = if negated_first {
                (negated, plain)
            } else {
                (plain, negated)
            };
            let checked = module(&format!(
                "operator middle<T>(x: T) -> bool\n\
                 {operator}\
                 {branch}\
                 {first}{second}\
                 {outer}\
                 test probe {{ assert outer(7) }}\n"
            ));
            let at = if zero_operand { "7:41" } else { "7:42" };
            assert_eq!(
                checked.summary(),
                [format!("m.hgl:{at} constraint/requires.cycle GEN-16")],
                "zero operand: {zero_operand}, negated first: {negated_first}\n{}",
                checked.report
            );
        }
    }
}

/// GEN-16 and GEN-15: a side the Boolean connectives never reach tests
/// nothing. `T == i64` settles `flip(1)`, and `T != i64` settles
/// `flip(i64)` under `flip("hi")`, so neither comes back to itself.
#[test]
fn a_short_circuited_requirement_tests_nothing() {
    let checked = module(concat!(
        "operator flip<T>(value: T) -> str\n",
        "impl const fn flip<T>(value: T) -> str requires T == i64 || !flip(T) => \"ok\"\n",
        "operator flip_other<T>(value: T) -> str\n",
        "impl const fn flip_other<T>(value: T) -> str requires T != i64 && !flip_other(i64) => \"no\"\n",
        // Line 4.
        "const fn use_it() -> str => flip(1)\n",
        "const fn use_other() -> str => flip_other(\"hi\")\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-16 and GEN-6: a candidate whose option relation settles its
/// `requires` before the requirement is read tests nothing of it:
/// `compute(1)` takes the `mode == 0` candidate, and the `mode == 1`
/// candidate, whose `requires mode == 2 && !first(T)` does not hold
/// for it, never tests `!first(i64)`.
#[test]
fn an_option_guard_settles_before_the_requirement_is_tested() {
    let checked = module(concat!(
        "operator first<T>(value: T) -> str\n",
        "operator second<T>(value: T) -> str\n",
        "impl const fn first<T>(value: T) -> str requires !second(T) => \"first\"\n",
        "impl const fn second<T>(value: T) -> str requires !first(T) => \"second\"\n",
        "operator compute<T, const mode: i64 = 0>(value: T) -> str\n",
        "impl const fn compute<T, const mode: i64 = 0>(value: T) -> str requires mode == 0 => \"m0\"\n",
        "impl const fn compute<T, const mode: i64 = 1>(value: T) -> str\n",
        "    requires mode == 2 && !first(T) => \"m1\"\n",
        // Line 9.
        "const fn use_it() -> str => compute(1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-16: a call in a generic body whose candidate is selected for
/// each instance reports its cycle at the call, kept through the
/// instance trial, and nothing beside it.
#[test]
fn a_cycling_call_in_a_generic_body_reports_at_the_call() {
    let checked = module(concat!(
        "operator first<T>(value: T) -> str\n",
        "operator second<T>(value: T) -> str\n",
        "impl const fn first<T>(value: T) -> str requires !second(T) => \"first\"\n",
        "impl const fn second<T>(value: T) -> str requires !first(T) => \"second\"\n",
        "const fn wrapper<T>(x: T) -> str requires T in {i64} => first(x)\n",
        // Line 6.
        "const fn use_it() -> str => wrapper(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:57 constraint/requires.cycle GEN-16"],
        "{}",
        checked.report
    );
}

/// GEN-16: an operator given where a function is expected is a call,
/// and its cycle reports at the operator reference, not inside its
/// `requires` and not with a mismatch beside it.
#[test]
fn a_cycling_operator_reference_reports_at_the_reference() {
    let checked = module(concat!(
        "operator first<T>(value: T) -> str\n",
        "operator second<T>(value: T) -> str\n",
        "impl const fn first<T>(value: T) -> str requires !second(T) => \"first\"\n",
        "impl const fn second<T>(value: T) -> str requires !first(T) => \"second\"\n",
        "const fn apply(f: const fn(i64) -> str, v: i64) -> str => f(v)\n",
        // Line 6.
        "const fn use_it() -> str => apply(first, 1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:7:35 constraint/requires.cycle GEN-16"],
        "{}",
        checked.report
    );
}

/// GEN-16: a call's own test asks the output its written generic
/// values and its place say: `tag<i64, bool>(1)` asks a `bool`, and the
/// requirement `tag(i64)` asks the unbound `R`, so no repeat, and the
/// candidate's `!tag(i64)` is what it says.
#[test]
fn a_call_that_writes_its_result_is_no_repeat_of_the_unbound_requirement() {
    let checked = module(concat!(
        "operator tag<T, R>(value: T) -> R\n",
        "impl const fn tag(value: i64) -> bool => true\n",
        "impl const fn tag(value: i64) -> str requires !tag(i64) => \"s\"\n",
        // Line 4.
        "const fn use_it() -> bool => tag<i64, bool>(1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-16: a call's own test asks the output its written option says:
/// `window<i64, 1>(1)` asks a `list<i64, 1>`, and the requirement
/// `window(i64)` asks the default's, so no repeat.
#[test]
fn a_call_that_writes_an_option_is_no_repeat_of_the_defaulted_requirement() {
    let checked = module(concat!(
        "operator window<T, const size: i64 = 0>(value: T) -> list<T, size>\n",
        "impl const fn window<T>(value: T) -> list<T, 0> => []\n",
        "impl const fn window(value: i64) -> list<i64, 1> requires !window(i64) => [0]\n",
        // Line 4.
        "const fn use_it() -> list<i64, 1> => window<i64, 1>(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:38 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
}

/// GEN-16: a call's own test supplies its operands in the operator's
/// parameter order, as a requirement does: `pair(b: 1, a: "x")` is
/// the test `pair(str, i64)`, which `!pair(T, U)` comes back to.
#[test]
fn a_call_with_out_of_order_named_arguments_is_the_requirement_it_names() {
    let checked = module(concat!(
        "operator pair<T, U>(a: T, b: U) -> str\n",
        "impl const fn pair<T, U>(a: T, b: U) -> str requires !pair(T, U) => \"p\"\n",
        // Line 3.
        "const fn use_it() -> str => pair(b: 1, a: \"x\")\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:29 constraint/requires.cycle GEN-16"],
        "{}",
        checked.report
    );
    assert!(
        checked.findings[0].message.contains("`pair`"),
        "{}",
        checked.report
    );
}

/// GEN-16: a call of an operator whose result its place names is the
/// test the arrowed requirement states: `open_op(1)` asks a `str`, and
/// `!(open_op(T) -> str)` comes back to it.
#[test]
fn an_open_result_call_is_the_arrowed_requirement_it_asks() {
    let checked = module(concat!(
        "operator open_op<T, R>(value: T) -> R\n",
        "impl const fn open_op<T>(value: T) -> str requires !open_op(T) -> str => \"x\"\n",
        // Line 3.
        "const fn use_it() -> str => open_op(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:29 constraint/requires.cycle GEN-16"],
        "{}",
        checked.report
    );
}

/// GEN-16 and GEN-3: a requirement the condition's reading never came
/// to is answered without a test of its own: `f("hi")` fails at
/// `T == i64`, and `first(T)` reports nothing beside the
/// `requires.unmet`.
#[test]
fn a_short_circuited_requirement_is_answered_without_a_cycle() {
    let checked = module(concat!(
        "operator first<T>(value: T) -> str\n",
        "operator second<T>(value: T) -> str\n",
        "impl const fn first<T>(value: T) -> str requires !second(T) => \"first\"\n",
        "impl const fn second<T>(value: T) -> str requires !first(T) => \"second\"\n",
        "const fn f<T>(x: T) -> str requires T == i64 && first(T) => \"f\"\n",
        // Line 6.
        "const fn use_it() -> str => f(\"hi\")\n",
    ));
    assert_eq!(
        checked.judged(),
        ["m.hgl:7:29 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-16: a cycling call selected for an instance reports the cycle
/// once, at the call, naming the requirement it tests: the instance
/// walk keeps the report the test emitted.
#[test]
fn a_cycling_call_in_an_instance_walk_reports_once() {
    let checked = module(concat!(
        "operator show<T>(value: T) -> str\n",
        "impl const fn show<T>(value: T) -> str requires !show(T) => \"show\"\n",
        "const fn wrapper<U>(x: U) -> str requires U in {i64} => show(x)\n",
        // Line 4.
        "const fn use_it() -> str => wrapper(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:57 constraint/requires.cycle GEN-16"],
        "{}",
        checked.report
    );
    assert!(
        checked.findings[0].message.contains("`show`"),
        "{}",
        checked.report
    );
}

/// GEN-16: a cycling call in a generic body read for an instance, in
/// a field loop over a two-field struct, reports the cycle once at the
/// call: the second pass takes the first's report, and no trial's
/// rollback is disturbed.
#[test]
fn a_cycling_call_in_a_field_loop_reports_once() {
    let checked = module(concat!(
        "struct Pair { a: i64\n    b: i64 }\n",
        "operator show<T>(value: T) -> str\n",
        "impl const fn show<T>(value: T) -> str requires !show(T) => \"show\"\n",
        "const fn wrapper<U>(p: Pair, x: U) -> str requires U in {i64} {\n",
        "    var out = \"\"\n",
        "    for k, v in p { out = show(x) }\n",
        "    return out\n",
        "}\n",
        // Line 9.
        "const fn use_it() -> str => wrapper(Pair(a: 1, b: 2), 1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:8:27 constraint/requires.cycle GEN-16"],
        "{}",
        checked.report
    );
}

/// GEN-16: an operator's own `requires`, checked for an omitted
/// inherited configuration default, is a test of its own, and reports
/// its cycle: `pick(false)` rejects at the requirement.
#[test]
fn an_operator_requires_checked_for_an_omitted_default_reports_its_cycle() {
    let checked = module(concat!(
        "operator make<T>() -> T\n",
        "impl const fn make<T>() -> T requires !make() -> T => make<T>()\n",
        "operator pick<T>{fallback: T = make<T>()}(input: T) -> T requires make() -> T\n",
        "impl const fn pick<T>{fallback: T}(input: T) -> T => fallback\n",
        // Line 5.
        "const fn use_it() -> bool => pick(input: false)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:55 operator/operator.no_candidate GEN-5",
            "m.hgl:4:67 constraint/requires.cycle GEN-16",
        ],
        "{}",
        checked.report
    );
    // The cycle is the requirement's own test: the operator's `requires`
    // is checked for the omitted inherited default, and reports it.
    assert!(
        checked.findings[1].message.contains("`make`"),
        "{}",
        checked.report
    );
}

/// FMT-5 and GEN-16: `format("{}", v)` converts `v` as the call
/// `convert<str>(v)` does, and a requirement comes back to itself the
/// same way from either. With `derived` requiring `convert(Wrap<T>)`,
/// which `base` answers there, both select `derived`.
#[test]
fn a_conversion_formatted_selects_as_the_named_call() {
    let checked = module(concat!(
        "struct Wrap<T> { x: T }\n",
        "impl const fn convert<T>(x: T) -> str requires T in struct => \"base\"\n",
        "impl const fn convert<T>(x: Wrap<T>) -> str requires convert(Wrap<T>) -> str\n",
        "    => \"derived\"\n",
        "const fn named(v: Wrap<i64>) -> str => convert<str>(v)\n",
        "const fn formatted(v: Wrap<i64>) -> str => format(\"{}\", v)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let module = checked.program.module("m").expect("module m exists");
    let in_m = checked
        .program
        .modules
        .iter()
        .position(|each| std::ptr::eq(each, module))
        .expect("module m is among the program's");
    let derived = module
        .declarations
        .iter()
        .position(|declaration| {
            checked
                .program
                .source(declaration.at.file)
                .expect("analysed file has source text")
                .slice(declaration.span())
                .contains("derived")
        })
        .expect("the derived candidate is declared");
    for name in ["named", "formatted"] {
        let mut selected = Vec::new();
        hgl_analyser::hir::walk_statements(&body(&checked, name).statements, &mut |value| {
            if let ExprKind::Call {
                callee:
                    Callee::Candidate {
                        module,
                        declaration,
                        ..
                    },
                ..
            } = &value.kind
                && *module == in_m
            {
                selected.push(*declaration);
            }
        });
        assert_eq!(selected, [derived], "{name}");
    }
}

/// GEN-10 and GEN-16: a requirement that comes back to itself through
/// `field_types` holds there, and what answers a generic call's
/// requirement is the candidate a direct call selects. `spin(Row)`
/// requires `spin(Row)` under `each F in field_types(Row)`: the call and
/// `via`'s requirement both take the `Row` candidate, not `base`. A
/// requirement is the call it names (GEN-8): where the operator's default
/// gives `str`, `spin(Row)` and `spin(Row) -> str` are one, whichever
/// side writes the arrow. One that asks another result, `-> i64`, is
/// another requirement, which no candidate meets: both take `base`.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_field_cycle_answers_as_the_direct_call_selects() {
    for (operator, inner, outer, selected) in [
        ("spin<T>", "spin(Row) -> str", "spin(T) -> str", "\"row\""),
        (
            "spin<T, const mode: i64 = 0>",
            "spin(Row)",
            "spin(T) -> str",
            "\"row\"",
        ),
        (
            "spin<T, const mode: i64 = 0>",
            "spin(Row) -> str",
            "spin(T)",
            "\"row\"",
        ),
        (
            "spin<T, const mode: i64 = 0>",
            "spin(Row) -> i64",
            "spin(T) -> str",
            "\"base\"",
        ),
    ] {
        let checked = module(&format!(
            "struct Row {{ item: i64 }}\n\
             operator {operator}(x: T) -> str\n\
             impl const fn spin<T>(x: T) -> str => \"base\"\n\
             impl const fn spin(x: Row) -> str\n    \
             requires each F in field_types(Row) {{ {inner} }} => \"row\"\n\
             const fn via<T>(x: T) -> str requires {outer} => spin(x)\n\
             const fn directly() -> str => spin(Row(item: 2))\n\
             const fn forwarded() -> str => via(Row(item: 2))\n"
        ));
        let case = format!("{operator}: {inner} / {outer}");
        assert_eq!(checked.summary(), NONE, "{case}\n{}", checked.report);
        let module = checked.program.module("m").expect("module m exists");
        let expected = module
            .declarations
            .iter()
            .position(|declaration| {
                declaration.kind != hgl_analyser::DeclarationKind::Operator
                    && checked
                        .program
                        .source(declaration.at.file)
                        .expect("analysed file has source text")
                        .slice(declaration.span())
                        .contains(selected)
            })
            .expect("the expected candidate is declared");
        let mut direct = Vec::new();
        let mut answered = Vec::new();
        for (name, found) in [("directly", &mut direct), ("forwarded", &mut answered)] {
            hgl_analyser::hir::walk_statements(&body(&checked, name).statements, &mut |value| {
                match &value.kind {
                    ExprKind::Call {
                        callee: Callee::Candidate { declaration, .. },
                        ..
                    } => found.push(*declaration),
                    ExprKind::Call {
                        callee: Callee::Function { requirements, .. },
                        ..
                    } => {
                        for answer in requirements {
                            if let Answer::Candidate { declaration, .. } = answer {
                                found.push(*declaration);
                            }
                        }
                    }
                    _ => {}
                }
            });
        }
        assert_eq!(
            (direct, answered),
            (vec![expected], vec![expected]),
            "{case}"
        );
    }
    // GEN-3 and GEN-5: without `base`, the `-> i64` the default does not
    // give leaves no candidate, called directly or through `via`.
    let checked = module(concat!(
        "struct Row { item: i64 }\n",
        "operator spin<T, const mode: i64 = 0>(x: T) -> str\n",
        "impl const fn spin(x: Row) -> str\n",
        "    requires each F in field_types(Row) { spin(Row) -> i64 } => \"row\"\n",
        "const fn via<T>(x: T) -> str requires spin(T) -> str => spin(x)\n",
        "const fn directly() -> str => spin(Row(item: 2))\n",
        "const fn forwarded() -> str => via(Row(item: 2))\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:31 operator/operator.no_candidate GEN-5",
            "m.hgl:8:32 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report
    );
}

/// GEN-13: a requirement whose types grow at each step, `text(T)`
/// requiring `text(list<T>)`, is followed to the analyser's bound and
/// no further. Whatever is left unjudged for it reports the bound, and
/// is not accepted: a call that selects by it, a function's and a
/// struct's `requires` that state it, at a call, a construction, a
/// written type and a generic instance. One another candidate settles
/// is clean. FMT-5's conversion reports the bound too, and not that no
/// candidate exists (#711).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_requirement_that_grows_without_end_reports_the_bound() {
    let checked = module(concat!(
        "operator text<T>(value: T) -> str\n",
        "impl const fn text(value: str) -> str => value\n",
        "impl const fn text<T>(value: T) -> str requires text(list<T>) -> str => \"grow\"\n",
        "const fn frame<T>(x: T) -> str requires text(T) -> str => \"accepted\"\n",
        "struct Box<T> requires text(T) -> str { x: T }\n",
        "const fn outer<T>(x: T) -> str requires text(T) -> str => frame(x)\n",
        "struct Wrap<T> { x: T }\n",
        "impl const fn convert<T>(value: Wrap<T>) -> str\n",
        "    requires convert(Wrap<list<T>>) -> str => \"w\"\n",
        // Line 11.
        "const fn grow(value: i64) -> str => text(value)\n",
        "const fn exact(value: str) -> str => text(value)\n",
        "const fn framed() -> str => frame(1)\n",
        "const fn boxed() -> i64 => Box<i64>(x: 1).x\n",
        "const fn held(b: Box<i64>) -> i64 => b.x\n",
        // Line 16.
        "const fn relayed() -> str => outer(1)\n",
        "test wrapped { assert format(\"{}\", Wrap<i64>(x: 1)) == \"w\" }\n",
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:11:37 type/generic.instance_limit GEN-13",
            "m.hgl:13:29 type/generic.instance_limit GEN-13",
            "m.hgl:14:28 type/generic.instance_limit GEN-13",
            "m.hgl:15:18 type/generic.instance_limit GEN-13",
            "m.hgl:16:30 type/generic.instance_limit GEN-13",
            "m.hgl:17:36 type/generic.instance_limit GEN-13",
        ],
        "{}",
        checked.report
    );
}

/// The growing `text` of the bound's tests: `text(T)` requires
/// `text(list<T>)`, which never ends.
const GROWING: &str = concat!(
    "operator text<T>(value: T) -> str\n",
    "impl const fn text<T>(value: T) -> str requires text(list<T>) -> str => \"grow\"\n",
);

/// GEN-3, GEN-7 and GEN-13: the bound is reported where the instance
/// that passes it is made, and not where it is written with the
/// declaration's own parameters. `Only<T>?`, a field of `Outer<T>`, is
/// judged for each instance: `Outer<i64>` reports the bound where
/// `Only<i64>` needs the growing `text(i64)`, as `Only<i64>?` written
/// out does, and holds where another candidate answers `text(i64)`.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_requirement_past_the_bound_is_judged_for_each_instance() {
    let shape = concat!(
        "struct Outer<T> {\n",
        "    x: T\n",
        "    held: Only<T>?\n",
        "}\n",
        "const fn made() -> i64 => Outer<i64>(x: 1, held: null).x\n",
        "const fn written(held: Only<i64>?) -> i64 => 1\n",
    );
    let past = module(&format!(
        "{GROWING}operator checkit<T>(x: T) -> str\n\
         impl const fn checkit<T>(x: T) -> str requires T == str => \"s\"\n\
         impl const fn checkit(x: i64) -> str requires text(i64) -> str => \"i\"\n\
         struct Only<T> requires checkit(T) -> str {{ v: T }}\n{shape}"
    ));
    assert_eq!(
        past.summary(),
        [
            "m.hgl:12:27 type/generic.instance_limit GEN-13",
            "m.hgl:13:24 type/generic.instance_limit GEN-13",
        ],
        "{}",
        past.report
    );
    let held = module(&format!(
        "{GROWING}impl const fn text(value: i64) -> str => \"i64\"\n\
         struct Only<T> requires text(T) -> str {{ v: T }}\n{shape}"
    ));
    assert_eq!(held.summary(), NONE, "{}", held.report);
}

/// GEN-3, GEN-13 and GEN-17: the instances a test's written type makes
/// are judged as a function's are, `let held: Outer<i64>? = null`; and a
/// struct applied with a reflected pack member, `Only<Ps[key]>?`, is
/// judged with the pack a call gives, `Only<i64>` for `subject(item:
/// i64)`. Each reports the bound, and holds where another candidate
/// answers `text(i64)`.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_requirement_past_the_bound_is_judged_in_tests_and_packs() {
    let shape = concat!(
        "struct Outer<T> {\n",
        "    x: T\n",
        "    held: Only<T>?\n",
        "}\n",
        "test local {\n",
        "    let held: Outer<i64>? = null\n",
        "    assert held == null\n",
        "}\n",
        "const key: str = \"item\"\n",
        "const fn subject(item: i64) -> i64 => item\n",
        "const fn relay<...Ps>(f: const fn(...{Ps}) -> i64, held: Only<Ps[key]>?) -> i64 => 1\n",
        "const fn relayed() -> i64 => relay(subject, null)\n",
    );
    let past = module(&format!(
        "{GROWING}struct Only<T> requires text(T) -> str {{ v: T }}\n{shape}"
    ));
    assert_eq!(
        past.summary(),
        [
            "m.hgl:10:15 type/generic.instance_limit GEN-13",
            "m.hgl:16:30 type/generic.instance_limit GEN-13",
        ],
        "{}",
        past.report
    );
    let held = module(&format!(
        "{GROWING}impl const fn text(value: i64) -> str => \"i64\"\n\
         struct Only<T> requires text(T) -> str {{ v: T }}\n{shape}"
    ));
    assert_eq!(held.summary(), NONE, "{}", held.report);
    // GEN-3: a `requires` that does not hold for the instance is unmet
    // there too, the bound aside.
    let unmet = module(&format!(
        "{GROWING}struct Only<T> requires T == str {{ v: T }}\n{shape}"
    ));
    assert_eq!(
        unmet.summary(),
        [
            "m.hgl:10:15 constraint/requires.unmet GEN-3",
            "m.hgl:16:30 constraint/requires.unmet GEN-3",
        ],
        "{}",
        unmet.report
    );
}

/// TST-1, GEN-7 and GEN-13: a test's own candidates answer the
/// instances its statements make: `text(i64)` written in the test holds
/// `Outer<i64>?`, `relay(subject, null)` and `Only<i64>?` there. A
/// generic function written in a test is judged per instance, as one
/// written in the module is: its `Outer<T>?` is not, and `helper(1,
/// null)` holds where `text(i64)` does. Without that candidate each
/// instance reports the bound.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_test_judges_its_instances_with_its_own_candidates() {
    let prefix = concat!(
        "struct Only<T> requires text(T) -> str { v: T }\n",
        "struct Outer<T> {\n",
        "    x: T\n",
        "    held: Only<T>?\n",
        "}\n",
        "const key: str = \"item\"\n",
        "const fn subject(item: i64) -> i64 => item\n",
        "const fn relay<...Ps>(f: const fn(...{Ps}) -> i64, held: Only<Ps[key]>?) -> i64 => 1\n",
    );
    let unconditional = "impl const fn text(value: i64) -> str => \"i64\"\n";
    let helper = concat!(
        "test helped {\n",
        "    const fn helper<T>(value: T, held: Outer<T>?) -> i64 => 3\n",
        "    assert helper(1, null) == 3\n",
        "}\n",
    );
    let local = |candidate: &str| {
        format!(
            "test local {{\n{candidate}    let held: Outer<i64>? = null\n    \
             assert held == null\n    assert relay(subject, null) == 1\n    \
             let direct: Only<i64>? = null\n}}\n"
        )
    };
    let held = module(&format!("{GROWING}{prefix}{unconditional}{helper}"));
    assert_eq!(held.summary(), NONE, "{}", held.report);
    let held = module(&format!(
        "{GROWING}{prefix}{}",
        local(&format!("    {unconditional}"))
    ));
    assert_eq!(held.summary(), NONE, "{}", held.report);
    let past = module(&format!("{GROWING}{prefix}{helper}"));
    assert_eq!(
        past.summary(),
        ["m.hgl:14:12 type/generic.instance_limit GEN-13"],
        "{}",
        past.report
    );
    let past = module(&format!("{GROWING}{prefix}{}", local("")));
    assert_eq!(
        past.summary(),
        [
            "m.hgl:13:15 type/generic.instance_limit GEN-13",
            "m.hgl:15:12 type/generic.instance_limit GEN-13",
            "m.hgl:16:17 type/generic.instance_limit GEN-13",
        ],
        "{}",
        past.report
    );
}

/// UNIT-1, GEN-3 and GEN-13: a test's annotation is judged whatever
/// the module's other files hold. A declaration in another part whose
/// offsets happen to cover the annotation is not the test's own, with or
/// without a comment that moves it.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_test_annotation_is_judged_beside_another_part() {
    let test = concat!(
        "module m\n",
        "test sample {\n",
        "    let held: Outer<i64>? = null\n",
        "    assert held == null\n",
        "}\n",
    );
    for (requires, code) in [
        ("T == str", "constraint/requires.unmet GEN-3"),
        ("text(T) -> str", "type/generic.instance_limit GEN-13"),
    ] {
        for comment in ["", "/* Ordinary helper. */\n"] {
            let defs = format!(
                "module m part defs\n{comment}{GROWING}\
                 struct Only<T> requires {requires} {{ v: T }}\n\
                 struct Outer<T> {{ held: Only<T>? }}\n"
            );
            let checked = check(&[("m.hgl", test), ("defs.hgl", &defs)]);
            assert_eq!(
                checked.summary(),
                [format!("m.hgl:3:15 {code}")],
                "{requires} {comment:?}\n{}",
                checked.report
            );
        }
    }
}

/// GEN-3, GEN-16 and TYPE-10: a requirement keeps the growing list between
/// the two fixed lists and each size on the list it describes.
#[test]
fn a_requirement_keeps_nested_list_sizes_in_order() {
    let checked = module(concat!(
        "operator text<T>(value: T) -> str\n",
        "impl const fn text(value: list<list<list<i64, 2>>, 3>) -> str => \"ok\"\n",
        "const fn frame<T>(x: T) -> str requires text(T) -> str => text(x)\n",
        "const fn fits(x: list<list<list<i64, 2>>, 3>) -> str => frame(x)\n",
        "const fn reversed(x: list<list<list<i64, 3>>, 2>) -> str => frame(x)\n",
    ));
    assert_eq!(
        checked.judged(),
        ["m.hgl:6:61 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-7r and GEN-13: a call that makes an instance whose callee's
/// requirement the bound leaves untold reports the bound, as a call of the
/// callee itself does, and not that the `requires` is unmet.
#[test]
fn a_member_past_the_bound_reports_the_bound() {
    let checked = module(&format!(
        "{GROWING}const fn frame<T>(x: T) -> str requires text(T) -> str => \"f\"\n\
         const fn relay<T>(x: T) -> str requires T in {{i64}} => frame(x)\n\
         const fn direct() -> str => frame(1)\n\
         const fn through() -> str => relay(1)\n"
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:6:29 type/generic.instance_limit GEN-13",
            "m.hgl:7:30 type/generic.instance_limit GEN-13",
        ],
        "{}",
        checked.report
    );
}

/// GEN-13 bounds the instances of one declaration, and not how long a
/// chain of distinct ones is: each `opN(i64)` has one candidate, which
/// requires `opN+1(i64)`, and the last none. Two hundred of them, more
/// than the bound, hold. The test runs on the test harness's stack: the
/// analyser takes more where testing a requirement runs low.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_chain_of_distinct_requirements_is_not_bounded() {
    let links = 200;
    let mut text = String::new();
    for link in 0..=links {
        text.push_str(&format!("operator op{link}(x: i64) -> bool\n"));
    }
    for link in 0..links {
        let next = link + 1;
        text.push_str(&format!(
            "impl const fn op{link}(x: i64) -> bool requires op{next}(i64) -> bool => true\n"
        ));
    }
    text.push_str(&format!(
        "impl const fn op{links}(x: i64) -> bool => true\n"
    ));
    text.push_str("const fn go() -> bool => op0(1)\n");
    let checked = module(&text);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-3 and GEN-13: a condition another conjunct settles is not what
/// the bound leaves untold. `Wrap<T>`'s only conversion requires `T in
/// {str}` and a `text(T)` that grows without end: for `Wrap<i64>` the
/// membership fails, so no candidate takes it, formatted (FMT-5) or
/// named, in either order of the conjuncts. Each test also meets Core's
/// nullable converter requiring the payload, back to itself: the
/// candidate is left out, and the report names the cycle (GEN-16).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_condition_settled_otherwise_reports_no_candidate() {
    for condition in [
        "T in {str} && text(T) -> str",
        "text(T) -> str && T in {str}",
    ] {
        let checked = module(&format!(
            "operator text<T>(value: T) -> str\n\
             impl const fn text<T>(value: T) -> str requires text(list<T>) -> str => \"grow\"\n\
             struct Wrap<T> {{ x: T }}\n\
             impl const fn convert<T>(x: Wrap<T>) -> str requires {condition} => \"w\"\n\
             const fn formatted() -> str => format(\"{{}}\", Wrap<i64>(x: 1))\n\
             const fn named() -> str => convert<str>(Wrap<i64>(x: 1))\n"
        ));
        assert_eq!(
            checked.summary(),
            [
                "m.hgl:6:45 operator/operator.no_candidate FMT-5, GEN-16",
                "m.hgl:7:28 operator/operator.no_candidate GEN-5, GEN-16",
            ],
            "{condition}\n{}",
            checked.report
        );
    }
}

fn check_nested_list_text_depths(depths: &[usize]) {
    let depths = depths.to_vec();
    let deep = std::thread::Builder::new()
        .stack_size(hgl_analyser::stack_size(hgl_parser::Limits::default()))
        .spawn(move || {
            for depth in depths {
                let list = format!("{}1{}", "[".repeat(depth), "]".repeat(depth));
                let checked = module(&format!(
                    "test nested {{ assert format(\"{{}}\", {list}) == \"{list}\" }}\n"
                ));
                assert_eq!(checked.summary(), NONE, "{depth}\n{}", checked.report);
            }
        })
        .expect("a thread starts");
    // `join` waits; a panic in the thread carries on here.
    deep.join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
}

/// FMT-5 and GEN-13: a list's text requires its element's, one
/// requirement of `convert` deeper for each list, and the specification
/// sets no depth at which a list has none (#711). Seven, eight and nine
/// deep were the old bound's edge; twenty checks well past it in the
/// ordinary suite (#2406).
#[test]
fn a_list_nested_deep_has_a_text() {
    check_nested_list_text_depths(&[7, 8, 9, 20]);
}

/// FMT-5 and GEN-13: deeper nested lists, up to ninety near the parser's
/// limit (`hgl_parser::Limits`), read on the stack the compiler gives the
/// analyser for that (`hgl_analyser::stack_size`) (#711, #2406).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_list_nested_very_deep_has_a_text() {
    check_nested_list_text_depths(&[40, 90]);
}

/// GEN-16: "a named operator requirement tests callability with the
/// supplied types", and "a requirement supplies types, and no place". A
/// literal supplies a value, not a type, and rejects where the
/// requirement is written.
#[test]
fn a_named_requirement_operand_supplies_a_type_not_a_value() {
    let checked = module(concat!(
        "operator answer<T>(value: T) -> i64\n",
        "impl const fn answer(value: i64) -> i64 => 7\n",
        "const fn check() -> i64 requires answer(7) -> i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:41 constraint/requirement.operand GEN-16"],
        "{}",
        checked.report
    );
    assert!(
        checked.findings[0]
            .message
            .contains("supplies types, and this is a value"),
        "{}",
        checked.report
    );
}

/// GEN-16: a set is no type where a named operator requirement supplies
/// types, and rejects where the requirement is written.
#[test]
fn a_named_requirement_operand_supplies_a_type_not_a_set() {
    let checked = module(concat!(
        "operator answer<T>(value: T) -> i64\n",
        "impl const fn answer(value: i64) -> i64 => 7\n",
        "const fn check() -> i64 requires answer({i64, str}) -> i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:41 constraint/requirement.operand GEN-16"],
        "{}",
        checked.report
    );
    assert!(
        checked.findings[0]
            .message
            .contains("supplies types, and this is a set"),
        "{}",
        checked.report
    );
}

/// GEN-16: a named operator requirement supplies types, so a concrete
/// type, a generic type parameter, a membership over one, and a pack
/// member all stand. The set of a membership is not an operand of the
/// call, and a call that names no operator is a predicate (GEN-18).
#[test]
fn a_named_requirement_operand_of_a_type_is_accepted() {
    let checked = module(concat!(
        "operator answer<T>(value: T) -> i64\n",
        "impl const fn answer(value: i64) -> i64 => 7\n",
        "const fn check() -> i64 requires answer(i64) -> i64 => 1\n",
        "const fn generic<T>(value: T) -> i64 requires answer(T) -> i64 => 1\n",
        "const fn within<T>(value: T) -> i64 requires T in {i64, str} => 1\n",
        "operator describe<T>(value: T) -> str\n",
        "impl const fn describe(value: i64) -> str => \"i\"\n",
        "const fn keyed<...Ts, const key: str = \"item\">(value: tuple<...Ts>) -> str\n",
        "    requires describe(Ts[key]) -> str => \"k\"\n",
    ));
    assert_eq!(checked.judged(), NONE, "{}", checked.report);
}

/// GEN-16 and UNIT-10: an indexed operand built on a name that nothing
/// binds is reported where the name is read, `name.unknown`. The
/// unresolved name supplies nothing, so it is no basis for the second,
/// misleading finding that the operand is a value.
#[test]
fn an_unbound_named_requirement_operand_reports_only_the_unknown_name() {
    let checked = module(concat!(
        "const key: str = \"item\"\n",
        "operator answer<T>(value: T) -> i64\n",
        "impl const fn answer(value: i64) -> i64 => 7\n",
        "const fn check() -> i64 requires answer(Nope[key]) -> i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:41 name/name.unknown UNIT-10"],
        "{}",
        checked.report
    );
}

/// GEN-16: an index built on a name the program binds is a value, and
/// rejects where the requirement is written even though it is written as
/// an index.
#[test]
fn a_named_requirement_operand_that_indexes_a_known_value_is_rejected() {
    let checked = module(concat!(
        "const key: str = \"item\"\n",
        "const size: i64 = 0\n",
        "operator answer<T>(value: T) -> i64\n",
        "impl const fn answer(value: i64) -> i64 => 7\n",
        "const fn check() -> i64 requires answer(size[key]) -> i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:41 constraint/requirement.operand GEN-16"],
        "{}",
        checked.report
    );
}

/// GEN-3 and GEN-16: a well-formed requirement for a concrete type with
/// no candidate that answers it still holds only at the call of the
/// declaration that states it. The declaration is accepted, and the
/// call is `requires.unmet`.
#[test]
fn an_unsatisfied_named_requirement_is_reported_at_the_call() {
    let checked = module(concat!(
        "operator answer<T>(value: T) -> i64\n",
        "impl const fn answer(value: i64) -> i64 => 7\n",
        "const fn check() -> i64 requires answer(str) -> i64 => 1\n",
        "const fn caller() -> i64 => check()\n",
    ));
    assert_eq!(
        checked.judged(),
        ["m.hgl:5:29 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-16 and ERR-15: a requirement's result arrow is taken as written.
/// A candidate that gives a `result<R, error>` or an `R?` does not
/// answer an arrow of `R`, and one that gives a `result<R, error>` does
/// not answer an arrow of `R?` either: a required call cannot
/// materialize the read (hgl_spec#306, option a). The call that makes
/// the instance rejects (`requires.unmet`), at the call. Asking for the
/// result whole, the TYPE-14 widening, and the ordinary direct-call
/// read still hold.
#[test]
fn a_requirement_s_result_arrow_is_taken_as_written() {
    let checked = module(concat!(
        "operator parse<R, T>(value: T) -> R\n",
        "impl const fn parse(value: str) -> result<i64, error> => convert<i64>(value)\n",
        "operator find<R, T>(value: T) -> R\n",
        "impl const fn find(value: str) -> i64? => null\n",
        "operator sure<R, T>(value: T) -> R\n",
        "impl const fn sure(value: str) -> i64 => 7\n",
        "const fn via_parse<T>(x: T) -> i64 requires parse(T) -> i64 => parse<i64>(x)\n",
        "const fn via_find<T>(x: T) -> i64 requires find(T) -> i64 => find<i64>(x)\n",
        "const fn via_nullable<T>(x: T) -> i64? requires parse(T) -> i64? => parse<i64?>(x)\n",
        "const fn via_whole<T>(x: T) -> result<i64, error>\n",
        "    requires parse(T) -> result<i64, error> => parse<result<i64, error>>(x)\n",
        "const fn via_widen<T>(x: T) -> i64? requires sure(T) -> i64? => sure<i64?>(x)\n",
        "const fn direct(x: str) -> i64 => parse<i64>(x)\n",
        "const fn calls() {\n",
        "    let a = via_parse(\"7\")\n",
        "    let b = via_find(\"x\")\n",
        "    let c = via_nullable(\"7\")\n",
        "    let d = via_whole(\"7\")\n",
        "    let e = via_widen(\"7\")\n",
        "    let f = direct(\"7\")\n",
        "}\n",
    ));
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect::<Vec<_>>(),
        [
            "constraint/requires.unmet",
            "constraint/requires.unmet",
            "constraint/requires.unmet",
        ],
        "{}",
        checked.report
    );
    assert_eq!(
        answers(&checked, "calls"),
        ["unread", "unread", "unread", "parse(str)", "sure(str)", ""],
        "{}",
        checked.report
    );
    // The ordinary direct call reads the candidate's result (ERR-15):
    // the same candidate is selected in `direct` as the whole-result
    // instance of `via_whole` takes.
    let source = selected_sources(&checked, "direct");
    assert_eq!(source.len(), 1, "{}", checked.report);
    assert!(
        source[0].contains("result<i64, error> => convert<i64>(value)"),
        "{}",
        checked.report
    );
}

/// GEN-5 and GEN-16: a candidate that guarantees its value under an
/// operator that declares `result<T, error>` still answers a
/// requirement that asks for the complete result, and the instance
/// delivers it whole.
#[test]
fn a_guaranteed_candidate_still_answers_a_complete_result_requirement() {
    let checked = module(concat!(
        "operator deliver<T>(value: T) -> result<T, error>\n",
        "impl const fn deliver(value: i64) -> i64 => value\n",
        "const fn via_deliver<T>(x: T) -> result<i64, error>\n",
        "    requires deliver(T) -> result<i64, error> => deliver(x)\n",
        "const fn calls() {\n",
        "    let d = via_deliver(7)\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(answers(&checked, "calls"), ["deliver(i64)"]);
}

/// GEN-16: the result arrow is taken as written for every operator,
/// Core's `convert` among them: a candidate that gives
/// `result<str, error>` answers no `convert(T) -> str`, and the call
/// rejects (`requires.unmet`). No rule special to `convert` decides it
/// (#939, superseding the special case of #978; hgl_spec#306).
#[test]
fn a_fallible_conversion_answers_no_text_requirement() {
    let checked = module(concat!(
        "struct Token { id: i64 }\n",
        "impl const fn convert(value: Token) -> result<str, error> => ok(\"word\")\n",
        "const fn word<T>(value: T) -> str requires convert(T) -> str =>\n",
        "    convert<str>(value)\n",
        "const fn whole<T>(value: T) -> result<str, error>\n",
        "    requires convert(T) -> result<str, error> => convert<result<str, error>>(value)\n",
        "const fn calls() {\n",
        "    let a = word(Token(id: 5))\n",
        "    let b = whole(Token(id: 5))\n",
        "}\n",
    ));
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect::<Vec<_>>(),
        ["constraint/requires.unmet"],
        "{}",
        checked.report
    );
    assert!(
        checked
            .report
            .contains("the `requires` of `word` does not hold for this call"),
        "{}",
        checked.report
    );
}

/// The `keyed` fragment of hgl-compiler#1150: GEN-10's `any` in its
/// equality form, the `requires` standing on the operator declaration
/// and restated by the native candidate. K names no parameter, so each
/// call's result resolves to `dict<str, f64>` only by the binding.
fn keyed_equality() -> String {
    concat!(
        "const fn scaled(price: f64, factor: f64) -> f64 => price * factor\n",
        "operator keyed<K, R, ...Ps, ...As>(\n",
        "    f: fn(...{Ps}) -> R,\n",
        "    args: ...{As for f},\n",
        ") -> dict<K, R>\n",
        "    requires any arg in arg_keys(As) { As[arg] == dict<K, Ps[arg]> }\n",
        "          && each arg in arg_keys(As) { As[arg] in {Ps[arg], dict<K, Ps[arg]>} }\n",
        "native impl fn keyed<K, R, ...Ps, ...As>(\n",
        "    f: fn(...{Ps}) -> R,\n",
        "    args: ...{As for f},\n",
        ") -> dict<K, R>\n",
        "    requires any arg in arg_keys(As) { As[arg] == dict<K, Ps[arg]> }\n",
        "          && each arg in arg_keys(As) { As[arg] in {Ps[arg], dict<K, Ps[arg]>} }\n",
    )
    .to_string()
}

/// GEN-10: an `any` on the operator declaration binds an unresolved
/// generic as one on a candidate does: the first pack entry for which
/// the equality can hold. `keyed(scaled, prices, two)` holds its `any`
/// at `price`, the first argument that is a dictionary of its
/// parameter's type, so K is `str` and the result is `dict<str, f64>`;
/// the call writes no type. `keyed(scaled, two, prices)` binds at
/// `factor`, the second entry, K being `str` there too.
#[test]
fn an_any_on_the_operator_declaration_binds_k() {
    let checked = module(
        &(keyed_equality()
            + "fn in_let(prices: dict<str, f64>, two: f64) -> dict<str, f64> {\n"
            + "    let out = keyed(scaled, prices, two)\n"
            + "    return out\n"
            + "}\n"
            + "fn two_types(two: f64, prices: dict<str, f64>) -> dict<str, f64> {\n"
            + "    let out = keyed(scaled, two, prices)\n"
            + "    return out\n"
            + "}\n"),
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(locals(&checked, "in_let")[2..], ["out: dict<str, f64>"]);
    assert_eq!(locals(&checked, "two_types")[2..], ["out: dict<str, f64>"]);
}

/// GEN-10: the two deliberate rejections of the fragment, each as
/// "does not hold", not as "not known to hold": with both arguments an
/// `f64` the `any` holds for no argument; with `by_id` a
/// `dict<i64, f64>` the `each` rejects it, K being `str` from `prices`.
#[test]
fn the_equality_fragment_rejections_are_unmet_not_untold() {
    let checked = module(
        &(keyed_equality()
            + "fn both(one: f64, two: f64) -> dict<str, f64> =>\n"
            + "    keyed(scaled, one, two)\n"
            + "fn by_id(prices: dict<str, f64>, by_id: dict<i64, f64>) -> dict<str, f64> =>\n"
            + "    keyed(scaled, prices, by_id)\n"),
    );
    assert_eq!(checked.findings.len(), 2, "{}", checked.report);
    for finding in &checked.findings {
        assert_eq!(finding.code, "constraint/requires.unmet");
        assert_eq!(finding.rule, "GEN-3");
    }
    assert!(
        checked.report.contains("does not hold"),
        "{}",
        checked.report
    );
    assert!(
        !checked.report.contains("not known to hold"),
        "{}",
        checked.report
    );
}

/// GEN-10: the operator declaration's `any` binds without a candidate
/// restating the `requires`: the same fragment with the `requires` on
/// the operator only.
#[test]
fn an_operator_declaration_any_binds_without_a_candidate_requires() {
    let checked = module(concat!(
        "const fn scaled(price: f64, factor: f64) -> f64 => price * factor\n",
        "operator keyed<K, R, ...Ps, ...As>(\n",
        "    f: fn(...{Ps}) -> R,\n",
        "    args: ...{As for f},\n",
        ") -> dict<K, R>\n",
        "    requires any arg in arg_keys(As) { As[arg] == dict<K, Ps[arg]> }\n",
        "          && each arg in arg_keys(As) { As[arg] in {Ps[arg], dict<K, Ps[arg]>} }\n",
        "native impl fn keyed<K, R, ...Ps, ...As>(\n",
        "    f: fn(...{Ps}) -> R,\n",
        "    args: ...{As for f},\n",
        ") -> dict<K, R>\n",
        "fn in_let(prices: dict<str, f64>, two: f64) -> dict<str, f64> {\n",
        "    let out = keyed(scaled, prices, two)\n",
        "    return out\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(locals(&checked, "in_let")[2..], ["out: dict<str, f64>"]);
}

/// GEN-10: a candidate-level `any` keeps binding as it does: with the
/// `requires` on the native candidate only, the same call still
/// resolves K as `str`.
#[test]
fn a_candidate_level_any_keeps_binding() {
    let checked = module(concat!(
        "const fn scaled(price: f64, factor: f64) -> f64 => price * factor\n",
        "operator keyed<K, R, ...Ps, ...As>(\n",
        "    f: fn(...{Ps}) -> R,\n",
        "    args: ...{As for f},\n",
        ") -> dict<K, R>\n",
        "native impl fn keyed<K, R, ...Ps, ...As>(\n",
        "    f: fn(...{Ps}) -> R,\n",
        "    args: ...{As for f},\n",
        ") -> dict<K, R>\n",
        "    requires any arg in arg_keys(As) { As[arg] == dict<K, Ps[arg]> }\n",
        "          && each arg in arg_keys(As) { As[arg] in {Ps[arg], dict<K, Ps[arg]>} }\n",
        "fn in_let(prices: dict<str, f64>, two: f64) -> dict<str, f64> {\n",
        "    let out = keyed(scaled, prices, two)\n",
        "    return out\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(locals(&checked, "in_let")[2..], ["out: dict<str, f64>"]);
}

/// GEN-13, GEN-3, EXPR-1: grouping a query leaves the verdict of a
/// resolved pack call unchanged.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_grouped_query_decides_pack_membership() {
    for (query, value, accepted) in [
        ("type(N)", "7", true),
        ("type(N)", "7.5", false),
        ("(type(N))", "7", true),
        ("(type(N))", "7.5", false),
    ] {
        let checked = module(&format!(
            "const fn checked<N, ...Ts>(xs: ...Ts) -> bool requires {query} in {{i64}} => true\n\
             const fn caller() -> bool => checked<{value}>(true)\n"
        ));
        let expected: &[&str] = if accepted {
            &NONE
        } else {
            &["m.hgl:3:30 constraint/requires.unmet GEN-3"]
        };
        assert_eq!(
            checked.summary(),
            expected,
            "{query}, {value}: {}",
            checked.report
        );
    }
}

/// GEN-16: recovery after an arrow cannot supply an unarrowed guarantee.
#[test]
fn missing_requirement_result_leaves_the_call_unproven() {
    let checked = common::check_broken(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "operator add<T>(a: T, b: T) -> T\n",
            "impl const fn add(a: i64, b: i64) -> i64 => a + b\n",
            "const fn checked<T, ...Ts>(x: T, xs: ...Ts) -> bool requires add(T, T) -> => true\n",
            "const fn caller() -> bool => checked(1, true)\n",
        ),
    )]);
    assert_eq!(checked.front_end_errors, 1);
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:30 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-3: when recovery leaves only the right operand, it is the first
/// written test and may settle the connective on its own.
#[test]
fn recovered_disjunction_can_accept_a_resolved_pack() {
    let checked = common::check_broken(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn checked<T, ...Ts>(x: T, xs: ...Ts) -> bool requires || T in {i64} => true\n",
            "const fn caller() -> bool => checked(1, true)\n",
        ),
    )]);
    assert_eq!(checked.front_end_errors, 1);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-3, GEN-17a: a key a quantifier binds is a constant, so a set that
/// holds one is a set of constants, whatever constant is sought in it. A
/// function's call and an operator's are each judged by the membership.
#[test]
fn a_constants_membership_in_a_set_of_pack_keys_is_judged() {
    // The quantifier and its test, the value parameter and what a call
    // gives it, a call the condition holds for, and one it does not.
    let named = [
        ("any", "w in {k}", "str = \"v\"", "v: 1", "a: 1"),
        ("any", "C in {k}", "", "v: 1", "a: 1"),
        ("any", "\"a\" in {k, \"zz\"}", "", "a: 1", "b: 1"),
        ("each", "!(w in {k})", "str = \"v\"", "a: 1", "a: 1, v: 1"),
        ("any", "\"a\" in {k, w}", "str = \"b\"", "a: 1", "c: 1"),
        ("any", "w in {k, C}", "str = \"q\"", "q: 1", "a: 1"),
        (
            "any",
            "w in {k} && Ps[k] in {i64}",
            "str = \"v\"",
            "v: 1",
            "v: \"s\"",
        ),
    ];
    let positional = [
        ("any", "w in {k}", "i64 = 1", "1, 2", "1"),
        ("any", "P in {k}", "", "1, 2", "1"),
        ("any", "1 in {k, 7}", "", "1, 2", "1"),
        ("each", "!(w in {k})", "i64 = 1", "1", "1, 2"),
    ];
    let cases = (named.iter().map(|case| ("...{Ps}", case)))
        .chain(positional.iter().map(|case| ("...Ps", case)));
    for (pack, &(quantifier, test, value, holds, fails)) in cases {
        let (parameter, given) = match value.split_once(" = ") {
            Some((ty, given)) => (format!(", const w: {ty}"), format!("{{w: {given}}}")),
            None => (String::new(), String::new()),
        };
        let head = format!("f<...Ps{parameter}>(args: {pack}) -> i64");
        let body = format!("requires {quantifier} k in arg_keys(Ps) {{ {test} }} => 1");
        let function = format!("const fn {head} {body}");
        let operator = format!("operator {head}\nimpl const fn {head} {body}");
        for (declared, code) in [
            (&function, "constraint/requires.unmet"),
            (&operator, "operator/operator.no_candidate"),
        ] {
            let call = |args: &str| {
                module(&format!(
                    "const C: str = \"v\"\nconst P: i64 = 1\n{declared}\n\
                     const fn caller() -> i64 => f{given}({args})\n"
                ))
            };
            let accepted = call(holds);
            assert_eq!(
                accepted.summary(),
                NONE,
                "{declared}: {holds}\n{}",
                accepted.report
            );
            let refused = call(fails);
            let codes: Vec<_> = refused.findings.iter().map(|found| &found.code).collect();
            assert_eq!(codes, [code], "{declared}: {fails}\n{}", refused.report);
            assert!(
                !refused.report.contains("not known to hold"),
                "{declared}: {fails}\n{}",
                refused.report
            );
        }
    }
}

/// GEN-3: a false surviving operand settles a recovered conjunction.
#[test]
fn recovered_conjunction_can_reject_a_call() {
    let checked = common::check_broken(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn checked<T>(x: T) -> bool requires && T in {i64} => true\n",
            "const fn caller() -> bool => checked(1.5)\n",
        ),
    )]);
    assert_eq!(checked.front_end_errors, 1);
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:30 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-10a, GEN-17: `types` and `arg_keys` view one type pack, and any
/// other operand rejects where it is written, called or not.
#[test]
fn a_pack_view_rejects_an_operand_that_is_no_pack() {
    let mismatch = "type/type.mismatch";
    for condition in [
        "each X in types(T) { X == i64 }",
        "any X in types(T) { X == i64 }",
        "each X in arg_keys(T) { T[X] == i64 }",
        "each X in types() { X == i64 }",
        "each X in types(items) { X == i64 }",
        "each X in types(Price) { X == i64 }",
        "each X in types(Ts, Us) { X == i64 }",
    ] {
        for declaration in [
            "const fn f<T, ...Ts, ...Us>(value: T, items: ...Ts, others: ...{Us}) -> i64",
            "operator f<T, ...Ts, ...Us>(value: T, items: ...Ts, others: ...{Us}) -> i64",
        ] {
            let body = if declaration.starts_with("const") {
                " => 1"
            } else {
                ""
            };
            let source =
                format!("struct Price {{ bid: f64 }}\n{declaration} requires {condition}{body}\n");
            let checked = module(&source);
            let codes: Vec<_> = checked.findings.iter().map(|f| f.code.as_str()).collect();
            assert_eq!(codes, [mismatch], "{source}\n{}", checked.report);
        }
    }
    for condition in [
        "each X in types(Ts) { X == i64 }",
        "each X in arg_keys(Us) { Us[X] == i64 }",
        // EXPR-1: parentheses around the name change nothing.
        "each X in types((Ts)) { X == i64 }",
        "each X in arg_keys((Us)) { Us[X] == i64 }",
    ] {
        let checked = module(&format!(
            "const fn f<...Ts, ...Us>(items: ...Ts, others: ...{{Us}}) -> i64 requires {condition} => 1\n"
        ));
        assert_eq!(checked.summary(), NONE, "{condition}\n{}", checked.report);
    }
}

/// GEN-17b.5: each resolves a key from the first pack against the second.
#[test]
fn a_public_quantifier_reports_the_pack_member_its_call_is_missing() {
    let source = |condition: &str, second: &str| {
        format!(
            "operator marked<T>(t: T) -> bool\n\
             impl const fn marked(t: i64) -> bool => true\n\
             operator via<...Us, ...Ts>(u: tuple<...Us>, t: tuple<...Ts>) -> bool\n    \
                 requires {condition}\n\
             impl const fn via<...Us, ...Ts>(u: tuple<...Us>, t: tuple<...Ts>) -> bool => true\n\
             const fn use_it(u: tuple<i64, bool>, t: {second}) -> bool => via(u, t)\n"
        )
    };
    let each = "each k in arg_keys(Us) { marked(Ts[k]) }";
    let checked = module(&source(each, "tuple<i64>"));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    let finding = &checked.findings[0];
    assert_eq!(finding.code, "type/pack.name", "{}", checked.report);
    assert!(
        finding.at.starts_with("m.hgl:7:") && checked.report.contains("pack `Ts` has no member"),
        "{}",
        checked.report
    );

    let checked = module(&source(each, "tuple<i64, i64>"));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let any = "any k in arg_keys(Us) { marked(Ts[k]) }";
    let checked = module(&source(any, "tuple<i64>"));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);

    let outer = concat!(
        "operator outer<...Us, ...Ts>(u: tuple<...Us>, t: tuple<...Ts>) -> bool\n",
        "    requires via(tuple<...Us>, tuple<...Ts>)\n",
        "impl const fn outer<...Us, ...Ts>(u: tuple<...Us>, t: tuple<...Ts>) -> bool => true\n",
        "const fn use_it",
    );
    let nested = |second| {
        source(each, second)
            .replace("const fn use_it", outer)
            .replace("=> via(u, t)", "=> outer(u, t)")
    };
    let checked = module(&nested("tuple<i64>"));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    let finding = &checked.findings[0];
    assert_eq!(finding.code, "type/pack.name", "{}", checked.report);
    let checked = module(&nested("tuple<i64, i64>"));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);

    // GEN-15: the successful disjunct settles the left subtree. The
    // unworked constant on the right cannot revive the pack fault.
    let guard = "(via(tuple<...Us>, tuple<...Ts>) || marked(i64)) && FLAG == true";
    let guarded = nested("tuple<i64>").replace("via(tuple<...Us>, tuple<...Ts>)", guard);
    let checked = module(&format!(
        "const fn flag() -> bool => true\nconst FLAG: bool = flag()\n{guarded}"
    ));
    assert!(
        checked
            .findings
            .iter()
            .all(|finding| finding.code != "type/pack.name"),
        "{}",
        checked.report
    );
}

/// GEN-10d, condition 5: a type pack is no type, so its bare name is not
/// an operand of a relation, a member of a set or a requirement's argument.
#[test]
fn a_bare_pack_in_a_condition_is_no_type() {
    for condition in [
        "Ts == i64",
        "i64 != Ts",
        "Ts in {i64}",
        "A in {Ts}",
        "leaf(Ts) -> str",
        "A == strip_null(Ts)",
    ] {
        for declaration in [
            "const fn f<A, ...Ts>(value: A, items: ...Ts) -> i64",
            "operator f<A, ...Ts>(value: A, items: ...Ts) -> i64\nimpl const fn f<A, ...Ts>(value: A, items: ...Ts) -> i64",
        ] {
            let source =
                format!("operator leaf<T>(v: T) -> str\n{declaration} requires {condition} => 1\n");
            let checked = module(&source);
            let found: Vec<_> = checked
                .findings
                .iter()
                .map(|f| (f.code.as_str(), f.primary.as_str()))
                .collect();
            assert_eq!(
                found,
                [("type/type.not_a_type", "Ts")],
                "{source}\n{}",
                checked.report
            );
        }
    }
    let checked =
        module("const fn f<...Ts>(items: ...Ts) -> i64 requires tuple<...Ts> == tuple<i64> => 1\n");
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-3, GEN-13: a constant compared by `!=` is held to the type of the
/// generic value parameter where it is written, as one compared by `==` is.
#[test]
fn a_constant_after_not_equal_is_of_the_parameters_type() {
    let mut cases = Vec::new();
    for (condition, code) in [
        ("mode {} .nothing", "name/member.unknown"),
        ("mode {} 1", "type/type.mismatch"),
        ("1 {} mode", "type/type.mismatch"),
        ("n {} \"a\"", "type/type.mismatch"),
        ("!(n {} \"a\")", "type/type.mismatch"),
        ("n {} 1 && mode {} .slow", ""),
    ] {
        for declaration in [
            "const fn f<const mode: Mode, const n: i64>() -> i64 requires {} => 1",
            "struct S<const mode: Mode, const n: i64> requires {} { v: i64 }",
            "operator f<const mode: Mode, const n: i64>(v: i64) -> i64 requires {}",
            "operator f<const mode: Mode, const n: i64>(v: i64) -> i64\n\
             impl const fn f<const mode: Mode, const n: i64>(v: i64) -> i64 requires {} => 1",
        ] {
            // Each declaration has its own private module on the original first line.
            let pair = [("equal", "=="), ("unequal", "!=")].map(|(name, relation)| {
                let name = format!("{name}_{}", cases.len());
                let condition = condition.replace("{}", relation);
                let declaration = declaration.replace("{}", &condition);
                let source = format!("module {name}\nenum Mode {{ slow, fast }}\n{declaration}\n");
                (format!("{name}.hgl"), source)
            });
            cases.push((pair, code));
        }
    }
    let files: Vec<_> = cases
        .iter()
        .flat_map(|(pair, _)| pair)
        .map(|(name, source)| (name.as_str(), source.as_str()))
        .collect();
    let checked = check(&files);
    // Group by file, retaining the rest of each summary in diagnostic order.
    let mut summaries = std::collections::BTreeMap::new();
    for finding in &checked.findings {
        let (file, position) = finding.at.split_once(':').expect("file:line:column");
        summaries.entry(file).or_insert_with(Vec::new).push((
            position,
            finding.code.as_str(),
            finding.rule,
        ));
    }
    for (pair, code) in cases {
        let [equal, unequal] = pair
            .each_ref()
            .map(|(name, _)| summaries.remove(name.as_str()).unwrap_or_default());
        let source = &pair[1].1;
        assert_eq!(unequal, equal, "{source}");
        let codes: Vec<_> = unequal.iter().map(|&(_, code, _)| code).collect();
        let expected: Vec<_> = [code].into_iter().filter(|code| !code.is_empty()).collect();
        assert_eq!(codes, expected, "{source}");
    }
    assert!(
        summaries.is_empty(),
        "unexpected diagnostics: {summaries:?}"
    );
}

/// GEN-10: only recovery inside the argument list changes view arity.
#[test]
fn pack_view_requires_one_written_entry() {
    let unmet = ["m.hgl:3:30 constraint/requires.unmet GEN-3"];
    for (view, expected) in [
        ("types(Ts,,)", unmet.as_slice()),
        ("(types{unused: 0,,}(Ts))", NONE.as_slice()),
    ] {
        let text = format!(
            "module m\n\
             const fn checked<...Ts>(xs: ...Ts) -> bool requires each U in {view} {{ U == i64 }} => true\n\
             const fn caller() -> bool => checked(1)\n"
        );
        let checked = common::check_broken(&[("m.hgl", &text)]);
        assert_eq!(checked.front_end_errors, 1, "{view}");
        assert_eq!(checked.summary(), expected, "{view}: {}", checked.report);
    }
}

/// GEN-7, D1: a body is judged with "each generic parameter standing for
/// what the `requires` says of it". A parameter the `requires` equates with
/// a constant, or with another parameter, is that one in every type the
/// body fits, in a function, a candidate, a graph and a node.
#[test]
fn a_size_the_requires_equates_is_that_size_in_the_body() {
    let checked = module(concat!(
        "const K: i64 = 3\n",
        "struct W<const n: i64> { v: list<i64, n> }\n",
        "const fn left<const n: i64>(x: i64) -> list<i64, n> requires n == 3 => [for i in 0..<n: x]\n",
        "const fn right<const n: i64>(x: i64) -> list<i64, n> requires 3 == n => [for i in 0..<n: x]\n",
        "const fn named<const n: i64>(x: i64) -> list<i64, n> requires n == K => [for i in 0..<n: x]\n",
        "const fn more<const n: i64>(x: i64) -> list<i64, n + 1> requires n == 3 => [for i in 0..<(n + 1): x]\n",
        "const fn two<const n: i64, const m: i64>(x: i64) -> list<i64, n> requires n == m => [for i in 0..<m: x]\n",
        "const fn chain<const n: i64, const m: i64, const k: i64>(v: list<i64, k>) -> list<i64, n> requires n == m && m == k && k == n => v\n",
        "const fn given<const n: i64>(v: list<i64, 3>) -> list<i64, n> requires n == 3 => v\n",
        "const fn single<const n: i64>(v: list<i64, 3>) -> list<i64, n> requires n in {3} => v\n",
        "const fn narrowed<const n: i64>(v: list<i64, 3>) -> list<i64, n> requires n in {3, 4} && n in {2, 3} => v\n",
        "const fn back<const n: i64>(v: list<i64, n>) -> list<i64, 3> requires n == 3 => v\n",
        "const fn local<const n: i64>(x: i64) -> i64 requires n == 3 {\n",
        "    let b: list<i64, n> = [for i in 0..<n: x]\n",
        "    return b[0]\n",
        "}\n",
        "const fn field<const n: i64>(x: i64) -> W<n> requires n == 3 => W<3>(v: [for i in 0..<n: x])\n",
        "fn graph<const n: i64>(x: i64) -> list<i64, n> requires n == 3 => [for i in 0..<n: x]\n",
        "fn node<const n: i64>(x: i64) -> list<i64, n> requires n == 3 { when { return [for i in 0..<n: x] } }\n",
        "operator ladder<const n: i64>(price: f64) -> list<f64, n>\n",
        "impl const fn ladder<const n: i64>(price: f64) -> list<f64, n> requires n == 1 => [for i in 0..<n: price]\n",
        "impl const fn ladder<const n: i64>(price: f64) -> list<f64, n> requires n != 1 => [for i in 0..<n: price + i]\n",
        "test calls { assert left<3>(1)[2] == 1 && two<2, 2>(1)[1] == 1 && ladder<1>(2.0)[0] == 2.0 }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-3, condition 2: what stands under `||` or `!=` says nothing of a
/// parameter's value, and condition 4: `k == 0.0` holds of the two zeros,
/// which are two constants (UNIT-13). Another size is still another size.
#[test]
fn a_size_the_requires_does_not_equate_is_no_other_size() {
    for source in [
        "const fn f<const n: i64>(x: i64) -> list<i64, n> requires n == 3 => [for i in 0..<4: x]\n",
        "const fn f<const n: i64>(v: list<i64, 4>) -> list<i64, n> requires n == 3 => v\n",
        "const fn f<const n: i64>(v: list<i64, 3>) -> list<i64, n> requires n == 3 || n == 4 => v\n",
        "const fn f<const n: i64>(v: list<i64, 3>) -> list<i64, n> requires n in {3, 4} => v\n",
        "const fn f<const n: i64, const m: i64>(v: list<i64, m>) -> list<i64, n> requires n != m => v\n",
        "struct Z<const k: f64> { v: i64 }\nconst fn f<const k: f64>(x: i64) -> Z<k> requires k == 0.0 => Z<0.0>(v: x)\n",
    ] {
        let checked = module(source);
        assert_eq!(checked.summary().len(), 1, "{source}: {}", checked.report);
        assert!(
            checked.summary()[0].contains("type/type.mismatch"),
            "{source}: {}",
            checked.report
        );
    }
}

/// GEN-3, GEN-15: an equality or a membership of a computed or grouped
/// operand is worked out with the call's values. Each row is a condition,
/// the generic parameters, and arguments that do not and do fit.
#[test]
fn a_requires_of_computed_operands_is_judged_at_the_call() {
    let rows = [
        ("const n: i64", "n + 1 == 3", "5", "2"),
        ("const n: i64", "3 == n + 1", "5", "2"),
        ("const n: i64", "-n == 3", "5", "-3"),
        ("const n: i64", "n + 1 in {3}", "5", "2"),
        ("const n: i64", "n + 1 != 3", "2", "5"),
        ("const n: i64", "!(n + 1 == 3)", "2", "5"),
        ("const n: i64, const m: i64", "n == m + 1", "5, 5", "6, 5"),
        ("const n: i64, const m: i64", "n in {m + 1}", "5, 5", "6, 5"),
        ("const n: i64", "(n) == 3", "5", "3"),
        ("T", "(T) == i64", "str", "i64"),
        ("T", "((T)) in {i64}", "str", "i64"),
        ("const n: i64", "(n > 2) == true", "1", "3"),
        ("const n: i64", "(n > 2) in {true}", "1", "3"),
        ("const n: i64", "(n > 2 && n < 5) != false", "7", "4"),
        (
            "const n: i64, const k: bool",
            "k == (n > 2)",
            "1, true",
            "3, true",
        ),
        ("const n: i64", "n + 1 == 4 || n == 7", "1", "3"),
        ("const s: str", "s + \"a\" == \"ba\"", "\"c\"", "\"b\""),
        ("const x: f64", "x * 2 == 3", "1.0", "1.5"),
    ];
    let mut text = String::new();
    let mut unmet = Vec::new();
    for (index, (generics, condition, unfit, fit)) in rows.into_iter().enumerate() {
        text += &format!(
            "const fn f{index}<{generics}>() -> i64 requires {condition} => 1\n\
             struct S{index}<{generics}> requires {condition} {{ v: i64 }}\n\
             const fn fit{index}() -> i64 => f{index}<{fit}>() + S{index}<{fit}>(v: 1).v\n"
        );
        for call in [
            format!("f{index}<{unfit}>()"),
            format!("S{index}<{unfit}>(v: 1).v"),
        ] {
            // `module` writes the module's line above the text.
            let line = text.lines().count() + 2;
            let before = format!("const fn unfit{line}() -> i64 => ");
            text += &format!("{before}{call}\n");
            unmet.push(format!(
                "m.hgl:{line}:{} constraint/requires.unmet GEN-3",
                before.len() + 1
            ));
        }
    }
    let checked = module(&text);
    assert_eq!(checked.summary(), unmet, "{}", checked.report);
    assert!(
        (checked.findings.iter()).all(|finding| finding.message.contains("does not hold")),
        "{}",
        checked.report
    );
}

/// GEN-3: a condition of constants alone is judged, and one this compiler
/// cannot work out is not taken to hold, though every argument is known.
#[test]
fn a_requires_that_is_not_told_for_known_arguments_is_refused() {
    let checked = module(concat!(
        "const A: i64 = 1\n",
        "const F: str = format(\"{}\", 1)\n",
        "const fn constant<T>(x: T) -> i64 requires A == 2 => 1\n",
        "const fn computed<const s: str>() -> i64 requires s == F => 1\n",
        "const fn a() -> i64 => constant(1)\n",
        "const fn b() -> i64 => computed<\"1\">()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:24 constraint/requires.unmet GEN-3",
            "m.hgl:7:24 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report
    );
    assert!(checked.findings[0].message.contains("does not hold"));
    assert!(checked.findings[1].message.contains("not known to hold"));
}

/// GEN-3, GEN-10: an application whose pack keeps the struct's `requires`
/// is not refused, written or in an instance.
#[test]
fn a_structs_requires_over_its_pack_is_not_refused_as_unjudged() {
    let checked = module(concat!(
        "struct Tagged<...Ts> requires each T in types(Ts) { T == i64 } { value: i64 }\n",
        "const fn read(value: Tagged<i64>) -> i64 => value.value\n",
        "const fn zero<T>() -> Tagged<T> requires T == i64 => {value: 0}\n",
        "const fn made() -> i64 => read(zero<i64>())\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-3, GEN-18: a call with no type pack that a graph instance completes
/// is judged with the laws of the function it gives. A law the function has
/// not, or the body does not state, is not met.
#[test]
fn a_law_is_judged_where_a_graph_instance_completes_the_call() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "operator plus<T>(a: T, b: T) -> T properties<i64> { associative }\n",
        "impl const fn plus(a: i64, b: i64) -> i64 => a + b\n",
        "const fn minus(a: i64, b: i64) -> i64 => a - b\n",
        "const fn keep<U>(value: U, f: const fn(i64, i64) -> i64) -> U requires associative(f) => value\n",
        "fn known<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let kept = keep(chosen, plus)\n",
        "    return kept\n",
        "}\n",
        "fn stated<T>(const input: T, f: const fn(i64, i64) -> i64) -> i64 requires associative(f) {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let kept = keep(chosen, f)\n",
        "    return kept\n",
        "}\n",
        "fn lacks<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let kept = keep(chosen, minus)\n",
        "    return kept\n",
        "}\n",
        "fn unstated<T>(const input: T, f: const fn(i64, i64) -> i64) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let kept = keep(chosen, f)\n",
        "    return kept\n",
        "}\n",
        "fn holds() -> i64 => known(3) + stated(3, plus)\n",
        "fn fails() -> i64 => lacks(3) + unstated(3, plus)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:30:22 constraint/requires.unmet GEN-3",
            "m.hgl:30:33 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report
    );
}

/// GEN-3, GEN-13b: `type(N)` is the type the parameter is declared with,
/// or else that of the value it is given, a list, a tuple or a module's
/// constant too, by `==`, `!=` and `in`, for a function, a struct and a
/// candidate. An empty list alone has no type, so nothing of it is known.
#[test]
fn a_requires_reads_the_type_of_a_list_or_a_tuple() {
    let checked = module(concat!(
        "const XS: list<i64> = [1, 2]\n",
        "const fn whole<N>() -> bool requires type(N) == list<i64> => true\n",
        "const fn other<N>() -> bool requires type(N) != i64 => true\n",
        "const fn among<N>() -> bool requires type(N) in {list<i64>, tuple<i64, str>} => true\n",
        "const fn typed<const N: list<i64>>() -> bool requires type(N) == list<i64> => true\n",
        "struct W<N> requires type(N) == list<i64> { v: i64 }\n",
        "operator pick(v: i64) -> i64\n",
        "impl const fn pick<const m: list<i64>>(v: i64) -> i64 requires type(m) == list<i64> => 1\n",
        "const fn a() -> bool => whole<[1, 2]>() && whole<XS>() && typed<[]>()\n",
        "const fn b() -> bool => other<[1, 2]>() && other<(1, \"a\")>()\n",
        "const fn c() -> bool => among<[1]>() && among<(1, \"a\")>()\n",
        "const fn d(w: W<[1]>) -> i64 => pick(1, m: [1]) + pick(1, m: [])\n",
        // Line 14: none of these holds.
        "const fn e() -> bool => whole<[\"a\"]>()\n",
        "const fn f() -> bool => other<3>()\n",
        "const fn g() -> bool => among<[1.5]>()\n",
        "const fn h(w: W<[\"a\"]>) -> i64 => 1\n",
        "const fn i() -> bool => other<[]>()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:25 constraint/requires.unmet GEN-3",
            "m.hgl:15:25 constraint/requires.unmet GEN-3",
            "m.hgl:16:25 constraint/requires.unmet GEN-3",
            "m.hgl:17:15 constraint/requires.unmet GEN-3",
            "m.hgl:18:25 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report
    );
}

/// ERR-9: a `requires` that names an operator with a rejected candidate is
/// not reported again where a function, a struct or a candidate has it.
#[test]
fn a_requires_of_a_rejected_candidate_is_reported_once() {
    let checked = module(concat!(
        "operator broken<T>(value: T) -> i64\n",
        "impl const fn broken<...Ts>(a: ...Ts, b: ...Ts) -> i64 => 1\n",
        "const fn needs<T>(v: T) -> i64 requires broken(T) -> i64 => 1\n",
        "struct S<T> requires broken(T) -> i64 { v: T }\n",
        "operator via<T>(v: T) -> i64\n",
        "impl const fn via<T>(v: T) -> i64 requires broken(T) -> i64 => 1\n",
        "const fn called(s: S<i64>) -> i64 => needs(1) + via(1)\n",
    ));
    assert_eq!(
        checked.judged(),
        ["m.hgl:3:39 type/pack.duplicate FN-8"],
        "{}",
        checked.report
    );
}

/// GEN-3, GEN-17, TYPE-18: a struct applied to a member or an expansion
/// of a pack, or to the `type(...)` of a value of the declaration's own
/// parameter, is told where those are given, not where it is written.
#[test]
fn a_requires_of_an_argument_not_yet_given_is_not_refused() {
    let checked = module(concat!(
        "struct Only<T> requires T == i64 || T == tuple<i64, i64> { v: T }\n",
        "const KEY: str = \"item\"\n",
        "const fn subject(item: i64) -> i64 => item\n",
        "const fn relay<...Ps>(f: const fn(...{Ps}) -> i64, held: Only<Ps[KEY]>?) -> i64 => 1\n",
        "const fn spread<...Ts>(held: Only<tuple<...Ts>>?, rest: ...Ts) -> i64 => 1\n",
        "const fn uses() -> i64 => relay(subject, null) + spread(null, 1, 2)\n",
        "const INTEGER: Type = type(1)\n",
        "struct Tagged<const K: Type> requires K == INTEGER { id: i64? }\n",
        "const fn rows<T>() -> list<T> => []\n",
        "struct Outer<T> { item: T?\n nested: Tagged<type(rows<T>()[0])>? }\n",
        "test made { let held = Outer<i64>() }\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-3, GEN-5 (A6), GEN-6: a candidate's computed condition, its
/// operator's, and the check of a candidate's declared types against it.
#[test]
fn a_computed_requires_of_a_candidate_or_its_operator_is_judged() {
    let checked = module(concat!(
        "operator only<const n: i64>(v: list<i64, n>) -> i64\n",
        "impl const fn only<const n: i64>(v: list<i64, n>) -> i64 requires n * 2 == 6 => 1\n",
        "operator even<const n: i64>(v: list<i64, n>) -> i64 requires n % 2 == 0\n",
        "impl const fn even<const n: i64>(v: list<i64, n>) -> i64 => 1\n",
        "const fn a(v: list<i64, 3>) -> i64 => only(v)\n",
        "const fn b(v: list<i64, 4>) -> i64 => only(v)\n",
        "const fn c(v: list<i64, 4>) -> i64 => even(v)\n",
        "const fn d(v: list<i64, 3>) -> i64 => even(v)\n",
        "operator pair<const n: i64>(v: list<i64, n>) -> i64 requires n + 1 == 3\n",
        "impl const fn pair(v: list<i64, 3>) -> i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:39 operator/operator.no_candidate GEN-5",
            "m.hgl:9:39 operator/operator.no_candidate GEN-5",
            "m.hgl:11:15 operator/impl.requires GEN-6",
        ],
        "{}",
        checked.report
    );
}

/// GEN-3, TYPE-18: a type is a value, so a generic value parameter of
/// `Type` is compared with a type written out or with a type parameter.
#[test]
fn a_type_value_is_compared_with_a_type() {
    for (condition, met, unmet) in [
        ("K == i64", "1", "\"s\""),
        ("i64 == K", "1", "\"s\""),
        ("K != i64", "\"s\"", "1"),
        ("!(K == i64)", "\"s\"", "1"),
        ("K in {i64, f64}", "1.0", "\"s\""),
        ("K == list<i64>", "[1]", "[\"s\"]"),
        ("K == INTEGER", "1", "\"s\""),
        ("T == K", "1", "\"s\""),
        ("K == T", "1", "\"s\""),
        ("T in {K, str}", "1", "1.0"),
        ("type(N) == K", "1", "\"s\""),
    ] {
        let checked = module(&format!(
            "const INTEGER: Type = type(1)\n\
             const fn f<const K: Type, T, const N: i64>() -> i64 requires {condition} => 1\n\
             operator op<const K: Type, T, const N: i64>(x: T) -> i64\n\
             impl const fn op<const K: Type, T, const N: i64>(x: T) -> i64 requires {condition} => 1\n\
             const fn a() -> i64 => f<type({met}), i64, 1>() + op{{K: type({met}), N: 1}}(1)\n\
             const fn b() -> i64 => f<type({unmet}), i64, 1>()\n\
             const fn c() -> i64 => op{{K: type({unmet}), N: 1}}(1)\n"
        ));
        assert_eq!(
            checked.summary(),
            [
                "m.hgl:7:24 constraint/requires.unmet GEN-3",
                "m.hgl:8:24 operator/operator.no_candidate GEN-5",
            ],
            "{condition}\n{}",
            checked.report
        );
        assert!(!checked.report.contains("not known to hold"), "{condition}");
    }
}

/// GEN-3, GEN-10, GEN-17: a pack's key is tested for membership of a set.
#[test]
fn a_pack_key_in_a_set_of_constants_is_judged() {
    let checked = module(concat!(
        "const fn keyed<...Ps>(args: ...{Ps}) -> i64\n",
        "    requires each arg in arg_keys(Ps) { arg in {\"a\", \"b\"} } => 1\n",
        "operator sel<...Ps>(args: ...{Ps}) -> i64\n",
        "impl const fn sel<...Ps>(args: ...{Ps}) -> i64\n",
        "    requires each arg in arg_keys(Ps) { arg in {\"a\", \"b\"} } => 1\n",
        "const fn a() -> i64 => keyed(a: 1, b: 2) + sel(a: 1)\n",
        "const fn b() -> i64 => keyed(c: 1)\n",
        "const fn c() -> i64 => sel(c: 1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:24 constraint/requires.unmet GEN-3",
            "m.hgl:9:24 operator/operator.no_candidate GEN-5",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7c: `calls` in a generic body, each with whether the body makes the
/// callee's `requires` hold. A refusal is one `requires.unmet`.
fn assert_body_calls(cases: &[(String, bool)]) {
    for (text, accepted) in cases {
        let checked = module(text);
        let codes: Vec<_> = checked.findings.iter().map(|found| &found.code).collect();
        if *accepted {
            assert!(codes.is_empty(), "{text}\n{}", checked.report);
        } else {
            assert_eq!(codes, ["constraint/requires.unmet"], "{text}");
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

/// GEN-3d, GEN-7c, GEN-17: a quantified member can also be a caller's U.
#[test]
fn a_strip_null_alternative_can_read_a_supplied_pack_member() {
    assert_body_calls(&[(
        "const fn inner<A, ...Bs>(a: A, b: ...Bs) -> i64\n\
             requires each k in arg_keys(Bs) { !(A in {str, strip_null(Bs[k])}) } => 1\n\
         const fn outer<U>(n: i64, x: U) -> i64 => inner(n, x)\n"
            .to_string(),
        false,
    )]);
}

/// GEN-3, GEN-17: a key a quantifier binds is a constant, and its
/// membership in a set of constants is judged as its equalities are.
#[test]
fn a_pack_keys_membership_is_judged() {
    let named = |condition: &str, call: &str| {
        format!(
            "const fn keyed<...Ps>(args: ...{{Ps}}) -> i64 requires {condition} => 1\n\
             const fn caller() -> i64 => keyed({call})\n"
        )
    };
    let either = r#"each arg in arg_keys(Ps) { arg in {"a", "b"} }"#;
    let positional = |call: &str| {
        format!(
            "const fn keyed<...Ps>(args: ...Ps) -> i64 \
             requires each k in arg_keys(Ps) {{ k in {{0, 1}} }} => 1\n\
             const fn caller() -> i64 => keyed({call})\n"
        )
    };
    for (text, accepted) in [
        (named(either, "a: 1, b: 2"), true),
        (named(either, "c: 1"), false),
        (
            named(r#"any arg in arg_keys(Ps) { arg in {"a"} }"#, "a: 1, b: 2"),
            true,
        ),
        (
            named(r#"any arg in arg_keys(Ps) { arg in {"c"} }"#, "a: 1, b: 2"),
            false,
        ),
        (
            named(
                r#"each arg in arg_keys(Ps) { !(arg in {"c"}) }"#,
                "a: 1, b: 2",
            ),
            true,
        ),
        (
            named(
                r#"each arg in arg_keys(Ps) { !(arg in {"b"}) }"#,
                "a: 1, b: 2",
            ),
            false,
        ),
        (
            named(
                r#"each arg in arg_keys(Ps) { arg in {"a", "b"} && Ps[arg] in {i64} }"#,
                "a: 1",
            ),
            true,
        ),
        (positional("1, 2"), true),
        (positional("1, 2, 3"), false),
    ] {
        let checked = module(&text);
        assert_eq!(
            checked.findings.is_empty(),
            accepted,
            "{text}\n{}",
            checked.report
        );
        assert!(
            accepted || checked.report.contains("does not hold for this call"),
            "{text}\n{}",
            checked.report
        );
    }
}

/// GEN-10, GEN-17: an operator's candidate whose keys are outside the set
/// is not admitted.
#[test]
fn a_candidate_is_refused_by_a_pack_keys_membership() {
    let call = |key: &str| {
        module(&format!(
            "operator sel<...Ps>(args: ...{{Ps}}) -> i64\n\
             impl const fn sel<...Ps>(args: ...{{Ps}}) -> i64 \
             requires each arg in arg_keys(Ps) {{ arg in {{\"a\", \"b\"}} }} => 1\n\
             const fn caller() -> i64 => sel({key}: 1)\n"
        ))
    };
    assert_eq!(call("a").summary(), NONE);
    let refused = call("c");
    let codes: Vec<_> = refused.findings.iter().map(|found| &found.code).collect();
    assert_eq!(
        codes,
        ["operator/operator.no_candidate"],
        "{}",
        refused.report
    );
}

/// GEN-7c: a type of the caller's is one type with itself, whatever it is,
/// and is not known to be another, or to differ from it.
#[test]
fn a_callers_type_equals_itself() {
    let pair = |condition: &str, caller: &str| {
        format!("const fn inner<A, B>(a: A, b: B) -> i64 requires {condition} => 1\n{caller}\n")
    };
    let one = "const fn outer<U>(x: U, y: U) -> i64 => inner(x, y)";
    assert_body_calls(&[
        (pair("A == B", one), true),
        (pair("A in {i64, B}", one), true),
        (pair("A != B", one), false),
        (pair("!(A == B)", one), false),
        (
            pair(
                "A == B",
                "const fn outer<U, V>(x: U, y: V) -> i64 => inner(x, y)",
            ),
            false,
        ),
        (
            pair(
                "A != B",
                "const fn outer<U, V>(x: U, y: V) -> i64 => inner(x, y)",
            ),
            false,
        ),
        (
            pair(
                "A == B",
                "const fn outer<U>(x: list<U>, y: U) -> i64 => inner(x, y)",
            ),
            false,
        ),
        (
            "struct Box<T> { v: T }\n\
             const fn inner<T, U>(x: T, y: U) -> i64 requires T == Box<U> => 1\n\
             const fn outer<U>(b: Box<U>, u: U) -> i64 => inner(b, u)\n"
                .to_string(),
            true,
        ),
        // Beside a condition a membership has to settle.
        (
            "const fn inner<A, B, C>(a: A, b: B, c: C) -> i64 \
             requires A == B && C in {i64, f64} => 1\n\
             const fn outer<U, V>(x: U, y: U, z: V) -> i64 \
             requires V in {i64, f64} => inner(x, y, z)\n"
                .to_string(),
            true,
        ),
        // The callee's parameters are the caller's where it calls itself.
        (
            "const fn f<A, B>(a: A, b: B) -> i64 requires A == B => f(a, a)\n".to_string(),
            true,
        ),
        (
            "const fn f<A, B, C>(a: A, b: B, c: C) -> i64 requires A == B => f(a, c, b)\n"
                .to_string(),
            false,
        ),
    ]);
}

/// GEN-7c: a condition the caller states as the callee does holds for
/// everything the caller admits, whatever its form.
#[test]
fn a_condition_the_caller_states_holds_for_the_callee() {
    let relay = |generics: &str, inputs: &str, call: &str, inner: &str, outer: &str| {
        format!(
            "enum M {{ a, b, c }}\n\
             const fn inner{generics}({inputs}) -> i64 requires {inner} => 1\n\
             const fn outer{generics}({inputs}) -> i64 requires {outer} => {call}\n"
        )
    };
    let one = |inner: &str, outer: &str| relay("<T>", "x: T", "inner(x)", inner, outer);
    let two = |inner: &str, outer: &str| relay("<A, B>", "a: A, b: B", "inner(a, b)", inner, outer);
    let mode =
        |inner: &str, outer: &str| relay("<const m: M>", "x: i64", "inner<m>(x)", inner, outer);
    let count = |inner: &str, call: &str| relay("<const n: i64>", "x: i64", call, inner, "n != 0");
    let same =
        |build: &dyn Fn(&str, &str) -> String, condition: &str| (build(condition, condition), true);
    let numbers = "each T in field_types(S) { T in {i64, f64} }";
    let fields = |outer: &str| relay("<S>", "x: S", "inner(x)", numbers, outer);
    assert_body_calls(&[
        same(&one, "T in {i64, f64} || T == str"),
        same(&one, "T != i64"),
        same(&one, "strip_null(T) in {i64, f64}"),
        same(&two, "A == B"),
        same(&two, "A in struct && !(A == B)"),
        same(&mode, "m != .c"),
        (count("n != 0", "inner<n>(x)"), true),
        (fields(numbers), true),
        (fields("each Q in field_types(S) { Q in {i64, f64} }"), true),
        (two("A == B", "B == A"), true),
        (two("A == B || A == i64", "A == B"), true),
        // Another condition, or the same of another argument.
        (one("T != str", "T != i64"), false),
        (one("!(T != i64)", "T != i64"), false),
        (two("A == B", "A == B || A == i64"), false),
        (mode("m != .c", "m != .b"), false),
        (count("n != 0", "inner<n - 1>(x)"), false),
        (fields("any T in field_types(S) { T in {i64, f64} }"), false),
        (
            fields("each T in field_types(S) { T in {i64, str} }"),
            false,
        ),
        (
            "const fn inner<A, B>(a: A, b: B) -> i64 requires A == B => 1\n\
             const fn outer<A, B, C>(a: A, b: B, c: C) -> i64 requires A == B => inner(a, c)\n"
                .to_string(),
            false,
        ),
        (
            "const fn f<A, B>(a: A, b: B) -> i64 requires A != i64 => f(a, a)\n".to_string(),
            true,
        ),
        (
            "const fn f<A, B>(a: A, b: B) -> i64 requires A != i64 => f(b, a)\n".to_string(),
            false,
        ),
        // GEN-13: an equality of the types of two values (#1696).
        (
            "const fn inner<A, B>() -> bool requires type(A) == type(B) => true\n\
             const fn outer<N, M>() -> bool requires type(N) == type(M) => inner<N, M>()\n"
                .to_string(),
            true,
        ),
    ]);
}

/// UNIT-10, GEN-7c: a condition is compared by what its names stand for,
/// not by their spelling, where the two are in different modules.
#[test]
fn a_stated_condition_is_compared_by_what_it_names() {
    let across = |callee: &str| {
        check(&[
            (
                "a.hgl",
                "module a\nexport struct P { v: i64 }\n\
                 export const fn inner<T>(x: T) -> i64 requires T != P => 1\n",
            ),
            (
                "m.hgl",
                &format!(
                    "module m\nuse a as a\nstruct P {{ v: i64 }}\n\
                     const fn outer<T>(x: T) -> i64 requires T != {callee} => a::inner(x)\n"
                ),
            ),
        ])
    };
    let one = across("a::P");
    assert_eq!(one.summary(), NONE, "{}", one.report);
    let other = across("P");
    let codes: Vec<_> = other.findings.iter().map(|found| &found.code).collect();
    assert_eq!(codes, ["constraint/requires.unmet"], "{}", other.report);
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

/// GEN-3, GEN-17a, UNIT-13: a condition that compares a generic value
/// parameter or a pack's key with a constant this compiler does not work
/// out is reported, and not taken to hold.
#[test]
fn a_requires_of_a_constant_not_worked_out_is_refused() {
    for (generics, condition, call) in [
        ("const w: str", "w == F", "f<\"v\">()"),
        ("const w: str", "w in {F}", "f<\"v\">()"),
        ("...Ps", "any k in arg_keys(Ps) { k == F }", "f(b: 1)"),
        ("...Ps", "any k in arg_keys(Ps) { k in {F} }", "f(b: 1)"),
    ] {
        let taken = if generics == "...Ps" {
            "named: ...{Ps}"
        } else {
            ""
        };
        let checked = module(&format!(
            "const F: str = format(\"{{}}\", 1)\n\
             const fn f<{generics}>({taken}) -> i64 requires {condition} => 1\n\
             const fn uses() -> i64 => {call}\n"
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:4:27 constraint/requires.unmet GEN-3"],
            "{condition}\n{}",
            checked.report
        );
        assert!(checked.findings[0].message.contains("not known to hold"));
    }
}

/// GEN-3: a `requires` "reads no value a program computes as it runs": a
/// parameter inside an expression is rejected as one named alone is. A
/// generic value parameter, a constant and `type(x)` stand (GEN-13).
#[test]
fn a_requires_that_reads_a_parameter_in_an_expression_is_rejected() {
    let checked = module(concat!(
        "struct Quote { size: i64 }\n",
        "const K: i64 = 1\n",
        "const fn a(quote: Quote) -> i64 requires quote.size == 1 => 1\n",
        "const fn b(x: i64) -> i64 requires 1 == x + 1 => 1\n",
        "fn c(x: i64) -> i64 requires x + 1 == 1 => x\n",
        "const fn d(xs: list<i64>) -> i64 requires xs[0] == 1 => 1\n",
        "const fn e(x: i64) -> i64 requires (x) in {1} => 1\n",
        "const fn g(x: i64) -> i64 requires 1 in {x + 1} => 1\n",
        "const fn h<const n: i64>() -> i64 requires strip_null(n) == i64 => 1\n",
        "const fn i(x: i64) -> i64 requires x == 1 => 1\n",
        "const fn j<const n: i64>() -> i64 requires n + K == 3 => 1\n",
        "const fn k<T>(x: T) -> i64 requires strip_null(T) == i64 && type(x) == i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:42 type/type.not_a_type GEN-3",
            "m.hgl:5:41 type/type.not_a_type GEN-3",
            "m.hgl:6:30 type/type.not_a_type GEN-3",
            "m.hgl:7:43 type/type.not_a_type GEN-3",
            "m.hgl:8:37 type/type.not_a_type GEN-3",
            "m.hgl:9:42 type/type.not_a_type GEN-3",
            "m.hgl:10:55 type/type.not_a_type GEN-13",
            "m.hgl:11:36 type/type.not_a_type UNIT-10",
        ],
        "{}",
        checked.report
    );
}

/// GEN-3, GEN-16: a constraint call "grants no arbitrary function calls":
/// what is neither an operator nor a predicate is rejected where the
/// `requires` is written, and so is an operator's name alone.
#[test]
fn a_requires_that_calls_no_operator_is_rejected_where_it_is_written() {
    let prelude = concat!(
        "struct S { v: i64 }\n",
        "enum Color { red }\n",
        "const C: i64 = 1\n",
        "operator op<T>(v: T) -> i64\n",
        "impl const fn op(v: i64) -> i64 => 1\n",
        "const fn small(n: i64) -> bool => false\n",
        "fn g(n: i64) -> i64 => n\n",
    );
    let rows = [
        ("small(T)", 1, "GEN-16"),
        ("!small(T)", 2, "GEN-16"),
        ("small(T) -> bool", 1, "GEN-16"),
        ("small(7)", 1, "GEN-16"),
        ("g(T)", 1, "GEN-16"),
        ("S(T)", 1, "GEN-16"),
        ("Color(T)", 1, "GEN-16"),
        ("C(T)", 1, "GEN-16"),
        ("T == i64 && small(1) == true", 13, "GEN-3"),
        ("h(T)", 1, "GEN-16"),
    ];
    let mut text = format!("{prelude}operator w<T>(x: T, h: const fn(T) -> bool) -> i64\n");
    let mut rejected = Vec::new();
    for (index, (condition, column, rule)) in rows.into_iter().enumerate() {
        for name in [format!("const fn f{index}"), "impl const fn w".to_string()] {
            let line = text.lines().count() + 2;
            let before = format!("{name}<T>(x: T, h: const fn(T) -> bool) -> i64 requires ");
            text += &format!("{before}{condition} => 1\n");
            rejected.push(format!(
                "m.hgl:{line}:{} local:constraint/requirement.callee {rule}",
                before.len() + column
            ));
        }
    }
    let checked = module(&text);
    assert_eq!(checked.judged(), rejected, "{}", checked.report);
    let checked = module(&format!(
        "{prelude}{}",
        concat!(
            "struct R<T> requires small(T) { v: T }\n",
            "const fn a<const n: i64>() -> i64 requires op(n) => 1\n",
            "const fn b<T>(x: T) -> i64 requires T == i64 || op => 1\n",
            "const fn c<T>(f: const fn(T, T) -> T, x: T) -> i64\n",
            "    requires associative(f) && !commutative(f) && op(T) => 1\n",
        )
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:9:22 local:constraint/requirement.callee GEN-16",
            "m.hgl:10:47 constraint/requirement.operand GEN-16",
            "m.hgl:11:49 type/type.mismatch GEN-3",
        ],
        "{}",
        checked.report
    );
}

/// GEN-3: a struct applied in the generic arguments of a call, or of a
/// function given by name, is held to its `requires` at that argument.
#[test]
fn a_struct_applied_in_a_generic_argument_is_held_to_its_requires() {
    let checked = module(concat!(
        "struct Price<T> requires T in {i64, f64} { value: T }\n",
        "struct W<const n: i64> requires n in {1, 2} { v: i64 }\n",
        "struct Box<T> { v: T? }\n",
        "const fn count<T>(n: i64) -> i64 => n\n",
        "const fn apply(by: const fn(i64) -> i64) -> i64 => by(1)\n",
        "fn mk<T>(x: i64) -> i64 => x\n",
        "const fn a() -> i64 => count<Price<str>>(1)\n",
        "const fn b() -> i64 => count<list<Price<str>>>(1)\n",
        "fn c(x: i64) -> i64 => mk<Price<str>>(x)\n",
        "const fn d() -> i64 => apply(count<Price<str>>)\n",
        "const fn e() -> i64 => count<W<9>>(1)\n",
        "const fn f() -> i64 => count<Price<i64>>(1) + count<W<2>>(1)\n",
        "const fn g() -> bool => Box<Price<str>>(v: null).v == null\n",
        "const fn generic<U>() -> i64 => count<Price<U>>(1)\n",
        "const fn h() -> i64 => generic<i64>() + generic<str>()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:30 constraint/requires.unmet GEN-3",
            "m.hgl:9:30 constraint/requires.unmet GEN-3",
            "m.hgl:10:27 constraint/requires.unmet GEN-3",
            "m.hgl:11:36 constraint/requires.unmet GEN-3",
            "m.hgl:12:30 constraint/requires.unmet GEN-3",
            "m.hgl:14:25 constraint/requires.unmet GEN-3",
            "m.hgl:15:39 constraint/requires.unmet GEN-7",
        ],
        "{}",
        checked.report
    );
}

/// GEN-6d, GEN-7a, GEN-16: a requirement that writes no arrow gives the
/// body the result the operator declares, where every candidate gives it for
/// the types supplied. A field the result lacks is `member.unknown` where the
/// body is declared (EXPR-7). A result no input decides stays unknown (#2767).
#[test]
fn a_requirement_with_no_arrow_gives_the_operators_declared_result() {
    let declared = concat!(
        "struct Point {\n    x: i64\n}\n",
        "operator as_point<T>(value: T) -> Point\n",
        "impl const fn as_point(value: i64) -> Point => Point(x: value)\n",
        "operator front<V>(items: list<V>) -> V\n",
        "impl const fn front(items: list<i64>) -> i64 => items[0]\n",
        "operator made<V, R>(value: V) -> R\n",
        "impl const fn made(value: i64) -> Point => Point(x: value)\n",
    );
    for (body, expected) in [
        (
            "const fn read<T>(v: T) -> i64 requires as_point(T) => as_point(v).x",
            None,
        ),
        (
            "const fn first<T>(v: list<T>) -> T requires front(list<T>) => front(v)",
            None,
        ),
        (
            "fn hook<T>(v: T) -> i64 requires as_point(T) { when { return as_point(v).x } }",
            None,
        ),
        (
            "const fn open<T>(v: T) -> i64 requires made(T) => made(v).nope",
            None,
        ),
        (
            "const fn read<T>(v: T) -> i64 requires as_point(T) => as_point(v).nope",
            Some("m.hgl:11:67 name/member.unknown EXPR-7"),
        ),
        (
            "const fn first<T>(v: list<T>) -> i64 requires front(list<T>) => front(v)",
            Some("m.hgl:11:65 type/type.mismatch EXPR-5"),
        ),
    ] {
        let checked = module(&format!("{declared}{body}\n"));
        let expected: Vec<_> = expected.into_iter().collect();
        assert_eq!(checked.summary(), expected, "{body}: {}", checked.report);
    }
}

/// GEN-6d, GEN-7g, GEN-16c: a requirement with no arrow leaves the result to
/// each instance where a candidate may give another than the one declared for
/// the types supplied: it may take one of them widened, or give an R for a
/// declared `R?`. Of two requirements supplied alike, the one that gives what
/// the place expects is the call (GEN-5).
#[test]
fn a_requirement_with_no_arrow_leaves_a_result_candidates_may_vary() {
    let declared = concat!(
        "abstract struct Shape {\n    x: i64\n}\n",
        "struct Round : Shape {\n    r: i64\n}\n",
        "operator mix<V>(a: V, b: V) -> V\n",
        "impl const fn mix(a: f64, b: f64) -> f64 => a + b\n",
        "impl const fn mix(a: Shape, b: Shape) -> Shape => b\n",
        "operator listed<V>(value: V) -> list<V>\n",
        "impl const fn listed(value: Shape) -> list<Shape> => [value]\n",
        "operator present<V>(value: V?) -> list<V>\n",
        "impl const fn present(value: i64?) -> list<i64> => []\n",
        "operator paired<V>(value: tuple<V?, i64>) -> V\n",
        "impl const fn paired(value: tuple<i64?, i64>) -> i64 => value[1]\n",
        "operator maybe<V>(value: V) -> Round?\n",
        "impl const fn maybe(value: i64) -> Round => Round(x: value, r: 1)\n",
    );
    for (body, call) in [
        (
            "const fn f<T>(a: T, b: f64) -> f64 requires mix(T, f64) => mix(a, b)",
            "f(1.5, 2.5) == 4.0",
        ),
        (
            "const fn f<T>(a: T, b: Shape) -> Shape requires mix(T, Shape) => mix(a, b)",
            "f(Round(x: 1, r: 1), Round(x: 2, r: 1)).x == 2",
        ),
        (
            "const fn f<T>(a: f64, b: T) -> T requires mix(f64, T) => mix(a, b)",
            "f(1.5, 2.5) == 4.0",
        ),
        (
            "const fn f<T>(v: T) -> list<Shape> requires listed(T) => listed(v)",
            "f(Round(x: 1, r: 1))[0].x == 1",
        ),
        (
            "const fn f<T>(v: T) -> list<i64> requires present(T) => present(v)",
            "f(1) == []",
        ),
        (
            "const fn f<T>(v: tuple<T, i64>) -> i64 requires paired(tuple<T, i64>) => paired(v)",
            "true",
        ),
        (
            "const fn f<T>(v: T) -> list<Round> requires maybe(T) => [maybe(v)]",
            "f(1)[0].x == 1",
        ),
        (
            "const fn f<T>(v: T) -> Round requires maybe(T) && maybe(T) -> Round => maybe(v)",
            "f(1).x == 1",
        ),
    ] {
        let checked = module(&format!("{declared}{body}\ntest t {{ assert {call} }}\n"));
        assert_eq!(checked.summary(), NONE, "{body}: {}", checked.report);
    }
}

/// GEN-7b, GEN-7c: a candidate's condition on a value the body passes on
/// holds where the body states the same of it, whether the body declares the
/// type of the value or not. One that states another, or states it under a
/// disjunction, does not make the candidate known (#778).
#[test]
fn a_candidates_condition_the_body_states_holds() {
    for (stated, expected) in [
        (
            "<const N: i64>(items: list<i64, N>) -> i64 requires N != 0",
            None,
        ),
        ("<N>(items: list<i64, N>) -> i64 requires N != 0", None),
        (
            "<N>(items: list<i64, N>) -> i64 requires 0 != N && N != 7",
            None,
        ),
        ("<N>(items: list<i64, N>) -> i64", Some(())),
        ("<N>(items: list<i64, N>) -> i64 requires N != 1", Some(())),
        (
            "<N>(items: list<i64, N>) -> i64 requires N != 0 || N == 0",
            Some(()),
        ),
        (
            "<N, M>(items: list<i64, N>, more: list<i64, M>) -> i64 requires M != 0",
            Some(()),
        ),
    ] {
        for declared in [
            // One candidate that is a graph, called in a graph.
            format!(
                "operator first_of<C>(items: C) -> i64\n\
                 impl fn first_of<N>(items: list<i64, N>) -> i64 requires N != 0 => items[0]\n\
                 fn total{stated} => first_of(items)\n"
            ),
            // One value candidate, whose `N` declares its type.
            format!(
                "operator pick<C>(items: C) -> i64\n\
                 impl const fn pick<const N: i64>(items: list<i64, N>) -> i64 requires N != 0 => 1\n\
                 const fn total{stated} => pick(items)\n"
            ),
        ] {
            let checked = module(&declared);
            // The second takes no `N` whose type the body leaves open.
            if declared.starts_with("operator pick") && !stated.starts_with("<const") {
                continue;
            }
            let codes: Vec<_> = checked
                .summary()
                .iter()
                .filter(|line| line.contains("operator/operator.no_candidate GEN-5"))
                .map(|_| ())
                .collect();
            assert_eq!(
                codes,
                Vec::from_iter(expected),
                "{declared}: {}",
                checked.report
            );
            assert_eq!(checked.summary().len(), codes.len(), "{}", checked.report);
        }
    }
}

/// GEN-3, ERR-9: the second application of the annotation is rejected for
/// a constant this compiler does not work out, `C`, as it is alone: its
/// report is left out as a repeat, and it makes no instance. One that takes
/// the parameters of the declaration around it is left to each instance
/// (#1740).
#[test]
fn a_second_application_not_told_for_a_constant_makes_no_instance() {
    let gate = concat!(
        "const fn two() -> f64 => 2.0\n",
        "const C: f64 = two()\n",
        "struct Gate<T, const N: f64> requires T != i64 && N != C { value: delta<T>? }\n",
    );
    for (annotations, expected) in [
        ("Gate<i64, 1.0>, Gate<Type, 1.0>", "m.hgl:5:23"),
        ("Gate<Type, 1.0>, Gate<i64, 1.0>", "m.hgl:5:23"),
        ("Gate<Type, 1.0>, i64", "m.hgl:5:23"),
    ] {
        let checked = module(&format!(
            "{gate}const fn check(value: tuple<{annotations}>) {{}}\n"
        ));
        assert_eq!(
            checked.summary(),
            [format!("{expected} constraint/requires.unmet GEN-3")],
            "{annotations}: {}",
            checked.report,
        );
    }
    let deferred = module(concat!(
        "struct Gate<T> requires T != i64 { value: T? }\n",
        "const fn check<U>(value: tuple<Gate<i64>, Gate<U>>?) -> i64 => 1\n",
        "const fn call() -> i64 => check<str>(null)\n",
    ));
    assert_eq!(
        deferred.summary(),
        ["m.hgl:3:26 constraint/requires.unmet GEN-3"],
        "{}",
        deferred.report,
    );
}

/// GEN-16b.2, GEN-1a, TYPE-12: a node asks for a value candidate
/// with the stated types, even when its hook never calls that candidate.
#[test]
fn a_value_requirement_checks_the_instantiated_positions() {
    let declarations = r#"operator same<A, B>(value: A) -> B
impl const fn same<T>(value: T) -> T => value
operator taken<V>(value: V) -> bool
impl fn taken<V>(value: V) -> bool
    requires same(V) -> V
{ when valid([]) { return true } }
struct Recent { prices: rolling_window<i64, 2> }
struct History { recent: Recent }
struct Saved { change: delta<Recent> }
"#;
    for ty in [
        "rolling_window<i64, 3, 2>",
        "tuple<rolling_window<i64, 3, 2>, i64>",
        "Recent",
        "History",
        "atomic<list<i64>>",
        "tuple<atomic<list<i64>>, i64>",
    ] {
        let checked = module(&format!(
            "{declarations}fn rejected(x: {ty}) -> bool =>\n    taken(x)\n"
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:12:5 operator/operator.no_candidate GEN-5"],
            "{ty}: {}",
            checked.report
        );
    }
    // TYPE-16: the operand of a delta is not an ordinary position.
    let checked = module(&format!(
        "{declarations}fn plain(x: list<i64>) -> bool => taken(x)\n\
         fn saved(x: Saved) -> bool => taken(x)\n\
         fn change(x: delta<atomic<list<i64>>>) -> bool => taken(x)\n"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

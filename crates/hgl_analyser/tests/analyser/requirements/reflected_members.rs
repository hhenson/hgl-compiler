//! What a `requires` over the reflected members of a pack proves in the
//! body, and how the bounds on one member meet (GEN-3, GEN-7, GEN-10,
//! GEN-17).

use super::*;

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

/// GEN-7c, GEN-10, GEN-17: each side of a disjunction can bound the
/// same pack, including through a type parameter fixed on that side (#1698).
#[test]
fn disjunctions_bound_every_member_of_the_same_pack() {
    let left = "(U in {i64} && each k in arg_keys(Ps) { Ps[k] in {U} })";
    let intersected =
        "(U in {i64, str} && U in {i64, f64} && each k in arg_keys(Ps) { Ps[k] in {U} })";
    let right = "each other in arg_keys(Ps) { Ps[other] == i64 }";
    for (condition, admitted) in [
        (format!("{left} || {right}"), true),
        (format!("{right} || {left}"), true),
        (format!("{intersected} || {right}"), true),
        (
            format!("{left} || each k in arg_keys(Ps) {{ Ps[k] == str }}"),
            false,
        ),
        (format!("{left} || U == i64"), false),
    ] {
        let checked = module(&format!(
            "const fn need<T>(x: T) -> T requires T == i64 => x\n\
             const fn relay<U, const key: str, ...Ps>(f: const fn(...{{Ps}}) -> i64, u: U, x: Ps[key]) -> Ps[key]\n\
                 requires {condition} => need<Ps[key]>(x)\n"
        ));
        let codes: Vec<_> = checked
            .findings
            .iter()
            .map(|found| found.code.as_str())
            .collect();
        let expected: &[_] = if admitted {
            &[]
        } else {
            &["constraint/requires.unmet"]
        };
        assert_eq!(codes, expected, "{condition}: {}", checked.report);
    }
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

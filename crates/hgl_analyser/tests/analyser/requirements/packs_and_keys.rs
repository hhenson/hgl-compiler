//! What a `requires` says of a type pack, its members and its keys (GEN-10,
//! GEN-17), at a call and in a body. Part of [`super`].

use super::*;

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

/// GEN-3 and GEN-10: a false public requirement excludes all candidates.
/// The existential fails for two scalars, and the universal fails for
/// dictionaries with different keys, whichever argument binds K first.
#[test]
fn a_false_reflected_public_requirement_excludes_all_candidates() {
    let declared = keyed_equality();
    for (parameters, arguments) in [
        ("one: f64, two: f64", "one, two"),
        (
            "prices: dict<str, f64>, by_id: dict<i64, f64>",
            "prices, by_id",
        ),
        (
            "prices: dict<str, f64>, by_id: dict<i64, f64>",
            "by_id, prices",
        ),
    ] {
        let checked = module(&format!(
            "{declared}fn probe({parameters}) -> dict<str, f64> => keyed(scaled, {arguments})"
        ));
        let [finding] = checked.findings.as_slice() else {
            panic!("{}", checked.report);
        };
        assert_eq!(finding.code, "operator/operator.no_candidate");
        assert_eq!(finding.primary, "keyed");
        assert!(
            checked.report.contains("does not hold"),
            "{}",
            checked.report
        );
    }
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

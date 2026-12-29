//! How a type query in a generic body is read for each member that the
//! body's `requires` admits: over tuples, locals and guarded reads
//! (GEN-7, TYPE-18, OPS-2, ERR-12); and how a callback's body is (GEN-3,
//! FN-17).

use super::*;

/// TYPE-18: the descriptor overload gives each member a different tag.
const TAG_QUERY: &str = r#"struct Tag<const K: Type> { rank: i64 }
const fn values<T>() -> list<T> => []
operator descriptor<I, O>(input: I) -> O
impl const fn descriptor(input: list<i64>) -> bool => true
impl const fn descriptor(input: list<str>) -> str => ""
"#;

/// GEN-7 D2/D4, TYPE-18, OPS-2: each membership alternative supplies the
/// type of the first tuple position, including on a contextual reread of
/// the constructor. I1 selects the same equality as the concrete body.
#[test]
fn tuple_equality_resolves_a_query_for_each_member() {
    let checked = module(&format!(
        r#"{TAG_QUERY}const fn self_equal<T>(v: T, a: Tag<type(descriptor(values<T>()))>) -> bool
    requires T in {{i64, str}} => (a, 1) == (a, 1)
export const fn probe(a: Tag<type(true)>) -> bool => self_equal(1, a)
export const fn other(a: Tag<type("")>) -> bool => self_equal("s", a)
const fn flag(a: Tag<type(true)>) -> bool => (a, 1) == (a, 1)
const fn text(a: Tag<type("")>) -> bool => (a, 1) == (a, 1)
const fn compare<T>(v: T, a: Tag<type(descriptor(values<T>()))>) -> bool
    requires T in {{i64, str}} => (a, 1) == (Tag<type(descriptor(values<T>()))>(rank: 1), 1)
"#,
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for (caller, concrete) in [("probe", "flag"), ("other", "text")] {
        let instance = instance_called_by(&checked, body(&checked, caller));
        assert_eq!(
            called(&checked, &instance),
            called(&checked, body(&checked, concrete))
        );
    }
}

/// GEN-7 D2/D4, TYPE-18, OPS-2: the fixed tag fits the first member
/// only. The declaration must fail even without a call.
#[test]
fn tuple_equality_rejects_the_member_with_a_different_query_result() {
    let checked = module(&format!(
        r#"{TAG_QUERY}const fn compare<T>(v: T, a: Tag<type(descriptor(values<T>()))>) -> bool
    requires T in {{i64, str}} => (a, 1) == (Tag<type(true)>(rank: 1), 1)
"#,
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:8:40 operator/operator.no_candidate OPS-2"],
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains("for `T` = `str`"),
        "{}",
        checked.report
    );
}

/// GEN-7 D2/D4, TYPE-18, EXPR-8, OPS-2: no signature contains a query
/// in this module. Each tuple position must still use the member's type.
#[test]
fn tuple_equality_resolves_queries_found_only_in_the_body() {
    let declaration = r#"const fn body_only<T>(v: T) -> bool requires T in {i64, str} {
    let tag = Tag<type(descriptor(values<T>()))>(rank: 1)
    return (tag, 1) == (Tag<type(descriptor(values<T>()))>(rank: 1), 1)
}
"#;
    let checked = module(&format!(
        r#"{TAG_QUERY}{declaration}
const fn flag() -> bool => body_only(1)
const fn text() -> bool => body_only("s")
"#,
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let fixed = declaration.replace(
        "== (Tag<type(descriptor(values<T>()))>",
        "== (Tag<type(true)>",
    );
    rejects_member(&format!("{TAG_QUERY}{fixed}"), "==", "OPS-2", "str");
}

/// GEN-7 D2/D4, TYPE-18, OPS-2: hoisting the constructor keeps the
/// local read by its query. An unrelated generic can remain unbound.
#[test]
fn tuple_equality_keeps_the_local_in_a_hoisted_query() {
    let declaration = r#"const fn hoisted<T>(v: T, a: Tag<type(descriptor(values<T>()))>) -> bool
    requires T in {i64, str} {
    let xs = values<T>()
    let tag = Tag<type(descriptor(xs))>(rank: 1)
    return (tag, 1) == (a, 1)
}
"#;
    let checked = module(&format!(
        r#"{TAG_QUERY}{declaration}
const fn flag(a: Tag<type(true)>) -> bool => hoisted(1, a)
const fn text(a: Tag<type("")>) -> bool => hoisted("s", a)
"#,
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let extra = declaration.replace("hoisted<T>(", "hoisted<T, U>(unused: U, ");
    let checked = module(&format!("{TAG_QUERY}{extra}"));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let fixed = declaration.replace("== (a, 1)", "== (Tag<type(true)>(rank: 1), 1)");
    rejects_member(&format!("{TAG_QUERY}{fixed}"), "==", "OPS-2", "str");
}

/// ERR-12, TYPE-18, GEN-7 D2/D4, OPS-2: only the guarded query sees
/// the payload. Replaying either query with the other's type picks the
/// wrong descriptor. Check both the declaration and the two instances.
#[test]
fn tuple_equality_replays_non_null_reads_only_inside_the_guard() {
    for (order, first) in [("i64, str", "i64"), ("str, i64", "str")] {
        for (parameter, local, int_arg, text_arg) in [
            ("", "let xs: list<T>? = values<T>()", "", ""),
            (", xs: list<T>?", "", ", values<i64>()", ", values<str>()"),
        ] {
            let declaration = format!(
                r#"{TAG_QUERY}impl const fn descriptor<T>(input: list<T>?) -> i64 => 9
const fn probe<T>(v: T, a: Tag<type(descriptor(values<T>()))>{parameter}) -> bool
    requires T in {{{order}}} {{
    {local}
    if xs != null {{
        let tag = Tag<type(descriptor(xs))>(rank: 1)
        return (tag, 1) == (a, 1)
    }}
    let fallback = Tag<type(descriptor(xs))>(rank: 1)
    return (fallback, 1) == (Tag<type(0)>(rank: 1), 1)
}}
"#
            );
            let checked = module(&format!(
                r#"{declaration}
const fn flag(a: Tag<type(true)>) -> bool => probe(1, a{int_arg})
const fn text(a: Tag<type("")>) -> bool => probe("s", a{text_arg})
"#,
            ));
            assert_eq!(checked.summary(), NONE, "{}", checked.report);
            let wrong = declaration.replace("type(descriptor(values<T>()))", "type(0)");
            rejects_member(&wrong, "==", "OPS-2", first);
        }
    }
}

/// TYPE-18, GEN-7 D2/D4, ERR-12, OPS-2: a tuple that holds a call
/// selected for each member, in a guarded query, stays open in the
/// declaration, read whole or by position (#1885). Each member reads
/// its own type: `i64` gives `bool` where the other tag is a `str`'s.
#[test]
fn a_query_of_a_tuple_with_a_selected_call_is_read_for_each_member() {
    let declaration = |operand: &str, members: &str, other: &str| {
        format!(
            r#"struct Tag<const K: Type> {{ rank: i64 }}
operator describe<I, O>(input: I) -> O
impl const fn describe(input: i64) -> bool => true
impl const fn describe<A>(input: A) -> str => ""
const fn probe<T>(p: T?) -> bool requires T in {{{members}}} {{
    if p != null {{
        let tag = Tag<type({operand})>(rank: 1)
        return (tag, 1) == ({other}, 1)
    }}
    return false
}}
"#
        )
    };
    for operand in ["(1, describe(p))[1]", "(1, describe(p))"] {
        let other = r#"Tag<type("")>(rank: 1)"#;
        rejects_member(
            &declaration(operand, "i64, str", other),
            "==",
            "OPS-2",
            "i64",
        );
        let same = declaration(operand, "i64, str", "tag");
        let checked = module(&format!(
            "{same}const fn flag() -> bool => probe(1)\nconst fn text() -> bool => probe(\"s\")\n"
        ));
        assert_eq!(checked.summary(), NONE, "{operand}\n{}", checked.report);
    }
    for (operand, members, other) in [
        ("(1, describe(p))[1]", "str", r#"Tag<type("")>"#),
        ("(1, describe(p))[1]", "i64", "Tag<type(true)>"),
        ("(1, describe(p))", "str", r#"Tag<type((1, ""))>"#),
        ("(1, describe(p))", "i64", "Tag<type((1, true))>"),
    ] {
        let source = declaration(operand, members, &format!("{other}(rank: 1)"));
        let checked = module(&source);
        assert_eq!(
            checked.summary(),
            NONE,
            "{operand} {members}\n{}",
            checked.report
        );
    }
    // The whole tuple is each member's own: `i64` gives `(i64, bool)`.
    rejects_member(
        &declaration(
            "(1, describe(p))",
            "i64, str",
            r#"Tag<type((1, ""))>(rank: 1)"#,
        ),
        "==",
        "OPS-2",
        "i64",
    );
}

/// TYPE-18, ERR-12, GEN-7: a guarded parameter is captured in its own
/// slot, by its refined type, while an unrefined parameter beside it is
/// typed from the signature. Neither binds a generic (#1895).
#[test]
fn a_guarded_parameter_is_captured_beside_an_unrefined_one() {
    let declaration = |members: &str, first: &str| {
        format!(
            r#"struct Tag<const K: Type> {{ rank: i64 }}
operator describe<I, O>(input: I) -> O
impl const fn describe(input: i64) -> bool => true
impl const fn describe<A>(input: A) -> str => ""
const fn probe<T>(p: T?, q: T?) -> bool requires T in {{{members}}} {{
    if p != null {{
        let tag = Tag<type((describe(p), q))>(rank: 1)
        return (tag, 1) == (Tag<type(({first}, q))>(rank: 1), 1)
    }}
    return false
}}
"#
        )
    };
    for (members, first) in [("i64", "true"), ("str", r#""""#)] {
        let checked = module(&declaration(members, first));
        assert_eq!(checked.summary(), NONE, "{members}\n{}", checked.report);
    }
    rejects_member(&declaration("i64, str", "true"), "==", "OPS-2", "str");
}

/// TYPE-18, GEN-7, OPS-2: outside a guard too, a position read from a
/// tuple with a selected call is open until the instance (#1885).
#[test]
fn a_position_of_a_tuple_with_a_selected_call_is_open_in_the_declaration() {
    let checked = module(
        r#"struct Tag<const K: Type> { rank: i64 }
operator describe<I, O>(input: I) -> O
impl const fn describe(input: i64) -> bool => true
impl const fn describe<A>(input: A) -> str => ""
const fn probe<T>(p: T) -> bool requires T in {i64, str} {
    let tag = Tag<type((1, describe(p))[1])>(rank: 1)
    return tag == tag
}
const fn flag() -> bool => probe(1)
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-5, GEN-7 D2, TYPE-18: both a contextual request and an explicit
/// output argument select the overload for the same member as the input.
#[test]
fn tuple_membership_resolves_the_requested_operator_result() {
    let tag = "Tag<type(descriptor(values<T>()))>";
    for explicit in [false, true] {
        let declaration = |result: &str| {
            // An inferred local leaves only the explicit result request.
            let body = if explicit {
                format!(
                    "{{\n    let r = recover<tuple<{tag}, i64>, {result}>((a, 1))\n    return r\n}}"
                )
            } else {
                "=> recover((a, 1))".to_owned()
            };
            format!(
                r#"{TAG_QUERY}operator recover<A, R>(a: A) -> R
impl const fn recover(a: tuple<Tag<type(true)>, i64>) -> Tag<type(true)> => a[0]
impl const fn recover(a: tuple<Tag<type("")>, i64>) -> Tag<type("")> => a[0]
const fn contextual<T>(v: T, a: {tag})
    -> {result} requires T in {{i64, str}} {body}
"#
            )
        };
        let checked = module(&format!(
            r#"{}
const fn flag(a: Tag<type(true)>) -> Tag<type(true)> => contextual(1, a)
const fn text(a: Tag<type("")>) -> Tag<type("")> => contextual("s", a)
"#,
            declaration(tag)
        ));
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
        for (caller, ty) in [("flag", "bool"), ("text", "str")] {
            let instance = instance_called_by(&checked, body(&checked, caller));
            assert_eq!(
                called(&checked, &instance),
                [format!("recover(tuple<Tag<{ty}>, i64>)")]
            );
        }
        rejects_member(&declaration("Tag<type(true)>"), "recover", "GEN-5", "str");
    }
}

/// GEN-7: `marker` gives `i64` for `i64` and `bool` for `str`, and
/// `i64` for `bool`. A local bound to its call has a provisional type.
const MARKER: &str = r#"operator marker<A, R>(a: A) -> R
impl const fn marker<A>(a: A) -> i64 => 42
impl const fn marker(a: str) -> bool => false
const fn keep<A, B>(a: A, b: B) -> A => a
"#;

/// GEN-7 D2/D4, TYPE-18, OPS-2: the query reads a local whose type each
/// instance selects. Each trial types that local's initializer without
/// evaluating it, so neither member rejects the comparison (#1846).
#[test]
fn tuple_equality_types_a_provisional_local_read_by_a_query() {
    // The issue's locals, then an initializer with an explicit generic
    // argument, which the replay reads with each member in place.
    let reads = [
        "    let xs = values<T>()\n    let marker_value = marker(v)\n    let tag = Tag<type(descriptor(keep(xs, marker_value)))>(rank: 1)\n",
        "    let d = descriptor(values<T>())\n    let tag = Tag<type(d)>(rank: 1)\n",
    ];
    for read in reads {
        let declaration = format!(
            "const fn probe<T>(v: T, a: Tag<type(descriptor(values<T>()))>) -> bool\n    requires T in {{i64, str}} {{\n{read}    return (tag, 1) == (a, 1)\n}}\n"
        );
        let checked = module(&format!(
            r#"{TAG_QUERY}{MARKER}{declaration}
const fn flag(a: Tag<type(true)>) -> bool => probe(1, a)
const fn text(a: Tag<type("")>) -> bool => probe("s", a)
const fn flag_body(a: Tag<type(true)>) -> bool => (a, 1) == (a, 1)
const fn text_body(a: Tag<type("")>) -> bool => (a, 1) == (a, 1)
"#,
        ));
        assert_eq!(checked.summary(), NONE, "{read}{}", checked.report);
        for (caller, concrete) in [("flag", "flag_body"), ("text", "text_body")] {
            let instance = instance_called_by(&checked, body(&checked, caller));
            let equality = called(&checked, body(&checked, concrete));
            assert!(
                equality.last().is_some_and(|eq| eq != "none"),
                "{equality:?}"
            );
            assert_eq!(called(&checked, &instance).last(), equality.last());
        }
        let fixed = declaration.replace("== (a, 1)", "== (Tag<type(true)>(rank: 1), 1)");
        rejects_member(&format!("{TAG_QUERY}{MARKER}{fixed}"), "==", "OPS-2", "str");
    }
}

/// GEN-7 D2/D4, TYPE-18, OPS-2: the query's result is the type selected
/// for the local, so only `str` fails against `i64`, in either order.
/// Through a second selected local, both members give `i64`.
#[test]
fn a_query_reads_the_type_each_member_selects_for_a_local() {
    for order in ["i64, str", "str, i64"] {
        let declaration = |locals: &str, read: &str| {
            format!(
                r#"{TAG_QUERY}{MARKER}const fn probe<T>(v: T) -> bool requires T in {{{order}}} {{
    let first = marker(v)
{locals}    let tag = Tag<type({read})>(rank: 1)
    return (tag, 1) == (Tag<type(0)>(rank: 1), 1)
}}
"#
            )
        };
        rejects_member(&declaration("", "first"), "==", "OPS-2", "str");
        let checked = module(&declaration("    let second = marker(first)\n", "second"));
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
    }
}

/// TYPE-18, GEN-13: each typed local's query captures the two before it.
/// Copying each capture whole repeats every earlier one, so the counts
/// grow as 1, 1, 3, 5, 9, ... The type-size bound stops the copying,
/// whether the query stands alone, in a list or a tuple, or in a type
/// value that holds the previous local's type.
#[test]
fn chained_query_captures_stay_within_the_type_size_bound() {
    const LOCALS: usize = 22;
    for shape in ["plain", "list", "tuple", "type"] {
        let mut chain = String::new();
        for local in 0..LOCALS {
            let operand = if local < 2 {
                "xs".to_owned()
            } else {
                format!("keep(xs, l{}.rank, l{}.rank)", local - 2, local - 1)
            };
            let query = format!("type(descriptor({operand}))");
            let ty = match shape {
                "plain" => format!("Tag<{query}>"),
                "list" => format!("Tags<[{query}]>"),
                "tuple" => format!("Pair<({query}, type(true))>"),
                _ => {
                    chain.push_str(&format!("    var q{local}: Tag<{query}>\n"));
                    format!("Tag<type(q{local})>")
                }
            };
            chain.push_str(&format!("    var l{local}: {ty}\n"));
        }
        let checked = module(&format!(
            r#"{TAG_QUERY}struct Tags<const Ks: list<Type>> {{ rank: i64 }}
struct Pair<const K: tuple<Type, Type>> {{ rank: i64 }}
const fn keep<T>(xs: list<T>, x: i64, y: i64) -> list<T> => xs
const fn probe<T>(xs: list<T>) -> bool requires T in {{i64, str}} {{
{chain}    return true
}}
const fn flag() -> bool => probe(values<i64>())
"#,
        ));
        assert_eq!(checked.summary(), NONE, "{shape}: {}", checked.report);
        let counts: Vec<usize> = body(&checked, "probe")
            .locals
            .iter()
            .filter(|local| local.name.starts_with('l'))
            .map(|local| queries_in(&local.ty))
            .collect();
        assert_eq!(counts.len(), LOCALS);
        // A short chain keeps every capture, so a trial can settle it.
        if shape == "plain" {
            assert_eq!(counts[..5], [1, 1, 3, 5, 9]);
        }
        // Unbounded, the last plain local would hold 35,421 queries.
        assert!(
            counts.iter().all(|&count| count <= 10_000),
            "{shape}: {counts:?}"
        );
    }
}

/// How many deferred type queries `ty` holds, counting those inside the
/// types each one captured and inside lists, tuples and type values.
fn queries_in(ty: &hgl_analyser::Type) -> usize {
    let hgl_analyser::Type::Named { arguments, .. } = ty else {
        return 0;
    };
    arguments
        .iter()
        .map(|argument| match argument {
            Argument::Type(ty) => queries_in(ty),
            Argument::Constant(constant) => queries_in_constant(&constant.value),
            Argument::NoResult => 0,
        })
        .sum()
}

/// [`queries_in`] for a constant argument.
fn queries_in_constant(value: &ConstantValue) -> usize {
    match value {
        ConstantValue::InstanceTypeQuery { bindings, .. } => {
            1 + bindings
                .iter()
                .map(|(_, argument)| match argument {
                    Argument::Type(ty) => queries_in(ty),
                    _ => 0,
                })
                .sum::<usize>()
        }
        ConstantValue::Type(ty) => queries_in(ty),
        ConstantValue::List(parts) | ConstantValue::Tuple(parts) => {
            parts.iter().map(queries_in_constant).sum()
        }
        _ => 0,
    }
}

/// GEN-7, ERR-12: `maybe` gives `i64?` for `i64` and `str?` for `str`.
/// `describe` gives `bool` for an `i64` and `str` for anything else, a
/// nullable included, so a null test changes what it selects.
const MAYBE: &str = r#"operator maybe<A, R>(a: A) -> R
impl const fn maybe<A>(a: A) -> i64? => 1
impl const fn maybe(a: str) -> str? => "s"
operator describe<I, O>(input: I) -> O
impl const fn describe(input: i64) -> bool => true
impl const fn describe<A>(input: A) -> str => ""
"#;

/// GEN-7 D2/D4, ERR-12, TYPE-18, OPS-2: where its type is unknown, the
/// declaration cannot see that the null test guards `x`. Replaying the
/// unguarded initializer would give `str` for `i64` and accept the
/// comparison; the query waits for the instance instead.
#[test]
fn a_query_does_not_replay_a_local_a_null_test_may_guard() {
    let declaration = r#"const fn probe<T>(v: T) -> bool requires T in {i64, str} {
    let x = maybe(v)
    if x != null {
        let tag = Tag<type(describe(x))>(rank: 1)
        return (tag, 1) == (Tag<type("")>(rank: 1), 1)
    }
    return false
}
"#;
    rejects_member(
        &format!("{TAG_QUERY}{MAYBE}{declaration}"),
        "==",
        "OPS-2",
        "i64",
    );
}

/// GEN-7 D2/D4, ERR-12, TYPE-18, OPS-2: `m` reads `p` before the null
/// test. Replay must not see the test, which would select `bool` for
/// `i64` and fail only `str`; the query waits for the instance instead.
#[test]
fn a_replayed_initializer_does_not_see_a_later_null_test() {
    let declaration = r#"const fn probe<T>(p: T?) -> bool requires T in {i64, str} {
    let m = describe(p)
    if p != null {
        let tag = Tag<type(m)>(rank: 1)
        return (tag, 1) == (Tag<type(true)>(rank: 1), 1)
    }
    return false
}
"#;
    rejects_member(
        &format!("{TAG_QUERY}{MAYBE}{declaration}"),
        "==",
        "OPS-2",
        "i64",
    );
}

/// GEN-7 D2/D4, ERR-12, TYPE-18, OPS-2: a capture that keeps only the
/// generic arguments, for a replayed local or past the type-size bound,
/// must not be read in a trial. There `p` would take its unguarded
/// signature type and select `str` for `i64`, accepting the comparison.
#[test]
fn a_deferred_capture_does_not_read_a_guarded_parameter_unguarded() {
    let chain: String = (0..22)
        .map(|local| {
            let operand = if local < 2 {
                "xs".to_owned()
            } else {
                format!("keep(xs, l{}.rank, l{}.rank)", local - 2, local - 1)
            };
            format!("    var l{local}: Tag<type(descriptor({operand}))>\n")
        })
        .collect();
    let ranks: Vec<String> = (0..22).map(|local| format!("l{local}.rank")).collect();
    let past_bound = format!(
        "{chain}    if p != null {{\n        let tag = Tag<type(pick(describe(p), {}))>(rank: 1)\n",
        ranks.join(" + ")
    );
    let replayed = "    let m = describe(p)\n    if p != null {\n        let tag = Tag<type(pick(describe(p), m))>(rank: 1)\n";
    for body in [replayed.to_owned(), past_bound] {
        let declaration = format!(
            r#"{TAG_QUERY}{MAYBE}const fn keep<T>(xs: list<T>, x: i64, y: i64) -> list<T> => xs
const fn pick<A, B>(a: A, b: B) -> A => a
const fn probe<T>(xs: list<T>, p: T?) -> bool requires T in {{i64, str}} {{
{body}        return (tag, 1) == (Tag<type("")>(rank: 1), 1)
    }}
    return false
}}
"#
        );
        rejects_member(&declaration, "==", "OPS-2", "i64");
    }
}

/// GEN-7 D2: check the failing member at the operator in an uncalled declaration.
fn rejects_member(source: &str, operator: &str, rule: &str, member: &str) {
    let checked = module(source);
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    let finding = &checked.findings[0];
    assert_eq!(finding.code, "operator/operator.no_candidate");
    assert_eq!(finding.rule, rule);
    assert_eq!(finding.primary, operator);
    assert!(
        checked.report.contains(&format!("for `T` = `{member}`")),
        "{}",
        checked.report
    );
}

/// GEN-3, FN-17: the same inline list read in an anonymous function given
/// to an operator. The callback's template, `fn(i64) -> i64`, is the same
/// for each member of `T`; what its body reads is not. A callback's
/// reading is kept by the alternative being tried among the rest (#1039),
/// so each member selects its own candidate, and `str` none.
#[test]
fn a_membership_reads_a_callback_for_each_alternative() {
    let checked = module(concat!(
        "operator score<T>(value: T) -> i64\n",
        "impl const fn score(value: list<i64, 1>) -> i64 => 1\n",
        "impl const fn score(value: list<f64, 1>) -> i64 => 2\n",
        "operator visit<R>(f: fn(i64) -> R, a: i64) -> R\n",
        "impl fn visit<R>(f: fn(i64) -> R, a: i64) -> R => f(a)\n",
        "fn inline<T>(value: T) -> i64 requires T in {i64, f64} =>\n",
        "    visit(fn(x) => score([value]) + x, 1)\n",
        "fn lacking<T>(value: T) -> i64 requires T in {i64, f64, str} =>\n",
        "    visit(fn(x) => score([value]) + x, 1)\n",
        "fn c1() -> i64 => inline(7)\n",
        "fn c2() -> i64 => inline(8.0)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:20 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains("for `T` = `str`"),
        "{}",
        checked.report
    );
    // Each instance's callback selects its own member's candidate.
    let in_callback = |caller: &str| {
        let instance = instance_called_by(&checked, body(&checked, caller));
        callback_bodies(&instance)
            .iter()
            .flat_map(|callback| called(&checked, callback))
            .collect::<Vec<_>>()
    };
    assert_eq!(in_callback("c1"), ["add_(i64, i64)", "score(list<i64, 1>)"]);
    assert_eq!(in_callback("c2"), ["add_(i64, i64)", "score(list<f64, 1>)"]);
}

/// The bodies of the anonymous functions given as arguments in `body`.
fn callback_bodies(body: &Body) -> Vec<Body> {
    let mut found = Vec::new();
    walk_statements(&body.statements, &mut |value: &Expr| {
        if let ExprKind::StaticCallable(callee) = &value.kind
            && let Callee::Anonymous(function) = callee.as_ref()
        {
            found.push(function.body.clone());
        }
    });
    found
}

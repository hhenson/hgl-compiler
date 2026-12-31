//! Literals a dependent argument pack captures take the type the
//! candidate's `requires` admits for them (EXPR-9, MAP-2, GEN-17).

use crate::common;

use common::check;
use hgl_analyser::Type;
use hgl_analyser::hir::{ExprKind, Stmt};

const CALLBACKS: &str = r#"module m
fn add_list(member: i64, catalog: list<i64>) -> i64 => member + 1
fn add_bonus(member: i64, catalog: dict<str, i64>) -> i64 => member + 1
fn add_two(member: i64, bonus: i64) -> i64 => member + bonus
fn double_i(member: i64) -> i64 => member * 2
fn id_any(value: any) -> any => value
fn scaled(member: f64, factor: f64) -> f64 => member * factor
fn rated(member: f64, rates: dict<str, f64>) -> f64 => member
fn take_any(member: i64, value: any) -> i64 => member
"#;

fn accepts(body: &str) {
    let checked = check(&[("m.hgl", &format!("{CALLBACKS}{body}"))]);
    assert!(!checked.rejected, "{}", checked.report);
}

fn rejects(body: &str, code: &str) {
    let checked = check(&[("m.hgl", &format!("{CALLBACKS}{body}"))]);
    assert!(
        checked.findings.iter().any(|finding| finding.code == code),
        "{}\n{body}",
        checked.report
    );
}

#[test]
fn empty_and_integer_literals_take_their_admitted_parameter_types() {
    // MAP-2 gives each pack argument its callback parameter's type. EXPR-9
    // types empty collections from that place, and EXPR-5 widens integer
    // literals to an expected f64. Typed bindings are the controls.
    accepts(
        r#"fn empty_list(items: dict<str, i64>) -> dict<str, i64> => map(add_list, items, [])
fn empty_dict(items: dict<str, i64>) -> dict<str, i64> => map(add_bonus, items, {:})
fn scalar_widened(items: dict<str, f64>) -> dict<str, f64> => map(scaled, items, 2)
fn whole_widened(items: dict<str, f64>) -> dict<str, f64> => map(rated, items, {"a": 2})
fn split_widened(factor: f64) -> dict<str, f64> => map(scaled, {"a": 1, "b": 2}, factor)
fn typed_empty_list(items: dict<str, i64>) -> dict<str, i64> {
    let catalog: list<i64> = []
    return map(add_list, items, catalog)
}
fn typed_empty_dict(items: dict<str, i64>) -> dict<str, i64> {
    let catalog: dict<str, i64> = {:}
    return map(add_bonus, items, catalog)
}
fn typed_scalar(items: dict<str, f64>) -> dict<str, f64> {
    let factor: f64 = 2
    return map(scaled, items, factor)
}
fn typed_whole(items: dict<str, f64>) -> dict<str, f64> {
    let rates: dict<str, f64> = {"a": 2}
    return map(rated, items, rates)
}
fn typed_split(factor: f64) -> dict<str, f64> {
    let items: dict<str, f64> = {"a": 1, "b": 2}
    return map(scaled, items, factor)
}
"#,
    );
}

#[test]
fn empty_sequences_keep_non_dictionary_pack_readings() {
    // MAP-1, MAP-2: an empty sequence can be the split list of a positional
    // map, or another operator's admitted list, even when it is not the
    // callback parameter's direct type. Only a dictionary reading is removed.
    accepts(
        r#"fn empty_pos() -> list<i64> => map(double_i, [])
fn empty_pos_scaled(factor: f64) -> list<f64> => map(scaled, [], factor)
fn empty_pos_second(items: list<f64>) -> list<f64> => map(scaled, items, [])
fn empty_fixed() -> list<i64, 0> => map(double_i, [])
operator take_list<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...As) -> i64
impl fn take_list<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...As) -> i64
    requires each k in arg_keys(As) { As[k] in {list<i64>} } => 1
fn call_take_list() -> i64 => take_list(double_i, [])
"#,
    );
    let source = r#"module m
fn id_i(a: i64) -> i64 => a
fn also_set(a: set<i64>) -> i64 => 0
operator two<R, S, ...Ps, ...Qs, ...As>(
    g: fn(...{Qs}) -> S, f: fn(...{Ps}) -> R, args: ...{As for f},
) -> i64
impl fn two<R, S, ...Ps, ...Qs, ...As>(
    g: fn(...{Qs}) -> S, f: fn(...{Ps}) -> R, args: ...{As for f},
) -> i64
    requires each k in arg_keys(As) { As[k] in {list<i64>, set<i64>} } => 1
fn call() -> i64 => two(also_set, id_i, [])
"#;
    assert_eq!(codes(source), ["operator/operator.ambiguous"], "{source}");
}

#[test]
fn sequence_pack_literals_preserve_any_splits_and_ambiguity() {
    // EXPR-9: `any` admits an unkeyed sequence whole. A keyed sequence also
    // fits a split dictionary, so another split input leaves it ambiguous.
    accepts(
        r#"fn map_list() -> list<any> => map(id_any, [1, 2])
fn map_fixed() -> list<any, 2> => map(id_any, [1, 2])
fn map_dict() -> dict<str, any> => map(id_any, {"a": 1})
"#,
    );
    let checked = check(&[(
        "m.hgl",
        &format!(
            "{CALLBACKS}fn call(items: dict<str, i64>) -> dict<str, i64> => \
             map(take_any, items, [1, 2])\n"
        ),
    )]);
    assert!(!checked.rejected, "{}", checked.report);
    let module = checked.program.module("m").unwrap();
    let declaration = module
        .declarations
        .iter()
        .position(|declaration| declaration.name == "call")
        .unwrap();
    let [
        Stmt::Return {
            value: Some(value), ..
        },
    ] = module.bodies[declaration]
        .as_ref()
        .unwrap()
        .statements
        .as_slice()
    else {
        panic!("call does not return the map");
    };
    let ExprKind::Call { arguments, .. } = &value.kind else {
        panic!("call does not return a call");
    };
    assert!(
        matches!(arguments[2].value.ty, Type::List { .. }),
        "the whole-any argument was read as {:?}",
        arguments[2].value.ty
    );
    rejects(
        "fn ambiguous(items: dict<str, i64>) -> dict<str, i64> => \
         map(take_any, items, [\"a\": 1])\n",
        "operator/operator.ambiguous",
    );
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn unresolved_pack_literals_have_no_candidate() {
    // EXPR-9, MAP-2: a literal that no admitted type fits is rejected, not
    // left with an unknown type in the pack. An unconstrained pack rejects
    // an argument whose type is unknown too.
    for (element, callback, literal) in [
        ("i64", "add_list", "{,}"),
        ("f64", "scaled", "[]"),
        ("f64", "scaled", "{,}"),
        ("f64", "scaled", "null"),
        ("f64", "scaled", ".nope"),
        ("f64", "scaled", "[null]"),
    ] {
        rejects(
            &format!(
                "fn invalid(items: dict<str, {element}>) -> dict<str, {element}> => \
                 map({callback}, items, {literal})\n"
            ),
            "operator/operator.no_candidate",
        );
    }
    for literal in ["[]", "null", ".nope", "{:}", "{,}"] {
        rejects(
            &format!(
                "operator vpack<...As>(args: ...As) -> i64\n\
                 impl fn vpack<...As>(args: ...As) -> i64 => 1\n\
                 fn invalid() -> i64 => vpack({literal})\n"
            ),
            "operator/operator.no_candidate",
        );
    }
    accepts(
        r#"operator vpack<...As>(args: ...As) -> i64
impl fn vpack<...As>(args: ...As) -> i64 => 1
fn valid_pack() -> i64 => vpack(2) + vpack([1])
"#,
    );
}

#[test]
fn an_empty_literal_uses_its_designated_callbacks_pack() {
    // MAP-2, GEN-17: `As for f` selects f's reflected parameter, even when
    // another callback has the same key with the same or another type.
    for (name, callback) in [
        ("also_list", "fn also_list(a: list<i64>) -> i64 => 0"),
        ("also_set", "fn also_set(a: set<i64>) -> i64 => 0"),
        ("renamed", "fn renamed(b: set<i64>) -> i64 => 0"),
    ] {
        let source = format!(
            r#"module m
fn id_list(a: list<i64>) -> i64 => 0
{callback}
operator two<R, S, ...Ps, ...Qs, ...As>(
    g: fn(...{{Qs}}) -> S, f: fn(...{{Ps}}) -> R, args: ...{{As for f}},
) -> i64
impl fn two<R, S, ...Ps, ...Qs, ...As>(
    g: fn(...{{Qs}}) -> S, f: fn(...{{Ps}}) -> R, args: ...{{As for f}},
) -> i64
    requires each k in arg_keys(As) {{ As[k] in {{list<i64>, set<i64>}} }} => 1
fn call() -> i64 => two(id_list, {name}, {{,}})
"#,
        );
        assert_eq!(codes(&source), Vec::<String>::new(), "{source}");
    }
}

#[test]
fn an_inline_dictionary_is_given_whole_to_a_dictionary_parameter() {
    // MAP-2: an argument of its parameter's type is given whole. EXPR-9:
    // the place, `catalog: dict<str, i64>`, makes the pairs a dictionary,
    // as the typed binding does.
    accepts(
        r#"fn inline_catalog(items: dict<str, i64>) -> dict<str, i64> =>
    map(add_bonus, items, {"bonus": 5})
fn named_catalog(items: dict<str, i64>) -> dict<str, i64> =>
    map(add_bonus, items, catalog: {"bonus": 5})
fn typed_catalog(items: dict<str, i64>) -> dict<str, i64> {
    let catalog: dict<str, i64> = {"bonus": 5}
    return map(add_bonus, items, catalog)
}
fn unplaced(items: dict<str, i64>) -> dict<str, i64> {
    let out = map(add_bonus, items, {"bonus": 5})
    return out
}
"#,
    );
}

#[test]
fn an_inline_dictionary_is_whole_in_the_forms_by_position() {
    // MAP-1, MAP-2: the native unsized candidate and the HGL candidate
    // over lists of a fixed size take it whole as well.
    accepts(
        r#"fn growing(items: list<i64>) -> list<i64> =>
    map(add_bonus, items, {"bonus": 5})
fn fixed(items: list<i64, 2>) -> list<i64, 2> =>
    map(add_bonus, items, {"bonus": 5})
"#,
    );
}

#[test]
fn an_inline_dictionary_of_members_is_split() {
    // MAP-2: a `dict<K, P>` for a parameter of type `P` is split.
    accepts(
        r#"fn split(bonus: i64) -> dict<str, i64> =>
    map(add_two, {"a": 1, "b": 2}, bonus)
"#,
    );
}

#[test]
fn a_literal_that_is_no_admitted_type_has_no_candidate() {
    // MAP-2, GEN-5: neither `dict<str, i64>` nor `dict<K, dict<str, i64>>`.
    rejects(
        r#"fn neither(items: dict<str, i64>) -> dict<str, i64> =>
    map(add_bonus, items, [1, 2])
"#,
        "operator/operator.no_candidate",
    );
    rejects(
        r#"fn wrong_value(items: dict<str, i64>) -> dict<str, i64> =>
    map(add_bonus, items, ["bonus": "five"])
"#,
        "operator/operator.no_candidate",
    );
    // MAP-1: a positional split and a keyed result.
    rejects(
        r#"fn mixed(items: list<i64>) -> dict<str, i64> =>
    map(add_bonus, items, ["bonus": 5])
"#,
        "operator/operator.no_candidate",
    );
}

/// A source with `fn id(a: i64) -> i64` and the operator `name` over a
/// callback and its dependent pack, with one candidate for each condition.
fn picking(name: &str, conditions: &[&str], call: &str) -> String {
    let mut source = format!(
        "module m\nfn id(a: i64) -> i64 => a\n\
         operator {name}<R, ...Ps, ...As>(f: fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> i64\n"
    );
    for (value, condition) in conditions.iter().enumerate() {
        source.push_str(&format!(
            "impl fn {name}<R, ...Ps, ...As>(f: fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> i64\n    \
             requires {condition} => {value}\n"
        ));
    }
    source.push_str(call);
    source
}

fn codes(source: &str) -> Vec<String> {
    let checked = check(&[("m.hgl", source)]);
    checked
        .findings
        .iter()
        .map(|finding| finding.code.clone())
        .collect()
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn widened_pack_readings_stay_out_of_exact_matching() {
    // EXPR-5, GEN-5: the exact pass chooses i64, including inside a
    // collection. A candidate that admits both is not ambiguous, and set
    // order cannot make it lose to or tie with another candidate.
    for (types, literal) in [
        ("i64, f64", "2"),
        ("dict<str, i64>, dict<str, f64>", "{\"a\": 2}"),
        ("list<i64>, list<f64>", "[2]"),
    ] {
        let source = picking(
            "number",
            &[&format!(
                "each k in arg_keys(As) {{ As[k] in {{{types}}} }}"
            )],
            &format!("fn call() -> i64 => number(id, {literal})\n"),
        );
        assert_eq!(codes(&source), Vec::<String>::new(), "{source}");
    }
    let source = picking(
        "two_candidates",
        &[
            "each k in arg_keys(As) { As[k] in {f64, i64} }",
            "each k in arg_keys(As) { As[k] in {f64} }",
        ],
        "fn call() -> i64 => two_candidates(id, 2)\n",
    );
    assert_eq!(codes(&source), Vec::<String>::new(), "{source}");
    for types in ["f64, i64", "i64, f64"] {
        let source = picking(
            "ordered",
            &[
                &format!("each k in arg_keys(As) {{ As[k] in {{{types}}} }}"),
                "each k in arg_keys(As) { As[k] in {i64} }",
            ],
            "fn call() -> i64 => ordered(id, 2)\n",
        );
        assert_eq!(codes(&source), ["operator/operator.ambiguous"], "{source}");
    }
}

/// A call `pick(id, ["x": 1])` of two candidates: the first takes the pairs
/// as one of `types` and its condition fails, the second as `other`.
fn condition_excludes(types: &str, other: &str) -> String {
    picking(
        "pick",
        &[
            &format!(
                "each k in arg_keys(As) {{ As[k] in {{{types}}} }} \
                 && any k in arg_keys(As) {{ As[k] == list<f64> }}"
            ),
            &format!("each k in arg_keys(As) {{ As[k] in {{{other}}} }}"),
        ],
        "fn call() -> i64 => pick(id, [\"x\": 1])\n",
    )
}

#[test]
fn a_candidate_its_condition_excludes_keeps_pairs_from_widening() {
    // GEN-5i, conditions 1 and 2: the first candidate can read the pairs as
    // the dictionary the second does, with an `i64`, in either order of its
    // types. Its condition alone fails, so the literal stays an `i64`.
    for types in [
        "dict<str, i64>, list<tuple<str, i64>>",
        "list<tuple<str, i64>>, dict<str, i64>",
    ] {
        let source = condition_excludes(types, "dict<str, f64>");
        assert_eq!(
            codes(&source),
            ["operator/operator.no_candidate"],
            "{source}"
        );
    }
}

#[test]
fn a_candidate_that_reads_pairs_otherwise_does_not_keep_them() {
    // GEN-5i, condition 1: the first candidate reads the pairs as a list
    // alone and the second as a dictionary, or the reverse, so the first is
    // not compared and the literal is taken as an `f64`.
    for (types, other) in [
        (
            "list<tuple<str, i64>>, list<tuple<str, i64>, 1>",
            "dict<str, f64>",
        ),
        ("dict<str, i64>, dict<str, i64?>", "list<tuple<str, f64>>"),
        // GEN-5g, condition 8: an `any` takes the brackets as a list.
        ("any, list<tuple<str, i64>>", "dict<str, f64>"),
    ] {
        let source = condition_excludes(types, other);
        assert_eq!(codes(&source), Vec::<String>::new(), "{source}");
    }
}

#[test]
fn a_candidate_not_known_to_read_the_pairs_alike_does_not_keep_them() {
    // GEN-5i, condition 1: the second candidate reads a list and a
    // dictionary. The first can read no such pair, so it is not compared.
    let first = "each k in arg_keys(As) { As[k] in {tuple<dict<str, i64>, dict<str, i64>>, \
                 tuple<dict<str, i64>, list<tuple<str, i64>>>} } \
                 && any k in arg_keys(As) { As[k] == list<f64> }";
    let second = "each k in arg_keys(As) { As[k] in {tuple<any, dict<str, f64>>} }";
    let call = "fn call() -> i64 => pick(id, ([\"x\": 1], [\"y\": 2]))\n";
    let source = picking("pick", &[first, second], call);
    assert_eq!(codes(&source), Vec::<String>::new(), "{source}");
    // The first candidate reads a list either way, the second a set.
    let first = "each k in arg_keys(As) { As[k] in {tuple<any, i64>, tuple<list<i64>, i64>} } \
                 && any k in arg_keys(As) { As[k] == list<f64> }";
    let second = "each k in arg_keys(As) { As[k] in {tuple<set<i64>, f64>} }";
    let call = "fn call() -> i64 => pick(id, ([1], 2))\n";
    let source = picking("pick", &[first, second], call);
    assert_eq!(codes(&source), Vec::<String>::new(), "{source}");
    // The list an `any` makes of a block's last value is not told, since the
    // key is read outside the block.
    let source = condition_excludes("any, list<tuple<str, i64>>", "dict<str, f64>").replacen(
        "[\"x\": 1]",
        "{\n    let j = \"x\"\n    [j: 1]\n}",
        1,
    );
    assert_eq!(codes(&source), Vec::<String>::new(), "{source}");
}

#[test]
fn a_call_not_known_to_count_as_a_whole_does_not_keep_pairs() {
    // Another argument, or the operator's own condition, can leave it untold
    // or exclude the first candidate. The first is not compared then (GEN-5i,
    // condition 1, GEN-5j), and the pairs of the pack are widened.
    let types = "each k in arg_keys(As) { As[k] in {dict<str, i64>, list<tuple<str, i64>>} } \
                 && any k in arg_keys(As) { As[k] == list<f64> }";
    let other = "each k in arg_keys(As) { As[k] in {dict<str, f64>} }";
    // The operator's generics, parameters and condition, those of each
    // candidate, and the arguments.
    let source = |public: [&str; 3], first: [&str; 2], second: [&str; 2], call: &str| {
        let rest = "f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64";
        let [generics, parameters, requires] = public;
        format!(
            "module m\nstruct Row {{ a: f64 }}\n\
             fn id(a: i64) -> i64 => a\n\
             operator pick<{generics}, R, ...Ps, ...As>({parameters}, {rest} {requires}\n\
             impl fn pick<{}R, ...Ps, ...As>({}, {rest}\n    requires {types} => 1\n\
             impl fn pick<{}R, ...Ps, ...As>({}, {rest}\n    requires {other} => 2\n\
             fn call() -> i64 => pick({call}, id, [\"x\": 1])\n",
            first[0], first[1], second[0], second[1],
        )
    };
    let block = "{\n    let j = \"x\"\n    [j: 1]\n}";
    let equal = "requires !(T != U || any F in field_types(Row) { F == str })";
    for source in [
        source(
            ["T", "x: T", ""],
            ["", "x: any"],
            ["", "x: dict<str, i64>"],
            block,
        ),
        source(
            ["T, U", "x: T, y: U", equal],
            ["U, ", "x: any, y: U"],
            ["U, ", "x: bool, y: U"],
            "true, true",
        ),
    ] {
        assert_eq!(codes(&source), Vec::<String>::new(), "{source}");
    }
    // Controls: every other sequence is read alike, and the condition holds.
    let alike = ["", "x: dict<str, i64>"];
    for source in [
        source(["T", "x: T", ""], alike, alike, "[\"y\": 2]"),
        source(
            ["T, U", "x: T, y: U", equal],
            ["U, ", "x: bool, y: U"],
            ["U, ", "x: bool, y: U"],
            "true, true",
        ),
    ] {
        assert_eq!(
            codes(&source),
            ["operator/operator.no_candidate"],
            "{source}"
        );
    }
}

#[test]
fn a_candidate_counts_only_beside_every_candidate_left() {
    // GEN-5i, condition 1: the first candidate, which its condition excludes,
    // is compared where it reads each sequence as every candidate that R1 and
    // R2 leave does.
    let types = |types: &str| {
        format!(
            "each k in arg_keys(As) {{ As[k] in {{{types}}} }} \
             && any k in arg_keys(As) {{ As[k] == list<f64> }}"
        )
    };
    let other = |ty: &str| format!("each k in arg_keys(As) {{ As[k] in {{{ty}}} }}");
    let rest = "f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64";
    let candidate = |parameters: &str, requires: &str| {
        format!(
            "impl fn pick<R, ...Ps, ...As>({parameters}, {rest}\n    requires {requires} => 1\n"
        )
    };
    let head = format!(
        "module m\nfn id(a: i64) -> i64 => a\n\
         operator pick<T, U, R, ...Ps, ...As>(r: T, x: U, {rest}\n"
    );
    // R1 drops the third, which reads the result. The reading of the block
    // that the second takes as an `any` is not told, and the third's does not
    // stand for it. Taken as a dictionary it is told, and the call refused.
    let pairs = types("dict<str, i64>, list<tuple<str, i64>>");
    for (x, expected) in [
        ("any", vec![]),
        ("dict<str, i64>", vec!["operator/operator.no_candidate"]),
    ] {
        let source = format!(
            "{head}{}{}{}fn call(const r: result<i64, error>) -> i64 => \
             pick(r, {{\n    let j = \"x\"\n    [j: 1]\n}}, id, [\"x\": 1])\n",
            candidate("r: result<i64, error>, x: dict<str, i64>", &pairs),
            candidate(
                &format!("r: result<i64, error>, x: {x}"),
                &other("dict<str, f64>")
            ),
            candidate("r: i64, x: dict<str, i64>", &other("dict<str, f64>")),
        );
        assert_eq!(codes(&source), expected, "{source}");
    }
    // The last turns on an option that the body's caller gives. Where it is
    // admitted it reads a list, which the first cannot, so the candidates
    // left are not known in the body, and it is not refused. The third, a
    // list that R1 drops, makes the readings differ.
    let option = "R, ...Ps, ...As, const fast: bool = false";
    let candidate = |r: &str, requires: &str| {
        format!("impl fn pick<{option}>(r: {r}, {rest}\n    requires {requires} => 1\n")
    };
    let whole = "result<i64, error>";
    let list = other("list<tuple<str, f64>>");
    let source = format!(
        "module m\nfn id(a: i64) -> i64 => a\noperator pick<T, {option}>(r: T, {rest}\n{}{}{}{}\
         fn body<const quick: bool>(const r: {whole}) -> i64 => \
         pick{{fast: quick}}(r, id, [\"x\": 1])\n\
         fn call(const r: {whole}) -> i64 => body<true>(r)\n",
        candidate(whole, &types("dict<str, i64>, dict<str, i64?>")),
        candidate(whole, &other("dict<str, f64>")),
        candidate("i64", &list),
        candidate(whole, &format!("fast == true && {list}")),
    );
    assert_eq!(codes(&source), Vec::<String>::new(), "{source}");
}

#[test]
fn a_candidate_a_type_condition_excludes_does_not_keep_pairs() {
    // GEN-5j: `R != i64` is a condition on a type, so it counts with the
    // candidate's types, and it fails: the first candidate is not compared.
    // One on an option is left to GEN-5i, and keeps the pairs' `i64`. A
    // negation is told by the side that is, whatever its quantifier comes
    // to (GEN-15), and not where only the quantifier would tell it.
    let types = "each k in arg_keys(As) { As[k] in {dict<str, i64>, list<tuple<str, i64>>} }";
    let other = "each k in arg_keys(As) { As[k] in {dict<str, f64>} }";
    let call = "fn call() -> i64 => pick(id, {\"x\": 1})\n";
    let some = "any k in arg_keys(As) { As[k] == list<f64> }";
    for condition in ["R != i64", &format!("!(R == i64 || {some})")] {
        let source = picking("pick", &[&format!("{types} && {condition}"), other], call);
        assert_eq!(codes(&source), Vec::<String>::new(), "{source}");
    }
    let quantified = format!("{types} && !(R != i64 || !{some})");
    let source = picking("pick", &[&quantified, other], call);
    assert_eq!(
        codes(&source),
        ["operator/operator.no_candidate"],
        "{source}"
    );
    let source = picking("pick", &[&format!("{types} && fast == true"), other], call).replacen(
        "impl fn pick<R, ...Ps, ...As>",
        "impl fn pick<R, ...Ps, ...As, const fast: bool = false>",
        1,
    );
    assert_eq!(
        codes(&source),
        ["operator/operator.no_candidate"],
        "{source}"
    );
}

#[test]
fn only_a_candidate_known_to_count_keeps_pairs_from_widening() {
    // GEN-5i, GEN-5j, GEN-15: every condition of a relation between types and
    // a quantifier, joined and negated, that is false. The first candidate
    // keeps the `i64` where the relation alone does not make it false and one
    // of its types reads the pairs as the second candidate does.
    let mut conditions = Vec::new();
    for (relation, related) in [("R == i64", true), ("R != i64", false)] {
        for (quantifier, quantified) in [
            ("any k in arg_keys(As) { As[k] == list<f64> }", false),
            ("!(any k in arg_keys(As) { As[k] == list<f64> })", true),
            ("each k in arg_keys(As) { As[k] == list<f64> }", false),
            ("!(each k in arg_keys(As) { As[k] == list<f64> })", true),
        ] {
            for negated in [false, true] {
                // One side settles `&&` where it is false, `||` where true.
                for (joined, settles) in [("&&", false), ("||", true)] {
                    let whole = if related == settles || quantified == settles {
                        settles
                    } else {
                        !settles
                    };
                    if whole == negated {
                        let not = if negated { "!" } else { "" };
                        let condition = format!("{not}(({relation}) {joined} ({quantifier}))");
                        conditions.push((condition, related == settles));
                    }
                }
            }
        }
    }
    let (dictionary, list) = ("dict<str, i64>", "list<tuple<str, i64>>");
    let mut source = "module m\nfn id(a: i64) -> i64 => a\n".to_owned();
    let mut expected = Vec::new();
    let mut calls = 0;
    for (types, other, alike) in [
        (format!("{dictionary}, {list}"), "dict<str, f64>", true),
        (
            format!("{list}, {dictionary}"),
            "list<tuple<str, f64>>",
            true,
        ),
        (format!("any, {dictionary}"), "dict<str, f64>", true),
        (format!("any, {list}"), "dict<str, f64>", false),
        // The second takes the pairs as they are, and nothing is widened.
        (format!("{dictionary}, {list}"), "any", false),
    ] {
        for (condition, by_relation) in &conditions {
            let name = format!("pick{calls}");
            let first = format!("each k in arg_keys(As) {{ As[k] in {{{types}}} }} && {condition}");
            let second = format!("each k in arg_keys(As) {{ As[k] in {{{other}}} }}");
            let call = format!("fn call{calls}() -> i64 => {name}(id, [\"x\": 1])\n");
            let picked = picking(&name, &[&first, &second], &call);
            source.push_str(picked.split_once("=> a\n").unwrap().1);
            if alike && !by_relation {
                expected.push(format!(
                    "{} {types} | {other} | {condition}",
                    source.lines().count()
                ));
            }
            calls += 1;
        }
    }
    let checked = check(&[("m.hgl", &source)]);
    let refused: Vec<_> = (checked.findings.iter())
        .map(|finding| {
            assert_eq!(
                finding.code, "operator/operator.no_candidate",
                "{}",
                checked.report
            );
            finding.at.split(':').nth(1).unwrap().to_owned()
        })
        .collect();
    let lines: Vec<_> = (expected.iter())
        .map(|case| case.split_once(' ').unwrap().0.to_owned())
        .collect();
    assert_eq!(refused, lines, "{expected:#?}\n{}", checked.report);
}

#[test]
fn an_empty_literal_is_read_as_its_callback_takes_it_before_the_group() {
    // GEN-5i, condition 1: the callback's parameter makes the first
    // candidate's `[]` a set, where the second reads a list. That it also
    // admits a list does not make it read `[]` as the second does.
    let source = "module m\n\
        fn id(a: set<i64>, b: i64) -> i64 => b\n\
        operator pick<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64\n\
        impl fn pick<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64\n    \
        requires each k in arg_keys(As) \
        { As[k] in {set<i64>, list<i64>, dict<str, i64>, list<tuple<str, i64>>} }\n          \
        && any k in arg_keys(As) { As[k] == list<f64> } => 1\n\
        impl fn pick<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64\n    \
        requires each k in arg_keys(As) { As[k] in {list<i64>, dict<str, f64>} } => 2\n\
        fn call() -> i64 => pick(id, [], {\"x\": 1})\n";
    assert_eq!(codes(source), Vec::<String>::new(), "{source}");
}

/// GEN-5: a valid exact reading whose condition fails is not a misfit and must
/// not admit another candidate through widening.
#[test]
fn a_failed_condition_admits_no_widening() {
    // EXPR-9 makes each `["x": 1]` a dictionary and a list of pairs, so the
    // exact search branches and the last conjunct rules out every branch.
    // That condition failure is no type misfit: the candidate's exact
    // reading must still keep the literals from widening into candidate 2.
    let declarations = r#"module m
fn id_i(a: i64, b: i64) -> i64 => a
operator branch_gen5<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
impl fn branch_gen5<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires each k in arg_keys(As) { As[k] in {dict<str, i64>, list<tuple<str, i64>>} }
          && any k in arg_keys(As) { As[k] == list<f64> } => 1
impl fn branch_gen5<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires each k in arg_keys(As) { As[k] in {dict<str, f64>} } => 2
"#;
    for call in [
        "fn cross_branch() -> i64 => branch_gen5(id_i, a: [\"x\": 1], b: [\"y\": 2])\n",
        "fn cross_branch() -> i64 => branch_gen5(id_i, b: [\"y\": 2], a: [\"x\": 1])\n",
    ] {
        let source = format!("{declarations}{call}");
        assert_eq!(
            codes(&source),
            ["operator/operator.no_candidate"],
            "{source}"
        );
    }
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn pack_literal_misfits_respect_waiting_and_condition_failures() {
    // EXPR-5: two mutually dependent Waiting([]) readings still need the
    // widening pass.
    let mutual = r#"module m
const left: str = "a"
const right: str = "b"
fn id_f(a: f64, b: f64) -> f64 => a
operator duo<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
impl fn duo<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires each k in arg_keys(As)
    { As[k] in {dict<str, Ps[k]>, dict<str, As[left]>, dict<str, As[right]>} } => 1
fn mutual_widened() -> i64 => duo(id_f, a: {"x": 3}, b: {"y": 4})
"#;
    assert_eq!(codes(mutual), Vec::<String>::new(), "{mutual}");

    // A known empty choice is already a misfit. Do not let an earlier
    // literal's failed partial condition hide it in one argument order.
    // EXPR-9 makes `["x": 1]` a dictionary and a list of pairs, so `a` has
    // two readings. Without the known-empty return the search branches on
    // `a` first, and a failed partial condition hides that `b` fits no
    // admitted type.
    let declarations = r#"module m
fn id_i(a: i64, b: i64) -> i64 => a
operator known_empty<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
impl fn known_empty<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires each k in arg_keys(As) { As[k] in {dict<str, i64>, list<tuple<str, i64>>} }
          && any k in arg_keys(Ps) { Ps[k] == str } => 1
impl fn known_empty<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64
    requires each k in arg_keys(As) { As[k] in {dict<str, f64>, f64} } => 2
"#;
    for call in [
        "fn call() -> i64 => known_empty(id_i, a: {\"x\": 1}, b: 2)\n",
        "fn call() -> i64 => known_empty(id_i, b: 2, a: {\"x\": 1})\n",
    ] {
        let source = format!("{declarations}{call}");
        assert_eq!(codes(&source), Vec::<String>::new(), "{source}");
    }
}

#[test]
fn a_list_reading_outranks_a_set_a_requirement_supplies() {
    // GEN-5: the list reading wins in either declaration order, and the
    // call warns that a set reading also fits.
    let list = "each k in arg_keys(As) { As[k] in {list<i64>} }";
    let set = "each k in arg_keys(As) { As[k] in {set<i64>} }";
    for conditions in [[list, set], [set, list]] {
        let source = picking("pick", &conditions, "fn ranked() -> i64 => pick(id, [3])\n");
        assert_eq!(
            codes(&source),
            ["local:warning/operator.sequence_reading"],
            "{source}"
        );
    }
}

#[test]
fn a_membership_holds_only_of_the_keys_its_quantifier_visits() {
    // GEN-10: `each k in arg_keys(Os)` over an empty `Os` visits no key,
    // so it says nothing of `As`'s members.
    accepts(
        r#"fn id(a: i64) -> i64 => a
fn zero() -> i64 => 0
operator both<R, S, ...Os, ...Ps, ...As>(
    g: fn(...{Os}) -> S, f: fn(...{Ps}) -> R, args: ...{As for f},
) -> i64
impl fn both<R, S, ...Os, ...Ps, ...As>(
    g: fn(...{Os}) -> S, f: fn(...{Ps}) -> R, args: ...{As for f},
) -> i64
    requires each k in arg_keys(Os) { As[k] in {dict<str, i64>} }
          && each k in arg_keys(As) { As[k] == list<tuple<str, i64>> } => 1
fn visited() -> i64 => both(zero, id, ["a": 3])
"#,
    );
}

#[test]
fn conjoined_memberships_admit_only_their_common_types() {
    // GEN-15: each conjunct holds, so only `dict<str, i64>` is admitted.
    let source = picking(
        "meet",
        &[
            "each k in arg_keys(As) { As[k] in {dict<str, i64>, list<tuple<str, i64>, 1>} } \
           && each k in arg_keys(As) { As[k] in {dict<str, i64>} }",
        ],
        "fn intersected() -> i64 => meet(id, {\"a\": 3})\n",
    );
    assert_eq!(codes(&source), Vec::<String>::new(), "{source}");
}

#[test]
fn a_literal_one_candidate_admits_as_two_types_is_ambiguous() {
    // EXPR-9: `["a": 3]` is a value of both types the membership states.
    // GEN-3 only proposes how one candidate's alternatives rank, so the
    // call has no one reading. Each typed binding selects one.
    let condition = "each k in arg_keys(As) { As[k] in {dict<str, i64>, dict<str, i64?>} }";
    let typed = picking(
        "either",
        &[condition],
        "fn plain() -> i64 {\n    let d: dict<str, i64> = {\"a\": 3}\n    return either(id, d)\n}\n\
         fn nullable() -> i64 {\n    let d: dict<str, i64?> = {\"a\": 3}\n    return either(id, d)\n}\n",
    );
    assert_eq!(codes(&typed), Vec::<String>::new(), "{typed}");
    let inline = picking(
        "either",
        &[condition],
        "fn inline() -> i64 => either(id, [\"a\": 3])\n",
    );
    assert_eq!(codes(&inline), ["operator/operator.ambiguous"], "{inline}");
    // EXPR-1: a grouped literal is reported and suggested without its
    // parentheses, as typing reads it.
    let grouped = check(&[(
        "m.hgl",
        &picking(
            "either",
            &[condition],
            "fn grouped() -> i64 => either(id, (([\"a\": 3])))\n",
        ),
    )]);
    let found: Vec<_> = grouped
        .findings
        .iter()
        .map(|finding| (finding.code.as_str(), finding.primary.as_str()))
        .collect();
    assert_eq!(
        found,
        [("operator/operator.ambiguous", "[\"a\": 3]")],
        "{}",
        grouped.report
    );
    assert!(
        grouped.report.contains("= [\"a\": 3]`, and pass `value`"),
        "{}",
        grouped.report
    );
    // A reading with which the rest of the condition fails is no reading.
    let settled = picking(
        "settled",
        &[&format!(
            "{condition} && any k in arg_keys(As) {{ As[k] == dict<str, i64?> }}"
        )],
        "fn inline() -> i64 => settled(id, {\"a\": 3})\n",
    );
    assert_eq!(codes(&settled), Vec::<String>::new(), "{settled}");
}

#[test]
fn a_membership_holds_of_a_key_another_pack_visits() {
    // GEN-10, GEN-17: `arg_keys(Ps)` visits `a`, which `As` has too, so
    // the set says what `As[a]` may be; the literal is read as it.
    let condition = "each k in arg_keys(Ps) { As[k] in {dict<str, i64>} }";
    let source = picking(
        "pick",
        &[condition],
        "fn inline() -> i64 => pick(id, {\"x\": 3})\n\
         fn typed() -> i64 {\n    let d: dict<str, i64> = {\"x\": 3}\n    return pick(id, d)\n}\n",
    );
    assert_eq!(codes(&source), Vec::<String>::new(), "{source}");
}

#[test]
fn literals_are_read_together_whatever_their_order() {
    // GEN-3, GEN-15: the equality fixes both members to `dict<str, i64?>`.
    // Each literal's reading is judged with the others', so the order of
    // the named arguments does not change the verdict.
    let source = "module m\nfn id(a: i64, b: str) -> i64 => a\n\
         operator duo<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64\n\
         impl fn duo<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64\n    \
         requires each k in arg_keys(As) { As[k] in {dict<str, Ps[k]>, dict<str, i64?>} }\n          \
         && each k in arg_keys(As) { As[k] == dict<str, i64?> } => 1\n\
         fn forward() -> i64 => duo(id, a: {\"x\": 3}, b: {\"y\": 4})\n\
         fn backward() -> i64 => duo(id, b: {\"y\": 4}, a: {\"x\": 3})\n";
    assert_eq!(codes(source), Vec::<String>::new(), "{source}");
}

#[test]
fn a_member_named_by_a_sibling_is_read_first() {
    // GEN-17: `b` may be a `dict<str, As[anchor]>`, which is known once
    // `a`, the anchor, is read as the one type it fits. `dict<str, As[a]>`
    // names `a` itself and is no type `a` can be. In either order.
    let source = "module m\nconst anchor: str = \"a\"\n\
         fn id(a: i64, b: str) -> i64 => a\n\
         operator duo<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64\n\
         impl fn duo<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64\n    \
         requires each k in arg_keys(As) { As[k] in {dict<str, Ps[k]>, dict<str, As[anchor]>} } => 1\n\
         fn forward() -> i64 => duo(id, a: {\"x\": 3}, b: {\"y\": {\"x\": 4}})\n\
         fn backward() -> i64 => duo(id, b: {\"y\": {\"x\": 4}}, a: {\"x\": 3})\n";
    assert_eq!(codes(source), Vec::<String>::new(), "{source}");
}

/// `count` times `literal`, once for each `i64` parameter of the
/// callback, given to the sole candidate of `many` under `condition`.
fn many_literals(count: usize, condition: &str, literal: &str) -> String {
    let names: Vec<_> = (0..count).map(|index| format!("p{index}")).collect();
    let parameters: Vec<_> = names.iter().map(|name| format!("{name}: i64")).collect();
    let arguments: Vec<_> = names
        .iter()
        .map(|name| format!("{name}: {literal}"))
        .collect();
    format!(
        "module m\nfn wide({}) -> i64 => p0\n\
         operator many<R, ...Ps, ...As>(f: fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> i64\n\
         impl fn many<R, ...Ps, ...As>(f: fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> i64\n    \
         requires {condition} => 1\n\
         fn call() -> i64 => many(wide, {})\n",
        parameters.join(", "),
        arguments.join(", "),
    )
}

#[test]
fn many_literals_keep_an_ambiguous_verdict() {
    // GEN-3, EXPR-9: each literal is a dictionary or a list of pairs, and
    // nothing ranks them, however many there are.
    let condition = "each k in arg_keys(As) { As[k] in {dict<str, i64>, list<tuple<str, i64>>} }";
    for count in [8, 9, 12] {
        let source = many_literals(count, condition, r#"["x": 3]"#);
        assert_eq!(codes(&source), ["operator/operator.ambiguous"], "{source}");
    }
}

#[test]
fn many_literals_keep_a_unique_reading() {
    // GEN-15: the equality leaves each literal one reading, however many
    // literals there are.
    let condition = "each k in arg_keys(As) { As[k] in {dict<str, i64>, dict<str, i64?>} } \
                     && each k in arg_keys(As) { As[k] == dict<str, i64> }";
    for count in [8, 9, 12] {
        let source = many_literals(count, condition, r#"{"x": 3}"#);
        assert_eq!(codes(&source), Vec::<String>::new(), "{source}");
    }
}

#[test]
fn members_that_name_each_other_take_their_known_types() {
    // GEN-17: each literal may be a `dict<str, Ps[k]>`, known at once, or
    // a dictionary of its sibling's type, which waits on the sibling. One
    // of them takes its known type first, in either order, as typed
    // bindings do.
    let declarations = "module m\nconst left: str = \"a\"\nconst right: str = \"b\"\n\
         fn id(a: i64, b: i64) -> i64 => a\n\
         operator duo<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64\n\
         impl fn duo<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64\n    \
         requires each k in arg_keys(As) \
         { As[k] in {dict<str, Ps[k]>, dict<str, As[left]>, dict<str, As[right]>} } => 1\n";
    for call in [
        "fn forward() -> i64 => duo(id, a: {\"x\": 3}, b: {\"y\": 4})\n",
        "fn backward() -> i64 => duo(id, b: {\"y\": 4}, a: {\"x\": 3})\n",
        "fn typed() -> i64 {\n    let a: dict<str, i64> = {\"x\": 3}\n    \
         let b: dict<str, i64> = {\"y\": 4}\n    return duo(id, a: a, b: b)\n}\n",
    ] {
        let source = format!("{declarations}{call}");
        assert_eq!(codes(&source), Vec::<String>::new(), "{source}");
    }
}

#[test]
fn a_set_holding_the_member_itself_constrains_nothing() {
    // GEN-3: `As[k] in {As[k], ...}` holds of every type, so the literal
    // keeps its own reading, the list of pairs the equality asks for.
    let source = picking(
        "solo",
        &[
            "each k in arg_keys(As) { As[k] in {As[k], dict<str, i64>} } \
           && each k in arg_keys(As) { As[k] == list<tuple<str, i64>> }",
        ],
        "fn bare_self() -> i64 => solo(id, a: [\"x\": 3])\n",
    );
    assert_eq!(codes(&source), Vec::<String>::new(), "{source}");
}

#[test]
fn a_later_known_conjunct_reads_members_that_name_each_other() {
    // GEN-15: both members are one type, which only the last conjunct
    // knows. Its type is a choice although earlier sets still wait, in
    // either argument order.
    let declarations = "module m\nconst left: str = \"a\"\nconst right: str = \"b\"\n\
         fn id(a: i64, b: i64) -> i64 => a\n\
         operator duo<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64\n\
         impl fn duo<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64\n    \
         requires each k in arg_keys(As) { As[k] in {As[left]} }\n          \
         && each k in arg_keys(As) { As[k] in {As[right]} }\n          \
         && each k in arg_keys(As) { As[k] in {dict<str, i64>} } => 1\n";
    for call in [
        "fn forward() -> i64 => duo(id, a: {\"x\": 3}, b: {\"y\": 4})\n",
        "fn backward() -> i64 => duo(id, b: {\"y\": 4}, a: {\"x\": 3})\n",
    ] {
        let source = format!("{declarations}{call}");
        assert_eq!(codes(&source), Vec::<String>::new(), "{source}");
    }
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn literals_waiting_on_siblings_are_read_once_each() {
    // EXPR-9: `[3]` is no dictionary, so it does not wait on the
    // dictionaries of its siblings. It is a list, but no list of the
    // lists its siblings are read as, and each such type is tried once.
    // Each is the list, however many, in either argument order.
    let shapes: [fn(usize) -> String; 2] = [
        |index| format!("dict<str, As[k{index}]>"),
        |index| format!("list<As[k{index}]>"),
    ];
    for shape in shapes {
        for count in [6, 9, 10] {
            let names: Vec<_> = (0..count).map(|index| format!("p{index}")).collect();
            let constants: String = names
                .iter()
                .enumerate()
                .map(|(index, name)| format!("const k{index}: str = \"{name}\"\n"))
                .collect();
            let parameters: Vec<_> = names.iter().map(|name| format!("{name}: i64")).collect();
            let alternatives: Vec<_> = (0..count).map(shape).collect();
            let mut arguments: Vec<_> = names.iter().map(|name| format!("{name}: [3]")).collect();
            for _ in 0..2 {
                let source = format!(
                    "module m\n{constants}fn wide({}) -> i64 => p0\n\
                     operator chain<R, ...Ps, ...As>(f: fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> i64\n\
                     impl fn chain<R, ...Ps, ...As>(f: fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> i64\n    \
                     requires each k in arg_keys(As) {{ As[k] in {{list<i64>, {}}} }} => 1\n\
                     fn call() -> i64 => chain(wide, {})\n",
                    parameters.join(", "),
                    alternatives.join(", "),
                    arguments.join(", "),
                );
                assert_eq!(codes(&source), Vec::<String>::new(), "{source}");
                arguments.reverse();
            }
        }
    }
}

/// GEN-3c, GEN-10b, GEN-17: while an inline dictionary waits for its
/// callback parameter, a negated sibling still rules out the first witness.
#[test]
fn reflected_literals_keep_the_other_witness_constraints() {
    accepts(concat!(
        "fn receive(a: str, b: i64, c: dict<str, i64>) -> i64 => b\n",
        "operator choose<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64\n",
        "impl fn choose<K, R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64\n",
        "    requires any T in types(Ps) { T == K } && !(K == str)\n",
        "          && each k in arg_keys(As) { As[k] in {Ps[k], dict<str, Ps[k]>} } => 1\n",
        "fn call(a: str, b: i64) -> i64 {\n",
        "    let out = choose(receive, a, b, {\"bonus\": 5})\n",
        "    return out\n",
        "}\n",
    ));
}

/// GEN-17: independent reflected literals each have one possible reading.
#[test]
fn wide_singleton_pack() {
    for count in [64, 128] {
        let parameters = (0..count).map(|i| format!("p{i}: i64")).collect::<Vec<_>>();
        let arguments = (0..count).map(|i| format!("p{i}: [3]")).collect::<Vec<_>>();
        let source = format!(
            "module m
fn wide({}) -> i64 => p0
operator chain<R, ...Ps, ...As>(f: fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> i64
impl fn chain<R, ...Ps, ...As>(f: fn(...{{Ps}}) -> R, args: ...{{As for f}}) -> i64
    requires each k in arg_keys(As) {{ As[k] in {{list<i64>}} }} => 1
fn call() -> i64 => chain(wide, {})",
            parameters.join(", "),
            arguments.join(", ")
        );
        assert_eq!(codes(&source), Vec::<String>::new());
    }
}

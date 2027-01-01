//! What a call writes, and what its place says, decides the candidate or the
//! definition it takes before a default or a first reading does (GEN-5,
//! GEN-6g, GEN-7e, GEN-8c, FN-4).

use crate::common::{
    Checked, body, call_generics_in_instances, check, locals, module, selected,
    selected_in_instances,
};
use hgl_analyser::call_inputs::{LeftOut, left_out};
use hgl_analyser::hir::{Callee, Expr, ExprKind, Node, Stmt, Value, walk_statement_nodes};
use hgl_analyser::{Argument, ConstantValue, DeclarationKind, Detail, Role};

/// `text` checked with no error.
fn accepted(text: &str) -> Checked {
    let checked = module(text);
    assert!(!checked.rejected, "{}", checked.report);
    checked
}

/// The call the body of `function` returns.
fn returned<'c>(checked: &'c Checked, function: &str) -> &'c Expr {
    match body(checked, function).statements.as_slice() {
        [
            Stmt::Return {
                value: Some(call), ..
            },
        ] => call,
        other => panic!("`{function}` returns no one value: {other:?}"),
    }
}

/// The integers the candidate `function` calls has for its generic values.
fn values(checked: &Checked, function: &str) -> Vec<i64> {
    let ExprKind::Call { callee, .. } = &returned(checked, function).kind else {
        panic!("`{function}` returns no call");
    };
    (callee.generics().iter())
        .filter_map(|argument| match argument {
            Argument::Constant(constant) => match constant.value {
                ConstantValue::Int(value) => Some(value),
                _ => panic!("{constant:?} is no integer"),
            },
            _ => None,
        })
        .collect()
}

/// What `function`'s call gives its candidate's first parameter, left out.
fn omitted(checked: &Checked, function: &str) -> String {
    let ExprKind::Call { callee, .. } = &returned(checked, function).kind else {
        panic!("`{function}` returns no call");
    };
    let (module, declaration) = callee.declaration().expect("a candidate is selected");
    let Detail::Callable(signature) = &checked.program.modules[module].details[declaration] else {
        panic!("a candidate has a signature");
    };
    match left_out(&checked.program, callee, 0, &signature.parameters[0]) {
        Some(LeftOut::Default(default)) => match &default.kind {
            ExprKind::Literal(Value::Int(value)) => value.to_string(),
            other => panic!("{other:?}"),
        },
        Some(LeftOut::Null) => "null".to_string(),
        None => "none".to_string(),
    }
}

/// The role of each definition named `name` that `function` calls.
fn roles(checked: &Checked, function: &str, name: &str) -> Vec<Role> {
    let mut found = Vec::new();
    walk_statement_nodes(&body(checked, function).statements, &mut |node| {
        if let Node::Expression(Expr {
            kind:
                ExprKind::Call {
                    callee:
                        Callee::Function {
                            module,
                            declaration,
                            ..
                        },
                    ..
                },
            ..
        }) = node
        {
            let declared = &checked.program.modules[*module].declarations[*declaration];
            if declared.name == name
                && let DeclarationKind::Function(role) = declared.kind
            {
                found.push(role);
            }
        }
    });
    found
}

/// GEN-6g, conditions 2 and 3: a call that leaves a brace parameter out takes
/// the selected candidate's default, and the operator's only where that
/// candidate writes none (#1361).
#[test]
fn a_candidates_own_configuration_default_is_taken_before_the_operators() {
    let checked = accepted(
        "operator allowance{margin: i64 = 2}(base: i64) -> i64
impl const fn allowance{margin: i64 = 5}(base: i64) -> i64 => base + margin
operator inherited{margin: i64 = 2}(base: i64) -> i64
impl const fn inherited{margin: i64}(base: i64) -> i64 => base + margin
operator generic<T>{fallback: T = 1}(value: T) -> T
impl const fn generic<T>{fallback: T = 4}(value: T) -> T requires T in {i64, f64} => fallback
const fn own() -> i64 => allowance(0)
const fn operators() -> i64 => inherited(0)
const fn whole() -> i64 => generic(7)
const fn real() -> f64 => generic(7.5)",
    );
    assert_eq!(omitted(&checked, "own"), "5");
    assert_eq!(omitted(&checked, "operators"), "2");
    assert_eq!(omitted(&checked, "whole"), "4");
    assert_eq!(omitted(&checked, "real"), "4");
}

/// GEN-6g: the operator's default is not checked for a call that takes the
/// candidate's: `1` is no `bool`.
#[test]
fn an_operators_default_a_candidate_replaces_is_not_checked() {
    let operator = "operator pick<T>{fallback: T = 1}(value: T) -> T\n";
    accepted(&format!(
        "{operator}impl const fn pick{{fallback: bool = true}}(value: bool) -> bool => fallback
const fn good() -> bool => pick(false)"
    ));
    let checked = module(&format!(
        "{operator}impl const fn pick{{fallback: bool}}(value: bool) -> bool => fallback
const fn bad() -> bool => pick(false)"
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:27 operator/operator.no_candidate GEN-5"]
    );
}

/// GEN-8c, GEN-8d: a value written after the operator's name is the
/// candidate's as one given by name is, with a default or without (#1362).
#[test]
fn a_value_after_the_operators_name_is_the_candidates() {
    let checked = accepted(
        "operator cost<const rate: i64>(spools: i64) -> i64
impl const fn cost<const rate: i64 = 11>(spools: i64) -> i64 => spools * rate
operator plain<const rate: i64>(spools: i64) -> i64
impl const fn plain<const rate: i64>(spools: i64) -> i64 => spools * rate
operator second<T, const a: i64, const b: i64 = 9>(value: T) -> i64
impl const fn second<const b: i64 = 8, const a: i64 = 7>(value: i64) -> i64 => a * 10 + b
const fn after_name() -> i64 => cost<3>(5)
const fn by_name() -> i64 => cost(5, rate: 3)
const fn left_out() -> i64 => plain<4>(5)
const fn named() -> i64 => plain(5, rate: 4)
const fn ordered() -> i64 => second<i64, 1>(5)
const fn both() -> i64 => second<i64, 1, 2>(5)",
    );
    assert_eq!(values(&checked, "after_name"), [3]);
    assert_eq!(values(&checked, "by_name"), [3]);
    assert_eq!(values(&checked, "left_out"), [4]);
    assert_eq!(values(&checked, "named"), [4]);
    // Each is matched by its name, whatever order the candidate has them in,
    // and one the call does not give keeps the candidate's default.
    assert_eq!(values(&checked, "ordered"), [8, 1]);
    assert_eq!(values(&checked, "both"), [2, 1]);
}

/// GEN-8c, GEN-6: the value written after the name decides a candidate's
/// condition on it, and giving it by name too is giving it twice.
#[test]
fn a_value_after_the_operators_name_selects_by_a_condition() {
    let operator = "operator cost<const rate: i64>(spools: i64) -> i64
impl const fn cost<const rate: i64>(spools: i64) -> i64 requires rate == 3 => 3
impl const fn cost<const rate: i64>(spools: any) -> i64 requires rate == 4 => 4\n";
    let checked = accepted(&format!(
        "{operator}const fn three() -> i64 => cost<3>(5)\nconst fn four() -> i64 => cost<4>(5)"
    ));
    assert_eq!(selected(&checked, "three"), ["cost(i64)"]);
    assert_eq!(selected(&checked, "four"), ["cost(any)"]);
    let checked = module(&format!("{operator}const fn none() -> i64 => cost<5>(5)"));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:27 operator/operator.no_candidate GEN-5"]
    );
    let checked = module(&format!(
        "{operator}const fn twice() -> i64 => cost<3>(5, rate: 3)"
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:45 name/argument.duplicate EXPR-2"]
    );
    // One that is no value of its type is reported once, where it is written.
    let checked = module(
        "operator cost<const rate: i64>(spools: i64) -> i64
impl const fn cost<const rate: i64 = 11>(spools: i64) -> i64 => spools * rate
const fn mistyped() -> i64 => cost<\"a\">(5)",
    );
    let codes: Vec<_> = checked.findings.iter().map(|found| &found.code).collect();
    assert_eq!(codes, ["type/type.mismatch"], "{}", checked.report);
}

/// EXPR-5, GEN-8 (#974, the owner's ruling of 27 November 2026): a generic
/// argument the call writes types an integer literal before the candidates
/// are ranked.
#[test]
fn a_written_generic_types_a_literal_before_ranking() {
    let checked = accepted(
        "operator pick<T>(value: T) -> i64
impl const fn pick(value: i64) -> i64 => 1
impl const fn pick(value: f64) -> i64 => 2
operator maybe<T>(value: T?) -> i64
impl const fn maybe(value: i64) -> i64 => 1
impl const fn maybe(value: f64) -> i64 => 2
const fn literal() -> i64 => pick<f64>(7)
const fn negative() -> i64 => pick<f64>(-7)
const fn block() -> i64 => pick<f64>({ 7 })
const fn branch(q: bool) -> i64 => pick<f64>(if q { 1 } else { 2 })
const fn bound() -> i64 {
    let value: f64 = 7
    return pick<f64>(value)
}
const fn nullable() -> i64 => maybe<f64>(7)
const fn whole() -> i64 => pick<i64>(7)
const fn unwritten() -> i64 => pick(7)",
    );
    for function in ["literal", "negative", "block", "branch", "bound"] {
        let mut chosen = selected(&checked, function);
        chosen.retain(|call| call.starts_with("pick"));
        assert_eq!(chosen, ["pick(f64)"], "{function}");
    }
    assert_eq!(selected(&checked, "nullable"), ["maybe(f64)"]);
    assert_eq!(selected(&checked, "whole"), ["pick(i64)"]);
    assert_eq!(selected(&checked, "unwritten"), ["pick(i64)"]);
}

/// GEN-1c, GEN-5, TYPE-14: a written type gives null its place before
/// selection among production candidates.
#[test]
fn a_written_generic_types_null_before_selection() {
    let checked = accepted(
        "operator mk<T>(value: T?) -> i64
impl const fn mk<T>(value: T?) -> i64 => 0
impl const fn mk(value: i64?) -> i64 => 1
const fn chosen() -> i64 => mk<str>(null)",
    );
    assert_eq!(selected(&checked, "chosen"), ["mk(T?)"]);
    let ExprKind::Call { callee, .. } = &returned(&checked, "chosen").kind else {
        panic!("expected a call");
    };
    assert_eq!(callee.generics().len(), 1);
    assert_eq!(callee.generics()[0].to_string(), "str");
}

/// GEN-1c, GEN-5, TYPE-14: a candidate for a different nullable type
/// cannot supply a second place for a null whose type is written.
#[test]
fn a_written_null_excludes_an_incompatible_candidate() {
    assert_eq!(
        codes(
            "operator mk<T>(value: T?) -> i64\nimpl const fn mk(value: i64?) -> i64 => 1\n",
            "const fn rejected() -> i64 => mk<str>(null)",
        ),
        ["operator/operator.no_candidate"],
    );
}

/// GEN-1c, GEN-5, TYPE-10, TYPE-14: a null with a written unsized list
/// type has no entries that could satisfy a candidate's fixed extent.
#[test]
fn a_written_null_keeps_its_unsized_list_type() {
    assert_eq!(
        codes(
            "operator mk<T>(value: T?) -> i64\nimpl const fn mk(value: list<i64, 2>?) -> i64 => 1\n",
            "const fn rejected() -> i64 => mk<list<i64>>(null)",
        ),
        ["operator/operator.no_candidate"],
    );
}

/// ERR-12, GEN-5k, GEN-8: when no candidate takes the nullable
/// operand whole, its written type still permits a payload read.
#[test]
fn a_written_nullable_can_supply_its_payload() {
    for (ty, literal) in [("f64", "2.0"), ("f64", "7"), ("i64", "7")] {
        let checked = accepted(&format!(
            "operator held<T>(x: T) -> i64
impl const fn held(x: {ty}) -> i64 => 2
const fn probe(q: bool, v: {ty}?) -> i64 =>
    held<{ty}?>(if q {{ v }} else {{ {literal} }})"
        ));
        let ExprKind::Call { arguments, .. } = &returned(&checked, "probe").kind else {
            panic!("expected a call");
        };
        assert!(matches!(arguments[0].value.kind, ExprKind::NullRead { .. }));
    }
}

/// ERR-12, GEN-2, GEN-8: either a condition or another occurrence of U
/// can require the payload of a written nullable argument.
#[test]
fn a_candidate_can_infer_the_payload_of_a_written_nullable() {
    let checked = accepted(
        "operator held<T>(x: T) -> i64
impl const fn held<U>(x: U) -> i64 requires U is f64 => 2
operator lists<T>(x: T) -> i64
impl const fn lists<U>(x: U) -> i64 requires U is list<f64> => 2
operator tuples<T>(x: T) -> i64
impl const fn tuples<U>(x: U) -> i64 requires U is tuple<f64> => 2
operator pair<T, Y>(x: T, y: Y) -> i64
impl const fn pair<U>(x: U, y: list<U>) -> i64 => 2
const fn number(q: bool, v: f64?) -> i64 => held<f64?>(if q { v } else { 7 })
const fn items(q: bool, v: list<f64>?) -> i64 => lists<list<f64>?>(if q { v } else { [7] })
const fn reversed(q: bool, v: list<f64>?) -> i64 =>
    lists<list<f64>?>({ if q { [7] } else { v } })
const fn product(q: bool, v: tuple<f64>?) -> i64 =>
    tuples<tuple<f64>?>(if q { v } else { (7,) })
const fn product_first(q: bool, v: tuple<f64>?) -> i64 =>
    tuples<tuple<f64>?>({ if q { (7,) } else { v } })
const fn repeated(q: bool, xs: list<f64>, v: f64?) -> i64 =>
    pair<f64?>(if q { v } else { 7 }, xs)
const fn literal(q: bool, v: f64?) -> i64 => pair<f64?>(if q { v } else { 7 }, [1.0])",
    );
    // GEN-5k, EXPR-9: [1.0] can take list<f64?>, so the whole reading wins.
    // An existing list<f64> fixes U to f64 and requires a read (TYPE-10).
    for (name, inferred, read) in [
        ("number", "f64", true),
        ("items", "list<f64>", true),
        ("reversed", "list<f64>", true),
        ("product", "tuple<f64>", true),
        ("product_first", "tuple<f64>", true),
        ("repeated", "f64", true),
        ("literal", "f64?", false),
    ] {
        let ExprKind::Call {
            callee, arguments, ..
        } = &returned(&checked, name).kind
        else {
            panic!("expected a call in {name}");
        };
        assert_eq!(callee.generics()[0].to_string(), inferred, "{name}");
        assert_eq!(arguments[0].value.ty.to_string(), inferred, "{name}");
        assert_eq!(
            matches!(arguments[0].value.kind, ExprKind::NullRead { .. }),
            read,
            "{name}"
        );
    }
}

/// GEN-8, GEN-5h, FN-8: the written element type fixes each tuple or
/// homogeneous pack entry before a candidate can widen its literals.
#[test]
fn written_elements_prevent_a_second_literal_reading() {
    for (pattern, input) in [("tuple<T>", "(7,)"), ("...list<T>", "[7]")] {
        let candidate = pattern.replace('T', "f64");
        let source = format!(
            "operator real<T>(x: {pattern}) -> i64
impl const fn real(x: {candidate}) -> i64 => 1
const fn probe() -> i64 => real<i64>({input})"
        );
        let checked = module(&source);
        let codes: Vec<_> = checked.findings.iter().map(|found| &found.code).collect();
        assert_eq!(
            codes,
            ["operator/operator.no_candidate"],
            "{}",
            checked.report
        );
        accepted(&source.replace("real<i64>", "real<f64>"));
    }
}

/// GEN-8, GEN-5h, EXPR-9: an any candidate keeps the public collection
/// type. TYPE-1 permits a fixed list of integers as a set member.
#[test]
fn written_braces_keep_their_types_through_any() {
    let checked = accepted(
        r#"operator box_dict<T>(xs: dict<str, T>) -> any
impl const fn box_dict(xs: any) -> any => xs
operator box_set<T>(xs: set<T>) -> any
impl const fn box_set(xs: any) -> any => xs
const fn book() -> any => box_dict<f64>({"a": 7})
const fn members() -> any => box_set<i64>({7,})
const fn empty() -> any => box_set<str>({,})
const fn rows() -> any => box_set<list<i64, 1>>({[7],})
test braced_written_elements {
    assert box_dict<f64>({"a": 7}) == {"a": 7.0}
}"#,
    );
    for (name, expected) in [
        ("book", "dict<str, f64>"),
        ("members", "set<i64>"),
        ("empty", "set<str>"),
        ("rows", "set<list<i64, 1>>"),
    ] {
        let ExprKind::Call { arguments, .. } = &returned(&checked, name).kind else {
            panic!("expected a call in {name}");
        };
        assert_eq!(arguments[0].value.ty.to_string(), expected, "{name}");
    }
}

/// CTRL-10, GEN-8: the literal takes its type before the arms join.
#[test]
fn written_braces_join_a_nullable_branch() {
    let checked = accepted(
        r#"operator box_dict<T>(xs: dict<str, T>?) -> any
impl const fn box_dict(xs: any) -> any => xs
const fn book(q: bool, v: dict<str, f64>?) -> any =>
    box_dict<f64>(if q { v } else { {"a": 7} })
const fn reversed(q: bool, v: dict<str, f64>?) -> any =>
    box_dict<f64>({ if q { {"a": 7} } else { v } })"#,
    );
    for name in ["book", "reversed"] {
        let ExprKind::Call { arguments, .. } = &returned(&checked, name).kind else {
            panic!("expected a call in {name}");
        };
        // TYPE-8: the whole nullable value is boxed in any.
        let ExprKind::Widen(value) = &arguments[0].value.kind else {
            panic!("expected a boxed nullable dictionary in {name}");
        };
        assert_eq!(value.ty.to_string(), "dict<str, f64>?", "{name}");
    }
}

/// GEN-5k, GEN-5l, GEN-8: the public place may be nullable even when
/// the literal's own type is required. Only a nullable arm needs R4.
#[test]
fn written_braces_rank_the_operand_not_the_nullable_place() {
    let checked = accepted(
        r#"operator pick<T>(xs: dict<str, T>?) -> i64
impl const fn pick(xs: dict<str, f64>) -> i64 => 1
impl const fn pick(xs: dict<str, f64>?) -> i64 => 2
operator hold<T>(xs: set<T>?) -> i64
impl const fn hold<U>(xs: set<U>) -> i64 => 1
const fn direct() -> i64 => pick<f64>({"a": 7})
const fn branch(q: bool) -> i64 => pick<f64>(if q { {"a": 7} } else { {"b": 8} })
const fn optional(q: bool) -> i64 => pick<f64>(if q { {"a": 7} } else { null })
const fn members() -> i64 => hold<i64>({7,})"#,
    );
    for name in ["direct", "branch"] {
        assert_eq!(selected(&checked, name), ["pick(dict<str, f64>)"], "{name}");
    }
    assert_eq!(selected(&checked, "optional"), ["pick(dict<str, f64>?)"]);
    let ExprKind::Call { callee, .. } = &returned(&checked, "members").kind else {
        panic!("expected a call");
    };
    assert_eq!(callee.generics()[0].to_string(), "i64");
}

/// FN-8, GEN-8, CTRL-10: pack entries have no per-parameter brace
/// schema. Each takes the written type before its branches join.
#[test]
fn written_braces_in_a_homogeneous_pack() {
    let checked = accepted(
        r#"operator gather<T>(xs: ...dict<str, T>?) -> i64
impl const fn gather(xs: ...dict<str, f64>) -> i64 => 1
impl const fn gather(xs: ...dict<str, f64>?) -> i64 => 2
operator store<T>(xs: ...dict<str, T>) -> i64
impl const fn store(xs: ...any) -> i64 => 1
const fn boxed() -> i64 => store<f64>({"a": 7}, {"b": 8})
const fn direct() -> i64 => gather<f64>({"a": 7}, {"b": 8})
const fn branch(q: bool, v: dict<str, f64>?) -> i64 =>
    gather<f64>({"a": 7}, { if q { v } else { {"b": 8} } })"#,
    );
    assert_eq!(selected(&checked, "direct"), ["gather(dict<str, f64>)"]);
    assert_eq!(selected(&checked, "branch"), ["gather(dict<str, f64>?)"]);
    let ExprKind::Call { arguments, .. } = &returned(&checked, "boxed").kind else {
        panic!("expected a call");
    };
    assert_eq!(arguments.len(), 2);
    for argument in arguments {
        assert_eq!(argument.value.ty.to_string(), "dict<str, f64>");
    }
}

/// GEN-7b, GEN-17: a runtime entry can still be typed in each trial.
#[test]
fn written_braces_in_membership_trials() {
    accepted(
        r#"const fn same<T>(x: T, y: T) -> bool requires T in {i64, f64} =>
    {"a": x} == {"a": y}
const fn same_set<T>(x: T, y: T) -> bool requires T in {i64, str} =>
    {x,} == {y,}"#,
    );
}

/// GEN-8, GEN-5h: a candidate cannot widen a fixed dictionary value.
#[test]
fn written_braces_exclude_a_different_candidate() {
    let checked = module(
        r#"operator real_dict<T>(xs: dict<str, T>) -> i64
impl const fn real_dict(xs: dict<str, f64>) -> i64 => 1
const fn probe() -> i64 => real_dict<i64>({"a": 7})"#,
    );
    let codes: Vec<_> = checked.findings.iter().map(|found| &found.code).collect();
    assert_eq!(
        codes,
        ["operator/operator.no_candidate"],
        "{}",
        checked.report
    );
}

/// GEN-2, GEN-8: a prefix fixes T and leaves N to the list literal.
#[test]
fn a_written_element_leaves_the_public_size_to_the_argument() {
    let declarations = "operator sized<T, const N: i64>(xs: list<T, N>) -> i64
impl const fn sized(xs: list<f64, 2>) -> i64 => 1";
    let checked = accepted(&format!(
        "{declarations}
const fn plain() -> i64 => sized<f64>([1.0, 2.0])
const fn stated() -> i64 => sized<f64, 2>([1.0, 2.0])"
    ));
    for caller in ["plain", "stated"] {
        assert_eq!(selected(&checked, caller), ["sized(list<f64, 2>)"]);
    }
    let checked = module(&format!(
        "{declarations}
const fn longer() -> i64 => sized<f64>([1.0, 2.0, 3.0])"
    ));
    let codes: Vec<_> = checked.findings.iter().map(|found| &found.code).collect();
    assert_eq!(
        codes,
        ["operator/operator.no_candidate"],
        "{}",
        checked.report
    );
}

/// GEN-8, TYPE-10: the written element type types the literal beside its extent.
#[test]
fn a_written_element_still_allows_a_fixed_extent() {
    accepted(
        "operator sized<T, const N: i64>(xs: list<T, N>) -> i64
impl const fn sized(xs: list<f64, 2>) -> i64 => 1
const fn probe() -> i64 => sized<f64, 2>([1, 2])",
    );
}

/// GEN-5l, TYPE-10: taking the candidate's extent is exact at R5.
/// A widening on the other argument leaves opposite preferences.
#[test]
fn a_candidate_extent_beats_nullable_widening_for_a_list_literal() {
    let checked = accepted(
        "operator sized<L>(xs: L) -> i64
impl const fn sized<U>(xs: list<U, 2>) -> i64 => 1
impl const fn sized(xs: list<i64>?) -> i64 => 2
const fn probe() -> i64 => sized([1, 2])",
    );
    assert_eq!(selected(&checked, "probe"), ["sized(list<U, 2>)"]);

    let checked = module(
        "operator sized<L>(y: i64, xs: L) -> i64
impl const fn sized(y: any, xs: list<i64, 2>) -> i64 => 1
impl const fn sized(y: i64, xs: list<i64>?) -> i64 => 2
const fn probe() -> i64 => sized(1, [1, 2])",
    );
    let codes: Vec<_> = checked.findings.iter().map(|found| &found.code).collect();
    assert_eq!(codes, ["operator/operator.ambiguous"], "{}", checked.report);
}

/// GEN-5h, GEN-6b.4: a written generic types no literal of a parameter that
/// does not name it. The `any` takes the `i64` it is (R3).
#[test]
fn a_written_generic_types_no_literal_of_an_unrelated_parameter() {
    let checked = accepted(
        "operator tag<T>(flag: T, x: f64) -> i64
impl const fn tag(flag: bool, x: any) -> i64 => 1
impl const fn tag(flag: bool, x: f64) -> i64 => 2
const fn written() -> i64 => tag<bool>(true, 7)
const fn unwritten() -> i64 => tag(true, 7)",
    );
    assert_eq!(selected(&checked, "written"), ["tag(bool, any)"]);
    assert_eq!(selected(&checked, "unwritten"), ["tag(bool, any)"]);
}

/// GEN-5k: a conditional with an `f64?` or a `null` among its values is an
/// `f64?` beside a typed literal, as beside `7.0`, and is taken whole (R4).
#[test]
fn a_written_generic_keeps_a_conditional_nullable() {
    for seven in ["7", "7.0"] {
        let checked = accepted(&format!(
            "operator pick<T>(x: T) -> i64
impl const fn pick(x: f64?) -> i64 => 1
impl const fn pick(x: f64) -> i64 => 2
const fn nested(q: bool, r: bool, v: f64?) -> i64 =>
    pick<f64?>(if q {{ v }} else {{ if r {{ {seven} }} else {{ 2.0 }} }})
const fn null_branch(q: bool) -> i64 => pick<f64?>(if q {{ null }} else {{ {seven} }})
const fn mixed(q: bool, v: f64?) -> i64 => pick<f64?>(if q {{ v }} else {{ {seven} }})
const fn real(q: bool) -> i64 => pick<f64?>(if q {{ 1.0 }} else {{ {seven} }})"
        ));
        assert_eq!(selected(&checked, "nested"), ["pick(f64?)"], "{seven}");
        assert_eq!(selected(&checked, "null_branch"), ["pick(f64?)"], "{seven}");
        assert_eq!(selected(&checked, "mixed"), ["pick(f64?)"], "{seven}");
        assert_eq!(selected(&checked, "real"), ["pick(f64)"], "{seven}");
    }
}

/// EXPR-5, GEN-8c: a value after the operator's name has the type the
/// operator declares for it, in a list too, so R3 counts no literal there.
#[test]
fn a_value_after_the_operators_name_has_its_declared_type() {
    let checked = accepted(
        "enum Side { buy, sell }
operator score<const rate: f64>(x: bool) -> i64
impl const fn score<const rate: f64 = 1.0>(x: bool) -> i64 => 1
impl const fn score(x: any) -> i64 => 2
operator rates<const r: list<f64>>(x: bool) -> i64
impl const fn rates<const r: list<f64> = [1.0]>(x: bool) -> i64 => 1
impl const fn rates(x: any) -> i64 => 2
operator side<const s: Side>(x: bool) -> i64
impl const fn side<const s: Side = .buy>(x: bool) -> i64 => 1
impl const fn side(x: any) -> i64 => 2
operator typed<T, const v: T>{flag: bool = true}(x: bool) -> i64
impl const fn typed<T, const v: T>{flag: bool}(x: bool) -> i64 requires T == f64 => 1
impl const fn typed{flag: bool}(x: any) -> i64 => 2
operator sized<const N: i64, const Items: list<f64, N>>{flag: bool = true}(x: bool) -> i64
impl const fn sized<const N: i64, const Items: list<f64, N>>{flag: bool}(x: bool) -> i64 => 1
const fn whole() -> i64 => score<1>(true)
const fn real() -> i64 => score<1.0>(true)
const fn named_whole() -> i64 => score(true, rate: 1)
const fn named_real() -> i64 => score(true, rate: 1.0)
const fn negative() -> i64 => score<-1>(true)
const fn passed_on<const n: f64>() -> i64 => score<n>(true)
const fn listed() -> i64 => rates<[1, 2]>(true)
const fn member() -> i64 => side<.sell>(true)
const fn dependent() -> i64 => typed<f64, 2>(true)
const fn named_dependent() -> i64 => typed<f64>(true, v: 2)
const fn size_first() -> i64 => sized(true, N: 1, Items: [1])
const fn size_last() -> i64 => sized(true, Items: [1], N: 1)",
    );
    for function in [
        "whole",
        "real",
        "named_whole",
        "named_real",
        "negative",
        "passed_on",
    ] {
        assert_eq!(selected(&checked, function), ["score(bool)"], "{function}");
    }
    assert_eq!(selected(&checked, "listed"), ["rates(bool)"]);
    assert_eq!(selected(&checked, "member"), ["side(bool)"]);
    assert_eq!(selected(&checked, "dependent"), ["typed(bool, bool)"]);
    assert_eq!(selected(&checked, "named_dependent"), ["typed(bool, bool)"]);
    // GEN-6g: the public configuration default keeps the call's bindings.
    let expected_list = ConstantValue::List(vec![ConstantValue::Float(1.0)]);
    for (name, expected) in [
        ("named_dependent", ConstantValue::Float(2.0)),
        ("size_first", expected_list.clone()),
        ("size_last", expected_list),
    ] {
        assert_public_value(&checked, name, &expected);
    }
}

/// Checks the second public generic binding retained for configuration.
fn assert_public_value(checked: &Checked, name: &str, expected: &ConstantValue) {
    let call = returned(checked, name);
    let ExprKind::Call { callee, .. } = &call.kind else {
        panic!("expected an operator call");
    };
    let generics = match callee {
        Callee::Candidate {
            operator_generics, ..
        } => operator_generics,
        _ => panic!("expected a selected operator candidate"),
    };
    let Some(Argument::Constant(constant)) = generics.get(1) else {
        panic!("expected a generic constant");
    };
    assert_eq!(constant.value.same(expected), Some(true), "{name}");
}

/// The same with one candidate: an `f64` is no argument for the `i64` one, as
/// a typed `i64` is none for `pick<f64>` (#975).
#[test]
fn a_literal_a_written_generic_types_fits_no_integer_candidate() {
    for argument in ["7", "{ 7 }"] {
        let checked = module(&format!(
            "operator pick<T>(value: T) -> i64
impl const fn pick(value: i64) -> i64 => 1
const fn literal() -> i64 => pick<f64>({argument})"
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:4:30 operator/operator.no_candidate GEN-5"],
            "{argument}"
        );
    }
}

/// FN-4, GEN-5: an operand whose type only its place says is read as the
/// parameter it is given to, so a call of ordinary values alone takes the
/// value definition and one with a connection the temporal one (#666).
#[test]
fn a_pair_reads_an_operand_with_no_type_of_its_own_in_its_place() {
    let checked = accepted(
        "const fn doubled(value: i64) -> i64 => value * 2
fn doubled(value: i64) -> i64 => value * 3
const fn mixed(value: i64) -> i64 => value
fn mixed(value: f64) -> i64 => 7
const fn two(a: i64, b: i64) -> i64 => a + b
fn two(a: i64, b: i64) -> i64 => a * b
const fn same<T>(value: T) -> T => value
const fn one<T>(x: T) -> i64 => 2
fn one<T>(x: T) -> i64 => 3
const fn many(xs: ...i64) -> i64 => 2
fn many(xs: ...i64) -> i64 => 3
operator made<R>() -> R
impl const fn made() -> i64 => 21
impl const fn made() -> f64 => 2.5
operator live<R>(t: i64) -> R
impl fn live(t: i64) -> i64 => t
impl fn live(t: i64) -> f64 => 2.5
fn constant(t: i64) -> i64 => t + doubled(made())
fn named(t: i64) -> i64 => t + doubled(value: made())
fn nested(t: i64) -> i64 => t + doubled(doubled(made()))
fn through(t: i64) -> i64 => t + doubled(same(made()))
fn differing(t: i64) -> i64 => t + mixed(made())
fn explicit(t: i64) -> i64 => t + one<i64>(made())
fn packed(t: i64) -> i64 => t + many(made())
fn connection(t: i64) -> i64 => doubled(live(t))
fn beside(t: i64) -> i64 => two(made(), t)",
    );
    for function in ["constant", "named", "through"] {
        assert_eq!(roles(&checked, function, "doubled"), [Role::Value]);
    }
    assert_eq!(roles(&checked, "nested", "doubled"), [Role::Value; 2]);
    assert_eq!(roles(&checked, "differing", "mixed"), [Role::Value]);
    assert_eq!(roles(&checked, "explicit", "one"), [Role::Value]);
    assert_eq!(roles(&checked, "packed", "many"), [Role::Value]);
    assert_eq!(roles(&checked, "connection", "doubled"), [Role::Temporal]);
    assert_eq!(roles(&checked, "beside", "two"), [Role::Temporal]);
}

/// EXPR-5, GEN-5h, GEN-8: fixing i64 rules out the floating-point
/// reading of a literal, including one in a block or a conditional.
#[test]
fn a_literal_fixed_to_i64_fits_no_float_candidate() {
    for argument in ["7", "{ 7 }", "if q { 7 } else { 8 }"] {
        let checked = module(&format!(
            "operator real<T>(x: T) -> i64
impl const fn real(x: f64) -> i64 => 1
const fn rejected(q: bool) -> i64 => real<i64>({argument})"
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:4:38 operator/operator.no_candidate GEN-5"],
            "{argument}"
        );
    }
}

/// EXPR-5, GEN-8: a written type also fixes a homogeneous pack element.
#[test]
fn a_packed_literal_fixed_to_i64_fits_no_float_candidate() {
    let checked = module(
        "operator real<T>(xs: ...T) -> i64
impl const fn real(xs: ...f64) -> i64 => 1
const fn rejected(q: bool) -> i64 => real<i64>(7)",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:38 operator/operator.no_candidate GEN-5"]
    );
}

/// FN-8, GEN-2b, GEN-8: forwarded elements must fit the written public pack type.
#[test]
fn a_forwarded_float_fits_no_public_integer_pack() {
    let checked = module(
        "operator real<T>(xs: ...T) -> i64
impl const fn real(xs: ...f64) -> i64 => 1
const fn relay(xs: ...f64) -> i64 => real<i64>(...xs)
const fn rejected() -> i64 => relay(2.0)",
    );
    let summary = checked.summary();
    let mismatched = summary
        .iter()
        .any(|line| line.contains("operator/operator.no_candidate"));
    assert!(mismatched, "{summary:?}");
}

/// GEN-2b.5, GEN-5: a typed input that disagrees with a written
/// generic rules out the operator's candidates.
#[test]
fn an_input_that_disagrees_with_a_written_generic_rules_out_the_operator() {
    let checked = module(
        "operator g<T>(a: T, b: T) -> T
impl const fn g<T>(a: T, b: T) -> T => a
const fn accepts_literals() -> f64 => g<f64>(1, 2)
const fn invalid(n: i64) -> f64 => g<f64>(n, 2)",
    );
    let codes: Vec<_> = checked
        .judging()
        .map(|finding| finding.code.as_str())
        .collect();
    assert_eq!(
        codes,
        ["operator/operator.no_candidate"],
        "{}",
        checked.report,
    );
}

/// ERR-9, GEN-2b: an error inside a block operand belongs to the block.
#[test]
fn a_written_generic_keeps_an_error_in_an_operand_block() {
    let checked = module(
        "operator take_value<T>(x: T) -> T
impl const fn take_value<T>(x: T) -> T => x
const fn rejected() -> f64 => take_value<f64>({
    let item: i64 = \"wrong\"
    2
})",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:21 type/type.mismatch EXPR-5"],
        "{}",
        checked.report,
    );
}

/// ERR-9: a contextual type can reject a nested call's input without
/// making that diagnostic an input fit error of the enclosing operator.
#[test]
fn a_written_generic_keeps_an_error_in_a_contextual_inner_call() {
    let checked = module(
        "operator take_value<T>(x: T) -> T
impl const fn take_value<T>(x: T) -> T => x
const fn keep_input<T>(x: T) -> T => x
const fn rejected(n: i64) -> tuple<f64, bool> => take_value<tuple<f64, bool>>((keep_input(n), true))",
    );
    let [finding] = checked.findings.as_slice() else {
        panic!("{}", checked.report);
    };
    assert_eq!(finding.code, "type/type.mismatch", "{}", checked.report);
    assert_eq!(finding.primary, "n", "{}", checked.report);
}

/// ERR-9, GEN-8: recovery preserves each contextual payload error once.
#[test]
fn written_result_tags_report_each_inner_call_error_once() {
    let checked = module(
        "operator take_value<T>(x: T) -> T
impl const fn take_value<T>(x: T) -> T => x
const fn keep_input<T>(x: T) -> T => x
const fn success(n: i64) -> result<f64, str> =>
    take_value<result<f64, str>>(ok(keep_input(n)))
const fn failure(m: i64) -> result<bool, f64> =>
    take_value<result<bool, f64>>(err(keep_input(m)))",
    );
    let diagnostics: Vec<_> = checked
        .findings
        .iter()
        .map(|finding| (finding.primary.as_str(), finding.code.as_str()))
        .collect();
    assert_eq!(
        diagnostics,
        [("n", "type/type.mismatch"), ("m", "type/type.mismatch")],
        "{}",
        checked.report
    );
}

/// GEN-2b, TYPE-10: a list count fixed by a written operator input
/// pattern is checked as part of fitting that input.
#[test]
fn a_written_operator_input_rejects_a_nested_list_of_the_wrong_size() {
    let checked = module(
        "operator two_items<T>(x: tuple<list<T, 2>, bool>) -> i64
impl const fn two_items<T>(x: tuple<list<T, 2>, bool>) -> i64 => 1
const fn fits() -> i64 => two_items<i64>(([1, 2], true))
const fn rejects() -> i64 => two_items<i64>(([1], true))",
    );
    let [finding] = checked.findings.as_slice() else {
        panic!("{}", checked.report);
    };
    assert_eq!(
        finding.code, "operator/operator.no_candidate",
        "{}",
        checked.report
    );
    assert_eq!(finding.primary, "two_items", "{}", checked.report);
}

/// GEN-2b.5, GEN-8: a written input type checks collection entries
/// uniformly in both literal spellings, including inside tuples.
#[test]
fn written_operator_input_checks_braced_and_bracketed_collections() {
    let checked = module(
        "operator take_dict<T>(x: dict<str, list<T>>) -> i64
impl const fn take_dict<T>(x: dict<str, list<T>>) -> i64 => 1
operator take_set<T>(x: set<T>) -> i64
impl const fn take_set<T>(x: set<T>) -> i64 => 1
operator take_tuple_dict<T>(x: tuple<dict<str, list<T>>, bool>) -> i64
impl const fn take_tuple_dict<T>(x: tuple<dict<str, list<T>>, bool>) -> i64 => 1
operator take_tuple_set<T>(x: tuple<set<T>, bool>) -> i64
impl const fn take_tuple_set<T>(x: tuple<set<T>, bool>) -> i64 => 1
const fn dict_braces(row: list<str, 2>) -> i64 => take_dict<i64>({\"row\": row})
const fn dict_brackets(row: list<str, 2>) -> i64 => take_dict<i64>([\"row\": row])
const fn set_braces(row: str) -> i64 => take_set<i64>({row})
const fn set_brackets(row: str) -> i64 => take_set<i64>([row])
const fn tuple_dict_braces(row: list<str, 2>) -> i64 => take_tuple_dict<i64>(({\"row\": row}, true))
const fn tuple_dict_brackets(row: list<str, 2>) -> i64 => take_tuple_dict<i64>(([\"row\": row], true))
const fn tuple_set_braces(row: str) -> i64 => take_tuple_set<i64>(({row}, true))
const fn tuple_set_brackets(row: str) -> i64 => take_tuple_set<i64>(([row], true))",
    );
    let diagnostics: Vec<_> = checked
        .findings
        .iter()
        .map(|finding| (finding.primary.as_str(), finding.code.as_str()))
        .collect();
    assert_eq!(
        diagnostics,
        [
            ("take_dict", "operator/operator.no_candidate"),
            ("take_dict", "operator/operator.no_candidate"),
            ("take_set", "operator/operator.no_candidate"),
            ("take_set", "operator/operator.no_candidate"),
            ("take_tuple_dict", "operator/operator.no_candidate"),
            ("take_tuple_dict", "operator/operator.no_candidate"),
            ("take_tuple_set", "operator/operator.no_candidate"),
            ("take_tuple_set", "operator/operator.no_candidate"),
        ],
        "{}",
        checked.report,
    );
}

/// GEN-2b, GEN-7, GEN-8, ERR-9: recovering a rejected collection must
/// not repeat the call's mismatch at the entry, including in a pack.
#[test]
fn written_collection_mismatch_is_reported_once_in_generic_bodies_and_packs() {
    for pack in ["", "..."] {
        for literal in [r#"{"row": row}"#, r#"["row": row]"#] {
            let source = format!(
                r#"operator take_dict<U>(xs: {pack}dict<str, list<U>>) -> i64
impl const fn take_dict<U>(xs: {pack}dict<str, list<U>>) -> i64 => 1
const fn direct(row: list<str, 2>) -> i64 => take_dict<i64>({literal})
const fn generic<T>(row: list<str, 2>) -> i64
requires T in {{i64, f64}}
=> take_dict<T>({literal})"#
            );
            let checked = module(&source);
            let [direct, generic] = checked.findings.as_slice() else {
                panic!("{source}\n{}", checked.report);
            };
            for (finding, line) in [(direct, "m.hgl:4:"), (generic, "m.hgl:7:")] {
                assert!(finding.at.starts_with(line), "{source}\n{}", checked.report);
                assert_eq!(finding.primary, "take_dict", "{source}\n{}", checked.report);
                assert_eq!(
                    finding.code, "operator/operator.no_candidate",
                    "{source}\n{}",
                    checked.report
                );
            }
        }
    }
}

/// GEN-5k, GEN-8, EXPR-5: a nullable parameter formed from a written
/// payload type gives both the literal and the null branch their place.
#[test]
fn a_written_payload_types_a_literal_beside_null() {
    let checked = accepted(
        "operator which<T>(x: T?) -> i64
impl const fn which(x: i64?) -> i64 => 1
impl const fn which(x: f64?) -> i64 => 2
const fn chosen(q: bool) -> i64 => which<f64>(if q { 7 } else { null })",
    );
    assert_eq!(selected(&checked, "chosen"), ["which(f64?)"]);
}

/// The operator and the candidate of the listed-result tests: O is one of
/// two types that what the call writes says.
const TURNED: &str = concat!(
    "operator turned<T, V, O>(value: V) -> O requires O in {T, result<T, error>}\n",
    "impl fn turned<X>(value: X) -> X => value\n",
);

/// A reader of a window built by core's `convert` (OPS-17).
const WINDOWED: &str =
    "const fn mean(prices: list<f64>) -> f64 => (prices[0] + prices[1] + prices[2]) / 3.0\n";

/// The codes of the errors of `function`, checked beside `declarations` alone.
fn codes(declarations: &str, function: &str) -> Vec<String> {
    let checked = module(&format!("{declarations}{function}"));
    (checked.judging())
        .map(|finding| finding.code.to_string())
        .collect()
}

/// GEN-5c, GEN-2b, GEN-8: with no typed place, a result the operator lists
/// says the generic parameters that the arguments leave open.
#[test]
fn a_listed_result_binds_a_generic_candidate_in_an_untyped_binding() {
    let checked = accepted(&format!(
        "{WINDOWED}{}",
        concat!(
            "fn bound(price: f64) -> f64 {\n",
            "    let window = convert<rolling_window<f64, 3>>(price)\n",
            "    return mean(window)\n",
            "}\n",
            "fn aged(price: f64) -> i64 {\n",
            "    let window = convert<rolling_window<f64, 5m, 0s>>(price)\n",
            "    return len(window)\n",
            "}\n",
            "fn placed(price: f64) -> rolling_window<f64, 3> => ",
            "convert<rolling_window<f64, 3>>(price)\n",
        )
    ));
    assert_eq!(
        locals(&checked, "bound"),
        ["price: f64", "window: rolling_window<f64, 3>"]
    );
    assert_eq!(
        locals(&checked, "aged"),
        ["price: f64", "window: rolling_window<f64, 5m, 0s>"]
    );
}

/// GEN-5c: a place of another size, and an argument of another type, admit
/// no candidate, in a typed place and in an untyped binding.
#[test]
fn a_listed_result_admits_no_other_size_or_type() {
    for function in [
        "fn other_size(price: f64) -> rolling_window<f64, 5> => convert<rolling_window<f64, 3>>(price)\n",
        "fn other_type(count: i64) -> rolling_window<f64, 3> => convert<rolling_window<f64, 3>>(count)\n",
        "fn other_bound(count: i64) -> i64 {\n    let window = convert<rolling_window<f64, 3>>(count)\n    return len(window)\n}\n",
    ] {
        assert_eq!(
            codes(WINDOWED, function),
            ["operator/operator.no_candidate"],
            "{function}"
        );
    }
}

/// GEN-5c: the argument can say that the result is the second listed one,
/// of an `i64` and of an enum, of a temporal and of a value candidate,
/// bound or in its place.
#[test]
fn an_argument_keeps_the_second_listed_result() {
    for (declaration, ty) in [("", "i64"), ("enum Grade { low, high }\n", "Grade")] {
        for phase in ["", "const "] {
            let candidate = TURNED.replace("impl fn", &format!("impl {phase}fn"));
            let checked = accepted(&format!(
                "{candidate}{declaration}\
                 fn second(outcome: result<{ty}, error>) -> result<{ty}, error> {{\n\
                 \x20   let kept = turned<{ty}>(outcome)\n    return kept\n}}\n\
                 fn direct(outcome: result<{ty}, error>) -> result<{ty}, error> => \
                 turned<{ty}>(outcome)\n\
                 fn first(given: {ty}) -> {ty} {{\n\
                 \x20   let kept = turned<{ty}>(given)\n    return kept\n}}\n"
            ));
            assert_eq!(
                locals(&checked, "second"),
                [
                    format!("outcome: result<{ty}, error>"),
                    format!("kept: result<{ty}, error>")
                ]
            );
            assert_eq!(
                locals(&checked, "first"),
                [format!("given: {ty}"), format!("kept: {ty}")]
            );
        }
    }
}

/// GEN-5c, condition 5: a result that is a type parameter alone is what the
/// arguments make it, an `i64` or the struct that inherits, and neither is
/// a type listed for what the call writes.
#[test]
fn arguments_decide_a_bare_result_before_the_listed_types() {
    let declarations = format!(
        "{}{}",
        TURNED.replace("impl fn", "impl const fn"),
        "abstract struct Shape { name: str }\nstruct Round : Shape { radius: f64 }\n",
    );
    for function in [
        "const fn literal() -> bool {\n    let kept = turned<f64>(1)\n    return true\n}\n",
        "const fn widened(round: Round) -> bool {\n    let kept = turned<Shape>(round)\n    return true\n}\n",
    ] {
        assert_eq!(
            codes(&declarations, function),
            ["operator/operator.no_candidate"],
            "{function}"
        );
    }
}

/// GEN-2b, condition 2: where an argument names the result's parameter, a
/// place says what the argument is taken as: an `f64`, the parent struct,
/// or a `result` of what `ok` holds.
#[test]
fn a_place_says_what_the_argument_of_a_bare_result_is_taken_as() {
    accepted(&format!(
        "{}{}",
        TURNED.replace("impl fn", "impl const fn"),
        concat!(
            "abstract struct Shape { name: str }\n",
            "struct Round : Shape { radius: f64 }\n",
            "const fn literal() -> f64 => turned<f64>(1)\n",
            "const fn widened(round: Round) -> Shape => turned<Shape>(round)\n",
            "const fn held() -> result<i64, error> => turned<i64>(ok(3))\n",
        )
    ));
}

/// GEN-5c, condition 5: a place chooses no later listed type: the result is
/// the first, by its own structure or where no argument names it, and the
/// place is checked against that.
#[test]
fn a_place_chooses_no_later_listed_result() {
    for (listed, candidate) in [
        (
            "{T, list<T>}",
            "native const fn blank_of<E>(text: str) -> E\n\
             impl const fn read<E>(text: str) -> E => blank_of<E>(text)\n",
        ),
        (
            "{list<T>, list<list<T>>}",
            "impl const fn read<X>(text: str) -> list<X> => []\n",
        ),
    ] {
        let declarations =
            format!("operator read<T, O>(text: str) -> O requires O in {listed}\n{candidate}");
        let (first, later) = if listed.starts_with("{T") {
            ("i64", "list<i64>")
        } else {
            ("list<i64>", "list<list<i64>>")
        };
        accepted(&format!(
            "{declarations}const fn placed(text: str) -> {first} => read<i64>(text)\n"
        ));
        let function = format!("const fn placed(text: str) -> {later} => read<i64>(text)\n");
        assert_eq!(
            codes(&declarations, &function),
            ["operator/operator.no_candidate"],
            "{listed}"
        );
    }
}

/// GEN-5c, condition 5, GEN-6g: a parameter that names the result says
/// nothing where the call leaves it out, or gives a `null`, so the
/// place chooses no later listed type there either.
#[test]
fn an_argument_that_says_nothing_lets_no_place_choose() {
    let declarations = concat!(
        "operator read<T, V, O>(text: str, hint: V?) -> O requires O in {T, list<T>}\n",
        "native const fn blank_of<E>(text: str) -> E\n",
        "impl const fn read<E>(text: str, hint: E?) -> E => blank_of<E>(text)\n",
    );
    for call in ["read<i64>(text)", "read<i64>(text, null)"] {
        accepted(&format!(
            "{declarations}const fn placed(text: str) -> i64 => {call}\n"
        ));
        let later = format!("const fn placed(text: str) -> list<i64> => {call}\n");
        assert_eq!(
            codes(declarations, &later),
            ["operator/operator.no_candidate"],
            "{call}"
        );
    }
    let given = "const fn placed(text: str) -> list<i64> => read<i64>(text, [1])\n";
    accepted(&format!("{declarations}{given}"));
}

/// GEN-5c, conditions 5 and 6: a value function takes the window of such a
/// call as it takes one that is kept, and says no other size of it.
#[test]
fn a_value_function_takes_the_window_a_call_writes() {
    accepted(&format!(
        "{WINDOWED}fn averaged(price: f64) -> f64 => mean(convert<rolling_window<f64, 3>>(price))\n"
    ));
    let function =
        "fn averaged(price: str) -> f64 => mean(convert<rolling_window<str, 3>>(price))\n";
    assert_ne!(codes(WINDOWED, function), Vec::<String>::new());
}

/// GEN-5c, condition 5: a listed result also says sizes alone, of a
/// candidate whose window holds an `f64`.
#[test]
fn a_listed_result_says_the_sizes_of_a_fixed_element_window() {
    let checked = accepted(concat!(
        "operator collect_as<T, V, O>(value: V) -> O requires O in {T, result<T, error>}\n",
        "impl fn collect_as<Max, Min>(value: f64) -> rolling_window<f64, Max, Min> {\n",
        "    when { return value }\n",
        "}\n",
        "fn bound(price: f64) -> i64 {\n",
        "    let window = collect_as<rolling_window<f64, 3>>(price)\n",
        "    return len(window)\n",
        "}\n",
    ));
    assert_eq!(
        locals(&checked, "bound"),
        ["price: f64", "window: rolling_window<f64, 3>"]
    );
}

/// An operator whose result only what the call writes says.
const READ: &str = "operator read<T, O>(text: str) -> O requires O in {T, result<T, error>}\n";

/// GEN-5c, condition 5: a result with a structure of its own is matched with
/// the listed types in order, and the first that it can be, that type
/// itself, binds its parameters: `result<X, error>` is no `i64?`, so X is
/// `i64?` and not `i64`.
#[test]
fn a_structured_result_is_the_first_listed_type_it_can_be() {
    for (candidate, written, place, held) in [
        ("list<X> => []", "list<i64>", "list<i64>", "list<i64>"),
        (
            "result<X, error> => err(error(message: text))",
            "i64",
            "result<i64, error>",
            "result<i64, error>",
        ),
        (
            "result<X, error> => err(error(message: text))",
            "i64?",
            "result<i64?, error>",
            "result<i64?, error>",
        ),
    ] {
        let checked = accepted(&format!(
            "{READ}impl const fn read<X>(text: str) -> {candidate}\n\
             const fn bound(text: str) -> bool {{\n    let kept = read<{written}>(text)\n    return true\n}}\n\
             const fn placed(text: str) -> {place} => read<{written}>(text)\n"
        ));
        assert_eq!(
            locals(&checked, "bound"),
            ["text: str".to_string(), format!("kept: {held}")]
        );
    }
}

/// GEN-5c, condition 5: where the arguments say nothing of a result that is
/// a parameter alone, it is the first listed type with which the
/// candidate's `requires` holds. A nullable place takes it too.
#[test]
fn an_open_bare_result_is_the_first_listed_type_its_candidate_admits() {
    for (requires, held) in [
        ("", "i64"),
        (" requires E in {i64, str}", "i64"),
        (" requires E == result<i64, error>", "result<i64, error>"),
        (
            " requires E == result<i64, error> || E == result<str, error>",
            "result<i64, error>",
        ),
        (
            " requires E in {result<i64, error>, result<str, error>}",
            "result<i64, error>",
        ),
    ] {
        let checked = accepted(&format!(
            "{READ}native const fn blank_of<E>(text: str) -> E\n\
             impl const fn read<E>(text: str) -> E{requires} => blank_of<E>(text)\n\
             const fn bound(text: str) -> bool {{\n    let kept = read<i64>(text)\n    return true\n}}\n"
        ));
        assert_eq!(
            locals(&checked, "bound"),
            ["text: str".to_string(), format!("kept: {held}")],
            "{requires}"
        );
    }
    accepted(&format!(
        "{READ}native const fn blank_of<E>(text: str) -> E\n\
         impl const fn read<E>(text: str) -> E => blank_of<E>(text)\n\
         const fn placed(text: str) -> i64? => read<i64>(text)\n"
    ));
}

/// GEN-5c, condition 5, GEN-6: whether a candidate's `requires` holds with a
/// listed type is told with the options of the call, one left out included.
/// Where it holds with the first, a place chooses no later one.
#[test]
fn a_calls_options_say_which_listed_type_a_candidate_admits() {
    for guard in ["strict", "strict || E == list<i64>"] {
        for default in ["", " = true"] {
            let declarations = format!(
                "operator read<T, O, const strict: bool{default}>(text: str) -> O \
                 requires O in {{T, list<T>}}\n\
                 native const fn blank_of<E>(text: str) -> E\n\
                 impl const fn read<E, const strict: bool{default}>(text: str) -> E \
                 requires {guard} => blank_of<E>(text)\n"
            );
            let call = if default.is_empty() {
                "read<i64>(text, strict: true)"
            } else {
                "read<i64>(text)"
            };
            let bound = |place: &str, call: &str| {
                codes(
                    &declarations,
                    &format!("const fn bound(text: str) -> {place} => {call}\n"),
                )
            };
            assert_eq!(bound("i64", call), Vec::<String>::new(), "{guard}{default}");
            assert_eq!(
                bound("list<i64>", call),
                ["operator/operator.no_candidate"],
                "{guard}{default}"
            );
            // The option is false: only the last guard admits a later type.
            let refused = bound("list<i64>", "read<i64>(text, strict: false)");
            assert_eq!(refused.is_empty(), guard.contains("||"), "{refused:?}");
        }
    }
}

/// GEN-5c, condition 5, GEN-18: so is a law that the `requires` asks of a
/// function the call gives.
#[test]
fn a_calls_function_says_which_listed_type_a_candidate_admits() {
    let declarations = |guard: &str| {
        format!(
            "operator read<T, O>(f: const fn(i64, i64) -> i64) -> O requires O in {{T, list<T>}}\n\
             native const fn blank_of<E>() -> E\n\
             impl const fn read<E>(f: const fn(i64, i64) -> i64) -> E \
             requires {guard} => blank_of<E>()\n"
        )
    };
    for (guard, function, first, later) in [
        ("associative(f)", "add_", true, false),
        ("associative(f)", "sub_", false, false),
        ("associative(f) || E == list<i64>", "add_", true, false),
        ("associative(f) || E == list<i64>", "sub_", false, true),
    ] {
        for (place, admits) in [("i64", first), ("list<i64>", later)] {
            let call = format!("const fn bound() -> {place} => read<i64>({function})\n");
            let expected: &[&str] = if admits {
                &[]
            } else {
                &["operator/operator.no_candidate"]
            };
            assert_eq!(
                codes(&declarations(guard), &call),
                expected,
                "{guard}, {function}, {place}"
            );
        }
    }
}

/// GEN-5c, condition 5: a candidate's own equality still says the result
/// from what its arguments decide.
#[test]
fn a_candidates_equality_says_its_listed_result() {
    let checked = accepted(concat!(
        "operator made<T, V, O>(value: V) -> O requires O in {T, result<T, error>}\n",
        "native const fn made_of<V, E>(value: V) -> E\n",
        "impl const fn made<V, E>(value: V) -> E requires E == result<V, error> => ",
        "made_of<V, E>(value)\n",
        "const fn bound(count: i64) -> bool {\n",
        "    let kept = made<i64>(count)\n",
        "    return is_ok(kept)\n",
        "}\n",
    ));
    assert_eq!(
        locals(&checked, "bound"),
        ["count: i64", "kept: result<i64, error>"]
    );
}

/// GEN-5c, condition 5: a list of types that the call does not write asks
/// for none of them, and what the call leaves open stays so.
#[test]
fn a_listed_type_the_call_does_not_write_binds_no_result() {
    let declarations = concat!(
        "operator pick<O>(text: str) -> O requires O in {i64, f64}\n",
        "native const fn blank_of<E>(text: str) -> E\n",
        "impl const fn pick<E>(text: str) -> E => blank_of<E>(text)\n",
    );
    let function =
        "const fn bound(text: str) -> bool {\n    let kept = pick(text)\n    return true\n}\n";
    assert_ne!(codes(declarations, function), Vec::<String>::new());
}

/// GEN-1a, TYPE-9, TYPE-11 to TYPE-14: a window in an ordinary position
/// makes the alternative no type. The window alone is still a result.
#[test]
fn a_window_in_an_ordinary_position_rules_out_a_listed_type() {
    for listed in [
        "T?",
        "list<T?>",
        "set<T>",
        "dict<T, str>",
        "atomic<T>",
        "rolling_window<T, 3>",
        "result<T, error>",
        "result<i64, T>",
        "list<result<T, error>>",
        "result<result<i64, T>, error>",
    ] {
        let checked = accepted(&format!(
            "operator read<T, O>(price: f64) -> O requires O in {{{listed}, T}}\n\
             native fn make_selected_window<E>(price: f64) -> E\n\
             impl fn read<E>(price: f64) -> E => make_selected_window<E>(price)\n\
             fn bound(price: f64) -> i64 {{\n\
             \x20   let kept = read<rolling_window<f64, 3>>(price)\n    return len(kept)\n}}\n"
        ));
        assert_eq!(
            locals(&checked, "bound"),
            ["price: f64", "kept: rolling_window<f64, 3>"],
            "{listed}"
        );
    }
}

/// GEN-5c, ERR-15: a conversion that can fail gives its `result`, in a
/// candidate of any operator that lists it.
#[test]
fn a_listed_fallible_result_stays_a_result() {
    let checked = accepted(concat!(
        "operator turned<T, V, O>(value: V) -> O requires O in {T, result<T, error>}\n",
        "impl const fn turned<X, const size: i64>(value: X) -> result<list<X, size>, error> ",
        "=> ok([for i in 0..<size: value])\n",
        "const fn tried(count: i64) -> bool {\n",
        "    let kept = turned<list<i64, 3>>(count)\n",
        "    return is_ok(kept)\n",
        "}\n",
    ));
    assert_eq!(
        locals(&checked, "tried"),
        ["count: i64", "kept: result<list<i64, 3>, error>"]
    );
}

/// GEN-5c: the candidate's module is not asked: one of an imported module
/// is bound as one of the caller's is.
#[test]
fn a_listed_result_binds_a_candidate_of_another_module() {
    let checked = check(&[
        (
            "windows.hgl",
            concat!(
                "module windows\n",
                "export operator collect_as<T, V, O>(value: V) -> O requires O in {T, result<T, error>}\n",
                "impl fn collect_as<T, Max, Min>(value: T) -> rolling_window<T, Max, Min> {\n",
                "    when { return value }\n",
                "}\n",
            ),
        ),
        (
            "m.hgl",
            concat!(
                "module m\n",
                "use windows::{collect_as}\n",
                "fn bound(price: f64) -> i64 {\n",
                "    let window = collect_as<rolling_window<f64, 3>>(price)\n",
                "    return len(window)\n",
                "}\n",
            ),
        ),
    ]);
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        locals(&checked, "bound"),
        ["price: f64", "window: rolling_window<f64, 3>"]
    );
}

/// GEN-5c.5, GEN-7: membership trials and instances need both window sizes.
#[test]
fn a_generic_call_keeps_its_written_window() {
    for condition in ["", " requires T in {f64, i64}"] {
        accepted(&format!(
            "{WINDOWED}fn counted<T>(price: T) -> i64{condition} {{\n\
             \x20   let window = convert<rolling_window<T, 3>>(price)\n\
             \x20   return len(window)\n}}\n\
             fn count(price: f64) -> i64 => counted(price)\n"
        ));
    }
}

/// GEN-1a, TYPE-12, TYPE-13: a struct's fields count even without arguments.
#[test]
fn a_struct_with_a_window_cannot_be_a_result_payload() {
    let checked = accepted(concat!(
        "struct Recent { prices: rolling_window<f64, 3> }\n",
        "operator read<T, O>(price: f64) -> O requires O in {result<T, error>, T}\n",
        "native fn make_selected_window<E>(price: f64) -> E\n",
        "impl fn read<E>(price: f64) -> E => make_selected_window<E>(price)\n",
        "fn bound(price: f64) -> i64 {\n",
        "    let kept = read<Recent>(price)\n    return 0\n}\n",
    ));
    assert_eq!(locals(&checked, "bound"), ["price: f64", "kept: Recent"]);
}

/// GEN-12b.2: sharing alone decides only when all fixed parts agree.
#[test]
fn different_fixed_arguments_prevent_a_sharing_preference() {
    let call = "const fn calls() -> str => p(\"a\", \"b\", null, null)\n";
    for (one, two) in [("Sc<1>", "Sc<2>"), ("list<i64, 1>", "list<i64, 2>")] {
        let declarations = format!(
            "struct Sc<const k: i64> {{ v: f64 }}\n\
             operator p<A, B, C, D>(a: A, b: B, c: C, d: D) -> str\n\
             impl const fn p<T>(a: T, b: T, c: {one}?, d: {two}?) -> str => \"shared\"\n\
             impl const fn p<A, B>(a: A, b: B, c: {two}?, d: {one}?) -> str => \"independent\"\n"
        );
        module(&format!("{declarations}{call}")).assert_ambiguous(1);
    }
}

/// GEN-5h.4, GEN-5l.2: integer division already gives an f64.
#[test]
fn a_float_result_does_not_make_its_operands_float_literals() {
    let declarations = concat!(
        "operator label<T>(v: T) -> i64\n",
        "impl const fn label(v: tuple<f64?, f64>) -> i64 => 1\n",
        "impl const fn label(v: tuple<any, f64>) -> i64 => 2\n",
    );
    for entry in ["1 / 2", "0.5"] {
        let call = format!("const fn call() -> i64 => label(({entry}, 1))\n");
        assert_eq!(codes(declarations, &call), ["operator/operator.ambiguous"]);
    }
}

/// ERR-9, GEN-7, TYPE-1: selection and literal fitting see the same bad key.
#[test]
fn a_symbol_in_a_generic_graph_reports_its_unstable_key_once() {
    for (candidate, expression) in [
        ("add_<V>(a: set<V>, b: i64)", "{1, chosen} + 1"),
        ("neg_<V>(a: set<V>)", "-{1, chosen}"),
    ] {
        for (entry, expected) in [("2", &[][..]), ("1.5", &["type/key.unstable"][..])] {
            let checked = module(&format!(
                "operator predicate<T>(input: T) -> bool\n\
                 impl const fn predicate<T>(input: T) -> bool => true\n\
                 impl fn predicate(input: i64) -> bool {{ when {{ return input > 0 }} }}\n\
                 impl const fn {candidate} -> bool => true\n\
                 fn wrapper<T>(const input: T) -> bool {{\n\
                 \x20   let chosen = if predicate(input) {{ {entry} }}\n\
                 \x20   return {expression}\n}}\n\
                 fn run_it() -> bool => wrapper(1)\n"
            ));
            let codes: Vec<_> = checked.judging().map(|f| f.code.as_str()).collect();
            assert_eq!(codes, expected, "{expression}: {}", checked.report);
        }
    }
}

/// GEN-41, GEN-12b.2: two unrelated parents differ even when both admit
/// the same child and neither outranks the other.
#[test]
fn different_parents_prevent_a_sharing_preference() {
    let declarations = concat!(
        "abstract struct Left {}\nabstract struct Right {}\n",
        "struct Both : Left, Right {}\n",
        "operator side<A, B, C>(a: A, b: B, c: C) -> str\n",
        "impl const fn side<T>(a: T, b: T, c: Left) -> str => \"left\"\n",
        "impl const fn side<A, B>(a: A, b: B, c: Right) -> str => \"right\"\n",
    );
    let call = "const fn pick(c: Both) -> str => side(1, 1, c)\n";
    assert_eq!(codes(declarations, call), ["operator/operator.ambiguous"]);
}

/// GEN-3, GEN-5c.5, GEN-7: each instance intersects the two lists with
/// its own U. Neither concrete list equals list<U> at the declaration.
#[test]
fn listed_results_intersect_after_binding_the_callers_type() {
    accepted(concat!(
        "operator read<T, O>(x: T) -> O requires O in {list<T>, str} && ",
        "O in {list<i64>, list<f64>}\n",
        "impl const fn read<X>(x: X) -> list<X> => [x]\n",
        "const fn count<U>(x: U) -> i64 requires U in {i64, f64} {\n",
        "    let kept = read<U>(x)\n    return 0\n}\n",
        "const fn ints() -> i64 => count(1)\n",
        "const fn floats() -> i64 => count(1.5)\n",
    ));
}

/// GEN-7: the two sets alone can carry the dependency on U.
#[test]
fn a_listed_result_can_be_the_calls_only_generic_dependency() {
    accepted(concat!(
        "operator empty<T, O>(x: str) -> O requires O in {list<T>, str} && ",
        "O in {list<i64>, list<f64>}\n",
        "impl const fn empty<X>(x: str) -> list<X> => []\n",
        "const fn wrapper<U>(x: U) -> bool requires U in {i64, f64} {\n",
        "    let kept = empty<U>(\"label\")\n    return true\n}\n",
        "const fn used() -> bool => wrapper(1)\n",
    ));
}

/// GEN-1a.3, TYPE-12 to TYPE-14: a field can hold a window directly,
/// including as an optional field, but a result payload cannot.
#[test]
fn listed_structs_check_the_positions_of_substituted_fields() {
    let window = "rolling_window<f64, 3>";
    let atomic = "atomic<list<i64>>";
    for (field, argument, expected) in [
        ("result<V, error>", window, window),
        ("V", window, "Boxed<rolling_window<f64, 3>>"),
        ("V?", window, "Boxed<rolling_window<f64, 3>>"),
        ("atomic<V>", atomic, atomic),
        ("atomic<V>", "list<i64>", "Boxed<list<i64>>"),
    ] {
        let checked = accepted(&format!(
            "struct Boxed<V> {{ item: {field} }}\n\
             operator read<T, O>(price: f64) -> O requires O in {{Boxed<T>, T}}\n\
             native fn make_selected_window<E>(price: f64) -> E\n\
             impl fn read<E>(price: f64) -> E => make_selected_window<E>(price)\n\
             fn bound(price: f64) -> i64 {{\n\
             \x20   let kept = read<{argument}>(price)\n    return 0\n}}\n"
        ));
        assert_eq!(locals(&checked, "bound")[1], format!("kept: {expected}"));
    }
}

/// ERR-9, GEN-7: reporting one parameter's key must leave the other
/// operand's independent key fault visible.
#[test]
fn a_graph_symbol_reports_both_invalid_operands() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "impl const fn add_<A, B>(a: set<A>, b: set<B>) -> bool => true\n",
        "fn wrapper<T>(const input: T) -> bool {\n",
        "    let real = if predicate(input) { 1.5 }\n",
        "    let number = if predicate(input) { 2 }\n",
        "    return {1, real} + {1, number, null}\n}\n",
        "fn run_it() -> bool => wrapper(1)\n",
    ));
    let mut codes: Vec<_> = checked.judging().map(|f| f.code.as_str()).collect();
    codes.sort_unstable();
    assert_eq!(codes, ["type/key.unstable", "type/nullable.key"]);
}

/// GEN-3, GEN-7, GEN-8 (#2475): a call that names a parameter of the generic
/// body in its written arguments alone is held to the operator's `requires` in
/// each instance, as the direct call with those arguments is.
#[test]
fn an_instance_holds_a_written_argument_to_the_operators_requirement() {
    let declarations = "operator g<T>() -> i64 requires T == i64\n\
         impl const fn g<T>() -> i64 => 1\n\
         operator sized<const N: i64>() -> i64 requires N == 3\n\
         impl const fn sized() -> i64 => 1\n";
    let codes = |text: &str| -> Vec<String> {
        let checked = module(&format!("{declarations}{text}"));
        checked.findings.iter().map(|f| f.code.clone()).collect()
    };
    let none: [&str; 0] = [];
    let missing = ["operator/operator.no_candidate"];
    for kind in ["const fn", "fn"] {
        let direct = |given: &str| codes(&format!("{kind} call() -> i64 => {given}()\n"));
        let through = |given: &str| {
            codes(&format!(
                "{kind} w<T>() -> i64 => g<T>()\n\
                 {kind} n<const N: i64>() -> i64 => sized<N>()\n\
                 {kind} call() -> i64 => {given}()\n"
            ))
        };
        for (written, instance) in [("g<i64>", "w<i64>"), ("sized<3>", "n<3>")] {
            assert_eq!(direct(written), none, "{kind} {written}");
            assert_eq!(through(instance), none, "{kind} {instance}");
        }
        for (written, instance) in [("g<str>", "w<str>"), ("sized<4>", "n<4>")] {
            assert_eq!(direct(written), missing, "{kind} {written}");
            assert_eq!(through(instance), missing, "{kind} {instance}");
        }
    }
    // GEN-3: what the body states is judged where it is declared.
    let stated = |condition: &str| {
        codes(&format!(
            "const fn w<T>() -> i64 requires {condition} => g<T>()\n"
        ))
    };
    assert_eq!(stated("T == i64"), none);
    assert_eq!(stated("T in {i64, str}"), missing);
}

/// GEN-2b, GEN-2e, GEN-5h.2, GEN-8 (#2924): a constructor that writes no
/// generic arguments, or a call that takes its type from its place, is what
/// the written generic arguments make its parameter, at any depth, before a
/// candidate for the type it has alone is looked for.
#[test]
fn a_written_generic_types_a_constructor_before_ranking() {
    let checked = accepted(
        "struct Box<U> { value: U }
const fn same<T>(x: T) -> T => x
const fn boxed<T>(x: T) -> Box<T> => Box(value: x)
operator pick<T>(x: T) -> i64
impl const fn pick(x: Box<i64>) -> i64 => 1
impl const fn pick(x: Box<f64>) -> i64 => 2
operator inside<T>(x: Box<T>) -> i64
impl const fn inside(x: Box<i64>) -> i64 => 1
impl const fn inside(x: Box<f64>) -> i64 => 2
operator other<T>(x: T) -> i64
impl const fn other(x: Box<f64>) -> i64 => 1
impl const fn other(x: any) -> i64 => 2
operator packed<T>(xs: ...T) -> i64
impl const fn packed(xs: ...Box<i64>) -> i64 => 1
impl const fn packed(xs: ...Box<f64>) -> i64 => 2
operator held<T>(x: T?) -> i64
impl const fn held(x: Box<i64>) -> i64 => 1
impl const fn held(x: Box<f64>) -> i64 => 2
operator nested<T>(x: T) -> i64
impl const fn nested(x: Box<Box<i64>>) -> i64 => 1
impl const fn nested(x: Box<Box<f64>>) -> i64 => 2
operator listed<T>(x: T) -> i64
impl const fn listed(x: Box<list<i64>>) -> i64 => 1
impl const fn listed(x: Box<list<f64, 2>>) -> i64 => 2
operator number<T>(x: T) -> i64
impl const fn number(x: i64) -> i64 => 1
impl const fn number(x: f64) -> i64 => 2
const fn whole() -> i64 => pick<Box<f64>>(Box(value: 7))
const fn integer() -> i64 => pick<Box<i64>>(Box(value: 7))
const fn unwritten() -> i64 => pick(Box(value: 7))
const fn argument() -> i64 => inside<f64>(Box(value: 7))
const fn beside_any() -> i64 => other<Box<f64>>(Box(value: 7))
const fn in_pack() -> i64 => packed<Box<f64>>(Box(value: 7), Box(value: 8))
const fn nullable() -> i64 => held<Box<f64>>(Box(value: 7))
const fn branch(c: bool) -> i64 => pick<Box<f64>>(if c { Box(value: 7) } else { Box(value: 8) })
const fn inner() -> i64 => nested<Box<Box<f64>>>(Box(value: Box(value: 7)))
const fn extent() -> i64 => listed<Box<list<f64>>>(Box(value: [7, 8]))
const fn through() -> i64 => pick<Box<f64>>(boxed(7))
const fn call() -> i64 => number<f64>(same(7))
struct Pair<A, B> {
    a: A
    b: B
}
operator both<T>(x: T) -> i64
impl const fn both<A>(x: Pair<A, f64>) -> i64 => 1
impl const fn both(x: any) -> i64 => 2
const fn generic<U>(x: U) -> i64 => both<Pair<U, f64>>(Pair(a: x, b: 7))
const fn generic_bool() -> i64 => generic(true)",
    );
    for (function, candidate) in [
        ("whole", "pick(Box<f64>)"),
        ("integer", "pick(Box<i64>)"),
        ("unwritten", "pick(Box<i64>)"),
        ("argument", "inside(Box<f64>)"),
        ("beside_any", "other(Box<f64>)"),
        ("in_pack", "packed(Box<f64>)"),
        ("nullable", "held(Box<f64>)"),
        ("branch", "pick(Box<f64>)"),
        ("inner", "nested(Box<Box<f64>>)"),
        ("extent", "listed(Box<list<f64, 2>>)"),
        ("through", "pick(Box<f64>)"),
        ("call", "number(f64)"),
    ] {
        assert_eq!(selected(&checked, function), [candidate], "{function}");
    }
    assert_eq!(
        call_generics_in_instances(&checked, "generic", "both"),
        [["bool"]]
    );
}

/// EXPR-5, GEN-2b, GEN-8 (#2924): a field typed by a written `Box<i64>` is
/// no `f64`, and one that is no value of the written type is reported there.
#[test]
fn a_constructor_typed_by_a_written_generic_fits_no_other_candidate() {
    let declarations = "struct Box<U> { value: U }
operator pick<T>(x: T) -> i64
impl const fn pick(x: Box<f64>) -> i64 => 2
";
    let missing = ["operator/operator.no_candidate"];
    for (call, expected) in [
        ("pick<Box<f64>>(Box(value: 7))", &[][..]),
        ("pick<Box<i64>>(Box(value: 7))", &missing[..]),
        (
            "pick<Box<f64>>(Box(value: \"a\"))",
            &["type/type.mismatch"][..],
        ),
    ] {
        let checked = module(&format!("{declarations}const fn call() -> i64 => {call}"));
        let codes: Vec<_> = checked.findings.iter().map(|f| f.code.as_str()).collect();
        assert_eq!(codes, expected, "{call}: {}", checked.report);
    }
}

/// EXPR-5, GEN-2b, GEN-8c (#2924): a generic value whose declared type names
/// a type the call leaves out has the type the arguments give it, after the
/// name or by name, before a candidate that does not take it is looked for.
#[test]
fn a_generic_value_of_an_inferred_type_is_typed_before_ranking() {
    let checked = accepted(
        "operator typed<const v: T, T>(x: T) -> i64
impl const fn typed<const v: T, T>(x: T) -> i64 requires T == f64 => 1
impl const fn typed(x: any) -> i64 => 2
operator fixed<const v: T, T>(x: T) -> i64
impl const fn fixed<const v: f64>(x: f64) -> i64 => 1
impl const fn fixed(x: any) -> i64 => 2
operator listed<const v: list<T>, T>(x: T) -> i64
impl const fn listed<const v: list<T>, T>(x: T) -> i64 requires T == f64 => 1
impl const fn listed(x: any) -> i64 => 2
operator guarded<const v: T, T>(x: T) -> i64 requires v == 1.0
impl const fn guarded<const v: f64>(x: f64) -> i64 => 1
const fn after() -> i64 => typed<1>(2.5)
const fn real() -> i64 => typed<1.0>(2.5)
const fn by_name() -> i64 => typed(2.5, v: 1)
const fn negative() -> i64 => typed<-1>(2.5)
const fn computed() -> i64 => typed<1 + 1>(2.5)
const fn branch() -> i64 => typed<if true { 1 } else { 2 }>(2.5)
const fn parameter(x: f64) -> i64 => typed<1>(x)
fn connection(x: f64) -> i64 => typed<1>(x)
const fn integer() -> i64 => typed<1>(2)
const fn text() -> i64 => typed<1>(\"a\")
const fn declared() -> i64 => fixed<1>(2.5)
const fn list_after() -> i64 => listed<[1, 2]>(2.5)
const fn list_by_name() -> i64 => listed(2.5, v: [1, 2])
const fn condition() -> i64 => guarded<1>(2.5)
const fn generic<U>(x: U) -> i64 => typed<1>(x)
const fn generic_f64() -> i64 => generic(2.5)
fn graph<U>(x: U) -> i64 => typed<1>(x)
fn graph_f64(x: f64) -> i64 => graph(x)",
    );
    for (function, candidate) in [
        ("after", "typed(T)"),
        ("real", "typed(T)"),
        ("by_name", "typed(T)"),
        ("negative", "typed(T)"),
        ("computed", "typed(T)"),
        ("branch", "typed(T)"),
        ("parameter", "typed(T)"),
        ("connection", "lifted typed(T)"),
        ("integer", "typed(any)"),
        ("text", "typed(any)"),
        ("declared", "fixed(f64)"),
        ("list_after", "listed(T)"),
        ("list_by_name", "listed(T)"),
        ("condition", "guarded(f64)"),
    ] {
        assert_eq!(selected(&checked, function), [candidate], "{function}");
    }
    for function in ["generic", "graph"] {
        assert_eq!(
            call_generics_in_instances(&checked, function, "typed"),
            [["1.0", "f64"]],
            "{function}"
        );
    }
}

/// FN-4, GEN-2b (#2924): the type the place expects of a generic pair's
/// result types an operand that has none of its own, so a call of ordinary
/// values alone takes the value definition, inside another pair too.
#[test]
fn the_place_of_a_generic_pair_types_an_operand_of_its_own() {
    let checked = accepted(
        "const fn id<T>(x: T) -> T => x
fn id<T>(x: T) -> T => x
const fn row<T>(x: T) -> list<T> => [x]
fn row<T>(x: T) -> list<T> => [x]
const fn first<T>(x: T, y: T) -> T => x
fn first<T>(x: T, y: T) -> T => x
const fn doubled(x: i64) -> i64 => x * 2
fn doubled(x: i64) -> i64 => x * 3
operator made<R>() -> R
impl const fn made() -> i64 => 4
impl const fn made() -> f64 => 2.5
operator live<R>() -> R
impl fn live() -> i64 { when { return 10 } }
impl fn live() -> f64 { when { return 1.5 } }
fn returned_value() -> i64 => id(made())
fn bound() -> i64 {
    let v: i64 = id(made())
    return v
}
fn in_list() -> list<i64> => row(made())
fn beside() -> i64 => first(made(), 3)
fn nested() -> i64 => id(id(made()))
fn inside(t: i64) -> i64 => t + doubled(id(made()))
fn connection() -> i64 => id(live())
fn live_inside() -> i64 => doubled(id(live()))
fn live_beside(t: i64) -> i64 => first(made(), t)",
    );
    for (function, pair, expected) in [
        ("returned_value", "id", &[Role::Value][..]),
        ("bound", "id", &[Role::Value]),
        ("in_list", "row", &[Role::Value]),
        ("beside", "first", &[Role::Value]),
        ("nested", "id", &[Role::Value; 2]),
        ("inside", "id", &[Role::Value]),
        ("inside", "doubled", &[Role::Value]),
        ("connection", "id", &[Role::Temporal]),
        ("live_inside", "id", &[Role::Temporal]),
        ("live_inside", "doubled", &[Role::Temporal]),
        ("live_beside", "first", &[Role::Temporal]),
    ] {
        assert_eq!(roles(&checked, function, pair), expected, "{function}");
    }
}

/// FN-4, GEN-5 (#2924): where the two definitions of a pair declare different
/// types, an operand is read as the value definition's first, whichever of
/// the two it is a connection for.
#[test]
fn a_pair_of_different_types_asks_the_value_definition_first() {
    let checked = accepted(
        "operator made<R>() -> R
impl fn made() -> i64 { when { return 10 } }
impl const fn made() -> f64 => 2.5
const fn whole(value: i64) -> i64 => value + 1
fn whole(value: f64) -> i64 { when { return 99 } }
const fn real(value: f64) -> i64 => 1
fn real(value: i64) -> i64 { when { return 99 } }
fn integer() -> i64 => whole(made())
fn float() -> i64 => real(made())",
    );
    assert_eq!(roles(&checked, "integer", "whole"), [Role::Value]);
    assert_eq!(roles(&checked, "float", "real"), [Role::Value]);
}

/// GEN-2e, GEN-8, GEN-8c, FN-4 (#2924): what a call writes says how each literal
/// is read, in a tuple, a list, a pack, a constructor and a generic value.
#[test]
fn written_generics_select_the_float_candidate_for_each_form() {
    let checked = accepted(
        "struct Box<U> { value: U }
operator pick_tup<T>(x: T) -> i64
impl const fn pick_tup(x: tuple<i64, i64>) -> i64 => 1
impl const fn pick_tup(x: tuple<f64, f64>) -> i64 => 2
operator pick_list<T>(xs: list<T>) -> i64
impl const fn pick_list(xs: list<i64>) -> i64 => 1
impl const fn pick_list(xs: list<f64>) -> i64 => 2
operator pick_any_list<T>(xs: T) -> i64
impl const fn pick_any_list(xs: list<i64>) -> i64 => 1
impl const fn pick_any_list(xs: list<f64>) -> i64 => 2
operator pick_pack<T>(xs: ...T) -> i64
impl const fn pick_pack(xs: ...i64) -> i64 => 1
impl const fn pick_pack(xs: ...f64) -> i64 => 2
operator pick_box<T>(x: T) -> i64
impl const fn pick_box(x: Box<f64>) -> i64 => 2
operator typed<const v: T, T>(x: T) -> i64
impl const fn typed<const v: T, T>(x: T) -> i64 requires T == f64 => 1
impl const fn typed(x: any) -> i64 => 2
const fn tup() -> i64 => pick_tup<tuple<f64, f64>>((7, 8))
const fn listed() -> i64 => pick_list<f64>([7, 8])
const fn whole_list() -> i64 => pick_any_list<list<f64>>([7, 8])
const fn pack() -> i64 => pick_pack<f64>(7)
const fn boxed() -> i64 => pick_box<Box<f64>>(Box(value: 7))
const fn dependent() -> i64 => typed<1>(2.5)",
    );
    for (function, candidate) in [
        ("tup", "pick_tup(tuple<f64, f64>)"),
        ("listed", "pick_list(list<f64>)"),
        ("whole_list", "pick_any_list(list<f64>)"),
        ("pack", "pick_pack(f64)"),
        ("boxed", "pick_box(Box<f64>)"),
        ("dependent", "typed(T)"),
    ] {
        assert_eq!(selected(&checked, function), [candidate], "{function}");
    }
}

/// GEN-2e, GEN-8, TYPE-7 (#2924): a field that only its place says is read in
/// the written type, so an enum that the candidates compete for is the one
/// written.
#[test]
fn a_written_generic_says_which_enum_a_member_is_of() {
    let checked = accepted(
        "struct Box<U> { value: U }
enum Side { buy, sell }
enum Other { buy, rent }
operator side<T>(x: T) -> i64
impl const fn side(x: Box<Side>) -> i64 => 1
impl const fn side(x: Box<Other>) -> i64 => 2
operator either<T>(x: T) -> i64
impl const fn either(x: Box<Side>) -> i64 => 1
impl const fn either(x: any) -> i64 => 2
const fn first() -> i64 => side<Box<Side>>(Box(value: .buy))
const fn second() -> i64 => side<Box<Other>>(Box(value: .buy))
const fn beside_any() -> i64 => either<Box<Side>>(Box(value: .buy))
fn graph() -> i64 => side<Box<Other>>(Box(value: .buy))
fn wired(x: i64) -> i64 => x + side<Box<Other>>(Box(value: .buy))",
    );
    for (function, candidate) in [
        ("first", "side(Box<Side>)"),
        ("second", "side(Box<Other>)"),
        ("beside_any", "either(Box<Side>)"),
        ("graph", "side(Box<Other>)"),
    ] {
        assert_eq!(selected(&checked, function), [candidate], "{function}");
    }
    assert!(selected(&checked, "wired").contains(&"side(Box<Other>)".to_string()));
    let checked = module(
        "struct Box<U> { value: U }
enum Side { buy, sell }
operator side<T>(x: T) -> i64
impl const fn side(x: Box<Side>) -> i64 => 1
const fn call() -> i64 => side<Box<Side>>(Box(value: .rent))",
    );
    assert!(checked.rejected);
}

/// GEN-2b, GEN-8c, FN-8 (#2924): the entries of a homogeneous pack say what
/// the type of a generic value is, the first of them first.
#[test]
fn a_packs_entries_type_a_generic_value_before_ranking() {
    let checked = accepted(
        "operator typed<const v: T, T>(xs: ...T) -> i64
impl const fn typed<const v: f64>(xs: ...f64) -> i64 => 1
impl const fn typed(xs: ...any) -> i64 => 2
operator after<const v: T, T>(name: str, xs: ...T) -> i64
impl const fn after<const v: f64>(name: str, xs: ...f64) -> i64 => 1
impl const fn after(name: str, xs: ...any) -> i64 => 2
const fn one() -> i64 => typed<1>(2.5)
const fn by_name() -> i64 => typed(2.5, v: 1)
const fn more() -> i64 => typed<1>(2.5, 3.5)
const fn beside() -> i64 => after<1>(\"a\", 2.5)
const fn beside_by_name() -> i64 => after(\"a\", 2.5, v: 1)
const fn relay(xs: ...f64) -> i64 => typed<1>(...xs)
const fn relay_by_name(xs: ...f64) -> i64 => typed(...xs, v: 1)
const fn relay_after(xs: ...f64) -> i64 => after<1>(\"a\", ...xs)
const fn relayed() -> i64 => relay(2.5) + relay_by_name(2.5, 3.5) + relay_after(2.5)
fn graph_relay(xs: ...f64) -> i64 => typed<1>(...xs)
fn graph_relayed(x: f64) -> i64 => graph_relay(x)",
    );
    for (function, candidate) in [
        ("one", "typed(f64)"),
        ("by_name", "typed(f64)"),
        ("more", "typed(f64)"),
        ("beside", "after(str, f64)"),
        ("beside_by_name", "after(str, f64)"),
    ] {
        assert_eq!(selected(&checked, function), [candidate], "{function}");
    }
    // FN-19: the entries that a spread gives are known in each instance.
    for (function, candidate) in [
        ("relay", "value typed<1.0>(f64)"),
        ("relay_by_name", "value typed<1.0>(f64)"),
        ("relay_after", "value after<1.0>(str, f64)"),
        ("graph_relay", "value typed<1.0>(f64)"),
    ] {
        let found = selected_in_instances(&checked, function);
        assert_eq!(found, [candidate], "{function}");
    }
}

/// GEN-2b, GEN-5h, GEN-8c (#2924): a generic value is an `f64` only where its
/// type is one: not beside an input that the candidate takes as an `i64`. A
/// candidate that takes the literals of both as an `f64` is still admitted.
#[test]
fn a_generic_value_widens_only_with_the_input_that_types_it() {
    let missing = ["operator/operator.no_candidate"];
    // The declaration gives `T` two types (GEN-6b.1, #4796).
    let rejected = ["operator/impl.parameter", "operator/operator.no_candidate"];
    let none: [&str; 0] = [];
    for (declared, candidate, calls, expected) in [
        (
            "const v: T, T>(x: T)",
            "const v: f64>(x: i64)",
            &[
                "typed<1>(2)",
                "typed(2, v: 1)",
                "typed<1>(n)",
                "typed(n, v: 1)",
            ][..],
            &rejected[..],
        ),
        // A `1.0` is no literal that widens: the declaration alone rejects.
        (
            "const v: T, T>(x: T)",
            "const v: f64>(x: i64)",
            &["typed<1.0>(2)", "typed(2, v: 1.0)", "typed<1.0>(n)"][..],
            &rejected[..1],
        ),
        (
            "const v: T, T>(x: T)",
            "const v: f64>(x: f64)",
            &["typed<1>(2)", "typed(2, v: 1)", "typed<1>(2.5)"][..],
            &none[..],
        ),
        (
            "const v: T, T>(x: T)",
            "const v: i64>(x: i64)",
            &["typed<1>(2)", "typed(2, v: 1)", "typed<1>(n)"][..],
            &none[..],
        ),
        (
            "const v: list<T>, T>(x: T)",
            "const v: list<f64>>(x: i64)",
            &["typed<[1, 2]>(2)", "typed(n, v: [1, 2])"][..],
            &rejected[..],
        ),
        (
            "const v: T, T>(xs: ...T)",
            "const v: f64>(xs: ...i64)",
            &["typed<1>(2)", "typed(2, 3, v: 1)"][..],
            &rejected[..],
        ),
        (
            "const v: T, T>(xs: ...T)",
            "const v: f64>(xs: ...f64)",
            &["typed<1>(2)", "typed(2, 3, v: 1)"][..],
            &none[..],
        ),
        (
            "const v: T, T>(x: i64)",
            "const v: f64>(x: i64)",
            &["typed<1, f64>(2)"][..],
            &none[..],
        ),
        (
            "const v: T, T>(x: i64)",
            "const v: f64>(x: i64)",
            &["typed<1, i64>(2)"][..],
            &missing[..],
        ),
        (
            "const v: T, T>(x: T)",
            "const v: f64>(x: str)",
            &["typed<1>(\"a\")", "typed(\"a\", v: 1)"][..],
            &rejected[..],
        ),
        (
            "const v: list<T>, T>(x: T)",
            "const v: list<f64>>(x: str)",
            &["typed<[1, 2]>(\"a\")", "typed(\"a\", v: [1, 2])"][..],
            &rejected[..],
        ),
        (
            "const v: tuple<A, B>, A, B>(a: A, b: B)",
            "const v: tuple<i64, f64>>(a: i64, b: str)",
            &["typed<(1, 2)>(3, \"a\")", "typed(3, \"a\", v: (1, 2))"][..],
            &rejected[..],
        ),
        (
            "const v: tuple<A, B>, A, B>(a: A, b: B)",
            "const v: tuple<i64, f64>>(a: i64, b: f64)",
            &["typed<(1, 2)>(n, 4)", "typed(n, 4, v: (1, 2))"][..],
            &none[..],
        ),
        (
            "const v: T, T>(x: T)",
            "const v: f64>(x: f64?)",
            &["typed<1>(2)", "typed(2, v: 1)", "typed<1>(real)"][..],
            &none[..],
        ),
    ] {
        for call in calls {
            let checked = module(&format!(
                "operator typed<{declared} -> i64
impl const fn typed<{candidate} -> i64 => 1
const fn call(n: i64, real: f64?) -> i64 => {call}"
            ));
            let codes: Vec<_> = checked.findings.iter().map(|f| f.code.as_str()).collect();
            assert_eq!(codes, expected, "{candidate} {call}: {}", checked.report);
        }
    }
}

/// GEN-5, GEN-6 (#2902): a call that no candidate admits names the setting
/// that each otherwise fitting candidate requires and the call leaves out. A
/// candidate that its argument, its result or its `requires` drops is not
/// named, whatever setting it lacks.
#[test]
fn a_missing_setting_is_named_for_each_candidate_it_alone_excludes() {
    const THINGS: &str = r#"operator thing<O, T>(value: T) -> O
impl const fn thing{size: i64}(value: i64) -> str => "size"
impl const fn thing{width: i64}(value: f64) -> str => "width"
impl const fn thing{height: i64}(value: str) -> str => "height"
impl const fn thing{depth: i64}(value: i64) -> bool => true
impl const fn thing<T>{length: i64}(value: list<T>) -> str requires T == i64 => "length"
"#;
    let missing = |call: &str, named: &[&str]| {
        let checked = module(&format!("{THINGS}const fn lacks() -> str => {call}\n"));
        let errors: Vec<_> = checked
            .findings
            .iter()
            .filter(|finding| !finding.code.contains("warning/"))
            .collect();
        assert_eq!(errors.len(), 1, "{}", checked.report);
        assert_eq!(errors[0].code, "operator/operator.no_candidate");
        assert_eq!(errors[0].primary, "thing");
        for setting in ["size", "width", "height", "depth", "length"] {
            assert_eq!(
                checked
                    .report
                    .contains(&format!("its required setting `{setting}`")),
                named.contains(&setting),
                "{call} {setting}: {}",
                checked.report
            );
        }
    };
    missing("thing<str>(258)", &["size", "width"]);
    missing("thing<str>(\"a\")", &["height"]);
    missing("thing<str>([1])", &["length"]);
    missing("thing<str>([\"a\"])", &[]);
    missing("thing<str>(true)", &[]);

    let checked = accepted(&format!(
        "{THINGS}const fn given() -> str => thing<str>{{size: 2}}(258)\n"
    ));
    assert_eq!(selected(&checked, "given").len(), 1, "{}", checked.report);
}

/// GEN-2d, GEN-5 (#2902): a candidate that lacks a setting is not named where
/// a default it takes fails too: the setting alone would not save the call.
#[test]
fn a_missing_setting_is_not_named_beside_a_failing_default() {
    for (divisor, named) in [(2, true), (0, false)] {
        let checked = module(&format!(
            "operator op(x: i64) -> i64
impl const fn op<const a: i64, const b: i64 = 10 // a>{{size: i64}}(x: i64) -> i64 => x + b
const fn lacks(x: i64) -> i64 => op{{a: {divisor}}}(x)\n"
        ));
        let errors: Vec<_> = (checked.findings.iter())
            .filter(|finding| !finding.code.contains("warning/"))
            .map(|finding| finding.code.as_str())
            .collect();
        assert_eq!(
            errors,
            ["operator/operator.no_candidate"],
            "{}",
            checked.report
        );
        assert_eq!(
            checked.report.contains("its required setting `size`"),
            named,
            "{divisor}: {}",
            checked.report
        );
    }
}

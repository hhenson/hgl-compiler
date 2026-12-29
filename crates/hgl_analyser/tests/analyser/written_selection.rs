//! What a call writes, and what its place says, decides the candidate or the
//! definition it takes before a default or a first reading does (GEN-5,
//! GEN-6g, GEN-7e, GEN-8c, FN-4).

use crate::common::{Checked, body, module, selected};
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
    assert_eq!(checked.summary(), ["m.hgl:2:32 type/type.mismatch EXPR-5"]);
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
operator pair<T>(x: T, y: list<f64>) -> i64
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

/// GEN-8, TYPE-10: the written element type leaves the extent to the candidate.
#[test]
fn a_written_element_still_allows_a_fixed_extent() {
    accepted(
        "operator sized<T>(xs: list<T>) -> i64
impl const fn sized(xs: list<f64, 2>) -> i64 => 1
const fn probe() -> i64 => sized<f64>([1, 2])",
    );
}

/// GEN-5l, TYPE-10: taking the candidate's extent is exact at R5.
/// A widening on the other argument leaves opposite preferences.
#[test]
fn a_candidate_extent_beats_nullable_widening_for_a_written_list() {
    let checked = accepted(
        "operator sized<T>(xs: list<T>) -> i64
impl const fn sized<U>(xs: list<U, 2>) -> i64 => 1
impl const fn sized(xs: list<f64>?) -> i64 => 2
const fn probe() -> i64 => sized<f64>([1, 2])",
    );
    assert_eq!(selected(&checked, "probe"), ["sized(list<U, 2>)"]);

    let checked = module(
        "operator sized<T>(y: i64, xs: list<T>) -> i64
impl const fn sized(y: any, xs: list<f64, 2>) -> i64 => 1
impl const fn sized(y: i64, xs: list<f64>?) -> i64 => 2
const fn probe() -> i64 => sized<f64>(1, [1, 2])",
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

/// FN-8, GEN-8: forwarded elements also fit the written public pack type.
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
        .any(|line| line.contains("type/type.mismatch"));
    assert!(mismatched, "{summary:?}");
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

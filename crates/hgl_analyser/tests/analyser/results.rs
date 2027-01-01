//! The analyser against the rules on results and errors: the
//! constructors, the tag tests and the facts they give, an error's
//! parts, and propagation. Each test cites its rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{body, check, locals, module};
use hgl_analyser::Role;
use hgl_analyser::hir::{Callee, ExprKind, Stmt};

/// No lines.
const NONE: [&str; 0] = [];

/// The provisional `check` result and the nullable destination used to probe it.
const NULLABLE_PROBE: &str = concat!(
    "operator check<T>(value: T) -> i64\n",
    "impl const fn check<T>(value: T) -> i64 => 5\n",
    "operator accept_nullable<U>(value: U?) -> i64\n",
    "impl const fn accept_nullable<U>(value: U?) -> i64 => 0\n",
);

/// ERR-12 and GEN-7: a nullable input probe takes back the read it recorded
/// for a provisional result that was selected before the probe began.
#[test]
fn nullable_probe_preserves_a_preexisting_selection() {
    let checked = module(&format!(
        "{NULLABLE_PROBE}const fn valid_probe<T>(v: T) -> i64 => accept_nullable<i64>(check(v))\n"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// EXPR-5 and GEN-7: the failed nullable probe reports the type mismatch
/// at the declaration without leaking its rejected result read to the instance.
#[test]
fn nullable_probe_discards_a_rejected_result_read() {
    let checked = module(&format!(
        "{NULLABLE_PROBE}const fn rejected_body<T>(v: T) -> i64 => accept_nullable<str>(check(v))\n\
         const fn valid_caller() -> i64 => rejected_body(1)\n"
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:43 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
}

/// The chapter's `examples.results`, less its module line.
const RESULTS: &str = concat!(
    "errors { \"price.negative\" }\n",
    "const fn checked(value: i64) -> result<i64, error> {\n",
    "    if value < 0 {\n",
    "        return err(error(message: \"negative price\", code: \"price.negative\"))\n",
    "    }\n",
    "    return ok(value)\n",
    "}\n",
    "const fn doubled(value: i64) -> result<i64, error> {\n",
    "    let price: i64 = checked(value)\n",
    "    return ok(price * 2)\n",
    "}\n",
    "const fn recovered(value: i64) -> i64 {\n",
    "    let outcome = checked(value)\n",
    "    if is_err(outcome) { return 0 }\n",
    "    return outcome.value\n",
    "}\n",
    "const fn diagnostic(outcome: result<i64, error>) -> str {\n",
    "    if is_ok(outcome) { return \"ok\" }\n",
    "    return outcome.error.message\n",
    "}\n",
    "fn required(value: i64) -> i64 {\n",
    "    when { return checked(value) }\n",
    "}\n",
    "fn tagged(value: i64) -> result<i64, error> {\n",
    "    when { return checked(value) }\n",
    "}\n",
    "fn is_failure(value: result<i64, error>) -> bool => is_err(value)\n",
);

/// ERR-2: "`ok(value)` constructs a success and `err(value)` a failure
/// ... Both type arguments come from the complete `result<T,E>` its
/// place expects". ERR-3: `is_ok` and `is_err` "give a `bool`", and a
/// guard proves the binding's tag. ERR-4: `error(message: text, code:
/// optional_code)`. ERR-5: "Success yields T." ERR-13: each name is the
/// form the chapter defines, and is looked up nowhere.
#[test]
fn the_chapters_results_are_read() {
    let checked = module(RESULTS);
    assert_eq!(checked.summary(), NONE);
    // None of the five names is left for the prelude to bind.
    assert_eq!(checked.prelude_names("m"), NONE);
    assert_eq!(
        locals(&checked, "doubled"),
        ["value: i64", "price: i64"],
        "the place takes a success as its T"
    );
    assert_eq!(
        locals(&checked, "recovered"),
        ["value: i64", "outcome: result<i64, error>"]
    );
    // `return err(error(...))`: a failure that owns an error.
    let Some(Stmt::Expr(first)) = body(&checked, "checked").statements.first() else {
        panic!("`checked` begins with an `if`");
    };
    let ExprKind::If { then, .. } = &first.kind else {
        panic!("`checked` begins with an `if`");
    };
    let ExprKind::Block { statements, .. } = &then.kind else {
        panic!("the branch is a block");
    };
    let Some(Stmt::Return {
        value: Some(returned),
        ..
    }) = statements.first()
    else {
        panic!("the branch returns a value");
    };
    assert_eq!(returned.ty.to_string(), "result<i64, error>");
    let ExprKind::Tagged { success, payload } = &returned.kind else {
        panic!(
            "`err(...)` is a tagged result, and this is {:?}",
            returned.kind
        );
    };
    assert!(!success);
    assert_eq!(payload.ty.to_string(), "error");
    let ExprKind::Error { code, .. } = &payload.kind else {
        panic!("the payload is `error(...)`");
    };
    assert!(code.is_some(), "the code is written");
}

/// ERR-2: "Each takes one argument by position and no generic argument
/// ... `value` is read as that T for `ok` and as that E for `err`.
/// Where the place expects no complete result type the constructor
/// rejects (`result.context_type`), and a payload that is not of its
/// side's type rejects as any value does (EXPR-5)."
#[test]
fn a_constructor_takes_its_types_from_its_place() {
    let checked = module(concat!(
        "const fn made(flag: bool) -> result<f64, str> {\n",
        // An integer where the success is an `f64` is widened; the
        // result may be nullable.
        "    let whole: result<f64, str> = ok(1)\n",
        "    let maybe: result<f64, str>? = err(\"no\")\n",
        // Nothing says the type; another type is expected.
        "    let missing = ok(1)\n",
        "    let number: i64 = ok(1)\n",
        // A payload of the other side's type.
        "    let crossed: result<f64, str> = ok(\"text\")\n",
        "    let swapped: result<f64, str> = err(2.0)\n",
        // One value, by position.
        "    let none: result<f64, str> = ok()\n",
        "    let two: result<f64, str> = ok(1.0, 2.0)\n",
        "    let named: result<f64, str> = err(value: \"no\")\n",
        // No generic argument: the form is read as it is without.
        "    let typed: result<f64, str> = ok<f64>(1.0)\n",
        "    if flag { return ok(1.0) }\n",
        "    return err(\"never\")\n",
        "}\n",
        // An argument of an operator's call is read as the candidate's
        // parameter, and the call is selected and typed: no candidate
        // gives a `str`, and none takes a failure of `i64` (GEN-5).
        "operator consume<V>(outcome: V) -> i64\n",
        "impl const fn consume(outcome: result<i64, str>) -> i64 => 0\n",
        "const fn right() -> i64 => consume(ok(1))\n",
        "const fn wrong() -> str => consume(ok(1))\n",
        "const fn mixed() -> i64 => consume(err(1))\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:19 type/result.context_type ERR-2",
            "m.hgl:6:23 type/result.context_type ERR-2",
            "m.hgl:7:40 type/type.mismatch EXPR-5",
            "m.hgl:8:41 type/type.mismatch EXPR-5",
            "m.hgl:9:34 type/argument.missing ERR-2",
            "m.hgl:10:41 type/argument.unexpected ERR-2",
            "m.hgl:11:39 name/argument.unknown ERR-2",
            "m.hgl:12:35 type/generic.argument_count ERR-2",
            "m.hgl:19:28 operator/operator.no_candidate GEN-5",
            "m.hgl:20:28 operator/operator.no_candidate GEN-5",
        ]
    );
    assert_eq!(
        locals(&checked, "made")[1..3],
        ["whole: result<f64, str>", "maybe: result<f64, str>?"]
    );
}

/// ERR-2: neither an inferred binding nor an explicit any supplies the
/// two types of a result. A complete result can still be stored in any.
#[test]
fn a_result_constructor_needs_a_result_context() {
    let checked = module(concat!(
        "const fn made() {\n",
        "    let success: any = ok(1)\n",
        "    let failure: any = err(\"bad\")\n",
        "    let missing = err(\"bad\")\n",
        "    let known: result<i64, str> = ok(1)\n",
        "    let boxed: any = known\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:24 type/result.context_type ERR-2",
            "m.hgl:4:24 type/result.context_type ERR-2",
            "m.hgl:5:19 type/result.context_type ERR-2",
        ],
        "{}",
        checked.report
    );
}

/// CTRL-10, ERR-2, TYPE-8: an arm in an `any` place has that place, which gives
/// no result type, whatever the other arm is. With no place the arms have one
/// type, and a tag takes it from the other arm (#5723).
#[test]
fn an_any_place_gives_no_arm_a_result_type() {
    let checked = module(concat!(
        "const fn made(flag: bool, r: result<i64, str>) {\n",
        "    let a: any = if flag { r } else { ok(1) }\n",
        "    let b: any = if flag { err(\"bad\") } else { r }\n",
        "    let c = if flag { r } else { ok(1) }\n",
        "    let d = if flag { err(\"bad\") } else { r }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:39 type/result.context_type ERR-2",
            "m.hgl:4:28 type/result.context_type ERR-2",
        ],
        "{}",
        checked.report
    );
    let found = locals(&checked, "made");
    for name in ["c", "d"] {
        let local = format!("{name}: result<i64, str>");
        assert!(found.contains(&local), "{name}: {found:?}");
    }
}

/// ERR-2, GEN-5: a binary operator can supply a result parameter. Without
/// a matching candidate each constructor needs its own diagnostic.
#[test]
fn a_symbol_can_supply_result_context() {
    let checked = module(concat!(
        "struct Quantity { amount: i64 }\n",
        "impl const fn add_(lhs: Quantity, rhs: result<i64, str>) -> i64 => lhs.amount\n",
        "const fn total(q: Quantity) -> i64 => q + ok(3)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(
        common::selected(&checked, "total"),
        ["add_(Quantity, result<i64, str>)"]
    );
    let checked = module(concat!(
        "const fn bad(quantity: i64) -> i64 => quantity + ok(\"three\")\n",
        "const fn mixed() -> bool => ok(1) == err(\"a\")\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:50 type/result.context_type ERR-2",
            "m.hgl:3:29 type/result.context_type ERR-2",
            "m.hgl:3:38 type/result.context_type ERR-2",
        ],
        "{}",
        checked.report
    );
}

/// ERR-2, ERR-15, OPS-2: equality takes both results whole in either
/// order. The constructor must check its payload against the selected side.
#[test]
fn a_compared_result_types_the_other_tag() {
    for comparison in [
        "r == ok(1)",
        "ok(1) == r",
        "r != err(\"a\")",
        "err(\"a\") != r",
    ] {
        let checked = module(&format!(
            "const fn same(r: result<i64, str>) -> bool => {comparison}\n"
        ));
        assert_eq!(checked.summary(), NONE, "{comparison}: {}", checked.report);
        let Stmt::Return {
            value: Some(value), ..
        } = &body(&checked, "same").statements[0]
        else {
            panic!("expected a return");
        };
        let (_, left, right) = value.kind.binary().expect("comparison");
        assert_eq!(left.ty.to_string(), "result<i64, str>");
        assert_eq!(right.ty, left.ty);
    }
    for comparison in ["r == ok(\"bad\")", "err(1) != r"] {
        let checked = module(&format!(
            "const fn same(r: result<i64, str>) -> bool => {comparison}\n"
        ));
        let summary = checked.summary();
        assert!(
            summary.len() == 1 && summary[0].ends_with("type/type.mismatch EXPR-5"),
            "{comparison}: {}",
            checked.report
        );
    }
}

/// ERR-2, GEN-2: a sibling argument can complete the context. Without
/// one, the payload alone cannot determine a generic result parameter.
#[test]
fn a_result_constructor_waits_for_argument_inference() {
    let checked = module(concat!(
        "const fn take<T>(r: result<T, str>) -> bool => is_ok(r)\n",
        "const fn pair<T>(r: result<T, str>, other: T) -> bool => is_ok(r)\n",
        "const fn good() -> bool => pair(ok(1), 2)\n",
        "const fn fixed() -> bool => take<i64>(err(\"bad\"))\n",
        "const fn missing() -> bool => take(ok(1))\n",
        "const fn unknown() -> bool => take(err(\"bad\"))\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:36 type/result.context_type ERR-2",
            "m.hgl:7:36 type/result.context_type ERR-2",
        ],
        "{}",
        checked.report
    );
}

/// ERR-2, GEN-2d, GEN-7: in a generic graph a tag still takes its
/// payload type from a binding supplied by the callee's requirement.
#[test]
fn a_requirement_completes_a_result_in_a_generic_graph() {
    let checked = module(concat!(
        "const fn failed<E>(r: result<i64, E>) -> bool requires E == str => is_err(r)\n",
        "fn wrapper<T>(const input: T) -> bool => failed(err(\"missing\"))\n",
        "fn use_it() -> bool => wrapper(1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// ERR-3: "An immutable result binding, a `let`, a parameter, or an
/// iteration binding, gains its tag fact from a direct `is_ok`/`is_err`
/// guard on it by its name: where `is_ok` holds it is a success and
/// where it does not a failure, and `is_err` the reverse ...
/// `.value`/`.error` requires the matching fact, and without it, or on
/// what is no such binding, rejects (`result.required_variant`). Track
/// negation, short-circuit paths, terminating branches, and merges. A
/// saved bool, alias, fresh expression, or mutable var supplies no
/// retained fact."
#[test]
fn a_guard_proves_a_results_tag() {
    let checked = module(concat!(
        "const fn checked(value: i64) -> result<i64, str> => ok(value)\n",
        "const fn reads(outcome: result<i64, str>, other: result<i64, str>) -> i64 {\n",
        // Each branch of a guard, and its negation.
        "    let first = if is_ok(outcome) { outcome.value } else { 0 }\n",
        "    let text = if is_ok(outcome) { \"\" } else { outcome.error }\n",
        "    let second = if !is_err(outcome) { outcome.value } else { 0 }\n",
        // Short circuit: the right operand is read where the left
        // holds.
        "    let both = is_ok(outcome) && outcome.value > 0\n",
        "    let either = is_err(outcome) || outcome.value > 0\n",
        // No guard; the other tag's guard; a guard on another binding.
        "    let bare = outcome.value\n",
        "    let wrong = if is_err(outcome) { outcome.value } else { 0 }\n",
        "    let cross = if is_ok(other) { outcome.value } else { 0 }\n",
        // A saved bool, a fresh expression and a `var` keep no fact.
        "    let saved = is_ok(outcome)\n",
        "    let later = if saved { outcome.value } else { 0 }\n",
        "    let fresh = checked(1).value\n",
        "    var moving = checked(2)\n",
        "    let moved = if is_ok(moving) { moving.value } else { 0 }\n",
        // A branch that returns proves the other tag after it.
        "    if is_err(other) { return 0 }\n",
        "    return other.value\n",
        "}\n",
        // A nullable result proved present is tested as its result, and
        // the two guards compose (ERR-12).
        "const fn maybe(outcome: result<i64, str>?) -> i64 {\n",
        "    if outcome == null { return 0 }\n",
        "    if is_err(outcome) { return 0 }\n",
        "    return outcome.value\n",
        "}\n",
        // In one condition: the right operand of `&&` is read where the
        // left has proved the result present.
        "const fn joined(outcome: result<i64, str>?) -> i64 {\n",
        "    if outcome != null && is_ok(outcome) { return outcome.value }\n",
        "    if outcome == null || is_err(outcome) { return 0 }\n",
        "    return outcome.value\n",
        "}\n",
        // Any other type rejects, and a result has two parts.
        "const fn tests(value: i64, outcome: result<i64, str>) -> bool {\n",
        "    let odd = if is_ok(outcome) { outcome.payload } else { 0 }\n",
        "    return is_ok(value)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:24 type/result.required_variant ERR-3",
            "m.hgl:10:46 type/result.required_variant ERR-3",
            "m.hgl:11:43 type/result.required_variant ERR-3",
            "m.hgl:13:36 type/result.required_variant ERR-3",
            "m.hgl:14:28 type/result.required_variant ERR-3",
            "m.hgl:16:43 type/result.required_variant ERR-3",
            // ERR-15, ERR-5: the projection also reads the success.
            "m.hgl:31:35 type/result.propagation_type ERR-5",
            "m.hgl:31:43 name/member.unknown EXPR-7",
            "m.hgl:32:18 type/type.mismatch ERR-3",
        ]
    );
    assert_eq!(
        locals(&checked, "reads")[2..7],
        [
            "first: i64",
            "text: str",
            "second: i64",
            "both: bool",
            "either: bool",
        ]
    );
}

/// ERR-3: a tag holds where every path reaching the read has proved it.
/// CTRL-11 counts the selector values omitted by a switch as a path.
#[test]
fn result_guards_survive_where_paths_meet() {
    let read = |before: &str| {
        module(&format!(
            "enum Side {{ buy, sell }}\n\
             enum Way {{ up, down, flat }}\n\
             const fn price(q: result<i64, str>, retail: bool, side: Side, way: Way, xs: list<i64>) -> i64 {{\n\
             {before}\nreturn q.value\n}}\n"
        ))
    };
    for before in [
        "if retail { if is_err(q) { return 0 } } else { if is_err(q) { return 1 } }",
        "if retail { if is_err(q) { return 0 } } else if is_err(q) { return 1 }",
        "if retail { return 5 } else { if is_err(q) { return 0 } }",
        "if retail { if is_err(q) { return 0 } } else { return 5 }",
        "{ if is_err(q) { return 0 } }",
        "switch side { case .buy: if is_err(q) { return 0 }\n case .sell: if is_err(q) { return 1 } }",
        "switch side { case .buy: if is_err(q) { return 0 }\n case .sell: if is_err(q) { return 1 }\n default: {} }",
        "switch side { case .buy: if is_err(q) { return 0 }\n default: if is_err(q) { return 1 } }",
        "switch is_ok(q) { case true: {}\n case false: return 0 }",
        "while is_err(q) { return 0 }",
    ] {
        let checked = read(before);
        assert_eq!(checked.summary(), NONE, "{before}: {}", checked.report);
    }
    for before in [
        "if retail { if is_err(q) { return 0 } }",
        "if retail { if is_err(q) { return 0 } } else { if is_ok(q) { return 1 } }",
        "for x in xs { if is_err(q) { return 0 } }",
        "while retail { if is_err(q) { return 0 } }",
        "let both = retail && { if is_err(q) { return 0 }\n true }",
        "let either = retail || { if is_err(q) { return 0 }\n true }",
        "switch side { case .buy: if is_err(q) { return 0 }\n case .sell: {} }",
        "switch side { case .buy: if is_err(q) { return 0 }\n default: {} }",
        "switch way { case .up: if is_err(q) { return 0 }\n case .down: if is_err(q) { return 1 } }",
        "switch way { case .up: if is_err(q) { return 0 }\n case .down: if is_err(q) { return 1 }\n default: {} }",
        "let kept = [for x in xs: { if is_err(q) { return 0 }\n x }]",
    ] {
        let checked = read(before);
        let summary = checked.summary();
        assert!(
            summary.len() == 1 && summary[0].ends_with("type/result.required_variant ERR-3"),
            "{before}: {}",
            checked.report
        );
    }
}

/// ERR-3, ERR-12: the other tag, a nullable binding, a graph over constants
/// and a node body follow the same paths.
#[test]
fn merged_guards_prove_failure_presence_and_success() {
    let checked = module(concat!(
        "const fn reason(q: result<i64, str>, retail: bool) -> str {\n",
        "    if retail { if is_ok(q) { return \"\" } } else { if is_ok(q) { return \"x\" } }\n",
        "    return q.error\n",
        "}\n",
        "const fn price(retail: bool, q: i64?) -> i64 {\n",
        "    if retail { if q == null { return 0 } } else { if q == null { return 1 } }\n",
        "    let known = q\n",
        "    return known\n",
        "}\n",
        "fn graph(const q: result<i64, error>, const retail: bool) -> i64 {\n",
        "    if retail { if is_err(q) { return 0 } } else { if is_err(q) { return 1 } }\n",
        "    return q.value\n",
        "}\n",
        "fn node(q: result<i64, error>, retail: bool) -> i64 {\n",
        "    when {\n",
        "        if retail { if is_err(q) { return 0 } } else { if is_err(q) { return 1 } }\n",
        "        return q.value\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(locals(&checked, "price")[2], "known: i64");
}

/// ERR-3: "Track ... terminating branches, and merges": a `switch` on a
/// direct tag test carries the tag fact into the case the selector
/// value selects (CTRL-6) and keeps it on paths that survive a
/// terminating case: through the other case, a `default` taking the
/// side no case names, or the one side no case names, which an
/// unmatched selector reaches and fails the run on (CTRL-6). A saved
/// bool still supplies no fact.
#[test]
fn a_switch_on_a_tag_test_carries_the_fact() {
    let checked = module(concat!(
        // The issue's example: each case carries its side of the
        // selector.
        "const fn opened(outcome: result<i64, error>) -> i64 {\n",
        "    switch is_ok(outcome) {\n",
        "        case true: return outcome.value\n",
        "        case false: return 0\n",
        "    }\n",
        "    return 0\n",
        "}\n",
        // `is_err` proves the reverse.
        "const fn failed(outcome: result<i64, error>) -> i64 {\n",
        "    switch is_err(outcome) {\n",
        "        case true: return 0\n",
        "        case false: return outcome.value\n",
        "    }\n",
        "    return 0\n",
        "}\n",
        // A case that returns keeps the other side's fact on the
        // surviving case and after the `switch`.
        "const fn after(outcome: result<i64, error>) -> i64 {\n",
        "    switch is_err(outcome) {\n",
        "        case true: return 0\n",
        "        case false: {}\n",
        "    }\n",
        "    return outcome.value\n",
        "}\n",
        // A `default` takes the side the cases leave (CTRL-6).
        "const fn defaulted(outcome: result<i64, error>) -> str {\n",
        "    switch is_ok(outcome) {\n",
        "        case true: return \"ok\"\n",
        "        default: return outcome.error.message\n",
        "    }\n",
        "    return \"\"\n",
        "}\n",
        // A saved bool, the side a case does not select, an unmatched
        // selector, and a merge of the two sides prove nothing.
        "const fn saved(outcome: result<i64, error>) -> i64 {\n",
        "    let flagged = is_ok(outcome)\n",
        "    switch flagged {\n",
        "        case true: return outcome.value\n",
        "        case false: return 0\n",
        "    }\n",
        "    return 0\n",
        "}\n",
        "const fn crossed(outcome: result<i64, error>) -> i64 {\n",
        "    switch is_ok(outcome) {\n",
        "        case true: return 0\n",
        "        case false: return outcome.value\n",
        "    }\n",
        "    return 0\n",
        "}\n",
        "const fn unmatched(outcome: result<i64, error>) -> i64 {\n",
        "    switch is_ok(outcome) {\n",
        "        case true: return 0\n",
        "    }\n",
        "    return outcome.value\n",
        "}\n",
        "const fn merged(outcome: result<i64, error>) -> i64 {\n",
        "    switch is_ok(outcome) {\n",
        "        case true: {}\n",
        "        case false: {}\n",
        "    }\n",
        "    return outcome.value\n",
        "}\n",
        // With no `default`, the side of a `bool` selector no case
        // names is reached only with that side's value (CTRL-6): the
        // fact it proves holds there and after.
        "const fn lone(outcome: result<i64, error>) -> i64 {\n",
        "    switch is_err(outcome) {\n",
        "        case true: return 0\n",
        "    }\n",
        "    return outcome.value\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:33:35 type/result.required_variant ERR-3",
            "m.hgl:41:36 type/result.required_variant ERR-3",
            "m.hgl:49:20 type/result.required_variant ERR-3",
            "m.hgl:56:20 type/result.required_variant ERR-3",
        ]
    );
}

/// ERR-3: "In composition a test of a connection is an ordinary lifted
/// call (FN-6): it gives a connection of `bool` and no fact." A guard on
/// an ordinary value there proves its tag as anywhere.
#[test]
fn a_test_of_a_connection_gives_no_fact() {
    let checked = module(concat!(
        "fn wired(value: result<i64, str>, const fixed: result<i64, str>) -> i64 {\n",
        "    let known = if is_ok(fixed) { fixed.value } else { 0 }\n",
        "    let failed = is_err(value)\n",
        "    return if is_ok(value) { value.value } else { known }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:36 type/result.required_variant ERR-3"]
    );
}

/// ERR-4: "`error(message: text, code: optional_code)` owns a required
/// string message and optional string code, each given by its name:
/// `message` is a `str`, and `code` a `str?` that is null when omitted.
/// `.message` is the `str` and `.code` the `str?`."
#[test]
fn an_error_owns_a_message_and_a_code() {
    let checked = module(concat!(
        "const fn made(text: str) -> error {\n",
        "    let plain = error(message: text)\n",
        "    let coded = error(code: \"price.negative\", message: \"negative\")\n",
        "    let absent = error(message: text, code: null)\n",
        "    let message = coded.message\n",
        "    let code = coded.code\n",
        // By position, with no message, twice, a name it has not, and
        // a message that is no string.
        "    let placed = error(text)\n",
        "    let empty = error(code: \"x\")\n",
        "    let twice = error(message: text, message: text)\n",
        "    let extra = error(message: text, detail: text)\n",
        "    let typed = error(message: 1)\n",
        "    let piece = plain.detail\n",
        "    return plain\n",
        "}\n",
        // After the body, so that no line moves (ERR-16).
        "errors { \"price.negative\", \"x\" }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:18 type/argument.missing ERR-4",
            "m.hgl:8:24 type/argument.unexpected ERR-4",
            "m.hgl:9:17 type/argument.missing ERR-4",
            "m.hgl:10:38 name/argument.duplicate ERR-4",
            "m.hgl:11:38 name/argument.unknown ERR-4",
            "m.hgl:12:32 type/type.mismatch EXPR-5",
            "m.hgl:13:23 name/member.unknown ERR-4",
        ]
    );
    assert_eq!(
        locals(&checked, "made")[1..6],
        [
            "plain: error",
            "coded: error",
            "absent: error",
            "message: str",
            "code: str?",
        ]
    );
}

/// ERR-5 and ERR-15: a place asking for T raises an error in its
/// own phase. A value function that returns a result needs the same
/// failure type, and elsewhere only an `error` can be raised.
#[test]
fn a_result_raises_only_where_its_failure_type_is_admitted() {
    let checked = module(concat!(
        "const fn checked(value: i64) -> result<i64, error> => ok(value)\n",
        "const fn texted(value: i64) -> result<i64, str> => ok(value)\n",
        "const fn doubled(value: i64) -> result<f64, error> {\n",
        "    let price: i64 = checked(value)\n",
        "    return ok(2.0)\n",
        "}\n",
        "const fn crossed(value: i64) -> result<i64, error> {\n",
        "    return ok(texted(value))\n",
        "}\n",
        "const fn plain(value: i64) -> i64 => checked(value)\n",
        "fn node(value: i64) -> i64 {\n",
        "    start { let early: i64 = checked(1) }\n",
        "    when {\n",
        "        let texts: i64 = texted(value)\n",
        "        return checked(value)\n",
        "    }\n",
        "    stop { let late: i64 = checked(2) }\n",
        "}\n",
        "fn graph(value: result<i64, error>) -> i64 => value\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:15 type/result.propagation_type ERR-5",
            "m.hgl:15:26 type/result.propagation_type ERR-5",
        ]
    );
    assert_eq!(locals(&checked, "doubled"), ["value: i64", "price: i64"]);
}

/// The chapter's `examples.capture`, less its module line.
const CAPTURE: &str = concat!(
    "const fn checked(value: i64) -> result<i64, error> {\n",
    "    if value < 0 { return err(error(message: \"negative price\")) }\n",
    "    return ok(value)\n",
    "}\n",
    "fn required(value: i64) -> i64 {\n",
    "    when { return checked(value) }\n",
    "}\n",
    "fn forward(value: i64) -> i64 {\n",
    "    when { return value }\n",
    "}\n",
    "fn failed(failure: error, step: i64) -> bool {\n",
    "    when modified(step) && valid(step) { return modified(failure) }\n",
    "}\n",
    "fn held(failure: error, step: i64) -> bool {\n",
    "    when modified(step) && valid(step) { return valid(failure) }\n",
    "}\n",
    "fn captured_value(value: i64) -> i64 {\n",
    "    let seen = capture(required, value)\n",
    "    forward(seen.value)\n",
    "}\n",
    "fn captured_events(value: i64, step: i64) -> bool {\n",
    "    let seen = capture(required, value)\n",
    "    failed(seen.error, step)\n",
    "}\n",
    "fn captured_presence(value: i64, step: i64) -> bool {\n",
    "    let seen = capture(required, value)\n",
    "    held(seen.error, step)\n",
    "}\n",
);

/// GEN-20, FN-15: `.value` and `.error` of a capture are connections
/// and read-only: given to a `var` parameter they are
/// `binding.immutable`, not `connection.as_constant` (#1282).
#[test]
fn a_capture_payload_is_not_given_to_a_var_parameter() {
    let checked = module(concat!(
        "const fn bump(var n: i64) { n += 1 }\n",
        "const fn replace(var failure: error) { failure = error(message: \"x\") }\n",
        "fn required(value: i64) -> i64 {\n",
        "    when { return value }\n",
        "}\n",
        "fn captured(value: i64) -> i64 {\n",
        "    let seen = capture(required, value)\n",
        "    bump(seen.value)\n",
        "    replace(seen.error)\n",
        "    return 0\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:10 name/binding.immutable FN-15",
            "m.hgl:10:13 name/binding.immutable FN-15",
        ],
        "{}",
        checked.report
    );
}

/// ERR-7: "In composition, `capture(callable, args...)` creates a
/// temporal error boundary. It names a callable and gives it the
/// arguments its own call takes, positional or named, read, checked,
/// and selected as that call's are (EXPR-2, FN-4, GEN-5) ... What it
/// gives is bound with `let` and read through two connections: `.value`
/// retains the normal output type; outputless calls expose only
/// `.error`, a connection of `error`".
#[test]
fn a_capture_is_read_through_two_connections() {
    let checked = module(CAPTURE);
    assert_eq!(checked.summary(), NONE);
    assert_eq!(checked.prelude_names("m"), NONE);
    // `let seen = capture(required, value)`: the call it covers is
    // `required(value)`, the name left out of its arguments.
    let captured = body(&checked, "captured_value");
    let Some(Stmt::Declare {
        value: Some(seen), ..
    }) = captured.statements.first()
    else {
        panic!("`captured_value` begins with a `let`");
    };
    let ExprKind::Capture { call, .. } = &seen.kind else {
        panic!("the `let` holds a capture, and this is {:?}", seen.kind);
    };
    let ExprKind::Call { arguments, .. } = &call.kind else {
        panic!("a capture covers a call");
    };
    assert_eq!(arguments.len(), 1, "`required` is given `value` alone");
    assert_eq!(call.ty.to_string(), "i64");
    // `forward(seen.value)`: the call's own output.
    let Some(Stmt::Return {
        value: Some(result),
        ..
    }) = captured.statements.last()
    else {
        panic!("`captured_value` ends in its result");
    };
    let ExprKind::Call { arguments, .. } = &result.kind else {
        panic!("the result is a call of `forward`");
    };
    assert!(matches!(
        arguments[0].value.kind,
        ExprKind::Captured { error: false, .. }
    ));
    assert_eq!(arguments[0].value.ty.to_string(), "i64");
}

/// A capture noted while an argument is tried against a candidate goes
/// when the trial is taken back: the local it was bound to is gone, and
/// its number is the next local's. ERR-7: `.value` is the capture's;
/// EXPR-7: `plain.count` is the struct's field.
#[test]
fn a_capture_in_a_trial_reading_marks_no_later_local() {
    let checked = module(concat!(
        "fn required(value: i64) -> i64 {\n",
        "    when { return value }\n",
        "}\n",
        "struct Counted { count: i64 }\n",
        "const fn choose<A, B>(a: A, b: B) -> A => a\n",
        "fn composed(value: i64) -> i64 {\n",
        "    choose(\n",
        "        {\n",
        "            let plain = Counted(count: 1)\n",
        "            plain.count\n",
        "        },\n",
        "        {\n",
        "            let seen = capture(required, value)\n",
        "            seen.value\n",
        "        },\n",
        "    )\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
}

/// ERR-7: "In a value function or a hook it rejects (`capture.phase`)
/// ... outputless calls expose only `.error`, a connection of `error`,
/// and `.value` rejects there (`capture.output_field`). Capture of
/// wiring-time scalar work rejects (`capture.phase`)."
#[test]
fn a_capture_covers_a_temporal_call_in_a_graph() {
    let checked = module(concat!(
        "const fn checked(value: i64) -> result<i64, error> => ok(value)\n",
        "fn required(value: i64) -> i64 {\n",
        "    when { return checked(value) }\n",
        "}\n",
        "fn sink(value: i64) {\n",
        "    when { }\n",
        "}\n",
        "fn failures(failure: error) -> bool {\n",
        "    when { return true }\n",
        "}\n",
        // An outputless call has an `.error` and no `.value`.
        "fn outputless(value: i64) -> bool {\n",
        "    let seen = capture(sink, value)\n",
        "    let wrong = seen.value\n",
        "    let odd = seen.banana\n",
        "    failures(seen.error)\n",
        "}\n",
        "fn composed(const fixed: i64, value: i64) -> bool {\n",
        // A value function given ordinary values is wiring-time work;
        // given a connection it is lifted, and may be captured.
        "    let wired = capture(checked, fixed)\n",
        "    let lifted = capture(checked, value)\n",
        // The call's own arguments, by name, and checked as its are.
        "    let named = capture(required, value: value)\n",
        "    let typed = capture(required, \"text\")\n",
        // No callable: nothing, an expression, a local, and a struct,
        // whose name constructs a value.
        "    let nothing = capture()\n",
        "    let unnamed = capture(1 + 2, value)\n",
        "    let local = capture(value, value)\n",
        "    let built = capture(Kept, value: 1)\n",
        // The call is held to what it is anywhere in a graph: a `const`
        // parameter is given no connection (FN-3).
        "    let limited = capture(bounded, value, value)\n",
        "    failures(named.error)\n",
        "}\n",
        "struct Kept { value: i64 }\n",
        "fn bounded(const limit: i64, value: i64) -> i64 {\n",
        "    when { return value }\n",
        "}\n",
        // A value function, and a hook.
        "const fn valued(value: i64) -> i64 {\n",
        "    let seen = capture(required, value)\n",
        "    return 0\n",
        "}\n",
        "fn hooked(value: i64) -> i64 {\n",
        "    when {\n",
        "        let seen = capture(required, value)\n",
        "        return value\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:22 type/capture.output_field ERR-7",
            "m.hgl:15:20 name/member.unknown ERR-7",
            "m.hgl:19:17 phase/capture.phase ERR-7",
            "m.hgl:22:35 type/type.mismatch EXPR-5",
            "m.hgl:23:19 type/argument.missing ERR-7",
            "m.hgl:24:27 phase/capture.phase ERR-7",
            "m.hgl:25:25 phase/capture.phase ERR-7",
            "m.hgl:26:25 phase/capture.phase ERR-7",
            "m.hgl:27:36 phase/connection.as_constant FN-3",
            "m.hgl:35:16 phase/capture.phase ERR-7",
            "m.hgl:40:20 phase/capture.phase ERR-7",
        ]
    );
}

/// ERR-7, FN-17: `capture` "names a callable and gives it the arguments
/// its own call takes ... read, checked, and selected as that call's are",
/// and a function parameter is a callable the graph may call (#2391).
#[test]
fn a_capture_covers_the_call_of_a_function_parameter() {
    let checked = module(concat!(
        "fn half(x: i64) -> i64 { when { return 10 // x } }\n",
        "fn composed(x: i64) -> i64 => half(x) + 1\n",
        "operator pick<T>(value: T) -> T\n",
        "impl fn pick(value: i64) -> i64 { when { return 10 // value } }\n",
        "const fn ordinary(x: i64) -> i64 => 10 // x\n",
        "fn sink(x: i64) { when { } }\n",
        "fn failures(failure: error) -> bool { when { return true } }\n",
        "fn guarded(step: fn(i64) -> i64, value: i64) -> i64? {\n",
        "    let seen = capture(step, value)\n",
        "    return seen.value\n",
        "}\n",
        "fn named(step: fn(price: i64) -> i64, value: i64) -> i64? =>\n",
        "    capture(step, price: value).value\n",
        "fn through<R>(step: fn(i64) -> R, value: i64) -> R => capture(step, value).value\n",
        "fn lifted(step: const fn(i64) -> i64, value: i64) -> i64? => capture(step, value).value\n",
        "fn dropped(step: fn(i64), value: i64) -> bool => failures(capture(step, value).error)\n",
        "fn priced(price: i64) -> i64 { when { return price } }\n",
        "fn used(value: i64) -> i64? => guarded(half, value)\n",
        "fn used_graph(value: i64) -> i64? => guarded(composed, value)\n",
        "fn used_operator(value: i64) -> i64? => guarded(pick, value)\n",
        "fn used_value(value: i64) -> i64? => guarded(ordinary, value)\n",
        "fn used_anonymous(value: i64) -> i64? => guarded(fn(x) => half(x), value)\n",
        "fn used_name(value: i64) -> i64? => named(priced, value)\n",
        "fn used_generic(value: i64) -> i64 => through(half, value)\n",
        "fn used_lifted(value: i64) -> i64? => lifted(ordinary, value)\n",
        "fn used_sink(value: i64) -> bool => dropped(sink, value)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    // ERR-7: "`.value` retains the normal output type".
    assert_eq!(
        body(&checked, "guarded").locals[2].name,
        "seen",
        "the capture's own local"
    );
    let Some(Stmt::Return {
        value: Some(read), ..
    }) = body(&checked, "named").statements.first()
    else {
        panic!("`named` returns the capture's value");
    };
    assert_eq!(read.ty.to_string(), "i64");
}

/// ERR-7, FN-17: what the call of the function parameter rejects, its
/// capture rejects, and so are the fields it has. A value function's call
/// on ordinary values is wiring-time work (`capture.phase`), and an
/// anonymous function or a local of another type is no callable's name.
#[test]
fn a_capture_of_a_function_parameter_is_checked_as_its_call() {
    let checked = module(concat!(
        "fn half(x: i64) -> i64 { when { return 10 // x } }\n",
        "fn typed(step: fn(i64) -> i64, value: i64) -> i64? => capture(step, \"a\").value\n",
        "fn missing(step: fn(i64) -> i64, value: i64) -> i64? => capture(step).value\n",
        "fn unknown(step: fn(i64) -> i64, value: i64) -> i64? => capture(step, price: value).value\n",
        "fn other(step: fn(i64) -> i64, value: i64) -> str? => capture(step, value).value\n",
        "fn outputless(step: fn(i64), value: i64) -> i64? => capture(step, value).value\n",
        "fn anonymous(value: i64) -> i64? => capture(fn(a: i64) -> i64 => half(a), value).value\n",
        "fn local(value: i64) -> i64? => capture(value, value).value\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:69 type/type.mismatch EXPR-5",
            "m.hgl:4:65 type/argument.missing EXPR-2",
            "m.hgl:5:65 type/argument.missing EXPR-2",
            "m.hgl:5:71 name/argument.unknown EXPR-2",
            "m.hgl:6:55 type/type.mismatch EXPR-5",
            "m.hgl:7:74 type/capture.output_field ERR-7",
            "m.hgl:8:45 phase/capture.phase ERR-7",
            "m.hgl:9:41 phase/capture.phase ERR-7",
        ],
        "{}",
        checked.report
    );
}

/// ERR-7, FN-6: a `const fn` parameter called on ordinary values is
/// wiring-time work, once its instance says what it is given.
#[test]
fn a_capture_of_a_value_function_parameter_needs_a_connection() {
    let checked = module(concat!(
        "const fn ordinary(x: i64) -> i64 => 10 // x\n",
        "fn wired(step: const fn(i64) -> i64, value: i64) -> i64? => capture(step, 3).value\n",
        "fn used(value: i64) -> i64? => wired(ordinary, value)\n",
        "fn over(value: i64) -> i64? => wired(fn(x) => x + value, value)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:32 phase/capture.phase ERR-7"],
        "{}",
        checked.report
    );
}

/// ERR-7, FN-17: placing a callback parameter also settles captures
/// of its calls inside a nested anonymous graph.
#[test]
fn a_capture_inside_an_anonymous_graph_is_checked_in_the_instance() {
    let source = concat!(
        "const fn ordinary(x: i64) -> i64 => x\n",
        "fn invoke(step: fn() -> i64?) -> i64? => step()\n",
        "fn wired(step: const fn(i64) -> i64) -> i64? =>\n",
        "    invoke(fn() => capture(step, 3).value)\n",
    );
    let checked = module(source);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);

    let used = "fn used() -> i64? => wired(ordinary)\n";
    let checked = module(&format!("{source}{used}"));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    let code = &checked.findings[0].code;
    assert_eq!(code, "phase/capture.phase", "{}", checked.report);
}

/// ERR-13: "`ok`, `err`, `is_ok`, `is_err`, and `capture` are contextual
/// names (LEX-10): as the callee of a call each is the form this
/// chapter defines, whatever else is in scope. No declaration, import
/// alias, parameter, or local takes one of them (UNIT-12); a member may
/// (LEX-9)."
#[test]
fn nothing_takes_the_name_of_a_result_form() {
    let checked = check(&[
        ("n.hgl", "module n\nexport const fn one() -> i64 => 1\n"),
        (
            "m.hgl",
            concat!(
                "module m\n",
                "use n as capture\n",
                "const fn is_ok(value: i64) -> i64 => value\n",
                "struct is_err { flag: bool }\n",
                "const fn takes(err: bool) -> bool {\n",
                "    let ok = 1\n",
                "    return err\n",
                "}\n",
                // A member may have the name, and is given by it.
                "struct Outcome {\n",
                "    ok: bool\n",
                "    err: str\n",
                "}\n",
                "const fn reads(outcome: Outcome) -> bool => outcome.ok\n",
                "const fn makes() -> Outcome => Outcome(ok: true, err: \"\")\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:10 name/name.duplicate ERR-13",
            "m.hgl:3:10 name/name.duplicate ERR-13",
            "m.hgl:4:8 name/name.duplicate ERR-13",
            "m.hgl:5:16 name/name.duplicate ERR-13",
            "m.hgl:6:9 name/name.duplicate ERR-13",
        ]
    );
}

/// ERR-5, ERR-12, ERR-15: an inferred local keeps its result. A place
/// that expects the result keeps it too. A place expecting the value or
/// its nullable form records which conversion it requires.
#[test]
fn value_code_records_each_form_of_a_result() {
    use hgl_analyser::hir::{NULL_READ_CODE, Raise, walk_statements};

    let checked = module(concat!(
        "const fn checked(value: i64) -> result<i64, error> => ok(value)\n",
        "const fn forms(value: i64, nullable: i64?) -> result<i64, error> {\n",
        "    let held = checked(value)\n",
        "    let whole: result<i64, error> = held\n",
        "    let raised: i64 = held\n",
        "    let optional: i64? = held\n",
        "    let read: i64 = nullable\n",
        "    return ok(raised + read)\n",
        "}\n",
        "const fn nullable_value(value: i64?) -> result<i64?, error> => ok(value)\n",
        "const fn take_nullable(value: i64?) -> i64? => nullable_value(value)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(
        locals(&checked, "forms"),
        [
            "value: i64",
            "nullable: i64?",
            "held: result<i64, error>",
            "whole: result<i64, error>",
            "raised: i64",
            "optional: i64?",
            "read: i64",
        ],
    );
    let mut observed = Vec::new();
    walk_statements(
        &body(&checked, "forms").statements,
        &mut |expr| match expr.kind {
            ExprKind::Raised {
                raise: Raise::Return,
                ..
            } => observed.push("value"),
            ExprKind::OrNull { reader: false, .. } => observed.push("nullable"),
            ExprKind::NullRead {
                raise: Raise::Return,
                code: NULL_READ_CODE,
                ..
            } => {
                observed.push("null read");
            }
            _ => {}
        },
    );
    assert_eq!(observed, ["value", "nullable", "null read"]);

    let mut raised = 0;
    walk_statements(&body(&checked, "take_nullable").statements, &mut |expr| {
        if matches!(
            expr.kind,
            ExprKind::Raised {
                raise: Raise::Execution,
                ..
            }
        ) {
            assert_eq!(expr.ty.to_string(), "i64?");
            raised += 1;
        }
    });
    assert_eq!(raised, 1);
}

/// ERR-12 and ERR-15: the lifted call can publish its result unchanged,
/// raise at its own node, or publish null on failure. A held connection's
/// conversions and a nullable connection read happen at the reader.
#[test]
fn composition_records_each_form_of_a_result() {
    use hgl_analyser::hir::{NULL_READ_CODE, Raise, ValueCategory, walk_statements};

    let checked = module(concat!(
        "const fn checked(value: i64) -> result<i64, error> => ok(value)\n",
        "fn forms(value: i64, nullable: i64?) -> i64 {\n",
        "    let whole: result<i64, error> = checked(value)\n",
        "    let raised: i64 = checked(value)\n",
        "    let optional: i64? = checked(value)\n",
        "    let held_raised: i64 = whole\n",
        "    let held_optional: i64? = whole\n",
        "    let read: i64 = nullable\n",
        "    return raised\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let mut observed = Vec::new();
    walk_statements(&body(&checked, "forms").statements, &mut |expr| {
        let form = match expr.kind {
            ExprKind::Raised {
                raise: Raise::CallNode,
                ..
            } => "call value",
            ExprKind::Raised {
                raise: Raise::Reader,
                ..
            } => "held value",
            ExprKind::OrNull { reader: false, .. } => "call nullable",
            ExprKind::OrNull { reader: true, .. } => "held nullable",
            ExprKind::NullRead {
                raise: Raise::Reader,
                code: NULL_READ_CODE,
                ..
            } => "null read",
            _ => return,
        };
        assert_eq!(expr.category, ValueCategory::Connection);
        observed.push(form);
    });
    assert_eq!(
        observed,
        [
            "call value",
            "call nullable",
            "held value",
            "held nullable",
            "null read"
        ]
    );
}

/// ERR-15: "A comparison with `null` takes the nullable" of a connection, a
/// null for a failure, also where its T is nullable. Value code expects that
/// T and raises. An instance settles what a generic graph compares.
#[test]
fn a_nullable_result_compared_with_null_is_read_only_in_value_code() {
    use hgl_analyser::hir::{Raise, walk_statements};

    let checked = module(concat!(
        "const fn parsed(value: i64) -> result<i64?, error> => ok(value)\n",
        "fn called(value: i64) -> bool => parsed(value) == null\n",
        "fn held(value: i64) -> bool {\n",
        "    let whole = parsed(value)\n",
        "    return null != whole\n",
        "}\n",
        "const fn read(value: i64) -> bool => parsed(value) == null\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let form = |name: &str| {
        let mut observed = Vec::new();
        walk_statements(&body(&checked, name).statements, &mut |expr| {
            match expr.kind {
                ExprKind::OrNull { reader, .. } => observed.push(Some(reader)),
                ExprKind::Raised {
                    raise: Raise::Execution,
                    ..
                } => observed.push(None),
                _ => return,
            }
            assert_eq!(expr.ty.to_string(), "i64?");
        });
        observed
    };
    assert_eq!(form("called"), [Some(false)]);
    assert_eq!(form("held"), [Some(true)]);
    assert_eq!(form("read"), [None]);
}

/// ERR-15 and ERR-12: an operator's places are independent. An
/// argument can keep its result while another takes the result's
/// value or reads a nullable payload.
#[test]
fn operators_fit_each_argument_to_its_selected_parameter() {
    use hgl_analyser::hir::{Raise, walk_statements};

    let checked = module(concat!(
        "operator take<A, B>(keep: A, read: B) -> i64\n",
        "impl const fn take(keep: result<i64, error>, read: i64) -> i64 => read\n",
        "operator take_items<A, B>(keep: A, read: B) -> i64\n",
        "impl const fn take_items<T>(keep: result<i64, error>, read: list<T>) -> i64 => 1\n",
        "const fn read_result(keep: result<i64, error>, read: result<i64, error>) -> i64 => take(keep, read)\n",
        "const fn read_nullable(keep: result<i64, error>, read: i64?) -> i64 => take(keep: keep, read: read)\n",
        "const fn read_items(keep: result<i64, error>, read: result<list<i64>, error>) -> i64 => take_items(keep, read)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for (name, nullable) in [
        ("read_result", false),
        ("read_nullable", true),
        ("read_items", false),
    ] {
        let mut calls = 0;
        walk_statements(&body(&checked, name).statements, &mut |expr| {
            if let ExprKind::Call { arguments, .. } = &expr.kind {
                assert!(matches!(arguments[0].value.kind, ExprKind::Local(_)));
                let converted = &arguments[1].value.kind;
                if nullable {
                    assert!(matches!(
                        converted,
                        ExprKind::NullRead {
                            raise: Raise::Execution,
                            ..
                        }
                    ));
                } else {
                    assert!(matches!(
                        converted,
                        ExprKind::Raised {
                            raise: Raise::Execution,
                            ..
                        }
                    ));
                }
                calls += 1;
            }
        });
        assert_eq!(calls, 1, "{name}");
    }
}

/// ERR-15: among admitted candidates, the fewest result reads take
/// precedence. Equal read counts use ordinary candidate ranking.
#[test]
fn operators_rank_admitted_candidates_by_result_reads() {
    use hgl_analyser::hir::walk_statements;

    let checked = module(concat!(
        "operator two<A, B>(x: A, y: B) -> i64\n",
        "impl const fn two(x: result<i64, error>, y: i64) -> i64 => 1\n",
        "impl const fn two(x: i64, y: i64) -> i64 => 3\n",
        "const fn choose(x: result<i64, error>, y: result<i64, error>) -> i64 => two(x, y)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let mut selected = Vec::new();
    walk_statements(&body(&checked, "choose").statements, &mut |expr| {
        if let ExprKind::Call { arguments, .. } = &expr.kind {
            selected.push((arguments[0].value.ty.clone(), arguments[1].value.ty.clone()));
        }
    });
    assert_eq!(selected.len(), 1);
    assert!(matches!(selected[0].0, hgl_analyser::Type::Result { .. }));
    assert_eq!(
        selected[0].1,
        hgl_analyser::Type::Scalar(hgl_analyser::Scalar::I64)
    );

    let tied = module(concat!(
        "operator two<A, B>(x: A, y: B) -> i64\n",
        "impl const fn two(x: result<i64, error>, y: i64) -> i64 => 1\n",
        "impl const fn two(x: i64, y: result<i64, error>) -> i64 => 2\n",
        "const fn choose(x: result<i64, error>, y: result<i64, error>) -> i64 => two(x, y)\n",
    ));
    let faults = tied.summary();
    assert_eq!(faults.len(), 1, "{}", tied.report);
    assert!(faults[0].contains("operator/operator.ambiguous"));
}

/// ERR-15: a candidate admitted by payload inference competes with a
/// concrete candidate. GEN-5 applies only after comparing read counts.
#[test]
fn an_inferred_payload_candidate_can_read_fewer_results() {
    use hgl_analyser::hir::walk_statements;

    let checked = module(concat!(
        "operator two<A, B>(x: A, y: B) -> i64\n",
        "impl const fn two<P>(x: result<i64, error>, y: P) -> i64 requires P == i64 => 1\n",
        "impl const fn two(x: i64, y: i64) -> i64 => 3\n",
        "const fn choose(x: result<i64, error>, y: result<i64, error>) -> i64 => two(x, y)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let mut kept_whole = false;
    walk_statements(&body(&checked, "choose").statements, &mut |expr| {
        if let ExprKind::Call { arguments, .. } = &expr.kind {
            kept_whole = matches!(arguments[0].value.ty, hgl_analyser::Type::Result { .. });
        }
    });
    assert!(kept_whole);
}

/// ERR-12, ERR-15: an operand kept whole leaves nullable inference at
/// the first pass that admits a candidate without reading any result.
#[test]
fn a_whole_result_does_not_extend_nullable_fallback() {
    use hgl_analyser::hir::walk_statements;

    let checked = module(concat!(
        "operator choose<A, B, C>(kept: A, used: B, extra: C) -> i64\n",
        "impl const fn choose<A, C>(kept: A, used: i64, extra: C) -> i64 => 1\n",
        "impl const fn choose<C>(kept: result<i64, error>, used: i64, extra: C) -> i64 requires C == i64 => 2\n",
        "const fn chosen(kept: result<i64, error>, used: i64?, extra: i64?) -> i64 => choose(kept, used, extra)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let mut held = false;
    walk_statements(&body(&checked, "chosen").statements, &mut |expr| {
        if let ExprKind::Call { arguments, .. } = &expr.kind {
            held = matches!(arguments[2].value.ty, hgl_analyser::Type::Nullable(_));
        }
    });
    assert!(held);
}

/// GEN-2, ERR-12 and ERR-15: a generic function sees the argument its
/// parameter can take. An unconstrained parameter keeps the whole type.
#[test]
fn generic_functions_infer_from_the_accepted_argument_form() {
    use hgl_analyser::Argument;
    use hgl_analyser::hir::{Raise, walk_statements};

    let checked = module(concat!(
        "const fn count<T>(items: list<T>) -> i64 => 1\n",
        "const fn accept<T>(item: T) -> i64 => 1\n",
        "const fn from_result(items: result<list<i64>, error>) -> i64 => count(items)\n",
        "const fn from_nullable(items: list<i64>?) -> i64 => count(items)\n",
        "const fn from_both(items: result<list<i64>?, error>) -> i64 => count(items)\n",
        "const fn from_whole(items: result<list<i64>, error>) -> i64 => accept(items)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for (name, expected, form) in [
        ("from_result", "i64", "raised"),
        ("from_nullable", "i64", "read"),
        ("from_both", "i64", "raised and read"),
        ("from_whole", "result<list<i64>, error>", "whole"),
    ] {
        let mut calls = 0;
        walk_statements(&body(&checked, name).statements, &mut |expr| {
            if let ExprKind::Call {
                callee, arguments, ..
            } = &expr.kind
            {
                let [Argument::Type(ty)] = callee.generics() else {
                    panic!("{name} has one resolved type argument");
                };
                assert_eq!(ty.to_string(), expected);
                let given = match &arguments[0].value.kind {
                    ExprKind::Raised {
                        raise: Raise::Execution,
                        ..
                    } => "raised",
                    ExprKind::NullRead {
                        value,
                        raise: Raise::Execution,
                        ..
                    } => match &value.kind {
                        ExprKind::Raised {
                            raise: Raise::Execution,
                            ..
                        } => "raised and read",
                        _ => "read",
                    },
                    ExprKind::Local(_) => "whole",
                    kind => panic!("unexpected form in {name}: {kind:?}"),
                };
                assert_eq!(given, form);
                calls += 1;
            }
        });
        assert_eq!(calls, 1, "{name}");
    }
}

/// ERR-12, ERR-15: indexing or iterating a fallible nullable collection
/// first takes the success value, then reads the nullable collection.
#[test]
fn indexing_and_iteration_read_nullable_success_payloads() {
    use hgl_analyser::hir::{NULL_READ_CODE, Raise, walk_statements};

    let checked = module(concat!(
        "const fn head(items: result<list<i64>?, error>) -> i64 => items[0]\n",
        "const fn sum(items: result<list<i64>?, error>) -> i64 {\n",
        "    var total = 0\n",
        "    for item in items { total += item }\n",
        "    return total\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for name in ["head", "sum"] {
        let mut reads = 0;
        walk_statements(&body(&checked, name).statements, &mut |expr| {
            if let ExprKind::NullRead { value, raise, code } = &expr.kind {
                assert_eq!(*code, NULL_READ_CODE);
                assert_eq!(*raise, Raise::Execution);
                assert!(matches!(
                    value.kind,
                    ExprKind::Raised {
                        raise: Raise::Execution,
                        ..
                    }
                ));
                assert_eq!(expr.ty.to_string(), "list<i64>");
                reads += 1;
            }
        });
        assert_eq!(reads, 1, "{name}");
    }
}

/// ERR-15 with ERR-12 (hhenson/hgl-compiler#345): a non-nullable place
/// takes a result's success value, then reads it. CTRL-10 and CTRL-13
/// require the same two reads for a fallible nullable condition.
#[test]
fn typed_places_and_conditions_read_nullable_success_payloads() {
    use hgl_analyser::hir::{NULL_READ_CODE, Raise, walk_statements};

    let checked = module(concat!(
        "const fn required(flag: result<bool?, error>) -> i64 {\n",
        "    if flag { return 1 }\n",
        "    return 0\n",
        "}\n",
        "fn choose(flag: result<bool?, error>) -> i64 => if flag { 1 } else { 0 }\n",
        "const fn read_value(outcome: result<i64?, error>) -> i64 => outcome\n",
        "const fn checked(value: i64) -> result<i64?, error> => ok(value)\n",
        "fn read_connection(value: i64) -> i64 => checked(value)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for (name, ty, read_phase, result_phase) in [
        ("required", "bool", Raise::Execution, Raise::Execution),
        ("choose", "bool", Raise::Reader, Raise::Reader),
        ("read_value", "i64", Raise::Execution, Raise::Execution),
        ("read_connection", "i64", Raise::Reader, Raise::CallNode),
    ] {
        let mut reads = 0;
        walk_statements(&body(&checked, name).statements, &mut |expr| {
            if let ExprKind::NullRead { value, raise, code } = &expr.kind {
                assert_eq!(*code, NULL_READ_CODE);
                assert_eq!(*raise, read_phase);
                assert!(
                    matches!(value.kind, ExprKind::Raised { raise, .. } if raise == result_phase)
                );
                assert_eq!(expr.ty.to_string(), ty);
                reads += 1;
            }
        });
        assert_eq!(reads, 1, "{name}");
    }
}

/// ERR-15: when one candidate fits with either operand's payload, the
/// two arrangements are ambiguous. When only one fits, take that one.
#[test]
fn candidate_cannot_choose_between_equally_few_result_reads() {
    let checked = module(concat!(
        "operator read_one<X, Y>(left: X, right: Y) -> i64
",
        "impl const fn read_one<T, U>(left: T, right: U) -> i64
",
        "    requires (T in {result<i64, error>} && U in {i64})
",
        "          || (T in {i64} && U in {result<i64, error>}) => 0
",
        "const fn ambiguous(l: result<i64, error>, r: result<i64, error>) -> i64 => read_one(l, r)
",
        "const fn read_left(l: result<i64, error>) -> i64 => read_one(l, 3)
",
        "const fn read_right(r: result<i64, error>) -> i64 => read_one(3, r)
",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:76 operator/operator.ambiguous ERR-15"],
        "{}",
        checked.report,
    );
}

/// ERR-15: a whole result wins over taking its value. Among non-whole
/// arrangements, taking one value wins over taking two.
#[test]
fn candidate_uses_the_arrangement_with_fewest_result_reads() {
    let checked = module(concat!(
        "operator keep<X>(item: X) -> i64
",
        "impl const fn keep<T>(item: T) -> i64 requires T in {i64, result<i64, error>} => 0
",
        "operator prefer<X, Y, Z>(a: X, b: Y, c: Z) -> i64
",
        "impl const fn prefer<T, U, V>(a: T, b: U, c: V) -> i64
",
        "    requires (T in {i64} && U in {result<i64, error>} && V in {result<i64, error>})
",
        "          || (T in {result<i64, error>} && U in {i64} && V in {i64}) => 0
",
        "const fn whole(x: result<i64, error>) -> i64 => keep(x)
",
        "const fn one(a: result<i64, error>, b: result<i64, error>, c: result<i64, error>) -> i64
",
        "    => prefer(a, b, c)
",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for (name, raised) in [("whole", &[false][..]), ("one", &[true, false, false][..])] {
        let [
            Stmt::Return {
                value: Some(call), ..
            },
        ] = body(&checked, name).statements.as_slice()
        else {
            panic!("expected a return of an operator call");
        };
        let ExprKind::Call { arguments, .. } = &call.kind else {
            panic!("expected an operator call, got {:?}", call.kind);
        };
        let reads: Vec<bool> = arguments
            .iter()
            .map(|arg| matches!(arg.value.kind, ExprKind::Raised { .. }))
            .collect();
        assert_eq!(reads, raised, "{name}");
    }
}

/// ERR-7 and GEN-5: a capture's phase is checked against the candidate
/// the graph instance selects, including when it selects ordinary work.
#[test]
fn a_graph_instance_checks_the_phase_of_a_deferred_capture() {
    let checked = module(concat!(
        "operator helper<T>(input: T) -> i64\n",
        "impl const fn helper<T>(input: T) -> i64 => 5\n",
        "impl fn helper(input: i64) -> i64 { when { return input } }\n",
        "fn wraps<T>(const input: T) -> i64 {\n",
        "    let seen = capture(helper, input)\n",
        "    return seen.value\n",
        "}\n",
        "fn temporal_impl() -> i64 => wraps(3)\n",
        "fn wiring_impl() -> i64 => wraps(\"s\")\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:28 phase/capture.phase ERR-7"],
        "{}",
        checked.report
    );
    assert!(checked.report.contains("`helper` is ordinary work here"));
}

/// ERR-7 and GEN-2: a rejected inner capture leaves the outer callable in
/// scope when the speculative read for callback inference is taken back.
#[test]
fn nested_capture_recovery_preserves_rollback() {
    let checked = module(concat!(
        "operator visit<T, R>(f: fn(T) -> R, value: T) -> R\n",
        "impl fn visit<T, R>(f: fn(T) -> R, value: T) -> R => f(value)\n",
        "fn composed(value: i64) -> i64 {\n",
        "    let seen = capture(visit, fn(x) => x, {\n",
        "        let rejected = capture(value, value)\n",
        "        value\n",
        "    })\n",
        "    seen.value\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:32 phase/capture.phase ERR-7"],
        "{}",
        checked.report
    );
}

/// ERR-7, ERR-8 and GEN-7: an unresolved inner capture forces both
/// operator calls to defer. Only the directly captured call omits a callable
/// argument during replay.
#[test]
fn nested_capture_recovery_preserves_deferred_operator() {
    let checked = module(concat!(
        "operator route(side: i64, input: i64) -> i64\n",
        "impl fn route(side: i64, input: i64) -> i64 { when { return side } }\n",
        "fn composed(input: i64) -> i64 {\n",
        "    let seen = capture(route, route(input, capture(missing, input)), input)\n",
        "    seen.value\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:52 name/name.unknown UNIT-10"],
        "{}",
        checked.report
    );
    let Some(Stmt::Declare {
        value: Some(seen), ..
    }) = body(&checked, "composed").statements.first()
    else {
        panic!("`composed` begins with a `let`");
    };
    let ExprKind::Capture { call: op, .. } = &seen.kind else {
        panic!("the `let` holds a capture");
    };
    let ExprKind::Call {
        callee: Callee::DeferredOperator(deferred),
        arguments,
        ..
    } = &op.kind
    else {
        panic!("the capture holds a deferred operator, got {:?}", op.kind);
    };
    assert!(deferred.captured, "replay must omit the callable argument");
    let nested = &arguments[0].value;
    let ExprKind::Call {
        callee: Callee::DeferredOperator(deferred),
        arguments,
        ..
    } = &nested.kind
    else {
        panic!("expected a nested deferred operator, got {:?}", nested.kind);
    };
    assert!(!deferred.captured, "replay must retain both operands");
    assert_eq!(arguments.len(), 2);
}

/// ERR-9: a call that was reported gives an unknown type, and not the hole of
/// one whose type is still to be inferred.
#[test]
fn a_rejected_call_leaves_an_unknown_and_no_hole() {
    let checked = module(concat!(
        "operator negated(input: i64) -> i64\n",
        "impl const fn negated(input: i64) -> i64 => -input\n",
        "const fn rejected() -> i64 {\n",
        "    let wrong = negated(\"s\")\n",
        "    return 1\n",
        "}\n",
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    let Some(Stmt::Declare {
        value: Some(wrong), ..
    }) = body(&checked, "rejected").statements.first()
    else {
        panic!("`rejected` begins with a `let`");
    };
    assert_eq!(wrong.ty, hgl_analyser::Type::Unknown);
}

/// ERR-9: an operand can report only where it is read again, as a call that
/// waits is left unselected. The call is then reported, and waits no more.
#[test]
fn a_waiting_call_rejected_on_its_last_reading_leaves_no_hole() {
    let checked = module(concat!(
        "operator inspect<A, R>(value: A) -> R\n",
        "impl const fn inspect(value: bool) -> i64 => 1\n",
        "impl const fn inspect(value: str) -> str => value\n",
        "operator pick<T>(items: list<T>, other: str) -> i64\n",
        "impl const fn pick(items: list<i64>, other: str) -> i64 => 1\n",
        "const fn same<T>(value: T) -> T => value\n",
        "const fn outer<T>(value: T) -> i64 requires T in {bool, str} {\n",
        "    let seen = inspect(value)\n",
        "    let later = same(seen)\n",
        "    let waits = pick<i64>([1], later)\n",
        "    let wrong = pick<i64>([\"s\"], later)\n",
        "    return 1\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:12:28 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
    let types: Vec<_> = (body(&checked, "outer").statements.iter())
        .filter_map(|statement| match statement {
            Stmt::Declare {
                value: Some(value), ..
            } => Some(&value.ty),
            _ => None,
        })
        .collect();
    let [_, _, waits, wrong] = types[..] else {
        panic!("`outer` has four `let`s, got {types:?}");
    };
    assert_eq!(*waits, hgl_analyser::Type::Hole, "nothing is reported");
    assert_eq!(*wrong, hgl_analyser::Type::Unknown);
}

/// ERR-9, GEN-10: a call with a type pack and a rejected argument keeps the
/// shape of its result. The element nothing has said is an unknown there, for
/// the call is not read again.
#[test]
fn a_rejected_call_with_a_pack_leaves_no_hole() {
    let checked = module(concat!(
        "const fn one(value: i64) -> i64 => value\n",
        "const fn held<T, ...Ts>(items: tuple<...Ts>) -> list<T> => []\n",
        "const fn rejected() -> i64 {\n",
        "    let wrong = held((one(\"s\"), 1))\n",
        "    return 1\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:27 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
    let Some(Stmt::Declare {
        value: Some(wrong), ..
    }) = body(&checked, "rejected").statements.first()
    else {
        panic!("`rejected` begins with a `let`");
    };
    let hgl_analyser::Type::List { element, .. } = &wrong.ty else {
        panic!("the result keeps its list, got {:?}", wrong.ty);
    };
    assert_eq!(**element, hgl_analyser::Type::Unknown);
}

/// GEN-2, GEN-7, ERR-9: every listed type has a candidate and each gives
/// another result, so the instance says what the call gives. Nothing is
/// reported, and a call that takes the result waits with it.
#[test]
fn a_call_whose_members_give_different_results_waits() {
    let checked = module(concat!(
        "operator inspect<A, R>(value: A) -> R\n",
        "impl const fn inspect(value: bool) -> i64 => 1\n",
        "impl const fn inspect(value: str) -> str => value\n",
        "operator pick<T>(items: list<T>, other: str) -> i64\n",
        "impl const fn pick(items: list<i64>, other: str) -> i64 => 1\n",
        "const fn outer<T>(value: T) -> i64 requires T in {bool, str} {\n",
        "    let seen = inspect(value)\n",
        "    let waits = pick<i64>([1], seen)\n",
        "    return 1\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let types: Vec<_> = (body(&checked, "outer").statements.iter())
        .filter_map(|statement| match statement {
            Stmt::Declare {
                value: Some(value), ..
            } => Some(&value.ty),
            _ => None,
        })
        .collect();
    assert_eq!(
        types,
        [&hgl_analyser::Type::Hole, &hgl_analyser::Type::Hole]
    );
}

/// GEN-2, ERR-9: a call reported for a parameter that nothing says leaves no
/// hole, neither in its result nor in what it gives its callee.
#[test]
fn a_call_reported_as_unresolved_gives_its_callee_no_hole() {
    let checked = module(concat!(
        "const fn empty<T>() -> list<T> => []\n",
        "const fn rejected() -> i64 {\n",
        "    let x = empty()\n",
        "    return 1\n",
        "}\n",
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/generic.unresolved");
    let Some(Stmt::Declare { value: Some(x), .. }) = body(&checked, "rejected").statements.first()
    else {
        panic!("`rejected` begins with a `let`");
    };
    let ExprKind::Call {
        callee: Callee::Function { generics, .. },
        ..
    } = &x.kind
    else {
        panic!("the `let` holds a call, got {:?}", x.kind);
    };
    let unknown = hgl_analyser::Argument::Type(hgl_analyser::Type::Unknown);
    assert_eq!(*generics, [unknown]);
    assert!(
        !format!("{:?}", x.ty).contains("Hole"),
        "nothing waits: {:?}",
        x.ty
    );
}

/// GEN-2, ERR-9: an error in a field is the one report of a construction that
/// leaves a parameter open too, and the value then has no hole.
#[test]
fn a_construction_with_a_rejected_field_leaves_no_hole() {
    let checked = module(concat!(
        "struct Tag<T> requires T in {i64, str} { n: i64 }\n",
        "const fn rejected() -> i64 {\n",
        "    let wrong = Tag(n: \"s\")\n",
        "    return 1\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:24 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
    let Some(Stmt::Declare {
        value: Some(wrong), ..
    }) = body(&checked, "rejected").statements.first()
    else {
        panic!("`rejected` begins with a `let`");
    };
    let hgl_analyser::Type::Named { arguments, .. } = &wrong.ty else {
        panic!("the value keeps its struct, got {:?}", wrong.ty);
    };
    let unknown = hgl_analyser::Argument::Type(hgl_analyser::Type::Unknown);
    assert_eq!(*arguments, [unknown]);
}

/// ERR-7 and GEN-1: the instantiated result determines the capture's fields.
#[test]
fn a_capture_reads_the_bound_result_of_a_generic_call() {
    let checked = module(concat!(
        "fn record(value: i64) { when {} }\n",
        "fn through<R>(f: fn(i64) -> R, value: i64) -> R => f(value)\n",
        "fn plus_one(value: i64) -> i64 => value + 1\n",
        "fn failures(failure: error) -> bool { when { return true } }\n",
        "fn rejected(value: i64) {\n",
        "    let seen = capture(through, record, value)\n",
        "    let wrong = seen.value\n",
        "}\n",
        "fn accepted(value: i64) -> bool {\n",
        "    let seen = capture(through, record, value)\n",
        "    failures(seen.error)\n",
        "}\n",
        "fn valued(value: i64) -> i64 {\n",
        "    let seen = capture(through, plus_one, value)\n",
        "    seen.value\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:8:22 type/capture.output_field ERR-7"],
        "{}",
        checked.report
    );
}

/// ERR-7: both projections keep their types when a graph instance
/// resolves the first type argument of the temporal call under a capture.
#[test]
fn a_graph_instance_recovers_a_deferred_captures_output() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "fn echo<U>(value: U) -> U { when { return value } }\n",
        "fn wrapper<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let seen = capture(echo, chosen)\n",
        "    let failure = seen.error\n",
        "    let copied = seen.value\n",
        "    let direct = capture(echo, chosen).value\n",
        "    let forwarded = copied\n",
        "    return forwarded\n",
        "}\n",
        "fn admitted() -> i64 => wrapper(1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let [
        Stmt::Return {
            value: Some(call), ..
        },
    ] = body(&checked, "admitted").statements.as_slice()
    else {
        panic!("return of the concrete call");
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
    } = &call.kind
    else {
        panic!("concrete graph call");
    };
    let (_, instance) = crate::common::instance(
        &checked.program,
        (*module, *declaration),
        generics,
        requirements,
        hgl_analyser::InstanceInputs::default(),
    )
    .unwrap();
    let typed: Vec<_> = instance.locals[2..]
        .iter()
        .map(|local| (local.name.as_str(), local.ty.to_string()))
        .collect();
    assert_eq!(
        typed,
        [
            ("seen", "_".into()),
            ("failure", "error".into()),
            ("copied", "i64".into()),
            ("direct", "i64".into()),
            ("forwarded", "i64".into())
        ]
    );
}

/// ERR-7, ERR-8, GEN-7: an open no-else conditional forces operator replay.
/// Both nested and directly captured operators receive the settled operand.
#[test]
fn deferred_operators_replay_both_operands_under_capture() {
    fn operator(body: &hgl_analyser::hir::Body, direct: bool) -> &hgl_analyser::hir::Expr {
        let Some(Stmt::Declare {
            value: Some(seen), ..
        }) = body.statements.get(1)
        else {
            panic!("expected the capture declaration after chosen");
        };
        let ExprKind::Capture { call, .. } = &seen.kind else {
            panic!("expected capture, got {:?}", seen.kind);
        };
        if direct {
            return call;
        }
        let ExprKind::Call { arguments, .. } = &call.kind else {
            panic!("expected the sink call, got {:?}", call.kind);
        };
        &arguments.last().expect("sink's value operand").value
    }

    for (application, direct) in [
        ("capture(sink, combine(a, chosen))", false),
        ("capture(sink_on, a, combine(1, chosen))", false),
        ("capture(sink, combine_required(a, chosen))", false),
        ("capture(covered, a, chosen)", true),
    ] {
        let checked = module(&format!(
            "operator predicate<T>(input: T) -> bool\n\
             impl const fn predicate<T>(input: T) -> bool => true\n\
             impl fn predicate(input: i64) -> bool {{ when {{ return input > 0 }} }}\n\
             operator combine(x: i64, y: i64? = null) -> i64\n\
             impl const fn combine(x: i64, y: i64? = null) -> i64\n\
                 => x * 10 + (if y != null {{ y }} else {{ 0 }})\n\
             operator combine_required(x: i64, y: i64?) -> i64\n\
             impl const fn combine_required(x: i64, y: i64?) -> i64\n\
                 => x * 10 + (if y != null {{ y }} else {{ 0 }})\n\
             operator covered(x: i64, y: i64?) -> i64\n\
             impl fn covered(x: i64, y: i64?) -> i64 {{ when {{ return x }} }}\n\
             fn sink(v: i64) -> i64 {{ when {{ return v }} }}\n\
             fn sink_on(tick: i64, v: i64) -> i64 {{ when {{ return v + tick * 0 }} }}\n\
             fn watch<T>(a: i64, const input: T) -> i64 {{\n\
                 let chosen = if predicate(input) {{ 7 }}\n\
                 let seen = {application}\n\
                 return seen.value\n\
             }}\n\
             fn run_watch(a: i64) -> i64 => watch(a, \"s\")\n"
        ));
        assert_eq!(checked.summary(), NONE, "{application}: {}", checked.report);
        let pending = operator(body(&checked, "watch"), direct);
        let ExprKind::Call {
            callee: Callee::DeferredOperator(_),
            ..
        } = &pending.kind
        else {
            panic!("{application} must defer, got {:?}", pending.kind);
        };
        // GEN-2: nothing was reported of the result, which is to be inferred.
        assert_eq!(pending.ty, hgl_analyser::Type::Hole, "{application}");
        let Some(Stmt::Return {
            value: Some(call), ..
        }) = body(&checked, "run_watch").statements.first()
        else {
            panic!("expected a return of the concrete graph call");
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
        } = &call.kind
        else {
            panic!("expected a concrete graph call");
        };
        let program = &checked.program;
        let mut diagnostics = hgl_diagnostics::Diagnostics::new();
        common::monomorphise_with_diagnostics(program, &mut diagnostics);
        assert!(
            diagnostics.is_empty(),
            "{application} reported instance diagnostics"
        );
        let key = program.instance_key(
            (*module, *declaration),
            generics,
            requirements,
            hgl_analyser::InstanceInputs::default(),
        );
        let made = program.instance(program.instances().find(&key).expect("a settled instance"));
        let instance = made.body();
        let settled = operator(instance, direct);
        let ExprKind::Call {
            callee: Callee::Candidate { .. },
            arguments,
            ..
        } = &settled.kind
        else {
            panic!(
                "{application} must select a candidate, got {:?}",
                settled.kind
            );
        };
        assert_eq!(arguments.len(), 2, "{application}");
        let chosen = instance
            .locals
            .iter()
            .position(|local| local.name == "chosen")
            .expect("the instance has a chosen local");
        let mut reads_chosen = false;
        arguments[1].value.walk(&mut |value| {
            reads_chosen |= value.local_read() == Some(chosen);
        });
        assert!(
            reads_chosen,
            "{application} must pass chosen as its second operand"
        );
    }
}

/// ERR-7, GEN-5: a capture checked only in an instance names what it
/// covers, a statement of its own or an argument alike (#1617).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn deferred_capture_at_a_wrapper_keeps_its_report() {
    for (call, subject) in [
        ("let seen = capture(helper, input)", "`helper`"),
        ("consume((capture(helper, input)).value)", "`helper`"),
        ("capture(helper, input)", "`helper`"),
        ("consume(capture(helper, input).value)", "`helper`"),
    ] {
        let checked = module(&format!(
            "operator helper<T>(input: T) -> i64\n\
             impl const fn helper<T>(input: T) -> i64 => 5\n\
             impl fn helper(input: i64) -> i64 {{ when {{ return input }} }}\n\
             const fn consume<T>(x: T) -> i64 => 1\n\
             fn wraps<T>(const input: T) -> i64 {{\n    {call}\n    return 0\n}}\n\
             fn wiring_impl() -> i64 => wraps(\"s\")\n"
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:10:28 phase/capture.phase ERR-7"],
            "{}",
            checked.report
        );
        assert!(
            checked
                .report
                .contains(&format!("{subject} is ordinary work here")),
            "{}",
            checked.report
        );
    }
}

/// TYPE-14, TYPE-3: a null is a value of every `T?`, so a nullable struct
/// is a value of a nullable of its ancestor as it stands. ERR-12's read,
/// which raises on a null, is for a place that takes none (#2308).
#[test]
fn a_nullable_struct_is_given_to_its_ancestors_nullable_unread() {
    let checked = module(concat!(
        "abstract struct Event { id: i64 }\n",
        "struct Fill: Event { }\n",
        "const fn whole(fill: Fill?) -> Event? => fill\n",
        "const fn read(fill: Fill?) -> Event => fill\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let read = |name: &str| format!("{:?}", body(&checked, name)).contains("NullRead");
    assert!(!read("whole"));
    assert!(read("read"));

    let unrelated = module(concat!(
        "abstract struct Event { id: i64 }\n",
        "struct Other { id: i64 }\n",
        "const fn whole(other: Other?) -> Event? => other\n",
    ));
    assert_eq!(
        unrelated.summary(),
        ["m.hgl:4:44 type/type.mismatch EXPR-5"]
    );
}

/// ERR-7: "What it gives is bound with `let` and read through two
/// connections": any other use of a whole capture is a mismatch, at the
/// capture (#2268, #2293).
#[test]
fn a_whole_capture_is_a_value_of_no_place() {
    let graph = |result: &str, lines: &str| {
        module(&format!(
            "struct Quote {{ price: i64 }}\n\
             fn twice(price: i64) -> i64 {{ when {{ return price * 2 }} }}\n\
             fn sink(price: i64) {{ when {{ }} }}\n\
             fn same<T>(value: T) -> T {{ when {{ return value }} }}\n\
             fn quote(price: i64) -> {result} {{\n{lines}\n}}\n"
        ))
    };
    for (result, lines) in [
        ("i64", "return capture(twice, price)"),
        ("i64", "capture(twice, price)"),
        ("str", "return capture(twice, price)"),
        ("str", "return capture(sink, price)"),
        ("i64", "let seen = capture(twice, price)\nreturn seen"),
        ("i64", "return twice(capture(twice, price))"),
        (
            "i64",
            "let seen = capture(twice, price)\nreturn twice(seen)",
        ),
        ("i64", "return same(capture(twice, price))"),
        ("i64", "return capture(twice, price) + 1"),
        (
            "bool",
            "let seen = capture(twice, price)\nreturn seen == null",
        ),
        (
            "bool",
            "let seen = capture(twice, price)\nreturn is_ok(seen)",
        ),
        (
            "i64",
            "let seen = capture(twice, price)\nreturn if seen { 1 } else { 2 }",
        ),
        ("Quote", "return Quote(price: capture(twice, price))"),
        ("list<i64, 1>", "return [capture(twice, price)]"),
        ("i64", "let s: i64 = capture(twice, price)\nreturn s"),
        ("i64", "let seen = { capture(twice, price) }\nreturn price"),
        ("i64", "return capture(twice, price)[0]"),
        ("i64", "var seen = capture(twice, price)\nreturn price"),
        (
            "i64",
            "var seen = capture(twice, price)\nseen.value = price\nreturn seen.value",
        ),
        (
            "str",
            "var seen = capture(twice, price)\nreturn seen.banana",
        ),
        // Its name is no value either, for a second `let` among others.
        (
            "i64",
            "let seen = capture(twice, price)\nlet again = seen\nreturn price",
        ),
        (
            "i64",
            "let seen = capture(twice, price)\nlet again = (seen)\nreturn again.value",
        ),
        (
            "i64",
            "let seen = capture(twice, price)\nlet again: i64 = seen\nreturn again",
        ),
        (
            "i64",
            "let seen = capture(twice, price)\nvar again = seen\nreturn price",
        ),
        (
            "i64",
            "let seen = capture(twice, price)\nseen\nreturn price",
        ),
    ] {
        let checked = graph(result, lines);
        let summary = checked.summary();
        assert!(
            summary.len() == 1 && summary[0].ends_with("type/type.mismatch ERR-7"),
            "{lines}: {}",
            checked.report
        );
    }
    for lines in [
        "let seen = capture(twice, price)\nreturn seen.value",
        "let seen = (capture(twice, price))\nreturn (seen).value",
        "return capture(twice, price).value",
        "let seen = capture(twice, price)\nlet known = seen.value\nlet failed = seen.error\nreturn known",
        "let seen = capture(twice, price)\nreturn if price > 1 { seen.value } else { 1 }",
        "capture(sink, price)\nreturn price",
    ] {
        let checked = graph("i64", lines);
        assert_eq!(checked.summary(), NONE, "{lines}: {}", checked.report);
    }
    // Its output can settle only in an instance (GEN-7).
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "fn echo<U>(value: U) -> U { when { return value } }\n",
        "fn wrapper<T>(const input: T) -> str {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let seen = capture(echo, chosen)\n",
        "    return seen.value\n",
        "}\n",
        "fn admitted() -> str => wrapper(1)\n",
    ));
    assert_eq!(checked.summary().len(), 1, "{}", checked.report);
}

/// ERR-8, FN-3: the policy is the boundary's own wiring-time bool.
#[test]
fn capture_restart_option() {
    for (option, expected) in [
        ("restart", None),
        ("false", None),
        ("1", Some("type.mismatch")),
        ("open", Some("connection.as_constant")),
    ] {
        let checked = module(&format!(
            "fn share(x: i64) -> i64 {{ when {{ return 12 // x }} }}\n\
             fn watch(x: i64, open: bool, const restart: bool) -> i64 {{\n\
             let seen = capture{{restart: {option}}}(share, x)\n\
             return seen.value\n}}\n"
        ));
        let reports = checked.summary();
        if let Some(code) = expected {
            assert_eq!(reports.len(), 1, "{}", checked.report);
            assert!(reports[0].contains(code), "{}", checked.report);
        } else {
            assert_eq!(reports, NONE, "{}", checked.report);
            // ERR-17.3: the option precedes the callable's own raise site.
            let Stmt::Declare {
                value: Some(seen), ..
            } = &body(&checked, "watch").statements[0]
            else {
                panic!("expected the capture binding");
            };
            let ExprKind::Capture {
                call,
                named,
                restart: Some(policy),
            } = &seen.kind
            else {
                panic!("expected a capture with a restart option");
            };
            assert_eq!(call.at, seen.at);
            assert!(policy.at.span.end <= named.span.start);
            assert_eq!(named.span.end - named.span.start, 5); // share
        }
    }
}

/// EXPR-1, ERR-13, CTRL-10: the other arm gives a grouped tag its place.
#[test]
fn grouped_result_tags_take_the_other_arms_type() {
    let checked = crate::common::module(
        r#"
const fn tagged(c: bool, other: result<i64, error>, e: error) -> result<i64, error> {
    let yes = if c { (ok)(1) } else { other }
    let no = if c { ((err))(e) } else { yes }
    return no
}
"#,
    );
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// ERR-7, FN-7, FN-14. Placement settles the enclosing local and the
/// function parameter used inside a directly invoked graph.
#[test]
fn graph_captures_use_the_settled_enclosing_instance() {
    let declarations = r#"operator helper<T>(x: T) -> i64
impl const fn helper<T>(x: T) -> i64 => 3
impl fn helper(x: i64) -> i64 { when { return x } }
const fn ordinary(x: i64) -> i64 => x + 1
fn apply(f: fn(i64) -> i64?, x: i64) -> i64? => f(x)
fn wraps<T>(const input: T, x: i64) -> i64? {
    let derived = helper(input)
    return apply(fn(y: i64) => capture(ordinary, derived).value, x)
}
fn wired(step: const fn(i64) -> i64, x: i64) -> i64? =>
    (fn(y: i64) => capture(step, 3).value)(x)
"#;
    for use_site in [
        r#"fn bad_a(x: i64) -> i64? => wraps("s", x)"#,
        "fn bad_b(x: i64) -> i64? => wired(ordinary, x)",
    ] {
        let checked = module(&format!("{declarations}{use_site}\n"));
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(
            checked.findings[0].code, "phase/capture.phase",
            "{}",
            checked.report
        );
    }
}

/// ERR-7, RED-3, RED-5, MAP-1, GEN-5: `.value` and `.error` are connections, so a
/// list written out with one in it selects the temporal candidate of `reduce`
/// and `map`. The capture itself has no type, which the call does not await.
#[test]
fn a_part_of_a_capture_in_a_list_settles_the_call_around_it() {
    let uses = [
        ("i64", "reduce(dig, [v.value, a], 0)"),
        ("i64", "reduce(dig, [capture(neg, a).value, a], 0)"),
        ("i64", "reduce(dig, [neg(v.value), a], 0)"),
        ("i64", "reduce(dig, [if c { v.value } else { a }, a], 0)"),
        ("i64", "reduce(add_, [v.value, a], 0)"),
        ("i64", "reduce(tally, [v.error, v.error], 0)"),
        ("list<i64, 2>", "map(neg, [v.value, a])"),
    ];
    for (result, call) in uses {
        let checked = module(&format!(
            "fn neg(a: i64) -> i64 {{ when {{ return 0 - a }} }}
fn dig(t: i64, d: i64) -> i64 {{ when {{ return t * 10 + d }} }}
fn tally(t: i64, e: error) -> i64 {{ when {{ return t + 1 }} }}
fn f(a: i64, c: bool) -> {result} {{
    let v = capture(neg, a)
    return {call}
}}
"
        ));
        // GEN-5: over `add_` a warning says that a set reading also fits.
        assert!(
            !checked.report.contains("error["),
            "{call}: {}",
            checked.report
        );
        let Some(Stmt::Return {
            value: Some(value), ..
        }) = body(&checked, "f").statements.last()
        else {
            panic!("`f` ends in its result");
        };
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
            panic!("{call} selects a candidate: {:?}", value.kind);
        };
        let kind = checked.program.modules[*module].declarations[*declaration].kind;
        assert!(
            matches!(kind.candidate(), Some((Role::Temporal, _))),
            "{call}: {kind:?}"
        );
        assert_eq!(value.ty.to_string(), result, "{call}");
    }
}

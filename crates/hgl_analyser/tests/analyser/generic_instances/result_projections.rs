//! Payload reads and result projections in instances of a generic graph
//! (GEN-6, GEN-7, ERR-9, ERR-12).

use super::*;

/// GEN-7 and ERR-3: an instance resolves a deferred result projection
/// with the fact at that read, and a temporal tag test gives no fact.
#[test]
fn graph_instances_recheck_deferred_result_projections() {
    let source = concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "const fn sample() -> result<i64, error> => ok(1)\n",
        "fn unguarded<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { sample() }\n",
        "    return chosen.value\n",
        "}\n",
        "fn temporal_guard<T>(const input: T) -> i64 {\n",
        "    let chosen = if predicate(input) { sample() }\n",
        "    let answer = if is_ok(chosen) { chosen.value } else { 0 }\n",
        "    return answer\n",
        "}\n",
        "fn guarded<T>(const input: T) -> i64 {\n",
        "    let samples = if predicate(input) { [sample()] }\n",
        "    let chosen = samples[0]\n",
        "    if is_err(chosen) { return 0 }\n",
        "    return chosen.value\n",
        "}\n",
        "fn wrong_side<T>(const input: T) -> str {\n",
        "    let samples = if predicate(input) { [sample()] }\n",
        "    let chosen = samples[0]\n",
        "    if is_ok(chosen) { return chosen.error.message }\n",
        "    return \"\"\n",
        "}\n",
        "fn temporal_unguarded() -> i64 => unguarded(1)\n",
        "fn temporal_guarded() -> i64 => temporal_guard(1)\n",
        "fn ordinary_guarded() -> i64 => guarded(\"s\")\n",
        "fn ordinary_wrong_side() -> str => wrong_side(\"s\")\n",
    );
    // ERR-3, GEN-19b: a written read needs the same lexical fact as a dot.
    check_result_projections(source);
    check_result_projections(
        &source
            .replace("chosen.value", r#"getattr_(chosen, "value")"#)
            .replace("chosen.error", r#"getattr_(chosen, "error")"#),
    );
    check_result_projections(
        &source
            .replace(
                "chosen.value",
                r#"getattr_<result<i64, error>, i64>(name: "value", value: (chosen))"#,
            )
            .replace(
                "chosen.error",
                r#"getattr_(name: "error", value: (chosen))"#,
            ),
    );
}

fn check_result_projections(source: &str) {
    let checked = module(source);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:27:35 type/result.required_variant ERR-3",
            "m.hgl:28:33 type/result.required_variant ERR-3",
            "m.hgl:30:36 type/result.required_variant ERR-3",
        ],
        "{}",
        checked.report
    );
    let instance = instance_called_by(&checked, body(&checked, "ordinary_guarded"));
    let Some(Stmt::Return {
        value: Some(value), ..
    }) = instance.statements.last()
    else {
        panic!("the instance returns the guarded payload");
    };
    assert_eq!(value.ty.to_string(), "i64");
    assert!(matches!(
        value.kind,
        ExprKind::Payload { success: true, .. }
    ));
}

/// ERR-2 and GEN-2: inferred result bindings carry the types of both
/// the success and the error after the generic argument types settle.
#[test]
fn graph_instances_propagate_settled_result_sides() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "const fn boxed<U, E>(value: U, failure: E) -> result<U, E> => ok(value)\n",
        "fn wrapper<T>(const input: T) -> result<i64, str> {\n",
        "    let chosen = if predicate(input) { 1 }\n",
        "    let failure = if predicate(input) { \"bad\" }\n",
        "    let outcome = boxed(chosen, failure)\n",
        "    let copied = outcome\n",
        "    return copied\n",
        "}\n",
        "fn admitted() -> result<i64, str> => wrapper(1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "admitted"));
    assert_eq!(instance.locals[3].ty.to_string(), "result<i64, str>");
    assert_eq!(instance.locals[4].ty, instance.locals[3].ty);
    let Some(Stmt::Return {
        value: Some(value), ..
    }) = instance.statements.last()
    else {
        panic!("the graph returns the copied result");
    };
    assert_eq!(value.ty, instance.locals[3].ty);
}

/// ERR-4/15, GEN-7/8/19e: a deferred result connection has no implicit
/// success read for an error part. Both written types must still match in
/// the instance.
#[test]
fn graph_instances_check_settled_error_parts() {
    for (types, finding) in [
        ("error, str", "#! type/type.mismatch ERR-15"),
        ("result<error, error>, str", "#! type/type.mismatch ERR-15"),
        (
            "error, bool",
            "#! type/type.mismatch ERR-15; type/type.mismatch EXPR-5",
        ),
        (
            "result<error, str>, str",
            "#! type/result.propagation_type ERR-5",
        ),
    ] {
        let source = format!(
            r#"module m
operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool {{ when {{ return input > 0 }} }}
const fn boxed<E>(failure: E) -> result<error, E> => ok(error(message: "ok"))
fn wrapper<T>(const input: T) -> str {{
    let failure = if predicate(input) {{ error(message: "bad") }}
    let outcome = boxed(failure)
    return getattr_<{types}>(outcome, "message")
}}
fn admitted() -> str => wrapper(1) {finding}
"#
        );
        common::marked(&[("m.hgl", &source)]);
    }
}

/// GEN-7, ERR-12, CTRL-15, TYPE-7 (#2390): an instance can select either
/// an ordinary nullable payload or a connection of the same type.
#[test]
fn wrapped_selector_and_enum_argument_wait_for_the_instance_category() {
    let source = r#"
enum Side { buy, sell }
operator pick<T>(v: T) -> i64?
impl const fn pick<T>(v: T) -> i64? => 1
impl fn pick(v: i64) -> i64? { when { return v } }
fn selected<T>(x: i64, const v: T) -> i64 {
    switch pick(v) {
        case 1: return x
        default: return 2
    }
}
fn constructed<T>(const v: T) -> Side => Side(pick(v))
fn ordinary_switch(x: i64) -> i64 => selected(x, "a")
fn ordinary_enum() -> Side => constructed("a")
"#;
    let ordinary = module(source);
    assert_eq!(ordinary.summary(), NONE, "{}", ordinary.report);

    for (call, rule) in [("selected(x, 1)", "CTRL-15"), ("constructed(1)", "TYPE-7")] {
        let result = if rule == "CTRL-15" { "i64" } else { "Side" };
        let connected = module(&format!(
            "{source}fn connected(x: i64) -> {result} => {call}\n"
        ));
        let summary = connected.summary();
        assert_eq!(summary.len(), 1, "{}", connected.report);
        assert!(
            summary[0].ends_with(&format!("type/type.mismatch {rule}")),
            "{}",
            connected.report
        );
    }
}

/// GEN-7, CTRL-12 and CTRL-15: the selected input determines what a
/// deferred switch accepts as its selector and label types.
#[test]
fn graph_instances_check_settled_switch_selectors_and_labels() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "fn wrong_label<T>(const input: T) -> i64 {\n",
        "    let key = if predicate(input) { 1 }\n",
        "    switch key { case \"s\": return 1 }\n",
        "    return 0\n",
        "}\n",
        "fn right_label<T>(const input: T) -> i64 {\n",
        "    let key = if predicate(input) { 1 }\n",
        "    switch key { case 1: return 1 }\n",
        "    return 0\n",
        "}\n",
        "fn wrong_selector<T>(const input: T) -> i64 {\n",
        "    let key = if predicate(input) { 1.5 }\n",
        "    switch key { default: return 1 }\n",
        "}\n",
        "fn wrong() -> i64 => wrong_label(1)\n",
        "fn nullable() -> i64 => right_label(\"s\")\n",
        "fn temporal() -> i64 => right_label(1)\n",
        "fn fraction() -> i64 => wrong_selector(\"s\")\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:19:22 type/type.mismatch EXPR-5",
            "m.hgl:22:25 type/type.mismatch CTRL-15",
        ],
        "{}",
        checked.report
    );
}

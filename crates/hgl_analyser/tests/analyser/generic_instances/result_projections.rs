//! Reads of a settled result, its sides and its error parts in the
//! instances of a generic graph (GEN-6, ERR-9).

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

/// ERR-4/15, GEN-7/8/19e: a deferred result can project an error
/// part on success. Both written types must still match in the instance.
#[test]
fn graph_instances_check_settled_error_parts() {
    for (types, finding) in [
        ("error, str", ""),
        ("result<error, error>, str", ""),
        ("error, bool", "#! type/type.mismatch EXPR-5"),
        ("result<error, str>, str", "#! type/type.mismatch EXPR-5"),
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

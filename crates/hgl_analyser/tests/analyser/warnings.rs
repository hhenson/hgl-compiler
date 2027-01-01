//! ERR-10 and UNIT-12: the warnings of dropped values and of locals that
//! hide a declaration, and the strings `@suppress_warning` may name.

use crate::common;

use common::{marked, module};

const NONE: [&str; 0] = [];

/// Checks one file of module `m` against the marks on its lines.
#[track_caller]
fn lines(text: &str) -> common::Checked {
    marked(&[("m.hgl", &format!("module m\n{text}"))])
}

// ---- `warning.unknown` ----

/// ERR-10: "a string that is no code of the table below rejects, at the
/// string (`warning.unknown`)". A code of an error is none of them.
#[test]
fn a_suppressed_string_names_a_catalogued_warning() {
    let checked = module(concat!(
        "@suppress_warning(\"statement.no_such_warning\")\n",
        "const fn unknown() -> i64 => 1\n",
        "@suppress_warning(\"node.no_activations\")\n",
        "fn near(a: i64) { when modified([]) { } }\n",
        "@suppress_warning(\"\")\n",
        "const fn empty() -> i64 => 1\n",
        "@suppress_warning(\"type.mismatch\")\n",
        "const fn an_error() -> i64 => 1\n",
        "@suppress_warning(\"statement.no_effect\")\n",
        "const fn known() -> i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:19 name/warning.unknown ERR-10",
            "m.hgl:4:19 name/warning.unknown ERR-10",
            "m.hgl:5:24 warning/node.no_activation TIME-3",
            "m.hgl:6:19 name/warning.unknown ERR-10",
            "m.hgl:8:19 name/warning.unknown ERR-10",
        ],
        "{}",
        checked.report
    );
    assert!(checked.rejected);
    assert_eq!(checked.findings[0].primary, "\"statement.no_such_warning\"");
}

// ---- `statement.no_effect` ----

/// ERR-10: "An expression statement that holds no call, assignment, or
/// `return` at any depth has no effect, and its dropped value is a
/// warning", at the expression, wherever the statement stands.
#[test]
fn a_dropped_expression_with_no_effect_is_warned_of() {
    lines(
        r#"struct Row { qty: i64 }
const fn dropped(value: i64, row: Row, items: list<i64>) -> i64 {
    value + 1 #! warning/statement.no_effect ERR-10
    value #! warning/statement.no_effect ERR-10
    row.qty #! warning/statement.no_effect ERR-10
    [value, 2] #! warning/statement.no_effect ERR-10
    type(value) #! warning/statement.no_effect ERR-10
    if value > 1 { #! warning/statement.no_effect ERR-10
        value * 2
    }
    for item in items {
        item #! warning/statement.no_effect ERR-10
    }
    return value
}
fn node(value: i64) -> i64 {
    when {
        value #! warning/statement.no_effect ERR-10
        return value
    }
}
const fn no_result(value: i64) {
    value + 1 #! warning/statement.no_effect ERR-10
}
@suppress_warning("statement.no_effect")
const fn acknowledged(value: i64) -> i64 {
    value + 1
    return value
}
test drops {
    1 + 1 #! warning/statement.no_effect ERR-10
    assert true
}
"#,
    );
}

/// ERR-10, TYPE-18: a call inside `type(e)` never runs. A call beside
/// the query still counts, and a query used as a value is not dropped.
#[test]
fn a_type_query_does_not_run_its_operand() {
    lines(
        r#"const fn seen(x: i64) -> i64 => x
const fn check(x: i64) -> Type {
    type(seen(x)) #! warning/statement.no_effect ERR-10
    type(seen(x)) == type(x) #! warning/statement.no_effect ERR-10
    (type(seen(x)), seen(x))
    return type(seen(x))
}
"#,
    );
}

/// ERR-10, FN-7, FN-17: an arrow drops its expression under the same
/// conditions as a block, including when the parameter supplies the result.
#[test]
fn a_void_arrow_drops_its_expression() {
    lines(
        r#"const fn seen(x: i64) -> i64 => x
const fn drop_named(x: i64) => x + 1 #! warning/statement.no_effect ERR-10
const fn called(x: i64) => seen(x)
@suppress_warning("statement.no_effect")
const fn quiet(x: i64) => x + 1
const fn run_void(f: const fn(i64)) { f(1) }
const fn given() {
    run_void(fn(x: i64) => x + 1) #! warning/statement.no_effect ERR-10
    run_void(fn(x: i64) => { x + 1 }) #! warning/statement.no_effect ERR-10
    run_void(fn(x: i64) => seen(x))
}
"#,
    );
}

/// ERR-9, ERR-10, TYPE-18: a rejected query does not hide an earlier
/// dropped statement. A valid dropped query warns just once, at the query.
#[test]
fn a_rejected_query_keeps_independent_statement_warnings() {
    let checked = lines(
        r#"const fn seen(x: i64) -> i64 => x
const fn q() {
    type({
        1 + 1 #! warning/statement.no_effect ERR-10
        seen(missing) #! name/name.unknown UNIT-10
    })
    type({ #! warning/statement.no_effect ERR-10
        2 + 2
        seen(0)
    })
}
"#,
    );
    assert_eq!(checked.findings[0].primary, "1 + 1");
}

/// GEN-7, CTRL-6: the label requires both instances to be checked.
/// Only the signal needs a body reread. TYPE-12 rejects at its call.
#[track_caller]
fn check_labelled_drop(expect: &str, body: &str, expression: &str) {
    let source = format!(
        r#"fn drop_one<const k: i64, T>(x: T, n: i64) -> i64{expect}
{{
    when {{
        {body}
        switch n {{
            case k: return 1
            default: return 0
        }}
    }}
}}
fn bad(t: signal, n: i64) -> i64 => drop_one<0>(t, n) #! type/type.not_ordinary TYPE-12
"#
    );
    let rejected = lines(&source.replace(" #! warning/statement.no_effect ERR-10", ""));
    assert_eq!(rejected.findings[0].primary, "drop_one<0>(t, n)");
    // EXPR-5, ERR-9: the switch still forces an instance for an
    // ill-typed call. Only a fitting call can validate its drops.
    let wrong =
        "fn wrong(v: i64) -> i64 => drop_one<0, i64>(v, true) #! type/type.mismatch EXPR-5\n";
    let invalid = format!("{source}{wrong}");
    lines(&invalid.replace(" #! warning/statement.no_effect ERR-10", ""));
    let good = "fn good(v: i64, n: i64) -> i64 => drop_one<0, i64>(v, n)\n";
    let mixed = format!("{source}{good}");
    for both in [format!("{mixed}{wrong}"), format!("{invalid}{good}")] {
        assert_eq!(lines(&both).findings[0].primary, expression);
    }
    let checked = lines(&mixed);
    assert_eq!(checked.findings[0].primary, expression);
    // GEN-1a, GEN-7o, TYPE-12: T is a whole temporal input either way.
    // Only reading the payload fails, at the call making the instance.
    let explicit = mixed.replace("drop_one<0>", "drop_one<0, signal>");
    let checked = lines(&explicit);
    assert_eq!(checked.findings[0].primary, expression);
    assert_eq!(checked.findings[1].primary, "drop_one<0, signal>(t, n)");
}

/// GEN-7, ERR-10: without a generic label the scalar call needs no
/// instance. Only the signal enters the table and rejects (TYPE-12).
#[track_caller]
fn check_shared_drop(expect: &str, body: &str, expression: &str) {
    let plain = format!(
        r#"fn drop_one<T>(x: T, n: i64) -> i64{expect}
{{
    when {{
        {body}
        return n
    }}
}}
fn bad(t: signal, n: i64) -> i64 => drop_one(t, n) #! type/type.not_ordinary TYPE-12
"#
    );
    let rejected = plain.replace(" #! warning/statement.no_effect ERR-10", "");
    lines(&rejected);
    // ERR-9: a second, ill-typed call does not validate the dropped value.
    lines(&format!(
        "{rejected}fn wrong(v: i64) -> i64 => drop_one(v, true) #! type/type.mismatch EXPR-5\n"
    ));
    // EXPR-5: the mismatch labels the valid scalar call itself.
    // Only the consumer rejects its result.
    let consumer = lines(&format!(
        "{plain}fn need(flag: bool) -> bool => flag\n\
         fn use_it(v: i64, n: i64) -> bool => need(drop_one(v, n)) #! type/type.mismatch EXPR-5\n"
    ));
    assert_eq!(consumer.findings[0].primary, expression);
    assert_eq!(consumer.findings[2].primary, "drop_one(v, n)");
    // GEN-7, ERR-9: the error labels the outer call, which contains
    // the entire successful call. Only the outer call rejects.
    let nested = plain.replace(
        "fn bad(t: signal, n: i64) -> i64 => drop_one(t, n)",
        "fn both(t: signal, v: i64, n: i64) -> i64 => drop_one(t, drop_one(v, n))",
    );
    let checked = lines(&nested);
    assert_eq!(checked.findings[0].primary, expression);
    assert_eq!(checked.findings[1].primary, "drop_one(t, drop_one(v, n))");
    // GEN-7: a call reached through a relay can reuse the body too.
    lines(&format!(
        "{plain}fn relay<T>(v: T, n: i64) -> i64 => drop_one(v, n)\n\
         fn good(v: i64, n: i64) -> i64 => relay(v, n)\n"
    ));
    let checked = lines(&format!(
        "{plain}fn good(v: i64, n: i64) -> i64 => drop_one(v, n)\n"
    ));
    assert_eq!(checked.findings[0].primary, expression);
    assert_eq!(checked.findings[1].primary, "drop_one(t, n)");
    let program = &checked.program;
    let instances = program.instances();
    let calls = instances.instances().iter().filter(|instance| {
        let (module, index) = instance.key().declaration;
        program.modules[module].declarations[index].name == "drop_one"
    });
    assert_eq!(calls.count(), 1);
}

/// GEN-7, CTRL-6, EXPR-5: the same scalar instance can be made by
/// callers whose arguments fit and by callers whose arguments fail.
#[test]
fn a_reused_body_needs_a_fitting_call() {
    check_hook(check_labelled_drop);
}

/// FN-20, GEN-7, EXPR-5: the same applies to a reread condition.
#[test]
fn a_reread_condition_needs_a_fitting_call() {
    check_condition(check_labelled_drop);
}

/// ERR-9, ERR-10, EXPR-1: when an instance keeps the declaration body,
/// it also keeps the written expression a hook drops, grouping included.
#[test]
fn a_reused_body_keeps_its_dropped_expressions() {
    check_hook(check_shared_drop);
}

fn check_hook(check: fn(&str, &str, &str)) {
    for value in ["(x)", "x"] {
        check(
            "",
            &format!("{value} #! warning/statement.no_effect ERR-10"),
            value,
        );
    }
}

/// FN-20, ERR-9, ERR-10: a condition reads its own statements even if
/// the instance reuses the declaration body.
#[test]
fn an_instance_keeps_the_dropped_expressions_of_its_expectations() {
    check_condition(check_shared_drop);
}

fn check_condition(check: fn(&str, &str, &str)) {
    for value in ["(x)", "x"] {
        let expect = format!(
            r#"
    expect {{
        {value} #! warning/statement.no_effect ERR-10
        true
    }} raises "numeric.out_of_range""#
        );
        check(&expect, "", value);
    }
}

/// FN-20, CTRL-16, GEN-7: only the instance checks the binding. UNIT-12
/// still applies when an unrelated error rejects the condition (ERR-9).
#[test]
fn a_rejected_condition_keeps_its_known_binding_types() {
    for initializer in [
        "missing",
        "{ #! warning/name.hides_declaration UNIT-12
                let bad = missing
                1
            }",
    ] {
        lines(&format!(
            r#"const fn helper(x: i64) -> i64 => x
const fn selected<T>(x: T) -> i64
    expect {{
        if T is i64 {{
            let helper = {initializer}
        }}
        true
    }} raises "numeric.out_of_range"
=> if T is i64 {{ 1 }} else {{ 0 }}
const USED: i64 = selected(1) #! name/name.unknown UNIT-10
"#
        ));
    }
}

/// GEN-7, EXPR-1, ERR-10: the successful pack drops the grouped
/// expression even though the signal pack rejects its payload (TYPE-12).
#[test]
fn a_checked_pack_drops_the_grouped_expression() {
    let checked = lines(
        r#"fn grouped<...As>(items: ...As) {
    when { (items[0]) } #! warning/statement.no_effect ERR-10
}
fn relay(tick: signal) { grouped(tick, 0) } #! type/type.not_ordinary TYPE-12
fn relay_value(value: i64) { grouped(value, 0) }
"#,
    );
    assert_eq!(checked.findings[0].primary, "(items[0])");
}

/// GEN-7, CTRL-16, ERR-10: the successful instance drops the whole
/// conditional even though its checked body holds only the selected arm.
#[test]
fn a_checked_instance_drops_the_folded_conditional() {
    let checked = lines(
        r#"const fn drop_if<T>(x: T) => if T is i64 { missing } else { 0 } #! warning/statement.no_effect ERR-10
const fn use_it() { drop_if(1) } #! name/name.unknown UNIT-10
const fn use_text() { drop_if("ok") }
"#,
    );
    assert_eq!(
        checked.findings[0].primary,
        "if T is i64 { missing } else { 0 }"
    );
}

// CTRL-16, GEN-7: the i64 reading rejects the conditional. Only
// another reading that drops a value can establish ERR-10.
const FOLDED: &str = r#"const fn f<T>(x: T, n: i64) => if T is i64 { missing } else { 0 } #! warning/statement.no_effect ERR-10
const fn bad() { f(1, 0) } #! name/name.unknown UNIT-10
"#;

const FITTING_CALL: &str = "const fn good() { f(\"ok\", 1) }\n";

/// EXPR-5, ERR-9: an invalid call can select a value arm. Only a
/// fitting caller can use that instance to establish the drop.
#[track_caller]
fn check_folded_call(argument: &str) {
    let source = format!(
        "{FOLDED}const fn wrong() {{ f(\"ok\", {argument}) }} #! type/type.mismatch EXPR-5\n"
    );
    lines(&source.replace(" #! warning/statement.no_effect ERR-10", ""));
    lines(&format!("{source}{FITTING_CALL}"));
}

/// ERR-9, ERR-10: a selected value alone does not establish the drop.
#[test]
fn a_folded_drop_needs_a_fitting_call() {
    check_folded_call("true");
}

/// UNIT-10, EXPR-5: the call includes the module alias even though
/// the callee's name starts after it.
#[test]
fn a_qualified_call_with_bad_arguments_cannot_restore_a_drop() {
    let library = format!("module lib\nexport {FOLDED}");
    let wrong = r#"module m
use lib as l
const fn wrong() { l::f("ok", true) } #! type/type.mismatch EXPR-5
"#;
    marked(&[
        (
            "lib.hgl",
            &library.replace(" #! warning/statement.no_effect ERR-10", ""),
        ),
        ("m.hgl", wrong),
    ]);
    marked(&[
        ("lib.hgl", &library),
        (
            "m.hgl",
            &format!("{wrong}{}", FITTING_CALL.replace("f(", "l::f(")),
        ),
    ]);
}

/// CTRL-10, EXPR-5: the tail supplies the argument, even when a
/// recovery type on the enclosing block matches the parameter.
#[test]
fn a_block_argument_needs_a_fitting_tail() {
    check_folded_call("{ true }");
    check_folded_call("{ { true } }");
    check_folded_call("if true { true } else { 1 }");
}

/// ERR-9, CTRL-10: an error in an earlier statement is independent
/// of the value the block gives the call.
#[test]
fn a_block_argument_keeps_a_fitting_tail_after_an_error() {
    lines(&format!(
        r#"{FOLDED}const fn caller() {{ f("ok", {{
    let invalid: i64 = true #! type/type.mismatch EXPR-5
    1
}}) }}
"#
    ));
}

/// ERR-9, EXPR-5: a rejected argument of the call in the tail does
/// not change the type of the tail's own result.
#[test]
fn a_nested_argument_error_leaves_the_block_result_intact() {
    lines(&format!(
        r#"{FOLDED}const fn keep(n: i64) -> i64 => n
const fn caller() {{ f("ok", {{ keep(true) }}) }} #! type/type.mismatch EXPR-5
"#
    ));
}

/// GEN-7, CTRL-16, ERR-10: a rejection discovered while reading a
/// selected branch leaves the fitting root call's drop warning on
/// the whole conditional.
#[test]
fn a_late_rejection_keeps_an_earlier_fitting_caller() {
    let relay = r#"const fn relay<U>(u: U) { if U is i64 { f("ok", true) } }
const fn wrong() { relay(1) } #! type/type.mismatch EXPR-5
"#;
    for callers in [
        format!("{FITTING_CALL}{relay}"),
        format!("{relay}{FITTING_CALL}"),
    ] {
        let checked = lines(&format!("{FOLDED}{callers}"));
        assert_eq!(
            checked.findings[0].primary,
            "if T is i64 { missing } else { 0 }"
        );
    }
    lines(&format!("{FOLDED}{relay}").replace(" #! warning/statement.no_effect ERR-10", ""));
}

/// ERR-9, ERR-10, GEN-7: an error elsewhere in an instance leaves the
/// conditional it checked and dropped intact (CTRL-16).
#[test]
fn a_later_error_does_not_discard_an_earlier_drop() {
    let checked = lines(
        r#"const fn f<T>(x: T) {
    if T is i64 { missing } else { 0 } #! warning/statement.no_effect ERR-10
    if T is str { let bad = absent }
}
const fn a() { f(1) } #! name/name.unknown UNIT-10
const fn b() { f("ok") } #! name/name.unknown UNIT-10
"#,
    );
    assert_eq!(
        checked.findings[0].primary,
        "if T is i64 { missing } else { 0 }"
    );
}

/// FN-20, ERR-9, ERR-10: failure of a later statement discards the
/// condition's typed body, but not the earlier value it dropped.
#[test]
fn a_rejected_condition_keeps_an_independent_drop() {
    lines(
        r#"const fn f<T>(x: T) -> i64
    expect {
        if T is i64 { missing } else { 0 } #! warning/statement.no_effect ERR-10
        if T is str { let bad = absent }
        true
    } raises "numeric.out_of_range"
=> if T is i64 { 1 } else { 0 }
const A: i64 = f(1) #! name/name.unknown UNIT-10
const B: i64 = f("ok") #! name/name.unknown UNIT-10
"#,
    );
}

/// CTRL-10, CTRL-16, ERR-9, ERR-10: the only successful reading
/// ends in a declaration. It has no value to drop.
#[test]
fn a_folded_branch_without_a_value_does_not_restore_a_warning() {
    lines(
        r#"const fn drop_if<T>(x: T) => if T is i64 { missing } else { let n = 0 }
const fn use_it() { drop_if(1) } #! name/name.unknown UNIT-10
const fn use_text() { drop_if("ok") }
"#,
    );
}

/// ERR-9, ERR-10, GEN-7: the call reports the rejection of the arrow,
/// but the original error site still belongs to the dropped expression.
#[test]
fn a_rejected_instance_arrow_does_not_also_warn() {
    lines(
        r#"const fn drop_if<T>(x: T) => if T is i64 { missing } else { 0 }
const fn use_it() { drop_if(1) } #! name/name.unknown UNIT-10
const fn drop_ok<T>(x: T) => if T is i64 { 1 } else { 0 } #! warning/statement.no_effect ERR-10
"#,
    );
}

/// TYPE-18, FN-7, FN-17, ERR-10: the type query uses the call's result,
/// but its callback's own tail can still be a dropped statement.
#[test]
fn a_void_callback_in_a_query_drops_its_tail() {
    lines(
        r#"const fn invoke(f: const fn(i64)) -> i64 {
    f(1)
    return 0
}
const fn keep(f: const fn(i64) -> i64) -> i64 => f(1)
const fn q() -> Type => type(invoke(fn(x) => x + 1)) #! warning/statement.no_effect ERR-10
const fn used() -> Type => type(keep(fn(x) => x + 1))
@suppress_warning("statement.no_effect")
const fn quiet() -> Type => type(invoke(fn(x) => x + 1))
"#,
    );
}

/// ERR-10: "A call is not reported, nor is a block or an `if` that
/// assigns." A block's result is no dropped value (FN-7), and an
/// expression evaluated for the error it raises (TST-10) is not either.
#[test]
fn a_call_an_assignment_and_a_result_are_not_warned_of() {
    lines(
        r#"const fn seen(value: i64) -> i64 => value
const fn called(value: i64) -> i64 {
    seen(value)
    seen(value) + 1
    var last = 0
    if value > 1 { last = value } else { last = 2 }
    if value > 5 { return 5 }
    if value > 6 { value } else { return 6 }
    if seen(value) > 1 { value }
    value + last
}
const fn chosen(value: i64) -> i64 {
    if value > 1 { value } else { 0 }
}
test evaluated_for_its_error {
    assert raises("numeric.division_by_zero") { 7 // 0 }
}
"#,
    );
}

/// ERR-10, CTRL-6: a `switch` is a statement wherever it stands, so the value
/// its case ends in is dropped, under an `if` as beside it.
#[test]
fn a_switch_drops_what_its_cases_end_in() {
    lines(
        r#"const fn seen(value: i64) -> i64 => value
const fn under_an_if(c: bool, x: i64) -> i64 {
    if c {
        switch x {
            case 1:
                x + 1 #! warning/statement.no_effect ERR-10
            default:
                x + 2 #! warning/statement.no_effect ERR-10
        }
    }
    return x
}
const fn under_an_else(c: bool, x: i64) -> i64 {
    if c { seen(x) } else {
        if x > 2 {
            switch x {
                case 1:
                    seen(x)
                default:
                    x + 2 #! warning/statement.no_effect ERR-10
            }
        }
    }
    return x
}
const fn beside(x: i64) -> i64 {
    switch x {
        case 1:
            x + 1 #! warning/statement.no_effect ERR-10
        default:
            seen(x)
    }
    return x
}
const fn with_effects(c: bool, x: i64) -> i64 {
    var last = 0
    if c {
        switch x {
            case 1:
                last = 1
            case 2:
                return 2
            default:
                if x > 5 { x } else { last = 3 }
        }
    }
    return last
}
@suppress_warning("statement.no_effect")
const fn acknowledged(c: bool, x: i64) -> i64 {
    if c {
        switch x {
            default:
                x + 2
        }
    }
    return x
}
"#,
    );
}

/// ERR-10, FN-7, FN-17: the last expression of an anonymous function's block
/// is a statement where the function gives no result, as the parameter it is
/// given to says, and is what it returns where it gives one.
#[test]
fn an_anonymous_function_with_no_result_drops_its_last_expression() {
    lines(
        r#"const fn seen(value: i64) -> i64 => value
const fn run_void(f: const fn(i64)) { f(1) }
const fn run_value(f: const fn(i64) -> i64) -> i64 => f(1)
const fn given() {
    run_void(fn(x: i64) { x + 1 }) #! warning/statement.no_effect ERR-10
    run_void((fn(x: i64) { x + 2 })) #! warning/statement.no_effect ERR-10
    run_void(fn(x: i64) {
        x + 3 #! warning/statement.no_effect ERR-10
        seen(x)
    })
    run_void(fn(x: i64) {
        run_void(fn(y: i64) { y + 1 }) #! warning/statement.no_effect ERR-10
    })
    run_void(fn(x: i64) { seen(x) })
    run_void(fn(x: i64) { if x > 1 { seen(x) } })
}
const fn results() -> i64 {
    let first = run_value(fn(x: i64) { x + 1 })
    let second = run_value(fn(x: i64) -> i64 { x + 1 })
    let third = run_value(fn(x) => x + 1)
    let fourth = (fn(x: i64) { x + 1 })(7)
    return first + second + third + fourth
}
const fn in_a_default(n: i64 = run_value(fn(x: i64) { x + 1 })) -> i64 => n
@suppress_warning("statement.no_effect")
const fn acknowledged() { run_void(fn(x: i64) { x + 1 }) }
test drops {
    run_void(fn(x: i64) { x + 1 }) #! warning/statement.no_effect ERR-10
    assert results() == 14
}
"#,
    );
}

/// ERR-10, FN-7, FN-17, GEN-7: a callback typed only in a selected generic
/// branch drops its tail if its parameter expects no result.
#[test]
fn callbacks_in_a_selected_generic_branch_use_their_instance_results() {
    let checked = lines(
        r#"const fn run_void(f: const fn(i64)) { f(1) }
const fn run_value(f: const fn(i64) -> i64) -> i64 => f(1)
const fn selected<T>(x: T) -> i64 {
    if T is i64 {
        run_void(fn(n: i64) { n + 1 }) #! warning/statement.no_effect ERR-10
        return run_value(fn(n: i64) { n + 2 })
    }
    return 0
}
const fn use_it() -> i64 => selected(1)
"#,
    );
    assert_eq!(checked.findings[0].primary, "n + 1");
}

/// ERR-10, FN-7, FN-20, GEN-7: a successful expectation retains the
/// callback typed in its selected generic branch.
#[test]
fn a_callback_in_an_instance_expectation_drops_its_tail() {
    let checked = lines(
        r#"const fn run_void(f: const fn(i64)) { f(1) }
const fn selected<T>(x: T) -> i64
    expect {
        if T is i64 {
            run_void(fn(n: i64) { n + 1 }) #! warning/statement.no_effect ERR-10
        }
        true
    } raises "numeric.out_of_range"
=> if T is i64 { 1 } else { 0 }
const USED: i64 = selected(1)
"#,
    );
    assert_eq!(checked.findings[0].primary, "n + 1");
}

/// ERR-10, FN-7, UNIT-8, CTRL-16: a callback in a default's selected arm is
/// typed only for the call that leaves the default out.
#[test]
fn a_callback_in_a_default_read_for_a_call_drops_its_tail() {
    let checked = lines(
        r#"const fn run_void(f: const fn(i64)) { f(1) }
const fn run_value(f: const fn(i64) -> i64) -> i64 => f(1)
const fn chosen<T>(x: T, d: i64 = if T is i64 {
    run_void(fn(n: i64) { n + 1 }) #! warning/statement.no_effect ERR-10
    run_value(fn(n: i64) { n + 2 })
} else { 4 }) -> i64 => d
const fn use_it() -> i64 => chosen(1)
"#,
    );
    assert_eq!(checked.findings[0].primary, "n + 1");
}

/// ERR-10, FN-7, FN-17c: a lambda called where it is written returns its last
/// expression, in a selected generic branch too. A callback inside it that
/// gives no result still drops its own.
#[test]
fn a_directly_called_lambda_in_a_selected_branch_returns_its_tail() {
    let checked = lines(
        r#"const fn run_void(f: const fn(i64)) { f(1) }
const fn selected<T>(x: T) -> i64 {
    if T is i64 {
        (fn(n: i64) { if n > 1 { n + 1 } })(1)
        (fn(n: i64) { run_void(fn(m: i64) { m + 2 }) })(1) #! warning/statement.no_effect ERR-10
        return (fn(n: i64) { n + 3 })(1)
    }
    return 0
}
const fn use_it() -> i64 => selected(1)
"#,
    );
    assert_eq!(checked.findings[0].primary, "m + 2");
}

/// ERR-10, CTRL-5: the `return` in an anonymous function that is written and
/// not called is no effect of the statement it stands in. One that is called
/// stands in a call. Where the function itself is checked, that it is read as
/// a value is the report (FN-17, ERR-9).
#[test]
fn an_uncalled_anonymous_function_has_no_effect() {
    lines(
        r#"struct Round { radius: f64 }
const fn seen(value: i64) -> i64 => value
const fn untaken<T>(x: T) -> i64 {
    if T is Round {
        fn(y: i64) -> i64 { return y } #! warning/statement.no_effect ERR-10
        fn(y: i64) -> i64 { return seen(y) } #! warning/statement.no_effect ERR-10
        (fn(y: i64) -> i64 { return y })(1)
    }
    return 0
}
const fn checked() -> i64 {
    fn(y: i64) -> i64 { return y } #! type/function.value FN-17
    (fn(y: i64) -> i64 { return y })(1)
    return 0
}
const USED: i64 = untaken(1)
"#,
    );
}

/// ERR-10, SVC-10: an adaptor returns nothing, so the expression its body
/// ends in is a statement.
#[test]
fn an_adaptor_drops_its_last_expression() {
    lines(
        r#"feed out() -> i64
feed other() -> i64
fn src() -> i64 => 1
adaptor a serves out {
    1 + 2 #! warning/statement.no_effect ERR-10
    out = src()
    1 + 1 #! warning/statement.no_effect ERR-10
}
adaptor b serves other { other = src() }
"#,
    );
}

/// ERR-10, UNIT-14: so is a statement of a block among the values an
/// application's own statements write: a `put`, a `bind` and the run
/// statement.
#[test]
fn an_applications_statements_are_checked() {
    marked(&[
        (
            "lib.hgl",
            r#"module lib
export feed ticks() -> i64
fn quiet(x: i64) -> i64 { when valid(x) { } }
export adaptor fix{limit: i64} serves ticks { ticks = quiet(limit) }
export fn entry(const n: i64) -> i64 => ticks()
"#,
        ),
        (
            "live.hgl",
            r#"application live
use lib::{fix, entry}
inject global_state
put(global_state, "limit", {
    1 + 1 #! warning/statement.no_effect ERR-10
    2
})
bind fix{limit: {
    1 + 2 #! warning/statement.no_effect ERR-10
    3
}}
run entry({
    1 + 3 #! warning/statement.no_effect ERR-10
    4
})
"#,
        ),
    ]);
}

/// ERR-9: what is reported of an expression says more than that its
/// value is dropped.
#[test]
fn a_rejected_expression_is_not_also_warned_of() {
    let checked =
        module("const fn wrong(value: i64) -> i64 {\n    value + true\n    return value\n}\n");
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert!(checked.rejected);
    // LEX-6: `1` is what the line above lacks.
    let broken = common::check_broken(&[(
        "m.hgl",
        "module m\nconst fn split(sum: i64) -> i64 {\n    let half = sum //\n\n        1\n    return half\n}\n",
    )]);
    assert_eq!(broken.front_end_findings.len(), 1, "{}", broken.report);
    assert_eq!(broken.summary(), NONE, "{}", broken.report);
}

// ---- `name.hides_declaration` ----

/// UNIT-12: "A local that so hides a name, whichever statement declares it,
/// `let`, `var`, `state`, `cache` or `inject`, is a warning
/// (`name.hides_declaration`), whichever of the three it hides". A
/// parameter, an iteration binding and a generic parameter are not warned
/// of.
#[test]
fn a_local_that_hides_a_declaration_is_warned_of() {
    marked(&[
        (
            "lib.hgl",
            "module lib\nexport const fn shared() -> i64 => 1\n",
        ),
        (
            "m.hgl",
            r#"module m
use lib::{shared}
use lib as dep
export const scale: i64 = 2
const clock: i64 = 5
const fn rescaled() -> i64 {
    let before = scale
    let scale = scale + 1 #! warning/name.hides_declaration UNIT-12
    return before + scale
}
const fn varied() -> i64 {
    var scale = 7 #! warning/name.hides_declaration UNIT-12
    scale += 1
    return scale
}
const fn prelude_local() -> str {
    let format = "local" #! warning/name.hides_declaration UNIT-12
    return format
}
const fn imported() -> i64 {
    let shared = 3 #! warning/name.hides_declaration UNIT-12
    let dep = 4 #! warning/name.hides_declaration UNIT-12
    return shared + dep
}
@suppress_warning("name.hides_declaration")
const fn quiet() -> i64 {
    let scale = 3
    return scale
}
const fn parameter(scale: i64) -> i64 => scale
const fn generic<const scale: i64>() -> i64 => scale
fn kept(tick: i64) -> i64 {
    state before: i64 = scale
    state scale: i64 = scale + 1 #! warning/name.hides_declaration UNIT-12
    when { return before * 10 + scale }
}
fn rebuilt(tick: i64) -> i64 {
    cache scale: i64 = scale * 2 #! warning/name.hides_declaration UNIT-12
    when { return scale }
}
fn timed(tick: i64) -> i64 {
    state before: i64 = clock
    inject clock #! warning/name.hides_declaration UNIT-12
    when { return before }
}
fn swept(tick: i64) -> i64 {
    when {
        var total = 0
        for scale in [1, 2] { total = total + scale }
        return total
    }
}
"#,
        ),
    ]);
}

/// UNIT-12: a binding of a function type that takes a function's name "is a
/// warning (`name.hides_function`), the one warning it then has"; a local
/// that is a value takes the same name with the other warning.
#[test]
fn a_binding_that_hides_a_function_has_one_warning() {
    lines(
        r#"const fn helper(value: i64) -> i64 => value + 1
const fn called(helper: const fn(i64) -> i64) -> i64 => helper(1) #! warning/name.hides_function UNIT-12
const fn of_a_value(value: i64) -> i64 {
    let helper = value #! warning/name.hides_declaration UNIT-12
    return helper
}
"#,
    );
}

/// ERR-9, UNIT-12, FN-17: a rejected initializer does not establish a
/// value binding that hides the function. A different binding still can.
#[test]
fn a_rejected_binding_does_not_also_warn_that_it_hides_a_function() {
    lines(
        r#"const fn helper(x: i64) -> i64 => x
const LIMIT: i64 = 1
const fn named() {
    let helper = helper #! type/function.value FN-17
}
const fn literal() {
    let helper = fn(y: i64) -> i64 => y #! type/function.value FN-17
}
const fn missing() {
    let helper = unknown_symbol #! name/name.unknown UNIT-10
    let LIMIT = unknown_limit #! name/name.unknown UNIT-10
    let named = 1 #! warning/name.hides_declaration UNIT-12
}
"#,
    );
}

/// UNIT-12, ERR-9: a separate error in a block need not prevent typing
/// its result. Keep the known binding from a direct call (TYPE-18) and
/// a selected generic branch (CTRL-16).
#[test]
fn a_known_binding_in_a_direct_call_or_instance_still_hides_a_function() {
    lines(
        r#"const fn helper(x: i64) -> i64 => x
const fn direct() -> Type {
    return type((fn(x: i64) -> i64 {
        let helper = { #! warning/name.hides_declaration UNIT-12
            let bad = missing #! name/name.unknown UNIT-10
            x
        }
        return helper
    })(1))
}
const fn selected<T>(x: T) -> i64 {
    if T is i64 {
        let helper = { #! warning/name.hides_declaration UNIT-12
            let bad = missing
            1
        }
        return helper
    }
    return 0
}
const USED: i64 = selected(1) #! name/name.unknown UNIT-10
const fn rejected<T>(x: T) -> i64 {
    if T is i64 {
        let helper = missing
    }
    return 0
}
const ALSO_USED: i64 = rejected(1) #! name/name.unknown UNIT-10
"#,
    );
}

/// GEN-7, CTRL-16, TYPE-18, UNIT-12: the instance alone reads the direct
/// call inside the query. Its local has a type despite the other error.
#[test]
fn a_direct_call_in_an_instance_query_keeps_its_binding_type() {
    lines(
        r#"const fn helper(x: i64) -> i64 => x
const fn direct<T>(n: T) -> Type {
    if T is i64 {
        return type((fn(x: i64) -> i64 {
            let helper = { #! warning/name.hides_declaration UNIT-12
                let bad = missing
                x
            }
            return helper
        })(1))
    }
    return type(n)
}
const fn use_it() -> Type => direct(1) #! name/name.unknown UNIT-10
"#,
    );
}

/// ERR-9, UNIT-12, TYPE-18: keep a query's known binding type without
/// treating the rejected binding alongside it as a value.
#[test]
fn a_query_keeps_known_local_types_for_hiding_warnings() {
    lines(
        r#"const LIMIT: i64 = 1
const OTHER: i64 = 2
const fn q() -> Type {
    return type({
        let LIMIT = { #! warning/name.hides_declaration UNIT-12
            let bad = missing #! name/name.unknown UNIT-10
            1
        }
        let OTHER = absent #! name/name.unknown UNIT-10
        LIMIT
    })
}
"#,
    );
}

/// UNIT-12: so has a value that takes a function's name in code no typed body
/// holds: a branch no call selects (CTRL-16), a loop with no pass (CTRL-15)
/// and a generic temporal declaration that nothing instantiates.
#[test]
fn a_local_that_was_not_read_is_warned_of() {
    lines(
        r#"struct Round { radius: f64 }
const fn helper(x: i64) -> i64 => x + 1
operator scaled(x: i64) -> i64
const LIMIT: i64 = 4
const fn in_type_branch<T>(x: T) -> i64 {
    if T is Round {
        let helper = 2 #! warning/name.hides_declaration UNIT-12
        var scaled: i64 = 3 #! warning/name.hides_declaration UNIT-12
        let LIMIT = 5 #! warning/name.hides_declaration UNIT-12
        return helper + scaled + LIMIT
    }
    return 0
}
const USED: i64 = in_type_branch(1)
const fn from_values<T>(x: T, n: i64) -> i64 {
    if T is Round {
        let helper = LIMIT #! warning/name.hides_declaration UNIT-12
        let scaled = n #! warning/name.hides_declaration UNIT-12
        return helper + scaled
    }
    return 0
}
const fn of_a_call<T>(x: T) -> i64 {
    if T is Round {
        let helper = helper(1) #! warning/name.hides_declaration UNIT-12
        return helper
    }
    return 0
}
fn no_pass(x: i64) -> i64 {
    for i in 0..<0 {
        let helper = 2 #! warning/name.hides_declaration UNIT-12
    }
    return x
}
fn never_made<T>(x: T) -> T {
    let helper = 2 #! warning/name.hides_declaration UNIT-12
    return x
}
fn never_run<T>(x: T) -> T {
    state helper: i64 = 0 #! warning/name.hides_declaration UNIT-12
    cache scaled: i64 = 0 #! warning/name.hides_declaration UNIT-12
    when { return x }
}
@suppress_warning("name.hides_declaration")
const fn quiet<T>(x: T) -> i64 {
    if T is Round {
        let helper = 2
        return helper
    }
    return 0
}
"#,
    );
}

/// UNIT-12, FN-17: a local written as a function has not that warning, whose
/// place `name.hides_function` has. Such a local rejects where it is read
/// (`function.value`), so only code that is not read holds one.
#[test]
fn a_local_that_was_not_read_and_is_written_as_a_function_is_not_warned_of() {
    lines(
        r#"struct Round { radius: f64 }
const fn helper(x: i64) -> i64 => x + 1
const fn same<T>(x: T) -> T => x
const fn by_name<T>(x: T, f: const fn(i64) -> i64) -> i64 {
    if T is Round {
        let helper = helper
        let same = f
    }
    return 0
}
const fn by_form<T>(x: T) -> i64 {
    if T is Round {
        let helper = fn(y: i64) -> i64 => y
        let same = helper
    }
    return 0
}
const fn by_arguments<T>(x: T) -> i64 {
    if T is Round {
        let first = same<i64>
        let helper = (first)
        let same = same<i64>
    }
    return 0
}
"#,
    );
}

/// UNIT-12, FN-20: so has a local of an `expect` condition's block, whether
/// what it hides is a function or a constant.
#[test]
fn a_local_of_an_expected_condition_is_warned_of() {
    lines(
        r#"errors { "order.lot" }
const fn helper(value: i64) -> i64 => value + 1
const limit: i64 = 5
const fn checked(x: i64) -> i64
    expect ({
        let helper = x #! warning/name.hides_declaration UNIT-12
        let limit = 0 #! warning/name.hides_declaration UNIT-12
        helper > limit
    }) raises "order.lot"
=> x
"#,
    );
}

/// TST-1, UNIT-12: a test-scope helper's local hides a declaration of the
/// test scope; production code sees none to hide (TST-2).
#[test]
fn a_local_hides_a_test_declaration_only_where_it_is_seen() {
    let checked = module(
        "test {\n    const fn helper() -> i64 => 1\n    const fn uses() -> i64 {\n        let helper = 2\n        return helper\n    }\n}\nconst fn free() -> i64 {\n    let helper = 1\n    return helper\n}\n",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:13 warning/name.hides_declaration UNIT-12"],
        "{}",
        checked.report
    );
    assert_eq!(module("const fn plain() -> i64 => 1\n").summary(), NONE);
}

// ---- `switch.return_value` ----

/// The constants that the labels of the tests below can name.
const LABEL_NAMES: &str = "const case: i64 = 7\nconst default: i64 = 3\n";

/// Checks `text` beside [`LABEL_NAMES`].
#[track_caller]
fn labels(text: &str) -> common::Checked {
    lines(&format!("{LABEL_NAMES}{text}"))
}

/// A node `chosen` whose hook is the one line `switch`.
fn hook(switch: &str) -> String {
    format!("fn chosen(x: i64) -> i64 {{\n    when {{\n        {switch}\n    }}\n}}\n")
}

/// CTRL-6: a `return` that takes a name, with a label behind it on the same
/// line, is warned of at the name. The warning "says that the `return` returns
/// the name, and suggests that name in parentheses, with the label as it stands".
#[test]
fn a_returned_name_before_a_label_is_warned_of() {
    for (switch, label, column) in [
        (
            "switch x { case 1: return case case -1: return 5 default: return 0 }",
            "case -1:",
            35,
        ),
        (
            "switch x { case 1: return case default: return 0 }",
            "default:",
            35,
        ),
        // LEX-21: a comment separates as a space does.
        (
            "switch x { case 1: return/* é */case /* - */ default: return 0 }",
            "default:",
            41,
        ),
    ] {
        let marked = format!("{switch} #! warning/switch.return_value CTRL-6");
        let checked = labels(&hook(&marked));
        let found = &checked.findings[0];
        assert_eq!(found.at, format!("m.hgl:6:{column}"));
        assert_eq!(found.primary, "case", "{switch}");
        assert!(found.message.contains("returns `case`"), "{found:?}");
        let suggested = format!("`return (case) {label}`");
        assert!(found.notes[0].contains(&suggested), "{found:?}");

        // ERR-10: the function can acknowledge it, and another cannot.
        let acknowledged = "@suppress_warning(\"switch.return_value\")\n";
        labels(&format!("{acknowledged}{}", hook(switch)));
        labels(&format!(
            "{acknowledged}const fn other() -> i64 => 1\n{}",
            hook(&marked)
        ));
    }
}

/// CTRL-6: "wherever it stands": "whichever name it is, and whether or not the
/// `return` needs a value". Nothing else in the program is asked.
#[test]
fn the_form_of_the_line_alone_decides() {
    for switch in [
        "switch x { case 1: return case case 2: return 5 default: return 0 }",
        "switch x { case 1: return default case 2: return 5 default: return 0 }",
        "switch x { case 1: return x default: return 0 }",
        // `default` is 3, and `case - 1` is 6: each has a label already.
        "switch x { case 3: return 2 case 1: return case default: return 0 }",
        "switch x { case 6: return 2 case 1: return case case -1: return 5 default: return 0 }",
    ] {
        labels(&hook(&format!(
            "{switch} #! warning/switch.return_value CTRL-6"
        )));
    }
    // A value function needs the value (FN-7).
    labels(
        "const fn named(x: i64) -> i64 {\n    \
         switch x { case 1: return case default: return 0 } #! warning/switch.return_value CTRL-6\n}\n",
    );
    // No constant is named `default`, and `case` is a parameter.
    lines(
        "fn given(x: i64, case: i64) -> i64 {\n    when {\n        \
         switch x { case 1: return case default: return 0 } #! warning/switch.return_value CTRL-6\n    }\n}\n",
    );
}

/// CTRL-6: no warning for a name in parentheses, a label on a line of its own,
/// a `return` with no value, and a value that is no name.
#[test]
fn a_return_in_another_form_is_not_warned_of() {
    for switch in [
        "switch x { case 1: return (case) default: return 0 }",
        "switch x { case 1: return (case) case -1: return 5 default: return 0 }",
        "switch x { case 1: return case\n default: return 0 }",
        "switch x { case 1: return case\n case -1: return 5 default: return 0 }",
        "switch x { case 1: return case /* a\n b */ default: return 0 }",
        "switch x { case 1: return case 2: return 5 default: return 0 }",
        "switch x { case 1: return default: return 0 }",
        "switch x { case 1: return 7 default: return 0 }",
        "switch x { case 1: { return case } default: return 0 }",
    ] {
        labels(&hook(switch));
    }
}

/// CTRL-6, GEN-7: a generic node is warned of once, however many instances it
/// has, and with none.
#[test]
fn a_return_in_a_generic_node_is_warned_of_once() {
    let node = "fn labelled<const K: i64>(x: i64) -> i64 {\n    when {\n        \
         switch x { case K: return 5 case 1: return case default: return 0 } \
         #! warning/switch.return_value CTRL-6\n    }\n}\n";
    labels(node);
    labels(&format!(
        "{node}fn wired(x: i64) -> i64 => labelled<5>(x) + labelled<6>(x)\n"
    ));
}

/// CTRL-6, TST-1, ERR-10: a `return` in a node of a test is warned of, and that
/// node can acknowledge it.
#[test]
fn a_return_in_a_node_of_a_test_is_warned_of() {
    let switch = "switch x { case 1: return case default: return 0 }";
    labels(&format!(
        "test named {{\n{}    @suppress_warning(\"switch.return_value\")\n{}    \
         assert eval chosen([1]) == [7]\n}}\n",
        hook(&format!("{switch} #! warning/switch.return_value CTRL-6")),
        hook(switch).replace("chosen", "other"),
    ));
}

/// CTRL-6, UNIT-14: one warning, though the program is read once for each of
/// its applications and once for its modules alone.
#[test]
fn a_return_is_warned_of_once_for_all_applications() {
    let module = format!(
        "module z\n\
         export operator o<T>(x: T) -> i64\n\
         impl const fn o(x: i64?) -> i64 => 3\n\
         {LABEL_NAMES}\
         const LIMIT: i64 = o(3)\n\
         {}test calls {{ assert LIMIT == 3 }}\n",
        hook("switch x { case 1: return case default: return 0 }")
    );
    let application = "application p\n\
         use z::{o}\n\
         impl const fn o(x: i64) -> i64 => x * 10\n\
         fn g() -> i64 => 1\n\
         eval g()\n";
    let other = application.replace("application p", "application q");
    let checked = common::check(&[
        ("z.hgl", &module),
        ("p.hgl", application),
        ("q.hgl", &other),
    ]);
    assert_eq!(
        checked.summary(),
        ["z.hgl:9:35 warning/switch.return_value CTRL-6"],
        "{}",
        checked.report
    );
}

/// CTRL-6, GEN-8: a value that `instantiate` gives can hold a function, and its
/// `return` is warned of too. Whether the value is a constant is not asked here.
#[test]
fn a_return_in_an_instantiation_is_warned_of() {
    let found = |returned: &str| {
        let text = format!(
            "module m\n{LABEL_NAMES}const fn sized<const n: i64>() -> i64 => n\n\
             instantiate sized<((fn(x: i64) -> i64 {{\n    \
             switch x {{ case 1: return {returned} default: return 0 }}\n}})(1))>\n"
        );
        let checked = common::check(&[("m.hgl", &text)]);
        let summary = checked.summary().into_iter();
        summary
            .filter(|line| line.contains("switch.return_value"))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        found("case"),
        ["m.hgl:6:31 warning/switch.return_value CTRL-6"]
    );
    assert!(found("(case)").is_empty());
}

/// CTRL-6, UNIT-14: "wherever it stands" includes a run statement that the
/// program may not have: a second one, and one in a module.
#[test]
fn a_return_in_a_rejected_run_statement_is_warned_of() {
    let found = |header: &str| {
        let run = "eval chosen(fn(x: i64) -> i64 {\n    \
                   switch x { case 1: return x default: return 0 }\n})\n";
        let text =
            format!("{header}\nfn chosen(f: const fn(i64) -> i64) -> i64 => f(1)\n{run}{run}");
        let checked = common::check(&[("m.hgl", &text)]);
        let summary = checked.summary().into_iter();
        summary
            .filter(|line| line.contains("switch.return_value"))
            .collect::<Vec<_>>()
    };
    for header in ["application m", "module m"] {
        assert_eq!(
            found(header),
            [
                "m.hgl:4:31 warning/switch.return_value CTRL-6",
                "m.hgl:7:31 warning/switch.return_value CTRL-6",
            ],
            "{header}"
        );
    }
}

/// CTRL-6: an error elsewhere does not change the form of the line.
#[test]
fn a_rejected_program_has_the_warning_of_a_return_too() {
    labels(&format!(
        "{}const fn wrong() -> i64 => true #! type/type.mismatch EXPR-5\n",
        hook(
            "switch x { case 1: return case default: return 0 } #! warning/switch.return_value CTRL-6"
        )
    ));
}

/// TST-13: a declaration that is left out is no part of the program, and
/// has no warning.
#[test]
fn a_return_that_is_left_out_is_not_warned_of() {
    let kept = hook("switch x { case 1: return case default: return 0 }");
    let omitted = kept.replace("chosen", "omitted");
    let text = format!("module m\n{LABEL_NAMES}{kept}{omitted}");
    let checked = common::check_with(&[("m.hgl", &text)], |name, text| {
        if name != "m.hgl" {
            return Vec::new();
        }
        let start = text.find("fn omitted").unwrap();
        let end = text.trim_end().len();
        vec![hgl_source::Span::new(start as u32, end as u32)]
    });
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:35 warning/switch.return_value CTRL-6"],
        "{}",
        checked.report
    );
}

/// CTRL-6, SDOC-9: the code of a runnable example is a named test, and a
/// `return` in a node it declares is warned of as in any other. One in a node
/// that is left out is not (TST-13).
#[test]
fn a_return_in_a_documentation_example_is_warned_of() {
    let example = |switch: &str| {
        format!(
            "module m\n{LABEL_NAMES}/**\nExamples:\n    > ~~~hgl\n    \
             > fn sampled(x: i64) -> i64 {{\n    >     when {{\n    \
             >         {switch}\n    >     }}\n    > }}\n    \
             > assert eval sampled([1]) == [7]\n    > ~~~\n*/\n\
             export const fn helper() -> i64 => 1\n{}",
            hook("switch x { case 1: return case case -1: return 5 default: return 0 }")
        )
    };
    let warned = |text: &str, omit: &[hgl_source::Span]| {
        // Core as every program has it: its files have IDs of their own.
        let core = hgl_driver::source::CoreBase::shared().expect("core parses");
        let mut files = core.attach(&mut hgl_source::SourceMap::new());
        let mut file = common::clean_file("m.hgl", text).expect("the file parses");
        file.omit = omit.to_vec();
        files.push(file);
        let mut diagnostics = hgl_diagnostics::Diagnostics::new();
        hgl_analyser::analyse_with(&files, &common::KEPT, &mut diagnostics);
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        diagnostics.sort_by_location();
        let reports = diagnostics.as_slice().iter();
        reports
            .map(|report| {
                assert_eq!(report.code.as_str(), "switch.return_value");
                let span = report.primary.span;
                assert_eq!(&text[span.start as usize..span.end as usize], "case");
                text[..span.start as usize].lines().count()
            })
            .collect::<Vec<_>>()
    };
    let two = example("switch x { case 1: return case default: return 0 }");
    assert_eq!(warned(&two, &[]), [9, 18]);
    let one = example("switch x { case 1: return (case) default: return 0 }");
    assert_eq!(warned(&one, &[]), [18]);

    let unused = two.replace("assert eval sampled([1]) == [7]", "assert true");
    assert_eq!(warned(&unused, &[]), [9, 18]);
    let start = unused.find("fn sampled").expect("the node") as u32;
    let end = unused.find("\n    > assert true").expect("the assertion") as u32;
    let node = hgl_source::Span::new(start, end);
    assert_eq!(warned(&unused, &[node]), [18]);
}

/// CTRL-6: each `return` of a line is warned of, at its own name.
#[test]
fn each_return_of_a_line_is_warned_of() {
    let checked = labels(&hook(
        "switch x { case 1: return case case -1: return case default: return 0 } \
         #! warning/switch.return_value CTRL-6; warning/switch.return_value CTRL-6",
    ));
    let places: Vec<_> = checked.findings.iter().map(|found| &found.at).collect();
    assert_eq!(places, ["m.hgl:6:35", "m.hgl:6:56"]);
}

/// CTRL-6: the cheat sheet's source warns where it says so, and only for want
/// of the annotation there.
#[test]
fn the_cheat_sheet_shows_when_a_return_is_warned_of() {
    let sheet = include_str!("../../../../docs/cheat-sheet/return_labels.hgl");
    let found = |text: &str| check_sheet(text).summary();
    assert_eq!(found(sheet), NONE);
    let bare = sheet.replace("@suppress_warning(\"switch.return_value\")\n", "\n");
    let line = 1 + bare
        .lines()
        .position(|line| line.contains("case 1: return case"))
        .expect("the row's spelling");
    assert_eq!(
        found(&bare),
        [format!(
            "sheet.hgl:{line}:35 warning/switch.return_value CTRL-6"
        )]
    );
}

/// Checks the source of a cheat-sheet row.
fn check_sheet(text: &str) -> common::Checked {
    common::check(&[("sheet.hgl", text)])
}

//! ERR-10 and UNIT-12: the warnings of dropped values and of locals that
//! hide a declaration, and the strings `@suppress_warning` may name.

use crate::common;

use common::{marked, module};

const NONE: [&str; 0] = [];

/// Checks one file of module `m` against the marks on its lines.
#[track_caller]
fn lines(text: &str) {
    marked(&[("m.hgl", &format!("module m\n{text}"))]);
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

//! Nulls, boxed `any` values, and the blocks, branches and tests that give
//! or refine them.

use super::{NONE, call_of, messages};
use crate::common::{body, locals, module};
use hgl_analyser::hir::{ExprKind, Stmt};
use hgl_analyser::{Scalar, Type};

// ---- Control flow ----

/// CTRL-10, TYPE-8, TYPE-14 (#2121): an `any` holds a value, so a `null`
/// is none of it, alone or as what a block or an `if` comes to; it is one
/// of an `any?`. Each null is reported where it is written.
#[test]
fn a_null_is_no_value_of_an_any_in_a_block_or_an_if() {
    // One function for each value and each place, in one module.
    let mut functions = String::new();
    let mut nulls = 0;
    for (index, value) in [
        "null",
        "{ null }",
        "{ { null } }",
        "if c { null }",
        "if c { null } else { null }",
        "if c { if c { null } } else { { null } }",
        "if c { 1 } else { null }",
        "if c { null } else { 1 }",
        "if c { 1 } else if c { null } else { 2 }",
    ]
    .into_iter()
    .enumerate()
    {
        for (place, body) in [
            "-> any => VALUE",
            "-> any {\n    return VALUE\n}",
            "-> any {\n    VALUE\n}",
            "{\n    let x: any = VALUE\n}",
            "{\n    var x: any = 1\n    x = VALUE\n}",
            "-> i64 => taken(VALUE)",
            "-> list<any> => [VALUE, 1]",
        ]
        .into_iter()
        .enumerate()
        {
            let body = body.replace("VALUE", value);
            functions += &format!("const fn f{index}_{place}(c: bool) {body}\n");
            nulls += value.matches("null").count();
        }
    }
    functions += "const fn taken(p: any) -> i64 => 1\n";
    // Every `null` is reported, where it is written, and nothing else is.
    let rejected = module(&functions);
    let text = format!("module m\n{functions}");
    let expected: Vec<_> = text
        .lines()
        .enumerate()
        .flat_map(|(line, written)| {
            written.match_indices("null").map(move |(column, _)| {
                format!(
                    "m.hgl:{}:{} type/type.mismatch TYPE-14",
                    line + 1,
                    column + 1
                )
            })
        })
        .collect();
    assert_eq!(expected.len(), nulls);
    assert_eq!(rejected.summary(), expected, "{}", rejected.report);
    assert!(
        messages(&rejected)
            .iter()
            .all(|message| *message == "`null` is no value of `any`: write `any?`"),
        "{}",
        rejected.report
    );
    let accepted = module(&functions.replace("any", "any?"));
    assert_eq!(accepted.summary(), NONE, "{}", accepted.report);
    // GEN-5: nor is it one where a call has made a generic parameter `any`.
    let checked = module("const fn f(d: dict<any, i64>) -> result<i64, error> => get(d, null)\n");
    assert_eq!(
        checked.summary(),
        ["m.hgl:2:56 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
    // CTRL-10, ERR-12: with no `else` and a branch that returns, no null is
    // written: the `if` is an `any?`, read where an `any` is expected.
    let checked = module("const fn f(c: bool) {\n    let x: any = if c { return }\n}\n");
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let [
        Stmt::Declare {
            value: Some(value), ..
        },
    ] = body(&checked, "f").statements.as_slice()
    else {
        panic!("a `let`")
    };
    assert_eq!(value.ty, Type::Scalar(Scalar::Any));
    let ExprKind::NullRead { value, raise, code } = &value.kind else {
        panic!("expected a checked read of the nullable conditional")
    };
    assert_eq!(*raise, hgl_analyser::hir::Raise::Execution);
    assert_eq!(*code, hgl_analyser::hir::NULL_READ_CODE);
    let ExprKind::If { otherwise, .. } = &value.kind else {
        panic!("expected the conditional inside the read")
    };
    assert!(otherwise.is_none());
    assert_eq!(
        value.ty,
        Type::Nullable(Box::new(Type::Scalar(Scalar::Any)))
    );
}

/// CTRL-10: "A block whose last statement is an expression has that
/// expression's value and type; any other block has none ... the
/// condition of an `if` or a `while` is a `bool` ... An `if` whose value
/// is used has the one type its two branches' values have ... With no
/// `else` it is as if its `else` were null ... A branch that returns from
/// the function gives the `if` no value and takes no part in its type."
/// FN-7: "A body that ends in an expression returns that expression ...
/// one that can reach its end with no value rejects."
#[test]
fn a_block_and_an_if_have_the_value_of_their_last_expression() {
    let checked = module(concat!(
        "const fn larger(a: i64, b: i64) -> i64 {\n    if a > b { a } else { b }\n}\n",
        "const fn positive(a: i64) -> i64? {\n    if a > 0 { a }\n}\n",
        "const fn typed(a: i64, c: bool) {\n",
        "    let whole = if c { 1 } else { 2 }\n",
        // EXPR-5: an integer literal is an `f64` beside one.
        "    let real = if c { 1 } else { 2.5 }\n",
        // A null branch makes it `T?`, whichever branch it is.
        "    let maybe = if c { a } else { null }\n",
        "    let first = if c { null } else { a }\n",
        // With no `else` it is a `T?`, which a `T` rejects.
        "    let short = if c { a }\n",
        "    let need: i64 = if c { a }\n",
        "    let mixed = if c { 1 } else { \"x\" }\n",
        "    let number = if a { 1 } else { 2 }\n",
        // A block whose last statement is no expression has no value.
        "    let empty = if c { let x = 1 } else { 2 }\n",
        "    let block = {\n        let y = a\n        y + 1\n    }\n",
        // Where the place says, each branch is checked against it.
        "    let widened: f64 = if c { 1 } else { 2 }\n",
        // A branch that returns takes no part.
        "    let rest = if c { return } else { 2 }\n",
        // With no `else`, a branch that returns leaves the `if` null,
        // of the type its place gives.
        "    let gone: i64? = if c { return }\n",
        "    let untyped = if c { return }\n",
        "    let chain = if c { 1 } else if a > 1 { 2 } else { 3 }\n",
        // The first branch gives its type to the `if` of an `else if`
        // too: to its members, and to a null in it.
        "    let side = if c { Side.buy } else if a > 1 { .sell } else { .buy }\n",
        "    let none = if c { a } else if a > 1 { null } else { 2 }\n",
        "}\n",
        "enum Side { buy, sell }\n",
        "const fn missing(a: i64) -> i64 {\n    if a > 0 { return a }\n}\n",
        // The same body returns null where the result is written `T?`.
        "const fn or_null(a: i64) -> i64? {\n    if a > 0 { return a }\n}\n",
        "const fn early(c: bool) -> i64 {\n    if c { return 1 } else { 2 }\n}\n",
        "const fn both(c: bool) -> i64 {\n    if c { return 1 } else { return 2 }\n}\n",
        // FN-7, ERR-10: with no result the expression is a statement
        // in both the arrow and the block.
        "const fn dropped() => 1\n",
        "const fn unit() { 1 + 1 }\n",
        // CTRL-10 is of an `if` whose value is used: one whose value is
        // dropped has branches of any types.
        "const fn either(c: bool) { if c { 1 } else { \"x\" } }\n",
        "const fn stated(c: bool) {\n    if c { 1 } else { \"x\" }\n    let after = 1\n}\n",
        "const fn wrong(c: bool) -> i64 {\n    if c { 1 } else { \"x\" }\n}\n",
        // CTRL-5: what follows a `return` in a branch is not its value.
        "const fn past_return(c: bool) -> i64 {\n    if c {\n        return 1\n        \"unused\"\n    } else {\n        2\n    }\n}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:15:33 type/type.mismatch CTRL-10",
            "m.hgl:16:21 type/type.mismatch CTRL-10",
            "m.hgl:17:17 type/type.mismatch CTRL-10",
            "m.hgl:25:19 type/null.context_type TYPE-14",
            "m.hgl:31:10 type/return.missing FN-7",
            "m.hgl:43:23 warning/statement.no_effect ERR-10",
            "m.hgl:44:19 warning/statement.no_effect ERR-10",
            "m.hgl:45:28 warning/statement.no_effect ERR-10",
            "m.hgl:47:5 warning/statement.no_effect ERR-10",
            "m.hgl:51:23 type/type.mismatch EXPR-5",
        ]
    );
    assert_eq!(
        messages(&checked),
        [
            "this branch is `str`, and the other is `i64`",
            "this is `i64`, and a condition is a `bool`",
            "this has no value: a block's value is its last statement, when that is an expression",
            "this is null when its condition does not hold, and nothing here gives that a type: write the type",
            "`missing` declares a result of `i64`, and can reach its end with no value",
            "this expression has no effect, and its value is dropped",
            "this expression has no effect, and its value is dropped",
            "this expression has no effect, and its value is dropped",
            "this expression has no effect, and its value is dropped",
            "this is `str`, and the value of this block is `i64`",
        ]
    );
    assert_eq!(
        locals(&checked, "typed"),
        [
            "a: i64",
            "c: bool",
            "whole: i64",
            "real: f64",
            "maybe: i64?",
            "first: i64?",
            "short: i64?",
            "need: i64",
            "mixed: i64",
            "number: i64",
            "x: i64",
            "empty: _",
            "y: i64",
            "block: i64",
            "widened: f64",
            "rest: i64",
            "gone: i64?",
            "untyped: _",
            "chain: i64",
            "side: Side",
            "none: i64?",
        ]
    );
}

/// CTRL-10, TYPE-8, TYPE-14 (#2073): a null side makes an `any` an `any?`,
/// as it makes any other `T` a `T?`.
#[test]
fn an_if_of_an_any_and_a_null_is_a_nullable_any() {
    let checked = module(concat!(
        "const fn typed(p: any, c: bool, d: bool) {\n",
        "    let short = if c { p }\n",
        "    let maybe = if c { p } else { null }\n",
        "    let first = if c { null } else { p }\n",
        "    let chain = if c { p } else if d { p }\n",
        "    let none = if c { p } else if d { null } else { p }\n",
        "    let nested = if c { if d { p } } else { p }\n",
        "}\n",
        "const fn given(p: any, c: bool) -> any? => if c { p }\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        locals(&checked, "typed"),
        [
            "p: any",
            "c: bool",
            "d: bool",
            "short: any?",
            "maybe: any?",
            "first: any?",
            "chain: any?",
            "none: any?",
            "nested: any?",
        ]
    );
}

/// CTRL-10, TYPE-8, TYPE-14: matching `any` arms supply a type to an
/// enclosing conditional, including one with an implicit null arm.
#[test]
fn two_any_arms_keep_their_type() {
    let checked = module(
        r#"const fn typed(p: any, q: any, c: bool, d: bool) {
    let both = if c { p } else { q }
    let reversed = if c { q } else { p }
    let last = if d { if c { p } else { q } } else { null }
    let first = if d { null } else { if c { q } else { p } }
    let omitted = if d { if c { p } else { q } }
}
"#,
    );
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        locals(&checked, "typed"),
        [
            "p: any",
            "q: any",
            "c: bool",
            "d: bool",
            "both: any",
            "reversed: any",
            "last: any?",
            "first: any?",
            "omitted: any?",
        ]
    );
}

/// CTRL-10, EXPR-5, TYPE-14: an inferred float context reaches integer literals
/// through nested value branches and through the nullable type.
#[test]
fn a_float_arm_widens_nested_integer_literals() {
    let checked = module(
        r#"const fn typed(a: bool, b: bool, m: f64?) {
    let chain = if a { 1.0 } else if b { 2 } else { 3 }
    let reversed = if a { if b { 2 } else { 3 } } else { 1.0 }
    let block = if a { 1.0 } else { { 2 } }
    let optional = if a { m } else { 1 }
    let other = if a { 1 } else { m }
    let nested_optional = if a { if b { 2 } else { 3 } } else { m }
    let missing_else = if a { m } else { if b { 2 } }
    let missing_else_reversed = if a { if b { 2 } } else { m }
    let nullable_join = if a { 1.0 } else { if b { 2 } }
    let explicit = if a { 1.0 } else if b { 2 } else { null }
    let swapped = if a { 1.0 } else if b { null } else { 2 }
    let leading = if a { if b { 2 } else { null } } else { 1.0 }
    let nullable_float = if a { m } else if b { 2 } else { null }
    let integer = if a { 1 } else if b { 2 } else { 3 }
}
"#,
    );
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        locals(&checked, "typed"),
        [
            "a: bool",
            "b: bool",
            "m: f64?",
            "chain: f64",
            "reversed: f64",
            "block: f64",
            "optional: f64?",
            "other: f64?",
            "nested_optional: f64?",
            "missing_else: f64?",
            "missing_else_reversed: f64?",
            "nullable_join: f64?",
            "explicit: f64?",
            "swapped: f64?",
            "leading: f64?",
            "nullable_float: f64?",
            "integer: i64",
        ]
    );

    for conditional in [
        "if a { 1.0 } else if b { n } else { null }",
        "if a { 1.0 } else if b { n } else { 3 }",
        "if a { if b { 3 } else { n } } else { 1.0 }",
        "if a { 1.0 } else { if b { n } }",
        "if a { 1 } else { \"text\" }",
    ] {
        let checked = module(&format!(
            "const fn typed(a: bool, b: bool, n: i64) {{ let v = {conditional} }}\n"
        ));
        assert!(checked.rejected, "{}", checked.report);
        assert_eq!(checked.summary().len(), 1, "{}", checked.report);
        assert!(checked.summary()[0].ends_with("type/type.mismatch CTRL-10"));
    }
}

/// CTRL-10, ERR-12, GEN-5h: arithmetic and comparisons take the
/// integer payload of a conditional with an omitted else arm.
#[test]
fn an_optional_integer_literal_is_read_as_an_operand() {
    let checked = module(
        r#"const fn typed(extra: bool, base: i64) {
    let sum = (if extra { 1 }) + base
    let product = base * (if extra { 2 })
    let named = add_(if extra { 1 }, base)
    let below = (if extra { 1 }) < base
    let above = base < (if extra { 2 })
}
"#,
    );
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        locals(&checked, "typed"),
        [
            "extra: bool",
            "base: i64",
            "sum: i64",
            "product: i64",
            "named: i64",
            "below: bool",
            "above: bool",
        ]
    );
}

/// CTRL-10: "Where the place expects a type, each branch's value is checked
/// against it: a `null` written as a branch where a T is expected rejects
/// (TYPE-14)", so beside a branch that is an `any` too. With no `else`, a
/// place that expects a `T` "reads, failing for that null (ERR-12)".
#[test]
fn a_null_branch_beside_an_any_is_no_any() {
    let checked = module(concat!(
        "const fn null_else(c: bool, p: any) -> any => if c { p } else { null }\n",
        "const fn null_then(c: bool, p: any) -> any => if c { null } else { p }\n",
        "const fn no_else(c: bool, p: any) -> any => if c { p }\n",
        "const fn nullable(c: bool, p: any) -> any? => if c { p } else { null }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:65 type/type.mismatch TYPE-14",
            "m.hgl:3:54 type/type.mismatch TYPE-14",
        ],
        "{}",
        checked.report
    );
}

/// TYPE-8, EXPR-5: the box itself supplies no concrete payload type.
#[test]
fn boxed_values_do_not_implicitly_narrow() {
    for (source, target) in [
        ("any", "i64"),
        ("any?", "i64"),
        ("any", "i64?"),
        ("any?", "i64?"),
    ] {
        let checked = module(&format!("const fn f(x: {source}) -> {target} => x\n"));
        assert_eq!(checked.summary().len(), 1, "{}", checked.report);
        assert!(checked.summary()[0].ends_with("type/type.mismatch EXPR-5"));
    }
}

/// TYPE-8, EXPR-5, ERR-3, ERR-5, CTRL-10, CTRL-12, GEN-8, UNIT-13.
/// Each program must fail in analysis, even when no call evaluates it.
#[test]
fn a_box_is_a_known_type_in_operations_and_constants() {
    for (source, code) in [
        (
            "const fn bogus_ok(p: any) -> bool => is_ok(p)",
            "type/type.mismatch",
        ),
        (
            "const fn bogus_err(p: any) -> bool => is_err(p)",
            "type/type.mismatch",
        ),
        (
            "const fn uncaught(r: result<i64, str>) -> result<i64, any> => ok(r + 1)",
            "type/result.propagation_type",
        ),
        (
            "const A: any = true\nconst fn pick<const N: i64>() -> i64 => N\n\
             const fn crash() -> i64 => pick<A>()",
            "type/type.mismatch",
        ),
        // ERR-12, UNIT-13: even with an uncomputed argument the return
        // place reads the nullable box before the call discards its value.
        (
            "const fn boxed(s: str, v: any?) -> any => v\n\
             const BAD: any = boxed(\"x\" * 2, null)",
            "type/constant.failure",
        ),
        (
            "const MISSING: any? = null\nconst BAD: any = MISSING",
            "type/constant.failure",
        ),
        (
            "const fn choose(c: bool, a: any) -> i64 {\n\
                 let x = if c { a } else { 1 }\n return x\n}",
            "type/type.mismatch",
        ),
        (
            "const fn each_box(p: any) {\n    for x in p { }\n}",
            "type/type.mismatch",
        ),
    ] {
        let checked = module(&format!("{source}\n"));
        assert!(
            checked.findings.iter().any(|finding| finding.code == code),
            "{source}\n{}",
            checked.report
        );
    }
}

/// ERR-12, UNIT-8, GEN-8: MISSING is valid. Reading its payload fails.
#[test]
fn absent_boxes_fail_at_each_required_constant_read() {
    for source in [
        "const fn take<const N: any>() -> any => N\nconst fn bad() -> any => take<MISSING>()",
        "const fn take<const N: any>() -> any => N\nconst fn bad() -> any => take(N: MISSING)",
        "const fn pick<const N: any = MISSING>() -> any => N",
        "const fn pick(x: any = MISSING) -> any => x",
        "struct Holder { x: any = MISSING }",
    ] {
        let checked = module(&format!("const MISSING: any? = null\n{source}\n"));
        assert!(
            checked
                .findings
                .iter()
                .any(|finding| finding.code == "type/constant.failure"),
            "{source}\n{}",
            checked.report
        );
    }
}

/// TYPE-8, EXPR-5: a numeric payload does not supply numeric operators.
#[test]
fn constant_operators_do_not_read_through_a_box() {
    for source in [
        "struct Holder { xs: list<i64, A + 1> }",
        "enum E { a = A + 1 }",
        "const fn pick<const N: i64>() -> i64 => N\nconst fn bad() -> i64 => pick<A + 1>()",
        "const fn pick<const N: bool>() -> bool => N\nconst fn bad() -> bool => pick<(A < 2)>()",
        "const fn pick<const N: any>() -> any => N\nconst fn bad() -> any => pick<-A>()",
    ] {
        let checked = module(&format!("const A: any = 1\n{source}\n"));
        assert!(checked.rejected, "{source}\n{}", checked.report);
    }
}

/// TYPE-14 still rejects the key type. EXPR-9 and EXPR-22 should not
/// also report distinct values as duplicates during recovery.
#[test]
fn distinct_optional_boxes_do_not_add_duplicate_reports() {
    let checked = module(concat!(
        "const NONE_I: i64? = null\n",
        "const NONE_S: str? = null\n",
        "const BOX_I: any = NONE_I\n",
        "const BOX_S: any = NONE_S\n",
        "const fn members() -> set<any?> => {BOX_I, BOX_S, null}\n",
        "const fn mapping() -> dict<any?, i64> => {BOX_I: 1, BOX_S: 2, null: 3}\n",
    ));
    assert!(checked.rejected, "{}", checked.report);
    assert!(
        checked
            .findings
            .iter()
            .all(|finding| finding.code == "type/nullable.key"),
        "{}",
        checked.report
    );
}

/// FN-1, TYPE-12: an atomic parameter is not an ordinary value.
/// GEN-6g, UNIT-8: a required any cannot inherit a literal null.
#[test]
fn boxing_does_not_relax_parameter_or_default_rules() {
    let checked = module(concat!(
        "const fn box_atomic<T>(x: atomic<T>) -> any => x\n",
        "operator show(x: i64? = null) -> any\n",
        "impl const fn show(x: any) -> any => x\n",
        "const fn inherited() -> any => show()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:27 type/type.not_ordinary FN-1",
            "m.hgl:5:32 operator/operator.no_candidate GEN-5",
        ],
        "{}",
        checked.report
    );
}

/// TYPE-8, EXPR-9: duplicates compare both the value and its contained type.
#[test]
fn boxed_constant_keys_keep_their_nullable_types() {
    let checked = module(concat!(
        "const NONE_I: i64? = null\n",
        "const NONE_S: str? = null\n",
        "const ALIAS: any = NONE_I\n",
        "const fn distinct() -> set<any> => {NONE_I, NONE_S}\n",
        "const fn duplicate() -> set<any> => {NONE_I, ALIAS}\n",
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/set.duplicate_member");
    assert!(checked.summary()[0].starts_with("m.hgl:6:"));
}

// ---- Null tests ----

/// ERR-12: "An immutable nullable parameter or local may be tested
/// directly against null. Refine that same binding to T on paths
/// proving a non-null T? value, including after a terminating null
/// branch." ERR-3: "Track negation, short-circuit paths, terminating
/// branches, and merges."
#[test]
fn a_null_test_refines_an_immutable_nullable_binding() {
    let checked = module(concat!(
        // The types chapter's accepted example.
        "const fn value_or_zero(value: f64?) -> f64 {\n",
        "    if value == null { return 0.0 }\n",
        "    return value\n",
        "}\n",
        "const fn guarded(value: f64?, other: f64?) -> f64 {\n",
        // In the branch the test holds for.
        "    if value != null { return value + 1.0 }\n",
        // The right operand of `&&` is reached only where the left
        // holds, and the branch only where both do.
        "    if null != other && other > 0.0 { return other }\n",
        // After a branch that returns, neither is null.
        "    if value == null || other == null { return 0.0 }\n",
        "    return value + other\n",
        "}\n",
        "const fn locals(xs: list<f64?>) -> f64 {\n",
        "    var total = 0.0\n",
        // A name a `for` binds is immutable, and so is a `let`.
        "    for item in xs {\n",
        "        if item != null { total += item }\n",
        "    }\n",
        "    let first = xs[0]\n",
        "    if !(first == null) { return first }\n",
        "    return total\n",
        "}\n",
        // A `while`'s body is reached only where its condition holds.
        "const fn looped(value: i64?) -> i64 {\n",
        "    while value != null { return value + 1 }\n",
        "    return 0\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
    // A refined read is of the payload's type: `value + other` is the
    // call for two `f64`.
    let Some(Stmt::Return {
        value: Some(sum), ..
    }) = body(&checked, "guarded").statements.last()
    else {
        panic!("a return with a value");
    };
    assert_eq!(call_of(&checked, sum).0, "add_(lhs: f64, rhs: f64) -> f64");
}

/// ERR-12: a nullable value is read where T is required. When no
/// presence fact holds, the read can fail with `value.null`.
#[test]
fn an_unproved_nullable_payload_records_a_checked_read() {
    let checked = module(concat!(
        // The errors chapter's example of an unguarded read.
        "const fn unchecked(value: f64?) -> f64 => value\n",
        // TYPE-8, CTRL-10: an omitted arm makes an optional box.
        "const fn boxed(value: any?) -> any => value\n",
        "const fn no_else(c: bool, value: any) -> any => if c { value }\n",
        "const fn keep(value: any?) -> any? => value\n",
        "const fn whole(value: i64?) -> any => value\n",
        "const fn uses(value: f64?, other: f64?) -> f64 {\n",
        // An operand that may be null.
        "    let sum = value + 1.0\n",
        "    let minus = -value\n",
        // A `var` may be given a null after its test.
        "    var kept: f64? = value\n",
        "    if kept != null { return kept }\n",
        // A saved bool proves nothing where it is read.
        "    let present = value != null\n",
        "    if present { return value }\n",
        // One or the other is not null: `value` may be.
        "    if value != null || other != null { return value }\n",
        // A branch that does not return proves nothing after it.
        "    if value == null { }\n",
        "    return value\n",
        "}\n",
        // A loop's body may run no times, and one case of a `switch` is
        // not the others: what is proved inside is proved of nothing
        // after.
        "const fn looped(xs: list<i64>, value: i64?) -> i64 {\n",
        "    for x in xs {\n",
        "        if value == null { return 0 }\n",
        "    }\n",
        "    return value\n",
        "}\n",
        "const fn switched(kind: i64, value: i64?) -> i64 {\n",
        "    switch kind {\n",
        "        case 1:\n",
        "            if value == null { return 0 }\n",
        "        case 2:\n",
        "            return value\n",
        "    }\n",
        "    return value\n",
        "}\n",
    ));
    use hgl_analyser::hir::{NULL_READ_CODE, Raise, walk_statements};

    assert_eq!(checked.summary(), NONE);
    for (name, expected) in [
        ("unchecked", 1),
        ("boxed", 1),
        ("no_else", 1),
        ("keep", 0),
        ("whole", 0),
        ("uses", 6),
        ("looped", 1),
        ("switched", 2),
    ] {
        let mut reads = 0;
        walk_statements(&body(&checked, name).statements, &mut |expr| {
            if let ExprKind::NullRead { code, raise, .. } = expr.kind {
                assert_eq!(code, NULL_READ_CODE);
                assert_eq!(raise, Raise::Execution);
                reads += 1;
            }
        });
        assert_eq!(reads, expected, "{name}");
    }
}

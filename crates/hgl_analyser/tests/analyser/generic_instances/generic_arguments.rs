//! Generic arguments inferred from operator inputs or evaluated when
//! the enclosing call supplies its instance (GEN-2, GEN-5, GEN-8).

use hgl_analyser::hir::{Expr, ExprKind, Stmt, Value};

use super::{Argument, ConstantValue, NONE, body, common, first_call, instance_called_by, module};

/// EXPR-9, GEN-2, GEN-5: pairs supply a dictionary's types.
/// ERR-2, GEN-8: a written type supplies the place of a result tag.
#[test]
fn operator_inputs_with_nested_lists() {
    common::marked(&[(
        "m.hgl",
        r#"module m
operator by_any<T>(v: dict<str, list<T, 2>>) -> i64
impl const fn by_any<T>(v: dict<str, list<T, 2>>) -> i64 => 1
const fn named<T>(v: dict<str, list<T, 2>>) -> i64 => 1
operator tags<T>(v: result<list<T, 2>, error>) -> i64
impl const fn tags<T>(v: result<list<T, 2>, error>) -> i64 => 1
const fn by_name<T>(v: result<list<T, 2>, error>) -> i64 => 1
const fn inferred(ys: list<i64, 2>) -> i64 => by_any({"a": ys})
const fn placed(ys: list<i64, 2>) -> i64 => tags<i64>(ok(ys))
const fn control(ys: list<i64, 2>) -> i64 => by_any<i64>({"a": ys}) + named({"a": ys}) + by_name<i64>(ok(ys))
"#,
    )]);
}

/// GEN-7l, GEN-8c, ERR-9: deferred selection still judges the option.
#[test]
fn failed_option_at_the_call_making_the_instance() {
    common::marked(&[(
        "m.hgl",
        r#"module m
operator by<const n: i64, T>(v: T) -> i64
impl const fn by<const n: i64, T>(v: T) -> i64 => 1
const fn generic<T, const I: i64>(v: T) -> i64 => by(v, n: 10 // I)
const fn settled<const I: i64>(v: i64) -> i64 => by(v, n: 10 // I)
const fn bad() -> i64 => generic<i64, 0>(1) #! type/constant.failure GEN-8
const fn control() -> i64 => settled<0>(1) #! type/constant.failure GEN-8
const fn good() -> i64 => generic<i64, 1>(1) + settled<1>(1)
"#,
    )]);
}

/// GEN-8c: the nested call and its instance agree on the computed value.
#[test]
fn arithmetic_on_a_named_struct_entry_supplies_an_instance_key() {
    let checked = module(
        r#"struct Held {
    row: list<i64>
}
const HELD: Held = Held(row: [0, 1])
const fn of<const n: i64>() -> i64 => n
const fn added<const H: Held>() -> i64 => of<(H.row[1] + 1)>()
const fn caller() -> i64 => added<HELD>()
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let outer = instance_called_by(&checked, body(&checked, "caller"));
    let (_, _, arguments, _) = first_call(&outer);
    assert!(matches!(
        arguments.as_slice(),
        [Argument::Constant(n)] if matches!(n.value, ConstantValue::Int(2))
    ));
    instance_called_by(&checked, &outer);
}

/// TYPE-10, GEN-13: the declaration and its use share one S across modules.
fn named_rows(ty: &str, value: &str, uses: &str) -> common::Checked {
    common::check(&[
        (
            "rows.hgl",
            &format!(
                "module rows\nexport struct S {{ n: i64 }}\nexport const ROWS: {ty} = {value}\n"
            ),
        ),
        ("m.hgl", &format!("module m\nuse rows::{{S, ROWS}}\n{uses}")),
    ])
}

/// TYPE-10, TYPE-14: check present values under the nullable at each depth.
#[test]
fn nullable_named_rows_must_have_the_requested_length() {
    let sized = |ty, value, expected: &str| {
        named_rows(
            ty,
            value,
            &format!(
                "struct Sized<const X: {expected}> {{ v: i64 }}\nconst fn read(s: Sized<ROWS>) -> i64 => 1\n"
            ),
        )
    };
    for (ty, value, expected) in [
        ("list<S>?", "[S(n: 1)]", "list<S, 2>?"),
        ("list<list<S>>?", "[[S(n: 1)]]", "list<list<S, 2>, 1>?"),
        (
            "list<list<S>?>",
            "[null, [S(n: 1)]]",
            "list<list<S, 2>?, 2>",
        ),
    ] {
        let checked = sized(ty, value, expected);
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(
            checked.findings[0].code, "type/type.mismatch",
            "{}",
            checked.report
        );
        assert!(
            checked.findings[0].at.starts_with("m.hgl:4:"),
            "{}",
            checked.report
        );
    }
    for (ty, value, expected) in [
        ("list<S>?", "null", "list<S, 2>?"),
        ("list<S>?", "[S(n: 1)]", "list<S, 1>?"),
        ("list<list<S>>?", "[[S(n: 1)]]", "list<list<S, 1>, 1>?"),
    ] {
        let checked = sized(ty, value, expected);
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
    }
}

/// GEN-13: resolve the instance's returned list at the parameter's fixed size.
fn returned_rows(ty: &str, value: &str, fixed: &str) -> Vec<Expr> {
    use hgl_analyser::{Detail, GenericKind};

    let checked = named_rows(
        ty,
        value,
        &format!(
            "const fn take<const X: {fixed}>() -> {fixed} => X\n\
         const fn read() -> {fixed} => take<ROWS>()\n"
        ),
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let caller = body(&checked, "read");
    let (module, declaration, _, _) = first_call(caller);
    let Detail::Callable(signature) = &checked.program.modules[module].details[declaration] else {
        panic!("expected take");
    };
    let GenericKind::Value(parameter) = &signature.generics[0].kind else {
        panic!("expected a value parameter");
    };
    assert_eq!(parameter.to_string(), fixed);
    let instance = instance_called_by(&checked, caller);
    let Stmt::Return {
        value: Some(result),
        ..
    } = &instance.statements[0]
    else {
        panic!("expected a returned list");
    };
    assert_eq!(&result.ty, parameter);
    let list = match &result.kind {
        ExprKind::Constant {
            module,
            declaration,
        } => {
            let source = &checked.program.modules[*module];
            assert_eq!(source.declarations[*declaration].name, "ROWS");
            &source.constants[*declaration].as_ref().unwrap().value
        }
        _ => result,
    };
    let ExprKind::Sequence(rows) = &list.kind else {
        panic!("expected ROWS")
    };
    rows.clone()
}

fn assert_one_row(rows: &[Expr]) {
    assert_eq!(rows.len(), 1);
    let ExprKind::Construct { arguments, .. } = &rows[0].kind else {
        panic!("expected S")
    };
    assert_eq!(arguments.len(), 1);
    assert_eq!(arguments[0].value.kind, ExprKind::Literal(Value::Int(1)));
}

/// GEN-13: the concrete return holds the original struct value.
#[test]
fn a_named_list_returns_its_row_in_the_fixed_size_instance() {
    assert_one_row(&returned_rows("list<S>", "[S(n: 1)]", "list<S, 1>"));
}

/// TYPE-10, TYPE-14, GEN-13: null counts toward the outer size and
/// leaves the present row available in the concrete instance.
#[test]
fn a_null_inner_list_preserves_the_present_row_in_the_instance() {
    let entries = returned_rows(
        "list<list<S>?>",
        "[null, [S(n: 1)]]",
        "list<list<S, 1>?, 2>",
    );
    assert_eq!(entries.len(), 2);
    fn payload(entry: &Expr) -> &ExprKind {
        match &entry.kind {
            ExprKind::NullableValue(inner) => &inner.kind,
            kind => kind,
        }
    }
    assert_eq!(payload(&entries[0]), &ExprKind::Literal(Value::Null));
    let ExprKind::Sequence(rows) = payload(&entries[1]) else {
        panic!("expected a present list");
    };
    assert_one_row(rows);
}

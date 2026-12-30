//! Generic arguments inferred from operator inputs or evaluated when
//! the enclosing call supplies its instance (GEN-2, GEN-5, GEN-8).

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

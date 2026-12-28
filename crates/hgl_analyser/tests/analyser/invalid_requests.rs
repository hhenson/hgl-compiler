//! Standalone `instantiate` requests whose arguments are not valid, among
//! others that are (hgl-compiler#1540).

use crate::common;

use common::{Checked, module};
use hgl_analyser::{Argument, Constant, ConstantValue, Scalar, Type};

/// The type each request of the first module gives its one `Type` parameter,
/// in order. Every other request is `None`.
fn requested_types(checked: &Checked) -> Vec<Option<Type>> {
    checked.modules()[0]
        .instantiation_requests
        .iter()
        .map(|request| match request.generics.as_slice() {
            [
                Argument::Constant(Constant {
                    value: ConstantValue::Type(ty),
                    ..
                }),
            ] => Some((**ty).clone()),
            _ => None,
        })
        .collect()
}

/// The valid requests before, among and after the others, and nothing else.
/// None is of `i64`, the type of the operands that are not valid: a request made
/// of one would be the same as a valid `i64` request, and so not seen.
fn only_the_valid(checked: &Checked) {
    assert_eq!(
        requested_types(checked),
        [Scalar::Str, Scalar::F64, Scalar::Bool].map(|scalar| Some(Type::Scalar(scalar))),
        "{}",
        checked.report
    );
}

/// GEN-8, TYPE-10, TYPE-18, OPS-1: an operand of `type(...)` is not evaluated
/// and is checked. One that is not valid, grouped or not, is reported once,
/// makes no request, and leaves the requests around it as they are.
#[test]
fn an_invalid_cold_operand_makes_no_request() {
    let checked = module(concat!(
        "const fn pick<T>() -> i64 => 3\n",
        "const fn tagged<const K: Type>() -> i64 => 3\n",
        "instantiate tagged<type(\"x\")>\n",
        "instantiate tagged<type(pick<list<i64, 6us // 2>>())>\n",
        "instantiate tagged<(type(pick<list<i64, 6us // 2>>()))>\n",
        "instantiate tagged<type(1.5)>\n",
        "instantiate tagged<type(pick<list<i64, @2026-01-31 + 1M>>())>\n",
        "instantiate tagged<(type(pick<list<i64, @2026-01-31 + 1M>>()))>\n",
        "instantiate tagged<type(missing)>\n",
        "instantiate tagged<(type(missing))>\n",
        "instantiate tagged<(type(true))>\n",
        "instantiate tagged<type(6us // 2)>\n",
        "instantiate tagged<(type(6us // 2))>\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:44 operator/operator.no_candidate OPS-1",
            "m.hgl:6:45 operator/operator.no_candidate OPS-1",
            "m.hgl:8:40 type/list.size TYPE-10",
            "m.hgl:9:41 type/list.size TYPE-10",
            "m.hgl:10:25 name/name.unknown UNIT-10",
            "m.hgl:11:26 name/name.unknown UNIT-10",
            "m.hgl:13:29 operator/operator.no_candidate OPS-1",
            "m.hgl:14:30 operator/operator.no_candidate OPS-1",
        ],
        "{}",
        checked.report
    );
    only_the_valid(&checked);
}

/// GEN-8, EXPR-5: a value whose type is not the parameter's makes no request
/// either, a constant or one that waits for its cold operands.
#[test]
fn a_value_of_another_type_makes_no_request() {
    let checked = module(concat!(
        "const fn tagged<const K: Type>() -> i64 => 3\n",
        "const fn flagged<const K: bool>() -> i64 => 3\n",
        "const fn counted<const n: i64>() -> i64 => n\n",
        "instantiate tagged<type(\"x\")>\n",
        "instantiate tagged<3>\n",
        "instantiate tagged<(3)>\n",
        "instantiate tagged<type(1) == type(2)>\n",
        "instantiate tagged<(type(1) == type(2))>\n",
        "instantiate tagged<type(1.5)>\n",
        "instantiate counted<true && false>\n",
        "instantiate counted<(true && false)>\n",
        "instantiate counted<type(1) == type(2)>\n",
        "instantiate counted<(type(1) == type(2))>\n",
        "instantiate flagged<type(1)>\n",
        "instantiate flagged<(type(1))>\n",
        "instantiate tagged<(type(true))>\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:20 type/type.mismatch EXPR-5",
            "m.hgl:7:20 type/type.mismatch EXPR-5",
            "m.hgl:8:20 type/type.mismatch EXPR-5",
            "m.hgl:9:20 type/type.mismatch EXPR-5",
            "m.hgl:11:21 type/type.mismatch EXPR-5",
            "m.hgl:12:21 type/type.mismatch EXPR-5",
            "m.hgl:13:21 type/type.mismatch EXPR-5",
            "m.hgl:14:21 type/type.mismatch EXPR-5",
            "m.hgl:15:21 type/type.mismatch EXPR-5",
            "m.hgl:16:21 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
    only_the_valid(&checked);
}

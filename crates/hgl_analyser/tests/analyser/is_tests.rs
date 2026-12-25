//! The analyser against EXPR-34: `x is S` in an expression, a test of a value
//! or of a type (hgl-compiler#2779).

use crate::common;

use common::{as_annotated, marked};

/// EXPR-34: a test of a value is parsed, and refused until this compiler
/// reads it. A generic value parameter is a value (GEN-13), and so is what
/// names no struct.
#[test]
fn a_test_of_a_value_is_refused_until_it_is_read() {
    marked(&[(
        "demo.is_tests.hgl",
        "module demo.is_tests\n\
         abstract struct Shape { name: str }\n\
         struct Round : Shape { radius: f64 }\n\
         const fn value(shape: Shape) -> bool => shape is Round #! local:type/expression.is EXPR-34\n\
         const fn held<T>(x: T) -> bool => x is Round #! local:type/expression.is EXPR-34\n\
         const fn number<const N: i64>() -> bool => N is i64 #! local:type/expression.is EXPR-34\n\
         struct Box<T> { value: T }\n\
         const fn made() -> bool => Box<i64>(value: \"bad\") is Box<i64> #! local:type/expression.is EXPR-34\n\
         const fn wrapped(x: i64) -> bool => (Box<Round>(x)) is Box<Round> #! local:type/expression.is EXPR-34\n\
         const fn free<T>() -> bool => T is Round\n\
         const fn given() -> bool => free<3>() #! local:type/expression.is EXPR-34\n",
    )]);
}

/// EXPR-34, condition 6, CTRL-16: an `if` on a test of a type composes the
/// branch it selects, "and that branch alone is checked, for the type the
/// instance has".
#[test]
fn a_test_of_a_type_selects_one_branch() {
    as_annotated(
        "is_tests.types.hgl",
        include_str!("fixtures/is_tests.types.hgl"),
    );
}

/// CTRL-16: so it does in a graph, a node, an expression, a pass over the
/// fields of a struct, and with a pack's member.
#[test]
fn a_test_of_a_type_selects_in_any_body() {
    as_annotated(
        "is_tests.bodies.hgl",
        include_str!("fixtures/is_tests.bodies.hgl"),
    );
}

/// GEN-7j, condition 2: what the selected branch does is "judged here alone",
/// at the call that makes the instance. What follows the `if`, and an `if` on
/// a condition that is no constant, are judged where they are declared.
#[test]
fn the_selected_branch_is_judged_in_the_instance() {
    as_annotated(
        "is_tests.rejected.hgl",
        include_str!("fixtures/is_tests.rejected.hgl"),
    );
}

/// CTRL-16, EXPR-34: what each side of a test may be, which conditions select,
/// what the operand that is not evaluated says (EXPR-6), and the sizes and the
/// `requires` of the types in a branch that is read, and in one that is not.
#[test]
fn a_condition_selects_where_it_is_a_constant_expression() {
    as_annotated(
        "is_tests.conditions.hgl",
        include_str!("fixtures/is_tests.conditions.hgl"),
    );
}

/// UNIT-10: the names on either side are looked up as any are.
#[test]
fn a_test_looks_its_names_up() {
    let checked = common::module(
        "abstract struct Shape { name: str }\n\
         const fn right(shape: Shape) -> bool => shape is Rnd\n\
         const fn left(shape: Shape) -> bool => shp is Shape\n",
    );
    let unknown = checked.findings.iter();
    let unknown = unknown.filter(|finding| finding.code == "name/name.unknown");
    assert_eq!(unknown.count(), 2, "{}", checked.report);
}

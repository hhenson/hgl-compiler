//! The analyser against EXPR-34: `x is S` in an expression, a test of a value
//! or of a type (hgl-compiler#2779).

use crate::common;

use common::marked;

/// EXPR-34: the test is parsed, and refused until this compiler reads it.
#[test]
fn a_test_is_refused_until_it_is_read() {
    marked(&[(
        "demo.is_tests.hgl",
        "module demo.is_tests\n\
         abstract struct Shape { name: str }\n\
         struct Round : Shape { radius: f64 }\n\
         const fn value(shape: Shape) -> bool => shape is Round #! local:type/expression.is EXPR-34\n\
         const fn of_type<T>(x: T) -> i64 {\n\
             if T is Round { return 1 } #! local:type/expression.is EXPR-34\n\
             return 0\n\
         }\n",
    )]);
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

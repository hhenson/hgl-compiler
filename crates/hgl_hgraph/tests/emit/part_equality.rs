//! The hgraph target against core's structural `==` of a type whose part
//! has an equality the program declares (OPS-2, #1748).

use super::emit;

/// OPS-2, TYPE-6: a struct that holds itself through a `T?` field is not
/// written part by part yet, whichever order its fields are declared
/// in: `tail` before `grade` is declined as `grade` before `tail` is,
/// not compared by C++'s `==` of the tail (r18 5).
#[test]
fn a_type_that_holds_itself_is_declined_in_either_field_order() {
    let emitted = emit(&[(
        "demo.links.hgl",
        concat!(
            "module demo.links\n",
            "struct Grade {\n",
            "    label: str\n",
            "    rank: i64\n",
            "}\n",
            "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank\n",
            "struct Link {\n",
            "    tail: Link? = null\n",
            "    grade: Grade\n",
            "}\n",
            "struct Knot {\n",
            "    grade: Grade\n",
            "    tail: Knot? = null\n",
            "}\n",
            "const fn links(a: Link, b: Link) -> bool => a == b\n",
            "const fn knots(a: Knot, b: Knot) -> bool => a == b\n",
        ),
    )]);
    assert_eq!(
        emitted.reported,
        [
            "demo.links.hgl:15:47 the hgraph target does not write `==` of `Link`, which holds itself, by a part's own `==` yet",
            "demo.links.hgl:16:47 the hgraph target does not write `==` of `Knot`, which holds itself, by a part's own `==` yet",
        ]
    );
}

/// TYPE-16d, TYPE-14, OPS-2: beside a tuple's delta that may be null, a held
/// tuple of its `updated`'s type, nullable or not, is compared as that delta, on
/// either side, and so is a tuple inside one written out.
#[test]
fn a_tuple_beside_a_nullable_delta_is_compared_as_that_delta() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Row { cells: tuple<str, i64> }\n",
            "struct Nest { cells: tuple<tuple<str, i64>, i64> }\n",
            "const fn right(change: delta<Row>, held: tuple<str?, i64?>) -> bool => change.cells == held\n",
            "const fn left(change: delta<Row>, held: tuple<str?, i64?>) -> bool => held != change.cells\n",
            "const fn empty(change: delta<Row>, held: tuple<str?, i64?>?) -> bool => change.cells == held\n",
            "const fn nested(change: delta<Nest>) -> bool => change.cells == ((\"a\", 3), 4)\n",
        ),
    )]);
    assert_eq!(emitted.reported, [] as [&str; 0]);
}

/// OPS-2, TYPE-9: the comparison of a struct calls the payload's
/// declared equality for an atomic field, just as a field read would.
#[test]
fn an_atomic_field_uses_the_equality_of_its_held_value() {
    let unit = super::module(
        r#"module m
struct Grade {
    label: str
    rank: i64
}
impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank
struct Record { grade: atomic<Grade> }
const fn equal_records(a: Record, b: Record) -> bool => a == b
"#,
    );
    assert!(unit.contains("(lhs.grade_hgl, rhs.grade_hgl)"), "{unit}");
}

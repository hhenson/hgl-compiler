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
            "demo.links.hgl:15:45 the hgraph target does not write `==` of `Link`, which holds itself, by a part's own `==` yet",
            "demo.links.hgl:16:45 the hgraph target does not write `==` of `Knot`, which holds itself, by a part's own `==` yet",
        ]
    );
}

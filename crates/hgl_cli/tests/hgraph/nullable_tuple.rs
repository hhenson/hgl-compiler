//! Nullable tuples as graph inputs and results through the hgraph SDK driver
//! (TYPE-14, TYPE-15, #1777).

use super::{hgl_in, scratch, sdk_named, text, write};

/// TYPE-14, TYPE-15, OPS-2, ERR-12: a temporal value of a nullable tuple,
/// its positions scalars, an optional scalar, an enum, a struct and a nested
/// tuple, is one endpoint. A graph tests it against null on both ticks, a
/// present tuple and a published null, and compares two whole, a position by
/// the `==` the program selects for it (`Grade`'s ranks alone), `==` and `!=`;
/// it replays and records a present value, a null and a present value again;
/// a source yields whole values and a null to it; and a graph and a hook
/// refine it and read its positions, a nested one among them (#1777).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_nullable_tuple_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("nullable_tuple");
    let file = write(
        &root,
        "src/audit/nullable_tuple.hgl",
        concat!(
            "module audit.nullable_tuple\n",
            "enum Side { buy, sell }\n",
            "struct Grade {\n",
            "    label: str\n",
            "    rank: i64\n",
            "}\n",
            "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank\n",
            "fn same_grade(a: tuple<Grade, i64>?, b: tuple<Grade, i64>?) -> bool => a == b\n",
            "fn other_grade(a: tuple<Grade, i64>?, b: tuple<Grade, i64>?) -> bool => a != b\n",
            "fn present(x: tuple<i64, i64>?) -> bool => x != null\n",
            "fn absent(x: tuple<i64, i64>?) -> bool => x == null\n",
            "fn same(a: tuple<i64, i64>?, b: tuple<i64, i64>?) -> bool => a == b\n",
            "fn hold(x: tuple<i64, str?, Side, tuple<f64, bool>>?) -> tuple<i64, str?, Side, tuple<f64, bool>>? => x\n",
            "fn drive() -> tuple<i64, i64>? {\n",
            "    yield 0s: (1, 2)\n",
            "    yield 1s: null\n",
            "    yield 1s: (3, 4)\n",
            "}\n",
            "fn second_or_zero(x: tuple<i64, i64>?) -> i64 => if x != null { x[1] } else { 0 }\n",
            "fn nested_or(x: tuple<i64, str?, Side, tuple<f64, bool>>?) -> f64 {\n",
            "    when x != null { return x[3][0] + 1.0 }\n",
            "    when x == null { return -1.0 }\n",
            "}\n",
            "test whole_tuple_or_null {\n",
            "    let some: tuple<i64, i64>? = (1, 2)\n",
            "    assert eval present(x: [some, null]) == [true, false]\n",
            "    assert eval absent(x: [some, null, some]) == [false, true, false]\n",
            "    assert eval same(a: [some, null, null], b: [some, some, null]) == [true, false, true]\n",
            "}\n",
            "test mixed_positions_replay {\n",
            "    let a: tuple<i64, str?, Side, tuple<f64, bool>>? = (1, null, Side.sell, (2.5, true))\n",
            "    let b: tuple<i64, str?, Side, tuple<f64, bool>>? = (2, \"x\", Side.buy, (-0.5, false))\n",
            "    assert eval hold(x: [a, null, b]) == [a, null, b]\n",
            "}\n",
            "test a_source_yields_whole_values_and_a_null {\n",
            "    let one: tuple<i64, i64>? = (1, 2)\n",
            "    let three: tuple<i64, i64>? = (3, 4)\n",
            "    assert eval drive() == [0s: one, 1s: null, 2s: three]\n",
            "}\n",
            "test a_position_is_compared_by_its_selected_equality {\n",
            "    let pass: tuple<Grade, i64>? = (Grade(label: \"pass\", rank: 1), 3)\n",
            "    let merit: tuple<Grade, i64>? = (Grade(label: \"merit\", rank: 1), 3)\n",
            "    let fail: tuple<Grade, i64>? = (Grade(label: \"fail\", rank: 0), 3)\n",
            "    assert eval same_grade(a: [pass, pass, null, null], b: [merit, fail, merit, null]) == [true, false, false, true]\n",
            "    assert eval other_grade(a: [pass, pass, null, null], b: [merit, fail, merit, null]) == [false, true, true, false]\n",
            "}\n",
            "test refined_positions {\n",
            "    let some: tuple<i64, i64>? = (1, 2)\n",
            "    let a: tuple<i64, str?, Side, tuple<f64, bool>>? = (1, null, Side.sell, (2.5, true))\n",
            "    assert eval second_or_zero(x: [some, null, some]) == [2, 0, 2]\n",
            "    assert eval nested_or(x: [a, null]) == [3.5, -1.0]\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert_eq!(
        stdout,
        "passed   executable  audit.nullable_tuple::whole_tuple_or_null\n\
         passed   executable  audit.nullable_tuple::mixed_positions_replay\n\
         passed   executable  audit.nullable_tuple::a_source_yields_whole_values_and_a_null\n\
         passed   executable  audit.nullable_tuple::a_position_is_compared_by_its_selected_equality\n\
         passed   executable  audit.nullable_tuple::refined_positions\n\
         rejection cases: 0 passed, 0 failed\n\
         executable cases: 5 passed, 0 failed, 0 not run\n"
    );
}

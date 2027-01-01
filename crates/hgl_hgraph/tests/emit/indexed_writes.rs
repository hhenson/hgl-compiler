//! Graph writeback and concrete field selection in the emitted C++ and runtime.

use super::{emit_with, in_order, module};

/// TIME-9a.3, IDX-7: check both sides of the Int guard and the leaf's
/// startup write because State::set deduces the literal's type.
#[test]
fn chosen_leaf_and_structure_guard_scalar_types() {
    let unit = module(
        r#"module m
abstract struct Shape { name: str }
struct Round : Shape { radius: f64 }
fn size(key: str, first: Round, second: Round) -> i64 {
    var book: dict<str, Shape> = {"x": first}
    book[key] = second
    return len(book)
}
"#,
    );
    assert!(unit.contains("::hglrt::structure_held_back_port("));
    assert!(unit.contains("::hglrt::check_structure_read("));
    assert!(unit.contains("::hgraph::In<\"held_back_0\", ::hgraph::TS<::hgraph::Int>,"));
    let given = include_str!("../../../../runtime/hgraph/include/hglrt/given.h");
    in_order(
        given,
        &[
            "using StructureState = hgraph::TS<hgraph::Int>;",
            "publish_guard(hgraph::Out<StructureState>& out, hgraph::Int state,",
            "out.set(state);",
        ],
    );
    let made = include_str!("../../../../runtime/hgraph/src/made.cpp");
    in_order(
        made,
        &[
            "struct ChosenLeaf {",
            "static void start(hgraph::State<hgraph::Int> previous) { previous.set(hgraph::Int{-1}); }",
            "hgraph::TSL<Field, 2>",
            "hgraph::State<hgraph::Int> previous,",
            "hgraph::Out<hgraph::TSL<Field, 1>> out",
            "const hgraph::Int at =",
            "write_child(target, fields.base().indexed_child_at(",
            "previous.set(at);",
        ],
    );
}

/// EXPR-15: "`point.x = price` rebinds `point` to a new connection". A
/// field or a tuple position of a `var` connection, at any depth, is a new
/// structural port that the `var` is given; the `let` taken before keeps
/// the port it took (#944). A fixed list's element is replaced in the same
/// way, at the index read before the value (GEN-21e, #1577). A growing
/// list uses a write node (IDX-7).
#[test]
fn a_field_assignment_rebinds_the_var() {
    let emitted = emit_with(
        &[
            (
                "demo.rebind_place.hgl",
                include_str!(
                    "../../../hgl_cli/tests/hgraph/fixtures/full/places/demo.rebind_place.hgl"
                ),
            ),
            (
                "m.hgl",
                concat!(
                    "module m\n",
                    "\n",
                    "fn changed(items: list<i64, 2>, second: i64) -> i64 {\n",
                    "    var held = items\n",
                    "    held[0] = second\n",
                    "    return held[0]\n",
                    "}\n",
                    "fn growing(items: list<i64>, second: i64) -> i64 {\n",
                    "    var held = items\n",
                    "    held[0] = second\n",
                    "    return held[0]\n",
                    "}\n",
                    "fn nested(rows: list<list<i64>>, i: i64, value: i64) -> list<list<i64>> {\n",
                    "    var copy = rows\n",
                    "    copy[i][0] = value\n",
                    "    return copy\n",
                    "}\n",
                ),
            ),
        ],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let growing = emitted.module_cpp("m");
    assert!(growing.contains("::hglrt::replaced_index(held_hgl,"));
    // GEN-21e.2: copy[i] and next[key] in inserted use bracket readers.
    let unit = emitted.module_cpp("demo-rebind_place");
    for cpp in [&growing, &unit] {
        assert!(
            cpp.contains("::hglrt::indexed_child<::hglrt::Selected"),
            "{cpp}"
        );
    }
    for written in [
        "const ::hgraph::Port<::hgraph::NativeTSB<::hgl::demo_hgl::rebind_place_hgl::m_::Point_hgl>> alias_hgl = chosen_hgl;",
        "chosen_hgl = ::hglrt::replaced_field<0>(chosen_hgl, second_hgl);",
        // The innermost field is replaced first, in the port of its parent.
        "const auto parent_00_ = ::hglrt::field_port<0>(moved_hgl);",
        "moved_hgl = ::hglrt::replaced_field<0>(moved_hgl, ::hglrt::replaced_field<1>(parent_00_, height_hgl));",
        "held_hgl = ::hglrt::replaced_field<1>(held_hgl, second_hgl);",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
    // GEN-21e.2–3: plain writeback reads after the selection. Compound
    // writeback must reuse the one path read before it (EXPR-18).
    let assignment = |name: &str| {
        let start = unit
            .split_once(&format!("namespace n_::{name}_hgl\n"))
            .unwrap()
            .1;
        let body = start.split_once("current_hgl = first_hgl;").unwrap().1;
        body.split_once("current_hgl = ::hglrt::replaced_field")
            .unwrap()
    };
    let (plain, _) = assignment("plain");
    assert!(
        plain
            .split_once("current_hgl = ::hglrt::selection_field")
            .unwrap()
            .1
            .contains("::hglrt::field_port<0>(current_hgl)")
    );
    let (compound, writeback) = assignment("compound");
    let (left, _) = compound
        .split_once("current_hgl = ::hglrt::selection_field")
        .unwrap();
    assert!(left.contains("const auto parent_00_ = current_hgl;"));
    assert!(left.contains("const auto port_01_ = ::hglrt::field_port<0>(parent_00_);"));
    assert!(left.contains("::hglrt::field_port<1>(port_01_)"));
    assert_eq!(compound.matches("::hglrt::field_port<").count(), 2);
    assert!(writeback.starts_with("<0>(parent_00_, ::hglrt::replaced_field<1>(port_01_,"));
    // EXPR-2: the first written argument is the last parameter.
    let ordered = unit.split_once("namespace n_::ordered_hgl\n").unwrap().1;
    let (before, after) = ordered
        .split_once("current_hgl = ::hglrt::selection_field")
        .unwrap();
    // EXPR-2: lowering snapshots the mutable connection in a port alias.
    assert!(
        before.contains("const auto port_00_ = current_hgl;"),
        "{before}"
    );
    assert!(after.contains("const auto argument_09_ = current_hgl;"));
    assert!(after.contains("digits_hgl(wiring_, argument_09_, port_08_, port_00_)"));
    for test in [
        "earlier_alias",
        "nested_field",
        "tuple_position",
        "compound_and_constant",
        "other_field_ticks",
        "saved_parents",
        "written_order",
        "moving_entry",
        "growing_positions",
        "nested_entry",
        "membership_follows_the_written_field",
    ] {
        assert_eq!(emitted.blocked(test), None, "{test}");
    }
}

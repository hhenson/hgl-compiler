//! TYPE-9, TYPE-14, TYPE-15, TYPE-16, TST-5 (#2994): connections and traces of
//! `tuple<>?` and nested nullable tuples containing `tuple<>` (such as
//! `tuple<tuple<>, i64>?`).

use super::emit_with;

/// TYPE-9, TYPE-14, TYPE-15, TST-5 (#2994): `tuple<>?` is a temporal value
/// (`TS<Optional<std::tuple<>>>`). Because `delta<tuple<>>` is `tuple<>`
/// (TYPE-16), `Cell<std::optional<std::tuple<>>>` is the optional itself
/// (`publishes_whole`), so replayed cells construct `std::optional<std::tuple<>>`
/// directly from `std::tuple<>{}` or `std::nullopt` rather than wrapping in
/// `Whole<...>`.
#[test]
fn nullable_empty_tuple_connection_and_trace_cells_are_written() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "fn present(x: tuple<>?) -> bool => x != null\n",
                "fn same(a: tuple<>?, b: tuple<>?) -> bool => a == b\n",
                "fn echo(x: tuple<>?) -> tuple<>? => x\n",
                "fn delta_pub(x: i64) -> tuple<>? {\n",
                "    when {\n",
                "        if x == 0 {\n",
                "            return delta<tuple<>?>()\n",
                "        } else {\n",
                "            return delta<tuple<>?>(value: ())\n",
                "        }\n",
                "    }\n",
                "}\n",
                "\n",
                "test empty_tuple_nullable {\n",
                "    assert eval present(x: [(), null, ()]) == [true, false, true]\n",
                "    assert eval same(a: [(), null, ()], b: [(), (), null]) == [true, false, false]\n",
                "    assert eval echo(x: [(), null, ()]) == [(), null, ()]\n",
                "    assert eval delta_pub(x: [1, 0, 2]) == [(), null, ()]\n",
                "    assert eval present(x: [delta<tuple<>?>(value: ()), delta<tuple<>?>(), ()]) == [true, false, true]\n",
                "    assert eval present(x: [0s: (), 1s: null, 2s: ()]) == [0s: true, 1s: false, 2s: true]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("empty_tuple_nullable"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let payload = "::std::tuple<>";
    let schema = format!("::hgraph::TS<::hgraph::Optional<{payload}>>");
    for written in [
        format!("::hglrt::shared_node<::hglrt::CompareNull<{schema}, false>>(wiring_, x_hgl)"),
        format!(
            "::hglrt::shared_node<::hglrt::CompareNullable<{schema}, true>>(wiring_, a_hgl, b_hgl)"
        ),
        "::std::optional<::std::tuple<>>{::std::tuple<>{}}".to_string(),
        "::std::optional<::std::tuple<>>{::std::nullopt}".to_string(),
    ] {
        assert!(unit.contains(&written), "{written} in\n{unit}");
    }
    assert!(
        !unit.contains("::hglrt::testing::Whole<::std::optional<::std::tuple<>>>"),
        "tuple<>? publishes whole so its cell must not wrap in Whole<...>\n{unit}"
    );
}

/// TYPE-9, TYPE-14, TYPE-15, ERR-12, OPS-2, TST-5 (#2994): nested nullable
/// tuples containing `tuple<>` (`tuple<tuple<>, i64>?` and `tuple<tuple<>>?`)
/// replay, compare, and project their payload.
#[test]
fn nested_nullable_tuple_with_empty_tuple_position_is_written() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "fn present(x: tuple<tuple<>, i64>?) -> bool => x != null\n",
                "fn second(x: tuple<tuple<>, i64>?) -> i64 => if x != null { x[1] } else { 0 }\n",
                "fn same(a: tuple<tuple<>, i64>?, b: tuple<tuple<>, i64>?) -> bool => a == b\n",
                "fn deep(x: tuple<tuple<>>?) -> bool => x != null\n",
                "\n",
                "test nested_empty_tuple_nullable {\n",
                "    let some: tuple<tuple<>, i64>? = ((), 1)\n",
                "    assert eval present(x: [((), 1), null, ((), 3)]) == [true, false, true]\n",
                "    assert eval second(x: [((), 1), null, ((), 3)]) == [1, 0, 3]\n",
                "    assert eval same(a: [some, null], b: [some, some]) == [true, false]\n",
                "    assert eval deep(x: [((),), null, ((),)]) == [true, false, true]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("nested_empty_tuple_nullable"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let payload = "::std::tuple<::std::tuple<>, ::hgraph::Int>";
    let schema = format!("::hgraph::TS<::hgraph::Optional<{payload}>>");
    let projected = "::hgraph::UnNamedTSB<::hgraph::Field<\"0\", ::hgraph::UnNamedTSB<>>, ::hgraph::Field<\"1\", ::hgraph::TS<::hgraph::Int>>>";
    for written in [
        format!("::hglrt::shared_node<::hglrt::CompareNull<{schema}, false>>(wiring_, x_hgl)"),
        format!(
            "::hglrt::shared_node<::hglrt::CompareNullable<{schema}, true>>(wiring_, a_hgl, b_hgl)"
        ),
        format!(
            "::hglrt::shared_node<::hglrt::ProjectNullablePayload<{schema}, {projected}>>(wiring_"
        ),
        format!(
            "::hglrt::testing::Cell<::std::optional<{payload}>>{{::hglrt::testing::Whole<::std::optional<{payload}>>{{::std::optional<{payload}>{{{payload}{{::std::tuple<>{{}}, 1}}}}}}}}"
        ),
        format!(
            "::hglrt::testing::Cell<::std::optional<{payload}>>{{::hglrt::testing::Whole<::std::optional<{payload}>>{{::std::optional<{payload}>{{::std::nullopt}}}}}}"
        ),
    ] {
        assert!(unit.contains(&written), "{written} in\n{unit}");
    }
}

/// TYPE-14, TYPE-16 (#2994): a non-empty nullable tuple containing `tuple<>`
/// still refuses partial deltas and still rejects unsupported sibling positions.
#[test]
fn nested_empty_tuple_nullable_keeps_delta_and_position_guards() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "fn listed(x: tuple<tuple<>, list<i64>>?) -> bool => x != null\n",
                "fn give(x: i64) -> tuple<tuple<>, i64>? {\n",
                "    when {\n",
                "        let change: delta<tuple<tuple<>, i64>> = (null, x)\n",
                "        return change\n",
                "    }\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    let mut reported = emitted.reported.clone();
    reported.sort();
    assert_eq!(
        reported,
        vec![
            "m.hgl:2:11 the hgraph target does not write a temporal value of `tuple<tuple<>, list<i64>>?` yet",
            "m.hgl:6:16 the hgraph target does not write a delta published to `tuple<tuple<>, i64>?` yet",
        ]
    );
}

//! The windows' family: the C++ of a window's value, delta, traces and
//! results, and the window forms the target reports (TYPE-11, TIME-7,
//! END-9, TST-16).

use std::sync::LazyLock;

use super::*;

/// OPS-17, FN-12: core converts the connection and the lifted reader
/// receives a list once the default minimum of three is reached.
#[test]
fn core_converts_a_connection_to_a_window() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "const fn first(prices: list<f64>) -> f64 => prices[0]\n",
                "fn oldest(price: f64) -> f64 => first(convert<rolling_window<f64, 3>>(price))\n",
                "test converted { assert eval oldest([1.0, 2.0, 3.0, 4.0]) == [_, _, 1.0, 2.0] }\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    assert_eq!(emitted.blocked("converted"), None);
}

/// The windows' family (TYPE-11; core's END-9): a window of a tick count
/// is hgraph's `TSW` and one of a duration its `TSWDuration`; a window's
/// value, its delta and `removed_value` are read through the runtime
/// library's `windows.h`, each in the form its place takes (ERR-14); a
/// lifted helper is given a window only where it is all valid (FN-12);
/// and a trace of a window is one of its V, which core's `replay` and
/// `record` of the window publish and record (TST-16).
#[test]
fn windows_are_written() {
    let emitted = emit_with(
        &[(
            "demo.windows.hgl",
            include_str!("../../../hgl_cli/tests/hgraph/fixtures/windows/demo.windows.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.windows", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-windows.cpp")
        .unwrap()
        .text;
    for written in [
        "::hgraph::Out<::hgraph::TSW<::hgraph::Int, 3, 2>> out_",
        "::hgraph::Out<::hgraph::TSWDuration<::hgraph::Int, 3, 1>> out_",
        "arrival_.hold(::hglrt::checked_whole(reading_hgl));",
        "::hglrt::checked_whole<::hglrt::read_as::result>(readings_hgl)",
        "::hglrt::fn_removed_value_checked(readings_hgl)",
        "::hglrt::fn_delta_value_checked(readings_hgl)",
        "::hglrt::fn_all_valid(readings_hgl)",
        // FN-12: a lifted helper is given the window's `list<V>`, and is
        // not called where the window is valid and not all valid.
        "::hgraph::In<\"readings\", ::hgraph::TSW<::hgraph::Int, 3, 2>> readings_hgl",
        "if (!::hglrt::fn_admitted(readings_hgl))\n            {\n                return;\n            }\n            ::hglrt::publish(out_, ::hgl::demo_hgl::windows_hgl::m_::total_hgl(::hglrt::borrow_window(readings_hgl)));",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
    // CEVAL-1, TST-16: core's `replay` of a window publishes each arrival,
    // a V, and its `record` keeps a V for each tick that has a delta.
    let core = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-core.cpp")
        .unwrap()
        .text;
    for written in [
        "using yielded_type_ = ::hglrt::Yielded<::hgraph::Int>;\n    using body_type_ = ::hglrt::generator<yielded_type_>;\n\n    // The body (SOURCE-1), given its configuration by value.\n    static body_type_ body_([[maybe_unused]] ::hglrt::list<::std::tuple<::hgraph::DateTime, ::hgraph::Int>> items_hgl)",
        "[&out_](::hgraph::Int value_) { ::hglrt::publish(out_, value_); }",
        "::hgraph::In<\"input\", ::hgraph::TSWDuration<::hgraph::Int, 3, 0>> input_hgl",
    ] {
        assert!(core.contains(written), "{written} in\n{core}");
    }
}

/// The two arrival-delta checks inspect the same emitted program.
fn window_trace() -> &'static Emitted {
    static EMITTED: LazyLock<Emitted> = LazyLock::new(|| {
        emit_with(
            &[(
                "demo.window_trace.hgl",
                include_str!(
                    "../../../hgl_cli/tests/hgraph/fixtures/windows/demo.window_trace.hgl"
                ),
            )],
            &hgl_hgraph::runtime::provides,
        )
    });
    &EMITTED
}

/// TST-16, TYPE-11, TYPE-16, CEVAL-4: the store, eval and value helper
/// agree on the arrival type even though a window holds a list.
#[test]
fn a_dictionary_trace_keeps_the_window_arrival_delta() {
    let emitted = window_trace();
    assert_eq!(emitted.reported, Vec::<String>::new());
    let contains = |part: &str| {
        emitted
            .output
            .files
            .iter()
            .any(|file| file.text.contains(part))
    };
    let held = "::hglrt::dict<::hgraph::Int, ::hglrt::list<::hgraph::Int>>";
    let change = "::hglrt::dict_delta<::hgraph::Int, ::hglrt::list<::hgraph::Int>, ::hgraph::Int>";
    let items = format!("::hglrt::list<::std::tuple<::hgraph::DateTime, {change}>>");
    assert!(contains(&format!("put_GlobalState_str_V<{items}>")));
    assert!(contains(&format!("testing::evaluate<{held}, {change}>")));
    assert!(contains(&format!("testing::Dense<{held}, {change}>")));
    assert!(contains(&format!("const {items}& items_hgl")));
    assert!(contains(
        "entries_hgl(::hglrt::testing::publications(v_hgl))"
    ));
}

/// TST-5, TST-16, TYPE-11, TYPE-16, CEVAL-4: a list, a fixed list and a
/// tuple of windows name the arrival delta core's `record` stores in
/// their eval, their written traces and each written cell (#2072).
#[test]
fn list_and_tuple_traces_keep_the_window_arrival_delta() {
    let emitted = window_trace();
    assert_eq!(emitted.reported, Vec::<String>::new());
    let contains = |part: &str| {
        emitted
            .output
            .files
            .iter()
            .any(|file| file.text.contains(part))
    };
    let samples = "::hglrt::list<::hgraph::Int>";
    let fixed = format!("::std::array<{samples}, 2>");
    let grown = format!("::hglrt::list<{samples}>");
    let paired = format!("::std::tuple<{samples}, ::hgraph::Int>");
    let pair_change = format!("::hglrt::tuple_delta<{paired}, ::hgraph::Int, ::hgraph::Int>");
    for (held, change) in [
        (
            fixed.clone(),
            format!("::hglrt::list_delta<{fixed}, ::hgraph::Int>"),
        ),
        (
            grown.clone(),
            format!("::hglrt::list_delta<{grown}, ::hgraph::Int>"),
        ),
        (paired.clone(), pair_change.clone()),
    ] {
        let items = format!("::hglrt::list<::std::tuple<::hgraph::DateTime, {change}>>");
        assert!(
            contains(&format!("put_GlobalState_str_V<{items}>")),
            "{held}"
        );
        assert!(
            contains(&format!("testing::evaluate<{held}, {change}>")),
            "{held}"
        );
        assert!(
            contains(&format!("testing::Dense<{held}, {change}>")),
            "{held}"
        );
        assert!(
            contains(&format!("testing::Cell<{held}, {change}>")),
            "{held}"
        );
    }
    let paired_change = format!("{paired}, {pair_change}");
    assert!(contains(&format!("testing::Timed<{paired_change}>")));
    assert!(contains(
        "counted_first_hgl(::hglrt::testing::publications(fixed_hgl))"
    ));
    assert!(contains(
        "paired_first_hgl(::hglrt::testing::publications(tupled_hgl))"
    ));
    // TST-9, CEVAL-2: a written trace replays its arrivals to the input.
    assert!(contains(&format!(
        "testing::replay_items(::hglrt::testing::Dense<{fixed}, ::hglrt::list_delta<{fixed}, ::hgraph::Int>>"
    )));
    assert!(contains(&format!(
        "testing::replay_items(::hglrt::testing::Timed<{paired_change}>"
    )));
    // TST-9, TIME-7: an empty list of windows written whole is a cell of
    // the same delta.
    assert!(contains(&format!(
        "testing::Cell<{grown}, ::hglrt::list_delta<{grown}, ::hgraph::Int>>{{::hglrt::testing::Whole<{grown}>{{"
    )));
}

/// FN-11, FN-12, TYPE-11: a window given to a lifted helper whose
/// parameter has a default binds the default where the window is not
/// valid, is given as the `list<V>` its read gives where it is all
/// valid, and calls nothing where it is valid and not all valid.
#[test]
fn a_window_given_to_a_lifted_default_is_read_as_its_list() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "const fn total(values: list<i64> = [0]) -> i64 {\n",
                "    var sum = 0\n",
                "    for value in values {\n",
                "        sum = sum + value\n",
                "    }\n",
                "    return sum\n",
                "}\n",
                "\n",
                "fn kept(reading: i64) -> rolling_window<i64, 2> {\n",
                "    when { return reading }\n",
                "}\n",
                "\n",
                "fn totals(reading: i64) -> i64 {\n",
                "    return total(kept(reading))\n",
                "}\n",
                "\n",
                "test totalled {\n",
                "    assert eval totals(reading: [1, 2, 3]) == [_, 3, 5]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("totalled"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    for written in [
        "::hgraph::In<\"values\", ::hgraph::TSW<::hgraph::Int, 2, 2>, ::hgraph::InputValidity::Unchecked> input_00_",
        "if (::hglrt::fn_valid(input_00_) && !::hglrt::fn_admitted(input_00_))",
        "const ::hglrt::list<::hgraph::Int> values_hgl = ::hglrt::fn_valid(input_00_) ? ::hglrt::list<::hgraph::Int>{::hglrt::checked_whole(input_00_)} : ::hglrt::list<::hgraph::Int>{::hglrt::list<::hgraph::Int>{0}};",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
}

/// TYPE-11, EXPR-7, ERR-14: index the checked samples without copying the history.
#[test]
fn a_direct_window_value_index_borrows_the_samples() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn oldest(readings: rolling_window<i64, 2>) -> i64 {\n",
                "    when {\n",
                "        if all_valid(readings) { return readings[0] }\n",
                "    }\n",
                "}\n",
                "\n",
                "test reads_the_oldest_held_value {\n",
                "    assert eval oldest(readings: [3, 4, 5]) == [_, 3, 4]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("reads_the_oldest_held_value"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains(
            "::hglrt::publish(out_, ::hglrt::item(::hglrt::borrow_window(readings_hgl), 0));"
        ),
        "{unit}"
    );
    assert!(!unit.contains("::hglrt::child(readings_hgl"), "{unit}");
}

/// A window the target does not write yet is reported where its type is
/// written, and blocks what reaches it: one of a nullable list, whose delta
/// is the atomic's own (TYPE-11). Direct window invalidation is supported (END-4).
#[test]
fn a_window_not_written_yet_is_reported() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn kept(reading: f64) -> rolling_window<list<f64>?, 3> {\n",
                "    when { return [reading] }\n",
                "}\n",
                "\n",
                "fn counted(readings: rolling_window<i64, 2>) -> i64 {\n",
                "    when { return delta_value(readings) }\n",
                "}\n",
                "\n",
                "test a_nullable_window {\n",
                "    assert eval kept(reading: [1.0, 2.0]) == [[1.0], [2.0]]\n",
                "}\n",
                "\n",
                "fn cleared(reading: i64) -> rolling_window<i64, 2> {\n",
                "    inject out\n",
                "    when { invalidate(out) }\n",
                "}\n",
                "\n",
                "test a_window {\n",
                "    assert eval counted(readings: [1, 2]) == [1, 2]\n",
                "}\n",
                "\n",
                "test an_invalidated_window {\n",
                "    assert eval cleared(reading: [1]) == []\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(
        emitted.blocked("a_nullable_window").as_deref(),
        Some(
            "m.hgl:12:12 the hgraph target does not write the type `rolling_window<list<f64>?, 3>` yet"
        )
    );
    assert!(
        emitted.reported.contains(
            &"m.hgl:3:4 the hgraph target does not write a temporal value of `rolling_window<list<f64>?, 3>` yet"
                .to_string()
        ),
        "{:?}",
        emitted.reported
    );
    assert_eq!(emitted.blocked("a_window"), None);
    // END-4 of a window result.
    assert_eq!(emitted.blocked("an_invalidated_window"), None);
}

/// What a node's `when` writes of its window result is held until its
/// evaluation ends, and arrives once (END-5: "Further writes to the
/// already modified endpoint in the same evaluation update its
/// publication"; TYPE-11: "A window takes at most one value a cycle"): its
/// handlers run inside `::hglrt::WindowArrival::run`, and each write holds
/// its value. A write then `invalidate(out)` (END-4: "publish then
/// invalidate leaves the endpoint invalid") discards the write.
/// `valid(out)` asks the held arrival (TIME-7), and `last_modified(out)` is
/// what it was before the evaluation (TIME-9).
#[test]
fn a_window_result_holds_its_arrival_until_the_evaluation_ends() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn twice(reading: i64) -> rolling_window<i64, 2> {\n",
                "    inject out\n",
                "    when {\n",
                "        out = reading\n",
                "        out = reading + 10\n",
                "    }\n",
                "}\n",
                "\n",
                "fn dropped(reading: i64) -> rolling_window<i64, 2> {\n",
                "    inject out\n",
                "    when {\n",
                "        out = reading\n",
                "        invalidate(out)\n",
                "    }\n",
                "}\n",
                "\n",
                "fn looked(reading: i64) -> rolling_window<i64, 2> {\n",
                "    inject out\n",
                "    when {\n",
                "        out = reading\n",
                "        if valid(out) && last_modified(out) == null {\n",
                "            out = reading + 1\n",
                "        }\n",
                "    }\n",
                "}\n",
                "\n",
                "test written_twice {\n",
                "    assert eval twice(reading: [1, 2]) == [11, 12]\n",
                "}\n",
                "\n",
                "test written_then_invalidated {\n",
                "    assert eval dropped(reading: [1]) == []\n",
                "}\n",
                "\n",
                "test written_then_read {\n",
                "    assert eval looked(reading: [1]) == [2]\n",
                "}\n",
                "\n",
                "fn selected(reading: i64) -> rolling_window<i64, 2> {\n",
                "    inject out\n",
                "    when { out = reading }\n",
                "    when valid(out, reading) { out = reading + 10 }\n",
                "}\n",
                "\n",
                "test selected_by_its_validity {\n",
                "    assert eval selected(reading: [1]) == [11]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.blocked("written_twice"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    for written in [
        "::hglrt::WindowArrival<decltype(out_)> arrival_{out_};\n        arrival_.run([&] {\n",
        "arrival_.hold(::hglrt::checked_whole(reading_hgl));\n                arrival_.hold(::hglrt::add__i64_i64(::hglrt::checked_whole(reading_hgl), 10));\n",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
    assert_eq!(emitted.blocked("written_then_invalidated"), None);
    assert!(
        unit.contains("(invalidated_.mark(), arrival_.invalidate());"),
        "{unit}"
    );
    assert_eq!(emitted.blocked("written_then_read"), None);
    assert!(unit.contains("::hglrt::fn_valid(arrival_)"), "{unit}");
    // TIME-9: read before the handlers run, so that no write moves it.
    let before = "const auto last_modified_ = ::hglrt::fn_last_modified(out_);\n";
    assert_eq!(unit.matches("fn_last_modified(").count(), 1, "{unit}");
    let snapshot = unit.find(before).expect("timestamp snapshot");
    let hold = unit
        .find("arrival_.hold(::hglrt::checked_whole(reading_hgl));\n                if")
        .expect("arrival held before reading the timestamp");
    assert!(snapshot < hold, "{unit}");
    assert!(!unit.contains("arrival_.observe()"), "{unit}");
    // A handler's header that names the window result, whose guard is
    // tested where the evaluation may hold a write of it.
    assert_eq!(
        emitted.blocked("selected_by_its_validity").as_deref(),
        Some(
            "m.hgl:44:5 the hgraph target does not write a handler that selects on a node's own window result yet"
        )
    );
}

/// TIME-9, END-6: a window handler can select on the previous timestamp.
#[test]
fn a_window_guard_reads_the_previous_timestamp() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "fn first(reading: i64) -> rolling_window<i64, 2> {\n",
                "    inject out\n",
                "    when last_modified(out) == null { out = reading }\n",
                "}\n",
                "test first_arrival { assert eval first(reading: [1, 2]) == [1, _] }\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    assert_eq!(emitted.blocked("first_arrival"), None);
}

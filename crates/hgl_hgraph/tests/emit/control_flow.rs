//! Branches, loops and `switch`, over connections and in value code (CTRL-2,
//! CTRL-5 to CTRL-7, CTRL-14, CTRL-15, UNIT-12).

use super::{assert_goldens, emit, emit_with};

/// Control flow over connections in a graph (`demo.control`): each
/// branch of an `if` or a `switch` over a connection is a child graph,
/// which hgraph's `compiled::switch_` runs while it is selected (CTRL-2,
/// CTRL-13 to CTRL-15), taking the connections it reads of the graph
/// around it whole (CTRL-7) and its ordinary values as configuration.
#[test]
fn control_flow_is_written() {
    let emitted = emit_with(
        &[(
            "demo.control.hgl",
            include_str!("../../../hgl_cli/tests/hgraph/fixtures/values/demo.control.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.control", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-control.cpp")
        .unwrap()
        .text;
    // CTRL-3: the branch of no `else` never ticks; CTRL-6: a `switch`
    // with no `default` fails for a value no case has.
    assert!(unit.contains("return ::hglrt::never<::hgraph::TS<::hgraph::Int>>(wiring_);"));
    assert!(
        unit.contains(
            "::hglrt::unmatched<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>(wiring_, key_)"
        )
    );
    // CTRL-3: "An outputless if has no synthetic result".
    assert!(unit.contains("::hglrt::if_sink_("));
    // An ordinary value a branch reads is its configuration.
    assert!(unit.contains("::hgraph::Scalar<\"factor\", ::hgraph::Int> factor"));
    // UNIT-10, UNIT-12, CTRL-5, CTRL-14 (#1506): distinct locals with the same
    // source spelling get distinct C++ identifiers inside generated selection
    // children, including across nested captures.
    assert!(unit.contains("answer_hgl_l3_"));
    assert!(unit.contains("answer_hgl_l4_ = answer_hgl_l3_;"));
    assert!(unit.contains("::hgraph::Scalar<\"answer#l4\", ::hgraph::Int> configuration_04_"));
}

/// CTRL-10, EXPR-5, TYPE-8, TYPE-14: nested conditionals emit with the
/// common type of their value arms, including nullable float and any.
#[test]
fn conditional_values_emit_with_their_common_type() {
    let emitted = emit_with(
        &[(
            "demo.conditional_types.hgl",
            include_str!(
                "../../../hgl_cli/tests/hgraph/fixtures/values/demo.conditional_types.hgl"
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    for name in [
        "conditional_literals_widen_to_float",
        "conditional_any_arms_keep_their_type",
    ] {
        assert_eq!(emitted.blocked(name), None, "{name}");
    }
}

/// CTRL-15: both passes project from the one producer wired before them.
/// The sum in the executable case alone cannot distinguish two producer calls.
#[test]
fn fixed_list_loop_wires_the_producer_once_before_both_positions() {
    let emitted = emit_with(
        &[(
            "audit.loop_nonlocal.hgl",
            include_str!(
                "../../../hgl_cli/tests/hgraph/fixtures/full/branches/audit.loop_nonlocal.hgl"
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let module = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-audit-loop_nonlocal.cpp")
        .unwrap()
        .text;
    let body = module
        .split_once("namespace n_::use_pair_hgl")
        .unwrap()
        .1
        .split_once("}  // namespace n_::use_pair_hgl")
        .unwrap()
        .0;
    let call = "::w_::pack_pair_hgl(";
    assert_eq!(body.matches(call).count(), 1, "{body}");
    let mut lines = body.lines();
    let held = lines
        .by_ref()
        .find(|line| line.contains(call))
        .unwrap()
        .split_once(" = ")
        .unwrap()
        .0
        .split_whitespace()
        .last()
        .unwrap();
    let source = lines
        .by_ref()
        .find(|line| line.contains("const auto each_source_"))
        .unwrap();
    assert!(source.ends_with(&format!(" = {held};")), "{body}");
    let held = source
        .split_once(" = ")
        .unwrap()
        .0
        .split_whitespace()
        .last()
        .unwrap();
    assert_eq!(body.matches("::hglrt::element_port(").count(), 2, "{body}");
    for position in 0..2 {
        let child = format!("::hglrt::element_port({held}, {position})");
        assert!(
            lines.any(|line| line.contains(&child)),
            "expected {child} in order: {body}"
        );
    }
}

/// What the control family does not write yet is reported where it is
/// written: a `return` under a branch selected at runtime in a loop
/// over an ordinary collection or an unresolved range (CTRL-5). Multiple assignments in
/// a neighboring function still emit (CTRL-4).
#[test]
fn control_flow_not_written_yet_is_reported() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn first_open(open: bool, value: i64, const items: list<i64>) -> i64 {\n",
                "    for item in items {\n",
                "        if open { return value + item }\n",
                "    }\n",
                "    return value\n",
                "}\n",
                "\n",
                "fn both(open: bool, a: i64, b: i64) -> i64 {\n",
                "    var x = a\n",
                "    var y = b\n",
                "    if open {\n",
                "        x = b\n",
                "        y = a\n",
                "    }\n",
                "    return x + y\n",
                "}\n",
                "\n",
                "test a_loop { assert eval first_open(open: [true, false, true], value: [1, 2, 3], items: [10, 20]) == [11, 2, 13] }\n",
                "\n",
                "test two_vars { assert eval both(open: [true], a: [1], b: [2]) == [3] }\n",
                "fn ranged(open: bool, const limit: i64) -> i64 {\n",
                "    for i in 0..<limit { if open { return i } }\n",
                "    return -1\n",
                "}\n",
                "test unknown_range { assert eval ranged([true], 2) == [0] }\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(
        emitted.blocked("a_loop").as_deref(),
        Some(
            "m.hgl:5:9 the hgraph target does not write a `return` under a branch selected at runtime in a loop over ordinary values or a range with unresolved bounds yet"
        )
    );
    assert!(
        emitted
            .blocked("unknown_range")
            .unwrap()
            .contains(hgl_lower::reasons::UNROLLED_RETURN.text)
    );
    assert_eq!(emitted.blocked("two_vars"), None);
}

/// CTRL-5, CTRL-14, CTRL-15 (#1503): each guarded pass writes the passes
/// after it in both arms. Forty passes would write 2^40 - 1 copies; the
/// writer's budget counts copies and reports the loop instead, while
/// seven passes (127 copies) are written. A loop after a direct `return`
/// counts too: the writer goes on past it.
#[test]
fn guarded_pass_copies_are_budgeted() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn forty(key: bool, other: bool) -> i64 {\n",
                "    for item in 0..<40 { if key { if other { return item } } }\n",
                "    return -1\n",
                "}\n",
                "test many { assert eval forty([true], [true]) == [0] }\n",
                "fn seven(key: bool, other: bool) -> i64 {\n",
                "    for item in 0..<7 { if key { if other { return item } } }\n",
                "    return -1\n",
                "}\n",
                "test few { assert eval seven([true], [true]) == [0] }\n",
                "fn early(key: bool, other: bool) -> i64 {\n",
                "    return -1\n",
                "    for item in 0..<8 { if key { if other { return item } } }\n",
                "    return -1\n",
                "}\n",
                "test suffix { assert eval early([true], [true]) == [-1] }\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    // The writer goes on past a direct `return`, so the loop after it
    // would still write 255 copies.
    assert_eq!(
        emitted.blocked("suffix").as_deref(),
        Some(
            "m.hgl:15:9 the hgraph target does not write a graph exceeding the pass expansion limit for temporal loop returns yet"
        )
    );
    assert_eq!(
        emitted.blocked("many").as_deref(),
        Some(
            "m.hgl:4:9 the hgraph target does not write a graph exceeding the pass expansion limit for temporal loop returns yet"
        )
    );
    assert_eq!(emitted.blocked("few"), None);
}

/// ERR-5, FN-3: an ordinary fallible read in a temporal arm is evaluated in
/// wiring, whether or not the arm is selected (#896, #2429).
#[test]
fn a_fallible_read_in_a_temporal_arm_is_written() {
    let emitted = emit_with(
        &[(
            "audit.raise_temporal_branch.hgl",
            include_str!(
                "../../../hgl_cli/tests/hgraph/fixtures/full/graph/audit.raise_temporal_branch.hgl"
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("audit.raise_temporal_branch", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
}

/// CTRL-6, CTRL-7, FN-3: an ordinary `switch` in a temporal arm of a mapped
/// function is wired with the map.
#[test]
fn a_wiring_switch_in_a_temporal_arm_is_written_through_a_mapping_child() {
    let emitted = emit_with(
        &[(
            "audit.wiring_switch_in_temporal_arm.hgl",
            include_str!(
                "../../../hgl_cli/tests/hgraph/fixtures/full/branches/audit.wiring_switch_in_temporal_arm.hgl"
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    assert_eq!(emitted.output.tests.len(), 4);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
}

/// CTRL-2, FN-3, RUN-4, UNIT-7 (#2125): a temporal arm whose construction
/// leaves out a field with a fallible default is written, and no test is
/// blocked.
#[test]
fn an_omitted_fallible_field_default_in_a_temporal_arm_is_written() {
    let emitted = emit_with(
        &[(
            "audit.omitted_fallible_field_default.hgl",
            include_str!("../fixtures/audit.omitted_fallible_field_default.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    assert_eq!(emitted.output.tests.len(), 2);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
}

/// CTRL-5, CTRL-6, CTRL-14, CTRL-15 (#1502): a covering enum `switch`
/// with no `default` ends a loop's continuation and a selected pass.
#[test]
fn a_covering_switch_is_written_as_a_loop_return_continuation() {
    let emitted = emit_with(
        &[(
            "audit.covered_switch_loop_return.hgl",
            include_str!(
                "../../../hgl_cli/tests/hgraph/fixtures/full/branches/audit.covered_switch_loop_return.hgl"
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    assert_eq!(emitted.output.tests.len(), 2);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
}

/// FN-3, CTRL-2, CTRL-7: every child is compiled as the graph around it is
/// wired: a branch that may fail in its own body, in a graph it calls or in a
/// default it leaves to a call, one that uses the store, one that gives what a
/// selection in it gives, and a mapped function, by name and anonymous.
#[test]
fn every_child_is_compiled_in_wiring() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "const fn inverse(n: i64) -> i64 => 1 // n\n",
                "fn shifted(value: i64, const by: i64 = inverse(0)) -> i64 { when { return value + by } }\n",
                "fn divided(value: i64, const d: i64) -> i64 {\n    let q = 1 // d\n    return value + q\n}\n",
                "fn own(open: bool, value: i64, const d: i64) -> i64 {\n",
                "    if open {\n        let n = 1 // d\n        return value + n\n    }\n    return value\n}\n",
                "fn called(open: bool, value: i64) -> i64 {\n    if open { return divided(value, d: 0) }\n    return value\n}\n",
                "fn omitted(open: bool, value: i64) -> i64 {\n    if open { return shifted(value) }\n    return value\n}\n",
                "fn nested(open: bool, side: bool, bid: i64, const d: i64) -> i64 {\n",
                "    if open {\n        let n = 1 // d\n        if side { return bid }\n        return bid + n\n    }\n",
                "    return bid\n}\n",
                "fn visited(item: i64) -> i64 {\n    inject global_state\n    put(global_state, \"visit\", 1)\n    return item\n}\n",
                "fn stored(open: bool, value: i64) -> i64 {\n    if open { return visited(value) }\n    return value\n}\n",
                "fn mapped(items: list<i64>) -> list<i64> => map(visited, items)\n",
                "fn mapped_dict(items: dict<str, i64>) -> dict<str, i64> => map(visited, items)\n",
                "fn apply_graph(step: fn(i64) -> i64, x: i64) -> i64 => step(x)\n",
                "fn mapped_anonymous(items: list<i64>) -> list<i64> => map(fn(x: i64) -> i64 { return apply_graph(visited, x) }, items)\n",
                "test a { assert eval own([true], [1], 1) == [2] }\n",
                "test b { assert raises(\"numeric.division_by_zero\") { eval called([false], [1]) } }\n",
                "test c { assert raises(\"numeric.division_by_zero\") { eval omitted([false], [1]) } }\n",
                "test d { assert eval nested([true], [true], [1], 1) == [1] }\n",
                "test e { assert eval stored([false], [1]) == [1] }\n",
                "test f { assert eval mapped([[]]) == [[]] }\n",
                "test g { assert eval mapped_dict([{:}]) == [{:}] }\n",
                "test h { assert eval mapped_anonymous([[]]) == [[]] }\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.output.tests.len(), 8);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let written: String = emitted
        .output
        .files
        .iter()
        .map(|file| file.text.as_str())
        .collect();
    // Two branches of each of the six selections, and three maps.
    assert_eq!(written.matches("branches_.push_back(").count(), 12);
    assert_eq!(written.matches("::hglrt::compile_branch<").count(), 12);
    assert_eq!(written.matches("::hglrt::compile_child<").count(), 3);
    assert_eq!(written.matches("::hglrt::Calls::inputs(").count(), 3);
    assert!(!written.to_lowercase().contains("deferred"), "{written}");
    // A child's own wiring has no part of the run's store (FN-9).
    assert_eq!(written.matches("::hglrt::run_store(wiring_)").count(), 1);
    assert!(!written.contains(".global_state()"), "{written}");
}

/// UNIT-12: a `switch` case binds in the block around the `switch`, and
/// each case is a C++ block of its own: a binding of a case read after
/// the `switch` is declared around it, and each case gives it its value
/// where it binds it.
#[test]
fn a_case_binding_read_after_its_switch_is_hoisted() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "enum Side { buy, sell }\n",
            "const fn chosen_of(side: Side) -> i64 {\n",
            "    switch side {\n",
            "        case .buy:\n",
            "            let chosen = 1\n",
            "        default:\n",
            "            return 0\n",
            "    }\n",
            "    return chosen\n",
            "}\n",
        ),
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(unit.contains("::hgraph::Int chosen_hgl{};"), "{unit}");
    assert!(unit.contains("chosen_hgl = 1;"), "{unit}");
    assert!(unit.contains("return chosen_hgl;"), "{unit}");
}

/// UNIT-12: a binding of a case of a `switch` nested in a case binds in
/// the block around the outer `switch` too: the outer one declares it,
/// and the inner one writes its binding as an assignment to it.
#[test]
fn a_nested_case_binding_read_after_its_switch_is_hoisted() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn chosen_of(a: i64, b: i64) -> i64 {\n",
            "    switch a {\n",
            "        case 1:\n",
            "            switch b {\n",
            "                case 2: let chosen = 3\n",
            "                default: return 0\n",
            "            }\n",
            "        default:\n",
            "            return 1\n",
            "    }\n",
            "    return chosen\n",
            "}\n",
        ),
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    // The one declaration, around the outer `switch` ...
    assert_eq!(
        unit.matches("::hgraph::Int chosen_hgl{};").count(),
        1,
        "{unit}"
    );
    // ... and the inner case's binding as the assignment that is its
    // value.
    assert!(unit.contains("chosen_hgl = 3;"), "{unit}");
    assert!(unit.contains("return chosen_hgl;"), "{unit}");
}

/// CTRL-6, FN-7: without labels even an empty enum keeps its sole body.
#[test]
fn a_switch_without_cases_emits_its_default_directly() {
    let unit = super::keyed_unit(
        "module m
enum Empty {}
const fn pick(e: Empty) -> i64 {
    switch e { default: return 1 }
}
",
        "empty enum",
    );
    assert!(unit.contains("selected_"), "{unit}");
    assert!(!unit.contains("::std::unreachable()"), "{unit}");
}

/// FN-3, FN-9, CTRL-6: the ordinary selector is checked once when
/// wiring the temporal default, even though both Boolean values have cases.
#[test]
fn a_covered_temporal_default_keeps_its_wiring_failure() {
    let unit = super::keyed_unit(
        "module m
export fn checked(b: bool, x: i64, const choice: i64) -> i64 {
    switch b {
        case true: return x
        case false: return x
        default: switch choice { case 1: return x }
    }
}
export fn continuing(b: bool, x: i64, const choice: i64) -> i64 {
    switch b {
        case true: {}
        case false: {}
        default: switch choice { case 1: return x }
    }
    return x
}
",
        "covered temporal default",
    );
    assert_eq!(
        unit.matches("::codes::switch_unmatched").count(),
        2,
        "{unit}"
    );
}

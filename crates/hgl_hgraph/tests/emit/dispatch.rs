//! GEN-39e. Inspect the wiring behind the SDK suite's atomic dispatch traces.
use super::emit_with;

#[test]
fn switch_by_implementation_and_plain_call() {
    let emitted = emit_with(
        &[
            (
                "demo.dispatch.hgl",
                include_str!(
                    "../../../hgl_cli/tests/hgraph/fixtures/full/atomic/demo.dispatch.hgl"
                ),
            ),
            (
                "demo.dispatch_default.hgl",
                include_str!(
                    "../../../hgl_cli/tests/hgraph/fixtures/full/atomic/demo.dispatch_default.hgl"
                ),
            ),
            (
                "demo.dispatch_state.hgl",
                include_str!(
                    "../../../hgl_cli/tests/hgraph/fixtures/full/atomic/demo.dispatch_state.hgl"
                ),
            ),
        ],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    for test in [
        "switches",
        "plain_parent",
        "abstract_parent",
        "state_goes_on",
        "before_a_value",
        "loss_stops_the_child",
        "still_counting",
    ] {
        assert_eq!(emitted.blocked(test), None);
    }
    let defaults = emitted.module_cpp("demo-dispatch_default");
    assert!(defaults.contains("::hglrt::dispatch_input<"));
    // GEN-39e.5: only the abstract argument selects at run time.
    assert_eq!(defaults.matches("::hglrt::switch_<").count(), 1);
    let price = emitted.module_cpp("demo-dispatch");
    assert!(price.contains("impl.unmatched"));
    assert!(price.contains("leaf_->bundle_local_name()"));
    let state = emitted.module_cpp("demo-dispatch_state");
    assert_eq!(state.matches("::hglrt::switch_<").count(), 3, "{state}");
    assert_eq!(state.matches("::hgraph::SwitchBranchGraph{").count(), 6);
}

/// GEN-39g.4, 6: the call that leads into a round opens the table, with the
/// bound of lowering, and each call on it takes that table. TYPE-3: a struct
/// with an atomic optional is held whole as the leaf of its parent.
#[test]
fn the_calls_of_a_round_share_its_layouts() {
    let source =
        include_str!("../../../hgl_cli/tests/hgraph/fixtures/selection/demo.dispatch_parts.hgl");
    let emitted = emit_with(
        &[("demo.dispatch_parts.hgl", source)],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    for test in [
        "parts",
        "a_concrete_part",
        "a_concrete_argument_leads_in",
        "two_parts",
        "state_inside",
        "separate_connections",
        "a_value_changed_on_the_way",
    ] {
        assert_eq!(emitted.blocked(test), None, "{test}");
    }
    let code = emitted.module_cpp("demo-dispatch_parts");
    let into = format!("::hglrt::Round::into({});", hgl_lower::wire::LAYOUTS);
    assert!(code.contains(&into), "{code}");
    assert!(code.contains("::hglrt::Round::on();"), "{code}");
    // GEN-39e.5: a concrete argument leads in and chooses nothing.
    assert!(
        code.contains("::hglrt::constant<::hgraph::Int>(wiring_, ::hgraph::Int{0});"),
        "{code}"
    );
    // EXPR-9: a layout reads the parts of a struct through one source.
    assert!(code.contains("::hglrt::designated(wiring_, "), "{code}");
    assert!(code.contains("::hglrt::whole_input<"), "{code}");
}

/// GEN-39g.1, 7 (#4514): a part of an entry of an atomic dictionary is given
/// on in the child of a map, at the key that the map gives.
#[test]
fn a_basket_calls_again_on_each_entry() {
    let source =
        include_str!("../../../hgl_cli/tests/hgraph/fixtures/selection/demo.dispatch_basket.hgl");
    let emitted = emit_with(
        &[("demo.dispatch_basket.hgl", source)],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    assert_eq!(emitted.blocked("basket"), None);
    let code = emitted.module_cpp("demo-dispatch_basket");
    for path in ["0", "1"] {
        let part = format!("::std::index_sequence<{path}>>(wiring_, ");
        assert!(code.contains(&part), "{code}");
    }
}

/// GEN-39g.6, SVC-11, TYPE-12, TYPE-8: a layout takes no endpoint for a client of a
/// service, and one source for a `signal`. It is told by an `any` or an abstract
/// value as by any other (#4513).
#[test]
fn a_round_takes_clients_signals_and_values_of_unknown_type() {
    let source =
        include_str!("../../../hgl_cli/tests/hgraph/fixtures/selection/demo.dispatch_across.hgl");
    let emitted = emit_with(
        &[("demo.dispatch_across.hgl", source)],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    for test in [
        "a_subscription_and_a_feed",
        "a_request",
        "a_publication",
        "clients_of_a_rehearsed_branch",
        "a_client_in_a_branch_around_a_round",
        "a_client_in_a_branch_around_a_dispatch",
        "a_feed_restarts_a_captured_part",
        "a_feed_left_out_restarts_nothing",
        "a_signal",
        "a_signal_of_separate_connections",
        "an_any_value",
        "an_abstract_value",
    ] {
        assert_eq!(emitted.blocked(test), None, "{test}");
    }
    let code = emitted.module_cpp("demo-dispatch_across");
    assert!(code.contains("::hglrt::signal_source(wiring_, "), "{code}");
    // ERR-8: only a call on the round says what the layouts that it chooses read.
    assert!(code.contains("round_.reads({"), "{code}");
    // SVC-13: with no result, the calls on and into the round share one form.
    assert!(
        code.contains("round_.branch<::hglrt::services::Sink<"),
        "{code}"
    );
}

/// GEN-39d–f: keep the failure for an arriving unknown leaf, without a
/// switch or a child when no leaf is known.
#[test]
fn empty_plan_checks_the_selector_and_never_publishes() {
    let source =
        include_str!("../../../hgl_cli/tests/hgraph/fixtures/full/atomic/demo.dispatch_empty.hgl");
    let emitted = emit_with(
        &[("demo.dispatch_empty.hgl", source)],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    assert_eq!(emitted.blocked("quiet"), None);
    // TYPE-3, GEN-39f: a foreign leaf must keep its concrete identity.
    emitted.writes(&[
        "struct hgraph::value_schema_descriptor<::hgl::demo_hgl::dispatch_empty_hgl::m_::Item_hgl>",
        r#"::hgraph::NominalBundle<"demo.dispatch_empty", "Item", true, ::hgraph::BundleParents<>"#,
        r#"using silent_storage = ::hgraph::NominalBundle<"demo.dispatch_empty.$silent", "Item", false, ::hgraph::BundleParents<::hgl::demo_hgl::dispatch_empty_hgl::m_::Item_hgl>"#,
    ]);
    let code = emitted.module_cpp("demo-dispatch_empty");
    for part in [
        "impl.unmatched",
        "leaf_->bundle_local_name()",
        "::hgraph::value_schema_descriptor<storage_>::value_meta()",
        "::hglrt::keep(wiring_, ::hgraph::wire<choice_>",
        "::hglrt::never<",
    ] {
        assert!(code.contains(part), "{code}");
    }
    assert!(!code.contains("::hglrt::switch_<"), "{code}");
    assert!(!code.contains("::hglrt::compile_branch<"), "{code}");
}

/// GEN-39g, TYPE-11, CTRL-13: a layout forwards the window endpoint. The
/// program without the recursive candidate still uses an ordinary switch.
#[test]
fn a_round_forwards_a_window_in_its_result() {
    let source = include_str!(
        "../../../hgl_cli/tests/hgraph/fixtures/full/atomic/demo.dispatch_windows.hgl"
    );
    let emitted = emit_with(
        &[("demo.dispatch_windows.hgl", source)],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    for test in [
        "simple",
        "parts",
        "held_count",
        "held_age",
        "held_age_in_a_tuple",
    ] {
        assert_eq!(emitted.blocked(test), None, "{test}");
    }
    let code = emitted.module_cpp("demo-dispatch_windows");
    assert!(code.contains("::hglrt::compile_branch<"), "{code}");
    assert!(code.contains("::hglrt::round_window("), "{code}");
    assert!(!code.contains("::hglrt::selected_child_result("), "{code}");
}

/// GEN-39g, TYPE-11, CTRL-13: a window at any depth of the result keeps its
/// endpoint too. A copy of what changes would lose the samples held.
#[test]
fn a_round_forwards_a_window_inside_its_result() {
    let source = include_str!(
        "../../../hgl_cli/tests/hgraph/fixtures/full/atomic/demo.dispatch_window_parts.hgl"
    );
    let emitted = emit_with(
        &[("demo.dispatch_window_parts.hgl", source)],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    for test in [
        "made_in_a_round",
        "struct_by_count",
        "struct_from_parts",
        "fixed_list",
        "growing_list",
        "dictionary",
        "dictionary_entries",
        "dictionary_keys",
    ] {
        assert_eq!(emitted.blocked(test), None, "{test}");
    }
    let code = emitted.module_cpp("demo-dispatch_window_parts");
    assert!(code.contains("::hglrt::round_window("), "{code}");
}

/// GEN-39e, TYPE-3: a child with no value in hgraph can be in no connection, so no
/// row of the choice names it. The same struct of another argument has one.
#[test]
fn a_generic_child_with_no_bundle_has_no_row() {
    let source = include_str!(
        "../../../hgl_cli/tests/hgraph/fixtures/selection/demo.dispatch_generic_child.hgl"
    );
    let emitted = emit_with(
        &[("demo.dispatch_generic_child.hgl", source)],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let files = &emitted.output.files;
    let rows: Vec<_> = files
        .iter()
        .flat_map(|file| file.text.lines())
        .filter(|line| line.contains("leaf_ == "))
        .collect();
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(
        rows.iter()
            .all(|row| !row.contains("::hglrt::any") && !row.contains("Packed")),
        "{rows:?}"
    );
}

/// GEN-39e.6–7: equal calls have distinct switches. The extra struct
/// belongs to the second program alone, even inside a shared graph.
#[test]
fn each_call_uses_the_running_programs_plan() {
    let source = r#"module m
abstract struct Instrument { id: str }
struct Share : Instrument {}
dispatch fee(what: atomic<Instrument>) -> i64 => 1
impl fn fee(what: atomic<Share>) -> i64 => 2
fn charged(what: atomic<Instrument>) -> i64 => fee(what) + fee(what)
test plain { assert eval charged(what: [Share(id: "a")]) == [4] }
test more {
    struct Swap : Instrument {}
    assert eval charged(what: [Swap(id: "a")]) == [2]
}
"#;
    let emitted = emit_with(&[("m.hgl", source)], &hgl_hgraph::runtime::provides);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let code = emitted.module_cpp("m");
    assert_eq!(code.matches("::hglrt::switch_<").count(), 4, "{code}");
    assert_eq!(code.matches("leaf_ == ").count(), 6);
}

/// GEN-39e.1, CEVAL-1: a test may wire the dispatch itself.
#[test]
fn test_defines_the_entry_helper_before_use() {
    let source = r#"module m
abstract struct Instrument { id: str }
struct Share : Instrument {}
dispatch name(what: atomic<Instrument>) -> str => what.id
test direct { assert eval name(what: [Share(id: "a")]) == ["a"] }
"#;
    let code = super::module(source);
    super::in_order(
        &code,
        &["struct dispatch_", "::hglrt::switch_<", "::wire_("],
    );
}

/// GEN-39e.7, TST-14: only the test's definition mentions its local leaf.
#[test]
fn a_production_caller_does_not_reach_test_types() {
    let source = r#"module m
abstract struct Instrument { id: str }
struct Share : Instrument {}
dispatch fee(what: atomic<Instrument>) -> i64 => 1
fn charged(what: atomic<Instrument>) -> i64 => fee(what)
fn book(what: atomic<Instrument>) -> i64 => charged(what)
export fn launch() -> i64 => book(Share(id: "a"))
test more {
    struct Swap : Instrument {}
    assert eval book(what: [Swap(id: "a")]) == [1]
}
"#;
    let application = "application p\nuse m::{launch}\neval launch()\n";
    let emitted = emit_with(
        &[("m.hgl", source), ("p.hgl", application)],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let code = emitted.module_cpp("m");
    assert!(code.contains("::hglrt::switch_<"));
    assert_eq!(code.matches("leaf_ == ").count(), 1, "{code}");
    let test = emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/test-mod-m.cpp")
        .unwrap();
    assert_eq!(test.text.matches("leaf_ == ").count(), 2, "{}", test.text);
}

/// GEN-6, GEN-39b, TYPE-14: the nullable switch owns a widened result.
#[test]
fn result_follows_the_public_signature() {
    let code = super::module(
        r#"module m
abstract struct Instrument { id: str }
struct Share : Instrument {}
dispatch price(what: atomic<Instrument>) -> i64?
impl fn price(what: atomic<Share>) -> i64 => 3
fn book(what: atomic<Instrument>) -> i64? => price(what)
test quoted { assert eval book([Share(id: "a")]) == [3] }
"#,
    );
    assert!(code.contains("::hglrt::selected_child_result("), "{code}");
    assert!(
        code.contains(").as<::hgraph::TS<::hgraph::Optional<"),
        "{code}"
    );
}

/// GEN-6, GEN-39b, TYPE-14, TYPE-9 (#2501): a candidate's struct is given for the
/// public nullable beside a null mark. `demo.nullable_widened.hgl` runs one.
#[test]
fn a_candidates_struct_is_widened_to_the_public_nullable() {
    let code = super::module(
        r#"module m
abstract struct Instrument { id: str }
struct Share : Instrument {}
struct Bond : Instrument {}
struct Fill {
    bought: i64
    sold: i64
}
dispatch fill(what: atomic<Instrument>) -> Fill?
impl fn fill(what: atomic<Share>) -> Fill { when { return delta<Fill>(bought: 1) } }
impl fn fill(what: atomic<Bond>) -> Fill? { when { return null } }
fn book(what: atomic<Instrument>) -> Fill? => fill(what)
test filled { assert eval book([Share(id: "a"), Bond(id: "b")]) == [delta<Fill>(bought: 1), null] }
"#,
    );
    assert_eq!(
        code.matches("::hglrt::as_nullable<::hgraph::NativeTSB<")
            .count(),
        1,
        "{code}"
    );
}

/// TIME-9a.1, GEN-39e (#5250): a switch keeps the struct given for a plain abstract
/// input beside its selector. `given.crossings` runs one.
#[test]
fn a_plain_abstract_argument_keeps_its_source() {
    let source = r#"module m
abstract struct Instrument { id: str }
struct Share : Instrument {}
struct Bond : Instrument {}
dispatch name(what: atomic<Instrument>, other: Instrument) -> str
impl fn name(what: atomic<Share>, other: Instrument) -> str => other.id
impl fn name(what: atomic<Bond>, other: Instrument) -> str => what.id
fn book(what: atomic<Instrument>, other: Share) -> str => name(what, other)
test names { assert eval book(what: [Share(id: "a")], other: [Share(id: "b")]) == ["b"] }
"#;
    let emitted = emit_with(&[("m.hgl", source)], &hgl_hgraph::runtime::provides);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    assert_eq!(emitted.blocked("names"), None);
    let code = emitted.module_cpp("m");
    super::in_order(
        &code,
        &[
            "::hglrt::GivenBranches<",
            "branches_.add<",
            "return branches_.switch_(key_, false);",
        ],
    );
    // A switch over bare ports would lose the struct.
    assert!(!code.contains("::hglrt::branch_inputs("), "{code}");
}

/// GEN-39e.7, FN-3, FN-9: only the second program's enclosing branch
/// can call a sink. Both programs compose their branches before the run.
#[test]
fn an_enclosing_selection_uses_the_entrys_effects() {
    let code = super::module(
        r#"module m
abstract struct Instrument { id: str }
struct Share : Instrument {}
abstract struct Lot : Instrument {}
fn note(what: atomic<Instrument>) { when { debug_print("{}", what.id) } }
dispatch counted{const size: i64 = 1}(what: atomic<Instrument>) -> i64 => size
impl fn counted{const size: i64}(what: atomic<Lot>) -> i64 {
    note(what)
    switch size { case 1: return 1 }
    return 0
}
fn guarded(open: bool, what: atomic<Instrument>) -> i64 {
    if open { return counted(what) }
    return 0
}
test without { assert eval guarded(open: [true], what: [Share(id: "a")]) == [1] }
test with_one {
    struct Crate : Lot {}
    assert eval guarded(open: [true], what: [Crate(id: "a")]) == [1]
}
"#,
    );
    assert_eq!(
        code.matches("::hglrt::keep(wiring_, selected_);").count(),
        2
    );
    assert!(code.contains("::hglrt::compile_branch<"));
    // FN-3: dispatch arms need the sources as well as the boundary shapes.
    assert!(!code.contains("shaped_.shapes"), "{code}");
}

/// GEN-6, GEN-39b: the switch adapts a plain success.
#[test]
fn candidate_connections_are_adapted_to_the_public_type() {
    let code = super::module(
        r#"module m
abstract struct Instrument { id: str }
struct Share : Instrument {}
dispatch quote(what: atomic<Instrument>) -> result<i64, error>
impl fn quote(what: atomic<Share>) -> i64 => 1
dispatch maybe(what: atomic<Instrument>) -> result<i64, error>?
impl fn maybe(what: atomic<Share>) -> i64 => 2
test shapes {
    let optional = eval maybe([Share(id: "b")])
    let success = eval quote([Share(id: "a")])
}
"#,
    );
    assert_eq!(
        code.matches("::hglrt::dispatch_result<::hgraph::TS<::hglrt::result<::hgraph::Int>>>")
            .count(),
        2,
        "{code}"
    );
    super::in_order(
        &code,
        &[
            "::hglrt::selected_child_result(wiring_, (::hglrt::dispatch_result<",
            ").as<::hgraph::TS<::hgraph::Optional<::hglrt::result<::hgraph::Int>>>>()",
        ],
    );
}

/// TIME-9a.1, TYPE-9, ERR-7, RED-5, GEN-39e: a `Flat?` crosses a capture and a fold,
/// and enters a dispatch, with the struct it was given.
#[test]
fn abstract_nullables_cross_graph_boundaries() {
    let cases =
        include_str!("../../../hgl_cli/tests/hgraph/fixtures/full/nullable/given.crossings.hgl");
    let emitted = emit_with(
        &[("given.crossings.hgl", cases)],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    for test in ["a_capture", "an_ordered_fold", "a_dispatch"] {
        assert_eq!(emitted.blocked(test), None, "{test}");
    }
    let code = emitted.module_cpp("given-crossings");
    for helper in [
        "::hglrt::given_capture<",
        "::hglrt::given_list_reduce<",
        "::hglrt::GivenBranches<::hglrt::null_or<",
        "branches_.add<branch_00_>(::hgraph::Value{::hgraph::Int{0}});",
        "return branches_.switch_(key_, false);",
        // TIME-9a.1, GEN-39a.4: the call has the struct that is declared.
        "::hglrt::declared_result(wiring_, ",
    ] {
        assert!(code.contains(helper), "missing {helper} in\n{code}");
    }
}

/// TIME-9a.1, GEN-39a.4, GEN-39e.5: a concrete selector wires a plain call, and its
/// result has the declared struct too.
#[test]
fn a_plain_call_of_a_dispatch_gives_its_declared_struct() {
    let code = super::module(
        r#"module m
abstract struct Shape { name: str }
struct Round : Shape { radius: f64 }
abstract struct Order { id: str }
struct Single : Order {}
dispatch shown(what: atomic<Order>, shape: Shape) -> Shape => shape
fn name(what: atomic<Single>, round: Round) -> str => shown(what, round).name
test names { assert eval name(what: [Single(id: "a")], round: [Round(name: "r", radius: 1.0)]) == ["r"] }
"#,
    );
    assert!(
        code.contains("return ::hglrt::declared_result(wiring_, "),
        "{code}"
    );
    assert!(!code.contains("::hglrt::GivenBranches<"), "{code}");
}

/// GEN-39g.6, TIME-9a.1: calls of a round that give other structs share one layout,
/// which cannot say which it was given.
#[test]
fn a_round_still_reports_an_abstract_connection_beside_its_selector() {
    let source = r#"module m
abstract struct Shape { name: str }
struct Round : Shape { radius: f64 }
abstract struct Order { id: str }
struct Single : Order {}
struct Nested : Order { on: atomic<Order?> = null }
fn told(shape: Shape?) -> str { when { return "told" } }
dispatch named(what: atomic<Order>, shape: Shape?) -> str
impl fn named(what: atomic<Single>, shape: Shape?) -> str => told(shape)
impl fn named(what: atomic<Nested>, shape: Shape?) -> str => named(not_null(what.on), shape)
fn begin(what: atomic<Order>, round: Round) -> str => named(what, round as Shape)
test parts {
    assert eval begin(what: [Single(id: "a")], round: [Round(name: "r", radius: 1.0)]) == ["told"]
}
"#;
    let emitted = emit_with(&[("m.hgl", source)], &hgl_hgraph::runtime::provides);
    let reason = emitted.blocked("parts").expect("a refusal");
    assert!(reason.contains("plain abstract struct"), "{reason}");
}

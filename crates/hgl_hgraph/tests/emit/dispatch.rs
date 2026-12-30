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

/// GEN-39g.4: a call on a part needs the bounded layout table (#3849).
#[test]
fn a_round_is_still_refused() {
    let source = r#"module m
abstract struct Instrument { id: str }
struct Share : Instrument {}
dispatch worth(what: atomic<Instrument>, spot: f64) -> f64 => spot
fn book(what: atomic<Instrument>, spot: f64) -> f64 => worth(what, spot)
test simple {
    assert eval book(what: [Share(id: "a")], spot: [5.0]) == [5.0]
}
test parts {
    struct Lent : Instrument { on: atomic<Instrument?> = null }
    impl fn worth(what: atomic<Lent>, spot: f64) -> f64 => worth(not_null(what.on), spot)
    assert eval book(what: [Lent(id: "b", on: Share(id: "a"))], spot: [5.0]) == [5.0]
}
"#;
    let emitted = emit_with(&[("m.hgl", source)], &hgl_hgraph::runtime::provides);
    assert_eq!(emitted.blocked("simple"), None);
    let reason = emitted.blocked("parts").expect("a round needs a layout");
    assert!(reason.contains("a dispatch on a round"), "{reason}");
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
    let source = r#"application m
abstract struct Instrument { id: str }
struct Share : Instrument {}
dispatch fee(what: atomic<Instrument>) -> i64 => 1
fn charged(what: atomic<Instrument>) -> i64 => fee(what)
fn book(what: atomic<Instrument>) -> i64 => charged(what)
fn launch() -> i64 => book(Share(id: "a"))
test more {
    struct Swap : Instrument {}
    assert eval book(what: [Swap(id: "a")]) == [1]
}
eval launch()
"#;
    let emitted = emit_with(&[("m.hgl", source)], &hgl_hgraph::runtime::provides);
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

/// TIME-9a.1: a dispatch switch cannot erase a plain abstract input.
#[test]
fn a_plain_abstract_argument_needs_its_source() {
    let source = r#"module m
abstract struct Instrument { id: str }
struct Share : Instrument {}
dispatch name(what: atomic<Instrument>, other: Instrument) -> str => other.id
fn book(what: atomic<Instrument>, other: Share) -> str => name(what, other)
test names { assert eval book(what: [Share(id: "a")], other: [Share(id: "b")]) == ["b"] }
"#;
    let emitted = emit_with(&[("m.hgl", source)], &hgl_hgraph::runtime::provides);
    assert!(emitted.blocked("names").unwrap().contains("plain abstract"));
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

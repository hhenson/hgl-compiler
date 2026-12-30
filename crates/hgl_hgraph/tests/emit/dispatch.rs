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
        "state_goes_on",
        "before_a_value",
        "loss_stops_the_child",
    ] {
        assert_eq!(emitted.blocked(test), None);
    }
    let price = emitted.module_cpp("demo-dispatch");
    assert!(price.contains("impl.unmatched"));
    assert!(price.contains("leaf_->bundle_local_name()"));
    let state = emitted.module_cpp("demo-dispatch_state");
    assert_eq!(state.matches("::hglrt::switch_<").count(), 1, "{state}");
    assert_eq!(state.matches("::hgraph::SwitchBranchGraph{").count(), 2);
}

/// GEN-39g.4: a call on a part needs the bounded layout table (#3849).
#[test]
fn a_round_is_still_refused() {
    let source = r#"module m
abstract struct Instrument { id: str }
struct Share : Instrument {}
struct Lent : Instrument { on: atomic<Instrument?> = null }
dispatch worth(what: atomic<Instrument>, spot: f64) -> f64 => spot
impl fn worth(what: atomic<Lent>, spot: f64) -> f64 => worth(not_null(what.on), spot)
fn book(what: atomic<Instrument>, spot: f64) -> f64 => worth(what, spot)
test parts {
    assert eval book(what: [Lent(id: "b", on: Share(id: "a"))], spot: [5.0]) == [5.0]
}
"#;
    let emitted = emit_with(&[("m.hgl", source)], &hgl_hgraph::runtime::provides);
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
    assert_eq!(code.matches("::hglrt::DispatchProgram::current").count(), 2);
}

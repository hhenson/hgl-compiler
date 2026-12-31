//! Check generated graph calls and binding order in the shared CLI fixtures.

use std::sync::OnceLock;

use super::emit_with;

/// Emit a fixture and take its generated module for the wiring checks.
fn emit_fixture(name: &str, source: &str, module: &str) -> String {
    let emitted = emit_with(&[(name, source)], &hgl_hgraph::runtime::provides);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    emitted
        .output
        .files
        .into_iter()
        .find(|file| file.path == module)
        .expect("the module is written")
        .text
}

// Both wiring tests share one emission, including when run in parallel.
fn ordered_bindings() -> &'static str {
    static CODE: OnceLock<String> = OnceLock::new();
    CODE.get_or_init(|| {
        emit_fixture(
            "demo.ordered_bindings.hgl",
            include_str!(
                "../../../hgl_cli/tests/hgraph/fixtures/selection/demo.ordered_bindings.hgl"
            ),
            "modules/mod-demo-ordered_bindings.cpp",
        )
    })
}

fn graph_calls() -> &'static str {
    static CODE: OnceLock<String> = OnceLock::new();
    CODE.get_or_init(|| {
        emit_fixture(
            "demo.graph_calls.hgl",
            include_str!("../../../hgl_cli/tests/fixtures/demo.graph_calls.hgl"),
            "modules/mod-demo-graph_calls.cpp",
        )
    })
}

/// EXPR-2, CTRL-4, CTRL-14: a wiring-time argument can supply a later
/// call's capture. A later assignment cannot supply an earlier capture.
#[test]
fn graph_arguments_capture_only_prior_bindings() {
    let code = ordered_bindings();
    let (ordered, inverse) = code.split_once("namespace n_::inverse_hgl\n").unwrap();
    let (inverse, _) = inverse
        .split_once("namespace n_::left_rebinds_hgl\n")
        .unwrap();
    assert!(ordered.contains("::wire_(wiring_, flag_hgl, other_hgl, current_hgl)"));
    assert!(ordered.contains("inputs_{other_hgl.erased(), current_hgl.erased()}"));
    assert_eq!(
        inverse
            .matches("::wire_(wiring_, flag_hgl, first_hgl, other_hgl)")
            .count(),
        2
    );
    assert!(!inverse.contains("current_hgl.erased()"));
}

/// EXPR-2, CTRL-14: a nullable comparison holds its left port before the
/// right operand reads or rebinds the same `var`.
#[test]
fn comparison_operands_bind_in_written_order() {
    let code = ordered_bindings();
    let (_, rebinds) = code.split_once("namespace n_::left_rebinds_hgl\n").unwrap();
    let (left, right) = rebinds
        .split_once("namespace n_::right_rebinds_hgl\n")
        .unwrap();
    let compare = "::hglrt::shared_node<::hglrt::CompareNullable<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>, true>>(wiring_, left_00_, ";
    assert!(left.contains("const auto left_00_ = [&]()"), "{left}");
    assert!(left.contains(&format!("{compare}current_hgl)")), "{left}");
    assert!(
        right.contains("const auto left_00_ = current_hgl;"),
        "{right}"
    );
    assert!(right.contains(&format!("{compare}[&]()")), "{right}");
}

/// FN-17, EXPR-2, ERR-7: a lift and a capture with a static callback
/// both take the named port of the written argument.
#[test]
fn static_callbacks_preserve_argument_holding() {
    let code = graph_calls();
    assert!(
        code.contains("const auto port_01_ = ::hglrt::shared_node<lifted_00_>(wiring_, n_hgl,")
    );
    assert!(code.contains("return ::hglrt::shared_node<lifted_02_>(wiring_, port_01_);"));
    assert!(
        code.contains("const auto port_02_ = ::hglrt::shared_node<lifted_01_>(wiring_, n_hgl,")
    );
    assert!(
        code.contains("const auto port_05_ = ::hglrt::capture<captured_04_>(wiring_, port_02_);")
    );
    assert!(code.contains("return ::hglrt::captured_value(port_05_);"));
    assert!(!code.contains("[&] { const auto argument_"));
}

/// GEN-2, ERR-12: the same read of two specialized producers has two
/// distinct consumer variants, even when both have the same schema.
#[test]
fn contextual_readers_keep_specialized_operands_distinct() {
    let code = graph_calls();
    for number in [0, 1] {
        let call = format!("::take_hgl_read_{number}_(wiring_,");
        assert_eq!(code.matches(&call).count(), 1, "{call}");
    }
}

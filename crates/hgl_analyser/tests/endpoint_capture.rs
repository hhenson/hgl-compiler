//! FN-14, TIME-9: inspect the analyser's closed value functions in hooks.

#[path = "analyser/common/mod.rs"]
mod common;

use common::{body, module};
use hgl_analyser::hir::{Callee, ExprKind, walk_statements};

/// FN-14, TIME-1, TIME-9: even before the input ticks, a native call can
/// borrow it. An explicit parameter puts the capture in a different slot.
#[test]
fn a_native_argument_borrows_the_captured_input() {
    check_borrow("inspect(a)");
}

/// FN-14, TIME-9: a guard and a native call share one endpoint.
#[test]
fn a_native_argument_reuses_the_guards_capture() {
    check_borrow("valid(a) && inspect(a)");
}

fn check_borrow(query: &str) {
    let checked = module(&format!(
        "native const fn inspect<T>(input: endpoint<T>) -> bool
fn check(a: i64) -> bool {{
    when valid([]) {{
        return (fn(flag: bool) -> bool => flag && {query})(true)
    }}
}}"
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let hook = body(&checked, "check");
    let mut borrowed = Vec::new();
    walk_statements(&hook.statements, &mut |expr| {
        let ExprKind::Call {
            callee: Callee::Anonymous(helper),
            ..
        } = &expr.kind
        else {
            return;
        };
        assert_eq!(helper.captures, [0]);
        assert_eq!(
            helper.capture_type(0).to_string(),
            "endpoint<i64>",
            "{query}"
        );
        let given = helper.capture_value(0, &hook.locals[0], helper.at);
        assert!(matches!(given.kind, ExprKind::EndpointOf(0)));
        walk_statements(&helper.body.statements, &mut |read| {
            if let ExprKind::ChildEndpointOf(child) = &read.kind {
                assert_eq!(read.ty.to_string(), "endpoint<i64>");
                assert_eq!(child.ty.to_string(), "i64");
                if let ExprKind::BoundChild(slot) = child.kind {
                    borrowed.push(slot);
                }
            }
        });
    });
    assert_eq!(borrowed, [1], "{query}");
}

/// TIME-1, TIME-4: borrowing the endpoint does not admit a payload read.
#[test]
fn borrowing_an_input_does_not_guard_its_value() {
    let checked = module(
        "native const fn inspect<T>(input: endpoint<T>) -> bool
fn check(a: i64) -> bool {
    when valid([]) { return (fn() -> bool => inspect(a) && a > 0)() }
}",
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "phase/payload.unguarded");
}

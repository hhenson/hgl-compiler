//! The tag tests a body makes of its calls' results (ERR-3).

use super::Selecting;
use crate::hir::{self, Callee, Expr, ExprKind};
use crate::program::LocalKind;
use crate::program_tables::InstanceTagTest;
use hgl_diagnostics::Location;
use std::collections::HashMap;

/// ERR-3 checks the selected result without choosing its candidate.
/// Retain tag tests of calls and of directly initialized `let` bindings.
pub(in crate::values) fn record_tag_tests(body: &hir::Body, selections: &mut [Selecting]) {
    if selections.is_empty() {
        return;
    }
    let mut selections: HashMap<_, _> = selections.iter_mut().map(|call| (call.at, call)).collect();
    let mut initializers = vec![None; body.locals.len()];
    let mut counts = vec![(0, 0); body.locals.len()];
    let count_captures = |callee: &Callee, counts: &mut [(usize, usize)]| {
        if let Callee::Anonymous(function) = callee {
            for &local in &function.captures {
                counts[local].0 += 1;
            }
        }
    };
    hir::walk_statement_nodes(&body.statements, &mut |node| match node {
        hir::Node::Statement(hir::Stmt::Declare {
            local,
            value: Some(value),
        }) if body.locals[*local].kind == LocalKind::Let => {
            initializers[*local] = selected_call_at(value);
        }
        hir::Node::Expression(Expr {
            kind: ExprKind::TagTest { success, value },
            ..
        }) => {
            let (initializer, local) = match value.kind {
                ExprKind::Local(local) | ExprKind::Narrowed(local) => {
                    counts[local].1 += 1;
                    (initializers[local], Some(local))
                }
                _ => (selected_call_at(value), None),
            };
            if let Some(at) = initializer
                && let Some(call) = selections.get_mut(&at)
                && call.place.is_none()
                && call.tag_test.is_none()
            {
                call.tag_test = Some(InstanceTagTest {
                    success: *success,
                    at: value.at,
                    local,
                    keeps_result_type: false,
                });
            }
        }
        hir::Node::Expression(Expr {
            kind:
                ExprKind::Local(local) | ExprKind::Narrowed(local) | ExprKind::DeferredPresent(local),
            ..
        }) => counts[*local].0 += 1,
        hir::Node::Expression(Expr {
            kind: ExprKind::Call { callee, .. },
            ..
        }) => {
            count_captures(callee, &mut counts);
        }
        hir::Node::Expression(Expr {
            kind: ExprKind::StaticCallable(callee),
            ..
        }) => {
            count_captures(callee, &mut counts);
        }
        _ => {}
    });
    for test in selections
        .values_mut()
        .filter_map(|call| call.tag_test.as_mut())
    {
        // A value used elsewhere must still fit the type under which
        // those other expressions were checked (GEN-7).
        test.keeps_result_type = test.local.is_some_and(|local| {
            let (reads, tag_reads) = counts[local];
            reads != tag_reads
        });
    }
}

fn selected_call_at(value: &Expr) -> Option<Location> {
    matches!(
        value.kind,
        ExprKind::Call {
            callee: Callee::Unread | Callee::DeferredValue,
            ..
        }
    )
    .then_some(value.at)
}

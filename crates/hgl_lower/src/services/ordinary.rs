//! Selects branches known at lowering, for service planning and graph wiring.

use hgl_analyser::hir::{
    Expr, ExprKind, LabelValue, NodeMut, Stmt, Value, walk_statement_nodes_mut,
};
use hgl_analyser::{ConstInputs, Program};

/// CTRL-1, CTRL-15 and SVC-11 item 7: keep the code that wiring composes.
/// A selector known only when wiring runs still keeps its choices here.
pub(crate) fn select(program: &Program, statements: &mut [Stmt]) -> bool {
    let mut changed = false;
    walk_statement_nodes_mut(statements, &mut |node| match node {
        NodeMut::Expression(value) => changed |= select_if(program, value),
        NodeMut::Statement(Stmt::Switch {
            selector,
            cases,
            default,
            ..
        }) if !selector.is_connection() && cases.iter().all(|case| case.value.is_some()) => {
            let Some(selected) = program.known_value(selector, &[]).as_ref().and_then(label) else {
                return;
            };
            // The case shares the surrounding scope (UNIT-12). Keep it
            // in the switch so its bindings still use that scope.
            if let Some(case) = cases
                .iter_mut()
                .find(|case| case.value.as_ref() == Some(&selected))
            {
                *default = Some(std::mem::take(&mut case.body));
            }
            changed |= !cases.is_empty();
            cases.clear();
        }
        _ => {}
    });
    changed
}

fn select_if(program: &Program, value: &mut Expr) -> bool {
    let ExprKind::If {
        condition,
        then,
        otherwise,
        ..
    } = &mut value.kind
    else {
        return false;
    };
    if condition.is_connection() {
        return false;
    }
    let Some(ExprKind::Literal(Value::Bool(holds))) =
        program.known_value(condition, &[]).map(|known| known.kind)
    else {
        return false;
    };
    let picked = if holds {
        Some(then.clone())
    } else {
        otherwise.take()
    };
    if let Some(picked) = picked {
        value.kind = if matches!(picked.kind, ExprKind::Block { .. }) {
            picked.kind
        } else {
            ExprKind::Block {
                statements: Vec::new(),
                value: Some(picked),
            }
        };
    } else {
        // Keep the no-result path of an if with no else. In wiring, a
        // connection on this path never ticks (CTRL-13).
        if matches!(&then.kind, ExprKind::Block { statements, value: None } if statements.is_empty())
        {
            return false;
        }
        then.kind = ExprKind::Block {
            statements: Vec::new(),
            value: None,
        };
    }
    true
}

/// The label a known selector matches (CTRL-6).
pub(super) fn label(value: &Expr) -> Option<LabelValue> {
    match &value.kind {
        ExprKind::Literal(Value::Int(value)) => Some(LabelValue::Int(*value)),
        ExprKind::Literal(Value::Bool(value)) => Some(LabelValue::Bool(*value)),
        ExprKind::Literal(Value::Str(value)) => Some(LabelValue::Str(value.clone())),
        ExprKind::Literal(Value::Float(value)) => LabelValue::float(*value),
        ExprKind::EnumMember { member, .. } => Some(LabelValue::Member(*member)),
        _ => None,
    }
}

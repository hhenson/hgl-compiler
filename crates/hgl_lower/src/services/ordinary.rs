//! Selects branches known at lowering, for service planning and graph wiring.

use std::rc::Rc;

use hgl_analyser::hir::{
    Body, Callee, Expr, ExprKind, LabelValue, LocalId, NodeMut, Stmt, Value,
    walk_statement_nodes_mut,
};
use hgl_analyser::{ConstInputs, LocalKind, Program};

/// CTRL-1, CTRL-15 and SVC-11 item 7: keep the code that wiring composes.
/// A selector known only when wiring runs still keeps its choices here.
pub(crate) fn select(program: &Program, body: &mut Body) -> bool {
    select_with(program, body, &[])
}

fn select_with(program: &Program, body: &mut Body, captures: &[(LocalId, Rc<Expr>)]) -> bool {
    let mut changed = false;
    // Discarding a case can leave a slot with just one declaration.
    // Finish those choices here so reusing the body in wiring is idempotent.
    while select_pass(program, body, captures.to_vec()) {
        changed = true;
    }
    changed
}

fn select_pass(program: &Program, body: &mut Body, mut known: Vec<(LocalId, Rc<Expr>)>) -> bool {
    let mut changed = false;
    // Switch cases can bind the same slot. Only use bindings with a single
    // declaration, so the walk order cannot choose the value of a case local.
    let mut declarations = vec![0; body.locals.len()];
    walk_statement_nodes_mut(&mut body.statements, &mut |node| {
        if let NodeMut::Statement(Stmt::Declare { local, .. }) = node {
            declarations[*local] += 1;
        }
    });
    walk_statement_nodes_mut(&mut body.statements, &mut |node| match node {
        NodeMut::Statement(Stmt::Declare {
            local,
            value: Some(value),
        }) if declarations[*local] == 1 && body.locals[*local].kind == LocalKind::Let => {
            if !value.is_connection()
                && let Some(value) = program.known_value(value, &known)
            {
                known.push((*local, Rc::new(value)));
            }
        }
        NodeMut::Expression(value) => {
            changed |= select_if(program, value, &known);
            let callee = match &mut value.kind {
                ExprKind::Call { callee, .. } => callee,
                ExprKind::StaticCallable(callee) => std::sync::Arc::make_mut(callee),
                _ => return,
            };
            if let Callee::Anonymous(function) = callee {
                // FN-14: capture slots follow the explicit parameters in
                // the anonymous body's own local table.
                let first = function.template.parameters.len();
                let captures: Vec<_> = function
                    .captures
                    .iter()
                    .enumerate()
                    .filter_map(|(index, capture)| {
                        let (_, value) = known.iter().find(|(local, _)| local == capture)?;
                        Some((first + index, Rc::clone(value)))
                    })
                    .collect();
                changed |= select_with(program, &mut function.body, &captures);
            }
        }
        NodeMut::Statement(Stmt::Switch {
            selector,
            cases,
            default,
            ..
        }) if !selector.is_connection() && cases.iter().all(|case| case.value.is_some()) => {
            let Some(selected) = program
                .known_value(selector, &known)
                .as_ref()
                .and_then(label)
            else {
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

fn select_if(program: &Program, value: &mut Expr, known: &[(LocalId, Rc<Expr>)]) -> bool {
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
    let Some(ExprKind::Literal(Value::Bool(holds))) = program
        .known_value(condition, known)
        .map(|known| known.kind)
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

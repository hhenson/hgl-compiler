//! Selects branches known at lowering, for service planning and graph wiring.

use std::rc::Rc;

use hgl_analyser::hir::{
    Body, Callee, Expr, ExprKind, LocalId, NodeMut, Stmt, Value, selected_case,
    walk_statement_nodes_mut,
};
use hgl_analyser::{ChannelSiteChecks, ConstInputs, LocalKind, Program};

use crate::references::passes::{PassCount, pass_count};

/// CTRL-15: distinguish an empty loop, a guaranteed first pass and
/// an unknown count. Distinct keys only matter for a nonempty collection.
fn passes(program: &Program, sequence: &Expr, known: &[(LocalId, Rc<Expr>)]) -> Option<PassCount> {
    let bound = |end: &Expr| program.range_bound(end, known);
    pass_count(sequence, &bound, &|_| None)
}

/// SVC-13: a nonempty loop still inherits every enclosing choice.
pub(super) fn guaranteed_channels(
    program: &Program,
    body: &Body,
) -> std::collections::BTreeSet<super::Id> {
    program.guaranteed_channels(body, |sequence, known| {
        passes(program, sequence, known).is_some_and(|count| count.required > 0)
    })
}

/// CTRL-1, CTRL-15 and SVC-11 item 7: keep the code that wiring composes.
/// A selector known only when wiring runs still keeps its choices here.
pub(crate) fn select(program: &Program, body: &mut Body) -> bool {
    select_for_sites(program, body, &mut |_| {})
}

/// SVC-16: planning still checks bounds written in a zero-pass body.
pub(super) fn select_for_sites(
    program: &Program,
    body: &mut Body,
    skipped: &mut dyn FnMut(&[Stmt]),
) -> bool {
    select_with(program, body, &[], skipped)
}

fn select_with(
    program: &Program,
    body: &mut Body,
    captures: &[(LocalId, Rc<Expr>)],
    skipped: &mut dyn FnMut(&[Stmt]),
) -> bool {
    let mut changed = false;
    // Discarding a case can leave a slot with just one declaration.
    // Finish those choices here so reusing the body in wiring is idempotent.
    while select_pass(program, body, captures.to_vec(), skipped) {
        changed = true;
    }
    changed
}

fn select_pass(
    program: &Program,
    body: &mut Body,
    mut known: Vec<(LocalId, Rc<Expr>)>,
    skipped: &mut dyn FnMut(&[Stmt]),
) -> bool {
    let mut changed = false;
    let mut loops = false;
    // Switch cases can bind the same slot. Only use bindings with a single
    // declaration, so the walk order cannot choose the value of a case local.
    let mut declarations = vec![0; body.locals.len()];
    walk_statement_nodes_mut(&mut body.statements, &mut |node| {
        if let NodeMut::Statement(Stmt::Declare { local, .. }) = node
            && let Some(count) = declarations.get_mut(*local)
        {
            *count += 1;
        }
    });
    // CTRL-10: the walk visits an initializer before its block locals.
    // Retry unresolved lets while another declaration supplies a value.
    let mut settled = vec![false; declarations.len()];
    loop {
        let before = known.len();
        let mut pending = false;
        walk_statement_nodes_mut(&mut body.statements, &mut |node| {
            if let NodeMut::Statement(Stmt::Declare {
                local,
                value: Some(value),
            }) = node
                && declarations.get(*local) == Some(&1)
                && !settled[*local]
                && body.locals[*local].kind == LocalKind::Let
                && !value.is_connection()
            {
                if let Some(value) = program.known_value(value, &known) {
                    known.push((*local, Rc::new(value)));
                    settled[*local] = true;
                } else {
                    pending = true;
                }
            }
        });
        if !pending || known.len() == before {
            break;
        }
    }
    walk_statement_nodes_mut(&mut body.statements, &mut |node| match node {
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
                changed |= select_with(program, &mut function.body, &captures, skipped);
            }
        }
        NodeMut::Statement(Stmt::For { .. } | Stmt::While { .. }) => loops = true,
        NodeMut::Statement(Stmt::Switch {
            selector,
            cases,
            default,
            covered,
            ..
        }) if !selector.is_connection() && cases.iter().all(|case| case.value.is_some()) => {
            let Some(selected) = program
                .known_value(selector, &known)
                .and_then(|selector| selected_case(&selector, cases))
            else {
                return;
            };
            // The case shares the surrounding scope (UNIT-12). Keep it
            // in the switch so its bindings still use that scope.
            if let Some(position) = selected {
                *default = Some(std::mem::take(&mut cases[position].body));
            }
            changed |= !cases.is_empty();
            cases.clear();
            // CTRL-6: no named case remains to exclude the selected body.
            *covered = false;
        }
        _ => {}
    });
    // Finish ordinary choices before looking through a guard block.
    // Its own immutable locals are now known too (CTRL-10).
    if changed || !loops {
        return changed;
    }
    let body_locals = &body.locals;
    walk_statement_nodes_mut(&mut body.statements, &mut |node| match node {
        // CTRL-15, CTRL-17, SVC-11 item 7: remove only the uncomposed
        // body. The range bounds, iterable or first test still run.
        NodeMut::Statement(Stmt::For { sequence, body, .. }) if !body.is_empty() => {
            if passes(program, sequence, &known) == Some(PassCount::exact(0)) {
                skipped(body);
                body.clear();
                changed = true;
            }
        }
        NodeMut::Statement(Stmt::While {
            condition: Some(condition),
            body,
            ..
        }) if !body.is_empty() => {
            // CTRL-10: read nested block results without replacing the
            // guard. Its statements still run on the first test.
            if program.composed_guard(condition, body_locals, &known) == Some(false) {
                skipped(body);
                body.clear();
                changed = true;
            }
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
                returns: false,
            }
        };
    } else {
        // Keep the no-result path of an if with no else. In wiring, a
        // connection on this path never ticks (CTRL-13).
        if matches!(&then.kind, ExprKind::Block { statements, value: None, .. } if statements.is_empty())
        {
            return false;
        }
        then.kind = ExprKind::Block {
            statements: Vec::new(),
            value: None,
            returns: false,
        };
    }
    true
}

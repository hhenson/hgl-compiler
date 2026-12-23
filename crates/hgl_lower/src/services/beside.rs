//! What a channel call sends from outside its temporal child (SVC-25,
//! SVC-40). Part of [`super`].
//!
//! ```text
//! let heard = if open { wire(ask) }
//!   --[place]-->
//! wire <- ask                          (a `Stmt::Output` of the channel)
//! let heard = if open { wire() }
//! ```
//!
//! What a channel gives never depends on what is sent on it in the cycle, so
//! `ask` may be made of `heard`. A child is one node to a target, whose
//! inputs come before it: with `ask` among them that would be a cycle. So an
//! argument made outside the child leaves it, and is sent by a node of the
//! graph around it. Which calls send so is [`super::flow`]'s to say, which
//! counts on it as it looks for cycles.
//!
//! The statement stands before the one that makes the outermost child, in
//! the same block: what the argument reads is bound there already, and is
//! not assigned again before the call.

use std::collections::HashSet;

use hgl_analyser::Type;
use hgl_analyser::hir::{
    Expr, ExprKind, LocalId, Node, NodeMut, Stmt, walk_statement_nodes, walk_statement_nodes_mut,
};
use hgl_diagnostics::Location;

use super::Id;
use crate::types::fixed_list_size;

/// Takes the argument of each call of `beside` out of the statement of
/// `statements` that makes its outermost child, and sends it before.
pub(super) fn place(statements: &mut Vec<Stmt>, beside: &HashSet<Location>) {
    if beside.is_empty() {
        return;
    }
    let mut index = 0;
    while index < statements.len() {
        let sent = in_statement(&mut statements[index], beside);
        let count = sent.len();
        statements.splice(index..index, sent);
        index += count + 1;
    }
}

/// What `statement` sends from outside its children. A block that is
/// composed with the graph around it (CTRL-1, CTRL-15) sends its own.
fn in_statement(statement: &mut Stmt, beside: &HashSet<Location>) -> Vec<Stmt> {
    match statement {
        Stmt::For { sequence, body, .. } if !temporal_passes(sequence) => {
            let sent = in_expression(sequence, beside);
            place(body, beside);
            sent
        }
        Stmt::Switch {
            selector,
            cases,
            default,
            ..
        } if !selector.is_connection() => {
            let sent = in_expression(selector, beside);
            for case in cases {
                place(&mut case.body, beside);
            }
            if let Some(default) = default {
                place(default, beside);
            }
            sent
        }
        Stmt::Expr(value)
        | Stmt::Assign { value, .. }
        | Stmt::Output { value, .. }
        | Stmt::Declare {
            value: Some(value), ..
        } => in_expression(value, beside),
        _ => taken_out(statement, beside),
    }
}

/// What `value` sends from outside its children.
fn in_expression(value: &mut Expr, beside: &HashSet<Location>) -> Vec<Stmt> {
    match &mut value.kind {
        ExprKind::If {
            condition,
            then,
            otherwise,
            ..
        } if !condition.is_connection() => {
            let mut sent = in_expression(condition, beside);
            sent.extend(in_expression(then, beside));
            if let Some(otherwise) = otherwise {
                sent.extend(in_expression(otherwise, beside));
            }
            sent
        }
        ExprKind::Block { statements, value } => {
            place(statements, beside);
            if let Some(tail) = value {
                let sent = in_expression(tail, beside);
                statements.extend(sent);
            }
            Vec::new()
        }
        _ => {
            let unread = Expr {
                kind: ExprKind::Unread,
                ..value.clone()
            };
            let mut alone = Stmt::Expr(std::mem::replace(value, unread));
            let sent = taken_out(&mut alone, beside);
            if let Stmt::Expr(left) = alone {
                *value = left;
            }
            sent
        }
    }
}

/// True for a loop that makes a child for each member (CTRL-7).
fn temporal_passes(sequence: &Expr) -> bool {
    let fixed = matches!(
        &sequence.ty,
        Type::List { size, .. } if fixed_list_size(size.as_ref()).is_some()
    );
    sequence.is_connection() && !fixed
}

/// Takes the argument of each call of `beside` at any depth of `statement`
/// out of it. One that reads what the statement itself declares stays.
fn taken_out(statement: &mut Stmt, beside: &HashSet<Location>) -> Vec<Stmt> {
    let alone = std::slice::from_mut(statement);
    let mut declared: Vec<LocalId> = Vec::new();
    walk_statement_nodes(alone, &mut |node| {
        if let Node::Statement(Stmt::Declare { local, .. }) = node {
            declared.push(*local);
        }
    });
    let mut sent = Vec::new();
    walk_statement_nodes_mut(alone, &mut |node| {
        let NodeMut::Expression(call) = node else {
            return;
        };
        let at = call.at;
        let ExprKind::Call {
            callee, arguments, ..
        } = &mut call.kind
        else {
            return;
        };
        let Some(interface): Option<Id> = callee.declaration().filter(|_| beside.contains(&at))
        else {
            return;
        };
        let first = arguments
            .iter()
            .position(|argument| argument.parameter == Some(0));
        let Some(first) = first else { return };
        let mut inside = false;
        arguments[first].value.walk(&mut |part| {
            inside |= matches!(
                part.kind,
                ExprKind::Local(local) | ExprKind::Narrowed(local) if declared.contains(&local)
            );
        });
        if !inside {
            sent.push(Stmt::Output {
                interface,
                value: arguments.remove(first).value,
                at,
            });
        }
    });
    sent
}

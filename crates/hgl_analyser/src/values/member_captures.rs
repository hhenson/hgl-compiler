//! The members of an interface that the anonymous functions of an adaptor's
//! body read (SVC-9, SVC-10, FN-17). Part of the typing of bodies.
//!
//! ```text
//! scaled = once(fn(seen: set<i64>) => sized(scaled.keys, seen), scaled.keys)
//!   --[bind_captured]-->
//! let keys = scaled.keys
//! scaled = once(fn(seen: set<i64>) => sized(keys, seen), scaled.keys)
//! ```
//!
//! What a function captures is part of what an instance given it is made
//! for: the instance takes each capture as an input of its own (FN-17). So a
//! member is a capture as soon as the body is typed, and a connection of the
//! adaptor's body as any `let` is. A read in the body itself stays as it is.
//! While the body is being typed the member is not a capture yet, and
//! `lifting::captured_category` counts the read itself.

use crate::LocalKind;
use crate::hir::{
    Body, Callee, Expr, ExprKind, Local, LocalId, NodeMut, ServiceMember, Stmt, remap_locals,
    walk_statement_nodes_mut, walk_statements,
};

/// A member read through an interface's name.
type Read = ((usize, usize), ServiceMember);

/// The member that `value` reads, where it is such a read.
fn read_of(value: &Expr) -> Option<Read> {
    match &value.kind {
        ExprKind::ServiceMember {
            interface, member, ..
        } => Some((*interface, *member)),
        _ => None,
    }
}

/// Binds each member that an anonymous function of `body` reads, at any
/// depth, before the statements of `body`, and has the function capture it.
/// `record` records the body of a function whose captures changed, given
/// whether it composes.
pub(super) fn bind_captured(body: &mut Body, record: &dyn Fn(&mut Body, bool)) {
    let mut found = Vec::new();
    in_functions(&body.statements, false, &mut found);
    if found.is_empty() {
        return;
    }
    let mut bound = Vec::new();
    let mut declared = Vec::new();
    for value in found {
        let Some(read) = read_of(&value) else {
            continue;
        };
        let local = body.locals.len();
        body.locals.push(Local {
            name: read.1.as_str().replace(' ', "_"),
            at: value.at,
            kind: LocalKind::Let,
            ty: value.ty.clone(),
            category: value.category,
            holds: None,
        });
        bound.push((read, local));
        declared.push(Stmt::Declare {
            local,
            value: Some(value),
        });
    }
    capture(&mut body.statements, &body.locals, &bound, record);
    body.statements.splice(0..0, declared);
}

/// Adds to `found` the first read of each member in `statements`: of those
/// `within` a function, or else in the functions they hold alone.
fn in_functions(statements: &[Stmt], within: bool, found: &mut Vec<Expr>) {
    walk_statements(statements, &mut |value| {
        let callee = match &value.kind {
            ExprKind::Call { callee, .. } => callee,
            ExprKind::StaticCallable(callee) => callee,
            _ => {
                let read = read_of(value);
                if within && read.is_some() && !found.iter().any(|known| read_of(known) == read) {
                    found.push(value.clone());
                }
                return;
            }
        };
        if let Callee::Anonymous(function) = callee {
            in_functions(&function.body.statements, true, found);
        }
    });
}

/// Has each anonymous function in `statements` capture those of `bound`, by
/// their places in `locals`, that it reads.
fn capture(
    statements: &mut [Stmt],
    locals: &[Local],
    bound: &[(Read, LocalId)],
    record: &dyn Fn(&mut Body, bool),
) {
    walk_statement_nodes_mut(statements, &mut |node| {
        let NodeMut::Expression(expression) = node else {
            return;
        };
        let callee = match &mut expression.kind {
            ExprKind::Call { callee, .. } => callee,
            ExprKind::StaticCallable(callee) => std::sync::Arc::make_mut(callee),
            _ => return,
        };
        let Callee::Anonymous(function) = callee else {
            return;
        };
        let mut read = Vec::new();
        in_functions(&function.body.statements, true, &mut read);
        let mut captured = Vec::new();
        for &(member, outer) in bound {
            if !read.iter().any(|value| read_of(value) == Some(member)) {
                continue;
            }
            // Its table holds its inputs, then its captures, and then its
            // own locals, each of which moves by one.
            let place = function.template.parameters.len() + function.captures.len();
            let slots: Vec<LocalId> = (0..function.body.locals.len())
                .map(|local| local + usize::from(local >= place))
                .collect();
            remap_locals(&mut function.body.statements, &slots);
            function.body.locals.insert(place, locals[outer].clone());
            function.captures.push(outer);
            captured.push((member, place));
        }
        if captured.is_empty() {
            return;
        }
        walk_statement_nodes_mut(&mut function.body.statements, &mut |node| {
            if let NodeMut::Expression(value) = node
                && let Some(read) = read_of(value)
                && let Some((_, place)) = captured.iter().find(|(known, _)| *known == read)
            {
                value.kind = ExprKind::Local(*place);
            }
        });
        let Body { locals, statements } = &mut function.body;
        capture(statements, locals, &captured, record);
        // A call that is given a function hands on what that one captures.
        record(&mut function.body, !function.template.value);
    });
}

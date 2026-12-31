//! What a channel call in a temporal child sends, where it is made outside
//! that child (SVC-25, SVC-40). Part of [`super`].
//!
//! ```text
//! heard = if open { wire(x) } --[hoist]--> (send x on wire); heard = if open { wire() }
//! ```
//!
//! A target may rank a child as one node, after all it reads. `x` may
//! depend on what the call receives, which is no cycle: an arrival is no
//! step of one (SVC-39 item 1). So the child does not read `x`. A call of
//! the channel beside it does, which has no wake
//! ([`ChannelInput::Wake`](super::ChannelInput::Wake)) and takes nothing,
//! and a target sends there only while the call itself is live. What is made
//! inside the child is sent there: a cycle through that is reported by
//! [`connections`](super::connections).

use hgl_analyser::hir::{
    Argument, Expr, ExprKind, LocalId, Node, NodeMut, Stmt, walk_statement_nodes,
    walk_statement_nodes_mut,
};
use hgl_analyser::{NamedKind, Type};
use hgl_diagnostics::Location;

use super::{ChannelCall, ChildKind, Sites};

/// The parameter of a channel that is what a call sends, where it has one:
/// the first, before the options a call may write (SVC-14, SVC-47).
const SENT: usize = 0;

/// Puts the send of `call`, one of `sites`, beside the outermost child it
/// stands in, where what it sends is made outside. `statements` are those
/// of the adaptor's body, where the call is given each [`ChannelInput`](super::ChannelInput),
/// the first as its parameter
/// `inputs`.
pub(super) fn hoist(statements: &mut Vec<Stmt>, call: &ChannelCall, sites: &Sites, inputs: usize) {
    let Some(child) = call.child else { return };
    let child = &sites.children[sites.outermost(child)];
    if !matches!(child.kind, ChildKind::If | ChildKind::Switch) {
        return;
    }
    // The innermost list of statements that holds the child's construct:
    // the last one met, as each is met before those in it.
    let mut lists = 0;
    blocks(statements, &mut |list, tail| {
        lists += usize::from(construct(list, tail.as_deref(), child.at).is_some());
    });
    let mut met = 0;
    blocks(statements, &mut |list, tail| {
        let Some(place) = construct(list, tail.as_deref(), child.at) else {
            return;
        };
        met += 1;
        if met < lists {
            return;
        }
        // The value of the block is a statement past its last one here.
        let mut last = tail.map(|tail| {
            let kind = std::mem::replace(&mut tail.kind, ExprKind::Unread);
            let held = Expr {
                kind,
                ..tail.clone()
            };
            (tail, Stmt::Expr(held))
        });
        let holds = match (list.get_mut(place), &mut last) {
            (Some(statement), _) => statement,
            (None, Some((_, held))) => held,
            (None, None) => return,
        };
        let send = beside(holds, call.at, inputs);
        if let Some(send) = send {
            take_send(holds, call.at, inputs);
            list.insert(place, Stmt::Expr(send));
        }
        if let Some((tail, Stmt::Expr(held))) = last {
            *tail = held;
        }
    });
}

/// Calls `visit` with `statements` and each list of statements in them, one
/// before those in it, and with the value of a block that has one.
fn blocks(statements: &mut Vec<Stmt>, visit: &mut dyn FnMut(&mut Vec<Stmt>, Option<&mut Expr>)) {
    visit(statements, None);
    walk_statement_nodes_mut(statements, &mut |node| match node {
        NodeMut::Statement(Stmt::For { body, .. } | Stmt::While { body, .. }) => visit(body, None),
        NodeMut::Statement(Stmt::Switch { cases, default, .. }) => {
            for case in cases {
                visit(&mut case.body, None);
            }
            if let Some(default) = default {
                visit(default, None);
            }
        }
        NodeMut::Expression(Expr {
            kind: ExprKind::Block {
                statements, value, ..
            },
            ..
        }) => visit(statements, value.as_deref_mut()),
        _ => {}
    });
}

/// The statement of `list` that holds, at any depth, the `if` or the
/// `switch` at `at`: past the last one where `tail`, the value of the block
/// that `list` is of, does.
fn construct(list: &[Stmt], tail: Option<&Expr>, at: Location) -> Option<usize> {
    let is = |node: Node<'_>| match node {
        Node::Statement(Stmt::Switch { at: written, .. }) => *written == at,
        Node::Expression(value) => value.at == at && matches!(value.kind, ExprKind::If { .. }),
        Node::Statement(_) => false,
    };
    let holds = |statement: &Stmt| {
        let mut found = false;
        let statement = std::slice::from_ref(statement);
        walk_statement_nodes(statement, &mut |node| found |= is(node));
        found
    };
    list.iter().position(holds).or_else(|| {
        let mut found = false;
        tail?.walk_nodes(&mut |node| found |= is(node));
        found.then_some(list.len())
    })
}

/// The call beside `statement` that sends what the channel call at `at` in
/// it does. `None` where it sends nothing, or what `statement` itself makes.
fn beside(statement: &Stmt, at: Location, inputs: usize) -> Option<Expr> {
    let statement = std::slice::from_ref(statement);
    let mut call = None;
    let mut own: Vec<LocalId> = Vec::new();
    walk_statement_nodes(statement, &mut |node| match node {
        Node::Statement(
            Stmt::Declare { local, .. } | Stmt::Assign { local, .. } | Stmt::Inject { local, .. },
        ) => own.push(*local),
        Node::Statement(Stmt::AssignPlace { place, .. }) => own.extend(root(place)),
        Node::Statement(Stmt::For { names, .. }) => own.extend(names),
        Node::Expression(value) => match &value.kind {
            ExprKind::ListComprehension { names, .. } => own.extend(names),
            ExprKind::Call { arguments, .. }
                if value.at == at && given(arguments, inputs).is_some() =>
            {
                call = Some(value.clone());
            }
            _ => {}
        },
        Node::Statement(_) => {}
    });
    let mut call = call?;
    let ExprKind::Call { arguments, .. } = &mut call.kind else {
        return None;
    };
    // The name of the instance and what is sent alone.
    let sent = given(arguments, SENT)?.clone();
    // ERR-12: outside the child, what the child narrows may hold a null.
    if narrowed(&sent.value) || own.contains(&root(&sent.value)?) {
        return None;
    }
    *arguments = vec![sent, given(arguments, inputs)?.clone()];
    Some(call)
}

/// Leaves out what the channel call at `at` in `statement` sends.
fn take_send(statement: &mut Stmt, at: Location, inputs: usize) {
    walk_statement_nodes_mut(std::slice::from_mut(statement), &mut |node| {
        if let NodeMut::Expression(value) = node
            && value.at == at
            && let ExprKind::Call { arguments, .. } = &mut value.kind
            && given(arguments, inputs).is_some()
        {
            arguments.retain(|argument| argument.parameter != Some(SENT));
        }
    });
}

/// The argument of `arguments` that is given to the parameter `parameter`.
fn given(arguments: &[Argument], parameter: usize) -> Option<&Argument> {
    let mut arguments = arguments.iter();
    arguments.find(|argument| argument.parameter == Some(parameter))
}

/// True where `value` is, or is a field of, what a condition narrowed.
fn narrowed(value: &Expr) -> bool {
    matches!(value.place_root().kind, ExprKind::Narrowed(_))
}

/// The local that `value` is, or is a field of a struct of. `None` for any
/// other expression, which makes something.
fn root(value: &Expr) -> Option<LocalId> {
    match &value.kind {
        ExprKind::Local(local) | ExprKind::Narrowed(local) => Some(*local),
        ExprKind::Field { base, .. } => {
            let named = matches!(
                base.ty,
                Type::Named {
                    kind: NamedKind::Struct,
                    ..
                }
            );
            named.then(|| root(base))?
        }
        _ => None,
    }
}

//! What a node's hooks ask, as the language says it: what each `when`
//! subscribes to and requires, what the node's handlers ask together,
//! what wakes it beside its inputs, which of its locals are its inputs,
//! which inputs a `ref` result designates and how, and which inputs an
//! `expect` line reads. Part of lowering: a transpiler writes each
//! handler's guards, each designation and each line's guard with these
//! (TIME-3, TIME-4, TIME-9, FN-16, FN-20).

use hgl_analyser::hir::{
    Body, Callee, EndpointOperation, Expr, ExprKind, Header, Local, Node, Stmt, Value,
    walk_statement_nodes, walk_statements,
};
use hgl_analyser::{ConstantValue, Injectable, LocalKind, NamedKind, Signature, Type};
use hgl_diagnostics::Location;

use crate::types::fixed_list_size;

/// What wakes a node beside its inputs (TIME-9): the scheduler or the
/// alarm it injects.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Timer {
    /// `inject scheduler`: `scheduled()` is due where a wake it was
    /// asked for is due.
    Scheduler,
    /// `inject alarm`: `scheduled()` holds at an alarm wake when no
    /// active input woke the node (TIME-9, TIME-11).
    Alarm,
}

impl Timer {
    /// The timer an `inject` of the capability `injected` gives a node:
    /// `scheduler` and `alarm` (core's CAP-4, CAP-5), and `None` for any
    /// other capability.
    pub fn of(injected: Injectable) -> Option<Timer> {
        match injected {
            Injectable::Scheduler => Some(Timer::Scheduler),
            Injectable::Alarm => Some(Timer::Alarm),
            _ => None,
        }
    }
}

/// One `when` of a node: what its header asks, and its body.
pub struct Handler<'a> {
    /// The inputs whose tick wakes it (TIME-3), as local positions.
    pub subscribed: Vec<usize>,
    /// The inputs it requires to be valid.
    pub required: Vec<usize>,
    /// Predicates checked when the node runs, including explicit modification guards.
    pub conditions: Vec<&'a Expr>,
    /// True where its header has `scheduled()`, alone or as a top-level
    /// conjunct: a wake by the node's scheduler or alarm runs it
    /// (TIME-3).
    pub scheduled: bool,
    /// Where its header has `modified([])` beside a `modified` selector
    /// that names inputs, each a top-level conjunct: the specification
    /// does not say what the two ask together, and a target reports it.
    pub beside: Option<Location>,
    /// True where its header has `modified([])` alone or as a top-level
    /// conjunct: the selector, which a wake of the scheduler or the
    /// alarm runs, and in its body `modified([])` is true (TIME-3).
    pub empty: bool,
    /// True where its header has a validity selector, `valid(a)`,
    /// `valid()` or `valid([])`, alone or as a top-level conjunct: what it
    /// requires is what those name. With none, "Omitting the validity
    /// selector requires all temporal inputs to be valid" (TIME-3).
    pub asks_valid: bool,
    /// Its statements.
    pub body: &'a [Stmt],
}

impl<'a> Handler<'a> {
    /// A handler as the analyser read its header (`hir::Header`):
    /// what it subscribes to and requires, and the conjuncts of its
    /// condition that are checked when it runs.
    pub fn of(header: &'a Header, condition: Option<&'a Expr>, body: &'a [Stmt]) -> Handler<'a> {
        let conjuncts = condition.map(Expr::conjuncts).unwrap_or_default();
        let empty = conjuncts.iter().any(|conjunct| {
            matches!(&conjunct.kind, ExprKind::Endpoint {
                operation: EndpointOperation::Modified,
                inputs: Some(inputs),
            } if inputs.is_empty())
        });
        // A selector is an endpoint operation the analyser typed the
        // conjunct as (TIME-3: "A selector sets subscription or admission
        // when it stands alone in the header or appears as a top-level
        // conjunct").
        let asks_valid = conjuncts.iter().any(|conjunct| {
            matches!(
                &conjunct.kind,
                ExprKind::Endpoint {
                    operation: EndpointOperation::Valid,
                    ..
                }
            )
        });
        Handler {
            subscribed: header.subscribed.clone(),
            required: header.required.clone(),
            conditions: header
                .conditions
                .iter()
                .filter_map(|&position| conjuncts.get(position).copied())
                .collect(),
            scheduled: header.scheduled,
            beside: header.beside,
            empty,
            asks_valid,
            body,
        }
    }
}

/// The inputs among `inputs` that a handler among `handlers` subscribes
/// to. TIME-4: "Aggregate subscriptions cover every handler."
pub fn subscribed_inputs(inputs: &[usize], handlers: &[Handler]) -> Vec<usize> {
    inputs
        .iter()
        .copied()
        .filter(|input| {
            handlers
                .iter()
                .any(|handler| handler.subscribed.contains(input))
        })
        .collect()
}

/// The inputs among `inputs` that every handler among `handlers`
/// requires to be valid. TIME-4: "Node-wide validity includes only
/// requirements common to executable handlers; other guards stay
/// per-handler."
pub fn required_inputs(inputs: &[usize], handlers: &[Handler]) -> Vec<usize> {
    inputs
        .iter()
        .copied()
        .filter(|input| {
            handlers
                .iter()
                .all(|handler| handler.required.contains(input))
        })
        .collect()
}

/// The inputs among `inputs` that the condition of an `expect` line of
/// a node reads, in the order of `inputs` (FN-20). An empty list is a
/// line that reads no input: "checked once, as the node starts". Any
/// other is "checked each time the node evaluates, before its first
/// `when` condition ... where every input it reads is valid". An
/// anonymous function the line calls reads the inputs it captures
/// (FN-17): the hidden inputs an instance's function argument is given.
pub fn guard_inputs(inputs: &[usize], condition: &Expr) -> Vec<usize> {
    let mut read = Vec::new();
    condition.walk(&mut |part| {
        let callee = match &part.kind {
            ExprKind::Call { callee, .. } => Some(callee),
            ExprKind::StaticCallable(callee) => Some(callee.as_ref()),
            _ => None,
        };
        let captured = match callee {
            Some(Callee::Anonymous(function)) => function.captures.as_slice(),
            _ => &[],
        };
        let direct = match part.kind {
            ExprKind::Local(local) | ExprKind::Narrowed(local) => Some(local),
            _ => None,
        };
        for &local in direct.iter().chain(captured) {
            if inputs.contains(&local) && !read.contains(&local) {
                read.push(local);
            }
        }
    });
    inputs
        .iter()
        .copied()
        .filter(|input| read.contains(input))
        .collect()
}

/// `required`, the inputs every handler requires, less each that a
/// guard among `guards` does not read: each guard is the inputs one
/// `expect` line that reads an input reads ([`guard_inputs`]). FN-20:
/// "node-wide validity counts the line with the handlers, by the inputs
/// it reads (TIME-4), so an input that a handler requires and the line
/// does not read does not hold the check back."
pub fn guarded_inputs(required: Vec<usize>, guards: &[Vec<usize>]) -> Vec<usize> {
    required
        .into_iter()
        .filter(|input| guards.iter().all(|read| read.contains(input)))
        .collect()
}

/// True when `local`, among a function's `locals`, is a temporal input
/// of it: a parameter of its `signature` that is not `const` (FN-3). A
/// test or a module's store, which have no signature, has none.
pub fn is_input(locals: &[Local], signature: Option<&Signature>, local: usize) -> bool {
    parameter(locals, signature, local).is_some_and(|parameter| !parameter.constant)
}

/// The parameter of `signature` that `local` is, or `None` for any other
/// local. A body's locals start with its parameters, in order (FN-3), so
/// a parameter is the local at its position.
fn parameter<'s>(
    locals: &[Local],
    signature: Option<&'s Signature>,
    local: usize,
) -> Option<&'s hgl_analyser::Parameter> {
    if locals[local].kind != LocalKind::Parameter {
        return None;
    }
    signature?.parameters.get(local)
}

/// True when `local`, among a function's `locals`, is a temporal input
/// of it that is marked `ref` (FN-16): an endpoint whose value is not
/// read.
pub fn is_reference(locals: &[Local], signature: Option<&Signature>, local: usize) -> bool {
    parameter(locals, signature, local)
        .is_some_and(|parameter| !parameter.constant && parameter.reference)
}

/// The inputs of the node of `signature`, whose body is `body`, whose
/// delta it reads, whole or at a position, and which hold a fixed list of positions (TIME-10,
/// TYPE-16e.1, END-3, END-10): each is given to the node a second time, as
/// an unchecked `ref` input, so that the node knows in which cycle the list it
/// reads was designated again. The node declares it passive and subscribes it
/// as it starts, where a handler subscribes to the list. hgraph's list input
/// holds no history of its designation, and a reader that takes another list
/// whole samples it, where one that keeps its list holds what it had. Such a
/// parameter counts as given to a reference input where a call's argument is
/// routed (`references`). Parameter positions, in order.
pub fn observed_inputs(signature: &Signature, body: &Body) -> Vec<usize> {
    let mut read: Vec<usize> = Vec::new();
    let bound = bound_roots(body);
    walk_statements(&body.statements, &mut |expression| {
        if let ExprKind::Endpoint {
            operation: EndpointOperation::DeltaValue,
            inputs: Some(inputs),
        } = &expression.kind
        {
            for &local in inputs {
                if !read.contains(&local) {
                    read.push(local);
                }
            }
        }
        // A position of such a list read on its own is given the same
        // designation (`delta_value(q[0])`).
        // A list, or a row bound with `let row = q[0]`, given to a call as an
        // endpoint, an argument or a capture of an anonymous function, is read
        // by it (FN-14, END-8): the helper is told the reader's standing to
        // the list.
        if let ExprKind::Call {
            callee, arguments, ..
        } = &expression.kind
        {
            let mut given: Vec<usize> = arguments
                .iter()
                .filter_map(|argument| match argument.value.kind {
                    ExprKind::Local(local) | ExprKind::Narrowed(local) => bound
                        .iter()
                        .find(|(held, _)| *held == local)
                        .map(|&(_, root)| root),
                    ExprKind::EndpointOf(local) => Some(local),
                    _ => None,
                })
                .collect();
            if let Callee::Anonymous(function) = callee {
                for (index, &local) in function.captures.iter().enumerate() {
                    if let Some(&(_, root)) = bound.iter().find(|(held, _)| *held == local) {
                        given.push(root);
                    } else if matches!(function.capture_type(index), Type::Endpoint(_)) {
                        given.push(local);
                    }
                }
            }
            for root in given {
                if !read.contains(&root) {
                    read.push(root);
                }
            }
        }
        // `modified(q[0])` is such a read too (TYPE-11, END-8): a valid
        // position of a list given to the reader is modified for it.
        if let ExprKind::ChildEndpoint {
            operation: EndpointOperation::DeltaValue | EndpointOperation::Modified,
            child,
        } = &expression.kind
            && let Some(local) = child_root(child, &bound)
            && !read.contains(&local)
        {
            read.push(local);
        }
    });
    signature
        .parameters
        .iter()
        .enumerate()
        .filter(|(local, parameter)| {
            read.contains(local)
                && !parameter.constant
                && !parameter.reference
                && matches!(
                    &parameter.ty,
                    Type::List { size: Some(size), .. }
                        if matches!(fixed_list_size(Some(size)),
                            Some(fixed) if matches!(fixed.value, ConstantValue::Int(count) if count > 0))
                )
        })
        .map(|(local, _)| local)
        .collect()
}

/// The temporal input that `child`, an element or field path (`q[0]`,
/// `q[0][1]`) or a local bound to one (`let row = q[0]`, in `bound`, as
/// [`bound_roots`] gives it), is rooted at, or `None` for any other
/// expression (TIME-1, END-8).
pub fn child_root(child: &Expr, bound: &[(usize, usize)]) -> Option<usize> {
    match &child.kind {
        ExprKind::Local(local) | ExprKind::Narrowed(local) => Some(*local),
        // A local that no `let` of this body bound is a list a helper
        // captured (FN-14), its own root.
        ExprKind::BoundChild(local) => Some(
            bound
                .iter()
                .find(|(held, _)| held == local)
                .map_or(*local, |&(_, root)| root),
        ),
        ExprKind::Index { base, .. } | ExprKind::Field { base, .. } => child_root(base, bound),
        _ => None,
    }
}

/// Each local of `body` that holds the endpoint of a child of a temporal input
/// (`let row = q[0]`), with the input it is rooted at (END-8, ERR-14), in the
/// order bound.
pub fn bound_roots(body: &Body) -> Vec<(usize, usize)> {
    let mut bound: Vec<(usize, usize)> = Vec::new();
    walk_statement_nodes(&body.statements, &mut |node| {
        if let Node::Statement(Stmt::Declare {
            local,
            value: Some(value),
        }) = node
            && let ExprKind::ChildEndpointOf(child) = &value.kind
            && let Some(root) = child_root(child, &bound)
        {
            bound.push((*local, root));
        }
    });
    bound
}

/// True when `local`, among a node's `locals`, is its `inject out`
/// (TIME-7).
pub fn is_out(locals: &[Local], local: usize) -> bool {
    locals[local].kind == LocalKind::Inject(Injectable::Out)
}

/// Each designation of a temporal input that the node whose statements
/// are `statements` makes, in the order written: what a `return` to its
/// `ref` result, or an `out =` of it, designates (FN-16: "A parameter
/// that is not `ref` may be designated too"), how, and where. `locals`
/// and `signature` are the node's.
pub fn designations(
    locals: &[Local],
    signature: Option<&Signature>,
    statements: &[Stmt],
) -> Vec<(usize, Designated, Location)> {
    use hgl_analyser::hir::{Node, walk_statement_nodes};
    let mut found: Vec<(usize, Designated, Location)> = Vec::new();
    walk_statement_nodes(statements, &mut |node| {
        let value = match node {
            Node::Statement(Stmt::Return {
                value: Some(value), ..
            }) => value,
            Node::Statement(Stmt::Assign { local, value, .. }) if is_out(locals, *local) => value,
            _ => return,
        };
        if let Some((local, how)) = designated(locals, signature, value) {
            found.push((local, how, value.at));
        }
    });
    found
}

/// True where `value` is a designation, what a `return` to a `ref` result
/// or `out =` of one is given (FN-16): the endpoint of a temporal input
/// of the node, or of a child of one, which the analyser reads as such
/// only there.
pub fn designates(value: &Expr) -> bool {
    matches!(
        value.kind,
        ExprKind::EndpointOf(_) | ExprKind::ChildEndpointOf(_)
    )
}

/// How a node designates a temporal input (FN-16: "A parameter that is
/// not `ref` may be designated too", "a temporal input of the node, ref or
/// not, or a child of one"): whole, by a position of a fixed list, by a
/// position of a growing list, by a dictionary key, or by a struct field or
/// tuple position path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Designated {
    /// `return value`
    Whole,
    /// `return items[idx]`, of a `list<T, N>`.
    Position,
    /// `return items[idx]`, of a growing `list<T>`: the index is read when
    /// the `return` runs, and the list's positions are not all known when
    /// the node is wired.
    Element,
    /// `return dictionary[key]`.
    Key,
    /// `return pair.left`, `return outer.inner.left` or `return pair[1]`,
    /// of a struct or tuple input (member indices from outermost to
    /// innermost).
    Field(Vec<usize>),
}

/// What `value`, a designation (`designates`), designates of a temporal
/// input of the node whose locals are `locals` and whose signature is
/// `signature`: the input, and how. The input of a child may be a `ref`
/// parameter, whose connection the node is given again and the child
/// followed through (FN-16). `None` for a child of another shape.
pub fn designated(
    locals: &[Local],
    signature: Option<&Signature>,
    value: &Expr,
) -> Option<(usize, Designated)> {
    match &value.kind {
        ExprKind::EndpointOf(local) if is_input(locals, signature, *local) => {
            Some((*local, Designated::Whole))
        }
        ExprKind::ChildEndpointOf(child) => match &child.kind {
            ExprKind::Index { base, .. } => match (&base.kind, &base.ty) {
                (ExprKind::Local(local) | ExprKind::Narrowed(local), Type::List { size, .. })
                    if is_input(locals, signature, *local) =>
                {
                    Some((
                        *local,
                        if fixed_list_size(size.as_ref()).is_some() {
                            Designated::Position
                        } else {
                            Designated::Element
                        },
                    ))
                }
                (ExprKind::Local(local) | ExprKind::Narrowed(local), Type::Dict { .. })
                    if is_input(locals, signature, *local) =>
                {
                    Some((*local, Designated::Key))
                }
                _ => member_path(locals, signature, child),
            },
            ExprKind::Field { .. } => member_path(locals, signature, child),
            _ => None,
        },
        _ => None,
    }
}

/// The input and the path of struct fields and tuple positions, outermost
/// first, that `child` names (`pair.left`, `outer.inner.left`, `pair[1]`),
/// as [`Designated::Field`]. A tuple's position is a literal (FN-3).
fn member_path(
    locals: &[Local],
    signature: Option<&Signature>,
    child: &Expr,
) -> Option<(usize, Designated)> {
    let mut path = Vec::new();
    let mut current = child;
    loop {
        match &current.kind {
            ExprKind::Field { base, member }
                if matches!(
                    base.ty,
                    Type::Named {
                        kind: NamedKind::Struct,
                        ..
                    }
                ) =>
            {
                path.push(*member);
                current = base;
            }
            ExprKind::Index { base, index } if matches!(base.ty, Type::Tuple(_)) => {
                let ExprKind::Literal(Value::Int(position)) = index.kind else {
                    return None;
                };
                path.push(usize::try_from(position).ok()?);
                current = base;
            }
            ExprKind::Local(local) | ExprKind::Narrowed(local)
                if !path.is_empty() && is_input(locals, signature, *local) =>
            {
                path.reverse();
                return Some((*local, Designated::Field(path)));
            }
            _ => return None,
        }
    }
}

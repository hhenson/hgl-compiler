//! What a node's hooks ask, as the language says it: what each `when`
//! subscribes to and requires, what the node's handlers ask together,
//! what wakes it beside its inputs, which of its locals are its inputs,
//! which inputs a `ref` result designates and how, and which inputs an
//! `expect` line reads. Part of lowering: a transpiler writes each
//! handler's guards, each designation and each line's guard with these
//! (TIME-3, TIME-4, TIME-9, FN-16, FN-20).

use hgl_analyser::hir::{
    Body, Callee, EndpointOperation, Expr, ExprKind, Local as HirLocal, Node as HirNode, Stmt,
    Value, walk_statement_nodes,
};
use hgl_analyser::{ConstantValue, Injectable, LocalKind, NamedKind, Signature, Type};
use hgl_diagnostics::Location;

use crate::endpoints::{named, passes_to};
use crate::types::fixed_list_size;

/// What wakes a node beside its inputs (TIME-9): the scheduler or the
/// alarm it injects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

    /// TIME-9, TIME-11, CAP-4, CAP-5. Whether an evaluation that an active input woke is the
    /// input's alone, so that `scheduled()` is false in it though a wake is due. The scheduler
    /// shares such an evaluation, and the alarm gives it up. An active input wakes by a tick
    /// or by a loss.
    pub fn yields_to_input(self) -> bool {
        match self {
            Timer::Scheduler => false,
            Timer::Alarm => true,
        }
    }
}

mod plan;
pub use plan::*;
mod sources;
pub use sources::{Moment, Next, Stage, Stages, Uncut, Why};

/// FN-17. Anonymous calls read their captured slots as hidden arguments.
pub(crate) fn captured_inputs(expr: &Expr) -> &[usize] {
    let callee = match &expr.kind {
        ExprKind::Call { callee, .. } => callee,
        ExprKind::StaticCallable(callee) => callee.as_ref(),
        _ => return &[],
    };
    match callee {
        Callee::Anonymous(function) => &function.captures,
        _ => &[],
    }
}

/// The inputs among `inputs` that the condition of an `expect` line of
/// a node reads, in the order of `inputs` (FN-20). An empty list is a
/// line that reads no input: "checked once, as the node starts". Any
/// other is "checked each time the node evaluates, before its first
/// `when` condition ... where every input it reads is valid". An
/// anonymous function the line calls reads the inputs it captures
/// (FN-17): the hidden inputs an instance's function argument is given.
fn guard_inputs(inputs: &[usize], condition: &Expr) -> Vec<usize> {
    let mut read = Vec::new();
    condition.walk(&mut |part| {
        let captured = captured_inputs(part);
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

/// True when `local`, among a function's `locals`, is a temporal input
/// of it: a parameter of its `signature` that is not `const` (FN-3). A
/// test or a module's store, which have no signature, has none.
pub fn is_input(locals: &[HirLocal], signature: Option<&Signature>, local: usize) -> bool {
    parameter(locals, signature, local).is_some_and(|parameter| !parameter.constant)
}

/// The parameter of `signature` that `local` is, or `None` for any other
/// local. A body's locals start with its parameters, in order (FN-3), so
/// a parameter is the local at its position.
fn parameter<'s>(
    locals: &[HirLocal],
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
pub fn is_reference(locals: &[HirLocal], signature: Option<&Signature>, local: usize) -> bool {
    parameter(locals, signature, local)
        .is_some_and(|parameter| !parameter.constant && parameter.reference)
}

#[cfg(feature = "test_hooks")]
thread_local! {
    /// Emission walks of [`observed_inputs`] on this test thread.
    pub static OBSERVED_WALKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Count only nodes whose description starts with this, or all nodes where `None`.
    pub static OBSERVED_WALK_NODE: std::cell::Cell<Option<&'static str>> = const {
        std::cell::Cell::new(None)
    };
}

/// Notes an emitter's call of [`observed_inputs`]; does nothing without `test_hooks`.
pub fn note_observed_input_walk(shown: &str) {
    #[cfg(feature = "test_hooks")]
    if OBSERVED_WALK_NODE
        .get()
        .is_none_or(|node| shown.starts_with(node))
    {
        OBSERVED_WALKS.set(OBSERVED_WALKS.get() + 1);
    }
    #[cfg(not(feature = "test_hooks"))]
    let _ = shown;
}

/// The nonempty fixed-list inputs of the node of `signature` that a
/// handler subscribes to, a hook can activate, or the body reads for
/// modification or delta, including an input, or a child of one, passed on to
/// the result or a part of it
/// (TIME-3, TIME-7, TIME-10, TYPE-16e.1, END-3, END-10).
/// Each is given to the node a second time, as
/// an unchecked `ref` input, so that the node knows in which cycle the list it
/// reads was designated again. The node declares it passive and subscribes it
/// as it starts, where a handler subscribes to the list. hgraph's list input
/// holds no history of its designation, and a reader that takes another list
/// whole samples it, where one that keeps its list holds what it had. Such a
/// parameter counts as given to a reference input where a call's argument is
/// routed (`references`). Parameter positions, in order.
pub fn observed_inputs(signature: &Signature, body: &Body) -> Vec<usize> {
    let mut read: Vec<usize> = Vec::new();
    for statement in &body.statements {
        if let Stmt::Hook {
            header: Some(header),
            ..
        } = statement
        {
            read.extend_from_slice(&header.subscribed);
        }
    }
    let bound = bound_roots(body);
    let mut observe = |node: HirNode<'_>, selected_empty: bool| {
        let expression = match node {
            HirNode::Expression(expression) => expression,
            HirNode::Statement(statement) => {
                // TIME-7 and TIME-10: even a passive input passes on the
                // receiver's delta where another input wakes the handler.
                let (value, place) = match statement {
                    Stmt::Return {
                        value: Some(value), ..
                    } => (value, signature.result.as_ref()),
                    Stmt::Assign {
                        local,
                        operator: None,
                        value,
                        ..
                    } if is_out(&body.locals, *local) => (value, signature.result.as_ref()),
                    Stmt::AssignPlace {
                        place,
                        operator: None,
                        value,
                        ..
                    } if place
                        .place_root()
                        .local_read()
                        .is_some_and(|local| is_out(&body.locals, local)) =>
                    {
                        (value, Some(&place.ty))
                    }
                    _ => return,
                };
                let Some(place) = place.filter(|_| !signature.reference) else {
                    return;
                };
                // A proved nullable is still passed on as it is declared.
                let named = named(value);
                let declared = named
                    .local_read()
                    .and_then(|local| signature.parameters.get(local))
                    .map_or(&named.ty, |parameter| &parameter.ty);
                if (passes_to(declared, place) || passes_to(&value.ty, place))
                    && let Some(root) = child_root(named, &bound)
                    && !read.contains(&root)
                {
                    read.push(root);
                }
                return;
            }
        };
        if let ExprKind::Endpoint {
            operation:
                EndpointOperation::DeltaValue
                | EndpointOperation::Modified
                | EndpointOperation::Activate,
            inputs,
        } = &expression.kind
        {
            // TIME-3, TIME-10. Outside the selected body, modified([])
            // tests every input, including a passive list's designation.
            match inputs.as_deref() {
                Some([]) if selected_empty => {}
                None | Some([]) => read.extend(0..signature.parameters.len()),
                Some(named) => read.extend_from_slice(named),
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
    };
    for statement in &body.statements {
        if let Stmt::Hook {
            header: Some(header),
            condition,
            body,
            ..
        } = statement
        {
            // TIME-3. Only the remaining guards read their operands as
            // values. The empty selector itself observes no input.
            if let Some(condition) = condition {
                let parts = condition.conjuncts();
                for &index in &header.conditions {
                    parts[index].walk_nodes(&mut |node| observe(node, false));
                }
            }
            let selected_empty = header.selects && header.subscribed.is_empty();
            walk_statement_nodes(body, &mut |node| observe(node, selected_empty));
        } else {
            walk_statement_nodes(std::slice::from_ref(statement), &mut |node| {
                observe(node, false)
            });
        }
    }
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
        ExprKind::Index { base, .. }
        | ExprKind::Field { base, .. }
        | ExprKind::NullRead { value: base, .. }
        | ExprKind::PresentChild(base) => child_root(base, bound),
        _ => None,
    }
}

/// Each local of `body` that holds the endpoint of a child of a temporal input
/// (`let row = q[0]`), with the input it is rooted at (END-8, ERR-14), in the
/// order bound.
pub fn bound_roots(body: &Body) -> Vec<(usize, usize)> {
    let mut bound: Vec<(usize, usize)> = Vec::new();
    walk_statement_nodes(&body.statements, &mut |node| {
        if let HirNode::Statement(Stmt::Declare {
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
pub fn is_out(locals: &[HirLocal], local: usize) -> bool {
    locals[local].kind == LocalKind::Inject(Injectable::Out)
}

/// Each designation of a temporal input that the node whose statements
/// are `statements` makes, in the order written: what a `return` to its
/// `ref` result, or an `out =` of it, designates (FN-16: "A parameter
/// that is not `ref` may be designated too"), how, and where. `locals`
/// and `signature` are the node's.
pub fn designations(
    locals: &[HirLocal],
    signature: Option<&Signature>,
    statements: &[Stmt],
) -> Vec<(usize, Designated, Location)> {
    #[cfg(feature = "test_hooks")]
    {
        use crate::references::follow::CANDIDATE_WALKS;
        CANDIDATE_WALKS.set(CANDIDATE_WALKS.get() + 1);
    }
    let mut found: Vec<(usize, Designated, Location)> = Vec::new();
    walk_statement_nodes(statements, &mut |node| {
        let value = match node {
            HirNode::Statement(Stmt::Return {
                value: Some(value), ..
            }) => value,
            HirNode::Statement(Stmt::Assign { local, value, .. }) if is_out(locals, *local) => {
                value
            }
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
    locals: &[HirLocal],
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
    locals: &[HirLocal],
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

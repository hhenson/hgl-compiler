//! GEN-39g: keep the edges of the coverage walk, including revisits.
//! Only a dispatch edge inside a strongly connected component needs a part.

use super::{Call, Cover, name_at, selector, signature_of};
use crate::call_inputs::{KeyedMapInput, fixed_map_splits, keyed_map_call};
use crate::hir::{Body, Callee, Expr, ExprKind, Node, Stmt, walk_block_nodes_if};
use crate::instance_set::{called_or_referenced, walk_nested_calls};
use crate::{DeclarationKind, InstanceKey, LocalKind, Program, Role};
use hgl_diagnostics::Location;
use petgraph::algo::kosaraju_scc;
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::EdgeRef;
use std::collections::{HashMap, HashSet};

/// A written call or function argument in a reachable body.
#[derive(Clone)]
pub(super) enum Site {
    /// GEN-39g.4: the caller specialization and expression to switch.
    Part(Box<InstanceKey>, Location),
    /// GEN-42: report at the supplied name if this edge is on a round.
    Other(Location),
}

/// One program entry's specialized calls and choices.
#[derive(Default)]
pub(super) struct Graph(DiGraph<Option<usize>, Option<Site>>);

impl Graph {
    /// The index a first visit would receive.
    pub(super) fn next(&self) -> NodeIndex {
        NodeIndex::new(self.0.node_count())
    }

    /// Keep every incoming edge even when the target was already expanded.
    pub(super) fn connect(&mut self, call: &mut Call, node: NodeIndex, fresh: bool) {
        if fresh {
            self.0.add_node(None);
        }
        if let Some(caller) = call.caller {
            self.0.add_edge(caller, node, call.site.take());
        }
    }

    /// Record the published choice table for this dispatch node.
    pub(super) fn table(&mut self, node: NodeIndex, index: usize) {
        self.0[node] = Some(index);
    }

    /// Save findings for the current pass over the program's struct types.
    pub(super) fn finish(self, cover: &mut Cover<'_>) {
        let mut component = vec![0; self.0.node_count()];
        for (index, group) in kosaraju_scc(&self.0).into_iter().enumerate() {
            for node in group {
                component[node.index()] = index;
            }
        }
        for edge in self.0.edge_references() {
            let Some(site) = edge.weight() else { continue };
            if component[edge.source().index()] != component[edge.target().index()] {
                continue;
            }
            let Some(table) = self.0[edge.target()] else {
                continue;
            };
            // GEN-39g.3–4: several entries can reach the same written call.
            match site {
                Site::Part(caller, at) => {
                    let sites = &mut cover.tables[table].table.rounds;
                    let key = ((**caller).clone(), *at);
                    if !sites.contains(&key) {
                        sites.push(key);
                    }
                }
                Site::Other(name) if !cover.recursive.contains(name) => {
                    cover.recursive.push(*name);
                }
                Site::Other(_) => {}
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    Other,
    Selector,
    Part,
}

impl Origin {
    fn child(self) -> Self {
        match self {
            Self::Other => Self::Other,
            Self::Selector | Self::Part => Self::Part,
        }
    }
}

// GEN-39g.1: the key need not come from the selector. Only the base matters.
fn origin(program: &Program, locals: &[Origin], expr: &Expr) -> Origin {
    match &expr.kind {
        ExprKind::Local(id) | ExprKind::Narrowed(id) | ExprKind::BoundChild(id) => locals[*id],
        ExprKind::Field { base, .. } | ExprKind::Index { base, .. } => {
            origin(program, locals, base).child()
        }
        ExprKind::NullRead { value, .. }
        | ExprKind::NullableValue(value)
        | ExprKind::ProvedStruct(value)
        | ExprKind::PresentChild(value) => origin(program, locals, value),
        ExprKind::Call {
            callee, arguments, ..
        } => {
            if let Some((m, i)) = callee.declaration()
                && Some(m) == program.core()
                && program.modules[m].declarations[i].name == "not_null"
                && let [arg] = arguments.as_slice()
            {
                return origin(program, locals, &arg.value);
            }
            Origin::Other
        }
        _ => Origin::Other,
    }
}

/// Start with only the enclosing candidate's or block's selector in scope.
pub(super) fn calls(
    program: &Program,
    caller: &InstanceKey,
    functions: &[(usize, Callee)],
    parameter_sites: &[Location],
    body: &Body,
    pending: &mut Vec<Call>,
) {
    let id = caller.declaration;
    let mut locals = vec![Origin::Other; body.locals.len()];
    let kind = program.modules[id.0].declarations[id.1].kind;
    let candidate = match kind {
        DeclarationKind::Dispatch => true,
        DeclarationKind::Implementation(Role::Temporal, Some(op)) => {
            let target = &program.modules[op.module].declarations[op.declaration];
            target.kind == DeclarationKind::Dispatch
        }
        _ => false,
    };
    if candidate
        && let Some((slot, _)) = signature_of(program, id).and_then(selector)
        && let Some(local) = locals.get_mut(slot)
    {
        *local = Origin::Selector;
    }
    let mut placed: HashSet<_> = parameter_sites.iter().copied().collect();
    // Pack expansion can introduce calls absent from the unplaced tree.
    // An anonymous argument retains its source site even after capture remapping.
    for (_, target) in functions {
        if let Callee::Anonymous(function) = target {
            placed.insert(function.at);
        }
    }
    scan(program, caller, &placed, body, locals, pending);
}

fn scan(
    program: &Program,
    caller: &InstanceKey,
    placed: &HashSet<Location>,
    body: &Body,
    mut locals: Vec<Origin>,
    pending: &mut Vec<Call>,
) {
    // CTRL-7: the walk sees the map before its anonymous argument.
    let mut children = HashMap::new();
    walk_block_nodes_if(&body.statements, None, &mut |node| {
        match node {
            Node::Statement(Stmt::Declare {
                local,
                value: Some(value),
            }) if matches!(
                body.locals[*local].kind,
                LocalKind::Let | LocalKind::Iteration
            ) =>
            {
                locals[*local] = origin(program, &locals, value);
            }
            Node::Statement(Stmt::For {
                names, sequence, ..
            }) => {
                if let Some(value) = names.last() {
                    locals[*value] = origin(program, &locals, sequence).child();
                }
            }
            Node::Expression(expr) => {
                if let ExprKind::ListComprehension {
                    names, sequence, ..
                } = &expr.kind
                    && let Some(value) = names.last()
                {
                    locals[*value] = origin(program, &locals, sequence).child();
                }
                if let Some(mut next) = Call::read(program, expr) {
                    // GEN-39g.2–3: a resolved invocation can close a round.
                    // Only the supplied dispatch name owns a diagnostic.
                    if !next.body && !placed.contains(&expr.at) {
                        let id = next.instance.declaration;
                        let part = if let ExprKind::Call { arguments, .. } = &expr.kind
                            && let Some((slot, _)) = signature_of(program, id).and_then(selector)
                        {
                            arguments.iter().any(|arg| {
                                arg.parameter == Some(slot)
                                    && origin(program, &locals, &arg.value) == Origin::Part
                            })
                        } else {
                            false
                        };
                        next.site = Some(if part {
                            Site::Part(Box::new(caller.clone()), expr.at)
                        } else {
                            let module = &program.modules[caller.declaration.0];
                            Site::Other(name_at(module, expr.at, id))
                        });
                    }
                    pending.push(next);
                }
                if let ExprKind::Call { arguments, .. } = &expr.kind
                    && let Some(Ok(map)) = keyed_map_call(program, expr)
                    && let Callee::Anonymous(function) = map.target
                    && let ExprKind::Call {
                        arguments: bound, ..
                    } = &map.callback.kind
                {
                    let mut inner = vec![Origin::Other; function.body.locals.len()];
                    for (arg, input) in bound.iter().zip(map.inputs) {
                        if let Some(slot) = arg.parameter
                            && let KeyedMapInput::Split(source) = input
                        {
                            let value = &arguments[source].value;
                            inner[slot] = origin(program, &locals, value).child();
                        }
                    }
                    children.insert(function.at, inner);
                }
                if let Some(splits) = fixed_map_splits(program, expr) {
                    let function = splits.function;
                    let mut inner = vec![Origin::Other; function.body.locals.len()];
                    for (slot, value) in splits.inputs {
                        inner[slot] = origin(program, &locals, value).child();
                    }
                    children.insert(function.at, inner);
                }
                if let Some(Callee::Anonymous(function)) = called_or_referenced(expr) {
                    // GEN-39g.2–3: the invocation reaches the closure's calls.
                    // The lexical walk alone knows its selector and owns its
                    // dispatch sites. Here we only need the outgoing edges.
                    if placed.contains(&expr.at) || placed.contains(&function.at) {
                        walk_nested_calls(&function.body.statements, &mut |value| {
                            pending.extend(Call::read(program, value));
                        });
                        return true;
                    }
                    let mut inner = children
                        .remove(&function.at)
                        .unwrap_or_else(|| vec![Origin::Other; function.body.locals.len()]);
                    let start = function.template.parameters.len();
                    for (offset, outer) in function.captures.iter().enumerate() {
                        inner[start + offset] = locals[*outer];
                    }
                    scan(program, caller, placed, &function.body, inner, pending);
                }
            }
            _ => {}
        }
        true
    });
}

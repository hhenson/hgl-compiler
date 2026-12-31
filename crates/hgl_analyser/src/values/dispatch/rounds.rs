//! GEN-39g: keep the edges of the coverage walk, including revisits.
//! Only a dispatch edge inside a strongly connected component needs a part.

use super::{Call, Cover, name_at, selector, signature_of};
use crate::call_inputs::{KeyedMapInput, fixed_map_inputs, keyed_map_call};
use crate::hir::{Body, Callee, Expr, ExprKind, Node, Stmt, walk_block_nodes_if};
use crate::instance_set::{InstanceInputs, called_or_referenced, walk_nested_calls};
use crate::{DeclarationKind, InstanceKey, LocalKind, Program, Role};
use hgl_diagnostics::Location;
use petgraph::algo::kosaraju_scc;
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::EdgeRef;
use std::collections::{HashMap, HashSet};

/// A written call or function argument in a reachable body.
#[derive(Clone)]
pub(super) struct Site {
    /// The caller specialization. A run's own call has none.
    caller: Option<Box<InstanceKey>>,
    /// The expression.
    at: Location,
    shows: Shows,
}

/// What a call shows of the enclosing selector.
#[derive(Clone)]
pub(super) enum Shows {
    /// GEN-39g.4: a part of it, so on a round the call is a switch.
    Part,
    /// GEN-42: none. Report at the supplied name if this edge is on a round.
    Other(Location),
    /// GEN-39g.2: the dispatch or the closure was supplied elsewhere, and its
    /// site there shows it.
    Given,
}

impl Site {
    pub(super) fn new(caller: Option<&InstanceKey>, at: Location, shows: Shows) -> Self {
        let caller = caller.cloned().map(Box::new);
        Self { caller, at, shows }
    }
}

/// One program entry's specialized calls and choices.
#[derive(Default)]
pub(super) struct Graph {
    edges: DiGraph<Option<usize>, Option<Site>>,
    /// The calls that the entry itself makes, which have no caller here.
    roots: Vec<(NodeIndex, Site)>,
}

fn add<T: PartialEq>(sites: &mut Vec<T>, site: T) {
    // GEN-39g.3–4: several entries can reach the same written call.
    if !sites.contains(&site) {
        sites.push(site);
    }
}

impl Graph {
    /// The index that a new node would receive.
    pub(super) fn next(&self) -> NodeIndex {
        NodeIndex::new(self.edges.node_count())
    }

    /// Keep every incoming edge even when the target was already expanded.
    /// Several visits can share a node, so only a new index adds one.
    pub(super) fn connect(&mut self, call: &mut Call, node: NodeIndex) {
        if node == self.next() {
            self.edges.add_node(None);
        }
        let site = call.site.take();
        if let Some(caller) = call.caller {
            self.edges.add_edge(caller, node, site);
        } else if let Some(site) = site {
            self.roots.push((node, site));
        }
    }

    /// Record the published choice table for this dispatch node.
    pub(super) fn table(&mut self, node: NodeIndex, index: usize) {
        self.edges[node] = Some(index);
    }

    /// Save findings for the current pass over the program's struct types.
    pub(super) fn finish(self, cover: &mut Cover<'_>) {
        let mut component = vec![0; self.edges.node_count()];
        // A group of one node is a round only where the node calls itself.
        let mut round = Vec::new();
        for (index, group) in kosaraju_scc(&self.edges).into_iter().enumerate() {
            round.push(group.len() > 1);
            for node in group {
                component[node.index()] = index;
            }
        }
        for edge in self.edges.edge_references() {
            if edge.source() == edge.target() {
                round[component[edge.source().index()]] = true;
            }
        }
        // GEN-39g.6: an implementation it can choose is on a round.
        let enters = |node: NodeIndex| {
            let mut chosen = self.edges.neighbors(node);
            chosen.any(|body| round[component[body.index()]])
        };
        for edge in self.edges.edge_references() {
            let Some(Site { caller, at, shows }) = edge.weight() else {
                continue;
            };
            let Some(table) = self.edges[edge.target()] else {
                continue;
            };
            let table = &mut cover.tables[table].table;
            if component[edge.source().index()] != component[edge.target().index()] {
                if enters(edge.target()) {
                    add(&mut table.entries, (caller.as_deref().cloned(), *at));
                }
                continue;
            }
            match (shows, caller) {
                (Shows::Other(name), _) => add(&mut cover.recursive, *name),
                (Shows::Part, Some(caller)) => add(&mut table.rounds, ((**caller).clone(), *at)),
                (Shows::Given, Some(caller)) => add(&mut table.given, ((**caller).clone(), *at)),
                (Shows::Part | Shows::Given, None) => {}
            }
        }
        for (node, site) in &self.roots {
            if let Some(table) = self.edges[*node]
                && enters(*node)
            {
                add(&mut cover.tables[table].table.entries, (None, site.at));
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
        | ExprKind::StructCast { value, .. } // EXPR-34.9 preserves the selected object.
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
    inputs: &InstanceInputs<'_>,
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
    let entries = inputs.pack_inputs.into_iter().flatten();
    let packed = entries.filter_map(|entry| entry.function.as_deref());
    let fixed = inputs.functions.iter().map(|(_, target)| target);
    for target in fixed.chain(packed) {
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
                    if placed.contains(&expr.at) {
                        next = next.given(Some(caller), expr.at);
                    } else if !next.body {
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
                        let shows = if part {
                            Shows::Part
                        } else {
                            let module = &program.modules[caller.declaration.0];
                            Shows::Other(name_at(module, expr.at, id))
                        };
                        next.site = Some(Site::new(Some(caller), expr.at, shows));
                    }
                    pending.push(next);
                }
                if let ExprKind::Call { arguments, .. } = &expr.kind {
                    // MAP-2, GEN-39g.1: only a split takes a further part.
                    let input_origin = |input| match input {
                        KeyedMapInput::Split(source) => {
                            origin(program, &locals, &arguments[source].value).child()
                        }
                        KeyedMapInput::Whole(source) => {
                            origin(program, &locals, &arguments[source].value)
                        }
                        KeyedMapInput::Configuration(_) | KeyedMapInput::Key => Origin::Other,
                    };
                    if let Some(Ok(map)) = keyed_map_call(program, expr)
                        && let Callee::Anonymous(function) = map.target
                        && let ExprKind::Call {
                            arguments: bound, ..
                        } = &map.callback.kind
                    {
                        let mut inner = vec![Origin::Other; function.body.locals.len()];
                        for (arg, input) in bound.iter().zip(map.inputs) {
                            if let Some(slot) = arg.parameter {
                                inner[slot] = input_origin(input);
                            }
                        }
                        children.insert(function.at, inner);
                    }
                    if let Some(map) = fixed_map_inputs(program, expr) {
                        let function = map.function;
                        let mut inner = vec![Origin::Other; function.body.locals.len()];
                        for (slot, input) in map.inputs {
                            inner[slot] = input_origin(input);
                        }
                        children.insert(function.at, inner);
                    }
                }
                if let Some(Callee::Anonymous(function)) = called_or_referenced(expr) {
                    // GEN-39g.2–3: the invocation reaches the closure's calls.
                    // The lexical walk alone knows its selector and owns the
                    // diagnostics. Lowering wires the calls here.
                    if placed.contains(&expr.at) || placed.contains(&function.at) {
                        walk_nested_calls(&function.body.statements, &mut |value| {
                            let call = Call::read(program, value);
                            pending.extend(call.map(|call| call.given(Some(caller), value.at)));
                        });
                        return true;
                    }
                    let mut inner = children.remove(&function.at).unwrap_or_else(|| {
                        // FN-7: a direct call binds its parameters in this scope.
                        let mut inner = vec![Origin::Other; function.body.locals.len()];
                        if let ExprKind::Call { arguments, .. } = &expr.kind {
                            for arg in arguments {
                                if let Some(slot) = arg.parameter {
                                    inner[slot] = origin(program, &locals, &arg.value);
                                }
                            }
                        }
                        inner
                    });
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

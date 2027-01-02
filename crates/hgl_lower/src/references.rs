//! Reference-designation flow across graph selection boundaries (CTRL-2,
//! TIME-10, FN-16; core's END-10).
//!
//! Part of lowering, between the analyser and the transpilers. When a graph
//! passes a captured connection into a runtime selection (`if` or `switch`),
//! a target that stamps the connection's value schema at the branch boundary
//! turns a `ref` result into a fresh endpoint unless the parent boundary
//! preserves its designation. [`preserved_inputs`] reports which captured
//! inputs of a [`Selection`] may flow to a `ref` input or a node's whole
//! designation follower, and which of those are also statically projected into
//! a child so the boundary can keep a value route beside the reference route.

use hgl_analyser::ConstInputs;
use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use hgl_analyser::hir::{
    AnonymousFunction, Argument, BinaryOperator, Body, Callee, Expr, ExprKind, Local, Stmt,
    TextCall, UnaryOperator, Value,
};
use hgl_analyser::{DeclarationKind, Detail, LocalKind, Phase, Program, Role, Signature, Type};
use hgl_diagnostics::Location;

use crate::calls::{KeyedMapInput, first_result_step, keyed_map_call};
use crate::choice::Choice;
use crate::each::{Each, Over};
use crate::instances::{Instance, Instances};
use crate::nodes::{Designated, designations, is_reference};
use crate::selection::{Branch, CapturedField, Form, Key, Output, Selection, Step};
use crate::statement::{Evaluate, Ordinary, Statement};
use crate::wire::{self, Call, MapSource, Operand, Wired, anonymous_signature};

pub mod follow;
pub(crate) mod passes;
use follow::{Designation, Path};
use passes::PassCount;

/// Reference and value routing plan for a runtime [`Selection`] (CTRL-2,
/// TIME-10, FN-16).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SwitchReferences {
    /// Captured inputs that may flow to a reference input (a `ref` parameter
    /// or a node's whole-parameter designation follower).
    pub preserved: BTreeSet<usize>,
    /// Subset of [`Self::preserved`] that also requires a value route inside
    /// the selection (child projection, fixed-list iteration, nullable
    /// widening, non-whole node designation follower, or an ordinary reader,
    /// CTRL-13), so the branch boundary must keep a value route beside the
    /// reference route.
    pub projected: BTreeSet<usize>,
    /// Demand for each branch, in selection order.
    pub branches: Vec<RouteDemands>,
}

/// Use of a connection that determines its route when a producer has only
/// one result port (CTRL-1, CTRL-13, EXPR-7, FN-16).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Demand {
    /// No constraint on the port beyond the ordinary connection type.
    #[default]
    Ordinary,
    /// Preserve the original designation for a reference reader.
    Reference,
    /// Keep the value port for a child projection, a nullable widening or an
    /// ordinary reader beside a reference one.
    Projected,
}

impl Demand {
    // EXPR-7: an input needed for projection must retain its structural port.
    fn from_uses(reference: bool, projected: bool) -> Self {
        match (reference, projected) {
            (_, true) => Self::Projected,
            (true, false) => Self::Reference,
            (false, false) => Self::Ordinary,
        }
    }
}

/// Combined uses of branch locals or call arguments. Wiring-time arms
/// share the enclosing branch's local IDs (CTRL-1, CTRL-4, CTRL-13, CTRL-14).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RouteDemands {
    references: BTreeSet<usize>,
    projected: BTreeSet<usize>,
    /// What an ordinary reader takes whole. Beside a reference reader it needs
    /// the value route, which has the ticks the designation does not (CTRL-13).
    observed: BTreeSet<usize>,
    /// The destination of a whole assignment can differ from the initial binding.
    writes: HashMap<(usize, Location), Demand>,
}

impl RouteDemands {
    /// Demand on the binding established by this wire (EXPR-3, CTRL-14).
    /// Declarations supply the initial binding. Each whole assignment has
    /// its own readers, even if its producer is another call on the same local.
    pub fn for_wire(&self, wire: &wire::Wire) -> Demand {
        let Some(Output::Var(local)) = wire.gives else {
            return Demand::Ordinary;
        };
        if let Some(at) = wire.assignment {
            return self.writes.get(&(local, at)).copied().unwrap_or_default();
        }
        self.get(local)
    }

    /// CTRL-13: with the value route for each binding that both an ordinary and
    /// a reference reader take.
    fn with_ordinary_readers(mut self) -> Self {
        let mixed = self.references.intersection(&self.observed);
        self.projected.extend(mixed);
        self
    }

    /// A projection needs its structural parent even if a sink also uses the
    /// connection. A separate designation can still feed that sink (EXPR-7).
    pub fn get(&self, index: usize) -> Demand {
        Demand::from_uses(
            self.references.contains(&index),
            self.projected.contains(&index),
        )
    }
}

impl SwitchReferences {
    /// True when `local` needs both a value slot and a reference slot at the
    /// selection boundary.
    pub fn needs_dual_route(&self, local: usize) -> bool {
        self.preserved.contains(&local) && self.projected.contains(&local)
    }
}

/// Captured inputs of `selection` that may flow to a reference input (a
/// `ref` parameter or a node's whole-parameter designation follower),
/// including through aliases, nested selections, `reduce`/`map` callbacks,
/// recursive graphs, generic instances, and forwarding graphs (CTRL-2,
/// TIME-10, FN-16).
///
/// Widening a `T` to `T?` (TYPE-14) stops backward reference demand at the
/// widening site so a plain `T` source continues to adapt through the target's
/// nullable-reference path. Child projections record a value route so
/// field/element paths continue to bind against the structural boundary.
pub fn preserved_inputs(
    program: &Program,
    instances: &Instances,
    body: &Body,
    selection: &Selection,
) -> SwitchReferences {
    let locals = &body.locals;
    let expanded = instances.expansions.borrow();
    let mut analysis = RefUseAnalysis::new(program, instances, &expanded);
    let mut plan = SwitchReferences::default();
    // ERR-7: a whole capture has no type of its own. Its `.value` does.
    let ty = |local: usize| {
        let value = |field: &&CapturedField| field.capture == local && !field.error;
        let field = selection.fields.iter().find(value);
        field.map_or(&locals[local].ty, |field| &field.ty)
    };
    for branch in &selection.branches {
        let uses = analysis.analyse_branch(body, branch, &selection.gives);
        for &local in &selection.captures.inputs {
            if uses.references.contains(&local) && can_wrap_ref(ty(local)) {
                plan.preserved.insert(local);
            }
        }
        plan.branches.push(uses);
    }
    // A projection and a reference use can occur in different branches, and so
    // can an ordinary and a reference one (CTRL-13).
    for branch in &mut plan.branches {
        let ordinary = plan.preserved.intersection(&branch.observed);
        branch.projected.extend(ordinary);
        plan.projected
            .extend(plan.preserved.intersection(&branch.projected).copied());
    }
    plan
}

/// Reference and value routes of the inputs that cross the boundary of a
/// child graph: a `capture`'s (ERR-7), a `map`'s (MAP-2) or an ordered
/// `reduce`'s (RED-5), indexed like the boundary's own inputs (TIME-10,
/// FN-16; core's END-10).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CaptureReferences {
    /// Inputs that may flow to a reference input inside the child's call.
    pub preserved: BTreeSet<usize>,
    /// Subset of [`Self::preserved`] that the call also projects, widens or
    /// gives to an ordinary reader, so the boundary keeps a value route beside
    /// the reference route.
    pub projected: BTreeSet<usize>,
    /// ERR-7, FN-16: the result of a `capture`'s call may carry a designation,
    /// which it gives to the boundary beside its value.
    pub returned: bool,
    /// ERR-8, FN-16: the inputs whose designation, or that of a part, is all
    /// that the result may carry. One gives a designation only where its
    /// argument is itself a reference. An ordinary argument has none to give.
    /// Empty where the call may make a designation of its own.
    pub passed: BTreeSet<usize>,
    /// Subset of the inputs on both routes of which the call returns only a
    /// part, or one through a selection. No form of it takes the routes apart,
    /// so the boundary gives it one port, and keeps the designation beside it.
    pub chosen: BTreeSet<usize>,
}

impl CaptureReferences {
    /// True when `input` crosses the boundary on both a value and a
    /// reference port.
    pub fn needs_dual_route(&self, input: usize) -> bool {
        self.preserved.contains(&input) && self.projected.contains(&input)
    }
}

/// ERR-7: "the callable receives the arguments of its own call". Which of
/// `capture`'s inputs its child call may give to a reference input (a `ref`
/// parameter or a node's whole-parameter designation follower), through
/// graphs, nested captures and selections, so the boundary keeps the
/// incoming designation and does not stamp a fresh endpoint (TIME-10,
/// FN-16). `body` is the graph whose statement holds the capture.
pub fn capture_references(
    program: &Program,
    instances: &Instances,
    body: &Body,
    capture: &wire::Capture,
) -> CaptureReferences {
    // FN-1: a configuration is a value, with no designation to keep.
    let inputs = capture.inputs.iter().map(|input| {
        (!matches!(input.source, wire::CaptureSource::Configuration(_))).then_some(&input.ty)
    });
    let returned = RefUseAnalysis::new(program, instances, &instances.expansions.borrow())
        .capture_designates(capture);
    let mut routes = child_references(program, instances, body, &capture.child, inputs);
    routes.returned = returned.is_some();
    let (made, returned) = returned.unwrap_or_default();
    if !made {
        routes.passed = returned.iter().map(|(index, _)| *index).collect();
    }
    // CTRL-13, EXPR-7, FN-16: an argument the call may return crosses on both
    // routes: its value has ticks that its designation does not, such as the
    // sample of a selection.
    for (index, whole) in returned {
        // A reference reader inside the call has settled its routes already.
        let fresh = routes.preserved.insert(index);
        if whole {
            routes.projected.insert(index);
        } else if fresh {
            routes.projected.insert(index);
            routes.chosen.insert(index);
        }
    }
    routes
}

/// MAP-2, FN-14, FN-16, TIME-10: the routes of the arguments a `map` gives
/// whole to each child and of the connections its callback captures,
/// indexed like [`wire::KeyedMap::inputs`]. A split entry is not among
/// them: [`map_split_references`] restores its designation in the child.
pub fn map_references(
    program: &Program,
    instances: &Instances,
    body: &Body,
    map: &wire::KeyedMap,
) -> CaptureReferences {
    let configured = &map.child.captures.configured;
    let inputs = map.inputs.iter().enumerate().map(|(position, input)| {
        (matches!(input.source, MapSource::Whole(_) | MapSource::Captured(_))
            && !configured.contains(&position))
        .then_some(&input.ty)
    });
    child_references(program, instances, body, &map.child, inputs)
}

/// RED-5, FN-14, FN-16, TIME-10: the routes of the connections the callback
/// of an ordered `reduce` captures, indexed like the callback's inputs: the
/// accumulator, the member, then [`wire::Reduction::captures`].
pub fn reduction_references(
    program: &Program,
    instances: &Instances,
    body: &Body,
    fold: &wire::Reduction,
) -> CaptureReferences {
    let connections = &fold.child.captures.inputs;
    let captures = fold
        .captures
        .iter()
        .enumerate()
        .map(|(index, capture)| connections.contains(&(index + 2)).then_some(&capture.ty));
    let inputs = [None, None].into_iter().chain(captures);
    child_references(program, instances, body, &fold.child, inputs)
}

/// The routes of the `inputs` of `child`, a graph a statement of `body`
/// gives its connections to. An input with no type here takes no route.
fn child_references<'t>(
    program: &Program,
    instances: &Instances,
    body: &Body,
    child: &crate::selection::Graph,
    inputs: impl Iterator<Item = Option<&'t Type>>,
) -> CaptureReferences {
    let expanded = instances.expansions.borrow();
    let mut analysis = RefUseAnalysis::new(program, instances, &expanded);
    let mut demand = DemandGraph::for_body(body);
    let inputs: Vec<_> = inputs.map(|ty| (ty, demand.fresh_node())).collect();
    let nodes: Vec<_> = inputs.iter().map(|(_, node)| Some(*node)).collect();
    let scope = demand.fresh_scope();
    analysis.collect_call(child, scope, &body.locals, &nodes, &mut demand);
    // CTRL-13: what the child gives on has an ordinary reader outside.
    demand.observe(DemandNode::Return);
    let refs = DemandGraph::solve_from(
        &DemandGraph::incoming(&demand.ref_edges),
        DemandNode::Reader,
    );
    let incoming = DemandGraph::incoming(&demand.value_edges);
    let values = DemandGraph::solve_from(&incoming, DemandNode::Reader);
    let observed = DemandGraph::solve_from(&incoming, DemandNode::Observer);
    let mut routes = CaptureReferences::default();
    for (index, (ty, node)) in inputs.into_iter().enumerate() {
        if !ty.is_some_and(can_wrap_ref) || !refs.contains(&node) {
            continue;
        }
        routes.preserved.insert(index);
        if values.contains(&node) || observed.contains(&node) {
            routes.projected.insert(index);
        }
    }
    routes
}

/// Routing decisions for arguments in one call (CTRL-2, TIME-10, FN-16).
#[derive(Default)]
pub struct CallReferences {
    /// Uses of each parameter, including downstream uses of the result.
    pub arguments: RouteDemands,
    /// Node parameters that receive both routes for child followers.
    pub split_params: BTreeSet<usize>,
    /// A parameter whose two routes can be carried through the call.
    pub unchanged: Option<UnchangedReturn>,
    /// Graph parameters the call may return with their designation, which
    /// its `*_refs_` form returns beside the value (EXPR-7, FN-16).
    pub forwarded: BTreeSet<usize>,
    /// Graph parameters given to a reference input and to an ordinary reader,
    /// with no projection and so no form that takes the routes apart. The one
    /// port given has the value's ticks and leads to the designation (CTRL-13).
    pub mixed: BTreeSet<usize>,
}

/// Use one callee summary for intrinsic uses, projections and demand from
/// the caller. A downstream reference use can select among returned inputs,
/// but cannot replace a value port projected inside the callee (EXPR-7).
pub fn call_references(
    program: &Program,
    instances: &Instances,
    call: &Call,
    demand: Demand,
) -> CallReferences {
    let mut summary = RefUseAnalysis::new(program, instances, &instances.expansions.borrow())
        .lowered_callee_summary(call);
    let unchanged = unchanged_return_param(program, instances, call, &summary);
    let mixed = summary
        .ref_params
        .intersection(&summary.observed_params)
        .copied()
        .filter(|param| !summary.projected_params.contains(param))
        .collect();
    // CTRL-1, CTRL-13, EXPR-7: a call may choose among several parameters.
    // Pass demand back along the same return edges as for a named local,
    // independently of whether the result aliases one fixed parameter.
    match demand {
        Demand::Reference => summary.ref_params.extend(summary.returned_ref_params),
        Demand::Projected => {
            // CTRL-2, EXPR-7, FN-16: a parameter the callee reads by reference
            // and returns, but not with its designation, reaches the result
            // only as a new endpoint, which the caller projects. It keeps the
            // reference route its own reader needs.
            let fresh: BTreeSet<usize> = summary
                .returned_value_params
                .iter()
                .copied()
                .filter(|param| {
                    summary.ref_params.contains(param)
                        && summary.returned_ref_params.contains(param)
                        && !summary.forwarded_params.contains(param)
                        && !summary.split_ref_params.contains(param)
                        && !summary.projected_params.contains(param)
                })
                .collect();
            summary
                .projected_params
                .extend(summary.returned_value_params.difference(&fresh).copied());
        }
        Demand::Ordinary => {}
    }
    CallReferences {
        arguments: RouteDemands {
            references: summary.ref_params,
            projected: summary.projected_params,
            ..RouteDemands::default()
        },
        forwarded: only_unchanged(
            unchanged_target(program, instances, call),
            &summary.split_ref_params,
            summary.forwarded_params,
        ),
        split_params: summary.split_ref_params,
        unchanged,
        mixed,
    }
}

/// FN-16: `forwarded` without the one parameter a graph returns unchanged
/// and does not split. A call passes that parameter's designation through
/// the ordinary form ([`UnchangedReturn`]), so no `*_refs_` form is needed.
fn only_unchanged(
    unchanged: Option<usize>,
    split: &BTreeSet<usize>,
    forwarded: BTreeSet<usize>,
) -> BTreeSet<usize> {
    match unchanged {
        Some(param) if !split.contains(&param) && forwarded.iter().eq(std::iter::once(&param)) => {
            BTreeSet::new()
        }
        _ => forwarded,
    }
}

/// MAP-2, FN-16, TIME-10: split dictionary slots whose callback reads the
/// entry's designation, including through a forwarding graph. Track the
/// child inputs separately from the enclosing graph's locals.
pub fn map_split_references(
    program: &Program,
    instances: &Instances,
    body: &Body,
    map: &wire::KeyedMap,
) -> BTreeSet<usize> {
    split_readers(program, instances, body, map, false)
}

/// MAP-7: direct parameter reads in a stop hook. Endpoint operations
/// store input slots separately from ordinary value expressions.
pub fn stop_inputs(signature: &Signature, statements: &[Stmt]) -> BTreeSet<usize> {
    let mut reads = BTreeSet::new();
    hgl_analyser::hir::walk_statements(statements, &mut |expr| match &expr.kind {
        // TIME-5: activity alone is always false here, independent of the split.
        ExprKind::Endpoint {
            operation: hgl_analyser::hir::EndpointOperation::IsActive,
            ..
        } => {}
        ExprKind::Endpoint {
            inputs: Some(inputs),
            ..
        } => reads.extend(inputs.iter().copied()),
        ExprKind::Endpoint { inputs: None, .. } => reads.extend(0..signature.parameters.len()),
        ExprKind::EndpointOf(local) => {
            reads.insert(*local);
        }
        _ => {
            reads.extend(expr.local_read());
            reads.extend(crate::nodes::captured_inputs(expr));
        }
    });
    reads.retain(|&local| signature.parameters.get(local).is_some_and(|p| !p.constant));
    reads
}

/// MAP-7, MAP-8: split arguments read directly in stop, through graph
/// parameters and aliases but never through a node's own publication.
pub fn map_stop_readers(
    program: &Program,
    instances: &Instances,
    body: &Body,
    map: &wire::KeyedMap,
) -> BTreeSet<usize> {
    split_readers(program, instances, body, map, true)
}

fn split_readers(
    program: &Program,
    instances: &Instances,
    body: &Body,
    map: &wire::KeyedMap,
    stopping: bool,
) -> BTreeSet<usize> {
    // MAP-7: positions need the original list in stop. Only dictionaries
    // use the separate route for split reference designations.
    if map.positional && !stopping {
        return BTreeSet::new();
    }
    let mut demand = DemandGraph::for_body(body);
    let inputs: Vec<_> = map
        .inputs
        .iter()
        .map(|input| matches!(input.source, MapSource::Split(_)).then(|| demand.fresh_node()))
        .collect();
    let scope = demand.fresh_scope();
    let expanded = instances.expansions.borrow();
    let mut analysis = RefUseAnalysis::new(program, instances, &expanded);
    analysis.split_entries = true;
    analysis.stopping = stopping;
    analysis.collect_call(&map.child, scope, &body.locals, &inputs, &mut demand);
    let refs = DemandGraph::solve_from(
        &DemandGraph::incoming(&demand.ref_edges),
        DemandNode::Reader,
    );
    inputs
        .into_iter()
        .enumerate()
        .filter_map(|(slot, node)| node.filter(|n| refs.contains(n)).map(|_| slot))
        .collect()
}

/// Runtime parameter indices of a node whose `ref` result designates a
/// non-whole child (`Position`, `Field`, `Element`, or `Key`) of a `ref`
/// parameter or whole-parameter follower (FN-16, TIME-10), so the node wiring
/// layer emits a separate `*_refs_` helper receiving the original `REF` port
/// for the node input and the value port for its follower(s).
///
/// `observed` has the lists whose designations the node observes
/// ([`observed_inputs`](crate::nodes::observed_inputs)), and `designates` what
/// its result can designate ([`Node::designates`](crate::nodes::Node::designates)).
pub fn node_split_ref_params(
    signature: &Signature,
    observed: &[usize],
    designates: &[Designation],
) -> BTreeSet<usize> {
    let designates = designates.iter().map(|designation| {
        let whole = matches!(designation.path, Path::Sample | Path::Whole);
        (designation.local, whole)
    });
    split_ref_params(signature, observed, designates)
}

/// [`node_split_ref_params`], where `designates` has the local of each designation and
/// whether it is of the whole input.
fn split_ref_params(
    signature: &Signature,
    observed: &[usize],
    designates: impl Iterator<Item = (usize, bool)>,
) -> BTreeSet<usize> {
    if !signature.reference {
        return BTreeSet::new();
    }
    // TIME-10: an observed list keeps its whole designation.
    let mut whole: BTreeSet<usize> = observed.iter().copied().collect();
    let mut child = BTreeSet::new();
    for (index, param) in signature.parameters.iter().enumerate() {
        if !param.constant && param.reference {
            whole.insert(index);
        }
    }
    for (local, is_whole) in designates {
        if local < signature.parameters.len() {
            if is_whole {
                whole.insert(local);
            } else {
                child.insert(local);
            }
        }
    }
    whole.intersection(&child).copied().collect()
}

/// Routes inside a declared graph, or an instance of one, for the
/// `*_refs_` form that takes a separate designation beside each parameter
/// in [`Self::split`] (ERR-7, FN-16, TIME-10, EXPR-7).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct GraphRoutes {
    /// Parameters the graph gives both to a reference input and to a
    /// projection, which a caller with both routes passes separately.
    pub split: BTreeSet<usize>,
    /// Parameters the graph may return with their designation, whose
    /// designations the `*_refs_` form takes and returns beside the value.
    pub forwarded: BTreeSet<usize>,
    /// Uses of the graph's locals, as a selection branch has them.
    pub uses: RouteDemands,
}

impl GraphRoutes {
    /// The parameters whose designations the `*_refs_` form takes, in
    /// parameter order; empty where the graph has no such form.
    pub fn designated(&self) -> BTreeSet<usize> {
        self.split.union(&self.forwarded).copied().collect()
    }
}

/// The [`GraphRoutes`] of the graph of `signature` and `body`, which has
/// expectations where `guarded` (FN-20). A caller's [`CallReferences`] of
/// the same graph names the same split and forwarded parameters.
pub fn graph_routes(
    program: &Program,
    instances: &Instances,
    signature: &Signature,
    body: &Body,
    guarded: bool,
) -> GraphRoutes {
    let expanded = instances.expansions.borrow();
    let mut analysis = RefUseAnalysis::new(program, instances, &expanded);
    let (summary, mut demand) = analysis.graph_summary(signature, body);
    // FN-20: a guarded graph returns no parameter unchanged to its caller.
    let unchanged = if guarded {
        None
    } else {
        UnchangedReturnAnalysis::new(program, instances).compute_body(signature, body)
    };
    let forwarded = only_unchanged(
        unchanged,
        &summary.split_ref_params,
        summary.forwarded_params,
    );
    if !forwarded.is_empty() {
        // EXPR-7, FN-16: the form returns the value and the designation, so
        // a local it returns keeps both routes, whatever else reads it.
        demand.seed_ref(DemandNode::Return);
        demand.seed_proj(DemandNode::Return);
    }
    GraphRoutes {
        forwarded,
        split: summary.split_ref_params,
        uses: demand.solve_uses().with_ordinary_readers(),
    }
}

/// CTRL-5: `expr` has a `return`.
fn expression_returns(expr: &Expr) -> bool {
    let mut found = false;
    expr.walk_nodes(&mut |node| {
        found |= matches!(
            node,
            hgl_analyser::hir::Node::Statement(Stmt::Return { .. })
        );
    });
    found
}

/// CTRL-2, CTRL-5: `expr` has a selection over a connection that may return,
/// so a `return` of `expr` is among its branches.
fn selection_returns(expr: &Expr) -> bool {
    use hgl_analyser::hir::Node;
    let mut found = false;
    expr.walk_nodes(&mut |node| {
        found |= match node {
            Node::Statement(stmt @ Stmt::Switch { selector, .. }) => {
                selector.is_connection() && crate::graphs::may_return(std::slice::from_ref(stmt))
            }
            Node::Expression(
                value @ Expr {
                    kind: ExprKind::If { condition, .. },
                    ..
                },
            ) => condition.is_connection() && expression_returns(value),
            _ => false,
        };
    });
    found
}

/// The positions of the parameters of `signature` that take connections.
fn runtime_params(signature: &Signature) -> impl Iterator<Item = usize> {
    let parameters = signature.parameters.iter().enumerate();
    parameters.filter_map(|(index, param)| (!param.constant).then_some(index))
}

/// EXPR-7, FN-16: a graph parameter both projected and given to a reference
/// input needs a value port and a separate designation.
fn graph_split(signature: &Signature, uses: &RouteDemands) -> BTreeSet<usize> {
    signature
        .parameters
        .iter()
        .enumerate()
        .filter(|(index, param)| {
            !param.constant
                && can_wrap_ref(&param.ty)
                && uses.references.contains(index)
                && uses.projected.contains(index)
        })
        .map(|(index, _)| index)
        .collect()
}

/// True where `ty` admits a reference designation (FN-16 forbids `ref` on
/// `signal` and rolling windows).
fn can_wrap_ref(ty: &Type) -> bool {
    !matches!(
        ty.omission_removed(),
        Type::Signal | Type::RollingWindow { .. }
    )
}

/// True where `ty` is a nullable type after removing omission markers.
fn is_nullable_type(ty: &Type) -> bool {
    matches!(ty.omission_removed(), Type::Nullable(_))
}

/// True where converting `from` to `to` widens `T` into `T?` (TYPE-14).
fn is_nullable_widening(from: &Type, to: &Type) -> bool {
    is_nullable_type(to) && !is_nullable_type(from)
}

/// A node in the backward demand graph from reference inputs, projections,
/// and optional `return` positions to locals and temporaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum DemandNode {
    /// The incoming or declared binding, before any assignment.
    Local(usize),
    /// A lowered temporary scoped by `(scope_id, temp_id)` so sibling
    /// branches and nested selections cannot collide on `Temp(0)`.
    Temp(usize, u32),
    /// A direct reference reader or projection, in its respective graph.
    Reader,
    /// An ordinary reader of the whole connection, by a value edge (CTRL-13).
    Observer,
    /// The enclosing graph's `return` position (used for `returned_params`).
    Return,
    /// A `ref` result made in the graph, whose designation is its own
    /// (FN-16). Only a source of edges.
    Origin,
}

/// CTRL-5/6: a returning or failing path contributes no bindings to a
/// join. A continuing path with no writes still supplies its initial ones.
#[derive(Clone, Default)]
struct Bindings {
    writes: HashMap<usize, DemandNode>,
    stopped: bool,
    /// CTRL-5: on this path a selection over a connection may have
    /// returned, so the rest of the body is among its branches.
    selected: bool,
}

impl Bindings {
    fn stopped() -> Self {
        Self {
            stopped: true,
            ..Self::default()
        }
    }

    fn read(&self, local: usize) -> DemandNode {
        self.writes
            .get(&local)
            .copied()
            .unwrap_or(DemandNode::Local(local))
    }
}

/// Backward demand graph carrying reference demand, projection demand, and
/// return-forwarding edges in a single pass.
#[derive(Default)]
struct DemandGraph<'body> {
    next_scope: usize,
    /// EXPR-3: the write reaching the next read of each variable.
    bindings: Bindings,
    /// EXPR-16: an immutable bound can be declared outside the selection.
    /// Collect ordinary initializers lazily, only for bounds that need them.
    body: Option<&'body Body>,
    /// OnceCell shares one lookup table across all bounds in this graph.
    known: OnceCell<Vec<(usize, Rc<Expr>)>>,
    /// Expanded passes can write one source site with different inputs.
    writes: Vec<((usize, Location), DemandNode)>,
    /// Edges `(src, dst)` along which reference demand flows backward.
    ref_edges: Vec<(DemandNode, DemandNode)>,
    /// Edges `(src, dst)` along which projection and return demand flow backward.
    value_edges: Vec<(DemandNode, DemandNode)>,
    /// Whether each scoped temporary holds a nullable type (for `Wired::View`).
    temp_nullable: HashMap<(usize, u32), bool>,
    /// CTRL-2, FN-16: follow only the designations a return forwards. A
    /// selection over a connection returns a new endpoint, and a call
    /// returns what its `*_refs_` form forwards.
    forwarding: bool,
    /// ERR-7, FN-16: follow every designation a return may carry, whichever
    /// way: also that of a part, of a selection and of a capture's `.value`,
    /// for which no `*_refs_` form has a separate port.
    designating: bool,
    /// ERR-7: the scope of a capture's child being visited, and the node its
    /// `return` gives, which is no return of the graph around.
    captured_return: Option<(usize, DemandNode)>,
}

impl<'body> DemandGraph<'body> {
    fn for_body(body: &'body Body) -> Self {
        Self {
            body: Some(body),
            ..Self::default()
        }
    }

    fn with_known_locals<T>(&self, read: impl Fn(&[(usize, Rc<Expr>)]) -> Option<T>) -> Option<T> {
        use hgl_analyser::hir::{Node, walk_statement_nodes};
        // Most bounds and keys are literals. Retry with the enclosing immutable
        // declarations only if the bounded reader needs more context.
        read(&[]).or_else(|| {
            let body = self.body?;
            let known = self.known.get_or_init(|| {
                let mut values = Vec::new();
                walk_statement_nodes(&body.statements, &mut |node| {
                    if let Node::Statement(Stmt::Declare {
                        local,
                        value: Some(value),
                    }) = node
                        && matches!(
                            body.locals[*local].kind,
                            LocalKind::Let | LocalKind::Iteration
                        )
                        && !value.is_connection()
                    {
                        values.push((*local, Rc::new(value.clone())));
                    }
                });
                values
            });
            read(known)
        })
    }

    fn fresh_scope(&mut self) -> usize {
        let id = self.next_scope;
        self.next_scope += 1;
        id
    }

    fn fresh_node(&mut self) -> DemandNode {
        let scope = self.fresh_scope();
        DemandNode::Temp(scope, u32::MAX)
    }

    fn seed_ref(&mut self, node: DemandNode) {
        self.ref_edge(node, DemandNode::Reader);
    }

    fn seed_proj(&mut self, node: DemandNode) {
        self.value_edge(node, DemandNode::Reader);
    }

    /// CTRL-13: an ordinary reader takes the ticks of `node`, samples included.
    fn observe(&mut self, node: DemandNode) {
        self.value_edge(node, DemandNode::Observer);
    }

    fn ref_edge(&mut self, src: DemandNode, dst: DemandNode) {
        if src != dst {
            self.ref_edges.push((src, dst));
        }
    }

    fn value_edge(&mut self, src: DemandNode, dst: DemandNode) {
        if src != dst {
            self.value_edges.push((src, dst));
        }
    }

    /// Add an edge for both reference and value (projection/return) demand.
    fn both_edge(&mut self, src: DemandNode, dst: DemandNode) {
        self.ref_edge(src, dst);
        self.value_edge(src, dst);
    }

    fn read(&self, local: usize) -> DemandNode {
        self.bindings.read(local)
    }

    /// Allocate the target before visiting the RHS, but install it only
    /// afterwards so that x = f(x) reads the previous x (EXPR-3).
    fn write(&mut self, local: usize, at: Location) -> DemandNode {
        // CTRL-15, EXPR-3, FN-16: each expanded assignment has a distinct
        // reaching value, even when its source location repeats.
        let node = self.fresh_node();
        if !self.forwarding {
            self.writes.push(((local, at), node));
        }
        node
    }

    /// CTRL-2, CTRL-5, CTRL-14: after a selection over a connection, what
    /// follows is among its branches where it may return, and each variable
    /// it assigns is bound to its output, a new endpoint.
    fn selected(&mut self, returns: bool, assigned: impl IntoIterator<Item = usize>) {
        self.bindings.selected |= returns;
        for local in assigned {
            let output = self.fresh_node();
            self.bindings.writes.insert(local, output);
        }
    }

    /// CTRL-4, CTRL-14: a later read can see any continuing arm's last
    /// binding. An arm without a write contributes its incoming binding.
    fn merged(&mut self, paths: impl IntoIterator<Item = Bindings>) -> Bindings {
        let mut paths: Vec<_> = paths.into_iter().filter(|path| !path.stopped).collect();
        if paths.len() <= 1 {
            return paths.pop().unwrap_or_else(Bindings::stopped);
        }
        let locals: BTreeSet<_> = paths
            .iter()
            .flat_map(|path| path.writes.keys().copied())
            .collect();
        // CTRL-1, CTRL-5: a continuing path that bypasses the selection
        // still returns its own connections.
        let mut result = Bindings {
            selected: paths.iter().all(|path| path.selected),
            ..Bindings::default()
        };
        for local in locals {
            let sources: BTreeSet<_> = paths.iter().map(|path| path.read(local)).collect();
            let merged = if sources.len() == 1 {
                *sources.first().expect("one reaching write")
            } else {
                let node = self.fresh_node();
                for source in sources {
                    self.both_edge(source, node);
                }
                node
            };
            result.writes.insert(local, merged);
        }
        result
    }

    /// CTRL-15: only an outer binding assigned by the loop can carry a
    /// value between passes. Each header joins entry and back edge.
    fn loop_headers(&mut self, rebound: &[usize]) -> Vec<(usize, DemandNode)> {
        rebound
            .iter()
            .map(|&local| {
                let header = self.fresh_node();
                self.both_edge(self.read(local), header);
                self.bindings.writes.insert(local, header);
                (local, header)
            })
            .collect()
    }

    fn back_edges(&mut self, headers: &[(usize, DemandNode)]) {
        for &(local, header) in headers {
            self.both_edge(self.read(local), header);
        }
    }

    /// CTRL-15, EXPR-16/17: only unknown counts can both skip the
    /// body and take its back edge an arbitrary number of times.
    fn passes(
        &mut self,
        count: Option<PassCount>,
        rebound: &[usize],
        visit: impl FnOnce(&mut Self),
    ) {
        if self.bindings.stopped {
            return;
        }
        match count {
            Some(n) if n == PassCount::exact(0) => {}
            Some(n) if n == PassCount::exact(1) || rebound.is_empty() => visit(self),
            Some(n) => self.bounded_passes(n, rebound, visit),
            None => {
                let headers = self.loop_headers(rebound);
                let exit = self.bindings.clone();
                visit(self);
                if !self.bindings.stopped {
                    self.back_edges(&headers);
                }
                self.bindings = exit;
            }
        }
    }

    /// Solve for all reads together, retaining the identity of each write.
    fn solve_uses(&self) -> RouteDemands {
        let refs = Self::solve_from(&Self::incoming(&self.ref_edges), DemandNode::Reader);
        let values = Self::incoming(&self.value_edges);
        let projected = Self::solve_from(&values, DemandNode::Reader);
        let observed = Self::solve_from(&values, DemandNode::Observer);
        let locals = |nodes: &BTreeSet<DemandNode>| {
            nodes
                .iter()
                .filter_map(|node| match *node {
                    DemandNode::Local(local) => Some(local),
                    _ => None,
                })
                .collect()
        };
        // EXPR-7: only combine demands for the wire lookup after solving
        // the edges, so a later read never reaches an overwritten input.
        let mut writes = HashMap::new();
        for &(site, node) in &self.writes {
            let usage = writes.entry(site).or_insert(Demand::Ordinary);
            // CTRL-13: an ordinary reader beside a reference one takes the value.
            let mixed = refs.contains(&node) && observed.contains(&node);
            *usage = Demand::from_uses(
                *usage == Demand::Reference || refs.contains(&node),
                *usage == Demand::Projected || projected.contains(&node) || mixed,
            );
        }
        RouteDemands {
            references: locals(&refs),
            projected: locals(&projected),
            observed: locals(&observed),
            writes,
        }
    }

    /// Propagate return demand backward along non-widening reference edges
    /// and return locals flowing directly to `return` (TYPE-14).
    fn solve_return_ref(&self) -> BTreeSet<usize> {
        Self::solve_from(&Self::incoming(&self.ref_edges), DemandNode::Return)
            .into_iter()
            .filter_map(|node| match node {
                DemandNode::Local(local) => Some(local),
                _ => None,
            })
            .collect()
    }

    /// Propagate return demand backward along value edges and return locals
    /// flowing to `return` (for propagating projection/value-route demand).
    fn solve_return_value(&self) -> BTreeSet<usize> {
        Self::solve_from(&Self::incoming(&self.value_edges), DemandNode::Return)
            .into_iter()
            .filter_map(|node| match node {
                DemandNode::Local(local) => Some(local),
                _ => None,
            })
            .collect()
    }

    fn incoming(edges: &[(DemandNode, DemandNode)]) -> HashMap<DemandNode, Vec<DemandNode>> {
        let mut incoming: HashMap<_, Vec<_>> = HashMap::new();
        for &(src, dst) in edges {
            incoming.entry(dst).or_default().push(src);
        }
        incoming
    }

    /// Reverse adjacency lets each node be visited once per solve.
    fn solve_from(
        incoming: &HashMap<DemandNode, Vec<DemandNode>>,
        root: DemandNode,
    ) -> BTreeSet<DemandNode> {
        let mut reached = BTreeSet::from([root]);
        let mut work = vec![root];
        while let Some(node) = work.pop() {
            if let Some(sources) = incoming.get(&node) {
                for &src in sources {
                    if reached.insert(src) {
                        work.push(src);
                    }
                }
            }
        }
        reached
    }
}

/// Summary of how a temporal callable uses its runtime parameters (FN-16).
#[derive(Default, Clone, PartialEq, Eq)]
struct CalleeRefSummary {
    /// Parameter indices that may flow to a reference input (either a `ref`
    /// parameter or a node's whole-parameter designation follower).
    ref_params: BTreeSet<usize>,
    /// Parameter indices that require a value route inside the callee (child
    /// projection, fixed-list iteration, nullable widening, or non-whole node
    /// designation follower).
    projected_params: BTreeSet<usize>,
    /// Parameter indices that an ordinary reader takes whole: a node's own
    /// ordinary input, or a graph's parameter given to one (CTRL-13).
    observed_params: BTreeSet<usize>,
    /// Graph parameter indices that may be returned directly along
    /// non-widening reference paths (TYPE-14).
    returned_ref_params: BTreeSet<usize>,
    /// Graph parameter indices that may be returned along value paths (used
    /// to propagate projection/value-route demand).
    returned_value_params: BTreeSet<usize>,
    /// Node parameter indices that need both the original `REF` input and a
    /// separate value port for non-whole designation followers (FN-16, TIME-10).
    split_ref_params: BTreeSet<usize>,
    /// Graph parameter indices its `*_refs_` form returns with their
    /// designation (see [`GraphRoutes::forwarded`]).
    forwarded_params: BTreeSet<usize>,
    /// Graph parameter indices whose designation the result may carry, also
    /// through the `.value` of a `capture` (ERR-7, FN-16).
    designated_params: BTreeSet<usize>,
    /// The result may carry the designation of a `ref` result: the
    /// callable's own, or one made inside it (FN-16).
    designates: bool,
}

impl CalleeRefSummary {
    /// ERR-7, FN-16: the result may carry a designation, which a boundary
    /// around the call passes on beside the value.
    fn returns_designation(&self) -> bool {
        self.designates || !self.designated_params.is_empty()
    }

    /// Monotone join so fixed-point iteration over recursive graphs always
    /// converges.
    fn join_with(&mut self, other: &Self) -> bool {
        let before = (
            self.ref_params.len(),
            self.projected_params.len(),
            self.observed_params.len(),
            self.returned_ref_params.len(),
            self.returned_value_params.len(),
            self.split_ref_params.len(),
            self.forwarded_params.len(),
            self.designated_params.len(),
            self.designates,
        );
        self.ref_params.extend(other.ref_params.iter().copied());
        self.projected_params
            .extend(other.projected_params.iter().copied());
        self.observed_params
            .extend(other.observed_params.iter().copied());
        self.returned_ref_params
            .extend(other.returned_ref_params.iter().copied());
        self.returned_value_params
            .extend(other.returned_value_params.iter().copied());
        self.split_ref_params
            .extend(other.split_ref_params.iter().copied());
        self.forwarded_params
            .extend(other.forwarded_params.iter().copied());
        self.designated_params
            .extend(other.designated_params.iter().copied());
        self.designates |= other.designates;
        before
            != (
                self.ref_params.len(),
                self.projected_params.len(),
                self.observed_params.len(),
                self.returned_ref_params.len(),
                self.returned_value_params.len(),
                self.split_ref_params.len(),
                self.forwarded_params.len(),
                self.designated_params.len(),
                self.designates,
            )
    }
}

/// The use a `map`'s callback makes of one written argument (MAP-2, MAP-9).
#[derive(Clone, Copy)]
struct MappedArgument {
    /// It may flow to a reference input.
    reference: bool,
    /// It needs a value route.
    projected: bool,
    /// An ordinary reader takes it whole.
    observed: bool,
}

/// MAP-2: whether the argument at `index` of `call`, a map, is a set that it
/// splits, whose members the map's own dictionary holds for its children.
fn splits_set(call: &Expr, index: usize) -> bool {
    let ExprKind::Call { arguments, .. } = &call.kind else {
        return false;
    };
    wire::split_set(&arguments[index].value.ty).is_some()
}

/// Key identifying a callable whose [`CalleeRefSummary`] is memoized.
#[derive(Clone, Copy, Hash, PartialEq, Eq, PartialOrd, Ord)]
enum CalleeKey {
    Declared(usize, usize),
    /// Keyed by the borrowed `Instance` address for this pass only.
    Instance(usize),
    /// Keyed by the borrowed `AnonymousFunction` address for this pass only.
    /// The analysis borrows the function for its own lifetime, so no other
    /// function takes the address while the memo holds it.
    Anonymous(usize),
}

/// The steps of one statement or child while their operands are taken. As a
/// target prints them, a producer is visited where its one reader reaches it
/// and not before (EXPR-2): it can rebind a local that an earlier operand of
/// that reader has read.
struct Taking<'a, 's> {
    steps: &'a [Step],
    /// For each step, whether it was visited.
    taken: Vec<bool>,
    /// The scope of the temps.
    scope: usize,
    /// The nodes of the inputs its parent gives a child.
    inputs: &'s [Option<DemandNode>],
}

impl<'a, 's> Taking<'a, 's> {
    fn new(steps: &'a [Step], scope: usize, inputs: &'s [Option<DemandNode>]) -> Self {
        Self {
            steps,
            taken: vec![false; steps.len()],
            scope,
            inputs,
        }
    }
}

/// Computes [`CalleeRefSummary`] values across modules, instances, and
/// recursive call cycles via monotone fixed-point iteration.
struct RefUseAnalysis<'a> {
    program: &'a Program,
    instances: &'a Instances,
    // CTRL-5: share the bodies expanded for selection lowering.
    expanded: &'a crate::body::Expansions,
    // MAP-2: a split can restore its original endpoint inside the child.
    // A projection of that endpoint does not preclude a reference reader.
    split_entries: bool,
    // MAP-7: seed the same forwarding edges only at direct stop reads.
    stopping: bool,
    memo: HashMap<CalleeKey, CalleeRefSummary>,
    stable: BTreeSet<CalleeKey>,
    active: BTreeSet<CalleeKey>,
    iteration_done: BTreeSet<CalleeKey>,
    cycle_read: bool,
    changed: bool,
}

impl<'a> RefUseAnalysis<'a> {
    fn new(
        program: &'a Program,
        instances: &'a Instances,
        expanded: &'a crate::body::Expansions,
    ) -> Self {
        Self {
            program,
            instances,
            expanded,
            split_entries: false,
            stopping: false,
            memo: HashMap::new(),
            stable: BTreeSet::new(),
            active: BTreeSet::new(),
            iteration_done: BTreeSet::new(),
            cycle_read: false,
            changed: false,
        }
    }

    /// FN-16: projections need a value route at a switch boundary. In a
    /// map child the restored designation also supplies that value.
    fn needs_reference(&self, summary: &CalleeRefSummary, param: usize) -> bool {
        summary.ref_params.contains(&param)
            && (self.split_entries
                || !summary.projected_params.contains(&param)
                || summary.split_ref_params.contains(&param))
    }

    /// MAP-2, EXPR-7, TIME-10: a reference reader of a structural child
    /// needs the original split parent. An atomic value has no child
    /// endpoint (TYPE-9), and a value-only read has no reference target.
    fn split_parent_reference(
        &self,
        parent: &Type,
        target: Option<DemandNode>,
    ) -> Option<DemandNode> {
        target.filter(|_| {
            self.split_entries && crate::types::read_with_children(self.program, parent)
        })
    }

    /// MAP-2, FN-16: how the callback of a `map` uses the arguments written
    /// for its own parameters, which the call itself holds in a pack
    /// (MAP-9). A whole argument is used as the callback's parameter is. A
    /// nested map needs the original dictionary of a split if a reference
    /// reader observes which entry the split selects.
    fn mapped_arguments(&mut self, expr: &'a Expr) -> HashMap<usize, MappedArgument> {
        let Some(Ok(map)) = keyed_map_call(self.program, expr) else {
            return HashMap::new();
        };
        let ExprKind::Call {
            arguments,
            lifted: false,
            ..
        } = &map.callback.kind
        else {
            return HashMap::new();
        };
        // The bound call holds a copy of the callback, which is dropped here.
        let (summary, instance, signature) = self.hir_callee_summary(map.target, arguments);
        let mut uses = HashMap::new();
        for (source, arg) in map.inputs.iter().zip(arguments) {
            let Some(param) = instance.map_or_else(|| arg.parameter, |item| item.parameter(arg))
            else {
                continue;
            };
            match source {
                KeyedMapInput::Split(index)
                    if self.split_entries && !map.positional && !splits_set(expr, *index) =>
                {
                    let reference = summary.ref_params.contains(&param);
                    uses.insert(
                        *index,
                        MappedArgument {
                            reference,
                            projected: false,
                            observed: false,
                        },
                    );
                }
                KeyedMapInput::Whole(index) => {
                    // TYPE-14: widening needs the plain value at its source.
                    let widens = arg.value.widened
                        || signature
                            .and_then(|sig| sig.parameters.get(param))
                            .is_some_and(|p| is_nullable_widening(&arg.value.ty, &p.ty));
                    uses.insert(
                        *index,
                        MappedArgument {
                            reference: !widens && self.needs_reference(&summary, param),
                            projected: widens || summary.projected_params.contains(&param),
                            observed: summary.observed_params.contains(&param),
                        },
                    );
                }
                _ => {}
            }
        }
        uses
    }

    fn analyse_branch(
        &mut self,
        body: &Body,
        branch: &'a Branch,
        gives: &[Output],
    ) -> RouteDemands {
        let locals = &body.locals;
        let mut demand = DemandGraph::for_body(body);
        let mut last = self.collect_statements(&branch.body.body, locals, &mut demand);
        // What takes the sources is outside the branch: an ordinary reader, of
        // the selection's result (CTRL-13). A variable may only keep its binding.
        for (index, source) in branch.sources.iter().enumerate() {
            let node = self.operand_node(source, &mut last, locals, &mut demand);
            if let Some(node) = node
                && !matches!(gives.get(index), Some(Output::Var(_)))
            {
                demand.observe(node);
            }
        }
        demand.observe(DemandNode::Return);
        demand.solve_uses().with_ordinary_readers()
    }

    fn lowered_callee_summary(&mut self, call: &'a Call) -> CalleeRefSummary {
        match &call.callee {
            Callee::Anonymous(function) => {
                if function.template.value {
                    CalleeRefSummary::default()
                } else {
                    self.anonymous_summary(function)
                }
            }
            _ => match (call.instance, call.callee.declaration()) {
                (Some(index), _) => match self.instances.at(index) {
                    Some(instance) => self.instance_summary(instance),
                    None => CalleeRefSummary::default(),
                },
                (None, Some((module, declaration))) => self.declared_summary(module, declaration),
                (None, None) => CalleeRefSummary::default(),
            },
        }
    }

    fn hir_callee_summary(
        &mut self,
        callee: &'a Callee,
        arguments: &[Argument],
    ) -> (
        CalleeRefSummary,
        Option<&'a Instance>,
        Option<&'a Signature>,
    ) {
        match callee {
            Callee::Anonymous(function) => {
                let summary = if function.template.value {
                    CalleeRefSummary::default()
                } else {
                    self.anonymous_summary(function)
                };
                (summary, None, None)
            }
            _ => {
                let Some((module, declaration)) = callee.declaration() else {
                    return (CalleeRefSummary::default(), None, None);
                };
                if self.instances.instanced_call(self.program, callee)
                    && let Some(instance) =
                        self.instances.find_call(self.program, callee, arguments)
                {
                    return (
                        self.instance_summary(instance),
                        Some(instance),
                        Some(&instance.signature),
                    );
                }
                let sig = match self.program.modules[module].details.get(declaration) {
                    Some(Detail::Callable(signature)) => Some(signature),
                    _ => None,
                };
                (self.declared_summary(module, declaration), None, sig)
            }
        }
    }

    fn declared_summary(&mut self, module: usize, declaration: usize) -> CalleeRefSummary {
        let key = CalleeKey::Declared(module, declaration);
        let decl_module = &self.program.modules[module];
        let is_temporal = matches!(
            decl_module.declarations[declaration].kind,
            DeclarationKind::Function(Role::Temporal)
                | DeclarationKind::Implementation(Role::Temporal, _)
                | DeclarationKind::NativeCandidate(Role::Temporal, _)
        );
        let Some(Detail::Callable(signature)) = decl_module.details.get(declaration) else {
            return CalleeRefSummary::default();
        };
        if !is_temporal {
            // A service or an adaptor takes what it is sent as it ticks.
            return CalleeRefSummary {
                observed_params: runtime_params(signature).collect(),
                ..CalleeRefSummary::default()
            };
        }
        let phase = decl_module.phases.get(declaration).copied().flatten();
        let body = decl_module.bodies.get(declaration).and_then(Option::as_ref);
        self.summary_for(key, signature, phase, body)
    }

    fn instance_summary(&mut self, instance: &'a Instance) -> CalleeRefSummary {
        let key = CalleeKey::Instance(std::ptr::from_ref(instance) as usize);
        let (module, declaration) = instance.key().declaration;
        let phase = self.program.modules[module]
            .phases
            .get(declaration)
            .copied()
            .flatten();
        self.summary_for(key, &instance.signature, phase, Some(&instance.body))
    }

    fn anonymous_summary(&mut self, function: &'a AnonymousFunction) -> CalleeRefSummary {
        let key = CalleeKey::Anonymous(std::ptr::from_ref(function) as usize);
        let signature = anonymous_signature(function);
        self.summary_for(key, &signature, Some(Phase::Graph), Some(&function.body))
    }

    /// Computes and memoizes `key`'s summary, solving recursive cycles to a
    /// monotone fixed point so demand flows around every call edge.
    fn summary_for(
        &mut self,
        key: CalleeKey,
        signature: &Signature,
        phase: Option<Phase>,
        body: Option<&'a Body>,
    ) -> CalleeRefSummary {
        if self.stable.contains(&key) {
            return self.memo.get(&key).cloned().unwrap_or_default();
        }
        if self.active.contains(&key) {
            self.cycle_read = true;
            return self.memo.get(&key).cloned().unwrap_or_default();
        }
        if self.iteration_done.contains(&key) {
            return self.memo.get(&key).cloned().unwrap_or_default();
        }
        let is_root = self.active.is_empty();
        if !is_root {
            self.active.insert(key);
            let next = self.compute_callable(signature, phase, body);
            self.active.remove(&key);
            let entry = self.memo.entry(key).or_default();
            if entry.join_with(&next) {
                self.changed = true;
            }
            let joined = entry.clone();
            self.iteration_done.insert(key);
            return joined;
        }
        loop {
            self.changed = false;
            self.cycle_read = false;
            self.iteration_done.clear();
            self.active.insert(key);
            let next = self.compute_callable(signature, phase, body);
            self.active.remove(&key);
            let entry = self.memo.entry(key).or_default();
            if entry.join_with(&next) {
                self.changed = true;
            }
            let joined = entry.clone();
            if !self.cycle_read || !self.changed {
                self.stable.insert(key);
                for done in std::mem::take(&mut self.iteration_done) {
                    self.stable.insert(done);
                }
                return joined;
            }
        }
    }

    /// CTRL-1, CTRL-5, CTRL-13, FN-16: the parameters a graph may return
    /// with their designation, through any of its returns, so that its
    /// `*_refs_` form takes and returns both routes. With them, the
    /// designations that the result may carry in any way (ERR-7).
    fn graph_forwarded(
        &mut self,
        signature: &Signature,
        body: &'a Body,
        summary: &mut CalleeRefSummary,
    ) {
        if !signature.result.as_ref().is_some_and(can_wrap_ref) {
            return;
        }
        let mut demand = DemandGraph::for_body(body);
        demand.forwarding = true;
        self.collect_hir_stmts(
            &body.statements,
            &body.locals,
            signature.result.as_ref(),
            true,
            &mut demand,
        );
        let returned = demand.solve_return_ref();
        let mut demand = DemandGraph::for_body(body);
        demand.designating = true;
        self.collect_hir_stmts(
            &body.statements,
            &body.locals,
            signature.result.as_ref(),
            true,
            &mut demand,
        );
        let incoming = DemandGraph::incoming(&demand.ref_edges);
        let designated = DemandGraph::solve_from(&incoming, DemandNode::Return);
        summary.designates = designated.contains(&DemandNode::Origin);
        for (index, param) in signature.parameters.iter().enumerate() {
            if param.constant || !can_wrap_ref(&param.ty) {
                continue;
            }
            if returned.contains(&index) {
                summary.forwarded_params.insert(index);
            }
            if designated.contains(&DemandNode::Local(index)) {
                summary.designated_params.insert(index);
            }
        }
    }

    /// ERR-7, FN-16: whether the call that `capture` covers may give a
    /// designation, so that `.value` passes it on
    /// ([`CaptureReferences::returned`]). Gives the inputs it may be that of,
    /// or of a part of, each with whether the call forwards it whole.
    /// With them, whether the call may also make a designation of its own.
    fn capture_designates(
        &mut self,
        capture: &'a wire::Capture,
    ) -> Option<(bool, Vec<(usize, bool)>)> {
        let [Output::Returned(ty)] = capture.child.gives.as_slice() else {
            return None;
        };
        let (_, last) = capture.child.call();
        let Wired::Call { call, .. } = &last.what else {
            return None;
        };
        let summary = self.lowered_callee_summary(call);
        if !call.publishes.is_empty() || !can_wrap_ref(ty) || !summary.returns_designation() {
            return None;
        }
        let mut arguments = Vec::new();
        for input in &call.inputs {
            if summary.designated_params.contains(&input.parameter)
                && let Ok(Operand::Input { index, .. }) = &input.from
            {
                let whole = summary.forwarded_params.contains(&input.parameter);
                arguments.push((*index, whole));
            }
        }
        Some((summary.designates, arguments))
    }

    /// [`Self::capture_designates`] of the call of a capture as it is written.
    fn call_designates(&mut self, call: &'a Expr) -> bool {
        let ExprKind::Call {
            callee,
            arguments,
            lifted: false,
            ..
        } = &call.kind
        else {
            return false;
        };
        // GEN-6d, ERR-7: the capture returns the conversion's own output.
        if first_result_step(self.program, call).is_some() {
            return false;
        }
        let (summary, _, _) = self.hir_callee_summary(callee, arguments);
        can_wrap_ref(&call.ty) && summary.returns_designation()
    }

    /// CTRL-5, CTRL-14, CTRL-15, FN-16: use the same expanded passes for
    /// wire demand, returned inputs and forwarding. The wires name fresh
    /// locals, including the held inputs of a fitted pack (EXPR-7, FN-19).
    fn graph_summary(
        &mut self,
        signature: &Signature,
        body: &'a Body,
    ) -> (CalleeRefSummary, DemandGraph<'a>) {
        let body = self.expanded.get(body);
        let mut summary = CalleeRefSummary::default();
        let mut demand = DemandGraph::for_body(body);
        self.collect_hir_stmts(
            &body.statements,
            &body.locals,
            signature.result.as_ref(),
            true,
            &mut demand,
        );
        let uses = demand.solve_uses();
        let returned_ref_locals = demand.solve_return_ref();
        let returned_val_locals = demand.solve_return_value();
        for (index, param) in signature.parameters.iter().enumerate() {
            if param.constant {
                continue;
            }
            if can_wrap_ref(&param.ty) {
                if uses.references.contains(&index) {
                    summary.ref_params.insert(index);
                }
                if returned_ref_locals.contains(&index) {
                    summary.returned_ref_params.insert(index);
                }
                if returned_val_locals.contains(&index) {
                    summary.returned_value_params.insert(index);
                }
            }
            if uses.projected.contains(&index) {
                summary.projected_params.insert(index);
            }
            if uses.observed.contains(&index) {
                summary.observed_params.insert(index);
            }
        }
        summary.split_ref_params = graph_split(signature, &uses);
        self.graph_forwarded(signature, body, &mut summary);
        (summary, demand)
    }

    fn compute_callable(
        &mut self,
        signature: &Signature,
        phase: Option<Phase>,
        body: Option<&'a Body>,
    ) -> CalleeRefSummary {
        if phase == Some(Phase::Graph) {
            return body.map_or_else(CalleeRefSummary::default, |body| {
                self.graph_summary(signature, body).0
            });
        }
        if self.stopping {
            let mut summary = CalleeRefSummary::default();
            if phase == Some(Phase::Node)
                && let Some(body) = body
            {
                for statement in &body.statements {
                    if let Stmt::Hook {
                        hook: hgl_analyser::hir::Hook::Stop,
                        body,
                        ..
                    } = statement
                    {
                        summary.ref_params.extend(stop_inputs(signature, body));
                    }
                }
            }
            return summary;
        }
        // FN-16: a `ref` result is a designation, whatever it is made of.
        let mut summary = CalleeRefSummary {
            designates: signature.reference,
            ..CalleeRefSummary::default()
        };
        for (index, param) in signature.parameters.iter().enumerate() {
            if !param.constant && param.reference {
                summary.ref_params.insert(index);
            }
        }
        // TIME-10: a node takes each observed list's designation as a
        // reference input too.
        let observed = match body {
            Some(body) if phase == Some(Phase::Node) => {
                crate::nodes::observed_inputs(signature, body)
            }
            _ => Vec::new(),
        };
        summary.ref_params.extend(&observed);
        if signature.reference
            && let Some(body) = body
        {
            // A node whose `ref` result follows an ordinary parameter whole
            // binds that parameter to an internal reference follower input;
            // non-whole followers (`Position`, `Field`, `Element`, `Key`) read
            // the structural value route instead (FN-16).
            let found = designations(&body.locals, Some(signature), &body.statements);
            for &(local, ref how, _) in &found {
                if local < signature.parameters.len() {
                    if *how == Designated::Whole {
                        if !is_reference(&body.locals, Some(signature), local) {
                            summary.ref_params.insert(local);
                        }
                    } else {
                        summary.projected_params.insert(local);
                        // MAP-2, FN-16: every child designation follows
                        // the original split input, including a tuple path.
                        if self.split_entries {
                            summary.ref_params.insert(local);
                        }
                    }
                }
            }
            if phase == Some(Phase::Node) {
                let designates = found
                    .iter()
                    .map(|(local, how, _)| (*local, *how == Designated::Whole));
                let split = split_ref_params(signature, &observed, designates);
                summary.split_ref_params.extend(split);
            }
        }
        // CTRL-13: every other input of a node is read as it ticks.
        summary.observed_params = runtime_params(signature)
            .filter(|index| {
                !summary.ref_params.contains(index) && !summary.projected_params.contains(index)
            })
            .collect();
        summary
    }

    /// Visits the steps of `run` that give no temp, each with the producers
    /// it takes. What a temp gives to a reader after them is visited there.
    fn collect_steps(
        &mut self,
        run: &mut Taking<'a, '_>,
        locals: &[Local],
        demand: &mut DemandGraph,
    ) {
        for (slot, step) in run.steps.iter().enumerate() {
            if step.temp().is_none() {
                self.collect_step(slot, run, locals, demand);
            }
        }
    }

    /// The step at `slot`, once. A path that has stopped reaches it no more
    /// (CTRL-5).
    fn collect_step(
        &mut self,
        slot: usize,
        run: &mut Taking<'a, '_>,
        locals: &[Local],
        demand: &mut DemandGraph,
    ) {
        if demand.bindings.stopped || std::mem::replace(&mut run.taken[slot], true) {
            return;
        }
        let scope = run.scope;
        match &run.steps[slot] {
            Step::Wire(wire) => self.collect_wire(wire, run, locals, demand),
            Step::Selection(selection) => {
                self.read_node(&selection.key, run, locals, demand);
                let targets: Vec<Option<DemandNode>> = selection
                    .gives
                    .iter()
                    .map(|output| match output {
                        // Variable outputs are joined after the alternatives.
                        Output::Var(_) => None,
                        _ => output_target(output, scope),
                    })
                    .collect();
                let entry = demand.bindings.clone();
                let mut paths = Vec::new();
                for branch in &selection.branches {
                    demand.bindings.clone_from(&entry);
                    let mut last = self.collect_statements(&branch.body.body, locals, demand);
                    for (source, &target) in branch.sources.iter().zip(&targets) {
                        let from = self.operand_node(source, &mut last, locals, demand);
                        if let (Some(from), Some(to)) = (from, target) {
                            demand.both_edge(from, to);
                        }
                    }
                    if !matches!(branch.key, crate::selection::Key::Unmatched) {
                        paths.push(std::mem::take(&mut demand.bindings));
                    }
                }
                demand.bindings = demand.merged(paths);
            }
            Step::Each(each) => self.collect_each(each, run, locals, demand),
            Step::KeyedMap(map) => {
                let mapped = self.mapped_nodes(map, run, locals, demand);
                let child_scope = demand.fresh_scope();
                self.collect_call(&map.child, child_scope, locals, &mapped, demand);
            }
            Step::Reduction(fold) => {
                // EXPR-2: as written, and the captures after them.
                let mut written = vec![&fold.list];
                written.extend(&fold.seed);
                written.sort_by_key(|parent| parent.position);
                for parent in written {
                    self.read_result(&parent.binding.from, run, locals, demand);
                }
                let mut mapped = vec![None, None];
                for capture in &fold.captures {
                    mapped.push(self.result_node(&capture.from, run, locals, demand));
                }
                let child_scope = demand.fresh_scope();
                self.collect_call(&fold.child, child_scope, locals, &mapped, demand);
            }
            Step::Choice(choice) => self.collect_choice(choice, scope, locals, demand),
            Step::Block(block) => {
                let last = self.collect_statements(&block.body, locals, demand);
                let from = (block.from.as_ref(), last);
                self.give(block.gives.as_ref(), from, scope, locals, demand);
            }
            Step::Evaluate(Evaluate { statement, .. }) => {
                self.collect_hir_stmt(statement, locals, None, false, demand);
            }
            // CTRL-5: nothing after it on this path reads a binding.
            Step::Leave => demand.bindings = Bindings::stopped(),
            Step::Reserve(_) | Step::Refused { .. } => {}
        }
    }

    /// EXPR-2, MAP-9: the arguments of a map in written order, its keys and
    /// its join among them, and then what its callback captures. Gives the
    /// node of each callback slot, `None` for one with no route.
    fn mapped_nodes(
        &mut self,
        map: &'a wire::KeyedMap,
        run: &mut Taking<'a, '_>,
        locals: &[Local],
        demand: &mut DemandGraph,
    ) -> Vec<Option<DemandNode>> {
        let mut mapped = vec![None; map.inputs.len()];
        let mut written = Vec::new();
        let mut captured = Vec::new();
        for (slot, input) in map.inputs.iter().enumerate() {
            match &input.source {
                // A nested split needs its parent's original collection
                // to preserve the selected element's designation.
                MapSource::Split(parent) => {
                    // MAP-2: a split set has no entries to designate.
                    let routed =
                        self.split_entries && !map.positional && input.source.split_set().is_none();
                    written.push((parent, routed.then_some(slot)));
                }
                MapSource::Whole(parent) => written.push((parent, Some(slot))),
                MapSource::Configured(parent) => written.push((parent, None)),
                MapSource::Captured(from) => captured.push((slot, from)),
                MapSource::Key => {}
            }
        }
        written.extend(
            map.keys
                .iter()
                .chain(&map.join)
                .map(|parent| (parent, None)),
        );
        written.sort_by_key(|(parent, _)| parent.position);
        for (parent, slot) in written {
            let node = self.result_node(&parent.binding.from, run, locals, demand);
            if let Some(slot) = slot {
                mapped[slot] = node;
            } else if let Some(node) = node {
                demand.observe(node);
            }
        }
        for (slot, from) in captured {
            mapped[slot] = self.result_node(from, run, locals, demand);
        }
        mapped
    }

    /// CTRL-1, CTRL-6, CTRL-11: one arm is composed, and what follows reads
    /// the bindings of any that reaches its end. An arm shares the graph's
    /// locals, and takes none of a child's inputs.
    fn collect_choice(
        &mut self,
        choice: &'a Choice,
        scope: usize,
        locals: &[Local],
        demand: &mut DemandGraph,
    ) {
        let on = &choice.on.value;
        let (yes, no) = match choice.form {
            Form::If => self.condition(on, locals, None, false, demand),
            Form::Switch => {
                self.collect_hir_expr(on, None, None, locals, None, false, demand);
                let entry = std::mem::take(&mut demand.bindings);
                (entry.clone(), entry)
            }
        };
        let mut paths = Vec::new();
        for arm in &choice.arms {
            // CTRL-6: an unmatched selector fails, and binds nothing later.
            if matches!(arm.key, Key::Unmatched) {
                continue;
            }
            let entry = match arm.key {
                Key::Condition(true) => &yes,
                _ => &no,
            };
            demand.bindings.clone_from(entry);
            let last = self.collect_statements(&arm.body, locals, demand);
            let from = (arm.gives.as_ref(), last);
            self.give(choice.gives.as_ref(), from, scope, locals, demand);
            paths.push(std::mem::take(&mut demand.bindings));
        }
        if choice.form == Form::If && choice.arms.len() == 1 {
            paths.push(no);
        }
        demand.bindings = demand.merged(paths);
    }

    /// The statements of a branch, a pass, an arm or a block, which take
    /// none of the inputs of a child around them. Each has temps of its own:
    /// gives the run of the last one, in which what they give is taken.
    fn collect_statements(
        &mut self,
        body: &'a [Statement],
        locals: &[Local],
        demand: &mut DemandGraph,
    ) -> Taking<'a, 'static> {
        let mut last = Taking::new(&[], demand.fresh_scope(), &[]);
        for statement in body {
            last = Taking::new(&statement.steps, demand.fresh_scope(), &[]);
            self.collect_steps(&mut last, locals, demand);
            // CTRL-5: nothing after a `return` on this path reads a binding.
            if let Some(Step::Wire(wire)) = statement.steps.last()
                && matches!(wire.gives, Some(Output::Returned(_)))
            {
                demand.bindings = Bindings::stopped();
            }
        }
        last
    }

    /// The one call of the child of a map, a reduction or a capture, given
    /// `inputs`.
    fn collect_call(
        &mut self,
        child: &'a crate::selection::Graph,
        scope: usize,
        locals: &[Local],
        inputs: &[Option<DemandNode>],
        demand: &mut DemandGraph,
    ) {
        for statement in &child.body {
            let mut run = Taking::new(&statement.steps, scope, inputs);
            self.collect_steps(&mut run, locals, demand);
        }
    }

    /// CTRL-1, CTRL-13, FN-16, TIME-10: a use of what a choice or a block
    /// gives is a use of what each arm gives, by either route.
    fn give(
        &mut self,
        gives: Option<&Output>,
        (from, mut last): (Option<&'a Operand>, Taking<'a, '_>),
        scope: usize,
        locals: &[Local],
        demand: &mut DemandGraph,
    ) {
        let from = from.and_then(|from| self.operand_node(from, &mut last, locals, demand));
        let Some(gives) = gives else { return };
        if let Output::Value { name, ty } = gives {
            demand
                .temp_nullable
                .insert((scope, name.0), is_nullable_type(ty));
        }
        if let (Some(from), Some(to)) = (from, output_target(gives, scope)) {
            demand.both_edge(from, to);
        }
    }

    fn range_count(&self, lower: &Expr, upper: &Expr, demand: &DemandGraph) -> Option<PassCount> {
        passes::range_count(lower, upper, &|bound| self.known_bound(bound, demand))
    }

    fn known_bound(&self, bound: &Expr, demand: &DemandGraph) -> Option<i64> {
        demand.with_known_locals(|locals| self.program.range_bound(bound, locals))
    }

    fn pass_count(&self, sequence: &Expr, demand: &DemandGraph) -> Option<PassCount> {
        passes::pass_count(sequence, &|bound| self.known_bound(bound, demand), &|key| {
            demand.with_known_locals(|locals| self.program.collection_key(key, locals))
        })
    }

    fn collect_each(
        &mut self,
        each: &'a Each,
        run: &mut Taking<'a, '_>,
        locals: &[Local],
        demand: &mut DemandGraph,
    ) {
        match &each.over {
            Over::While(condition) => {
                // CTRL-15: the true exit enters the body, the false exit
                // leaves the loop. Only a continuing body feeds another test.
                let headers = demand.loop_headers(&each.rebound);
                let (enter, exit) = self.condition(&condition.value, locals, None, false, demand);
                demand.bindings = enter;
                self.collect_statements(&each.pass, locals, demand);
                if !demand.bindings.stopped {
                    demand.back_edges(&headers);
                }
                demand.bindings = exit;
                return;
            }
            Over::Values(Ordinary { value: list, .. }) => {
                let proj = demand.fresh_node();
                demand.seed_proj(proj);
                self.collect_hir_expr(list, None, Some(proj), locals, None, false, demand);
            }
            // CTRL-15: an iteration over a fixed list takes its children from
            // the structural port, so it requires the value route.
            Over::Positions { list: Ok(op), .. } | Over::Children { list: Ok(op), .. } => {
                if let Some(node) = self.operand_node(op, run, locals, demand) {
                    demand.seed_proj(node);
                }
            }
            Over::Positions { list: Err(_), .. } | Over::Children { list: Err(_), .. } => {}
            Over::Range { lower, upper } => {
                for bound in [lower, upper] {
                    self.collect_hir_expr(&bound.value, None, None, locals, None, false, demand);
                }
            }
        }
        let count = match &each.over {
            Over::Range { lower, upper } => self.range_count(&lower.value, &upper.value, demand),
            Over::Positions { count, .. } => Some(PassCount::exact(*count)),
            Over::Children { count, .. } => u64::try_from(*count).ok().map(PassCount::exact),
            Over::Values(list) => self.pass_count(&list.value, demand),
            Over::While(_) => None,
        };
        demand.passes(count, &each.rebound, |demand| {
            let mut last = self.collect_statements(&each.pass, locals, demand);
            if let Some(entry) = &each.entry {
                self.read_node(&entry.from, &mut last, locals, demand);
            }
        });
    }

    fn collect_wire(
        &mut self,
        wire: &'a wire::Wire,
        run: &mut Taking<'a, '_>,
        locals: &[Local],
        demand: &mut DemandGraph,
    ) {
        let scope = run.scope;
        if let Some(Output::Value { name, ty }) = &wire.gives {
            demand
                .temp_nullable
                .insert((scope, name.0), is_nullable_type(ty));
        }
        let write = match (&wire.gives, wire.assignment) {
            (Some(Output::Var(local)), Some(at)) => Some((*local, demand.write(*local, at))),
            _ => None,
        };
        let given = match (&wire.gives, demand.captured_return) {
            // ERR-7: the child of a capture returns to its boundary.
            (Some(Output::Returned(_)), Some((child, node))) if child == scope => Some(node),
            (Some(out), _) => output_target(out, scope),
            (None, _) => None,
        };
        let target = write.map(|(_, node)| node).or(given);
        match &wire.what {
            Wired::Call { call, .. } => {
                let summary = self.lowered_callee_summary(call);
                for (_, input) in call.evaluation_order() {
                    let Ok(op) = &input.from else {
                        continue;
                    };
                    let node = self.operand_node(op, run, locals, demand);
                    if let Some(node) = node {
                        if self.needs_reference(&summary, input.parameter) {
                            demand.seed_ref(node);
                        }
                        if summary.projected_params.contains(&input.parameter) {
                            demand.seed_proj(node);
                        }
                        if summary.observed_params.contains(&input.parameter) {
                            demand.observe(node);
                        }
                        if let Some(dst) = target {
                            if summary.returned_ref_params.contains(&input.parameter) {
                                demand.ref_edge(node, dst);
                            }
                            if summary.returned_value_params.contains(&input.parameter) {
                                demand.value_edge(node, dst);
                            }
                        }
                    }
                }
            }
            // MESH-2: a member has a connection of its own with the key's value,
            // and the asker one with the member's result.
            Wired::Ask { ask } => {
                for input in ask.evaluation_order() {
                    if let Some(node) = self.result_node(&input.from, run, locals, demand) {
                        demand.seed_proj(node);
                    }
                }
            }
            Wired::Alias { of: Ok(op), .. } => {
                let node = self.operand_node(op, run, locals, demand);
                if let (Some(dst), Some(src)) = (target, node) {
                    demand.both_edge(src, dst);
                }
            }
            Wired::Struct { of, operation, .. } => {
                if let Some(src) = self.result_node(of, run, locals, demand) {
                    if *operation == crate::wire::StructOp::Proved {
                        if let Some(dst) = target {
                            demand.both_edge(src, dst);
                        }
                    } else {
                        demand.seed_proj(src);
                    }
                }
            }
            Wired::View { of: Ok(op), ty, .. } => {
                let node = self.operand_node(op, run, locals, demand);
                // TYPE-14, TYPE-3: widening to nullable or to a parent atomic
                // struct stops reference demand and needs the value route.
                let widens = (is_nullable_type(ty) && !operand_nullable(op, scope, locals, demand))
                    || matches!(ty.omission_removed(), Type::Atomic(_));
                if let Some(src) = node {
                    if widens {
                        demand.seed_proj(src);
                    } else if let Some(dst) = target {
                        if can_wrap_ref(ty) {
                            demand.ref_edge(src, dst);
                        }
                        demand.value_edge(src, dst);
                    }
                }
            }
            // TYPE-10: the growing list takes each position of the fixed one.
            Wired::Unsized { of: Ok(op), .. } => {
                if let Some(src) = self.operand_node(op, run, locals, demand) {
                    demand.seed_proj(src);
                }
            }
            Wired::Capture { capture, .. } => {
                // ERR-8, EXPR-2: the option is evaluated before the inputs.
                if let Some(restart) = &capture.restart {
                    self.read_node(restart, run, locals, demand);
                }
                let mut mapped = Vec::with_capacity(capture.inputs.len());
                for input in &capture.inputs {
                    mapped.push(self.result_node(&input.from, run, locals, demand));
                }
                let child_scope = demand.fresh_scope();
                let returned = demand.fresh_node();
                // FN-16: a reader of `.value` may use the designation the call
                // returns. A projection of it is made outside the boundary.
                if let Some(dst) = target.filter(|_| self.capture_designates(capture).is_some()) {
                    demand.ref_edge(returned, dst);
                }
                let around = demand.captured_return.replace((child_scope, returned));
                self.collect_call(&capture.child, child_scope, locals, &mapped, demand);
                demand.captured_return = around;
            }
            Wired::Lifted { lifted, .. } => {
                for (_, input) in lifted.call.evaluation_order() {
                    self.read_result(&input.from, run, locals, demand);
                }
            }
            // ERR-12, TIME-9: demand on the V of a nullable is demand on it.
            Wired::Child { of, by, .. } if matches!(**by, wire::Selector::Payload { .. }) => {
                if let Ok(op) = of
                    && let Some(node) = self.operand_node(op, run, locals, demand)
                {
                    match target {
                        Some(dst) => demand.both_edge(node, dst),
                        None => demand.observe(node),
                    }
                }
            }
            Wired::Child { parent, of, by } => {
                if let Ok(op) = of
                    && let Some(node) = self.operand_node(op, run, locals, demand)
                {
                    demand.seed_proj(node);
                    if let Some(dst) = self.split_parent_reference(parent, target) {
                        demand.ref_edge(node, dst);
                    }
                }
                match by.as_ref() {
                    wire::Selector::At { index, .. } => {
                        self.collect_hir_expr(
                            &index.value,
                            None,
                            None,
                            locals,
                            None,
                            false,
                            demand,
                        );
                    }
                    wire::Selector::Followed { key, .. } | wire::Selector::Entry { key, .. } => {
                        self.read_result(key, run, locals, demand);
                    }
                    wire::Selector::Member { .. } | wire::Selector::Payload { .. } => {}
                }
            }
            Wired::Read { of, other, reads } => {
                if let Ok(op) = of
                    && let Some(node) = self.operand_node(op, run, locals, demand)
                {
                    // ERR-12: follow demand through a projection of the
                    // present payload.
                    if let ([read], Some(dst)) = (reads.as_slice(), target)
                        && read.kind == wire::ReadKind::Present
                    {
                        demand.both_edge(node, dst);
                    } else {
                        demand.observe(node);
                    }
                }
                if let Some(op) = other {
                    self.read_result(op, run, locals, demand);
                }
            }
            // ERR-7: `.value` is the call's output, and `.error` has no
            // designation of the call's.
            Wired::Captured { capture, error } => {
                let node = self.operand_node(capture, run, locals, demand);
                if !*error && let (Some(src), Some(dst)) = (node, target) {
                    demand.both_edge(src, dst);
                }
            }
            Wired::Constant { value, .. } => {
                self.operand_node(value, run, locals, demand);
            }
            Wired::Made { parts, .. } => match &**parts {
                wire::Parts::Entries(entries) => {
                    for entry in entries {
                        self.read_result(entry, run, locals, demand);
                    }
                }
                wire::Parts::Members(members) => {
                    for member in members {
                        self.read_result(&member.from, run, locals, demand);
                    }
                }
                wire::Parts::Keyed(entries) => {
                    for (key, entry) in entries {
                        self.read_node(key, run, locals, demand);
                        self.read_result(entry, run, locals, demand);
                    }
                }
                wire::Parts::Compound { part, .. } => {
                    self.read_result(part, run, locals, demand);
                }
                // EXPR-15, GEN-21e.2: the parts beside the replaced one are
                // children of the connection that the part's value leaves.
                wire::Parts::Replaced { place, part } => {
                    for position in place.iter().flat_map(wire::Replacement::positions) {
                        if let wire::Position::Indexed { key, .. } = position {
                            self.read_result(key, run, locals, demand);
                        }
                        if let wire::Position::At(index) = position {
                            let index = &index.value;
                            self.collect_hir_expr(index, None, None, locals, None, false, demand);
                        }
                    }
                    self.read_result(part, run, locals, demand);
                    if let Ok(replacement) = place
                        && let Some(node) =
                            self.operand_node(&replacement.root, run, locals, demand)
                    {
                        demand.seed_proj(node);
                    }
                }
            },
            Wired::Alias { of: Err(_), .. }
            | Wired::View { of: Err(_), .. }
            | Wired::Unsized { of: Err(_), .. }
            | Wired::Silent { .. } => {}
        }
        if let Some((local, node)) = write {
            demand.bindings.writes.insert(local, node);
        }
    }

    /// The node of an operand its reader has reached (EXPR-2). Its producer
    /// is visited now, so a local taken before it was read with the bindings
    /// it had there.
    fn operand_node(
        &mut self,
        operand: &'a Operand,
        run: &mut Taking<'a, '_>,
        locals: &[Local],
        demand: &mut DemandGraph,
    ) -> Option<DemandNode> {
        // CTRL-5: an earlier operand may have left the graph on every path.
        if demand.bindings.stopped {
            return None;
        }
        match operand {
            Operand::Local { local, .. } => Some(demand.read(*local)),
            Operand::Temp { name, .. } => {
                self.collect_step(name.0 as usize, run, locals, demand);
                Some(DemandNode::Temp(run.scope, name.0))
            }
            Operand::Input { index, .. } => run.inputs.get(*index).copied().flatten(),
            Operand::Value { value, .. } => {
                self.collect_hir_expr(&value.value, None, None, locals, None, false, demand);
                None
            }
            Operand::Default { .. } | Operand::Null { .. } => None,
        }
    }

    fn result_node(
        &mut self,
        from: &'a Result<Operand, wire::Unwritten>,
        run: &mut Taking<'a, '_>,
        locals: &[Local],
        demand: &mut DemandGraph,
    ) -> Option<DemandNode> {
        self.operand_node(from.as_ref().ok()?, run, locals, demand)
    }

    /// [`Self::operand_node`] of an operand that an ordinary reader takes
    /// whole (CTRL-13).
    fn read_node(
        &mut self,
        operand: &'a Operand,
        run: &mut Taking<'a, '_>,
        locals: &[Local],
        demand: &mut DemandGraph,
    ) {
        if let Some(node) = self.operand_node(operand, run, locals, demand) {
            demand.observe(node);
        }
    }

    /// [`Self::read_node`] of what lowering gives.
    fn read_result(
        &mut self,
        from: &'a Result<Operand, wire::Unwritten>,
        run: &mut Taking<'a, '_>,
        locals: &[Local],
        demand: &mut DemandGraph,
    ) {
        if let Ok(operand) = from {
            self.read_node(operand, run, locals, demand);
        }
    }

    fn collect_hir_stmts(
        &mut self,
        stmts: &'a [Stmt],
        locals: &[Local],
        result_type: Option<&Type>,
        track_return: bool,
        demand: &mut DemandGraph,
    ) {
        for stmt in stmts {
            if demand.bindings.stopped {
                break;
            }
            // CTRL-5: what follows a selection over a connection that may
            // return is among its branches.
            let track_return = track_return && !demand.bindings.selected;
            self.collect_hir_stmt(stmt, locals, result_type, track_return, demand);
        }
    }

    fn collect_hir_stmt(
        &mut self,
        stmt: &'a Stmt,
        locals: &[Local],
        result_type: Option<&Type>,
        track_return: bool,
        demand: &mut DemandGraph,
    ) {
        match stmt {
            Stmt::Declare {
                local,
                value: Some(value),
            }
            | Stmt::Assign { local, value, .. } => {
                let target = match stmt {
                    Stmt::Assign { at, .. } => demand.write(*local, *at),
                    _ => DemandNode::Local(*local),
                };
                let widens = value.widened
                    || locals
                        .get(*local)
                        .is_some_and(|declared| is_nullable_widening(&value.ty, &declared.ty));
                let (reference, projection) = if widens {
                    // TYPE-14: widening needs the plain value at its source.
                    let val = demand.fresh_node();
                    demand.seed_proj(val);
                    (None, Some(val))
                } else {
                    (Some(target), Some(target))
                };
                self.collect_hir_expr(
                    value,
                    reference,
                    projection,
                    locals,
                    result_type,
                    track_return,
                    demand,
                );
                // EXPR-3, CTRL-14: this binding reaches only subsequent reads.
                if matches!(stmt, Stmt::Assign { .. }) {
                    demand.bindings.writes.insert(*local, target);
                } else {
                    demand.bindings.writes.remove(local);
                }
            }
            Stmt::Expr(value) | Stmt::Output { value, .. } | Stmt::ChannelStatus { value, .. } => {
                self.collect_hir_expr(value, None, None, locals, result_type, track_return, demand);
            }
            Stmt::Bind(bind) => {
                for value in bind.values() {
                    self.collect_hir_expr(value, None, None, locals, result_type, false, demand);
                }
            }
            Stmt::Return {
                value: Some(value), ..
            } => {
                let widens = value.widened
                    || result_type.is_some_and(|to| is_nullable_widening(&value.ty, to));
                if widens {
                    // TYPE-14: a widened return does not forward a reference
                    // designation and requires the value route at the source.
                    let val = demand.fresh_node();
                    demand.seed_proj(val);
                    self.collect_hir_expr(
                        value,
                        None,
                        Some(val),
                        locals,
                        result_type,
                        track_return,
                        demand,
                    );
                } else {
                    // CTRL-2, CTRL-5: a selection in the value that may
                    // return makes this return one of its branches too.
                    let selected = demand.forwarding && selection_returns(value);
                    let ret = (track_return && !selected).then_some(DemandNode::Return);
                    self.collect_hir_expr(
                        value,
                        ret,
                        ret,
                        locals,
                        result_type,
                        track_return,
                        demand,
                    );
                }
            }
            Stmt::For { sequence, body, .. } => {
                // CTRL-15: fixed-list iteration emits `element_port` on the
                // sequence, so it requires the value route.
                let proj = demand.fresh_node();
                demand.seed_proj(proj);
                self.collect_hir_expr(
                    sequence,
                    None,
                    Some(proj),
                    locals,
                    result_type,
                    false,
                    demand,
                );
                let rebound = crate::graphs::assigned_outside(body, None);
                demand.passes(self.pass_count(sequence, demand), &rebound, |demand| {
                    self.collect_hir_stmts(body, locals, result_type, track_return, demand);
                });
            }
            Stmt::While {
                condition, body, ..
            } => {
                // CTRL-15: the true exit enters the body, the false exit
                // leaves the loop. Only a continuing body can feed another test.
                let rebound = crate::graphs::assigned_outside(body, condition.as_ref());
                let headers = demand.loop_headers(&rebound);
                let (enter, exit) = if let Some(condition) = condition {
                    self.condition(condition, locals, result_type, track_return, demand)
                } else {
                    (std::mem::take(&mut demand.bindings), Bindings::stopped())
                };
                demand.bindings = enter;
                self.collect_hir_stmts(body, locals, result_type, track_return, demand);
                if !demand.bindings.stopped {
                    demand.back_edges(&headers);
                }
                demand.bindings = exit;
            }
            Stmt::Switch {
                selector,
                cases,
                default,
                covered,
                ..
            } => {
                self.collect_hir_expr(selector, None, None, locals, result_type, false, demand);
                // CTRL-2: a selection over a connection returns a new endpoint.
                let selects = demand.forwarding && selector.is_connection();
                if demand.designating
                    && track_return
                    && selector.is_connection()
                    && crate::graphs::may_return(std::slice::from_ref(stmt))
                {
                    // CTRL-2, FN-16: a change of branch moves the designation.
                    demand.ref_edge(DemandNode::Origin, DemandNode::Return);
                }
                let track_return = track_return && !selects;
                let entry = demand.bindings.clone();
                let mut paths = Vec::new();
                for case in cases {
                    demand.bindings.clone_from(&entry);
                    self.collect_hir_expr(
                        &case.label,
                        None,
                        None,
                        locals,
                        result_type,
                        false,
                        demand,
                    );
                    self.collect_hir_stmts(&case.body, locals, result_type, track_return, demand);
                    paths.push(std::mem::take(&mut demand.bindings));
                }
                demand.bindings = entry;
                if let Some(default) = default {
                    self.collect_hir_stmts(
                        default,
                        locals,
                        result_type,
                        track_return && !covered,
                        demand,
                    );
                    if !covered {
                        paths.push(std::mem::take(&mut demand.bindings));
                    }
                }
                // CTRL-6: an unmatched selector fails, so it cannot
                // contribute a binding to a later read.
                demand.bindings = demand.merged(paths);
                if selects {
                    let arms: Vec<&[Stmt]> = cases
                        .iter()
                        .map(|case| case.body.as_slice())
                        .chain(default.as_deref().filter(|_| !covered))
                        .collect();
                    demand.selected(
                        arms.iter().any(|arm| crate::graphs::may_return(arm)),
                        arms.iter()
                            .flat_map(|arm| crate::graphs::escaping_writes(arm, None)),
                    );
                }
            }
            Stmt::AssignPlace { place, value, .. } => {
                self.collect_hir_expr(place, None, None, locals, result_type, false, demand);
                self.collect_hir_expr(value, None, None, locals, result_type, false, demand);
            }
            Stmt::Assert { condition, .. } => {
                self.collect_hir_expr(condition, None, None, locals, result_type, false, demand);
            }
            Stmt::AssertRaises { body, .. } => {
                self.collect_hir_stmts(body, locals, result_type, false, demand)
            }
            Stmt::Hook {
                condition, body, ..
            } => {
                if let Some(condition) = condition {
                    self.collect_hir_expr(
                        condition,
                        None,
                        None,
                        locals,
                        result_type,
                        false,
                        demand,
                    );
                }
                self.collect_hir_stmts(body, locals, result_type, false, demand);
            }
            Stmt::Yield { time, value, .. } => {
                self.collect_hir_expr(time, None, None, locals, result_type, false, demand);
                self.collect_hir_expr(value, None, None, locals, result_type, false, demand);
            }
            Stmt::Declare { value: None, .. }
            | Stmt::Return { value: None, .. }
            | Stmt::Inject { .. }
            | Stmt::Unread { .. } => {}
        }
        if matches!(stmt, Stmt::Return { .. }) {
            demand.bindings = Bindings::stopped();
        }
    }

    /// EXPR-6: the two exits of a scalar condition carry different
    /// bindings. Only one of them evaluates the right operand. Delay
    /// merging until the consumer has used the truth value.
    fn condition(
        &mut self,
        expr: &'a Expr,
        locals: &[Local],
        result_type: Option<&Type>,
        track_return: bool,
        demand: &mut DemandGraph,
    ) -> (Bindings, Bindings) {
        if demand.bindings.stopped {
            return (Bindings::stopped(), Bindings::stopped());
        }
        match &expr.kind {
            ExprKind::Literal(Value::Bool(value)) => {
                let path = std::mem::take(&mut demand.bindings);
                if *value {
                    (path, Bindings::stopped())
                } else {
                    (Bindings::stopped(), path)
                }
            }
            ExprKind::Unary {
                operator: UnaryOperator::Not,
                operand,
            } => {
                let (yes, no) = self.condition(operand, locals, result_type, track_return, demand);
                (no, yes)
            }
            ExprKind::Binary {
                operator: op @ (BinaryOperator::And | BinaryOperator::Or),
                left,
                right,
                ..
            } => {
                let (yes, no) = self.condition(left, locals, result_type, track_return, demand);
                let and = *op == BinaryOperator::And;
                let (evaluate, skip) = if and { (yes, no) } else { (no, yes) };
                demand.bindings = evaluate;
                let (yes, no) = self.condition(right, locals, result_type, track_return, demand);
                if and {
                    (yes, demand.merged([skip, no]))
                } else {
                    (demand.merged([skip, yes]), no)
                }
            }
            ExprKind::Block {
                statements,
                value: Some(tail),
                ..
            } => {
                self.collect_hir_stmts(statements, locals, result_type, track_return, demand);
                self.condition(tail, locals, result_type, track_return, demand)
            }
            ExprKind::If {
                condition,
                then,
                otherwise: Some(otherwise),
                ..
            } => {
                let (yes, no) =
                    self.condition(condition, locals, result_type, track_return, demand);
                demand.bindings = yes;
                let (then_true, then_false) =
                    self.condition(then, locals, result_type, track_return, demand);
                demand.bindings = no;
                let (else_true, else_false) =
                    self.condition(otherwise, locals, result_type, track_return, demand);
                (
                    demand.merged([then_true, else_true]),
                    demand.merged([then_false, else_false]),
                )
            }
            _ => {
                self.collect_hir_expr(expr, None, None, locals, result_type, track_return, demand);
                let path = std::mem::take(&mut demand.bindings);
                (path.clone(), path)
            }
        }
    }

    /// FMT-5: after the call inputs, visit each selected conversion as a
    /// separate read, with no demand from the call's result.
    fn collect_text_conversions(
        &mut self,
        text: Option<&'a TextCall>,
        locals: &[Local],
        result_type: Option<&Type>,
        demand: &mut DemandGraph,
    ) {
        if let Some(text) = text {
            for conversion in text.conversions.iter().flatten() {
                self.collect_hir_expr(conversion, None, None, locals, result_type, false, demand);
            }
        }
    }

    /// Visits each reachable HIR expression once, forwarding `ref_target`
    /// along non-widening reference paths and `value_target` along value-route
    /// and return paths.
    #[allow(clippy::too_many_arguments)]
    fn collect_hir_expr(
        &mut self,
        expr: &'a Expr,
        ref_target: Option<DemandNode>,
        value_target: Option<DemandNode>,
        locals: &[Local],
        result_type: Option<&Type>,
        track_return: bool,
        demand: &mut DemandGraph,
    ) {
        if demand.bindings.stopped {
            return;
        }
        // TYPE-14: stop backward reference demand at any widened expression
        // and request the plain value route instead.
        let (ref_target, value_target) = if expr.widened {
            let val = value_target.unwrap_or_else(|| demand.fresh_node());
            demand.seed_proj(val);
            (None, Some(val))
        } else {
            (ref_target, value_target)
        };
        match &expr.kind {
            ExprKind::Local(local) | ExprKind::Narrowed(local) => {
                let node = demand.read(*local);
                if let Some(dst) = ref_target {
                    demand.ref_edge(node, dst);
                }
                if let Some(dst) = value_target {
                    demand.value_edge(node, dst);
                }
                // CTRL-13: what no route is asked of is read as it is.
                if ref_target.is_none() && value_target.is_none() {
                    demand.observe(node);
                }
            }
            ExprKind::Block {
                statements, value, ..
            } => {
                self.collect_hir_stmts(statements, locals, result_type, track_return, demand);
                if let Some(value) = value {
                    self.collect_hir_expr(
                        value,
                        ref_target,
                        value_target,
                        locals,
                        result_type,
                        track_return,
                        demand,
                    );
                }
            }
            ExprKind::If {
                condition,
                then,
                otherwise,
                ..
            } => {
                let (yes, no) =
                    self.condition(condition, locals, result_type, track_return, demand);
                // CTRL-2: a selection over a connection returns a new endpoint.
                let selects = demand.forwarding && condition.is_connection();
                if demand.designating && condition.is_connection() {
                    // CTRL-2, FN-16: a change of branch moves the designation.
                    if let Some(dst) = ref_target {
                        demand.ref_edge(DemandNode::Origin, dst);
                    }
                    if track_return && expression_returns(expr) {
                        demand.ref_edge(DemandNode::Origin, DemandNode::Return);
                    }
                }
                let (ref_target, track_return) = if selects {
                    (None, false)
                } else {
                    (ref_target, track_return)
                };
                demand.bindings = yes;
                self.collect_hir_expr(
                    then,
                    ref_target,
                    value_target,
                    locals,
                    result_type,
                    track_return,
                    demand,
                );
                let after_then = std::mem::replace(&mut demand.bindings, no);
                if let Some(otherwise) = otherwise {
                    self.collect_hir_expr(
                        otherwise,
                        ref_target,
                        value_target,
                        locals,
                        result_type,
                        track_return,
                        demand,
                    );
                }
                let after_else = std::mem::take(&mut demand.bindings);
                demand.bindings = demand.merged([after_then, after_else]);
                if selects {
                    let arms = std::iter::once(&**then).chain(otherwise.as_deref());
                    demand.selected(
                        arms.clone().any(expression_returns),
                        arms.flat_map(|arm| crate::graphs::escaping_writes(&[], Some(arm))),
                    );
                }
            }
            ExprKind::Widen(inner) | ExprKind::NullableValue(inner) => {
                // TYPE-14: stop backward reference demand at nullable widening.
                let val = value_target.unwrap_or_else(|| demand.fresh_node());
                demand.seed_proj(val);
                self.collect_hir_expr(inner, None, Some(val), locals, result_type, false, demand);
            }
            // NATIVE-6: a node reads the property, and gives no reference.
            ExprKind::Field { base, .. } if wire::property(expr).is_some() => {
                self.collect_hir_expr(base, None, None, locals, result_type, false, demand);
            }
            // EXPR-7: so does it an element of a `str` or a `bytes`.
            ExprKind::Index { base, index } if wire::property(expr).is_some() => {
                for part in [base, index] {
                    self.collect_hir_expr(part, None, None, locals, result_type, false, demand);
                }
            }
            ExprKind::Field { base, .. }
            | ExprKind::DeferredMember { base, .. }
            | ExprKind::Index { base, .. } => {
                let proj = demand.fresh_node();
                demand.seed_proj(proj);
                let mut reference = self.split_parent_reference(&base.ty, ref_target);
                // ERR-7, FN-16: a part of a designated connection is a
                // designation, and a live index or key moves it.
                if demand.designating
                    && let Some(dst) = ref_target
                {
                    reference = Some(dst);
                    if let ExprKind::Index { index, .. } = &expr.kind
                        && index.is_connection()
                    {
                        demand.ref_edge(DemandNode::Origin, dst);
                    }
                }
                self.collect_hir_expr(
                    base,
                    reference,
                    Some(proj),
                    locals,
                    result_type,
                    false,
                    demand,
                );
                if let ExprKind::Index { index, .. } = &expr.kind {
                    self.collect_hir_expr(index, None, None, locals, result_type, false, demand);
                }
            }
            ExprKind::StaticCallable(callee) => {
                if let Callee::Anonymous(function) = callee.as_ref()
                    && !function.template.value
                {
                    let summary = self.anonymous_summary(function);
                    let base = function.template.parameters.len();
                    for (offset, &local) in function.captures.iter().enumerate() {
                        let param = base + offset;
                        if self.needs_reference(&summary, param) {
                            demand.seed_ref(demand.read(local));
                        }
                        if summary.projected_params.contains(&param) {
                            demand.seed_proj(demand.read(local));
                        }
                        if summary.observed_params.contains(&param) {
                            demand.observe(demand.read(local));
                        }
                    }
                }
            }
            ExprKind::Call {
                callee,
                arguments,
                lifted: false,
                text,
                ..
            } => {
                // GEN-6d, FN-16: match the first wire after the call. A view
                // projects its input and a success tag observes it. Neither
                // forwards the original designation or value unchanged.
                let (ref_target, value_target) = match first_result_step(self.program, expr) {
                    Some(Type::Nullable(_)) => (None, Some(DemandNode::Reader)),
                    Some(_) => (None, Some(DemandNode::Observer)),
                    None => (ref_target, value_target),
                };
                let (summary, instance, signature) = self.hir_callee_summary(callee, arguments);
                // FN-16: a call forwards what its `*_refs_` form returns.
                let returned = if demand.designating {
                    &summary.designated_params
                } else if demand.forwarding {
                    &summary.forwarded_params
                } else {
                    &summary.returned_ref_params
                };
                let arg_param = |arg: &Argument| {
                    instance.map_or_else(
                        || arg.parameter.filter(|_| arg.pack.is_none()),
                        |item| item.parameter(arg),
                    )
                };
                // ERR-7, FN-16: a designation the callee makes itself.
                if demand.designating
                    && summary.designates
                    && let Some(dst) = ref_target
                {
                    demand.ref_edge(DemandNode::Origin, dst);
                }
                let mapped = self.mapped_arguments(expr);
                for (index, arg) in arguments.iter().enumerate() {
                    let (mut arg_ref, mut arg_val) = (None, None);
                    if let Some(param) = arg_param(arg) {
                        let widens = arg.value.widened
                            || signature
                                .and_then(|sig| sig.parameters.get(param))
                                .is_some_and(|p| is_nullable_widening(&arg.value.ty, &p.ty));
                        let need_ref = !widens && self.needs_reference(&summary, param);
                        let need_proj = widens || summary.projected_params.contains(&param);
                        let need_ret_ref = !widens && returned.contains(&param);
                        let need_ret_val = summary.returned_value_params.contains(&param);
                        let observed = summary.observed_params.contains(&param);
                        // Connect a single visit's node to every demand so
                        // `tap(tap(...))` stays linear.
                        if need_ref || (need_ret_ref && ref_target.is_some()) {
                            let node = demand.fresh_node();
                            if need_ref {
                                demand.seed_ref(node);
                            }
                            if need_ret_ref && let Some(dst) = ref_target {
                                demand.ref_edge(node, dst);
                            }
                            arg_ref = Some(node);
                        }
                        if need_proj || observed || (need_ret_val && value_target.is_some()) {
                            let node = demand.fresh_node();
                            if need_proj {
                                demand.seed_proj(node);
                            }
                            if observed {
                                demand.observe(node);
                            }
                            if need_ret_val && let Some(dst) = value_target {
                                demand.value_edge(node, dst);
                            }
                            arg_val = Some(node);
                        }
                        if arg_ref.is_none() && arg_val.is_none() {
                            // The callee reads nothing of it, by any route.
                            arg_val = Some(demand.fresh_node());
                        }
                    }
                    if let Some(used) = mapped.get(&index) {
                        if used.reference {
                            arg_ref = Some(DemandNode::Reader);
                        }
                        if used.projected {
                            arg_val = Some(DemandNode::Reader);
                        } else if used.observed {
                            arg_val = Some(DemandNode::Observer);
                        }
                    }
                    self.collect_hir_expr(
                        &arg.value,
                        arg_ref,
                        arg_val,
                        locals,
                        result_type,
                        false,
                        demand,
                    );
                }
                if let Callee::Anonymous(function) = callee {
                    let base = function.template.parameters.len();
                    for (offset, &local) in function.captures.iter().enumerate() {
                        let param = base + offset;
                        let node = demand.read(local);
                        if self.needs_reference(&summary, param) {
                            demand.seed_ref(node);
                        }
                        if summary.projected_params.contains(&param) {
                            demand.seed_proj(node);
                        }
                        if summary.observed_params.contains(&param) {
                            demand.observe(node);
                        }
                        if returned.contains(&param)
                            && let Some(dst) = ref_target
                        {
                            demand.ref_edge(node, dst);
                        }
                        if summary.returned_value_params.contains(&param)
                            && let Some(dst) = value_target
                        {
                            demand.value_edge(node, dst);
                        }
                    }
                }
                self.collect_text_conversions(text.as_deref(), locals, result_type, demand);
            }
            ExprKind::Call {
                arguments, text, ..
            } => {
                for arg in arguments {
                    self.collect_hir_expr(
                        &arg.value,
                        None,
                        None,
                        locals,
                        result_type,
                        false,
                        demand,
                    );
                }
                self.collect_text_conversions(text.as_deref(), locals, result_type, demand);
            }
            ExprKind::Literal(_)
            | ExprKind::Constant { .. }
            | ExprKind::Endpoint { .. }
            | ExprKind::PackEntry { .. }
            | ExprKind::DeferredPackRead
            | ExprKind::DeferredPackKeyLoop
            | ExprKind::DeferredPackCondition
            | ExprKind::BoundChild(_)
            | ExprKind::DeferredPresent(_)
            | ExprKind::EndpointOf(_)
            | ExprKind::GenericValue { .. }
            | ExprKind::EnumMember { .. }
            | ExprKind::ServiceMember { .. }
            | ExprKind::Unread => {}
            ExprKind::Receive {
                max_burst: option,
                call,
                ..
            } => {
                for value in option.iter().chain(std::iter::once(call)) {
                    self.collect_hir_expr(value, None, None, locals, result_type, false, demand);
                }
            }
            ExprKind::PackedEndpoint { inputs, .. } => {
                for input in inputs {
                    self.collect_hir_expr(input, None, None, locals, result_type, false, demand);
                }
            }
            ExprKind::DeferredNegation {
                configuration,
                operand,
                ..
            } => {
                for value in configuration.iter().filter_map(|e| e.value.as_ref()) {
                    self.collect_hir_expr(value, None, None, locals, result_type, false, demand);
                }
                self.collect_hir_expr(operand, None, None, locals, result_type, false, demand);
            }
            ExprKind::DeferredBinary {
                left,
                configuration,
                right,
                ..
            } => {
                self.collect_hir_expr(left, None, None, locals, result_type, false, demand);
                for value in configuration.iter().filter_map(|e| e.value.as_ref()) {
                    self.collect_hir_expr(value, None, None, locals, result_type, false, demand);
                }
                self.collect_hir_expr(right, None, None, locals, result_type, false, demand);
            }
            ExprKind::Unary { operand: inner, .. }
            | ExprKind::ParentList(inner)
            | ExprKind::EnumFrom { value: inner, .. }
            | ExprKind::DeferredEnumFrom(inner)
            | ExprKind::Tagged { payload: inner, .. }
            | ExprKind::TagTest { value: inner, .. }
            | ExprKind::StructTest { value: inner, .. }
            | ExprKind::StructCast { value: inner, .. }
            | ExprKind::CastPresence { value: inner, .. }
            | ExprKind::Payload { result: inner, .. }
            | ExprKind::ErrorPart { base: inner, .. }
            | ExprKind::Raised { result: inner, .. }
            | ExprKind::OrNull { result: inner, .. }
            | ExprKind::NullRead { value: inner, .. }
            | ExprKind::ProvedStruct(inner)
            | ExprKind::PresentChild(inner)
            | ExprKind::ChildEndpoint { child: inner, .. }
            | ExprKind::ChildEndpointOf(inner)
            | ExprKind::CheckedChild { read: inner, .. }
            | ExprKind::CheckedWindow(inner)
            | ExprKind::CheckedWhole(inner)
            | ExprKind::CheckedDelta(inner)
            | ExprKind::Publications(inner) => {
                self.collect_hir_expr(inner, None, None, locals, result_type, false, demand);
            }
            // ERR-7, FN-16: `.value` passes on the designation that the call
            // returns. A projection of it is made outside the boundary, and
            // `.error` is an endpoint of the boundary's own.
            ExprKind::Capture { call, restart, .. } => {
                // ERR-8, EXPR-2: the restart option is evaluated before the call.
                if let Some(option) = restart {
                    self.collect_hir_expr(option, None, None, locals, result_type, false, demand);
                }
                let passes = self.call_designates(call);
                let returned = ref_target.filter(|_| passes);
                self.collect_hir_expr(call, returned, None, locals, result_type, false, demand);
            }
            ExprKind::Captured { capture, error } => {
                let (reference, value) = if *error {
                    (None, None)
                } else {
                    (ref_target, value_target)
                };
                self.collect_hir_expr(
                    capture,
                    reference,
                    value,
                    locals,
                    result_type,
                    false,
                    demand,
                );
            }
            ExprKind::ListComprehension {
                sequence, entry, ..
            } => {
                // CTRL-15: fixed-list comprehension emits `element_port` on the
                // sequence, so it requires the value route.
                let proj = demand.fresh_node();
                demand.seed_proj(proj);
                self.collect_hir_expr(
                    sequence,
                    None,
                    Some(proj),
                    locals,
                    result_type,
                    false,
                    demand,
                );
                let rebound = crate::graphs::assigned_outside(&[], Some(entry));
                demand.passes(self.pass_count(sequence, demand), &rebound, |demand| {
                    self.collect_hir_expr(entry, None, None, locals, result_type, false, demand);
                });
            }
            ExprKind::Binary {
                operator: BinaryOperator::And | BinaryOperator::Or,
                ..
            } => {
                let (yes, no) = self.condition(expr, locals, result_type, track_return, demand);
                demand.bindings = demand.merged([yes, no]);
            }
            ExprKind::Binary { left, right, .. }
            | ExprKind::Range {
                lower: left,
                upper: right,
            } => {
                self.collect_hir_expr(left, None, None, locals, result_type, false, demand);
                self.collect_hir_expr(right, None, None, locals, result_type, false, demand);
            }
            ExprKind::TraceCompare {
                left,
                within,
                right,
                ..
            } => {
                let options = within.iter().map(|entry| &entry.value);
                for part in std::iter::once(&**left).chain(options).chain([&**right]) {
                    self.collect_hir_expr(part, None, None, locals, result_type, false, demand);
                }
            }
            ExprKind::Construct { arguments, .. } | ExprKind::Delta { arguments } => {
                for argument in arguments {
                    self.collect_hir_expr(
                        &argument.value,
                        None,
                        None,
                        locals,
                        result_type,
                        false,
                        demand,
                    );
                }
            }
            ExprKind::Error { message, code } => {
                self.collect_hir_expr(message, None, None, locals, result_type, false, demand);
                if let Some(code) = code {
                    self.collect_hir_expr(code, None, None, locals, result_type, false, demand);
                }
            }
            ExprKind::Tuple(entries) | ExprKind::Sequence(entries) => {
                for entry in entries {
                    self.collect_hir_expr(entry, None, None, locals, result_type, false, demand);
                }
            }
            ExprKind::Pairs(entries) => {
                for (key, value) in entries {
                    self.collect_hir_expr(key, None, None, locals, result_type, false, demand);
                    self.collect_hir_expr(value, None, None, locals, result_type, false, demand);
                }
            }
            ExprKind::Eval { call, config, .. } => {
                self.collect_hir_expr(call, None, None, locals, result_type, false, demand);
                for entry in config {
                    self.collect_hir_expr(
                        &entry.value,
                        None,
                        None,
                        locals,
                        result_type,
                        false,
                        demand,
                    );
                }
            }
            ExprKind::Trace(cells) => {
                for cell in cells {
                    for part in [&cell.time, &cell.value].into_iter().flatten() {
                        self.collect_hir_expr(part, None, None, locals, result_type, false, demand);
                    }
                }
            }
        }
    }
}

/// Summary of a call whose body unconditionally returns one runtime parameter
/// unchanged without nullable widening or expectations (CTRL-2, EXPR-2,
/// EXPR-7, FN-16).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnchangedReturn {
    /// Runtime parameter index returned unchanged.
    pub param: usize,
    /// True when `param` also has internal `ref` demand inside the callee.
    pub needs_ref: bool,
}

/// Returns [`UnchangedReturn`] when `call` returns one runtime parameter
/// unchanged without nullable widening or expectations (CTRL-2, EXPR-2,
/// EXPR-7, FN-16). Returns `None` if that parameter both needs `ref` and is
/// projected inside the same callee, since one callee cannot receive both
/// routes in a single parameter slot. A caller with both routes then calls
/// the callee's `*_refs_` form, which forwards the designation (FN-16).
fn unchanged_return_param(
    program: &Program,
    instances: &Instances,
    call: &Call,
    summary: &CalleeRefSummary,
) -> Option<UnchangedReturn> {
    if !call.publishes.is_empty() {
        return None;
    }
    let target = unchanged_target(program, instances, call)?;
    let needs_ref = summary.ref_params.contains(&target);
    let projected = summary.projected_params.contains(&target);
    if needs_ref && projected {
        return None;
    }
    Some(UnchangedReturn {
        param: target,
        needs_ref,
    })
}

/// The runtime parameter the callee of `call` returns unchanged, whatever
/// the call publishes, where it has no expectations (FN-16, FN-20).
fn unchanged_target(program: &Program, instances: &Instances, call: &Call) -> Option<usize> {
    let mut analysis = UnchangedReturnAnalysis::new(program, instances);
    match &call.callee {
        Callee::Anonymous(function) if !function.template.value => {
            let signature = anonymous_signature(function);
            analysis.body(
                CalleeKey::Anonymous(std::ptr::from_ref(function) as usize),
                &signature,
                &function.body,
            )
        }
        _ => match (call.instance, call.callee.declaration()) {
            (Some(index), _) => {
                let instance = instances.at(index)?;
                analysis.instance(instance)
            }
            (None, Some((module, declaration))) => analysis.declared(module, declaration),
            _ => None,
        },
    }
}

/// Memoized unchanged-return analyser (CTRL-2, TIME-10, FN-16, EXPR-2): tracks
/// unchanged returned parameters independently of sibling arguments and caches
/// completed callee summaries so shared call DAGs stay linear.
struct UnchangedReturnAnalysis<'a> {
    program: &'a Program,
    instances: &'a Instances,
    memo: HashMap<CalleeKey, Option<usize>>,
    active: BTreeSet<CalleeKey>,
    cycle_hit: bool,
    #[cfg(test)]
    body_visits: usize,
}

impl<'a> UnchangedReturnAnalysis<'a> {
    fn new(program: &'a Program, instances: &'a Instances) -> Self {
        Self {
            program,
            instances,
            memo: HashMap::new(),
            active: BTreeSet::new(),
            cycle_hit: false,
            #[cfg(test)]
            body_visits: 0,
        }
    }

    fn declared(&mut self, module: usize, declaration: usize) -> Option<usize> {
        let decl_module = &self.program.modules[module];
        if !matches!(
            decl_module.declarations[declaration].kind,
            DeclarationKind::Function(Role::Temporal)
                | DeclarationKind::Implementation(Role::Temporal, _)
        ) {
            return None;
        }
        if decl_module
            .expectations
            .get(declaration)
            .is_some_and(|lines| !lines.lines.is_empty())
        {
            return None;
        }
        if decl_module.phases.get(declaration).copied().flatten() != Some(Phase::Graph) {
            return None;
        }
        let Some(Detail::Callable(signature)) = decl_module.details.get(declaration) else {
            return None;
        };
        let body = decl_module
            .bodies
            .get(declaration)
            .and_then(Option::as_ref)?;
        self.body(CalleeKey::Declared(module, declaration), signature, body)
    }

    fn instance(&mut self, instance: &'a Instance) -> Option<usize> {
        if instance
            .expectations
            .as_ref()
            .is_some_and(|lines| !lines.lines.is_empty())
        {
            return None;
        }
        let (module, declaration) = instance.key().declaration;
        if self.program.modules[module]
            .phases
            .get(declaration)
            .copied()
            .flatten()
            != Some(Phase::Graph)
        {
            return None;
        }
        self.body(
            CalleeKey::Instance(std::ptr::from_ref(instance) as usize),
            &instance.signature,
            &instance.body,
        )
    }

    fn body(&mut self, key: CalleeKey, signature: &Signature, body: &Body) -> Option<usize> {
        if let Some(&cached) = self.memo.get(&key) {
            return cached;
        }
        if !self.active.insert(key) {
            self.cycle_hit = true;
            return None;
        }
        #[cfg(test)]
        {
            self.body_visits += 1;
        }
        let outer_cycle = self.cycle_hit;
        self.cycle_hit = false;
        let result = self.compute_body(signature, body);
        self.active.remove(&key);
        let local_cycle = self.cycle_hit;
        self.cycle_hit |= outer_cycle;
        if !local_cycle {
            self.memo.insert(key, result);
        }
        result
    }

    fn compute_body(&mut self, signature: &Signature, body: &Body) -> Option<usize> {
        let result = signature.result.as_ref()?;
        if !can_wrap_ref(result) {
            return None;
        }
        let mut aliases = HashMap::new();
        for (index, param) in signature.parameters.iter().enumerate() {
            if !param.constant && can_wrap_ref(&param.ty) {
                aliases.insert(index, index);
            }
        }
        let mut returned = None;
        for stmt in &body.statements {
            match stmt {
                Stmt::Declare {
                    local,
                    value: Some(value),
                } => {
                    if crate::graphs::may_return(std::slice::from_ref(stmt)) {
                        return None;
                    }
                    let declared = body.locals.get(*local)?;
                    if declared.kind != hgl_analyser::LocalKind::Var
                        && !value.widened
                        && !is_nullable_widening(&value.ty, &declared.ty)
                        && let Some(param) = self.expr_param(value, &aliases)
                    {
                        aliases.insert(*local, param);
                    }
                }
                Stmt::Return {
                    value: Some(value), ..
                } => {
                    // CTRL-5, CTRL-14, EXPR-2: any argument may exit the
                    // enclosing graph before the call returns its parameter.
                    if crate::graphs::returning(Some(value))
                        || value.widened
                        || is_nullable_widening(&value.ty, result)
                    {
                        return None;
                    }
                    let param = self.expr_param(value, &aliases)?;
                    if returned.is_some_and(|prev| prev != param) {
                        return None;
                    }
                    returned = Some(param);
                }
                Stmt::Return { value: None, .. } => return None,
                other => {
                    // EXPR-2, FN-16: skip independent statements (such as sink
                    // calls) that cannot return a different value or rebind an
                    // immutable parameter alias.
                    if crate::graphs::may_return(std::slice::from_ref(other)) {
                        return None;
                    }
                    if let Stmt::Assign { local, .. } = other {
                        aliases.remove(local);
                    }
                }
            }
        }
        returned
    }

    fn callee_param(
        &mut self,
        callee: &Callee,
        arguments: &[Argument],
    ) -> Option<(usize, Option<&'a Instance>, Option<Signature>)> {
        match callee {
            Callee::Anonymous(function) if !function.template.value => {
                let sig = anonymous_signature(function);
                let target = self.body(
                    CalleeKey::Anonymous(std::ptr::from_ref(function) as usize),
                    &sig,
                    &function.body,
                )?;
                Some((target, None, Some(sig)))
            }
            _ => {
                let (module, declaration) = callee.declaration()?;
                if self.instances.instanced_call(self.program, callee) {
                    let instance = self.instances.find_call(self.program, callee, arguments)?;
                    let target = self.instance(instance)?;
                    Some((target, Some(instance), None))
                } else {
                    let target = self.declared(module, declaration)?;
                    let sig = match self.program.modules[module].details.get(declaration) {
                        Some(Detail::Callable(sig)) => Some(sig.clone()),
                        _ => None,
                    };
                    Some((target, None, sig))
                }
            }
        }
    }

    fn expr_param(&mut self, expr: &Expr, aliases: &HashMap<usize, usize>) -> Option<usize> {
        if expr.widened || first_result_step(self.program, expr).is_some() {
            return None;
        }
        match &expr.kind {
            ExprKind::Local(local) => aliases.get(local).copied(),
            ExprKind::Block {
                statements,
                value: Some(tail),
                ..
            } if statements.is_empty() => self.expr_param(tail, aliases),
            ExprKind::Call {
                callee,
                arguments,
                lifted: false,
                text: None,
                ..
            } => {
                let (target, instance, signature) = self.callee_param(callee, arguments)?;
                let arg = arguments.iter().find(|arg| {
                    instance.map_or_else(
                        || arg.parameter.filter(|_| arg.pack.is_none()),
                        |item| item.parameter(arg),
                    ) == Some(target)
                })?;
                let param_ty = instance
                    .and_then(|item| item.signature.parameters.get(target))
                    .or_else(|| {
                        signature
                            .as_ref()
                            .and_then(|sig| sig.parameters.get(target))
                    })
                    .map(|p| &p.ty);
                if arg.value.widened
                    || param_ty.is_some_and(|to| is_nullable_widening(&arg.value.ty, to))
                {
                    return None;
                }
                self.expr_param(&arg.value, aliases)
            }
            _ => None,
        }
    }
}

/// True where `operand` is known to already hold a nullable type.
fn operand_nullable(
    operand: &Operand,
    scope: usize,
    locals: &[Local],
    demand: &DemandGraph,
) -> bool {
    match operand {
        Operand::Local { local, .. } => locals
            .get(*local)
            .is_some_and(|declared| is_nullable_type(&declared.ty)),
        Operand::Temp { name, .. } => demand
            .temp_nullable
            .get(&(scope, name.0))
            .copied()
            .unwrap_or(false),
        Operand::Value { value, .. } => is_nullable_type(&value.value.ty),
        Operand::Null { .. } => true,
        Operand::Input { .. } | Operand::Default { .. } => false,
    }
}

/// Maps a lowered [`Output`] to its node inside `demand`.
fn output_target(output: &Output, scope: usize) -> Option<DemandNode> {
    match output {
        Output::Var(local) => Some(DemandNode::Local(*local)),
        Output::Value { name, .. } => Some(DemandNode::Temp(scope, name.0)),
        Output::Returned(_) => Some(DemandNode::Return),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{body, program, returned, returned_instance, typed};

    // EXPR-16/17: value code admits a local bound on a comprehension.
    // Exercise the same HIR visitor as the graph's statement loop.
    #[test]
    fn immutable_local_supplies_comprehension_count() {
        let src = "module review.extent
const fn local_count(a: i64, b: i64) -> i64 {
    var z = a
    let n = 1
    let _xs = [for i in 0..<n: {
        z = b
        i
    }]
    return z
}
";
        let program = program(&[("review.extent.hgl", src)]);
        let body = body(&program, "review.extent", "local_count");
        let instances = Instances::default();
        let mut demand = DemandGraph::for_body(body);
        RefUseAnalysis::new(&program, &instances, &instances.expansions.borrow())
            .collect_hir_stmts(&body.statements, &body.locals, None, true, &mut demand);
        let returned = demand.solve_return_value();
        assert!(
            !returned.contains(&0) && returned.contains(&1),
            "{returned:?}"
        );
    }

    // EXPR-3/9, CTRL-12/15/17: each pass shifts one more parameter into
    // first. The return distinguishes all lengths from zero through four.
    #[test]
    fn collection_copies_follow_only_possible_pass_counts() {
        for (iteration, expected) in [
            ("i in ({x, y, w})", &[1, 2, 3][..]),
            ("i in ({x, 1, 2})", &[2, 3]),
            ("i in ({flag, true, false})", &[2]),
            ("i in ({one, 1})", &[1]),
            ("k, v in ({one: 1, 2: 1})", &[2]),
            ("i in [x: 1, 1: 1]", &[2]),
        ] {
            let src = format!(
                "module review.extent
const fn shift(a: i64, b: i64, c: i64, d: i64, e: i64, x: i64, y: i64, w: i64, flag: bool) -> i64 {{
    let one = 1
    var first = a
    var second = b
    var third = c
    var fourth = d
    for {iteration} {{
        first = second
        second = third
        third = fourth
        fourth = e
    }}
    return first
}}
"
            );
            let program = program(&[("review.extent.hgl", &src)]);
            let body = body(&program, "review.extent", "shift");
            let instances = Instances::default();
            let mut demand = DemandGraph::for_body(body);
            RefUseAnalysis::new(&program, &instances, &instances.expansions.borrow())
                .collect_hir_stmts(&body.statements, &body.locals, None, true, &mut demand);
            let returned = demand.solve_return_value();
            let reached: Vec<_> = (0..5).filter(|id| returned.contains(id)).collect();
            assert_eq!(reached, expected, "{iteration}");
        }
    }

    // CTRL-15, EXPR-3: a swap has period two. A reader inside the loop
    // sees both inputs, but the exit sees just the one selected by parity.
    #[test]
    fn repeated_copies_keep_exact_exit_and_accumulate_internal_reads() {
        for count in [2, 3, u64::MAX - 1, u64::MAX] {
            let mut demand = DemandGraph::default();
            demand.passes(Some(PassCount::exact(count)), &[0, 1], |demand| {
                let a = demand.read(0);
                let b = demand.read(1);
                demand.seed_ref(a);
                demand.observe(a);
                let first = demand.fresh_node();
                let second = demand.fresh_node();
                demand.both_edge(b, first);
                demand.both_edge(a, second);
                demand.bindings.writes.insert(0, first);
                demand.bindings.writes.insert(1, second);
            });
            demand.seed_proj(demand.read(0));
            let uses = demand.solve_uses();
            assert_eq!(uses.references, BTreeSet::from([0, 1]));
            // CTRL-13: an ordinary reader sees what each pass binds too.
            assert_eq!(uses.observed, BTreeSet::from([0, 1]));
            assert_eq!(uses.projected, BTreeSet::from([(count % 2) as usize]));
        }
    }

    // CTRL-15: a loop's back edges concern only its own outer writes.
    // Count stored edges, so the test does not depend on machine speed.
    #[test]
    fn independent_loops_have_linear_demand_graphs() {
        let mut src = String::from("module review.loops\nfn many(p: i64) -> i64 {\n");
        let loops = 64;
        for i in 0..loops {
            src.push_str(&format!("var z{i} = p\nfor i in 0..<2 {{ z{i} = p }}\n"));
        }
        src.push_str("return z0\n}\n");
        let program = program(&[("review.loops.hgl", &src)]);
        let body = body(&program, "review.loops", "many");
        let instances = Instances::default();
        let expanded = instances.expansions.borrow();
        let mut analysis = RefUseAnalysis::new(&program, &instances, &expanded);
        let mut demand = DemandGraph::for_body(body);
        analysis.collect_hir_stmts(&body.statements, &body.locals, None, false, &mut demand);
        assert_eq!(demand.writes.len(), loops);
        // Per loop: initializer, assignment, result and at most one direct reader.
        assert!(demand.ref_edges.len() <= 4 * loops);
        // CTRL-13: and the one ordinary reader of `z0` after them all.
        assert!(demand.value_edges.len() <= 4 * loops + 1);
    }

    // GEN-6d, FN-16, ERR-7: even an identity candidate loses its input's
    // designation when the callback constructs a nullable or a success.
    #[test]
    fn wrapped_callback_results_do_not_forward_the_input() {
        let src = "module m
operator maybe<T>(x: T) -> i64?
impl fn maybe(x: i64) -> i64 => x
operator checked<T>(x: T) -> result<i64, error>
impl fn checked(x: i64) -> i64 => x
fn optional(f: fn(i64) -> i64?, x: i64) -> i64? => f(x)
fn fallible(f: fn(i64) -> result<i64, error>, x: i64) -> result<i64, error> => f(x)
fn view(x: i64) -> i64? => optional(maybe, x)
fn tagged(x: i64) -> result<i64, error> => fallible(checked, x)";
        let program = program(&[("m.hgl", src)]);
        let instances = typed(&program, crate::tests::LIMITS);
        let expanded = instances.expansions.borrow();
        let mut analysis = RefUseAnalysis::new(&program, &instances, &expanded);
        let mut unchanged = UnchangedReturnAnalysis::new(&program, &instances);
        for name in ["view", "tagged"] {
            let wrapper = body(&program, "m", name);
            let instance = returned_instance(&program, &instances, wrapper);
            let summary = analysis.instance_summary(instance);
            assert!(summary.returned_ref_params.is_empty());
            assert!(summary.returned_value_params.is_empty());
            assert!(summary.forwarded_params.is_empty());
            assert!(summary.designated_params.is_empty());
            assert!(!analysis.call_designates(returned(&instance.body)));
            assert_eq!(unchanged.instance(instance), None);
            if name == "view" {
                assert_eq!(summary.projected_params.len(), 1);
            } else {
                assert_eq!(summary.observed_params.len(), 1);
            }
        }
    }

    // CTRL-6, CTRL-14, FN-16: writes in a nested covered default leave
    // the incoming designation available after either kind of temporal selection.
    #[test]
    fn a_nested_covered_default_preserves_the_returned_designation() {
        for selection in [
            "if a { INNER }",
            "switch a { case true: { INNER } case false: {} }",
        ] {
            let selection = selection.replace(
                "INNER",
                "switch b { case true: {} case false: {} default: { y = -x } }",
            );
            let src = format!(
                "module m
fn pick(a: bool, b: bool, x: i64) -> i64 {{
    var y = x
    {selection}
    return y
}}
"
            );
            let program = program(&[("m.hgl", &src)]);
            let instances = Instances::default();
            let expanded = instances.expansions.borrow();
            let mut analysis = RefUseAnalysis::new(&program, &instances, &expanded);
            let module = program.module_index("m").unwrap();
            let decl = program.modules[module]
                .declarations
                .iter()
                .position(|decl| decl.name == "pick")
                .unwrap();
            let summary = analysis.declared_summary(module, decl);
            assert_eq!(summary.forwarded_params, BTreeSet::from([2]), "{src}");
        }
    }

    #[test]
    fn unchanged_return_memoizes_shared_call_dag() {
        let mut src = String::from(
            "module review.dag\n\
             struct Pair { left: i64\n right: i64 }\n\
             fn f0(p: Pair) -> Pair => p\n",
        );
        for level in 1..=20 {
            src.push_str(&format!(
                "fn f{level}(p: Pair) -> Pair => f{prev}(f{prev}(p))\n",
                prev = level - 1
            ));
        }
        let program = program(&[("review.dag.hgl", &src)]);
        let instances = Instances::default();
        let module = program
            .modules
            .iter()
            .position(|m| m.path == "review.dag")
            .unwrap();
        let decl = program.modules[module]
            .declarations
            .iter()
            .position(|d| d.name == "f20")
            .unwrap();
        let mut analysis = UnchangedReturnAnalysis::new(&program, &instances);
        assert_eq!(analysis.declared(module, decl), Some(0));
        assert_eq!(
            analysis.body_visits, 21,
            "expected one visit per callee f0..f20, got {}",
            analysis.body_visits
        );
    }
}

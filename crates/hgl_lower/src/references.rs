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

use std::collections::{BTreeSet, HashMap};

use hgl_analyser::hir::{AnonymousFunction, Argument, Body, Callee, Expr, ExprKind, Local, Stmt};
use hgl_analyser::{ConstantValue, DeclarationKind, Detail, Phase, Program, Role, Signature, Type};
use hgl_diagnostics::Location;

use crate::each::{Each, Over};
use crate::instances::{Instance, Instances};
use crate::nodes::{Designated, designations, is_reference};
use crate::selection::{Branch, Output, Selection, Step};
use crate::wire::{self, Call, MapSource, Operand, Wired, anonymous_signature};

/// Reference and value routing plan for a runtime [`Selection`] (CTRL-2,
/// TIME-10, FN-16).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SwitchReferences {
    /// Captured inputs that may flow to a reference input (a `ref` parameter
    /// or a node's whole-parameter designation follower).
    pub preserved: BTreeSet<usize>,
    /// Subset of [`Self::preserved`] that also requires a value route inside
    /// the selection (child projection, fixed-list iteration, nullable
    /// widening, or non-whole node designation follower), so the branch
    /// boundary must keep a value route beside the reference route.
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
    /// Keep the value port for a child projection or nullable widening.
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
    locals: &[Local],
    selection: &Selection,
) -> SwitchReferences {
    let mut analysis = RefUseAnalysis::new(program, instances);
    let mut plan = SwitchReferences::default();
    for branch in &selection.branches {
        let uses = analysis.analyse_branch(locals, branch);
        for &local in &selection.captures.inputs {
            if uses.references.contains(&local) && can_wrap_ref(&locals[local].ty) {
                plan.preserved.insert(local);
            }
        }
        plan.branches.push(uses);
    }
    // A projection and a reference use can occur in different branches.
    for branch in &plan.branches {
        plan.projected
            .extend(plan.preserved.intersection(&branch.projected).copied());
    }
    plan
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
    let mut summary = RefUseAnalysis::new(program, instances).lowered_callee_summary(call);
    let unchanged = unchanged_return_param(program, instances, call, &summary);
    // CTRL-1, CTRL-13, EXPR-7: a call may choose among several parameters.
    // Pass demand back along the same return edges as for a named local,
    // independently of whether the result aliases one fixed parameter.
    match demand {
        Demand::Reference => summary.ref_params.extend(summary.returned_ref_params),
        Demand::Projected => summary
            .projected_params
            .extend(summary.returned_value_params),
        Demand::Ordinary => {}
    }
    CallReferences {
        arguments: RouteDemands {
            references: summary.ref_params,
            projected: summary.projected_params,
            ..RouteDemands::default()
        },
        split_params: summary.split_ref_params,
        unchanged,
    }
}

/// Runtime parameter indices of a node whose `ref` result designates a
/// non-whole child (`Position`, `Field`, `Element`, or `Key`) of a `ref`
/// parameter or whole-parameter follower (FN-16, TIME-10), so the node wiring
/// layer emits a separate `*_refs_` helper receiving the original `REF` port
/// for the node input and the value port for its follower(s).
pub fn node_split_ref_params(signature: &Signature, body: &Body) -> BTreeSet<usize> {
    if !signature.reference {
        return BTreeSet::new();
    }
    let mut whole = BTreeSet::new();
    let mut child = BTreeSet::new();
    for (index, param) in signature.parameters.iter().enumerate() {
        if !param.constant && param.reference {
            whole.insert(index);
        }
    }
    for (local, how, _) in designations(&body.locals, Some(signature), &body.statements) {
        if local < signature.parameters.len() {
            if how == Designated::Whole {
                whole.insert(local);
            } else {
                child.insert(local);
            }
        }
    }
    whole.intersection(&child).copied().collect()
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
    /// The enclosing graph's `return` position (used for `returned_params`).
    Return,
}

/// Only rebound locals need entries. Other reads see the initial binding.
type Bindings = HashMap<usize, DemandNode>;

/// Backward demand graph carrying reference demand, projection demand, and
/// return-forwarding edges in a single pass.
#[derive(Default)]
struct DemandGraph {
    next_scope: usize,
    /// EXPR-3: the write reaching the next read of each variable.
    bindings: Bindings,
    /// A write site stays the same when a HIR statement becomes a wire.
    writes: HashMap<(usize, Location), DemandNode>,
    /// Nodes directly demanded by a reference input.
    ref_seeds: BTreeSet<DemandNode>,
    /// Nodes directly demanded by a child projection.
    proj_seeds: BTreeSet<DemandNode>,
    /// Edges `(src, dst)` along which reference demand flows backward.
    ref_edges: Vec<(DemandNode, DemandNode)>,
    /// Edges `(src, dst)` along which projection and return demand flow backward.
    value_edges: Vec<(DemandNode, DemandNode)>,
    /// Whether each scoped temporary holds a nullable type (for `Wired::View`).
    temp_nullable: HashMap<(usize, u32), bool>,
}

impl DemandGraph {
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
        self.ref_seeds.insert(node);
    }

    fn seed_proj(&mut self, node: DemandNode) {
        self.proj_seeds.insert(node);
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
        self.bindings
            .get(&local)
            .copied()
            .unwrap_or(DemandNode::Local(local))
    }

    /// Allocate the target before visiting the RHS, but install it only
    /// afterwards so that x = f(x) reads the previous x (EXPR-3).
    fn write(&mut self, local: usize, at: Location) -> DemandNode {
        if let Some(node) = self.writes.get(&(local, at)) {
            return *node;
        }
        let node = self.fresh_node();
        self.writes.insert((local, at), node);
        node
    }

    /// CTRL-4, CTRL-14: a later read can see any continuing arm's last
    /// binding. An arm without a write contributes its incoming binding.
    fn join(&mut self, paths: &[Bindings]) {
        let locals: BTreeSet<_> = paths.iter().flat_map(|path| path.keys().copied()).collect();
        self.bindings.clear();
        for local in locals {
            let sources: BTreeSet<_> = paths
                .iter()
                .map(|path| {
                    path.get(&local)
                        .copied()
                        .unwrap_or(DemandNode::Local(local))
                })
                .collect();
            let merged = if sources.len() == 1 {
                *sources.first().expect("one reaching write")
            } else {
                let node = self.fresh_node();
                for source in sources {
                    self.both_edge(source, node);
                }
                node
            };
            self.bindings.insert(local, merged);
        }
    }

    /// CTRL-15: only an outer binding assigned by the loop can carry a
    /// value between passes. Each header joins entry and back edge.
    fn loop_headers(&mut self, rebound: &[usize]) -> Vec<(usize, DemandNode)> {
        rebound
            .iter()
            .map(|&local| {
                let header = self.fresh_node();
                self.both_edge(self.read(local), header);
                self.bindings.insert(local, header);
                (local, header)
            })
            .collect()
    }

    fn back_edges(&mut self, headers: &[(usize, DemandNode)]) {
        for &(local, header) in headers {
            self.both_edge(self.read(local), header);
        }
    }

    /// CTRL-15, EXPR-16/17: the source has already run. Only a possibly
    /// empty iteration can exit directly from the header. For a known
    /// nonempty iteration the last pass supplies the outgoing bindings.
    fn passes(&mut self, count: Option<u64>, rebound: &[usize], visit: impl FnOnce(&mut Self)) {
        match count {
            Some(0) => {}
            Some(1) => visit(self),
            _ => {
                let headers = self.loop_headers(rebound);
                visit(self);
                self.back_edges(&headers);
                if count.is_none() {
                    self.bindings.extend(headers);
                }
            }
        }
    }

    /// Solve for all reads together, retaining the identity of each write.
    fn solve_uses(&self) -> RouteDemands {
        let refs = Self::solve_from(&self.ref_edges, self.ref_seeds.iter().copied());
        let projected = Self::solve_from(&self.value_edges, self.proj_seeds.iter().copied());
        let locals = |nodes: &BTreeSet<DemandNode>| {
            nodes
                .iter()
                .filter_map(|node| match *node {
                    DemandNode::Local(local) => Some(local),
                    _ => None,
                })
                .collect()
        };
        let writes = self
            .writes
            .iter()
            .map(|(&site, node)| {
                let demand = Demand::from_uses(refs.contains(node), projected.contains(node));
                (site, demand)
            })
            .collect();
        RouteDemands {
            references: locals(&refs),
            projected: locals(&projected),
            writes,
        }
    }

    /// Propagate return demand backward along non-widening reference edges
    /// and return locals flowing directly to `return` (TYPE-14).
    fn solve_return_ref(&self) -> BTreeSet<usize> {
        Self::solve_from(&self.ref_edges, [DemandNode::Return])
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
        Self::solve_from(&self.value_edges, [DemandNode::Return])
            .into_iter()
            .filter_map(|node| match node {
                DemandNode::Local(local) => Some(local),
                _ => None,
            })
            .collect()
    }

    /// Propagate demand backward from `roots` along `edges`.
    fn solve_from(
        edges: &[(DemandNode, DemandNode)],
        roots: impl IntoIterator<Item = DemandNode>,
    ) -> BTreeSet<DemandNode> {
        let mut reached = BTreeSet::new();
        let mut work: Vec<DemandNode> = Vec::new();
        for root in roots {
            if reached.insert(root) {
                work.push(root);
            }
        }
        // Reverse adjacency lets each node be visited once per solve.
        let mut incoming: HashMap<DemandNode, Vec<DemandNode>> = HashMap::new();
        for &(src, dst) in edges {
            incoming.entry(dst).or_default().push(src);
        }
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
    /// Graph parameter indices that may be returned directly along
    /// non-widening reference paths (TYPE-14).
    returned_ref_params: BTreeSet<usize>,
    /// Graph parameter indices that may be returned along value paths (used
    /// to propagate projection/value-route demand).
    returned_value_params: BTreeSet<usize>,
    /// Node parameter indices that need both the original `REF` input and a
    /// separate value port for non-whole designation followers (FN-16, TIME-10).
    split_ref_params: BTreeSet<usize>,
}

impl CalleeRefSummary {
    /// Monotone join so fixed-point iteration over recursive graphs always
    /// converges.
    fn join_with(&mut self, other: &Self) -> bool {
        let before = (
            self.ref_params.len(),
            self.projected_params.len(),
            self.returned_ref_params.len(),
            self.returned_value_params.len(),
            self.split_ref_params.len(),
        );
        self.ref_params.extend(other.ref_params.iter().copied());
        self.projected_params
            .extend(other.projected_params.iter().copied());
        self.returned_ref_params
            .extend(other.returned_ref_params.iter().copied());
        self.returned_value_params
            .extend(other.returned_value_params.iter().copied());
        self.split_ref_params
            .extend(other.split_ref_params.iter().copied());
        before
            != (
                self.ref_params.len(),
                self.projected_params.len(),
                self.returned_ref_params.len(),
                self.returned_value_params.len(),
                self.split_ref_params.len(),
            )
    }
}

/// Key identifying a callable whose [`CalleeRefSummary`] is memoized.
#[derive(Clone, Copy, Hash, PartialEq, Eq, PartialOrd, Ord)]
enum CalleeKey {
    Declared(usize, usize),
    /// Keyed by the borrowed `Instance` address for this pass only.
    Instance(usize),
    /// Keyed by the borrowed `AnonymousFunction` address for this pass only.
    Anonymous(usize),
}

/// Computes [`CalleeRefSummary`] values across modules, instances, and
/// recursive call cycles via monotone fixed-point iteration.
struct RefUseAnalysis<'a> {
    program: &'a Program,
    instances: &'a Instances,
    memo: HashMap<CalleeKey, CalleeRefSummary>,
    stable: BTreeSet<CalleeKey>,
    active: BTreeSet<CalleeKey>,
    iteration_done: BTreeSet<CalleeKey>,
    cycle_read: bool,
    changed: bool,
}

impl<'a> RefUseAnalysis<'a> {
    fn new(program: &'a Program, instances: &'a Instances) -> Self {
        Self {
            program,
            instances,
            memo: HashMap::new(),
            stable: BTreeSet::new(),
            active: BTreeSet::new(),
            iteration_done: BTreeSet::new(),
            cycle_read: false,
            changed: false,
        }
    }

    fn analyse_branch(&mut self, locals: &[Local], branch: &Branch) -> RouteDemands {
        let mut demand = DemandGraph::default();
        let scope = demand.fresh_scope();
        self.collect_steps(&branch.body.steps, scope, locals, &[], &mut demand);
        for source in branch.sources.iter().flatten() {
            self.collect_hir_expr(source, None, None, locals, None, false, &mut demand);
        }
        demand.solve_uses()
    }

    fn lowered_callee_summary(&mut self, call: &Call) -> CalleeRefSummary {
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
        callee: &Callee,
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
        if !is_temporal {
            return CalleeRefSummary::default();
        }
        let Some(Detail::Callable(signature)) = decl_module.details.get(declaration) else {
            return CalleeRefSummary::default();
        };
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

    fn anonymous_summary(&mut self, function: &AnonymousFunction) -> CalleeRefSummary {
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
        body: Option<&Body>,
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

    fn compute_callable(
        &mut self,
        signature: &Signature,
        phase: Option<Phase>,
        body: Option<&Body>,
    ) -> CalleeRefSummary {
        let mut summary = CalleeRefSummary::default();
        if phase == Some(Phase::Graph) {
            if let Some(body) = body {
                let mut demand = DemandGraph::default();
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
                }
            }
            return summary;
        }
        for (index, param) in signature.parameters.iter().enumerate() {
            if !param.constant && param.reference {
                summary.ref_params.insert(index);
            }
        }
        if signature.reference
            && let Some(body) = body
        {
            // A node whose `ref` result follows an ordinary parameter whole
            // binds that parameter to an internal reference follower input;
            // non-whole followers (`Position`, `Field`, `Element`, `Key`) read
            // the structural value route instead (FN-16).
            for (local, how, _) in designations(&body.locals, Some(signature), &body.statements) {
                if local < signature.parameters.len() {
                    if how == Designated::Whole {
                        if !is_reference(&body.locals, Some(signature), local) {
                            summary.ref_params.insert(local);
                        }
                    } else {
                        summary.projected_params.insert(local);
                    }
                }
            }
            if phase == Some(Phase::Node) {
                summary
                    .split_ref_params
                    .extend(node_split_ref_params(signature, body));
            }
        }
        summary
    }

    fn collect_steps(
        &mut self,
        steps: &[Step],
        scope: usize,
        locals: &[Local],
        inputs: &[Option<DemandNode>],
        demand: &mut DemandGraph,
    ) {
        for step in steps {
            match step {
                Step::Wire(wire) => self.collect_wire(wire, scope, locals, inputs, demand),
                Step::Selection(selection) => {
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
                        let branch_scope = demand.fresh_scope();
                        self.collect_steps(
                            &branch.body.steps,
                            branch_scope,
                            locals,
                            inputs,
                            demand,
                        );
                        for (source, &target) in branch.sources.iter().zip(&targets) {
                            if let Some(expr) = source {
                                self.collect_hir_expr(
                                    expr, target, target, locals, None, false, demand,
                                );
                            }
                        }
                        if !matches!(branch.key, crate::selection::Key::Unmatched) {
                            paths.push(std::mem::take(&mut demand.bindings));
                        }
                    }
                    demand.join(&paths);
                }
                Step::Each(each) => self.collect_each(each, scope, locals, inputs, demand),
                Step::KeyedMap(map) => {
                    // Only whole/captured inputs forward the parent endpoint;
                    // split inputs bind an element of the collection.
                    let mapped: Vec<Option<DemandNode>> = map
                        .inputs
                        .iter()
                        .map(|input| match &input.source {
                            MapSource::Whole(parent) => {
                                parent.binding.from.as_ref().ok().and_then(|op| {
                                    self.operand_node(op, scope, locals, inputs, demand)
                                })
                            }
                            MapSource::Captured(Ok(op)) => {
                                self.operand_node(op, scope, locals, inputs, demand)
                            }
                            MapSource::Key
                            | MapSource::Split(_)
                            | MapSource::Configured(_)
                            | MapSource::Captured(Err(_)) => None,
                        })
                        .collect();
                    let child_scope = demand.fresh_scope();
                    self.collect_steps(&map.child.steps, child_scope, locals, &mapped, demand);
                }
                Step::Reduction(fold) => {
                    let mut mapped: Vec<Option<DemandNode>> = vec![None, None];
                    mapped.extend(fold.captures.iter().map(|binding| {
                        binding
                            .from
                            .as_ref()
                            .ok()
                            .and_then(|op| self.operand_node(op, scope, locals, inputs, demand))
                    }));
                    let child_scope = demand.fresh_scope();
                    self.collect_steps(&fold.child.steps, child_scope, locals, &mapped, demand);
                }
                Step::Hir(stmt) => self.collect_hir_stmt(stmt, locals, None, false, demand),
            }
        }
    }

    // EXPR-16: a half-open range with reversed bounds is empty.
    fn range_count(&self, lower: &Expr, upper: &Expr) -> Option<u64> {
        let start = self.program.range_bound(lower, &[])?;
        let end = self.program.range_bound(upper, &[])?;
        Some(if start < end { start.abs_diff(end) } else { 0 })
    }

    fn pass_count(&self, sequence: &Expr) -> Option<u64> {
        match &sequence.kind {
            ExprKind::Range { lower, upper } => self.range_count(lower, upper),
            ExprKind::Sequence(entries) => Some(entries.len() as u64),
            ExprKind::Pairs(entries) => Some(entries.len() as u64),
            _ => {
                let Type::List { size, .. } = &sequence.ty else {
                    return None;
                };
                let ConstantValue::Int(count) = crate::types::fixed_list_size(size.as_ref())?.value
                else {
                    return None;
                };
                u64::try_from(count).ok()
            }
        }
    }

    fn collect_each(
        &mut self,
        each: &Each,
        scope: usize,
        locals: &[Local],
        inputs: &[Option<DemandNode>],
        demand: &mut DemandGraph,
    ) {
        match &each.over {
            Over::Positions { list, .. } | Over::Values(list) => {
                // CTRL-15: fixed-list iteration emits `element_port` on the
                // sequence, so it requires the value route.
                let proj = demand.fresh_node();
                demand.seed_proj(proj);
                self.collect_hir_expr(list, None, Some(proj), locals, None, false, demand);
            }
            Over::Children { list: Ok(op), .. } => {
                if let Some(node) = self.operand_node(op, scope, locals, inputs, demand) {
                    demand.seed_proj(node);
                }
            }
            Over::Children { list: Err(_), .. } => {}
            Over::Range { lower, upper } => {
                for bound in [lower, upper] {
                    self.collect_hir_expr(bound, None, None, locals, None, false, demand);
                }
            }
        }
        let count = match &each.over {
            Over::Range { lower, upper } => self.range_count(lower, upper),
            Over::Positions { count, .. } => Some(*count),
            Over::Children { count, .. } => u64::try_from(*count).ok(),
            Over::Values(list) => self.pass_count(list),
        };
        demand.passes(count, &each.rebound, |demand| {
            let pass_scope = demand.fresh_scope();
            self.collect_steps(&each.pass, pass_scope, locals, inputs, demand);
            if let Some(entry) = &each.entry {
                self.operand_node(&entry.from, pass_scope, locals, inputs, demand);
            }
        });
    }

    fn collect_wire(
        &mut self,
        wire: &wire::Wire,
        scope: usize,
        locals: &[Local],
        inputs: &[Option<DemandNode>],
        demand: &mut DemandGraph,
    ) {
        if let Some(Output::Value { name, ty }) = &wire.gives {
            demand
                .temp_nullable
                .insert((scope, name.0), is_nullable_type(ty));
        }
        let write = match (&wire.gives, wire.assignment) {
            (Some(Output::Var(local)), Some(at)) => Some((*local, demand.write(*local, at))),
            _ => None,
        };
        let target = write.map(|(_, node)| node).or_else(|| {
            wire.gives
                .as_ref()
                .and_then(|out| output_target(out, scope))
        });
        match &wire.what {
            Wired::Call { call, .. } => {
                let summary = self.lowered_callee_summary(call);
                for (_, input) in call.evaluation_order() {
                    let Ok(op) = &input.from else {
                        continue;
                    };
                    let node = self.operand_node(op, scope, locals, inputs, demand);
                    if let Some(node) = node {
                        let need_ref = summary.ref_params.contains(&input.parameter)
                            && (!summary.projected_params.contains(&input.parameter)
                                || summary.split_ref_params.contains(&input.parameter));
                        if need_ref {
                            demand.seed_ref(node);
                        }
                        if summary.projected_params.contains(&input.parameter) {
                            demand.seed_proj(node);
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
            Wired::Alias { of: Ok(op), .. } => {
                let node = self.operand_node(op, scope, locals, inputs, demand);
                if let (Some(dst), Some(src)) = (target, node) {
                    demand.both_edge(src, dst);
                }
            }
            Wired::View { of: Ok(op), ty, .. } => {
                let node = self.operand_node(op, scope, locals, inputs, demand);
                let widens = is_nullable_type(ty) && !operand_nullable(op, scope, locals, demand);
                if let Some(src) = node {
                    if widens {
                        // TYPE-14: widening stops reference demand and needs
                        // the plain value route for the nullable-target path.
                        demand.seed_proj(src);
                    } else if let Some(dst) = target {
                        if can_wrap_ref(ty) {
                            demand.ref_edge(src, dst);
                        }
                        demand.value_edge(src, dst);
                    }
                }
            }
            Wired::Capture { capture, .. } => {
                let mapped: Vec<Option<DemandNode>> = capture
                    .inputs
                    .iter()
                    .map(|input| {
                        input
                            .from
                            .as_ref()
                            .ok()
                            .and_then(|op| self.operand_node(op, scope, locals, inputs, demand))
                    })
                    .collect();
                let child_scope = demand.fresh_scope();
                self.collect_steps(&capture.child.steps, child_scope, locals, &mapped, demand);
            }
            Wired::Lifted { lifted, .. } => {
                for (_, input) in lifted.call.evaluation_order() {
                    if let Ok(op) = &input.from {
                        self.operand_node(op, scope, locals, inputs, demand);
                    }
                }
            }
            Wired::Child { of, by, .. } => {
                if let Ok(op) = of
                    && let Some(node) = self.operand_node(op, scope, locals, inputs, demand)
                {
                    demand.seed_proj(node);
                }
                if let wire::Selector::At(index) = by.as_ref() {
                    self.collect_hir_expr(index, None, None, locals, None, false, demand);
                }
            }
            Wired::Read { of, other, .. } => {
                if let Ok(op) = of {
                    self.operand_node(op, scope, locals, inputs, demand);
                }
                if let Some(Ok(op)) = other {
                    self.operand_node(op, scope, locals, inputs, demand);
                }
            }
            Wired::Captured { capture, .. } => {
                self.operand_node(capture, scope, locals, inputs, demand);
            }
            Wired::Constant { value, .. } => {
                self.operand_node(value, scope, locals, inputs, demand);
            }
            Wired::Made { .. }
            | Wired::Alias { of: Err(_), .. }
            | Wired::View { of: Err(_), .. }
            | Wired::Silent { .. } => {}
        }
        if let Some((local, node)) = write {
            demand.bindings.insert(local, node);
        }
    }

    fn operand_node(
        &mut self,
        operand: &Operand,
        scope: usize,
        locals: &[Local],
        inputs: &[Option<DemandNode>],
        demand: &mut DemandGraph,
    ) -> Option<DemandNode> {
        match operand {
            Operand::Local { local, .. } => Some(demand.read(*local)),
            Operand::Temp { name, .. } => Some(DemandNode::Temp(scope, name.0)),
            Operand::Input { index, .. } => inputs.get(*index).copied().flatten(),
            Operand::Hir { value, .. } => {
                // CTRL-1, CTRL-13, FN-16, TIME-10: propagate reference and
                // value-route demand into wiring-time choices so both arms
                // preserve dual routes when passed to a `ref` or split input.
                let node = demand.fresh_node();
                self.collect_hir_expr(value, Some(node), Some(node), locals, None, false, demand);
                Some(node)
            }
            Operand::Value { value, .. } => {
                self.collect_hir_expr(value, None, None, &[], None, false, demand);
                None
            }
            Operand::Default { .. } | Operand::Null { .. } => None,
        }
    }

    fn collect_hir_stmts(
        &mut self,
        stmts: &[Stmt],
        locals: &[Local],
        result_type: Option<&Type>,
        track_return: bool,
        demand: &mut DemandGraph,
    ) {
        for stmt in stmts {
            self.collect_hir_stmt(stmt, locals, result_type, track_return, demand);
        }
    }

    fn collect_hir_stmt(
        &mut self,
        stmt: &Stmt,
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
                    demand.bindings.insert(*local, target);
                } else {
                    demand.bindings.remove(local);
                }
            }
            Stmt::Expr(value) => {
                self.collect_hir_expr(value, None, None, locals, result_type, track_return, demand);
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
                    let ret = track_return.then_some(DemandNode::Return);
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
                demand.passes(self.pass_count(sequence), &rebound, |demand| {
                    self.collect_hir_stmts(body, locals, result_type, track_return, demand);
                });
            }
            Stmt::While {
                condition, body, ..
            } => {
                // CTRL-15: even a zero-pass while tests its condition.
                // Only the body exit flows back to the next condition.
                if condition.as_ref().is_some_and(|expr| {
                    matches!(
                        expr.kind,
                        ExprKind::Literal(hgl_analyser::hir::Value::Bool(false))
                    )
                }) {
                    return;
                }
                let rebound = crate::graphs::assigned_outside(body, condition.as_ref());
                let headers = demand.loop_headers(&rebound);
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
                let exit: Vec<_> = rebound
                    .iter()
                    .map(|&local| (local, demand.read(local)))
                    .collect();
                self.collect_hir_stmts(body, locals, result_type, track_return, demand);
                if !crate::graphs::always_returns(self.program, body) {
                    demand.back_edges(&headers);
                }
                demand.bindings.extend(exit);
            }
            Stmt::Switch {
                selector,
                cases,
                default,
                ..
            } => {
                self.collect_hir_expr(selector, None, None, locals, result_type, false, demand);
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
                    if !crate::graphs::always_returns(self.program, &case.body) {
                        paths.push(std::mem::take(&mut demand.bindings));
                    }
                }
                demand.bindings = entry;
                if let Some(default) = default {
                    self.collect_hir_stmts(default, locals, result_type, track_return, demand);
                    if !crate::graphs::always_returns(self.program, default) {
                        paths.push(std::mem::take(&mut demand.bindings));
                    }
                }
                // CTRL-6: an unmatched selector fails, so it cannot
                // contribute a binding to a later read.
                demand.join(&paths);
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
    }

    /// Visits each reachable HIR expression once, forwarding `ref_target`
    /// along non-widening reference paths and `value_target` along value-route
    /// and return paths.
    #[allow(clippy::too_many_arguments)]
    fn collect_hir_expr(
        &mut self,
        expr: &Expr,
        ref_target: Option<DemandNode>,
        value_target: Option<DemandNode>,
        locals: &[Local],
        result_type: Option<&Type>,
        track_return: bool,
        demand: &mut DemandGraph,
    ) {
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
            }
            ExprKind::Block { statements, value } => {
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
                self.collect_hir_expr(condition, None, None, locals, result_type, false, demand);
                let entry = demand.bindings.clone();
                let mut paths = Vec::new();
                for arm in [Some(then.as_ref()), otherwise.as_deref()] {
                    demand.bindings.clone_from(&entry);
                    if let Some(arm) = arm {
                        self.collect_hir_expr(
                            arm,
                            ref_target,
                            value_target,
                            locals,
                            result_type,
                            track_return,
                            demand,
                        );
                        if crate::graphs::expression_always_returns(self.program, arm) {
                            continue;
                        }
                    }
                    paths.push(std::mem::take(&mut demand.bindings));
                }
                demand.join(&paths);
            }
            ExprKind::Widen(inner) => {
                // TYPE-14: stop backward reference demand at nullable widening.
                let val = value_target.unwrap_or_else(|| demand.fresh_node());
                demand.seed_proj(val);
                self.collect_hir_expr(inner, None, Some(val), locals, result_type, false, demand);
            }
            ExprKind::Field { base, .. } | ExprKind::DeferredMember { base, .. } => {
                let proj = demand.fresh_node();
                demand.seed_proj(proj);
                self.collect_hir_expr(base, None, Some(proj), locals, result_type, false, demand);
            }
            ExprKind::Index { base, index } => {
                let proj = demand.fresh_node();
                demand.seed_proj(proj);
                self.collect_hir_expr(base, None, Some(proj), locals, result_type, false, demand);
                self.collect_hir_expr(index, None, None, locals, result_type, false, demand);
            }
            ExprKind::StaticCallable(callee) => {
                if let Callee::Anonymous(function) = callee.as_ref()
                    && !function.template.value
                {
                    let summary = self.anonymous_summary(function);
                    let base = function.template.parameters.len();
                    for (offset, &local) in function.captures.iter().enumerate() {
                        let param = base + offset;
                        if summary.ref_params.contains(&param)
                            && !summary.projected_params.contains(&param)
                        {
                            demand.seed_ref(demand.read(local));
                        }
                        if summary.projected_params.contains(&param) {
                            demand.seed_proj(demand.read(local));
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
                let (summary, instance, signature) = self.hir_callee_summary(callee, arguments);
                let arg_param = |arg: &Argument| {
                    instance.map_or_else(
                        || arg.parameter.filter(|_| arg.pack.is_none()),
                        |item| item.parameter(arg),
                    )
                };
                for arg in arguments {
                    let (mut arg_ref, mut arg_val) = (None, None);
                    if let Some(param) = arg_param(arg) {
                        let widens = arg.value.widened
                            || signature
                                .and_then(|sig| sig.parameters.get(param))
                                .is_some_and(|p| is_nullable_widening(&arg.value.ty, &p.ty));
                        let need_ref = !widens
                            && summary.ref_params.contains(&param)
                            && (!summary.projected_params.contains(&param)
                                || summary.split_ref_params.contains(&param));
                        let need_proj = widens || summary.projected_params.contains(&param);
                        let need_ret_ref = !widens && summary.returned_ref_params.contains(&param);
                        let need_ret_val = summary.returned_value_params.contains(&param);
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
                        if need_proj || (need_ret_val && value_target.is_some()) {
                            let node = demand.fresh_node();
                            if need_proj {
                                demand.seed_proj(node);
                            }
                            if need_ret_val && let Some(dst) = value_target {
                                demand.value_edge(node, dst);
                            }
                            arg_val = Some(node);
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
                        if summary.ref_params.contains(&param)
                            && !summary.projected_params.contains(&param)
                        {
                            demand.seed_ref(node);
                        }
                        if summary.projected_params.contains(&param) {
                            demand.seed_proj(node);
                        }
                        if summary.returned_ref_params.contains(&param)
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
                if let Some(text) = text {
                    for conversion in text.conversions.iter().flatten() {
                        self.collect_hir_expr(
                            conversion,
                            None,
                            None,
                            locals,
                            result_type,
                            false,
                            demand,
                        );
                    }
                }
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
                if let Some(text) = text {
                    for conversion in text.conversions.iter().flatten() {
                        self.collect_hir_expr(
                            conversion,
                            None,
                            None,
                            locals,
                            result_type,
                            false,
                            demand,
                        );
                    }
                }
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
            | ExprKind::Unread => {}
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
            | ExprKind::Payload { result: inner, .. }
            | ExprKind::ErrorPart { base: inner, .. }
            | ExprKind::Raised { result: inner, .. }
            | ExprKind::OrNull { result: inner, .. }
            | ExprKind::NullRead { value: inner, .. }
            | ExprKind::PresentChild(inner)
            | ExprKind::Capture(inner)
            | ExprKind::Captured { capture: inner, .. }
            | ExprKind::ChildEndpoint { child: inner, .. }
            | ExprKind::ChildEndpointOf(inner)
            | ExprKind::CheckedChild { read: inner, .. }
            | ExprKind::CheckedWindow(inner)
            | ExprKind::CheckedWhole(inner)
            | ExprKind::CheckedDelta(inner)
            | ExprKind::Publications(inner) => {
                self.collect_hir_expr(inner, None, None, locals, result_type, false, demand);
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
                demand.passes(self.pass_count(sequence), &rebound, |demand| {
                    self.collect_hir_expr(entry, None, None, locals, result_type, false, demand);
                });
            }
            ExprKind::Binary {
                operator,
                left,
                right,
                ..
            } => {
                // EXPR-6: connected operators are calls. A scalar Boolean
                // connective can reach its successor without visiting the RHS.
                self.collect_hir_expr(left, None, None, locals, result_type, false, demand);
                if crate::graphs::always_evaluates_right(*operator, left) {
                    self.collect_hir_expr(right, None, None, locals, result_type, false, demand);
                } else if !matches!(left.kind, ExprKind::Literal(_)) {
                    let skipped = demand.bindings.clone();
                    self.collect_hir_expr(right, None, None, locals, result_type, false, demand);
                    if crate::graphs::expression_always_returns(self.program, right) {
                        demand.bindings = skipped;
                    } else {
                        let evaluated = std::mem::take(&mut demand.bindings);
                        demand.join(&[skipped, evaluated]);
                    }
                }
            }
            ExprKind::Range {
                lower: left,
                upper: right,
            }
            | ExprKind::TraceCompare { left, right, .. } => {
                self.collect_hir_expr(left, None, None, locals, result_type, false, demand);
                self.collect_hir_expr(right, None, None, locals, result_type, false, demand);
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
/// routes in a single parameter slot.
fn unchanged_return_param(
    program: &Program,
    instances: &Instances,
    call: &Call,
    summary: &CalleeRefSummary,
) -> Option<UnchangedReturn> {
    if !call.publishes.is_empty() {
        return None;
    }
    let mut analysis = UnchangedReturnAnalysis::new(program, instances);
    let target = match &call.callee {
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
    }?;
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
        if expr.widened {
            return None;
        }
        match &expr.kind {
            ExprKind::Local(local) => aliases.get(local).copied(),
            ExprKind::Block {
                statements,
                value: Some(tail),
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
        Operand::Hir { value, .. } | Operand::Value { value, .. } => is_nullable_type(&value.ty),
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
    use crate::tests::{body, program};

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
        let mut analysis = RefUseAnalysis::new(&program, &instances);
        let mut demand = DemandGraph::default();
        analysis.collect_hir_stmts(&body.statements, &body.locals, None, false, &mut demand);
        assert_eq!(demand.writes.len(), loops);
        // Per loop: initializer, assignment, entry and back edge in each graph.
        assert!(demand.ref_edges.len() <= 4 * loops);
        assert!(demand.value_edges.len() <= 4 * loops);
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

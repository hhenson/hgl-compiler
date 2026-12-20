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
use hgl_analyser::{DeclarationKind, Detail, Phase, Program, Role, Signature, Type};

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
    /// Subset of [`Self::preserved`] that is also projected into a child
    /// (struct field, tuple position, or collection element) inside the
    /// selection, so the branch boundary must keep a value route beside the
    /// reference route.
    pub projected: BTreeSet<usize>,
    /// Per-branch subset of [`Self::projected`] that the branch itself
    /// projects (directly or through a called graph). A branch outside this
    /// set can bind its local directly to the reference route.
    pub branch_projected: Vec<BTreeSet<usize>>,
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
    let mut branch_results = Vec::with_capacity(selection.branches.len());
    let mut preserved = BTreeSet::new();
    let mut projected = BTreeSet::new();
    for branch in &selection.branches {
        let (branch_ref, branch_proj) = analysis.analyse_branch(locals, branch);
        for &local in &selection.captures.inputs {
            if branch_ref.contains(&local) && can_wrap_ref(&locals[local].ty) {
                preserved.insert(local);
            }
        }
        branch_results.push(branch_proj);
    }
    let mut branch_projected = Vec::with_capacity(selection.branches.len());
    for branch_proj in branch_results {
        let proj: BTreeSet<usize> = preserved
            .iter()
            .copied()
            .filter(|local| branch_proj.contains(local))
            .collect();
        projected.extend(proj.iter().copied());
        branch_projected.push(proj);
    }
    SwitchReferences {
        preserved,
        projected,
        branch_projected,
    }
}

/// Runtime parameter indices of `call` that should receive a dual-routed
/// local's reference route instead of its value route: parameters that may
/// flow to a reference input and are not also projected by the callee
/// (CTRL-2, TIME-10, FN-16).
pub fn call_ref_params(program: &Program, instances: &Instances, call: &Call) -> BTreeSet<usize> {
    let mut analysis = RefUseAnalysis::new(program, instances);
    let summary = analysis.lowered_callee_summary(call);
    summary
        .ref_params
        .difference(&summary.projected_params)
        .copied()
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
    /// A body local index.
    Local(usize),
    /// A lowered temporary scoped by `(scope_id, temp_id)` so sibling
    /// branches and nested selections cannot collide on `Temp(0)`.
    Temp(usize, u32),
    /// The enclosing graph's `return` position (used for `returned_params`).
    Return,
}

/// Backward demand graph carrying reference demand, projection demand, and
/// return-forwarding edges in a single pass.
#[derive(Default)]
struct DemandGraph {
    next_scope: usize,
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

    /// Propagate reference demand backward and return demanded locals.
    fn solve_ref(&self) -> BTreeSet<usize> {
        Self::solve_from(&self.ref_edges, self.ref_seeds.iter().copied())
            .into_iter()
            .filter_map(|node| match node {
                DemandNode::Local(local) => Some(local),
                _ => None,
            })
            .collect()
    }

    /// Propagate projection demand backward and return projected locals.
    fn solve_proj(&self) -> BTreeSet<usize> {
        Self::solve_from(&self.value_edges, self.proj_seeds.iter().copied())
            .into_iter()
            .filter_map(|node| match node {
                DemandNode::Local(local) => Some(local),
                _ => None,
            })
            .collect()
    }

    /// Propagate return demand backward and return locals flowing to `return`.
    fn solve_return(&self) -> BTreeSet<usize> {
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
    /// Parameter indices that may be projected into a child inside a graph.
    projected_params: BTreeSet<usize>,
    /// Graph parameter indices that may be returned directly as the result.
    returned_params: BTreeSet<usize>,
}

impl CalleeRefSummary {
    /// Monotone join so fixed-point iteration over recursive graphs always
    /// converges.
    fn join_with(&mut self, other: &Self) -> bool {
        let before = (
            self.ref_params.len(),
            self.projected_params.len(),
            self.returned_params.len(),
        );
        self.ref_params.extend(other.ref_params.iter().copied());
        self.projected_params
            .extend(other.projected_params.iter().copied());
        self.returned_params
            .extend(other.returned_params.iter().copied());
        before
            != (
                self.ref_params.len(),
                self.projected_params.len(),
                self.returned_params.len(),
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

    fn analyse_branch(
        &mut self,
        locals: &[Local],
        branch: &Branch,
    ) -> (BTreeSet<usize>, BTreeSet<usize>) {
        let mut demand = DemandGraph::default();
        let scope = demand.fresh_scope();
        self.collect_steps(&branch.body.steps, scope, locals, &[], &mut demand);
        for source in branch.sources.iter().flatten() {
            self.collect_hir_expr(source, None, None, false, &mut demand);
        }
        (demand.solve_ref(), demand.solve_proj())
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
                self.collect_hir_stmts(&body.statements, true, &mut demand);
                let ref_locals = demand.solve_ref();
                let proj_locals = demand.solve_proj();
                let returned_locals = demand.solve_return();
                for (index, param) in signature.parameters.iter().enumerate() {
                    if param.constant {
                        continue;
                    }
                    if can_wrap_ref(&param.ty) {
                        if ref_locals.contains(&index) {
                            summary.ref_params.insert(index);
                        }
                        if returned_locals.contains(&index) {
                            summary.returned_params.insert(index);
                        }
                    }
                    if proj_locals.contains(&index) {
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
            // binds that parameter to an internal reference follower input.
            for (local, how, _) in designations(&body.locals, Some(signature), &body.statements) {
                if how == Designated::Whole
                    && !is_reference(&body.locals, Some(signature), local)
                    && local < signature.parameters.len()
                {
                    summary.ref_params.insert(local);
                }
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
                        .map(|output| output_target(output, scope))
                        .collect();
                    for branch in &selection.branches {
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
                                self.collect_hir_expr(expr, target, target, false, demand);
                            }
                        }
                    }
                }
                Step::Each(each) => self.collect_each(each, scope, locals, inputs, demand),
                Step::KeyedMap(map) => {
                    // Only whole/captured inputs forward the parent endpoint;
                    // split inputs bind an element of the collection.
                    let mapped: Vec<Option<DemandNode>> = map
                        .inputs
                        .iter()
                        .map(|input| match &input.source {
                            MapSource::Whole(parent) => parent
                                .binding
                                .from
                                .as_ref()
                                .ok()
                                .and_then(|op| self.operand_node(op, scope, inputs, demand)),
                            MapSource::Captured(Ok(op)) => {
                                self.operand_node(op, scope, inputs, demand)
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
                            .and_then(|op| self.operand_node(op, scope, inputs, demand))
                    }));
                    let child_scope = demand.fresh_scope();
                    self.collect_steps(&fold.child.steps, child_scope, locals, &mapped, demand);
                }
                Step::Hir(stmt) => self.collect_hir_stmt(stmt, false, demand),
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
                self.collect_hir_expr(list, None, None, false, demand);
            }
            Over::Children { list: Ok(op), .. } => {
                self.operand_node(op, scope, inputs, demand);
            }
            Over::Children { list: Err(_), .. } | Over::Range { .. } => {}
        }
        let pass_scope = demand.fresh_scope();
        self.collect_steps(&each.pass, pass_scope, locals, inputs, demand);
    }

    fn collect_wire(
        &mut self,
        wire: &wire::Wire,
        scope: usize,
        locals: &[Local],
        inputs: &[Option<DemandNode>],
        demand: &mut DemandGraph,
    ) {
        let target = wire
            .gives
            .as_ref()
            .and_then(|out| output_target(out, scope));
        match &wire.what {
            Wired::Call { call, .. } => {
                let summary = self.lowered_callee_summary(call);
                for input in &call.inputs {
                    let Ok(op) = &input.from else {
                        continue;
                    };
                    let node = self.operand_node(op, scope, inputs, demand);
                    if let Some(node) = node {
                        if summary.ref_params.contains(&input.parameter) {
                            demand.seed_ref(node);
                        }
                        if summary.projected_params.contains(&input.parameter) {
                            demand.seed_proj(node);
                        }
                        if let Some(dst) = target
                            && summary.returned_params.contains(&input.parameter)
                        {
                            demand.both_edge(node, dst);
                        }
                    }
                }
            }
            Wired::Alias { of: Ok(op), .. } => {
                let node = self.operand_node(op, scope, inputs, demand);
                if let (Some(dst), Some(src)) = (target, node) {
                    demand.both_edge(src, dst);
                }
            }
            Wired::View { of: Ok(op), ty, .. } => {
                if let Some(Output::Value { name, .. }) = &wire.gives {
                    demand
                        .temp_nullable
                        .insert((scope, name.0), is_nullable_type(ty));
                }
                let node = self.operand_node(op, scope, inputs, demand);
                let widens = is_nullable_type(ty) && !operand_nullable(op, scope, locals, demand);
                if let (Some(dst), Some(src)) = (target, node) {
                    if can_wrap_ref(ty) && !widens {
                        demand.ref_edge(src, dst);
                    }
                    demand.value_edge(src, dst);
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
                            .and_then(|op| self.operand_node(op, scope, inputs, demand))
                    })
                    .collect();
                let child_scope = demand.fresh_scope();
                self.collect_steps(&capture.child.steps, child_scope, locals, &mapped, demand);
            }
            Wired::Lifted { lifted, .. } => {
                for input in &lifted.call.inputs {
                    if let Ok(op) = &input.from {
                        self.operand_node(op, scope, inputs, demand);
                    }
                }
            }
            Wired::Child { of, by, .. } => {
                if let Ok(op) = of
                    && let Some(node) = self.operand_node(op, scope, inputs, demand)
                {
                    demand.seed_proj(node);
                }
                if let wire::Selector::At(index) = by.as_ref() {
                    self.collect_hir_expr(index, None, None, false, demand);
                }
            }
            Wired::Read { of, other, .. } => {
                if let Ok(op) = of {
                    self.operand_node(op, scope, inputs, demand);
                }
                if let Some(Ok(op)) = other {
                    self.operand_node(op, scope, inputs, demand);
                }
            }
            Wired::Captured { capture, .. } => {
                self.operand_node(capture, scope, inputs, demand);
            }
            Wired::Constant { value, .. } => {
                self.operand_node(value, scope, inputs, demand);
            }
            Wired::Made { .. }
            | Wired::Alias { of: Err(_), .. }
            | Wired::View { of: Err(_), .. }
            | Wired::Silent { .. } => {}
        }
    }

    fn operand_node(
        &mut self,
        operand: &Operand,
        scope: usize,
        inputs: &[Option<DemandNode>],
        demand: &mut DemandGraph,
    ) -> Option<DemandNode> {
        match operand {
            Operand::Local { local, .. } => Some(DemandNode::Local(*local)),
            Operand::Temp { name, .. } => Some(DemandNode::Temp(scope, name.0)),
            Operand::Input { index, .. } => inputs.get(*index).copied().flatten(),
            Operand::Hir { value, .. } | Operand::Value { value, .. } => {
                self.collect_hir_expr(value, None, None, false, demand);
                None
            }
            Operand::Default { .. } | Operand::Null { .. } => None,
        }
    }

    fn collect_hir_stmts(&mut self, stmts: &[Stmt], track_return: bool, demand: &mut DemandGraph) {
        for stmt in stmts {
            self.collect_hir_stmt(stmt, track_return, demand);
        }
    }

    fn collect_hir_stmt(&mut self, stmt: &Stmt, track_return: bool, demand: &mut DemandGraph) {
        match stmt {
            Stmt::Declare {
                local,
                value: Some(value),
            } => {
                let target = Some(DemandNode::Local(*local));
                self.collect_hir_expr(value, target, target, track_return, demand);
            }
            Stmt::Assign {
                local,
                operator: None,
                value,
                ..
            } => {
                let target = Some(DemandNode::Local(*local));
                self.collect_hir_expr(value, target, target, track_return, demand);
            }
            Stmt::Assign { value, .. } | Stmt::Expr(value) => {
                self.collect_hir_expr(value, None, None, track_return, demand);
            }
            Stmt::Return {
                value: Some(value), ..
            } => {
                let value_target = track_return.then_some(DemandNode::Return);
                self.collect_hir_expr(value, None, value_target, track_return, demand);
            }
            Stmt::For { sequence, body, .. } => {
                self.collect_hir_expr(sequence, None, None, false, demand);
                self.collect_hir_stmts(body, track_return, demand);
            }
            Stmt::While {
                condition, body, ..
            } => {
                if let Some(condition) = condition {
                    self.collect_hir_expr(condition, None, None, false, demand);
                }
                self.collect_hir_stmts(body, track_return, demand);
            }
            Stmt::Switch {
                selector,
                cases,
                default,
                ..
            } => {
                self.collect_hir_expr(selector, None, None, false, demand);
                for case in cases {
                    self.collect_hir_expr(&case.label, None, None, false, demand);
                    self.collect_hir_stmts(&case.body, track_return, demand);
                }
                if let Some(default) = default {
                    self.collect_hir_stmts(default, track_return, demand);
                }
            }
            Stmt::AssignPlace { place, value, .. } => {
                self.collect_hir_expr(place, None, None, false, demand);
                self.collect_hir_expr(value, None, None, false, demand);
            }
            Stmt::Assert { condition, .. } => {
                self.collect_hir_expr(condition, None, None, false, demand);
            }
            Stmt::AssertRaises { body, .. } => self.collect_hir_stmts(body, false, demand),
            Stmt::Hook {
                condition, body, ..
            } => {
                if let Some(condition) = condition {
                    self.collect_hir_expr(condition, None, None, false, demand);
                }
                self.collect_hir_stmts(body, false, demand);
            }
            Stmt::Yield { time, value, .. } => {
                self.collect_hir_expr(time, None, None, false, demand);
                self.collect_hir_expr(value, None, None, false, demand);
            }
            Stmt::Declare { value: None, .. }
            | Stmt::Return { value: None, .. }
            | Stmt::Inject { .. }
            | Stmt::Unread { .. } => {}
        }
    }

    /// Visits every HIR expression exactly once, forwarding `ref_target`
    /// along non-widening reference paths and `value_target` along projection
    /// and return paths.
    fn collect_hir_expr(
        &mut self,
        expr: &Expr,
        ref_target: Option<DemandNode>,
        value_target: Option<DemandNode>,
        track_return: bool,
        demand: &mut DemandGraph,
    ) {
        match &expr.kind {
            ExprKind::Local(local) | ExprKind::Narrowed(local) => {
                let node = DemandNode::Local(*local);
                if let Some(dst) = ref_target {
                    demand.ref_edge(node, dst);
                }
                if let Some(dst) = value_target {
                    demand.value_edge(node, dst);
                }
            }
            ExprKind::Block { statements, value } => {
                self.collect_hir_stmts(statements, track_return, demand);
                if let Some(value) = value {
                    self.collect_hir_expr(value, ref_target, value_target, track_return, demand);
                }
            }
            ExprKind::If {
                condition,
                then,
                otherwise,
                ..
            } => {
                self.collect_hir_expr(condition, None, None, false, demand);
                self.collect_hir_expr(then, ref_target, value_target, track_return, demand);
                if let Some(otherwise) = otherwise {
                    self.collect_hir_expr(
                        otherwise,
                        ref_target,
                        value_target,
                        track_return,
                        demand,
                    );
                }
            }
            ExprKind::Widen(inner) => {
                // TYPE-14: stop backward reference demand at nullable widening.
                self.collect_hir_expr(inner, None, value_target, false, demand);
            }
            ExprKind::Field { base, .. } | ExprKind::DeferredMember { base, .. } => {
                let proj = demand.fresh_node();
                demand.seed_proj(proj);
                self.collect_hir_expr(base, None, Some(proj), false, demand);
            }
            ExprKind::Index { base, index } => {
                let proj = demand.fresh_node();
                demand.seed_proj(proj);
                self.collect_hir_expr(base, None, Some(proj), false, demand);
                self.collect_hir_expr(index, None, None, false, demand);
            }
            ExprKind::StaticCallable(callee) => {
                if let Callee::Anonymous(function) = callee.as_ref()
                    && !function.template.value
                {
                    let summary = self.anonymous_summary(function);
                    let base = function.template.parameters.len();
                    for (offset, &local) in function.captures.iter().enumerate() {
                        let param = base + offset;
                        if summary.ref_params.contains(&param) {
                            demand.seed_ref(DemandNode::Local(local));
                        }
                        if summary.projected_params.contains(&param) {
                            demand.seed_proj(DemandNode::Local(local));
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
                        let need_ref = !widens && summary.ref_params.contains(&param);
                        let need_proj = summary.projected_params.contains(&param);
                        let need_ret = summary.returned_params.contains(&param);
                        // Connect a single visit's node to every demand so
                        // `tap(tap(...))` stays linear.
                        if need_ref || (need_ret && ref_target.is_some()) {
                            let node = demand.fresh_node();
                            if need_ref {
                                demand.seed_ref(node);
                            }
                            if need_ret && let Some(dst) = ref_target {
                                demand.ref_edge(node, dst);
                            }
                            arg_ref = Some(node);
                        }
                        if need_proj || (need_ret && value_target.is_some()) {
                            let node = demand.fresh_node();
                            if need_proj {
                                demand.seed_proj(node);
                            }
                            if need_ret && let Some(dst) = value_target {
                                demand.value_edge(node, dst);
                            }
                            arg_val = Some(node);
                        }
                    }
                    self.collect_hir_expr(&arg.value, arg_ref, arg_val, false, demand);
                }
                if let Callee::Anonymous(function) = callee {
                    let base = function.template.parameters.len();
                    for (offset, &local) in function.captures.iter().enumerate() {
                        let param = base + offset;
                        let node = DemandNode::Local(local);
                        if summary.ref_params.contains(&param) {
                            demand.seed_ref(node);
                        }
                        if summary.projected_params.contains(&param) {
                            demand.seed_proj(node);
                        }
                        if summary.returned_params.contains(&param) {
                            if let Some(dst) = ref_target {
                                demand.ref_edge(node, dst);
                            }
                            if let Some(dst) = value_target {
                                demand.value_edge(node, dst);
                            }
                        }
                    }
                }
                if let Some(text) = text {
                    for conversion in text.conversions.iter().flatten() {
                        self.collect_hir_expr(conversion, None, None, false, demand);
                    }
                }
            }
            ExprKind::Call {
                arguments, text, ..
            } => {
                for arg in arguments {
                    self.collect_hir_expr(&arg.value, None, None, false, demand);
                }
                if let Some(text) = text {
                    for conversion in text.conversions.iter().flatten() {
                        self.collect_hir_expr(conversion, None, None, false, demand);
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
                    self.collect_hir_expr(input, None, None, false, demand);
                }
            }
            ExprKind::DeferredNegation {
                configuration,
                operand,
                ..
            } => {
                for value in configuration.iter().filter_map(|e| e.value.as_ref()) {
                    self.collect_hir_expr(value, None, None, false, demand);
                }
                self.collect_hir_expr(operand, None, None, false, demand);
            }
            ExprKind::DeferredBinary {
                left,
                configuration,
                right,
                ..
            } => {
                self.collect_hir_expr(left, None, None, false, demand);
                for value in configuration.iter().filter_map(|e| e.value.as_ref()) {
                    self.collect_hir_expr(value, None, None, false, demand);
                }
                self.collect_hir_expr(right, None, None, false, demand);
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
                self.collect_hir_expr(inner, None, None, false, demand);
            }
            ExprKind::Binary { left, right, .. }
            | ExprKind::Range {
                lower: left,
                upper: right,
            }
            | ExprKind::ListComprehension {
                sequence: left,
                entry: right,
                ..
            }
            | ExprKind::TraceCompare { left, right, .. } => {
                self.collect_hir_expr(left, None, None, false, demand);
                self.collect_hir_expr(right, None, None, false, demand);
            }
            ExprKind::Construct { arguments, .. } | ExprKind::Delta { arguments } => {
                for argument in arguments {
                    self.collect_hir_expr(&argument.value, None, None, false, demand);
                }
            }
            ExprKind::Error { message, code } => {
                self.collect_hir_expr(message, None, None, false, demand);
                if let Some(code) = code {
                    self.collect_hir_expr(code, None, None, false, demand);
                }
            }
            ExprKind::Tuple(entries) | ExprKind::Sequence(entries) => {
                for entry in entries {
                    self.collect_hir_expr(entry, None, None, false, demand);
                }
            }
            ExprKind::Pairs(entries) => {
                for (key, value) in entries {
                    self.collect_hir_expr(key, None, None, false, demand);
                    self.collect_hir_expr(value, None, None, false, demand);
                }
            }
            ExprKind::Eval { call, config, .. } => {
                self.collect_hir_expr(call, None, None, false, demand);
                for entry in config {
                    self.collect_hir_expr(&entry.value, None, None, false, demand);
                }
            }
            ExprKind::Trace(cells) => {
                for cell in cells {
                    for part in [&cell.time, &cell.value].into_iter().flatten() {
                        self.collect_hir_expr(part, None, None, false, demand);
                    }
                }
            }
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

//! Reference-designation flow across graph selection boundaries (CTRL-2,
//! TIME-10, FN-16; core's END-10).
//!
//! Part of lowering, between the analyser and the transpilers. When a graph
//! passes a captured connection into a runtime selection (`if` or `switch`),
//! a target that stamps the connection's value schema at the branch boundary
//! turns a `ref` result into a fresh endpoint unless the parent boundary
//! preserves its designation. [`preserved_inputs`] reports which captured
//! inputs of a [`Selection`] may flow to a `ref` input or a node's whole
//! designation follower, including through local aliases, nested selections,
//! anonymous helpers, generic instances, and forwarding graphs.

use std::collections::{BTreeSet, HashMap};

use hgl_analyser::hir::{
    AnonymousFunction, Argument, Body, Callee, Expr, ExprKind, Local, Node, Stmt,
};
use hgl_analyser::{DeclarationKind, Detail, Phase, Program, Role, Signature, Type};

use crate::each::{Each, Over};
use crate::instances::{Instance, Instances};
use crate::nodes::{Designated, designations, is_reference};
use crate::selection::{Output, Selection, Step};
use crate::wire::{self, Call, MapSource, Operand, Wired, anonymous_signature};

/// Captured inputs of `selection` that may flow to a reference input (a
/// `ref` parameter or a node's whole-parameter designation follower),
/// including through aliases, nested selections, and forwarding graphs
/// (CTRL-2, TIME-10, FN-16).
///
/// The analysis is target-independent and operates solely on the lowered
/// selection and analysed program. `locals` is the enclosing graph body's
/// local table, indexed by the local IDs in `selection.captures.inputs`.
pub fn preserved_inputs(
    program: &Program,
    instances: &Instances,
    locals: &[Local],
    selection: &Selection,
) -> BTreeSet<usize> {
    let mut analysis = RefUseAnalysis::new(program, instances);
    let mut demand = DemandGraph::default();
    for branch in &selection.branches {
        let scope = demand.fresh_scope();
        analysis.collect_steps(&branch.body.steps, scope, &[], &mut demand);
        for source in branch.sources.iter().flatten() {
            analysis.collect_hir_expr(source, None, false, &mut demand);
        }
    }
    let demanded = demand.solve();
    selection
        .captures
        .inputs
        .iter()
        .copied()
        .filter(|&local| demanded.contains(&local) && can_wrap_ref(&locals[local].ty))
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

/// A node in the backward demand graph from reference inputs (and optional
/// `return` positions) to locals and temporaries.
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

/// Backward demand graph from reference inputs to locals and temporaries.
#[derive(Default)]
struct DemandGraph {
    next_scope: usize,
    /// Nodes known to be directly demanded by a reference input.
    seeds: BTreeSet<DemandNode>,
    /// Edges `(src, dst)`: if `dst` is demanded, `src` is also demanded.
    edges: Vec<(DemandNode, DemandNode)>,
}

impl DemandGraph {
    fn fresh_scope(&mut self) -> usize {
        let id = self.next_scope;
        self.next_scope += 1;
        id
    }

    fn seed(&mut self, node: DemandNode) {
        self.seeds.insert(node);
    }

    fn edge(&mut self, src: DemandNode, dst: DemandNode) {
        if src != dst {
            self.edges.push((src, dst));
        }
    }

    /// Propagate demand backward until fixed point and return demanded locals.
    fn solve(&self) -> BTreeSet<usize> {
        self.solve_from(self.seeds.iter().copied())
            .into_iter()
            .filter_map(|node| match node {
                DemandNode::Local(local) => Some(local),
                _ => None,
            })
            .collect()
    }

    /// Propagate demand backward from `roots` and return all reached nodes.
    fn solve_from(&self, roots: impl IntoIterator<Item = DemandNode>) -> BTreeSet<DemandNode> {
        let mut reached = BTreeSet::new();
        let mut work: Vec<DemandNode> = Vec::new();
        for root in roots {
            if reached.insert(root) {
                work.push(root);
            }
        }
        // Reverse adjacency lets each node be visited once per solve.
        let mut incoming: HashMap<DemandNode, Vec<DemandNode>> = HashMap::new();
        for &(src, dst) in &self.edges {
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
    /// Graph parameter indices that may be returned directly as the result.
    returned_params: BTreeSet<usize>,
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

/// Computes [`CalleeRefSummary`] values across modules and instances while
/// breaking recursive cycles cleanly.
struct RefUseAnalysis<'a> {
    program: &'a Program,
    instances: &'a Instances,
    memo: HashMap<CalleeKey, CalleeRefSummary>,
    visiting: BTreeSet<CalleeKey>,
}

impl<'a> RefUseAnalysis<'a> {
    fn new(program: &'a Program, instances: &'a Instances) -> Self {
        Self {
            program,
            instances,
            memo: HashMap::new(),
            visiting: BTreeSet::new(),
        }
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
    ) -> (CalleeRefSummary, Option<&'a Instance>) {
        match callee {
            Callee::Anonymous(function) => {
                let summary = if function.template.value {
                    CalleeRefSummary::default()
                } else {
                    self.anonymous_summary(function)
                };
                (summary, None)
            }
            _ => {
                let Some((module, declaration)) = callee.declaration() else {
                    return (CalleeRefSummary::default(), None);
                };
                if self.instances.instanced_call(self.program, callee)
                    && let Some(instance) =
                        self.instances.find_call(self.program, callee, arguments)
                {
                    return (self.instance_summary(instance), Some(instance));
                }
                (self.declared_summary(module, declaration), None)
            }
        }
    }

    fn declared_summary(&mut self, module: usize, declaration: usize) -> CalleeRefSummary {
        let key = CalleeKey::Declared(module, declaration);
        if let Some(cached) = self.memo.get(&key) {
            return cached.clone();
        }
        if !self.visiting.insert(key) {
            return CalleeRefSummary::default();
        }
        let decl_module = &self.program.modules[module];
        let is_temporal = matches!(
            decl_module.declarations[declaration].kind,
            DeclarationKind::Function(Role::Temporal)
                | DeclarationKind::Implementation(Role::Temporal, _)
                | DeclarationKind::NativeCandidate(Role::Temporal, _)
        );
        let summary = if is_temporal
            && let Some(Detail::Callable(signature)) = decl_module.details.get(declaration)
        {
            let phase = decl_module.phases.get(declaration).copied().flatten();
            let body = decl_module.bodies.get(declaration).and_then(Option::as_ref);
            self.callable_summary(signature, phase, body)
        } else {
            CalleeRefSummary::default()
        };
        self.visiting.remove(&key);
        self.memo.insert(key, summary.clone());
        summary
    }

    fn instance_summary(&mut self, instance: &'a Instance) -> CalleeRefSummary {
        let key = CalleeKey::Instance(std::ptr::from_ref(instance) as usize);
        if let Some(cached) = self.memo.get(&key) {
            return cached.clone();
        }
        if !self.visiting.insert(key) {
            return CalleeRefSummary::default();
        }
        let (module, declaration) = instance.key().declaration;
        let phase = self.program.modules[module]
            .phases
            .get(declaration)
            .copied()
            .flatten();
        let summary = self.callable_summary(&instance.signature, phase, Some(&instance.body));
        self.visiting.remove(&key);
        self.memo.insert(key, summary.clone());
        summary
    }

    fn anonymous_summary(&mut self, function: &AnonymousFunction) -> CalleeRefSummary {
        let key = CalleeKey::Anonymous(std::ptr::from_ref(function) as usize);
        if let Some(cached) = self.memo.get(&key) {
            return cached.clone();
        }
        if !self.visiting.insert(key) {
            return CalleeRefSummary::default();
        }
        let signature = anonymous_signature(function);
        let summary = self.callable_summary(&signature, Some(Phase::Graph), Some(&function.body));
        self.visiting.remove(&key);
        self.memo.insert(key, summary.clone());
        summary
    }

    fn callable_summary(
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
                let ref_locals = demand.solve();
                let returned_locals = demand.solve_from([DemandNode::Return]);
                for (index, param) in signature.parameters.iter().enumerate() {
                    if !param.constant && can_wrap_ref(&param.ty) {
                        if ref_locals.contains(&index) {
                            summary.ref_params.insert(index);
                        }
                        if returned_locals.contains(&DemandNode::Local(index)) {
                            summary.returned_params.insert(index);
                        }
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
        inputs: &[Option<DemandNode>],
        demand: &mut DemandGraph,
    ) {
        for step in steps {
            match step {
                Step::Wire(wire) => self.collect_wire(wire, scope, inputs, demand),
                Step::Selection(selection) => {
                    let targets: Vec<Option<DemandNode>> = selection
                        .gives
                        .iter()
                        .map(|output| output_target(output, scope))
                        .collect();
                    for branch in &selection.branches {
                        let branch_scope = demand.fresh_scope();
                        self.collect_steps(&branch.body.steps, branch_scope, inputs, demand);
                        for (source, &target) in branch.sources.iter().zip(&targets) {
                            if let Some(expr) = source {
                                self.collect_hir_expr(expr, target, false, demand);
                            }
                        }
                    }
                }
                Step::Each(each) => self.collect_each(each, scope, inputs, demand),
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
                    self.collect_steps(&map.child.steps, child_scope, &mapped, demand);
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
                    self.collect_steps(&fold.child.steps, child_scope, &mapped, demand);
                }
                Step::Hir(stmt) => self.collect_hir_stmt(stmt, false, demand),
            }
        }
    }

    fn collect_each(
        &mut self,
        each: &Each,
        scope: usize,
        inputs: &[Option<DemandNode>],
        demand: &mut DemandGraph,
    ) {
        match &each.over {
            Over::Positions { list, .. } | Over::Values(list) => {
                self.collect_hir_expr(list, None, false, demand);
            }
            Over::Children { list: Ok(op), .. } => {
                self.operand_node(op, scope, inputs, demand);
            }
            Over::Children { list: Err(_), .. } | Over::Range { .. } => {}
        }
        let pass_scope = demand.fresh_scope();
        self.collect_steps(&each.pass, pass_scope, inputs, demand);
    }

    fn collect_wire(
        &mut self,
        wire: &wire::Wire,
        scope: usize,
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
                    if summary.ref_params.contains(&input.parameter)
                        && let Some(node) = node
                    {
                        demand.seed(node);
                    }
                    if let (Some(dst), Some(src)) = (target, node)
                        && summary.returned_params.contains(&input.parameter)
                    {
                        demand.edge(src, dst);
                    }
                }
            }
            Wired::Alias { of: Ok(op), .. } => {
                let node = self.operand_node(op, scope, inputs, demand);
                if let (Some(dst), Some(src)) = (target, node) {
                    demand.edge(src, dst);
                }
            }
            Wired::View { of: Ok(op), ty, .. } => {
                let node = self.operand_node(op, scope, inputs, demand);
                if can_wrap_ref(ty)
                    && let (Some(dst), Some(src)) = (target, node)
                {
                    demand.edge(src, dst);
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
                self.collect_steps(&capture.child.steps, child_scope, &mapped, demand);
            }
            Wired::Lifted { lifted, .. } => {
                for input in &lifted.call.inputs {
                    if let Ok(op) = &input.from {
                        self.operand_node(op, scope, inputs, demand);
                    }
                }
            }
            Wired::Child { of, .. } => {
                if let Ok(op) = of {
                    self.operand_node(op, scope, inputs, demand);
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
                self.collect_hir_expr(value, None, false, demand);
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
                self.collect_hir_expr(value, Some(DemandNode::Local(*local)), track_return, demand);
            }
            Stmt::Assign {
                local,
                operator: None,
                value,
                ..
            } => {
                self.collect_hir_expr(value, Some(DemandNode::Local(*local)), track_return, demand);
            }
            Stmt::Assign { value, .. } | Stmt::Expr(value) => {
                self.collect_hir_expr(value, None, track_return, demand);
            }
            Stmt::Return {
                value: Some(value), ..
            } => {
                let target = track_return.then_some(DemandNode::Return);
                self.collect_hir_expr(value, target, track_return, demand);
            }
            Stmt::For { sequence, body, .. } => {
                self.collect_hir_expr(sequence, None, false, demand);
                self.collect_hir_stmts(body, track_return, demand);
            }
            Stmt::While {
                condition, body, ..
            } => {
                if let Some(condition) = condition {
                    self.collect_hir_expr(condition, None, false, demand);
                }
                self.collect_hir_stmts(body, track_return, demand);
            }
            Stmt::Switch {
                selector,
                cases,
                default,
                ..
            } => {
                self.collect_hir_expr(selector, None, false, demand);
                for case in cases {
                    self.collect_hir_expr(&case.label, None, false, demand);
                    self.collect_hir_stmts(&case.body, track_return, demand);
                }
                if let Some(default) = default {
                    self.collect_hir_stmts(default, track_return, demand);
                }
            }
            Stmt::AssignPlace { place, value, .. } => {
                self.collect_hir_expr(place, None, false, demand);
                self.collect_hir_expr(value, None, false, demand);
            }
            Stmt::Assert { condition, .. } => {
                self.collect_hir_expr(condition, None, false, demand);
            }
            Stmt::AssertRaises { body, .. } => self.collect_hir_stmts(body, false, demand),
            Stmt::Hook {
                condition, body, ..
            } => {
                if let Some(condition) = condition {
                    self.collect_hir_expr(condition, None, false, demand);
                }
                self.collect_hir_stmts(body, false, demand);
            }
            Stmt::Yield { time, value, .. } => {
                self.collect_hir_expr(time, None, false, demand);
                self.collect_hir_expr(value, None, false, demand);
            }
            Stmt::Declare { value: None, .. }
            | Stmt::Return { value: None, .. }
            | Stmt::Inject { .. }
            | Stmt::Unread { .. } => {}
        }
    }

    fn collect_hir_expr(
        &mut self,
        expr: &Expr,
        target: Option<DemandNode>,
        track_return: bool,
        demand: &mut DemandGraph,
    ) {
        match &expr.kind {
            ExprKind::Local(local) | ExprKind::Narrowed(local) => {
                if let Some(dst) = target {
                    demand.edge(DemandNode::Local(*local), dst);
                }
            }
            ExprKind::Block { statements, value } => {
                self.collect_hir_stmts(statements, track_return, demand);
                if let Some(value) = value {
                    self.collect_hir_expr(value, target, track_return, demand);
                }
            }
            ExprKind::If {
                condition,
                then,
                otherwise,
                ..
            } => {
                self.collect_hir_expr(condition, None, false, demand);
                self.collect_hir_expr(then, target, track_return, demand);
                if let Some(otherwise) = otherwise {
                    self.collect_hir_expr(otherwise, target, track_return, demand);
                }
            }
            ExprKind::Call {
                callee,
                arguments,
                lifted: false,
                ..
            } => {
                let (summary, instance) = self.hir_callee_summary(callee, arguments);
                let arg_param = |arg: &Argument| {
                    instance.map_or_else(
                        || arg.parameter.filter(|_| arg.pack.is_none()),
                        |item| item.parameter(arg),
                    )
                };
                for arg in arguments {
                    if let Some(param) = arg_param(arg) {
                        if summary.ref_params.contains(&param) {
                            let seed = self.direct_seed(demand);
                            self.collect_hir_expr(&arg.value, Some(seed), false, demand);
                        }
                        if let Some(dst) = target
                            && summary.returned_params.contains(&param)
                        {
                            self.collect_hir_expr(&arg.value, Some(dst), false, demand);
                        }
                        if !summary.ref_params.contains(&param)
                            && !(target.is_some() && summary.returned_params.contains(&param))
                        {
                            self.collect_hir_expr(&arg.value, None, false, demand);
                        }
                    } else {
                        self.collect_hir_expr(&arg.value, None, false, demand);
                    }
                }
                if let Callee::Anonymous(function) = callee {
                    let base = function.template.parameters.len();
                    for (offset, &local) in function.captures.iter().enumerate() {
                        let param = base + offset;
                        if summary.ref_params.contains(&param) {
                            demand.seed(DemandNode::Local(local));
                        }
                        if let Some(dst) = target
                            && summary.returned_params.contains(&param)
                        {
                            demand.edge(DemandNode::Local(local), dst);
                        }
                    }
                }
            }
            ExprKind::Capture(inner) => self.collect_hir_expr(inner, None, false, demand),
            _ => {
                // Linear fallback for expressions that cannot forward their
                // operand directly to `target` (for example, list/tuple/call
                // subexpressions that may still contain a nested call or alias).
                expr.walk_nodes(&mut |node| match node {
                    Node::Statement(Stmt::Declare {
                        local,
                        value: Some(value),
                    })
                    | Node::Statement(Stmt::Assign {
                        local,
                        operator: None,
                        value,
                        ..
                    }) => {
                        let mut sources = Vec::new();
                        collect_alias_sources(value, &mut sources);
                        for src in sources {
                            demand.edge(DemandNode::Local(src), DemandNode::Local(*local));
                        }
                        if let ExprKind::Call {
                            callee,
                            arguments,
                            lifted: false,
                            ..
                        } = &value.kind
                        {
                            let (summary, instance) = self.hir_callee_summary(callee, arguments);
                            let arg_param = |arg: &Argument| {
                                instance.map_or_else(
                                    || arg.parameter.filter(|_| arg.pack.is_none()),
                                    |item| item.parameter(arg),
                                )
                            };
                            for arg in arguments {
                                if let Some(param) = arg_param(arg)
                                    && summary.returned_params.contains(&param)
                                {
                                    let mut returned = Vec::new();
                                    collect_alias_sources(&arg.value, &mut returned);
                                    for src in returned {
                                        demand.edge(
                                            DemandNode::Local(src),
                                            DemandNode::Local(*local),
                                        );
                                    }
                                }
                            }
                        }
                    }
                    Node::Expression(
                        nested @ Expr {
                            kind:
                                ExprKind::Call {
                                    callee,
                                    arguments,
                                    lifted: false,
                                    ..
                                },
                            ..
                        },
                    ) if !std::ptr::eq(nested, expr) => {
                        let (summary, instance) = self.hir_callee_summary(callee, arguments);
                        let arg_param = |arg: &Argument| {
                            instance.map_or_else(
                                || arg.parameter.filter(|_| arg.pack.is_none()),
                                |item| item.parameter(arg),
                            )
                        };
                        for arg in arguments {
                            if let Some(param) = arg_param(arg)
                                && summary.ref_params.contains(&param)
                            {
                                let mut sources = Vec::new();
                                collect_alias_sources(&arg.value, &mut sources);
                                for src in sources {
                                    demand.seed(DemandNode::Local(src));
                                }
                            }
                        }
                        if let Callee::Anonymous(function) = callee {
                            let base = function.template.parameters.len();
                            for (offset, &local) in function.captures.iter().enumerate() {
                                if summary.ref_params.contains(&(base + offset)) {
                                    demand.seed(DemandNode::Local(local));
                                }
                            }
                        }
                    }
                    _ => {}
                });
            }
        }
    }

    fn direct_seed(&mut self, demand: &mut DemandGraph) -> DemandNode {
        let scope = demand.fresh_scope();
        let node = DemandNode::Temp(scope, u32::MAX);
        demand.seed(node);
        node
    }
}

/// Collects locals that flow directly out of `expr` without crossing a call.
fn collect_alias_sources(expr: &Expr, out: &mut Vec<usize>) {
    match &expr.kind {
        ExprKind::Local(local) | ExprKind::Narrowed(local) => out.push(*local),
        ExprKind::Block {
            value: Some(value), ..
        } => collect_alias_sources(value, out),
        ExprKind::If {
            then, otherwise, ..
        } => {
            collect_alias_sources(then, out);
            if let Some(otherwise) = otherwise {
                collect_alias_sources(otherwise, out);
            }
        }
        _ => {}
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

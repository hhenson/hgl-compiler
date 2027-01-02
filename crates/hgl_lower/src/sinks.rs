//! Which graphs hold a sink (FN-3, hgl_spec#643, hgl-compiler#3016).
//!
//! ```text
//! lowered Graphs --> [compute] --> per-graph-instance holds_sink + Graph::holds_sink
//! ```
//!
//! Part of lowering (`hgl_lower`), between the analyser and the transpilers:
//! both targets read the same per-graph-instance fact ([`Graphs::holds_sink`])
//! and per-child-graph flag ([`Graph::holds_sink`]). What holds one only
//! through a dispatch call does so in the programs that can choose such an
//! implementation there ([`Graph::holds_sink_in`], GEN-39e).
//!
//! A graph holds a sink where its body:
//! - calls a node with no result (a temporal node, native temporal node, or
//!   lifted value helper whose signature has no result),
//! - makes a call that sends to a service (`subscribe`, `request`, `publish`)
//!   or an adaptor (`channel`) — `feed` reads alone and sends nothing,
//! - asks a mesh, which holds the member of its key (MESH-3), or
//! - holds a child graph or calls a graph (named, instanced, or anonymous) for
//!   which `holds_sink` is true.
//!
//! Because graphs may call one another, including recursively behind an
//! ordinary or temporal branch, the set of sink-holding graph instances is
//! computed as a least fixed point over all lowered bodies, then propagated to
//! every child graph and run plan.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use hgl_analyser::hir::Callee;
use hgl_analyser::{DeclarationKind, InterfaceKind, Phase, Program, Role};
use hgl_diagnostics::{Diagnostics, Location};

use crate::body::Lowering;
use crate::each::Over;
use crate::instances::Instances;
use crate::runs::Runs;
use crate::selection::{Graph, Step};
use crate::services::BodyId;
use crate::statement::{Inside, Statement};
use crate::wire::{
    Call, MapSource, Operand, Parts, Plan, Position, ProgramId, Selector, Unwritten, Wired,
    programs,
};

/// The graph instances that hold a sink.
#[derive(Default)]
pub(crate) struct Sinks {
    /// Those that do in every program.
    always: BTreeSet<BodyId>,
    /// GEN-39e: those that do in each program that calls a dispatch, with
    /// what it can choose there.
    programs: BTreeMap<ProgramId, BTreeSet<BodyId>>,
}

impl Sinks {
    pub(crate) fn always(&self, body: BodyId) -> bool {
        self.always.contains(&body)
    }

    pub(crate) fn in_program(&self, body: BodyId, program: ProgramId) -> bool {
        let found = self.programs.get(&program);
        self.always(body) || found.is_some_and(|found| found.contains(&body))
    }
}

/// Computes the fixed-point set of graph instances that hold a sink (FN-3)
/// and sets [`Graph::holds_sink`] and [`Graph::holds_sink_in`] on every graph
/// and child graph in `bodies`.
pub(crate) fn compute(
    program: &Program,
    instances: &Instances,
    bodies: &mut BTreeMap<BodyId, Lowering>,
) -> Sinks {
    let mut settled = |found, view| settle(program, instances, bodies, found, (view, None));
    let always = settled(BTreeSet::new(), None);
    let programs = programs(program)
        .into_iter()
        .map(|view| (view, settled(always.clone(), Some(view))))
        .collect();
    Sinks { always, programs }
}

/// ERR-10: report discarded graph calls after the transitive effects settle.
/// An effect in any program keeps a call, since the source is one.
pub(crate) fn warn(
    program: &Program,
    instances: &Instances,
    bodies: &mut BTreeMap<BodyId, Lowering>,
    sinks: &Sinks,
    runs: &mut Runs,
    diagnostics: &mut Diagnostics,
) {
    let mut drops = HashMap::new();
    let found = sinks.always.clone();
    let effects = settle(program, instances, bodies, found, (None, Some(&mut drops)));
    let mut scan = Scan::new(program, instances, &effects, true);
    scan.drops = Some(&mut drops);
    scan.mark_runs(runs);
    crate::dropped_calls::report(program, drops, diagnostics);
}

/// The least fixed point over `bodies` from `found`, of one program's choices
/// or of none. With `drops` it is ERR-10's.
fn settle(
    program: &Program,
    instances: &Instances,
    bodies: &mut BTreeMap<BodyId, Lowering>,
    mut found: BTreeSet<BodyId>,
    (view, drops): (Option<ProgramId>, Option<&mut HashMap<Location, bool>>),
) -> BTreeSet<BodyId> {
    let wiring = drops.is_some();
    loop {
        let mut changed = false;
        for (&id, lowered) in bodies.iter_mut() {
            if found.contains(&id) {
                continue;
            }
            let Ok(body) = lowered else { continue };
            let mut scan = Scan::new(program, instances, &found, wiring);
            scan.view = view;
            if scan.mark_graph(&mut body.graph) {
                found.insert(id);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    // A final walk visits even the bodies that settled in an earlier round.
    let mut scan = Scan::new(program, instances, &found, wiring);
    scan.view = view;
    scan.drops = drops;
    for body in bodies.values_mut().flatten() {
        scan.mark_graph(&mut body.graph);
    }
    found
}

/// Propagates `sinks` onto every child or anonymous graph held inside the
/// lowered run plans of `runs` (FN-3).
pub(crate) fn mark_runs(program: &Program, instances: &Instances, sinks: &Sinks, runs: &mut Runs) {
    Scan::new(program, instances, &sinks.always, false).mark_runs(runs);
    for (&view, found) in &sinks.programs {
        let mut scan = Scan::new(program, instances, found, false);
        scan.view = Some(view);
        scan.mark_runs(runs);
    }
}

/// Walks the same connections for FN-3 sinks and ERR-10 wiring effects.
struct Scan<'p, 'd> {
    program: &'p Program,
    instances: &'p Instances,
    found: &'p BTreeSet<BodyId>,
    wiring: bool,
    drops: Option<&'d mut HashMap<Location, bool>>,
    /// The program whose choices a dispatch call has. With none it has no
    /// implementation, and for ERR-10 those of every program.
    view: Option<ProgramId>,
    /// Called with each call met ([`each_call`]).
    visit: Option<&'d mut dyn FnMut(&mut Call)>,
}

/// Gives `visit` each call wired in `graph`, at any depth of its children and
/// anonymous graphs. The flags it sets on them are [`compute`]'s to set again.
pub(crate) fn each_call(
    program: &Program,
    instances: &Instances,
    graph: &mut Graph,
    visit: &mut dyn FnMut(&mut Call),
) {
    let found = BTreeSet::new();
    let mut scan = Scan::new(program, instances, &found, false);
    scan.visit = Some(visit);
    scan.mark_graph(graph);
}

/// [`each_call`] of the calls that `runs` make.
pub(crate) fn each_run_call(
    program: &Program,
    instances: &Instances,
    runs: &mut Runs,
    visit: &mut dyn FnMut(&mut Call),
) {
    let found = BTreeSet::new();
    let mut scan = Scan::new(program, instances, &found, false);
    scan.visit = Some(visit);
    scan.mark_runs(runs);
}

impl<'p, 'd> Scan<'p, 'd> {
    fn new(
        program: &'p Program,
        instances: &'p Instances,
        found: &'p BTreeSet<BodyId>,
        wiring: bool,
    ) -> Self {
        Self {
            program,
            instances,
            found,
            wiring,
            drops: None,
            view: None,
            visit: None,
        }
    }

    fn mark_runs(&mut self, runs: &mut Runs) {
        for plan in runs.plans_mut() {
            if let Ok(plan) = plan
                && let Ok(run) = &mut plan.call
            {
                for step in &mut run.steps {
                    self.mark_step(step);
                }
                self.mark_operand(&mut run.result);
            }
        }
    }

    /// Follows every child graph. The FN-3 pass also marks `graph.holds_sink`.
    ///
    /// Uses bitwise `|=` rather than short-circuiting `||` so every nested child
    /// graph is visited and marked even after an earlier sibling holds a sink.
    fn mark_graph(&mut self, graph: &mut Graph) -> bool {
        let mut found = false;
        for statement in &mut graph.body {
            found |= self.mark_statement(statement);
        }
        if !self.wiring {
            match self.view {
                None => {
                    graph.holds_sink = found;
                    graph.holds_sink_in.clear();
                }
                Some(view) if found && !graph.holds_sink_for(view) => {
                    graph.holds_sink_in.push(view);
                }
                Some(_) => {}
            }
        }
        found
    }

    fn mark_statements(&mut self, statements: &mut [Statement]) -> bool {
        let mut found = false;
        for statement in statements {
            found |= self.mark_statement(statement);
        }
        found
    }

    fn mark_statement(&mut self, statement: &mut Statement) -> bool {
        let mut found = false;
        for step in &mut statement.steps {
            found |= self.mark_step(step);
        }
        if let Some(drops) = self.drops.as_deref_mut()
            && statement.discarded_call
        {
            *drops.entry(statement.at).or_default() |= found;
        }
        found
    }

    fn mark_step(&mut self, step: &mut Step) -> bool {
        match step {
            Step::Wire(wire) => self.mark_wired(&mut wire.what),
            Step::KeyedMap(map) => {
                let mut found = false;
                if let Some(keys) = &mut map.keys {
                    found |= self.mark_result(&mut keys.binding.from);
                }
                if let Some(join) = &mut map.join {
                    found |= self.mark_result(&mut join.binding.from);
                }
                for input in &mut map.inputs {
                    match &mut input.source {
                        MapSource::Key => {}
                        MapSource::Split(parent)
                        | MapSource::Whole(parent)
                        | MapSource::Configured(parent) => {
                            found |= self.mark_result(&mut parent.binding.from);
                        }
                        MapSource::Captured(from) => {
                            found |= self.mark_result(from);
                        }
                    }
                }
                found |= self.mark_graph(&mut map.child);
                found
            }
            Step::Reduction(reduction) => {
                let mut found = false;
                found |= self.mark_result(&mut reduction.list.binding.from);
                if let Some(seed) = &mut reduction.seed {
                    found |= self.mark_result(&mut seed.binding.from);
                }
                for capture in &mut reduction.captures {
                    found |= self.mark_result(&mut capture.from);
                }
                found |= self.mark_graph(&mut reduction.child);
                found
            }
            Step::Selection(selection) => {
                let mut found = self.mark_operand(&mut selection.key);
                for branch in &mut selection.branches {
                    found |= self.mark_graph(&mut branch.body);
                    for source in &mut branch.sources {
                        found |= self.mark_operand(source);
                    }
                }
                found
            }
            Step::Each(each) => {
                let mut found = match &mut each.over {
                    Over::Positions { list, .. } | Over::Children { list, .. } => {
                        self.mark_result(list)
                    }
                    Over::Range { lower, upper } => {
                        let first = self.mark_ordinary(lower);
                        let second = self.mark_ordinary(upper);
                        first | second
                    }
                    Over::Values(value) | Over::While(value) => self.mark_ordinary(value),
                };
                found |= self.mark_statements(&mut each.pass);
                if let Some(entry) = &mut each.entry {
                    found |= self.mark_operand(&mut entry.from);
                }
                found
            }
            Step::Evaluate(evaluate) => {
                self.mark_insides(&mut evaluate.inside)
                    | (self.wiring
                        && crate::dropped_calls::evaluates(
                            self.program,
                            std::slice::from_ref(&evaluate.statement),
                            None,
                        ))
            }
            Step::Choice(choice) => {
                let mut found = self.mark_ordinary(&mut choice.on);
                for arm in &mut choice.arms {
                    found |= self.mark_statements(&mut arm.body);
                    if let Some(gives) = &mut arm.gives {
                        found |= self.mark_operand(gives);
                    }
                }
                found
            }
            Step::Block(block) => {
                let mut found = self.mark_statements(&mut block.body);
                if let Some(from) = &mut block.from {
                    found |= self.mark_operand(from);
                }
                found
            }
            Step::Refused { .. } => self.wiring,
            Step::Reserve(_) | Step::Leave => false,
        }
    }

    fn mark_wired(&mut self, wired: &mut Wired) -> bool {
        match wired {
            Wired::Lifted { lifted } => {
                // FN-3, FN-6: a lifted value helper with no result is a sink node.
                let mut found = lifted.result.is_none();
                for input in &mut lifted.call.inputs {
                    found |= self.mark_result(&mut input.from);
                }
                for admits in lifted.admits.iter_mut().flatten() {
                    if let Some(fallback) = &mut admits.fallback {
                        found |= self.mark_operand(fallback);
                    }
                }
                found
            }
            Wired::Call { call } => {
                let mut found = false;
                for input in &mut call.inputs {
                    found |= self.mark_result(&mut input.from);
                }
                found |= self.mark_call(call);
                found
            }
            Wired::Ask { ask } => {
                for input in ask.inputs_mut() {
                    self.mark_result(&mut input.from);
                }
                // MESH-3, condition 5: an ask holds its key whether or not its
                // result is read.
                true
            }
            Wired::Capture { capture } => {
                let mut found = false;
                for input in &mut capture.inputs {
                    found |= self.mark_result(&mut input.from);
                }
                // FN-3: the restart option wires into the parent graph.
                if let Some(restart) = &mut capture.restart {
                    found |= self.mark_operand(restart);
                }
                found |= self.mark_graph(&mut capture.child);
                found
            }
            Wired::Child { of, by, .. } => {
                let mut found = self.mark_result(of);
                match &mut **by {
                    Selector::At { index, .. } => {
                        found |= self.mark_ordinary(index);
                    }
                    Selector::Followed { key, .. } | Selector::Entry { key, .. } => {
                        found |= self.mark_result(key);
                    }
                    Selector::Member { .. } | Selector::Payload { .. } => {}
                }
                found
            }
            Wired::Made { parts, .. } => match &mut **parts {
                Parts::Entries(entries) => {
                    let mut found = false;
                    for entry in entries {
                        found |= self.mark_result(entry);
                    }
                    found
                }
                Parts::Members(members) => {
                    let mut found = false;
                    for member in members {
                        found |= self.mark_result(&mut member.from);
                    }
                    found
                }
                Parts::Keyed(entries) => {
                    let mut found = false;
                    for (key, value) in entries {
                        found |= self.mark_operand(key);
                        found |= self.mark_result(value);
                    }
                    found
                }
                Parts::Compound { part, .. } => self.mark_result(part),
                Parts::Replaced { place, part } => {
                    let mut found = false;
                    if let Ok(replacement) = place {
                        found |= self.mark_operand(&mut replacement.root);
                        for (position, _) in &mut replacement.path {
                            found |= self.mark_position(position);
                        }
                        found |= self.mark_position(&mut replacement.member);
                    }
                    found |= self.mark_result(part);
                    found
                }
            },
            Wired::Read { of, other, .. } => {
                let mut found = self.mark_result(of);
                if let Some(other) = other {
                    found |= self.mark_result(other);
                }
                found
            }
            Wired::Captured { capture, .. } => self.mark_operand(capture),
            Wired::Alias { of }
            | Wired::Struct { of, .. }
            | Wired::View { of, .. }
            | Wired::Unsized { of, .. } => self.mark_result(of),
            Wired::Constant { value, .. } => self.mark_operand(value),
            Wired::Silent { .. } => false,
        }
    }

    /// FN-3, ERR-10: direct and transitive effects of a temporal call.
    fn mark_call(&mut self, call: &mut Call) -> bool {
        if let Some(visit) = self.visit.as_deref_mut() {
            visit(call);
        }
        if let Callee::Anonymous(_) = &call.callee {
            // `Rc::make_mut` mutates in place here because each anonymous graph
            // hangs on its single call with refcount 1 during lowering.
            let found = call
                .graph
                .as_mut()
                .and_then(|graph| Rc::make_mut(graph).as_mut().ok())
                .map_or(self.wiring, |body| self.mark_graph(&mut body.graph));
            return found || self.wiring && call.callee.has_result(self.program) == Some(false);
        }
        if let Some(dispatched) = &call.dispatch {
            // GEN-39e, FN-3: as the branches of a `switch`. What a call that
            // no program makes would do is not known.
            let holds = |plan: &Plan| {
                let mut arms = plan.arms.iter();
                arms.any(|arm| self.holds(&arm.callee, arm.instance))
            };
            let plans = &dispatched.plans;
            return match self.view {
                _ if self.wiring => plans.is_empty() || plans.iter().any(holds),
                Some(view) => dispatched.plan(view).is_some_and(holds),
                None => false,
            };
        }
        self.holds(&call.callee, call.instance)
    }

    /// FN-3, ERR-10: the same of the declaration or instance that is called.
    fn holds(&self, callee: &Callee, instance: Option<usize>) -> bool {
        let Some((module, declaration)) = callee.declaration() else {
            return self.wiring;
        };
        let unit = &self.program.modules[module];
        if self.wiring
            && crate::dropped_calls::call_is_effectful(
                self.program,
                self.instances,
                (callee, instance),
                (module, declaration),
            )
        {
            return true;
        }
        match unit.declarations[declaration].kind {
            // FN-3: a call that sends to a service or an adaptor counts as a sink;
            // `feed` only reads and sends nothing.
            DeclarationKind::Interface(kind) => matches!(
                kind,
                InterfaceKind::Subscribe
                    | InterfaceKind::Request
                    | InterfaceKind::Publish
                    | InterfaceKind::Channel
            ),
            // A dispatch stands here for its default block (GEN-39a.2).
            DeclarationKind::Dispatch
            | DeclarationKind::Function(Role::Temporal)
            | DeclarationKind::Implementation(Role::Temporal, _) => {
                match unit.phases.get(declaration).copied().flatten() {
                    Some(Phase::Graph) => {
                        let id = match instance {
                            Some(position) => BodyId::Instance(position),
                            None => BodyId::Declared((module, declaration)),
                        };
                        self.found.contains(&id)
                    }
                    Some(Phase::Node) => match instance.and_then(|pos| self.instances.at(pos)) {
                        Some(instance) => instance.signature.result.is_none(),
                        None => callee.has_result(self.program) == Some(false),
                    },
                    None => false,
                }
            }
            DeclarationKind::NativeFunction(Role::Temporal)
            | DeclarationKind::NativeCandidate(Role::Temporal, _) => {
                callee.has_result(self.program) == Some(false)
            }
            _ => false,
        }
    }

    fn mark_position(&mut self, position: &mut Position) -> bool {
        match position {
            Position::At(index) => self.mark_ordinary(index),
            Position::Indexed { key, .. } => self.mark_result(key),
            Position::Member(_) | Position::Payload => false,
        }
    }

    fn mark_result(&mut self, from: &mut Result<Operand, Unwritten>) -> bool {
        match from {
            Ok(operand) => self.mark_operand(operand),
            Err(_) => self.wiring,
        }
    }

    fn mark_operand(&mut self, operand: &mut Operand) -> bool {
        match operand {
            Operand::Value { value } => self.mark_ordinary(value),
            Operand::Default { value, .. } => {
                self.wiring
                    && crate::dropped_calls::evaluates(self.program, &[], Some(&value.value))
            }
            Operand::Local { .. }
            | Operand::Temp { .. }
            | Operand::Input { .. }
            | Operand::Null {} => false,
        }
    }

    fn mark_insides(&mut self, insides: &mut [Inside]) -> bool {
        let mut found = false;
        for inside in insides {
            found |= self.mark_statements(&mut inside.body);
        }
        found
    }

    fn mark_ordinary(&mut self, ordinary: &mut crate::statement::Ordinary) -> bool {
        self.mark_insides(&mut ordinary.inside)
            | (self.wiring
                && crate::dropped_calls::evaluates(self.program, &[], Some(&ordinary.value)))
    }
}

//! Which calls of a dispatch lead back to where they stand, and which lead
//! into such a round from outside it (GEN-39g).
//!
//! ```text
//! typed bodies --[Rounds::mark]--> Plan::rounds, Plan::enters of each dispatch call
//! ```
//!
//! Calls lead from a graph to the graphs it calls, and a call of a dispatch
//! to all that it can choose. A function given as an argument counts as called
//! where it is given, also where nothing calls it (GEN-39g.2). So the edges
//! are read from the typed bodies: a lowered call has no such argument left.
//! What a dispatch can choose depends on the program, so each program has its
//! own rounds.
//!
//! A target opens a table of layouts at each call that enters a round, and
//! the calls on the round refer to it (GEN-39g.6). A call that an `eval` or a
//! run statement makes stands in no graph, and so on no round.

use std::collections::{BTreeMap, BTreeSet};

use hgl_analyser::hir::{Argument, Body, Callee, Expr, ExprKind};
use hgl_analyser::instance_set::{called_or_referenced, walk_nested_calls};
use hgl_analyser::{
    InstanceId, Phase, Program, checked_graph, dispatch_choices, dispatch_selector,
};

use crate::body::Lowering;
use crate::instances::Instances;
use crate::runs::Runs;
use crate::services::BodyId;
use crate::sinks::{each_call, each_run_call};
use crate::wire::{Arm, Call, ProgramId};

/// A graph that calls lead to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Node {
    /// One that is lowered.
    Lowered(BodyId),
    /// One that no call asks an instance of, as a function that is given and
    /// never called: the analyser's checked instance of it.
    Checked(InstanceId),
}

/// Where one call leads.
enum Leads {
    /// To the graph it calls, in every program.
    To(Node),
    /// To the graphs that a dispatch chooses from in these programs.
    Chosen(Vec<ProgramId>, Vec<Node>),
}

/// True where `declaration` composes a graph. A node of HGL calls none.
fn is_graph(program: &Program, (module, declaration): (usize, usize)) -> bool {
    let phases = &program.modules[module].phases;
    phases.get(declaration).copied().flatten() == Some(Phase::Graph)
}

/// What the graphs are read from.
#[derive(Clone, Copy)]
struct Bodies<'a> {
    program: &'a Program,
    instances: &'a Instances,
}

impl Bodies<'_> {
    /// Where the calls in the body of `node` lead.
    fn leads(self, node: Node) -> Vec<Leads> {
        let mut found = Vec::new();
        let mut read = |body: &Body| {
            walk_nested_calls(&body.statements, &mut |value| self.lead(value, &mut found));
        };
        match node {
            Node::Lowered(BodyId::Declared((module, declaration))) => {
                if let Some(body) = &self.program.modules[module].bodies[declaration] {
                    read(body);
                }
            }
            Node::Lowered(BodyId::Instance(position)) => {
                if let Some(made) = self.instances.at(position) {
                    read(&made.body);
                }
            }
            Node::Checked(id) => read(self.program.instance(id).body()),
        }
        found
    }

    /// Adds where `value` leads, a call or a function that is given.
    fn lead(self, value: &Expr, found: &mut Vec<Leads>) {
        let Some(callee) = called_or_referenced(value) else {
            return;
        };
        let arguments = match &value.kind {
            ExprKind::Call { arguments, .. } => arguments.as_slice(),
            _ => &[],
        };
        if dispatch_selector(self.program, callee, arguments).is_none() {
            found.extend(self.graph(value, callee, arguments).map(Leads::To));
            return;
        }
        for choice in dispatch_choices(self.program, callee, arguments) {
            let arms = choice.arms.iter().filter_map(|arm| {
                let arguments = arm.arguments(arguments);
                self.graph(value, &arm.callee, &arguments)
            });
            let arms = arms.collect();
            found.push(Leads::Chosen(choice.programs, arms));
        }
    }

    /// The graph that `callee` is with `arguments`, in the place of what
    /// `value` calls or gives.
    fn graph(self, value: &Expr, callee: &Callee, arguments: &[Argument]) -> Option<Node> {
        let id = callee.declaration()?;
        if !is_graph(self.program, id) {
            return None;
        }
        if !self.instances.instanced_call(self.program, callee) {
            return Some(Node::Lowered(BodyId::Declared(id)));
        }
        if let Some(position) = self.instances.position(self.program, callee, arguments) {
            return Some(Node::Lowered(BodyId::Instance(position)));
        }
        let mut value = value.clone();
        match &mut value.kind {
            ExprKind::Call {
                callee: called,
                arguments: given,
                ..
            } => {
                called.clone_from(callee);
                *given = arguments.to_vec();
            }
            ExprKind::StaticCallable(given) => **given = callee.clone(),
            _ => return None,
        }
        checked_graph(self.program, &value).map(Node::Checked)
    }
}

/// Where the graphs of a program lead. Each is read when a program is found
/// to reach it, so what is read ends where the program's own checks did.
#[derive(Default)]
pub(crate) struct Rounds {
    leads: BTreeMap<Node, Vec<Leads>>,
    /// What each graph leads to in each program.
    after: BTreeMap<(ProgramId, Node), BTreeSet<Node>>,
}

impl Rounds {
    /// Marks the dispatch calls in `bodies`.
    pub(crate) fn mark(
        program: &Program,
        instances: &Instances,
        bodies: &mut BTreeMap<BodyId, Lowering>,
    ) -> Self {
        let mut rounds = Self::default();
        if program.dispatch_tables.is_empty() {
            return rounds;
        }
        let read = Bodies { program, instances };
        for (&id, lowered) in bodies.iter_mut() {
            if let Ok(body) = lowered {
                each_call(program, instances, &mut body.graph, &mut |call| {
                    rounds.mark_call(read, call, Some(Node::Lowered(id)));
                });
            }
        }
        rounds
    }

    /// Marks the dispatch calls that `runs` make.
    pub(crate) fn mark_runs(&mut self, program: &Program, instances: &Instances, runs: &mut Runs) {
        if program.dispatch_tables.is_empty() {
            return;
        }
        each_run_call(program, instances, runs, &mut |call| {
            self.mark_call(Bodies { program, instances }, call, None);
        });
    }

    /// Marks `call`, which stands in the graph `home`, where it is of a
    /// dispatch.
    fn mark_call(&mut self, read: Bodies, call: &mut Call, home: Option<Node>) {
        let Some(dispatched) = &mut call.dispatch else {
            return;
        };
        for plan in &mut dispatched.plans {
            let arms: Vec<_> = plan
                .arms
                .iter()
                .filter_map(|arm| arm_graph(read.program, arm))
                .collect();
            for &view in &plan.programs {
                let back = |arm: &Node| {
                    home.is_some_and(|home| {
                        *arm == home || self.after(read, view, *arm).contains(&home)
                    })
                };
                if arms.iter().any(back) {
                    plan.rounds.push(view);
                } else if arms
                    .iter()
                    .any(|arm| self.after(read, view, *arm).contains(arm))
                {
                    plan.enters.push(view);
                }
            }
        }
    }

    /// Every graph that the calls in `from` lead to in `view`: `from` itself
    /// only where it is on a round.
    fn after(&mut self, read: Bodies, view: ProgramId, from: Node) -> &BTreeSet<Node> {
        let key = (view, from);
        if !self.after.contains_key(&key) {
            let mut found = BTreeSet::new();
            let mut waiting = vec![from];
            while let Some(node) = waiting.pop() {
                let leads = self.leads.entry(node).or_insert_with(|| read.leads(node));
                for lead in leads.iter() {
                    let next = match lead {
                        Leads::To(next) => std::slice::from_ref(next),
                        Leads::Chosen(programs, arms) if programs.contains(&view) => arms,
                        Leads::Chosen(..) => &[],
                    };
                    waiting.extend(next.iter().filter(|next| found.insert(**next)));
                }
            }
            self.after.insert(key, found);
        }
        &self.after[&key]
    }
}

/// The graph that a lowered arm runs.
fn arm_graph(program: &Program, arm: &Arm) -> Option<Node> {
    let id = arm.callee.declaration()?;
    let body = arm.instance.map_or(BodyId::Declared(id), BodyId::Instance);
    is_graph(program, id).then_some(Node::Lowered(body))
}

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

use hgl_analyser::hir::{Argument, Callee, ExprKind, Stmt};
use hgl_analyser::instance_set::{called_or_referenced, walk_nested_calls};
use hgl_analyser::{Phase, Program, dispatch_choices, dispatch_selector};

use crate::body::Lowering;
use crate::instances::Instances;
use crate::runs::Runs;
use crate::services::BodyId;
use crate::sinks::{each_call, each_run_call};
use crate::wire::{Arm, Call, ProgramId};

/// Where one call leads.
enum Leads {
    /// To the graph it calls, in every program.
    To(BodyId),
    /// To the graphs that a dispatch chooses from in these programs.
    Chosen(Vec<ProgramId>, Vec<BodyId>),
}

/// The graph that a typed callee is.
enum Called {
    /// One that is lowered.
    Made(BodyId),
    /// A declaration that no call asks an instance of, as of a function that
    /// is given and never called.
    Unmade((usize, usize)),
}

/// True where `declaration` composes a graph. A node calls none.
fn is_graph(program: &Program, (module, declaration): (usize, usize)) -> bool {
    let phases = &program.modules[module].phases;
    phases.get(declaration).copied().flatten() == Some(Phase::Graph)
}

fn called(
    program: &Program,
    instances: &Instances,
    callee: &Callee,
    arguments: &[Argument],
) -> Option<Called> {
    let id = callee.declaration()?;
    if !is_graph(program, id) {
        return None;
    }
    if !instances.instanced_call(program, callee) {
        return Some(Called::Made(BodyId::Declared(id)));
    }
    let made = instances.position(program, callee, arguments);
    Some(made.map_or(Called::Unmade(id), |position| {
        Called::Made(BodyId::Instance(position))
    }))
}

/// Adds where the calls in `statements` lead to `found`. The body of a graph
/// in no instance is read as it is declared, once each (`seen`).
fn leads(
    program: &Program,
    instances: &Instances,
    statements: &[Stmt],
    seen: &mut BTreeSet<(usize, usize)>,
    found: &mut Vec<Leads>,
) {
    let mut unmade = Vec::new();
    walk_nested_calls(statements, &mut |value| {
        let Some(callee) = called_or_referenced(value) else {
            return;
        };
        let arguments = match &value.kind {
            ExprKind::Call { arguments, .. } => arguments.as_slice(),
            _ => &[],
        };
        if dispatch_selector(program, callee, arguments).is_none() {
            match called(program, instances, callee, arguments) {
                Some(Called::Made(body)) => found.push(Leads::To(body)),
                Some(Called::Unmade(id)) => unmade.push(id),
                None => {}
            }
            return;
        }
        for choice in dispatch_choices(program, callee, arguments) {
            let mut bodies = Vec::new();
            for arm in &choice.arms {
                let arguments = arm.arguments(arguments);
                match called(program, instances, &arm.callee, &arguments) {
                    Some(Called::Made(body)) => bodies.push(body),
                    Some(Called::Unmade(id)) => unmade.push(id),
                    None => {}
                }
            }
            found.push(Leads::Chosen(choice.programs, bodies));
        }
    });
    for (module, declaration) in unmade {
        if seen.insert((module, declaration))
            && let Some(Some(body)) = program.modules[module].bodies.get(declaration)
        {
            leads(program, instances, &body.statements, seen, found);
        }
    }
}

/// Where the graphs of a program lead.
#[derive(Default)]
pub(crate) struct Rounds {
    leads: BTreeMap<BodyId, Vec<Leads>>,
    /// What each graph leads to in each program, worked out when asked for.
    after: BTreeMap<(ProgramId, BodyId), BTreeSet<BodyId>>,
}

impl Rounds {
    /// Reads where each of `bodies` leads, and marks the dispatch calls in
    /// them.
    pub(crate) fn mark(
        program: &Program,
        instances: &Instances,
        bodies: &mut BTreeMap<BodyId, Lowering>,
    ) -> Self {
        let mut rounds = Self::default();
        if program.dispatch_tables.is_empty() {
            return rounds;
        }
        for &id in bodies.keys() {
            let body = match id {
                BodyId::Declared((module, declaration)) => {
                    program.modules[module].bodies[declaration].as_ref()
                }
                BodyId::Instance(position) => instances.at(position).map(|made| &made.body),
            };
            let found = rounds.leads.entry(id).or_default();
            if let Some(body) = body {
                let mut seen = BTreeSet::new();
                leads(program, instances, &body.statements, &mut seen, found);
            }
        }
        for (&id, lowered) in bodies.iter_mut() {
            if let Ok(body) = lowered {
                each_call(program, instances, &mut body.graph, &mut |call| {
                    rounds.mark_call(program, call, Some(id));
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
            self.mark_call(program, call, None);
        });
    }

    /// Marks `call`, which stands in the graph `home`, where it is of a
    /// dispatch.
    fn mark_call(&mut self, program: &Program, call: &mut Call, home: Option<BodyId>) {
        let Some(dispatched) = &mut call.dispatch else {
            return;
        };
        for plan in &mut dispatched.plans {
            let arms: Vec<_> = plan
                .arms
                .iter()
                .filter_map(|arm| arm_graph(program, arm))
                .collect();
            for &view in &plan.programs {
                let back = |arm: &BodyId| {
                    home.is_some_and(|home| *arm == home || self.after(view, *arm).contains(&home))
                };
                if arms.iter().any(back) {
                    plan.rounds.push(view);
                } else if arms.iter().any(|arm| self.after(view, *arm).contains(arm)) {
                    plan.enters.push(view);
                }
            }
        }
    }

    /// Every graph that the calls in `from` lead to in `view`: `from` itself
    /// only where it is on a round.
    fn after(&mut self, view: ProgramId, from: BodyId) -> &BTreeSet<BodyId> {
        let leads = &self.leads;
        self.after.entry((view, from)).or_insert_with(|| {
            let mut found = BTreeSet::new();
            let mut waiting = vec![from];
            while let Some(body) = waiting.pop() {
                for lead in leads.get(&body).into_iter().flatten() {
                    let next: &[BodyId] = match lead {
                        Leads::To(next) => std::slice::from_ref(next),
                        Leads::Chosen(programs, bodies) if programs.contains(&view) => {
                            bodies.as_slice()
                        }
                        Leads::Chosen(..) => &[],
                    };
                    waiting.extend(next.iter().filter(|next| found.insert(**next)));
                }
            }
            found
        })
    }
}

/// The graph that a lowered arm runs.
fn arm_graph(program: &Program, arm: &Arm) -> Option<BodyId> {
    let id = arm.callee.declaration()?;
    is_graph(program, id).then(|| arm.instance.map_or(BodyId::Declared(id), BodyId::Instance))
}

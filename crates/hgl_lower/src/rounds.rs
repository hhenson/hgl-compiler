//! Which calls of a dispatch lead back to where they stand (GEN-39g).
//!
//! ```text
//! lowered graphs --[mark]--> Plan::rounds of each dispatch call in them
//! ```
//!
//! Calls lead from a graph to the graphs it calls, and a call of a dispatch
//! to all that it can choose (GEN-39g.2). What it can choose depends on the
//! program, so each program has its own rounds. A target makes the layouts
//! of a round once, and refers to them from the calls on it (GEN-39g.6). A
//! call that an `eval` or a run statement makes stands in no graph, and so
//! on no round.

use std::collections::{BTreeMap, BTreeSet};

use hgl_analyser::hir::Callee;
use hgl_analyser::{Phase, Program};

use crate::body::Lowering;
use crate::instances::Instances;
use crate::services::BodyId;
use crate::sinks::each_call;
use crate::wire::{Call, ProgramId};

/// Where one call leads.
enum Leads {
    /// To the graph it calls, in every program.
    To(BodyId),
    /// To the graphs that a dispatch chooses from in these programs.
    Chosen(Vec<ProgramId>, Vec<BodyId>),
}

/// The graph that `callee` is. `None` for a node, which calls none.
fn graph_of(program: &Program, callee: &Callee, instance: Option<usize>) -> Option<BodyId> {
    let (module, declaration) = callee.declaration()?;
    let phases = &program.modules[module].phases;
    if phases.get(declaration).copied().flatten() != Some(Phase::Graph) {
        return None;
    }
    Some(match instance {
        Some(position) => BodyId::Instance(position),
        None => BodyId::Declared((module, declaration)),
    })
}

fn leads(program: &Program, call: &Call) -> Vec<Leads> {
    let Some(dispatched) = &call.dispatch else {
        return graph_of(program, &call.callee, call.instance)
            .map(Leads::To)
            .into_iter()
            .collect();
    };
    dispatched
        .plans
        .iter()
        .map(|plan| {
            let arms = plan.arms.iter();
            let bodies = arms.filter_map(|arm| graph_of(program, &arm.callee, arm.instance));
            Leads::Chosen(plan.programs.clone(), bodies.collect())
        })
        .collect()
}

/// Every graph that `from` leads to in `view`, `from` among them.
fn reached(
    calls: &BTreeMap<BodyId, Vec<Leads>>,
    view: ProgramId,
    from: BodyId,
) -> BTreeSet<BodyId> {
    let mut found = BTreeSet::new();
    let mut waiting = vec![from];
    while let Some(body) = waiting.pop() {
        if !found.insert(body) {
            continue;
        }
        for lead in calls.get(&body).into_iter().flatten() {
            match lead {
                Leads::To(next) => waiting.push(*next),
                Leads::Chosen(programs, bodies) if programs.contains(&view) => {
                    waiting.extend(bodies);
                }
                Leads::Chosen(..) => {}
            }
        }
    }
    found
}

/// Sets the rounds of each dispatch call in `bodies`.
pub(crate) fn mark(
    program: &Program,
    instances: &Instances,
    bodies: &mut BTreeMap<BodyId, Lowering>,
) {
    if program.dispatch_tables.is_empty() {
        return;
    }
    let mut calls: BTreeMap<BodyId, Vec<Leads>> = BTreeMap::new();
    for (&id, lowered) in bodies.iter_mut() {
        if let Ok(body) = lowered {
            let found = calls.entry(id).or_default();
            each_call(program, instances, &mut body.graph, &mut |call| {
                found.extend(leads(program, call));
            });
        }
    }
    let mut known: BTreeMap<(ProgramId, BodyId), BTreeSet<BodyId>> = BTreeMap::new();
    for (&id, lowered) in bodies.iter_mut() {
        let Ok(body) = lowered else { continue };
        each_call(program, instances, &mut body.graph, &mut |call| {
            let Some(dispatched) = &mut call.dispatch else {
                return;
            };
            for plan in &mut dispatched.plans {
                let arms: Vec<_> = plan
                    .arms
                    .iter()
                    .filter_map(|arm| graph_of(program, &arm.callee, arm.instance))
                    .collect();
                plan.rounds = plan
                    .programs
                    .iter()
                    .copied()
                    .filter(|&view| {
                        arms.iter().any(|&arm| {
                            known
                                .entry((view, arm))
                                .or_insert_with(|| reached(&calls, view, arm))
                                .contains(&id)
                        })
                    })
                    .collect();
            }
        });
    }
}

//! Which calls of a dispatch lead back to where they stand, and which lead
//! into such a round from outside it (GEN-39g).
//!
//! ```text
//! DispatchTable of each program --[mark]--> Plan::rounds, Plan::enters of each call
//! ```
//!
//! The analyser finds the rounds of each program while it checks what the
//! program calls (`hgl_analyser::dispatch_round`). It names a call by the
//! instance that it stands in and by its place. This pass looks up each
//! lowered call so, and decides nothing.
//!
//! A target opens a table of layouts at each call that enters a round, and
//! the calls on the round refer to it (GEN-39g.6). A call that an `eval` or a
//! run statement makes stands in no instance, and so on no round.

use std::collections::{BTreeMap, BTreeSet};

use hgl_analyser::{DispatchRound, InstanceKey, Program, dispatch_caller, dispatch_round};

use crate::body::Lowering;
use crate::instances::Instances;
use crate::runs::Runs;
use crate::services::BodyId;
use crate::sinks::{each_call, each_run_call};
use crate::wire::{Call, ProgramId};

/// The key by which the analyser names `body` as a caller.
pub(crate) fn caller(
    program: &Program,
    instances: &Instances,
    body: BodyId,
) -> Option<InstanceKey> {
    match body {
        BodyId::Instance(position) => {
            let key = instances.at(position)?.key();
            Some(dispatch_caller(program, key.declaration, Some(key), None))
        }
        BodyId::Declared(id) => Some(dispatch_caller(program, id, None, None)),
    }
}

/// Marks `call`, which stands in `caller`, where it is of a dispatch.
fn mark_call(program: &Program, call: &mut Call, caller: Option<&InstanceKey>) {
    let Some(dispatched) = &mut call.dispatch else {
        return;
    };
    for plan in &mut dispatched.plans {
        for &view in &plan.programs {
            match dispatch_round(program, view, &call.callee, caller, call.site) {
                Some(DispatchRound::On) => plan.rounds.push(view),
                Some(DispatchRound::Enters) => plan.enters.push(view),
                None => {}
            }
        }
    }
}

/// Marks the dispatch calls in `bodies`. GEN-39e.7: propagate the programs
/// that choose in a graph to its callers, including through anonymous children.
/// A target can then specialize exactly the graph definitions that need a plan.
pub(crate) fn mark(
    program: &Program,
    instances: &Instances,
    bodies: &mut BTreeMap<BodyId, Lowering>,
) -> BTreeMap<BodyId, BTreeSet<ProgramId>> {
    let mut views = BTreeMap::<BodyId, BTreeSet<ProgramId>>::new();
    if program.dispatch_tables.is_empty() {
        return views;
    }
    let mut callers = BTreeMap::<BodyId, Vec<BodyId>>::new();
    for (&id, lowered) in bodies.iter_mut() {
        if let Ok(body) = lowered {
            let caller = caller(program, instances, id);
            each_call(program, instances, &mut body.graph, &mut |call| {
                mark_call(program, call, caller.as_ref());
                if let Some(dispatch) = &call.dispatch {
                    // TST-1, GEN-39e.7: only test instances may have plans.
                    // The unused ordinary body still needs a program to wire it.
                    let programs = views.entry(id).or_default();
                    for plan in &dispatch.plans {
                        programs.extend(&plan.programs);
                    }
                } else if let Some(target) = call.callee.declaration() {
                    let body = call
                        .instance
                        .map_or(BodyId::Declared(target), BodyId::Instance);
                    callers.entry(body).or_default().push(id);
                }
            });
        }
    }
    let mut pending: Vec<_> = views.keys().copied().collect();
    while let Some(callee) = pending.pop() {
        let Some(parents) = callers.get(&callee) else {
            continue;
        };
        let programs = views[&callee].clone();
        for &parent in parents {
            // Propagate even an empty set once through the calling graphs.
            let unseen = !views.contains_key(&parent);
            let reached = views.entry(parent).or_default();
            let before = reached.len();
            reached.extend(&programs);
            if unseen || reached.len() != before {
                pending.push(parent);
            }
        }
    }
    views
}

/// Marks the dispatch calls that `runs` make.
pub(crate) fn mark_runs(program: &Program, instances: &Instances, runs: &mut Runs) {
    if !program.dispatch_tables.is_empty() {
        each_run_call(program, instances, runs, &mut |call| {
            mark_call(program, call, None);
        });
    }
}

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

use std::collections::BTreeMap;

use hgl_analyser::{DispatchRound, InstanceInputs, InstanceKey, Program, dispatch_round};

use crate::body::Lowering;
use crate::instances::Instances;
use crate::runs::Runs;
use crate::services::BodyId;
use crate::sinks::{each_call, each_run_call};
use crate::wire::Call;

/// The key by which the analyser names `body` as a caller.
fn caller(program: &Program, instances: &Instances, body: BodyId) -> Option<InstanceKey> {
    match body {
        BodyId::Instance(position) => instances.at(position).map(|made| made.key().clone()),
        BodyId::Declared(id) => {
            let inputs = InstanceInputs {
                pack_inputs: Some(&[]),
                ..InstanceInputs::default()
            };
            Some(program.instance_key(id, &[], &[], inputs))
        }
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

/// Marks the dispatch calls in `bodies`.
pub(crate) fn mark(
    program: &Program,
    instances: &Instances,
    bodies: &mut BTreeMap<BodyId, Lowering>,
) {
    if program.dispatch_tables.is_empty() {
        return;
    }
    for (&id, lowered) in bodies.iter_mut() {
        if let Ok(body) = lowered {
            let caller = caller(program, instances, id);
            each_call(program, instances, &mut body.graph, &mut |call| {
                mark_call(program, call, caller.as_ref());
            });
        }
    }
}

/// Marks the dispatch calls that `runs` make.
pub(crate) fn mark_runs(program: &Program, instances: &Instances, runs: &mut Runs) {
    if !program.dispatch_tables.is_empty() {
        each_run_call(program, instances, runs, &mut |call| {
            mark_call(program, call, None);
        });
    }
}

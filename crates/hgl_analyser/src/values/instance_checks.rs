//! Checks instances after the analyser types the program's bodies.
//! Layer 14 in `docs/architecture/analyser-layers.md`.

use hgl_diagnostics::Diagnostics;

use crate::Program;
use crate::const_inputs;
use crate::store_keys::KeyUses;
use crate::types::InstantiationRequest;

use super::{application_views, forwarding_walk, instance_walk, omitted_defaults, sizes};

/// Checks the instances that the admitted `instantiate` `requests` make
/// (GEN-7, GEN-8), adding their store key uses to `store_keys`.
pub(crate) fn check_requests(
    program: &Program,
    requests: Vec<InstantiationRequest>,
    store_keys: &mut KeyUses,
    diagnostics: &mut Diagnostics,
) {
    instance_walk::check_requests(program, requests, store_keys, diagnostics);
}

/// Collects const demands, checks instances and applications, and returns
/// the store key uses found in instances for the whole-program key check.
pub(crate) fn check(program: &mut Program, diagnostics: &mut Diagnostics) -> (KeyUses, bool) {
    let (
        const_demands,
        runtime_store_keys,
        generic_store_bodies,
        generic_payload_bodies,
        changing_store_slots,
    ) = const_inputs::demands(program);
    program.set_const_demands(
        const_demands,
        runtime_store_keys,
        generic_store_bodies,
        generic_payload_bodies,
        changing_store_slots,
    );
    let source = instance_walk::independent_source_bodies(program);
    let read = diagnostics.len();
    let mut instance_calls = omitted_defaults::check(program, &source, diagnostics);
    let mut store_keys = KeyUses::default();
    forwarding_walk::check_instances(
        program,
        &mut instance_calls,
        &source,
        &mut store_keys,
        diagnostics,
    );
    instance_walk::instances_hold(
        program,
        instance_calls,
        &source,
        Some(&mut store_keys),
        read,
        diagnostics,
    );
    instance_walk::check_constant_calls(program, &source, diagnostics);
    let separate = application_views::check(program, diagnostics);
    // TYPE-10, TYPE-11: the sizes each struct application written in a
    // type gives the struct's lists and windows.
    sizes::applied_sizes(program, diagnostics);
    (store_keys, separate)
}

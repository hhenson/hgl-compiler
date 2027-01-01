//! Checks instances after the analyser types the program's bodies.
//! Layer 14 in `docs/architecture/analyser-layers.md`.

use hgl_diagnostics::{Diagnostics, Severity};

use crate::Program;
use crate::body::Term;
use crate::body::terms::Head;
use crate::const_inputs;
use crate::constant::{Constants, Refused, unsettled_comparison};
use crate::program::Binding;
use crate::store_keys::KeyUses;
use crate::types::{Argument, Detail, InstantiationRequest};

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
    check_held_comparisons(program, diagnostics);
    instance_walk::check_constant_calls(program, &source, diagnostics);
    let separate = application_views::check(program, diagnostics);
    // TYPE-10, TYPE-11: the sizes each struct application written in a
    // type gives the struct's lists and windows.
    sizes::applied_sizes(program, diagnostics);
    (store_keys, separate)
}

/// GEN-8c: reports each generic argument of a call that is a comparison of
/// constants with no value. The reader of the calls holds one until the body
/// of the `compare_` it selects is typed (OPS-12), which each now is.
fn check_held_comparisons(program: &Program, diagnostics: &mut Diagnostics) {
    for module in &program.modules {
        for (key, call) in module.applications() {
            for (index, (at, argument)) in call.arguments.iter().enumerate() {
                let Argument::Constant(constant) = argument else {
                    continue;
                };
                let test = module
                    .declarations
                    .iter()
                    .any(|declared| declared.test_only && declared.typing_owner() == key.owner());
                let constants = Constants::default();
                constants.see(crate::TestCandidateScope::of(program, module, test));
                if !unsettled_comparison(
                    &constant.value,
                    program,
                    &constants,
                    super::part_equalities::compare_constants,
                ) || (diagnostics.as_slice().iter())
                    .any(|report| report.severity == Severity::Error && report.primary == *at)
                {
                    continue;
                }
                let place = called_parameter(program, key, index)
                    .map_or_else(|| "this argument".to_string(), |name| format!("`{name}`"));
                let why = Refused::NoConstant("the compiler does not know its value here");
                diagnostics.emit(why.report(*at, &place));
            }
        }
    }
}

/// The name of the generic parameter that takes the argument written at
/// `index` of the call `key`. `None` where no one declaration is called.
fn called_parameter(program: &Program, key: crate::body::TermKey, index: usize) -> Option<&str> {
    let Term::Apply {
        head: Head::Callable(callee),
        ..
    } = program.body_tree.owner(key.owner()).term(key.term())
    else {
        return None;
    };
    let Binding::Declarations {
        module,
        declarations,
    } = program.binding_of(key.owner(), *callee)?
    else {
        return None;
    };
    let [declaration] = declarations.as_slice() else {
        return None;
    };
    let Detail::Callable(signature) = program.modules[*module].details.get(*declaration)? else {
        return None;
    };
    let slot = *signature.written_generics().get(index)?;
    Some(&signature.generics[slot].name)
}

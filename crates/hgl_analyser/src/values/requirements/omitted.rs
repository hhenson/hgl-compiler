//! The instances an omitted default makes (UNIT-8, TYPE-5): which of its
//! calls depend on the arguments of the call or construction that leaves
//! it out, and when those arguments are all known.

use hgl_diagnostics::Location;

use super::{Made, packs_pass_on, passes_on, reflects, resolved_default_argument};
use crate::declared::names_parameter;
use crate::hir;
use crate::types::Argument;
use crate::values::fit::whole;

/// Whether every generic argument the omitted `default` depends on is
/// concrete, so that it can be read with them. `own` are the parameters
/// of the declaration that writes it.
pub(crate) fn default_arguments_settled(
    default: &hir::DefaultExpr,
    own: &[Location],
    generics: &[Argument],
    type_packs: &[hir::TypePackArgument],
) -> bool {
    let any = default.needs_pack_specialization() || default.needs_type_specialization();
    generics.iter().enumerate().all(|(index, argument)| {
        settled_argument(index, argument, type_packs)
            || !any
                && own
                    .get(index)
                    .is_some_and(|&at| !default.names_generic_parameter(&[at]))
    })
}

/// A type pack's slot in the generic arguments is a placeholder: the pack
/// itself carries the resolved keys and types, an empty pack's too
/// (GEN-10).
pub(in crate::values) fn settled_argument(
    index: usize,
    argument: &Argument,
    type_packs: &[hir::TypePackArgument],
) -> bool {
    let Some(pack) = type_packs.iter().find(|pack| pack.parameter == index) else {
        return resolved_default_argument(argument);
    };
    !pack.infer_from_arguments
        && pack.forwarded_from.is_none()
        && pack
            .types_with_prefix()
            .all(|ty| whole(ty) && !names_parameter(ty))
}

/// Whether `call`, which a default makes, names one of `declared`, the
/// generic parameters of the declaration that writes the default. The
/// omission gives those, so it makes the call's instance (UNIT-8).
pub(in crate::values) fn default_passes_arguments(call: &Made, declared: &[Location]) -> bool {
    call.required.is_none()
        && (passes_on(&call.generics, declared)
            || reflects(&call.generics, declared)
            || packs_pass_on(&call.type_packs, declared)
            || call
                .type_packs
                .iter()
                .any(|pack| pack.forwarded_from.is_some_and(|at| declared.contains(&at))))
}

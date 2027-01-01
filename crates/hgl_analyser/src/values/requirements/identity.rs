//! Types a call passes on from the generic body it is written in (GEN-7c).
//! `U` is no one type there, so a comparison of it is not told, except
//! that it is one type with itself: `A == B` holds of `(x, y)` where both
//! are a `U`, whatever `U` is, and that no `list<U>` is an `i64`
//! ([`types_may_meet`]).

use crate::body::terms::Predicate;
use crate::declared::names_parameter;
pub(crate) use crate::declared::types_may_meet;
pub(super) use crate::declared::types_meet_under;
use crate::hir::TypePackArgument;
use crate::types::{Argument, ConstantValue, GenericKind, GenericParameter, Type};
use crate::values::SourceUse;
use crate::values::fit::whole;
use crate::values::operands::SourceOperands;

/// Whether the call supplies each generic parameter of the callee that
/// `written` names. One it does not would stand in the type read as the
/// caller's own, where a declaration calls itself.
pub(super) fn supplied(
    written: &Type,
    parameters: &[GenericParameter],
    (generics, packs): (&[Argument], &[TypePackArgument]),
) -> bool {
    !written.any_part(
        &|part| {
            let (Type::Parameter { at, .. } | Type::PackMember { pack: at, .. }) = part else {
                return false;
            };
            parameters
                .iter()
                .position(|generic| generic.at == *at)
                .is_some_and(|slot| match parameters[slot].kind {
                    GenericKind::Pack { .. } => !packs
                        .iter()
                        .any(|pack| pack.parameter == slot && pack.forwarded_from.is_none()),
                    _ => !matches!(generics.get(slot), Some(Argument::Type(_))),
                })
        },
        &|_| false,
    )
}

/// Whether `ty` is known but for the generic parameters it names.
pub(super) fn symbolic(ty: &Type) -> bool {
    whole(ty)
        && names_parameter(ty)
        && !ty.any_part(&|_| false, &|constant| {
            matches!(constant.value, ConstantValue::Unknown)
        })
}

/// What the relation `node` comes to where `same` holds of its left operand
/// and the right, or a member of the set on the right. `None` for any other:
/// two that are not known to be the same may be so in an instance.
pub(super) fn one_and_the_same(
    node: &SourceUse,
    same: impl Fn(&SourceUse, &SourceUse) -> bool,
) -> Option<bool> {
    let (left, right) = node.predicate_pair()?;
    match node.predicate()? {
        Predicate::Equal => same(&left, &right).then_some(true),
        Predicate::NotEqual => same(&left, &right).then_some(false),
        Predicate::Membership if right.constraint_set() => right
            .parts()
            .any(|member| same(&left, &member))
            .then_some(true),
        _ => None,
    }
}

/// [`one_and_the_same`] of operands that are types, each read by `project`,
/// where `equal` tells whether two are one type. Where none can be one,
/// [`super::stated::stated_equality`] says so.
pub(super) fn one_type(
    node: &SourceUse,
    project: impl Fn(&SourceUse) -> Option<Type>,
    equal: impl Fn(&Type, &Type) -> bool,
) -> Option<bool> {
    let subject = project(&node.predicate_pair()?.0)?;
    one_and_the_same(node, |_, other| {
        project(other).is_some_and(|ty| equal(&ty, &subject))
    })
}

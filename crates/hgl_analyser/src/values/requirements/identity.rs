//! Types a call passes on from the generic body it is written in (GEN-7c).
//! `U` is no one type there, so a comparison of it is not told, except
//! that it is one type with itself: `A == B` holds of `(x, y)` where both
//! are a `U`, whatever `U` is, and that no `list<U>` is an `i64`
//! ([`types_may_meet`]).

use super::{ConstraintKey, PackScope};
use crate::body::terms::Predicate;
pub(crate) use crate::declared::types_may_meet;
pub(super) use crate::declared::types_meet_under;
use crate::declared::{names_parameter, same_type};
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

/// What the relation `node` comes to where its left operand is one type
/// with the right, or with a member of the set. `None` for any other: two
/// that differ here may be one type in an instance, and
/// [`super::stated::stated_equality`] says where none can.
pub(super) fn one_type(
    node: &SourceUse,
    scope: &PackScope<'_>,
    keys: &[ConstraintKey<'_>],
) -> Option<bool> {
    let (left, right) = node.predicate_pair()?;
    let subject = (scope.symbolic)(&left, keys)?;
    let same = |operand: &SourceUse| {
        (scope.symbolic)(operand, keys).is_some_and(|ty| same_type(&ty, &subject) == Some(true))
    };
    match node.predicate()? {
        Predicate::Equal => same(&right).then_some(true),
        Predicate::NotEqual => same(&right).then_some(false),
        Predicate::Membership if right.constraint_set() => {
            right.parts().any(|member| same(&member)).then_some(true)
        }
        _ => None,
    }
}

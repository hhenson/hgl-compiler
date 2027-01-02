//! What a requirement's judgement knows of a constant: whether its value
//! is worked out, and how two of them compare (GEN-3).

use super::{Condition, Unvalued};
use crate::types::{Argument, ConstantValue, Type};

/// Whether `value` is worked out, and names no parameter.
pub(in crate::values) fn resolved_default_constant(value: &ConstantValue) -> bool {
    match value {
        ConstantValue::Struct(ty, fields) => {
            known_type(ty)
                && fields
                    .iter()
                    .all(|(_, value)| resolved_default_constant(value))
        }
        ConstantValue::Boxed(ty, value, _) => known_type(ty) && resolved_default_constant(value),
        ConstantValue::Member(member) => member.of.is_some(),
        ConstantValue::List(values)
        | ConstantValue::Tuple(values)
        | ConstantValue::Set(values, _)
        | ConstantValue::Dict(values, _) => values.iter().all(resolved_default_constant),
        ConstantValue::Parameter { .. }
        | ConstantValue::PackKeyMembership { .. }
        | ConstantValue::Named { .. }
        | ConstantValue::Octets { .. }
        | ConstantValue::Constructed { .. }
        | ConstantValue::Field(..)
        | ConstantValue::Entry(..)
        | ConstantValue::BoxRead(..)
        | ConstantValue::Compared(..)
        | ConstantValue::Unary(..)
        | ConstantValue::Binary(..)
        | ConstantValue::Choice(..)
        | ConstantValue::Unevaluated
        | ConstantValue::Unknown => false,
        _ => true,
    }
}

/// A concrete application names no type or value parameter and uses
/// only known constant values, including those nested inside its types.
pub(in crate::values) fn resolved_default_argument(argument: &Argument) -> bool {
    match argument {
        Argument::Type(ty) => !ty.any_part(
            &|part| matches!(part, Type::Parameter { .. } | Type::Unknown | Type::Hole),
            &|constant| !resolved_default_constant(&constant.value),
        ),
        Argument::Constant(constant) => resolved_default_constant(&constant.value),
        Argument::NoResult => true,
    }
}

/// Whether every generic argument of a call or an application is known:
/// no part of one waits for a parameter, for a pack no call has given
/// (GEN-17) or for a `type(...)` (TYPE-18), in a type held as a constant
/// too. A `requires` not told for these is one this compiler cannot judge.
pub(in crate::values) fn all_known(generics: &[Argument]) -> bool {
    generics.iter().all(|argument| match argument {
        Argument::Type(ty) => known_type(ty),
        Argument::Constant(constant) => known_constant(&constant.value),
        Argument::NoResult => true,
    })
}

/// GEN-7c: a list mark with no unresolved element type or size.
pub(super) fn known_list(ty: &Type) -> bool {
    matches!(ty, Type::List { .. }) && known_type(ty)
}

/// Whether no part of a type waits ([`all_known`]).
fn known_type(ty: &Type) -> bool {
    !ty.any_part(
        &|part| {
            matches!(
                part,
                Type::Parameter { .. }
                    | Type::PackMember { .. }
                    | Type::Expansion { .. }
                    | Type::Unknown
                    | Type::Hole
            )
        },
        &|constant| !known_constant(&constant.value),
    )
}

/// Whether a constant is known, and no part of a type in it waits
/// ([`all_known`]).
pub(in crate::values) fn known_constant(value: &ConstantValue) -> bool {
    match value {
        ConstantValue::Struct(ty, fields) => {
            known_type(ty) && fields.iter().all(|(_, value)| known_constant(value))
        }
        ConstantValue::Boxed(ty, value, _) => known_type(ty) && known_constant(value),
        ConstantValue::Type(ty) => known_type(ty),
        ConstantValue::List(values)
        | ConstantValue::Tuple(values)
        | ConstantValue::Set(values, _)
        | ConstantValue::Dict(values, _) => values.iter().all(known_constant),
        ConstantValue::RangeLength(from, to) => known_constant(from) && known_constant(to),
        ConstantValue::DeferredTypeQuery(_)
        | ConstantValue::DeferredDefaultQuery { .. }
        | ConstantValue::InstanceTypeQuery { .. } => false,
        _ => resolved_default_constant(value),
    }
}

/// True where `value` is, or holds, a constant this compiler does not
/// work out: one held by its name (`ConstantValue::Named`), or one not
/// worked out. A generic value parameter is none: it is given its value
/// where the call that gives it is read.
pub(super) fn unworked(value: &ConstantValue) -> bool {
    match value {
        ConstantValue::Struct(_, fields) => fields.iter().any(|(_, value)| unworked(value)),
        ConstantValue::Named { .. } | ConstantValue::Unevaluated => true,
        // OPS-12: one still held waits for the candidate that it selects.
        ConstantValue::Binary(crate::hir::BinaryOperator::Compare, _, _) => true,
        ConstantValue::BoxRead(_, operand)
        | ConstantValue::Compared(operand, _)
        | ConstantValue::Boxed(_, operand, _)
        | ConstantValue::Unary(_, operand)
        | ConstantValue::Field(operand, _, _)
        | ConstantValue::Octets { read: operand, .. }
        | ConstantValue::Constructed { from: operand, .. } => unworked(operand),
        ConstantValue::Binary(_, left, right) | ConstantValue::Entry(left, right, _) => {
            unworked(left) || unworked(right)
        }
        ConstantValue::Choice(parts) => parts.iter().any(unworked),
        ConstantValue::List(values)
        | ConstantValue::Tuple(values)
        | ConstantValue::Set(values, _)
        | ConstantValue::Dict(values, _) => values.iter().any(unworked),
        _ => false,
    }
}

/// [`ConstantValue::equals`] of two values a condition compares, noting
/// in `of` where it is not told for a value not worked out.
pub(super) fn compared(
    left: &ConstantValue,
    right: &ConstantValue,
    of: &Condition,
) -> Option<bool> {
    let told = left.equals(right);
    if told.is_none() && (unworked(left) || unworked(right)) {
        of.note_unvalued(Unvalued::Constant);
    }
    told
}

/// GEN-3: "the membership of a constant in a set of constants": it holds
/// where the constant is one of them, and does not where it is known to be
/// none. `told` says of each member whether it is the one, and `None` where
/// that is not known.
pub(super) fn one_of(told: impl Iterator<Item = Option<bool>>) -> Option<bool> {
    let mut found = Some(false);
    for member in told {
        match member {
            Some(true) => return Some(true),
            Some(false) => {}
            None => found = None,
        }
    }
    found
}

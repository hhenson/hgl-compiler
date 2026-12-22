//! What a requirement's judgement knows of a constant: whether its value
//! is worked out, and how two of them compare (GEN-3).

use super::Condition;
use crate::types::{Argument, ConstantValue, Type};

fn resolved_default_constant(value: &ConstantValue) -> bool {
    match value {
        ConstantValue::Member(member) => member.of.is_some(),
        ConstantValue::List(values) | ConstantValue::Tuple(values) => {
            values.iter().all(resolved_default_constant)
        }
        ConstantValue::Parameter { .. }
        | ConstantValue::Named { .. }
        | ConstantValue::Constructed { .. }
        | ConstantValue::Field(..)
        | ConstantValue::Entry(..)
        | ConstantValue::Unary(..)
        | ConstantValue::Binary(..)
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
            &|part| matches!(part, Type::Parameter { .. } | Type::Unknown),
            &|constant| !resolved_default_constant(&constant.value),
        ),
        Argument::Constant(constant) => resolved_default_constant(&constant.value),
        Argument::NoResult => true,
    }
}

/// True where `value` is, or holds, a constant this compiler does not
/// work out: one held by its name (`ConstantValue::Named`), or one not
/// worked out. A generic value parameter is none: it is given its value
/// where the call that gives it is read.
pub(super) fn unworked(value: &ConstantValue) -> bool {
    match value {
        ConstantValue::Named { .. } | ConstantValue::Unevaluated => true,
        ConstantValue::Unary(_, operand)
        | ConstantValue::Field(operand, _)
        | ConstantValue::Constructed { from: operand, .. } => unworked(operand),
        ConstantValue::Binary(_, left, right) | ConstantValue::Entry(left, right) => {
            unworked(left) || unworked(right)
        }
        ConstantValue::List(values) | ConstantValue::Tuple(values) => values.iter().any(unworked),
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
        of.unvalued.set(true);
    }
    told
}

/// GEN-3: "the membership of a constant in a set of constants": it holds
/// where `value` is one of `members`, and does not where it is known to be
/// none. A member that is `None` is not known.
pub(super) fn one_of(
    value: &ConstantValue,
    members: impl Iterator<Item = Option<ConstantValue>>,
    of: &Condition,
) -> Option<bool> {
    let mut found = Some(false);
    for member in members {
        match member.and_then(|member| compared(value, &member, of)) {
            Some(true) => return Some(true),
            Some(false) => {}
            None => found = None,
        }
    }
    found
}

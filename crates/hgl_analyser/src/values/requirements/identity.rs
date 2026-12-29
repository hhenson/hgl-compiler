//! Types a call passes on from the generic body it is written in (GEN-7c).
//! `U` is no one type there, so a comparison of it is not told, except
//! that it is one type with itself: `A == B` holds of `(x, y)` where both
//! are a `U`, whatever `U` is, and that no `list<U>` is an `i64`
//! ([`types_may_meet`]).

use super::{ConstraintKey, PackScope};
use crate::body::terms::Predicate;
use crate::constant::ConstantSubstitution;
use crate::declared::{names_parameter, same_type};
use crate::hir::TypePackArgument;
use crate::types::{
    Argument, Constant, ConstantValue, GenericKind, GenericParameter, NamedKind, Type,
};
use crate::values::SourceUse;
use crate::values::fit::whole;
use crate::values::operands::SourceOperands;
use hgl_diagnostics::Location;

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

/// True when some valid instantiation of the generics they name may make
/// `left` and `right` normalize to the same type (TYPE-9, TYPE-10, TYPE-14,
/// TYPE-16, GEN-7). Used only so an open bound never discards a type that
/// an unresolved normalizing or open form can later become, and a relation
/// is told false of a caller's type only where no instance makes it true.
/// `is_pack` says whether the parameter declared at a place is a type pack.
pub(crate) fn types_may_meet(
    left: &Type,
    right: &Type,
    is_pack: &dyn Fn(Location) -> bool,
) -> bool {
    types_meet_under(left, right, is_pack, &|_| false)
}

/// GEN-7c.2: a caller type left unrestricted after admission must fit
/// for every choice. It can match itself or a still-open callee input,
/// but cannot promise a particular shape such as a struct.
pub(super) fn types_meet_under(
    left: &Type,
    right: &Type,
    is_pack: &dyn Fn(Location) -> bool,
    unrestricted: &dyn Fn(Location) -> bool,
) -> bool {
    let meet = |left: &Type, right: &Type| types_meet_under(left, right, is_pack, unrestricted);
    for (parameter, other) in [(left, right), (right, left)] {
        // GEN-3d: stripping null still admits every non-null type of
        // an unrestricted input. It cannot guarantee a struct either.
        let mut input = parameter;
        while let Type::StripNull(inner) = input {
            input = inner;
        }
        if let Type::Parameter { at, .. } = input
            && unrestricted(*at)
        {
            if parameter == other {
                return true;
            }
            return match other {
                Type::Parameter { at: second, .. } => !unrestricted(*second),
                Type::Unknown | Type::PackMember { .. } => true,
                _ => false,
            };
        }
    }
    fn atomic_may_unwrap(payload: &Type) -> bool {
        match payload {
            Type::Unknown
            | Type::Parameter { .. }
            | Type::PackMember { .. }
            | Type::StripNull(_)
            | Type::Scalar(_)
            | Type::Error
            | Type::Result { .. }
            | Type::Atomic(_)
            | Type::Delta(_)
            | Type::Named {
                kind: NamedKind::Enum | NamedKind::Native,
                ..
            } => true,
            Type::Nullable(inner) => atomic_may_unwrap(inner),
            _ => false,
        }
    }
    fn delta_may_normalize(of: &Type) -> bool {
        match of {
            Type::Unknown
            | Type::Parameter { .. }
            | Type::PackMember { .. }
            | Type::StripNull(_)
            | Type::Scalar(_)
            | Type::Error
            | Type::ErrorContext
            | Type::Result { .. }
            | Type::Named {
                kind: NamedKind::Enum | NamedKind::Native,
                ..
            }
            | Type::Delta(_)
            | Type::RollingWindow { .. } => true,
            // TYPE-16: `delta<tuple<>>` is `tuple<>`, which a tuple of
            // nothing but packs may come to (GEN-10).
            Type::Tuple(elements) => elements
                .iter()
                .all(|element| matches!(element, Type::Parameter { .. } | Type::Expansion { .. })),
            Type::Atomic(inner) => match inner.as_ref() {
                // TYPE-16: `delta<atomic<W?>>` is a type of its own when W
                // is composite, and normalizes via TYPE-9 when W is not.
                Type::Nullable(payload) => atomic_may_unwrap(payload),
                _ => true,
            },
            Type::Nullable(inner) => match inner.as_ref() {
                // TYPE-16: a delta with its own identity is an ordinary
                // value. Its nullable's delta keeps that identity too.
                Type::Delta(payload) => delta_may_normalize(payload),
                Type::Unknown
                | Type::Parameter { .. }
                | Type::PackMember { .. }
                | Type::StripNull(_)
                | Type::RollingWindow { .. }
                | Type::Atomic(_)
                | Type::Signal
                | Type::Nullable(_) => true,
                _ => false,
            },
            _ => false,
        }
    }
    let delta_can_change_shape = |ty: &Type| match ty {
        Type::Unknown | Type::Parameter { .. } | Type::PackMember { .. } | Type::StripNull(_) => {
            true
        }
        Type::Delta(inner) => delta_may_normalize(inner),
        _ => false,
    };
    if delta_can_change_shape(left) || delta_can_change_shape(right) {
        return true;
    }
    // TYPE-9: `Type::atomic(payload)` either stays `Atomic(payload)` or
    // unwraps to `payload` when `payload` is non-composite (`whole`), so
    // `atomic<T?>` can meet `i64?` or `atomic<list<i64>?>` but never `i64`
    // or `list<i64>?`.
    match (left, right) {
        (Type::Atomic(left_inner), Type::Atomic(right_inner)) => {
            return meet(left_inner, right_inner)
                || (atomic_may_unwrap(left_inner) && meet(left_inner, right))
                || (atomic_may_unwrap(right_inner) && meet(left, right_inner));
        }
        (Type::Atomic(inner), other) | (other, Type::Atomic(inner)) => {
            return atomic_may_unwrap(inner) && atomic_may_unwrap(other) && meet(inner, other);
        }
        _ => {}
    }
    let constants_may_meet = |left: &Constant, right: &Constant| {
        matches!(left.value, ConstantValue::Unknown)
            || matches!(right.value, ConstantValue::Unknown)
            || left.value.same(&right.value) != Some(false)
    };
    // GEN-10, GEN-30: `...Ts` and `...list<Ts>` stand for any number of types.
    let is_pack_type = |ty: &Type| match ty {
        Type::Parameter { at, .. } => is_pack(*at),
        Type::Expansion { .. } => true,
        _ => false,
    };
    match (left, right) {
        (
            Type::Named {
                module,
                declaration,
                arguments,
                widths,
                ..
            },
            Type::Named {
                module: other_module,
                declaration: other_declaration,
                arguments: other_arguments,
                widths: other_widths,
                ..
            },
        ) => {
            if module != other_module || declaration != other_declaration {
                return false;
            }
            let has_pack = |args: &[Argument]| {
                args.iter()
                    .any(|arg| matches!(arg, Argument::Type(ty) if is_pack_type(ty)))
            };
            if has_pack(arguments) || has_pack(other_arguments) {
                return true;
            }
            widths == other_widths
                && arguments.len() == other_arguments.len()
                && arguments
                    .iter()
                    .zip(other_arguments)
                    .all(|pair| match pair {
                        (Argument::Type(left), Argument::Type(right)) => meet(left, right),
                        (Argument::Constant(left), Argument::Constant(right)) => {
                            constants_may_meet(left, right)
                        }
                        (Argument::NoResult, Argument::NoResult) => true,
                        _ => false,
                    })
        }
        (Type::Tuple(left), Type::Tuple(right)) => {
            if left.iter().any(is_pack_type) || right.iter().any(is_pack_type) {
                return true;
            }
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|(left, right)| meet(left, right))
        }
        (
            Type::List { element, size },
            Type::List {
                element: other_element,
                size: other_size,
            },
        ) => {
            let sizes = match (size, other_size) {
                (Some(left), Some(right)) => {
                    constants_may_meet(left, right)
                        || left.value.same_extent(&right.value)
                        || right.value.same_extent(&left.value)
                }
                (Some(size), None) | (None, Some(size)) => size.value.key().is_none(),
                (None, None) => true,
            };
            sizes && meet(element, other_element)
        }
        (Type::Keyed(left, a), Type::Keyed(right, b)) => a == b && meet(left, right),
        (Type::Set(left), Type::Set(right))
        | (Type::Endpoint(left), Type::Endpoint(right))
        | (Type::Delta(left), Type::Delta(right)) => meet(left, right),
        (Type::Nullable(left_inner), Type::Nullable(right_inner)) => {
            // TYPE-14: if a payload becomes nullable, its outer nullable
            // collapses. TYPE-9 can do this to an atomic of a nullable.
            meet(left_inner, right_inner) || meet(left_inner, right) || meet(left, right_inner)
        }
        (
            Type::Dict { key, value },
            Type::Dict {
                key: other_key,
                value: other_value,
            },
        ) => meet(key, other_key) && meet(value, other_value),
        (
            Type::RollingWindow {
                value,
                maximum,
                minimum,
            },
            Type::RollingWindow {
                value: other_value,
                maximum: other_maximum,
                minimum: other_minimum,
            },
        ) => {
            let minimum = minimum.as_ref().unwrap_or(maximum);
            let other_minimum = other_minimum.as_ref().unwrap_or(other_maximum);
            constants_may_meet(maximum, other_maximum)
                && constants_may_meet(minimum, other_minimum)
                && meet(value, other_value)
        }
        (
            Type::Result { value, error },
            Type::Result {
                value: other_value,
                error: other_error,
            },
        ) => meet(value, other_value) && meet(error, other_error),
        (Type::Trace { cell: left, .. }, Type::Trace { cell: right, .. }) => {
            names_parameter(left) || names_parameter(right) || meet(left, right)
        }
        (Type::Function(left), Type::Function(right)) => {
            // FN-16: a function fits either result mark.
            if left.value != right.value {
                return false;
            }
            if left.named_pack.is_some() || right.named_pack.is_some() {
                return true;
            }
            let left_params: Vec<_> = left.ordinary_parameters().collect();
            let right_params: Vec<_> = right.ordinary_parameters().collect();
            if left_params
                .iter()
                .chain(&right_params)
                .any(|param| param.declared().is_some_and(|decl| decl.pack.is_some()))
            {
                return true;
            }
            let results = match (&left.result, &right.result) {
                (Some(left), Some(right)) => meet(left, right),
                (None, None) => true,
                (Some(_), None) => left.result_admits_none,
                (None, Some(_)) => right.result_admits_none,
            };
            results
                && left_params.len() == right_params.len()
                && left_params
                    .iter()
                    .zip(&right_params)
                    .all(|(left, right)| meet(left.ty(), right.ty()))
        }
        (Type::Scalar(left), Type::Scalar(right)) => left == right,
        (Type::TypeValue, Type::TypeValue)
        | (Type::Signal, Type::Signal)
        | (Type::Error, Type::Error)
        | (Type::ErrorContext, Type::ErrorContext) => true,
        _ => false,
    }
}

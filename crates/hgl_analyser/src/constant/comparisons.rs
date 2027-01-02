//! Comparisons that a constant still holds, and where each is worked out
//! (part of the constant reader, layer 5).
//!
//! Which candidate a comparison selects is known only once the declarations
//! are read, and where it names a generic parameter, once an instance has
//! given that (GEN-5, GEN-7, OPS-12). Until then the constant holds the
//! comparison. The functions here say whether a constant holds one, work it
//! out with the candidate its scope selects, and say when one has no value
//! here (GEN-8c). `==` itself is in the reader, [`compares`](super::compares).

use super::{
    CompareConstants, ConstantSubstitution, Constants, Scope, Typed, computed, enum_type,
    fails_when_given, given_type, has_deferred_type_query, needs_evaluation, non_null,
    operator_calls, ordinary_type, parts, typed_operand,
};
use crate::hir::BinaryOperator;
use crate::program::Program;
use crate::type_facts::contains_query;
use crate::types::{ConstantValue, MemberOf, NamedKind, Type};

/// Compare constructed or named values only after candidate selection, and
/// two scalars whose `<=>` is still held ([`scalar_outcome`](super::scalar_outcome)) or operands held
/// with their types ([`with_type`](super::with_type)).
pub(super) fn has_comparison_operand(value: &ConstantValue) -> bool {
    computed::copied_parts(value).any(|part| {
        matches!(
            part,
            ConstantValue::Named { .. }
                | ConstantValue::Struct(..)
                | ConstantValue::Binary(BinaryOperator::Compare, _, _)
        ) || typed_operand(part).is_some()
    })
}

/// GEN-5, OPS-12: whether a comparison in `value` waits for its candidate, one
/// of two scalars or of two collections ([`ConstantValue::Compared`]).
fn awaits_selection(value: &ConstantValue) -> bool {
    computed::copied_parts(value).any(|part| matches!(part, ConstantValue::Compared(..)))
}

/// GEN-3, OPS-12: whether `==` or `!=` of the known constant `value` is for the
/// scope to answer ([`compares`](super::compares)): the program declares a
/// candidate that may take the type of a scalar or an enum member, a whole-set
/// candidate for a set (COLL-11 leaves elements to keys), or any equality
/// candidate at all for a struct, a list, a tuple or a dictionary, whose parts
/// it may take. One held by its name, and a part of one, is of its declared
/// type.
pub(crate) fn compares_in_scope(program: &Program, value: &ConstantValue) -> bool {
    match value {
        ConstantValue::Named { .. } | ConstantValue::Field(..) | ConstantValue::Entry(..) => {
            let ty = parts::type_from_its_name(value, program, &Constants::unscoped());
            ty.is_some_and(|ty| match non_null(&ty) {
                Type::List { .. }
                | Type::Tuple(_)
                | Type::Dict { .. }
                | Type::Named {
                    kind: NamedKind::Struct,
                    ..
                } => operator_calls::declares_equality(program),
                Type::Set(_) => operator_calls::type_may_compare(program, &ty),
                ty => operator_calls::may_select(program, true, Some(ty)),
            })
        }
        ConstantValue::Struct(..)
        | ConstantValue::List(_)
        | ConstantValue::Tuple(_)
        | ConstantValue::Dict(..) => operator_calls::declares_equality(program),
        ConstantValue::Set(..) | ConstantValue::StringSet(_) => {
            operator_calls::positions_may_compare(program, value)
        }
        ConstantValue::Boxed(_, value, _) => compares_in_scope(program, value),
        _ => ordinary_type(program, value)
            .is_some_and(|ty| operator_calls::may_select(program, true, Some(&ty))),
    }
}

/// GEN-8c: whether a comparison of two scalars in `value` has both its
/// operands and no outcome: this compiler does not evaluate the candidate
/// selected for them. [`worked_out`](super::worked_out) asks of the operands alone, so a place
/// that requires a constant asks this too. One that an instance may yet skip is
/// left to the instance (EXPR-6, GEN-7l).
pub(crate) fn unselected(value: &ConstantValue) -> bool {
    computed::sure_parts(value).any(|part| {
        part.scoped_comparison()
            .is_some_and(|(_, left, right)| !needs_evaluation(left) && !needs_evaluation(right))
    })
}

/// GEN-5, OPS-12: `read` with its comparisons of two scalars or collections
/// worked out by the candidates that `scope` sees, once the declarations are
/// read.
pub(super) fn selected_in(read: Typed, scope: &Scope) -> Typed {
    if scope.constants.defer_type_queries
        || scope.constants.defer_comparisons
        || !awaits_instance(&read.value)
    {
        return read;
    }
    compared_in(read, scope)
}

/// UNIT-13, TST-1: settle comparisons in a constant's declaring view before
/// caching it, and replace any comparison that remains unsettled there with
/// [`ConstantValue::Unevaluated`] so another view cannot select for it later.
pub(super) fn settle_in_scope(read: Typed, scope: &Scope) -> Typed {
    if scope.constants.defer_type_queries
        || scope.constants.defer_comparisons
        || scope.program.comparisons.compare.is_none()
    {
        return read;
    }
    let mut read = compared_in(read, scope);
    if unsettled_comparison(&read.value, scope.program, scope.constants) {
        read.value = drop_unsettled(read.value, scope.program, scope.constants);
    }
    read
}

/// Replace unsettled comparisons with [`ConstantValue::Unevaluated`] while
/// keeping settled sibling entries intact.
fn drop_unsettled(value: ConstantValue, program: &Program, constants: &Constants) -> ConstantValue {
    if !unsettled_comparison(&value, program, constants) {
        return value;
    }
    let part = |value| drop_unsettled(value, program, constants);
    match value {
        ConstantValue::List(parts) => ConstantValue::List(parts.into_iter().map(part).collect()),
        ConstantValue::Tuple(parts) => ConstantValue::Tuple(parts.into_iter().map(part).collect()),
        ConstantValue::Set(parts, written) => {
            ConstantValue::Set(parts.into_iter().map(part).collect(), written)
        }
        ConstantValue::Dict(parts, written) => {
            ConstantValue::Dict(parts.into_iter().map(part).collect(), written)
        }
        ConstantValue::Struct(ty, fields) => {
            ConstantValue::Struct(ty, fields.into_iter().map(|(k, v)| (k, part(v))).collect())
        }
        ConstantValue::Boxed(ty, inner, lifted) => {
            ConstantValue::Boxed(ty, Box::new(part(*inner)), lifted)
        }
        _ => ConstantValue::Unevaluated,
    }
}

/// OPS-2, OPS-12, CTRL-10: `read`, a guard, with its comparisons of constructed
/// and named constants worked out where their fields tell them. One that names a
/// generic parameter waits for an instance (GEN-7), and any other that is not
/// told is left in it.
pub(super) fn told_in(read: Typed, scope: &Scope) -> Typed {
    if !holds_comparison(&read.value)
        || crate::type_facts::symbolic(&read.value)
        || !comparisons_told(&read.value, scope.program)
    {
        return read;
    }
    compared_in(read, scope)
}
/// GEN-5, OPS-12: whether `value` holds a comparison of two scalars, or of two
/// collections, that waits for a candidate. An instance that gives what it
/// names settles it.
pub(crate) fn awaits_instance(value: &ConstantValue) -> bool {
    awaits_selection(value)
        || comparisons_in(value)
            .flatten()
            .any(|operand| typed_operand(operand).is_some())
}

/// GEN-5, OPS-12: `value`, whose parameters an instance has given, with its
/// comparisons of two scalars, or of two collections, worked out. Any other
/// value is unchanged.
pub(crate) fn scalars_compared(
    value: ConstantValue,
    program: &Program,
    constants: &Constants,
    select: CompareConstants,
) -> ConstantValue {
    if !awaits_instance(&value) {
        return value;
    }
    fold_instance_operation(value, program, constants, Some(select))
}

/// GEN-5, GEN-7: `value`, a constant in a type that an instance has placed,
/// with its comparisons of two scalars, or of two collections (OPS-2), worked
/// out. A type is one in every view of the candidates (TST-1, UNIT-14): the
/// ordinary one selects for the module's own code, and what a test declares
/// changes no type of that. Each comparison of two collections that a test
/// wrote is settled with the candidates of tests, beside any that the module
/// wrote: an inherited field's type can hold both. So is one of two scalars. `None` for a constant with
/// no such comparison.
pub(crate) fn settled_in_type(value: &ConstantValue, program: &Program) -> Option<ConstantValue> {
    let select = program.comparisons.compare?;
    if !awaits_instance(value) {
        return None;
    }
    let constants = Constants::by_origin();
    Some(scalars_compared(value.clone(), program, &constants, select))
}

/// Whether `value` holds a comparison of a constructed or named constant.
pub(crate) fn holds_comparison(value: &ConstantValue) -> bool {
    comparisons_in(value).next().is_some()
}

/// The operands of each comparison in `value` that has a constructed or named
/// constant on a side.
fn comparisons_in(value: &ConstantValue) -> impl Iterator<Item = [&ConstantValue; 2]> {
    computed::copied_parts(value).filter_map(|part| match part {
        ConstantValue::Binary(operator, left, right)
            if operator.is_comparison()
                && *operator != BinaryOperator::Membership
                && (has_comparison_operand(left) || has_comparison_operand(right)) =>
        {
            // The mark of a comparison of scalars is no part of its operand.
            Some([left, right].map(|operand| match &**operand {
                ConstantValue::Compared(operand, _) => &**operand,
                operand => operand,
            }))
        }
        _ => None,
    })
}

/// Whether `value` is an operation on a named constant, or a read of an entry
/// that a comparison of one decides: `XS[(if t == C { 0 } else { 1 })]`, itself
/// or in a part: `[(A == B)]`. Any other read of a part is kept as it is
/// (UNIT-13), and so is one whose comparison the fields do not tell (OPS-14).
fn awaits_folding(value: &ConstantValue, program: &Program) -> bool {
    match value {
        ConstantValue::Unary(..) | ConstantValue::Binary(..) | ConstantValue::Choice(..) => {
            has_comparison_operand(value)
        }
        ConstantValue::Entry(..) | ConstantValue::Field(..) => {
            holds_comparison(value) && comparisons_told(value, program)
        }
        ConstantValue::List(parts)
        | ConstantValue::Tuple(parts)
        | ConstantValue::Set(parts, _)
        | ConstantValue::Dict(parts, _) => parts.iter().any(|part| awaits_folding(part, program)),
        ConstantValue::Struct(_, fields) => {
            (fields.iter()).any(|(_, value)| awaits_folding(value, program))
        }
        ConstantValue::Boxed(_, of, _)
        | ConstantValue::BoxRead(_, of)
        | ConstantValue::Octets { read: of, .. }
        | ConstantValue::Constructed { from: of, .. } => awaits_folding(of, program),
        ConstantValue::RangeLength(lower, upper) => {
            awaits_folding(lower, program) || awaits_folding(upper, program)
        }
        _ => false,
    }
}

/// Whether the reader tells each comparison in `value` of a constructed or
/// named constant ([`parts::compares_every_part`]). OPS-2: its operands are of
/// one type, so the one whose type is known tells it. One that is an operation,
/// `(A == C) == true` or `(A <=> B) == .less`, is worked out first, and the
/// comparisons in it are asked of by themselves.
fn comparisons_told(value: &ConstantValue, program: &Program) -> bool {
    let told = |ty: &Type| parts::compares_every_part(program, ty);
    let told = |operand: &ConstantValue| match (typed_operand(operand), operand) {
        (Some((ty, _)), _) => Some(told(ty)),
        (None, ConstantValue::Unary(..) | ConstantValue::Binary(..)) => Some(true),
        (None, operand) => given_type(program, operand).map(|ty| told(&ty)),
    };
    comparisons_in(value).all(|operands| match operands.map(told) {
        [Some(left), Some(right)] => left && right,
        [Some(told), None] | [None, Some(told)] => told,
        [None, None] => false,
    })
}

/// OPS-2, UNIT-13: `value`, an argument of a declared type, with each `==` of
/// two struct constants worked out, now that the fields of structs are read.
/// `None` where one is left in it. One that names a generic parameter waits for
/// an instance (GEN-7).
pub(crate) fn settled_comparison(
    value: &ConstantValue,
    program: &Program,
    constants: &Constants,
) -> Option<ConstantValue> {
    if !holds_comparison(value)
        || crate::type_facts::symbolic(value)
        || !comparisons_told(value, program)
    {
        return None;
    }
    let select = program.comparisons.compare;
    let read = fold_instance_operation(value.clone(), program, constants, select);
    (!holds_comparison(&read)).then_some(read)
}

/// OPS-12: settle a scoped read and retain errors for its required place.
pub(crate) fn compared_read(
    mut read: Typed,
    program: &Program,
    constants: &Constants,
    select: CompareConstants,
) -> Typed {
    if !awaits_folding(&read.value, program) && !awaits_selection(&read.value) {
        return read;
    }
    // EXPR-5: the place of a list may still give each of these its type.
    read.parts = (read.parts.into_iter())
        .map(|part| compared_read(part, program, constants, select))
        .collect();
    let value = parts::read_out(&read.value, program, constants, Some(select));
    if fails_when_given(&value, &|_| None) {
        read.failed = true;
        read.value = ConstantValue::Unevaluated;
    } else {
        let value = value.substituted(&|_| None);
        if let ConstantValue::Member(MemberOf { of: Some(of), .. }) = &value {
            read.ty = Some(enum_type(program, of.declared));
        }
        read.value = value;
    }
    read
}

/// GEN-8c: whether `value`, a generic argument read with the comparisons its
/// scope selects ([`compared_read`]), still holds one that names no generic
/// parameter, itself or in a part. It then has no value to give a call. Each
/// part of a collection is evaluated, so one that waits for a parameter does
/// not excuse another: `[b, (A == B)]`. Any other operation on a constant that
/// has no value here, `N + 1`, is held as it is written (UNIT-13), and so is a
/// comparison that only waits for one ([`waits_for_a_constant`]). One of two
/// scalars that has both operands has no value either ([`unselected`]).
pub(crate) fn unsettled_comparison(
    value: &ConstantValue,
    program: &Program,
    constants: &Constants,
) -> bool {
    if unselected(value) {
        return true;
    }
    let unsettled = |value: &ConstantValue| unsettled_comparison(value, program, constants);
    match value {
        ConstantValue::List(parts)
        | ConstantValue::Tuple(parts)
        | ConstantValue::Set(parts, _)
        | ConstantValue::Dict(parts, _) => parts.iter().any(unsettled),
        ConstantValue::Struct(_, fields) => fields.iter().any(|(_, value)| unsettled(value)),
        ConstantValue::Boxed(_, value, _) => unsettled(value),
        _ => {
            let held = computed::copied_parts(value).any(|part| match part {
                ConstantValue::Binary(operator, left, right) => {
                    operator.is_comparison()
                        && *operator != BinaryOperator::Membership
                        && (*operator == BinaryOperator::Compare
                            || has_comparison_operand(left)
                            || has_comparison_operand(right))
                        && !waits_for_a_constant([left, right], program, constants)
                }
                _ => false,
            });
            held && !crate::type_facts::symbolic(value) && !has_deferred_type_query(value)
        }
    }
}

/// UNIT-13: whether a comparison of `operands` has no value only because one is
/// a constant that has none here, as where a generic call computes it. It is
/// then made when the program runs. Not so where an operand may be or hold a
/// struct, or where a program declares a candidate that may take it: what is
/// held does not say which one the scope selects (GEN-5, TST-1). One of two
/// `any` is marked as that, so an equality of two `any?` does not count
/// ([`ConstantValue::with_required_boxes`], TYPE-8).
fn waits_for_a_constant(
    operands: [&ConstantValue; 2],
    program: &Program,
    constants: &Constants,
) -> bool {
    let required = operands.iter().all(|side| side.marked_box().is_some());
    let waits = operands.map(|operand| unvalued_operand(operand, required, program, constants));
    matches!(waits, [Some(left), Some(right)] if left || right)
}

/// Whether the operand names a constant with no value here. `None` where more
/// than its value may decide a comparison of it ([`waits_for_a_constant`]).
/// `required` says that the comparison is one of two `any`.
fn unvalued_operand(
    operand: &ConstantValue,
    required: bool,
    program: &Program,
    constants: &Constants,
) -> Option<bool> {
    let of = |operand: &ConstantValue| unvalued_operand(operand, required, program, constants);
    if typed_operand(operand).is_some() {
        return None;
    }
    match operand {
        ConstantValue::BoxRead(_, value)
        | ConstantValue::Boxed(_, value, _)
        | ConstantValue::Compared(value, _)
        | ConstantValue::Unary(_, value) => of(value),
        ConstantValue::Binary(operator, left, right) if !operator.is_comparison() => {
            Some(of(left)? | of(right)?)
        }
        ConstantValue::Named { .. } | ConstantValue::Field(..) | ConstantValue::Entry(..) => {
            let ty = parts::type_from_its_name(operand, program, constants)?;
            let structs = |part: &Type| {
                matches!(
                    part,
                    Type::Named {
                        kind: NamedKind::Struct,
                        ..
                    }
                )
            };
            let view = constants.left_out.borrow();
            // The other operand can be of another type.
            let declared = [[&ty, &Type::Unknown], [&Type::Unknown, &ty]]
                .into_iter()
                .any(|pair| match required {
                    true => {
                        operator_calls::may_compare_required_boxes(program, pair, view.candidates())
                    }
                    false => operator_calls::may_compare(
                        program,
                        BinaryOperator::NotEqual,
                        pair,
                        Some(view.candidates()),
                    ),
                });
            (!declared && !ty.any_part(&structs, &|_| false)).then_some(true)
        }
        _ => (!has_comparison_operand(operand)).then_some(false),
    }
}

/// [`compared_read`] with the comparison that the typing pass gave the
/// program. Before it has given one, no comparison is selected.
pub(crate) fn compared_in(read: Typed, scope: &Scope) -> Typed {
    match scope.program.comparisons.compare {
        Some(select) => compared_read(read, scope.program, scope.constants, select),
        None => read,
    }
}

/// GEN-8c: an operation on a named constant's field or entry can
/// become concrete after substitution. Keep a direct read by name
/// (UNIT-13), and retain failures for the argument diagnostic (ERR-9).
pub(crate) fn fold_instance_operation(
    value: ConstantValue,
    program: &Program,
    constants: &Constants,
    select: Option<CompareConstants>,
) -> ConstantValue {
    if !awaits_folding(&value, program) && !awaits_selection(&value) {
        return value;
    }
    let read = parts::read_out(&value, program, constants, select);
    if fails_when_given(&read, &|_| None) {
        return value;
    }
    read.substituted(&|_| None)
}

/// Read a projected boolean dictionary lookup and any operation over it.
/// GEN-17 can supply the boolean key, or a boolean in a tuple key, only
/// after pack projection.
pub(crate) fn fold_projected_entries(
    value: &ConstantValue,
    program: &Program,
) -> Option<ConstantValue> {
    (parts::has_boolean_index(value)
        && contains_query(value, &|part| matches!(part, ConstantValue::Named { .. })))
    .then(|| {
        let value = parts::read_out(value, program, &Constants::unscoped(), None);
        if fails_when_given(&value, &|_| None) {
            value
        } else {
            value.substituted(&|_| None)
        }
    })
}

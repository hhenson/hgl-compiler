//! Equality of two constants, and the requirements that ask for it (part of
//! the constant reader, layer 5).
//!
//! A `requires` compares two operands by the `==` that a program evaluates
//! (GEN-3). The functions here give the two one type where they have one
//! (TYPE-7, TYPE-8, OPS-2), compare them, and work out the connectives of a
//! requirement. Which candidate a comparison selects is in
//! [`comparisons`](super::comparisons).

use super::{
    At, Fault, Scope, Typed, at, bound, combined, compared_in, contains_unknown,
    different_pack_key_kinds, fit, fits, given_type, is_pack_key, non_null, operand, operand_types,
    read, selected_in, tests_of, unknown, value, waits_for_selection, with_operand_type,
    worked_out,
};
use crate::body::terms::{Head, Operand, Predicate, Primitive};
use crate::body::{OwnerId, Term, Use, walk};
use crate::hir::BinaryOperator;
use crate::program::{Binding, DeclarationKind, LocalKind, Program};
use crate::types::{ConstantValue, Scalar, Type};
use hgl_diagnostics::Location;

/// TYPE-8, OPS-2: whether `==` of the two compares them as two `any`: one is
/// a box, and no box among them is, or may be, an `any?`.
pub(super) fn compares_required_boxes(left: &Typed, right: &Typed) -> bool {
    let any = Type::Scalar(Scalar::Any);
    let boxes = || [left, right].into_iter().filter(|read| read.is_box());
    boxes().next().is_some() && boxes().all(|read| read.ty.as_ref() == Some(&any))
}

/// TYPE-8: prepare the two operands of a single equality test.
fn comparison_operands(mut left: Typed, mut right: Typed) -> Option<(Typed, Typed)> {
    // TYPE-8: fit both operands before folding, including symbolic
    // operands that will only be compared after substitution.
    if left.is_box() || right.is_box() {
        if left.unresolved_box_choice() || right.unresolved_box_choice() {
            return None;
        }
        let optional = [&left, &right]
            .iter()
            .any(|read| read.is_box() && nullable(read));
        left = left.comparison_operand(optional);
        right = right.comparison_operand(optional);
    }
    Some((left, right))
}

/// The operands of `==` or `!=`, each written at its node, as the values
/// the operation compares. What it comes to instead where their kinds
/// settle it, or where no `==` takes the two.
pub(super) fn equated(
    operator: BinaryOperator,
    (left_node, mut left): (At, Typed),
    (right_node, mut right): (At, Typed),
    scope: &Scope,
) -> Result<(Typed, Typed), Box<Typed>> {
    // GEN-17: a positional key differs from a name. Ordinary `i64`
    // and `str` values still need the same scalar type for equality.
    if different_pack_key_kinds(&left.value, &right.value)
        && (is_pack_key(left_node, scope) || is_pack_key(right_node, scope))
    {
        return Err(Box::new(Typed::scalar(
            ConstantValue::Bool(operator == BinaryOperator::NotEqual),
            Scalar::Bool,
        )));
    }
    // TYPE-7: an implied member is of the enum its place expects:
    // `Mode.fast == .slow` compares two of `Mode`, as core's `==`
    // is selected for them, and `[Mode.fast] == [.slow]` two lists
    // of them. Implied members on both sides, or one beside no
    // enum's value or naming no member of it, are of no type `==`
    // takes (OPS-2), and not worked out.
    let untyped = || Box::new(Typed::unevaluated(Some(Type::Scalar(Scalar::Bool))));
    match (implies(&left.value), implies(&right.value)) {
        (true, true) => return Err(untyped()),
        (true, false) => left = implied(left, &right, scope.program).ok_or_else(untyped)?,
        (false, true) => right = implied(right, &left, scope.program).ok_or_else(untyped)?,
        (false, false) => {}
    }
    let (left, right) = comparison_operands(left, right).ok_or_else(untyped)?;
    // OPS-2: "`==` and `!=` compare two values of one type", and so
    // of two whose types are known, a generic value parameter's
    // among them: `N == "a"` with `const N: i64` is of none.
    if let (Some(left), Some(right)) = (&left.ty, &right.ty)
        && !one_scalar_type(left, right)
    {
        return Err(untyped());
    }
    Ok((left, right))
}

/// GEN-3: the generic bindings a written expression reads.
pub(crate) fn generic_reads(
    program: &Program,
    (owner, used): (OwnerId, Use),
) -> impl Iterator<Item = Location> + '_ {
    let body = program.body_tree.owner(owner);
    walk::references(body, used).filter_map(move |used| match program.binding_of(owner, used) {
        Some(Binding::Local {
            at,
            kind: LocalKind::GenericParameter,
        }) => Some(*at),
        _ => None,
    })
}

/// GEN-6e, GEN-6f: a standalone candidate comparison selects a
/// candidate without supplying an omitted option.
pub(crate) fn value_offer_eligible(
    program: &Program,
    kind: DeclarationKind,
    operand: (OwnerId, Use),
    has_keys: bool,
    is_own: impl FnMut(Location) -> bool,
) -> bool {
    has_keys
        || (kind.candidate().is_none()
            && !matches!(kind, DeclarationKind::NativeCandidateImplementation(_)))
        || generic_reads(program, operand).any(is_own)
}

/// GEN-3: whether `left operator right` holds of two operands that a
/// `requires` compares, by "the `==` a program evaluates", with the arguments
/// `scope` gives the declaration's generic parameters. `operator` is `==`,
/// which a membership asks of each member too, or `!=`. OPS-12: `!=` is the
/// complement of `==` only by core's `ne_`, so it is asked for itself and not
/// told from `==`. `None` where an operand is no compile-time constant, or one
/// not worked out, and where the selected candidate has no value here.
pub(crate) fn compares(
    operator: BinaryOperator,
    left: (OwnerId, Use),
    right: (OwnerId, Use),
    scope: &Scope,
) -> Option<bool> {
    let of_left = place_beside(left, right, scope);
    let of_right = place_beside(right, left, scope);
    let placed = [(left, of_left.as_ref()), (right, of_right.as_ref())];
    let operands = read_beside(operator, placed, scope)
        .or_else(|| read_beside(operator, [(left, None), (right, None)], scope))?;
    let value = match operands {
        // OPS-12: by the candidate that the operation selects where it is
        // written as one. Two collections of a known type are held with it.
        Ok((left, right))
            if waits_for_selection(operator, (&left, &right), scope)
                && operand_types(operator, &left, &right, scope).is_none() =>
        {
            let marked = [left, right].map(|read| read.value.compared_operand(None));
            let held = combined(operator, &marked[0], &marked[1]);
            selected_in(Typed::scalar(held, Scalar::Bool), scope).value
        }
        Ok((of_left, of_right)) => {
            let tests = tests_of(scope.program, left.0);
            compared_parts(operator, (of_left, of_right), tests, scope)
        }
        Err(settled) => settled.value,
    };
    match value {
        ConstantValue::Bool(held) => Some(held),
        _ => None,
    }
}

/// EXPR-5, EXPR-9: the type that the constant `used` is read with beside
/// `other`, where that is a generic value parameter alone: `[1]` beside a
/// `const w: list<f64>` is a list of `f64`. Two parameters have their own
/// types, and an `any` takes its operand as [`comparison_operands`] says.
fn place_beside(used: (OwnerId, Use), other: (OwnerId, Use), scope: &Scope) -> Option<Type> {
    let parameter = |used| {
        let node = at(scope.program, used).ok()?;
        match bound(node.to(walk::ungrouped(node.body, node.used)), scope)? {
            (
                _,
                Binding::Local {
                    at,
                    kind: LocalKind::GenericParameter,
                },
            ) => Some(*at),
            _ => None,
        }
    };
    if parameter(used).is_some() {
        return None;
    }
    (scope.parameter)(parameter(other)?)
        .filter(|ty| !matches!(non_null(ty), Type::Scalar(Scalar::Any)))
}

/// GEN-3, OPS-12: [`compares`] of two operands that no scalar's candidate
/// decides. A struct, or a collection that a declared candidate may take a
/// part of, is compared by what its scope selects, as `left operator right` is.
/// `tests` is the module whose test wrote the two ([`tests_of`]).
fn compared_parts(
    operator: BinaryOperator,
    (mut left, mut right): (Typed, Typed),
    tests: Option<usize>,
    scope: &Scope,
) -> ConstantValue {
    let required = compares_required_boxes(&left, &right);
    let ty = (left.ty.clone())
        .filter(|ty| !unknown(ty))
        .or_else(|| given_type(scope.program, &left.value));
    if let Some([of_left, of_right]) = operand_types(operator, &left, &right, scope) {
        left.value = with_operand_type(of_left, &left, tests);
        right.value = with_operand_type(of_right, &right, tests);
    }
    let held = combined(operator, &left.value, &right.value);
    if !matches!(held, ConstantValue::Binary(..)) || scope.constants.defer_type_queries {
        return held;
    }
    let held = match required {
        true => held.with_required_boxes(),
        false => held,
    };
    let compared = || compared_in(Typed::scalar(held, Scalar::Bool), scope).value;
    match ty {
        // A candidate's own `requires` may compare two of the type again.
        Some(ty) if !matches!(ty, Type::Scalar(_)) => (scope.program.comparisons)
            .compare_once(&ty, compared)
            .unwrap_or(ConstantValue::Unevaluated),
        _ => compared(),
    }
}

/// An operand of `==` or `!=`, and the type that its place expects where it has one.
type Expecting<'a> = ((OwnerId, Use), Option<&'a Type>);

/// [`equated`] of two operands of `operator` read with the types that their
/// places expect. `None` where one is no compile-time constant.
fn read_beside(
    operator: BinaryOperator,
    [left, right]: [Expecting<'_>; 2],
    scope: &Scope,
) -> Option<Result<(Typed, Typed), Box<Typed>>> {
    let read = |(used, expected): Expecting<'_>| {
        let node = at(scope.program, used).ok()?;
        Some((node, value(node, expected, scope).ok()?))
    };
    Some(equated(operator, read(left)?, read(right)?, scope))
}

/// An operand of `==`, and what it reads as where it has been read already.
pub(crate) type Compared = ((OwnerId, Use), Option<Typed>);

/// The operand `used` of a comparison read once as a value of `expected`: as
/// the comparison takes it ([`compared_operands`]), and as [`fit`] does.
pub(crate) fn compared_as(
    used: (OwnerId, Use),
    expected: &Type,
    scope: &Scope,
) -> Result<(Typed, Typed), Fault> {
    let expected = Some(expected);
    let operand = value(at(scope.program, used)?, expected, scope)?;
    let placed = selected_in(operand.clone().read_at(expected), scope);
    Ok((operand, placed))
}

/// [`equated`] of two operands of `==` read where they are written. `None`
/// where one is no compile-time constant.
fn equated_as_written(
    left: Compared,
    right: Compared,
    scope: &Scope,
) -> Option<Result<(Typed, Typed), Box<Typed>>> {
    let read = |(used, read): Compared| {
        let node = at(scope.program, used).ok()?;
        let read = match read {
            Some(read) => read,
            None => value(node, None, scope).ok()?,
        };
        Some((node, read))
    };
    Some(equated(
        BinaryOperator::Equal,
        read(left)?,
        read(right)?,
        scope,
    ))
}

/// GEN-3: the values that [`compares`] compares, known but for the generic
/// parameters in them. `None` where either is not, and where no `==` takes the
/// two (OPS-2). Beside a parameter whose type only a call tells, `.slow` is a
/// member with no enum yet (TYPE-7).
pub(crate) fn compared_operands(
    left: Compared,
    right: Compared,
    scope: &Scope,
) -> Option<(ConstantValue, ConstantValue)> {
    let (left, right) = equated_as_written(left, right, scope)?.ok()?;
    let told = |value: &ConstantValue| worked_out(value) && !contains_unknown(value);
    (told(&left.value) && told(&right.value)).then_some((left.value, right.value))
}

/// GEN-3: evaluate a Boolean connective. A missing operand is distinct
/// from a written operand whose truth is still unknown.
pub(crate) fn requirement_connective(
    predicate: Predicate,
    mut operand: impl FnMut(Operand) -> Option<Option<bool>>,
) -> Option<bool> {
    let both = match predicate {
        Predicate::Not => return operand(Operand::Sole)?.map(|held| !held),
        Predicate::And => true,
        Predicate::Or => false,
        _ => return None,
    };
    let left = operand(Operand::Left)?;
    if left == Some(!both) {
        return left;
    }
    let right = operand(Operand::Right)?;
    if right == Some(!both) {
        return right;
    }
    left.zip(right).map(|_| both)
}

/// GEN-3: evaluate a closed Boolean requirement without treating its
/// predicate nodes as ordinary value expressions.
pub(crate) fn closed_requirement(used: (OwnerId, Use), scope: &Scope) -> Option<bool> {
    let node = at(scope.program, used).ok()?;
    let node = node.to(Use {
        term: node.used.term,
        at: node.body.term_site(node.used.term),
    });
    let child = |slot| Some((node.owner, operand(node, slot)?.value));
    match node.term() {
        Term::Apply {
            head: Head::Primitive(Primitive::Predicate(predicate)),
            ..
        } => match predicate {
            Predicate::Not | Predicate::And | Predicate::Or => {
                requirement_connective(*predicate, |slot| {
                    child(slot).map(|used| closed_requirement(used, scope))
                })
            }
            Predicate::Equal | Predicate::NotEqual => {
                let left = child(Operand::Left)?;
                let right = child(Operand::Right)?;
                let left = (left.0, walk::ungrouped(node.body, left.1));
                let right = (right.0, walk::ungrouped(node.body, right.1));
                let operator = match predicate {
                    Predicate::Equal => BinaryOperator::Equal,
                    _ => BinaryOperator::NotEqual,
                };
                compares(operator, left, right, scope)
            }
            _ => None,
        },
        _ => match read(
            (node.owner, node.used),
            Some(&Type::Scalar(Scalar::Bool)),
            scope,
        )
        .ok()?
        {
            ConstantValue::Bool(value) => Some(value),
            _ => None,
        },
    }
}

/// `read`, which holds an implied member, as a value of the type
/// `other` is of: `.slow` as `Mode.slow`, `[.slow]` as `[Mode.slow]`.
/// `Some` of it unchanged where `other`'s type is not known; `None`
/// where it is no value of that type, or still holds an implied member
/// (`[.slow]` beside a `list<_>`).
fn implied(read: Typed, other: &Typed, program: &Program) -> Option<Typed> {
    let Some(ty) = other.ty.as_ref().filter(|ty| !unknown(ty)) else {
        return Some(read);
    };
    let value = fit(read, Some(ty), program).ok()?;
    (!implies(&value)).then(|| Typed::of(value, Some(ty.clone())))
}

/// False where `left` and `right` are two scalar or named types that no
/// one `==` takes: `i64` and `str`, two enums. An `i64` and an `f64`
/// compare (OPS-2, "an `i64` with an `f64` included"), and a `T` with a
/// `T?` (TYPE-14). A collection's elements are held to one type by
/// `one_type`, as their values are known.
fn one_scalar_type(left: &Type, right: &Type) -> bool {
    let plain = |ty: &Type| match ty {
        Type::Nullable(inner) => (**inner).clone(),
        other => other.clone(),
    };
    let (left, right) = (plain(left), plain(right));
    let numeric = |ty: &Type| matches!(ty, Type::Scalar(Scalar::I64 | Scalar::F64));
    match (&left, &right) {
        (Type::Scalar(_) | Type::Named { .. }, Type::Scalar(_) | Type::Named { .. }) => {
            left == Type::Scalar(Scalar::Any)
                || (numeric(&left) && numeric(&right))
                || fits(&left, &right)
        }
        _ => true,
    }
}

/// Whether the types of two operands that a comparison takes are known not to
/// be one (OPS-2), in their elements too. A list is compared without its size.
pub(super) fn differ(left: &Option<Type>, right: &Option<Type>) -> bool {
    fn apart(left: &Type, right: &Type) -> bool {
        match (left, right) {
            _ if unknown(left) || unknown(right) => false,
            (Type::Nullable(left), right) | (right, Type::Nullable(left)) => apart(left, right),
            (Type::List { element: left, .. }, Type::List { element: right, .. }) => {
                apart(left, right)
            }
            (Type::Tuple(left), Type::Tuple(right)) => {
                left.len() != right.len()
                    || (left.iter().zip(right)).any(|(left, right)| apart(left, right))
            }
            (Type::Scalar(_) | Type::Named { .. }, Type::Scalar(_) | Type::Named { .. }) => {
                !one_scalar_type(left, right)
            }
            _ => left != right,
        }
    }
    matches!((left, right), (Some(left), Some(right)) if apart(left, right))
}

/// True for `null` and for a value of a nullable type, `T?`.
pub(super) fn nullable(read: &Typed) -> bool {
    matches!(read.value, ConstantValue::Null) || matches!(read.ty, Some(Type::Nullable(_)))
}

/// True where `value` is or holds an implied member, `.slow`, that is
/// not yet given its enum.
pub(super) fn implies(value: &ConstantValue) -> bool {
    match value {
        ConstantValue::Member(member) => member.of.is_none(),
        ConstantValue::List(values)
        | ConstantValue::Tuple(values)
        | ConstantValue::Set(values, _)
        | ConstantValue::Dict(values, _) => values.iter().any(implies),
        _ => false,
    }
}

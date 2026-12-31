//! How many types a generic declaration's `requires` leaves its type packs,
//! and which element of a tuple that holds one an index then selects (GEN-7,
//! GEN-10, EXPR-7). Layer 8, below every reader of a body.

use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use hgl_diagnostics::Location;

use super::SourceUse;
use super::operands::pack_view;
use crate::body::terms::{CollectionMode, Operand, Predicate};
use crate::body::walk;
use crate::declared::{expand_pattern, mentions};
use crate::pack_types::{pack_name, type_pack_bounds};
use crate::program::{Binding, Declaration, DeclarationKind, Program};
use crate::types::{Constant, ConstantValue, Detail, Pack, Signature, Type};

/// The fewest and the most types the pack declared at `at` has in the body of
/// its declaration: its written bounds, and at least one where the `requires`
/// cannot hold over none. A call is held to the written bounds alone, so one
/// that gives none is `requires.unmet` and not `pack.cardinality` (GEN-10a).
pub(super) fn pack_lengths(program: &Program, at: Location) -> Option<(u64, Option<u64>)> {
    let (minimum, maximum) = type_pack_bounds(program, at)?;
    let nonempty = minimum == 0 && maximum != Some(0) && states_a_member(program, at);
    Some((minimum.max(u64::from(nonempty)), maximum))
}

/// The declaration that `pack` is a generic parameter of.
fn declaration_of(program: &Program, pack: Location) -> Option<(&Detail, &Declaration)> {
    program
        .modules
        .iter()
        .flat_map(|module| module.details.iter().zip(&module.declarations))
        .find(|(detail, _)| {
            let generics = match detail {
                Detail::Callable(signature) => &signature.generics,
                Detail::Struct(structure) => &structure.generics,
                _ => return false,
            };
            generics.iter().any(|generic| generic.at == pack)
        })
}

/// Whether the `requires` of the declaration of `pack` cannot hold where the
/// pack is empty.
pub(super) fn states_a_member(program: &Program, pack: Location) -> bool {
    declaration_of(program, pack)
        .and_then(|(_, declaration)| declaration.written_condition(program))
        .is_some_and(|condition| implies_a_member(program, &condition, pack, true))
}

/// Whether the written bounds alone determine the lengths of `pack`.
/// A declared type or the public operator of a candidate can impose
/// additional constraints (GEN-6, GEN-10d).
pub(super) fn only_bounded(program: &Program, pack: Location) -> bool {
    bounded_except(program, pack, |_| false)
}

/// GEN-7c: as for only_bounded, also allowing a condition already
/// accounted for by the caller's known lengths.
pub(super) fn bounded_except(
    program: &Program,
    pack: Location,
    accounted: impl Fn(&SourceUse) -> bool,
) -> bool {
    let Some((Detail::Callable(signature), declaration)) = declaration_of(program, pack) else {
        return false;
    };
    let constrained = |module: usize, index: usize| {
        let unit = &program.modules[module];
        if unit.declarations[index]
            .written_condition(program)
            .is_some()
        {
            return true;
        }
        let generics = match &unit.details[index] {
            Detail::Callable(signature) => &signature.generics,
            Detail::Struct(structure) => &structure.generics,
            _ => return false,
        };
        generics.iter().any(|generic| {
            type_pack_bounds(program, generic.at).is_some_and(|bounds| bounds != (0, None))
        })
    };
    let applied = |ty: &Type| {
        let named = |part: &Type| {
            matches!(part, Type::Named { module, declaration, .. }
                if mentions(part, &[pack]) && constrained(*module, *declaration))
        };
        ty.any_part(&named, &|_| false)
    };
    let unrestricted = match declaration.kind {
        DeclarationKind::Function(_) | DeclarationKind::Mesh | DeclarationKind::Dispatch => true,
        DeclarationKind::Implementation(_, Some(op)) => !constrained(op.module, op.declaration),
        _ => false,
    };
    unrestricted
        && !signature.parameters.iter().any(|one| applied(&one.ty))
        && !signature.result.as_ref().is_some_and(applied)
        && !declaration
            .written_condition(program)
            .is_some_and(|condition| {
                names_pack(program, &condition, pack) && !accounted(&condition)
            })
}

/// GEN-17: the member of the type pack that `pack` declares by its site and
/// name, at the key `value` written as `text`: `Ps["x"]`, `Ps[k]`.
pub(super) fn pack_member_at(
    (pack, name): (Location, &str),
    text: &str,
    value: ConstantValue,
) -> Type {
    Type::PackMember {
        pack,
        name: name.to_owned(),
        key: Constant {
            text: text.to_owned(),
            value,
        },
        by_position: false,
        sequence: None,
    }
}

/// Whether `condition` names the pack declared at `pack`.
pub(super) fn names_pack(program: &Program, condition: &SourceUse, pack: Location) -> bool {
    walk::references(condition.body(), condition.used).any(|name| {
        matches!(program.binding_of(condition.owner, name),
            Some(Binding::Local { at, .. }) if *at == pack)
    })
}

/// Whether `pack` has a type wherever `node` holds, or, with `positive`
/// false, wherever it does not. Over none an `any` does not hold and an `each`
/// does (GEN-10a), so an `any` that holds has a member to hold for, and an
/// `each` that does not hold has one to fail for. Nothing is said of which
/// member that is. Over the fields of a type that is no struct neither holds
/// (GEN-10), so an `each` over those that does not hold says nothing.
fn implies_a_member(program: &Program, node: &SourceUse, pack: Location, positive: bool) -> bool {
    let node = &node.condition_term();
    let implies = |part: &SourceUse, positive| implies_a_member(program, part, pack, positive);
    match node.predicate() {
        Some(Predicate::Not) => node
            .operand(Operand::Sole)
            .is_some_and(|inner| implies(&inner, !positive)),
        Some(connective @ (Predicate::And | Predicate::Or)) => {
            node.predicate_pair().is_some_and(|(left, right)| {
                if (connective == Predicate::And) == positive {
                    implies(&left, positive) || implies(&right, positive)
                } else {
                    implies(&left, positive) && implies(&right, positive)
                }
            })
        }
        None if node
            .quantifier()
            .is_some_and(|mode| (mode == CollectionMode::Any) == positive) =>
        {
            let over = (node.iteration_domain().and_then(pack_view))
                .filter(|(view, _)| program.binding_of(view.owner, view.used).is_none());
            over.as_ref().is_some_and(|(_, name)| {
                matches!(
                    program.binding_of(name.owner, name.used),
                    Some(Binding::Local { at, .. }) if *at == pack
                )
            }) || (positive || over.is_some())
                && node
                    .iteration_body()
                    .is_some_and(|body| implies(&body, positive))
        }
        _ => false,
    }
}

/// GEN-17: whether the pack declared at `at` is one of named inputs, as in
/// `args: ...{Us}` and `f: const fn(...{Us})`, so that its keys can be names.
pub(super) fn keyed_by_name(program: &Program, at: Location) -> bool {
    (program.modules.iter())
        .flat_map(|module| &module.details)
        .filter_map(|detail| match detail {
            Detail::Callable(signature) => Some(signature),
            _ => None,
        })
        .filter(|signature| signature.generics.iter().any(|generic| generic.at == at))
        .any(|signature| names_inputs_of(signature, at))
}

/// [`keyed_by_name`], as `signature` writes the pack.
pub(super) fn names_inputs_of(signature: &Signature, at: Location) -> bool {
    let reflects = |ty: &Type| {
        ty.any_part(
            &|part| {
                matches!(part, Type::Function(function)
                    if function.named_pack.as_ref().is_some_and(|pack| pack.at == at))
            },
            &|_| false,
        )
    };
    signature.parameters.iter().any(|parameter| {
        parameter.pack == Some(Pack::Named) && mentions(&parameter.ty, &[at])
            || reflects(&parameter.ty)
    }) || signature.result.as_ref().is_some_and(reflects)
}

/// The exact number of elements in `elements` where every pack marker in it
/// has a fixed length (`minimum == maximum`), or `None` if any pack's length
/// can vary (GEN-10, EXPR-7).
pub(super) fn exact_tuple_length(program: &Program, elements: &[Type]) -> Option<u64> {
    let mut total = 0u64;
    for ty in elements {
        let spread = match ty {
            Type::Parameter { at, .. } => Some(*at),
            Type::Expansion { pack, pattern } if pack_name(pattern, *pack).is_some() => Some(*pack),
            _ => None,
        };
        let step = match spread {
            Some(at) => match pack_lengths(program, at) {
                Some((minimum, Some(maximum))) if minimum == maximum => minimum,
                Some(_) => return None,
                None => 1,
            },
            None => 1,
        };
        total = total.checked_add(step)?;
    }
    Some(total)
}

/// EXPR-7: the non-negative position `position` resolves to in a tuple whose
/// total length is fixed, or `None` if `position` is below zero on a tuple
/// with variable length or lies outside the tuple.
pub(crate) fn resolved_tuple_position(
    program: &Program,
    elements: &[Type],
    position: i64,
) -> Option<i64> {
    if position >= 0 {
        return Some(position);
    }
    let total = exact_tuple_length(program, elements)?;
    let resolved = total.checked_sub(position.unsigned_abs())?;
    i64::try_from(resolved).ok()
}

/// The type at `index` of the pack `name` declared at `at`, in `pattern` where
/// the pack is written with one, `...list<Ts>` (GEN-17, GEN-30). `by_position`
/// is whether the pack's own keys can be names.
pub(super) fn indexed_member(
    (at, name): (Location, String),
    index: i64,
    by_position: bool,
    pattern: Option<&Type>,
) -> Type {
    let member = Type::PackMember {
        pack: at,
        name,
        key: Constant {
            text: index.to_string(),
            value: ConstantValue::Int(index),
        },
        by_position,
        sequence: None,
    };
    match pattern {
        Some(pattern) => expand_pattern(pattern, at, &member),
        None => member,
    }
}

/// GEN-7, GEN-10 and EXPR-7: a pack marker denotes a sequence, never
/// one tuple element. A guaranteed member retains its source and key for
/// specialization; a position that can cross a variable boundary is unknown.
/// A position below zero counts from the end.
pub(super) fn tuple_element(program: &Program, elements: &[Type], position: i64) -> Option<Type> {
    fn spread_of(ty: &Type) -> Option<(Location, String, Option<&Type>)> {
        match ty {
            Type::Parameter { at, name } => Some((*at, name.clone(), None)),
            Type::Expansion { pack, pattern } => {
                pack_name(pattern, *pack).map(|name| (*pack, name, Some(pattern.as_ref())))
            }
            _ => None,
        }
    }
    if position < 0 {
        // Walk from the end; `unsigned_abs() - 1` avoids overflowing `i64::MIN`.
        let mut remaining = position.unsigned_abs() - 1;
        for ty in elements.iter().rev() {
            if let Some((at, name, pattern)) = spread_of(ty)
                && let Some((minimum, maximum)) = pack_lengths(program, at)
            {
                if remaining < minimum {
                    let key = if maximum == Some(minimum) {
                        i64::try_from(minimum - 1 - remaining).ok()?
                    } else {
                        i64::try_from(remaining + 1).ok()?.checked_neg()?
                    };
                    let by_position = keyed_by_name(program, at);
                    return Some(indexed_member((at, name), key, by_position, pattern));
                }
                if maximum != Some(minimum) {
                    return None;
                }
                remaining -= minimum;
            } else if remaining == 0 {
                return Some(ty.clone());
            } else {
                remaining -= 1;
            }
        }
        return None;
    }
    let mut remaining = u64::try_from(position).ok()?;
    for ty in elements {
        // GEN-30: `...list<Ts>` stands for as many elements as `...Ts`,
        // each the pattern with one of the pack's types in it.
        if let Some((at, name, pattern)) = spread_of(ty)
            && let Some((minimum, maximum)) = pack_lengths(program, at)
        {
            if remaining < minimum {
                let position = i64::try_from(remaining).ok()?;
                let by_position = keyed_by_name(program, at);
                return Some(indexed_member((at, name), position, by_position, pattern));
            }
            if maximum != Some(minimum) {
                return None;
            }
            remaining -= minimum;
        } else if remaining == 0 {
            return Some(ty.clone());
        } else {
            remaining -= 1;
        }
    }
    None
}

/// Canonicalizes `Type::PackMember` nodes inside `ty` against effective pack
/// lengths (including non-emptiness implied by `requires`) and `keyed_by_name`.
pub(crate) fn normalize_pack_members(program: &Program, ty: &mut Type) {
    crate::pack_types::normalize_type_pack_members(ty, &|at| {
        let (minimum, maximum) = pack_lengths(program, at)?;
        let fixed = (maximum == Some(minimum))
            .then(|| usize::try_from(minimum).ok())
            .flatten();
        Some((keyed_by_name(program, at), fixed))
    });
}

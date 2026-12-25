//! How many types a generic declaration's `requires` leaves its type packs,
//! and which element of a tuple that holds one an index then selects (GEN-7,
//! GEN-10, EXPR-7). Layer 8, below every reader of a body.

use hgl_diagnostics::Location;

use super::SourceUse;
use super::operands::pack_view;
use crate::body::terms::{CollectionMode, Operand, Predicate};
use crate::declared::expand_pattern;
use crate::pack_types::{pack_name, type_pack_bounds};
use crate::program::{Binding, Program};
use crate::types::{Constant, ConstantValue, Detail, Type};

/// The fewest and the most types the pack declared at `at` has in the body of
/// its declaration: its written bounds, and at least one where the `requires`
/// cannot hold over none. A call is held to the written bounds alone, so one
/// that gives none is `requires.unmet` and not `pack.cardinality` (GEN-10a).
pub(super) fn pack_lengths(program: &Program, at: Location) -> Option<(u64, Option<u64>)> {
    let (minimum, maximum) = type_pack_bounds(program, at)?;
    let nonempty = minimum == 0 && maximum != Some(0) && states_a_member(program, at);
    Some((minimum.max(u64::from(nonempty)), maximum))
}

/// Whether the `requires` of the declaration of `pack` cannot hold where the
/// pack is empty.
fn states_a_member(program: &Program, pack: Location) -> bool {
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
        .and_then(|(_, declaration)| declaration.written_condition(program))
        .is_some_and(|condition| implies_a_member(program, &condition, pack, true))
}

/// Whether `pack` has a type wherever `node` holds, or, with `positive`
/// false, wherever it does not. Over none an `any` does not hold and an `each`
/// does (GEN-10a), so an `any` that holds has a member to hold for, and an
/// `each` that does not hold has one to fail for. Nothing is said of which
/// member that is.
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
            let over = node.iteration_domain().and_then(pack_view);
            over.is_some_and(|(view, name)| {
                program.binding_of(view.owner, view.used).is_none()
                    && matches!(
                        program.binding_of(name.owner, name.used),
                        Some(Binding::Local { at, .. }) if *at == pack
                    )
            }) || node
                .iteration_body()
                .is_some_and(|body| implies(&body, positive))
        }
        _ => false,
    }
}

/// GEN-7, GEN-10 and EXPR-7: a pack marker denotes a sequence, never
/// one tuple element. A guaranteed member retains its source and key for
/// specialization; a position that can cross a variable boundary is unknown.
pub(super) fn tuple_element(program: &Program, elements: &[Type], position: i64) -> Option<Type> {
    let mut remaining = u64::try_from(position).ok()?;
    for ty in elements {
        // GEN-30: `...list<Ts>` stands for as many elements as `...Ts`,
        // each the pattern with one of the pack's types in it.
        let spread = match ty {
            Type::Parameter { at, name } => Some((*at, name.clone(), None)),
            Type::Expansion { pack, pattern } => {
                pack_name(pattern, *pack).map(|name| (*pack, name, Some(pattern.as_ref())))
            }
            _ => None,
        };
        if let Some((at, name, pattern)) = spread
            && let Some((minimum, maximum)) = pack_lengths(program, at)
        {
            if remaining < minimum {
                let position = i64::try_from(remaining).ok()?;
                let member = Type::PackMember {
                    pack: at,
                    name,
                    key: Constant {
                        text: position.to_string(),
                        value: ConstantValue::Int(position),
                    },
                };
                return Some(match pattern {
                    Some(pattern) => expand_pattern(pattern, at, &member),
                    None => member,
                });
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

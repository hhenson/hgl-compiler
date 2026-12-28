//! A condition over the type packs of a call that passes on packs of the
//! generic body it is written in, read for the lengths its instances give
//! them (GEN-7c, GEN-10d, GEN-17). Part of the `requires` checks ([`super`]).
//!
//! The general reader, [`super::holds_with_packs`], takes such a pack for one
//! type with one key. Here each pack of the body has, in turn, each length its
//! bounds admit, and each of its types is the member it is, `Us[0]`, `Us[1]`:
//! one that is known to be itself and nothing more. The general reader then
//! has packs whose entries and keys are all known. The condition holds where
//! it holds for each length.
//!
//! A pack with no upper bound has lengths without end. What fails for one of
//! them fails for one of those read here. A failure needs a key for each
//! quantifier, and tells keys apart by the numbers and the lengths the
//! condition writes and by the entries that stand beside the pack. A longer
//! pack has a type that none of those is, and fails without it too ([`reach`]).
//!
//! [`super::listed_keys`] comes first: it proves a few forms for packs of any
//! length at once.

use super::pack_keys::{exact, takes_names};
use super::{RequirementSource, Told};
use crate::declared::expand_pattern;
use crate::hir::{PackKey, TypePackArgument};
use crate::program::{Binding, LocalKind, Program};
use crate::types::{Argument, Constant, ConstantValue, GenericParameter, Signature, Type};
use crate::values::SourceUse;
use crate::values::operands::SourceOperands;
use crate::values::pack_lengths::{keyed_by_name, only_bounded};
use hgl_diagnostics::Location;
use std::cell::{Cell, RefCell};

/// A pack of the body in one instance.
struct Source {
    /// Where the body declares it.
    at: Location,
    /// Whether its own keys are names, so that `Us[0]` is of its order.
    named: bool,
    /// How many types it has there.
    length: u64,
}

/// What `judge` makes of `condition` with each length that an instance gives
/// the packs of the body in it. `None` where the general reader is to be
/// asked; `Some(None)` where the condition is not known to hold.
pub(super) fn judged(
    program: &Program,
    condition: &SourceUse,
    (parameters, generics): (&[GenericParameter], &[Argument]),
    signature: Option<&Signature>,
    place: &Told,
    judge: &dyn Fn(&Told) -> Option<bool>,
) -> Option<Option<bool>> {
    let named: Vec<_> = condition.generic_reads(program).collect();
    let mut sources: Vec<Location> = Vec::new();
    let mut names = false;
    for pack in place.type_packs {
        let at = parameters.get(pack.parameter)?.at;
        if !named.contains(&at) || exact(pack) && pack.forwarded_from.is_none() {
            continue;
        }
        // The keys of a named pack are names that only the caller knows.
        names |= signature.is_some_and(|signature| takes_names(signature, at)) || !positional(pack);
        sources.extend(sources_of(pack));
    }
    if names {
        return (judge_empty(place, judge) == Some(false)).then_some(None);
    }
    sources.sort_unstable_by_key(|at| (at.file, at.span.start));
    sources.dedup();
    // The bounds say which instances there are only where the body's own
    // `requires` says nothing of its packs.
    if sources.is_empty() || !sources.iter().all(|source| only_bounded(program, *source)) {
        return None;
    }
    let Some(reach) = reach(program, condition, generics, place) else {
        return Some(None);
    };
    let mut lengths = Vec::new();
    let mut instances = 1u64;
    for source in &sources {
        let (fewest, most) = (place.caller_pack)(*source).lengths();
        let fewest = fewest.min(reach);
        let most = most.map_or(reach, |most| most.min(reach)).max(fewest);
        instances = instances.saturating_mul(most - fewest + 1);
        lengths.push((*source, fewest, most));
    }
    if instances > crate::INSTANCES as u64 {
        return Some(None);
    }
    let mut found: Option<Option<bool>> = None;
    // A member that each instance misses is the call's own fault (GEN-17).
    let mut missing = None;
    let mut all_miss = true;
    let mut now: Vec<_> = (lengths.iter())
        .map(|&(at, length, _)| Source {
            at,
            named: keyed_by_name(program, at),
            length,
        })
        .collect();
    loop {
        let packs: Vec<_> = place
            .type_packs
            .iter()
            .map(|pack| with_lengths(pack, &now))
            .collect();
        let fault = RefCell::new(None);
        let unvalued = Cell::new(None);
        let held = judge(&Told {
            type_packs: &packs,
            member_fault: Some(&fault),
            unvalued: &unvalued,
            ..*place
        });
        if held.is_none() && unvalued.get().is_some() {
            place.unvalued.set(unvalued.get());
        }
        // The call of that instance rejects, whatever else the condition says.
        let fault = fault.into_inner();
        let held = held.filter(|_| fault.is_none());
        if now.iter().any(|source| source.length > 0) {
            all_miss &= fault.is_some();
        }
        missing = missing.or(fault);
        found = Some(match found {
            None => held,
            Some(before) if before == held => held,
            Some(_) => None,
        });
        if found == Some(None) && !all_miss {
            return Some(None);
        }
        // The next lengths, the last pack's first.
        let Some(next) = (0..now.len())
            .rev()
            .find(|&index| now[index].length < lengths[index].2)
        else {
            break;
        };
        now[next].length += 1;
        for later in next + 1..now.len() {
            now[later].length = lengths[later].1;
        }
    }
    if let Some(target) = place.member_fault
        && all_miss
        && let Some(fault) = missing
    {
        target.borrow_mut().get_or_insert(fault);
    }
    found
}

/// The packs of the body that stand among the types of `pack`.
fn sources_of(pack: &TypePackArgument) -> impl Iterator<Item = Location> + '_ {
    (pack.types.iter()).filter_map(|ty| pack.element_source(ty).0)
}

/// What `judge` makes of the instance that gives no type to each pack of the
/// body that may have none. The general reader has one type for each.
fn judge_empty(place: &Told, judge: &dyn Fn(&Told) -> Option<bool>) -> Option<bool> {
    let mut left_out = false;
    let packs: Vec<_> = (place.type_packs.iter())
        .map(|pack| {
            // GEN-32: keys that the call gives are as many as the types.
            let whole =
                pack.reflected.is_some() || pack.keys_from_arguments || !pack.holds_its_source();
            if whole || !sources_of(pack).all(|at| (place.caller_pack)(at).lengths().0 == 0) {
                return pack.clone();
            }
            left_out = true;
            let entries = pack.keys.iter().zip(&pack.types);
            let entries = entries.filter(|(_, ty)| pack.element_source(ty).0.is_none());
            let entries = entries.map(|(key, ty)| (key.clone(), ty.clone()));
            TypePackArgument::keyed(pack.parameter, entries.collect())
        })
        .collect();
    let fault = RefCell::new(None);
    let unvalued = Cell::new(None);
    left_out.then(|| {
        judge(&Told {
            type_packs: &packs,
            member_fault: Some(&fault),
            unvalued: &unvalued,
            ..*place
        })
    })?
}

/// Whether the keys of `pack` are the positions of its types, those that a
/// pack of the caller's stands for among them.
fn positional(pack: &TypePackArgument) -> bool {
    !pack.infer_from_arguments
        && pack.reflected.is_none()
        && !pack.keys_from_arguments
        && !pack.keys_forwarded
        && pack.holds_its_source()
        && pack
            .keys
            .iter()
            .enumerate()
            .all(|(position, key)| *key == PackKey::Position(position))
}

/// `pack` with each pack of the caller's in it as many members as `sources`
/// says, `Us[0]` to the last.
fn with_lengths(pack: &TypePackArgument, sources: &[Source]) -> TypePackArgument {
    let given = |at: Location| sources.iter().find(|source| source.at == at);
    let known = |ty: &Type| (pack.element_source(ty).0).is_none_or(|at| given(at).is_some());
    if !pack.holds_its_source() || !pack.types.iter().all(known) {
        return pack.clone();
    }
    let mut types = Vec::new();
    for ty in &pack.types {
        let (at, pattern) = pack.element_source(ty);
        let Some(source) = at.and_then(given) else {
            types.push(ty.clone());
            continue;
        };
        let name = source_name(pattern, source.at);
        for position in 0..source.length {
            let member = Type::PackMember {
                pack: source.at,
                name: name.clone(),
                key: Constant {
                    text: position.to_string(),
                    value: ConstantValue::Int(position.cast_signed()),
                },
                by_position: source.named,
                sequence: None,
            };
            types.push(match pattern {
                Type::Parameter { at, .. } if *at == source.at => member,
                pattern => expand_pattern(pattern, source.at, &member),
            });
        }
    }
    TypePackArgument::positional(pack.parameter, types)
}

/// The name of the pack at `source`, as `pattern` writes it.
fn source_name(pattern: &Type, source: Location) -> String {
    crate::pack_types::pack_name(pattern, source).unwrap_or_default()
}

/// The longest a pack need be read for: past each number and each length that
/// `condition` can compare a key with, each type the call puts beside a pack,
/// and one key for each quantifier. `None` where the condition works out a
/// number from a key, which can meet one of any size.
fn reach(
    program: &Program,
    condition: &SourceUse,
    generics: &[Argument],
    place: &Told,
) -> Option<u64> {
    let largest = Cell::new(0u64);
    let computed = Cell::new(false);
    let note = |size: u64| largest.set(largest.get().max(size));
    let constant = |value: &ConstantValue| match value {
        ConstantValue::Int(value) => note(value.unsigned_abs().saturating_add(1)),
        ConstantValue::Unary(..) | ConstantValue::Binary(..) | ConstantValue::Entry(..) => {
            computed.set(true);
        }
        _ => {}
    };
    let sized = |ty: &Type| {
        ty.any_part(
            &|part| {
                match part {
                    Type::Tuple(types) => note(types.len() as u64),
                    Type::Named { arguments, .. } => note(arguments.len() as u64),
                    Type::Function(function) => note(function.types().count() as u64),
                    Type::PackMember { key, .. } => constant(&key.value),
                    _ => {}
                }
                false
            },
            &|inner| {
                constant(&inner.value);
                false
            },
        );
    };
    for argument in generics {
        match argument {
            Argument::Type(ty) => sized(ty),
            Argument::Constant(inner) => {
                if let ConstantValue::Int(_) = inner.value {
                    constant(&inner.value);
                }
            }
            Argument::NoResult => {}
        }
    }
    let mut quantifiers = 0u64;
    for node in condition.operations() {
        quantifiers += u64::from(node.quantifier().is_some());
        if !node.relation() {
            continue;
        }
        let (left, right) = node.predicate_pair()?;
        let right = right.ungrouped();
        let mut operands = vec![left.ungrouped()];
        if right.constraint_set() {
            operands.extend(right.parts().map(|part| part.ungrouped()));
        } else {
            operands.push(right);
        }
        for operand in operands {
            if let Some(read) = program.written_of(operand.owner, operand.used) {
                sized(&read.ty);
            } else if operand.bare_name().is_none() && names_key(program, &operand) {
                computed.set(true);
            } else if let Some(value) = (place.constant)(&operand, None) {
                constant(&value);
            }
        }
    }
    if computed.get() {
        return None;
    }
    let beside: usize = place
        .type_packs
        .iter()
        .map(|pack| {
            let fixed = pack.types.iter();
            fixed
                .filter(|ty| pack.element_source(ty).0.is_none())
                .count()
        })
        .sum();
    Some(
        largest
            .get()
            .saturating_add(beside as u64)
            .saturating_add(quantifiers)
            .saturating_add(1),
    )
}

/// Whether `operand` names a key that a quantifier binds.
fn names_key(program: &Program, operand: &SourceUse) -> bool {
    crate::body::walk::references(operand.body(), operand.used).any(|name| {
        matches!(
            program.binding_of(operand.owner, name),
            Some(Binding::Local {
                kind: LocalKind::PackKey,
                ..
            })
        )
    })
}

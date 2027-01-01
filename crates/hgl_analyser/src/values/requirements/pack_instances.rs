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
//! Where that takes too many entries the condition is not told ([`lengths`]).
//!
//! [`super::listed_keys`] comes first: it proves a few forms for packs of any
//! length at once.

use super::pack_keys::{exact, quantified_operand, takes_names};
use super::{PredicateReads, RequirementSource, Told};
use crate::declared::MemberTypes;
use crate::hir::{PackKey, TypePackArgument};
use crate::pack_types::pack_name;
use crate::program::{Binding, LocalKind, Program};
use crate::types::{Argument, ConstantValue, GenericParameter, Signature, Type};
use crate::values::SourceUse;
use crate::values::operands::SourceOperands;
use crate::values::pack_lengths::{bounded_except, indexed_member, keyed_by_name};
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

/// GEN-10a: expand named packs for type views and written spreads.
/// Their keys remain symbolic even in the same Boolean expression.
fn reads_types(program: &Program, condition: &SourceUse, at: Location) -> bool {
    condition.operations().any(|node| {
        if let Some(read) = program.written_of(node.owner, node.used)
            && read.ty.any_part(&|part| crate::declared::spreads(part, at), &|_| false)
        {
            return true;
        }
        let Some((view, name)) = node.iteration_domain().and_then(super::pack_view) else {
            return false;
        };
        view.bare_name() == Some("types")
            && matches!(program.binding_of(name.owner, name.used), Some(Binding::Local { at: source, .. }) if *source == at)
    })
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
    let mut varied: Vec<usize> = Vec::new();
    let mut sources: Vec<Location> = Vec::new();
    let mut names = false;
    for pack in place.type_packs {
        let at = parameters.get(pack.parameter)?.at;
        if !named.contains(&at)
            || exact(pack) && pack.forwarded_from.is_none()
            || place
                .named_types
                .iter()
                .any(|view| view.parameter == pack.parameter)
        {
            continue;
        }
        if (signature.is_some_and(|signature| takes_names(signature, at)) || !positional(pack))
            && (pack.key_source.is_none()
                || !pack.holds_its_source()
                || !reads_types(program, condition, at))
        {
            names = true;
            continue;
        }
        varied.push(pack.parameter);
        sources.extend(sources_of(pack));
    }
    sources.sort_unstable_by_key(|at| (at.file, at.span.start));
    sources.dedup();
    // GEN-17c: stated_pack already includes the limit from an excluded
    // position, e.g. each j in arg_keys(Us) { j != 7 }.
    let bounded = |source: &Location| {
        bounded_except(program, *source, |condition| {
            let node = condition.condition_term();
            let Some((view, name)) = node.iteration_domain().and_then(super::pack_view) else {
                return false;
            };
            let Some((operand, false)) = quantified_operand(&node) else {
                return false;
            };
            let high = (place.caller_pack)(*source).lengths().1;
            view.bare_name() == Some("arg_keys")
                && matches!(program.binding_of(name.owner, name.used), Some(Binding::Local { at, .. }) if at == source)
                && !keyed_by_name(program, *source)
                && high
                    .zip(operand.whole_number())
                    .is_some_and(|(high, limit)| high <= limit)
        })
    };
    if sources.is_empty() || !sources.iter().all(bounded) {
        return (names && judge_empty(place, judge) == Some(false)).then_some(None);
    }
    let Some(lengths) = lengths(program, condition, (generics, &varied), &sources, place) else {
        if let Some(reads) = place.reads {
            reads.incomplete.set(true);
        }
        return Some(None);
    };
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
        let mut named_types = Vec::new();
        let packs: Vec<_> = place
            .type_packs
            .iter()
            .map(|pack| {
                if !varied.contains(&pack.parameter) {
                    return pack.clone();
                }
                let expanded = with_lengths(pack, &now);
                if pack.key_source.is_some() && !expanded.types.is_empty() {
                    named_types.push(expanded);
                    pack.clone()
                } else {
                    expanded
                }
            })
            .collect();
        let fault = RefCell::new(None);
        let unvalued = Cell::new(None);
        let trial = place.reads.map(|_| PredicateReads::default());
        // GEN-10a, GEN-17a: types visits every expanded position, but
        // arg_keys keeps one symbolic key for a named spread. Give it the
        // same trial length so even the second type witnesses a key.
        let caller_pack = |at| {
            let stated = (place.caller_pack)(at);
            match now.iter().find(|source| source.named && source.at == at) {
                Some(source) => stated.at_length(source.length),
                None => stated,
            }
        };
        let held = judge(&Told {
            caller_pack: &caller_pack,
            named_types: &named_types,
            reads: trial.as_ref(),
            type_packs: &packs,
            member_fault: Some(&fault),
            unvalued: &unvalued,
            ..*place
        });
        if let (Some(reads), Some(trial)) = (place.reads, trial) {
            reads.lengths.borrow_mut().push(trial);
        }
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
        // The next lengths, the last pack's first.
        let Some(next) = (0..now.len())
            .rev()
            .find(|&index| now[index].length < lengths[index].2)
        else {
            break;
        };
        if found == Some(None) && !all_miss {
            if let Some(reads) = place.reads {
                reads.incomplete.set(true);
            }
            return Some(None);
        }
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

/// `pack` in the instance that gives no type to each pack of the body in it that
/// may have none, which `empty` says. `None` where it holds no such pack.
pub(in crate::values) fn without_empty(
    pack: &TypePackArgument,
    empty: &dyn Fn(Location) -> bool,
) -> Option<TypePackArgument> {
    // GEN-32: keys that the call gives are as many as the types.
    // GEN-17a: an empty reflected suffix still leaves the fixed inputs.
    if pack.keys_from_arguments || !pack.holds_its_source() {
        return None;
    }
    let leaves = |ty: &Type| pack.element_source(ty).0.is_some_and(empty);
    let entries: Vec<_> = (pack.keys.iter().zip(&pack.types))
        .filter(|(_, ty)| !leaves(ty))
        .map(|(key, ty)| (key.clone(), ty.clone()))
        .collect();
    if entries.len() == pack.types.len() {
        return None;
    }
    let numbered = (pack.keys.iter()).all(|key| matches!(key, PackKey::Position(_)));
    let mut left = if numbered {
        let types = entries.into_iter().map(|(_, ty)| ty).collect();
        TypePackArgument::positional(pack.parameter, types)
    } else {
        TypePackArgument::keyed(pack.parameter, entries)
    };
    left.tuple_sources = (left.types.iter())
        .filter_map(|ty| pack.element_source(ty).0)
        .collect();
    left.forwarded_from = left.tuple_sources.first().copied();
    Some(left)
}

/// What `judge` makes of the instance that gives no type to each pack of the
/// body that may have none. The general reader has one type for each.
fn judge_empty(place: &Told, judge: &dyn Fn(&Told) -> Option<bool>) -> Option<bool> {
    let mut left_out = false;
    let empty = |at| (place.caller_pack)(at).lengths().0 == 0;
    let packs: Vec<_> = (place.type_packs.iter())
        .map(|pack| {
            let without = without_empty(pack, &empty);
            left_out |= without.is_some();
            without.unwrap_or_else(|| pack.clone())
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
        && pack.key_source.is_none()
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
    let mut types = Vec::new();
    for ty in &pack.types {
        let (at, pattern) = pack.element_source(ty);
        let Some(source) = at.and_then(|at| sources.iter().find(|source| source.at == at)) else {
            types.push(ty.clone());
            continue;
        };
        let name = pack_name(pattern, source.at).unwrap_or_default();
        types.extend((0..source.length).map(|index| {
            let of = (source.at, name.clone());
            indexed_member(of, index.cast_signed(), source.named, Some(pattern))
        }));
    }
    TypePackArgument::positional(pack.parameter, types)
}

/// The most entries that a pack is read with, and the most passes that all the
/// lengths together take. Past either the condition is not told.
const ENTRIES: u64 = crate::INSTANCES as u64;
const PASSES: u64 = 1 << 16;

/// The fewest and the most types to read each of `sources` with. `None` where
/// that would take too many entries or passes, which is known before one is
/// made, or where no length is far enough ([`reach`]).
///
/// The fewest is the pack's own: two packs differ in length by what their
/// bounds say. A pack may be compared with all the others together, each as
/// often as the call and the condition write it, so the most is the reach past
/// the fewest types that all those places have.
fn lengths(
    program: &Program,
    condition: &SourceUse,
    (generics, varied): (&[Argument], &[usize]),
    sources: &[Location],
    place: &Told,
) -> Option<Vec<(Location, u64, u64)>> {
    let bounds: Vec<_> = (sources.iter())
        .map(|at| (*at, (place.caller_pack)(*at).lengths()))
        .collect();
    let read = |pack: &&TypePackArgument| varied.contains(&pack.parameter);
    // One pack may stand in several places, and each counts.
    let low = |at: Location| {
        let of = bounds.iter().find(|(source, _)| *source == at);
        of.map_or(0, |(_, (low, _))| *low)
    };
    let fewest = (place.type_packs.iter().filter(read))
        .flat_map(sources_of)
        .fold(0u64, |sum, at| sum.saturating_add(low(at)));
    let repeats = (place.type_packs.iter().filter(read))
        .flat_map(|pack| {
            let own: Vec<_> = sources_of(pack).collect();
            let times = |at: &Location| own.iter().filter(|other| *other == at).count();
            own.iter().map(times).collect::<Vec<_>>()
        })
        .max()
        .unwrap_or(1) as u64;
    let reach = reach(program, condition, generics, place)?.saturating_mul(repeats);
    let furthest = (fewest.saturating_add(reach)).saturating_mul(expansions(program, condition));
    let lengths: Vec<_> = (bounds.iter())
        .map(|&(at, (low, high))| (at, low, high.map_or(furthest, |high| high.min(furthest))))
        .map(|(at, low, high)| (at, low, high.max(low)))
        .collect();
    // The most entries of one pack where each source has one length of these.
    let entries = |now: &[u64]| {
        let length = |at: Location| {
            let of = sources.iter().position(|source| *source == at);
            of.map_or(0, |index| now[index])
        };
        let of_pack = |pack: &TypePackArgument| {
            (pack.types.iter()).fold(0u64, |sum, ty| {
                sum.saturating_add(pack.element_source(ty).0.map_or(1, length))
            })
        };
        (place.type_packs.iter().filter(read))
            .map(of_pack)
            .max()
            .unwrap_or(0)
    };
    let longest: Vec<_> = lengths.iter().map(|(_, _, high)| *high).collect();
    if entries(&longest) > ENTRIES {
        return None;
    }
    // Each quantifier in another passes over a pack once more.
    let deepest = (condition.operations())
        .filter(|node| node.quantifier().is_some())
        .map(|node| {
            let around = node.enclosing_conditions();
            1 + around.filter(|one| one.quantifier().is_some()).count()
        })
        .max()
        .unwrap_or(0);
    let mut now: Vec<_> = lengths.iter().map(|(_, low, _)| *low).collect();
    let mut passes = 0u64;
    loop {
        let one = entries(&now).max(1);
        passes = (0..deepest)
            .fold(1u64, |all, _| all.saturating_mul(one))
            .saturating_add(passes);
        if passes > PASSES {
            return None;
        }
        // The next lengths, as [`judged`] takes them.
        let Some(next) = (0..now.len()).rev().find(|&one| now[one] < lengths[one].2) else {
            return Some(lengths);
        };
        now[next] += 1;
        for later in next + 1..now.len() {
            now[later] = lengths[later].1;
        }
    }
}

/// The most packs that one type written in `condition` expands, `2` of
/// `tuple<...Ts, ...Ts>`, and `1` where none does.
fn expansions(program: &Program, condition: &SourceUse) -> u64 {
    let expanded = |ty: &Type| {
        let count = Cell::new(0u64);
        ty.any_part_within(
            &|part| {
                let expands = match part {
                    Type::Expansion { .. } => true,
                    Type::Parameter { at, .. } => program.is_type_pack(*at),
                    _ => false,
                };
                count.set(count.get() + u64::from(expands));
                false
            },
            &|_| false,
            &|part| !matches!(part, Type::Expansion { .. }),
        );
        count.get()
    };
    (condition.operations())
        .filter_map(|node| program.written_of(node.owner, node.used))
        .map(|written| expanded(&written.ty))
        .max()
        .unwrap_or(1)
        .max(1)
}

/// How far past its fewest types a pack need be read: past each number and each length that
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
        // A number worked out from no key, `A + 1 == 2`, is one in each length.
        let keyed = operands.iter().any(|one| names_key(program, one));
        for operand in operands {
            if let Some(read) = program.written_of(operand.owner, operand.used) {
                sized(&read.ty);
            } else if operand.bare_name().is_none() && names_key(program, &operand) {
                computed.set(true);
            } else if let Some(value) = (place.constant)(&operand, None)
                && (keyed || matches!(value, ConstantValue::Int(_)))
            {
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

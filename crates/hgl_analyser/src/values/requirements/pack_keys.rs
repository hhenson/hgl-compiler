//! The keys of a type pack that a call gives, where part of it is a pack of
//! the generic body the call is written in (GEN-7c, GEN-10a, GEN-17). That
//! pack stands as one entry, whatever number of types an instance gives it, so
//! an entry's place in the list is not its key.

use super::ConstraintKey;
use crate::declared::substitute_with_members;
use crate::hir::{PackKey, TypePackArgument};
use crate::program::Program;
use crate::types::{Argument, Constant, ConstantValue, Type};
use crate::values::inference::mentions;
use crate::values::pack_lengths::{keyed_by_name, pack_lengths};
use crate::values::read_state::PassName;
use hgl_diagnostics::Location;

/// One pass of a quantifier over `arg_keys(Ps)`.
pub(super) struct Pass {
    /// The position in the pack of the entry that has the type of this key.
    pub(super) entry: usize,
    /// The key, `None` where instances differ in it.
    pub(super) key: Option<PackKey>,
    /// Whether every instance has this key.
    pub(super) exists: bool,
}

/// The constant that `key` is. `None` for a position no `i64` holds.
pub(super) fn value(key: &PackKey) -> Option<ConstantValue> {
    Some(match key {
        PackKey::Name(name) => ConstantValue::Str(name.clone()),
        PackKey::Position(position) => ConstantValue::Int(i64::try_from(*position).ok()?),
    })
}

/// Whether every key of `pack` is a position.
fn positional(pack: &TypePackArgument) -> bool {
    let mut keys = pack.keys.iter();
    keys.all(|key| matches!(key, PackKey::Position(_)))
}

/// Whether a pack of the caller's is among the types of `pack`.
fn forwards(pack: &TypePackArgument) -> bool {
    !pack.tuple_sources.is_empty() || pack.forwarded_from.is_some()
}

/// The fewest and the most types that `ty`, an entry of `pack`, stands for.
fn lengths(program: &Program, pack: &TypePackArgument, ty: &Type) -> (u64, Option<u64>) {
    pack.element_source(ty).0.map_or((1, Some(1)), |at| {
        pack_lengths(program, at).unwrap_or((0, None))
    })
}

/// The passes over the keys of `pack`, in its order: those that the bounds
/// guarantee, those that a small upper bound admits, and else one for the rest.
/// `at` is where the callee declares the pack.
pub(super) fn passes(program: &Program, at: Location, pack: &TypePackArgument) -> Vec<Pass> {
    // GEN-32 (proposed): the keys that named arguments gave the pack are as
    // many as its types, though one entry stands for several of those.
    if !positional(pack) {
        let written = pack.keys.iter().enumerate();
        return written
            .map(|(entry, key)| Pass {
                entry,
                key: Some(key.clone()),
                exists: true,
            })
            .collect();
    }
    let told = |count: u64| usize::try_from(count).is_ok_and(|count| count <= crate::INSTANCES);
    let named = keyed_by_name(program, at);
    // The position of the next entry, until a pack of no one length moves it.
    let mut next = Some(0usize);
    let mut passes = Vec::new();
    for (entry, ty) in pack.types.iter().enumerate().take(pack.keys.len()) {
        let (minimum, maximum) = lengths(program, pack, ty);
        let mut pass = |known: bool, exists| {
            let key = next.filter(|_| known).map(PackKey::Position);
            next = next.and_then(|at| at.checked_add(1));
            passes.push(Pass { entry, key, exists });
        };
        // GEN-17: a pack of named inputs passed on has their names for keys,
        // and each instance has its own.
        if named && pack.element_source(ty).0.is_some() {
            pass(false, minimum > 0);
            next = None;
            continue;
        }
        // Past the limit on instances the guaranteed keys stand as one.
        for _ in 0..if told(minimum) { minimum } else { 0 } {
            pass(true, true);
        }
        if told(minimum) && maximum == Some(minimum) {
            continue;
        }
        match maximum.filter(|most| told(*most)) {
            Some(most) => (minimum..most).for_each(|_| pass(true, false)),
            None => pass(false, !told(minimum)),
        }
        next = None;
    }
    passes
}

/// The entry of `pack`, whose keys are positions, that has the key `position`
/// in every instance that has the key.
fn entry_at(program: &Program, pack: &TypePackArgument, position: u64) -> Option<usize> {
    let mut remaining = position;
    for (entry, ty) in pack.types.iter().enumerate() {
        let (minimum, maximum) = lengths(program, pack, ty);
        if remaining < minimum {
            return Some(entry);
        }
        if maximum != Some(minimum) {
            let last = entry + 1 == pack.types.len();
            return (last && maximum.is_none_or(|most| remaining < most)).then_some(entry);
        }
        remaining -= minimum;
    }
    None
}

/// GEN-17: `key in arg_keys(Ps)`. `None` where instances differ in it.
pub(super) fn holds(
    program: &Program,
    at: Location,
    pack: &TypePackArgument,
    key: &ConstantValue,
) -> Option<bool> {
    if !positional(pack) || !forwards(pack) {
        return Some(pack.member(key).is_some());
    }
    if keyed_by_name(program, at) {
        return None;
    }
    let ConstantValue::Int(position) = key else {
        return Some(false);
    };
    let Ok(position) = u64::try_from(*position) else {
        return Some(false);
    };
    let (mut fewest, mut most) = (0u64, Some(0u64));
    for ty in &pack.types {
        let (minimum, maximum) = lengths(program, pack, ty);
        fewest = fewest.saturating_add(minimum);
        most = most.zip(maximum).and_then(|(sum, of)| sum.checked_add(of));
    }
    if position < fewest {
        return Some(true);
    }
    most.is_some_and(|most| position >= most).then_some(false)
}

/// `ty`, written in the callee, with each `Ps[key]` of a pack that holds one
/// of the caller's naming its entry by that entry's place in the list, as
/// [`TypePackArgument::member`] seeks it. `keys` are the names the quantifiers
/// bind: over `arg_keys(Ps)` a name finds the entry of `Ps` that its pass is
/// for, and in any other place it is the key itself. A member of no one entry
/// is unknown, and so, `None`, is a type with a key in it that is not known.
pub(super) fn entered(
    program: &Program,
    ty: &Type,
    packs: &[(Location, &TypePackArgument)],
    map: &[(Location, &Argument)],
    keys: &[ConstraintKey<'_>],
) -> Option<Type> {
    let untold: Vec<Location> = (keys.iter())
        .filter(|key| matches!(key.value(), Some(ConstantValue::Unknown)))
        .map(|key| key.at)
        .collect();
    if untold.is_empty() && !packs.iter().any(|(_, pack)| forwards(pack)) {
        return Some(ty.clone());
    }
    let constant_at = |at| match map.iter().rev().find(|(of, _)| *of == at)?.1 {
        Argument::Constant(constant) => Some(constant.value.clone()),
        _ => None,
    };
    let member = |at, name: &str, key: &Constant| {
        let pack = packs.iter().find(|(of, _)| *of == at)?.1;
        let of_pass = |named: Location| {
            let entry = keys.iter().find(|key| key.at == named)?.entry.as_ref()?;
            (entry.pack == at && matches!(entry.stands_for, PassName::Key(_)))
                .then_some(entry.position)
        };
        let passed = match &key.value {
            ConstantValue::Parameter { at, .. } => of_pass(*at),
            _ => None,
        };
        let entry = match passed {
            Some(entry) => entry,
            None if key.value.names_one_of(&untold) => return Some(Type::Unknown),
            None if !forwards(pack) || !positional(pack) => return None,
            None if keyed_by_name(program, at) => return Some(Type::Unknown),
            None => match key.value.substituted(&constant_at) {
                ConstantValue::Int(position) => {
                    let position = u64::try_from(position).ok()?;
                    match entry_at(program, pack, position) {
                        Some(entry) => entry,
                        None => return Some(Type::Unknown),
                    }
                }
                _ => return None,
            },
        };
        Some(Type::PackMember {
            pack: at,
            name: name.to_string(),
            key: Constant {
                text: key.text.clone(),
                value: value(pack.keys.get(entry)?)?,
            },
        })
    };
    let ty = substitute_with_members(ty, &[], &member, 1);
    (!mentions(&ty, &untold)).then_some(ty)
}

//! What an application of a struct gives each of its generic parameters and
//! its type pack (GEN-10c, GEN-10d), for the check of its `requires`. Part of
//! [`super`].

use std::borrow::Cow;

use hgl_diagnostics::Location;

use crate::hir::TypePackArgument;
use crate::key_types::struct_packs;
use crate::pack_types::type_pack_bounds;
use crate::program::Program;
use crate::types::{Argument, Detail, GenericKind, GenericParameter, StructType, Type};

/// The struct `callee` is, where it has a type pack.
pub(super) fn packed_struct(
    program: &Program,
    (module, declaration): (usize, usize),
) -> Option<&StructType> {
    let Detail::Struct(read) = program.modules[module].details.get(declaration)? else {
        return None;
    };
    let packed = |generic: &GenericParameter| matches!(generic.kind, GenericKind::Pack { .. });
    read.generics.iter().any(packed).then_some(read)
}

/// GEN-3, GEN-10c: the types that `arguments`, those of an application of
/// the struct `callee`, give its type pack, for the check of its `requires`.
/// A pack of the enclosing declaration passed on among them stays its
/// source, as a call's does. `None` where `callee` is no struct with one
/// pack, or the arguments do not say what it holds: too few or too many,
/// which is reported of the application itself, one that is not known, or a
/// spread that may fill another parameter too ([`open_slots`]).
pub(super) fn applied_packs(
    program: &Program,
    callee: (usize, usize),
    arguments: &[Argument],
) -> Option<Vec<TypePackArgument>> {
    let read = packed_struct(program, callee)?;
    let bounds = |generic: &GenericParameter| match generic.kind {
        GenericKind::Pack { minimum, maximum } => Some((minimum, maximum)),
        _ => None,
    };
    let mut bounds = read.generics.iter().filter_map(bounds);
    // Two packs side by side divide the arguments no one way.
    let (Some((minimum, maximum)), None) = (bounds.next(), bounds.next()) else {
        return None;
    };
    if !open_slots(program, read, arguments).is_empty() || arguments.len() + 1 < read.generics.len()
    {
        return None;
    }
    let mut packs = struct_packs(read, arguments);
    let pack = packs.first_mut()?;
    if pack.types == [Type::Unknown] {
        return None;
    }
    pack.mark_sources(|ty| spread_source(program, ty));
    let held = pack.types.len() as u64;
    let counted = held >= minimum && maximum.is_none_or(|maximum| held <= maximum);
    (counted || pack.forwarded_from.is_some()).then_some(packs)
}

/// The type pack that `ty`, one of a struct's arguments, spreads, held as the
/// pack's own parameter or as an expansion (GEN-10d, GEN-30).
fn spread_source(program: &Program, ty: &Type) -> Option<Location> {
    match ty {
        Type::Expansion { pack, .. } => Some(*pack),
        Type::Parameter { at, .. } => type_pack_bounds(program, *at).map(|_| *at),
        _ => None,
    }
}

/// [`spread_source`] of a generic argument.
pub(super) fn spread_pack(program: &Program, argument: &Argument) -> Option<Location> {
    match argument {
        Argument::Type(ty) => spread_source(program, ty),
        Argument::Constant(_) | Argument::NoResult => None,
    }
}

/// GEN-10d: the parameters of the struct `read` that the packs spread among
/// `arguments` may fill, where its own pack is not the only one: `A` and `Ps`
/// of `<A, ...Ps>` for `S<...Us>`. Which types they get is told once the
/// lengths of the packs are. Empty where each spread falls in the pack.
fn open_slots(
    program: &Program,
    read: &StructType,
    arguments: &[Argument],
) -> std::ops::Range<usize> {
    let spreads = |argument: &Argument| spread_pack(program, argument).is_some();
    let packed = |generic: &GenericParameter| matches!(generic.kind, GenericKind::Pack { .. });
    let (Some(first), Some(last), Some(pack)) = (
        arguments.iter().position(spreads),
        arguments.iter().rposition(spreads),
        read.generics.iter().position(packed),
    ) else {
        return 0..0;
    };
    let count = read.generics.len();
    let behind = (arguments.len() - last - 1).min(count - pack - 1);
    let open = first.min(pack)..count - behind;
    if open.len() == 1 { 0..0 } else { open }
}

/// What an application or a call gives `callee`, with one argument for each
/// generic parameter and the types of each type pack apart: a struct's
/// application writes its pack's types among its arguments (GEN-10c).
pub(super) fn arguments_by_slot<'g>(
    program: &Program,
    callee: (usize, usize),
    (generics, type_packs): (&'g [Argument], &'g [TypePackArgument]),
) -> (Cow<'g, [Argument]>, Cow<'g, [TypePackArgument]>) {
    let Some(read) = packed_struct(program, callee).filter(|_| type_packs.is_empty()) else {
        return (Cow::Borrowed(generics), Cow::Borrowed(type_packs));
    };
    let open = open_slots(program, read, generics);
    if !open.is_empty() {
        let count = read.generics.len();
        let given = |slot: usize| {
            if open.contains(&slot) {
                Argument::Type(Type::Unknown)
            } else if slot < open.start {
                generics[slot].clone()
            } else {
                generics[generics.len() + slot - count].clone()
            }
        };
        return ((0..count).map(given).collect(), Cow::Borrowed(type_packs));
    }
    match applied_packs(program, callee, generics) {
        Some(packs) => (read.slotted(generics), Cow::Owned(packs)),
        None => (Cow::Borrowed(generics), Cow::Borrowed(type_packs)),
    }
}

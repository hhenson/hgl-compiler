//! What an application of a struct gives each of its generic parameters and
//! its type pack (GEN-10c, GEN-10d), for the check of its `requires`. Part of
//! [`super`].

use std::borrow::Cow;

use crate::declared::{Settled, spread_pack, spread_source};
use crate::hir::TypePackArgument;
use crate::key_types::type_pack_argument;
use crate::program::Program;
use crate::types::{Argument, Detail, GenericKind, GenericParameter, NamedKind, StructType, Type};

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
/// spread that fills another parameter too ([`Settled`]).
pub(super) fn applied_packs(
    program: &Program,
    callee: (usize, usize),
    arguments: &[Argument],
) -> Option<Vec<TypePackArgument>> {
    let read = packed_struct(program, callee)?;
    let packed = Settled::of(program, read, arguments).packed?;
    let mut parameters = read.generics.iter().enumerate();
    let (slot, minimum, maximum) = parameters.find_map(|(slot, generic)| match generic.kind {
        GenericKind::Pack { minimum, maximum } => Some((slot, minimum, maximum)),
        _ => None,
    })?;
    let mut pack = type_pack_argument(slot, packed)?;
    if matches!(pack.types.as_slice(), [Type::Unknown | Type::Hole]) {
        return None;
    }
    pack.mark_sources(|ty| spread_source(program, ty));
    let held = pack.types.len() as u64;
    let counted = held >= minimum && maximum.is_none_or(|maximum| held <= maximum);
    (counted || pack.forwarded_from.is_some()).then(|| vec![pack])
}

/// GEN-10d: for each parameter of the struct `callee`, whether what
/// `arguments` give it waits for the length or the types of a pack spread
/// among them. Empty for one that is no struct with a type pack.
pub(super) fn open_parameters(
    program: &Program,
    callee: (usize, usize),
    (arguments, packs): (&[Argument], &[TypePackArgument]),
) -> Vec<bool> {
    let Some(read) = packed_struct(program, callee) else {
        return Vec::new();
    };
    if !packs.is_empty() {
        let mut open = vec![false; read.generics.len()];
        for pack in packs {
            open[pack.parameter] = pack
                .types
                .iter()
                .any(|ty| spread_source(program, ty).is_some());
        }
        return open;
    }
    let settled = Settled::of(program, read, arguments);
    let spreads = |argument: &Argument| spread_pack(program, argument).is_some();
    let pack_waits = settled.packed.is_none_or(|types| types.iter().any(spreads));
    read.generics
        .iter()
        .zip(&settled.fixed)
        .map(|(generic, given)| match generic.kind {
            GenericKind::Pack { .. } => pack_waits,
            _ => given.is_none(),
        })
        .collect()
}

/// What an application or a call gives `callee`, with one argument for each
/// generic parameter and the types of each type pack apart: a struct's
/// application writes its pack's types among its arguments (GEN-10c). One
/// that is not told is unknown.
pub(super) fn arguments_by_slot<'g>(
    program: &Program,
    callee: (usize, usize),
    (generics, type_packs): (&'g [Argument], &'g [TypePackArgument]),
) -> (Cow<'g, [Argument]>, Cow<'g, [TypePackArgument]>) {
    let Some(read) = packed_struct(program, callee) else {
        return (Cow::Borrowed(generics), Cow::Borrowed(type_packs));
    };
    // Callers with separate packs have already placed the fixed slots.
    // Unknown arguments can occur both inside and outside a pack.
    if !type_packs.is_empty() {
        return (Cow::Borrowed(generics), Cow::Borrowed(type_packs));
    }
    let unknown = Argument::Type(Type::Unknown);
    let settled = Settled::of(program, read, generics);
    let given = settled.fixed.iter();
    let given = given.map(|given| given.unwrap_or(&unknown).clone());
    let packs = applied_packs(program, callee, generics);
    (
        given.collect(),
        packs.map_or(Cow::Borrowed(type_packs), Cow::Owned),
    )
}

/// Struct identity, flat arguments and inferred pack boundaries.
pub(super) type StructApplication = (
    (usize, usize),
    Vec<Argument>,
    Option<crate::types::StructWidths>,
);

/// Every struct a type applies, including those within its arguments.
pub(super) fn struct_applications(ty: &Type, found: &mut Vec<StructApplication>) {
    match ty {
        Type::Named {
            module,
            declaration,
            arguments,
            widths,
            kind,
            ..
        } => {
            if *kind == NamedKind::Struct {
                found.push(((*module, *declaration), arguments.clone(), widths.clone()));
            }
            for argument in arguments {
                if let Argument::Type(argument) = argument {
                    struct_applications(argument, found);
                }
            }
        }
        Type::Tuple(elements) => elements
            .iter()
            .for_each(|element| struct_applications(element, found)),
        Type::List { element, .. } => struct_applications(element, found),
        Type::Set(inner)
        | Type::Endpoint(inner)
        | Type::Atomic(inner)
        | Type::Delta(inner)
        | Type::Trace { cell: inner, .. }
        | Type::Nullable(inner)
        | Type::Keyed(inner, _)
        | Type::StripNull(inner)
        | Type::Expansion { pattern: inner, .. } => struct_applications(inner, found),
        Type::Dict { key, value } => {
            struct_applications(key, found);
            struct_applications(value, found);
        }
        Type::RollingWindow { value, .. } => struct_applications(value, found),
        Type::Result { value, error } => {
            struct_applications(value, found);
            struct_applications(error, found);
        }
        Type::Function(function) => function
            .types()
            .for_each(|ty| struct_applications(ty, found)),
        Type::TypeValue
        | Type::Scalar(_)
        | Type::Parameter { .. }
        | Type::PackMember { .. }
        | Type::Signal
        | Type::Error
        | Type::ErrorContext
        | Type::Unknown
        | Type::Hole => {}
    }
}

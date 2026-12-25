//! Which types are ordinary value types (TYPE-12): "written with no
//! `rolling_window`, `atomic`, or `signal` at any depth", the argument of
//! a `delta` aside, and a struct by its fields.
//!
//! ```text
//! checked types --[is_ordinary]--> channels: a `T?` that is a value, or one
//!                                  that marks what may be left out (TYPE-14)
//! checked types --[written_with]-> channels: a `rolling_window` or `signal`
//!                                  guaranteed outside any `delta` (SVC-41)
//! ```
//!
//! It asks the program for the fields of a struct and the cardinality bounds
//! of type packs (GEN-10, GEN-30), so it stands after the structs have been
//! read against one another.

use std::collections::HashSet;

use hgl_diagnostics::Location;

use crate::instance_set::bounded_instance_key;
use crate::pack_types::type_pack_bounds;
use crate::program::Program;
use crate::types::{
    Argument, Constant, ConstantValue, Detail, GenericKind, NamedKind, Scalar, StructType, Type,
};

/// How much stack is left when the search asks for more.
const RED_ZONE: usize = 128 * 1024;
/// How much it asks for.
const STACK_GROWTH: usize = 4 * 1024 * 1024;

/// A struct's declaration: its module and its place there.
type Id = (usize, usize);

/// A pack's allowed length range and how many times it appears in one
/// struct application (GEN-10, GEN-30).
#[derive(Clone, Copy)]
struct PackRange {
    min: u64,
    max: Option<u64>,
    multiplicity: u64,
}

/// One length class tested for a forwarded pack in a struct application:
/// either an exact length `v..=v` or a tail interval `lo..=max` represented
/// by `repeat` identical stand-ins.
#[derive(Clone, Copy)]
struct PackMode {
    range: PackRange,
    repeat: usize,
}

/// A distinct forwarded type pack among a struct application's arguments.
struct ForwardedPack {
    at: Location,
    min: u64,
    max: Option<u64>,
    multiplicity: u64,
    non_ordinary: bool,
}

/// One argument of a struct application, classified for pack-length search.
enum ClassifiedArg<'a> {
    /// A fixed argument whose stand-in does not depend on any forwarded pack.
    Single(Argument),
    /// A fixed argument whose own expansion mentions a forwarded pack of
    /// this struct application, so its stand-in depends on that pack's length.
    Dependent(&'a Type),
    /// A forwarded type pack or pattern expansion referencing `packs[pack]`.
    Pack { pack: usize, stand_in: Argument },
}

/// Read-only inputs for exploring feasible pack-length modes of one struct
/// application.
struct PackSearch<'a> {
    id: Id,
    read: &'a StructType,
    atomics: bool,
    classified: &'a [ClassifiedArg<'a>],
    packs: &'a [ForwardedPack],
    pack_modes: &'a [Vec<PackMode>],
    fixed_args: u64,
    arity: (u64, Option<u64>),
}

/// Outcome of exploring feasible pack-length combinations for a struct.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Exploration {
    /// Every feasible combination explored so far was non-ordinary.
    AllNonOrdinary,
    /// A feasible ordinary instantiation was found, or the walk budget ended.
    OrdinaryOrBudgetExhausted,
}

/// True where `ty` is an ordinary value type (TYPE-12), where only a
/// generic argument says, and where the structs of its fields never end or
/// are too many to look at (GEN-13).
pub(crate) fn is_ordinary(program: &Program, ty: &Type) -> bool {
    let mut search = Search {
        program,
        found: HashSet::new(),
        clear: Vec::new(),
        pack_min: Vec::new(),
        looked: 0,
    };
    !search.finds(ty, true)
}

/// True where `ty` is written with a part satisfying `test` outside any
/// `delta` (TYPE-12, SVC-41), for every valid choice of type-pack lengths
/// (GEN-10, GEN-30).
pub(crate) fn written_with(program: &Program, ty: &Type, test: &dyn Fn(&Type) -> bool) -> bool {
    written_with_min(program, ty, test, &[])
}

/// [`written_with`], with temporary lower-bound overrides `pack_min` for
/// packs known to be non-empty in the enclosing struct application.
fn written_with_min(
    program: &Program,
    ty: &Type,
    test: &dyn Fn(&Type) -> bool,
    pack_min: &[(Location, u64)],
) -> bool {
    if test(ty) {
        return true;
    }
    match ty {
        Type::Delta(_) => false,
        Type::Named {
            module,
            declaration,
            arguments,
            kind: NamedKind::Struct,
            ..
        } => written_in_struct(program, (*module, *declaration), arguments, test, pack_min),
        Type::Named { arguments, .. } => arguments.iter().any(|arg| {
            matches!(arg, Argument::Type(inner) if written_with_min(program, inner, test, pack_min))
        }),
        Type::Tuple(elements) => elements
            .iter()
            .any(|part| written_with_min(program, part, test, pack_min)),
        // GEN-10, GEN-30: outside a struct application, an expansion disappears
        // when its pack admits 0 elements.
        Type::Expansion { pack, pattern } => {
            let required = pack_min
                .iter()
                .rev()
                .find(|(at, _)| at == pack)
                .map_or_else(|| expansion_required(program, *pack), |(_, min)| *min > 0);
            required && written_with_min(program, pattern, test, pack_min)
        }
        Type::List { element: inner, .. }
        | Type::Set(inner)
        | Type::Endpoint(inner)
        | Type::Atomic(inner)
        | Type::Trace { cell: inner, .. }
        | Type::Nullable(inner)
        | Type::StripNull(inner)
        | Type::RollingWindow { value: inner, .. } => {
            written_with_min(program, inner, test, pack_min)
        }
        Type::Dict { key, value } => {
            written_with_min(program, key, test, pack_min)
                || written_with_min(program, value, test, pack_min)
        }
        Type::Result { value, error } => {
            written_with_min(program, value, test, pack_min)
                || written_with_min(program, error, test, pack_min)
        }
        Type::Function(function) => function
            .types()
            .any(|part| written_with_min(program, part, test, pack_min)),
        Type::TypeValue
        | Type::Scalar(_)
        | Type::Parameter { .. }
        | Type::PackMember { .. }
        | Type::Signal
        | Type::Error
        | Type::ErrorContext
        | Type::Unknown => false,
    }
}

/// [`written_with`] for a struct application: a forwarded pack expansion
/// matching `test` makes every valid instantiation match when no valid
/// length assignment can leave every such pack empty (GEN-10, GEN-30).
fn written_in_struct(
    program: &Program,
    id: Id,
    arguments: &[Argument],
    test: &dyn Fn(&Type) -> bool,
    pack_min: &[(Location, u64)],
) -> bool {
    let Some(read) = structure(program, id) else {
        return arguments.iter().any(|arg| {
            matches!(arg, Argument::Type(inner) if written_with_min(program, inner, test, pack_min))
        });
    };
    let mut fixed_args: u64 = 0;
    let mut fixed_triggers = false;
    let mut fixed_types: Vec<&Type> = Vec::new();
    let mut packs: Vec<ForwardedPack> = Vec::new();
    for argument in arguments {
        let Argument::Type(ty) = argument else {
            fixed_args = fixed_args.saturating_add(1);
            continue;
        };
        match ty {
            Type::Expansion { pack, pattern } => {
                let triggers = written_with_min(program, pattern, test, pack_min);
                record_pack(program, &mut packs, *pack, triggers);
            }
            Type::Parameter { at, .. } if type_pack_bounds(program, *at).is_some() => {
                record_pack(program, &mut packs, *at, false);
            }
            _ => {
                fixed_args = fixed_args.saturating_add(1);
                if written_with_min(program, ty, test, pack_min) {
                    fixed_triggers = true;
                } else {
                    fixed_types.push(ty);
                }
            }
        }
    }
    if packs.is_empty() {
        return fixed_triggers;
    }
    let Some(arity) = struct_arity(read) else {
        return false;
    };
    let all_ranges: Vec<PackRange> = packs
        .iter()
        .map(|pack| PackRange {
            min: pack.min,
            max: pack.max,
            multiplicity: pack.multiplicity,
        })
        .collect();
    if !ranges_feasible(fixed_args, &all_ranges, arity) {
        return false;
    }
    if fixed_triggers {
        return true;
    }
    // A fixed argument that itself expands one of the struct's forwarded packs
    // triggers whenever that pack is non-empty.
    for ty in fixed_types {
        if !mentions_forwarded_expansion(ty, &packs) {
            continue;
        }
        for pack in &mut packs {
            if pack.non_ordinary {
                continue;
            }
            let mut probe = pack_min.to_vec();
            probe.push((pack.at, 1));
            if written_with_min(program, ty, test, &probe) {
                pack.non_ordinary = true;
            }
        }
    }
    if !packs.iter().any(|pack| pack.non_ordinary) {
        return false;
    }
    if packs.iter().any(|pack| pack.non_ordinary && pack.min > 0) {
        return true;
    }
    // Check whether some valid length assignment leaves every matching pack empty.
    let avoid_ranges: Vec<PackRange> = packs
        .iter()
        .map(|pack| {
            if pack.non_ordinary {
                PackRange {
                    min: 0,
                    max: Some(0),
                    multiplicity: pack.multiplicity,
                }
            } else {
                PackRange {
                    min: pack.min,
                    max: pack.max,
                    multiplicity: pack.multiplicity,
                }
            }
        })
        .collect();
    !ranges_feasible(fixed_args, &avoid_ranges, arity)
}

/// A search of a type for what makes it no ordinary value type.
///
/// "An `atomic` that a struct's own declaration writes [...] leaves the
/// struct one", and one in its argument does not, "where the parameter it
/// is given for stands outside the argument of a `delta`". So an argument
/// is judged first, and a stand-in takes its place in the fields: a window
/// for one that is no ordinary value type, and an `i64` for one that is.
/// An `atomic` in a field is then the declaration's own. With arguments so
/// few, a struct that holds itself with other arguments ends too.
struct Search<'a> {
    program: &'a Program,
    /// The structs, with their stand-ins, that are none.
    found: HashSet<String>,
    /// Those in which nothing has been found, in the order looked at: one
    /// may hold itself (TYPE-6), and is not looked at inside itself.
    clear: Vec<String>,
    /// Active lower-bound overrides for forwarded packs currently being
    /// explored inside a struct application.
    pack_min: Vec<(Location, u64)>,
    /// How many structs have been looked at, each counted once for each of
    /// its arguments: a pack may grow at every step.
    looked: usize,
}

impl Search<'_> {
    /// True where `ty` has a window or a `signal` outside the argument of a
    /// `delta`, or an `atomic` where `atomics` says that one counts.
    fn finds(&mut self, ty: &Type, atomics: bool) -> bool {
        match ty {
            Type::RollingWindow { .. } | Type::Signal => true,
            Type::Atomic(payload) => atomics || self.finds(payload, atomics),
            Type::Named {
                module,
                declaration,
                arguments,
                kind: NamedKind::Struct,
                ..
            } => self.finds_in_struct((*module, *declaration), arguments, atomics),
            Type::Tuple(elements) => elements.iter().any(|part| self.finds(part, atomics)),
            Type::List { element: part, .. } | Type::Set(part) | Type::Nullable(part) => {
                self.finds(part, atomics)
            }
            // GEN-10, GEN-30: outside a struct application, an expansion
            // produces 0 elements when its pack admits 0.
            Type::Expansion { pack, pattern } => {
                self.expansion_required(*pack) && self.finds(pattern, atomics)
            }
            Type::Dict { key, value } => self.finds(key, atomics) || self.finds(value, atomics),
            Type::Result { value, error } => {
                self.finds(value, atomics) || self.finds(error, atomics)
            }
            // A `delta` is ordinary whatever its argument is, and the rest
            // hold no type or are the type of no value.
            _ => false,
        }
    }

    /// True where the pack declared at `pack` must hold at least one element
    /// in the current search context (GEN-10).
    fn expansion_required(&self, pack: Location) -> bool {
        if let Some((_, min)) = self.pack_min.iter().rev().find(|(at, _)| *at == pack) {
            return *min > 0;
        }
        expansion_required(self.program, pack)
    }

    /// [`Self::finds`], of the struct `id` with `arguments`.
    fn finds_in_struct(&mut self, id: Id, arguments: &[Argument], atomics: bool) -> bool {
        let Some(read) = structure(self.program, id) else {
            return false;
        };
        let mut packs: Vec<ForwardedPack> = Vec::new();
        let mut fixed_args: u64 = 0;
        let mut classified: Vec<ClassifiedArg<'_>> = Vec::with_capacity(arguments.len());

        // First collect forwarded packs so fixed arguments that also expand
        // one of those packs are detected accurately.
        for argument in arguments {
            if let Argument::Type(ty) = argument {
                match ty {
                    Type::Expansion { pack, .. } => {
                        record_pack(self.program, &mut packs, *pack, false);
                    }
                    Type::Parameter { at, .. } if type_pack_bounds(self.program, *at).is_some() => {
                        record_pack(self.program, &mut packs, *at, false);
                    }
                    _ => {}
                }
            }
        }
        // Reset multiplicities before the classification pass fills stand-ins.
        for pack in &mut packs {
            pack.multiplicity = 0;
        }

        for argument in arguments {
            match argument {
                Argument::Type(Type::Expansion { pack, pattern }) => {
                    // Judge one element of the expansion (GEN-30), independent
                    // of whether the pack itself admits 0 elements: the struct's
                    // arity and pack bounds decide which lengths are valid.
                    let found = self.judged(|search| search.finds(pattern, atomics));
                    let index = record_pack(self.program, &mut packs, *pack, found);
                    classified.push(ClassifiedArg::Pack {
                        pack: index,
                        stand_in: Argument::Type(stand_in(found)),
                    });
                }
                Argument::Type(Type::Parameter { at, .. })
                    if type_pack_bounds(self.program, *at).is_some() =>
                {
                    let index = record_pack(self.program, &mut packs, *at, false);
                    classified.push(ClassifiedArg::Pack {
                        pack: index,
                        stand_in: Argument::Type(stand_in(false)),
                    });
                }
                Argument::Type(ty) => {
                    fixed_args = fixed_args.saturating_add(1);
                    if !packs.is_empty() && mentions_forwarded_expansion(ty, &packs) {
                        classified.push(ClassifiedArg::Dependent(ty));
                    } else {
                        let found = self.judged(|search| search.finds(ty, atomics));
                        classified.push(ClassifiedArg::Single(Argument::Type(stand_in(found))));
                    }
                }
                other => {
                    fixed_args = fixed_args.saturating_add(1);
                    classified.push(ClassifiedArg::Single(other.clone()));
                }
            }
        }

        if packs.is_empty() {
            let given: Vec<Argument> = classified
                .into_iter()
                .map(|arg| match arg {
                    ClassifiedArg::Single(argument) => argument,
                    _ => unreachable!("no forwarded packs were found"),
                })
                .collect();
            return self.finds_in_fields(id, read, &given);
        }

        let Some(arity) = struct_arity(read) else {
            return false;
        };
        let cap = pack_cap(self.program, id, read);
        let mut pack_modes: Vec<Vec<PackMode>> = Vec::with_capacity(packs.len());
        for pack in &packs {
            let Some(modes) = build_pack_modes(pack, cap, fixed_args, arity) else {
                return false;
            };
            pack_modes.push(modes);
        }

        let context = PackSearch {
            id,
            read,
            atomics,
            classified: &classified,
            packs: &packs,
            pack_modes: &pack_modes,
            fixed_args,
            arity,
        };
        let mut chosen: Vec<PackMode> = Vec::with_capacity(packs.len());
        let mut counts: usize = 0;
        let mut steps: usize = 0;
        let result = self.explore_packs(&context, &mut chosen, &mut counts, &mut steps);
        result == Exploration::AllNonOrdinary && counts > 0
    }

    /// Backtracks over feasible pack-length modes for a struct application,
    /// stopping as soon as one valid ordinary instantiation is found or the
    /// GEN-13 walk budget (`crate::INSTANCES`) is reached.
    fn explore_packs(
        &mut self,
        context: &PackSearch<'_>,
        chosen: &mut Vec<PackMode>,
        counts: &mut usize,
        steps: &mut usize,
    ) -> Exploration {
        let idx = chosen.len();
        // Prune infeasible subtrees using the chosen modes so far and the
        // full ranges of the remaining packs.
        let mut partial: Vec<PackRange> = Vec::with_capacity(context.packs.len());
        for mode in chosen.iter() {
            partial.push(mode.range);
        }
        for pack in &context.packs[idx..] {
            partial.push(PackRange {
                min: pack.min,
                max: pack.max,
                multiplicity: pack.multiplicity,
            });
        }
        if !ranges_feasible(context.fixed_args, &partial, context.arity) {
            return Exploration::AllNonOrdinary;
        }
        if idx == context.packs.len() {
            if self.looked >= crate::INSTANCES || *steps >= crate::INSTANCES {
                return Exploration::OrdinaryOrBudgetExhausted;
            }
            *steps += 1;
            *counts += 1;
            let override_start = self.pack_min.len();
            for (pack, mode) in context.packs.iter().zip(chosen.iter()) {
                self.pack_min.push((pack.at, mode.range.min));
            }
            let mut given = Vec::new();
            for arg in context.classified {
                match arg {
                    ClassifiedArg::Single(argument) => given.push(argument.clone()),
                    ClassifiedArg::Dependent(ty) => {
                        let found = self.judged(|search| search.finds(ty, context.atomics));
                        given.push(Argument::Type(stand_in(found)));
                    }
                    ClassifiedArg::Pack { pack, stand_in } => {
                        given.extend(std::iter::repeat_n(stand_in.clone(), chosen[*pack].repeat));
                    }
                }
            }
            self.pack_min.truncate(override_start);
            return if !self
                .judged(|search| search.finds_in_fields(context.id, context.read, &given))
            {
                Exploration::OrdinaryOrBudgetExhausted
            } else {
                Exploration::AllNonOrdinary
            };
        }
        for &mode in &context.pack_modes[idx] {
            chosen.push(mode);
            let outcome = self.explore_packs(context, chosen, counts, steps);
            chosen.pop();
            if outcome == Exploration::OrdinaryOrBudgetExhausted {
                return outcome;
            }
        }
        Exploration::AllNonOrdinary
    }

    /// True where a field of the struct `read`, declared at `id`, is no
    /// ordinary value type with the stand-ins `given` for its arguments:
    /// one of its own or one "it has from its parents".
    fn finds_in_fields(&mut self, id: Id, read: &StructType, given: &[Argument]) -> bool {
        let Some(key) = bounded_instance_key(id, given, &[], &[]) else {
            return false;
        };
        if self.found.contains(&key) {
            return true;
        }
        if self.clear.contains(&key) || self.looked >= crate::INSTANCES {
            return false;
        }
        self.looked += given.len().max(1);
        self.clear.push(key.clone());
        // A field inherited through a pack has no type among the members,
        // so each parent is looked at as the struct it is.
        let members = self.program.specialized_members(read, given);
        let parents = self.program.specialized_parents(read, given);
        let found = members
            .into_iter()
            .chain(parents)
            .flatten()
            // A struct in a struct is looked at by this function calling
            // itself; `stacker` gives the thread more stack where it runs low.
            .any(|ty| stacker::maybe_grow(RED_ZONE, STACK_GROWTH, || self.finds(&ty, false)));
        if found {
            self.found.insert(key);
        }
        found
    }

    /// What `search` answers, where the search goes on after a true one.
    /// What was clear only while that answer was not known is forgotten.
    fn judged(&mut self, search: impl FnOnce(&mut Self) -> bool) -> bool {
        let before = self.clear.len();
        let found = search(self);
        if found {
            self.clear.truncate(before);
        }
        found
    }
}

/// True where the pack declared at `pack` has a valid cardinality bound
/// requiring at least one element (GEN-10).
fn expansion_required(program: &Program, pack: Location) -> bool {
    type_pack_bounds(program, pack)
        .is_some_and(|(min, max)| min > 0 && max.is_none_or(|most| most >= min))
}

/// Records one occurrence of `pack` in `packs`, returning its slot index.
fn record_pack(
    program: &Program,
    packs: &mut Vec<ForwardedPack>,
    pack: Location,
    non_ordinary: bool,
) -> usize {
    if let Some(index) = packs.iter().position(|entry| entry.at == pack) {
        packs[index].multiplicity = packs[index].multiplicity.saturating_add(1);
        packs[index].non_ordinary |= non_ordinary;
        return index;
    }
    let (min, max) = type_pack_bounds(program, pack).unwrap_or((0, None));
    packs.push(ForwardedPack {
        at: pack,
        min,
        max,
        multiplicity: 1,
        non_ordinary,
    });
    packs.len() - 1
}

/// True where `ty` contains a [`Type::Expansion`] referencing any pack in
/// `packs`.
fn mentions_forwarded_expansion(ty: &Type, packs: &[ForwardedPack]) -> bool {
    ty.any_part(
        &|part| {
            matches!(
                part,
                Type::Expansion { pack, .. } if packs.iter().any(|entry| entry.at == *pack)
            )
        },
        &|_| false,
    )
}

/// The fewest and most generic arguments `read` accepts (GEN-10).
/// `None` when a pack's own declared bounds are impossible (`max < min`).
fn struct_arity(read: &StructType) -> Option<(u64, Option<u64>)> {
    let mut fixed: u64 = 0;
    let mut pack_min: u64 = 0;
    let mut pack_max: Option<u64> = Some(0);
    for generic in &read.generics {
        match generic.kind {
            GenericKind::Pack { minimum, maximum } => {
                if maximum.is_some_and(|max| max < minimum) {
                    return None;
                }
                pack_min = pack_min.saturating_add(minimum);
                pack_max = pack_max
                    .zip(maximum)
                    .and_then(|(acc, more)| acc.checked_add(more));
            }
            _ => fixed = fixed.saturating_add(1),
        }
    }
    let min = fixed.saturating_add(pack_min);
    let max = pack_max.and_then(|most| fixed.checked_add(most));
    Some((min, max))
}

/// The largest exact pack length that can distinguish distinct generic
/// slots, pack-member indices (`Us[k]`), or forwarded child structs of
/// `read`. Counts past this cap all land inside `read`'s pack with the
/// same stand-in.
fn pack_cap(program: &Program, id: Id, read: &StructType) -> usize {
    let mut visited = HashSet::new();
    pack_cap_in(program, id, read, &mut visited)
}

fn pack_cap_in(program: &Program, id: Id, read: &StructType, visited: &mut HashSet<Id>) -> usize {
    if !visited.insert(id) {
        return 0;
    }
    let Some(pack_slot) = read
        .generics
        .iter()
        .position(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
    else {
        return read.generics.len();
    };
    let pack_at = read.generics[pack_slot].at;
    let fixed = read.generics.len().saturating_sub(1);
    let mut inner_need = 0usize;
    let mut scan = |ty: &Type| {
        scan_pack_need(program, ty, pack_at, visited, &mut inner_need);
    };
    for member in &read.members {
        scan(&member.ty);
    }
    for parent in &read.parents {
        scan(parent);
    }
    fixed.saturating_add(inner_need).min(crate::INSTANCES)
}

/// Walks `ty` for explicit `pack_at[k]` lookups or nested structs to which
/// `pack_at` is forwarded, raising `need` accordingly.
fn scan_pack_need(
    program: &Program,
    ty: &Type,
    pack_at: Location,
    visited: &mut HashSet<Id>,
    need: &mut usize,
) {
    match ty {
        Type::PackMember {
            pack,
            key:
                Constant {
                    value: ConstantValue::Int(index),
                    ..
                },
            ..
        } if *pack == pack_at && *index >= 0 => {
            if let Ok(index) = usize::try_from(*index) {
                *need = (*need).max(index.saturating_add(1).min(crate::INSTANCES));
            }
        }
        Type::Named {
            module,
            declaration,
            arguments,
            kind,
            ..
        } => {
            if *kind == NamedKind::Struct {
                let forwards = arguments.iter().any(|arg| {
                    matches!(
                        arg,
                        Argument::Type(Type::Parameter { at, .. } | Type::Expansion { pack: at, .. })
                            if *at == pack_at
                    )
                });
                if forwards && let Some(inner) = structure(program, (*module, *declaration)) {
                    let child_need = pack_cap_in(program, (*module, *declaration), inner, visited);
                    *need = (*need).max(child_need);
                }
            }
            for arg in arguments {
                if let Argument::Type(inner) = arg {
                    scan_pack_need(program, inner, pack_at, visited, need);
                }
            }
        }
        Type::Tuple(elements) => {
            for element in elements {
                scan_pack_need(program, element, pack_at, visited, need);
            }
        }
        Type::List { element: inner, .. }
        | Type::Set(inner)
        | Type::Endpoint(inner)
        | Type::Atomic(inner)
        | Type::Delta(inner)
        | Type::Trace { cell: inner, .. }
        | Type::Nullable(inner)
        | Type::StripNull(inner)
        | Type::Expansion { pattern: inner, .. }
        | Type::RollingWindow { value: inner, .. } => {
            scan_pack_need(program, inner, pack_at, visited, need);
        }
        Type::Dict { key, value } => {
            scan_pack_need(program, key, pack_at, visited, need);
            scan_pack_need(program, value, pack_at, visited, need);
        }
        Type::Result { value, error } => {
            scan_pack_need(program, value, pack_at, visited, need);
            scan_pack_need(program, error, pack_at, visited, need);
        }
        Type::Function(function) => {
            for part in function.types() {
                scan_pack_need(program, part, pack_at, visited, need);
            }
        }
        Type::TypeValue
        | Type::Scalar(_)
        | Type::Parameter { .. }
        | Type::PackMember { .. }
        | Type::Signal
        | Type::Error
        | Type::ErrorContext
        | Type::Unknown => {}
    }
}

/// Builds the exact and tail [`PackMode`]s for one forwarded pack, ordered
/// so likely ordinary witnesses are tried first. Returns `None` when the
/// pack's own bounds are impossible (`max < min`).
fn build_pack_modes(
    pack: &ForwardedPack,
    cap: usize,
    fixed_args: u64,
    (_, struct_max): (u64, Option<u64>),
) -> Option<Vec<PackMode>> {
    if pack.max.is_some_and(|max| max < pack.min) {
        return None;
    }
    // Bound the pack's effective maximum by what the struct itself can accept.
    let effective_max = match struct_max {
        Some(limit) => {
            let room = limit.checked_sub(fixed_args)?;
            let per_pack = room / pack.multiplicity;
            Some(pack.max.map_or(per_pack, |max| max.min(per_pack)))
        }
        None => pack.max,
    };
    if effective_max.is_some_and(|max| max < pack.min) {
        return None;
    }
    let cap_u64 = cap as u64;
    let mut modes = Vec::new();
    let exact_hi = effective_max.map_or(cap_u64, |max| max.min(cap_u64));
    for count in pack.min..=exact_hi {
        modes.push(PackMode {
            range: PackRange {
                min: count,
                max: Some(count),
                multiplicity: pack.multiplicity,
            },
            repeat: count as usize,
        });
    }
    if effective_max.is_none_or(|max| max > cap_u64) {
        modes.push(PackMode {
            range: PackRange {
                min: pack.min.max(cap_u64 + 1),
                max: effective_max,
                multiplicity: pack.multiplicity,
            },
            repeat: cap + 1,
        });
    }
    // Try `0` first for non-ordinary packs, and non-zero counts first for
    // ordinary packs, so ordinary witnesses are found immediately.
    if !pack.non_ordinary {
        modes.reverse();
    }
    Some(modes)
}

/// True where integers `c_i` exist in each `ranges[i]` such that
/// `fixed + sum(multiplicity_i * c_i)` lies in `target_min..=target_max`.
fn ranges_feasible(
    fixed: u64,
    ranges: &[PackRange],
    (target_min, target_max): (u64, Option<u64>),
) -> bool {
    if target_max.is_some_and(|max| max < target_min) {
        return false;
    }
    let mut base: u128 = u128::from(fixed);
    let mut max_extra: Option<u128> = Some(0);
    let mut active: Vec<(u128, Option<u128>)> = Vec::new();
    for range in ranges {
        if range.max.is_some_and(|max| max < range.min) {
            return false;
        }
        let mult = u128::from(range.multiplicity);
        base = base.saturating_add(mult.saturating_mul(u128::from(range.min)));
        let span = range.max.map(|max| u128::from(max - range.min));
        if span != Some(0) {
            active.push((mult, span));
        }
        max_extra = match (max_extra, span) {
            (Some(acc), Some(span)) => Some(acc.saturating_add(mult.saturating_mul(span))),
            _ => None,
        };
    }
    let target_min = u128::from(target_min);
    let need_lo = target_min.saturating_sub(base);
    let need_hi = match target_max {
        None => None,
        Some(max) => {
            let max = u128::from(max);
            if base > max {
                return false;
            }
            Some(max - base)
        }
    };
    if need_lo == 0 {
        return true;
    }
    if max_extra.is_some_and(|most| most < need_lo) {
        return false;
    }
    let Some(need_hi) = need_hi else {
        return true;
    };
    if active.iter().all(|(mult, _)| *mult == 1) {
        return true;
    }
    let divisor = active.iter().fold(0u128, |acc, &(mult, _)| gcd(acc, mult));
    if divisor == 0 {
        return false;
    }
    let first_multiple = need_lo.div_ceil(divisor).saturating_mul(divisor);
    if first_multiple > need_hi {
        return false;
    }
    if active.len() == 1 {
        return max_extra.is_none_or(|most| first_multiple <= most);
    }
    if need_hi <= crate::INSTANCES as u128 {
        return subset_sum_hits(&active, need_lo as usize, need_hi as usize);
    }
    true
}

/// Greatest common divisor of `a` and `b`.
fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        let rem = a % b;
        a = b;
        b = rem;
    }
    a
}

/// True where a bounded linear combination of `active` (each `(step, span)`)
/// reaches some integer in `lo..=hi`.
fn subset_sum_hits(active: &[(u128, Option<u128>)], lo: usize, hi: usize) -> bool {
    let mut reachable = vec![false; hi + 1];
    reachable[0] = true;
    for &(step, span) in active {
        let Ok(step) = usize::try_from(step) else {
            continue;
        };
        if step == 0 || step > hi {
            continue;
        }
        let max_copies = span
            .and_then(|s| usize::try_from(s).ok())
            .map_or(hi / step, |s| s.min(hi / step));
        // Binary splitting turns a bounded count into O(log max_copies) 0/1 items.
        let mut remaining = max_copies;
        let mut group = 1usize;
        while remaining > 0 {
            let take = group.min(remaining);
            let delta = take * step;
            for sum in (delta..=hi).rev() {
                if reachable[sum - delta] {
                    reachable[sum] = true;
                }
            }
            remaining -= take;
            group = group.saturating_mul(2);
        }
    }
    reachable[lo..=hi].iter().any(|&hit| hit)
}

/// What stands for a generic argument in a struct's fields: a window where
/// the argument is no ordinary value type. The `delta` of either is an
/// ordinary value type (TYPE-16), as that of the argument is.
fn stand_in(found: bool) -> Type {
    let plain = Type::Scalar(Scalar::I64);
    if !found {
        return plain;
    }
    Type::RollingWindow {
        value: Box::new(plain),
        maximum: Constant {
            text: "1".to_string(),
            value: ConstantValue::Int(1),
        },
        minimum: None,
    }
}

/// The struct declared at `id`.
fn structure(program: &Program, (module, declaration): Id) -> Option<&StructType> {
    match program.modules.get(module)?.details.get(declaration)? {
        Detail::Struct(read) => Some(read),
        _ => None,
    }
}

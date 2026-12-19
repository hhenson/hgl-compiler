//! One type pack that a call's function arguments and its tuple both name:
//! `f: const fn(...{Ps}) -> R` and `given: tuple<Ps>` (GEN-17, GEN-10),
//! or that several function arguments name with no tuple.
//! Part of the typing pass ([`super`]).
//!
//! The first source in declared parameter order binds the pack whole, and
//! each later one is held to it (GEN-2, FN-17). A source the call wrote
//! before any of them, a written pack or a result place, comes first.

use hgl_diagnostics::{Category, Location};

use super::arguments::Assigned;
use super::dependent_packs::reflected_bounds;
use super::fit::whole;
use super::inference::tuple_pack_cardinality;
use super::{SourceUse, Typer};
use crate::declared::mentions;
use crate::hir::{Expr, PackKey, TypePackArgument};
use crate::types::{GenericKind, GenericParameter, Type};
use crate::{codes, error};

/// What a call gave one pack, as the parameters and arguments say it.
pub(super) struct SharedPack<'a> {
    /// The generic parameters of the callee.
    pub(super) generics: &'a [GenericParameter],
    /// The type each parameter is written as.
    pub(super) patterns: &'a [&'a Type],
    /// The parameter, written type and given type of each tuple equation.
    pub(super) tuples: Vec<(usize, &'a Type, &'a Type)>,
    /// The arguments, each with its parameter.
    pub(super) assigned: &'a [Assigned],
    /// The reading each argument has so far.
    pub(super) values: &'a [Option<Expr>],
    /// What each function argument reflected, in declared order.
    pub(super) reflections: &'a [TypePackArgument],
    /// The width each other pack of the call settled on.
    pub(super) widths: Vec<(Location, usize)>,
}

/// A function argument whose type reflects the pack.
struct Callback<'a> {
    /// Its parameter.
    slot: usize,
    /// Where its argument is written.
    at: Location,
    /// What it reflected, when it read as a function.
    reflected: Option<&'a TypePackArgument>,
    /// The lengths the pack can have for it, its forwarded pack included.
    range: (u64, Option<u64>),
    /// It forwards a pack that is empty, so what it reflected is all there is.
    zero_tail: bool,
}

impl Callback<'_> {
    /// The types it reflected, when the call settles all of them.
    fn exact(&self) -> Option<&TypePackArgument> {
        self.reflected.filter(|reflected| {
            (reflected.forwarded_from.is_none() || self.zero_tail)
                && reflected.types.iter().all(whole)
        })
    }

    /// What it binds the pack to, names included, when it settles all of it.
    fn bound(&self) -> Option<TypePackArgument> {
        self.exact().map(|reflected| {
            let mut bound = reflected.clone();
            if self.zero_tail {
                bound.forwarded_from = None;
                bound.tuple_sources.clear();
            }
            bound
        })
    }
}

/// What one source says of the pack: the types it settles at a position
/// counted from the start or from the end, and the lengths it admits. A
/// forwarded pack of one width moves the positions after it by that width;
/// one of several widths ends those counted from the start and begins those
/// counted from the end (GEN-10).
struct Shape {
    /// Each type settled at a position from the start, in order.
    front: Vec<(u64, Type)>,
    /// Each type settled at a position from the end, the last at 0, in
    /// order from the end.
    back: Vec<(u64, Type)>,
    range: (u64, Option<u64>),
    open: bool,
}

impl Shape {
    /// A list of types written out, with no forwarded pack.
    fn written(types: &[Type]) -> Shape {
        let count = types.len() as u64;
        Shape {
            front: (0..).zip(types.iter().cloned()).collect(),
            back: (0..).zip(types.iter().rev().cloned()).collect(),
            range: (count, Some(count)),
            open: false,
        }
    }

    /// Every type and the length are settled.
    fn exact(&self) -> bool {
        !self.open && self.front.iter().all(|(_, ty)| whole(ty))
    }

    /// Some length is admitted by both.
    fn lengths_meet(&self, other: &Shape) -> bool {
        let low = self.range.0.max(other.range.0);
        let high = self.range.1.into_iter().chain(other.range.1).min();
        high.is_none_or(|high| low <= high)
    }

    /// Whether the two can be one pack: some length is admitted by both,
    /// and the types both settle at a position, counted from the start or
    /// from the end, are the same (GEN-7, GEN-10, GEN-17). Where the only
    /// length they share is one, a position counted from the start in one
    /// and from the end in the other is the same position. A type not yet
    /// whole is left to its place.
    fn meets(&self, other: &Shape) -> bool {
        let same = |left: &Type, right: &Type| !whole(left) || !whole(right) || left == right;
        if !self.lengths_meet(other) {
            return false;
        }
        let low = self.range.0.max(other.range.0);
        let high = self.range.1.into_iter().chain(other.range.1).min();
        if let Some(length) = high.filter(|high| *high == low) {
            // Only the positions either source settles are compared, never
            // every position of a long pack.
            let positions = |shape: &Shape| {
                let front = shape.front.iter().map(|(position, _)| *position);
                let back = shape
                    .back
                    .iter()
                    .filter_map(|(from_end, _)| length.checked_sub(from_end.checked_add(1)?));
                front.chain(back).collect::<Vec<_>>()
            };
            return positions(self)
                .into_iter()
                .chain(positions(other))
                .all(|position| {
                    match (self.known(position, length), other.known(position, length)) {
                        (Some(left), Some(right)) => same(left, right),
                        _ => true,
                    }
                });
        }
        let agree = |left: &[(u64, Type)], right: &[(u64, Type)]| {
            left.iter()
                .all(|(position, ty)| at(right, *position).is_none_or(|other| same(ty, other)))
        };
        agree(&self.front, &other.front) && agree(&self.back, &other.back)
    }

    /// The type this source settles at `position` of a pack of `length`.
    fn known(&self, position: u64, length: u64) -> Option<&Type> {
        at(&self.front, position).or_else(|| {
            let from_end = length.checked_sub(position.checked_add(1)?)?;
            at(&self.back, from_end)
        })
    }

    /// How the source reads in a message.
    fn describe(&self) -> String {
        let list = |types: &[&Type]| {
            types
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        };
        let prefix = run(&self.front);
        if !self.open {
            return format!("`{}`", list(&prefix));
        }
        let (low, high) = self.range;
        let lengths = match high {
            Some(high) if high < low => {
                return "a forwarded pack whose bounds admit no length".to_string();
            }
            Some(high) if high == low => format!("{low}"),
            Some(high) => format!("{low} to {high}"),
            None => format!("at least {low}"),
        };
        let mut suffix = run(&self.back);
        suffix.reverse();
        let leading = if prefix.is_empty() {
            String::new()
        } else {
            format!(", led by `{}`", list(&prefix))
        };
        let ending = if suffix.is_empty() {
            String::new()
        } else {
            format!(" and ending in `{}`", list(&suffix))
        };
        // A type between forwarded packs, at the index it has from the
        // start. Where the length is not settled, one after a pack of
        // several widths has an index only from the end.
        let from_end = if high == Some(low) {
            &[][..]
        } else {
            &self.back[suffix.len()..]
        };
        // Where the length is settled, a position the end already names is
        // not told twice.
        let covered = match high {
            Some(high) if high == low => low.saturating_sub(suffix.len() as u64),
            _ => u64::MAX,
        };
        let between =
            self.front[prefix.len()..]
                .iter()
                .filter(|(position, _)| *position < covered)
                .map(|(position, ty)| format!(", with `{ty}` at index {position}"))
                .chain(from_end.iter().map(|(from_end, ty)| {
                    format!(", with `{ty}` at index {from_end} from the end")
                }))
                .collect::<String>();
        format!("a forwarded pack of {lengths} types{leading}{between}{ending}")
    }
}

/// The types settled at the very start, or the very end, of a pack.
fn run(settled: &[(u64, Type)]) -> Vec<&Type> {
    settled
        .iter()
        .zip(0..)
        .take_while(|((position, _), index)| position == index)
        .map(|((_, ty), _)| ty)
        .collect()
}

/// The type `settled` gives `position`, when it gives one.
fn at(settled: &[(u64, Type)], position: u64) -> Option<&Type> {
    settled
        .binary_search_by_key(&position, |(settled, _)| *settled)
        .ok()
        .map(|index| &settled[index].1)
}

/// The lengths the sources together admit, leaving out one already
/// reported and one whose lengths meet none the others admit, which has
/// said what it has to elsewhere (GEN-10, GEN-17).
fn settled_range(sources: &[Source], reported: &[Location]) -> (u64, Option<u64>) {
    let mut range = (0, None);
    for source in sources {
        if source.at.is_some_and(|at| reported.contains(&at)) {
            continue;
        }
        let low = range.0.max(source.shape.range.0);
        let high = range.1.into_iter().chain(source.shape.range.1).min();
        if high.is_none_or(|high| low <= high) {
            range = (low, high);
        }
    }
    range
}

/// An argument that says what the pack is, in declared order.
struct Source {
    /// Its parameter; a source written before the arguments has none.
    order: Option<usize>,
    /// Where it is written; none for a source the call wrote earlier.
    at: Option<Location>,
    /// It is the tuple.
    tuple: bool,
    shape: Shape,
}

impl Typer<'_> {
    /// Hold the tuple capture `pack` and every function argument that
    /// reflects the same pack to one another (GEN-2, GEN-17, GEN-10). The
    /// first source in declared order binds the pack and the rest are held
    /// to it, each reported once at its own argument. Gives the pack the
    /// call settles, and whether it has been held to its declared bound.
    pub(super) fn settle_shared_pack(
        &mut self,
        list: &SourceUse,
        shared: &SharedPack<'_>,
        pack: TypePackArgument,
    ) -> (TypePackArgument, bool) {
        let at = shared.generics[pack.parameter].at;
        let (pack, mut held, settled) = self.settle_sources(shared, pack);
        // GEN-10: a function that forwards a pack of its own reflected no
        // count, so the width the call settled is held to the bounds here,
        // the function type's own among them, once. A forwarded tuple whose
        // packs each have one width settles one width too (GEN-10c.2).
        // The width is what every source that was not reported admits
        // together: a tuple of several widths and a function that forwards
        // a pack of its own settle one between them, and a source that
        // disagreed has said so and gives none.
        let width = if pack.forwarded_from.is_none() {
            Some(pack.types.len() as u64)
        } else {
            let range = settled.unwrap_or_else(|| {
                tuple_pack_cardinality(&pack, &self.env.signature.generics, self.env.program)
            });
            match range {
                (low, Some(high)) if low == high => Some(low),
                _ => None,
            }
        };
        if let Some(width) = width {
            let generic = &shared.generics[pack.parameter];
            let callbacks = self.callbacks_of(shared, at, pack.parameter);
            // A function that forwards nothing has held this width to the
            // generic's bound at its own argument already.
            held |= callbacks.iter().any(|callback| {
                callback.reflected.is_some_and(|reflected| {
                    reflected.forwarded_from.is_none() && reflected.types.len() as u64 == width
                })
            });
            for callback in callbacks {
                let Some(reflected) = callback.reflected else {
                    continue;
                };
                if reflected.forwarded_from.is_none() {
                    continue;
                }
                let Some(Type::Function(function)) = shared.patterns.get(callback.slot).copied()
                else {
                    continue;
                };
                let Some(reflects) = &function.named_pack else {
                    continue;
                };
                let bounds = if held {
                    reflects.bounds
                } else {
                    reflected_bounds(reflects, generic)
                };
                held = true;
                self.check_pack_width(list, &generic.name, bounds, width, |_| callback.at);
            }
        }
        (pack, held)
    }

    /// Settle the pack from its sources, and say whether a reflection that
    /// read the pack's width has held it to its declared bound. Also gives
    /// the lengths every source not reported admits together, when there
    /// were sources to read.
    fn settle_sources(
        &mut self,
        shared: &SharedPack<'_>,
        pack: TypePackArgument,
    ) -> (TypePackArgument, bool, Option<(u64, Option<u64>)>) {
        let at = shared.generics[pack.parameter].at;
        let name = shared.generics[pack.parameter].name.clone();
        let callbacks = self.callbacks_of(shared, at, pack.parameter);
        // ERR-9: a function argument that did not read as one reflects
        // nothing, and its own error stands alone.
        if !callbacks
            .iter()
            .any(|callback| callback.reflected.is_some())
        {
            return (pack, false, None);
        }
        // A splice no length can fill takes no place in the tuple (GEN-10).
        let pack = self.without_empty_splices(pack);
        let evidence: Vec<_> = shared
            .tuples
            .iter()
            .filter(|(_, pattern, _)| mentions(pattern, &[at]))
            .collect();
        let tuple = evidence.iter().map(|(slot, ..)| *slot).min();
        let (pack, tuple) = self.first_whole_tuple(shared, &evidence, pack, at, tuple);
        let lead = callbacks.iter().find(|callback| callback.exact().is_some());
        let tuple_first = match (tuple, lead) {
            (Some(tuple), Some(lead)) => tuple < lead.slot,
            _ => true,
        };
        // Functions forwarding a pack settle their own leading types, and a
        // tuple after them is fitted to those types (EXPR-5), whether or not
        // a concrete function follows. A pack the call wrote, or a result
        // place gave, has no tuple to fit.
        let leading: Vec<&TypePackArgument> = match tuple {
            Some(tuple) if tuple_first => callbacks
                .iter()
                .filter(|callback| callback.slot < tuple)
                .filter_map(|callback| callback.reflected)
                .collect(),
            _ => Vec::new(),
        };
        let pack = self.fit_leading(pack, &leading);
        let sources = self.sources_of(shared, &callbacks, &pack, tuple);
        let reported = self.hold_sources(&sources, &name);
        let range = Some(settled_range(&sources, &reported));
        let complete = pack.forwarded_from.is_none() && pack.types.iter().all(whole);
        if complete && tuple_first {
            // The tuple binds the pack; a function that matches gives it
            // its names.
            let equal = callbacks.iter().filter_map(Callback::bound).find(|bound| {
                bound
                    .types
                    .iter()
                    .map(|ty| self.without_empty_splices_in(ty))
                    .eq(pack.types.iter().cloned())
            });
            let bounded = callbacks.iter().filter_map(Callback::exact).any(|exact| {
                exact.forwarded_from.is_none() && exact.types.len() == pack.types.len()
            });
            let bound = equal.map_or(pack, |bound| self.without_nested_splices(bound));
            return (bound, bounded, range);
        }
        // A forwarded tuple that binds the pack stays as it is; the
        // functions after it have been held to it above (GEN-2).
        if tuple_first && pack.forwarded_from.is_some() {
            return (pack, false, range);
        }
        // A function binds the pack, and the tuple is fitted to it,
        // completing what the tuple left open. A forwarded tuple after the
        // function cannot be shown to be those types and is rejected there
        // (GEN-17), unless the sources have said so already.
        let said = sources
            .iter()
            .any(|source| source.tuple && source.at.is_some_and(|at| reported.contains(&at)));
        match lead.and_then(|callback| callback.bound().map(|bound| (callback, bound))) {
            Some(_) if said && pack.forwarded_from.is_some() => (pack, false, range),
            // A function that forwards a pack read no count.
            Some((callback, bound)) => (
                self.without_nested_splices(bound),
                !callback.zero_tail,
                range,
            ),
            None => (pack, false, range),
        }
    }

    /// Hold the function arguments that reflect `parameter`, where no tuple
    /// captures it, to one another: the first in declared order binds the
    /// pack, and each later one is held to it and reported once at its own
    /// argument (GEN-2, GEN-17). Gives the pack the first one binds, when
    /// it settles all of it and none disagrees, with whether that function
    /// read the pack's width (GEN-10). A function that forwards a pack of
    /// its own is then held to the bounds its function type states, as
    /// [`Typer::settle_shared_pack`] holds it.
    pub(super) fn settle_reflections(
        &mut self,
        list: &SourceUse,
        shared: &SharedPack<'_>,
        parameter: usize,
    ) -> Option<(TypePackArgument, bool)> {
        let generic = &shared.generics[parameter];
        let (at, name) = (generic.at, generic.name.clone());
        let callbacks = self.callbacks_of(shared, at, parameter);
        let mut sources = self.callback_sources(&callbacks);
        sources.sort_by_key(|source| source.order);
        if !self.hold_sources(&sources, &name).is_empty() {
            return None;
        }
        let (pack, mut read) = callbacks
            .iter()
            .find_map(|callback| Some((callback.bound()?, !callback.zero_tail)))?;
        // An empty splice in a tuple it takes is no place (GEN-10).
        let pack = self.without_nested_splices(pack);
        // GEN-10: the function that binds the pack held its width to the
        // generic's bound at its own argument; each forwarding one is held
        // to its own function type's.
        for callback in &callbacks {
            if callback
                .reflected
                .is_none_or(|reflected| reflected.forwarded_from.is_none())
                || callback.zero_tail
            {
                continue;
            }
            let Some(Type::Function(function)) = shared.patterns.get(callback.slot).copied() else {
                continue;
            };
            let Some(reflects) = &function.named_pack else {
                continue;
            };
            let bounds = if read {
                reflects.bounds
            } else {
                reflected_bounds(reflects, generic)
            };
            // The generic's bound is held once; a later forwarding
            // function is held to its own alone.
            read = true;
            self.check_pack_count(list, &name, bounds, &vec![callback.at; pack.types.len()]);
        }
        Some((pack, read))
    }

    /// Whether `ty` stands for several types: a pack, not an ordinary parameter.
    fn is_pack_marker(&self, ty: &Type) -> bool {
        matches!(ty, Type::Parameter { at, .. }
            if self.env.signature.generics.iter().any(|generic| generic.at == *at
                && matches!(generic.kind, GenericKind::Pack { .. })))
    }

    /// The types functions settle before their own forwarded packs take the
    /// place of the tuple's at those positions, the first function to settle
    /// a position deciding it. Only the types before the tuple's first
    /// forwarded pack have a position the call knows.
    fn fit_leading(
        &self,
        mut pack: TypePackArgument,
        leading: &[&TypePackArgument],
    ) -> TypePackArgument {
        let known = pack
            .types
            .iter()
            .position(|ty| self.is_pack_marker(ty))
            .unwrap_or(pack.types.len());
        let mut claimed = vec![false; known];
        for reflected in leading {
            for (position, settled) in reflected.types.iter().enumerate().take(known) {
                if !claimed[position] && whole(settled) {
                    pack.types[position] = self.without_empty_splices_in(settled);
                    claimed[position] = true;
                }
            }
        }
        pack
    }

    /// Whether `ty` is a forwarded pack whose bounds allow no type, a
    /// splice of length zero (GEN-10).
    fn is_empty_splice(&self, ty: &Type) -> bool {
        self.is_pack_marker(ty)
            && tuple_pack_cardinality(
                &TypePackArgument::positional(0, vec![ty.clone()]),
                &self.env.signature.generics,
                self.env.program,
            ) == (0, Some(0))
    }

    /// `ty` with the empty splices of its tuples left out: `tuple<...Vs, f64>`
    /// is `tuple<f64>` where `Vs` is bounded to none (GEN-10).
    pub(super) fn without_empty_splices_in(&self, ty: &Type) -> Type {
        match ty {
            Type::Tuple(elements) => Type::Tuple(
                elements
                    .iter()
                    .filter(|element| !self.is_empty_splice(element))
                    .map(|element| self.without_empty_splices_in(element))
                    .collect(),
            ),
            other => other.clone(),
        }
    }

    /// Whether a tuple in `ty` has an empty splice that
    /// [`Self::without_empty_splices_in`] leaves out (GEN-10). A type that
    /// holds a deferred query is not equal to itself, so its rewrite is
    /// told by this and not by comparing it with what it was (#1885).
    pub(super) fn has_empty_splices_in(&self, ty: &Type) -> bool {
        match ty {
            Type::Tuple(elements) => elements
                .iter()
                .any(|element| self.is_empty_splice(element) || self.has_empty_splices_in(element)),
            _ => false,
        }
    }

    /// The pack with the empty splices of the tuples in its types left out,
    /// the types and names it has otherwise kept (GEN-10).
    fn without_nested_splices(&self, mut pack: TypePackArgument) -> TypePackArgument {
        for ty in &mut pack.types {
            *ty = self.without_empty_splices_in(ty);
        }
        pack
    }

    /// The pack without its empty splices, those of the tuples in its types
    /// included. A pack that forwards no other is then a plain one.
    fn without_empty_splices(&self, mut pack: TypePackArgument) -> TypePackArgument {
        for ty in &mut pack.types {
            if matches!(ty, Type::Tuple(_)) {
                *ty = self.without_empty_splices_in(ty);
            }
        }
        let keep: Vec<bool> = pack
            .types
            .iter()
            .map(|ty| !self.is_empty_splice(ty))
            .collect();
        if keep.iter().all(|keep| *keep) {
            return pack;
        }
        let mut index = 0;
        pack.types.retain(|_| {
            index += 1;
            keep[index - 1]
        });
        let mut index = 0;
        let mut position = 0;
        pack.keys.retain_mut(|key| {
            index += 1;
            if !keep.get(index - 1).copied().unwrap_or(true) {
                return false;
            }
            if matches!(key, PackKey::Position(_)) {
                *key = PackKey::Position(position);
            }
            position += 1;
            true
        });
        pack.tuple_sources.retain(|source| {
            pack.types
                .iter()
                .any(|ty| matches!(ty, Type::Parameter { at, .. } if at == source))
        });
        pack.forwarded_from = pack.tuple_sources.first().copied();
        pack
    }

    /// The first tuple the call gives that is whole binds the pack, where
    /// an earlier one still left types open (GEN-2). Gives the pack, and the
    /// parameter of the tuple it came from.
    fn first_whole_tuple(
        &self,
        shared: &SharedPack<'_>,
        evidence: &[&(usize, &Type, &Type)],
        pack: TypePackArgument,
        at: Location,
        tuple: Option<usize>,
    ) -> (TypePackArgument, Option<usize>) {
        if pack.forwarded_from.is_some() || pack.types.iter().all(whole) {
            return (pack, tuple);
        }
        evidence
            .iter()
            .find_map(|(slot, pattern, actual)| {
                let types = pack_of(shared, pattern, actual, at)?;
                // A splice no length can fill takes no place there either.
                let tuple = TypePackArgument::positional(pack.parameter, types);
                Some((self.without_empty_splices(tuple), Some(*slot)))
            })
            .unwrap_or((pack, tuple))
    }

    /// What each argument that names the pack says of it, in declared order.
    fn sources_of(
        &self,
        shared: &SharedPack<'_>,
        callbacks: &[Callback<'_>],
        pack: &TypePackArgument,
        tuple: Option<usize>,
    ) -> Vec<Source> {
        let enclosing = &self.env.signature.generics;
        // Only a pack stands for several types; an ordinary parameter is
        // one. A pack of one width moves the types after it by that width,
        // and one of several ends what is settled from that side.
        let width = |ty: &Type| -> Option<u64> {
            if !self.is_pack_marker(ty) {
                return Some(1);
            }
            let splice = TypePackArgument::positional(0, vec![ty.clone()]);
            match tuple_pack_cardinality(&splice, enclosing, self.env.program) {
                (low, Some(high)) if low == high => Some(low),
                _ => None,
            }
        };
        let settled = |types: &mut dyn Iterator<Item = &Type>| {
            let mut found = Vec::new();
            let mut position = 0u64;
            for ty in types {
                // A position that cannot be counted past is not told; the
                // widths so far already fill a pack of any length.
                if position == u64::MAX {
                    break;
                }
                if !self.is_pack_marker(ty) {
                    found.push((position, ty.clone()));
                }
                let Some(width) = width(ty) else {
                    break;
                };
                let Some(next) = position.checked_add(width) else {
                    break;
                };
                position = next;
            }
            found
        };
        let tuple_at = tuple.and_then(|slot| {
            shared
                .assigned
                .iter()
                .find(|entry| entry.slot == Some(slot))
                .map(|entry| entry.value.at())
        });
        let mut sources = vec![Source {
            order: tuple,
            at: tuple_at,
            tuple: true,
            shape: Shape {
                front: settled(&mut pack.types.iter()),
                back: settled(&mut pack.types.iter().rev()),
                range: tuple_pack_cardinality(pack, enclosing, self.env.program),
                open: pack.types.iter().any(|ty| self.is_pack_marker(ty)),
            },
        }];
        sources.extend(self.callback_sources(callbacks));
        sources.sort_by_key(|source| source.order);
        sources
    }

    /// What each function argument that read as one says of the pack.
    fn callback_sources(&self, callbacks: &[Callback<'_>]) -> Vec<Source> {
        callbacks
            .iter()
            .filter_map(|callback| {
                let reflected = callback.reflected?;
                // An empty splice in a tuple it takes is no place (GEN-10).
                let types: Vec<Type> = reflected
                    .types
                    .iter()
                    .map(|ty| self.without_empty_splices_in(ty))
                    .collect();
                let mut shape = Shape::written(&types);
                shape.range = callback.range;
                // What a forwarded pack follows is settled only from the start.
                if reflected.forwarded_from.is_some() && !callback.zero_tail {
                    shape.back.clear();
                    shape.open = true;
                }
                Some(Source {
                    order: Some(callback.slot),
                    at: Some(callback.at),
                    tuple: false,
                    shape,
                })
            })
            .collect()
    }

    /// Hold each source to the ones before it, reporting a source once, at
    /// its own argument (GEN-7, GEN-10, GEN-17). The tuple is fitted to the
    /// types a function before it settles, which reports there; only the
    /// lengths a forwarded function admits are held here. Gives where it
    /// reported.
    fn hold_sources(&mut self, sources: &[Source], name: &str) -> Vec<Location> {
        let mut reported: Vec<Location> = Vec::new();
        for (index, later) in sources.iter().enumerate() {
            let Some(at) = later.at else {
                continue;
            };
            // A tuple whose types are written out is fitted to the function
            // that binds the pack before it, which reports there.
            let led = later.tuple
                && !later.shape.open
                && sources[..index]
                    .iter()
                    .any(|earlier| !earlier.tuple && earlier.shape.exact());
            for earlier in &sources[..index] {
                // A function completes a tuple that left types open; the
                // fit reports the element that disagrees.
                let completes = earlier.tuple
                    && !earlier.shape.open
                    && !earlier.shape.exact()
                    && later.shape.exact();
                // A tuple after the function that binds the pack is fitted
                // to it, so a function after both is held to that function.
                let fitted = earlier.tuple
                    && !earlier.shape.open
                    && sources[..index].iter().any(|binder| {
                        !binder.tuple && binder.shape.exact() && binder.order < earlier.order
                    });
                // A source already reported is not the cause of another's.
                let blamed = earlier
                    .at
                    .is_some_and(|earlier| reported.contains(&earlier));
                if led || completes || fitted || blamed || reported.contains(&at) {
                    continue;
                }
                let meets = if later.tuple && !earlier.tuple && !later.shape.open {
                    earlier.shape.lengths_meet(&later.shape)
                } else {
                    earlier.shape.meets(&later.shape)
                };
                if meets {
                    continue;
                }
                reported.push(at);
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::TYPE_MISMATCH,
                    at,
                    format!(
                        "this makes the pack `{name}` {}, and an earlier argument makes it {}",
                        later.shape.describe(),
                        earlier.shape.describe()
                    ),
                    "GEN-17",
                ));
            }
        }
        reported
    }

    /// The lengths a sequence of types admits, a forwarded pack counting
    /// as every length its bounds allow (GEN-10).
    fn pack_range(&self, types: &[Type], forwarded: Option<Location>) -> (u64, Option<u64>) {
        let enclosing = &self.env.signature.generics;
        let mut shape = TypePackArgument::positional(0, types.to_vec());
        if let Some(generic) = forwarded.and_then(|at| enclosing.iter().find(|g| g.at == at)) {
            shape.types.push(Type::Parameter {
                name: generic.name.clone(),
                at: generic.at,
            });
        }
        tuple_pack_cardinality(&shape, enclosing, self.env.program)
    }

    /// The function arguments of the call that name the pack, with what
    /// each reflected. Each reflection stays with its argument in declared
    /// order; when they do not pair up, none is trusted.
    fn callbacks_of<'a>(
        &self,
        shared: &SharedPack<'a>,
        at: Location,
        parameter: usize,
    ) -> Vec<Callback<'a>> {
        let named: Vec<(usize, usize)> = shared
            .patterns
            .iter()
            .enumerate()
            .filter(|(_, pattern)| {
                matches!(pattern, Type::Function(function)
                    if function.named_pack.as_ref().is_some_and(|pack| pack.at == at))
            })
            .filter_map(|(slot, _)| {
                let position = shared
                    .assigned
                    .iter()
                    .position(|entry| entry.slot == Some(slot))?;
                Some((slot, position))
            })
            .collect();
        let reflections: Vec<_> = shared
            .reflections
            .iter()
            .filter(|reflection| reflection.parameter == parameter)
            .collect();
        if reflections.len() != named.len() {
            return Vec::new();
        }
        named
            .into_iter()
            .zip(reflections)
            .map(|((slot, position), reflected)| {
                let read = shared.values[position]
                    .as_ref()
                    .is_some_and(|value| matches!(value.ty, Type::Function(_)));
                let admits = shared.values[position]
                    .as_ref()
                    .and_then(|value| match &value.ty {
                        Type::Function(function) => {
                            function.named_pack.as_ref().map(|pack| pack.bounds)
                        }
                        _ => None,
                    });
                let own = admits.unwrap_or((0, None));
                let (range, zero_tail) = match reflected.forwarded_from {
                    None => {
                        let count = reflected.types.len() as u64;
                        ((count, Some(count)), false)
                    }
                    Some(forwarded) => {
                        let (low, high) = self.pack_range(&reflected.types, Some(forwarded));
                        let fixed = reflected.types.len() as u64;
                        let range = (
                            low.max(own.0.saturating_add(fixed)),
                            high.into_iter()
                                .chain(own.1.map(|high| high.saturating_add(fixed)))
                                .min(),
                        );
                        (range, range == (fixed, Some(fixed)))
                    }
                };
                Callback {
                    slot,
                    at: shared.assigned[position].value.at(),
                    reflected: read.then_some(reflected),
                    range,
                    zero_tail: read && zero_tail,
                }
            })
            .collect()
    }
}

/// The types `pattern` leaves for the pack `at` in the tuple `actual`, when
/// the pattern writes the pack once, beside types that do not name it and
/// packs whose width the call settled, and the types it takes are whole
/// (GEN-10).
fn pack_of(
    shared: &SharedPack<'_>,
    pattern: &Type,
    actual: &Type,
    at: Location,
) -> Option<Vec<Type>> {
    let (Type::Tuple(elements), Type::Tuple(types)) = (pattern, actual) else {
        return None;
    };
    let width = |element: &Type| -> Option<usize> {
        match element {
            Type::Parameter { at: named, .. } => {
                let pack = shared.generics.iter().any(|generic| {
                    generic.at == *named && matches!(generic.kind, GenericKind::Pack { .. })
                });
                if pack {
                    shared
                        .widths
                        .iter()
                        .find(|(pack, _)| pack == named)
                        .map(|(_, width)| *width)
                } else {
                    Some(1)
                }
            }
            other => (!mentions(other, &[at])).then_some(1),
        }
    };
    let mut before = 0;
    let mut after = 0;
    let mut found = false;
    for element in elements {
        if matches!(element, Type::Parameter { at: named, .. } if *named == at) {
            if found {
                return None;
            }
            found = true;
        } else if found {
            after += width(element)?;
        } else {
            before += width(element)?;
        }
    }
    if !found || types.len() < before + after {
        return None;
    }
    let taken = types[before..types.len() - after].to_vec();
    taken.iter().all(whole).then_some(taken)
}

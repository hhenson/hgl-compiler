//! One type pack that a call's function arguments and its tuple both name:
//! `f: const fn(...{Ps}) -> R` and `given: tuple<Ps>` (GEN-17, GEN-10).
//! Part of the typing pass ([`super`]).
//!
//! The first source in declared parameter order binds the pack whole, and
//! each later one is held to it (GEN-2, FN-17). A source the call wrote
//! before any of them, a written pack or a result place, comes first.

use hgl_diagnostics::{Category, Location};

use super::Typer;
use super::arguments::Assigned;
use super::fit::whole;
use super::inference::tuple_pack_cardinality;
use crate::declared::mentions;
use crate::hir::{Expr, TypePackArgument};
use crate::types::{GenericParameter, Type};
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
}

/// A function argument whose type reflects the pack.
struct Callback<'a> {
    /// Its parameter.
    slot: usize,
    /// Where its argument is written.
    at: Location,
    /// What it reflected, when it read as a function.
    reflected: Option<&'a TypePackArgument>,
    /// The members its own pack admits, when it forwards one.
    admits: Option<(u64, Option<u64>)>,
}

impl Callback<'_> {
    /// The types it reflected, when the call settles all of them.
    fn exact(&self) -> Option<&TypePackArgument> {
        self.reflected.filter(|reflected| {
            reflected.forwarded_from.is_none() && reflected.types.iter().all(whole)
        })
    }
}

/// What one source says of the pack: the types it settles from the start,
/// and the lengths it admits. A forwarded pack ends the settled types.
struct Shape {
    prefix: Vec<Type>,
    range: (u64, Option<u64>),
    open: bool,
}

impl Shape {
    /// Every type and the length are settled.
    fn exact(&self) -> bool {
        !self.open && self.prefix.iter().all(whole)
    }

    /// Whether the two can be one pack: some length is admitted by both,
    /// and the types both settle at a position are the same (GEN-7,
    /// GEN-10, GEN-17). A type not yet whole is left to its place.
    fn meets(&self, other: &Shape) -> bool {
        let low = self.range.0.max(other.range.0);
        let high = self.range.1.into_iter().chain(other.range.1).min();
        high.is_none_or(|high| low <= high)
            && self
                .prefix
                .iter()
                .zip(&other.prefix)
                .all(|(left, right)| !whole(left) || !whole(right) || left == right)
    }

    /// How the source reads in a message.
    fn describe(&self) -> String {
        let types = self
            .prefix
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        if !self.open {
            return format!("`{types}`");
        }
        let (low, high) = self.range;
        let lengths = match high {
            Some(high) if high == low => format!("{low}"),
            Some(high) => format!("{low} to {high}"),
            None => format!("at least {low}"),
        };
        format!("a forwarded pack of {lengths} types, led by `{types}`")
    }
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
    /// call settles, and whether the reflection has already held it to
    /// its declared bound.
    pub(super) fn settle_shared_pack(
        &mut self,
        shared: &SharedPack<'_>,
        pack: TypePackArgument,
    ) -> (TypePackArgument, bool) {
        let at = shared.generics[pack.parameter].at;
        let name = shared.generics[pack.parameter].name.clone();
        let callbacks = self.callbacks_of(shared, at, pack.parameter);
        // ERR-9: a function argument that did not read as one reflects
        // nothing, and its own error stands alone.
        let Some(first) = callbacks
            .iter()
            .find(|callback| callback.reflected.is_some())
        else {
            return (pack, false);
        };
        let evidence: Vec<_> = shared
            .tuples
            .iter()
            .filter(|(_, pattern, _)| mentions(pattern, &[at]))
            .collect();
        let tuple = evidence.iter().map(|(slot, ..)| *slot).min();
        let pack = self.first_whole_tuple(&evidence, pack, at);
        let tuple_first = tuple.is_none_or(|tuple| tuple < first.slot);
        let sources = self.sources_of(shared, &callbacks, &pack, tuple);
        self.hold_sources(&sources, &name);
        let exact = callbacks.iter().find(|callback| callback.exact().is_some());
        let complete = pack.forwarded_from.is_none() && pack.types.iter().all(whole);
        if !tuple_first {
            // A function first binds the pack, and the tuple is fitted to it.
            return match first.exact() {
                Some(lead) => (lead.clone(), true),
                None => (pack, false),
            };
        }
        if complete {
            let equal = callbacks
                .iter()
                .filter_map(Callback::exact)
                .find(|exact| exact.types == pack.types);
            let bounded = callbacks
                .iter()
                .filter_map(Callback::exact)
                .any(|exact| exact.types.len() == pack.types.len());
            return (equal.cloned().unwrap_or(pack), bounded);
        }
        match exact.and_then(Callback::exact) {
            // What the tuple left open the function completes.
            Some(lead) if pack.forwarded_from.is_none() => (lead.clone(), true),
            _ => (pack, false),
        }
    }

    /// The first tuple the call gives that is whole binds the pack, where
    /// an earlier one still left types open (GEN-2).
    fn first_whole_tuple(
        &self,
        evidence: &[&(usize, &Type, &Type)],
        pack: TypePackArgument,
        at: Location,
    ) -> TypePackArgument {
        if pack.forwarded_from.is_some() || pack.types.iter().all(whole) {
            return pack;
        }
        let bare = |pattern: &Type| {
            matches!(pattern, Type::Tuple(elements) if elements.len() == 1
                && matches!(&elements[0], Type::Parameter { at: element, .. } if *element == at))
        };
        evidence
            .iter()
            .find_map(|(_, pattern, actual)| match actual {
                Type::Tuple(types) if bare(pattern) && types.iter().all(whole) => {
                    Some(TypePackArgument::positional(pack.parameter, types.clone()))
                }
                _ => None,
            })
            .unwrap_or(pack)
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
        let markers = |ty: &Type| {
            matches!(ty, Type::Parameter { at, .. }
            if enclosing.iter().any(|generic| generic.at == *at))
        };
        let settled = pack
            .types
            .iter()
            .position(markers)
            .unwrap_or(pack.types.len());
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
                prefix: pack.types[..settled].to_vec(),
                range: tuple_pack_cardinality(pack, enclosing, self.env.program),
                open: settled != pack.types.len(),
            },
        }];
        for callback in callbacks {
            let Some(reflected) = callback.reflected else {
                continue;
            };
            let range = match reflected.forwarded_from {
                None => (
                    reflected.types.len() as u64,
                    Some(reflected.types.len() as u64),
                ),
                Some(forwarded) => {
                    let (low, high) = self.pack_range(&reflected.types, Some(forwarded));
                    let (own_low, own_high) = callback.admits.unwrap_or((0, None));
                    let fixed = reflected.types.len() as u64;
                    (
                        low.max(own_low.saturating_add(fixed)),
                        high.into_iter()
                            .chain(own_high.map(|high| high.saturating_add(fixed)))
                            .min(),
                    )
                }
            };
            sources.push(Source {
                order: Some(callback.slot),
                at: Some(callback.at),
                tuple: false,
                shape: Shape {
                    prefix: reflected.types.clone(),
                    range,
                    open: reflected.forwarded_from.is_some(),
                },
            });
        }
        sources.sort_by_key(|source| source.order);
        sources
    }

    /// Hold each source to the ones before it, reporting a source once, at
    /// its own argument (GEN-7, GEN-10, GEN-17). The tuple is fitted to the
    /// types of a function before it, which reports there.
    fn hold_sources(&mut self, sources: &[Source], name: &str) {
        let mut reported: Vec<Location> = Vec::new();
        for (index, later) in sources.iter().enumerate() {
            let Some(at) = later.at else {
                continue;
            };
            for earlier in &sources[..index] {
                // The tuple is fitted to the types of a function before it,
                // and a function completes a tuple that left types open;
                // the fit reports the element that disagrees.
                let fitted = later.tuple && !earlier.tuple && earlier.shape.exact()
                    || earlier.tuple
                        && !earlier.shape.open
                        && !earlier.shape.exact()
                        && later.shape.exact();
                // A source already reported is not the cause of another's report.
                let blamed = earlier
                    .at
                    .is_some_and(|earlier| reported.contains(&earlier));
                if fitted || blamed {
                    continue;
                }
                if earlier.shape.meets(&later.shape) || reported.contains(&at) {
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
                Callback {
                    slot,
                    at: shared.assigned[position].value.at(),
                    reflected: read.then_some(reflected),
                    admits,
                }
            })
            .collect()
    }
}

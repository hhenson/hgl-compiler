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
    /// The parameter and written type of each tuple equation.
    pub(super) tuples: Vec<(usize, &'a Type)>,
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
}

impl Callback<'_> {
    /// The types it reflected, when the call settles all of them.
    fn exact(&self) -> Option<&TypePackArgument> {
        self.reflected.filter(|reflected| {
            reflected.forwarded_from.is_none() && reflected.types.iter().all(whole)
        })
    }
}

impl Typer<'_> {
    /// Hold the tuple capture `pack` and every function argument that
    /// reflects the same pack to the first of them in declared order
    /// (GEN-2, GEN-17, GEN-10). Gives the pack the call settles, and
    /// whether the reflection has already held it to its declared bound.
    pub(super) fn settle_shared_pack(
        &mut self,
        shared: &SharedPack<'_>,
        pack: TypePackArgument,
    ) -> (TypePackArgument, bool) {
        let at = shared.generics[pack.parameter].at;
        let name = shared.generics[pack.parameter].name.clone();
        let callbacks = self.callbacks_of(shared, at, pack.parameter);
        let tuple = shared
            .tuples
            .iter()
            .filter(|(_, pattern)| mentions(pattern, &[at]))
            .map(|(slot, _)| *slot)
            .min();
        // ERR-9: a function argument that did not read as one reflects
        // nothing, and its own error stands alone.
        let Some(first) = callbacks
            .iter()
            .find(|callback| callback.reflected.is_some())
        else {
            return (pack, false);
        };
        let tuple_first = tuple.is_none_or(|tuple| tuple < first.slot);
        let complete = pack.forwarded_from.is_none() && pack.types.iter().all(whole);
        let forwarded = pack.forwarded_from.is_some();
        if let Some(lead) = first.exact()
            && (!tuple_first || !complete && !forwarded)
        {
            // The function binds the pack, and what the tuple left open it
            // completes: the argument that disagrees is the one reported.
            let lead = lead.clone();
            for callback in &callbacks {
                self.hold_callback(callback, &lead.types, &name);
            }
            return (lead, true);
        }
        if tuple_first && complete {
            let mut settled = None;
            let mut reflected_bound = false;
            for callback in &callbacks {
                let Some(exact) = callback.exact() else {
                    continue;
                };
                self.hold_callback(callback, &pack.types, &name);
                reflected_bound |= exact.types.len() == pack.types.len();
                if exact.types == pack.types && settled.is_none() {
                    settled = Some(exact.clone());
                }
            }
            self.hold_forwarded_callbacks(shared, &callbacks, tuple, &pack, &name);
            return (settled.unwrap_or(pack), reflected_bound);
        }
        if complete {
            self.hold_forwarded_callbacks(shared, &callbacks, tuple, &pack, &name);
        }
        if forwarded {
            // A forwarded tuple is not known to be these types, but its
            // admitted lengths can rule the function out (GEN-7, GEN-10).
            for callback in &callbacks {
                let Some(exact) = callback.exact() else {
                    continue;
                };
                let range = self.pack_range(&pack.types, None);
                if !within(exact.types.len(), range) {
                    self.length_mismatch(callback.at, range, exact.types.len(), &name, true);
                }
            }
        }
        (pack, false)
    }

    /// A function argument that forwards its own pack, against a pack the
    /// call writes out: the lengths its pack admits must include it.
    fn hold_forwarded_callbacks(
        &mut self,
        shared: &SharedPack<'_>,
        callbacks: &[Callback<'_>],
        tuple: Option<usize>,
        pack: &TypePackArgument,
        name: &str,
    ) {
        for callback in callbacks {
            let Some(reflected) = callback.reflected.filter(|r| r.forwarded_from.is_some()) else {
                continue;
            };
            let range = self.pack_range(&reflected.types, reflected.forwarded_from);
            if within(pack.types.len(), range) {
                continue;
            }
            // The later of the two is the one reported.
            let at = match tuple {
                Some(tuple) if tuple > callback.slot => shared
                    .assigned
                    .iter()
                    .find(|entry| entry.slot == Some(tuple))
                    .map_or(callback.at, |entry| entry.value.at()),
                _ => callback.at,
            };
            self.length_mismatch(at, range, pack.types.len(), name, false);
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

    /// Two sources of one pack that no admitted length can reconcile.
    fn length_mismatch(
        &mut self,
        at: Location,
        range: (u64, Option<u64>),
        other: usize,
        name: &str,
        callback_given: bool,
    ) {
        let admits = match range {
            (low, Some(high)) if low == high => format!("exactly {low}"),
            (low, Some(high)) => format!("{low} to {high}"),
            (low, None) => format!("at least {low}"),
        };
        let message = if callback_given {
            format!("this function takes {other} types, and the pack `{name}` admits {admits}")
        } else {
            format!(
                "this function's pack admits {admits} types, and the tuple given for `{name}` has {other}"
            )
        };
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::TYPE_MISMATCH,
            at,
            message,
            "GEN-10",
        ));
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
                Callback {
                    slot,
                    at: shared.assigned[position].value.at(),
                    reflected: read.then_some(reflected),
                }
            })
            .collect()
    }

    /// The function takes other types than the pack stands for (GEN-17).
    fn hold_callback(&mut self, callback: &Callback<'_>, types: &[Type], name: &str) {
        let Some(exact) = callback.exact() else {
            return;
        };
        if exact.types == types {
            return;
        }
        let list = |types: &[Type]| {
            types
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        };
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::TYPE_MISMATCH,
            callback.at,
            format!(
                "this function takes `{}`, and the pack `{name}` is `{}`",
                list(&exact.types),
                list(types)
            ),
            "GEN-17",
        ));
    }
}

/// Whether `count` is a length of `range`.
fn within(count: usize, (low, high): (u64, Option<u64>)) -> bool {
    let count = count as u64;
    count >= low && high.is_none_or(|high| count <= high)
}

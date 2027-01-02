//! How a call settles its packs: what later callbacks and the place of the
//! result say of them, their defaults, and the entries read once their
//! types are known (GEN-2, GEN-2b, FN-17). Part of [`super`].

use super::{CallPacks, GivenArguments, Learned, Places, Source, known_arguments};
use crate::body::TokenSite;
use crate::declared::mentions;
use crate::hir::{self, Expr};
use crate::types::{Argument, ConstantValue, GenericKind, Type};
use crate::values::fit::{not_null, whole};
use crate::values::held::{publications, trace_input_type, trace_pack_type};
use crate::values::operands::{SourceOperands, takes_its_type};
use crate::values::requirements::Omitted;
use crate::values::shared_packs::{
    Reflections, SharedPack, entries_by_name, in_entry_order, key_name,
};
use crate::values::slots::{Slot, Takes};
use crate::values::unification::{
    has_tuple_equation, infer, settle_tuple_inputs, tuple_pack_bindings,
};
use crate::values::{SourceUse, Typer, quantifiers};
use hgl_diagnostics::Location;
use std::borrow::Cow;
use std::collections::HashSet;

impl<'a> Typer<'a> {
    /// FN-17: a later ordinary argument can supply a callback's
    /// input types. Once they are known the callback can supply its
    /// remaining types before the call takes any defaults (GEN-2).
    pub(super) fn read_late_callbacks(
        &mut self,
        places: &Places,
        given: &mut GivenArguments,
        found: &mut [Option<Argument>],
    ) {
        let generics = places.generics;
        for &position in &given.order {
            let entry = &given.assigned[position];
            let Some(index) = entry.slot else {
                continue;
            };
            let pattern = places.patterns[index];
            if entry.forwarded.is_none()
                && given.values[position].is_none()
                && matches!(pattern, Type::Function(template) if template.named_pack.is_none())
                && generics
                    .iter()
                    .zip(&*found)
                    .any(|(generic, value)| value.is_none() && mentions(pattern, &[generic.at]))
                && self.may_reread()
                && let Some(value) = self.infer_function_argument(
                    &entry.value,
                    pattern,
                    generics,
                    found,
                    position <= given.first_block,
                    &[],
                )
            {
                given.values[position] = Some(value);
            }
        }
    }

    /// A nullable place supplies no final bare success type (GEN-2).
    /// The probe of a value given to a ref result still reports the
    /// endpoint mismatch when the value has no fault of its own.
    pub(super) fn infer_from_result(
        &self,
        name: &TokenSite,
        places: &Places,
        found: &mut [Option<Argument>],
    ) {
        if let Some((result, place)) = places.result_fallback
            && (!matches!(place, Type::Nullable(_))
                || self.modes.designating() == Some(Location::new(self.env.file, name.span)))
        {
            infer(
                result,
                not_null(Some(place)).unwrap_or(place),
                places.generics,
                found,
            );
        }
    }

    /// GEN-2d: what the `requires` binds, and last of all the defaults:
    /// the call, its place and its arguments have not said what these are,
    /// and each is known before any argument is held to its place. A pack
    /// that is settled only later is read again by the caller.
    pub(super) fn settle_defaults(
        &mut self,
        places: &Places,
        given: &GivenArguments,
        settled_packs: &[hir::TypePackArgument],
        (late, pending_values): (&HashSet<Location>, &HashSet<Location>),
        found: &mut [Option<Argument>],
    ) -> Omitted {
        let probed = self.probe_packs(places, given, found);
        let packs = self.read_packs(places, given, (&probed, settled_packs), found);
        let mut late = late.clone();
        // GEN-2d, GEN-7: reserve a binding for a pending argument only
        // when the argument can supply a type.
        if self.modes.graph() && !self.env.signature.generics.is_empty() {
            for (entry, value) in given.assigned.iter().zip(&given.values) {
                if let Some(slot) = entry.slot
                    && !value.as_ref().is_some_and(|value| whole(&value.ty))
                    // ERR-2: a requires equality can supply a tag's context.
                    // With a tuple pack, the instance first infers from the
                    // selected payload alongside the pack (GEN-2b, GEN-10).
                    && (!takes_its_type(&entry.value)
                        || entry.value.ungrouped().result_tag().is_some()
                            && has_tuple_equation(places.patterns[slot], places.generics))
                {
                    let named = places.generics.iter().map(|generic| generic.at);
                    late.extend(named.filter(|at| mentions(places.patterns[slot], &[*at])));
                }
            }
        }
        // GEN-2d: reserve only values an argument can supply once its
        // type settles. An unknown law placeholder carries context.
        let mut defaults = Cow::Borrowed(places.defaults.as_slice());
        for (index, generic) in places.generics.iter().enumerate() {
            if pending_values.contains(&generic.at)
                && defaults
                    .get(index)
                    .and_then(Option::as_ref)
                    .is_some_and(|default| !matches!(default.value, ConstantValue::Unknown))
            {
                defaults.to_mut()[index] = None;
            }
        }
        self.settle_omitted(
            places.declaration,
            places.generics,
            &packs,
            (&defaults, &late),
            found,
        )
    }

    /// Reads what is given to the packs of types, which no other argument
    /// needs before its place, where an `any` may bind from it an unresolved
    /// parameter before arguments are placed or defaults are taken (GEN-2d,
    /// GEN-10b). Each reading is taken back: only its type is used.
    fn probe_packs(
        &mut self,
        places: &Places,
        given: &GivenArguments,
        found: &[Option<Argument>],
    ) -> Vec<Option<Expr>> {
        let mut probed = vec![None; given.assigned.len()];
        let has_open_non_pack = places.generics.iter().zip(found).any(|(generic, found)| {
            !matches!(generic.kind, GenericKind::Pack { .. }) && found.is_none()
        });
        if !has_open_non_pack || !quantifiers::may_bind(self.env.program, places.declaration) {
            return probed;
        }
        for (position, entry) in given.assigned.iter().enumerate() {
            let Some(index) = entry.slot else {
                continue;
            };
            let slot = &places.slots[index];
            if slot.type_pack.is_none()
                || given.values[position].is_some()
                || takes_its_type(&entry.value)
                || !self.may_reread()
            {
                continue;
            }
            let mark = self.mark();
            let value = if matches!(places.patterns[index], Type::Trace { .. }) {
                let slot = Slot {
                    ty: trace_input_type(self.env.program, Type::Hole),
                    ..*slot
                };
                let place = Some((&slot, true));
                self.argument(Some(index), &entry.value, place, Takes::Parameters)
                    .value
            } else if matches!(slot.ty, Type::Endpoint(_)) {
                let place = Type::Endpoint(Box::new(Type::Hole));
                self.read_at_place(places, &entry.value, &place)
            } else {
                let value = self.read_source(&entry.value, None);
                // TST-16: a const function takes a trace's publications.
                if slot.listed {
                    publications(value)
                } else {
                    value
                }
            };
            if self.take_back(mark, false) {
                probed[position] = Some(value);
            }
        }
        probed
    }

    /// The packs whose types the settled callbacks, tuples, or values read so
    /// far give, for a positive `any` to bind from before arguments are placed
    /// or defaults are taken (GEN-10b).
    fn read_packs(
        &self,
        places: &Places,
        given: &GivenArguments,
        (probed, settled_packs): (&[Option<Expr>], &[hir::TypePackArgument]),
        found: &[Option<Argument>],
    ) -> Vec<hir::TypePackArgument> {
        let mut packs = Vec::new();
        let in_generic_graph = self.modes.graph() && !self.env.signature.generics.is_empty();
        for (index, generic) in places.generics.iter().enumerate() {
            if !matches!(generic.kind, GenericKind::Pack { .. }) {
                continue;
            }
            let settled = settled_packs.iter().find(|pack| pack.parameter == index);
            // What a tuple given earlier says of the pack.
            let captured = match &found[index] {
                Some(Argument::Type(Type::Tuple(types))) => Some(types),
                _ => None,
            };
            let slot = (places.slots.iter()).position(|slot| slot.type_pack == Some(index));
            if let Some(slot) = slot {
                if given.computed {
                    continue;
                }
                let values = (given.values.iter().zip(probed))
                    .map(|(kept, probed)| kept.as_ref().or(probed.as_ref()));
                let of_pack: Vec<_> = (given.assigned.iter().zip(values))
                    .filter(|(entry, _)| entry.slot == Some(slot))
                    .collect();
                // GEN-2b: a tuple decides the width with the types.
                let captured = captured.filter(|types| types.len() == of_pack.len());
                // FN-8b: a callback gives the pack the order of its inputs.
                let names = (of_pack.iter())
                    .map(|(entry, _)| entry.pack.as_ref().and_then(|(_, key)| key_name(key)));
                let keys = settled.map_or(&[][..], |pack| pack.keys.as_slice());
                let own = entries_by_name(keys, names);
                let mut pending_entry = false;
                let entries: Vec<_> = (of_pack.into_iter().enumerate())
                    .map(|(position, (entry, value))| {
                        let given_ty = || {
                            value.map(|value| {
                                // TST-5: only the call an `eval` stands for has these.
                                let evaluating =
                                    matches!(places.patterns[slot], Type::Trace { .. });
                                self.pack_entry_type(&places.slots[slot], value, evaluating)
                            })
                        };
                        let key = entry
                            .pack
                            .clone()
                            .map(|(_, key)| key)
                            .or_else(|| settled.and_then(|pack| pack.keys.get(position).cloned()))
                            .unwrap_or(hir::PackKey::Position(position));
                        let settled_ty = settled
                            .and_then(|pack| pack.types.get(own[position]).cloned())
                            .filter(whole);
                        // A list written out takes its size from the tuple.
                        let captured = captured.and_then(|types| types.get(own[position]).cloned());
                        let ty = captured
                            .filter(whole)
                            .or(settled_ty)
                            .or_else(given_ty)
                            .unwrap_or(Type::Hole);
                        if !whole(&ty) && !takes_its_type(&entry.value) {
                            pending_entry = true;
                        }
                        (key, ty)
                    })
                    .collect();
                // GEN-10b.5: an `any` binds from the first match in the pack's
                // order, not in the order the call writes the names.
                let entries = in_entry_order(own, entries);
                let mut pack = hir::TypePackArgument::keyed(index, entries);
                pack.infer_from_arguments = in_generic_graph
                    && places
                        .written_pack
                        .is_none_or(|(written, _)| written != index)
                    && !matches!(places.patterns[slot], Type::Trace { .. })
                    && pending_entry;
                packs.push(pack);
            } else if let Some(settled) = settled {
                if settled.forwarded_from.is_none() || settled.holds_its_source() {
                    packs.push(settled.clone());
                }
            } else if let Some(types) = captured
                && !given.computed
            {
                let entries = (types.iter().enumerate())
                    .map(|(position, ty)| (hir::PackKey::Position(position), ty.clone()))
                    .collect();
                let mut pack = hir::TypePackArgument::keyed(index, entries);
                pack.infer_from_arguments =
                    in_generic_graph && pack.types.iter().any(|ty| !whole(ty));
                packs.push(pack);
            }
        }
        packs
    }

    /// The type that `value`, given to the pack declared at `slot`, adds to
    /// it: what an endpoint carries, what a trace of an `eval` publishes, and
    /// otherwise the type it is inferred from (FN-8, TST-5).
    pub(in crate::values) fn pack_entry_type(
        &self,
        slot: &Slot,
        value: &Expr,
        evaluating: bool,
    ) -> Type {
        if matches!(slot.ty, Type::Endpoint(_)) {
            match &value.ty {
                Type::Endpoint(payload) => payload.as_ref().clone(),
                _ => Type::Unknown,
            }
        } else if evaluating {
            trace_pack_type(&value.ty).cloned().unwrap_or(Type::Unknown)
        } else {
            self.inferred_from(slot.listed, value, Takes::Parameters)
        }
    }

    /// Reads the callbacks whose parameters are a pack of the callable's,
    /// and takes from each function given what its type says (GEN-17).
    pub(super) fn read_callback_packs(
        &mut self,
        (name, list): (&TokenSite, &SourceUse),
        places: &Places,
        given: &mut GivenArguments,
        learned: &mut Learned<'_>,
    ) -> CallPacks {
        let generics = places.generics;
        let mut packs = CallPacks::default();
        if let Some(callable) = places.callable
            && (given.dependent_pack.is_some()
                || callable.2.parameters.iter().any(|parameter| {
                    matches!(&parameter.ty, Type::Function(template) if template.named_pack.is_some())
                }))
        {
            // GEN-2d, GEN-17: the reflected pack may change the binding.
            // Keep the defaults for reading the callback private to this trial.
            let mut trial = learned.found.clone();
            let defaulted = self
                .settle_defaults(
                    places,
                    given,
                    &[],
                    (&learned.late, &learned.pending_values),
                    &mut trial,
                )
                .defaults();
            let unresolved = Argument::Type(Type::Hole);
            let map = known_arguments(generics, &trial, Some(&unresolved));
            let (bound, rejected, deferred) = self.read_dependent_call(
                (name, list),
                (callable, given.dependent_pack),
                places,
                (&map, &defaulted),
                (&mut given.assigned, &mut given.values),
            );
            given.rejected_dependent |= rejected;
            packs.bound = bound;
            // FN-8b, ERR-9: the call reports the input it leaves out, and not
            // the count or the types that follow. A spread can still give it
            // until the instance expands its entries.
            if !rejected
                && !given.computed
                && (self.env.inputs.pack_inputs.is_some() || list.spreads().next().is_none())
                && self.leaves_out_fixed_input(
                    (name, list),
                    callable,
                    &given.assigned,
                    &given.values,
                )
            {
                given.rejected_dependent = true;
                packs.bound.clear();
            }
            (packs.deferred_parts, packs.owned_faults) = deferred;
        }
        for (entry, value) in given.assigned.iter().zip(&given.values) {
            if let (Some(index), Some(value)) = (entry.slot, value)
                && matches!(value.kind, hir::ExprKind::StaticCallable(_))
            {
                infer(
                    places.patterns[index],
                    &value.ty,
                    generics,
                    &mut learned.found,
                );
            }
        }
        learned.record(Source::Argument);
        packs
    }

    /// The packs the call's tuples capture and its callbacks reflect, each
    /// settled between its sources (GEN-2, GEN-17), with whether its bounds
    /// were reported. `packs` keeps those that values are still to supply.
    pub(super) fn settle_call_packs(
        &mut self,
        list: &SourceUse,
        places: &Places,
        given: &GivenArguments,
        learned: &mut Learned,
        packs: &mut CallPacks,
        takes: Takes,
    ) -> Vec<(hir::TypePackArgument, bool)> {
        let generics = places.generics;
        // GEN-3: later tuple evidence can determine a partition that an
        // earlier argument could not yet split. Reuse settled input types;
        // do not reread literals or change GEN-2 argument precedence.
        // GEN-12: an earlier whole tuple may still decide the width
        // and types. Replay its equations in the instance, in order.
        let deferred: Vec<_> = generics
            .iter()
            .filter_map(|generic| {
                (matches!(generic.kind, GenericKind::Pack { .. })
                    && learned.late.contains(&generic.at)
                    && !given.reads_at_source(generic.at))
                .then_some(generic.at)
            })
            .collect();
        let tuple_inputs = learned
            .evidence
            .iter()
            .filter(|(pattern, _)| !mentions(pattern, &deferred))
            .map(|(pattern, actual)| (pattern, actual))
            .collect::<Vec<_>>();
        // GEN-2, GEN-12: so may an earlier argument that settles late decide a
        // type that such a tuple names beside its pack.
        let held: Vec<_> = (0..generics.len())
            .filter(|&index| {
                let at = generics[index].at;
                matches!(generics[index].kind, GenericKind::Type)
                    && learned.found[index].is_none()
                    && learned.late.contains(&at)
                    && !given.reads_at_source(at)
            })
            .collect();
        settle_tuple_inputs(&tuple_inputs, generics, &mut learned.found);
        for index in held {
            learned.found[index] = None;
        }
        // By field, as `tuple_inputs` still borrows the evidence.
        learned.sources.record(&learned.found, Source::Tuples);
        // GEN-1c restricts fields to a bare T. GEN-2b.6 allows
        // function arguments to widen through a settled tuple.
        if takes == Takes::Parameters && !tuple_inputs.is_empty() {
            // A type first decided by a tuple split also came from an
            // argument. Leave written and expected bindings fixed.
            let mut by_input = learned.by_argument.clone();
            for (index, by_input) in by_input.iter_mut().enumerate() {
                *by_input |= learned.sources.is(index, Source::Tuples);
            }
            super::widen_inputs(
                &tuple_inputs,
                generics,
                &by_input,
                &mut learned.found,
                &|a, b| self.widens(a, b),
            );
        }
        let captures =
            tuple_pack_bindings(generics, &mut learned.found, &self.env.signature.generics);
        let captures_width: Vec<(Location, usize)> = captures
            .iter()
            .filter(|pack| pack.forwarded_from.is_none())
            .map(|pack| (generics[pack.parameter].at, pack.types.len()))
            .collect();
        let shared = SharedPack {
            generics,
            patterns: &places.patterns,
            tuples: learned
                .evidence_slots
                .iter()
                .zip(&learned.evidence)
                .map(|(slot, (pattern, actual))| (*slot, pattern, actual))
                .collect(),
            assigned: &given.assigned,
            values: &given.values,
            reflections: &packs.bound,
            widths: captures_width,
            placed: &learned.placed,
        };
        // GEN-17: a pack no tuple captures is bound by the first function
        // argument that reflects it, and the others are held to it.
        let mut uncaptured: Vec<usize> = packs
            .bound
            .iter()
            .filter(|pack| pack.reflected.is_some())
            .map(|pack| pack.parameter)
            .filter(|parameter| captures.iter().all(|pack| pack.parameter != *parameter))
            .collect();
        uncaptured.sort_unstable();
        uncaptured.dedup();
        let mut shared_packs: Vec<_> = captures
            .into_iter()
            .map(|pack| self.settle_shared_pack(list, &shared, pack))
            .collect();
        let mut open = Vec::new();
        for &parameter in &uncaptured {
            match self.settle_reflections(list, &shared, parameter, places.slots, given.computed) {
                Reflections::Bound(pack, held) => shared_packs.push((pack, held)),
                Reflections::Open(prefixes) => {
                    open.extend(prefixes);
                    if places
                        .slots
                        .iter()
                        .any(|slot| slot.type_pack == Some(parameter))
                    {
                        packs.from_values.push(parameter);
                    }
                }
            }
        }
        drop(shared);
        // GEN-17: only accepted prefixes can give the values a place.
        packs
            .bound
            .retain(|pack| !uncaptured.contains(&pack.parameter));
        packs.bound.extend(open);
        shared_packs
    }
}

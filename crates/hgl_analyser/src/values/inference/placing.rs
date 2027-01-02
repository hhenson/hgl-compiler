//! Where a call's arguments stand: the packs that stay open, each
//! argument's place and type, and what waits for a caller's pack (GEN-2b,
//! GEN-13, FN-17). Part of [`super`].

use super::{
    ArgumentPlace, CallPacks, GivenArguments, Learned, PlacedArguments, Places, Placing, Source,
    awaited, contains_contextual_leaf, field_needs_argument_place, known_arguments,
    late_callback_types, needs_argument_place, pack_bounds, reads_by_place, resized_list, unfound,
};
use crate::body::TokenSite;
use crate::declared::{mentions, names_parameter, with_open_deltas};
use crate::hir::{self, Expr, ExprKind};
use crate::program::{DeclarationKind, Role};
use crate::substitution::Specialization;
use crate::types::{
    Argument, FunctionParameter, FunctionType, GenericKind, GenericParameter, Type,
};
use crate::values::dependent_packs::PackTypes;
use crate::values::fit::{display_sized_type, not_null, placed, whole};
use crate::values::held::{input_marks_omission, publications, settled_input_type, takes_ticks};
use crate::values::operands::{SourceOperands, takes_its_type, written_null};
use crate::values::shared_packs::{PartialGiven, entries_at_slot, forwards_caller_pack, key_name};
use crate::values::slots::{Assigned, Slot, Takes, takes_any_size};
use crate::values::unification::{has_tuple_equation, tuple_pack_bindings};
use crate::values::{SourceUse, Typer};
use crate::{codes, error};
use hgl_diagnostics::{Category, Location};
use std::collections::HashSet;

/// FN-17c: distinguish a null result from a missing context inside
/// another expression in the callback, such as a tuple entry. `at` is where
/// that was reported, so it is no tail that a `return` cuts off (CTRL-5).
fn null_result_at(value: &Expr, at: Location) -> bool {
    /// Whether a null at `at`, written or of a missing `else`, is what
    /// `value` gives on one of its paths (CTRL-10).
    fn gives_null_at(value: &Expr, at: Location) -> bool {
        match &value.kind {
            ExprKind::Literal(hir::Value::Null) => value.at == at,
            ExprKind::Block {
                value: Some(tail), ..
            } => gives_null_at(tail, at),
            ExprKind::If {
                then, otherwise, ..
            } => {
                gives_null_at(then, at)
                    || match otherwise {
                        Some(otherwise) => gives_null_at(otherwise, at),
                        None => value.at == at,
                    }
            }
            _ => false,
        }
    }
    let ExprKind::StaticCallable(callee) = &value.kind else {
        return false;
    };
    let hir::Callee::Anonymous(function) = callee.as_ref() else {
        return false;
    };
    let mut found = false;
    hir::walk_statement_nodes(&function.body.statements, &mut |node| {
        if let hir::Node::Statement(hir::Stmt::Return {
            value: Some(value), ..
        }) = node
        {
            found |= gives_null_at(value, at);
        }
    });
    found
}

/// FN-8b, EXPR-2: the entry of `pack` that each of the arguments `assigned`
/// names, whatever its position. `None` for one given by position, or to
/// another pack. Empty where no entry of the pack has a name.
fn named_entries(
    pack: &hir::TypePackArgument,
    slots: &[Slot],
    assigned: &[Assigned],
) -> Vec<Option<usize>> {
    if pack.keys.iter().all(|key| key_name(key).is_none()) {
        return Vec::new();
    }
    let name = |argument: usize| {
        let (_, key) = assigned[argument].pack.as_ref()?;
        key_name(key)
    };
    let mut found = vec![None; assigned.len()];
    for (slot, _) in (slots.iter().enumerate())
        .filter(|(_, declared)| declared.type_pack == Some(pack.parameter))
    {
        let taken = (assigned.iter()).map(|given| given.slot.filter(|_| !given.omitted));
        for (argument, entry) in entries_at_slot(&pack.keys, slot, taken, name) {
            found[argument] = name(argument).map(|_| entry);
        }
    }
    found
}

impl<'a> Typer<'a> {
    /// GEN-2b: settles the packs whose tuples leave part of them open, as
    /// far as the call can. Gives those still open.
    pub(super) fn settle_open_packs(
        &mut self,
        name: &TokenSite,
        places: &Places,
        given: &GivenArguments,
        learned: &mut Learned,
        packs: &mut CallPacks,
        takes: Takes,
    ) -> Vec<Location> {
        let partial = PartialGiven {
            at: Location::new(self.env.file, name.span),
            generics: places.generics,
            slots: places.slots,
            patterns: &places.patterns,
            assigned: &given.assigned,
            values: &given.values,
            named: places.written_pack.map(|(parameter, _)| parameter),
            takes,
            evidence: &learned.evidence,
            evidence_slots: &learned.evidence_slots,
            found: &learned.found,
        };
        let (open_packs, undecided) = self.settle_partial_packs(
            &partial,
            &mut packs.bound,
            &mut learned.late,
            &mut learned.pending,
        );
        for index in undecided {
            learned.found[index] = None;
        }
        // Nothing is bound here. What is open again has no source.
        learned.record(Source::Argument);
        open_packs
    }

    /// Each argument now takes its place with the resolved parameters.
    pub(super) fn place_arguments(
        &mut self,
        places: &Places,
        given: &mut GivenArguments,
        learned: &Learned,
        (type_packs, open_packs): (&[hir::TypePackArgument], Vec<Location>),
        own: &[Location],
        takes: Takes,
    ) -> PlacedArguments {
        let generics = places.generics;
        let unresolved = Argument::Type(Type::Hole);
        let unfound = unfound(generics, &learned.found);
        let awaited = awaited(places, given, &unfound);
        // GEN-8, EXPR-9: where the arguments have said all that the result
        // names, as the `i64` of `in_list([]) == 1` names nothing, the
        // call's place has no more to say of these places, and none reads
        // the call again (#729).
        let settled =
            places.settled || (places.awaited).is_some_and(|result| !mentions(result, &unfound));
        let generic_body = self.modes.graph() && !self.env.signature.generics.is_empty();
        let callback_types = if generic_body && !learned.late.is_empty() {
            late_callback_types(places, given, &unfound, &awaited, &learned.late)
        } else {
            Vec::new()
        };
        let forwards = |types: &[Type]| {
            #[cfg(test)]
            super::PACK_INSPECTIONS.set(super::PACK_INSPECTIONS.get() + types.len());
            forwards_caller_pack(types, &self.env.signature.generics)
        };
        let placing = Placing {
            written_forwards: places
                .written_pack
                .is_some_and(|(_, types)| forwards(types)),
            bound_forwards: type_packs
                .iter()
                .map(|pack| forwards(&pack.types))
                .collect(),
            bound_entries: type_packs
                .iter()
                .map(|pack| {
                    // GEN-17a: the first callback names the inputs for all.
                    let naming = type_packs
                        .iter()
                        .find(|first| first.parameter == pack.parameter)
                        .unwrap_or(pack);
                    named_entries(naming, places.slots, &given.assigned)
                })
                .collect(),
            places,
            settled,
            assigned: &given.assigned,
            learned,
            own,
            type_packs,
            pack_types: PackTypes::new(generics, type_packs),
            map: known_arguments(generics, &learned.found, Some(&unresolved)),
            unfound,
            awaited,
            open_packs,
            generic_body,
            callback_types,
            takes,
        };
        let mut placed = PlacedArguments {
            arguments: Vec::with_capacity(given.assigned.len()),
            checked: places
                .callable
                .map_or_else(Default::default, |(module, declaration, _)| {
                    crate::values::arguments::CheckedArguments::new(
                        self.env.program,
                        module,
                        declaration,
                    )
                }),
            contextual: Vec::new(),
            missing_pack_context: Vec::new(),
        };
        let mut kept = 0;
        let mut missing_results = HashSet::new();
        for (position, assigned) in given.assigned.iter().enumerate() {
            let contextual = placed.contextual.len();
            let value = given.values[position].take();
            let argument = match (assigned.slot, value) {
                _ if assigned.omitted => None,
                (Some(index), value) => {
                    // EXPR-9, ERR-9: read_without_place already discarded
                    // readings to repeat. Keep a literal that reported a
                    // fault even when its place has since been resolved.
                    let read = (value, given.unfitted[position]);
                    let reported = self.results.diagnostics.len();
                    let argument =
                        self.place_argument(&placing, (position, index), read, &mut placed);
                    // FN-17c, ERR-9: two null-only callbacks that share
                    // one unresolved result expose the same missing type.
                    if let Type::Function(template) = places.patterns[index]
                        && let Some(Type::Parameter { at, .. }) = not_null(template.result.as_ref())
                        && placing.unfound.contains(at)
                        && let [fault] = &self.results.diagnostics.as_slice()[reported..]
                        && fault.code.as_str() == codes::NULL_CONTEXT
                        && let Some(argument) = &argument
                        && null_result_at(&argument.value, fault.primary)
                        && !missing_results.insert(*at)
                    {
                        self.results.drop_diagnostics(reported);
                    }
                    argument
                }
                (None, Some(value)) => Some(hir::Argument {
                    parameter: None,
                    pack: None,
                    value,
                }),
                (None, None) => Some(self.argument(None, &assigned.value, None, takes)),
            };
            if argument.is_some() {
                placed.checked.push(Some(&assigned.value));
                // Contextual replay indexes the arguments that survive omission.
                for source in &mut placed.contextual[contextual..] {
                    source.position = kept;
                }
                kept += 1;
            }
            placed.arguments.push(argument);
        }
        // CTRL-10: the block can be in an argument that is not kept.
        let ordered = given.first_block != given.assigned.len();
        for source in &mut placed.contextual {
            source.ordered |= ordered;
        }
        placed
    }

    /// The argument at `position`, in its place `index`: `value`, where a
    /// reading of it was kept, or what it is read as there.
    fn place_argument(
        &mut self,
        placing: &Placing,
        (position, index): (usize, usize),
        (value, unfitted): (Option<Expr>, bool),
        placed: &mut PlacedArguments,
    ) -> Option<hir::Argument> {
        let places = placing.places;
        let Assigned {
            pack,
            value: node,
            forwarded,
            ..
        } = &placing.assigned[position];
        let pattern = places.patterns[index];
        let traced = matches!(pattern, Type::Trace { .. });
        let reflected_trace = matches!(pattern, Type::Trace { cell, .. }
            if cell.any_part(&|ty| matches!(ty, Type::PackMember { .. }), &|_| false));
        let written_type = self.written_pack_type(placing, position, index);
        let declared = &places.slots[index];
        let may_omit = placing.takes == Takes::Parameters
            && forwarded.is_none()
            && !declared.constant
            && declared.pack.is_none()
            && !declared.required
            && written_null(node);
        let ty = self.placed_type(
            placing,
            (position, pattern),
            (written_type.as_ref(), declared.type_pack),
            reflected_trace,
            may_omit,
        )?;
        // GEN-2b: a pack the call writes decides its inputs before any
        // argument is read, as a type it writes does.
        let written_here = places
            .written_pack
            .is_some_and(|(written, _)| declared.type_pack == Some(written));
        // FN-17: a callback's declared inputs supply leading pack types.
        // Keep their unsized list admission in value and const parameters.
        let any_size = declared.any_size
            || (written_here || declared.listed || declared.constant)
                && written_type.as_ref().is_some_and(takes_any_size);
        let slot = Slot {
            ty,
            any_size,
            ..*declared
        };
        let depends_on_instance = self.depends_on_instance(placing, position, pattern, &slot);
        let depends_on_pack = self.depends_on_pack(placing, position, pattern, traced);
        // TST-5: a captured or reflected eval input stays a trace while
        // its cells' type is settled.
        let placeless = placing.settled
            && !matches!(slot.ty, Type::Endpoint(_) | Type::Function(_))
            && !(reflected_trace || traced && pack.is_some())
            && !depends_on_instance
            && placing.read_without_context(
                node,
                pattern,
                &slot,
                written_type.is_some(),
                depends_on_pack,
            );
        let reported = self.results.diagnostics.len();
        let facts = (depends_on_instance || depends_on_pack).then(|| self.argument_facts());
        let place = ArgumentPlace {
            defer_callback: depends_on_instance && matches!(slot.ty, Type::Function(_)),
            position,
            index,
            slot,
            traced,
            pack_typed: written_type.is_some(),
            placeless,
            provisional: facts.is_some()
                && placing.generic_body
                && super::contextual_result(self.env.program, node),
        };
        let mut argument =
            self.read_in_place(placing, &place, (value, unfitted), &mut placed.contextual);
        let slot = &place.slot;
        if self.results.diagnostics.len() == reported {
            self.report_resized_list(placing, pattern, slot, &argument.value);
        }
        if placing.settled && forwarded.is_none() {
            let decided = (
                &placing.pack_types,
                placing.map.as_slice(),
                placing.unfound.as_slice(),
            );
            let open = (places.generics, placing.open_packs.as_slice());
            let from = (reported, placeless);
            self.report_open_argument(node, (pattern, slot), decided, open, from);
        }
        // GEN-8: a place not known yet can still decide what the result names.
        let decided = places.settled
            || places.awaited.is_some_and(|result| {
                !placing
                    .unfound
                    .iter()
                    .any(|at| mentions(pattern, &[*at]) && mentions(result, &[*at]))
            });
        if decided
            && !depends_on_instance
            && !mentions(pattern, &placing.awaited)
            && !placing
                .learned
                .pending
                .iter()
                .any(|at| mentions(pattern, &[*at]))
        {
            self.report_open_function(node, (pattern, &placing.unfound), &argument.value);
        }
        argument.pack = pack.as_ref().map(|(_, key)| key.clone());
        if let Some(parameter) = slot.type_pack
            && !whole(&argument.value.ty)
            && takes_its_type(node)
        {
            placed.missing_pack_context.push(parameter);
        }
        if self.results.diagnostics.len() == reported {
            let read = (position, &argument.value);
            // GEN-2, EXPR-5: one that has a type already says what it is,
            // and the place that an earlier argument settles can change it.
            let offers = (facts.is_some() && reads_by_place(self.env.program, node))
                .then(|| {
                    self.inferred_from(slot.listed, &argument.value, placing.takes)
                        .clone()
                })
                .filter(whole);
            placed.contextual.extend(self.keep_contextual(
                node,
                (pattern, places.generics),
                read,
                (facts, offers),
            ));
        }
        Some(argument)
    }

    /// GEN-2b, condition 3: reports `value`, a list of a fixed size, in the
    /// place `slot` that an earlier argument decided as a list of none.
    fn report_resized_list(
        &mut self,
        placing: &Placing,
        pattern: &Type,
        slot: &Slot,
        value: &Expr,
    ) {
        let learned = placing.learned;
        if !resized_list(
            pattern,
            &value.ty,
            placing.places.generics,
            &learned.by_argument,
            &learned.found,
        ) {
            return;
        }
        let (actual, decided) = (display_sized_type(&value.ty), display_sized_type(&slot.ty));
        self.results.diagnostics.emit(
            error(
                Category::Type,
                codes::TYPE_MISMATCH,
                value.at,
                format!(
                    "this is `{actual}`, and the parameter `{}` is `{decided}`",
                    slot.name
                ),
                "GEN-2b",
            )
            .with_note(
                "an earlier argument decided this type, and it takes no list of another size",
            ),
        );
    }

    /// The type that a type pack, written by the call or settled, gives the
    /// argument at `position`, whose place is `index`. `None` where the
    /// place is no such pack's or nothing gives it one.
    fn written_pack_type(&self, placing: &Placing, position: usize, index: usize) -> Option<Type> {
        let places = placing.places;
        let generic = places.slots[index].type_pack?;
        let pack = &placing.assigned[position].pack;
        // GEN-29a (proposed), condition 2, and GEN-32: where the
        // types expand a pack of the caller's, the argument has the
        // type at its place among them: `Us[1]` for the second
        // under `...Us{2}`. One whose place a pack of unknown
        // length may move is not known; the count is held at the
        // call (`pack.cardinality`).
        let program = self.env.program;
        let at_place = |named: Option<usize>, types: &[Type], forwards: bool| {
            let position = named.or(pack.as_ref().map(|(position, _)| *position))?;
            if forwards {
                Some(
                    i64::try_from(position)
                        .ok()
                        .and_then(|position| {
                            crate::values::pack_lengths::tuple_element(program, types, position)
                        })
                        .unwrap_or(Type::Hole),
                )
            } else {
                types.get(position).cloned()
            }
        };
        // GEN-2, GEN-17: the first callback to fix an input
        // supplies its type. A later one may fix more inputs.
        places
            .written_pack
            .filter(|(written, _)| *written == generic)
            .and_then(|(_, types)| at_place(None, types, placing.written_forwards))
            .or_else(|| {
                placing
                    .type_packs
                    .iter()
                    .zip(&placing.bound_forwards)
                    .zip(&placing.bound_entries)
                    .filter(|((bound, _), _)| bound.parameter == generic)
                    .find_map(|((bound, &forwards), entries)| {
                        let named = entries.get(position).copied().flatten();
                        at_place(named, &bound.types, forwards)
                    })
            })
    }

    /// The type of the place written `pattern` that the argument at
    /// `position` takes: what was found put in, and the type its pack gives
    /// it, `written`, where it has one. `None` if a written null omits it.
    fn placed_type(
        &mut self,
        placing: &Placing,
        (position, pattern): (usize, &Type),
        (written, type_pack): (Option<&Type>, Option<usize>),
        reflected_trace: bool,
        may_omit: bool,
    ) -> Option<Type> {
        let Assigned {
            pack, value: node, ..
        } = &placing.assigned[position];
        let program = self.env.program;
        let mut resolved_type = |ty| {
            let ty = placing
                .pack_types
                .project(ty, &placing.map)
                .unwrap_or_else(|missing| {
                    self.pack_member_fault(node.at(), &missing);
                    Type::Unknown
                });
            placed(self.env.program.resolve_instance_type(ty), placing.own)
        };
        let (ty, form_trace) = match (written, pattern) {
            (Some(ty), Type::Endpoint(_)) => (Type::Endpoint(Box::new(ty.clone())), false),
            (None, Type::Endpoint(_)) if type_pack.is_some() => {
                (Type::Endpoint(Box::new(Type::Hole)), false)
            }
            (Some(ty), Type::Trace { .. }) => (ty.clone(), true),
            (Some(ty), _) => (ty.clone(), false),
            // TST-5 and GEN-17: form the publication type after a generic
            // input, a pack input or a reflected member type is substituted.
            // Keep open non-pack types unformed so inference can read cells.
            (None, Type::Trace { cell, .. }) if reflected_trace || names_parameter(cell) => {
                let resolved = resolved_type(cell);
                if reflected_trace || pack.is_some() || whole(&resolved) {
                    (resolved, true)
                } else {
                    (
                        Type::Trace {
                            cell: Box::new(resolved),
                            style: None,
                        },
                        false,
                    )
                }
            }
            (None, _) => (resolved_type(pattern), false),
        };
        // GEN-2b, TYPE-16: a plain value gives a delta pattern, at any
        // depth, no type argument, since several types can publish the same
        // value. The call then reports the parameter it leaves open.
        let ty = with_open_deltas(ty);
        // UNIT-8, TYPE-9, TST-5: substitute the parameter type first to
        // distinguish ordinary null from omission. A reflected window's
        // trace cell then has only the arrival type (GEN-17b).
        if may_omit && whole(&ty) && input_marks_omission(program, &ty) {
            return None;
        }
        let ty = settled_input_type(program, ty, form_trace);
        // ERR-2, GEN-10: retain the selected payload even if a
        // missing pack prevents projecting the complete result.
        if placing.generic_body
            && matches!(ty, Type::Unknown | Type::Hole)
            && let Type::Result { value, error } = pattern
            && has_tuple_equation(pattern, placing.places.generics)
        {
            Some(Type::Result {
                value: Box::new(resolved_type(value)),
                error: Box::new(resolved_type(error)),
            })
        } else {
            Some(ty)
        }
    }

    /// EXPR-9, ERR-2 and FN-17: a contextual expression or
    /// anonymous callback may need the slot another argument
    /// can settle in the graph instance (GEN-2).
    fn depends_on_instance(
        &self,
        placing: &Placing,
        position: usize,
        pattern: &Type,
        slot: &Slot,
    ) -> bool {
        let assigned = &placing.assigned[position];
        let node = &assigned.value;
        if assigned.forwarded.is_some() || matches!(pattern, Type::Trace { .. }) || whole(&slot.ty)
        {
            return false;
        }
        // FN-17d: the instance can supply an input even when the
        // callback itself must then supply the result (GEN-2).
        if matches!(slot.ty, Type::Function(_)) && mentions(pattern, &placing.callback_types) {
            return true;
        }
        let program = self.env.program;
        // FN-8, GEN-10: a tuple can be pending as a whole or have
        // unfinished members. Values are collected after this pass.
        // They can supply a pack to a sibling parameter, but cannot
        // give another entry in the same value pack its type (GEN-8).
        let in_packs = placing.generic_body
            && placing
                .places
                .generics
                .iter()
                .any(|generic| matches!(generic.kind, GenericKind::Pack { .. }));
        let late = &placing.learned.late;
        !late.is_empty()
            && {
                let mut missing = placing
                    .unfound
                    .iter()
                    .filter(|at| mentions(pattern, &[**at]))
                    .peekable();
                let needs_place = in_packs && contains_contextual_leaf(program, node)
                    || placing.generic_body
                        && reads_by_place(program, node)
                        && placing.instance_supplies(position, pattern)
                    || match placing.takes {
                        Takes::Parameters => {
                            needs_argument_place(node)
                                || matches!(slot.ty, Type::Function(_))
                                    && node.ungrouped().lambda()
                        }
                        Takes::Fields => field_needs_argument_place(node),
                    };
                // FN-17d, EXPR-9: the place of an ordinary argument can
                // come from a callback result as well as a direct input.
                needs_place && missing.peek().is_some()
                    && missing.all(|at| late.contains(at) || placing.callback_types.contains(at))
            }
            // TYPE-7, TYPE-14, GEN-10b: a leaf can take its place
            // from a pack or a witness in it. An empty collection
            // still needs its EXPR-9 report if no input can help.
            // Only a generic graph has an instance to replay it (GEN-7).
            || in_packs && {
                let leaf = node.ungrouped();
                // FN-17d: the settled pack also selects a generic function
                // or an operator given by its name.
                let callback = match &slot.ty {
                    Type::Function(template) => {
                        leaf.lambda()
                            || template.named_pack.is_none()
                                && (leaf.is_name() || leaf.reference())
                    }
                    _ => false,
                };
                takes_its_type(&leaf)
                    || (contains_contextual_leaf(program, &leaf) || callback)
                        && placing.supplies_context(program, pattern, slot.type_pack)
            }
    }

    /// Whether the argument at `position` waits for a pack that the call
    /// leaves pending, in a generic graph.
    pub(super) fn depends_on_pack(
        &self,
        placing: &Placing,
        position: usize,
        pattern: &Type,
        traced: bool,
    ) -> bool {
        let assigned = &placing.assigned[position];
        placing.generic_body
            && placing
                .learned
                .pending
                .iter()
                .any(|at| mentions(pattern, &[*at]))
            // GEN-2b, item 4: a field of a pack still to settle is read
            // again with it, or reports what it lacks where nothing
            // decides the pack.
            && (placing.takes == Takes::Fields
                && contains_contextual_leaf(self.env.program, &assigned.value)
                // EXPR-5, EXPR-9: so is any argument of such a pack that has no
                // whole type yet, whose place left its parts unjudged.
                || assigned.forwarded.is_none()
                    && !traced
                    && !matches!(pattern, Type::Function(_)))
    }

    /// Reads an argument in `place`, or fits the reading of it that was
    /// kept, `value`, to it. An `unfitted` one stays as it was read.
    fn read_in_place(
        &mut self,
        placing: &Placing,
        place: &ArgumentPlace,
        (value, unfitted): (Option<Expr>, bool),
        contextual: &mut Vec<hir::ContextualArgument>,
    ) -> hir::Argument {
        let ArgumentPlace {
            defer_callback,
            position,
            index,
            ref slot,
            traced,
            pack_typed,
            placeless,
            provisional,
        } = *place;
        let (places, takes) = (placing.places, placing.takes);
        let Assigned {
            value: node,
            forwarded,
            ..
        } = &placing.assigned[position];
        let given = |value| hir::Argument {
            parameter: Some(index),
            pack: None,
            value,
        };
        match value {
            Some(value) if forwarded.is_some() => {
                given(self.fit_argument(value, slot, traced, takes))
            }
            None if places.defer_endpoint_child && matches!(slot.ty, Type::Endpoint(_)) => {
                let value = self.read_at_place(places, node, &slot.ty);
                given(self.fit_argument(value, slot, traced, takes))
            }
            // GEN-7a D1, FN-17d: only a generic function or operator
            // needs the template to select its target. Check other
            // arguments now, including one that is no function.
            None if defer_callback
                && self.awaits_callback_template(node, &slot.ty, places.patterns[index]) =>
            {
                given(Expr::unsettled(ExprKind::Unread, Type::Hole, node.at()))
            }
            None if placeless => {
                let value = self.read_source(node, None);
                // TST-16: a const function takes the publications
                // of a trace even when the slot supplies no type.
                let value = if slot.listed {
                    publications(value)
                } else {
                    value
                };
                given(self.check_value_argument(value, slot, takes))
            }
            Some(value)
                if unfitted
                    || matches!(slot.ty, Type::Function(_))
                        && matches!(
                            value.kind,
                            hir::ExprKind::StaticCallable(_) | hir::ExprKind::Unread
                        ) =>
            {
                given(value)
            }
            // TST-5: read before its place was known to be a `signal`, and
            // so no trace written out, which is read there again.
            Some(value) if traced && takes_ticks(&slot.ty) => {
                if !matches!(value.ty, Type::Unknown | Type::Hole) {
                    self.bound_ticks(node.at(), slot.name);
                }
                given(Expr {
                    kind: hir::ExprKind::Unread,
                    ty: Type::Unknown,
                    ..value
                })
            }
            value @ Some(_) if mentions(places.patterns[index], &placing.learned.reopened) => {
                let place = (position, index);
                self.reopened_field(place, (node, value), (slot, takes), contextual)
            }
            Some(value) => given(self.fit_prepared_argument(value, slot, traced, takes)),
            None if traced && !pack_typed && slot.type_pack.is_some() => {
                self.infer_trace_pack_argument(index, node, slot)
            }
            None if mentions(places.patterns[index], &placing.learned.reopened) => {
                self.reopened_field((position, index), (node, None), (slot, takes), contextual)
            }
            None if provisional => given(self.read_in_part(node, slot, takes)),
            None => self.argument(Some(index), node, Some((slot, traced)), takes),
        }
    }

    /// Neither the reference nor its receiving template supplies every generic.
    pub(in crate::values) fn unresolved_reference(
        &mut self,
        node: &SourceUse,
        name: &TokenSite,
        missing: Option<&str>,
    ) {
        let name = name.text.as_ref();
        let message = match missing {
            Some(generic) => {
                format!("the function type leaves generic `{generic}` unresolved in `{name}`")
            }
            None => {
                format!("the function type does not determine every generic argument of `{name}`")
            }
        };
        self.results.diagnostics.emit(
            error(
                Category::Type,
                codes::GENERIC_UNRESOLVED,
                node.at(),
                message,
                "FN-17",
            )
            .with_note("supply the template's missing generic arguments explicitly"),
        );
    }

    /// FN-17a: both the declaration check and the final reading
    /// select the same operator or function before binding a prefix.
    pub(in crate::values) fn named_callback(
        &self,
        node: &SourceUse,
        value: bool,
    ) -> Option<(usize, usize)> {
        let (module, declarations) = self.named_declarations(node)?;
        let kind = |index: usize| self.env.program.modules[module].declarations[index].kind;
        let find = |role| {
            declarations
                .iter()
                .copied()
                .find(|&index| kind(index).role() == Some(role))
        };
        let index = declarations
            .iter()
            .copied()
            .find(|&index| kind(index) == DeclarationKind::Operator)
            .or_else(|| {
                if value {
                    find(Role::Value).or_else(|| find(Role::Temporal))
                } else {
                    find(Role::Temporal).or_else(|| find(Role::Value))
                }
            })?;
        Some((module, index))
    }

    /// GEN-10c: check both the written pack and the widths captured
    /// from tuples, even when no value pack consumes them. A written
    /// binding wins for the final comparison of the two signatures (GEN-8).
    pub(in crate::values) fn reference_packs(
        &mut self,
        at: Location,
        generics: &[GenericParameter],
        found: &mut [Option<Argument>],
        written: Option<&hir::TypePackArgument>,
    ) -> Option<Vec<hir::TypePackArgument>> {
        let captured = tuple_pack_bindings(generics, found, &self.env.signature.generics);
        let mut packs: Vec<hir::TypePackArgument> = Vec::new();
        for pack in written.cloned().into_iter().chain(captured) {
            if !self.check_tuple_pack(at, &generics[pack.parameter], &pack) {
                return None;
            }
            if !packs.iter().any(|p| p.parameter == pack.parameter) {
                packs.push(pack);
            }
        }
        Some(packs)
    }

    /// FN-8, GEN-10d: a captured tuple fixes both the number and
    /// the individual types of its pack's arguments. Expand only
    /// the template used for comparison, keeping the declaration
    /// intact for reflection and replay.
    pub(super) fn callback_inputs(
        &mut self,
        at: Location,
        actual: &mut FunctionType,
        generics: &[GenericParameter],
        packs: &[hir::TypePackArgument],
    ) -> bool {
        // Take the original inputs so each can contribute zero or
        // more positions to the same function type.
        for mut input in std::mem::take(&mut actual.parameters) {
            if let FunctionParameter::Declared(parameter) = &mut input
                && parameter.pack.is_some()
            {
                parameter.pack_bounds = pack_bounds(parameter, generics, None);
                if let Some(index) = parameter.type_pack(generics)
                    && let Some(pack) = packs
                        .iter()
                        .find(|pack| pack.parameter == index && pack.forwarded_from.is_none())
                {
                    let count = pack.types.len() as u64;
                    let (min, max) = parameter.pack_bounds;
                    if count < min || max.is_some_and(|max| count > max) {
                        self.check_pack_count_at(at, &parameter.name, parameter.pack_bounds, count);
                        return false;
                    }
                    let declared = generics[index].at;
                    actual.parameters.extend(pack.types.iter().map(|ty| {
                        FunctionParameter::Fixed {
                            name: None,
                            ty: crate::declared::expand_pattern(&parameter.ty, declared, ty),
                        }
                    }));
                    continue;
                }
            }
            actual.parameters.push(input);
        }
        true
    }
}

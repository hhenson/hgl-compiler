//! What a graph settles of a call and of a construction once the types of their
//! arguments are known (FN-3): the arguments that waited, the generic parameters
//! they decide, the requirements, and the report of what is still open.

use super::*;
use crate::values::Fact;
use crate::values::fit::{field_value_type, not_null, nullable};
use crate::values::inference::{
    counted, infer_complete, known_arguments, revisit_tuple_inputs, widen_inputs, widenable,
};
use crate::values::lifting::{
    branch_is_open, contextual_tail_use, fill_type, settle_type, waiting_entry,
};
use crate::values::operands::{generic_default, has_ordered_block, ungrouped};
use crate::values::shared_packs::{
    bind_packs, entry_types, settled_packs, spreads_two_packs, supplies_pack, waiting_for_part,
    without_packs,
};
use crate::values::typer::Mark;

/// GEN-13: sources of value arguments that must be checked once
/// their parameter types settle, in a graph instance or a request (GEN-8).
pub(in crate::values) struct DependentValues {
    pub(in crate::values) callee: Box<str>,
    pub(in crate::values) supplied: Vec<(usize, SourceUse)>,
}

impl DependentValues {
    /// GEN-13: a provisional constant reserves a written slot, but its value
    /// cannot be copied by an equality or default yet.
    fn reserve(&self, found: &mut [Option<Argument>]) {
        for (index, _) in &self.supplied {
            if let Some(Argument::Constant(constant)) = &mut found[*index] {
                constant.value = ConstantValue::Unevaluated;
            }
        }
    }
}

/// CTRL-10: whether a field's `value` takes its type from tails, which
/// `Typer::replay_widened_tails` can read again in the settled field.
pub(super) fn has_tails(value: &Expr) -> bool {
    matches!(value.kind, ExprKind::Block { .. } | ExprKind::If { .. })
}

impl<'a> Typer<'a> {
    /// GEN-2b: [`Typer::check_inferred_values`] of a call that has settled
    /// as `resolved`, where nothing is reported of it since `before`.
    fn check_settled_values(
        &mut self,
        before: usize,
        at: Location,
        signature: &Signature,
        (listed, arguments): (bool, &[hir::Argument]),
        resolved: &[Argument],
    ) {
        if self.results.diagnostics.len() != before {
            return;
        }
        let inputs =
            self.pattern_inputs((listed, arguments), |slot| &signature.parameters[slot].ty);
        let found: Vec<_> = resolved.iter().cloned().map(Some).collect();
        self.check_inferred_values(at, &signature.generics, None, &inputs, &found);
    }

    /// GEN-2 and GEN-12: settled argument types can complete a named
    /// call that the source pass could not infer. Keep arguments already
    /// decided by the source and apply the usual checks when all are known.
    /// A construction settles the fields it kept, and a collection its entries.
    pub(in crate::values) fn settle_function_call(&mut self, call: &mut Expr) -> bool {
        if let (ExprKind::Pairs(entries), Type::Dict { key, value }) = (&mut call.kind, &call.ty) {
            return self.replay_entries(entries, &key.without_key_parts(), value);
        }
        if let ExprKind::Sequence(entries) = &mut call.kind {
            let place = match &call.ty {
                Type::List { element, .. } => (**element).clone(),
                // TYPE-25.7: the set keeps its key, entries are values.
                Type::Set(element) => element.without_key_parts(),
                _ => return false,
            };
            let mut changed = false;
            for entry in entries.iter_mut().filter(|entry| waiting_entry(entry)) {
                changed |= self.replay_entry(entry, &place, "an element");
            }
            return changed;
        }
        if matches!(call.kind, ExprKind::Construct { .. }) {
            return self.settle_fields(call);
        }
        let ExprKind::Call {
            callee:
                Callee::Function {
                    module,
                    declaration,
                    generics,
                    type_packs,
                    defaulted,
                    requirements,
                    defer_pack_members,
                    contextual,
                    ..
                },
            arguments,
            ..
        } = &mut call.kind
        else {
            return false;
        };
        let owner = &self.env.program.modules[*module];
        let Detail::Callable(signature) = &owner.details[*declaration] else {
            return false;
        };
        if signature.generics.len() != generics.len() {
            return false;
        }
        // FN-17: a capture can follow any callback. Restore written
        // positions before replay. Recording rebuilds the captures.
        arguments.retain(|argument| written_input(signature, argument));
        let listed = owner.declarations[*declaration].kind.role() == Some(Role::Value);
        let place = |slot: usize| Some(&signature.parameters.get(slot)?.ty);
        let place = (place, signature.generics.as_slice());
        if !self.settle_offers(contextual, arguments, place, (listed, Takes::Parameters)) {
            return false;
        }
        let mut found = Vec::new();
        // GEN-10: each pack has one entry, including an empty pack.
        // A missing entry can still be supplied by a late tuple.
        let pack_count = signature
            .generics
            .iter()
            .filter(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
            .count();
        let tuple_fed: Vec<_> = signature
            .generics
            .iter()
            .enumerate()
            .map(|(index, generic)| {
                matches!(generic.kind, GenericKind::Pack { .. })
                    && tuple_supplies(self.env.program, signature, arguments, contextual, index)
            })
            .collect();
        // EXPR-9, GEN-10b: even already typed values can supply the
        // pack after a contextual argument had to wait for its type.
        let pending = pack_count > 0
            && (!contextual.is_empty()
                || type_packs.len() < pack_count
                || type_packs.iter().any(|pack| pack.infer_from_arguments)
                // GEN-13: an ordinary input can release an equality
                // or default even when every pack is already known.
                || signature.generics.iter().zip(generics.iter()).any(|(parameter, argument)| {
                    matches!(parameter.kind, GenericKind::Value(_))
                        && matches!(argument, Argument::Type(Type::Unknown | Type::Hole))
                }));
        for (index, (parameter, argument)) in
            signature.generics.iter().zip(generics.iter()).enumerate()
        {
            if matches!(parameter.kind, GenericKind::Pack { .. }) {
                // GEN-10: an absent capture has no known width. An
                // existing pack's types are separate from its placeholder.
                if type_packs.iter().any(|pack| pack.parameter == index) {
                    found.push(Some(argument.clone()));
                } else if tuple_fed[index] {
                    found.push(None);
                } else {
                    return false;
                }
            } else if matches!(argument, Argument::Type(Type::Unknown | Type::Hole)) {
                // GEN-10b, GEN-13: an equality can bind a value after a
                // pack or an ordinary input gives its source a type.
                if parameter.kind != GenericKind::Type && !pending {
                    return false;
                }
                found.push(None);
            } else {
                found.push(Some(argument.clone()));
            }
        }
        let undecided = undecided_parameters(signature, &found, type_packs);
        let Some(supplied) = supplied_inputs(signature, arguments, contextual) else {
            return false;
        };
        let declared = &owner.declarations[*declaration];
        // GEN-13: recover values that depend on an undecided type or pack.
        let dependent: Vec<_> = (0..signature.generics.len())
            .filter(|&index| {
                found[index].is_some()
                    && callable_value_patterns(self.env.program, signature, index)
                        .iter()
                        .any(|ty| mentions(ty, &undecided))
            })
            .collect();
        let values = if dependent.is_empty() {
            None
        } else {
            let Some(values) =
                self.dependent_values(call.at, (*module, *declaration), signature, &dependent)
            else {
                return false;
            };
            // GEN-2d, GEN-3c.3: recover every omission afresh.
            // An equality may have copied a provisional literal even
            // when its destination has no default.
            for index in dependent {
                if !values.supplied.iter().any(|(slot, _)| *slot == index) {
                    found[index] = None;
                }
            }
            Some(values)
        };
        let mut packs = type_packs.clone();
        let Some(unsupplied) = self.settle_inputs(
            signature,
            &supplied,
            listed,
            &mut found,
            &mut packs,
            (arguments, contextual, &tuple_fed),
        ) else {
            return false;
        };
        if self.report_inferred_pack_branches(
            signature,
            (arguments, contextual),
            type_packs,
            &found,
        ) {
            call.kind = ExprKind::Unread;
            return true;
        }
        if !unsupplied.is_empty() {
            for &index in &unsupplied {
                found[index] = None;
            }
            self.report_open_packs(
                call.at,
                (*module, *declaration),
                signature,
                (arguments, contextual),
                (&found, &packs),
            );
            call.kind = ExprKind::Unread;
            return true;
        }
        self.infer_settled_callbacks(signature, &supplied, &mut found, &packs);
        if pending || values.is_some() {
            let before = self.results.diagnostics.len();
            // GEN-10: only new captures, and those whose width was
            // provisional, still need their bounds checked.
            for (position, pack) in packs.iter_mut().enumerate() {
                if (position >= type_packs.len()
                    || type_packs[position].infer_from_arguments && tuple_fed[pack.parameter])
                    && !self.check_new_tuple_pack(call.at, signature, arguments, pack)
                {
                    call.kind = ExprKind::Unread;
                    return true;
                }
            }
            packs.sort_by_key(|pack| pack.parameter);
            // GEN-2d: a default left open before may be bound now.
            defaulted.retain(|&index| found[index].is_some());
            let taken = self.complete_function_bindings(
                call.at,
                (*module, *declaration),
                signature,
                (arguments, &packs),
                &mut found,
                values,
            );
            defaulted.extend(taken);
            if self.results.diagnostics.len() != before {
                call.kind = ExprKind::Unread;
                return true;
            }
        }
        if found.iter().any(Option::is_none) {
            if pending {
                self.report_open_packs(
                    call.at,
                    (*module, *declaration),
                    signature,
                    (arguments, contextual),
                    (&found, &packs),
                );
                call.kind = ExprKind::Unread;
                return true;
            }
            return false;
        }
        let Some(sources) = contextual
            .iter()
            .map(|argument| Some((argument, self.contextual_source(argument.at)?)))
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        let Some(resolved) = found.into_iter().collect::<Option<Vec<_>>>() else {
            return false;
        };

        let own: Vec<_> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .collect();
        let map: Vec<_> = own.iter().copied().zip(&resolved).collect();
        let before = self.results.diagnostics.len();
        self.check_generic_positions(
            (&declared.name, listed),
            call.at,
            signature,
            (resolved.iter().map(Some), &packs),
        );
        if self.results.diagnostics.len() != before {
            call.kind = ExprKind::Unread;
            call.ty = Type::Unknown;
            return true;
        }
        if !sources.is_empty() {
            self.index_instance_locals();
        }
        let pack_types = PackTypes::new(&signature.generics, &packs);
        let pattern = |slot: usize| Some(&signature.parameters.get(slot)?.ty);
        let undecided = (undecided.as_slice(), signature.generics.as_slice());
        let deciding = deciding_arguments(pattern, undecided, (arguments, contextual));
        let mut sources = sources.into_iter().peekable();
        let entries = entry_types(signature, &packs, arguments);
        for (position, argument) in arguments.iter_mut().enumerate() {
            let slot = argument.parameter.expect("the call binds each argument");
            let parameter = &signature.parameters[slot];
            // EXPR-2, FN-8: consume each contextual source in written
            // order, including entries of a heterogeneous value pack.
            let source = sources.next_if(|(source, _)| source.position == position);
            let ty = if let Some(index) = type_pack(parameter, &signature.generics) {
                // GEN-2, GEN-10: fit a shared value against the tuple's
                // settled element, just as for an ordinary parameter.
                if source.is_none() && !(pending && tuple_fed[index]) {
                    continue;
                }
                let Some(ty) = entries[position] else {
                    continue;
                };
                ty.clone()
            } else {
                placed(
                    pack_types
                        .project(&parameter.ty, &map)
                        .unwrap_or(Type::Unknown),
                    &own,
                )
            };
            // TYPE-10, GEN-2b: a written or expected unsized list,
            // including a written pack entry, accepts the actual size.
            let any_size = takes_any_size(&parameter.ty)
                || takes_any_size(&ty) && !mentions(&parameter.ty, undecided.0);
            if let Some((source, node)) = source {
                if !self.may_reread() {
                    continue;
                }
                // EXPR-9, ERR-2 and FN-17: use the normal argument reader
                // with its completed place, in written order (EXPR-2).
                let slot = Slot {
                    name: &parameter.name,
                    configuration: parameter.configuration,
                    constant: parameter.constant,
                    ty,
                    required: false,
                    pack: parameter.pack,
                    pack_bounds: parameter.pack_bounds,
                    written_out: None,
                    type_pack: None,
                    listed,
                    omits_null: false,
                    any_size,
                };
                let given = (signature.generics.as_slice(), deciding[position].as_slice());
                let pattern = bind_settled_packs(&parameter.ty, given, &packs);
                let place = (&pattern, &slot);
                let own = (source, &node);
                if type_pack(parameter, &signature.generics).is_some() {
                    self.replay_argument(argument, own, &slot, Takes::Parameters);
                } else if self.report_own_fields(own, &pattern, given) {
                    argument.value.kind = ExprKind::Unread;
                    argument.value.ty = slot.ty;
                } else if !self.report_own_constructor(
                    argument,
                    own,
                    place,
                    given,
                    Takes::Parameters,
                ) {
                    self.replay_argument(argument, own, &slot, Takes::Parameters);
                }
                continue;
            }
            // FN-17, GEN-7: the source held this function to what it knew
            // of the template. The types settled here can still differ.
            if let (Type::Function(template), Type::Function(actual)) = (&ty, &argument.value.ty)
                && mentions(&parameter.ty, undecided.0)
                && !self.fits_template(template, actual)
            {
                self.template_mismatch(argument.value.at, template, actual);
                argument.value.kind = ExprKind::Unread;
                argument.value.ty = ty;
                continue;
            }
            if !matches!(ty, Type::Function(_))
                && !(any_size && self.fixed_list_input(&ty, listed, &argument.value))
                && !self.lifted_window(&ty, listed, &argument.value, Takes::Parameters)
                && !self.lifted_atomic(&ty, listed, &argument.value, Takes::Parameters)
                && argument.value.ty != ty
            {
                let place = format!("the parameter `{}`", parameter.name);
                // GEN-1c: a later argument can have widened this one's type.
                self.check_widened_parts(&argument.value, &ty);
                argument.value = self.fit_parts(argument.value.clone(), &ty, &place);
            }
        }
        self.check_settled_values(before, call.at, signature, (listed, arguments), &resolved);
        let callee = (*module, *declaration);
        self.instance_parts(
            (call.at, &declared.name),
            callee,
            (&own, &resolved, &packs),
            arguments,
        );
        self.call_timeout((call.at, callee), arguments, &resolved);
        // GEN-10: the same quantified check applies when a graph
        // completes the pack types that source typing could not see.
        if self.results.diagnostics.len() == before {
            self.settled_requirements(
                call.at,
                callee,
                (&resolved, &packs),
                (arguments, defaulted),
                (requirements, defer_pack_members),
            );
        }
        call.ty = bind_result(signature.result.as_ref(), &map).map_or(Type::Unknown, |result| {
            placed(
                self.env.program.resolve_instance_type(
                    pack_types.project(result, &map).unwrap_or(Type::Unknown),
                ),
                &own,
            )
        });
        self.report_type_struct_repeats(&call.ty);
        *generics = resolved;
        *type_packs = packs;
        contextual.clear();
        if self.results.diagnostics.len() != before {
            let ty = std::mem::replace(&mut call.ty, Type::Unknown);
            call.ty = rejected_call_of(&mut call.kind, ty);
        }
        self.finished_call(
            &mut call.kind,
            false,
            crate::values::arguments::CheckedArguments::Settled,
        );
        true
    }

    /// CTRL-10, CTRL-13, EXPR-9: each value that supplies a pack entry
    /// must have a type on its own. A trial read's recovery type cannot
    /// supply context that hides a disagreement between its branches.
    fn report_inferred_pack_branches(
        &mut self,
        signature: &Signature,
        (arguments, contextual): (&[hir::Argument], &[hir::ContextualArgument]),
        provisional: &[hir::TypePackArgument],
        found: &[Option<Argument>],
    ) -> bool {
        let before = self.results.diagnostics.len();
        let rule = self.conditional_rule();
        for source in contextual {
            let Some(index) = arguments[source.position]
                .parameter
                .and_then(|slot| type_pack(&signature.parameters[slot], &signature.generics))
            else {
                continue;
            };
            // Settlement keeps the pack placeholder when values supply
            // its entries. A complete tuple supplies a tuple binding.
            if !matches!(
                found[index],
                Some(Argument::Type(Type::Unknown | Type::Hole))
            ) || !provisional
                .iter()
                .any(|pack| pack.parameter == index && pack.infer_from_arguments)
            {
                continue;
            }
            let Some(node) = self.contextual_source(source.at) else {
                continue;
            };
            // CTRL-10: blocks pass through the type of their tail.
            // Read the whole argument so names in the block stay in scope.
            let mut tail = node.ungrouped();
            while let Some(value) = tail.tail().filter(|_| tail.block()) {
                tail = value.ungrouped();
            }
            if !tail.conditional() {
                continue;
            }
            self.index_instance_locals();
            let previous = self.replay_facts(source);
            self.report_without_context(&node, before, |report| {
                report.code.as_str() == codes::TYPE_MISMATCH && report.rule == Some(rule)
            });
            self.flow.replace_facts(previous);
        }
        self.results.diagnostics.len() != before
    }

    /// GEN-2, FN-17: in parameter order, let each callback decide its
    /// result after the ordinary inputs and before applying defaults.
    fn infer_settled_callbacks(
        &mut self,
        signature: &Signature,
        supplied: &[Supplied<'_>],
        found: &mut [Option<Argument>],
        packs: &[hir::TypePackArgument],
    ) {
        if found.iter().all(Option::is_some) {
            return;
        }
        let pack_types = PackTypes::new(&signature.generics, packs);
        // FN-17d, GEN-12: a later result can supply an earlier input.
        // Each further pass must have fewer undecided parameters.
        let missing = |values: &[Option<Argument>]| values.iter().filter(|v| v.is_none()).count();
        let mut open = missing(found);
        while open > 0 {
            for &(slot, _, replay) in supplied {
                let Some(source) = replay else {
                    continue;
                };
                let pattern = &signature.parameters[slot].ty;
                if !matches!(pattern, Type::Function(_)) {
                    continue;
                }
                if signature
                    .generics
                    .iter()
                    .zip(&*found)
                    .any(|(generic, value)| value.is_none() && mentions(pattern, &[generic.at]))
                    && let Some(node) = self.contextual_source(source.at)
                    && self.may_reread()
                {
                    self.index_instance_locals();
                    let previous = self.replay_facts(source);
                    // GEN-10: the scalar table holds only a placeholder
                    // for each pack. Expand settled sequences before the
                    // callback trial, keeping its result pattern for inference.
                    let projected = (!packs.is_empty()).then(|| {
                        let map = known_arguments(&signature.generics, found, None);
                        pack_types.project_known(pattern, &map, &[]).0
                    });
                    self.infer_function_argument(
                        &node,
                        projected.as_ref().unwrap_or(pattern),
                        &signature.generics,
                        found,
                        false,
                        &[],
                    );
                    self.flow.replace_facts(previous);
                }
            }
            let remaining = missing(found);
            if remaining >= open {
                break;
            }
            open = remaining;
        }
    }

    /// GEN-3, GEN-16, GEN-18: judge a graph call with all input types
    /// and callback laws known, and keep the answers for this instance.
    pub(in crate::values) fn settled_requirements(
        &mut self,
        at: Location,
        callee: (usize, usize),
        (resolved, packs): (&[Argument], &[hir::TypePackArgument]),
        (arguments, defaulted): (&[hir::Argument], &[usize]),
        (requirements, deferred): (&mut Vec<hir::Answer>, &mut bool),
    ) {
        // GEN-17b.5: a member written in the signature must exist
        // before checking requirements, even if only an ordinary input
        // waited for the instance and the call wrote the entire pack.
        if !packs.is_empty() {
            let owner = &self.env.program.modules[callee.0];
            let Detail::Callable(signature) = &owner.details[callee.1] else {
                return;
            };
            let map: Vec<_> = signature
                .generics
                .iter()
                .map(|g| g.at)
                .zip(resolved)
                .collect();
            let types = PackTypes::new(&signature.generics, packs);
            if let Some(missing) =
                types.written_member_fault(self.env.program, owner, callee.1, &map)
            {
                self.pack_member_fault(at, &missing);
                return;
            }
        }
        let before = self.results.diagnostics.len();
        let laws = self.function_laws(callee, arguments);
        *deferred = !self.with_defaulted(callee, defaulted, |typer| {
            if packs.is_empty() {
                typer.requires_met_with_laws(at, callee, resolved, &laws)
            } else {
                typer.pack_requires_met_with_laws(at, callee, resolved, packs, &laws)
            }
        });
        if self.results.diagnostics.len() != before || *deferred {
            return;
        }
        // OPS-2, GEN-10: check structural equality part by part,
        // including the requirements on the members of a type pack.
        if packs.is_empty() {
            *requirements = self.answers(callee.0, callee.1, resolved);
            self.check_call_parts(
                at,
                callee,
                (resolved, &given_types(arguments)),
                requirements,
            );
        } else {
            *requirements = self.scalar_answers(callee, resolved, packs);
            self.check_pack_call_parts(at, callee, (resolved, packs), &given_types(arguments));
        }
    }

    /// GEN-2b, TYPE-5: reads each field kept with a construction again, in
    /// written order (EXPR-2), once the generic arguments they share are
    /// settled, and the kept tails of the others (GEN-2e, CTRL-10). The
    /// other fields are fitted where the graph's destinations are.
    fn settle_fields(&mut self, value: &mut Expr) -> bool {
        let Expr {
            kind:
                ExprKind::Construct {
                    module,
                    declaration,
                    arguments,
                    pending,
                    ..
                },
            ty,
            at,
            ..
        } = value
        else {
            return false;
        };
        let Detail::Struct(structure) = &self.env.program.modules[*module].details[*declaration]
        else {
            return false;
        };
        if !whole(ty) {
            let fields = (arguments.as_mut_slice(), pending.contextual.as_mut_slice());
            let Some(settled) = self.settled_construction(ty, fields, structure) else {
                return false;
            };
            let fields = (arguments.as_slice(), pending.contextual.as_slice());
            if whole(&settled) && self.report_own_constructors((&settled, structure), fields) {
                value.kind = ExprKind::Unread;
                return true;
            }
            return settle_type(value, settled);
        }
        let (
            Some(types),
            Type::Named {
                arguments: applied, ..
            },
        ) = (self.env.program.field_types(ty), &*ty)
        else {
            return false;
        };
        if arguments
            .iter()
            .any(|argument| waiting_for_part(self, &argument.value))
            || !self.may_reread()
        {
            return false;
        }
        let Some(sources) = pending
            .contextual
            .iter()
            .map(|source| Some((source, self.contextual_source(source.at)?)))
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        if std::mem::take(&mut pending.width) {
            self.check_settled_pack(*at, structure, applied);
        }
        self.index_instance_locals();
        // GEN-2, TYPE-5: a field that decides a parameter keeps the type its
        // own constructor gives it, as an argument does.
        let place = |slot: usize| Some(&structure.members.get(slot)?.ty);
        let generics = structure.generics.as_slice();
        let undecided: Vec<_> = generics.iter().map(|generic| generic.at).collect();
        let fields = (arguments.as_slice(), pending.contextual.as_slice());
        let deciding = deciding_arguments(place, (&undecided, generics), fields);
        for (source, node) in sources {
            let argument = &mut arguments[source.position];
            let Some(index) = argument.parameter else {
                continue;
            };
            let slot = Slot {
                name: &structure.members[index].name,
                configuration: false,
                constant: false,
                ty: types[index].clone(),
                required: false,
                pack: None,
                pack_bounds: (0, None),
                written_out: None,
                type_pack: None,
                listed: false,
                omits_null: false,
                any_size: false,
            };
            let own = (source, &node);
            let place = (&structure.members[index].ty, &slot);
            let given = (generics, deciding[source.position].as_slice());
            if !self.report_own_constructor(argument, own, place, given, Takes::Fields) {
                self.replay_argument(argument, own, &slot, Takes::Fields);
            }
        }
        for (position, argument) in arguments.iter_mut().enumerate() {
            let replayed = (pending.contextual.iter()).any(|source| source.position == position);
            if !replayed
                && let Some(index) = argument.parameter
                && has_tails(&argument.value)
            {
                let place = field_value_type(&types[index]);
                self.replay_widened_tails(&mut argument.value, &place);
            }
        }
        pending.contextual.clear();
        pending.tails = false;
        true
    }

    /// GEN-2e, EXPR-5, CTRL-10: a field's block with statements is not read
    /// again, for they keep their scope. Each tail of `value` that was kept
    /// because its type can turn on its place (`Typer::retain_tails`) is
    /// read again in the settled `place`, with what its block and branches prove
    /// (ERR-3, ERR-12), as a constructor written directly is. True where one was.
    fn replay_widened_tails(&mut self, value: &mut Expr, place: &Type) -> bool {
        match &mut value.kind {
            ExprKind::Block {
                value: Some(tail),
                returns: false,
                ..
            } => {
                let replayed = self.replay_widened_tails(tail, place);
                if replayed {
                    value.ty.clone_from(&tail.ty);
                }
                replayed
            }
            ExprKind::If {
                then,
                otherwise,
                inference,
                ..
            } => {
                let mut replayed = false;
                for branch in inference.value_branches(&mut **then, otherwise.as_deref_mut()) {
                    replayed |= self.replay_widened_tails(branch, place);
                }
                if !replayed {
                    return false;
                }
                // The type of a branch that `place` still has to fit, if any.
                let ty = inference
                    .value_branches(&**then, otherwise.as_deref())
                    .map(|branch| &branch.ty)
                    .find(|ty| *ty != place)
                    .unwrap_or(place)
                    .clone();
                // CTRL-13: an `if` keeps the `?` it has of its own.
                value.ty = match &value.ty {
                    Type::Nullable(_) => nullable(ty),
                    _ => ty,
                };
                // The settled place gives the type now, not the branches.
                if *inference == hir::IfInference::Both {
                    *inference = hir::IfInference::None;
                }
                true
            }
            _ => self.replay_widened_tail(value, place),
        }
    }

    /// [`Typer::replay_widened_tails`] of one tail. Where it holds a block with
    /// statements, the reading takes those already checked, for another would
    /// declare or assign again (CTRL-10).
    fn replay_widened_tail(&mut self, value: &mut Expr, place: &Type) -> bool {
        let schema = not_null(Some(place)).unwrap_or(place);
        let own = not_null(Some(&value.ty)).unwrap_or(&value.ty);
        if own == schema || !self.may_widen(own) {
            return false;
        }
        let Some(node) = contextual_tail_use(self, value).map(ungrouped) else {
            return false;
        };
        let before = self.results.diagnostics.len();
        let read = |typer: &mut Self| {
            let read = typer.read_source(&node, Some(schema));
            // ERR-9: what a statement reports is its own reading's.
            typer
                .results
                .retract_diagnostics(before, |report, _| in_statement(&node, report.primary));
            read
        };
        let Some((mut mark, mut read)) = self.replay_kept(value.at, place, read) else {
            return false;
        };
        if node.stateful_block() {
            let rejected =
                matches!(read.kind, ExprKind::Unread) && self.results.diagnostics.len() != before;
            if !rejected && !self.keep_statements(value, &mut read, mark.flow.locals()) {
                self.take_back(mark, false);
                return false;
            }
            // The locals of this reading go, and what it selected stays.
            self.restore_read(&mut mark, false);
        }
        read.at = value.at;
        *value = read;
        true
    }

    /// CTRL-10: gives each block of `read`, another reading of `value`, the
    /// statements that `value` has there, and each local that `read` declared
    /// the one it had before, among those `known` then. False where the two do
    /// not hold the same blocks and locals, and `read` is then of no use.
    fn keep_statements(&self, value: &Expr, read: &mut Expr, known: &[hir::Local]) -> bool {
        let declared = self.flow.locals();
        let mut slots: Vec<hir::LocalId> = (0..known.len()).collect();
        for (index, local) in declared.iter().enumerate().skip(known.len()) {
            // A loop over a pack can declare one name more than once.
            let earlier = declared[known.len()..index]
                .iter()
                .filter(|other| other.at == local.at)
                .count();
            let Some((kept, _)) = (known.iter().enumerate())
                .filter(|(_, other)| other.at == local.at)
                .nth(earlier)
            else {
                return false;
            };
            slots.push(kept);
        }
        let mut checked = Vec::new();
        block_statements(value, &mut checked);
        let mut blocks = Vec::new();
        let mut waits = false;
        read.walk_mut(&mut |part| match &mut part.kind {
            ExprKind::Block { statements, .. } if !statements.is_empty() => {
                statements.clear();
                blocks.push(part.at);
            }
            // The remapping below leaves such a read as it is.
            ExprKind::DeferredPresent(local) => waits |= *local >= known.len(),
            _ => {}
        });
        if waits || !blocks.iter().eq(checked.iter().map(|(at, _)| at)) {
            return false;
        }
        let bare = std::mem::replace(
            read,
            Expr::unsettled(ExprKind::Unread, Type::Unknown, value.at),
        );
        let mut bare = [hir::Stmt::Expr(bare)];
        hir::remap_locals(&mut bare, &slots);
        let [hir::Stmt::Expr(bare)] = bare else {
            return false;
        };
        *read = bare;
        // `next_if` takes the next entry only where the test holds for it.
        let mut checked = checked.into_iter().peekable();
        read.walk_mut(&mut |part| {
            let at = part.at;
            if let ExprKind::Block { statements, .. } = &mut part.kind
                && let Some((_, kept)) = checked.next_if(|(block, _)| *block == at)
            {
                *statements = kept.to_vec();
            }
        });
        true
    }

    /// GEN-7: what `read` gives in its settled `place` of the source kept `at`
    /// with its facts, and the mark to take that reading back to. `None` where
    /// nothing is kept there, or the construct may read nothing again.
    fn replay_kept(
        &mut self,
        at: Location,
        place: &Type,
        read: impl FnOnce(&mut Self) -> Expr,
    ) -> Option<(Mark, Expr)> {
        let key = (self.env.read_root().owner, at);
        let facts = self.sources.entries.as_ref()?.get(&key)?.clone();
        if !self.may_reread() {
            return None;
        }
        self.index_instance_locals();
        let mark = self.mark();
        let value = self.replay_in_place(&facts, place, read);
        Some((mark, value))
    }

    /// EXPR-9: the expression kept for an argument that waits for its place.
    pub(in crate::values) fn contextual_source(&self, at: Location) -> Option<SourceUse> {
        self.retained_operand(Read::Contextual, at)
            .map(crate::values::Written::retain)
    }

    /// ERR-2, FN-17: puts back what was known present, valid or decided
    /// where the retained argument was written, and gives what is known
    /// here, for the caller to restore once the argument is read.
    fn replay_facts(&mut self, source: &hir::ContextualArgument) -> Vec<Fact> {
        self.known_facts(&source.facts)
    }

    /// [`Typer::replay_facts`] of the `known` facts alone.
    fn known_facts(&mut self, known: &[hir::ArgumentFact]) -> Vec<Fact> {
        let local = |at: &Location| self.flow.declared().get(at).copied();
        let facts = known.iter().filter_map(|fact| match fact {
            hir::ArgumentFact::Struct(at, ty) => local(at).map(|id| Fact::Struct(id, ty.clone())),
            hir::ArgumentFact::Present(at) => local(at).map(Fact::Present),
            hir::ArgumentFact::Valid(at) => local(at).map(Fact::Valid),
            hir::ArgumentFact::Success(at) => local(at).map(Fact::Success),
            hir::ArgumentFact::Failure(at) => local(at).map(Fact::Failure),
        });
        let facts = facts.collect();
        self.flow.replace_facts(facts)
    }

    /// GEN-2b, EXPR-5, EXPR-9: reads each kept key or value again in the
    /// settled type of its column. A connection that a dictionary with a
    /// connected key reads stays as it is (EXPR-33, FN-12). Returns whether
    /// any entry changed type.
    fn replay_entries(&mut self, entries: &mut [(Expr, Expr)], key: &Type, value: &Type) -> bool {
        let mut changed = false;
        let called = entries.iter().any(|(key, _)| self.composes(key));
        for (entry_key, entry_value) in entries {
            for (entry, place, label) in [
                (entry_key, key, "a dictionary's key"),
                (entry_value, value, "a dictionary's value"),
            ] {
                if called && self.lifted_entry(entry, place) {
                    continue;
                }
                changed |= self.replay_entry(entry, place, label);
            }
        }
        changed
    }

    /// GEN-2b, EXPR-5, EXPR-9: reads the kept `entry` of a collection again in
    /// the type that its siblings settled as. Even when the original type fits,
    /// that `place` can decide a call's generic arguments. Returns whether the
    /// entry changed type.
    fn replay_entry(&mut self, entry: &mut Expr, place: &Type, label: &str) -> bool {
        if entry.ty == *place || !whole(&entry.ty) && !waiting_entry(entry) {
            return false;
        }
        let Some(node) = self.contextual_source(entry.at) else {
            return false;
        };
        let read = |typer: &mut Self| {
            let read = typer.read_source(&node, Some(place));
            typer.fit_parts(read, place, label)
        };
        let Some((mark, read)) = self.replay_kept(entry.at, place, read) else {
            return false;
        };
        // One whose type does not turn on the place, as what `id<i64>(1)`
        // gives, stays as it is: each pass would read it again.
        if read.ty == entry.ty || !whole(&read.ty) {
            self.take_back(mark, false);
            return false;
        }
        *entry = read;
        true
    }

    /// GEN-2, GEN-7, EXPR-9: reads each retained argument whose graph values
    /// have settled with nothing expected of it, for what it says of the
    /// parameters, as where no graph has to settle first. The reading is taken
    /// back. False while one still waits.
    fn settle_offers<'t>(
        &mut self,
        contextual: &mut [hir::ContextualArgument],
        arguments: &mut [hir::Argument],
        (place, generics): (impl Fn(usize) -> Option<&'t Type>, &[GenericParameter]),
        (listed, takes): (bool, Takes),
    ) -> bool {
        let mut settled = true;
        for source in contextual {
            let argument = &mut arguments[source.position];
            if source.offers.is_some() {
                // CTRL-10: until each branch of an `if` has settled, its type
                // is that of the other branch alone.
                if branch_is_open(&argument.value) && waiting_for_part(self, &argument.value) {
                    settled = false;
                }
                continue;
            }
            if waiting_for_part(self, &argument.value) {
                settled = false;
                continue;
            }
            let Some(node) = self.contextual_source(source.at) else {
                return false;
            };
            // GEN-8, CTRL-13: the provisional read supplied no result.
            // Reading it alone again would offer a branch recovery type.
            if matches!(argument.value.kind, ExprKind::Unread)
                && crate::values::inference::contextual_result(self.env.program, &node)
            {
                source.offers = Some(Type::Hole);
                continue;
            }
            // The settled place judges its branches, and nothing before it.
            argument.value.walk_mut(&mut |part| {
                if let ExprKind::If { inference, .. } = &mut part.kind {
                    *inference = hir::IfInference::None;
                }
            });
            let pattern = argument
                .parameter
                .and_then(&place)
                .filter(|pattern| !matches!(pattern, Type::Function(_)))
                .filter(|_| !crate::values::operands::takes_its_type(&node));
            source.offers = Some(
                if let Some(pattern) = pattern
                    && self.may_reread()
                {
                    self.index_instance_locals();
                    let previous = self.replay_facts(source);
                    let mut offer = |expected: Option<&Type>| {
                        let mark = self.mark();
                        let before = self.results.diagnostics.len();
                        let value = self.read_offer(&node, (pattern, generics), expected);
                        let offered = self.inferred_from(listed, &value, takes);
                        let judged = self.reports_two_types(before);
                        self.take_back(mark, false);
                        (offered, judged)
                    };
                    // EXPR-9: where the entries of a list fit the first one,
                    // its type is that of the list, if nothing else gives one.
                    let offered = match offer(Some(&Type::Hole)).0 {
                        open if !whole(&open) => match offer(None) {
                            (alone, false) if whole(&alone) => {
                                source.last = true;
                                alone
                            }
                            _ => open,
                        },
                        offered => offered,
                    };
                    self.flow.replace_facts(previous);
                    offered
                } else {
                    Type::Hole
                },
            );
        }
        settled
    }

    /// TYPE-5, GEN-2: the type of the construction `ty` once each retained
    /// field says what it offers. `None` while one waits.
    fn settled_construction(
        &mut self,
        ty: &Type,
        (fields, contextual): (&mut [hir::Argument], &mut [hir::ContextualArgument]),
        structure: &crate::types::StructType,
    ) -> Option<Type> {
        let place = |slot: usize| Some(&structure.members.get(slot)?.ty);
        let place = (place, structure.generics.as_slice());
        self.settle_offers(contextual, fields, place, (false, Takes::Fields))
            .then(|| self.infer_settled_fields(ty.clone(), (fields, contextual)))?
    }

    /// GEN-2b, TYPE-5: a struct built where `pattern` names a pack that the
    /// argument is `deciding` takes its type from its own fields. True where
    /// one of them has none, which it reports.
    fn report_own_fields(
        &mut self,
        (source, node): (&hir::ContextualArgument, &SourceUse),
        pattern: &Type,
        (generics, deciding): (&[GenericParameter], &[Location]),
    ) -> bool {
        let Some(offer) = &source.offers else {
            return false;
        };
        let open: Vec<_> = generics
            .iter()
            .filter(|generic| is_pack(generic) && deciding.contains(&generic.at))
            .map(|generic| generic.at)
            .collect();
        let before = self.results.diagnostics.len();
        let previous = self.replay_facts(source);
        if !whole(offer) || !open.is_empty() {
            self.report_missing_context(node, pattern, (generics, &open), (before, false));
        }
        self.flow.replace_facts(previous);
        self.results.diagnostics.len() != before
    }

    /// GEN-2b, TYPE-5: the same for each field kept with a construction of
    /// `structure`, before the construction takes its type from them.
    fn report_own_constructors(
        &mut self,
        (ty, structure): (&Type, &crate::types::StructType),
        (fields, contextual): (&[hir::Argument], &[hir::ContextualArgument]),
    ) -> bool {
        let place = |slot: usize| Some(&structure.members.get(slot)?.ty);
        // GEN-10d: a pack that another field decides splits a tuple that spreads
        // two, and places the entries beside the one this field decides.
        let packs = structure.generics.iter().filter(|generic| is_pack(generic));
        let found = (packs.count() > 1)
            .then(|| self.fields_offer(ty, (fields, contextual)))
            .flatten()
            .unwrap_or_default();
        let generics = structure.generics.iter().map(|generic| generic.at);
        let undecided = (&generics.collect::<Vec<_>>()[..], &structure.generics[..]);
        let deciding = deciding_arguments(place, undecided, (fields, contextual));
        self.index_instance_locals();
        let before = self.results.diagnostics.len();
        for source in contextual {
            let deciding = deciding[source.position].as_slice();
            if let Some(pattern) = fields[source.position].parameter.and_then(place)
                && let Some(node) = self.contextual_source(source.at)
            {
                let settled = |index: usize| match found.get(index)? {
                    Some(Argument::Type(Type::Tuple(types)))
                        if !deciding.contains(&structure.generics[index].at) =>
                    {
                        Some(types.clone())
                    }
                    _ => None,
                };
                let pattern = bind_packs(pattern, &structure.generics, &settled);
                self.report_own_fields((source, &node), &pattern, (&structure.generics, deciding));
            }
        }
        self.results.diagnostics.len() != before
    }

    /// GEN-2, TYPE-5: a struct so built can have another type than `slot` has
    /// there, which is reported. One that decides nothing, or takes a type from
    /// its place, is read in that place instead (GEN-2e). True where it is not
    /// to be read again, also as it keeps its own type (GEN-1c).
    fn report_own_constructor(
        &mut self,
        argument: &mut hir::Argument,
        (source, node): (&hir::ContextualArgument, &SourceUse),
        (pattern, slot): (&Type, &Slot),
        given: (&[GenericParameter], &[Location]),
        takes: Takes,
    ) -> bool {
        let Some(offer) = source.offers.as_ref().filter(|offer| whole(offer)) else {
            return false;
        };
        let keeps = !source.ordered
            && argument.value.ty == *offer
            && self.keeps_own_struct((pattern, given.0), (&slot.ty, offer));
        // EXPR-8, EXPR-9: an aggregate is read again as the type of its place,
        // and so is every constructor among its entries.
        if crate::values::candidates::typed_by_place(node)
            || !keeps && !self.builds_another(pattern, (&slot.ty, offer), given)
            || has_ordered_block(node)
            || crate::values::inference::contains_contextual_leaf(self.env.program, node)
        {
            return false;
        }
        let of = match takes {
            Takes::Parameters => "parameter",
            Takes::Fields => "field",
        };
        let place = format!("the {of} `{}`", slot.name);
        argument.value.ty.clone_from(offer);
        let fitted = self.fit_input(argument.value.clone(), &slot.ty, &place);
        if keeps {
            argument.value = fitted;
            return true;
        }
        argument.value.kind = ExprKind::Unread;
        argument.value.ty.clone_from(&slot.ty);
        true
    }

    /// EXPR-5, EXPR-9: reads a retained argument again in its settled `slot`.
    fn replay_argument(
        &mut self,
        argument: &mut hir::Argument,
        (source, node): (&hir::ContextualArgument, &SourceUse),
        slot: &Slot,
        takes: Takes,
    ) {
        let parameter = argument.parameter;
        argument.value = self.replay_in_place(&source.facts, &slot.ty, |typer| {
            (typer.argument(parameter, node, Some((slot, false)), takes)).value
        });
    }

    /// ERR-2, ERR-9, FN-17: what `read` gives with the `facts` known where the
    /// source was written. One that reports is not judged again with the
    /// graph's destinations: it is unread, and of the type of its `place`.
    fn replay_in_place(
        &mut self,
        facts: &[hir::ArgumentFact],
        place: &Type,
        read: impl FnOnce(&mut Self) -> Expr,
    ) -> Expr {
        let before = self.results.diagnostics.len();
        let previous = self.known_facts(facts);
        let mut value = read(self);
        self.flow.replace_facts(previous);
        if self.results.diagnostics.as_slice()[before..]
            .iter()
            .any(|report| report.severity == hgl_diagnostics::Severity::Error)
        {
            value.kind = ExprKind::Unread;
            value.ty.clone_from(place);
        }
        value
    }

    /// GEN-2b (item 4), GEN-8, ERR-9: every input has settled and the
    /// packs without an entry in `found` still lack a type. Each
    /// retained argument that names one is read where the known parameters
    /// place it, so that its `null`, empty sequence or `.member` reports the
    /// context it lacks (TYPE-14, EXPR-9, TYPE-7), as it does where no graph
    /// has to settle first. A callback can fail selection even when no
    /// pack is open (FN-17d). Otherwise report what is unresolved.
    fn report_open_packs(
        &mut self,
        at: Location,
        callee: (usize, usize),
        signature: &Signature,
        (arguments, contextual): (&[hir::Argument], &[hir::ContextualArgument]),
        (found, packs): (&[Option<Argument>], &[hir::TypePackArgument]),
    ) {
        let before = self.results.diagnostics.len();
        let generics = &signature.generics;
        let open: Vec<_> = generics
            .iter()
            .zip(found)
            .filter(|(generic, argument)| is_pack(generic) && argument.is_none())
            .map(|(generic, _)| generic.at)
            .collect();
        let known = known_arguments(generics, found, None);
        let pack_types = PackTypes::new(generics, packs);
        self.index_instance_locals();
        // FN-17: these positions count only the written arguments.
        for source in contextual {
            let Some(parameter) = arguments
                .get(source.position)
                .and_then(|argument| signature.parameters.get(argument.parameter?))
            else {
                continue;
            };
            let callback = matches!(parameter.ty, Type::Function(_));
            if !callback && !mentions(&parameter.ty, &open) {
                continue;
            }
            let Some(node) = self.contextual_source(source.at) else {
                continue;
            };
            // GEN-10: a pack that the call decided has its width.
            let bound = |index: usize| {
                let pack = packs.iter().find(|pack| pack.parameter == index)?;
                (found[index].is_some() && pack.forwarded_from.is_none())
                    .then(|| pack.types.clone())
            };
            let place = if callback {
                // FN-17d: settled inputs can select the callback while
                // the result it would supply is still unknown.
                let unknown = Argument::Type(Type::Hole);
                let map = known_arguments(generics, found, Some(&unknown));
                pack_types.project_known(&parameter.ty, &map, &open).0
            } else if type_pack(parameter, generics).is_some() {
                Type::Hole
            } else {
                let pattern = bind_packs(&parameter.ty, generics, &bound);
                pack_types.project_known(&pattern, &known, &[]).0
            };
            let from = self.results.diagnostics.len();
            let previous = self.replay_facts(source);
            if callback {
                self.report_unsettled_argument(&node, &place, from);
            } else {
                self.report_missing_context(&node, &place, (generics, &open), (from, false));
            }
            self.flow.replace_facts(previous);
        }
        if self.results.diagnostics.len() == before {
            let known: Vec<_> = packs
                .iter()
                .filter(|pack| found[pack.parameter].is_some())
                .cloned()
                .collect();
            self.report_unresolved_after_pack(at, callee, signature, found, &known);
        }
    }

    /// GEN-8, EXPR-9: use the places recovered from the other arguments.
    /// FN-17d: the inputs can select a callback before its result is known.
    /// Keep only the reports of this reading (ERR-9).
    fn report_unsettled_argument(&mut self, node: &SourceUse, place: &Type, from: usize) {
        self.report_alone(
            node,
            from,
            |typer| {
                if let Type::Function(template) = place {
                    if template
                        .ordinary_parameters()
                        .all(|input| whole(input.ty()))
                    {
                        typer.function_argument(node, template);
                    }
                } else {
                    typer.read_source(node, whole(place).then_some(place));
                }
            },
            |_| true,
        );
    }

    /// GEN-8, ERR-9: once the graph settles, report an argument's own
    /// fault first (TYPE-14, EXPR-9). Otherwise name the parameters the
    /// call still leaves open.
    pub(in crate::values) fn report_unsettled_call(&mut self, call: &Expr, reported: usize) {
        let ExprKind::Call {
            callee:
                Callee::Function {
                    module,
                    declaration,
                    generics,
                    type_packs,
                    contextual,
                    ..
                },
            arguments,
            ..
        } = &call.kind
        else {
            return;
        };
        let Detail::Callable(signature) = &self.env.program.modules[*module].details[*declaration]
        else {
            return;
        };
        if !crate::values::lifting::pending_function_inference(&call.kind)
            || self.explained(call.at, reported)
        {
            return;
        }
        // ERR-9: a source argument with a fault of its own (for
        // example an unplaced null in a tuple) supplies no type. It
        // has already been reported where the body was declared.
        if contextual.is_empty() && arguments.iter().any(|argument| !whole(&argument.value.ty)) {
            return;
        }
        // GEN-8: a failed inference trial commits no bindings. Recover
        // the inputs and callback results before naming what is missing.
        let mut found: Vec<_> = generics
            .iter()
            .map(|argument| {
                (!matches!(argument, Argument::Type(Type::Unknown | Type::Hole)))
                    .then(|| argument.clone())
            })
            .collect();
        let listed = self.env.program.modules[*module].declarations[*declaration]
            .kind
            .role()
            == Some(Role::Value);
        self.index_instance_locals();
        let Some(mut supplied) = supplied_inputs(signature, arguments, contextual) else {
            return;
        };
        if self.infer_settled_inputs(signature, &supplied, listed, &mut found) {
            self.infer_settled_callbacks(signature, &supplied, &mut found, type_packs);
        }
        let own: Vec<_> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .collect();
        // EXPR-13: replay reports in source order, skipping captures.
        supplied.sort_by_key(|(_, _, source)| source.map(|source| source.position));
        for (slot, _, replay) in supplied {
            let Some(source) = replay else { continue };
            let Some(node) = self.contextual_source(source.at) else {
                continue;
            };
            let previous = self.replay_facts(source);
            let place = generic_value_place(&signature.parameters[slot].ty, &own, &found);
            self.report_unsettled_argument(&node, &place, reported);
            self.flow.replace_facts(previous);
        }
        if !self.explained(call.at, reported) {
            self.report_unresolved_after_pack(
                call.at,
                (*module, *declaration),
                signature,
                &found,
                type_packs,
            );
        }
    }

    /// GEN-2b, GEN-10: scalar and pack bindings share a single inference
    /// table. A decided sibling supplies its width before any tuple splits.
    /// `None` while an input has yet to settle. Otherwise the packs, by
    /// parameter, that no input gives all their types.
    fn settle_inputs(
        &self,
        signature: &Signature,
        supplied: &[Supplied<'_>],
        listed: bool,
        found: &mut [Option<Argument>],
        packs: &mut Vec<hir::TypePackArgument>,
        (arguments, contextual, tuple_fed): (&[hir::Argument], &[hir::ContextualArgument], &[bool]),
    ) -> Option<Vec<usize>> {
        for pack in packs.iter() {
            if pack.infer_from_arguments {
                found[pack.parameter] = None;
            } else if pack.forwarded_from.is_none() && pack.types.iter().all(whole) {
                found[pack.parameter] = Some(Argument::Type(Type::Tuple(pack.types.clone())));
            }
        }
        if !self.infer_settled_inputs(signature, supplied, listed, found) {
            return None;
        }
        let captured =
            tuple_pack_bindings(&signature.generics, found, &self.env.signature.generics);
        let mut open = Vec::new();
        // GEN-10, FN-8: a supplied tuple decides a shared pack. Without
        // one the values supply its entries in capture order.
        for pack in packs.iter_mut() {
            if pack.infer_from_arguments {
                let binding = captured
                    .iter()
                    .find(|binding| binding.parameter == pack.parameter);
                if let Some(binding) = binding.filter(|_| tuple_fed[pack.parameter]) {
                    // GEN-2b, item 4: the width came from a tuple that was
                    // not whole, and a later whole one can have another.
                    if binding.types.len() == pack.types.len() {
                        pack.types.clone_from(&binding.types);
                    } else {
                        pack.clone_from(binding);
                    }
                } else {
                    found[pack.parameter] = Some(Argument::Type(Type::Unknown));
                    if tuple_fed[pack.parameter] {
                        // GEN-2b, item 4: parts of two inputs do not combine.
                        pack.types.fill(Type::Hole);
                    }
                    if !self.fill_from_values(signature, listed, (arguments, contextual), pack) {
                        if tuple_fed[pack.parameter] {
                            pack.types.fill(Type::Hole);
                        }
                        open.push(pack.parameter);
                        continue;
                    }
                }
            }
            if !pack.types.iter().all(whole) {
                return None;
            }
            pack.infer_from_arguments = false;
        }
        // GEN-10: the whole argument may have settled at once. Keep the
        // new captures separate until every input has supplied its type.
        for binding in captured {
            if !packs.iter().any(|pack| pack.parameter == binding.parameter) {
                if !binding.types.iter().all(whole) {
                    return None;
                }
                packs.push(binding);
            }
        }
        Some(open)
    }

    /// GEN-10, FN-8: the types of the values given to `pack`, where no
    /// whole tuple decides it, each kept one's from what it offers. Every
    /// value has settled, so false says that
    /// nothing gives one of its types.
    fn fill_from_values(
        &self,
        signature: &Signature,
        listed: bool,
        (arguments, contextual): (&[hir::Argument], &[hir::ContextualArgument]),
        pack: &mut hir::TypePackArgument,
    ) -> bool {
        let Some(slot) = signature.parameters.iter().position(|parameter| {
            type_pack(parameter, &signature.generics) == Some(pack.parameter)
        }) else {
            return false;
        };
        let captured: Vec<_> = arguments
            .iter()
            .enumerate()
            .filter(|(_, argument)| argument.parameter == Some(slot))
            .collect();
        if captured.len() != pack.types.len() {
            return false;
        }
        for (ty, (position, argument)) in pack.types.iter_mut().zip(captured) {
            if !whole(ty) {
                let offer = contextual
                    .binary_search_by_key(&position, |source| source.position)
                    .ok()
                    .and_then(|index| contextual[index].offers.as_ref())
                    .filter(|offer| whole(offer));
                let actual = match (offer, &argument.value.ty) {
                    (Some(offer), _) => offer.clone(),
                    (None, Type::Endpoint(payload)) => payload.as_ref().clone(),
                    _ => self.inferred_from(listed, &argument.value, Takes::Parameters),
                };
                fill_type(ty, actual);
            }
        }
        pack.types.iter().all(whole)
    }

    /// GEN-2b, GEN-12: use the settled inputs in parameter order.
    /// Contextual leaves can wait, but graph values must be ready.
    fn infer_settled_inputs(
        &self,
        signature: &Signature,
        supplied: &[Supplied<'_>],
        listed: bool,
        found: &mut [Option<Argument>],
    ) -> bool {
        let inferred_here: Vec<_> = found.iter().map(Option::is_none).collect();
        let mut evidence = Vec::new();
        let mut inputs: Vec<(Type, Type, &[usize])> = Vec::new();
        // GEN-2, EXPR-9: these decide only what the others leave open.
        let mut last = Vec::new();
        for &(slot, value, replay) in supplied {
            let Some(parameter) = signature.parameters.get(slot) else {
                return false;
            };
            // GEN-7, FN-3: once the category settles, an ordinary
            // value supplies the payload just as in source inference.
            let payload = self.payload_pattern(false, value, &parameter.ty);
            let pattern = payload.as_ref().unwrap_or(&parameter.ty);
            if let Some(source) = replay {
                let partial = source.partial.as_slice();
                match &source.offers {
                    None => return false,
                    Some(ty) if whole(ty) => {
                        let input = (
                            pattern.clone(),
                            counted(pattern, value, ty.clone()),
                            partial,
                        );
                        if source.last {
                            last.push(input);
                        } else {
                            inputs.push(input);
                        }
                    }
                    // Its parts can still say what the whole does not.
                    Some(_) => {
                        let mut parts = Vec::new();
                        let program = self.env.program;
                        contextual_inputs(program, &signature.generics, pattern, value, &mut parts);
                        inputs.extend(parts.into_iter().map(|(pattern, part)| {
                            (pattern, self.contextual_input_type(part), partial)
                        }));
                    }
                }
            } else {
                if self.category(value) == ValueCategory::Unsettled || !whole(&value.ty) {
                    return false;
                }
                let ty = self.inferred_from(listed, value, Takes::Parameters);
                inputs.push((pattern.clone(), counted(pattern, value, ty), &[]));
            }
        }
        let generics = &signature.generics;
        inputs.append(&mut last);
        for (pattern, actual, partial) in &inputs {
            let widenable = widenable(pattern, generics, Takes::Parameters, &inferred_here, found);
            let tuple = has_tuple_equation(pattern, generics);
            if !tuple
                && widenable.is_none()
                && !generics
                    .iter()
                    .zip(found.iter())
                    .any(|(generic, value)| value.is_none() && mentions(pattern, &[generic.at]))
            {
                continue;
            }
            let actual = without_packs(pattern, actual.clone(), generics, partial);
            let actual = self.inference_input(pattern, &actual, generics, found, None);
            // GEN-2: a later abstract parent can widen a parameter
            // inferred from an earlier argument.
            if widenable.is_some() {
                widen_inputs(
                    &[(pattern, actual)],
                    generics,
                    &inferred_here,
                    found,
                    &|a, b| self.widens(a, b),
                );
            }
            infer_complete(pattern, actual, generics, found);
            if tuple {
                evidence.push((pattern, actual.clone()));
            }
        }
        let inputs: Vec<_> = evidence
            .iter()
            .map(|(pattern, actual): &(&Type, Type)| (*pattern, actual))
            .collect();
        revisit_tuple_inputs(&inputs, generics, found, infer_complete);
        widen_inputs(&inputs, generics, &inferred_here, found, &|a, b| {
            self.widens(a, b)
        });
        true
    }

    /// GEN-10c, FN-8: a tuple first captured in the graph must fit
    /// its bounds. A shared value pack supplies the keys and must have
    /// exactly one argument for each captured type.
    fn check_new_tuple_pack(
        &mut self,
        at: Location,
        signature: &Signature,
        arguments: &[hir::Argument],
        pack: &mut hir::TypePackArgument,
    ) -> bool {
        let generic = &signature.generics[pack.parameter];
        if !std::mem::take(&mut pack.bounds_judged) && !self.check_tuple_pack(at, generic, pack) {
            return false;
        }
        for (slot, parameter) in signature.parameters.iter().enumerate() {
            if type_pack(parameter, &signature.generics) != Some(pack.parameter) {
                continue;
            }
            let given: Vec<_> = arguments
                .iter()
                .filter(|argument| argument.parameter == Some(slot))
                .collect();
            let width = pack.types.len();
            if given.len() != width {
                let site = given.get(width).map_or(at, |extra| {
                    // GEN-32: the source key identifies a written named entry.
                    let Some(hir::PackKey::Name(key)) = &extra.pack else {
                        return extra.value.at;
                    };
                    self.retained_operand(Read::Defaults, at)
                        .and_then(|call| {
                            call.arguments().find_map(|(name, _)| {
                                let name = name?;
                                (name.text.as_ref() == key.as_str())
                                    .then(|| Location::new(at.file, name.span))
                            })
                        })
                        .unwrap_or(extra.value.at)
                });
                let count = width as u64;
                self.check_pack_count_at(
                    site,
                    &generic.name,
                    (count, Some(count)),
                    given.len() as u64,
                );
                return false;
            }
            if parameter.pack == Some(crate::types::Pack::Named) {
                for (key, argument) in pack.keys.iter_mut().zip(given) {
                    if let Some(name) = &argument.pack {
                        key.clone_from(name);
                    }
                }
            }
        }
        true
    }

    /// GEN-3c, GEN-13a: fits each of `values` whose place the `requires` of
    /// the operator `callee` types, from what is `found` of its parameters.
    /// One at `held` stays open (GEN-8a). Leaves the others in `values`. False
    /// where one does not fit, which is reported.
    pub(in crate::values) fn fit_by_requirement(
        &mut self,
        callee: &crate::program::Declaration,
        signature: &Signature,
        (packs, held): (&[hir::TypePackArgument], &[Location]),
        found: &mut [Option<Argument>],
        values: &mut DependentValues,
    ) -> bool {
        let program = self.env.program;
        let reported = self.results.diagnostics.len();
        values.reserve(found);
        loop {
            self.bind_unheld(callee, &signature.generics, (packs, held), found);
            let ready = ready_values(program, signature, &mut values.supplied, found, packs);
            if ready.is_empty() {
                return true;
            }
            self.generic_values(&values.callee, signature, &ready, packs, found);
            if self.results.diagnostics.len() != reported {
                return false;
            }
        }
    }

    /// GEN-10b, GEN-3c.3, GEN-2d: settle witnesses and written values
    /// before their dependents. Only then can a default fill a gap. Gives
    /// the parameters, by position, that took one.
    pub(in crate::values) fn complete_function_bindings(
        &mut self,
        at: Location,
        callee: (usize, usize),
        signature: &Signature,
        (arguments, packs): (&[hir::Argument], &[hir::TypePackArgument]),
        found: &mut [Option<Argument>],
        mut values: Option<DependentValues>,
    ) -> Vec<usize> {
        let mut taken = Vec::new();
        let program = self.env.program;
        let declared = &program.modules[callee.0].declarations[callee.1];
        let generics = &signature.generics;
        let reported = self.results.diagnostics.len();
        if let Some(values) = &values {
            values.reserve(found);
        }
        let missing = |found: &[Option<Argument>]| found.iter().filter(|v| v.is_none()).count();
        loop {
            let before = missing(found);
            self.bind_by_requirement(declared, generics, packs, found);
            if let Some(values) = &mut values {
                let ready = ready_values(program, signature, &mut values.supplied, found, packs);
                if !ready.is_empty() {
                    self.generic_values(&values.callee, signature, &ready, packs, found);
                    if self.results.diagnostics.len() != reported {
                        return taken;
                    }
                    // A resolved constant can enable another witness.
                    continue;
                }
            }
            if missing(found) < before {
                continue;
            }
            // GEN-2d: an independent default can unlock the place of
            // a written value. Defaults that read it must still wait.
            let supplied = values
                .as_ref()
                .map_or(&[][..], |values| values.supplied.as_slice());
            let waiting: Vec<_> = supplied
                .iter()
                .map(|(index, _)| generics[*index].at)
                .collect();
            // GEN-2d, GEN-13: a sized constant can supply a size,
            // but an unsized literal needs its default before fitting.
            for (slot, source) in supplied {
                let patterns: Vec<_> = callable_value_patterns(program, signature, *slot)
                    .iter()
                    .map(|ty| packed_value_pattern(ty, generics, packs))
                    .collect();
                self.probe_written_value(source, &patterns, generics, found);
            }
            if missing(found) < before {
                continue;
            }
            let defaults: Vec<_> = generics
                .iter()
                .enumerate()
                .filter_map(|(index, generic)| {
                    if found[index].is_some() {
                        return None;
                    }
                    let default = generic_default(program, declared, generic)?;
                    (!default
                        .generic_reads(program)
                        .any(|at| waiting.contains(&at)))
                    .then_some(index)
                })
                .collect();
            if !defaults.is_empty() {
                self.function_law_defaults(callee, signature, arguments, &defaults, found);
                self.generic_defaults(at, declared, generics, &defaults, found);
                taken.extend(defaults.into_iter().filter(|&index| found[index].is_some()));
                if self.results.diagnostics.len() != reported {
                    return taken;
                }
                if missing(found) < before {
                    continue;
                }
            }
            // No further place can become ready. Read leftovers
            // once for their own diagnostics (GEN-8, GEN-13).
            if let Some(values) = values
                && !values.supplied.is_empty()
            {
                self.generic_values(&values.callee, signature, &values.supplied, packs, found);
            }
            break;
        }
        taken
    }

    /// GEN-3, GEN-8, ERR-9: a rejected requirement takes precedence.
    /// Otherwise report the remaining names once, even without a condition.
    fn report_unresolved_after_pack(
        &mut self,
        at: Location,
        callee: (usize, usize),
        signature: &Signature,
        found: &[Option<Argument>],
        packs: &[hir::TypePackArgument],
    ) {
        let declared = &self.env.program.modules[callee.0].declarations[callee.1];
        if !self.pack_requires_rejects(at, callee, found, packs) {
            // GEN-2d, GEN-8: a default waiting only for its type
            // needs no further input from the caller.
            let missing: Vec<_> = signature
                .generics
                .iter()
                .zip(found)
                .filter_map(|(generic, value)| value.is_none().then_some(generic.at))
                .collect();
            let names = signature
                .generics
                .iter()
                .filter(|generic| missing.contains(&generic.at))
                .filter(|generic| {
                    !matches!(&generic.kind, GenericKind::Value(ty)
                    if mentions(ty, &missing)
                    && generic_default(self.env.program, declared, generic).is_some())
                })
                .map(|generic| generic.name.as_str());
            self.results
                .diagnostics
                .emit(crate::values::reports::unresolved_call(
                    &declared.name,
                    at,
                    names,
                ));
        }
    }

    /// GEN-8, GEN-13: recover both generic-list and named arguments
    /// from the same retained call. Only an omitted value uses a default.
    fn dependent_values(
        &self,
        at: Location,
        (module, declaration): (usize, usize),
        signature: &Signature,
        dependent: &[usize],
    ) -> Option<DependentValues> {
        let call = self.retained_operand(Read::Defaults, at)?.retain();
        // EXPR-1: recover the declaration from the same name as the first read.
        let callee = call
            .callee()
            .or_else(|| {
                crate::body::walk::written_callee(call.body(), call.used).map(|used| call.to(used))
            })?
            .ungrouped();
        if !matches!(self.binding(&callee), Some(Binding::Declarations {
            module: bound_module,
            declarations,
        }) if *bound_module == module && declarations.contains(&declaration))
        {
            return None;
        }
        let mut values = DependentValues {
            callee: callee.name()?.text,
            supplied: Vec::new(),
        };
        let positional = crate::read::generic_entries(call.body(), call.used);
        let entries = self.call_entries(&call);
        let owner = &self.env.program.modules[module];
        let braces_only = dependent_slot(owner, signature).is_some();
        let fixed = crate::values::inference::fixed(&signature.generics).count();
        for &index in dependent {
            let generic = &signature.generics[index];
            if index < fixed
                && let Some(&used) = positional.get(index)
            {
                values.supplied.push((index, call.to(used)));
            } else if let Some((_, _, source)) = entries.iter().find(|(brace, name, _)| {
                (*brace || !braces_only)
                    && name
                        .as_ref()
                        .is_some_and(|name| name.text.as_ref() == generic.name)
            }) {
                values.supplied.push((index, source.clone()));
            }
        }
        Some(values)
    }
}

/// CTRL-10: the statements of each block in `value`, with where the block is,
/// an outer one first. Blocks inside those statements are part of them.
fn block_statements<'e>(value: &'e Expr, found: &mut Vec<(Location, &'e [hir::Stmt])>) {
    // `()` as the error type: this walk never ends early.
    let _: Result<(), ()> = value.walk_nodes_at(1, &mut |node, _| {
        let hir::Node::Expression(part) = node else {
            return Ok(true);
        };
        let ExprKind::Block {
            statements,
            value: tail,
            ..
        } = &part.kind
        else {
            return Ok(true);
        };
        if statements.is_empty() {
            return Ok(true);
        }
        found.push((part.at, statements.as_slice()));
        if let Some(tail) = tail {
            block_statements(tail, found);
        }
        Ok(false)
    });
}

/// CTRL-10: whether `at` is in a statement before the value of a block that
/// `node` holds.
fn in_statement(node: &SourceUse, at: Location) -> bool {
    at.file == node.at().file
        && node.operations().filter(|part| part.block()).any(|block| {
            block.tail().is_some_and(|tail| {
                block.span().start <= at.span.start && at.span.end <= tail.span().start
            })
        })
}

/// An argument whose type has settled: its parameter, its value, and how it
/// was kept where it is to be read again.
type Supplied<'a> = (usize, &'a Expr, Option<&'a hir::ContextualArgument>);

/// GEN-12, EXPR-13: match contextual sources by written position,
/// then infer in declaration order without changing evaluation order.
fn supplied_inputs<'a>(
    signature: &Signature,
    arguments: &'a [hir::Argument],
    contextual: &'a [hir::ContextualArgument],
) -> Option<Vec<Supplied<'a>>> {
    let mut supplied = Vec::new();
    let written = arguments
        .iter()
        .filter(|argument| written_input(signature, argument));
    for (position, argument) in written.enumerate() {
        let replay = contextual
            .binary_search_by_key(&position, |source| source.position)
            .ok()
            .map(|index| &contextual[index]);
        supplied.push((argument.parameter?, &argument.value, replay));
    }
    supplied.sort_by_key(|(slot, ..)| *slot);
    Some(supplied)
}

/// GEN-2, GEN-10: the parameters the arguments of a call still decide.
fn undecided_parameters(
    signature: &Signature,
    found: &[Option<Argument>],
    packs: &[hir::TypePackArgument],
) -> Vec<Location> {
    let provisional = |index| {
        packs
            .iter()
            .any(|pack| pack.parameter == index && pack.infer_from_arguments)
    };
    signature
        .generics
        .iter()
        .zip(found)
        .enumerate()
        .filter(|(index, (_, found))| found.is_none() || provisional(*index))
        .map(|(_, (generic, _))| generic.at)
        .collect()
}

/// GEN-10: `pattern` with each pack written out that another argument than
/// the one `deciding` has settled, so that its width is known.
fn bind_settled_packs(
    pattern: &Type,
    (generics, deciding): (&[GenericParameter], &[Location]),
    packs: &[hir::TypePackArgument],
) -> Type {
    let bound = |index: usize| {
        let pack = packs.iter().find(|pack| pack.parameter == index)?;
        let settled = pack.forwarded_from.is_none() && pack.types.iter().all(whole);
        (settled && !deciding.contains(&generics[index].at)).then(|| pack.types.clone())
    };
    bind_packs(pattern, generics, &bound)
}

/// GEN-2: which arguments decide one of the `undecided` parameters of the
/// callee, and which of them each does: no argument of an earlier parameter
/// supplies it, nor any other where the argument is not whole itself.
/// A pack that a tuple of the argument spreads alone and supplies whole is
/// the place of the argument's other parts that spread it beside another.
fn deciding_arguments<'t, 'a>(
    place: impl Fn(usize) -> Option<&'t Type>,
    (undecided, generics): (&[Location], &[GenericParameter]),
    (arguments, contextual): (&'a [hir::Argument], &'a [hir::ContextualArgument]),
) -> Vec<Vec<Location>> {
    let pattern = |argument: &hir::Argument| {
        let slot = argument.parameter?;
        Some((slot, place(slot)?))
    };
    let offer = |position: usize, argument: &'a hir::Argument| {
        let ty = contextual
            .binary_search_by_key(&position, |source| source.position)
            .ok()
            .and_then(|index| contextual[index].offers.as_ref());
        ty.unwrap_or(&argument.value.ty)
    };
    arguments
        .iter()
        .enumerate()
        .map(|(position, argument)| {
            let Some((slot, own)) = pattern(argument) else {
                return Vec::new();
            };
            // GEN-2, EXPR-9: one that says so last decides what none does.
            let last = |position: usize| {
                contextual
                    .binary_search_by_key(&position, |source| source.position)
                    .is_ok_and(|index| contextual[index].last)
            };
            let own_last = last(position);
            let partial = own_last || !whole(offer(position, argument));
            // GEN-2b: those that can decide a pack before this one does, in
            // declared order, and what they settle.
            let mut before: Vec<_> = (arguments.iter().enumerate())
                .filter_map(|(position, given)| {
                    let (other, ty) = pattern(given)?;
                    ((other < slot || partial && other != slot) && (own_last || !last(position)))
                        .then(|| (other, (ty, offer(position, given))))
                })
                .collect();
            before.sort_by_key(|(slot, _)| *slot);
            let before: Vec<_> = before.into_iter().map(|(_, input)| input).collect();
            let settled = settled_packs(&before, generics);
            let bound: Vec<_> = (before.iter())
                .map(|(ty, offer)| {
                    let ty = bind_packs(ty, generics, &|index| settled[index].clone());
                    (ty, *offer)
                })
                .collect();
            let decided = |at: Location| {
                let index = generics.iter().position(|generic| generic.at == at);
                index.is_some_and(|index| settled[index].is_some())
                    || bound.iter().any(|(ty, offer)| {
                        mentions(ty, &[at]) && supplies_pack(ty, offer, at, generics).whole
                    })
            };
            let alone = |at: Location| {
                spreads_two_packs(own, generics)
                    && supplies_pack(own, offer(position, argument), at, generics).alone
            };
            undecided
                .iter()
                .copied()
                .filter(|&at| mentions(own, &[at]) && !decided(at) && !alone(at))
                .collect()
        })
        .collect()
}

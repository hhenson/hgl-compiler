//! How a call settles the generic parameters of its callee: the type packs,
//! the values and the defaults (GEN-2d, GEN-13), the check of the inputs
//! against them, and the judgement of what is left unresolved (GEN-8).
//! Part of [`super`].

use super::*;
use crate::values::fit::{display_sized_type, unsized_at_sized_pattern};
use crate::values::shared_packs::{entries_by_name, fixed_inputs, in_entry_order, key_name};
use crate::values::unification::whole_parameter;

impl<'a> Typer<'a> {
    /// The slots of a generic call, whose types its arguments are yet to
    /// say. `found` is what the call writes and what its place expects.
    pub(super) fn generic_slots(
        &self,
        call: FunctionCall<'_, 'a>,
        written_pack: Option<&hir::TypePackArgument>,
        found: &[Option<Argument>],
    ) -> Vec<Slot<'a>> {
        let generics = &call.signature.generics;
        let enclosing = &self.env.signature.generics;
        call.signature
            .parameters
            .iter()
            .map(|parameter| {
                let (pack_bounds, written_out) = call_pack_bounds(
                    parameter,
                    generics,
                    written_pack,
                    enclosing,
                    self.env.program,
                );
                Slot {
                    name: &parameter.name,
                    configuration: parameter.configuration,
                    constant: parameter.constant,
                    ty: match &parameter.ty {
                        Type::Endpoint(_) => Type::Endpoint(Box::new(Type::Hole)),
                        _ => Type::Hole,
                    },
                    required: must_be_given(parameter),
                    pack: parameter.pack,
                    pack_bounds,
                    written_out,
                    type_pack: type_pack(parameter, generics),
                    listed: call.listed,
                    omits_null: null_is_omission(self.env.program, parameter),
                    // GEN-2b: what the call writes and what its place expects
                    // are found already, and no argument is read yet.
                    any_size: takes_any_size(&parameter.ty)
                        || bare_parameter(present(&parameter.ty), generics)
                            .is_some_and(|index| found[index].is_some()),
                }
            })
            .collect()
    }

    /// The type packs of a generic call: those it writes, those its
    /// arguments give and those its callbacks reflect, in that order.
    pub(super) fn call_type_packs(
        &self,
        call: FunctionCall<'_, 'a>,
        read: &mut ReadCall<'_>,
    ) -> CallPacks {
        let generics = &call.signature.generics;
        let reflected = std::mem::take(&mut read.read.type_packs);
        let read = &*read;
        let written_pack = &read.written_pack;
        let mut type_packs = vec![None; generics.len()];
        // GEN-29a (proposed): types written for the pack that expand a
        // pack of the caller's are the pack as written, not one entry for
        // each argument written out for them.
        if let Some(pack) = written_pack
            .as_ref()
            .filter(|pack| forwards_caller_pack(&pack.types, &self.env.signature.generics))
        {
            type_packs[pack.parameter] = Some(pack.clone());
        }
        // FN-8 and GEN-10: collect the individual types in capture order.
        for (slot, parameter) in call.signature.parameters.iter().enumerate() {
            if let Some(index) = type_pack(parameter, generics)
                && !self.is_late_tuple(call, read, index)
            {
                type_packs[index]
                    .get_or_insert_with(|| self.captured_pack(call, read, (slot, index)));
            }
        }
        if let Some(pack) = written_pack {
            type_packs[pack.parameter].get_or_insert_with(|| pack.clone());
        }
        for mut pack in reflected {
            let index = pack.parameter;
            // GEN-10: a tuple parameter's pack member that the graph
            // has yet to type is completed from that argument when it
            // settles, and the call is judged then.
            pack.infer_from_arguments = self.modes.graph()
                && !self.env.signature.generics.is_empty()
                && !call.evaluating
                && pack.forwarded_from.is_none()
                && pack.reflected.is_none()
                && !written_pack
                    .as_ref()
                    .is_some_and(|written| written.parameter == index)
                // FN-8: a contextual value needs the tuple's capture,
                // so it cannot prevent that capture from settling.
                && pack.types.iter().any(|ty| !whole(ty));
            type_packs[index] = Some(pack);
        }
        let known: Vec<_> = type_packs.iter().flatten().cloned().collect();
        let pending = known.iter().any(|pack| pack.infer_from_arguments)
            || generics.iter().enumerate().any(|(index, generic)| {
                matches!(generic.kind, GenericKind::Pack { .. })
                    && type_packs[index].is_none()
                    && self.is_late_tuple(call, read, index)
            });
        CallPacks {
            by_generic: type_packs,
            known,
            pending,
        }
    }

    /// The types the arguments given to the parameter at `slot` give its
    /// pack, the generic parameter at `index`, in capture order (FN-8,
    /// GEN-10).
    fn captured_pack(
        &self,
        call: FunctionCall<'_, 'a>,
        read: &ReadCall<'_>,
        (slot, index): (usize, usize),
    ) -> hir::TypePackArgument {
        let arguments = &read.read.arguments;
        let written = read
            .written_pack
            .as_ref()
            .filter(|pack| pack.parameter == index);
        let given: Vec<_> = arguments
            .iter()
            .filter(|argument| argument.parameter == Some(slot))
            .collect();
        let names: Vec<_> = given
            .iter()
            .map(|argument| argument.pack.as_ref().and_then(key_name))
            .collect();
        let inputs = fixed_inputs(&read.read.value_prefixes, index, &names);
        let mut entries: Vec<_> = given
            .into_iter()
            .zip(inputs)
            .enumerate()
            .map(|(position, (argument, input))| {
                // GEN-17, TYPE-9, TYPE-10, TYPE-12: a fitted
                // expression can keep its own type at a fixed input.
                let fixed = written.and_then(|pack| pack.types.get(position)).or(input);
                let ty = if let Some(ty) = fixed {
                    ty.clone()
                } else {
                    self.pack_entry_type(&read.slots[slot], &argument.value, call.evaluating)
                };
                let key = argument
                    .pack
                    .clone()
                    .unwrap_or(hir::PackKey::Position(position));
                (key, ty)
            })
            .collect();
        // FN-8b, GEN-17: a forwarding callback gives the pack the order of its
        // inputs. Types still to come are filled in the order written.
        if written.is_none()
            && entries.iter().all(|(_, ty)| whole(ty))
            && let Some(prefix) = (read.read.value_prefixes.iter())
                .find(|pack| pack.parameter == index && pack.forwarded_from.is_some())
        {
            let order = entries_by_name(&prefix.keys, names.iter().copied());
            entries = in_entry_order(order, entries);
        }
        let mut pack = hir::TypePackArgument::keyed(index, entries);
        let deferred_borrow = arguments.iter().any(|argument| {
            argument.parameter == Some(slot)
                && matches!(&argument.value.kind, ExprKind::ChildEndpointOf(entry)
                    if matches!(entry.kind, ExprKind::DeferredPackRead))
        });
        pack.infer_from_arguments = (self.modes.graph() || deferred_borrow)
            && !self.env.signature.generics.is_empty()
            && !call.evaluating
            && written.is_none()
            && !read.read.missing_pack_context.contains(&index)
            && pack.types.iter().any(|ty| !whole(ty));
        pack
    }

    /// Reads the generic values the call writes and the defaults it takes
    /// (GEN-2, GEN-13), or those that are ready where the call waits.
    pub(super) fn settle_generic_values(
        &mut self,
        call: FunctionCall<'_, 'a>,
        read: &mut ReadCall<'_>,
        packs: &CallPacks,
    ) -> Waits {
        let program = self.env.program;
        let FunctionCall {
            name,
            callee: (module, declaration),
            signature,
            ..
        } = call;
        let generics = &signature.generics;
        let callee = &program.modules[module].declarations[declaration];
        let Inferred {
            found,
            unknown,
            omitted,
            contextual,
            ..
        } = &mut read.read;
        let values = &mut read.values;
        // GEN-10b, ERR-9: even the only witness of an `any` can still be
        // unknown. Neither a trial binding nor its absence decides the call.
        let wait_for_pack = packs.pending
            && (*unknown || !contextual.is_empty() || callee.written_condition(program).is_some());
        // GEN-12, GEN-13: an ordinary input can still decide the
        // place of a written value even if all packs are known. Keep
        // that value and the defaults it may preempt for the instance.
        let wait_for_values = *unknown
            && self.modes.graph()
            && !self.env.signature.generics.is_empty()
            && !packs.known.is_empty()
            && values.iter().any(|(slot, _)| {
                callable_value_patterns(program, signature, *slot)
                    .iter()
                    .any(|ty| {
                        generics
                            .iter()
                            .zip(&*found)
                            .any(|(generic, value)| value.is_none() && mentions(ty, &[generic.at]))
                    })
            });
        if wait_for_pack || wait_for_values {
            // GEN-2d: contextual defaults and values derived from them
            // must leave room for bindings from the settled arguments.
            for (value, provisional) in found.iter_mut().zip(&omitted.fallback) {
                if *provisional {
                    *value = None;
                }
            }
            // GEN-13: a pending witness can still supply the place
            // of a written literal. Its retained source is read then.
            let ready = ready_values(program, signature, values, found, &packs.known);
            self.generic_values(&name.text, signature, &ready, &packs.known, found);
        } else {
            self.settle_omitted_generics(call, read, packs);
        }
        Waits {
            pack: wait_for_pack,
            values: wait_for_values,
        }
    }

    /// Reads the generic values the call writes and settles what it omits,
    /// with every pack of `packs` known (GEN-2d, GEN-10b).
    fn settle_omitted_generics(
        &mut self,
        call: FunctionCall<'_, 'a>,
        read: &mut ReadCall<'_>,
        packs: &CallPacks,
    ) {
        let FunctionCall {
            name,
            callee: (module, declaration),
            signature,
            ..
        } = call;
        let generics = &signature.generics;
        let callee = &self.env.program.modules[module].declarations[declaration];
        let Inferred {
            arguments,
            found,
            omitted,
            ..
        } = &mut read.read;
        let values = &read.values;
        // GEN-2d, GEN-10b: every pack is known now, so what an `any`
        // binds comes before the defaults taken while they were not.
        omitted.withdraw(found);
        let mut defaults = read.defaults.clone();
        let settle = |typer: &Self, defaults: &[_], found: &mut [Option<Argument>]| {
            let defaults = (defaults, &HashSet::new());
            typer.settle_omitted(callee, generics, &packs.known, defaults, found)
        };
        if !values.is_empty() {
            // GEN-13: what the call writes takes its parameter's type,
            // which a binding or a default may complete.
            let mut trial = found.clone();
            settle(self, &defaults, &mut trial);
            let open: Vec<bool> = trial.iter().map(Option::is_none).collect();
            self.generic_values(&name.text, signature, values, &packs.known, &mut trial);
            for (index, value) in trial.into_iter().enumerate() {
                if open[index] || values.iter().any(|(written, _)| *written == index) {
                    found[index] = value;
                }
            }
        }
        let omitted = settle(self, &defaults, found);
        if !read.unstated.is_empty() {
            // GEN-10b: dependencies must use the bindings from the
            // reflected packs, before any law default is taken.
            read.bound = before_defaults(found, &omitted.fallback);
        }
        let mut defaulted = omitted.defaults();
        self.function_law_defaults(call.callee, signature, arguments, &defaulted, found);
        // GEN-18b, condition 5: a law that the body does not state has no
        // default to take again. The `requires` may still bind it.
        for &index in &defaulted {
            if found[index].is_none() {
                defaults[index] = None;
            }
        }
        // GEN-18: a law that the function given answers may complete a
        // binding or another default, which wait for its value.
        let before = found.clone();
        for (value, &resolved) in found.iter_mut().zip(&omitted.resolved) {
            if resolved
                && matches!(value, Some(Argument::Constant(constant))
                    if crate::constant::contains_unknown(&constant.value))
            {
                *value = None;
            }
        }
        let omitted = settle(self, &defaults, found);
        if read.late {
            // GEN-3: what follows such a law waits with it for the place.
            for (value, before) in found.iter_mut().zip(before) {
                *value = value.take().or(before);
            }
        }
        defaulted.extend(omitted.defaults());
        defaulted.sort_unstable();
        defaulted.dedup();
        read.taken.clone_from(&defaulted);
        read.taken
            .retain(|&index| omitted.defaulted[index] || !omitted.resolved[index]);
        if !defaulted.is_empty() {
            self.generic_defaults(
                Location::new(self.env.file, name.span),
                callee,
                generics,
                &defaulted,
                found,
            );
        }
        self.give_struct_fields_reporting(generics, found);
    }

    /// Checks what was inferred against the arguments and the place it
    /// came from, and an unsized list at a sized pattern (TYPE-10).
    pub(super) fn check_inferred_inputs(
        &mut self,
        call: FunctionCall<'_, 'a>,
        read: &ReadCall<'_>,
    ) {
        let FunctionCall {
            signature, listed, ..
        } = call;
        let generics = &signature.generics;
        let Inferred {
            arguments,
            found,
            unknown,
            ..
        } = &read.read;
        let patterns = &read.patterns;
        if !read.faulty && self.results.diagnostics.len() == read.reported {
            let inputs = self.pattern_inputs((listed, arguments), |slot| &patterns[slot]);
            let place = signature.result.as_ref().zip(call.expected);
            let at = Location::new(self.env.file, call.name.span);
            self.check_inferred_values(at, generics, place, &inputs, found);
        }

        if !read.faulty && self.results.diagnostics.len() == read.reported && !unknown {
            let resolved_map: Vec<(Location, &Argument)> = generics
                .iter()
                .zip(found)
                .filter_map(|(generic, argument)| Some((generic.at, argument.as_ref()?)))
                .collect();
            for argument in arguments {
                let Some(index) = argument.parameter else {
                    continue;
                };
                if open(&argument.value.ty) {
                    continue;
                }
                let pattern = &patterns[index];
                let name = &signature.parameters[index].name;
                if self.reject_settled_null(pattern, &argument.value, (generics, found), name) {
                    continue;
                }
                let actual = self.inferred_from(listed, &argument.value, Takes::Parameters);
                let actual =
                    self.inference_input(pattern, &actual, generics, found, read.result_fallback);
                if unsized_at_sized_pattern(pattern, actual) {
                    let shown_actual = display_sized_type(actual);
                    let expected = substitute_within(pattern, &resolved_map);
                    let shown_expected = display_sized_type(&expected);
                    self.results.diagnostics.emit(
                        error(
                            Category::Type,
                            codes::TYPE_MISMATCH,
                            argument.value.at,
                            format!(
                                "this is `{shown_actual}`, and the parameter `{}` is `{shown_expected}`",
                                signature.parameters[index].name
                            ),
                            "TYPE-10",
                        )
                        .with_note("a sized list pattern does not admit an unsized list"),
                    );
                }
            }
        }
    }

    /// FN-11, ERR-15: a connection of `T?` given to a parameter declared `T`
    /// or `atomic<T>` rejects where T was decided as a type that is not
    /// nullable (GEN-2b). True where it is reported.
    fn reject_settled_null(
        &mut self,
        pattern: &Type,
        value: &Expr,
        (generics, found): (&[GenericParameter], &[Option<Argument>]),
        name: &str,
    ) -> bool {
        let ExprKind::NullRead { value: given, .. } = &value.kind else {
            return false;
        };
        let Some(Argument::Type(decided)) =
            whole_parameter(pattern, generics).and_then(|index| found[index].as_ref())
        else {
            return false;
        };
        // TYPE-9, TYPE-14: a `?` that marks omission publishes no null. That of
        // an `atomic<T>?` does so, or waits for T to say, in the instance.
        let omits = self.omission_removed(&given.ty) != &given.ty
            || matches!(&given.ty, Type::Nullable(inner) if matches!(**inner, Type::Atomic(_)));
        if matches!(decided, Type::Nullable(_))
            || matches!(given.kind, ExprKind::Raised { .. })
            || !self.composes(given)
            || omits
        {
            return false;
        }
        self.results.diagnostics.emit(
            error(
                Category::Type,
                codes::TYPE_MISMATCH,
                value.at,
                format!(
                    "this is a connection of `{}`, and the parameter `{name}` is `{decided}`",
                    given.ty
                ),
                "ERR-15",
            )
            .with_note("a connection that can publish a null is given to a nullable parameter"),
        );
        true
    }

    /// GEN-18b, condition 5: a law that an instance may yet settle keeps
    /// its default, whose value is not known, as the arguments read with it
    /// do. One that the place alone may settle has no value until it does.
    /// What follows such a law does as the law does.
    pub(super) fn settle_unstated(
        &mut self,
        call: FunctionCall<'_, 'a>,
        read: &mut ReadCall<'_>,
        packs: &[hir::TypePackArgument],
        waits: Waits,
    ) -> Unstated {
        if !read.unstated.is_empty() && !(waits.pack || waits.values) {
            for index in self.unstated_left(call, read, packs, false, false).waiting {
                if read.read.found[index].is_none() {
                    read.read.found[index] = read.inferred[index].clone();
                }
            }
        }
        let unstated = self.unstated_left(call, read, packs, read.late, false);
        // GEN-8: what follows such a law is as unresolved as the law is.
        for &index in &unstated.left {
            read.read.found[index] = None;
        }
        unstated
    }

    /// GEN-8: "A call rejects when it leaves a generic parameter
    /// unresolved." Not where something else was reported, or an
    /// argument is not known: what would have said what the
    /// parameter is may be what is missing (ERR-9).
    ///
    /// Where the call's place is not known, the type it expects may
    /// yet say what a parameter of the result is: the call then has
    /// no whole type and is read again once the place is known. A
    /// parameter independent of the result is reported here: the `N` of
    /// `tag<const N: i64>(x: i64) -> i64` in `same(tag(1), 2)`.
    pub(super) fn judge_unresolved(
        &mut self,
        call: FunctionCall<'_, 'a>,
        read: &ReadCall<'_>,
        packs: &CallPacks,
        (waits, unstated): (Waits, &Unstated),
    ) -> Judgement {
        let FunctionCall {
            name,
            callee,
            signature,
            ..
        } = call;
        let generics = &signature.generics;
        let Inferred {
            arguments, found, ..
        } = &read.read;
        let place_unknown = call.expected.is_some_and(|ty| self.place_settles_late(ty));
        // GEN-8d: the result can settle another parameter indirectly,
        // by an equality or a chain of defaults. An unrelated cycle
        // still rejects here, even in a waiting place.
        let mut waiting = unstated.waiting.clone();
        if place_unknown && let Some(result) = &signature.result {
            let roots: Vec<_> = generics
                .iter()
                .enumerate()
                .filter_map(|(index, generic)| {
                    (found[index].is_none() && mentions(result, &[generic.at])).then_some(index)
                })
                .collect();
            if !roots.is_empty() {
                let declaration = &self.env.program.modules[callee.0].declarations[callee.1];
                let bound: Vec<_> = found.iter().map(Option::is_some).collect();
                let mut possible = bound.clone();
                for &index in &roots {
                    possible[index] = true;
                }
                let sources = self.binding_sources(
                    declaration,
                    generics,
                    (&bound, &bound),
                    found,
                    &packs.known,
                );
                // GEN-18b.5: a later result can settle a parameter that
                // reads a law only if the law analysis allowed it to wait.
                // Following result dependencies alone treats an unstated
                // law default as having no missing generic inputs.
                waiting.extend(
                    self.waiting_from_sources(call, (&bound, &roots), possible, sources)
                        .waiting
                        .into_iter()
                        .filter(|index| !unstated.left.contains(index)),
                );
            }
        }
        let unresolved: Vec<&str> = generics
            .iter()
            .enumerate()
            .zip(found)
            .zip(&packs.by_generic)
            .filter(|((_, found), pack)| {
                found.is_none()
                    && pack.as_ref().is_none_or(|pack| {
                        !pack.infer_from_arguments && pack.types.iter().any(|ty| !whole(ty))
                    })
            })
            .map(|((generic, _), _)| generic)
            // GEN-8d: a law or result dependency can still settle.
            .filter(|(index, _)| !waiting.contains(index))
            .map(|(_, generic)| generic.name.as_str())
            .collect();
        let unreported = !read.faulty && self.results.diagnostics.len() == read.reported;
        let judged = unreported && !read.read.unknown && !waits.pack;
        if unreported && !judged {
            self.report_unstated_defaults(name, callee, signature, arguments, &unstated.left);
        }
        let at = Location::new(
            self.env.file,
            Span::new(name.span.start, call.list.span().end),
        );
        // EXPR-7: an index that this call puts outside a tuple selects no
        // type. What it leaves unresolved follows from that (ERR-9).
        if judged
            && let Some(report) =
                self.outside_written_tuple(at, callee, generics, (found, &packs.known))
        {
            if let Some(report) = report {
                self.results.diagnostics.emit(report);
            }
            return Judgement {
                judged,
                resolved: unresolved.is_empty(),
                reports_unresolved: false,
                invalid_positions: true,
            };
        }
        let requires_rejects = judged
            && !unresolved.is_empty()
            && self.pack_requires_rejects(at, callee, found, &packs.known);
        let tuple_rejects = judged
            && !unresolved.is_empty()
            && !requires_rejects
            && self.report_unfitting_argument(call, read, packs);
        let reports_unresolved = judged && !unresolved.is_empty() && !requires_rejects;
        if reports_unresolved && !tuple_rejects {
            let without: Vec<_> = (0..generics.len())
                .filter(|&index| unresolved.contains(&generics[index].name.as_str()))
                .collect();
            let mut laws = self.unstated_defaults(callee, signature, arguments, &without);
            let missing: Vec<_> = without
                .iter()
                .map(|&i| &generics[i])
                .filter(|g| matches!(g.kind, GenericKind::Plain | GenericKind::Type))
                .map(|g| g.at)
                .collect();
            laws.extend(crate::values::quantifiers::unresolved_choices(
                self.env.program,
                &self.env.program.modules[callee.0].declarations[callee.1],
                &missing,
            ));
            self.report_unresolved(name, &unresolved, laws);
        }

        let before_positions = self.results.diagnostics.len();
        if judged && !tuple_rejects && !reports_unresolved && !requires_rejects {
            self.check_generic_positions(
                (name.text.as_ref(), call.listed),
                Location::new(self.env.file, name.span),
                signature,
                (found.iter().map(Option::as_ref), &packs.known),
            );
        }
        Judgement {
            judged,
            resolved: unresolved.is_empty(),
            reports_unresolved,
            invalid_positions: self.results.diagnostics.len() != before_positions,
        }
    }
}

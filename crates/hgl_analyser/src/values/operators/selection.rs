//! Resolves a typed operator call against a requirement or selects a
//! candidate for its requested output (GEN-5, GEN-7, GEN-12).

use super::*;

/// What a call asks of the operator's candidates once its arguments are
/// read: [`Requested`], with its defaults and packs taken.
struct OperatorOutput {
    requested: Option<Type>,
    /// The place that lifting serves, as far as the call's result is known
    /// before its arguments (GEN-5c, condition 6).
    lifted: Option<LiftedPlace>,
    result_sets: Vec<Vec<Type>>,
    origins: crate::values::reports::ResultOrigins,
    /// Arguments for the operator's defaults a candidate takes.
    generics: Vec<Argument>,
    /// The generic arguments the call writes, for a requirement to agree
    /// with (GEN-8).
    written_generics: Option<Vec<Option<Argument>>>,
    type_packs: Vec<hir::TypePackArgument>,
    /// The trial that completes a default a contextual callback leaves
    /// unresolved (FN-17, GEN-8).
    pending_default: Option<ReflectedCall>,
}

impl<'a> Typer<'a> {
    /// Resolves a call whose arguments are known: by what the enclosing
    /// declaration requires, or else by the candidate it selects.
    pub(super) fn resolve_operator_call(
        &mut self,
        mut request: PublicRequest<'_, 'a>,
        mut given: Vec<Given>,
        dictionary_fallback: bool,
    ) -> (ExprKind, Type) {
        let OperatorCall {
            name,
            operator,
            public,
            expected,
            replay,
            ..
        } = request.call;
        let Some(output) =
            self.operator_output_requested(&mut request, &mut given, dictionary_fallback)
        else {
            return (self.unselected(given, Form::Named), Type::Unknown);
        };
        // FN-17e, ERR-9: a candidate that completes a dependent callback
        // also completes its pack entries. Otherwise an unread entry
        // supplies no evidence for selection.
        let pending_entry = given.iter().any(|given| self.forwarded_function(given));
        if pending_entry && !given.iter().any(|given| given.dependent_callback.is_some()) {
            return (self.unselected(given, Form::Named), Type::Unknown);
        }
        // GEN-7: "A generic body is checked under its stated
        // requirements": what the enclosing declaration requires of its
        // generic parameters is callable in its body. The requirement
        // is of the call as it asks: one that gives another output than
        // the call requests, its defaults included, is not this call.
        // Named public generics are already in `written_generics` (GEN-8).
        // One written is an option too, and so none of this: each instance
        // selects with it (GEN-7b, condition 5).
        if !pending_entry
            && let Some(result) = self.required(
                operator,
                &given.iter().collect::<Vec<_>>(),
                (
                    output.requested.as_ref(),
                    replay.map_or(expected, |call| call.source_expected),
                ),
                output.written_generics.as_deref(),
            )
        {
            // OPS-2: the call holds; its reflected callbacks are part
            // checked.
            self.check_reflected_public_callbacks(public, &given, None);
            let at = Location::new(self.env.file, name.span);
            self.report_per_instance(at);
            let called =
                self.call_required(operator, result, given, output.generics, (Form::Named, at));
            return with_operator_packs(called, output.type_packs);
        }
        self.select_operator_candidate(request, given, output)
    }

    /// The output the call requests, with what its arguments say of it, in
    /// the order the operator declares its parameters (GEN-12), and its
    /// defaults: see `Typer::output_requested`. None where the call is
    /// rejected here.
    fn operator_output_requested(
        &mut self,
        request: &mut PublicRequest<'_, 'a>,
        given: &mut [Given],
        dictionary_fallback: bool,
    ) -> Option<OperatorOutput> {
        let OperatorCall {
            name,
            list,
            operator,
            public,
            generics,
            ..
        } = request.call;
        let lifted = self.settle_place(request, given);
        let found = std::mem::take(&mut request.found);
        // The generic arguments the call writes, for a requirement to
        // agree with (GEN-8).
        // An instance's settled result is one of them (GEN-7).
        let said = generics.is_some()
            || request.named_generics
            || request.explicit.iter().any(Option::is_some);
        let written_generics = said.then(|| found.clone());
        // A candidate can supply the type of a contextual callback. Keep
        // the original request if a reflected pack or a public default
        // may need the completed callback signature (FN-17, GEN-8).
        let dependent_callback = given
            .iter()
            .any(|argument| argument.dependent_callback.is_some());
        let can_supply_default = public
            .generics
            .iter()
            .any(|generic| matches!(generic.kind, GenericKind::Value(_)))
            && given.iter().any(|argument| argument.by_function);
        let trial_call = (dependent_callback || can_supply_default).then(|| ReflectedCall {
            name: name.clone(),
            list: list.clone(),
            found: found.clone(),
            said,
        });
        if let Some(callback) = given
            .iter_mut()
            .find_map(|argument| argument.dependent_callback.as_mut())
        {
            callback.call = trial_call.clone();
        }

        let unit = &self.env.program.modules[operator.module];
        let Requested {
            place: mut requested,
            result_sets,
            origins,
            call_generics,
            type_packs: operator_type_packs,
            unfit,
            ..
        } = if !dependent_callback && reflects(unit, public) {
            match self.reflected_operator_call(
                (operator, public, request.dependent),
                (name, list),
                (found, said),
                given,
            ) {
                Ok(reflected) => {
                    reflected.guard_arguments(&mut request.said_public);
                    reflected
                }
                Err(fitting) => {
                    self.reject_reflected_callbacks(public, given, &fitting);
                    return None;
                }
            }
        } else {
            self.argument_output_requested(operator, public, found, given, said)
        };
        // IDX-4: the fallback form gives the payload type a caller
        // writes. ERR-6: a plain read still requests the whole result of
        // that payload.
        if dictionary_fallback && let Some(Type::Result { value, .. }) = requested {
            requested = Some(*value);
        }
        // GEN-13: a default the call takes is of its parameter's type
        // as the call resolves it: the `2` of
        // `operator choose<T, const fallback: T = 2>` is no `str`. One
        // that is not of the type as it is declared is reported there.
        let pending_default = match unfit {
            Some(Unfit::Unresolved { .. }) if trial_call.is_some() => trial_call,
            Some(unfit) => {
                self.results
                    .diagnostics
                    .emit(unfit.diagnostic(public, Location::new(self.env.file, name.span)));
                return None;
            }
            None => None,
        };
        Some(OperatorOutput {
            requested,
            lifted,
            result_sets,
            origins,
            // Public constraints and pack checks above use the original
            // inference. Only configuration defaults use the fitted argument
            // types completed by `called` (UNIT-8, GEN-6).
            generics: call_generics,
            written_generics,
            type_packs: operator_type_packs,
            pending_default,
        })
    }

    /// GEN-11a, condition 2: a place that waited for the types of the
    /// arguments, `given`, binds the result now, or leaves it open. Gives the
    /// place where lifting serves it.
    fn settle_place(
        &self,
        request: &mut PublicRequest<'_, 'a>,
        given: &[Given],
    ) -> Option<LiftedPlace> {
        let OperatorCall {
            operator, public, ..
        } = request.call;
        let expected = request.taken?;
        if request.binding == PlaceBinding::Waits {
            let mut known = request.said_public.clone();
            self.infer_operator_inputs(public, &mut known, &public_inputs(public, given));
            let said = (&request.said_public[..], &known[..]);
            request.binding = self.place_binding(operator, public, said, expected);
            if request.binding != PlaceBinding::Open {
                from_place(
                    public,
                    Some(expected),
                    &public_inputs(public, given),
                    &mut request.found,
                );
            }
        }
        Some(self.lifted_place(public, expected, &request.found))
    }

    /// OPS-2: a callback whose own pack holds, one of `fitting`, keeps its
    /// part check beside a sibling's pack fault.
    fn reject_reflected_callbacks(
        &mut self,
        public: &Signature,
        given: &mut [Given],
        fitting: &[usize],
    ) {
        self.check_reflected_public_callbacks(public, given, Some(fitting));
        if self.modes.defer_parts() {
            // FN-17, CTRL-12: this reading keeps no callback
            // its own pack rejected, for a kept lambda's
            // replay (#1786).
            for (index, argument) in given.iter_mut().enumerate() {
                if !fitting.contains(&index)
                    && reflected_callback(public, argument)
                    && matches!(argument.value.kind, ExprKind::StaticCallable(_))
                {
                    argument.value.kind = ExprKind::Unread;
                }
            }
        }
    }

    /// Selects the call's candidate (GEN-5, GEN-6), and calls it.
    fn select_operator_candidate(
        &mut self,
        request: PublicRequest<'_, 'a>,
        given: Vec<Given>,
        output: OperatorOutput,
    ) -> (ExprKind, Type) {
        let PublicRequest {
            call,
            candidates,
            explicit,
            said_public,
            binding,
            ..
        } = request;
        let OperatorCall {
            name,
            list,
            operator,
            public,
            expected,
            ..
        } = call;
        let requested = output.requested.as_ref();
        let result_written = requested.is_some() && writes_result_type(public, &explicit);
        // GEN-5: "the requested output before inputs". EXPR-5: an
        // integer literal is an `f64` where one is expected; it selects
        // as the `i64` it is where a candidate takes one.
        let wanted = Wanted {
            named_spread: request.named_spread,
            place: requested
                .or(expected.filter(|ty| binding != PlaceBinding::Open && !no_context(ty))),
            among: crate::values::requirements::intersect_results(
                output.result_sets.iter().cloned(),
            ),
            explicit_result: result_written,
            lifted: output.lifted.map(|lifted| lifted.asking(requested)),
            said: Some(&said_public),
            callback: None,
        };
        // GEN-8: a directly supplied result takes precedence over the
        // success type a membership alone would identify (FN-17).
        let destination = self.results.reports().and_then(|_| {
            output
                .origins
                .written(public, &explicit, requested, wanted.among.as_deref())
        });
        let report = Wanted {
            named_spread: wanted.named_spread,
            said: None,
            place: destination.or(wanted.place),
            explicit_result: destination.is_some(),
            lifted: None,
            among: None,
            callback: None,
        };
        let past_requiring = self.solver.past_requiring();
        let at = Location::new(self.env.file, name.span);
        let cycles_before = self.solver.cycles();
        let ((((mut selected, untold), function_errors), excluded), unjudged) = self
            .with_call_requirements(operator, &given, &wanted, at, |typer, frame| {
                typer.admitted_with_function_errors(
                    operator,
                    &candidates,
                    &given,
                    &wanted,
                    output.pending_default.as_ref(),
                    frame,
                )
            });
        // GEN-16: a cycle found under this call's test is its rejection,
        // already reported at the call (`requires.cycle`): the call is
        // not judged further, and no candidate is said to be missing.
        if self.solver.cycles() > cycles_before {
            return (self.unselected(given, Form::Named), Type::Unknown);
        }
        // UNIT-8, GEN-8b,d: use the inferred operand types after pack
        // expansion. An input hidden by a fixed result cannot defer a call.
        if selected.len() != 1
            && (self.results.part() == crate::selections::Part::Default
                || !self.checking_defaults.is_empty())
        {
            match self.default_operand_can_fit(
                (operator, public),
                (name.text.as_ref(), at),
                &candidates,
                &given,
                &wanted,
            ) {
                Ok(true) => {
                    self.report_per_instance(at);
                    return (
                        self.unselected(given, Form::Named),
                        output.requested.unwrap_or(Type::Unknown),
                    );
                }
                Err(report) => {
                    self.report_rejected_selection(*report);
                    return (self.unselected(given, Form::Named), Type::Unknown);
                }
                Ok(false) => {}
            }
        }
        // EXPR-12: "Resolve configuration that selects an expression's
        // source result type during source checking." An option a
        // candidate's condition reads is given here as no constant this
        // pass reads: which candidates admit the call cannot be told,
        // and the call is not judged. GEN-7: "A generic body is checked
        // under its stated requirements": where that is for a generic
        // parameter of the declaration being read, what its `requires`
        // states settles it ([`Typer::select_per_instance`]).
        let provisional = (selected.len() == 1).then(|| &mut selected[0]);
        let asked = (&wanted, requested, &output.generics[..]);
        let sets = (&output.result_sets[..], &output.type_packs[..]);
        let places = (Form::Named, list.at(), at);
        let mut settled =
            self.select_per_instance(operator, &given, asked, sets, places, (untold, provisional));
        // GEN-7b, condition 2: each side of an `||` can prove the call.
        if self.needs_sides(&settled, selected.len() == 1 && !untold)
            && let Some(ty) =
                self.select_by_sides((operator, &given), asked, sets, places, &mut |typer| {
                    let read = typer.with_call_requirements(
                        operator,
                        &given,
                        &wanted,
                        at,
                        |typer, frame| {
                            typer.admitted_with_function_errors(
                                operator,
                                &candidates,
                                &given,
                                &wanted,
                                output.pending_default.as_ref(),
                                frame,
                            )
                        },
                    );
                    let ((((selected, untold), _), _), _) = read;
                    (selected, untold)
                })
        {
            settled = Settled::Deferred(ty);
        }
        match settled {
            Settled::Deferred(ty) => {
                self.note_selected((operator, public), &given, &selected, &ty);
                return (self.unselected(given, Form::Named), ty);
            }
            Settled::Rejected(report) => {
                self.report_rejected_selection(report);
                return (self.unselected(given, Form::Named), Type::Unknown);
            }
            Settled::Elsewhere if untold => {
                // GEN-13: a requirement tested past [`REQUIRING`] is why.
                if !self.report_past_requiring(past_requiring, at)
                    && !self.report_formal_law(
                        call,
                        &candidates,
                        &given,
                        (&wanted, &report),
                        (&selected, excluded),
                    )
                {
                    self.report_unjudged(unjudged, at);
                }
                return (self.unselected(given, Form::Named), Type::Unknown);
            }
            Settled::Provisional => {
                if let Some(ty) = selected[0].result().cloned() {
                    self.note_selected((operator, public), &given, &selected, &ty);
                }
            }
            Settled::Elsewhere => {}
        }
        // An argument could not be tried once the function's readings
        // were used up (`REREADS`): the call is then not judged.
        if self.rereads == 0 && given.iter().any(|given| given.by_place) {
            return (self.unselected(given, Form::Named), Type::Unknown);
        }
        let nullable_place = self.nullable_payload(&wanted, at);
        let Some(chosen) = self.one_candidate(
            call,
            &candidates,
            &given,
            (&wanted, &report, nullable_place.is_some()),
            (selected, function_errors, excluded),
        ) else {
            return (self.unselected(given, Form::Named), Type::Unknown);
        };
        self.call_chosen_operator(
            call,
            explicit,
            (chosen, nullable_place),
            given,
            (output.generics, output.type_packs),
        )
    }

    /// GEN-16: reports a rejected selection, but for a cycle an earlier
    /// pass of the call reported.
    fn report_rejected_selection(&mut self, report: Diagnostic) {
        if report.code.as_str() != crate::codes::REQUIRES_CYCLE
            || !cycle_reported(self.results.diagnostics, report.primary)
        {
            self.report_branch_admission(report);
        }
    }

    /// The payload of the nullable place a call at `at` is given to, where
    /// the call does not write that type for its result (GEN-8).
    fn nullable_payload<'w>(&self, wanted: &Wanted<'w>, at: Location) -> Option<&'w Type> {
        match wanted.place {
            Some(Type::Nullable(payload))
                if !wanted.explicit_result && self.modes.designating() != Some(at) =>
            {
                Some(payload.as_ref())
            }
            _ => None,
        }
    }

    /// Calls the selected candidate. `nullable_place` is the payload of the
    /// place that expects a nullable result of the call.
    fn call_chosen_operator(
        &mut self,
        call: OperatorCall<'_, 'a>,
        explicit: Vec<Option<Argument>>,
        (chosen, nullable_place): (Chosen<'a>, Option<&Type>),
        given: Vec<Given>,
        (operator_generics, type_packs): (Vec<Argument>, Vec<hir::TypePackArgument>),
    ) -> (ExprKind, Type) {
        let public = call.public;
        let at = Location::new(self.env.file, call.name.span);
        let unresolved = nullable_place
            .filter(|_| chosen.nullable_result_fallback)
            .map(|payload| {
                self.unresolved_operator_result(
                    (call.name.text.as_ref(), at),
                    public,
                    &given,
                    explicit,
                    bare_result_parameter(public),
                    payload,
                )
            });
        // OPS-2: a candidate is selected; the callbacks read against a
        // reflected public template are part checked now, after their
        // packs and the selection have said whether the call holds.
        self.check_reflected_public_callbacks(public, &given, None);
        let called = self.called_with_result_diagnostic(
            call.operator,
            chosen,
            given,
            operator_generics,
            (Form::Named, at),
            unresolved,
        );
        with_operator_packs(called, type_packs)
    }

    /// GEN-18: a formal function's unknown law is not a guarantee, even in
    /// a body with no type parameters. Reports the call that no candidate
    /// admits for one, and returns whether it did.
    fn report_formal_law(
        &mut self,
        call: OperatorCall<'_, 'a>,
        candidates: &[Candidate<'a>],
        given: &[Given],
        (wanted, report): (&Wanted, &Wanted),
        (selected, excluded): (&[Chosen<'a>], usize),
    ) -> bool {
        let formal_law = self.selection_asks_formal_law(candidates, given);
        if formal_law {
            let at = Location::new(self.env.file, call.name.span);
            self.report_decision((at, None), call.operator, report, given, selected, excluded);
            self.report_branch_admission(self.no_one_candidate(
                (call.name.text.as_ref(), at),
                call.public,
                (given, wanted),
                (!candidates.is_empty(), selected),
            ));
        }
        formal_law
    }

    /// GEN-7b.1, GEN-18b: a candidate may need a law of a formal
    /// function even where the call's argument types are concrete.
    fn selection_asks_formal_law(&self, candidates: &[Candidate<'a>], given: &[Given]) -> bool {
        let program = self.env.program;
        given
            .iter()
            .any(|argument| argument.function_parameter().is_some())
            && candidates.iter().any(|(module, declaration, _)| {
                crate::laws::writes_predicate(
                    program,
                    &program.modules[*module].declarations[*declaration],
                )
            })
    }

    /// GEN-19b: a written call with a constant name reports at that name.
    fn missing_written_member(
        &mut self,
        call: OperatorCall<'_, 'a>,
        given: &[Given],
    ) -> Option<Diagnostic> {
        let operator = call.operator;
        let named = [operator.declaration];
        let (_, _, name) = self.projection_operands(
            call.list.view(),
            CoreName::GetAttr,
            (operator.module, &named),
        )?;
        let crate::values::member_calls::MemberName::Field(field) = self.member_name(name)? else {
            return None;
        };
        let base = given
            .iter()
            .find(|arg| arg.key.public_parameter(call.public) == Some(0))?;
        let report = self.missing_read(&base.value, &field, name.at())?;
        (report.code.as_str() == codes::MEMBER_UNKNOWN).then_some(report)
    }

    /// The one candidate of those `selected` that the call takes. None
    /// where there is not one, or it cannot be called, which is reported.
    fn one_candidate(
        &mut self,
        call: OperatorCall<'_, 'a>,
        candidates: &[Candidate<'a>],
        given: &[Given],
        (wanted, report, nullable_place): (&Wanted, &Wanted, bool),
        (mut selected, function_errors, excluded): (
            Vec<Chosen<'a>>,
            crate::values::candidates::Failure,
            usize,
        ),
    ) -> Option<Chosen<'a>> {
        let OperatorCall {
            name,
            operator,
            public,
            expected,
            ..
        } = call;
        let at = Location::new(self.env.file, name.span);
        // GEN-8: retain a real selection before any diagnostic-only retry.
        if selected.len() == 1 {
            self.report_decision((at, None), operator, report, given, &selected, excluded);
        }
        if selected.is_empty() && function_errors.is_empty() && nullable_place {
            // A nonfallible bare candidate may have no place-based
            // binding even for admission. Try the payload only to
            // diagnose an otherwise valid call.
            selected.extend(self.nullable_result_candidate(operator, candidates, given, wanted));
        }
        if selected.len() != 1 {
            // GEN-5: "the requested output before inputs". Where what
            // the place expects is not known, it may be what tells tied
            // candidates apart: the `make()` of `[make()]` given to a
            // `list<i64>`. The tie is then not reported, and the call
            // has no type.
            if selected.len() > 1 && expected.is_some_and(no_context) {
                return None;
            }
            if selected.is_empty() && !function_errors.is_empty() {
                self.report_failure(function_errors);
                return None;
            }
            self.report_decision((at, None), operator, report, given, &selected, excluded);
            let missing = if selected.is_empty() {
                self.missing_written_member(call, given)
            } else {
                None
            };
            let diagnostic = missing.unwrap_or_else(|| {
                let diagnostic = self.no_one_candidate(
                    (name.text.as_ref(), at),
                    public,
                    (given, wanted),
                    (!candidates.is_empty(), &selected),
                );
                // GEN-5 A6: a candidate for a generic result also has
                // to satisfy the operator's own condition.
                if selected.is_empty()
                    && let Some(condition) = function_errors.public_condition
                {
                    diagnostic.with_related(condition, "the operator's requires condition")
                } else {
                    diagnostic
                }
            });
            let diagnostic = if selected.is_empty() {
                let of = (operator.module, operator.declaration);
                let diagnostic = self.with_law_note(diagnostic, of, public, given);
                self.with_missing_settings(diagnostic, operator, candidates, (given, wanted))
            } else {
                diagnostic
            };
            if self.uses_generic_field(given, wanted.place)
                || selected.is_empty() && self.selection_asks_formal_law(candidates, given)
            {
                self.report_branch_admission(diagnostic);
            } else {
                self.results.diagnostics.emit(diagnostic);
            }
            return None;
        }
        let chosen = selected.pop()?;
        if let Some(diagnostic) = self.selection_fault(&chosen, at) {
            self.results.diagnostics.emit(diagnostic);
            return None;
        }
        Some(chosen)
    }

    /// Check the operator's public reflected keys and conditions
    /// (GEN-4, GEN-17), and bind an unresolved generic its `requires`
    /// states from the reflected packs (GEN-10).
    /// OPS-2, GEN-10, FN-17: the part check of each callback given to a
    /// public parameter whose function type reflects a pack, read with
    /// its check deferred ([`Typer::read_operator_arguments`]) so that
    /// the pack's count and inputs are reported first; it runs once the
    /// reflected call holds and a candidate is selected. A callback read
    /// again under a candidate's template (`by_function`) is checked
    /// where it is read again. Where a sibling's pack rejects the call,
    /// `fitting` holds the positions of the callbacks whose own packs
    /// hold: only those are checked.
    fn check_reflected_public_callbacks(
        &mut self,
        public: &Signature,
        given: &[Given],
        fitting: Option<&[usize]>,
    ) {
        for (index, argument) in given.iter().enumerate() {
            if argument.by_function
                || argument.by_place
                || fitting.is_some_and(|fitting| !fitting.contains(&index))
            {
                continue;
            }
            if reflected_callback(public, argument) {
                self.check_selected_callback(&argument.value);
            }
        }
    }

    /// A diagnostic trial runs the selected call's own checks first.
    /// Its provisional type creates neither a store key use nor an
    /// instance when the result remains unresolved.
    pub(in crate::values) fn called_with_result_diagnostic(
        &mut self,
        operator: OperatorRef,
        chosen: Chosen,
        given: Vec<Given>,
        operator_generics: Vec<Argument>,
        form: (Form, Location),
        unresolved: Option<Diagnostic>,
    ) -> (ExprKind, Type) {
        let reported = self.results.diagnostics.len();
        let (mut kind, ty) = self.called(operator, chosen, given, operator_generics, form);
        if let Some(diagnostic) = unresolved
            && let ExprKind::Call { callee, .. } = &mut kind
        {
            if self.results.diagnostics.len() == reported && !open(&ty) {
                self.results.diagnostics.emit(diagnostic);
            }
            *callee = Callee::Unread;
            return (kind, Type::Unknown);
        }
        (kind, ty)
    }

    /// The result parameter and its written position belong to the
    /// public operator, even when the candidate calls it another name.
    pub(in crate::values) fn unresolved_operator_result(
        &self,
        (name, at): (&str, Location),
        public: &Signature,
        given: &[Given],
        mut found: Vec<Option<Argument>>,
        parameter: Option<usize>,
        payload: &Type,
    ) -> Diagnostic {
        let Some(index) = parameter else {
            return error(
                Category::Type,
                codes::GENERIC_UNRESOLVED,
                at,
                format!(
                    "this call of `{name}` leaves its result type unresolved in a nullable place"
                ),
                "GEN-8",
            );
        };
        let parameter = &public.generics[index].name;
        let diagnostic = error(
            Category::Type,
            codes::GENERIC_UNRESOLVED,
            at,
            format!("this call of `{name}` leaves `{parameter}` unresolved in a nullable place"),
            "GEN-8",
        );
        self.infer_operator_inputs(public, &mut found, &public_inputs(public, given));
        // GEN-8b: a named pack takes no written argument.
        let mut before = public.written_generics();
        before.retain(|&slot| slot < index);
        let prefix: Option<Vec<_>> = before
            .iter()
            .map(|&slot| match found[slot].as_ref()? {
                Argument::Type(ty) if !whole(ty) => None,
                Argument::Constant(value) if matches!(value.value, ConstantValue::Unknown) => None,
                argument => Some(argument.to_string()),
            })
            .collect();
        let Some(mut arguments) = prefix else {
            return diagnostic.with_note(format!(
                "write `{parameter}` as generic argument {} of `{name}`",
                before.len() + 1
            ));
        };
        arguments.push(payload.to_string());
        let plain = arguments.join(", ");
        arguments[before.len()] = Type::Nullable(Box::new(payload.clone())).to_string();
        let optional = arguments.join(", ");
        diagnostic.with_note(format!(
            "write the type argument, `{name}<{optional}>(...)` or `{name}<{plain}>(...)`"
        ))
    }
}

/// GEN-6/17: public defaults keep the operator's resolved pack metadata,
/// independently of the chosen candidate's own generic packs.
fn with_operator_packs(
    (mut kind, ty): (ExprKind, Type),
    packs: Vec<hir::TypePackArgument>,
) -> (ExprKind, Type) {
    if !packs.is_empty()
        && let ExprKind::Call {
            callee:
                Callee::Candidate {
                    operator_type_packs,
                    ..
                }
                | Callee::Required {
                    operator_type_packs,
                    ..
                },
            ..
        } = &mut kind
    {
        *operator_type_packs = packs;
    }
    (kind, ty)
}

/// GEN-8. In `get<i64?>(global_state, key)` the call writes the type
/// of the bare result parameter of `get<V, S, K>(store: S, key: K) -> V`.
fn writes_result_type(public: &Signature, explicit: &[Option<Argument>]) -> bool {
    bare_result_parameter(public)
        .is_some_and(|index| matches!(explicit[index], Some(Argument::Type(_))))
}

/// True where `argument` is given for a parameter of `public` whose
/// template reflects a named pack (GEN-17).
fn reflected_callback(public: &Signature, argument: &Given) -> bool {
    argument.key.public_parameter(public).is_some_and(|slot| {
        matches!(&public.parameters[slot].ty, Type::Function(template)
            if template.named_pack.is_some())
    })
}

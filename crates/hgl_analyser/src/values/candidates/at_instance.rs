//! The choice of a candidate made again in one instance of the generic
//! declaration that the call is written in (GEN-5, GEN-7), and the result
//! fitted there. Part of [`super`], whose selection it asks with the
//! instance's types.

use super::*;

impl<'a> Typer<'a> {
    /// The candidate the call `selecting` selects in one instance of the
    /// generic declaration it is written in, read with what the
    /// instance gives that declaration's generic parameters
    /// ([`super::super::Env::instance`]). `values` is each argument's value in the
    /// instance, in the order written, where the call is to be built;
    /// without them each is the value the generic body read, of its type
    /// in the instance.
    ///
    /// GEN-5: "Select exactly one most-specific admitted candidate ...
    /// No match rejects; tied most-specific candidates are ambiguous."
    pub(in crate::values) fn select_at_instance(
        &mut self,
        selecting: &Selecting,
        arguments: &[(Location, Argument)],
        packs: &PackTypes<'_>,
        values: Option<Vec<Expr>>,
    ) -> AtInstance<'a> {
        let own: Vec<Location> = arguments.iter().map(|(at, _)| *at).collect();
        let map: Vec<(Location, &Argument)> = arguments
            .iter()
            .map(|(at, argument)| (*at, argument))
            .collect();
        // GEN-17: a reflected member supplies its concrete type before
        // the requested result and operands are matched against candidates.
        let in_place = |ty: &Type| placed(packs.project(ty, &map).unwrap_or(Type::Unknown), &own);
        self.select_with_types(selecting, (arguments, packs), values, &in_place)
    }

    /// Select against a concrete instance or against one combination of
    /// the declaration's stated requirements (GEN-5, GEN-7). `project` puts
    /// `arguments` and `packs` in place.
    pub(in crate::values) fn select_with_types(
        &mut self,
        selecting: &Selecting,
        (arguments, packs): (&[(Location, Argument)], &PackTypes<'_>),
        values: Option<Vec<Expr>>,
        project: &impl Fn(&Type) -> Type,
    ) -> AtInstance<'a> {
        self.modes.select_in_composition(selecting.graph);
        let operator = selecting.operator;
        let program = self.env.program;
        let Some(Detail::Callable(public)) = program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return AtInstance::Untold;
        };
        let candidates = self.value_candidates(operator);
        if unreadable(public, &candidates) {
            return AtInstance::Untold;
        }

        // GEN-5, GEN-7 D2, TYPE-18: a member can settle a query in
        // either an operand or the result requested of the candidate.
        let resolve = |ty| {
            if self.modes.trying_member() {
                program.resolve_instance_type(ty)
            } else {
                ty
            }
        };
        let in_place = |ty: &Type| resolve(project(ty));
        let mut values = values.map(Vec::into_iter);
        let instance: Vec<_> = arguments.iter().map(|(at, value)| (*at, value)).collect();
        // TYPE-25.7: a type argument can stand in a key of the candidate.
        let argument_in_place = |value: &Argument| match value {
            Argument::Type(ty) => Argument::Type(packs.place_argument(ty, &instance, |ty| {
                in_place(&substitute_within(ty, &instance))
            })),
            value => crate::instance::placed(value, &instance),
        };
        let mut given: Vec<Given> = selecting
            .arguments
            .iter()
            .cloned()
            .map(|mut given| {
                // GEN-7e, GEN-8: an inferred brace schema still lets the
                // candidate type the literal. A written symbolic aggregate
                // needs its entries read in the projected type even when
                // the candidate takes any (EXPR-5).
                let mut fixed_aggregate = false;
                if let Some(schema) = &given.explicit {
                    let projected = in_place(schema);
                    if super::super::fit::aggregate_pattern(&projected) {
                        if names_parameter(schema) && !given.by_place {
                            given.by_place = super::super::fit::has_any_slot(&projected);
                            fixed_aggregate = !given.by_place;
                        }
                    } else {
                        given.by_place = false;
                    }
                    given.explicit = Some(projected);
                }
                given.spelled = given.spelled.as_ref().map(in_place);
                given.alone = given.alone.as_ref().map(in_place);
                // Without the instance's own value, retain the reading made
                // in the generic body and substitute its argument's type.
                given.gives_on = given.function_parameter();
                given.value = values
                    .as_mut()
                    .and_then(Iterator::next)
                    .map(|value| Expr {
                        ty: resolve(value.ty),
                        ..value
                    })
                    .unwrap_or_else(|| Expr {
                        ty: in_place(&given.value.ty),
                        ..given.value.clone()
                    });
                // GEN-13b: a type-only trial leaves the value symbolic.
                if let Some(at) = self.listed_value(&given.value)
                    && let Some((_, argument)) = arguments.iter().find(|(slot, _)| *slot == at)
                {
                    given.value.ty = match argument {
                        Argument::Type(ty) => ty.clone(),
                        Argument::Constant(value) => {
                            crate::constant::given_type(program, &value.value).unwrap_or(Type::Hole)
                        }
                        Argument::NoResult => Type::Unknown,
                    };
                }
                // GEN-7b, FN-17: a formal callback already has the
                // projected type. Rereading its name loses that projection.
                let formal = matches!(&given.value.kind, ExprKind::StaticCallable(target)
                    if matches!(target.as_ref(), Callee::Parameter { .. }));
                given.retried &= given.by_function && !formal || fixed_aggregate;
                if let Some(callback) = &mut given.dependent_callback {
                    if let Type::Function(template) =
                        in_place(&Type::Function(Box::new(callback.template.clone())))
                    {
                        callback.template = *template;
                    }
                    for (_, value) in &mut callback.substitutions {
                        *value = argument_in_place(value);
                    }
                    if let Some(call) = &mut callback.call {
                        for value in call.found.iter_mut().flatten() {
                            *value = argument_in_place(value);
                        }
                    }
                }
                given
            })
            .collect();
        // GEN-7: select with the instance's inputs and the actual output
        // request. The provisional candidate supplied the type used to
        // check the generic body.
        let place = selecting
            .place
            .as_ref()
            .or_else(|| {
                selecting
                    .result_read
                    .as_ref()?
                    .expected
                    .as_ref()
                    .map(|(ty, _)| ty)
            })
            .map(in_place);
        // GEN-5c.5, GEN-7: project only what was written. Inferred public
        // arguments cannot request a listed output.
        let said = selecting.said.as_ref().map(|written| {
            written
                .iter()
                .map(|slot| slot.as_ref().map(argument_in_place))
                .collect::<Vec<_>>()
        });
        let Ok(among) = super::super::requirements::projected_results(
            program,
            &selecting.result_sets,
            &in_place,
        ) else {
            return AtInstance::Rejected(crate::key_types::storage_limit(selecting.name));
        };
        let wanted = Wanted {
            named_spread: None,
            said: said.as_deref(),
            place: place.as_ref(),
            among,
            explicit_result: selecting.explicit_result,
            lifted: (selecting.lifted.as_ref()).map(|lifted| lifted.project(in_place)),
            callback: None,
        };
        let past_requiring = self.solver.past_requiring();
        let cycles_before = self.solver.cycles();
        let diagnostics_before = self.results.diagnostics.len();
        // TIME-1, ERR-12: an instance reads operands again with no hook and
        // no guards around them.
        if self.modes.hook().is_none() && !selecting.graph {
            for given in &given {
                self.keep_guarded_reads(&given.value);
            }
        }
        let ((mut selected, untold), unjudged) = self.with_call_requirements(
            operator,
            &given,
            &wanted,
            selecting.name,
            |typer, frame| typer.admitted(operator, &candidates, &given, &wanted, frame),
        );
        // GEN-16: a cycle found under this call's test is its rejection
        // (`requires.cycle` at the call): the call is not judged
        // further, and no candidate is said to be missing. The report
        // the test emitted at the call is taken out and returned, so
        // the trial's caller reports it after its rollback, and a
        // caller with no rollback reports it once.
        if self.solver.cycles() > cycles_before {
            // The report this test emitted at the call, among its own
            // diagnostics alone: one an earlier pass of the same call
            // reported is left where it stands, and nothing below a
            // mark this trial's caller took is disturbed.
            let emitted = self.results.diagnostics.as_slice()[diagnostics_before..]
                .iter()
                .position(|earlier| {
                    earlier.code == hgl_diagnostics::Code::Catalogued(crate::codes::REQUIRES_CYCLE)
                        && earlier.primary.file == selecting.name.file
                        && earlier.primary.span.start == selecting.name.span.start
                });
            let report = emitted
                .map(|offset| self.results.take_diagnostic(diagnostics_before + offset))
                .unwrap_or_else(|| {
                    super::super::requirements::cycle(
                        self.env.program,
                        operator,
                        selecting.name,
                        None,
                    )
                });
            return AtInstance::Rejected(report);
        }
        // GEN-7b: in a trial, one candidate known to take the call admits it,
        // though a parameter the `requires` does not list is still open.
        let untold = untold && !(self.modes.trying_member() && selected.len() == 1);
        if untold || self.rereads == 0 && given.iter().any(|given| given.by_place) {
            // GEN-13: a requirement tested past [`REQUIRING`] is why.
            if untold
                && let Some(report) = self.past_requiring_since(past_requiring, selecting.name)
            {
                return AtInstance::Rejected(report);
            }
            // GEN-3: so is a condition this compiler cannot judge.
            if untold && let Some(unjudged) = unjudged {
                return AtInstance::Rejected(super::super::requirements::unjudged_candidate(
                    program,
                    unjudged,
                    selecting.name,
                ));
            }
            return AtInstance::Untold;
        }
        if selected.len() == 1
            && let Some(chosen) = selected.pop()
        {
            if let Some(diagnostic) = self.selection_fault(&chosen, selecting.name) {
                return AtInstance::Rejected(diagnostic);
            }
            // Keep an already typed expression where it still fits its
            // place. Its HIR can contain local declarations and nested
            // calls that the instance walk specializes in turn. A trial of
            // a stated membership has no such expression: its argument
            // written out is read again as the parameter (GEN-3, GEN-7).
            for ((given, &place), written) in given
                .iter_mut()
                .zip(&chosen.bound)
                .zip(&selecting.arguments)
            {
                if !given.by_function {
                    // EXPR-9: the public type controls selection, but the
                    // literal itself can still have its preliminary type.
                    let read = &given.value.ty;
                    given.retried |= (written.by_place || given.by_place)
                        && parameter_type(&chosen.taken, &chosen.type_packs, place)
                            .is_some_and(|ty| ty != read || !whole(read));
                }
            }
            return AtInstance::Selected(Box::new(chosen), given, place);
        }
        if let Err(report) = self.dictionary_get_fallback(operator, public, &candidates, &given) {
            return AtInstance::Rejected(*report);
        }
        // Named as the operator is declared: a symbol stands for it.
        let name = &program.modules[operator.module].declarations[operator.declaration].name;
        let (sites, found) = (
            (name.as_str(), selecting.name),
            (!candidates.is_empty(), &*selected),
        );
        let mut report = self.no_one_candidate(sites, public, (&given, &wanted), found);
        if selected.is_empty() {
            let of = (operator.module, operator.declaration);
            report = self.with_law_note(report, of, public, &given);
            report = self.with_missing_settings(report, operator, &candidates, (&given, &wanted));
        }
        AtInstance::Rejected(report)
    }

    /// Fits `value` to `place`, what a graph gives out: its result, or
    /// the output an adaptor assigns (SVC-10).
    pub(in crate::values) fn fit_result(
        &mut self,
        value: Expr,
        result: &Type,
        place: &str,
    ) -> Expr {
        if self.modes.graph() && self.reject_window_publication(&value, result) {
            return Expr::unsettled(ExprKind::Unread, Type::Unknown, value.at);
        }
        // A graph may already admit the provisional connection, while
        // a nullable result still decides how it reads the selected call.
        if self.modes.graph() && matches!(result, Type::Nullable(_)) {
            self.record_result_read(&value, Some((result, place)));
        }
        // A projected field can be known nullable before its inferred
        // constructor arguments decide the payload. The graph instance
        // fits that result once the payload and category settle (EXPR-5).
        if self.modes.graph()
            && self.modes.hook().is_none()
            && matches!(&value.ty, Type::Nullable(payload) if payload.is_untold())
            && self.category(&value) == ValueCategory::Unsettled
        {
            return value;
        }
        self.fit_input(value, result, place)
    }
}

impl<'a> Typer<'a> {
    /// The rejection of the call `selecting` in the instance being read
    /// where a generic option it gives, worked out from the generic
    /// body's own parameters, has no value there: `K: (M *
    /// 4611686018427387904)` at `M = 4`. ERR-9: "Failure during argument
    /// evaluation precedes later admission checks"; GEN-8: what a call
    /// gives a generic value parameter is a compile-time constant, "Any
    /// other rejects". It points at the option in the generic body, and at the
    /// operator's name for one within a type argument.
    pub(in crate::values) fn option_fails(&mut self, selecting: &Selecting) -> Option<Diagnostic> {
        // In composition the candidates are the temporal ones too (GEN-5).
        self.modes.select_in_composition(selecting.graph);
        let operator = selecting.operator;
        let program = self.env.program;
        let own: Vec<Location> = self.env.instance().iter().map(|(at, _)| *at).collect();
        let given = |at: Location| {
            self.env
                .instance()
                .iter()
                .find(|(declared, _)| *declared == at)
                .and_then(|(_, given)| match given {
                    Argument::Constant(given) => Some(given.value.clone()),
                    Argument::Type(_) | Argument::NoResult => None,
                })
        };
        for Given { key, node, .. } in &selecting.arguments {
            let (Key::Generic(name), Some(node)) = (key, node) else {
                continue;
            };
            // GEN-7l, ERR-9: retain the operation until we have checked
            // it. Reading with the instance already in place loses both
            // the parameter reference and the cause of a failed operation.
            let Ok(read) = self.typed_written_value(node.view(), None) else {
                continue;
            };
            let value = read.value;
            if !value.names_one_of(&own) || matches!(value, ConstantValue::Parameter { .. }) {
                continue;
            }
            let map: Vec<(Location, &Argument)> = (self.env.instance().iter())
                .map(|(at, argument)| (*at, argument))
                .collect();
            let value = crate::substitution::operand_types_placed(value, &map);
            let known = (program, self.constants_at(node.view()));
            let Some(unvalued) = crate::constant::unvalued_when_given(
                &value,
                &given,
                known,
                Some(crate::values::part_equalities::compare_constants),
            ) else {
                continue;
            };
            let (code, why) = unvalued.for_a_call();
            let operator_name =
                &program.modules[operator.module].declarations[operator.declaration].name;
            return Some(unvalued.placed_in(error(
                Category::Type,
                code,
                Location::new(self.env.file, node.span()),
                format!(
                    "`{name}` of `{operator_name}` is a generic value parameter, and what it is \
                     given, `{}`, {why}",
                    constant_text(node)
                ),
                "GEN-8",
            )));
        }
        // GEN-7l, TYPE-10: the same for a constant within a type it writes,
        // `list<i64, 10 // N>` at `N = 0`.
        let map: Vec<(Location, &Argument)> = (self.env.instance().iter())
            .map(|(at, argument)| (*at, argument))
            .collect();
        let name = &program.modules[operator.module].declarations[operator.declaration].name;
        (selecting.said.iter().flatten().flatten()).find_map(|written| match written {
            Argument::Type(ty) => crate::values::sizes::argument_size(
                program,
                ty,
                &map,
                (selecting.name, name.as_str()),
            ),
            Argument::Constant(_) | Argument::NoResult => None,
        })
    }
}

/// What a call selected for each instance ([`Selecting`]) selects in one
/// instance ([`Typer::select_at_instance`]).
pub(in crate::values) enum AtInstance<'a> {
    /// The one most-specific candidate admitted, the call's arguments as
    /// it takes them, and the output it was asked for (GEN-8).
    Selected(Box<Chosen<'a>>, Vec<Given>, Option<Type>),
    /// None is admitted, or more than one most-specific candidate is
    /// admitted equally: the report, at the call's operator.
    Rejected(hgl_diagnostics::Diagnostic),
    /// Which candidates admit it is not told, as it is not where the
    /// call is written with those types: a constant a condition
    /// compares that this compiler does not work out. The call is not
    /// judged.
    Untold,
}

/// `signature`, a generic declaration's, as one instance of it reads its
/// body: what `map` gives each generic parameter put in place in its
/// parameters, its result, and the type of each generic value
/// parameter, `N` of `<T, const N: T>` a `bool` where `T` is (GEN-13).
/// The generic parameters stay, each where it is declared, so that a
/// generic value parameter read as a value is still known by name.
pub(crate) fn in_instance(signature: &Signature, map: &[(Location, &Argument)]) -> Signature {
    Signature {
        generics: signature
            .generics
            .iter()
            .map(|generic| GenericParameter {
                kind: match &generic.kind {
                    GenericKind::Value(ty) => GenericKind::Value(substitute_within(ty, map)),
                    other => other.clone(),
                },
                ..generic.clone()
            })
            .collect(),
        parameters: signature
            .parameters
            .iter()
            .map(|parameter| crate::types::Parameter {
                ty: substitute_within(&parameter.ty, map),
                ..parameter.clone()
            })
            .collect(),
        result: bind_result(signature.result.as_ref(), map)
            .map(|result| substitute_within(result, map)),
        reference: signature.reference,
    }
}

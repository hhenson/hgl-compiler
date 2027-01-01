//! Whether one candidate, as a trial takes it, admits the call: its result
//! and each argument fit, and its `requires` holds (GEN-3, GEN-5, GEN-6).
//! Part of [`super`], which tries the candidates and ranks those admitted.

use super::*;
use crate::values::read_state::ExpressionFit;
use crate::values::trial::Trial;

/// GEN-3: a guard can be judged once its ordinary arguments, pack entries
/// and the options it names are all known.
fn guard_inputs_known(
    taken: &TakenCandidate<'_>,
    facts: &GuardFacts,
    option_names: &[String],
) -> bool {
    let signature = &taken.signature;
    let generics = &taken.generics;
    let type_packs = &taken.type_packs;
    // A pack's own argument says nothing of it: the
    // types it takes are in `type_packs`.
    let one = signature.generics.iter().zip(generics);
    one.filter(|(generic, _)| !matches!(generic.kind, GenericKind::Pack { .. }))
        .all(|(_, given)| super::super::requirements::all_known(std::slice::from_ref(given)))
        && type_packs.iter().all(|pack| {
            pack.types
                .iter()
                .all(|ty| whole(ty) && !names_parameter(ty))
        })
        && option_names.iter().all(|name| {
            facts.options.iter().any(|(option, _, value)| {
                option == name && super::super::requirements::resolved_default_constant(value)
            })
        })
}

impl<'a> Typer<'a> {
    /// Whether a candidate as `taken` gives what the call asks: a success it
    /// guarantees, the group's reading, and the callback's signature.
    pub(super) fn fits_request(
        &mut self,
        reading: &AdmissionReading<'_, 'a>,
        tried: &BoundCandidate<'_, 'a>,
        taken: &TakenCandidate<'a>,
    ) -> bool {
        let (given, bound) = (&*tried.given, &taken.bound[..]);
        if let Some(result) = not_null(reading.success)
            && !tried.candidate.kind.candidate().is_some_and(|(role, _)| {
                guarantees_success(reading.public, &taken.signature, role, result)
            })
        {
            return false;
        }
        if !reading.group.fits_reading(
            self.env.program,
            given,
            bound,
            &taken.signature,
            &taken.type_packs,
        ) {
            return false;
        }
        // FN-17: a function reference supplies a signature.
        // Contextual operand or result reads do not make it fit.
        reading.wanted.callback.as_ref().is_none_or(|callback| {
            // GEN-6d: the payload guides inference, but the receiver sees
            // the full result even for a reflected pack (FN-17, FN-19).
            let requested = reading.success.or(reading.wanted.place);
            let promised = requested.and_then(|requested| {
                callback_result(
                    reading.public,
                    &taken.signature,
                    tried.candidate.kind.role()?,
                    requested,
                )
            });
            let result = promised.as_ref();
            callback.matches(&taken.signature, (given, bound), requested, result)
                && callback.receiver_admits(
                    self,
                    (reading.operator, reading.public),
                    promised,
                    (
                        (tried.module, tried.declaration, &taken.signature),
                        &taken.generics,
                        &taken.type_packs,
                    ),
                )
        })
    }

    /// The arguments whose result a candidate as `taken` takes (ERR-15). One
    /// made a success is given whole (GEN-5f, condition 4).
    pub(super) fn result_reads(
        &self,
        tried: &BoundCandidate<'_, 'a>,
        taken: &TakenCandidate<'a>,
    ) -> Vec<usize> {
        (tried.given)
            .iter()
            .zip(&taken.bound)
            .enumerate()
            .filter_map(|(position, (given, &place))| {
                let ty = parameter_type(&taken.signature, &taken.type_packs, place)?;
                (!given.by_place
                    && given.explicit.is_none()
                    && (given.reads_child()
                        || matches!(given.ty(), Type::Result { .. })
                            && (self.taken_given(ty, given))
                                .is_some_and(|form| form != Taken::Success)))
                .then_some(position)
            })
            .collect()
    }

    /// GEN-5 A3 to A5, GEN-6, UNIT-8: whether `signature`, the candidate
    /// as the call takes it, fits the call before its `requires` is told:
    /// its result fits the place and the operator's own requirement of
    /// it, each supplied argument fits its parameter, and each parameter
    /// left out has a default or was declared nullable.
    /// [`Typer::admits_call`] asks this first; a nested tie asks it of the
    /// call once read (#1886). With `lacking` a setting left out does not
    /// refuse the candidate, and is told there.
    pub(in crate::values) fn fits_call(
        &mut self,
        (module, candidate, written, signature): (usize, &Declaration, &Signature, &Signature),
        (operator, public): (OperatorRef, &Signature),
        type_packs: &[hir::TypePackArgument],
        (given, bound, wanted): (&[Given], &[Place], &Wanted),
        (widening, converting, requirement_probe): (bool, bool, bool),
        lacking: Option<&RefCell<Vec<usize>>>,
    ) -> Result<bool, crate::type_values::TypeStorageLimit> {
        if core_dictionary_fallback(self.env.program, module, candidate, signature)
            && !exact_dictionary_fallback(signature, given, bound)
        {
            return Ok(false);
        }
        let value_candidate = candidate.kind.role() == Some(Role::Value);
        let temporal = candidate.kind.role() == Some(Role::Temporal);
        // GEN-5c, condition 4: a candidate that guarantees the success of
        // the result its operator declares is asked for that alone. One
        // that gives the result is asked as any other is.
        let connection = OutputForm::Connection {
            makes_success: matches!(signature.result, Some(Type::Result { .. }))
                || !matches!(not_null(public.result.as_ref()), Some(Type::Result { .. })),
        };
        let form = match self.output_form(temporal, given, requirement_probe) {
            OutputForm::Connection { .. } => connection,
            form => form,
        };
        // FN-3, FN-6, GEN-5c: only an unlifted value call can supply
        // the constant payload of a requested atomic connection.
        let admits_as =
            |form| self.candidate_result_admits(wanted, signature.result.as_ref(), form);
        let as_value = admits_as(form);
        // GEN-7, FN-6: a connection that only an instance gives lifts the
        // call there, and its place then takes a connection. Each instance
        // selects again.
        let as_connection = !as_value
            && form == OutputForm::Value
            && value_candidate
            && given.iter().any(|arg| self.category_waits(&arg.value))
            && admits_as(connection);
        if as_connection {
            self.results.defer_type_fit();
        }
        let result_fits = as_value
            || as_connection
            || value_candidate
                && !requirement_probe
                && self.in_composition()
                && wanted.callback.is_none()
                && wanted.lifted.is_none()
                && !wanted.explicit_result
                && matches!((wanted.place.map(Type::omission_removed), signature.result.as_ref()), (Some(Type::Atomic(payload)), Some(result)) if self.result_meets(payload, result, OutputForm::Value))
                && given
                    .iter()
                    .all(|arg| self.category(&arg.value) == ValueCategory::Value);
        // The operator's own requirement of its result.
        if !result_fits || !wanted.lists_result(signature.result.as_ref()) {
            return Ok(false);
        }
        // Match each supplied argument, including every entry a pack captures.
        for (given, &place) in given.iter().zip(bound) {
            if place == Place::OperatorGeneric {
                continue;
            }
            let projected = self.tuple_argument_type(signature, type_packs, place);
            let ty = projected
                .as_ref()
                .or_else(|| argument_place_type(signature, type_packs, place));
            let Some(ty) = ty else {
                return Ok(false);
            };
            // GEN-5d, GEN-16: a text conversion may take an existing
            // optional delta, but its parameter cannot create one by
            // contextualising the operand (TYPE-14, TYPE-16g).
            if let Type::Delta(inner) = ty
                && (matches!(inner.as_ref(), Type::Nullable(_))
                    || matches!(inner.as_ref(), Type::Atomic(t) if matches!(t.as_ref(), Type::Nullable(_))))
                && place == Place::Parameter(0)
                && signature.result == Some(Type::Scalar(Scalar::Str))
                && Some(operator.module) == self.env.program.core()
                && self.env.program.modules[operator.module].declarations[operator.declaration].name
                    == "convert"
                && given.ty() != ty
            {
                return Ok(false);
            }
            if !self.candidate_argument_admits(
                given,
                place,
                ty,
                (widening, converting),
                value_candidate,
                place
                    .parameter()
                    .is_some_and(|index| signature.parameters[index].constant),
            ) {
                return Ok(false);
            }
        }
        if widening
            && !self.dependent_values_agree(public, (signature, type_packs), given, bound, wanted)
        {
            return Ok(false);
        }
        let packs_fit = signature
            .parameters
            .iter()
            .enumerate()
            .filter(|(_, parameter)| parameter.pack.is_some())
            .all(|(index, parameter)| {
                let bounds = pack_bounds(parameter, &signature.generics, None);
                if wanted.named_spread.is_some()
                    && let Some(pack) = packs::forwarded(signature, type_packs, index)
                {
                    let widths = self.call_pack_widths(pack);
                    return super::super::unification::widths_fit(widths, bounds);
                }
                let count = bound
                    .iter()
                    .filter(|place| place.parameter() == Some(index))
                    .count() as u64;
                super::super::unification::widths_fit((count, Some(count)), bounds)
            });
        let mut left_out = Vec::new();
        if !packs_fit
            || !self.candidate_inputs_supplied(
                (signature, written),
                (operator, public),
                (given, bound, Some(wanted)),
                wanted
                    .callback
                    .as_ref()
                    .and_then(|callback| callback.reflected),
                &mut |index| {
                    let setting = lacking.is_some() && signature.parameters[index].configuration;
                    if setting {
                        left_out.push(index);
                    }
                    setting
                },
            )
        {
            return Ok(false);
        }
        if let Some(lacking) = lacking {
            *lacking.borrow_mut() = left_out;
        }
        // Only an otherwise fitting candidate can be unjudged by this walk.
        let holds_connection = requirement_probe
            && value_candidate
            && super::super::held::candidate_holds_connection(
                self.env.program,
                signature,
                bound.iter().filter_map(|&place| match place {
                    Place::Pack(..) => parameter_type(signature, type_packs, place),
                    _ => None,
                }),
            )?;
        Ok(!holds_connection)
    }

    /// True when the candidate `signature`, of an operator whose public
    /// signature is `public`, admits a call that gives it `given` and of
    /// which `wanted` is expected (GEN-5). With `widening`, an integer
    /// literal is admitted where an `f64` is taken (EXPR-5). A
    /// requirement probe takes the requested result as written, so no
    /// candidate's implicit result or nullable read admits it (GEN-16).
    pub(super) fn admits_call(
        &mut self,
        (candidate, written, taken): (&Declaration, &Signature, &TakenCandidate<'_>),
        (operator, public, refused): (OperatorRef, &Signature, bool),
        (module, declaration): (usize, usize),
        (given, bound, wanted): (&[Given], &[Place], &Wanted),
        (widening, converting, options): (bool, bool, AdmissionOptions<'_>),
        guard: &mut Option<Box<GuardFacts>>,
    ) -> Admits {
        let requirement_probe = options.requirement_probe;
        let signature = taken.signature.as_ref();
        let generics = taken.generics.as_slice();
        let type_packs = taken.type_packs.as_slice();
        let listed = wanted.lists_result(signature.result.as_ref());
        // GEN-5 A6: a listed-result mismatch can be caused by the public
        // condition itself. Check the other fit constraints for attribution.
        let independent =
            (refused && !listed && options.public_condition.is_some()).then(|| Wanted {
                among: None,
                lifted: wanted.lifted.clone(),
                ..*wanted
            });
        match self.fits_call(
            (module, candidate, written, signature),
            (operator, public),
            type_packs,
            (given, bound, independent.as_ref().unwrap_or(wanted)),
            (widening, converting, requirement_probe),
            options.lacking,
        ) {
            Ok(true) => {}
            Ok(false) => return Admits::Misfit,
            Err(_) if independent.is_some() => return Admits::Misfit,
            Err(_) => return Admits::storage_limited((module, declaration), candidate.at),
        }
        // GEN-2d, GEN-5: only a fitting call needs the public guard.
        // Its refusal skips the candidate's own guard.
        if refused {
            if let Some(site) = options.public_condition
                && let Some(condition) = self.env.program.modules[operator.module].declarations
                    [operator.declaration]
                    .requirement(self.env.program)
            {
                site.set(Some(condition.at()));
            }
            return if listed {
                Admits::PublicRefusal
            } else {
                Admits::Misfit
            };
        }
        let operator =
            &self.env.program.modules[operator.module].declarations[operator.declaration];
        // ERR-9: after A1–A5, a failed dependent option belongs to
        // this candidate even where it declares no guard.
        if taken.failed_option {
            return Admits::Unknown(Some(Unjudged {
                candidate: (module, declaration),
                unvalued: Some(Unvalued::FailedOption),
                member_report: None,
            }));
        }
        // GEN-6: "A candidate states in `requires` the values of a
        // const option it is for ... A call admits the candidate only
        // where that holds for the option's value at the call, a
        // default included."
        let Some(clause) = candidate.requirement(self.env.program) else {
            return Admits::Yes;
        };
        let condition = clause;
        // GEN-16: a requirement the condition names may come back to
        // the call or the requirement this candidate is tested for: the
        // repeat names this candidate as the one left out there.
        let id = (module, declaration);
        if let Some(counted) = self.solver.repeated_candidate(options.frame, id, |depth| {
            matches!(operator.name.as_str(), "lt_" | "le_" | "gt_" | "ge_")
                && self.order_tests.testing_order(depth)
        }) {
            return if counted { Admits::Yes } else { Admits::No };
        }
        self.solver.testing_candidate(options.frame, id);
        let guarded = self.has_value_guard(written, &condition, !type_packs.is_empty());
        let facts = self.guard_facts(
            (candidate, signature, (module, declaration)),
            (operator, public),
            (generics, type_packs),
            (given, bound),
            &condition,
        );
        // GEN-3: a condition not told is no admission either way. What the
        // call leaves open, an option given at run time or a type of the
        // caller's, is for the caller to settle. Where it leaves nothing
        // open the condition is one this compiler cannot judge, which is
        // not taken to hold: the call says so where that candidate could be
        // the one it takes ([`selection::rank`]). A requirement the
        // condition names can be what is not judged.
        let earlier = self.solver.replace_unjudged(None);
        let misdeclared = self.solver.misdeclared();
        // GEN-3, GEN-7c: preserve symbolic arguments in a recursive call.
        let (held, unvalued) = self
            .requires_told_with_options(
                (module, declaration),
                (generics, type_packs),
                (&facts.laws, &facts.stated),
                &facts.options,
                None,
                None,
            )
            .map_or((None, None), |(_, held, unvalued)| (held, unvalued));
        // ERR-9: the operator the condition names is reported where
        // it is declared.
        let reported = self.solver.misdeclared() > misdeclared;
        let below = self.solver.replace_unjudged(earlier);
        match held {
            Some(true) => {
                if self.solver.held_by(id) {
                    *guard = Some(Box::new(facts));
                }
                Admits::Yes
            }
            Some(false) if guarded => Admits::Guarded,
            Some(false) => Admits::No,
            None => {
                // One rejected where it is written is not reported again
                // at a call (ERR-9).
                if super::super::requirements::rejected_where_written(
                    self.results.diagnostics,
                    &condition,
                ) {
                    return Admits::Unknown(below);
                }
                let option_names =
                    condition_option_names(self.env.program, &condition, &signature.parameters);
                let constant = unvalued.filter(|why| *why != Unvalued::Option);
                let known = || guard_inputs_known(taken, &facts, &option_names);
                let own = (constant.is_some() || below.is_none() && !reported && known())
                    .then_some(Unjudged {
                        candidate: (module, declaration),
                        unvalued: constant,
                        member_report: None,
                    });
                Admits::Unknown(own.or(below))
            }
        }
    }

    /// GEN-2b, GEN-5h: an integer literal given to a generic value whose
    /// declared type names a type parameter is an `f64` for this candidate
    /// only where that type is one, by what the call writes, its place, or
    /// the arguments as the candidate takes them. With
    /// `operator typed<const v: T, T>(x: T)`, `typed<1>(2)` is no call of a
    /// candidate with `v: f64` and `x: i64`, and one with an `f64` for both
    /// takes both literals so. Nor is `typed<1>("a")` one of a candidate with
    /// `v: f64` and `x: str`: a `str` is no `f64` either.
    fn dependent_values_agree(
        &self,
        public: &Signature,
        (signature, type_packs): (&Signature, &[hir::TypePackArgument]),
        given: &[Given],
        bound: &[Place],
        wanted: &Wanted,
    ) -> bool {
        let place_type = |place| {
            self.tuple_argument_type(signature, type_packs, place)
                .or_else(|| argument_place_type(signature, type_packs, place).cloned())
        };
        let mut widened = (given.iter().zip(bound)).filter_map(|(argument, &place)| {
            let index = argument.key.generic_parameter(public)?;
            let GenericKind::Value(declared) = &public.generics[index].kind else {
                return None;
            };
            if place == Place::OperatorGeneric || !names_parameter(declared) {
                return None;
            }
            let ty = place_type(place)?;
            adapting::floats(argument.ty(), &ty).then_some((declared, argument.ty(), ty))
        });
        let Some(first) = widened.next() else {
            return true;
        };
        // An input is what it is alone, but where this candidate takes a
        // literal in it as an `f64`.
        let taken: Vec<Option<Type>> = (given.iter().zip(bound))
            .map(|(argument, &place)| {
                place_type(place).filter(|ty| adapting::floats(argument.ty(), ty))
            })
            .collect();
        let (inputs, supplied) = each_public_input(public, given, |position, argument| {
            taken[position].as_ref().unwrap_or_else(|| argument.ty())
        });
        let mut found = (wanted.said).map_or(vec![None; public.generics.len()], <[_]>::to_vec);
        from_place(&inputs, wanted.place, &supplied, &mut found);
        self.infer_operator_inputs(&inputs, &mut found, &supplied);
        let own: Vec<_> = public.generics.iter().map(|generic| generic.at).collect();
        std::iter::once(first)
            .chain(widened)
            .all(|(declared, alone, ty)| {
                let public = super::super::inference::generic_value_place(declared, &own, &found);
                adapting::floats_as_declared(alone, &ty, &public)
            })
    }

    /// The GEN-18 answers and the option values a candidate's `condition`
    /// is judged with at `trial`'s call, as [`Typer::admits_call`] has them.
    #[allow(clippy::type_complexity)]
    pub(in crate::values) fn candidate_condition_facts(
        &self,
        trial: &CandidateTrial<'_>,
        condition: &SourceUse,
    ) -> (
        Vec<(crate::body::Site, Option<bool>)>,
        Vec<super::super::requirements::CandidateOption>,
    ) {
        let program = self.env.program;
        let (module, declaration) = trial.candidate;
        let candidate = &program.modules[module].declarations[declaration];
        let operator =
            &program.modules[trial.operator.module].declarations[trial.operator.declaration];
        let laws = self.candidate_laws(
            trial.candidate,
            trial.taken,
            condition,
            trial.given,
            trial.bound,
        );
        let mut options = Vec::new();
        for name in condition_option_names(program, condition, &trial.taken.parameters) {
            let Some(index) = trial
                .taken
                .parameters
                .iter()
                .position(|parameter| parameter.name == name)
            else {
                continue;
            };
            let ty = &trial.taken.parameters[index].ty;
            let argument = trial
                .bound
                .iter()
                .position(|&place| place == Place::Parameter(index));
            let value = match argument {
                Some(position) => self
                    .option_constant(&trial.given[position], Some(ty))
                    .and_then(Result::ok),
                None => {
                    let public = trial
                        .public
                        .parameters
                        .iter()
                        .zip(trial.public.candidate_parameters(trial.taken))
                        .find_map(|(parameter, slot)| (slot == Some(index)).then_some(parameter));
                    let default = default_at(program, candidate, &trial.taken.parameters[index])
                        .or_else(|| default_at(program, operator, public?));
                    match default {
                        Some(default) => self.read_value(default.view(), Some(ty)).ok(),
                        None => Some(ConstantValue::Null),
                    }
                }
            };
            if let Some(value) = value {
                options.push((name, ty.clone(), value));
            }
        }
        (laws, options)
    }

    /// Whether an argument fits its candidate slot at this precision and with
    /// the operand's allowed read forms (GEN-5, FN-17, ERR-15, TYPE-10).
    pub(super) fn candidate_argument_admits(
        &mut self,
        given: &Given,
        place: Place,
        ty: &Type,
        (widening, converting): (bool, bool),
        value_candidate: bool,
        constant: bool,
    ) -> bool {
        // GEN-16h.3: hold a requirement's constant to this candidate's
        // type, just as when binding its generic argument.
        if matches!(place, Place::Generic(_))
            && let Some(readings) = &given.constant
        {
            // TYPE-10: a name keeps its declared list sizes at every
            // depth. Only a written aggregate can take new entry places.
            if given
                .node
                .as_ref()
                .is_some_and(|node| node.ungrouped().is_name())
                && let Some((actual, _)) = &readings.original
                && !self.admits(ty, actual)
            {
                return false;
            }
            let value = match self.option_constant(given, Some(ty)) {
                Some(Ok(value)) => value,
                Some(Err(Fault::Failed)) => return true,
                _ => return false,
            };
            // GEN-5h, GEN-5i: only the second pass admits an integer
            // literal widened to float, even if the exact fit failed A6.
            return widening
                || readings.original.as_ref().is_none_or(|(_, raw)| {
                    raw.value.same(&value) == Some(true)
                        || !literals::widens_default_literals(&raw.value, &value)
                });
        }
        let lifted = value_candidate && place.parameter().is_some() && self.in_composition();
        match (ty, given.ty()) {
            (Type::Function(template), Type::Function(actual)) => {
                matches_template(self.env.program, template, actual)
            }
            (Type::Function(_), _) | (_, Type::Function(_)) => false,
            // A braced literal may take a candidate's fixed list extent,
            // but its independently established struct schema stays fixed.
            _ if given.by_place
                && let Some(schema) = &given.explicit
                && given.node.as_ref().is_some_and(|node| {
                    super::super::braces::contains_braced_literal(node.view())
                })
                && !self.admits(ty, schema)
                && !super::super::fit::fits_declared_input_pattern(ty, schema)
                && !crate::declared::agrees_with_brace_schema(ty, schema) =>
            {
                false
            }
            // TYPE-10, GEN-8: a fixed extent can still come from the
            // candidate. The written element types already settled precision.
            _ if given.takes_extent(ty) => self.fits_candidate_place(given, ty, true, lifted),
            // EXPR-35: a slice of a fixed-size list is a `list<T>` but where
            // the place expects a fixed-size one.
            _ if given.by_place && !(given.sliced() && !slices::fixed_list(ty)) => {
                given.explicit.as_ref().is_none_or(|public| {
                    sequence_readings::compatible(self.env.program, given, public, ty)
                }) && self.fits_candidate_place(given, ty, widening, lifted)
            }
            _ if !widening && adapting::widened(self.env.program, given, ty) => false,
            _ if undecided(given) => self.adapted_argument_admits(given, ty, widening, lifted),
            _ => {
                self.typed_argument_admits(
                    given,
                    place,
                    ty,
                    (widening, converting),
                    value_candidate,
                    constant,
                ) || self.adapted_argument_admits(given, ty, widening, lifted)
            }
        }
    }

    /// GEN-5, ERR-12, ERR-15, FN-12: the allowed reads of an already
    /// typed argument, also used for a forwarded callback's leading inputs.
    pub(in crate::values) fn typed_argument_admits(
        &self,
        given: &Given,
        place: Place,
        ty: &Type,
        (widening, converting): (bool, bool),
        value_candidate: bool,
        constant: bool,
    ) -> bool {
        // TYPE-10: an unsized `list<T>` parameter accepts a fixed-size
        // list of the same element type in a value candidate, or at a
        // temporal candidate's `const` parameter given a construction-
        // time value. Generic value parameters (`Place::Generic`) keep
        // exact size identity.
        self.admits(ty, given.ty())
            // FN-3, TYPE-9: in composition a temporal candidate's
            // `atomic<V>` place takes an ordinary V, as a function's does.
            || !value_candidate
                && self
                    .wired_atomic(ty, &given.value)
                    .is_some_and(|payload| self.admits(&payload, given.ty())
                        || converting && place.parameter().is_some()
                            && self.taken(&payload, given.ty()) == Some(Taken::Read))
            // TYPE-12: "`signal` is a complete temporal input
            // constraint with no readable payload", so in a graph
            // a temporal candidate's `signal` place, an option
            // among them, takes any connection, as a function's
            // does (`fit_input`).
            || !value_candidate
                && self.composes(&given.value)
                && self.crosses(ty, given.ty())
            || (value_candidate
                || constant && self.category(&given.value) == hir::ValueCategory::Value)
                && place.parameter().is_some()
                && (fixed_list_for_parameter(ty, self.omission_removed(given.ty()))
                    || value_candidate && self.lifted_fixed_list(ty, &given.value))
            // TYPE-11, FN-12: an unsized `list<T>` parameter of a
            // value candidate accepts a window's connection in
            // composition as the list it holds; the candidate is
            // lifted over it.
            || value_candidate
                && place.parameter().is_some()
                && self.lifted_window(ty, true, &given.value, Takes::Parameters)
            // TYPE-9, FN-12: so a parameter of a value candidate
            // accepts an atomic given to its complete ordinary
            // payload (`lifted_atomic`).
            || value_candidate
                && place.parameter().is_some()
                && self.lifted_atomic(ty, true, &given.value, Takes::Parameters)
            || place.parameter().is_some()
                // ERR-12: fixing the operand type still permits reading its
                // payload. A connection fits only as ERR-15's table has it,
                // and one made a success is not read (GEN-5d).
                && self.taken_given(ty, given).is_some_and(|form| {
                    (converting || form == Taken::Success)
                        && (given.explicit.is_none() || form == Taken::Read)
                })
            || widening
                && given.explicit.is_none()
                && is_integer_literal(&given.value)
                && accepts_float(ty)
    }

    /// What a parameter of type `ty` takes of `given`, as an ordinary value
    /// or as a connection (ERR-12, ERR-15, GEN-5d), which it may be in one
    /// instance only (GEN-7).
    pub(super) fn taken_given(&self, ty: &Type, given: &Given) -> Option<Taken> {
        self.candidate_taken(ty, given.ty(), &given.value)
    }

    /// How the result of a candidate's call given `given` meets the place
    /// that asks for it (GEN-5c, conditions 2 and 3): the call gives a
    /// connection in composition where the candidate is `temporal`, or where
    /// a connection it is given lifts it (FN-6).
    pub(super) fn output_form(&self, temporal: bool, given: &[Given], probe: bool) -> OutputForm {
        if probe {
            OutputForm::Written
        } else if self.in_composition()
            && (temporal || given.iter().any(|given| self.composes(&given.value)))
        {
            OutputForm::Connection {
                makes_success: true,
            }
        } else {
            OutputForm::Value
        }
    }

    /// Candidate-only context may choose a collection reading or extent.
    /// It cannot provide the schema for a shorthand struct construction.
    pub(in crate::values) fn fits_argument_place(
        &mut self,
        given: &Given,
        ty: &Type,
        widening: bool,
    ) -> bool {
        self.fits_candidate_place(given, ty, widening, false)
    }

    /// GEN-5c.6: only a value candidate in composition takes a held value.
    pub(in crate::values) fn candidate_fit(&self, value: bool) -> ExpressionFit {
        if value && self.in_composition() {
            ExpressionFit::LiftedParameter
        } else {
            ExpressionFit::Value
        }
    }

    /// Read the argument with the candidate's lifting context (GEN-5c).
    pub(super) fn fits_candidate_place(
        &mut self,
        given: &Given,
        ty: &Type,
        widening: bool,
        lifted: bool,
    ) -> bool {
        let Some(source) = &given.node else {
            return false;
        };
        let node = source.view();
        let ty = if given.by_place {
            given.reread_place(ty)
        } else {
            ty
        };
        let fit = self.candidate_fit(lifted);
        let tried = self
            .operand_fit(source, Some(&given.value), ty, fit, widening)
            .value;
        tried.admitted()
            && tried.value.as_ref().is_none_or(|read| {
                !super::super::braces::contains_braced_literal(node)
                    || super::super::braces::keeps_struct_fields(node, &given.value, read)
            })
    }

    /// The expression at `node`, read as an operand in a place of `ty`
    /// (GEN-5, EXPR-5). The reading and what it reports are taken back: the
    /// caller asks, and reports for itself. `first` is its first reading,
    /// where the caller has it. With `widening` the place takes a widened
    /// entry, so none is looked for: that can walk the whole operand.
    ///
    /// The expression has been read once already, with nothing expected
    /// of it, so a reading here changes nothing but the diagnostics.
    pub(in crate::values) fn operand_fit(
        &mut self,
        node: &SourceUse,
        first: Option<&Expr>,
        ty: &Type,
        fit: ExpressionFit,
        widening: bool,
    ) -> Trial<OperandFit> {
        let tried = self.trial(|typer| {
            let (value, clean) = typer.trial_reading(node, ty, fit)?;
            // TYPE-12: any connection crosses to a `signal`.
            let lifted = fit == ExpressionFit::LiftedParameter;
            let value = if lifted && typer.lifted_tail(&value, ty) {
                value
            } else if is_signal(ty) {
                typer.fit_input(value, ty, "its place")
            } else {
                typer.fit(value, ty, "its place")
            };
            Some((value, clean))
        });
        let reports = tried.reports;
        let value = match tried.value {
            // A reading used again reports nothing here, so `clean` says
            // whether it did when it was first read.
            Some((value, clean)) => {
                let fits = clean && reports.is_empty();
                let program = self.env.program;
                OperandFit {
                    fits,
                    widened: fits
                        && !widening
                        && literals::widens_an_entry(program, node, first, &value),
                    value: Some(value),
                }
            }
            // Past the function's bound nothing more is tried, and the
            // caller leaves its call unjudged.
            None => OperandFit {
                value: None,
                fits: true,
                widened: false,
            },
        };
        Trial { value, reports }
    }
}

/// An operand read as one candidate's parameter ([`Typer::operand_fit`]).
pub(in crate::values) struct OperandFit {
    /// What it was read as. `None` where the construct's allowance of
    /// readings is spent (EXPR-5): `fits` is then true, for a call that is
    /// left unjudged.
    pub(in crate::values) value: Option<Expr>,
    /// Whether it is a value of the place, read with no report.
    pub(in crate::values) fits: bool,
    /// Whether it fits only with an integer literal among its entries
    /// widened, as `[1]` is a `list<f64>` (GEN-5h). Always false where the
    /// caller allows widening.
    pub(in crate::values) widened: bool,
}

impl OperandFit {
    /// Whether the place takes the operand: it fits, and by no widening
    /// that the caller refuses (GEN-5h).
    pub(in crate::values) fn admitted(&self) -> bool {
        self.fits && !self.widened
    }
}

//! Bind and check an operator’s public requirements for each candidate
//! reading, including the laws of function arguments (GEN-3c, GEN-4,
//! GEN-15, GEN-18). Part of candidate selection in [`super`].

use super::packs::CandidateCall;
use super::*;
use crate::values::fit::uninferred;
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use crate::values::requirements::LawAnswer;
use crate::values::unification::{
    incomplete, infer_candidate_result, infer_keeping_whole_packs, infer_place_with_parts,
    infer_with_parts, mentions_any,
};

/// What one candidate reading supplies to the public condition and
/// which public parameters were open before solving it (GEN-4).
struct PublicTrial<'a> {
    public: &'a Signature,
    open: Vec<bool>,
    bound: Vec<Option<Argument>>,
    packs: Vec<hir::TypePackArgument>,
}

/// GEN-4, GEN-18: find the callback at a public parameter, allowing
/// the candidate to declare its own options before that parameter.
fn public_input<'g>(
    public: &Signature,
    signature: &Signature,
    given: &'g [Given],
    bound: &[Place],
    parameter: usize,
) -> Option<&'g Given> {
    let slot = public.candidate_parameters(signature).nth(parameter)??;
    given_for(given, bound, slot)
}

impl<'a> Typer<'a> {
    /// [`Typer::public_arguments`], with the operator's type packs: each
    /// one a tuple captures, moved into its own sequence, and each one a
    /// variadic parameter takes. GEN-10: a pack is a sequence, so in
    /// `requires marked(Grade, tuple<A, Ts>)` the inferred `Ts` expands
    /// into the enclosing tuple; it is never one tuple-valued type.
    pub(in crate::values) fn public_bindings(
        &self,
        operator: OperatorRef,
        public: &Signature,
        taken: (&Signature, PackPlaces<'_>),
        asked: (Option<&Type>, Option<&[Option<Argument>]>),
        given: &[Given],
    ) -> (Vec<Argument>, Vec<hir::TypePackArgument>) {
        self.public_call_bindings(operator, public, taken, asked, given)
            .0
    }

    /// GEN-18b.5: also tell admission whether an omitted predicate
    /// needs a law the calling body does not state.
    pub(super) fn public_call_bindings(
        &self,
        operator: OperatorRef,
        public: &Signature,
        taken: (&Signature, PackPlaces<'_>),
        asked: (Option<&Type>, Option<&[Option<Argument>]>),
        given: &[Given],
    ) -> ((Vec<Argument>, Vec<hir::TypePackArgument>), bool) {
        let (mut found, mut packs) = self.public_evidence(operator, public, taken, asked, given);
        // GEN-3, GEN-5 A6: the resolved candidate result can supply a type
        // the call leaves open. Give it to the public condition before that
        // condition can bind the slot by its own equality.
        if let (Some(pattern), Some(result)) = (&public.result, &taken.0.result) {
            let mut by_result = vec![None; public.generics.len()];
            infer_candidate_result(pattern, result, public, &mut by_result);
            for ((slot, argument), generic) in found.iter_mut().zip(by_result).zip(&public.generics)
            {
                if slot.is_none()
                    && matches!(generic.kind, GenericKind::Type)
                    && matches!(&argument, Some(Argument::Type(ty)) if !incomplete(ty))
                {
                    *slot = argument;
                }
            }
        }
        let unstated = std::cell::Cell::new(false);
        let (signature, (_, bound)) = taken;
        let (arguments, _) =
            self.public_arguments_with(operator, public, &packs, found, |default| {
                self.operator_law_default(
                    (operator.module, operator.declaration),
                    public,
                    default,
                    |parameter| public_input(public, signature, given, bound, parameter),
                    &unstated,
                )
            });
        let (arguments, captured) = self.public_packs(public, arguments);
        self.add_captured_packs(operator, public, taken, given, (captured, &mut packs));
        ((arguments, packs), unstated.get())
    }

    /// `found` completed by requirements and defaults, else unknown, and the slots defaulted.
    pub(super) fn public_arguments(
        &self,
        operator: OperatorRef,
        public: &Signature,
        packs: &[hir::TypePackArgument],
        found: Vec<Option<Argument>>,
    ) -> (Vec<Argument>, Vec<usize>) {
        self.public_arguments_with(operator, public, packs, found, |_| None)
    }

    /// GEN-2d, GEN-18a: resolve a law in the same pass as the defaults
    /// and equalities that may depend on it.
    fn public_arguments_with(
        &self,
        operator: OperatorRef,
        public: &Signature,
        packs: &[hir::TypePackArgument],
        mut found: Vec<Option<Argument>>,
        law: impl Fn(&SourceUse) -> Option<Constant>,
    ) -> (Vec<Argument>, Vec<usize>) {
        let declaration =
            &self.env.program.modules[operator.module].declarations[operator.declaration];
        let own: Vec<Location> = public.generics.iter().map(|generic| generic.at).collect();
        // An omitted public value parameter takes its default, read at
        // the operator declaration (GEN-2, GEN-6).
        let defaults =
            self.resolve_public_defaults(declaration, public, &own, packs, &mut found, law);
        let arguments = public
            .generics
            .iter()
            .zip(found)
            .map(|(generic, value)| {
                value.unwrap_or_else(|| match generic.kind {
                    GenericKind::Value(_) => Argument::Constant(unsaid()),
                    _ => uninferred(generic),
                })
            })
            .collect();
        (arguments, defaults)
    }

    /// `arguments` for the operator's generic parameters, with each type
    /// pack a tuple captures moved into its own sequence (GEN-10).
    pub(in crate::values) fn public_packs(
        &self,
        public: &Signature,
        arguments: Vec<Argument>,
    ) -> (Vec<Argument>, Vec<hir::TypePackArgument>) {
        let mut found: Vec<Option<Argument>> = arguments.into_iter().map(Some).collect();
        let packs = crate::values::inference::tuple_pack_bindings(
            &public.generics,
            &mut found,
            &self.env.signature.generics,
        );
        // Every slot was filled above; `flatten` only unwraps them.
        (found.into_iter().flatten().collect(), packs)
    }

    /// GEN-4: the same public inputs and packs serve inference and the
    /// check of the condition once the candidate is complete.
    fn public_evidence(
        &self,
        operator: OperatorRef,
        public: &Signature,
        (taken, places): (&Signature, PackPlaces<'_>),
        asked: (Option<&Type>, Option<&[Option<Argument>]>),
        given: &[Given],
    ) -> (Vec<Option<Argument>>, Vec<hir::TypePackArgument>) {
        let mut found = self.public_inputs_at_call(public, taken, asked, given);
        let enclosing = &self.env.signature.generics;
        let mut packs =
            crate::values::inference::tuple_pack_bindings(&public.generics, &mut found, enclosing);
        self.add_call_packs(operator, public, (taken, places), given, &mut packs);
        (found, packs)
    }

    /// Adds the packs that the call gives the operator's variadic parameters,
    /// and puts `packs` in the order of the generic parameters.
    fn add_call_packs(
        &self,
        operator: OperatorRef,
        public: &Signature,
        taken: (&Signature, PackPlaces<'_>),
        given: &[Given],
        packs: &mut Vec<hir::TypePackArgument>,
    ) {
        // A call of an operator that reflects a pack is judged with its
        // packs, and what they bind, before its candidates are read
        // ([`Typer::reflected_operator_call`]).
        if !reflects(&self.env.program.modules[operator.module], public) {
            // GEN-10: how many types a pack has, where that is one number.
            // One that holds a pack of the caller's has as many as it takes.
            let width = |pack: &hir::TypePackArgument| {
                let (low, high) = self.call_pack_widths(pack);
                (Some(low) == high).then_some(low)
            };
            add_value_packs(public, taken, given, &width, packs);
        }
        packs.sort_by_key(|pack| pack.parameter);
    }

    /// GEN-32: adds to `packs` those that only an equality gave, which take
    /// their keys from the call here.
    fn add_captured_packs(
        &self,
        operator: OperatorRef,
        public: &Signature,
        taken: (&Signature, PackPlaces<'_>),
        given: &[Given],
        (captured, packs): (Vec<hir::TypePackArgument>, &mut Vec<hir::TypePackArgument>),
    ) {
        if !captured.is_empty() {
            packs.extend(captured);
            self.add_call_packs(operator, public, taken, given, packs);
        }
    }

    /// GEN-4: solve the operator's own requirements with the input
    /// evidence of this candidate reading.
    fn public_trial(
        &self,
        candidate: &Declaration,
        signature: &Signature,
        places: PackPlaces<'_>,
        (given, wanted): (&[Given], &Wanted),
        found: &[Option<Argument>],
    ) -> Option<PublicTrial<'_>> {
        let Some((_, Some(operator))) = candidate.kind.candidate() else {
            return None;
        };
        let program = self.env.program;
        let unit = &program.modules[operator.module];
        let declaration = &unit.declarations[operator.declaration];
        let Some(Detail::Callable(public)) = unit.details.get(operator.declaration) else {
            return None;
        };
        if declaration.requirement(program).is_none() || reflects(unit, public) {
            // Reflected requests already carry their bindings before admission.
            return None;
        }
        let known = crate::values::requirements::trial_arguments(&signature.generics, found);
        let map: Vec<_> = signature
            .generics
            .iter()
            .zip(&known)
            .filter(|(g, _)| !matches!(g.kind, GenericKind::Pack { .. }))
            .map(|(g, a)| (g.at, a))
            .collect();
        // GEN-31: the public condition reads the sequences the candidate
        // captured, not the candidate's own names for them.
        let sequences =
            crate::values::quantifiers::trial_packs(&signature.generics, places.0, found);
        let types = PackTypes::new(&signature.generics, &sequences);
        let mut taken = in_instance(signature, &map);
        for (own, parameter) in signature.parameters.iter().zip(&mut taken.parameters) {
            if type_pack(own, &signature.generics).is_none()
                && let Ok(ty) = types.project(&own.ty, &map)
            {
                parameter.ty = ty;
            }
        }
        let (mut bound, packs) = self.public_evidence(
            operator,
            public,
            (&taken, places),
            (wanted.place, wanted.said),
            given,
        );
        let open: Vec<_> = bound.iter().map(Option::is_none).collect();
        self.bind_by_requirement(declaration, &public.generics, &packs, &mut bound);
        Some(PublicTrial {
            public,
            open,
            bound,
            packs,
        })
    }

    /// GEN-3c, GEN-4: a public binding can unlock another equality of the
    /// candidate, which `bind_own` solves. Repeat only when the public
    /// pass filled an open slot.
    pub(super) fn bind_in_turn(
        &self,
        (candidate, signature, given, bound, wanted): CandidateCall<'_>,
        packs: &[hir::TypePackArgument],
        found: &mut [Option<Argument>],
        bind_own: &dyn Fn(&mut [Option<Argument>]),
    ) {
        let places = (packs, bound);
        self.bind_names_by_operator(candidate, signature, places, (given, wanted), found);
        bind_own(found);
        while self.bind_by_operator(candidate, signature, places, (given, wanted), found) {
            bind_own(found);
        }
    }

    /// GEN-3c, GEN-8d (hgl_spec#754): a type parameter that a candidate takes
    /// by its name, and that the call leaves to an equality of the operator's
    /// `requires`, as `g()` does with `operator g<T>() requires T == i64`. It
    /// stands before what the candidate's own `requires` binds, as a type that
    /// the call writes does ([`listed::bind_written_types`]). So does one that
    /// the call writes and that only the types of its arguments leave untied:
    /// `pick<bool>(1)` with `T in {i64, list<U>}`.
    fn bind_names_by_operator(
        &self,
        candidate: &Declaration,
        signature: &Signature,
        places: PackPlaces<'_>,
        (given, wanted): (&[Given], &Wanted),
        found: &mut [Option<Argument>],
    ) {
        let program = self.env.program;
        let Some((_, Some(operator))) = candidate.kind.candidate() else {
            return;
        };
        let unit = &program.modules[operator.module];
        let Some(Detail::Callable(public)) = unit.details.get(operator.declaration) else {
            return;
        };
        let declared = &unit.declarations[operator.declaration];
        let named = listed::taken_by_name(program, declared, public);
        let written = |index: usize| {
            let said = wanted.said.and_then(|said| said.get(index));
            said.is_some_and(Option::is_some)
        };
        // What the call writes for one of these is bound already.
        let bound = |index: usize| written(index) && named.iter().any(|(taken, _)| *taken == index);
        if named.iter().all(|(index, _)| bound(*index))
            && !listed::may_be_untied(&named, public, signature)
        {
            return;
        }
        let Some(trial) = self.public_trial(candidate, signature, places, (given, wanted), found)
        else {
            return;
        };
        let own: Vec<_> = public.generics.iter().map(|generic| generic.at).collect();
        let handed = listed::handed_by_name(program, (declared, public), signature, &trial.bound);
        for (index, slot) in handed {
            // An inferred type that names the operator's own parameter is still
            // open. One that is written is the caller's: a trial call for a tie
            // writes that parameter itself (GEN-6h.2).
            if !bound(index)
                && let Some(Argument::Type(ty)) = &trial.bound[index]
                && !incomplete(ty)
                && (written(index) || !mentions(ty, &own))
            {
                found[slot] = Some(Argument::Type(ty.clone()));
            }
        }
    }

    /// GEN-3c, GEN-4: project what the public condition resolves back
    /// into this candidate's open slots by position, regardless of names.
    /// Use the candidate's reading of literals and its ordered pack entries.
    fn bind_by_operator(
        &self,
        candidate: &Declaration,
        signature: &Signature,
        places: PackPlaces<'_>,
        (given, wanted): (&[Given], &Wanted),
        found: &mut [Option<Argument>],
    ) -> bool {
        if found.iter().all(Option::is_some) {
            return false;
        }
        let Some(PublicTrial {
            public,
            open,
            bound,
            packs,
            ..
        }) = self.public_trial(candidate, signature, places, (given, wanted), found)
        else {
            return false;
        };
        let unresolved: Vec<_> = public
            .generics
            .iter()
            .zip(&bound)
            .filter_map(|(generic, value)| value.is_none().then_some(generic.at))
            .collect();
        let resolved: Vec<_> = public
            .generics
            .iter()
            .zip(open)
            .zip(&bound)
            .filter_map(|((g, open), a)| (open && a.is_some()).then_some(g.at))
            .collect();
        if resolved.is_empty() {
            return false;
        }
        // Inference keeps the first binding. Mask open positions before
        // matching so (U, str) against (X, X) lets str decide X.
        let arguments = crate::values::requirements::trial_arguments(&public.generics, &bound);
        let map: Vec<_> = public
            .generics
            .iter()
            .map(|g| g.at)
            .zip(&arguments)
            .collect();
        let parameters = public
            .parameters
            .iter()
            .zip(public.candidate_parameters(signature))
            .filter_map(|(parameter, slot)| {
                Some((&parameter.ty, &signature.parameters.get(slot?)?.ty))
            });
        let packs = crate::values::quantifiers::trial_packs(&public.generics, &packs, &bound);
        let types = PackTypes::new(&public.generics, &packs);
        let mut inferred = found.to_vec();
        let whole = |ty: &Type| !incomplete(ty);
        infer_keeping_whole_packs(&signature.generics, &mut inferred, &whole, |found, note| {
            for (pattern, own) in parameters {
                if mentions(pattern, &resolved)
                    && let Ok(ty) = types.project(pattern, &map)
                {
                    infer_with_parts(own, &ty, &signature.generics, found, note);
                }
            }
            if let Some((pattern, own)) = public.result.as_ref().zip(signature.result.as_ref())
                && mentions(pattern, &resolved)
                && let Ok(ty) = types.project(pattern, &map)
            {
                // A fallible candidate can supply the requested success type.
                let _ = infer_place_with_parts(own, &ty, true, &signature.generics, found, note);
            }
        });
        let mut changed = false;
        for (slot, value) in found.iter_mut().zip(inferred) {
            if slot.is_none()
                && let Some(value) = value
                && !mentions_any(&value, &unresolved)
                // Tuple captures can include placeholders for open types or sizes.
                && !matches!(&value, Argument::Type(ty) if incomplete(ty))
            {
                *slot = Some(value);
                changed = true;
            }
        }
        changed
    }

    /// GEN-18, GEN-3: what this call answers to each law the operator's
    /// own `requires` asks of one of its function parameters.
    pub(super) fn public_laws(
        &self,
        reading: &AdmissionReading<'_, 'a>,
        tried: &BoundCandidate<'_, 'a>,
    ) -> Vec<(crate::body::Site, Option<bool>)> {
        let Some(condition) = reading.operator_declaration.requirement(self.env.program) else {
            return Vec::new();
        };
        let operator = (reading.operator.module, reading.operator.declaration);
        self.operator_laws(operator, reading.public, &condition, &|parameter| {
            public_input(
                reading.public,
                tried.signature,
                &tried.given,
                &tried.bound,
                parameter,
            )
        })
    }

    /// True when `part` of the `requires` of `callee` is false whatever
    /// its quantifiers come to, each being left untold (GEN-15). `value_types`
    /// is that of [`Typer::condition_part_with_reads`].
    pub(in crate::values) fn condition_refuses(
        &mut self,
        callee: (usize, usize),
        generics: (&[Argument], &[hir::TypePackArgument]),
        (laws, value_types): (&[LawAnswer], &[(usize, Type)]),
        part: &SourceUse,
    ) -> bool {
        let part = part.condition_term();
        // A part with no quantifier is judged as it is written.
        if part.operations().all(|node| node.quantifier().is_none()) {
            let facts = (laws, &[][..]);
            let types = (None, value_types);
            return self.condition_part_with_reads(callee, generics, facts, &part, types)
                == Some(false);
        }
        let both = match part.predicate() {
            Some(Predicate::And) => true,
            Some(Predicate::Or) => false,
            // A quantifier, or the negation of a part that has one.
            _ => return false,
        };
        let mut sides = [Operand::Left, Operand::Right]
            .into_iter()
            .filter_map(|slot| part.operand(slot));
        // A conjunction is refused by either side, a disjunction by both.
        if both {
            sides.any(|side| self.condition_refuses(callee, generics, (laws, value_types), &side))
        } else {
            sides.all(|side| self.condition_refuses(callee, generics, (laws, value_types), &side))
        }
    }
}

impl<'a> Typer<'a> {
    /// GEN-3, GEN-4: the operator "owns ... requirements", and a typed
    /// call gives its public generic parameters the resolved argument
    /// types, so the call must satisfy the public requirement with those
    /// types. False when the requirement demonstrably fails with this
    /// candidate's resolved inputs; an omitted generic value parameter
    /// supplies the default the operator declares for it (GEN-2, GEN-6).
    /// True when it holds or the operator states none. If the inputs
    /// cannot settle it, keep any evaluated failure for ranking.
    pub(super) fn public_requirement_holds(
        &mut self,
        (operator, laws): (OperatorRef, &[(crate::body::Site, Option<bool>)]),
        public: &Signature,
        taken: (&Signature, PackPlaces<'_>),
        wanted: &Wanted,
        given: &[Given],
    ) -> (Option<bool>, Option<Unjudged>) {
        let declaration =
            &self.env.program.modules[operator.module].declarations[operator.declaration];
        // GEN-6f: without a public requirement only the candidate's
        // own options and defaults apply. A list reduction, for example,
        // need not declare the operator's commutative option.
        if declaration.requirement(self.env.program).is_none() {
            return (Some(true), None);
        }
        let declared_at = declaration.at;
        let asked = (wanted.place, wanted.said);
        let ((arguments, packs), unstated) =
            self.public_call_bindings(operator, public, taken, asked, given);
        if unstated {
            return (Some(false), None);
        }
        let mark = self.mark();
        let _ = self.solver.replace_unjudged(None);
        // GEN-17b.5: retain a reached lookup fault with this trial. Ranking
        // decides whether the reading matters to the call.
        let member_fault = RefCell::new(None);
        let (held, unvalued) = self
            .requires_told_with_options(
                (operator.module, operator.declaration),
                (&arguments, &packs),
                (laws, &[]),
                &[],
                Some(&member_fault),
                None,
            )
            .map_or((None, None), |(_, holds, why)| (holds, why));
        let nested = self.solver.replace_unjudged(None);
        self.take_back(mark, false);
        let member_report = member_fault
            .into_inner()
            .map(|fault| std::rc::Rc::new(Self::pack_member_report(declared_at, &fault)));
        let held = held.filter(|_| member_report.is_none());
        let failure = (member_report.is_some() || unvalued == Some(Unvalued::FailedOption))
            .then_some(Unjudged {
                candidate: (operator.module, operator.declaration),
                unvalued,
                member_report,
            });
        // A nested answer matters only if the public condition remains untold.
        let nested = nested.filter(|why| held.is_none() && why.member_report.is_some());
        (held, failure.or(nested))
    }

    /// GEN-5j: true when the public requirement, which does not hold,
    /// fails by a condition that counts with the types, so the candidate
    /// takes no integer literal as this reading has it. False when only a
    /// quantifier or a condition on an option failed.
    pub(super) fn public_types_refuse(
        &mut self,
        (operator, laws): (OperatorRef, &[(crate::body::Site, Option<bool>)]),
        public: &Signature,
        taken: (&Signature, PackPlaces<'_>),
        wanted: &Wanted,
        given: &[Given],
    ) -> bool {
        let asked = (wanted.place, wanted.said);
        let (arguments, packs) = self.public_bindings(operator, public, taken, asked, given);
        // GEN-5j: use the same Boolean evaluation as for a candidate,
        // including negations of mixed type and quantifier conditions.
        self.types_told(
            (operator.module, operator.declaration),
            public,
            (&arguments, &packs),
            laws,
        ) == literals::TypeCondition::Fails
    }

    /// The operator's generic arguments at a call that takes a candidate
    /// as `taken` (GEN-2, GEN-4), before a requirement or default adds any.
    pub(super) fn public_inputs_at_call(
        &self,
        public: &Signature,
        taken: &Signature,
        (expected, written): (Option<&Type>, Option<&[Option<Argument>]>),
        given: &[Given],
    ) -> Vec<Option<Argument>> {
        // The public parameter each candidate parameter supplies, taken
        // with its resolved type: the typed argument decides its generic
        // (GEN-2).
        let supplied: Vec<Option<&Type>> = public
            .candidate_parameters(taken)
            .map(|slot| slot.map(|slot| &taken.parameters[slot].ty))
            .collect();
        // GEN-2: what the call writes, then its place, then its arguments.
        let mut found = written.map_or(vec![None; public.generics.len()], <[_]>::to_vec);
        from_place(public, expected, &supplied, &mut found);
        self.infer_operator_inputs(public, &mut found, &supplied);
        let own: Vec<Location> = public.generics.iter().map(|generic| generic.at).collect();
        // GEN-2, GEN-8: what the call writes of a public generic value
        // parameter decides it, before any inferred type and its default.
        for argument in given {
            let Some(index) = argument.key.generic_parameter(public) else {
                continue;
            };
            let Some(declared) = callable_value_pattern(self.env.program, public, index) else {
                continue;
            };
            // GEN-5 A6: the public guard reads the value in the type
            // inferred from this candidate's inputs.
            let expected = crate::values::inference::generic_value_place(&declared, &own, &found);
            let Some(node) = &argument.node else { continue };
            let value = self
                .option_constant(argument, whole(&expected).then_some(&expected))
                .and_then(Result::ok)
                .or_else(|| {
                    // GEN-16h: a requirement's option of a plain parameter
                    // is read in its own type alone.
                    let plain = public.generics[index].kind == GenericKind::Value(Type::Unknown);
                    plain.then(|| self.option_constant(argument, None))??.ok()
                })
                .unwrap_or(ConstantValue::Unknown);
            found[index] = Some(Argument::Constant(Constant {
                text: constant_text(node),
                value,
            }));
        }
        found
    }
}

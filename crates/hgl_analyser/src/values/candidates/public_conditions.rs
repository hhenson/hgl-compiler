//! Bind and check an operator’s public requirements for each candidate
//! reading, including the laws of function arguments (GEN-3c, GEN-4,
//! GEN-15, GEN-18). Part of candidate selection in [`super`].

use super::*;
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use crate::values::unification::{infer_place_with_parts, infer_with_parts};

/// What one candidate reading supplies to the public condition and
/// which public parameters were open before solving it (GEN-4).
struct PublicTrial<'a> {
    public: &'a Signature,
    open: Vec<bool>,
    bound: Vec<Option<Argument>>,
    packs: Vec<hir::TypePackArgument>,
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
        (taken, places): (&Signature, PackPlaces<'_>),
        asked: (Option<&Type>, Option<&[Option<Argument>]>),
        given: &[Given],
    ) -> (Vec<Argument>, Vec<hir::TypePackArgument>) {
        let (found, mut packs) =
            self.public_evidence(operator, public, (taken, places), asked, given);
        let arguments = self.complete_public_arguments(operator, public, &packs, found);
        let (arguments, captured) = self.public_packs(public, arguments);
        packs.extend(captured);
        packs.sort_by_key(|pack| pack.parameter);
        (arguments, packs)
    }

    /// GEN-4: collect the same public inputs and packs for inference
    /// and for checking the condition once the candidate is complete.
    fn public_evidence(
        &self,
        operator: OperatorRef,
        public: &Signature,
        (taken, places): (&Signature, PackPlaces<'_>),
        asked: (Option<&Type>, Option<&[Option<Argument>]>),
        given: &[Given],
    ) -> (Vec<Option<Argument>>, Vec<hir::TypePackArgument>) {
        let mut found = self.public_inputs_at_call(public, taken, asked, given);
        let mut packs = crate::values::inference::tuple_pack_bindings(
            &public.generics,
            &mut found,
            &self.env.signature.generics,
        );
        // A call of an operator that reflects a pack is judged with its
        // packs, and what they bind, before its candidates are read
        // ([`Typer::reflected_operator_call`]).
        if !reflects(&self.env.program.modules[operator.module], public) {
            add_value_packs(public, (taken, places), given, &mut packs);
        }
        (found, packs)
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

    /// The operator's generic arguments at a call that takes a candidate
    /// as `taken` (GEN-2, GEN-4). One that nothing decides is unknown.
    pub(in crate::values) fn public_arguments(
        &self,
        operator: OperatorRef,
        public: &Signature,
        taken: &Signature,
        (expected, written): (Option<&Type>, Option<&[Option<Argument>]>),
        given: &[Given],
    ) -> Vec<Argument> {
        let found = self.public_inputs_at_call(public, taken, (expected, written), given);
        self.complete_public_arguments(operator, public, &[], found)
    }

    /// GEN-2: the inputs before requirements and defaults fill any slots.
    fn public_inputs_at_call(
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
        from_place(public, expected, &mut found);
        self.infer_operator_inputs(public, &mut found, &supplied);
        let own: Vec<Location> = public.generics.iter().map(|generic| generic.at).collect();
        // GEN-2, GEN-8: what the call writes of a public generic value
        // parameter decides it, before any inferred type and its default.
        for argument in given {
            let Some(index) = argument.key.generic_parameter(public) else {
                continue;
            };
            let GenericKind::Value(declared) = &public.generics[index].kind else {
                continue;
            };
            // GEN-5 A6: the public guard reads the value in the type
            // inferred from this candidate's inputs.
            let expected = crate::values::inference::generic_value_place(declared, &own, &found);
            let Some(node) = &argument.node else { continue };
            let value = self
                .option_constant(argument, whole(&expected).then_some(&expected))
                .and_then(Result::ok)
                .unwrap_or(ConstantValue::Unknown);
            found[index] = Some(Argument::Constant(Constant {
                text: constant_text(node),
                value,
            }));
        }
        found
    }

    fn complete_public_arguments(
        &self,
        operator: OperatorRef,
        public: &Signature,
        packs: &[hir::TypePackArgument],
        mut found: Vec<Option<Argument>>,
    ) -> Vec<Argument> {
        let declaration =
            &self.env.program.modules[operator.module].declarations[operator.declaration];
        let own: Vec<_> = public.generics.iter().map(|g| g.at).collect();
        // An omitted public value parameter takes its default, read at
        // the operator declaration (GEN-2, GEN-6).
        self.resolve_public_defaults(declaration, public, &own, packs, &mut found);
        public
            .generics
            .iter()
            .zip(found)
            .map(|(generic, value)| {
                value.unwrap_or_else(|| match generic.kind {
                    GenericKind::Value(_) => Argument::Constant(unsaid()),
                    _ => Argument::Type(Type::Unknown),
                })
            })
            .collect()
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
        let taken = in_instance(signature, &map);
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

    /// GEN-3c, GEN-4: project what the public condition resolves back
    /// into this candidate's open slots by position, regardless of names.
    /// Use the candidate's reading of literals and its ordered pack entries.
    pub(super) fn bind_by_operator(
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
        // A pack keeps its first capture, whole or not. Note the whole
        // ones: they replace a first capture with open entries (GEN-2).
        let mut whole_packs: Vec<(Location, Type)> = Vec::new();
        let mut note = |at, ty: &Type| {
            if !crate::values::unification::incomplete(ty) {
                whole_packs.push((at, ty.clone()));
            }
        };
        for (pattern, own) in parameters {
            if mentions(pattern, &resolved)
                && let Ok(ty) = types.project(pattern, &map)
            {
                infer_with_parts(own, &ty, &signature.generics, &mut inferred, &mut note);
            }
        }
        if let Some((pattern, own)) = public.result.as_ref().zip(signature.result.as_ref())
            && mentions(pattern, &resolved)
            && let Ok(ty) = types.project(pattern, &map)
        {
            // A fallible candidate can supply the requested success type.
            let _ = infer_place_with_parts(
                own,
                &ty,
                true,
                &signature.generics,
                &mut inferred,
                &mut note,
            );
        }
        for (generic, value) in signature.generics.iter().zip(&mut inferred) {
            if matches!(generic.kind, GenericKind::Pack { .. })
                && let Some(Argument::Type(ty)) = value
                && crate::values::unification::incomplete(ty)
                && let Some((_, whole)) = whole_packs.iter().find(|(at, _)| *at == generic.at)
            {
                *ty = whole.clone();
            }
        }
        let mut changed = false;
        for (slot, value) in found.iter_mut().zip(inferred) {
            if slot.is_none()
                && let Some(value) = value
                && !crate::values::unification::mentions_any(&value, &unresolved)
                // Tuple captures can include placeholders for open types or sizes.
                && !matches!(&value, Argument::Type(ty) if crate::values::unification::incomplete(ty))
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
        crate::values::law_calls::verdicts(&condition, &|node| {
            self.law_call(operator, reading.public, node, &|parameter| {
                let slot = reading
                    .public
                    .candidate_parameters(tried.signature)
                    .nth(parameter)??;
                let position = tried
                    .bound
                    .iter()
                    .position(|place| place.parameter() == Some(slot))?;
                Some(&tried.given[position].value)
            })
        })
    }

    /// True when `part` of the `requires` of `callee` is false whatever
    /// its quantifiers come to, each being left untold (GEN-15).
    pub(in crate::values) fn condition_refuses(
        &mut self,
        callee: (usize, usize),
        generics: (&[Argument], &[hir::TypePackArgument]),
        laws: &[(crate::body::Site, Option<bool>)],
        part: &SourceUse,
    ) -> bool {
        let part = part.condition_term();
        // A part with no quantifier is judged as it is written.
        if part.operations().all(|node| node.quantifier().is_none()) {
            return self.condition_part_holds(callee, generics, (laws, &[]), &part) == Some(false);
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
            sides.any(|side| self.condition_refuses(callee, generics, laws, &side))
        } else {
            sides.all(|side| self.condition_refuses(callee, generics, laws, &side))
        }
    }
}

//! Choose and rank the admitted candidates of an operator: first by the
//! results each reading takes, then by specificity and phase (ERR-15,
//! GEN-5). Part of [`super`].

use super::*;

impl<'a> Typer<'a> {
    /// The candidate as one admitted reading chooses it, with the arguments
    /// whose result that reading takes (ERR-15).
    pub(super) fn chosen_reading(
        &mut self,
        reading: &AdmissionReading<'_, 'a>,
        tried: &BoundCandidate<'_, 'a>,
        taken: TakenCandidate<'a>,
        admits: Admits,
    ) -> (Vec<usize>, Chosen<'a>) {
        let default = self.taken_default(reading, tried, &taken, &admits);
        let (given, bound) = (&*tried.given, &taken.bound);
        let reads = self.result_reads(tried, &taken);
        // GEN-5k (R4): whether it reads the T of a `T?` operand.
        let reads_nullable = given.iter().zip(bound).any(|(given, &place)| {
            // CTRL-10: an `if` its place types can be a `T?` too.
            parameter_type(&taken.signature, &taken.type_packs, place).is_some_and(|ty| {
                // FN-3, ERR-12, ERR-15: count the nullable read even
                // after taking a result or before wiring a constant.
                let payload = self.wired_atomic(ty, &given.value);
                let expected = payload.as_ref().unwrap_or(ty);
                matches!(
                    self.taken_given(expected, given),
                    Some(Taken::Read | Taken::ValueRead)
                )
            })
        });
        let valued_anonymous_parameters = given
            .iter()
            .zip(bound)
            .filter_map(|(given, &place)| {
                let Place::Parameter(index) = place else {
                    return None;
                };
                if !(given.by_function || given.dependent_callback.is_some())
                    || !matches!(given.ty(), Type::Function(function) if function.result.is_some())
                {
                    return None;
                }
                let node = given.node.as_ref()?.ungrouped();
                (node.lambda() && matches!(node.term(), Term::Lambda { result: None, .. }))
                    .then_some(index)
            })
            .collect();
        let chosen = Chosen {
            decided_by: taken.decided_by,
            guard: None,
            module: tried.module,
            declaration: tried.declaration,
            declared: tried.signature,
            success: reading.success.cloned(),
            taken: taken.signature,
            generics: taken.generics,
            type_packs: taken.type_packs,
            bound: bound.clone(),
            callbacks: taken.callbacks,
            inferred_inputs: taken.inferred_inputs,
            public_generics: None,
            public_type_packs: Vec::new(),
            callback_reports: Vec::new(),
            dependent_callbacks: given
                .iter()
                .enumerate()
                .filter(|(_, argument)| argument.dependent_callback.is_some())
                .map(|(index, argument)| (index, argument.value.clone()))
                .collect(),
            result_reads: reads.len(),
            reads_nullable,
            sequence_warnings: Vec::new(),
            valued_anonymous_parameters,
            ambiguous_reads: false,
            ambiguous_literal: taken.ambiguous_literal,
            default,
            nullable_result_fallback: taken.nullable_result_fallback,
            lacking: Vec::new(),
            test: self
                .solver
                .candidate_test(reading.options.frame, (tried.module, tried.declaration)),
            selecting: None,
            unjudged: match admits {
                Admits::Unknown(unjudged) => unjudged,
                _ => None,
            },
        };
        (reads, chosen)
    }

    /// Whether an argument's type names a generic parameter of the
    /// enclosing declaration, which an instance settles (GEN-7).
    pub(super) fn gives_generic(&self, given: &[Given]) -> bool {
        given.iter().any(|given| {
            (self.env.signature.generics.iter()).any(|generic| mentions(given.ty(), &[generic.at]))
        })
    }

    /// GEN-7, ERR-15: whether `chosen` takes an argument as a success that
    /// only the instances that make it a connection give.
    fn waits_for_success(&self, chosen: &Chosen<'a>, given: &[Given]) -> bool {
        given.iter().zip(&chosen.bound).any(|(given, &place)| {
            parameter_type(&chosen.taken, &chosen.type_packs, place)
                .is_some_and(|ty| self.success_waits(ty, given.ty(), &given.value))
        })
    }

    /// ERR-15 ranks result reads before GEN-5's specificity and phase rules.
    pub(super) fn rank_admitted(
        &mut self,
        operator: OperatorRef,
        given: &[Given],
        widening: bool,
        mut admitted: Admissions<'a>,
        template_role: Option<Role>,
    ) -> (Vec<Chosen<'a>>, bool) {
        let program = self.env.program;
        let Some(Detail::Callable(public)) = program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return (Vec::new(), false);
        };
        let generic_operand = !admitted.possible.is_empty() && self.gives_generic(given);
        if let Some(rejects) = self.required_default(&mut admitted, generic_operand) {
            return (vec![rejects], false);
        }
        // GEN-7e: an instance may drop one of these candidates, so each
        // selects again with its own connections.
        if (admitted.known.iter()).any(|(_, chosen)| self.waits_for_success(chosen, given)) {
            self.results.defer_type_fit();
        }
        let exact =
            |left: &Chosen<'_>, right: &Chosen<'_>| self.exact_match(left, right, given, widening);
        let structurally_outranks = |left: &Chosen<'_>, right: &Chosen<'_>| {
            selection::outranks(
                (left.declared, &left.taken, &left.type_packs),
                (right.declared, &right.taken, &right.type_packs),
                public,
                &|supplied, left, right| parent_order(program, supplied, left, right),
                |left_index, right_index| {
                    selection::Supplied::of(
                        given.iter().zip(&left.bound).zip(&right.bound).filter_map(
                            |((argument, left_place), right_place)| {
                                (left_place.parameter() == Some(left_index)
                                    && right_place.parameter() == Some(right_index))
                                .then_some((argument.ty(), &argument.value))
                            },
                        ),
                    )
                },
            )
        };
        let (mut selected, pending) = selection::rank(
            admitted.known,
            admitted.possible,
            generic_operand,
            |chosen| chosen.reads_nullable,
            exact,
            structurally_outranks,
        );
        let untold = admitted.untold || !pending.is_empty();
        let unjudged = pending.into_iter().find_map(|chosen| chosen.unjudged);
        if widening && selected.len() > 1 {
            self.prefer_widened(public, &mut selected, given);
        }
        // GEN-5: of candidates with the same parameter types, prefer
        // the one the operands can call directly (FN-4, FN-6).
        let mixed = self.modes.graph() || self.modes.value_code() || template_role.is_some();
        if mixed && selected.len() > 1 {
            let preferred = template_role.unwrap_or_else(|| {
                preferred_call_role(
                    self.modes.graph(),
                    given.iter().map(|given| self.category(&given.value)),
                )
            });
            let role = |chosen: &Chosen| {
                program.modules[chosen.module].declarations[chosen.declaration]
                    .kind
                    .candidate()
                    .map(|(role, _)| role)
            };
            let outranked: Vec<bool> = selected
                .iter()
                .map(|chosen| {
                    role(chosen) != Some(preferred)
                        && selected.iter().any(|other| {
                            role(other) == Some(preferred)
                                && exact(other, chosen) == Specific::Same
                                && same_parameter_types(
                                    program,
                                    public,
                                    (other, role(other)),
                                    (chosen, role(chosen)),
                                )
                        })
                })
                .collect();
            let mut position = 0;
            selected.retain(|_| {
                position += 1;
                !outranked[position - 1]
            });
        }
        // GEN-7e: a tie that an instance may settle is judged there, and the
        // first candidate checks the body.
        if (selected.iter()).any(|chosen| self.waits_for_success(chosen, given)) {
            selected.truncate(1);
        }
        if let Some(unjudged) = unjudged {
            self.solver.note_unjudged(unjudged);
        }
        if let [chosen] = &selected[..] {
            self.leave_default(chosen, true);
        }
        (selected, untold)
    }
}

/// GEN-5: whether two admitted candidates take the same parameter
/// types, the condition under which a call's phase prefers one. Each
/// generic candidate declares its own variables, so two candidates
/// written `...As` differ as declared; they are the same where each
/// parameter the operator declares, supplied or omitted, takes the same
/// type and each pack takes the same element types, an empty pack
/// included. An option only a candidate declares, even one two candidates
/// share by name, is its own (GEN-6) and is not compared. Types that
/// differ as written are the same where a temporal candidate's is the
/// other's as the value lifting passes for it (FN-12), so that the
/// connection selects it before the value candidate it could only lift
/// (FN-4). Two that are equal as written stay the same.
fn same_parameter_types(
    program: &Program,
    public: &Signature,
    (left, left_role): (&Chosen, Option<Role>),
    (right, right_role): (&Chosen, Option<Role>),
) -> bool {
    /// What one parameter takes at this call: its pack kind and one type
    /// for each argument it takes, those of a heterogeneous pack as the
    /// call gave them (GEN-10) and those of a homogeneous one its element
    /// type at the bound cardinality, so the two compare equal where they
    /// take the same types. A pack the call leaves empty keeps its
    /// declared element type, which another candidate's variable never
    /// equals.
    fn taken(chosen: &Chosen, slot: usize) -> (Option<Pack>, Vec<Type>) {
        let parameter = &chosen.taken.parameters[slot];
        let instantiated = type_pack(parameter, &chosen.taken.generics).and_then(|generic| {
            chosen
                .type_packs
                .iter()
                .find(|pack| pack.parameter == generic)
        });
        let types = match (instantiated, parameter.pack) {
            (Some(pack), _) => pack.types.clone(),
            (None, Some(_)) => {
                let count = chosen
                    .bound
                    .iter()
                    .filter(|place| matches!(place, Place::Pack(at, _) if *at == slot))
                    .count();
                vec![parameter.ty.clone(); count.max(1)]
            }
            (None, None) => vec![parameter.ty.clone()],
        };
        let types = types.into_iter().map(|ty| called(chosen, ty)).collect();
        (parameter.pack, types)
    }
    /// A function's type as the call has it, any other type as it is. Its
    /// kind is no part of it (GEN-5o, condition 5; GEN-6j). A pack it names,
    /// `fn(...{Ps})`, is the candidate's own variable, so the inputs the
    /// call gave the pack stand in its place (GEN-17). A pack whose rest an
    /// enclosing pack supplies is known by that one, and one the call has
    /// not settled stays the candidate's own.
    fn called(chosen: &Chosen, ty: Type) -> Type {
        let Type::Function(mut function) = ty else {
            return ty;
        };
        function.value = false;
        let settled = function.named_pack.as_ref().and_then(|named| {
            chosen
                .type_packs
                .iter()
                .find(|pack| chosen.taken.generics[pack.parameter].at == named.at)
        });
        if let Some(pack) = settled {
            let inputs = pack.types.iter().zip(&pack.keys);
            function
                .parameters
                .extend(inputs.map(|(ty, key)| FunctionParameter::Fixed {
                    name: match key {
                        hir::PackKey::Name(name) => Some(name.clone()),
                        hir::PackKey::Position(_) => None,
                    },
                    ty: ty.clone(),
                }));
            function.named_pack = pack.forwarded_from.map(|at| ReflectedPack {
                at,
                name: String::new(),
                bounds: (0, None),
            });
        }
        Type::Function(function)
    }
    /// The value a candidate of `role` is passed for a parameter of `ty`.
    fn passed(program: &Program, ty: &Type, role: Option<Role>) -> Type {
        let lifted_value = |ty: &Type| crate::values::held::held_type(program, ty);
        match ty {
            _ if role != Some(Role::Temporal) => ty.clone(),
            // FN-17b, condition 1: a value function lifted there has each
            // type as lifting passes it.
            Type::Function(function) => {
                let mut function = function.clone();
                for input in &mut function.parameters {
                    *input.ty_mut() = lifted_value(input.ty());
                }
                function.result = function.result.as_ref().map(lifted_value);
                Type::Function(function)
            }
            _ => lifted_value(ty),
        }
    }
    // Each operator parameter, with the candidate parameter that takes it
    // (GEN-6): `zip` pairs the two candidates' slots for the same one.
    public
        .candidate_parameters(&left.taken)
        .zip(public.candidate_parameters(&right.taken))
        .all(|slots| match slots {
            (Some(l), Some(r)) => {
                let (left_pack, left_types) = taken(left, l);
                let (right_pack, right_types) = taken(right, r);
                left_pack == right_pack
                    && left_types.len() == right_types.len()
                    && left_types.iter().zip(&right_types).all(|(l, r)| {
                        l == r || passed(program, l, left_role) == passed(program, r, right_role)
                    })
            }
            _ => true,
        })
}

//! The operations a generic body may call because its requirements name
//! them (GEN-7, GEN-16): the named operator requirements a declaration
//! states, and what they say of a use of the operator. Part of
//! [`super`].

use super::*;

impl Typer<'_> {
    /// What a requirement asks of its operator's result, as the call it
    /// names would (GEN-8): the operator's result with its arrow, the
    /// types it is supplied with and the operator's defaults in place,
    /// or its arrow where those say nothing. The outer `None` is for a
    /// requirement no call meets: a default that call would take does
    /// not fit (GEN-13), or its arrow is not what the operator's result
    /// is with those in place.
    pub(super) fn asked_by(&self, requirement: &Requirement) -> Option<Option<Type>> {
        let operator = requirement.operator;
        let arrow = requirement.result.as_ref();
        let Some(Detail::Callable(public)) = self.env.program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return Some(arrow.cloned());
        };
        let options = &requirement.asking.options;
        let mut found = options_of_operator(public, options);
        let said = found.iter().any(Option::is_some);
        let supplied = requirement
            .asking
            .candidate_inputs(public, &requirement.operands);
        from_place(public, arrow, &supplied, &mut found);
        let Requested { place, unfit, .. } =
            self.output_requested(operator, public, found, &supplied, said);
        if unfit.is_some() {
            return None;
        }
        // An arrow the call's own output cannot be: see `callable`.
        if let (Some(place), Some(arrow)) = (&place, arrow)
            && !self.admits(arrow, place)
        {
            return None;
        }
        Some(place.or_else(|| arrow.cloned()))
    }

    /// What the enclosing declaration's requirements may speak for:
    /// its generic parameters, and the field value of each loop being
    /// read over a value of one (GEN-7, GEN-10).
    pub(in crate::values) fn stated_for(&self) -> Vec<Location> {
        self.env
            .signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .chain(self.flow.fields().iter().map(|field| field.at))
            .collect()
    }

    /// The named operator requirements the enclosing declaration
    /// states as positive conjuncts, after distributing negations.
    ///
    /// GEN-16: "a named operator requirement tests callability with the
    /// supplied types. A result arrow constrains that operator's result
    /// type". The name is an operator when it is bound to one; a
    /// requirement supplied with what is no type is not read here.
    pub(super) fn requirements(&self) -> Vec<Requirement> {
        let Some(condition) = self.env.declaration.stated_condition(self.env.program) else {
            return Vec::new();
        };
        let mut calls = Vec::new();
        required_calls(&condition, &mut calls);
        let mut found: Vec<Requirement> = calls
            .iter()
            .enumerate()
            .filter_map(|(index, call)| {
                let (operator, operands, result, asking) = self.requirement_of(call, &[])?;
                Some(Requirement {
                    index,
                    operator,
                    operands,
                    result,
                    asking,
                })
            })
            .collect();
        // GEN-10: the requirements the whole condition cannot hold
        // without, of the field value of each loop over a value of `S`
        // being read. They follow the others, which `answers` gives in
        // order.
        let mut index = calls.len();
        for binding in self.flow.fields() {
            let Type::Parameter { at: subject, .. } = &binding.over else {
                continue;
            };
            let field = binding.ty();
            for (operator, operands, result, asking) in
                self.field_guarantees(&condition, *subject, &field)
            {
                found.push(Requirement {
                    index,
                    operator,
                    operands,
                    result,
                    asking,
                });
                index += 1;
            }
        }
        found
    }

    /// GEN-7b, GEN-15: whether the body states a requirement of `operator` that
    /// holds wherever its `requires` does, alone or for each entry of a pack. Not
    /// whether that states a given call.
    pub(in crate::values) fn may_state_call(&self, operator: OperatorRef) -> bool {
        let program = self.env.program;
        let Some(condition) = self.env.declaration.stated_condition(program) else {
            return false;
        };
        let mut calls = Vec::new();
        required_calls(&condition, &mut calls);
        for each in self.pack_predicates(&condition) {
            required_calls(&each.body, &mut calls);
        }
        (calls.iter()).any(|call| named_operator(program, call) == Some(operator))
    }

    /// GEN-7, GEN-10: the named operator requirements that the enclosing
    /// declaration states of a member of its own packs that `types` name, by
    /// an `each` over the pack's types or keys. Of a member the pack may not
    /// have it states nothing. No position among the declaration's
    /// requirements answers one: each instance does (GEN-7e).
    pub(super) fn member_requirements(&self, types: &[&Type]) -> Vec<Requirement> {
        let program = self.env.program;
        let members = RefCell::new(Vec::new());
        for ty in types {
            ty.any_part(
                &|part| {
                    let mut members = members.borrow_mut();
                    if let Type::PackMember {
                        pack,
                        key,
                        by_position,
                        ..
                    } = part
                        && (guaranteed_member(program, *pack, key, *by_position)
                            || matches!(key.value, ConstantValue::Parameter { at, .. }
                                if self.flow.symbolic_pack(at) == Some(*pack)))
                        && !members.contains(part)
                    {
                        members.push(part.clone());
                    }
                    false
                },
                &|_| false,
            );
        }
        let members = members.into_inner();
        let Some(condition) = (!members.is_empty())
            .then(|| self.env.declaration.stated_condition(program))
            .flatten()
        else {
            return Vec::new();
        };
        let mut found = Vec::new();
        // GEN-7b, condition 2: a side of an `||` is assumed of its own entry.
        let of_all = self.pack_predicates(&condition).into_iter();
        let of_one = self.entry_predicates().into_iter();
        let stated = (of_all.map(|each| (None, each)))
            .chain(of_one.map(|(entry, each)| (Some(entry), each)));
        for (entry, predicate) in stated {
            for member in &members {
                let Type::PackMember { pack, key, .. } = member else {
                    continue;
                };
                if *pack != predicate.pack || entry.as_ref().is_some_and(|entry| entry != member) {
                    continue;
                }
                let binding = [(predicate.bound, predicate.argument(member, key))];
                let stated = self.stated_guarantees(&predicate.body, &binding);
                found.extend(
                    stated
                        .into_iter()
                        .map(|(operator, operands, result, asking)| Requirement {
                            index: usize::MAX,
                            operator,
                            operands,
                            result,
                            asking,
                        }),
                );
            }
        }
        found
    }

    /// GEN-7, GEN-16: whether the enclosing declaration states that
    /// `operator` does not take these types: `!(add_(T, T) -> T)` alone
    /// in its `requires`, or joined to the rest by `&&`.
    pub(in crate::values) fn states_unmet(
        &self,
        (operator, asking): (OperatorRef, &Asking),
        operands: &[(SourceUse, Type)],
        result: Option<&Type>,
    ) -> bool {
        let Some(condition) = self.env.declaration.stated_condition(self.env.program) else {
            return false;
        };
        let mut calls = Vec::new();
        refused_calls(&condition, &mut calls);
        calls.iter().any(|call| {
            self.requirement_of(call, &[])
                .is_some_and(|(stated, types, arrow, stated_asking)| {
                    stated == operator
                        && stated_asking.options == asking.options
                        // GEN-16g: `!bump(var T)` says nothing of a
                        // candidate that takes a T as a value.
                        && asking.covers(&stated_asking)
                        && types.iter().eq(operands.iter().map(|(_, ty)| ty))
                        && arrow.as_ref() == result
                })
        })
    }

    /// The operator a constraint call written in the enclosing
    /// declaration's `requires` names, the types it is supplied with and
    /// the type its arrow states, with `binding` in place of a
    /// quantifier's name. `None` for one that names no operator, or is
    /// supplied with what is no type.
    pub(super) fn requirement_of(
        &self,
        call: &SourceUse,
        binding: &[(Location, Argument)],
    ) -> Option<Tested> {
        // What the `read` pass said a type written here means, with a
        // quantifier's name in place.
        // GEN-16b, GEN-8: infer a stated call's result in the declaring
        // phase. A graph's atomic input can decide the whole result type.
        let temporal = self.env.declaration_phase() == Some(Phase::Graph);
        self.requirement_read(call, temporal, &|node| {
            let ty = self.env.written_of(node.owner, node.used)?;
            let map: Vec<(Location, &Argument)> = binding
                .iter()
                .map(|(at, argument)| (*at, argument))
                .collect();
            Some(strip_null_where_resolved(substitute_within(ty, &map)))
        })
    }

    /// The same of a constraint call written in any declaration, with the
    /// types written in it as `type_at` reads them.
    pub(super) fn requirement_read(
        &self,
        call: &SourceUse,
        temporal: bool,
        type_at: &dyn Fn(&SourceUse) -> Option<Type>,
    ) -> Option<Tested> {
        let program = self.env.program;
        let (module, declarations) = self.named_declarations(call)?;
        let declaration = declarations.iter().copied().find(|&declaration| {
            program.modules[module].declarations[declaration].kind == DeclarationKind::Operator
        })?;
        let mut operands = Vec::new();
        for part in call.requirement_operands() {
            if !part.source_type() && !part.index_operand() {
                return None;
            }
            operands.push(type_at(&part)?);
        }
        let result = call.requirement_result(type_at)?;
        let operator = OperatorRef {
            module,
            declaration,
        };
        let asking = self.asking(
            (temporal, operator),
            call,
            &type_at,
            Some((&operands, result.as_ref())),
            (&self.env.signature.generics, &[]),
        )?;
        Some((operator, operands, result, asking))
    }

    /// GEN-10: the named operator requirements `node` cannot hold
    /// without, of `field`, a field of a value of the generic parameter
    /// declared at `subject`: those of an `each` over
    /// `field_types(S)`, `S` bound to that parameter, with its name in
    /// place of `field`. A conjunction has both sides', and a
    /// disjunction those both alternatives have, compared as resolved
    /// operations: the quantifier's name and how each is written do
    /// not matter.
    fn field_guarantees(&self, node: &SourceUse, subject: Location, field: &Type) -> Vec<Tested> {
        Self::guarantees(
            node,
            true,
            &|node| {
                let Some((bound, body)) = self.field_quantifier(node, subject) else {
                    return Vec::new();
                };
                let at = Location::new(self.env.file, bound.span);
                self.stated_guarantees(&body, &[(at, Argument::Type(field.clone()))])
            },
            &same_guarantee,
        )
    }

    /// GEN-10: the named operator requirements the body of a quantifier
    /// cannot hold without, its name bound by `binding`. A conjunction
    /// has both sides', and a disjunction those both alternatives
    /// resolve to alike.
    fn stated_guarantees(&self, node: &SourceUse, binding: &[(Location, Argument)]) -> Vec<Tested> {
        Self::guarantees(
            node,
            true,
            &|node| {
                if node.predicate() == Some(Predicate::Call) {
                    self.requirement_of(node, binding).into_iter().collect()
                } else {
                    Vec::new()
                }
            },
            &same_guarantee,
        )
    }

    /// GEN-10h: distribute negation over connectives before collecting
    /// positive facts. Alternatives retain only their common guarantees.
    pub(super) fn guarantees<T>(
        node: &SourceUse,
        positive: bool,
        evidence: &dyn Fn(&SourceUse) -> Vec<T>,
        same: &dyn Fn(&T, &T) -> bool,
    ) -> Vec<T> {
        let node = &node.condition_term();
        let mut facts = match node.predicate() {
            Some(Predicate::Not) => node.operand(Operand::Sole).map_or_else(Vec::new, |inner| {
                Self::guarantees(&inner, !positive, evidence, same)
            }),
            Some(Predicate::And | Predicate::Or) => {
                let Some((left, right)) = node.predicate_pair() else {
                    return Vec::new();
                };
                let mut left = Self::guarantees(&left, positive, evidence, same);
                let right = Self::guarantees(&right, positive, evidence, same);
                if (node.predicate() == Some(Predicate::And)) == positive {
                    left.extend(right);
                } else {
                    left.retain(|guarantee| right.iter().any(|other| same(guarantee, other)));
                }
                left
            }
            _ if positive => return evidence(node),
            _ => Vec::new(),
        };
        // A positive disjunction or negation may itself constrain a field
        // trial even when its operands supply no common positive bound.
        if positive && matches!(node.predicate(), Some(Predicate::Not | Predicate::Or)) {
            facts.extend(evidence(node));
        }
        facts
    }

    /// What the enclosing declaration's requirements say of a call of
    /// `operator` with the arguments `given`: `Some` when one of them
    /// is that call.
    ///
    /// GEN-7: "A generic body is checked under its stated
    /// requirements". A requirement is the call when it names the
    /// operator and is supplied with the arguments' types, each in its
    /// place: under `requires add_(T, T) -> T`, `add_(lhs, rhs)` of two
    /// `T` is a `T`, and so is `add_(rhs: b, lhs: a)`. An argument with
    /// no type of its own, a sequence or a tuple written out, is tried
    /// as the type the requirement supplies in its place: `[a] + [b]`
    /// under `requires add_(list<T>, list<T>) -> list<T>`.
    ///
    /// A requirement speaks for types of which one names a generic
    /// parameter of the declaration, its result's among them: any
    /// other call selects its candidate here, as it does in a body
    /// that has no generic parameter. `requested` is the output the
    /// call itself asks for, through the generic arguments it writes
    /// and the operator's defaults (GEN-8): a requirement that gives
    /// another is not this call. `expected` is the type the call's
    /// place expects, which chooses among requirements supplied alike.
    /// `written` is the operator's generic arguments as far as the call
    /// writes them, `make<T>()`: the requirement is one those agree
    /// with.
    ///
    /// GEN-7b, conditions 5 and 7: a use that gives an option, one that only
    /// requirements with options state, and one that several state with
    /// different results are none of this. Nor is one of an operator of which
    /// a candidate takes a place, nor one in the value code of a graph.
    /// [`Typer::stated_use`] says what those come to, and each instance
    /// selects their candidate.
    pub(in crate::values) fn required(
        &mut self,
        operator: OperatorRef,
        given: &[&Given],
        (requested, expected): (Option<&Type>, Option<&Type>),
        written: Option<&[Option<Argument>]>,
    ) -> Option<Required> {
        let Some(Detail::Callable(public)) = self.env.program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return None;
        };
        if given
            .iter()
            .any(|argument| argument.key.public_parameter(public).is_none())
        {
            return None;
        }
        // GEN-16b, condition 5: what answers a graph's requirement may be a
        // temporal candidate, and an anonymous value function takes a value
        // one.
        if !self.modes.graph() && self.env.declaration_phase() == Some(Phase::Graph) {
            return None;
        }
        let mut stating = self.stating(operator, given, (requested, expected), written);
        // A quantified use has no fixed slot. Let stated_use defer
        // the actual selection to each instance (GEN-7e).
        stating.retain(|said| said.required.index != usize::MAX);
        // GEN-16g, condition 3: where the candidate that an instance selects
        // takes a place, what the body gives it is one (FN-15). A `var` mark
        // is the candidate's, so the instance tells.
        if stating.is_empty()
            || options::takes_place(self.env.program, self.env.test_candidates, operator)
        {
            return None;
        }
        let asked = self.call_asking((operator, public), given.iter().copied());
        if !asked.options.is_empty() {
            return None;
        }
        if stating.iter().any(|said| said.asking.options.is_empty())
            && let Some(at) = first_operand(public, given)
        {
            self.note_stated(
                operator,
                at,
                stating
                    .iter()
                    .map(|said| (said.required.index, said.asking.options.is_empty())),
            );
        }
        stating.retain(|said| said.asking.options.is_empty());
        let result = said_result(&stating).ok()?;
        stating
            .into_iter()
            .map(|said| said.required)
            .find(|required| required.result == result)
    }

    /// GEN-7b, conditions 4 to 7: what a use of `operator` that a
    /// requirement of the body states gives there, whatever options either
    /// names. The requirements that name the options of the use decide its
    /// type, and where none does, all that state it. It is unknown where
    /// those write different results or none. `None` where no requirement states the use. `written` is as
    /// for [`Typer::required`].
    pub(in crate::values) fn stated_use(
        &mut self,
        (operator, public): (OperatorRef, &Signature),
        given: &[Given],
        (requested, expected): (Option<&Type>, Option<&Type>),
        written: Option<&[Option<Argument>]>,
    ) -> Option<StatedUse> {
        let operands: Vec<&Given> = given
            .iter()
            .filter(|argument| argument.key.generic_parameter(public).is_none())
            .collect();
        let mut stating = self.stating(operator, &operands, (requested, expected), written);
        if stating.is_empty() {
            return None;
        }
        let mut options = self.call_asking((operator, public), given).options;
        let mut named = HashSet::new();
        let mut incomplete = None;
        let mut unmatched = Vec::new();
        // GEN-7b.7: an exact match takes precedence over a contextual fit.
        if stating.iter().any(|said| said.asking.options == options) {
            named.extend(options.iter().map(|option| option.name.clone()));
            unmatched = stating
                .extract_if(.., |said| said.asking.options != options)
                .collect();
        } else {
            // GEN-16i: fit each option once per requirement. Keep the first
            // requirement's fitting types for the suggested correction.
            let mut first = true;
            let mut fitting = Vec::new();
            // Extract the complete matches so the original requirements
            // remain available for the diagnostic if none matches.
            let matching: Vec<_> = stating
                .extract_if(.., |said| {
                    let mut count = 0;
                    for (index, option) in options.iter().enumerate() {
                        if let Some(expected) =
                            said.asking.options.iter().find(|o| o.name == option.name)
                            && self.option_fits(option, expected, given)
                        {
                            named.insert(option.name.clone());
                            count += 1;
                            if first && expected != option {
                                fitting.push((index, expected.clone()));
                            }
                        }
                    }
                    first = false;
                    count == options.len() && count == said.asking.options.len()
                })
                .collect();
            if matching.is_empty() {
                for (index, expected) in fitting {
                    options[index] = expected;
                }
                incomplete = Incomplete::of(options, &stating);
            } else {
                unmatched = std::mem::replace(&mut stating, matching);
            }
        }
        // GEN-16i, conditions 3 and 4: credit the matches with the options
        // given, or keep the incomplete requirements credited if none fits.
        if let Some(at) = first_operand(public, &operands) {
            self.note_stated(
                operator,
                at,
                stating
                    .iter()
                    .map(|said| (said.required.index, true))
                    .chain(unmatched.iter().map(|said| (said.required.index, false)))
                    .filter(|(index, _)| *index != usize::MAX),
            );
        }
        let gives = said_result(&stating)
            .ok()
            .flatten()
            .unwrap_or(Type::Unknown);
        let first = stating.into_iter().next()?;
        Some(StatedUse {
            gives,
            operands: first.required.operands,
            named,
            incomplete,
        })
    }

    /// The requirements of the body that state a call of `operator` with the
    /// arguments `given`, whatever options either names (GEN-7b): see
    /// [`Typer::required`] for the others.
    fn stating(
        &mut self,
        operator: OperatorRef,
        given: &[&Given],
        (requested, expected): (Option<&Type>, Option<&Type>),
        written: Option<&[Option<Argument>]>,
    ) -> Vec<Stating> {
        let own = self.stated_for();
        if own.is_empty() {
            return Vec::new();
        }
        let Some(Detail::Callable(public)) = self.env.program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return Vec::new();
        };
        let mut requirements = self.requirements();
        // GEN-7b, GEN-10h: what an `each` states of the pack's members it
        // states of each one that this use gives. No position among the
        // requirements answers it: each instance selects (GEN-7e).
        let types: Vec<_> = given.iter().map(|argument| argument.ty()).collect();
        requirements.extend(self.member_requirements(&types));
        if !requirements
            .iter()
            .any(|requirement| requirement.operator == operator)
        {
            return Vec::new();
        }
        self.note_apart((operator, public), given, &requirements);
        // EXPR-2: "Named arguments use the selected public callable's
        // parameter names". Each argument is given to one of the
        // operator's own parameters, by its position or by that
        // parameter's name (GEN-4). A name the operator does not
        // declare is an option of a candidate, which has no place here.
        let mut places: Vec<RequiredPlace> = Vec::with_capacity(given.len());
        for argument in given {
            let Some(parameter) = argument.key.public_parameter(public) else {
                continue;
            };
            // One read as the type of its place whose first reading
            // stands was reported itself: the call is not judged here.
            if argument.by_place && !argument.retried {
                return Vec::new();
            }
            // A requirement names ordinary operands (GEN-16). Their
            // positions skip the configuration slots from FN-18.
            let operand = (!public.parameters[parameter].configuration).then(|| {
                public.parameters[..parameter]
                    .iter()
                    .filter(|parameter| !parameter.configuration)
                    .count()
            });
            places.push(RequiredPlace { operand, parameter });
        }
        // Past the function's bound no argument is tried, and the call
        // is left to be not judged where its candidates are read.
        if self.rereads == 0 && given.iter().any(|argument| argument.retried) {
            return Vec::new();
        }
        // What the call's place expects, where that is known.
        let wanted = expected.filter(|expected| !no_context(expected));
        let mut found: Vec<Stating> = Vec::new();
        // The argument given to each place, in the operator's order.
        let mut ordered: Vec<_> = given
            .iter()
            .filter(|argument| argument.key.public_parameter(public).is_some())
            .zip(&places)
            .filter_map(|(&argument, place)| Some((place.operand?, argument)))
            .collect();
        ordered.sort_unstable_by_key(|&(operand, _)| operand);
        if ordered
            .iter()
            .enumerate()
            .any(|(index, &(operand, _))| index != operand)
        {
            return Vec::new();
        }
        for requirement in requirements {
            // One that names a generic parameter of the declaration,
            // among the types it is supplied with or in its result:
            // `make() -> T`.
            let generic = requirement
                .operands
                .iter()
                .chain(&requirement.result)
                .any(|ty| mentions(ty, &own))
                // Or only in an option: `paced{mode: M}(i64)` (GEN-16h).
                || requirement
                    .asking
                    .options
                    .iter()
                    .any(|option| match &option.given {
                        Argument::Type(ty) => mentions(ty, &own),
                        Argument::Constant(constant) => constant.value.names_one_of(&own),
                        _ => false,
                    });
            if requirement.operator != operator
                || requirement.operands.len() != ordered.len()
                || !generic
            {
                continue;
            }
            // GEN-8: what the call requests is what it gets. Under
            // `requires window(T) -> list<T, 5>`, a `window(value)` that
            // takes the operator's default of three is another call, and
            // so is a `window<T, 5>(value)` under `requires window(T)`,
            // which asks for that default.
            let Some(asks) = self.asked_by(&requirement) else {
                continue;
            };
            if let Some(requested) = requested
                && !asks
                    .as_ref()
                    .is_some_and(|asks| self.admits(requested, asks))
            {
                continue;
            }
            // GEN-8: "A call may supply its generic arguments as a
            // generic constructor does". With them in place, what the
            // operator's own signature says of a parameter or of the
            // result is what the requirement says of it.
            if let Some(written) = written {
                // What the call does not write is left open, and agrees
                // with any: with `operator make<A, B>() -> tuple<A, B>`,
                // `make<T>()` asks for a `tuple<T, _>`, which a
                // requirement `make() -> tuple<U, T>` is not.
                let explicit: Vec<Argument> = written
                    .iter()
                    .zip(&public.generics)
                    .map(|(argument, generic)| {
                        argument.clone().unwrap_or_else(|| match generic.kind {
                            GenericKind::Value(_) => Argument::Constant(unsaid()),
                            _ => Argument::Type(Type::Unknown),
                        })
                    })
                    .collect();
                let map: Vec<(Location, &Argument)> =
                    fixed(&public.generics).zip(&explicit).collect();
                let agrees = public
                    .parameters
                    .iter()
                    .filter(|parameter| !parameter.configuration)
                    .zip(&requirement.operands)
                    .all(|(parameter, operand)| {
                        self.admits(&substitute_within(&parameter.ty, &map), operand)
                    })
                    && match (&public.result, &requirement.result) {
                        (Some(declared), Some(result)) => {
                            self.admits(&substitute_within(declared, &map), result)
                        }
                        _ => true,
                    };
                if !agrees {
                    continue;
                }
            }
            let mut supplied = true;
            for (operand, &(_, argument)) in requirement.operands.iter().zip(&ordered) {
                supplied &= if argument.retried {
                    // Read again as the type supplied; what the trial
                    // reports is taken back.
                    argument
                        .node
                        .as_ref()
                        .is_some_and(|node| self.fits_place(node, operand, false))
                } else {
                    *operand == argument.value.ty
                        || argument.alone.is_some()
                            && argument
                                .node
                                .as_ref()
                                .is_some_and(|node| self.fits_place(node, operand, false))
                };
                if !supplied {
                    break;
                }
            }
            if !supplied {
                continue;
            }
            // What the call gives: what its arrow states, or where it
            // states none what the operator's defaults make its result, or
            // what the operator declares for the types supplied.
            let result = requirement
                .result
                .or(asks)
                .or_else(|| declared_result(self, operator, public, &requirement.operands));
            // GEN-5: "Match candidates against the requested output
            // before inputs". Of two requirements supplied alike, the
            // one that gives what the call's place expects is the
            // call: under `convert(T) -> i64 && convert(T) -> f64`
            // a place that expects an `f64` takes the second.
            let gives = match (wanted, result.as_ref()) {
                (Some(wanted), Some(result)) => self.admits(wanted, result),
                _ => true,
            };
            let required = Required {
                index: requirement.index,
                result,
                operands: requirement.operands,
                places: places.clone(),
            };
            found.push(Stating {
                required,
                asking: requirement.asking,
                gives,
            });
        }
        // With none that gives it, those supplied alike stand, and their
        // type is reported where it does not fit.
        if found.iter().any(|said| said.gives) {
            found.retain(|said| said.gives);
        }
        found
    }

    /// GEN-7b, conditions 4 and 5: whether the body's `requires` states the
    /// use, at `at`, of `operator` as a function that takes `operands` and
    /// gives `result`, whatever options the requirement names. It gives no
    /// option: beside it is what `requires.incomplete` says of the use, where
    /// each that states it names one (GEN-16i, condition 2).
    pub(in crate::values) fn states_function(
        &self,
        (operator, at): (OperatorRef, Location),
        operands: &[&Type],
        result: Option<&Type>,
    ) -> (bool, Option<Incomplete>) {
        let requirements = self.requirements();
        let stating = requirements.into_iter().filter(|requirement| {
            requirement.operator == operator
                && requirement.operands.iter().eq(operands.iter().copied())
                && requirement.matches_callback_result(result)
        });
        let stating: Vec<Stating> = stating
            .map(|requirement| Stating {
                required: Required {
                    index: requirement.index,
                    result: requirement.result,
                    operands: requirement.operands,
                    places: Vec::new(),
                },
                asking: requirement.asking,
                gives: true,
            })
            .collect();
        let complete = stating.iter().any(|said| said.asking.options.is_empty());
        self.note_stated(
            operator,
            at,
            stating.iter().map(|said| {
                (
                    said.required.index,
                    !complete || said.asking.options.is_empty(),
                )
            }),
        );
        let incomplete = (!complete).then(|| Incomplete::of(Vec::new(), &stating));
        (!stating.is_empty(), incomplete.flatten())
    }
}

/// What the requirements that state a use say of it ([`Typer::stated_use`]).
pub(in crate::values) struct StatedUse {
    /// The type of the use, unknown where they do not give one.
    pub(in crate::values) gives: Type,
    /// The types the first of them is supplied with.
    pub(in crate::values) operands: Vec<Type>,
    /// The options of the use that one of them names with the same type or
    /// constant.
    pub(in crate::values) named: HashSet<String>,
    /// GEN-16i, condition 2: what `requires.incomplete` says of the use,
    /// where none names its options.
    pub(in crate::values) incomplete: Option<Incomplete>,
}

/// A requirement of the body that states a use of its operator (GEN-7b).
pub(super) struct Stating {
    /// What it says of the use.
    pub(super) required: Required,
    /// The options it names.
    pub(super) asking: Asking,
    /// Whether it gives what the use's place expects.
    pub(super) gives: bool,
}

/// GEN-7b, condition 7: the one result that `stating` write, `None` where
/// they write none. `Err` where they write more than one, and so say nothing
/// of the type: the order they are written in decides nothing. Where none
/// gives what the use's place expects, none states the use (condition 4): the
/// first is what the report of that names.
fn said_result(stating: &[Stating]) -> Result<Option<Type>, ()> {
    if let Some(first) = stating.first().filter(|said| !said.gives) {
        return Ok(first.required.result.clone());
    }
    let mut results = stating
        .iter()
        .filter_map(|said| said.required.result.as_ref());
    let Some(first) = results.next() else {
        return Ok(None);
    };
    if results.all(|result| result == first) {
        Ok(Some(first.clone()))
    } else {
        Err(())
    }
}

/// Whether two requirements are one, the modifiers they state among what
/// they ask (GEN-16g).
fn same_guarantee(left: &Tested, right: &Tested) -> bool {
    left == right && left.3.marks == right.3.marks
}

/// GEN-6d, GEN-16: the result that every candidate which meets a
/// requirement supplied with the types `operands` gives, as the operator
/// declares it: the `Point` of `as_point<T>(value: T) -> Point`, and the
/// `T` of `first<V>(items: list<V>) -> V` under `requires first(list<T>)`.
///
/// `None` where candidates may differ, and each instance tells (GEN-7g):
///
/// - A declared `R?` or `result<R, error>`, for which one may give an R.
/// - One that names a generic no operand decides, or decides only where
///   the operand may be widened (GEN-16c): under `requires listed(T)` a
///   `listed<V>(value: V) -> list<V>` may have a candidate that takes a
///   `T?`, or a struct that `T` inherits from, and gives a list of those.
fn declared_result(
    typer: &mut Typer,
    operator: OperatorRef,
    public: &Signature,
    operands: &[Type],
) -> Option<Type> {
    if matches!(public.result, Some(Type::Nullable(_) | Type::Result { .. })) {
        return None;
    }
    if let Some(result) = determined_public_result(public) {
        return Some(result);
    }
    // GEN-6b, GEN-16c: even a container can be taken whole as any.
    // TYPE-9, TYPE-16: atomic and delta can erase a nested wrapper, so
    // matching their payloads does not determine the original type.
    let candidates = typer.requirement_candidates(operator, typer.modes.graph());
    let exact = |index: usize, pattern: &Type| {
        !pattern.any_part(
            &|ty| matches!(ty, Type::Atomic(_) | Type::Delta(_)),
            &|_| false,
        ) && !candidates.iter().any(|(_, _, candidate)| {
            public
                .candidate_parameters(candidate)
                .nth(index)
                .flatten()
                .is_some_and(|slot| {
                    matches!(
                        super::super::fit::not_null(Some(&candidate.parameters[slot].ty)),
                        Some(Type::Scalar(crate::types::Scalar::Any))
                    )
                })
        })
    };
    result_from_patterns(public, operands, exact)
}

/// GEN-6d, FN-17b: substitute generics fixed by exact input patterns.
/// A callback can take this declared type or a permitted plain payload.
pub(in crate::values) fn result_for_inputs<'a>(
    public: &Signature,
    operands: impl IntoIterator<Item = &'a Type>,
) -> Option<Type> {
    result_from_patterns(public, operands, |_, _| true)
}

fn result_from_patterns<'a>(
    public: &Signature,
    operands: impl IntoIterator<Item = &'a Type>,
    exact_input: impl Fn(usize, &Type) -> bool,
) -> Option<Type> {
    let result = public.result.as_ref()?;
    if let Some(result) = determined_public_result(public) {
        return Some(result);
    }
    // What stands within one of these is not widened.
    let exact: Vec<(&Type, &Type)> = public
        .parameters
        .iter()
        .zip(requirement_inputs(public, operands, &[]))
        .enumerate()
        .filter(|(index, (parameter, _))| exact_input(*index, &parameter.ty))
        .filter_map(|(_, (parameter, operand))| Some((&parameter.ty, operand?)))
        .filter(|(pattern, _)| {
            matches!(
                super::super::fit::not_null(Some(pattern)),
                Some(
                    Type::List { .. }
                        | Type::Set(_)
                        | Type::Dict { .. }
                        | Type::Tuple(_)
                        | Type::Named { .. }
                )
            )
        })
        .collect();
    let mut found = vec![None; public.generics.len()];
    for (pattern, operand) in &exact {
        super::super::unification::infer(pattern, operand, &public.generics, &mut found);
    }
    let decided: Vec<(Location, &Argument)> = public
        .generics
        .iter()
        .zip(&found)
        .filter_map(|(generic, argument)| Some((generic.at, argument.as_ref()?)))
        .collect();
    // A size or a pack, and a type nothing above decides, is left open.
    let open: Vec<Location> = public
        .generics
        .iter()
        .zip(&found)
        .filter(|(generic, argument)| {
            !matches!(argument, Some(Argument::Type(_)))
                || matches!(generic.kind, GenericKind::Pack { .. })
        })
        .map(|(generic, _)| generic.at)
        .collect();
    let agrees = exact.iter().all(|(pattern, operand)| {
        same_type(&substitute_within(pattern, &decided), operand) == Some(true)
    });
    if !agrees || mentions(result, &open) {
        return None;
    }
    let given = substitute_within(result, &decided);
    whole(&given).then_some(given)
}

/// The public result fixed independently of the operator's generics. An open
/// or operand-dependent result cannot supply an arbitrary arrowed result
/// (GEN-7, GEN-16).
pub(in crate::values) fn determined_public_result(public: &Signature) -> Option<Type> {
    let result = public.result.as_ref()?;
    let own: Vec<Location> = fixed(&public.generics).collect();
    (!mentions(result, &own) && whole(result)).then(|| result.clone())
}

/// A requirement as it is read at a call ([`Typer::requirements_read`]):
/// the operator it names, the types it is supplied with, each with
/// where it is written, the type its arrow states, and what else it asks.
pub(super) type Read = (OperatorRef, Vec<(SourceUse, Type)>, Option<Type>, Asking);

/// The type that an operand or an arrow of a requirement means where it is read.
pub(super) type RequirementType<'a> = dyn Fn(&SourceUse) -> Option<Type> + 'a;

/// The operator a constraint call names (GEN-16), through the binding
/// `resolve` gave its callee. `None` for a predicate, which names no
/// operator, and for a callee that binds no declaration.
pub(in crate::values) fn named_operator(
    program: &Program,
    call: &SourceUse,
) -> Option<OperatorRef> {
    let Binding::Declarations {
        module,
        declarations,
    } = program.binding_of(call.owner, call.used)?
    else {
        return None;
    };
    let declaration = declarations.iter().copied().find(|&declaration| {
        program.modules[*module].declarations[declaration].kind == DeclarationKind::Operator
    })?;
    Some(OperatorRef {
        module: *module,
        declaration,
    })
}

/// Read a GEN-16 requirement of the declaration `owner` using the types in
/// scope at this occurrence, and `bound`, what its generic parameters are.
pub(in crate::values) fn read_requirement(
    typer: &Typer<'_>,
    owner: (usize, usize),
    call: &SourceUse,
    written: &RequirementType<'_>,
    scope: (&[GenericParameter], &[(Location, &Argument)]),
) -> Option<Read> {
    let program = typer.env.program;
    let operator = named_operator(program, call)?;
    let temporal = asks_as_graph(program, owner);
    let mut operands = Vec::new();
    for part in call.requirement_operands() {
        if !part.source_type() && !part.index_operand() {
            return None;
        }
        let ty = written(&part)?;
        operands.push((part, ty));
    }
    let result = call.requirement_result(written)?;
    let asking = typer.asking((temporal, operator), call, written, None, scope)?;
    Some((operator, operands, result, asking))
}

/// A named operator requirement of a declaration (GEN-16): `add_(T, T)
/// -> T` requires that `add_` is callable with two values of `T`, and
/// that it gives a `T`.
pub(super) struct Requirement {
    /// Its position among the constraint calls that hold wherever the
    /// declaration's `requires` does ([`required_calls`]).
    pub(super) index: usize,
    /// The operator named.
    pub(super) operator: OperatorRef,
    /// The types it is supplied with, in order.
    pub(super) operands: Vec<Type>,
    /// The result its arrow states, when it has one.
    pub(super) result: Option<Type>,
    /// The options it names (GEN-16h), and which candidates it asks for.
    pub(super) asking: Asking,
}

impl Requirement {
    /// FN-17b, GEN-7b.4: a stated arrow must agree with the callback.
    /// Without one, states_callback already checked the public result.
    pub(super) fn matches_callback_result(&self, result: Option<&Type>) -> bool {
        self.result.as_ref().is_none_or(|stated| {
            result.is_some_and(|expected| crate::declared::agree(expected, stated))
        })
    }
}

/// The requirement of the enclosing declaration that a call is
/// (GEN-7): see [`Typer::required`].
pub(in crate::values) struct Required {
    /// Its position among the declaration's requirements
    /// ([`Requirement::index`]).
    pub(in crate::values) index: usize,
    /// The result its arrow states, when it has one.
    pub(in crate::values) result: Option<Type>,
    /// The types it is supplied with, in the operator's order.
    pub(in crate::values) operands: Vec<Type>,
    /// Each argument's two positions, in written argument order.
    pub(in crate::values) places: Vec<RequiredPlace>,
}

/// Where one argument of a call that a requirement supplies goes.
#[derive(Clone)]
pub(in crate::values) struct RequiredPlace {
    /// Position among the requirement's ordinary operands (GEN-16).
    /// A configuration argument has no operand position (FN-18).
    pub(in crate::values) operand: Option<usize>,
    /// Index in the public signature, including configuration (FN-18).
    pub(in crate::values) parameter: usize,
}

/// GEN-16: whether `condition` cannot hold without a named operator
/// requirement.
pub(super) fn names_operator(program: &Program, condition: &SourceUse) -> bool {
    let mut calls = Vec::new();
    required_calls(condition, &mut calls);
    calls
        .iter()
        .any(|call| named_operator(program, call).is_some())
}

/// The constraint calls of a condition that hold wherever the condition
/// does, including under a double negation (GEN-15, GEN-10h).
pub(super) fn required_calls(node: &SourceUse, calls: &mut Vec<SourceUse>) {
    implied_terms(
        node,
        true,
        &|term| term.predicate() == Some(Predicate::Call),
        calls,
    );
}

/// The constraint calls that hold nowhere a condition does: each under a
/// `!` that is the condition itself or a side of its `&&` (GEN-15).
fn refused_calls(node: &SourceUse, calls: &mut Vec<SourceUse>) {
    let node = &node.condition_term();
    match node.predicate() {
        Some(Predicate::Not) => calls.extend(
            node.operand(Operand::Sole)
                .map(|inner| inner.condition_term())
                .filter(|inner| inner.predicate() == Some(Predicate::Call)),
        ),
        Some(Predicate::And) => {
            for side in node.parts() {
                refused_calls(&side, calls);
            }
        }
        _ => {}
    }
}

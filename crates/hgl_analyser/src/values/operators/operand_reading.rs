//! Reads an operator's operands against its public signature during typing.
//! Brace schemas, collection literals and reflected callbacks can all
//! depend on the other operands (TYPE-5, GEN-8, FN-17).

use super::*;
use crate::values::inference::partial_bindings;
use crate::values::unification::incomplete;

impl<'a> Typer<'a> {
    /// TYPE-5: a braced operand can receive a public schema from a written
    /// generic, its result or its siblings. Its own provisional reading is
    /// never evidence for that schema, including inside an explicit collection.
    fn operator_brace_schemas(
        &mut self,
        (operator, public): (OperatorRef, &Signature),
        expected: Option<&Type>,
        known: &[Option<Argument>],
        written: &[(&Key, Written<'_>, Option<&Expr>)],
    ) -> Vec<Option<Type>> {
        let targets: Vec<_> = written
            .iter()
            .filter_map(|(key, node, ready)| {
                let slot = key.public_parameter(public)?;
                (ready.is_none()
                    && public.parameters[slot].pack.is_none()
                    && contains_braced_literal(*node))
                .then_some(slot)
            })
            .collect();
        if targets.is_empty() {
            return Vec::new();
        }
        let mut sources = vec![None; public.parameters.len()];
        // GEN-2b, EXPR-5: the same with what only integer literals say left out.
        let mut firm = sources.clone();
        if known.iter().any(Option::is_none) {
            let mark = self.mark();
            for (key, node, ready) in written {
                let Some(slot) = key.public_parameter(public) else {
                    continue;
                };
                if public.parameters[slot].pack.is_some() || targets.as_slice() == [slot] {
                    continue;
                }
                let before = self.results.diagnostics.len();
                let (actual, settled) = match ready {
                    Some(value) => (value.ty.clone(), value.ty.clone()),
                    None => {
                        let value = self.expression_use(*node, Some(&Type::Hole));
                        let settled = non_literal_type(&value);
                        (value.ty, settled)
                    }
                };
                if self.results.diagnostics.len() == before && whole(&actual) && !open(&actual) {
                    let evidence = |actual: Type| match ready {
                        Some(_) => Some(actual),
                        None => bracket_evidence(*node, &public.parameters[slot].ty, &actual),
                    };
                    sources[slot] = evidence(actual);
                    firm[slot] = evidence(settled);
                }
            }
            self.take_back(mark, false);
        }
        let own: Vec<_> = public.generics.iter().map(|generic| generic.at).collect();
        let mut schemas = vec![None; public.parameters.len()];
        for slot in targets {
            // What the other operands say of the operator's generics.
            let inferred = |sources: &[Option<Type>]| {
                let mut found = known.to_vec();
                if found.iter().any(Option::is_none) {
                    let mut supplied: Vec<_> = sources.iter().map(Option::as_ref).collect();
                    supplied[slot] = None;
                    self.infer_operator_inputs(public, &mut found, &supplied);
                }
                found
            };
            let found = inferred(&sources);
            let partial = Self::open_brace_schema(public, slot, inferred(&firm), written);
            let bindings: Vec<_> = own
                .iter()
                .copied()
                .zip(&found)
                .filter_map(|(at, arg)| Some((at, arg.as_ref()?)))
                .collect();
            let ty = substitute_within(&public.parameters[slot].ty, &bindings);
            schemas[slot] = if whole(&ty) && !no_context(&ty) && !mentions(&ty, &own) {
                // GEN-2b: an integer literal fixes no member beside the fields.
                Some(partial.unwrap_or_else(|| self.collection_context(ty)))
            } else {
                self.argument_brace_schema((operator, public), slot, written, expected)
                    .or(partial)
            };
        }
        schemas
    }

    /// TYPE-5, GEN-2b: the type of the operand at `slot` with a hole for each
    /// generic that `found` leaves open, which a candidate then types. Only for
    /// one that writes `{field: value}`, where each has its whole struct.
    fn open_brace_schema(
        public: &Signature,
        slot: usize,
        found: Vec<Option<Argument>>,
        written: &[(&Key, Written<'_>, Option<&Expr>)],
    ) -> Option<Type> {
        let (_, literal, _) = written
            .iter()
            .find(|(key, ..)| key.public_parameter(public) == Some(slot))?;
        if !contains_field_literal(*literal) {
            return None;
        }
        let settled: Vec<_> = found
            .into_iter()
            .map(|value| {
                value.filter(|value| !matches!(value, Argument::Type(ty) if incomplete(ty)))
            })
            .collect();
        let bindings = partial_bindings(&public.generics, &settled);
        let ty = substitute_within(&public.parameters[slot].ty, &bindings);
        settles_field_schemas(*literal, &ty).then_some(ty)
    }

    /// GEN-5d: a sibling dictionary or set may have its own type. Read
    /// siblings on trial so unresolved field names cannot supply evidence.
    fn argument_brace_schema(
        &mut self,
        (operator, public): (OperatorRef, &Signature),
        slot: usize,
        written: &[(&Key, Written<'_>, Option<&Expr>)],
        expected: Option<&Type>,
    ) -> Option<Type> {
        let (target, (key, literal, _)) = written
            .iter()
            .enumerate()
            .find(|(_, (key, ..))| key.public_parameter(public) == Some(slot))?;
        if written.len() < 2 || !contains_field_literal(*literal) || !self.may_reread() {
            return None;
        }
        // Every argument in written order (EXPR-2), the literal as `literal_read`
        // reads it, so that each sees what those before it assigned.
        let read_in_order = |typer: &mut Self, literal_read: &dyn Fn(&mut Self) -> Given| {
            written
                .iter()
                .enumerate()
                .map(|(at, (key, node, ready))| match ready {
                    _ if at == target => literal_read(typer),
                    Some(value) => Given {
                        node: Some(node.retain()),
                        ..Given::witness((*key).clone(), (*value).clone())
                    },
                    None => typer.give((*key).clone(), node.retain()),
                })
                .collect::<Vec<_>>()
        };
        let unread = |_: &mut Self| Given {
            node: Some(literal.retain()),
            ..Given::witness(
                (*key).clone(),
                Expr::unsettled(ExprKind::Unread, Type::Hole, literal.at()),
            )
        };
        let mut mark = self.mark();
        let mut given = read_in_order(self, &unread);
        // EXPR-2, EXPR-3: the skipped field may assign a later argument's
        // local. Its declared type stands. The ordered read checks assignment.
        if self.results.diagnostics.as_slice()[mark.results.diagnostics..]
            .iter()
            .any(|report| report.code.as_str() != codes::BINDING_UNASSIGNED)
        {
            self.take_back(mark, false);
            return None;
        }
        let mut reading = AsWritten::Unasked;
        let mut schema =
            self.candidate_brace_schema(operator, &mut given, target, expected, &mut reading);
        if matches!(reading, AsWritten::Asked) {
            // Read again with the literal in its own place, not after the
            // arguments that follow it.
            self.take_back(mark, false);
            mark = self.mark();
            given = read_in_order(self, &|typer| typer.give((*key).clone(), literal.retain()));
            let placeholder = unread(self);
            let literal = std::mem::replace(&mut given[target], placeholder);
            reading = AsWritten::Read(Box::new(literal));
            schema =
                self.candidate_brace_schema(operator, &mut given, target, expected, &mut reading);
        }
        self.take_back(mark, false);
        let schema = schema?;
        supplies_field_schema(*literal, &schema).then_some(schema)
    }

    /// GEN-2b, TYPE-9: settles the `T` of an `atomic<T>` result at an `i64?`
    /// place before an operand takes its context from it. The operands are
    /// read on trial, as only one that makes T a nullable goes before the place.
    fn settle_atomic_place(&mut self, request: &mut PublicRequest<'_, 'a>) {
        let public = request.call.public;
        let Some(place) = request.call.expected.filter(|place| !no_context(place)) else {
            return;
        };
        if request.binding != PlaceBinding::Binds
            || atomic_result_input(public, place, &request.found).is_none()
            || !self.may_reread()
        {
            return;
        }
        let mark = self.mark();
        let probe = self.read_operator_arguments(
            request.signature,
            request.operands.iter().cloned(),
            OperatorContext {
                generics: Some(&request.found),
                said: &request.explicit,
                brace_schemas: &[],
                call_at: None,
                probing_callback: true,
                lambda_kinds: &request.lambda_kinds,
            },
            request.pack.as_ref(),
            request.call.replay,
            &[],
        );
        let clean = self.take_back(mark, false);
        let supplied = if clean {
            public_inputs(public, &probe)
        } else {
            Vec::new()
        };
        from_place(public, Some(place), &supplied, &mut request.found);
    }

    /// EXPR-5, FN-17: reads once each argument that is itself a call, where the
    /// operator takes a function. What selects the function is learned from
    /// readings of its siblings that are taken back, and a call among them would
    /// be read for each, several times more at each level that such calls nest.
    /// One that has its whole type with nothing expected of it is given that
    /// type in every trial, as an entry of a spread is. A call of a generic
    /// function is left out, for its place can decide its arguments (GEN-2). One
    /// whose type stays open is read again with the others, and counted.
    fn read_called_operands(&mut self, request: &mut PublicRequest<'_, 'a>) {
        let public = request.call.public;
        // GEN-8: a written pack gives its entries their types. CTRL-10: a block
        // may assign what another argument reads, so all keep their order.
        if request.call.replay.is_some()
            || request.pack.is_some()
            || !(public.parameters.iter())
                .any(|parameter| matches!(parameter.ty, Type::Function(_)))
            || (request.operands.iter())
                .any(|(_, node, _)| crate::values::operands::has_ordered_block(node))
        {
            return;
        }
        for (key, node, ready) in &mut request.operands {
            if ready.is_some()
                || public_function(public, key).is_some()
                || !self.calls_by_own_types(node)
            {
                continue;
            }
            let mark = self.mark();
            let given = self.give(key.clone(), node.clone());
            let stands = !given.by_place
                && given.alone.is_none()
                && whole(given.ty())
                && !open(given.ty())
                && !matches!(given.ty(), Type::Function(_));
            // ERR-9: one that is rejected stands with its report, for no other
            // reading says more, and the call around it is then not judged.
            if stands
                || self.results.diagnostics.len() != mark.results.diagnostics
                || self.reported_within(node)
            {
                *ready = Some(given.value);
                continue;
            }
            // `give` has counted one that it took back (`retried`).
            let counted = given.retried;
            self.take_back(mark, false);
            if !counted && !self.may_reread() {
                // The spent allowance is reported, and nothing reads it again.
                let unread = Expr::unsettled(ExprKind::Unread, Type::Unknown, node.at());
                *ready = Some(unread);
            }
        }
    }

    /// Whether `node` calls, by its name, an operator or a function with no
    /// generic parameters: its arguments say what its result is.
    fn calls_by_own_types(&self, node: &SourceUse) -> bool {
        let Some(callee) = node.ungrouped().callee() else {
            return false;
        };
        if !callee.is_name() || self.source_local(&callee).is_some() {
            return false;
        }
        self.named_declarations(&callee)
            .is_some_and(|(module, declarations)| {
                let module = &self.env.program.modules[module];
                declarations.iter().all(|&index| {
                    module.declarations[index].kind == DeclarationKind::Operator
                        || matches!(&module.details[index], Detail::Callable(signature)
                            if signature.generics.is_empty())
                })
            })
    }

    /// Reads the arguments of a named call in source order, against what
    /// the operator's public signature says of them.
    pub(super) fn read_operator_operands(
        &mut self,
        request: &mut PublicRequest<'_, 'a>,
    ) -> Vec<Given> {
        self.read_called_operands(request);
        self.settle_atomic_place(request);
        let public = request.call.public;
        let operands: Vec<_> = request
            .operands
            .iter()
            .map(|(key, node, ready)| (key, node.view(), ready.as_ref()))
            .collect();
        let brace_schemas = self.operator_brace_schemas(
            (request.call.operator, public),
            request.call.expected.filter(|ty| !no_context(ty)),
            &request.found,
            &operands,
        );
        let (context, literal_only) = self.callback_context(request, &brace_schemas);
        let written = std::mem::take(&mut request.operands);
        let mut given = self.read_operator_arguments(
            request.signature,
            written,
            OperatorContext {
                generics: context.as_deref(),
                said: &request.explicit,
                brace_schemas: &brace_schemas,
                call_at: Some(Location::new(self.env.file, request.call.name.span)),
                probing_callback: false,
                lambda_kinds: &request.lambda_kinds,
            },
            request.pack.as_ref(),
            request.call.replay,
            &request.candidates,
        );
        // Each candidate reads such a callback again, with what its own
        // parameters make of the literal (GEN-6, FN-17).
        for argument in &mut given {
            if argument.by_function
                && argument.dependent_callback.is_none()
                && public_function(public, &argument.key).is_some_and(|ty| {
                    matches!(ty, Type::Function(template) if template.named_pack.is_none())
                        && mentions(ty, &literal_only)
                })
            {
                argument.value.kind = ExprKind::Unread;
                argument.value.ty = Type::Hole;
            }
        }
        if let Some(pack) = &request.pack {
            self.note_written_pack(public, pack, &mut given);
        }
        self.type_written_collections(public, &request.explicit, &mut given);
        self.type_dependent_generic_values(public, &request.found, &mut given);
        let sequence = request.explicit.first().and_then(Option::as_ref);
        self.read_sliced_row(request.signature.0, public, sequence, &mut given);
        self.note_symbolic_places(public, &request.found, &mut given);
        given
    }

    /// GEN-7d, GEN-7e: a bound such as T in {list<V>} supplies the
    /// collection shape now and leaves V for each instance to fill in.
    fn collection_context(&self, pattern: Type) -> Type {
        if matches!(
            crate::values::fit::not_null(Some(&pattern)),
            Some(Type::Parameter { .. })
        ) && let Some(equal) = self.flow.equal_types()
            && let Some(shape) = equal
                .projections([&pattern])
                .map(|[ty]| ty)
                .find(|shape| whole(shape) && aggregate_pattern(shape))
        {
            self.results.defer_type_fit();
            return shape;
        }
        pattern
    }

    /// EXPR-8, EXPR-9, ERR-2: a public type can guide a literal or tag.
    /// GEN-8 fixes its entries only where a written argument determines them.
    fn type_written_collections(
        &mut self,
        public: &Signature,
        explicit: &[Option<Argument>],
        given: &mut [Given],
    ) {
        let public_bindings = written_bindings(public, explicit);
        let places: Vec<_> = public_bindings.iter().map(|(at, _)| *at).collect();
        for argument in given {
            let Some(parameter) = written_input_parameter(public, &argument.key) else {
                continue;
            };
            let fixed = !places.is_empty() && mentions(&parameter.ty, &places);
            if fixed {
                self.type_written_literal(parameter, &public_bindings, argument);
                let pattern = substitute_within(&parameter.ty, &public_bindings);
                self.type_written_constructor(public, pattern, argument);
            }
            if !argument.by_place {
                continue;
            }
            let mut pattern =
                self.collection_context(substitute_within(&parameter.ty, &public_bindings));
            // GEN-2, GEN-8, TYPE-10: writing T in list<T, N> fixes the
            // entries. Only a size still owned by the operator is inferred.
            if fixed
                && let Type::List {
                    size: Some(size), ..
                } = &mut pattern
                && let ConstantValue::Parameter { at, .. } =
                    crate::values::unification::binding_pattern(&size.value)
                && !places.contains(at)
                && public.generics.iter().any(|generic| generic.at == *at)
                && let Some(count) = written_list_count(argument.source())
            {
                *size = count;
            }
            if !known_collection(&pattern, public, fixed) {
                continue;
            }
            // TYPE-5: a braced operand may already have its public schema.
            // GEN-5h: keep the written element types even through an any
            // candidate. GEN-5g leaves an any slot to the candidate.
            let keep = fixed && !has_any_slot(&pattern);
            if let Some(schema) = &argument.explicit
                && (!keep || *schema != pattern)
            {
                continue;
            }
            // ERR-2, GEN-8: a written type can complete the result
            // place of ok or err even when the payload is a variable.
            let tagged = !fixed
                && !public_bindings.is_empty()
                && argument.source().ungrouped().result_tag().is_some()
                && matches!(
                    crate::values::fit::not_null(Some(&pattern)),
                    Some(Type::Result { .. })
                );
            if argument.explicit.is_none()
                && !tagged
                && !written_collection_literal(&pattern, argument.source(), fixed)
            {
                continue;
            }
            let pattern = if keep {
                argument.by_place = false;
                // GEN-5k, GEN-5l: the public place can take null without
                // making a literal nullable. Only a nullable arm needs R4.
                match pattern {
                    Type::Nullable(payload) if !may_be_null(&argument.value) => *payload,
                    _ => pattern,
                }
            } else {
                pattern
            };
            argument.explicit =
                Some(fitted_input_pattern(&argument.value, &pattern).unwrap_or(pattern));
        }
    }
    /// A contextual literal may contain a computation or a read whose type
    /// is not settled. That dependency must settle before the call can
    /// choose a place for the literal. An empty list or null itself can
    /// still need the candidate's type.
    pub(in crate::values) fn contextual_operator_argument_pending(
        &self,
        argument: &Expr,
        replaying: bool,
    ) -> bool {
        let mut pending = false;
        walk_settling(argument, &mut |value| {
            if pending {
                return;
            }
            let dependency = match &value.kind {
                // A call with no result yet can itself need the
                // candidate's parameter type to select (GEN-5).
                ExprKind::Call {
                    callee: Callee::Unread,
                    ..
                } if open(&value.ty) => false,
                ExprKind::Local(_)
                | ExprKind::Narrowed(_)
                | ExprKind::Call { .. }
                | ExprKind::Captured { .. } => {
                    !whole(&value.ty) || self.category(value) == ValueCategory::Unsettled
                }
                _ => false,
            };
            pending = dependency || (replaying && contextual_type_is_pending(self, value));
        });
        pending
    }

    /// Read the arguments in source order. The public reading of a
    /// static argument can inform the output request (GEN-2, FN-17).
    /// GEN-6 leaves its final function template to each candidate.
    pub(super) fn read_operator_arguments(
        &mut self,
        (operator, public, dependent, candidate_evidence): (
            OperatorRef,
            &Signature,
            Option<&DependentPack>,
            bool,
        ),
        written: impl IntoIterator<Item = (Key, crate::values::SourceUse, Option<Expr>)>,
        OperatorContext {
            generics: context,
            said,
            brace_schemas,
            call_at,
            probing_callback,
            lambda_kinds,
        }: OperatorContext,
        pack: Option<&hir::TypePackArgument>,
        replay: Option<ReplayedCall<'_>>,
        candidates: &[Candidate<'_>],
    ) -> Vec<Given> {
        let declared =
            &self.env.program.modules[operator.module].declarations[operator.declaration];
        let mut defaulted = Vec::new();
        let resolved: Vec<_> = context
            .unwrap_or(said)
            .iter()
            .zip(&public.generics)
            .enumerate()
            .map(|(index, (value, generic))| {
                value
                    .clone()
                    .or_else(|| {
                        dependent?;
                        let default = self.default_constant(declared, generic)?;
                        defaulted.push(index);
                        Some(Argument::Constant(default))
                    })
                    // GEN-2, GEN-8, FN-17: an open value in a callback
                    // template must not bind itself and settle a default
                    // before a candidate supplies the callback's size.
                    .unwrap_or_else(|| {
                        crate::values::inference::unknown_argument(&generic.kind).clone()
                    })
            })
            .collect();
        let generic_places: Vec<_> = public.generics.iter().map(|generic| generic.at).collect();
        let map: Vec<_> = generic_places.iter().copied().zip(&resolved).collect();
        let evidence = dependent.map(|_| {
            CallbackEvidence::from_callables(
                self.env.program,
                [(
                    (operator.module, operator.declaration, public),
                    map.as_slice(),
                    defaulted.as_slice(),
                )],
            )
        });
        let fixed = public.positional_parameters().count();
        let inputs: Vec<_> = written.into_iter().collect();
        // For FN-17 selection the dependent arguments supply type
        // evidence even when written after the callback itself.
        let positional_pack = public
            .parameters
            .iter()
            .any(|p| p.pack == Some(Pack::Positional));
        let dependent_positions: Vec<_> = inputs
            .iter()
            .enumerate()
            .filter_map(|(index, (key, _, _))| {
                let captured = match key {
                    Key::Position(position) => *position >= fixed && !positional_pack,
                    Key::ForwardedPosition(None) => !positional_pack,
                    Key::Name(_) => key.public_parameter(public).is_none(),
                    Key::Callback(_) => true,
                    _ => false,
                };
                (dependent.is_some() && captured).then_some(index)
            })
            .collect();
        let dependent_values = if context.is_some() && replay.is_none() && dependent.is_some() {
            self.preview_dependent_operands(&inputs, &dependent_positions)
        } else {
            Vec::new()
        };
        let supplied: Vec<_> = dependent_values
            .iter()
            .map(|given| (given.key.name(), &given.value))
            .collect();
        let anonymous_entries: Vec<_> = dependent_values
            .iter()
            .filter(|argument| self.forwarded_function(argument))
            .filter_map(|argument| argument.node.as_ref())
            .filter(|node| node.ungrouped().lambda())
            .collect();
        let excluded = dependent.map_or_else(Vec::new, |pack| pack_exclusions(pack, &map));
        let result_shapes = dependent
            .filter(|_| evidence.as_ref().is_some_and(|value| !value.is_empty()))
            .and_then(|pack| {
                let parameter = public
                    .parameters
                    .iter()
                    .find(|parameter| parameter.at == pack.function)?;
                let Type::Function(template) = &parameter.ty else {
                    return None;
                };
                Some(self.sibling_result_shapes(
                    public,
                    template.result.as_ref(),
                    &map,
                    inputs.iter().filter_map(|(key, node, _)| {
                        Some((&public.parameters[key.public_parameter(public)?].ty, node))
                    }),
                ))
            })
            .unwrap_or_default();
        let law_inputs = dependent
            .and_then(|pack| {
                public
                    .parameters
                    .iter()
                    .position(|parameter| parameter.at == pack.function)
            })
            .filter(|&slot| {
                inputs.iter().any(|(key, node, ready)| {
                    key.public_parameter(public) == Some(slot)
                        && ready.is_none()
                        && (node.ungrouped().reference() || node.ungrouped().lambda())
                        && !(candidate_evidence && self.uses_callback_evidence(node))
                })
            })
            .map_or_else(Vec::new, |slot| {
                self.callback_law_inputs(
                    (operator.module, operator.declaration, public),
                    &defaulted,
                    slot,
                    inputs.iter().filter_map(|(key, node, ready)| {
                        Some((key.public_parameter(public)?, node, ready.as_ref()))
                    }),
                )
            });
        // GEN-8, FN-19: the place in the operator's pack of each entry that a
        // spread gives it, after the arguments written out for it.
        let forwarded_places = forwarded_places(inputs.iter().map(|(key, _, _)| key), fixed);
        let entry_names: Vec<_> = dependent_positions
            .iter()
            .map(|&index| inputs[index].0.name().map(str::to_string))
            .collect();
        inputs
            .into_iter()
            .enumerate()
            .map(|(position, (key, node, ready))| {
                let public_type = public_function(public, &key);
                let public_slot = key.public_parameter(public);
                let dependent_function = dependent.is_some_and(|pack| {
                    public_slot.is_some_and(|index| public.parameters[index].at == pack.function)
                });
                let fixed_template = |ty: &Type| {
                    matches!(ty, Type::Function(template) if template.named_pack.is_none())
                };
                let candidate_callback = || {
                    let node = ungrouped(node.clone());
                    if !self.is_static_callback(&node) {
                        return false;
                    }
                    candidates.iter().filter_map(|&(_, _, candidate)| {
                        // GEN-6: each candidate supplies the FN-17 template
                        // for its own options, including after the public
                        // positional slots and in a braced entry another
                        // candidate treats as configuration (EXPR-10).
                        let index = match public_slot {
                            Some(slot) => public.candidate_parameters(candidate).nth(slot).flatten(),
                            None if matches!(key, Key::Position(_)) => key.public_parameter(candidate),
                            None => {
                                let mapping = public.candidate_parameters(candidate).collect::<Option<Vec<_>>>()?;
                                key.named_candidate_parameter(candidate, public, &mapping)
                            }
                        }?;
                        Some(&candidate.parameters[index].ty)
                    }).any(|ty| {
                        // FN-17: a reflected anonymous input takes its
                        // written type where the template gives none.
                        matches!(ty, Type::Function(template)
                            if node.lambda() || template.named_pack.is_none())
                    })
                };
                // A reflected pack needs its public reading to establish
                // the arguments the operator admits (GEN-17). One whose
                // inputs a candidate's memberships resolve is read under
                // each candidate instead (GEN-34).
                let resolves_inputs = || {
                    matches!(public_type, Some(Type::Function(template))
                        if arguments_reach_unwritten(
                            &node.ungrouped(),
                            template.parameters.len(),
                            &excluded,
                            entry_names.iter().map(Option::as_deref),
                        ))
                };
                let dependent_callback = (candidate_evidence
                    && dependent_function
                    && ready.is_none()
                    && (self.uses_callback_evidence(&node) || resolves_inputs()))
                .then(|| match substitute_within(public_type?, &map) {
                    Type::Function(template) => Some(Box::new(DependentCallback {
                        template: *template,
                        inferred: Vec::new(),
                        supplied: dependent_positions.clone(),
                        excluded: excluded.iter().map(|name| (*name).to_string()).collect(),
                        call: None,
                        substitutions: map.iter().map(|(at, value)| (*at, (*value).clone())).collect(),
                        defaulted: defaulted.clone(),
                    })),
                    _ => None,
                })
                .flatten();
                // FN-17a, GEN-6j: a reflected anonymous function has the
                // kind of the candidate's parameter, not the operator's.
                let lambda_kind = public_slot
                    .filter(|_| node.ungrouped().lambda())
                    .and_then(|slot| lambda_kinds.get(slot).copied())
                    .unwrap_or_default();
                let by_function = dependent_callback.is_some()
                    || !candidates.is_empty()
                    && ready.is_none()
                    && (lambda_kind == LambdaKind::Each
                        || !dependent_function
                            && (public_type.is_some_and(fixed_template)
                                || public_type.is_none() && candidate_callback()));
                // GEN-29a (proposed), condition 2: where the written
                // types expand a pack of the caller's, an argument
                // written out for them has the type at its place among
                // them, where that is known.
                // GEN-8, GEN-29: a fixed input whose type spreads the pack
                // the call writes, `xs: tuple<...Ts>`, takes the written
                // types there.
                let spread_input = pack.and_then(|pack| {
                    let slot = key.public_parameter(public)?;
                    let parameter = &public.parameters[slot];
                    let at = public.generics.get(pack.parameter)?.at;
                    (parameter.pack.is_none()
                        && parameter
                            .ty
                            .any_part(&|part| crate::declared::spreads(part, at), &|_| false))
                    .then(|| {
                        PackTypes::new(&public.generics, std::slice::from_ref(pack))
                            .project(&parameter.ty, &map)
                            .ok()
                    })
                    .flatten()
                    .filter(|ty| !ty.is_untold())
                });
                let explicit = match &key {
                    _ if spread_input.is_some() => spread_input,
                    Key::Position(position) => position
                        .checked_sub(fixed)
                        .and_then(|index| self.written_entry(pack?, index)),
                    Key::ForwardedPosition(None) => forwarded_places[position]
                        .and_then(|index| self.written_entry(pack?, index)),
                    _ => None,
                };
                let explicit = explicit.as_ref();
                if let Some(replayed) = replay {
                    let functions = (by_function, dependent_callback);
                    self.replayed_argument((key, node), (replayed, position), explicit, functions)
                } else if let Some(value) = ready {
                    let (value, explicit) = self.fit_spread_entry(value, explicit);
                    Given {
                        node: Some(node),
                        explicit,
                        ..Given::witness(key, value)
                    }
                } else if dependent_callback.is_none()
                    && context.is_some()
                    && let Some(pattern) = public_type
                    && let Type::Function(mut template) = substitute_within(pattern, &map)
                {
                    template.value |= lambda_kind == LambdaKind::Value;
                    let inputs = if dependent_function {
                        CallbackInputs {
                            supplied: Some(&supplied),
                            anonymous_entries: &anonymous_entries,
                            excluded: &excluded,
                            evidence: evidence.as_ref(),
                            inferred: None,
                            result_shapes: &result_shapes,
                            law_inputs: &law_inputs,
                        }
                    } else {
                        CallbackInputs::default()
                    };
                    // GEN-5: with no candidate to select among, none can
                    // complete the callback's template (FN-17); the call's
                    // report is then that it has no candidate.
                    let unselectable = candidates.is_empty() && !dependent_function;
                    let (value, by_function) = self.read_public_callback(
                        &node,
                        &template,
                        &inputs,
                        (unselectable, by_function, lambda_kind),
                    );
                    // An open callback is left to selection, as one a
                    // candidate's template reads.
                    let open_callback = unselectable && !whole(&value.ty);
                    Given {
                        constant: None,
                        key,
                        node: Some(node),
                        value,
                        by_place: false,
                        alone: None,
                        by_function: by_function || open_callback,
                        type_evidence: true,
                        gives_on: None,
                        dependent_callback,
                        explicit: None,
                        retried: by_function,
                        spelled: None,
                        symbolic_place: None,
                    }
                } else if by_function {
                    // Read this callback under the candidate's
                    // template (FN-17).
                    let at = node.at();
                    Given {
                        constant: None,
                        key,
                        node: Some(node),
                        value: Expr {
                            kind: ExprKind::Unread,
                            ty: Type::Hole,
                            at,
                            category: ValueCategory::Unsettled,
                            widened: false,
                        },
                        by_place: false,
                        alone: None,
                        by_function: true,
                        type_evidence: true,
                        gives_on: None,
                        dependent_callback,
                        explicit: None,
                        retried: true,
                        spelled: None,
                        symbolic_place: None,
                    }
                } else if let Some(ty) = explicit {
                    let value = self.read_source(&node, argument_place(ty, &node));
                    let value = self.fit_input(value, ty, "the explicitly typed pack argument");
                    Given {
                        node: Some(node),
                        explicit: Some(ty.clone()),
                        ..Given::witness(key, value)
                    }
                } else if let Some(slot) = public_slot
                    && let Some(Some(schema)) = brace_schemas.get(slot)
                {
                    let fit = self.written_brace_fit(operator, public, slot, said, call_at);
                    let fit = self.public_input_fit(candidates, fit);
                    let mut given = self.give_in(key, node, Some((schema, fit)));
                    // TYPE-5, FN-17: during a callback probe the schema makes
                    // shorthand readable without fixing neighboring literals.
                    // GEN-5: one with a hole leaves the rest to each candidate.
                    if !probing_callback && !incomplete(schema) {
                        given.explicit = Some(schema.clone());
                    }
                    given
                } else if dependent_positions.contains(&position)
                    && self.deferred_pack_function(&node)
                {
                    // FN-8 and FN-17: an entry of a pack declared for a
                    // function goes to that function's own parameters,
                    // one of which may take a function.
                    let value = Expr::unsettled(ExprKind::Unread, Type::Hole, node.at());
                    Given {
                        node: Some(node),
                        ..Given::witness(key, value)
                    }
                } else {
                    let hint = written_branch_collection(self, public, said, &key, &node);
                    let hint = hint.as_ref().map(|ty| {
                        (ty, self.public_input_fit(candidates, ExpressionFit::InputPattern))
                    });
                    self.give_in(key, node, hint)
                }
            })
            .collect()
    }

    /// GEN-7: the argument at `position` of a deferred call, as its graph
    /// instance has settled it. GEN-2e, GEN-5d: a constructor keeps the type
    /// it has alone, so a candidate can still give it another one, as in the
    /// direct call.
    fn replayed_argument(
        &self,
        (key, node): (Key, SourceUse),
        (replayed, position): (ReplayedCall<'_>, usize),
        explicit: Option<&Type>,
        (by_function, dependent_callback): (bool, Option<Box<DependentCallback>>),
    ) -> Given {
        let settled = &replayed.arguments[position].value;
        let alone = if by_function || explicit.is_some() {
            None
        } else {
            self.settled_alone(&node, settled)
        };
        let by_place = replayed.contextual[position] && !by_function && alone.is_none();
        Given {
            constant: None,
            key,
            node: Some(node),
            value: settled.clone(),
            by_place,
            alone,
            by_function,
            type_evidence: true,
            gives_on: None,
            dependent_callback,
            explicit: explicit.cloned(),
            retried: by_place || by_function,
            spelled: None,
            symbolic_place: None,
        }
    }

    /// FN-17e: preview the dependent pack's type evidence. A lambda waits
    /// for the parameter it reaches to provide its function type.
    fn preview_dependent_operands(
        &mut self,
        inputs: &[(Key, SourceUse, Option<Expr>)],
        positions: &[usize],
    ) -> Vec<Given> {
        let mark = self.mark();
        let values = positions
            .iter()
            .map(|&index| {
                let (key, node, ready) = &inputs[index];
                let value = match ready {
                    Some(value) => value.clone(),
                    None if node.ungrouped().lambda() => {
                        Expr::unsettled(ExprKind::Unread, Type::Hole, node.at())
                    }
                    None => return self.give(key.clone(), node.clone()),
                };
                Given {
                    node: Some(node.clone()),
                    ..Given::witness(key.clone(), value)
                }
            })
            .collect();
        self.take_back(mark, false);
        values
    }

    /// Reads the function `node` under the operator's own `template`, for
    /// what it says of the call before a candidate is selected (GEN-2,
    /// FN-17), and whether each candidate reads it again (`by_function`).
    /// One that is read again leaves nothing of this reading but its type.
    fn read_public_callback(
        &mut self,
        node: &SourceUse,
        template: &FunctionType,
        inputs: &CallbackInputs<'_>,
        (unselectable, by_function, lambda_kind): (bool, bool, LambdaKind),
    ) -> (Expr, bool) {
        // OPS-2, GEN-10: a callback read against a reflected public
        // template waits for the reflected pack's validation before its
        // parts are checked (`check_reflected_public_callbacks`).
        let read = |typer: &mut Self, template: &FunctionType| {
            typer.with_position(
                Modes::DEFER_PARTS,
                typer.modes.defer_parts() || template.named_pack.is_some(),
                |typer| {
                    if unselectable {
                        typer.function_argument_with_inputs(node, template, inputs)
                    } else {
                        typer.operator_function_argument(node, template, inputs)
                    }
                },
            )
        };
        if lambda_kind == LambdaKind::Each {
            // GEN-6j: one kind that reads the function cleanly leaves it
            // to the candidates. Where neither does, no candidate takes
            // it, and the reading as the operator writes it is kept, with
            // what it reports.
            for kind in [template.value, !template.value] {
                let mark = self.mark();
                let mut template = template.clone();
                template.value = kind;
                let value = read(self, &template);
                if self.take_back(mark, false) {
                    return (value, by_function);
                }
            }
            return (read(self, template), false);
        }
        let reported = self.results.diagnostics.len();
        let mark = by_function.then(|| self.mark());
        let mut value = read(self, template);
        if mark.is_some_and(|mark| !self.take_back(mark, false)) {
            value.kind = ExprKind::Unread;
            // The report of a spent reading limit is kept (EXPR-5), and then
            // no candidate reads the callback again.
            value.ty = if self.results.diagnostics.len() == reported {
                Type::Hole
            } else {
                Type::Unknown
            };
        }
        (value, by_function)
    }

    /// GEN-3 and FN-17: the enclosing declaration's memberships can
    /// complete an operator or a bare generic function.
    fn uses_callback_evidence(&self, node: &SourceUse) -> bool {
        let node = ungrouped(node.clone());
        let bare = node.bare_function();
        if !(bare || node.reference()) || self.source_local(&node).is_some() {
            return false;
        }
        let written = if bare {
            0
        } else {
            self.env
                .call_of(node.owner, node.used)
                .map_or(0, |call| call.arguments.len())
        };
        self.named_declarations(&node)
            .is_some_and(|(module, declarations)| {
                let unit = &self.env.program.modules[module];
                declarations.iter().any(|&index| {
                    let operator = unit.declarations[index].kind == DeclarationKind::Operator;
                    (bare && operator)
                        || matches!(&unit.details[index], Detail::Callable(signature)
                        if (operator || bare) && signature.generics.len() > written)
                })
            })
    }

    /// FN-17: a candidate can give an ungrouped static callback its template
    /// when the operator's public slot supplies no function type.
    fn is_static_callback(&self, node: &SourceUse) -> bool {
        if node.lambda() {
            return true;
        }
        if !(node.is_name() || node.reference()) {
            return false;
        }
        if let Some(local) = self.source_local(node) {
            return matches!(self.flow.locals()[local].ty, Type::Function(_));
        }
        self.named_declarations(node)
            .is_some_and(|(module, declarations)| {
                declarations.iter().any(|&index| {
                    let kind = self.env.program.modules[module].declarations[index].kind;
                    kind == DeclarationKind::Operator || kind.binding_role().is_some()
                })
            })
    }

    /// The list a call of `operator` converts its one argument to, where
    /// the call is core's `convert<list<B>>(values)` of a `list<A>` and
    /// the struct `A` inherits from the abstract struct `B` (core's
    /// OPS-6). `public` is the operator's signature, `explicit` the
    /// generic arguments the call writes, in its order, and `expected`
    /// what its place expects.
    ///
    /// Core declares no candidate for it: "A list of structs to a list
    /// of their parent is not declared here." It takes no option, and
    /// "yields the same elements", so it cannot fail and is the list
    /// asked for (OPS-8: "A conversion that cannot fail returns T"); a
    /// place that expects another type, a `result` among them, is
    /// matched by no candidate (GEN-5). So is another generic argument
    /// the call writes: the value's type, `V`, is what it is given, and
    /// the output, `O`, is T. A list of a struct converted to a list of
    /// that struct, a list of a size, and a list of nullable elements
    /// are none of it.
    pub(super) fn parent_list(
        &self,
        operator: OperatorRef,
        public: &Signature,
        explicit: &[Option<Argument>],
        given: &[Given],
        expected: Option<&Type>,
    ) -> Option<Type> {
        let program = self.env.program;
        let declared = &program.modules[operator.module].declarations[operator.declaration];
        if Some(operator.module) != program.core() || declared.name != "convert" {
            return None;
        }
        let Some(Argument::Type(
            asked @ Type::List {
                element: parent,
                size: None,
            },
        )) = explicit.first()?
        else {
            return None;
        };
        if expected.is_some_and(|expected| !self.admits(expected, asked)) {
            return None;
        }
        // The one argument, by position or by the operator's name for
        // its parameter (EXPR-2).
        let ([value], [parameter]) = (given, public.parameters.as_slice()) else {
            return None;
        };
        let named = value.key.public_parameter(public) == Some(0);
        if !named {
            return None;
        }
        let Type::List {
            element: child,
            size: None,
        } = &value.value.ty
        else {
            return None;
        };
        // Each other generic argument the call writes: the parameter's
        // type, which is the value's, or the result, which is T.
        for (generic, written) in public.generics.iter().zip(explicit).skip(1) {
            let Some(written) = written else {
                continue;
            };
            let names = |ty: &Type| matches!(ty, Type::Parameter { at, .. } if *at == generic.at);
            let stands_for = if names(&parameter.ty) {
                &value.value.ty
            } else if public.result.as_ref().is_some_and(names) {
                asked
            } else {
                return None;
            };
            if !matches!(written, Argument::Type(ty) if agree(ty, stands_for)) {
                return None;
            }
        }
        let (
            Type::Named {
                kind: NamedKind::Struct,
                ..
            },
            Type::Named {
                module,
                declaration,
                kind: NamedKind::Struct,
                ..
            },
        ) = (&**child, &**parent)
        else {
            return None;
        };
        let owner = program.modules[*module].declarations[*declaration].typing_owner();
        let abstract_parent = program.body_tree.owner(owner).declaration.abstract_struct;
        (abstract_parent && !agree(child, parent) && self.inherits(child, parent))
            .then(|| asked.clone())
    }

    /// One argument of an operator's call, read with nothing expected
    /// of it: what it reports itself is reported here, once.
    pub(in crate::values) fn give(&mut self, key: Key, node: SourceUse) -> Given {
        self.give_in(key, node, None)
    }

    /// GEN-5c.6: before selection a public input must allow the reading
    /// of a value candidate. Each candidate still checks its own input.
    fn public_input_fit(&self, candidates: &[Candidate<'_>], fit: ExpressionFit) -> ExpressionFit {
        if self.in_composition()
            && candidates.iter().any(|&(module, index, _)| {
                self.env.program.modules[module].declarations[index]
                    .kind
                    .role()
                    == Some(crate::program::Role::Value)
            })
        {
            match fit {
                ExpressionFit::OperatorInput(at) => ExpressionFit::LiftedPattern(Some(at)),
                ExpressionFit::InputPattern => ExpressionFit::LiftedPattern(None),
                _ => fit,
            }
        } else {
            fit
        }
    }

    /// GEN-2b, GEN-8: a brace schema can fit written public input types
    /// on the first read, before the candidate is selected.
    fn written_brace_fit(
        &self,
        operator: OperatorRef,
        public: &Signature,
        slot: usize,
        said: &[Option<Argument>],
        call_at: Option<Location>,
    ) -> ExpressionFit {
        if let Some(at) = call_at
            && !crate::values::position_selection::is_position_selection(self.env.program, operator)
            && public.generics.iter().zip(said).any(|(generic, argument)| {
                argument.is_some() && mentions(&public.parameters[slot].ty, &[generic.at])
            })
        {
            return ExpressionFit::OperatorInput(at);
        }
        ExpressionFit::InputPattern
    }

    /// True when `node` is a call named for an operator, not for a
    /// callback parameter or a function, whose result is its own to
    /// resolve.
    fn calls_operator(&self, node: &SourceUse) -> bool {
        let node = ungrouped(node.clone());
        let Some(callee) = node.callee() else {
            return false;
        };
        if !callee.is_name() || self.source_local(&callee).is_some() {
            return false;
        }
        self.named_declarations(&callee)
            .is_some_and(|(module, declarations)| {
                declarations.iter().all(|&index| {
                    self.env.program.modules[module].declarations[index].kind
                        == DeclarationKind::Operator
                })
            })
    }

    /// GEN-2, GEN-5: whether `value`, the reading of `node` with nothing
    /// expected of it, is a call of an operator whose result only its place
    /// says.
    fn awaits_place(&self, node: &SourceUse, value: &Expr) -> bool {
        matches!(value.ty, Type::Unknown | Type::Hole)
            && matches!(value.kind, ExprKind::Call { .. })
            && self.calls_operator(node)
    }

    /// Whether `node`, read as `value`, takes its type from its place, as an
    /// argument of a call by name does ([`Typer::give`]).
    pub(in crate::values) fn typed_in_place(&self, node: &SourceUse, value: &Expr) -> bool {
        typed_by_place(node) || self.awaits_place(node, value)
    }

    /// The argument `node` in the place `position`, already read as `value`
    /// with nothing expected of it. A candidate gives it the type of its
    /// place where it would give [`Typer::give`]'s reading one (GEN-2e).
    pub(in crate::values) fn given_as_read(
        &self,
        position: usize,
        node: SourceUse,
        value: Expr,
    ) -> Given {
        let alone = self.settled_alone(&node, &value);
        let by_place = alone.is_none() && self.typed_in_place(&node, &value);
        Given {
            alone,
            by_place,
            retried: by_place,
            ..Given::read(position, node, value)
        }
    }

    /// GEN-7: whether `given`, an operand in a graph, waits for a type that
    /// only an instance settles. What takes its type from its place, or some
    /// of it, waits for the candidate alone. In the instance, `replaying`, its
    /// category has to be known too.
    pub(in crate::values) fn operand_waits(&self, given: &Given, replaying: bool) -> bool {
        if self.listed_value(&given.value).is_some() {
            return false;
        }
        if given.by_place || undecided(given) {
            return self.contextual_operator_argument_pending(&given.value, replaying)
                || replaying && self.still_settles(&given.value);
        }
        !whole(&given.value.ty)
            || replaying && self.category(&given.value) == ValueCategory::Unsettled
    }

    /// A first reading with an optional hint. The caller decides which
    /// parts of that hint constrain candidate selection.
    fn give_in(
        &mut self,
        key: Key,
        node: SourceUse,
        hint: Option<(&Type, ExpressionFit)>,
    ) -> Given {
        if hint.is_none()
            && let Some(given) = self.sliced_operand(&key, &node)
        {
            return given;
        }
        let mut by_place = typed_by_place(&node);
        let mark = self.mark();
        let value = match hint {
            Some((ty, fit)) => self.read_source_with_fit(&node, Some(ty), fit),
            None => self.read_source(&node, Some(&Type::Hole)),
        };
        // GEN-2, GEN-5: a nested call whose result nothing but its place
        // says, and which reported nothing, is read as the type the
        // candidate's input fixes, as a literal is.
        if !by_place
            && hint.is_none()
            && self.results.diagnostics.len() == mark.results.diagnostics
            && self.awaits_place(&node, &value)
        {
            by_place = true;
        }
        // An argument read as the type of its place is read again once
        // the candidate is known. Its first reading, when it reports
        // nothing, is taken back but for what it assigned, which a
        // later argument may read.
        let retried = by_place
            && self.results.diagnostics.len() == mark.results.diagnostics
            && self.may_reread();
        let clean = self.results.diagnostics.len() == mark.results.diagnostics;
        let alone = (clean && !by_place && hint.is_none())
            .then(|| self.alone(&node, &value))
            .flatten();
        if retried {
            self.take_back(mark, true);
        }
        Given {
            constant: None,
            key,
            by_place,
            alone,
            by_function: false,
            type_evidence: true,
            gives_on: None,
            dependent_callback: None,
            value,
            explicit: None,
            spelled: None,
            symbolic_place: None,
            retried,
            node: Some(node.clone()),
        }
    }

    /// GEN-8 and EXPR-5: a written generic argument fixes the public
    /// parameter types it determines. Fit those arguments before trying
    /// candidates. A bare null takes its written nullable type here.
    /// GEN-2b: an input mismatch rules out every candidate.
    pub(super) fn written_operator_inputs_fit(
        &mut self,
        (name, operator): (&TokenSite, OperatorRef),
        public: &Signature,
        (explicit, pack): (&[Option<Argument>], Option<&hir::TypePackArgument>),
        given: &mut [Given],
        candidates: &[Candidate<'_>],
    ) -> bool {
        let inputs = written_input_slots(public, explicit, pack, given);
        if inputs.is_empty() {
            return true;
        }

        let mut found = explicit.to_vec();
        if let Some(pack) = pack {
            found[pack.parameter] = Some(Argument::Type(Type::Tuple(pack.types.clone())));
        }
        self.infer_operator_inputs(public, &mut found, &public_inputs(public, given));
        let own: Vec<_> = public
            .generics
            .iter()
            .map(|parameter| parameter.at)
            .collect();
        // GEN-10: a pack is a sequence, spread where an input's type spreads
        // it beside the types and values the call fixes.
        let packs = tuple_pack_bindings(&public.generics, &mut found, &self.env.signature.generics);
        let packs = PackTypes::new(&public.generics, &packs);
        let bindings: Vec<_> = own
            .iter()
            .copied()
            .zip(&found)
            .filter_map(|(at, value)| value.as_ref().map(|value| (at, value)))
            .collect();
        let mut rejected = Vec::new();
        let mut mismatches = Vec::new();
        let selects_position =
            crate::values::position_selection::is_position_selection(self.env.program, operator);
        let at = Location::new(self.env.file, name.span);
        let pattern = if selects_position {
            crate::values::expressions::ExpressionFit::InputPattern
        } else {
            crate::values::expressions::ExpressionFit::OperatorInput(at)
        };
        for (index, parameter) in inputs {
            let argument = &mut given[index];
            let ty = packs.project(&parameter.ty, &bindings);
            let ty = self.env.program.normalize_keys(ty.unwrap_or(Type::Unknown));
            let ty = placed(ty, &own);
            let ty = if argument.retried {
                self.collection_context(ty)
            } else {
                ty
            };
            if !whole(&ty) || open(&ty) {
                continue;
            }
            // GEN-1c, GEN-5, TYPE-14: the written type gives null its
            // place before a candidate can supply a different one.
            if argument.by_place
                && matches!(argument.value.kind, ExprKind::Literal(hir::Value::Null))
                && matches!(ty, Type::Nullable(_))
            {
                argument.value.ty = ty.clone();
                argument.explicit = Some(ty);
                argument.by_place = false;
                // TYPE-10: null has no entries that can supply an extent.
                argument.retried = false;
                continue;
            }
            // GEN-8: the explicit pattern alone does not prove that the
            // literal's entries fit. Check the first reading before skipping.
            let actual = if argument.retried {
                &argument.value.ty
            } else {
                argument.ty()
            };
            if whole(actual) && agree(&ty, actual) {
                continue;
            }
            if argument.retried && !self.may_reread() {
                continue;
            }
            let mark = self.mark();
            let mut fit_from = None;
            if argument.by_function {
                if let Type::Function(template) = &ty {
                    self.operator_function_argument(
                        argument.source(),
                        template,
                        &CallbackInputs::default(),
                    );
                }
            } else {
                let value = if argument.retried || argument.alone.is_some() {
                    self.read_source_with_fit(
                        argument.source(),
                        argument_place(&ty, argument.source()),
                        self.public_input_fit(candidates, pattern),
                    )
                } else {
                    argument.value.clone()
                };
                // TYPE-11: a lifted value candidate can read a window
                // as a list. The candidate still decides whether it can
                // take that connection (FN-12). TYPE-9: so it can an
                // atomic, as its complete ordinary payload
                // (`lifted_atomic`).
                if !self.lifted_window(&ty, true, &value, Takes::Parameters)
                    && !self.lifted_atomic(&ty, true, &value, Takes::Parameters)
                    && !self.lifted_fixed_list(&ty, &value)
                {
                    fit_from = Some(self.results.diagnostics.len());
                    let ty = fitted_input_pattern(&value, &ty).unwrap_or(ty);
                    let place = format!("the parameter `{}`", parameter.name);
                    self.fit_input(value, &ty, &place);
                }
            }
            let from = mark.results.diagnostics;
            let reports = self.results.diagnostics.as_slice()[from..].to_vec();
            self.take_back(mark, false);
            for (index, report) in reports.into_iter().enumerate() {
                if report.severity != Severity::Error
                    || report.code.as_str() == codes::READING_LIMIT
                {
                    continue;
                }
                let signature_fit = if argument.by_function {
                    report.rule == Some("FN-17")
                        && report.primary.span.start == argument.source().span().start
                } else {
                    fit_from.is_some_and(|fit| from + index >= fit)
                };
                // GEN-2b, ERR-9: both branches retain the error from this
                // trial. Recover the operand in its original context so
                // unselected cannot report the same failed fit again.
                if argument.retried && argument.explicit.as_ref().is_some_and(aggregate_pattern) {
                    argument.explicit = None;
                    argument.symbolic_place = None;
                }
                if report.primary == at && report.code.as_str() == codes::OPERATOR_NO_CANDIDATE
                    || !selects_position && signature_fit && crate::values::fit::misfit(&report)
                {
                    mismatches.push(report);
                } else {
                    rejected.push(report);
                }
            }
        }
        self.report_written_input_faults(name, mismatches, rejected)
    }

    /// GEN-2b, ERR-9: report signature mismatches at the operator and
    /// preserve diagnostics owned by the operand expressions.
    fn report_written_input_faults(
        &mut self,
        name: &TokenSite,
        mismatches: Vec<Diagnostic>,
        rejected: Vec<Diagnostic>,
    ) -> bool {
        let fits = rejected.is_empty() && mismatches.is_empty();
        if !mismatches.is_empty() {
            let mut report = error(
                Category::Operator,
                codes::OPERATOR_NO_CANDIDATE,
                Location::new(self.env.file, name.span),
                format!(
                    "no candidate of `{}` fits the written type arguments and inputs",
                    name.text
                ),
                "GEN-5",
            );
            for mismatch in mismatches {
                if crate::values::fit::misfit(&mismatch) {
                    report = report.with_related(mismatch.primary, mismatch.message);
                } else {
                    report.related.extend(mismatch.related);
                }
            }
            self.results.diagnostics.emit(report);
        }
        for diagnostic in rejected {
            self.results.diagnostics.emit(diagnostic);
        }
        fits
    }

    /// EXPR-5, GEN-8: an integer literal is an `f64` where the generic
    /// arguments the call writes make its parameter one: the `7` of
    /// `pick<f64>(7)`, or of `pick<f64>({ 7 })`. It is typed before the
    /// candidates are ranked (GEN-5h). A written `i64` also fixes the
    /// reading. A parameter independent of the written generics keeps
    /// the ordinary contextual literal readings.
    fn type_written_literal(
        &mut self,
        parameter: &crate::types::Parameter,
        written: &[(Location, &Argument)],
        argument: &mut Given,
    ) {
        let read_later = argument.by_function || argument.dependent_callback.is_some();
        if argument.explicit.is_some() || read_later {
            return;
        }
        let expected = substitute_within(&parameter.ty, written);
        let integer = Type::Scalar(Scalar::I64);
        if crate::values::fit::not_null(Some(&expected)) == Some(&integer) {
            let mut leaves = Vec::new();
            value_leaves(&argument.value, &mut leaves);
            if (is_integer_literal(&argument.value) || argument.by_place && argument.retried)
                && crate::values::fit::not_null(Some(&argument.value.ty)) == Some(&integer)
                && leaves.into_iter().any(is_integer_literal)
            {
                argument.explicit = Some(argument.value.ty.clone());
                argument.by_place = false;
            }
            return;
        }
        if !accepts_float(&expected) {
            return;
        }
        let float = Type::Scalar(Scalar::F64);
        if is_integer_literal(&argument.value) {
            let place = format!("the parameter `{}`", parameter.name);
            argument.value = self.fit_input(argument.value.clone(), &float, &place);
        } else if argument.by_place && argument.retried {
            // A block's or an `if`'s value takes its type from the place
            // (CTRL-10). This reading is taken back, as the first was, and
            // the argument is read again in its fixed numeric type after
            // selection. GEN-5k keeps an optional branch's type whole.
            let nullable = Type::Nullable(Box::new(float.clone()));
            let mark = self.mark();
            let mut value = self.read_source(argument.source(), Some(&nullable));
            let mut clean = self.take_back(mark, false);
            let mut ty = &nullable;
            if !clean || !may_be_null(&value) {
                let mark = self.mark();
                value = self.read_source(argument.source(), Some(&float));
                clean = self.take_back(mark, false);
                ty = &float;
            }
            if clean && value.ty == *ty {
                argument.explicit = Some(value.ty.clone());
                argument.value = value;
                argument.by_place = false;
            }
        }
    }

    /// GEN-2b, GEN-2e, GEN-8: a constructor that writes no generic
    /// arguments, or a call whose result takes its type from its place, is
    /// the type `pattern` that the written generic arguments make its
    /// parameter: the `Box(value: 7)` of `pick<Box<f64>>(Box(value: 7))` is a
    /// `Box<f64>`. Its literals are typed before the candidates are ranked
    /// (GEN-5h). One that is no value of `pattern` is left as it is, for
    /// `written_operator_inputs_fit` to report.
    fn type_written_constructor(
        &mut self,
        public: &Signature,
        pattern: Type,
        argument: &mut Given,
    ) {
        let read_later = argument.by_function || argument.dependent_callback.is_some();
        if argument.alone.is_none()
            || argument.explicit.is_some()
            || argument.by_place
            || read_later
        {
            return;
        }
        // GEN-5k: a nullable parameter makes no value nullable.
        let pattern = match self.env.program.normalize_keys(pattern) {
            Type::Nullable(payload) if !may_be_null(&argument.value) => *payload,
            pattern => pattern,
        };
        // GEN-5g: an `any` slot is the candidate's to fill. TYPE-25.7: only
        // the instance knows the parts of a key that `Ts[k]` brings.
        if !whole(&pattern)
            || open(&pattern)
            || has_any_slot(&pattern)
            || pattern.any_part(&|part| matches!(part, Type::PackMember { .. }), &|_| false)
            || (public.generics.iter()).any(|generic| mentions(&pattern, &[generic.at]))
        {
            return;
        }
        // TYPE-10: a candidate can still give a list in it its extent, for
        // which the argument is read again.
        let sized = pattern.any_part(&|part| matches!(part, Type::List { .. }), &|_| false);
        let agrees = agree(&pattern, &argument.value.ty);
        // GEN-7: a type of the enclosing declaration's parameters that the
        // argument has already is the instance's to settle.
        if agrees && names_parameter(&pattern) {
            return;
        }
        // TYPE-7: the `Box<_>` of `Box(value: .buy)` agrees with any `Box`.
        // Only a reading in its place says what the member is.
        let fits = agrees && whole(&argument.value.ty);
        if !fits || sized {
            if !self.may_reread() {
                return;
            }
            if !fits {
                let mark = self.mark();
                let value = self.read_source(argument.source(), Some(&pattern));
                let clean = self.take_back(mark, false);
                if !clean || !whole(&value.ty) || !agree(&pattern, &value.ty) {
                    return;
                }
                argument.value = value;
            }
            argument.retried = true;
        }
        argument.explicit = Some(argument.value.ty.clone());
        argument.alone = None;
    }

    /// GEN-2b, GEN-8c, EXPR-5: a public generic value whose declared type
    /// names a type parameter the call does not write has the type that the
    /// place, in `known`, or else the arguments give it: with
    /// `operator typed<const v: T, T>(x: T)`, the `1` of `typed<1>(2.5)` is
    /// an `f64`. It is typed before the candidates are ranked, as one of a
    /// fixed type is. One that is no value of that type keeps its own, and a
    /// candidate that takes it there is not admitted (GEN-5). A literal that
    /// has the type already is held to it by `dependent_values_agree`.
    fn type_dependent_generic_values(
        &mut self,
        public: &Signature,
        known: &[Option<Argument>],
        given: &mut [Given],
    ) {
        let program = self.env.program;
        let dependent = |argument: &Given| {
            let index = argument.key.generic_parameter(public)?;
            let declared = callable_value_pattern(program, public, index)?;
            names_parameter(&declared).then_some((index, declared))
        };
        if !given.iter().any(|argument| dependent(argument).is_some()) {
            return;
        }
        let mut found = known.to_vec();
        let (inputs, supplied) = each_public_input(public, given, |_, argument| argument.ty());
        self.infer_operator_inputs(&inputs, &mut found, &supplied);
        let own: Vec<_> = public.generics.iter().map(|generic| generic.at).collect();
        for argument in given {
            let Some((index, declared)) = dependent(argument) else {
                continue;
            };
            let ty = generic_value_place(&declared, &own, &found);
            if !whole(&ty) || open(&ty) || names_parameter(&ty) || argument.value.ty == ty {
                continue;
            }
            if !self.may_reread() {
                return;
            }
            let mark = self.mark();
            let reported = self.results.diagnostics.len();
            let value = self.read_generic_argument(argument.source(), &ty);
            let place = format!("the parameter `{}`", public.generics[index].name);
            let value = self.fit_input(value, &ty, &place);
            if self.results.diagnostics.len() == reported {
                // This reading is kept: no candidate's place gives another.
                argument.explicit = Some(value.ty.clone());
                argument.value = value;
                argument.by_place = false;
                argument.retried = false;
                argument.alone = None;
            } else {
                self.take_back(mark, false);
            }
        }
    }

    /// GEN-8c, EXPR-5: a public generic value supplied by name has the
    /// public parameter's type during ranking, as one given positionally does.
    pub(super) fn type_named_generic_values(
        &mut self,
        public: &Signature,
        explicit: &[Option<Argument>],
        written: &mut [(Key, SourceUse, Option<Expr>)],
    ) {
        let bindings: Vec<_> = public
            .generics
            .iter()
            .zip(explicit)
            .filter_map(|(generic, supplied)| Some((generic.at, supplied.as_ref()?)))
            .collect();
        for (key, node, ready) in written {
            let Some(index) = key.generic_parameter(public) else {
                continue;
            };
            let Some(Argument::Constant(constant)) = &explicit[index] else {
                continue;
            };
            if ready.is_none() && !matches!(constant.value, ConstantValue::Unknown) {
                *ready = self.read_public_generic_value(public, index, &bindings, node);
            }
        }
    }

    /// Read a written option in its public type before ranking (GEN-8c).
    fn read_public_generic_value(
        &mut self,
        public: &Signature,
        index: usize,
        bindings: &[(Location, &Argument)],
        node: &SourceUse,
    ) -> Option<Expr> {
        let ty = callable_value_patterns(self.env.program, public, index)
            .iter()
            .map(|declared| substitute_within(declared, bindings))
            .find(|ty| whole(ty) && !names_parameter(ty))?;
        let value = self.read_generic_argument(node, &ty);
        let place = format!("the parameter `{}`", public.generics[index].name);
        Some(self.fit_input(value, &ty, &place))
    }

    /// GEN-8c: the values a call writes after the operator's name, each as
    /// the argument that gives it by name. A candidate then takes either
    /// spelling before its own default (GEN-8d). `read` is what each came to:
    /// one that is no value of its parameter was reported where it is written
    /// (ERR-9). Each has the type the operator declares for it, so the `1` of
    /// `score<1>(true)` is an `f64` where that is one (EXPR-5).
    pub(super) fn values_after_name(
        &mut self,
        public: &Signature,
        sources: &[Option<crate::values::Written<'_>>],
        read: &[Option<Argument>],
    ) -> Vec<(Key, SourceUse, Option<Expr>)> {
        let bindings: Vec<_> = (public.generics.iter().zip(read))
            .filter_map(|(generic, supplied)| Some((generic.at, supplied.as_ref()?)))
            .collect();
        let mut values = Vec::new();
        for (index, source) in public.written_generics().into_iter().zip(sources) {
            let generic = &public.generics[index];
            match &generic.kind {
                // A pack takes every argument written from its place on
                // (GEN-8b).
                GenericKind::Pack { .. } => break,
                // GEN-13a.4: a constant below decides a plain slot as a value.
                GenericKind::Value(_) | GenericKind::Plain => (),
                _ => continue,
            };
            let (Some(source), Some(Argument::Constant(constant))) = (source, &read[index]) else {
                continue;
            };
            if matches!(constant.value, ConstantValue::Unknown) {
                continue;
            }
            let node = source.retain();
            let value = self.read_public_generic_value(public, index, &bindings, &node);
            values.push((Key::Generic(generic.name.clone()), node, value));
        }
        values
    }

    /// GEN-8, FN-19: an entry of a spread, held to the type `written` that
    /// the call writes for it as one written out is, and that type.
    fn fit_spread_entry(&mut self, value: Expr, written: Option<&Type>) -> (Expr, Option<Type>) {
        let Some(written) = written.filter(|ty| whole(ty) && !names_parameter(ty)) else {
            return (value, None);
        };
        let ty = match &value.kind {
            // FN-12: a hook gives on an input's payload.
            ExprKind::PackEntry { pack, .. } => self.spread_type(*pack, written),
            _ => written.clone(),
        };
        let value = self.fit_input(value, &ty, "the explicitly typed pack argument");
        (value, Some(ty))
    }

    /// The type the call writes at `index` of an operator's type pack
    /// (GEN-8), where it writes one there.
    fn written_entry(&self, pack: &hir::TypePackArgument, index: usize) -> Option<Type> {
        if crate::values::shared_packs::forwards_caller_pack(
            &pack.types,
            &self.env.signature.generics,
        ) {
            let index = i64::try_from(index).ok()?;
            crate::values::pack_lengths::tuple_element(self.env.program, &pack.types, index)
        } else {
            pack.types.get(index).cloned()
        }
    }

    /// GEN-2b, GEN-8b: gives each argument that the operator takes in a
    /// type pack the type `pack`, as the call writes it, states for it,
    /// a forwarded one included.
    fn note_written_pack(
        &self,
        public: &Signature,
        pack: &hir::TypePackArgument,
        given: &mut [Given],
    ) {
        let fixed = public.positional_parameters().count();
        let entries = given
            .iter_mut()
            .filter(|argument| takes_pack_place(&argument.key, fixed));
        for (index, argument) in entries.enumerate() {
            argument.spelled = self.written_entry(pack, index);
        }
    }
}

/// FN-8, FN-19: whether an unnamed argument is an entry of the positional
/// pack of an operator with `fixed` parameters before it.
fn takes_pack_place(key: &Key, fixed: usize) -> bool {
    match key {
        Key::Position(position) => *position >= fixed,
        Key::ForwardedPosition(slot) => slot.is_none(),
        _ => false,
    }
}

/// For each argument of an operator that is an unnamed entry of a spread and
/// of its positional pack, its place in that pack.
fn forwarded_places<'k>(keys: impl Iterator<Item = &'k Key>, fixed: usize) -> Vec<Option<usize>> {
    let mut taken = 0;
    keys.map(|key| {
        let place = taken;
        taken += usize::from(takes_pack_place(key, fixed));
        matches!(key, Key::ForwardedPosition(None)).then_some(place)
    })
    .collect()
}

/// GEN-8: only the arguments written at the call fix literal readings.
fn written_bindings<'a>(
    public: &Signature,
    said: &'a [Option<Argument>],
) -> Vec<(Location, &'a Argument)> {
    public
        .generics
        .iter()
        .zip(said)
        .filter_map(|(generic, supplied)| Some((generic.at, supplied.as_ref()?)))
        .collect()
}

/// TYPE-10: only a bracket literal supplies its length by its spelling.
fn written_list_count(source: &SourceUse) -> Option<Constant> {
    let node = source.view().ungrouped();
    if node.aggregate() != Some(crate::body::terms::Aggregate::Sequence) {
        return None;
    }
    crate::values::fit::entry_count(node.entries().count())
}

/// GEN-7e, GEN-8: a written type can still name the enclosing declaration.
/// Only an unbound operator parameter leaves the aggregate open.
fn known_collection(pattern: &Type, public: &Signature, fixed: bool) -> bool {
    if !whole(pattern) || !aggregate_pattern(pattern) {
        return false;
    }
    if !names_parameter(pattern) {
        return true;
    }
    fixed
        && !public
            .generics
            .iter()
            .any(|generic| mentions(pattern, &[generic.at]))
}

/// GEN-8, EXPR-9: brackets can need a public reading even without a
/// written generic. A written type also guides brace and tuple entries
/// (EXPR-5) and supplies both sides of a result tag (ERR-2).
fn written_collection_literal(pattern: &Type, node: &SourceUse, fixed: bool) -> bool {
    contains_sequence(node.view())
        || fixed
            && (contains_braced_literal(node.view())
                || match crate::values::fit::not_null(Some(pattern)) {
                    Some(Type::Tuple(_)) => {
                        crate::values::operands::branch_has_tail(node, |tail| {
                            tail.view().aggregate() == Some(crate::body::terms::Aggregate::Product)
                        })
                    }
                    Some(Type::Result { .. }) => {
                        crate::values::operands::branch_has_tail(node, |tail| {
                            tail.result_tag().is_some()
                        })
                    }
                    _ => false,
                })
}

/// CTRL-10, GEN-8: the first read joins the arms before candidate selection.
/// Give their literals the written element types already, or a mismatch
/// such as `[7]` beside a `list<f64>?` prevents the contextual reread.
fn written_branch_collection(
    typer: &Typer<'_>,
    public: &Signature,
    said: &[Option<Argument>],
    key: &Key,
    node: &SourceUse,
) -> Option<Type> {
    if !said.iter().any(Option::is_some) {
        return None;
    }
    let node = node.ungrouped();
    if !(node.conditional() || node.block()) {
        return None;
    }
    let parameter = written_input_parameter(public, key)?;
    let bindings = written_bindings(public, said);
    let places: Vec<_> = bindings.iter().map(|(at, _)| *at).collect();
    if !mentions(&parameter.ty, &places) {
        return None;
    }
    let pattern = typer.collection_context(substitute_within(&parameter.ty, &bindings));
    if !written_collection_literal(&pattern, &node, true) {
        return None;
    }
    (known_collection(&pattern, public, true) && !has_any_slot(&pattern)).then_some(pattern)
}

/// GEN-8: pair each operand fixed by written arguments with its public
/// parameter. Keep indices so inference can read all operands before
/// recovery changes any rejected ones.
fn written_input_slots<'s>(
    public: &'s Signature,
    explicit: &[Option<Argument>],
    pack: Option<&hir::TypePackArgument>,
    given: &[Given],
) -> Vec<(usize, &'s crate::types::Parameter)> {
    let written: Vec<_> = public
        .generics
        .iter()
        .zip(explicit)
        .filter_map(|(parameter, argument)| {
            matches!(argument, Some(Argument::Type(_) | Argument::Constant(_)))
                .then_some(parameter.at)
        })
        .collect();
    if written.is_empty() && pack.is_none() {
        return Vec::new();
    }
    let pack_at = pack.map(|pack| public.generics[pack.parameter].at);
    given
        .iter()
        .enumerate()
        .filter_map(|(index, argument)| {
            let parameter = written_input_parameter(public, &argument.key)?;
            let fixed = mentions(&parameter.ty, &written)
                || !argument.by_function && mentions(&parameter.ty, pack_at.as_slice());
            (fixed && argument.dependent_callback.is_none()).then_some((index, parameter))
        })
        .collect()
}

/// The public place fixed by a written generic, including each entry of a
/// homogeneous positional pack (FN-8, GEN-8).
fn written_input_parameter<'s>(
    public: &'s Signature,
    key: &Key,
) -> Option<&'s crate::types::Parameter> {
    if let Some(index) = key.public_parameter(public) {
        return public.parameters.get(index);
    }
    match key {
        Key::Position(position) if *position >= public.positional_parameters().count() => {}
        Key::ForwardedPosition(None) => {}
        _ => return None,
    }
    public.parameters.iter().find(|parameter| {
        parameter.pack == Some(Pack::Positional) && parameter.type_pack(&public.generics).is_none()
    })
}

/// True where a value of a block or an `if`, at any depth, is a `T?` or
/// `null` (TYPE-14).
fn may_be_null(value: &Expr) -> bool {
    if matches!(value.kind, ExprKind::Literal(hir::Value::Null)) {
        return true;
    }
    if let ExprKind::If { otherwise, .. } = &value.kind
        && otherwise.is_none()
    {
        return true;
    }
    match value.kind.branch_values() {
        Some(values) => values.into_iter().any(may_be_null),
        None => matches!(value.ty, Type::Nullable(_)),
    }
}

/// GEN-2b, EXPR-5, EXPR-9: `value`'s analysed type with every part that
/// comes solely from untyped integer literals (directly or inside an
/// aggregate, block, or conditional) replaced by `Type::Hole`. All else
/// is kept, so it still constrains callbacks normally (#3065): a string key,
/// a typed variable, or the `T?` of an `if` with no `else` (CTRL-10).
pub(in crate::values) fn non_literal_type(value: &Expr) -> Type {
    mask_literals(&value.ty, &[value])
}

/// [`non_literal_type`] of one part of a type: `ty` is what the analyser
/// joined that part to, and `values` are the expressions it was joined from.
fn mask_literals(ty: &Type, values: &[&Expr]) -> Type {
    let mut leaves = Vec::new();
    for value in values {
        value_leaves(value, &mut leaves);
    }
    // `null` alone, `[]`: no literal gave this part its type.
    if leaves.is_empty() {
        return ty.clone();
    }
    if let Type::Nullable(inner) = ty {
        return Type::Nullable(Box::new(mask_literals(inner, &leaves)));
    }
    if leaves.iter().all(|leaf| is_integer_literal(leaf)) {
        return Type::Hole;
    }
    // A part is masked only where every leaf is written out in the type's own
    // form. Any other leaf, such as a variable, gives the whole type.
    let masked = match ty {
        Type::Tuple(types) => tuple_entries(&leaves, types.len()).map(|entries| {
            let parts = types.iter().enumerate().map(|(index, ty)| {
                let part: Vec<_> = entries.iter().map(|entries| &entries[index]).collect();
                mask_literals(ty, &part)
            });
            Type::Tuple(parts.collect())
        }),
        Type::List { element, size } => sequence_entries(&leaves).map(|entries| Type::List {
            element: Box::new(mask_literals(element, &entries)),
            size: size.clone(),
        }),
        Type::Set(element) => sequence_entries(&leaves)
            .map(|entries| Type::Set(Box::new(mask_literals(element, &entries)))),
        Type::Dict { key, value } => pair_entries(&leaves).map(|(keys, values)| Type::Dict {
            key: Box::new(mask_literals(key, &keys)),
            value: Box::new(mask_literals(value, &values)),
        }),
        _ => None,
    };
    masked.unwrap_or_else(|| ty.clone())
}

/// GEN-2b, EXPR-5: an unbound sibling expects no type, and a part already
/// unknown in the probe gives none. Only a part made unknown by masking
/// is an integer literal. Typed integers and nullable values keep their
/// types (TYPE-14).
/// The caller checks the bracket syntax and list length (EXPR-9, TYPE-10).
pub(super) fn types_literals(decided: &Type, probed: &Type, mask: &Type) -> bool {
    match (decided, probed, mask) {
        (Type::Unknown | Type::Hole, _, _) | (_, Type::Unknown | Type::Hole, _) => true,
        (Type::Scalar(Scalar::I64 | Scalar::F64), _, Type::Unknown | Type::Hole) => true,
        (Type::Nullable(decided), Type::Nullable(probed), Type::Nullable(mask)) => {
            types_literals(decided, probed, mask)
        }
        (Type::Nullable(decided), _, _) => types_literals(decided, probed, mask),
        (Type::Tuple(decided), Type::Tuple(probed), Type::Tuple(mask)) => {
            decided.len() == probed.len()
                && decided
                    .iter()
                    .zip(probed)
                    .zip(mask)
                    .all(|((decided, probed), mask)| types_literals(decided, probed, mask))
        }
        (
            Type::List { element, size },
            Type::List {
                element: probed,
                size: actual,
            },
            Type::List { element: mask, .. },
        ) => (actual.is_none() || size == actual) && types_literals(element, probed, mask),
        (Type::Set(decided), Type::Set(probed), Type::Set(mask))
        | (
            Type::Set(decided),
            Type::List {
                element: probed,
                size: None,
            },
            Type::List { element: mask, .. },
        ) => types_literals(decided, probed, mask),
        (
            Type::Dict { key, value },
            Type::List {
                element: probed,
                size: None,
            },
            Type::List { element: mask, .. },
        ) => {
            let (Type::Tuple(parts), Type::Tuple(masks)) = (&**probed, &**mask) else {
                return false;
            };
            matches!((parts.as_slice(), masks.as_slice()), ([k, v], [mk, mv])
                if types_literals(key, k, mk) && types_literals(value, v, mv))
        }
        (
            Type::Dict { key, value },
            Type::Dict { key: k, value: v },
            Type::Dict { key: mk, value: mv },
        ) => types_literals(key, k, mk) && types_literals(value, v, mv),
        _ => decided == probed,
    }
}

/// CTRL-10: the expressions `value` may come to, looking through blocks and
/// each branch of an `if`. A `null` gives no type but the `?` its join has.
fn value_leaves<'e>(value: &'e Expr, leaves: &mut Vec<&'e Expr>) {
    match value.kind.branch_values() {
        Some(values) => {
            for value in values {
                value_leaves(value, leaves);
            }
        }
        None if matches!(value.kind, ExprKind::Literal(hir::Value::Null)) => {}
        None => leaves.push(value),
    }
}

/// The entries of each of `leaves`, where all are tuples of `count` written out.
fn tuple_entries<'e>(leaves: &[&'e Expr], count: usize) -> Option<Vec<&'e [Expr]>> {
    // `collect` into an `Option` is `None` as soon as one leaf is.
    leaves
        .iter()
        .map(|leaf| match &leaf.kind {
            ExprKind::Tuple(entries) if entries.len() == count => Some(entries.as_slice()),
            _ => None,
        })
        .collect()
}

/// The entries of all of `leaves` together, where all are sequences written out.
fn sequence_entries<'e>(leaves: &[&'e Expr]) -> Option<Vec<&'e Expr>> {
    let mut all = Vec::new();
    for leaf in leaves {
        let ExprKind::Sequence(entries) = &leaf.kind else {
            return None;
        };
        all.extend(entries);
    }
    Some(all)
}

/// The keys and the values of all of `leaves` together, where all are pairs
/// written out.
fn pair_entries<'e>(leaves: &[&'e Expr]) -> Option<(Vec<&'e Expr>, Vec<&'e Expr>)> {
    let (mut keys, mut values) = (Vec::new(), Vec::new());
    for leaf in leaves {
        let ExprKind::Pairs(pairs) = &leaf.kind else {
            return None;
        };
        for (key, value) in pairs {
            keys.push(key);
            values.push(value);
        }
    }
    Some((keys, values))
}

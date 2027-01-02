//! Reads the arguments and generics of an operator call as written,
//! before candidate selection, and fits arguments to their places
//! during typing (EXPR-2, EXPR-5, GEN-8).

use super::*;
use crate::near_names::among_call;
use hgl_diagnostics::Section;

impl<'a> Typer<'a> {
    /// The arguments of an operator's call as they are written, each
    /// with its position or its name. What is wrong with the call
    /// whichever candidate takes it is reported here (EXPR-2): an
    /// argument with no name after a named one; a name that neither the
    /// operator nor any candidate declares; a name given twice, or a
    /// parameter of the operator given in position and by name.
    ///
    /// Which parameter an option's argument is given to differs from
    /// candidate to candidate, so that is not judged here: a candidate
    /// the arguments do not fit is not admitted (GEN-6).
    pub(super) fn operator_arguments(
        &mut self,
        callee: &TokenSite,
        list: &SourceUse,
        (public, dependent): (&Signature, Option<(usize, Option<usize>)>),
        options: &OperatorOptions<'_>,
        written_pack: Option<&hir::TypePackArgument>,
        OperatorSpread {
            named_spread,
            before_spread,
            supposed,
        }: OperatorSpread<'_>,
    ) -> Vec<(Key, crate::values::SourceUse, Option<Expr>)> {
        let (dependent, function) = dependent.unzip();
        let function = function.flatten();
        // Whether the parentheses have given the function (FN-18).
        let mut function_given = false;
        let mut named_seen = false;
        let mut position = 0;
        let mut names = HashSet::new();
        let mut filled = HashSet::new();
        let mut arguments = Vec::new();
        let reported = self.results.diagnostics.len();
        let fixed = public.positional_parameters().count();
        let has_named_pack = public
            .parameters
            .iter()
            .any(|parameter| parameter.pack == Some(Pack::Named));
        let tuple_named = |filled: &HashSet<usize>| {
            if written_pack.is_some() || !has_named_pack {
                return None;
            }
            crate::values::arguments::tuple_named_parameter(public, |i| filled.contains(&i))
        };
        let mut positional = Vec::new();
        let mut named = Vec::new();
        let spreads = if before_spread {
            Vec::new()
        } else if let Some(entries) = supposed {
            entries
                .iter()
                .enumerate()
                .map(
                    |(position, (source, value))| crate::values::pack_entries::ForwardedArgument {
                        key: hir::PackKey::Position(position),
                        input: None,
                        source: source.clone(),
                        value: value.clone(),
                    },
                )
                .collect()
        } else {
            self.forwarded_arguments(list)
        };
        let explicit = self
            .call_entries(list)
            .into_iter()
            .map(|(brace, name, node)| (brace, name, node, None));
        let expanded = spreads.into_iter().map(|entry| {
            (
                false,
                None,
                entry.source,
                Some((entry.key, entry.value, entry.input)),
            )
        });
        for (brace, name, value, forwarded) in explicit.chain(expanded) {
            let at = name.as_ref().map_or_else(
                || value.at(),
                |name| Location::new(self.env.file, name.span),
            );
            let key = match (&forwarded, name) {
                (Some((hir::PackKey::Name(name), ..)), _) => {
                    if function_given {
                        Key::Callback(name.clone())
                    } else if dependent.is_some() {
                        Key::Name(name.clone())
                    } else {
                        options.name_key(name, false)
                    }
                }
                (Some((hir::PackKey::Position(_), ..)), _) => {
                    let slot = public
                        .positional_parameters()
                        .find(|(index, _)| !function_given && !filled.contains(index))
                        .map(|(index, _)| index);
                    if slot.is_none() {
                        if dependent.is_none()
                            && tuple_named(&filled).is_none()
                            && options
                                .positional_limit
                                .is_some_and(|maximum| fixed + positional.len() >= maximum)
                        {
                            self.results.diagnostics.emit(error(
                                Category::Type,
                                codes::ARGUMENT_UNEXPECTED,
                                at,
                                format!(
                                    "`{}` takes no positional argument here",
                                    callee.text.as_ref()
                                ),
                                "FN-19",
                            ));
                        }
                        positional.push(at);
                    }
                    Key::ForwardedPosition(slot)
                }
                (_, None) => {
                    if named_seen {
                        self.results.diagnostics.emit(error(
                            Category::Type,
                            codes::ARGUMENT_ORDER,
                            at,
                            "an argument with no name follows a named one: positional \
                             arguments come first"
                                .to_string(),
                            "EXPR-2",
                        ));
                        // EXPR-2: recover at the next free position, as
                        // function calls do. The misplaced argument does
                        // not give an earlier named parameter twice.
                        position += public
                            .positional_parameters()
                            .skip(position)
                            .take_while(|(index, _)| filled.contains(index))
                            .count();
                    }
                    // FN-18: a surplus positional argument cannot fill a
                    // configuration slot, even where it has no default.
                    if dependent.is_none()
                        && tuple_named(&filled).is_none()
                        && !options.configuration.is_empty()
                        && options
                            .positional_limit
                            .is_some_and(|maximum| position >= maximum)
                    {
                        self.results.diagnostics.emit(error(
                            Category::Type,
                            codes::ARGUMENT_UNEXPECTED,
                            at,
                            format!(
                                "`{}` takes no positional argument here",
                                callee.text.as_ref()
                            ),
                            "FN-18",
                        ));
                    }
                    // FN-18: after the function no position is one of the
                    // operator's parameters.
                    if function_given {
                        position = position.max(fixed);
                    }
                    if position >= fixed {
                        positional.push(at);
                    }
                    position += 1;
                    Key::Position(position - 1)
                }
                (_, Some(name)) => {
                    // A named brace entry does not put the parentheses
                    // into their named-argument portion (EXPR-2, EXPR-10).
                    named_seen |= !brace;
                    if !brace && function_given {
                        Key::Callback(name.text.as_ref().to_string())
                    } else if !brace && dependent.is_some() {
                        Key::Name(name.text.as_ref().to_string())
                    } else {
                        options.name_key(name.text.as_ref(), brace)
                    }
                }
            };
            let own = key.public_parameter(public);
            function_given |= !brace && own.is_some() && own == function;
            let mut duplicate = own.is_some_and(|index| !filled.insert(index));
            if let Some(text) = key.name() {
                let known = own.is_some() || options.accepts_name(&key);
                let captured = !known
                    && has_named_pack
                    && if dependent.is_some() {
                        !brace
                    } else {
                        !(options.configuration.contains(text) && !brace)
                    };
                if !known && !captured {
                    // After the function a name is one of the function's.
                    let section = if brace {
                        Section::Braces
                    } else {
                        Section::Arguments
                    };
                    let among = (brace || !function_given)
                        .then(|| among_call(&callee.text, None, (list.owner, list.used), section));
                    self.results.diagnostics.emit(
                        error(
                            Category::Name,
                            codes::ARGUMENT_UNKNOWN,
                            at,
                            format!("`{}` has no parameter `{text}`", callee.text.as_ref()),
                            if brace || options.configuration.contains(text) {
                                "FN-18"
                            } else {
                                "EXPR-2"
                            },
                        )
                        .seeking(text, among),
                    );
                } else {
                    let callback_name = captured && dependent.is_some();
                    duplicate |= !names.insert((callback_name, text.to_string()));
                    if captured && !duplicate {
                        named.push(at);
                    }
                }
            }
            if duplicate {
                let name = own.map_or_else(
                    || key.name().unwrap_or_default(),
                    |index| public.parameters[index].name.as_str(),
                );
                self.results.diagnostics.emit(error(
                    Category::Name,
                    codes::ARGUMENT_DUPLICATE,
                    at,
                    format!("`{name}` is given twice"),
                    "EXPR-2",
                ));
            }
            if forwarded.is_some()
                && let Key::Generic(name) = &key
            {
                if !duplicate {
                    self.report_forwarded_generic_value(callee, name, at);
                }
                continue;
            }
            // FN-19, TIME-4: an operator's argument reads a forwarded
            // temporal entry's payload under the same checks as a
            // function's (`bind_arguments`).
            let forwarded = forwarded.map(|(entry_key, entry, input)| {
                if let Some(input) = &input {
                    self.read_forwarded_entry(input, &entry_key, &entry, &value);
                }
                entry
            });
            arguments.push((key, value, forwarded));
        }
        if !before_spread && self.results.diagnostics.len() != reported {
            let forwarded = arguments.iter().filter(|(_, _, value)| value.is_some());
            let names: Vec<String> = forwarded
                .filter_map(|(key, ..)| key.name().map(String::from))
                .collect();
            self.note_forwarded(reported, list, names);
        }
        // UNIT-8: a `null` that leaves its input out has taken its place,
        // as it does in a function's call (`assign`). Every key is a name or
        // a position of its own, so the arguments after it keep theirs.
        arguments.retain(|(key, node, forwarded)| {
            forwarded.is_some()
                || !key.public_parameter(public).is_some_and(|index| {
                    null_is_omission(self.env.program, &public.parameters[index])
                })
                || !written_null(node)
        });
        // The complete pack determines its cardinality (FN-8, FN-19).
        if before_spread {
            return arguments;
        }
        for (index, parameter) in public.parameters.iter().enumerate() {
            let combined: Vec<_>;
            let captured = match parameter.pack {
                Some(Pack::Positional) => &positional,
                Some(Pack::Named)
                    if dependent == Some(index) || tuple_named(&filled) == Some(index) =>
                {
                    let has_positional = public
                        .parameters
                        .iter()
                        .any(|parameter| parameter.pack == Some(Pack::Positional));
                    combined = positional
                        .iter()
                        .filter(|_| !has_positional)
                        .chain(&named)
                        .copied()
                        .collect();
                    &combined
                }
                Some(Pack::Named) => &named,
                None => continue,
            };
            let (bounds, written_out) = crate::values::calls::call_pack_bounds(
                parameter,
                &public.generics,
                written_pack,
                &self.env.signature.generics,
                self.env.program,
            );
            if let Some(caller) = written_out {
                self.check_written_out_count(list, &parameter.name, caller, captured);
            }
            if parameter.pack == Some(Pack::Named)
                && let Some(source) = named_spread
            {
                self.check_spread_bounds(list, &parameter.name, bounds, source);
                // FN-8, FN-18. Only ordinary spreads go through name_key.
                // For those, GEN-8 includes selectors from every candidate.
                let selectors = options.selecting.iter().copied();
                if dependent.is_none()
                    && !options.selecting.is_empty()
                    && let Some(name) = self.spread_selector(source, selectors)
                    && let Some(spread) = list.spreads().next()
                {
                    self.report_forwarded_generic_value(callee, name, spread.at());
                }
            } else {
                self.check_pack_count(list, &parameter.name, bounds, captured);
            }
        }
        arguments
    }

    /// GEN-8: public named generic values take part in the requested
    /// result even where a candidate specializes it without a generic.
    pub(in crate::values) fn operator_generic_arguments<'s>(
        &mut self,
        signature: &Signature,
        written: impl Iterator<Item = (&'s Key, &'s crate::values::SourceUse)>,
        found: &mut [Option<Argument>],
    ) -> bool {
        let program = self.env.program;
        let mut said = false;
        let mut pending: Vec<_> = written
            .filter_map(|(key, node)| Some((key.generic_parameter(signature)?, node)))
            .collect();
        while !pending.is_empty() {
            // GEN-13: named arguments may supply the parameters that fix
            // another argument's type, including a list's length. If all
            // remaining entries wait on each other, use ordinary recovery.
            let next = pending.iter().position(|&(index, _)| {
                let types = callable_value_patterns(program, signature, index);
                !pending.iter().any(|&(other, _)| {
                    let other_at = [signature.generics[other].at];
                    found[other].is_none() && types.iter().any(|ty| mentions(ty, &other_at))
                })
            });
            let (index, node) = pending.remove(next.unwrap_or(0));
            let generic = &signature.generics[index];
            if found[index].is_some() {
                self.results.diagnostics.emit(error(
                    Category::Name,
                    codes::ARGUMENT_DUPLICATE,
                    node.at(),
                    format!("`{}` is given twice", generic.name),
                    "EXPR-2",
                ));
                continue;
            }
            // GEN-8c, GEN-13: a written type can determine the type of
            // a named generic value before it is read as a constant.
            // GEN-13a: so can a struct in the signature that it is given to.
            let expected = match callable_value_pattern(program, signature, index) {
                Some(ty) if mentions_any(&ty) => {
                    let bindings: Vec<_> = signature
                        .generics
                        .iter()
                        .zip(&*found)
                        .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
                        .collect();
                    let ty = substitute_within(&ty, &bindings);
                    (whole(&ty) && !names_parameter(&ty)).then_some(ty)
                }
                expected => expected,
            };
            let expected = expected.as_ref();
            self.remember_type_queries_in(node);
            // GEN-8c, CTRL-10: a named option can compute its value with an if.
            let read = self.computed_constant(node, expected);
            // EXPR-9: a duplicate leaves no value for the ranking read.
            if let (Some(ty), Err(fault)) = (expected, &read)
                && (matches!(fault, crate::constant::Fault::Duplicate { .. })
                    || matches!(ty, Type::Set(element) if **element == Type::Scalar(Scalar::Str)))
                && let Some(report) = fault.report(
                    node.at(),
                    &format!("the generic value parameter `{}`", generic.name),
                    ty,
                )
            {
                // ERR-9: an expression read can already have checked the
                // very same pair of set members.
                self.results.diagnostics.emit(report);
            } else if let Some(why) = self.not_constant(&read, node.view(), expected) {
                self.report_named_failure(node, expected, why, &format!("`{}`", generic.name));
            }
            let value = read.unwrap_or(ConstantValue::Unknown);
            let value = self.normalize_struct_argument(node.view(), value, expected);
            found[index] = Some(Argument::Constant(Constant {
                text: crate::values::operands::constant_text(node),
                value,
            }));
            said = true;
        }
        said
    }

    /// FN-18: the operator owns the required entries in its braces.
    /// Candidate-only options are still judged during selection (GEN-6).
    pub(in crate::values) fn missing_configuration(
        &mut self,
        public: &Signature,
        given: &[Given],
        name: &str,
        at: Location,
    ) -> bool {
        let mut missing = false;
        for parameter in public.parameters.iter().filter(|parameter| {
            parameter.configuration
                && !parameter.has_default
                && !matches!(parameter.ty, Type::Nullable(_))
        }) {
            if given.iter().any(
                |given| matches!(&given.key, Key::Configuration(name) if *name == parameter.name),
            ) {
                continue;
            }
            missing = true;
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::ARGUMENT_MISSING,
                at,
                format!(
                    "`{name}` is given no `{}`, a configuration parameter with no default",
                    parameter.name
                ),
                "FN-18",
            ));
        }
        missing
    }

    /// The argument `given` as the value of a parameter of type `ty`,
    /// fitted to it (EXPR-5). One whose first reading was taken back
    /// (`retried`) is read again where it stands, as that type: what
    /// the first reading declared is gone, and the value read again
    /// declares its own. `place` names the parameter for messages.
    pub(in crate::values) fn argument_value(
        &mut self,
        given: Given,
        ty: &Type,
        place: &str,
    ) -> Expr {
        let value = self.argument_read(given, ty);
        self.fit(value, ty, place)
    }

    /// Reads an argument before its place takes its form.
    pub(in crate::values) fn argument_read(&mut self, given: Given, ty: &Type) -> Expr {
        if given.retried
            || given.alone.is_some() && (undecided(&given) || !self.admits(ty, given.ty()))
        {
            match argument_place(given.reread_place(ty), given.source()) {
                Some(ty) => self.committed_expression(given.source(), ty),
                None => self.read_source(given.source(), None),
            }
        } else {
            given.value
        }
    }
}

/// How the candidates take an anonymous function at each of the
/// operator's parameters ([`LambdaKind`]). Only a function type that
/// reflects a pack asks: a callback of any other is read under each
/// candidate's own template (GEN-6).
pub(super) fn lambda_kinds(public: &Signature, candidates: &[Candidate<'_>]) -> Vec<LambdaKind> {
    let mut kinds = vec![LambdaKind::Public; public.parameters.len()];
    for (slot, (kind, parameter)) in kinds.iter_mut().zip(&public.parameters).enumerate() {
        if !matches!(&parameter.ty, Type::Function(template) if template.named_pack.is_some()) {
            continue;
        }
        let mut taken = candidates.iter().filter_map(|&(_, _, candidate)| {
            let index = public.candidate_parameters(candidate).nth(slot).flatten()?;
            match &candidate.parameters[index].ty {
                Type::Function(template) => Some(template.value),
                _ => None,
            }
        });
        let Some(first) = taken.next() else {
            continue;
        };
        if taken.any(|value| value != first) {
            *kind = LambdaKind::Each;
        } else if first {
            *kind = LambdaKind::Value;
        }
    }
    kinds
}

/// FN-17: the public function template of the parameter the call gives.
pub(super) fn public_function<'s>(public: &'s Signature, key: &Key) -> Option<&'s Type> {
    let parameter = &public.parameters[key.public_parameter(public)?];
    matches!(parameter.ty, Type::Function(_)).then_some(&parameter.ty)
}

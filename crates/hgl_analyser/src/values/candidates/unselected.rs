//! Candidate shape checks and selection diagnostics (GEN-5, GEN-6, GEN-7),
//! and the optional fallback argument of Core's dictionary `get` (IDX-4,
//! ERR-6). The fallback is checked before selection: a written `null` is
//! taken out of the call, which is then the plain read. A selection that
//! fails supplies no fallback.

use super::*;
use crate::values::call_terms::CallKeys;
use crate::values::operands::SourceOperands;
use crate::values::written::OperandUses;

/// True when the call cannot bind the public or candidate pack slots.
/// Duplicate packs and fixed candidate parameters in pack slots are
/// reported at their declarations (FN-8, GEN-6).
pub(in crate::values) fn unreadable(
    public: &Signature,
    candidates: &[(usize, usize, &Signature)],
) -> bool {
    let duplicate = |signature: &Signature| {
        [Pack::Positional, Pack::Named].into_iter().any(|kind| {
            signature
                .parameters
                .iter()
                .filter(|parameter| parameter.pack == Some(kind))
                .nth(1)
                .is_some()
        })
    };
    duplicate(public)
        || candidates.iter().any(|(_, _, signature)| {
            duplicate(signature)
                || public
                    .parameters
                    .iter()
                    .zip(public.candidate_parameters(signature))
                    .any(|(parameter, index)| {
                        index
                            .is_some_and(|index| signature.parameters[index].pack != parameter.pack)
                            || index.is_none()
                                && (parameter.configuration || parameter.pack.is_some())
                    })
        })
}

/// The note on a call in a generic body that no candidate is known to
/// admit: whether one does depends on a generic parameter of the body,
/// which its `requires` does not settle (GEN-7).
pub(in crate::values) const UNSETTLED: &str = "which candidate admits this depends on a generic parameter of \
     the declaration it is written in, which its `requires` does not settle: a generic body \
     is checked under its stated requirements (GEN-7), so state the operation it calls, \
     `requires name(T) -> R`, the parameter's value, `requires M == .value`, or the types or \
     values it may be, `requires T in {i64, f64}`";

/// The Core value candidate whose fallback must be supplied (IDX-4, ERR-6).
pub(super) fn core_dictionary_fallback(
    program: &Program,
    module: usize,
    candidate: &Declaration,
    signature: &Signature,
) -> bool {
    let [store, _, fallback] = signature.parameters.as_slice() else {
        return false;
    };
    candidate.name == "get"
        && program.core() == Some(module)
        && matches!(
            candidate.kind,
            DeclarationKind::Implementation(Role::Value, _)
        )
        && matches!(store.ty, Type::Dict { .. })
        && fallback.name == "fallback"
}

/// How the call supplies the optional dictionary fallback (IDX-4).
pub(in crate::values) enum DictionaryFallback {
    /// The call is no dictionary fallback read, or it omits the fallback.
    Omitted,
    /// The written literal selects the plain read. This is its argument index.
    WrittenNull(usize),
    /// The call evaluates the fallback and gives the dictionary's value type.
    Value,
}

/// IDX-4 requires the fallback's exact type. A literal can take its
/// expected type under EXPR-5; an open generic is checked in its instance.
pub(super) fn dictionary_fallback_type(argument: &Given, expected: &Type) -> bool {
    let actual = argument.ty();
    argument.by_place
        || actual == expected
        || !whole(expected)
        || !whole(actual)
        || names_parameter(expected)
        || names_parameter(actual)
        || (matches!(expected, Type::Scalar(Scalar::F64)) && is_integer_literal(&argument.value))
}

/// True where `node` is a tuple written out: a product that is no pair.
pub(in crate::values) fn written_tuple(node: &SourceUse) -> bool {
    let view = node.view().ungrouped();
    view.aggregate() == Some(Aggregate::Product) && !view.pair()
}

impl<'a> Typer<'a> {
    /// GEN-5, GEN-6g, UNIT-8: every fixed candidate input must be given
    /// or permit omission. This check also works before reflection has
    /// supplied the types of a candidate's bound arguments.
    pub(in crate::values) fn fixed_candidate_inputs_supplied(
        &self,
        (signature, written): (&Signature, &Signature),
        (operator, public): (OperatorRef, &Signature),
        (given, bound, wanted): (&[Given], &[Place], Option<&Wanted>),
        excluded: Option<&[&str]>,
    ) -> bool {
        self.candidate_inputs_supplied(
            (signature, written),
            (operator, public),
            (given, bound, wanted),
            excluded,
            &mut |_| false,
        )
    }

    /// As [`Self::fixed_candidate_inputs_supplied`], but for each input,
    /// by its position, that is left out and that `overlook` lets pass.
    pub(super) fn candidate_inputs_supplied(
        &self,
        (signature, written): (&Signature, &Signature),
        (operator, public): (OperatorRef, &Signature),
        (given, bound, wanted): (&[Given], &[Place], Option<&Wanted>),
        excluded: Option<&[&str]>,
        overlook: &mut dyn FnMut(usize) -> bool,
    ) -> bool {
        let mut declared = vec![None; signature.parameters.len()];
        for (slot, (parameter, index)) in public
            .parameters
            .iter()
            .zip(public.candidate_parameters(signature))
            .enumerate()
        {
            if let Some(index) = index {
                declared[index] = Some((slot, parameter));
            }
        }
        let program = self.env.program;
        let declaration = &program.modules[operator.module].declarations[operator.declaration];
        let mut arguments = None;
        let mut supplied = |index: usize, parameter: &crate::types::Parameter| {
            if parameter.pack.is_some()
                || bound.iter().any(|place| place.parameter() == Some(index))
                || excluded.is_some_and(|excluded| {
                    let name = declared[index].map_or(&parameter.name, |(_, public)| &public.name);
                    excluded.contains(&name.as_str())
                })
            {
                return true;
            }
            // FN-15: a place cannot be supplied by a default, even implicit null.
            if parameter.var {
                return false;
            }
            // GEN-6g.4: a written nullable has its own implicit null
            // if it cannot inherit the operator's expression.
            if parameter.has_default || matches!(written.parameters[index].ty, Type::Nullable(_)) {
                return true;
            }
            let Some((slot, inherited)) = declared[index].filter(|(_, p)| p.has_default) else {
                return false;
            };
            let Some(default) = default_at(program, declaration, inherited) else {
                return true;
            };
            // GEN-6g: read the inherited expression in its own scope, in
            // the candidate's input type. Calls and still-open inputs are
            // checked when the selected default is specialized (UNIT-8).
            if written_null(&default) {
                // UNIT-8, ERR-9: a malformed public null is diagnosed
                // at its declaration. Otherwise even any needs a ?.
                return !matches!(inherited.ty, Type::Nullable(_))
                    || matches!(written.parameters[index].ty, Type::Signal);
            }
            let expected = crate::values::constants::parameter_default_type(&parameter.ty, false);
            if !whole(expected) || names_parameter(expected) {
                return true;
            }
            let arguments = arguments.get_or_insert_with(|| {
                let asked = wanted.map_or((None, None), |wanted| (wanted.place, wanted.said));
                let found = self.public_inputs_at_call(public, signature, asked, given);
                self.public_arguments(operator, public, &[], found).0
            });
            // TYPE-8: boxing preserves the public context of .member and aggregates.
            let bindings: Vec<_> = public
                .generics
                .iter()
                .map(|g| g.at)
                .zip(arguments.iter())
                .collect();
            let context = substitute_within(&inherited.ty, &bindings);
            let context = if matches!(expected, Type::Scalar(Scalar::Any))
                && whole(&context)
                && !names_parameter(&context)
            {
                crate::values::constants::parameter_default_type(&context, false)
            } else {
                expected
            };
            match self.instance_default_value(
                crate::values::part_equalities::compare_constants,
                default.view(),
                context,
                (&public.generics, arguments),
            ) {
                // TYPE-8, TYPE-14: `any` boxes a named null whole, with its
                // own type. At a public `any?` it is an absent value.
                Ok(ConstantValue::Null) => match expected {
                    Type::Nullable(_) | Type::Signal => true,
                    Type::Scalar(Scalar::Any) => {
                        !matches!(context, Type::Nullable(inner) if **inner == *expected)
                    }
                    _ => false,
                },
                Err(Fault::Mismatch(_) | Fault::NoEnum | Fault::NoMember(..)) => false,
                // GEN-6g: a call need not be constant for its result to be known.
                Err(Fault::NotConstant) => self
                    .default_call_result(&default)
                    .or_else(|| {
                        program.modules[operator.module]
                            .defaults
                            .get(operator.declaration)
                            .and_then(|defaults| defaults.get(slot))
                            .and_then(Option::as_ref)
                            .map(|read| substitute_within(&read.value.ty, &bindings))
                    })
                    .is_none_or(|actual| {
                        !whole(&actual)
                            || names_parameter(&actual)
                            || self.admits(expected, &actual)
                            || self.window_delta_default(&parameter.ty, expected, &actual)
                            || fixed_list_for_parameter(expected, &actual)
                    }),
                _ => true,
            }
        };
        (signature.parameters.iter().enumerate())
            .all(|(index, parameter)| supplied(index, parameter) || overlook(index))
    }

    /// GEN-5b, GEN-6: explain a rejection by a connection given to a changing
    /// candidate, or supplement the no-candidate report with each
    /// candidate that only a setting the call leaves out excludes, by that
    /// setting's name. One that another step drops, or that the call would
    /// reject once selected, is not named.
    pub(in crate::values) fn with_missing_settings(
        &self,
        mut report: Diagnostic,
        operator: OperatorRef,
        candidates: &[Candidate<'a>],
        (given, wanted): (&[Given], &Wanted),
    ) -> Diagnostic {
        if report.code.as_str() == codes::OPERATOR_UNORDERED {
            return report;
        }
        // GEN-5b.3: check each excluded candidate in isolation solely
        // to explain a refusal. They cannot tie or become a selection.
        let connection = self.excludes_changing(candidates, given);
        if let Some(at) = connection {
            let mut fits = false;
            self.judge_apart(
                operator,
                candidates
                    .iter()
                    .filter(|candidate| self.cannot_lift(candidate)),
                (given, wanted),
                AdmissionOptions::default(),
                |_, ((selected, untold), _)| fits |= !untold && !selected.is_empty(),
            );
            if fits {
                let callee =
                    &self.env.program.modules[operator.module].declarations[operator.declaration];
                return super::super::lifting::var_connection(&callee.name, at);
            }
        }
        let at = report.primary;
        let requiring = candidates
            .iter()
            .filter(|candidate| connection.is_none() || !self.cannot_lift(candidate))
            .filter(|(_, _, signature)| {
                (signature.parameters.iter())
                    .any(|parameter| parameter.configuration && !parameter.has_default)
            });
        for candidate in requiring {
            let lacking = RefCell::default();
            let options = AdmissionOptions {
                lacking: Some(&lacking),
                ..AdmissionOptions::default()
            };
            let mut missing = None;
            // Each has a reader and an allowance of its own: what one costs
            // does not decide whether another is named.
            self.judge_apart(
                operator,
                std::iter::once(candidate),
                (given, wanted),
                options,
                |&(_, _, signature), ((selected, untold), _)| {
                    // GEN-2d, ERR-15: a default that fails or a reading that
                    // is ambiguous would still reject the call.
                    if let [chosen] = selected.as_slice()
                        && !untold
                        && !chosen.lacking.is_empty()
                        && self.selection_fault(chosen, at).is_none()
                    {
                        let names = (chosen.lacking.iter())
                            .map(|&index| format!("`{}`", signature.parameters[index].name));
                        missing = Some(names.collect::<Vec<_>>());
                    }
                },
            );
            let Some(names) = missing else {
                continue;
            };
            let settings = if names.len() == 1 {
                "its required setting"
            } else {
                "its required settings"
            };
            report = report.with_related(
                self.env.program.modules[candidate.0].declarations[candidate.1].at,
                format!(
                    "this candidate fits but for {settings} {}, which the call does not give",
                    names.join(", ")
                ),
            );
        }
        report
    }

    /// UNIT-8, GEN-6g: during the first pass the default body may not be
    /// available yet. A named function already has its declared result.
    fn default_call_result(&self, default: &SourceUse) -> Option<Type> {
        let (module, [index]) = self.named_declarations(&default.ungrouped().callee()?)? else {
            return None;
        };
        let unit = &self.env.program.modules[module];
        let Detail::Callable(signature) = &unit.details[*index] else {
            return None;
        };
        let result = super::super::requirements::determined_public_result(signature)?;
        // GEN-6d: an operator may deliver only the plain payload.
        if unit.declarations[*index].kind == DeclarationKind::Operator
            && matches!(result, Type::Nullable(_) | Type::Result { .. })
        {
            return None;
        }
        Some(result)
    }

    /// The report of a call of an operator, named `name` and written at
    /// `at`, that no candidate admits, or that more than one
    /// most-specific candidate admits equally: GEN-5, "No match rejects;
    /// tied most-specific candidates are ambiguous." `any` is whether the
    /// operator has a candidate to select among, and `selected` the most
    /// specific of those that admit the call.
    pub(in crate::values) fn no_one_candidate(
        &self,
        (name, at): (&str, Location),
        public: &Signature,
        (given, wanted): (&[Given], &Wanted),
        (any, selected): (bool, &[Chosen]),
    ) -> Diagnostic {
        let program = self.env.program;
        let takes: Vec<String> = given
            .iter()
            .map(|given| {
                let value = if given.by_place || given.by_function {
                    given.source().text().to_string().trim().to_string()
                } else {
                    given.ty().to_string()
                };
                match &given.key {
                    // An option is known by its name.
                    key if key.public_parameter(public).is_none() && key.name().is_some() => {
                        let name = key.name().expect("named operator option");
                        format!("`{name}: {value}`")
                    }
                    _ => format!("`{value}`"),
                }
            })
            .collect();
        let takes = if takes.is_empty() {
            "no argument".to_string()
        } else {
            takes.join(", ")
        };
        if selected.is_empty() {
            if let Some(report) = self.unordered_comparison(name, at, given) {
                return report;
            }
            // GEN-5: "A call in a value function or a runtime body selects
            // among the value candidates"; one in composition or in value
            // code selects among all of them.
            let all = self.modes.graph() || self.modes.value_code();
            let message = if !any && !all {
                format!(
                    "operator `{}` has no value candidate, and a value function selects \
                     among those",
                    name
                )
            } else if !any {
                format!("operator `{name}` has no candidate")
            } else {
                format!(
                    "no {}candidate of operator `{}` takes {takes}{}{}",
                    if all { "" } else { "value " },
                    name,
                    match (wanted.place, &wanted.among) {
                        (Some(wanted), _) => format!(" and gives `{wanted}`"),
                        // What the operator's requirement admits.
                        (None, Some(among)) if !among.is_empty() => {
                            let among: Vec<String> =
                                among.iter().map(|ty| format!("`{ty}`")).collect();
                            format!(" and gives {}", among.join(" or "))
                        }
                        (None, _) => String::new(),
                    },
                    // GEN-5c condition 6: what takes the value it passes.
                    (wanted.lifted.as_ref())
                        .filter(|lifted| wanted.place != Some(&lifted.place))
                        .map_or_else(String::new, |lifted| {
                            format!(", for a parameter of `{}`", lifted.place)
                        })
                )
            };
            let mut diagnostic = error(
                Category::Operator,
                codes::OPERATOR_NO_CANDIDATE,
                at,
                message,
                "GEN-5",
            );
            // GEN-16: the test that began at this call left a candidate
            // out as a repeat: the report names the candidate and the
            // requirement that came back to it.
            if let Some(note) = self.cycle_note() {
                diagnostic = diagnostic.with_rule("GEN-5, GEN-16").with_note(note);
            }
            diagnostic
        } else {
            let mut diagnostic = error(
                Category::Operator,
                codes::OPERATOR_AMBIGUOUS,
                at,
                format!(
                    "{} {}candidates of operator `{}` take {takes} equally",
                    selected.len(),
                    if selected.iter().all(|chosen| {
                        program.modules[chosen.module].declarations[chosen.declaration]
                            .kind
                            .role()
                            == Some(crate::program::Role::Value)
                    }) {
                        "value "
                    } else {
                        ""
                    },
                    name
                ),
                "GEN-5",
            );
            for chosen in selected {
                let candidate = &program.modules[chosen.module].declarations[chosen.declaration];
                diagnostic = diagnostic.with_related(candidate.at, "this candidate");
            }
            diagnostic
        }
    }

    /// Why the call at `at`, which selects `chosen`, rejects. A default it
    /// takes fails (GEN-2d). ERR-15: equally few result reads in different operands leave no
    /// way to choose which values the candidate takes. Nor does a literal
    /// the candidate admits as more than one type (EXPR-9).
    pub(in crate::values) fn selection_fault(
        &self,
        chosen: &Chosen,
        at: Location,
    ) -> Option<Diagnostic> {
        if let Some(fails) = chosen.default_fault(at) {
            return Some(fails);
        }
        let candidate = &self.env.program.modules[chosen.module].declarations[chosen.declaration];
        // EXPR-9, GEN-3: a literal its candidate admits as two types has
        // no one reading; nothing ranks the alternatives of one candidate.
        if let Some(AmbiguousLiteral {
            at: literal,
            source,
            types,
        }) = &chosen.ambiguous_literal
        {
            let listed: Vec<_> = types.iter().map(|ty| format!("`{ty}`")).collect();
            let text = self
                .carried_site(*source)
                .and_then(|site| self.env.program.at_site(site))
                .map(|node| node.text().to_string())
                .unwrap_or_default();
            return Some(
                error(
                    Category::Operator,
                    codes::OPERATOR_AMBIGUOUS,
                    *literal,
                    format!(
                        "this literal is a value of {}, each of which the candidate admits here",
                        listed.join(" and ")
                    ),
                    "EXPR-9",
                )
                .with_related(candidate.at, "this candidate")
                .with_related(at, "the call")
                .with_note(format!(
                    "to select one, bind it with its type, `let value: {} = {text}`, and pass `value`",
                    types[0]
                )),
            );
        }
        chosen.ambiguous_reads.then(|| {
            error(
                Category::Operator,
                codes::OPERATOR_AMBIGUOUS,
                at,
                "one operator candidate takes the call in more than one arrangement of result reads".to_string(),
                "ERR-15",
            )
            .with_related(candidate.at, "this candidate")
        })
    }

    /// The value candidates of `operator`, wherever they are declared,
    /// and in composition and value code its temporal ones too. GEN-5:
    /// "Library membership and registration order grant no priority."
    pub(in crate::values) fn value_candidates(
        &mut self,
        operator: OperatorRef,
    ) -> Vec<Candidate<'a>> {
        let all = self.modes.graph() || self.modes.value_code();
        self.requirement_candidates(operator, all)
    }

    /// GEN-16b: the candidates a requirement of `operator` is tested
    /// against: its value ones, and where `temporal` its temporal ones too.
    pub(in crate::values) fn requirement_candidates(
        &mut self,
        operator: OperatorRef,
        temporal: bool,
    ) -> Vec<Candidate<'a>> {
        self.selection.candidates(
            self.env.program,
            self.env.declaration,
            operator,
            temporal,
            self.env.test_candidates,
        )
    }
}

impl Typer<'_> {
    /// The form of a dictionary read, or its known wrong fallback type.
    pub(in crate::values) fn dictionary_get_fallback(
        &self,
        operator: OperatorRef,
        public: &Signature,
        candidates: &[Candidate<'_>],
        given: &[Given],
    ) -> Result<DictionaryFallback, Box<Diagnostic>> {
        let program = self.env.program;
        if program.modules[operator.module].declarations[operator.declaration].name != "get"
            || program.core() != Some(operator.module)
        {
            return Ok(DictionaryFallback::Omitted);
        }
        let Some(&(_, _, signature)) =
            candidates
                .iter()
                .find(|&&(module, declaration, signature)| {
                    core_dictionary_fallback(
                        program,
                        module,
                        &program.modules[module].declarations[declaration],
                        signature,
                    )
                })
        else {
            return Ok(DictionaryFallback::Omitted);
        };
        let Some(places) = bound(signature, public, given, None) else {
            return Ok(DictionaryFallback::Omitted);
        };
        let Some(store) = places.iter().position(|place| place.parameter() == Some(0)) else {
            return Ok(DictionaryFallback::Omitted);
        };
        let store = &given[store];
        let value_type = match store.ty() {
            Type::Dict { value, .. } => Some(value.as_ref()),
            // ERR-6, EXPR-9: a written colon bracket can take its key/value
            // types from the dictionary candidate, even though without that
            // context its provisional reading is an ordinary list of tuples.
            _ if matches!(store.value.kind, ExprKind::Pairs(_))
                || store.node.as_ref().is_some_and(|node| {
                    let node = node.ungrouped();
                    node.sequence()
                        && node
                            .view()
                            .entries()
                            .next()
                            .is_some_and(|entry| entry.pair())
                }) =>
            {
                None
            }
            // GEN-7: the operations of every stated member are callable here.
            Type::Parameter { at, .. }
                if self
                    .finite_domains()
                    .memberships()
                    .iter()
                    .any(|(position, members)| {
                        position == at
                            && !members.is_empty()
                            && members
                                .iter()
                                .all(|member| matches!(member, Argument::Type(Type::Dict { .. })))
                    }) =>
            {
                None
            }
            _ => return Ok(DictionaryFallback::Omitted),
        };
        let Some(fallback) = places.iter().position(|place| place.parameter() == Some(2)) else {
            return Ok(DictionaryFallback::Omitted);
        };
        let argument = &given[fallback];
        if argument
            .node
            .as_ref()
            .is_some_and(|node| node.view().null())
        {
            return Ok(DictionaryFallback::WrittenNull(fallback));
        }
        if let Some(value) = value_type
            && !dictionary_fallback_type(argument, value)
        {
            // IDX-4 (hgl_core): the fallback has exactly the dictionary's
            // value type; ERR-6 keeps the read's form.
            return Err(Box::new(error(
                Category::Type,
                codes::LOOKUP_DEFAULT_TYPE,
                argument.value.at,
                format!(
                    "the fallback has type `{}` and the dictionary's value type is `{value}`",
                    argument.ty()
                ),
                "IDX-4",
            )));
        }
        Ok(DictionaryFallback::Value)
    }
}

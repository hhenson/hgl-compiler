//! Checks FN-17 templates and records the static target of a function
//! argument that a name or a reference gives; [`super::callback_targets`]
//! chooses between those and an anonymous function.

use super::callback_evidence::{
    CallbackInputs, InputKey, MemberReading, ReadingFailure, ReflectedResultEvidence,
    select_readings,
};
use super::fit::{
    callback_refused, function_type, lifted_template, matches_template, misfit,
    missing_callback_configuration, no_context, operator_callback_type, plain_parameter,
    takes_input_count, whole,
};
use super::modes::Modes;
use crate::body::TokenSite;
use crate::near_names::{among_call, among_given};
use crate::values::SourceUse;
use crate::values::call_terms::CallKeys;
use crate::values::call_terms::GivenTerms;
use crate::values::candidates::GivenOperands;
use crate::values::operands::SourceOperands;
use hgl_diagnostics::{Category, Diagnostic, Location, Section};

use super::call_terms::{
    CallbackOption, CallbackOptionSource, CallbackRequest, ResultRequirement, Wanted,
};
use super::candidates::{Chosen, Given, Key, UNSETTLED, in_instance};
use super::dependent_packs::PackTypes;
use super::held::{marks_omission, null_is_omission};
use super::inference::{
    ExplicitGenerics, ReferenceBindings, infer_equations, mentions, reference_equations,
    tuple_pack_bindings,
};
use super::operands::generic_default;
use super::pack_entries::spread_operands;
use super::requirement_solver::{Asking, Unvalued};
use super::slots::{Slot, Takes, takes_any_size};
use super::unification::{
    already_found, infer, infer_key_parts, infer_whole_packs, revisit_tuple_inputs, type_pack,
};
use super::{Candidate, Typer};
use crate::declared::{agree, same_type, substitute_within};
use crate::hir::{Callee, Expr, ExprKind, Form, LocalId, TypePackArgument, ValueCategory};
use crate::program::{Declaration, OperatorRef, Program, REQUEST_TIMEOUT, Role};
use crate::substitution::Specialization;
use crate::types::{
    Argument, Detail, FunctionParameter, FunctionType, GenericKind, GenericParameter, Pack,
    Parameter, Signature, Type,
};
use crate::{codes, error};

/// FN-17, MAP-2: select a reflected callback using the reference's
/// fixed input types. The dependent call binds its own inputs separately.
/// A public `any` leaves the forwarded argument's type in place (TYPE-8).
fn apply_callback_inputs(public: &Signature, request: &FunctionType, given: &mut [Given]) {
    for argument in given {
        if let Some(index) = argument.key.public_parameter(public) {
            let input = request.parameters[index].ty();
            if !input.any_part(&no_context, &|_| false) {
                argument.value.ty = input.clone();
            }
        }
    }
}

impl<'a> Typer<'a> {
    /// Judges the `requires` of `target`, a function given at `node` that fits
    /// its `template`, where its generic arguments are settled. Returns whether
    /// they were. `actual` is its own function type.
    fn callback_requires_tested(
        &mut self,
        node: &SourceUse,
        target: (usize, usize),
        (template, actual): (&FunctionType, &FunctionType),
        (generics, type_packs): (&[Argument], &[TypePackArgument]),
        defaulted: &[usize],
    ) -> bool {
        let at = node.at();
        if !node
            .configuration()
            .any(|(option, _)| &*option.text == REQUEST_TIMEOUT)
        {
            self.omitted_timeout(at, target, generics);
        }
        // GEN-3, FN-17: the callback's bindings settle once its own
        // inputs and result do, though the template's result is
        // still open, as `R` in `const fn(...{Ps}) -> R`.
        if type_packs.is_empty() {
            if template.types().all(whole) || actual.types().all(whole) {
                self.with_defaulted(target, defaulted, |typer| {
                    typer.given_on_requires_met(at, target, (generics, &[]), &[]);
                });
                return true;
            }
        } else if actual.types().all(whole)
            && type_packs.iter().flat_map(|pack| &pack.types).all(whole)
        {
            self.with_defaulted(target, defaulted, |typer| {
                typer.given_on_requires_met(at, target, (generics, type_packs), &[]);
            });
            return true;
        }
        false
    }

    pub(super) fn declared_target(
        &mut self,
        node: &SourceUse,
        name: &TokenSite,
        (module, declaration): (usize, usize),
        (template, inputs): (&FunctionType, &CallbackInputs<'_>),
    ) -> Option<(Callee, FunctionType)> {
        let program = self.env.program;
        let unit = &program.modules[module];
        let Detail::Callable(signature) = unit.details.get(declaration)? else {
            return None;
        };
        let declared = &unit.declarations[declaration];
        if let Some(parameter) = super::fit::missing_reference_configuration(signature, node) {
            self.callback_configuration(node.at(), parameter);
            return None;
        }
        if !plain_inputs(signature, template) {
            self.marked_function(node, signature);
            return None;
        }
        // FN-17 resolves the callback's template before dependent
        // arguments supply evidence (GEN-2, GEN-3). In particular, a
        // concrete input stays fixed even in a generic function.
        let value = declared.kind.role() == Some(Role::Value);
        let read = lifted_template(program, template, value);
        let known = inputs
            .evidence
            .filter(|_| node.bare_function())
            .map(|_| ReferenceShape::new(signature, &read));
        let given = inputs
            .supplied
            .map(|_| {
                reflected_arguments(
                    self,
                    signature,
                    template,
                    node,
                    inputs,
                    ReflectedTarget::Declared(known.as_ref()),
                )
            })
            .transpose()
            .ok()?;
        let result_shapes: Vec<_> = given.iter().flat_map(|read| &read.result.shapes).collect();
        let constrained = inputs
            .requested_result(node, template, &result_shapes)
            .filter(|result| template.result.as_ref() != Some(*result))
            .map(|result| {
                let mut template = template.clone();
                template.result = Some(result.clone());
                template
            });
        let bindings = self.reference_bindings(node, name, signature)?;
        let ReferenceArguments {
            mut generics,
            mut type_packs,
            defaulted,
        } = self.reference_arguments(
            (node, name),
            (declared, signature),
            &bindings,
            (
                constrained.as_ref().unwrap_or(template),
                given.as_ref().map(|read| read.given.as_slice()),
                inputs.anonymous_entries,
            ),
        )?;
        // TYPE-25.8, SVC-3a: a service given as a function is the instance
        // that a call of it is.
        let target = (module, declaration);
        if crate::services::parameter_kind(program, target).is_some() {
            program.normalize_service_arguments(target, &mut generics, &mut type_packs);
        }
        let taken = self.specialized_signature(node.at(), signature, (&generics, &type_packs))?;
        // MESH-1.5, SVC-3a: an option can have the type of a callback
        // generic. Fit it after projecting the signature, including packs.
        let options = self.reference_options(
            node,
            name,
            &taken,
            declared.kind == crate::program::DeclarationKind::Mesh,
        )?;
        // GEN-3: an earlier argument's binding cannot discard a different
        // member type another argument supplies to the same generic.
        if let Some(given) = given.filter(|read| read.projected)
            && let Some(argument) = given.given.iter().find(|argument| {
                argument.type_evidence
                    && argument.key.input_parameter(signature).is_some_and(|slot| {
                        known.as_ref().is_some_and(|shape| {
                            mentions(&signature.parameters[slot].ty, &shape.unresolved)
                        }) && !self.admits(&taken.parameters[slot].ty, argument.ty())
                    })
            })
        {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::GENERIC_UNRESOLVED,
                argument.value.at,
                "this argument's derived type conflicts with the bare function's inputs"
                    .to_string(),
                "GEN-3",
            ));
            return None;
        }
        let actual = function_type(&taken, value);
        let matched = self.fits_template(template, &actual);
        let reported = self.results.diagnostics.len();
        let tested = matched
            && self.callback_requires_tested(
                node,
                target,
                (template, &actual),
                (&generics, &type_packs),
                &defaulted,
            );
        let requirements = if type_packs.is_empty() {
            self.answers(module, declaration, &generics)
        } else if tested && self.results.diagnostics.len() == reported {
            // GEN-10, GEN-16: beside a type pack, once its types are settled.
            self.scalar_answers((module, declaration), &generics, &type_packs)
        } else {
            Vec::new()
        };
        // OPS-2, GEN-16: a structural `==` that answers a requirement of
        // the specialized callback has an equality for each part, as at
        // a direct call of it. Only for a callback that fits the
        // template and whose `requires` holds: a mismatch or an unmet
        // requirement is its report.
        if matched && self.results.diagnostics.len() == reported {
            self.check_function_callback(
                (module, declaration),
                (&generics, &type_packs, &requirements),
                tested,
                node.at(),
            );
        }
        let callee = Callee::Function {
            module,
            declaration,
            generics,
            type_packs,
            defaulted,
            requirements,
            defer_pack_members: false,
            contextual: Vec::new(),
            test_candidates: self.env.test_candidates,
            options,
        };
        Some((callee, actual))
    }

    /// FN-17: the `signature` of a function or an operator given at `at`,
    /// with the arguments of its reference in place.
    fn specialized_signature(
        &mut self,
        at: Location,
        signature: &Signature,
        (generics, type_packs): (&[Argument], &[TypePackArgument]),
    ) -> Option<Signature> {
        let map = scalar_arguments(&signature.generics, generics);
        let mut taken = in_instance(signature, &map);
        // GEN-10: ordinary specialization above keeps each scalar
        // generic as one type; pack projection expands tuple sequences.
        let packs = PackTypes::new(&signature.generics, type_packs);
        // GEN-17b.5: this read selects the target. A missing member
        // in either an input or the result must survive replay.
        let inputs = taken
            .parameters
            .iter_mut()
            .map(|parameter| &mut parameter.ty);
        for ty in inputs.chain(&mut taken.result) {
            let projected = packs
                .project(ty, &map)
                .inspect_err(|fault| self.pack_member_fault(at, fault))
                .ok()?;
            *ty = self.normalize_keys_reporting(projected);
        }
        Some(taken)
    }

    /// GEN-7b, FN-17: an operator given as a function whose type names a
    /// generic parameter of the body. A candidate that takes every type
    /// the body admits is selected as written. Otherwise the body's
    /// `requires` states the call, or each type it lists selects one
    /// candidate, and each instance reads the argument again to select
    /// its own (GEN-7e).
    pub(super) fn generic_operator_target(
        &mut self,
        node: &SourceUse,
        name: &TokenSite,
        operator: OperatorRef,
        (template, inputs): (&FunctionType, &CallbackInputs<'_>),
    ) -> Option<(Callee, FunctionType)> {
        let reported = self.results.diagnostics.len();
        // GEN-7c, GEN-18: select an operator at the operand types the
        // caller proves, retaining the declared signature for inference.
        let projected = template
            .named_pack
            .is_none()
            .then(|| self.callback_with_singleton_types(template))
            .flatten();
        let target = projected.as_deref().unwrap_or(template);
        let read = self
            .operator_target(node, name, operator, (target, inputs))
            .map(|(callee, mut actual)| {
                if projected.is_some() && matches_template(self.env.program, target, &actual) {
                    // GEN-2, GEN-7c, FN-17: restore only the caller's projected
                    // types. The selected operator can be the sole source of
                    // an inferred input or result, including within a tuple.
                    let selected = actual
                        .parameters
                        .iter_mut()
                        .filter(|p| p.declared().is_none_or(|input| !input.configuration))
                        .map(FunctionParameter::ty_mut)
                        .chain(&mut actual.result);
                    for ((declared, projected), ty) in
                        template.types().zip(target.types()).zip(selected)
                    {
                        if declared != projected {
                            // Move the selected type out to fill any remaining holes.
                            let inferred = std::mem::replace(ty, declared.clone());
                            super::lifting::fill_type(ty, inferred);
                        }
                    }
                }
                (callee, actual)
            });
        let own = self.env.generic_locations();
        if template.named_pack.is_some() || !template.types().any(|ty| mentions(ty, &own)) {
            return read;
        }
        let selected = if let Some(read) = read {
            read
        } else {
            let refused = self.results.diagnostics.as_slice()[reported..].to_vec();
            if !matches!(&refused[..], [report] if misfit(report)) {
                return None;
            }
            self.results.drop_diagnostics(reported);
            let mut actual = template.clone();
            // GEN-1b, FN-17c: where the receiving result is open, a
            // deferred void operator already binds it to none.
            if open_result(template, inputs.requested_result(node, template, &[]))
                && matches!(&self.env.program.modules[operator.module].details[operator.declaration],
                    Detail::Callable(public) if public.result.is_none())
            {
                actual.result = None;
                actual.result_admits_none = false;
            }
            if !self.states_callback(node, name, operator, (&actual, inputs))
                && !self.listed_types_select(node, name, operator, (&actual, inputs))
            {
                self.results.drop_diagnostics(reported);
                for report in refused {
                    // GEN-7, D2: the `requires` makes no candidate known.
                    let unsettled = callback_refused(&report)
                        && report.code.as_str() == codes::OPERATOR_NO_CANDIDATE;
                    self.report_branch_admission(if unsettled {
                        report.with_note(UNSETTLED)
                    } else {
                        report
                    });
                }
                return None;
            }
            (Callee::Unread, actual)
        };
        self.defer_use(node, crate::program_tables::Entry::Select, node.at());
        Some(selected)
    }

    /// GEN-16: whether the body's `requires` states the call that a
    /// function of the type `template` makes of `operator`. One that names
    /// an option states it too, and is warned of where nothing else in the
    /// `requires` makes the use known (GEN-16i, condition 2).
    fn states_callback(
        &mut self,
        node: &SourceUse,
        name: &TokenSite,
        operator: OperatorRef,
        (template, inputs): (&FunctionType, &CallbackInputs<'_>),
    ) -> bool {
        // GEN-1b, GEN-6d, FN-17: an unarrowed requirement alone says
        // nothing about a result. A result-only parameter can bind to none.
        let Detail::Callable(public) =
            &self.env.program.modules[operator.module].details[operator.declaration]
        else {
            return false;
        };
        // FN-17b, GEN-6d.4: a fixed result must agree with the template.
        // A candidate can also give the plain value of a nullable or result.
        if let Some(expected) = &template.result
            && let Some(fixed) = super::requirements::result_for_inputs(
                public,
                template.ordinary_parameters().map(|input| input.ty()),
            )
            && !agree(expected, &fixed)
            && !matches!(&fixed, Type::Nullable(value) | Type::Result { value, .. }
                if agree(expected, value))
        {
            return false;
        }
        if public.result.is_some() != template.result.is_some()
            && !(template.result.is_none()
                && function_type(public, template.value).result_admits_none)
        {
            return false;
        }
        let operands = template
            .ordinary_parameters()
            .map(|input| (node.clone(), input.ty().clone()))
            .collect();
        // GEN-7b, condition 5: whatever options the requirement names.
        let types: Vec<&Type> = template
            .ordinary_parameters()
            .map(|input| input.ty())
            .collect();
        if template.value {
            let at = Location::new(self.env.file, name.span);
            let (states, incomplete) =
                self.states_function((operator, at), &types, template.result.as_ref());
            if let Some(incomplete) = incomplete
                && !self.listed_types_select(node, name, operator, (template, inputs))
            {
                self.warn_incomplete(at, operator, &incomplete);
            }
            if states {
                return true;
            }
        }
        template.value
            && self.callable(
                (
                    operator,
                    &Asking {
                        callback: true,
                        ..Asking::default()
                    },
                ),
                (self.env.file, operands),
                template.result.as_ref(),
                node,
                None,
            ) == Some(true)
    }

    /// GEN-3, GEN-7b: whether each combination of the types and values
    /// the body's `requires` lists selects one candidate of `operator`.
    fn listed_types_select(
        &mut self,
        node: &SourceUse,
        name: &TokenSite,
        operator: OperatorRef,
        (template, inputs): (&FunctionType, &CallbackInputs<'_>),
    ) -> bool {
        let domains = self.finite_domains();
        let memberships: Vec<_> = domains
            .memberships()
            .into_iter()
            .filter(|(at, _)| template.types().any(|ty| mentions(ty, &[*at])))
            .collect();
        let trials = domains.ordinary_trials(&memberships);
        if trials.is_empty() || trials.len() > crate::INSTANCES {
            return false;
        }
        let bound = self.flow.bound().to_vec();
        self.with_position(Modes::TRYING_MEMBER, true, |typer| {
            trials.iter().all(|combination| {
                let map: Vec<_> = bound
                    .iter()
                    .chain(combination)
                    .map(|(at, argument)| (*at, argument))
                    .collect();
                let Type::Function(listed) =
                    substitute_within(&Type::Function(Box::new(template.clone())), &map)
                else {
                    return false;
                };
                let env = (*typer.env)
                    .clone()
                    .with_arguments(combination.iter().cloned().collect());
                typer.with_env(env, |typer| {
                    let mark = typer.mark();
                    let read = typer.operator_target(node, name, operator, (&listed, inputs));
                    let selects = read.is_some_and(|(_, actual)| {
                        matches_template(typer.env.program, &listed, &actual)
                    });
                    typer.take_back(mark, false) && selects
                })
            })
        })
    }

    /// GEN-7c, FN-17: specialize written callback types using singleton bounds.
    fn specialize_callback_types(&self, bindings: &mut ReferenceBindings<'_>) {
        let written_types: Vec<_> = bindings
            .explicit
            .fixed
            .iter_mut()
            .filter_map(|argument| match argument {
                Some(Argument::Type(ty)) => Some(ty),
                _ => None,
            })
            .chain(
                bindings
                    .explicit
                    .pack
                    .iter_mut()
                    .flat_map(|pack| &mut pack.types),
            )
            .collect();
        let stated = self
            .singleton_callback_bindings(|at| written_types.iter().any(|ty| mentions(ty, &[at])));
        if !stated.is_empty() {
            let map: Vec<_> = stated.iter().map(|(at, ty)| (*at, ty)).collect();
            for ty in written_types {
                *ty = substitute_within(ty, &map);
            }
        }
    }

    fn operator_target(
        &mut self,
        node: &SourceUse,
        name: &TokenSite,
        operator: OperatorRef,
        (template, inputs): (&FunctionType, &CallbackInputs<'_>),
    ) -> Option<(Callee, FunctionType)> {
        let token = Location::new(self.env.file, name.span);
        // FN-17: the template says the phase its function is selected in.
        self.with_callback_role(template, |typer, _| {
            let form = crate::selections::Form::Bare;
            typer.report_site(operator, node.at(), token, form, template.result.as_ref());
        });
        // FN-17, GEN-7: the receiving template is evidence for the
        // selection. A generic input or result can change the winner.
        if self.results.reports().is_some() && !self.env.signature.generics.is_empty() {
            let own = self.env.generic_locations();
            if template.types().any(|ty| mentions(ty, &own))
                || template
                    .named_pack
                    .as_ref()
                    .is_some_and(|pack| own.contains(&pack.at))
            {
                self.report_per_instance(token);
            }
        }
        let unit = &self.env.program.modules[operator.module];
        let Detail::Callable(public) = &unit.details[operator.declaration] else {
            return None;
        };
        if let Some(parameter) = missing_callback_configuration(public, None) {
            self.callback_configuration(node.at(), parameter);
            return None;
        }
        let at = node.at();
        let reflected = template.named_pack.is_some();
        let candidates =
            self.with_callback_role(template, |typer, _| typer.value_candidates(operator));
        let mut candidates: Vec<_> = candidates
            .into_iter()
            .filter(|(_, _, signature)| {
                plain_inputs(signature, template)
                    && missing_callback_configuration(signature, Some(public)).is_none()
            })
            .collect();
        let bindings = if node.reference() {
            let mut bindings = self.reference_bindings(node, name, public)?;
            self.report_bindings(
                token,
                &bindings.explicit.fixed,
                bindings.explicit.pack.as_ref(),
            );
            // GEN-7c, FN-17: a fixed operand can supply a written type
            // argument even when a different result parameter stays open.
            if !reflected {
                self.specialize_callback_types(&mut bindings);
            }
            Some(bindings)
        } else {
            None
        };
        let written_shape = bindings
            .as_ref()
            .filter(|_| reflected && inputs.evidence.is_some_and(|evidence| !evidence.is_empty()))
            .filter(|bindings| {
                bindings
                    .explicit
                    .fixed
                    .iter()
                    .enumerate()
                    .any(|(index, value)| {
                        value.is_none()
                            && bindings
                                .explicit
                                .pack
                                .as_ref()
                                .is_none_or(|pack| pack.parameter != index)
                    })
            })
            .map(|bindings| {
                let shape = ReferenceShape::with_bindings(
                    public,
                    template,
                    bindings.explicit.fixed.clone(),
                );
                (name, bindings, shape)
            });
        let ReflectedArguments {
            mut given,
            result: reflected_result,
            require_receiver_proof,
            has_unresolved_waiting,
            ..
        } = if reflected {
            reflected_arguments(
                self,
                public,
                template,
                node,
                inputs,
                ReflectedTarget::Operator {
                    operator,
                    candidates: &candidates,
                    written: written_shape
                        .as_ref()
                        .map(|&(name, bindings, ref shape)| (name, bindings, shape)),
                },
            )
            .ok()?
        } else {
            ReflectedArguments::default()
        };
        // FN-17, GEN-34.5: the types that select a candidate are those the
        // call's other arguments give the pack's parameters; where they give
        // none and the function still declares parameters, or an argument
        // waited on another unresolved type while its own parameter remained
        // open, nothing selects. A function that declares none leaves the pack
        // empty: it has no parameter types to give, and the receiver's
        // requirement on the result selects the candidate alone
        // (GEN-3, GEN-5), ambiguity among satisfying results included.
        if let Some(pack) = &template.named_pack
            && public
                .parameters
                .iter()
                .any(|parameter| !parameter.configuration)
            && (has_unresolved_waiting
                || !given
                    .iter()
                    .any(|argument| whole(argument.inference_type())))
        {
            let reason = if has_unresolved_waiting {
                format!(
                    "the call leaves `{}` unresolved: an argument waits for another unresolved type before selecting a candidate of `{}`",
                    pack.name,
                    name.text.as_ref()
                )
            } else {
                format!(
                    "the call leaves `{}` unresolved: no parameter type selects a candidate of `{}`",
                    pack.name,
                    name.text.as_ref()
                )
            };
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::GENERIC_UNRESOLVED,
                at,
                reason,
                "FN-17",
            ));
            return None;
        }
        // With written generics the operator can also complete a template
        // still open after the enclosing call's other arguments were read.
        let explicit = if let Some(bindings) = &bindings {
            Some(self.operator_reference((node, name), (operator, bindings), (template, &given))?)
        } else {
            // FN-17: the inputs can select the callback and thereby
            // determine a result type the receiving template leaves open.
            if !reflected
                && !template
                    .ordinary_parameters()
                    .all(|input| whole(input.ty()))
            {
                return None;
            }
            None
        };
        if !reflected {
            let request = explicit
                .as_ref()
                .map_or(template, |operator| &operator.signature);
            given.extend(
                request
                    .ordinary_parameters()
                    .enumerate()
                    .map(|(index, input)| callback_operand(index, node, at, input.ty().clone())),
            );
        }
        let result_shapes: Vec<_> = inputs
            .known_result_shapes(template, bindings.is_none() || written_shape.is_some())
            .chain(&reflected_result.shapes)
            .collect();
        // FN-17d.3–5: bind public value arguments from the template and
        // reflected operands before ordinary admission can take defaults.
        if node.is_name()
            && public
                .generics
                .iter()
                .any(|generic| matches!(generic.kind, GenericKind::Value(_)))
        {
            let program = self.env.program;
            let phase = |module: usize, declaration: usize| {
                program.modules[module].declarations[declaration]
                    .kind
                    .role()
            };
            let result = inputs.requested_result(node, template, &result_shapes);
            let operands = if reflected { given.as_slice() } else { &[] };
            let mut unresolved = None;
            for role in [Role::Temporal, Role::Value] {
                if !candidates
                    .iter()
                    .any(|&(module, declaration, _)| phase(module, declaration) == Some(role))
                {
                    continue;
                }
                let mut read = lifted_template(program, template, role == Role::Value);
                if let Some(result) = result {
                    read.to_mut().result = Some(result.clone());
                }
                let mut found = vec![None; public.generics.len()];
                infer_from_template(program, public, &read, operands, &mut found, |operand| {
                    self.held_candidate_input(operand, role == Role::Value)
                });
                if let Some((_, generic)) =
                    public
                        .generics
                        .iter()
                        .enumerate()
                        .find(|&(index, generic)| {
                            found[index].is_none()
                                && matches!(generic.kind, GenericKind::Value(_))
                                && !operands.iter().any(|argument| {
                                    argument.key.generic_parameter(public) == Some(index)
                                })
                        })
                {
                    unresolved.get_or_insert(generic);
                    candidates.retain(|&(module, declaration, _)| {
                        phase(module, declaration) != Some(role)
                    });
                }
            }
            if candidates.is_empty()
                && let Some(generic) = unresolved
            {
                self.unresolved_reference(node, name, Some(&generic.name));
                return None;
            }
        }
        // GEN-16: a cycle found under the callback's test is its
        // rejection, reported at the operator reference: nothing here
        // reports beside it.
        let cycles_before = self.solver.cycles();
        let (mut matches, mut unknown, mut fault) = self.operator_callback_matches(
            node,
            (operator, public, &candidates),
            (template, inputs),
            (
                &result_shapes,
                &reflected_result.requirements,
                require_receiver_proof,
            ),
            (explicit.as_ref(), &mut given),
        );
        // GEN-3: when the receiver rejects every result, its ordinary
        // requires check still diagnoses the selected callback.
        if !require_receiver_proof
            && !reflected_result.requirements.is_empty()
            && matches.is_empty()
            && !unknown
        {
            (matches, unknown, fault) = self.operator_callback_matches(
                node,
                (operator, public, &candidates),
                (template, inputs),
                (&result_shapes, &[], false),
                (explicit.as_ref(), &mut given),
            );
        }
        if self.solver.cycles() > cycles_before {
            return None;
        }
        // ERR-9: only the final callback reading owns this diagnostic.
        if unknown && self.report_unjudged(fault, at) {
            return None;
        }
        if !unknown
            && matches.len() == 1
            && let Some(chosen) = matches.pop()
        {
            // FN-17, GEN-2d: the callback is the instance a call of it makes.
            if let Some(fails) = chosen.default_fault(at) {
                self.results.diagnostics.emit(fails);
                return None;
            }
            let module = chosen.module;
            let declaration = chosen.declaration;
            let taken = chosen.signature();
            let value = self.env.program.modules[module].declarations[declaration]
                .kind
                .role()
                == Some(Role::Value);
            let mut actual = operator_callback_type(public, taken, value);
            let role = if value { Role::Value } else { Role::Temporal };
            if let Some(requested) = &template.result
                && let Some(result) =
                    super::candidates::callback_result(public, taken, role, requested)
            {
                actual.result = Some(result);
            }
            let site = self
                .results
                .reports()
                .map(|_| Location::new(self.env.file, name.span));
            let requirements = self.answers_under(chosen.test.as_deref(), |typer| {
                typer.answers_at(module, declaration, &chosen.generics, &[], site)
            });
            // OPS-2, GEN-5: a callback that selects core's structural
            // `==`, or a candidate whose requirement it answers, has an
            // equality for each part, as a written `==` of the pair has.
            // Only for one that fits the template, whose mismatch is
            // otherwise the report, and not while an enclosing call's
            // candidates are ranked: the selected one's is read again.
            if self.fits_template(template, &actual) && !self.modes.defer_parts() {
                self.check_structural(
                    (module, declaration),
                    (&chosen.generics, &chosen.type_packs),
                    &requirements,
                    at,
                );
            }
            // GEN-6g, UNIT-8: an inherited default sees the public
            // bindings of the fitted call, including omitted value arguments.
            let (operator_generics, operator_type_packs) = if explicit.is_some()
                || public
                    .parameters
                    .iter()
                    .any(|p| p.configuration && p.has_default)
            {
                let written = explicit.as_ref().map(OperatorReference::known_arguments);
                self.public_bindings(
                    operator,
                    public,
                    (taken, (&chosen.type_packs, &chosen.bound)),
                    (actual.result.as_ref(), written.as_deref()),
                    &given,
                )
            } else {
                (Vec::new(), Vec::new())
            };
            // FN-17, GEN-8: the reference may already have filled an
            // omitted public slot before the candidate received it.
            let mut operator_defaulted = chosen.operator_defaulted().into_vec();
            if let Some(reference) = explicit {
                operator_defaulted.extend(reference.defaulted);
                operator_defaulted.sort_unstable();
                operator_defaulted.dedup();
            }
            let callee = Callee::Candidate {
                operator: (operator.module, operator.declaration),
                operator_generics,
                operator_type_packs,
                module,
                declaration,
                defaulted: chosen.defaulted().to_vec(),
                operator_defaulted: operator_defaulted.into_boxed_slice(),
                generics: chosen.generics,
                type_packs: chosen.type_packs,
                requirements,
                test_candidates: self.env.test_candidates,
            };
            return Some((callee, actual));
        }
        if reflected
            && !public
                .parameters
                .iter()
                .any(|parameter| parameter.pack == Some(Pack::Named))
        {
            let options = super::call_terms::options_of(public, &candidates);
            for argument in &given {
                if let Key::Name(unknown) = &argument.key
                    && argument.key.public_parameter(public).is_none()
                    && !options.accepts_name(&argument.key)
                {
                    let at = argument.value.at;
                    self.unknown_input(name, operator, &given, (unknown, at));
                    return None;
                }
            }
        }
        // GEN-7, D2: a candidate that is not known to fit is none.
        let tied: &[Chosen] = if unknown { &[] } else { &matches };
        let report = (tied.is_empty())
            .then(|| self.unordered_comparison(&name.text, at, &given))
            .flatten()
            .unwrap_or_else(|| self.callback_refusal(name, at, tied));
        self.results.diagnostics.emit(report);
        None
    }

    /// Reports the input `unknown` of a function type, at `at`, that the
    /// operator `name` given for it has not (EXPR-2). `given` are all of them.
    fn unknown_input(
        &mut self,
        name: &TokenSite,
        operator: OperatorRef,
        given: &[Given],
        (unknown, at): (&str, Location),
    ) {
        let named = given.iter().filter_map(|one| one.key.name());
        let taken: Vec<String> = named.map(String::from).collect();
        let positions = given.len() - taken.len();
        let near = among_given(
            &format!("`{}`", name.text),
            (operator.module, operator.declaration),
            self.env.declaration.typing_owner(),
            Section::Reference,
            (taken, positions),
        );
        self.results.diagnostics.emit(
            error(
                Category::Name,
                codes::ARGUMENT_UNKNOWN,
                at,
                format!("`{}` has no parameter named `{unknown}`", name.text),
                "EXPR-2",
            )
            .seeking(unknown, near),
        );
    }

    /// FN-17, GEN-5: the report of the operator `name`, given at `at` as a
    /// function, that has no candidate for the function type, or of which
    /// `tied` fit it equally.
    fn callback_refusal(&self, name: &TokenSite, at: Location, tied: &[Chosen]) -> Diagnostic {
        let name = name.text.as_ref();
        if tied.is_empty() {
            return error(
                Category::Operator,
                codes::OPERATOR_NO_CANDIDATE,
                at,
                format!("no candidate of operator `{name}` fits the function type"),
                "FN-17",
            );
        }
        let report = error(
            Category::Operator,
            codes::OPERATOR_AMBIGUOUS,
            at,
            format!(
                "{} candidates of operator `{name}` fit the function type equally",
                tied.len()
            ),
            "FN-17",
        );
        tied.iter().fold(report, |report, chosen| {
            let module = &self.env.program.modules[chosen.module];
            report.with_related(module.declarations[chosen.declaration].at, "this candidate")
        })
    }

    /// Check a callback against the same operator contract in a trial and
    /// in its final selection. Written options and types still bind first.
    fn operator_callback_matches(
        &mut self,
        node: &SourceUse,
        (operator, public, candidates): (OperatorRef, &Signature, &[Candidate<'a>]),
        (template, inputs): (&FunctionType, &CallbackInputs<'_>),
        (result_shapes, result_requirements, require_receiver_proof): (
            &[&Type],
            &[ResultRequirement],
            bool,
        ),
        (explicit, given): (Option<&OperatorReference<'a>>, &mut [Given]),
    ) -> (
        Vec<Chosen<'a>>,
        bool,
        Option<super::requirement_solver::Unjudged>,
    ) {
        let reflected = template.named_pack.is_some();
        let request = explicit.map_or(template, |operator| &operator.signature);
        if reflected && explicit.is_some() {
            apply_callback_inputs(public, request, given);
        }
        let mut requested_values = Vec::new();
        if let Some(explicit) = explicit {
            let declared =
                &self.env.program.modules[operator.module].declarations[operator.declaration];
            // GEN-10: a value's type can spread a pack the reference settles.
            let (arguments, packs) = self.public_packs(public, explicit.generics.clone());
            let packs = PackTypes::new(&public.generics, &packs);
            let map: Vec<_> = public
                .generics
                .iter()
                .map(|parameter| parameter.at)
                .zip(&arguments)
                .collect();
            let slots = public.written_generics();
            for (index, (parameter, argument)) in
                public.generics.iter().zip(&explicit.generics).enumerate()
            {
                let Argument::Constant(value) = argument else {
                    continue;
                };
                // FN-17d.5, GEN-13a.4: a reference supplies a plain
                // parameter's value and type just as a direct call does.
                let ty = match &parameter.kind {
                    GenericKind::Value(ty) => packs.project(ty, &map).unwrap_or(Type::Unknown),
                    GenericKind::Plain => {
                        crate::constant::given_type(self.env.program, &value.value)
                            .unwrap_or(Type::Unknown)
                    }
                    _ => continue,
                };
                let written = slots.iter().position(|&slot| slot == index);
                let written = written.and_then(|at| explicit.sources.get(at).copied().flatten());
                let source = if let Some(node) = written {
                    CallbackOptionSource::Written(node.retain())
                } else if explicit.defaulted.contains(&index)
                    && let Some(node) = generic_default(self.env.program, declared, parameter)
                {
                    CallbackOptionSource::Default {
                        node,
                        generics: &public.generics,
                        arguments: &explicit.generics,
                    }
                } else {
                    CallbackOptionSource::Resolved
                };
                requested_values.push(CallbackOption {
                    name: &parameter.name,
                    value,
                    ty,
                    source,
                });
            }
        }
        // What the reference settles, for the operator's own requirement
        // (GEN-3).
        let said_public = explicit.map(OperatorReference::known_arguments);
        // FN-17c, condition 2: a result nothing has resolved, and that
        // admits none, asks for none of a candidate.
        let place = inputs.requested_result(node, request, result_shapes);
        let open_result = open_result(template, place);
        let place = place.filter(|_| !open_result);
        let wanted = Wanted {
            named_spread: None,
            said: said_public.as_deref(),
            place,
            among: explicit.and_then(|operator| operator.among.clone()),
            explicit_result: explicit.is_some(),
            lifted: None,
            callback: (explicit.is_some() || reflected).then_some(CallbackRequest {
                open_result,
                values: &requested_values,
                reflected: reflected.then_some(inputs.excluded),
                result_shapes,
                result_requirements,
                require_receiver_proof,
                supplied: inputs.supplied.unwrap_or_default(),
                law_inputs: inputs.law_inputs,
            }),
        };
        self.with_callback_role(template, |typer, role| {
            let at = node.at();
            let cycles_before = typer.solver.cycles();
            let (((selected, untold), excluded), unjudged) =
                typer.with_call_requirements(operator, given, &wanted, at, |typer, frame| {
                    typer.admitted_for_callback(operator, candidates, given, &wanted, role, frame)
                });
            // FN-17 diagnoses a failed template separately. Preserve the
            // completed GEN-5 decision, including zero matches and ties.
            if !untold && typer.solver.cycles() == cycles_before {
                let token = node
                    .name()
                    .map_or(at, |name| Location::new(typer.env.file, name.span));
                // FN-17 checks the receiver's template. On rejection its
                // result can differ from the destination written under GEN-8.
                let destination = explicit.and_then(|reference| reference.written_result.as_ref());
                let report = Wanted {
                    place: destination.or(wanted.place),
                    explicit_result: destination.is_some(),
                    ..wanted
                };
                typer.report_decision(
                    (token, Some(role)),
                    operator,
                    &report,
                    given,
                    &selected,
                    excluded,
                );
            }
            // A cycle found under the callback's test leaves it untold,
            // as any call it rejects is (GEN-16).
            (
                selected,
                untold || typer.solver.cycles() > cycles_before,
                unjudged.filter(|why| {
                    why.member_report.is_some() || why.unvalued == Some(Unvalued::FailedOption)
                }),
            )
        })
    }

    /// Use the receiving template's phase for both a trial and its final reading.
    pub(super) fn with_callback_role<T>(
        &mut self,
        template: &FunctionType,
        read: impl FnOnce(&mut Self, Role) -> T,
    ) -> T {
        let role = if template.value {
            Role::Value
        } else {
            Role::Temporal
        };
        self.with_position(Modes::GRAPH, !template.value, |typer| {
            typer.with_position(Modes::VALUE_CODE, false, |typer| read(typer, role))
        })
    }

    /// Resolve the public signature of an explicit operator reference
    /// from its written arguments and its receiving template (FN-17).
    fn operator_reference(
        &mut self,
        (node, name): (&SourceUse, &TokenSite),
        (operator, bindings): (OperatorRef, &ReferenceBindings<'a>),
        (template, given): (&FunctionType, &[Given]),
    ) -> Option<OperatorReference<'a>> {
        let module = &self.env.program.modules[operator.module];
        let Detail::Callable(public) = &module.details[operator.declaration] else {
            return None;
        };
        let token = Location::new(self.env.file, name.span);
        let explicit = &bindings.explicit;
        if !plain_inputs(public, template) {
            self.report_fixed_destination(token, (operator, public), explicit);
            self.marked_function(node, public);
            return None;
        }
        let ordinary = public
            .parameters
            .iter()
            .filter(|input| !input.configuration);
        // FN-17c, condition 2: a result that admits none takes a function
        // that gives none.
        if !takes_input_count(template, ordinary.count())
            || public.result.is_some() != template.result.is_some()
                && !(public.result.is_none() && template.result_admits_none)
        {
            self.report_fixed_destination(token, (operator, public), explicit);
            let signature = function_type(public, template.value);
            self.template_mismatch(node.at(), template, &signature);
            return None;
        }
        let ReferenceArguments {
            mut generics,
            defaulted,
            type_packs,
        } = self.reference_arguments(
            (node, name),
            (&module.declarations[operator.declaration], public),
            bindings,
            (template, Some(given), &[]),
        )?;
        // GEN-8b: the slot of a pack that no value pack takes keeps its
        // types as a tuple, as a call's does (`said_generics`).
        for pack in &type_packs {
            if !public
                .parameters
                .iter()
                .any(|parameter| type_pack(parameter, &public.generics) == Some(pack.parameter))
            {
                generics[pack.parameter] = Argument::Type(Type::Tuple(pack.types.clone()));
            }
        }
        if generics
            .iter()
            .zip(&public.generics)
            .any(|(argument, generic)| {
                matches!(argument, Argument::Type(ty) if !whole(ty))
                    && !reference_result_decides(public, generic, template)
            })
        {
            self.unresolved_reference(node, name, None);
            return None;
        }
        let own: Vec<_> = public.generics.iter().map(|generic| generic.at).collect();
        let map = scalar_arguments(&public.generics, &generics);
        let taken = self.specialized_signature(node.at(), public, (&generics, &type_packs))?;
        let signature = function_type(&taken, template.value);
        // FN-17a: the candidate says whether it is lifted, and is checked
        // against the template once it is selected.
        let candidate = FunctionType {
            value: true,
            ..signature.clone()
        };
        // GEN-7d, FN-17: test an explicit specialization under each
        // type the enclosing declaration still admits.
        if !self.fits_template(template, &candidate) {
            let result = signature.result.as_ref();
            self.report_destination(token, (operator, public), explicit, (&map, result));
            self.template_mismatch(node.at(), template, &signature);
            return None;
        }
        let mut origins = super::reports::ResultOrigins::default();
        let Ok(among) = self.result_intersection(
            operator,
            public,
            &map,
            &own,
            self.results.reports().map(|_| &mut origins),
        ) else {
            self.results
                .diagnostics
                .emit(crate::key_types::storage_limit(node.at()));
            return None;
        };
        let written_result = self.results.reports().and_then(|_| {
            origins
                .written(
                    public,
                    &explicit.fixed,
                    signature.result.as_ref(),
                    among.as_deref(),
                )
                .cloned()
        });
        Some(OperatorReference {
            written_result,
            sources: bindings.explicit.sources.clone(),
            signature,
            generics,
            defaulted,
            among,
        })
    }

    /// GEN-8, FN-17: [`Self::report_destination`] of a reference rejected
    /// before its template resolves the generic arguments it leaves out:
    /// what it writes alone says the destination.
    fn report_fixed_destination(
        &self,
        at: Location,
        (operator, public): (OperatorRef, &Signature),
        explicit: &ExplicitGenerics<'_>,
    ) {
        if self.results.reports().is_none() {
            return;
        }
        let map: Vec<_> = (public.generics.iter().zip(&explicit.fixed))
            .filter_map(|(generic, argument)| Some((generic.at, argument.as_ref()?)))
            .collect();
        // GEN-10: a pack is a sequence, and is put in place apart.
        let packs = PackTypes::new(&public.generics, explicit.pack.as_slice());
        let result = public.result.as_ref().and_then(|result| {
            let placed = packs.project(&substitute_within(result, &map), &map).ok()?;
            Some(self.env.program.normalize_keys(placed))
        });
        self.report_destination(at, (operator, public), explicit, (&map, result.as_ref()));
    }

    /// GEN-8, FN-17: the report of the reference at `at`, whose receiver
    /// rejects its public type, keeps the destination that it writes, and
    /// not the one its receiver asks for. `result` is the public result with
    /// the arguments of `map` in place, and `explicit` what the reference
    /// writes, its positional pack included.
    fn report_destination(
        &self,
        at: Location,
        (operator, public): (OperatorRef, &Signature),
        explicit: &ExplicitGenerics<'_>,
        (map, result): (&[(Location, &Argument)], Option<&Type>),
    ) {
        if self.results.reports().is_none() {
            return;
        }
        let own: Vec<_> = public.generics.iter().map(|generic| generic.at).collect();
        let mut fixed = explicit.fixed.clone();
        if let Some(pack) = &explicit.pack {
            fixed[pack.parameter] = Some(Argument::Type(Type::Tuple(pack.types.clone())));
        }
        let mut origins = super::reports::ResultOrigins::default();
        if let Ok(among) = self.result_intersection(operator, public, map, &own, Some(&mut origins))
            && let Some(written) = origins.written(public, &fixed, result, among.as_deref())
        {
            self.report_written_request(at, written);
        }
    }

    /// Resolve the generic arguments shared by function and operator
    /// references, with any written arguments taking precedence (FN-17).
    fn reference_arguments(
        &mut self,
        (node, name): (&SourceUse, &TokenSite),
        (declared, signature): (&Declaration, &Signature),
        bindings: &ReferenceBindings<'a>,
        (template, given, anonymous_entries): (&FunctionType, Option<&[Given]>, &[&SourceUse]),
    ) -> Option<ReferenceArguments> {
        let mut found = bindings.explicit.fixed.clone();
        let value = declared.kind.role() == Some(Role::Value);
        let read = lifted_template(self.env.program, template, value);
        let supplied = given.unwrap_or_default();
        infer_from_template(
            self.env.program,
            signature,
            &read,
            supplied,
            &mut found,
            |_| None,
        );
        let anonymous_slots: Vec<_> = given
            .unwrap_or_default()
            .iter()
            .filter_map(|argument| {
                let source = anonymous_entries
                    .iter()
                    .find(|source| source.at() == argument.value.at)?;
                Some((*source, argument.key.input_parameter(signature)?))
            })
            .collect();
        if !anonymous_slots.is_empty() {
            // GEN-3, FN-17c: a later lambda's result can provide an earlier
            // lambda's input type. Repeat while a new generic is bound.
            loop {
                let unresolved = found.iter().filter(|value| value.is_none()).count();
                for &(source, slot) in &anonymous_slots {
                    self.infer_pack_function_result(source, signature, slot, &mut found);
                }
                let remaining = found.iter().filter(|value| value.is_none()).count();
                if remaining == 0 || remaining == unresolved {
                    break;
                }
            }
        }
        let mut type_packs = self.reference_packs(
            node.at(),
            &signature.generics,
            &mut found,
            bindings.explicit.pack.as_ref(),
        )?;
        if template.named_pack.is_some() {
            // FN-8, GEN-8: the callback's own supplied entries determine
            // its type packs. A named pack with none supplied is empty.
            for parameter in &signature.parameters {
                let Some(index) = type_pack(parameter, &signature.generics) else {
                    continue;
                };
                if type_packs.iter().any(|pack| pack.parameter == index) {
                    continue;
                }
                let pack = match (parameter.pack, given) {
                    (Some(Pack::Positional), Some(given)) => {
                        let types = given
                            .iter()
                            .filter(|argument| {
                                matches!(argument.key, Key::Position(_))
                                    && argument.key.public_parameter(signature).is_none()
                            })
                            .map(|argument| argument.ty().clone())
                            .collect();
                        TypePackArgument::positional(index, types)
                    }
                    (Some(Pack::Named), given) => {
                        let entries = given
                            .unwrap_or_default()
                            .iter()
                            .filter_map(|argument| {
                                let name = argument.key.name()?;
                                argument.key.public_parameter(signature).is_none().then(|| {
                                    (
                                        crate::hir::PackKey::Name(name.to_string()),
                                        argument.ty().clone(),
                                    )
                                })
                            })
                            .collect();
                        TypePackArgument::keyed(index, entries)
                    }
                    _ => continue,
                };
                type_packs.push(pack);
            }
        }
        // GEN-13: fit dependent public options once their type arguments
        // are resolved. An option the read pass already rejected needs
        // no further diagnostic (ERR-9).
        let public_options = self.dependent_written_values(
            bindings.specified,
            signature,
            &bindings.explicit.sources,
        );
        let reported = self.results.diagnostics.len();
        self.generic_values(
            &name.text,
            signature,
            &public_options,
            &type_packs,
            &mut found,
        );
        if self.results.diagnostics.len() != reported {
            return None;
        }
        type_packs.sort_by_key(|pack| pack.parameter);
        for pack in &type_packs {
            // The sequence is separate from the generic slot (GEN-8).
            found[pack.parameter] = Some(Argument::Type(Type::Unknown));
        }
        // GEN-2d: replay has the final inputs and captured packs.
        // No equation is waiting for a later graph argument here.
        let (_, defaulted) = self.callback_defaults(
            (
                node.at(),
                !node.is_name() || declared.kind == crate::DeclarationKind::Operator,
            ),
            declared,
            &signature.generics,
            &[],
            &type_packs,
            &mut found,
        )?;
        if declared.kind == crate::program::DeclarationKind::Operator {
            for (generic, value) in signature.generics.iter().zip(&mut found) {
                if value.is_none() && reference_result_decides(signature, generic, template) {
                    *value = Some(Argument::Type(Type::Unknown));
                }
            }
        }
        if let Some(index) = found.iter().position(Option::is_none) {
            self.unresolved_reference(node, name, Some(&signature.generics[index].name));
            return None;
        }
        let generics = found.into_iter().collect::<Option<Vec<_>>>()?;
        Some(ReferenceArguments {
            generics,
            type_packs,
            defaulted,
        })
    }

    /// FN-17c and FN-17e: the body of a dependent lambda can settle the
    /// given function's result after its other inputs have supplied types.
    /// The matched pack entry owns the committed body check.
    fn infer_pack_function_result(
        &mut self,
        node: &SourceUse,
        signature: &Signature,
        slot: usize,
        found: &mut [Option<Argument>],
    ) {
        let pattern = &signature.parameters[slot].ty;
        let Type::Function(written) = pattern else {
            return;
        };
        let unresolved: Vec<_> = signature
            .generics
            .iter()
            .zip(found.iter())
            .filter(|(_, value)| value.is_none())
            .map(|(generic, _)| generic.at)
            .collect();
        if !written
            .result
            .as_ref()
            .is_some_and(|result| mentions(result, &unresolved))
        {
            return;
        }
        let map: Vec<_> = signature
            .generics
            .iter()
            .zip(found.iter())
            .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
            .collect();
        let Type::Function(mut template) = substitute_within(pattern, &map) else {
            return;
        };
        if !template
            .ordinary_parameters()
            .all(|input| whole(input.ty()) && !mentions(input.ty(), &unresolved))
        {
            return;
        }
        template.result = Some(Type::Unknown);
        template.result_admits_none = true;
        let mark = self.mark();
        let value = self.function_argument(node, &template);
        if self.take_back(mark, false) {
            infer(pattern, &value.ty, &signature.generics, found);
        } else if let Some(Type::Parameter { at, .. }) = &written.result
            && let Some(index) = signature
                .generics
                .iter()
                .position(|generic| generic.at == *at)
            && found[index].is_none()
        {
            // ERR-9: let the final read report the lambda's own error.
            found[index] = Some(Argument::Type(Type::Unknown));
        }
    }

    /// FN-17 and FN-21: a parameter written by a function type is plain and
    /// does not admit `var`, `const`, or `ref` arguments.
    fn marked_function(&mut self, node: &SourceUse, signature: &Signature) {
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::TYPE_MISMATCH,
            node.at(),
            format!("a fixed input of the function type takes a plain parameter, but `{signature}` has a marked parameter or pack there"),
            "FN-17",
        ));
    }

    /// FN-17: call the statically known function through its template.
    pub(super) fn call_function_parameter(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        index: usize,
        template: &FunctionType,
    ) -> (ExprKind, Type) {
        let at = Location::new(self.env.file, name.span);
        if !self.modes.graph() && !template.value {
            self.results.diagnostics.emit(error(
                Category::FunctionKind,
                codes::CALL_ROLE,
                at,
                format!(
                    "the function parameter `{}` composes a graph",
                    name.text.as_ref()
                ),
                "FN-17",
            ));
            return self.unread_call(list);
        }
        if let Some(call) = self.defer_pack_call(list, template.result.as_ref(), None) {
            return call;
        }
        if spread_operands(list).next().is_some()
            && let Some((_, target)) = self
                .env
                .inputs
                .pack_functions
                .iter()
                .find(|(slot, _)| *slot == index)
        {
            return self.call_forwarded_parameter(name, list, target.clone(), template);
        }
        let slots: Vec<_> = template
            .parameters
            .iter()
            .map(|input| Slot {
                configuration: false,
                constant: false,
                name: input.name().unwrap_or(""),
                ty: input.ty().clone(),
                required: !matches!(input.ty(), Type::Nullable(_)),
                pack: None,
                pack_bounds: (0, None),
                written_out: None,
                type_pack: None,
                listed: template.value,
                omits_null: !template.value && marks_omission(self.env.program, input.ty()),
                any_size: takes_any_size(input.ty()),
            })
            .collect();
        let arguments = self.bind(name, list, &slots, Takes::Parameters);
        (
            ExprKind::Call {
                callee: Callee::Parameter {
                    parameter: index,
                    temporal: !template.value,
                },
                arguments,
                form: Form::Named,
                text: None,
                braced: Vec::new(),
                lifted: false,
            },
            template.result.clone().unwrap_or(Type::Unknown),
        )
    }

    /// A spread can give slots reflected from the selected callback (FN-19).
    /// Fixed slots take their names from the template (FN-17).
    fn call_forwarded_parameter(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        target: Callee,
        template: &FunctionType,
    ) -> (ExprKind, Type) {
        let names = |text: &str| {
            template
                .parameters
                .iter()
                .any(|input| input.name() == Some(text))
        };
        let unknown = |text: &str, at| {
            error(
                Category::Name,
                codes::ARGUMENT_UNKNOWN,
                at,
                format!(
                    "`{}` has no named parameter `{text}` in its function type",
                    name.text.as_ref()
                ),
                "FN-17",
            )
        };
        let before = self.results.diagnostics.len();
        for (_, given, _) in self.call_entries(list) {
            if let Some(given) = given
                && !names(given.text.as_ref())
            {
                let at = Location::new(self.env.file, given.span);
                let site = (list.owner, list.used);
                let near = among_call(&name.text, None, site, Section::Arguments);
                let report = unknown(given.text.as_ref(), at);
                self.results
                    .diagnostics
                    .emit(report.seeking(&given.text, near));
            }
        }
        if self.results.diagnostics.len() != before {
            // The entries are not read: the call has its report (ERR-9).
            if let Some(names) = self.forwarded_names(list) {
                self.note_forwarded(before, list, names);
            }
            return (ExprKind::Unread, Type::Unknown);
        }
        if template.named_pack.is_none() {
            let entries = self.forwarded_arguments(list).into_iter();
            let keys: Vec<(String, Location)> = entries
                .filter_map(|given| match given.key {
                    crate::hir::PackKey::Name(key) => Some((key, given.value.at)),
                    crate::hir::PackKey::Position(_) => None,
                })
                .collect();
            if let Some((key, at)) = keys.iter().find(|(key, _)| !names(key)) {
                let from = self.results.diagnostics.len();
                let site = (list.owner, list.used);
                let near = among_call(&name.text, None, site, Section::Arguments);
                let report = unknown(key, *at).seeking(key, near);
                self.results.diagnostics.emit(report);
                let names = keys.into_iter().map(|(key, _)| key).collect();
                self.note_forwarded(from, list, names);
                return (ExprKind::Unread, Type::Unknown);
            }
        }
        let program = self.env.program;
        let (signature, value) = if let Some((module, declaration)) = target.declaration() {
            let owner = &program.modules[module];
            let Detail::Callable(declared) = &owner.details[declaration] else {
                return self.unread_call(list);
            };
            let mut signature = declared.clone();
            if let Callee::Candidate { operator, .. } = &target
                && let Detail::Callable(public) = &program.modules[operator.0].details[operator.1]
            {
                for (source, index) in public
                    .parameters
                    .iter()
                    .zip(public.candidate_parameters(declared))
                {
                    if let Some(index) = index {
                        signature.parameters[index].name.clone_from(&source.name);
                        signature.parameters[index].has_default |= source.has_default;
                    }
                }
            }
            (
                signature,
                owner.declarations[declaration].kind.role() == Some(Role::Value),
            )
        } else if let Callee::Anonymous(function) = &target {
            let signature = Signature {
                generics: Vec::new(),
                parameters: function
                    .template
                    .parameters
                    .iter()
                    .enumerate()
                    .map(|(index, input)| {
                        let local = &function.body.locals[index];
                        Parameter {
                            name: local.name.clone(),
                            at: local.at,
                            ty: input.ty().clone(),
                            configuration: false,
                            constant: false,
                            var: false,
                            reference: false,
                            pack: None,
                            pack_bounds: (0, None),
                            has_default: false,
                        }
                    })
                    .collect(),
                result: function.template.result.clone(),
                reference: function.template.reference,
            };
            (signature, function.template.value)
        } else {
            return self.unread_call(list);
        };
        let map: Vec<_> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .zip(target.generics())
            .collect();
        let packs = PackTypes::new(&signature.generics, target.type_packs());
        let project = |ty: &Type| packs.project(ty, &map).unwrap_or(Type::Unknown);
        let mut fixed = template.parameters.iter();
        let slots: Vec<_> = signature
            .parameters
            .iter()
            .map(|parameter| {
                let type_pack = type_pack(parameter, &signature.generics);
                let written = type_pack.and_then(|index| {
                    target
                        .type_packs()
                        .iter()
                        .find(|pack| pack.parameter == index)
                });
                let bounds = super::calls::call_pack_bounds(
                    parameter,
                    &signature.generics,
                    written,
                    &self.env.signature.generics,
                    self.env.program,
                );
                let name = if !parameter.configuration
                    && let Some(input) = fixed.next()
                {
                    input.name().unwrap_or("")
                } else {
                    &parameter.name
                };
                // TYPE-10, GEN-2b: the function type decides each input's
                // type before the call's arguments are read.
                let ty = project(&parameter.ty);
                Slot {
                    configuration: parameter.configuration,
                    constant: parameter.constant,
                    name,
                    any_size: takes_any_size(&ty),
                    ty,
                    required: parameter.var
                        || !parameter.has_default && !matches!(parameter.ty, Type::Nullable(_)),
                    pack: parameter.pack,
                    pack_bounds: bounds.0,
                    written_out: bounds.1,
                    type_pack,
                    listed: value,
                    omits_null: null_is_omission(self.env.program, parameter),
                }
            })
            .collect();
        let assigned = self.assign(name, list, &slots, Takes::Parameters, &[]);
        let mut checked =
            target
                .declaration()
                .map_or_else(Default::default, |(module, declaration)| {
                    super::arguments::CheckedArguments::new(self.env.program, module, declaration)
                });
        let arguments = assigned
            .into_iter()
            .map(|argument| {
                let slot = argument.slot.map(|index| {
                    let slot = &slots[index];
                    let packed = argument.pack.as_ref().and_then(|(position, key)| {
                        let index = slot.type_pack?;
                        let pack = target
                            .type_packs()
                            .iter()
                            .find(|pack| pack.parameter == index)?;
                        let index = pack
                            .keys
                            .iter()
                            .position(|given| given == key)
                            .unwrap_or(*position);
                        pack.types.get(index)
                    });
                    let ty = packed.unwrap_or(&slot.ty);
                    Slot {
                        any_size: takes_any_size(ty),
                        ty: ty.clone(),
                        ..*slot
                    }
                });
                let mut value = match argument.forwarded {
                    Some((_, value)) => {
                        let value = if let Some(slot) = &slot {
                            self.fit_forwarded(value, slot, false, Takes::Parameters)
                        } else {
                            value
                        };
                        crate::hir::Argument {
                            parameter: argument.slot,
                            pack: None,
                            value,
                        }
                    }
                    None => self.argument(
                        argument.slot,
                        &argument.value,
                        slot.as_ref().map(|slot| (slot, false)),
                        Takes::Parameters,
                    ),
                };
                value.pack = argument.pack.map(|(_, key)| key);
                checked.push(Some(&argument.value));
                value
            })
            .collect();
        // FN-17, FN-19: the selected signature supplies the reflected slots.
        // The surrounding expression sees the same result as a fixed call.
        let result = template.result.clone().unwrap_or(Type::Unknown);
        // FN-19, GEN-39g.2: the resolved target replaces the parameter here,
        // so placement will not see a Callee::Parameter at this call.
        self.results.record_forwarded_call(list.at());
        let mut kind = ExprKind::Call {
            callee: target,
            arguments,
            form: Form::Named,
            text: None,
            braced: Vec::new(),
            lifted: false,
        };
        self.finished_call(&mut kind, false, checked);
        // MESH-9, FN-19: these captures have no written argument sites.
        // Put them in argument slots before pack expansion remaps locals.
        if let ExprKind::Call {
            callee, arguments, ..
        } = &mut kind
        {
            arguments.extend(callee.take_service_options(&signature));
        }
        (kind, result)
    }

    /// A static function can be invoked or passed onward (FN-17).
    /// When an entry's calls are deferred, their operand reader will
    /// finish checking a name with either role.
    pub(super) fn reject_function_value(
        &mut self,
        local: LocalId,
        at: Location,
        deferred: Option<&SourceUse>,
    ) -> bool {
        if !matches!(self.flow.locals()[local].ty, Type::Function(_))
            || deferred.is_some_and(|node| self.is_call_operand(node))
        {
            return false;
        }
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::FUNCTION_VALUE,
            at,
            "a function parameter can be invoked or passed to another function parameter"
                .to_string(),
            "FN-17",
        ));
        true
    }
}

/// Each of `arguments` that stands for one type or value, by the parameter
/// it is given to. A pack is a sequence, and is placed apart (GEN-10).
fn scalar_arguments<'g>(
    generics: &[GenericParameter],
    arguments: &'g [Argument],
) -> Vec<(Location, &'g Argument)> {
    generics
        .iter()
        .zip(arguments)
        .filter(|(generic, _)| !matches!(generic.kind, GenericKind::Pack { .. }))
        .map(|(generic, argument)| (generic.at, argument))
        .collect()
}

/// The public operator signature and its resolved generic arguments (FN-17).
struct OperatorReference<'a> {
    written_result: Option<Type>,
    sources: Vec<Option<super::Written<'a>>>,
    signature: FunctionType,
    generics: Vec<Argument>,
    defaulted: Vec<usize>,
    among: Option<Vec<Type>>,
}

impl OperatorReference<'_> {
    /// GEN-2: keep bindings fixed by the reference and infer the rest.
    fn known_arguments(&self) -> Vec<Option<Argument>> {
        self.generics
            .iter()
            .map(|argument| {
                (!matches!(argument, Argument::Type(ty) if !whole(ty))).then(|| argument.clone())
            })
            .collect()
    }
}

/// Generic arguments from a function reference before candidate selection (FN-17).
struct ReferenceArguments {
    generics: Vec<Argument>,
    type_packs: Vec<TypePackArgument>,
    defaulted: Vec<usize>,
}

/// What the receiving `template` and the operands `given` say of the generic
/// arguments of a function given by reference (FN-17d).
fn infer_from_template(
    program: &Program,
    signature: &Signature,
    template: &FunctionType,
    given: &[Given],
    found: &mut [Option<Argument>],
    held_operand: impl Fn(&Given) -> Option<Type>,
) {
    // GEN-3, GEN-10: a later input can settle a pack that an earlier
    // tuple could not split, so the equations are read to a fixed
    // point. A split nothing decides stays open.
    let fixed = already_found(&signature.generics, found);
    let mut equations = reference_equations(signature, template);
    // FN-17a: a lifted value candidate reads the held type of a reflected
    // connection. An operand without type evidence stays open.
    let held: Vec<_> = given
        .iter()
        .map(|operand| {
            operand
                .type_evidence
                .then(|| held_operand(operand))
                .flatten()
        })
        .collect();
    equations.extend(given.iter().zip(&held).filter_map(|(given, held)| {
        let index = given.key.input_parameter(signature)?;
        let actual = held.as_ref().unwrap_or_else(|| given.inference_type());
        Some((&signature.parameters[index].ty, actual))
    }));
    // GEN-2b, item 4: a result known in part leaves a pack to an input
    // that is whole, also one that a later input makes it possible to
    // split. What no equation gives whole keeps its width below.
    revisit_tuple_inputs(&equations, &signature.generics, found, infer_whole_packs);
    infer_equations(&equations, &signature.generics, found);
    // GEN-2b.8: a key gives the parts that a plain input left open.
    for (pattern, actual) in &equations {
        infer_key_parts(program, pattern, actual, &signature.generics, &fixed, found);
    }
}

/// FN-17c, condition 2: whether `place`, what is asked of the function's
/// result, is a type parameter nothing has resolved and that admits none.
fn open_result(template: &FunctionType, place: Option<&Type>) -> bool {
    template.result_admits_none && matches!(place, Some(Type::Unknown | Type::Hole))
}

/// Bindings supplied by the receiving function template before pack evidence.
struct ReferenceShape<'t> {
    equations: Vec<(&'t Type, &'t Type)>,
    found: Vec<Option<Argument>>,
    unresolved: Vec<Location>,
}

impl<'t> ReferenceShape<'t> {
    fn new(signature: &'t Signature, template: &'t FunctionType) -> Self {
        Self::with_bindings(signature, template, vec![None; signature.generics.len()])
    }

    fn with_bindings(
        signature: &'t Signature,
        template: &'t FunctionType,
        mut found: Vec<Option<Argument>>,
    ) -> Self {
        let equations = reference_equations(signature, template);
        infer_equations(&equations, &signature.generics, &mut found);
        let unresolved = signature
            .generics
            .iter()
            .zip(&found)
            .filter_map(|(generic, value)| value.is_none().then_some(generic.at))
            .collect();
        Self {
            equations,
            found,
            unresolved,
        }
    }

    /// A type of `signature` that `found` resolves completely: none of
    /// `signature`'s own generics stays open in it (GEN-34.5).
    fn known(&self, signature: &Signature, ty: &Type) -> Option<Type> {
        let map: Vec<_> = signature
            .generics
            .iter()
            .zip(&self.found)
            .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
            .collect();
        let resolved = substitute_within(ty, &map);
        (!mentions(&resolved, &self.unresolved) && whole(&resolved)).then_some(resolved)
    }

    /// Trial substitution preserves whatever is already known. A tuple
    /// pack can take the sequence this type gives it, as in the final
    /// reference inference. Keep this trial separate from that inference.
    fn fits<'i, 'r>(
        &self,
        typer: &Typer<'_>,
        signature: &Signature,
        mut arguments: impl Iterator<Item = (&'i Type, &'i Type)> + Clone,
        result_shapes: impl Iterator<Item = &'r Type>,
    ) -> bool
    where
        't: 'i,
    {
        let mut result_shapes = result_shapes.peekable();
        let mut found = self.found.clone();
        // GEN-3: an argument can settle what the template left open.
        let equations: Vec<_> = arguments
            .clone()
            .chain(self.equations.iter().copied())
            .collect();
        infer_equations(&equations, &signature.generics, &mut found);
        let packs = tuple_pack_bindings(
            &signature.generics,
            &mut found,
            &typer.env.signature.generics,
        );
        let packs = PackTypes::new(&signature.generics, &packs);
        let map: Vec<_> = signature
            .generics
            .iter()
            .zip(&found)
            .filter_map(|(generic, value)| value.as_ref().map(|value| (generic.at, value)))
            .collect();
        let compatible = |expected: &Type, actual: &Type| {
            same_type(expected, actual) != Some(false) || typer.admits(expected, actual)
        };
        arguments.all(|(input, actual)| {
            packs
                .project(input, &map)
                .is_ok_and(|expected| compatible(&expected, actual))
        }) && signature.result.as_ref().is_none_or(|result| {
            result_shapes.peek().is_none()
                || packs
                    .project(result, &map)
                    .is_ok_and(|result| result_shapes.all(|shape| compatible(shape, &result)))
        })
    }
}

/// What the complete reading must fit after its arguments are reflected.
#[derive(Clone, Copy)]
enum ReflectedTarget<'a, 's> {
    Declared(Option<&'s ReferenceShape<'s>>),
    Operator {
        operator: OperatorRef,
        candidates: &'s [Candidate<'a>],
        written: Option<(
            &'s TokenSite,
            &'s ReferenceBindings<'a>,
            &'s ReferenceShape<'s>,
        )>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReflectedTrial {
    Proven,
    Compatible,
    TypesOnly,
}

/// The argument and result evidence from one complete reflected reading.
#[derive(Default)]
struct ReflectedArguments {
    given: Vec<Given>,
    projected: bool,
    result: ReflectedResultEvidence,
    // Different results can share these operands. Final selection must use
    // the same requirement check that admitted the reading (GEN-7, FN-17).
    require_receiver_proof: bool,
    /// True where an argument waited on GEN-34.5 and its parameter in `public`
    /// remained unresolved by the callback's template and non-waiting inputs.
    has_unresolved_waiting: bool,
}

fn reflected_arguments<'a>(
    typer: &mut Typer<'a>,
    public: &Signature,
    template: &FunctionType,
    node: &SourceUse,
    inputs: &CallbackInputs<'_>,
    target: ReflectedTarget<'a, '_>,
) -> Result<ReflectedArguments, ()> {
    let (declared_shape, written_shape) = match target {
        ReflectedTarget::Declared(shape) => (shape, None),
        ReflectedTarget::Operator { written, .. } => (None, written.map(|(_, _, shape)| shape)),
    };
    let evidence = inputs
        .evidence
        .filter(|_| node.bare_function() || written_shape.is_some());
    let bare_shape = (node.bare_function()
        && matches!(target, ReflectedTarget::Operator { .. })
        && evidence.is_some())
    .then(|| ReferenceShape::new(public, template));
    let shape = declared_shape.or(written_shape).or(bare_shape.as_ref());
    let include_requirements = written_shape.is_some();
    let fixed = public.positional_parameters().count();
    let mut remaining = public
        .positional_parameters()
        .map(|(_, parameter)| parameter)
        .enumerate()
        .filter(|(_, parameter)| !inputs.excluded.contains(&parameter.name.as_str()));
    let mut pack_position = fixed;
    let supplied: Vec<_> = inputs
        .supplied
        .unwrap_or_default()
        .iter()
        .map(|(name, value)| {
            let key = if let Some(name) = name {
                Key::Name((*name).to_string())
            } else if let Some((position, _)) = remaining.next() {
                Key::Position(position)
            } else {
                let position = pack_position;
                pack_position += 1;
                Key::Position(position)
            };
            (key, *value)
        })
        .collect();
    let parameters: Vec<_> = supplied
        .iter()
        .map(|(key, _)| {
            key.input_parameter(public)
                .map(|slot| &public.parameters[slot].ty)
        })
        .collect();
    let result_shapes: Vec<_> = inputs
        .known_result_shapes(template, node.bare_function() || written_shape.is_some())
        .collect();
    let details: Vec<_> = supplied
        .iter()
        .zip(&parameters)
        .map(|((key, value), parameter)| {
            let slot = key.public_parameter(public);
            let input_key = InputKey {
                name: key
                    .name()
                    .or_else(|| slot.map(|slot| public.parameters[slot].name.as_str())),
                position: match key {
                    Key::Position(position) => position.checked_sub(fixed),
                    _ => None,
                },
            };
            let fixed_type = slot.and_then(|slot| {
                let before = public.parameters[..slot]
                    .iter()
                    .filter(|parameter| !parameter.configuration)
                    .count();
                template
                    .ordinary_parameters()
                    .nth(before)
                    .map(FunctionParameter::ty)
                    .filter(|ty| whole(ty))
            });
            // FN-17: an operator already declares a whole input
            // when its public parameter has the actual argument type.
            let fixed_type = fixed_type.or_else(|| {
                let ty = &public.parameters[slot?].ty;
                (declared_shape.is_none() && same_type(ty, &value.ty) == Some(true)).then_some(ty)
            });
            let known_type = fixed_type.cloned().or_else(|| {
                shape
                    .zip(*parameter)
                    .and_then(|(shape, parameter)| shape.known(public, parameter))
            });
            (input_key, fixed_type, known_type)
        })
        .collect();
    let declared_result = shape
        .zip(public.result.as_ref())
        .and_then(|(shape, result)| shape.known(public, result));
    let resolved = if let Some(evidence) = evidence {
        let program = typer.env.program;
        let reached: Vec<_> = details
            .iter()
            .zip(&supplied)
            .map(|((input_key, _, known_type), (_, value))| {
                Some((*input_key, known_type.as_ref(), &value.ty))
            })
            .collect();
        evidence
            .supplied_generics(
                program,
                declared_result.as_ref(),
                &reached,
                true,
                &mut || typer.may_reread(),
            )
            .map_err(|_| ())?
    } else {
        Vec::new()
    };
    let mut choices = Vec::with_capacity(supplied.len());
    for (((_, value), parameter), (input_key, fixed_type, known_type)) in
        supplied.iter().zip(&parameters).zip(&details)
    {
        let unchanged = || vec![MemberReading::unchanged(&value.ty)];
        let Some(evidence) = evidence else {
            choices.push(unchanged());
            continue;
        };
        if declared_shape.is_some() && parameter.is_none() {
            choices.push(unchanged());
            continue;
        }
        // A fixed callback input still determines shared generics
        // of the enclosing call, such as a keyed map's K (GEN-3).
        // GEN-34.5: an alternative that still names more than one unresolved
        // type waits until something else resolves one of them.
        let mut readings = evidence
            .bare_readings(
                *input_key,
                known_type.as_ref(),
                &value.ty,
                &resolved,
                &mut || typer.may_reread(),
            )
            .map_err(|_| ())?;
        if let Some(fixed) = *fixed_type {
            readings.retain(|reading| {
                reading
                    .evidence_type()
                    .is_none_or(|ty| same_type(fixed, ty) != Some(false) || typer.admits(fixed, ty))
            });
        }
        if let Some((shape, parameter)) = shape.zip(*parameter) {
            readings.retain(|reading| {
                reading.evidence_type().is_none_or(|actual| {
                    shape.fits(
                        typer,
                        public,
                        std::iter::once((parameter, actual)),
                        result_shapes.iter().copied(),
                    )
                })
            });
        }
        choices.push(if readings.is_empty() {
            unchanged()
        } else {
            readings
        });
    }
    // Even one reading of the inputs can leave several results of a
    // partially written operator. Check the complete candidate (FN-17).
    let operator_trial = match target {
        ReflectedTarget::Operator {
            operator,
            candidates,
            written,
        } if written.is_some() || choices.iter().any(|choices| choices.len() > 1) => Some((
            operator,
            candidates,
            written.map(|(name, bindings, _)| (name, bindings)),
        )),
        _ => None,
    };
    let at = node.at();
    let mut select = |check| {
        let mut stopped = false;
        let selected = select_readings(&choices, |trial, step| {
            if stopped {
                return false;
            }
            let trial_result = evidence.map_or_else(
                || Ok(ReflectedResultEvidence::default()),
                |evidence| {
                    evidence.trial_result(
                        typer.env.program,
                        trial.iter().flatten().copied(),
                        include_requirements,
                    )
                },
            );
            let Ok(trial_result) = trial_result else {
                return false;
            };
            let shapes: Vec<_> = result_shapes
                .iter()
                .copied()
                .chain(&trial_result.shapes)
                .collect();
            let arguments = parameters
                .iter()
                .zip(trial)
                .filter_map(|(parameter, reading)| {
                    Some(((*parameter)?, (*reading)?.evidence_type()?))
                });
            if arguments.clone().next().is_some()
                && shape.is_some_and(|shape| {
                    !shape.fits(typer, public, arguments, shapes.iter().copied())
                })
            {
                return false;
            }
            let Some((operator, candidates, written)) =
                operator_trial.filter(|_| check != ReflectedTrial::TypesOnly)
            else {
                // EXPR-5: with no candidate to try, a step costs something
                // only once the search goes back.
                stopped = step.again && !typer.may_reread();
                return !stopped;
            };
            // EXPR-5: an operator search whose allowance runs out stops as
            // `ReadingFailure::Limit` instead of falling back to types alone.
            if !typer.may_reread() {
                stopped = true;
                return false;
            }
            if !step.whole_call {
                return true;
            }
            let (mut given, _, has_unresolved_waiting) =
                reflected_operands((public, shape, template), (node, at), &supplied, trial);
            if has_unresolved_waiting {
                return false;
            }
            let mark = typer.mark();
            if let Some((name, bindings)) = written {
                let require_proof =
                    check == ReflectedTrial::Proven && !trial_result.requirements.is_empty();
                let possible = typer
                    .operator_reference((node, name), (operator, bindings), (template, &given))
                    .is_some_and(|reference| {
                        let (matches, unknown, _) = typer.operator_callback_matches(
                            node,
                            (operator, public, candidates),
                            (template, inputs),
                            (&shapes, &trial_result.requirements, require_proof),
                            (Some(&reference), &mut given),
                        );
                        if require_proof {
                            !unknown && !matches.is_empty()
                        } else {
                            unknown || !matches.is_empty()
                        }
                    });
                let clean = typer.take_back(mark, false);
                if (!clean || !possible) && typer.rereads == 0 {
                    stopped = true;
                    return false;
                }
                return clean && possible;
            }
            let place = inputs.requested_result(node, template, &shapes);
            let open_result = open_result(template, place);
            let wanted = Wanted {
                named_spread: None,
                said: None,
                place: place.filter(|_| !open_result),
                among: None,
                explicit_result: false,
                lifted: None,
                callback: Some(CallbackRequest {
                    open_result,
                    values: &[],
                    reflected: Some(inputs.excluded),
                    result_shapes: &shapes,
                    result_requirements: &[],
                    require_receiver_proof: false,
                    supplied: &[],
                    law_inputs: &[],
                }),
            };
            let possible = typer.with_callback_role(template, |typer, role| {
                let (admitted, unknown) = typer
                    .admitted_for_callback(operator, candidates, &given, &wanted, role, None)
                    .0;
                if unknown || !admitted.is_empty() {
                    return true;
                }
                if given.iter().all(|argument| argument.type_evidence) {
                    return false;
                }
                // An original argument can demonstrate that a candidate
                // could fit. A nonbinding reading still contributes no type
                // to the final selection (GEN-3).
                for argument in &mut given {
                    argument.type_evidence = true;
                }
                let (admitted, unknown) = typer
                    .admitted_for_callback(operator, candidates, &given, &wanted, role, None)
                    .0;
                unknown || !admitted.is_empty()
            });
            typer.take_back(mark, false);
            if !possible && typer.rereads == 0 {
                stopped = true;
                return false;
            }
            possible
        });
        if stopped {
            return Err(ReadingFailure::Limit);
        }
        selected.map(|readings| (readings, check == ReflectedTrial::Proven))
    };
    let mut readings = if include_requirements && operator_trial.is_some() {
        select(ReflectedTrial::Proven)
    } else {
        select(ReflectedTrial::Compatible)
    };
    if include_requirements
        && operator_trial.is_some()
        && matches!(readings, Err(ReadingFailure::NoMatch))
    {
        // GEN-7 and GEN-18: a proven requirement wins over one that
        // still needs evidence from an enclosing formal or instance.
        readings = select(ReflectedTrial::Compatible);
    }
    let (readings, require_receiver_proof) = match readings {
        // The ordinary operator reference check reports a failed
        // candidate selection using the best structural reading.
        Err(ReadingFailure::NoMatch) if operator_trial.is_some() => {
            select(ReflectedTrial::TypesOnly)
        }
        result => result,
    }
    .map_err(|failure| {
        // EXPR-5: a search that did not end says nothing of the types.
        if matches!(failure, ReadingFailure::Limit) {
            return;
        }
        let reference = if node.bare_function() {
            "the bare function"
        } else {
            "the function reference"
        };
        typer.results.diagnostics.emit(error(
            Category::Type,
            codes::GENERIC_UNRESOLVED,
            node.at(),
            format!("these arguments do not determine a unique type for {reference}"),
            "GEN-3",
        ));
    })?;
    let result = evidence.map_or_else(
        || Ok(ReflectedResultEvidence::default()),
        |evidence| {
            evidence.trial_result(
                typer.env.program,
                readings.iter().copied(),
                include_requirements,
            )
        },
    )?;
    if let Some(inferred) = inputs.inferred {
        // Keep the written order, including gaps where a reading binds nothing.
        inferred.set(readings.iter().map(|reading| reading.ty.clone()).collect());
    }
    let chosen: Vec<_> = readings.iter().copied().map(Some).collect();
    let (given, projected, has_unresolved_waiting) =
        reflected_operands((public, shape, template), (node, at), &supplied, &chosen);
    Ok(ReflectedArguments {
        given,
        projected,
        result,
        require_receiver_proof,
        has_unresolved_waiting,
    })
}

/// Turn a chosen reading into the synthetic arguments used to check its callback.
/// Also returns whether any argument waited on GEN-34.5 while its parameter in
/// `public` remained unresolved by `shape` and the non-waiting arguments.
fn reflected_operands(
    (public, shape, template): (&Signature, Option<&ReferenceShape<'_>>, &FunctionType),
    (node, at): (&SourceUse, Location),
    supplied: &[(Key, &Expr)],
    readings: &[Option<&MemberReading<'_>>],
) -> (Vec<Given>, bool, bool) {
    let mut projected = false;
    let mut waited_indices = Vec::new();
    let mut given: Vec<_> = supplied
        .iter()
        .zip(readings)
        .enumerate()
        .map(|(index, ((key, value), reading))| {
            let ty = reading.and_then(|reading| reading.ty.as_ref());
            if reading.is_some_and(|reading| reading.waited()) {
                waited_indices.push(index);
            }
            let type_evidence = ty.is_some();
            let ty = ty.unwrap_or(&value.ty);
            projected |= !type_evidence || *ty != value.ty;
            let mut argument = callback_operand(0, node, value.at, ty.clone());
            argument.key = key.clone();
            argument.type_evidence = type_evidence;
            argument
        })
        .collect();
    // Fixed inputs specify their own types even where the enclosing
    // declaration supplies them or the callback has a default (FN-17).
    for (index, input) in template.ordinary_parameters().enumerate() {
        if whole(input.ty())
            && let Some(slot) = Key::Position(index).public_parameter(public)
            && given
                .iter()
                .all(|given| given.key.public_parameter(public) != Some(slot))
        {
            given.push(callback_operand(index, node, at, input.ty().clone()));
        }
    }
    let mut has_unresolved_waiting = false;
    if !waited_indices.is_empty() {
        // GEN-34.5: a waiting argument supplies no type of its own. Only if
        // the callback's signature and the non-waiting arguments already settle
        // its parameter type can that settled type stand for it; otherwise the
        // parameter stays unresolved and must not fall back to the raw argument.
        let mut found = shape.map_or_else(
            || vec![None; public.generics.len()],
            |shape| shape.found.clone(),
        );
        let mut equations: Vec<(&Type, &Type)> = shape
            .map(|shape| shape.equations.clone())
            .unwrap_or_default();
        for argument in &given {
            if argument.type_evidence
                && let Some(slot) = argument.key.input_parameter(public)
            {
                equations.push((&public.parameters[slot].ty, argument.ty()));
            }
        }
        infer_equations(&equations, &public.generics, &mut found);
        let unresolved: Vec<_> = public
            .generics
            .iter()
            .zip(&found)
            .filter_map(|(generic, value)| value.is_none().then_some(generic.at))
            .collect();
        let map: Vec<_> = public
            .generics
            .iter()
            .zip(&found)
            .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
            .collect();
        for index in waited_indices {
            let resolved = given[index]
                .key
                .input_parameter(public)
                .map(|slot| substitute_within(&public.parameters[slot].ty, &map))
                .filter(|ty| !mentions(ty, &unresolved) && whole(ty));
            if let Some(ty) = resolved {
                given[index].value.ty = ty;
                given[index].type_evidence = true;
            } else {
                has_unresolved_waiting = true;
            }
        }
    }
    (given, projected, has_unresolved_waiting)
}

fn callback_operand(position: usize, node: &SourceUse, at: Location, ty: Type) -> Given {
    Given::read(
        position,
        node.clone(),
        Expr {
            kind: ExprKind::Unread,
            ty,
            at,
            category: ValueCategory::Value,
            widened: false,
        },
    )
}

/// FN-17: fixed inputs are plain. GEN-17 reflects the other inputs as
/// they are, including their marks and packs.
fn plain_inputs(signature: &Signature, template: &FunctionType) -> bool {
    let fixed = if template.named_pack.is_some() {
        template.parameters.len()
    } else {
        signature.parameters.len()
    };
    signature
        .parameters
        .iter()
        .filter(|parameter| !parameter.configuration)
        .take(fixed)
        .all(plain_parameter)
}

/// An explicit operator reference can learn a result-only generic from
/// the selected candidate when its receiving result is open (FN-17).
fn reference_result_decides(
    signature: &Signature,
    generic: &GenericParameter,
    template: &FunctionType,
) -> bool {
    let occurs = |ty: &Type| mentions(ty, &[generic.at]);
    matches!(generic.kind, GenericKind::Type)
        && template.result.as_ref().is_some_and(|ty| !whole(ty))
        && signature.result.as_ref().is_some_and(occurs)
        && !signature.parameters.iter().any(|input| occurs(&input.ty))
}

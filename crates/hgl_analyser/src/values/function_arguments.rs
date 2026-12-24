//! Checks FN-17 templates and records the static target of a function argument.

use super::modes::Modes;
use crate::body::TokenSite;
use crate::values::SourceUse;
use hgl_diagnostics::{Category, Location};

use super::call_terms::{
    CallbackLawInput, CallbackOption, CallbackOptionSource, CallbackRequest, ResultRequirement,
    Wanted,
};
use super::callback_evidence::{
    CallbackEvidence, MemberReading, ReadingFailure, ReflectedResultEvidence, select_readings,
};
use super::candidates::{Chosen, Given, Key, in_instance};
use super::dependent_packs::PackTypes;
use super::fit::{open, whole};
use super::forwarded_packs::spread_operands;
use super::inference::{ExplicitGenerics, mentions, tuple_pack_bindings, unsaid};
use super::operands::generic_default;
use super::slots::{Slot, Takes};
use super::unification::{infer, type_pack};
use super::{Candidate, Typer};
use crate::declared::{agree, same_type, substitute_within};
use crate::hir::{
    AnonymousFunction, AnonymousSpecialization, Answer, BinaryOperator, Callee, Expr, ExprKind,
    Form, LocalId, TypePackArgument, Value, ValueCategory,
};
use crate::program::{Declaration, DeclarationKind, OperatorRef, Phase, REQUEST_TIMEOUT, Role};
use crate::types::{
    Argument, CallArguments, ConstantValue, Detail, FunctionParameter, FunctionType, GenericKind,
    GenericParameter, Pack, Parameter, Signature, Type,
};
use crate::{codes, error};

impl<'a> Typer<'a> {
    /// Read an argument the callee expects to be a function known at compile time.
    pub(super) fn function_argument(&mut self, node: &SourceUse, template: &FunctionType) -> Expr {
        self.function_argument_with_inputs(node, template, &CallbackInputs::default())
    }

    /// FN-17: an operator call must determine its static argument's type.
    pub(super) fn operator_function_argument(
        &mut self,
        node: &SourceUse,
        template: &FunctionType,
        inputs: &CallbackInputs<'_>,
    ) -> Expr {
        let reported = self.results.diagnostics.len();
        let value = self.function_argument_with_inputs(node, template, inputs);
        if self.results.diagnostics.len() == reported && !whole(&value.ty) {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::GENERIC_UNRESOLVED,
                node.at(),
                "the call does not determine every type in this function argument".to_string(),
                "FN-17",
            ));
        }
        value
    }

    /// GEN-5: a candidate's callback `node` read under its `template`
    /// on trial, to rank the candidates. A structural `==` it reaches is
    /// checked part by part when the selected candidate's callback is
    /// read, where it is reported (OPS-2): it does not drop a candidate.
    pub(super) fn ranking_callback(
        &mut self,
        node: &SourceUse,
        template: &FunctionType,
        inputs: &CallbackInputs<'_>,
    ) -> Expr {
        self.with_position(Modes::DEFER_PARTS, true, |typer| {
            typer.operator_function_argument(node, template, inputs)
        })
    }

    /// OPS-2, GEN-5, GEN-16: the part check of a callback read while it
    /// waited: on trial ([`Typer::ranking_callback`]) and kept for the
    /// selected candidate, or against a reflected template before the
    /// call's shared packs settled (GEN-17). As its reading would have
    /// made it: the structural `==` that answers a requirement of the
    /// function the callback names, or that the operator selects, has an
    /// equality for each part. A kept callback fits its template; its
    /// `requires` is tested first where its reading did not test it
    /// (`check_function_callback`).
    pub(super) fn check_selected_callback(&mut self, value: &Expr) {
        if self.modes.defer_parts() {
            return;
        }
        let ExprKind::StaticCallable(callee) = &value.kind else {
            return;
        };
        match callee.as_ref() {
            Callee::Function {
                module,
                declaration,
                generics,
                type_packs,
                requirements,
                ..
            } => self.check_function_callback(
                (*module, *declaration),
                (generics, type_packs, requirements),
                false,
                value.at,
            ),
            Callee::Candidate {
                module,
                declaration,
                generics,
                type_packs,
                requirements,
                ..
            } => self.check_structural(
                (*module, *declaration),
                (generics, type_packs),
                requirements,
                value.at,
            ),
            // FN-17: a lambda read while its check waited, kept as it
            // was read, has its body's callbacks checked now, each
            // reading as a fixed receiver checks it ([`Typer::replays`]).
            Callee::Anonymous(function) => {
                for read in self.body_callbacks(value.at, &function.body.statements) {
                    let before = self.results.diagnostics.len();
                    match read {
                        Kept::Call {
                            at,
                            callee,
                            arguments,
                        } => self.check_direct_call(at, &callee, &arguments),
                        Kept::Comparison { at, nullable } => {
                            // OPS-2: the payload of each nullable operand,
                            // as the reading's pairing checks it.
                            let site = self.symbol_tokens.get(&at).copied().unwrap_or(at);
                            for ty in nullable {
                                self.check_parts(&ty, site);
                            }
                        }
                        Kept::Callback(callback) => {
                            if self.replays(&callback) {
                                self.check_selected_callback(&callback);
                            }
                        }
                    }
                    self.drop_repeated_reports(before);
                }
            }
            _ => {}
        }
    }

    /// OPS-2, GEN-5, FN-17: the part check of the direct call at `at`,
    /// of `callee`, kept in a lambda read while part checks waited, as
    /// its reading with the checks on makes it
    /// ([`Typer::check_pack_call_parts`], [`Typer::check_structural`]): a
    /// function's requirements, a type pack's included, and an operator's
    /// selected candidate, a written `==` among them, at its symbol.
    /// Not for a call that reading rejected, by its `requires` or by its
    /// arguments not fitting: each reading of a site, as a field loop's for
    /// each field, is judged by what it gave the callee, as it recorded
    /// ([`rejected_reading`], GEN-3, ERR-9, CTRL-12).
    ///
    /// [`rejected_reading`]: super::requirements::rejected_reading
    fn check_direct_call(&mut self, at: Location, callee: &Callee, arguments: &[Type]) {
        match callee {
            Callee::Function {
                module,
                declaration,
                generics,
                type_packs,
                requirements,
                defer_pack_members,
                ..
            } => {
                if type_packs.is_empty() {
                    self.check_call_parts(
                        at,
                        (*module, *declaration),
                        (generics, arguments),
                        requirements,
                    );
                } else if !defer_pack_members
                    && type_packs.iter().all(|pack| !pack.infer_from_arguments)
                {
                    self.check_pack_call_parts(
                        at,
                        (*module, *declaration),
                        (generics, type_packs),
                        arguments,
                    );
                }
            }
            Callee::Candidate {
                module,
                declaration,
                generics,
                type_packs,
                requirements,
                ..
            } => {
                // LEX-21: the operator token its reading reported at.
                let site = self.symbol_tokens.get(&at).copied().unwrap_or(at);
                self.check_structural(
                    (*module, *declaration),
                    (generics, type_packs),
                    requirements,
                    site,
                );
            }
            _ => {}
        }
    }

    /// FN-17: whether a kept lambda's body `callback` is checked again.
    /// A reading keeps no callback it rejected, by an error at it or by
    /// its packs (GEN-10, GEN-17): each reading, as a field loop's for
    /// each field, keeps its own (CTRL-12, #1786). A part already
    /// reported at the site is not reported again
    /// ([`Typer::check_parts`]). A `requires.unmet` is of the reading
    /// whose callee and arguments it rejected (GEN-3), and is reported
    /// once at a site: the callback is not checked again where its own
    /// reading was so rejected, at its name within a grouped callback
    /// `(same)` included (ERR-9).
    fn replays(&self, callback: &Expr) -> bool {
        let reports = self.results.diagnostics.as_slice();
        let unmet = hgl_diagnostics::Code::Catalogued(codes::REQUIRES_UNMET);
        let ExprKind::StaticCallable(callee) = &callback.kind else {
            return false;
        };
        let Callee::Function {
            module,
            declaration,
            generics,
            type_packs,
            ..
        } = callee.as_ref()
        else {
            return true;
        };
        !reports.iter().any(|report| {
            report.code == unmet
                && within(report.primary, callback.at)
                && super::requirements::rejected_instance(
                    self.env.program,
                    ((*module, *declaration), report.primary),
                    (generics, type_packs),
                    self.results.diagnostics,
                )
        })
    }

    /// Drops each report made since `before` that repeats one the sink
    /// holds; a part's report is judged by its type where it is made
    /// ([`Typer::check_parts`]).
    fn drop_repeated_reports(&mut self, before: usize) {
        self.results.retract_diagnostics(before, |report, earlier| {
            !super::part_equalities::is_part_report(report) && earlier.contains(report)
        });
    }

    /// The functions given as values in the lambda written at `lambda`
    /// with `statements` for its body, and the direct calls and
    /// comparisons that wait for their part checks: those its body keeps,
    /// and those in each reading kept within it while part checks waited
    /// ([`Typer::keep_deferred_body`]), wherever its own site went: a
    /// direct anonymous call's body (FN-10), every typed reading of it,
    /// as a field loop's for each field (CTRL-12), and a `type(...)`
    /// query's operand (TYPE-18), a folded guard's included (CTRL-16).
    /// The readings are taken; each is checked as its reading made it
    /// ([`Typer::check_selected_callback`]). A call or a comparison keeps
    /// its callee or its operand types alone, not the expression with
    /// all it holds: calls nested in calls are not kept again by each
    /// that holds them.
    fn body_callbacks(&mut self, lambda: Location, statements: &[crate::hir::Stmt]) -> Vec<Kept> {
        let mut callbacks = Vec::new();
        let mut collect = |expression: &Expr| match &expression.kind {
            ExprKind::Call {
                callee: callee @ (Callee::Function { .. } | Callee::Candidate { .. }),
                arguments,
                ..
            } => callbacks.push(Kept::Call {
                at: expression.at,
                callee: callee.clone(),
                arguments: arguments
                    .iter()
                    .map(|argument| argument.value.ty.clone())
                    .collect(),
            }),
            ExprKind::Binary {
                operator: BinaryOperator::Equal | BinaryOperator::NotEqual,
                left,
                right,
                ..
            } if !is_null_value(left) && !is_null_value(right) => {
                let nullable: Vec<Type> = [&left.ty, &right.ty]
                    .into_iter()
                    .filter(|ty| matches!(ty, Type::Nullable(_)) && whole(ty))
                    .fold(Vec::new(), |mut found, ty| {
                        if !found.contains(ty) {
                            found.push(ty.clone());
                        }
                        found
                    });
                if !nullable.is_empty() {
                    callbacks.push(Kept::Comparison {
                        at: expression.at,
                        nullable,
                    });
                }
            }
            ExprKind::StaticCallable(_) => {
                callbacks.push(Kept::Callback(Box::new(expression.clone())));
            }
            _ => {}
        };
        crate::hir::walk_statements(statements, &mut collect);
        let mut sites: Vec<Location> = Vec::new();
        for (at, _) in &self.deferred_bodies {
            let within = at.file == lambda.file
                && lambda.span.start <= at.span.start
                && at.span.end <= lambda.span.end;
            if within && !sites.contains(at) {
                sites.push(*at);
            }
        }
        for at in sites {
            let taken = self.deferred_bodies(at);
            self.deferred_bodies.push((at, None));
            for body in taken {
                crate::hir::walk_statements(&body, &mut collect);
            }
        }
        callbacks
    }

    /// OPS-2, GEN-16: the part check of the function `(module,
    /// declaration)` given as a callback at `at`, specialized with
    /// `generics` and `type_packs`, whose requirements `requirements`
    /// answer. Not while it waits ([`Modes::defer_parts`]).
    ///
    /// GEN-3: where a structural `==` is reached and the callback's
    /// `requires` was not `tested` where it was read, as where its
    /// template's result was still open, it is tested first: one that
    /// does not hold is that report, with no part reported beside it,
    /// and so is one rejected where it was read.
    /// GEN-10: beside a type pack, the scalar requirements and those over
    /// the pack's members are answered for this check alone (#1779).
    ///
    /// [`Modes::defer_parts`]: super::Modes::defer_parts
    fn check_function_callback(
        &mut self,
        (module, declaration): (usize, usize),
        (generics, type_packs, requirements): (&[Argument], &[TypePackArgument], &[Answer]),
        tested: bool,
        at: Location,
    ) {
        if self.modes.defer_parts() {
            return;
        }
        let packed;
        let answers = if type_packs.is_empty() {
            requirements
        } else {
            packed = self.pack_answers((module, declaration), generics, type_packs);
            &packed
        };
        if !self.compares_structurally(answers) {
            return;
        }
        if !tested {
            let reported = self.results.diagnostics.len();
            if type_packs.is_empty() {
                self.requires_met(at, (module, declaration), generics);
            } else {
                self.pack_requires_met(at, (module, declaration), generics, type_packs);
            }
            if self.results.diagnostics.len() != reported {
                return;
            }
        }
        // GEN-3: a reading whose `requires` does not hold is rejected,
        // though its report, a repeat of one at this site, as a field
        // loop's for another field, is left out (ERR-9): no part is
        // reported beside it (CTRL-12, #1786).
        if super::requirements::rejected_instance(
            self.env.program,
            ((module, declaration), at),
            (generics, type_packs),
            self.results.diagnostics,
        ) {
            return;
        }
        self.check_answers(answers, at);
    }

    /// FN-17: an operator named at a reflected template selects by the
    /// resolved argument types, including those in the dependent pack.
    pub(super) fn function_argument_with_inputs(
        &mut self,
        node: &SourceUse,
        template: &FunctionType,
        inputs: &CallbackInputs<'_>,
    ) -> Expr {
        let at = node.at();
        let argument = node.ungrouped();
        let resolved = self.function_target(&argument, template, inputs);
        let (kind, ty) = resolved.map_or((ExprKind::Unread, Type::Unknown), |(callee, actual)| {
            if !matches_template(template, &actual) {
                self.template_mismatch(at, template, &actual);
                return (ExprKind::Unread, Type::Unknown);
            }
            (
                ExprKind::StaticCallable(Box::new(callee)),
                Type::Function(Box::new(actual)),
            )
        });
        Expr {
            kind,
            ty,
            at,
            category: ValueCategory::Value,
            widened: false,
        }
    }

    /// Fixed sibling callbacks can constrain the shared result while
    /// leaving its element types open (GEN-2, GEN-12, FN-17).
    pub(super) fn sibling_result_shapes<'b>(
        &self,
        signature: &Signature,
        result: Option<&Type>,
        bindings: &[(Location, &Argument)],
        siblings: impl IntoIterator<Item = (&'b Type, &'b SourceUse)>,
    ) -> Vec<Type> {
        let Some(result) = result else {
            return Vec::new();
        };
        let known: Vec<_> = signature
            .generics
            .iter()
            .map(|generic| {
                bindings.iter().find_map(|(at, value)| {
                    if *at != generic.at {
                        return None;
                    }
                    match value {
                        Argument::Type(ty) if !whole(ty) => None,
                        Argument::Constant(value)
                            if matches!(value.value, ConstantValue::Unknown) =>
                        {
                            None
                        }
                        value => Some((*value).clone()),
                    }
                })
            })
            .collect();
        let mut shapes = Vec::new();
        for (expected, node) in siblings {
            let Type::Function(expected) = expected else {
                continue;
            };
            if expected.named_pack.is_some() {
                continue;
            }
            let node = node.ungrouped();
            if !node.bare_function() || self.source_local(&node).is_some() {
                continue;
            }
            let Some((module, declarations)) = self.named_declarations(&node) else {
                continue;
            };
            let unit = &self.env.program.modules[module];
            let preferred = if expected.value {
                Role::Value
            } else {
                Role::Temporal
            };
            let kind = |index: usize| unit.declarations[index].kind;
            let declared = declarations
                .iter()
                .copied()
                .find(|&index| kind(index) == crate::program::DeclarationKind::Operator)
                .or_else(|| {
                    declarations
                        .iter()
                        .copied()
                        .find(|&index| kind(index).role() == Some(preferred))
                })
                .or_else(|| {
                    declarations
                        .iter()
                        .copied()
                        .find(|&index| kind(index).role().is_some())
                });
            let Some(Detail::Callable(actual)) = declared.map(|index| &unit.details[index]) else {
                continue;
            };
            let unknown_type = Argument::Type(Type::Unknown);
            let unknown_value = Argument::Constant(unsaid());
            let placeholders: Vec<_> = actual
                .generics
                .iter()
                .map(|generic| {
                    let value = if matches!(generic.kind, GenericKind::Value(_)) {
                        &unknown_value
                    } else {
                        &unknown_type
                    };
                    (generic.at, value)
                })
                .collect();
            let packs: Vec<_> = actual
                .generics
                .iter()
                .filter_map(|generic| {
                    matches!(generic.kind, GenericKind::Pack { .. }).then_some(generic.at)
                })
                .collect();
            let inputs = expected
                .ordinary_parameters()
                .zip(
                    actual
                        .parameters
                        .iter()
                        .filter(|input| !input.configuration),
                )
                .map(|(expected, actual)| (expected.ty(), &actual.ty));
            for (expected, actual) in inputs.chain(expected.result.iter().zip(&actual.result)) {
                if mentions(actual, &packs) {
                    continue;
                }
                let mut found = known.clone();
                infer(expected, actual, &signature.generics, &mut found);
                let map: Vec<_> = signature
                    .generics
                    .iter()
                    .zip(&found)
                    .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
                    .collect();
                let shape = substitute_within(&substitute_within(result, &map), &placeholders);
                if !open(&shape) && shape != *result && !shapes.contains(&shape) {
                    shapes.push(shape);
                }
            }
        }
        shapes
    }

    fn function_target(
        &mut self,
        node: &SourceUse,
        template: &FunctionType,
        inputs: &CallbackInputs<'_>,
    ) -> Option<(Callee, FunctionType)> {
        if node.lambda() {
            return self.memoised_callback(node, template);
        }
        if (node.is_name() || node.reference())
            && let Some(name) = node.name()
        {
            if let Some(local) = self.source_local(node)
                && let Type::Function(actual) = &self.flow.locals()[local].ty
            {
                if node.configuration().next().is_some() {
                    self.options_of_no_service(node, &name);
                    return None;
                }
                let callee = Callee::Parameter {
                    parameter: local,
                    temporal: !actual.value,
                };
                return Some((callee, actual.as_ref().clone()));
            }
            if self.no_service_reference(node, &name) {
                return None;
            }
            if let Some((module, declarations)) = self.named_declarations(node) {
                let program = self.env.program;
                if let Some(declaration) = declarations.iter().copied().find(|&index| {
                    program.modules[module].declarations[index].kind
                        == crate::program::DeclarationKind::Operator
                }) {
                    return self.generic_operator_target(
                        node,
                        &name,
                        OperatorRef {
                            module,
                            declaration,
                        },
                        (template, inputs),
                    );
                }
                let preferred = if template.value {
                    Role::Value
                } else {
                    Role::Temporal
                };
                let target = |role| {
                    declarations.iter().copied().find(|&index| {
                        program.modules[module].declarations[index].kind.role() == Some(role)
                    })
                };
                if let Some(declaration) = target(preferred).or_else(|| {
                    target(if template.value {
                        Role::Temporal
                    } else {
                        Role::Value
                    })
                }) {
                    return self.declared_target(
                        node,
                        &name,
                        (module, declaration),
                        (template, inputs),
                    );
                }
            }
        }
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::FUNCTION_ARGUMENT,
            node.at(),
            "a function parameter needs a function known where the call is compiled".to_string(),
            "FN-17",
        ));
        None
    }

    fn declared_target(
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
        // SVC-3a item 3: the options of a service are fixed here.
        let options = self.reference_options(node, name, signature)?;
        if let Some(parameter) = missing_callback_configuration(signature, None) {
            self.callback_configuration(node, parameter);
            return None;
        }
        if !plain_inputs(signature, template) {
            self.marked_function(node, signature);
            return None;
        }
        // FN-17 resolves the callback's template before dependent
        // arguments supply evidence (GEN-2, GEN-3). In particular, a
        // concrete input stays fixed even in a generic function.
        let known = inputs
            .evidence
            .filter(|_| node.bare_function())
            .map(|_| ReferenceShape::new(signature, template));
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
            generics,
            type_packs,
            ..
        } = self.reference_arguments(
            (node, name),
            (declared, signature),
            &bindings,
            (
                constrained.as_ref().unwrap_or(template),
                given.as_ref().map(|read| read.given.as_slice()),
            ),
        )?;
        let map = signature
            .generics
            .iter()
            .zip(&generics)
            .filter(|(generic, _)| !matches!(generic.kind, GenericKind::Pack { .. }))
            .map(|(generic, argument)| (generic.at, argument))
            .collect::<Vec<_>>();
        let mut taken = in_instance(signature, &map);
        // GEN-10: ordinary specialization above keeps each scalar
        // generic as one type; pack projection expands tuple sequences.
        let packs = PackTypes::new(&signature.generics, &type_packs);
        for parameter in &mut taken.parameters {
            parameter.ty = packs.project(&parameter.ty, &map).ok()?;
        }
        // GEN-3: an earlier argument's binding cannot discard a different
        // member type another argument supplies to the same generic.
        if let Some(given) = given.filter(|read| read.projected)
            && let Some(argument) = given.given.iter().find(|argument| {
                callback_parameter(signature, &argument.key).is_some_and(|slot| {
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
        taken.result = taken
            .result
            .as_ref()
            .map(|ty| packs.project(ty, &map))
            .transpose()
            .ok()?;
        let actual = function_type(&taken, declared.kind.role() == Some(Role::Value));
        let matched = matches_template(template, &actual);
        let reported = self.results.diagnostics.len();
        // Whether the callback's `requires` was tested here.
        let mut tested = false;
        if matched {
            let target = (module, declaration);
            let at = node.at();
            if !node
                .configuration()
                .any(|(option, _)| &*option.text == REQUEST_TIMEOUT)
            {
                self.omitted_timeout(at, target, &generics);
            }
            // GEN-3, FN-17: the callback's bindings settle once its own
            // inputs and result do, though the template's result is
            // still open, as `R` in `const fn(...{Ps}) -> R`.
            if type_packs.is_empty() {
                if template.types().all(whole) || actual.types().all(whole) {
                    self.requires_met(at, target, &generics);
                    tested = true;
                }
            } else if actual.types().all(whole)
                && type_packs.iter().flat_map(|pack| &pack.types).all(whole)
            {
                self.pack_requires_met(at, target, &generics, &type_packs);
                tested = true;
            }
        }
        let requirements = if type_packs.is_empty() {
            self.answers(module, declaration, &generics)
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
            requirements,
            defer_pack_members: false,
            contextual: Vec::new(),
            test_candidates: self.env.test_candidates,
            options,
        };
        Some((callee, actual))
    }

    /// GEN-7b, FN-17: an operator given as a function whose type names a
    /// generic parameter of the body. A candidate that takes every type
    /// the body admits is selected as written. Otherwise the body's
    /// `requires` states the call, or each type it lists selects one
    /// candidate, and each instance reads the argument again to select
    /// its own (GEN-7e).
    fn generic_operator_target(
        &mut self,
        node: &SourceUse,
        name: &TokenSite,
        operator: OperatorRef,
        (template, inputs): (&FunctionType, &CallbackInputs<'_>),
    ) -> Option<(Callee, FunctionType)> {
        let reported = self.results.diagnostics.len();
        let read = self.operator_target(node, name, operator, (template, inputs));
        let own = self.env.generic_locations();
        if template.named_pack.is_some() || !template.types().any(|ty| mentions(ty, &own)) {
            return read;
        }
        let refused = self.results.diagnostics.as_slice()[reported..].to_vec();
        if read.is_none() {
            if !matches!(&refused[..], [report] if report.code.as_str() == codes::TYPE_MISMATCH) {
                return read;
            }
            self.results.drop_diagnostics(reported);
            if !self.states_callback(node, operator, template)
                && !self.listed_types_select(node, name, operator, (template, inputs))
            {
                self.results.drop_diagnostics(reported);
                for report in refused {
                    self.results.diagnostics.emit(report);
                }
                return None;
            }
        }
        self.defer_use(node, crate::program_tables::Entry::Select, node.at());
        read.or_else(|| Some((Callee::Unread, template.clone())))
    }

    /// GEN-16: whether the body's `requires` states the call that a
    /// function of the type `template` makes of `operator`.
    fn states_callback(
        &mut self,
        node: &SourceUse,
        operator: OperatorRef,
        template: &FunctionType,
    ) -> bool {
        let operands = template
            .ordinary_parameters()
            .map(|input| (node.clone(), input.ty().clone()))
            .collect();
        template.value
            && self.callable(
                operator,
                (self.env.file, operands),
                template.result.as_ref(),
                node,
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
                    let selects =
                        read.is_some_and(|(_, actual)| matches_template(&listed, &actual));
                    typer.take_back(mark, false) && selects
                })
            })
        })
    }

    fn operator_target(
        &mut self,
        node: &SourceUse,
        name: &TokenSite,
        operator: OperatorRef,
        (template, inputs): (&FunctionType, &CallbackInputs<'_>),
    ) -> Option<(Callee, FunctionType)> {
        let token = Location::new(self.env.file, name.span);
        self.report_site(
            operator,
            node.at(),
            token,
            crate::selections::Form::Bare,
            template.result.as_ref(),
        );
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
            self.callback_configuration(node, parameter);
            return None;
        }
        let at = node.at();
        let reflected = template.named_pack.is_some();
        let candidates =
            self.with_callback_role(template, |typer, _| typer.value_candidates(operator));
        let candidates: Vec<_> = candidates
            .into_iter()
            .filter(|(_, _, signature)| {
                plain_inputs(signature, template)
                    && missing_callback_configuration(signature, Some(public)).is_none()
            })
            .collect();
        let bindings = if node.reference() {
            let bindings = self.reference_bindings(node, name, public)?;
            self.report_bindings(
                token,
                &bindings.explicit.fixed,
                bindings.explicit.pack.as_ref(),
            );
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
        // FN-17: the types that select a candidate are those the call's
        // other arguments give the pack's parameters; where they give
        // none and the function still declares parameters, nothing
        // selects. A function that declares none leaves the pack empty:
        // it has no parameter types to give, and the receiver's
        // requirement on the result selects the candidate alone
        // (GEN-3, GEN-5), ambiguity among satisfying results included.
        if let Some(pack) = &template.named_pack
            && public
                .parameters
                .iter()
                .any(|parameter| !parameter.configuration)
            && !given
                .iter()
                .any(|argument| whole(argument.inference_type()))
        {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::GENERIC_UNRESOLVED,
                at,
                format!(
                    "the call leaves `{}` unresolved: no parameter type selects a candidate of `{}`",
                    pack.name,
                    name.text.as_ref()
                ),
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
        // GEN-16: a cycle found under the callback's test is its
        // rejection, reported at the operator reference: nothing here
        // reports beside it.
        let cycles_before = self.solver.cycles();
        let (mut matches, mut unknown) = self.operator_callback_matches(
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
            (matches, unknown) = self.operator_callback_matches(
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
            let actual = operator_callback_type(public, taken, value);
            let requirements = self.answers_at(
                module,
                declaration,
                &chosen.generics,
                &[],
                self.results
                    .reports()
                    .map(|_| Location::new(self.env.file, name.span)),
            );
            // OPS-2, GEN-5: a callback that selects core's structural
            // `==`, or a candidate whose requirement it answers, has an
            // equality for each part, as a written `==` of the pair has.
            // Only for one that fits the template, whose mismatch is
            // otherwise the report, and not while an enclosing call's
            // candidates are ranked: the selected one's is read again.
            if matches_template(template, &actual) && !self.modes.defer_parts() {
                self.check_structural(
                    (module, declaration),
                    (&chosen.generics, &chosen.type_packs),
                    &requirements,
                    at,
                );
            }
            let operator_generics = explicit.map_or_else(Vec::new, |reference| {
                let mut found: Vec<_> = reference
                    .generics
                    .into_iter()
                    .map(|argument| {
                        (!matches!(argument, Argument::Type(Type::Unknown))).then_some(argument)
                    })
                    .collect();
                if let (Some(pattern), Some(result)) = (&public.result, &actual.result) {
                    infer(pattern, result, &public.generics, &mut found);
                }
                found
                    .into_iter()
                    .map(|argument| argument.unwrap_or(Argument::Type(Type::Unknown)))
                    .collect()
            });
            let callee = Callee::Candidate {
                operator: (operator.module, operator.declaration),
                operator_generics,
                operator_type_packs: Vec::new(),
                module,
                declaration,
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
            let options = super::operators::options_of(public, &candidates);
            for argument in &given {
                if let Key::Name(unknown) = &argument.key
                    && argument.key.public_parameter(public).is_none()
                    && !options.accepts_name(&argument.key)
                {
                    self.results.diagnostics.emit(error(
                        Category::Name,
                        codes::ARGUMENT_UNKNOWN,
                        argument.value.at,
                        format!(
                            "`{}` has no parameter named `{unknown}`",
                            name.text.as_ref()
                        ),
                        "EXPR-2",
                    ));
                    return None;
                }
            }
        }
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::TYPE_MISMATCH,
            at,
            format!(
                "the function type does not select one candidate of `{}`",
                name.text.as_ref()
            ),
            "FN-17",
        ));
        None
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
    ) -> (Vec<Chosen<'a>>, bool) {
        let reflected = template.named_pack.is_some();
        let request = explicit.map_or(template, |operator| &operator.signature);
        if reflected && explicit.is_some() {
            // FN-17: use the reference's known fixed input types to
            // select the callback. The dependent call binds its own
            // argument types separately (MAP-2 gives a list to a
            // scalar callback input).
            for argument in given.iter_mut() {
                if let Some(index) = argument.key.public_parameter(public) {
                    let input = request.parameters[index].ty();
                    if !input.any_part(&open, &|_| false) {
                        argument.value.ty = input.clone();
                    }
                }
            }
        }
        let mut requested_values = Vec::new();
        if let Some(explicit) = explicit {
            let declared =
                &self.env.program.modules[operator.module].declarations[operator.declaration];
            let map: Vec<_> = public
                .generics
                .iter()
                .map(|parameter| parameter.at)
                .zip(&explicit.generics)
                .collect();
            let slots = public.written_generics();
            for (index, (parameter, argument)) in
                public.generics.iter().zip(&explicit.generics).enumerate()
            {
                let (GenericKind::Value(ty), Argument::Constant(value)) =
                    (&parameter.kind, argument)
                else {
                    continue;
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
                    ty: substitute_within(ty, &map),
                    source,
                });
            }
        }
        // What the reference settles, for the operator's own requirement
        // (GEN-3).
        let said_public: Option<Vec<_>> = explicit.map(|operator| {
            let known = |argument: &Argument| !matches!(argument, Argument::Type(ty) if !whole(ty));
            let generics = operator.generics.iter();
            generics
                .map(|argument| known(argument).then(|| argument.clone()))
                .collect()
        });
        let wanted = Wanted {
            said: said_public.as_deref(),
            place: inputs.requested_result(node, request, result_shapes),
            among: explicit.and_then(|operator| operator.among.clone()),
            explicit_result: explicit.is_some(),
            callback: (explicit.is_some() || reflected).then_some(CallbackRequest {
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
            let (((selected, untold), excluded), _) =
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
                typer.report_decision(token, operator, &report, given, &selected, excluded);
            }
            // A cycle found under the callback's test leaves it untold,
            // as any call it rejects is (GEN-16).
            (selected, untold || typer.solver.cycles() > cycles_before)
        })
    }

    /// Use the receiving template's phase for both a trial and its final reading.
    fn with_callback_role<T>(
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
        if !plain_inputs(public, template) {
            self.marked_function(node, public);
            return None;
        }
        let ordinary = public
            .parameters
            .iter()
            .filter(|input| !input.configuration);
        if !takes_input_count(template, ordinary.count())
            || public.result.is_some() != template.result.is_some()
        {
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
            (template, Some(given)),
        )?;
        // GEN-8b: nothing else in the signature shows the types of a pack
        // that only the reference writes, so its slot keeps them.
        for pack in type_packs {
            let own = [public.generics[pack.parameter].at];
            let mut types = public.parameters.iter().map(|taken| &taken.ty);
            if !types.any(|ty| mentions(ty, &own))
                && !public.result.as_ref().is_some_and(|ty| mentions(ty, &own))
            {
                generics[pack.parameter] = Argument::Type(Type::Tuple(pack.types));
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
            self.unresolved_reference(node, name);
            return None;
        }
        let own: Vec<_> = public.generics.iter().map(|generic| generic.at).collect();
        let map: Vec<_> = own.iter().copied().zip(&generics).collect();
        let signature = function_type(&in_instance(public, &map), template.value);
        // FN-17a: the candidate says whether it is lifted, and is checked
        // against the template once it is selected.
        let candidate = FunctionType {
            value: true,
            ..signature.clone()
        };
        if !matches_template(template, &candidate) {
            self.template_mismatch(node.at(), template, &signature);
            return None;
        }
        let mut origins = super::reports::ResultOrigins::default();
        let among = self.result_intersection(
            operator,
            public,
            &map,
            &own,
            self.results.reports().map(|_| &mut origins),
        );
        let fixed = &bindings.explicit.fixed;
        let written_result = self.results.reports().and_then(|_| {
            origins
                .written(public, fixed, signature.result.as_ref(), among.as_deref())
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

    /// Read written generic arguments once, before any dependent readings.
    fn reference_bindings(
        &mut self,
        node: &SourceUse,
        name: &TokenSite,
        signature: &Signature,
    ) -> Option<ReferenceBindings<'a>> {
        let written = self.call_arguments_at(node.owner, node.used);
        // FN-17, ERR-9: a rejected specialization has no arguments
        // to bind. Do not retry it as a bare function reference.
        if !node.bare_function() && written.is_none() {
            return None;
        }
        let explicit = self.explicit_generics(name, signature, node, written)?;
        (!explicit.faulty).then_some(ReferenceBindings {
            specified: written,
            explicit,
        })
    }

    /// Resolve the generic arguments shared by function and operator
    /// references, with any written arguments taking precedence (FN-17).
    fn reference_arguments(
        &mut self,
        (node, name): (&SourceUse, &TokenSite),
        (declared, signature): (&Declaration, &Signature),
        bindings: &ReferenceBindings<'a>,
        (template, given): (&FunctionType, Option<&[Given]>),
    ) -> Option<ReferenceArguments> {
        let mut found = bindings.explicit.fixed.clone();
        infer_reference_template(signature, template, &mut found);
        for given in given.unwrap_or_default() {
            if let Some(index) = callback_parameter(signature, &given.key) {
                infer(
                    &signature.parameters[index].ty,
                    given.inference_type(),
                    &signature.generics,
                    &mut found,
                );
            }
        }
        // GEN-2 and GEN-8: a generic value parameter nothing says
        // anything of takes the default declared by the callback.
        let defaulted: Vec<_> = found
            .iter()
            .enumerate()
            .filter_map(|(index, value)| value.is_none().then_some(index))
            .collect();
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
            name,
            declared,
            &signature.generics,
            (&public_options, &defaulted),
            &mut found,
        );
        if self.results.diagnostics.len() != reported {
            return None;
        }
        // GEN-10c: the bounds hold of the types written, whether or not a
        // value pack takes them.
        if let Some(pack) = &bindings.explicit.pack
            && !self.check_tuple_pack(node.at(), &signature.generics[pack.parameter], pack)
        {
            return None;
        }
        let mut type_packs: Vec<_> = bindings.explicit.pack.iter().cloned().collect();
        for captured in super::inference::tuple_pack_bindings(
            &signature.generics,
            &mut found,
            &self.env.signature.generics,
        ) {
            if !self.check_tuple_pack(
                node.at(),
                &signature.generics[captured.parameter],
                &captured,
            ) {
                return None;
            }
            // GEN-8: an explicit pack decides the referenced function's
            // type. Keep it through declared_target so the final FN-17
            // template check reports both complete function types.
            if !type_packs
                .iter()
                .any(|written| written.parameter == captured.parameter)
            {
                type_packs.push(captured);
            }
        }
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
        type_packs.sort_by_key(|pack| pack.parameter);
        for pack in &type_packs {
            // The sequence is separate from the generic slot (GEN-8).
            found[pack.parameter] = Some(Argument::Type(Type::Unknown));
        }
        if declared.kind == crate::program::DeclarationKind::Operator {
            for (generic, value) in signature.generics.iter().zip(&mut found) {
                if value.is_none() && reference_result_decides(signature, generic, template) {
                    *value = Some(Argument::Type(Type::Unknown));
                }
            }
        }
        let Some(generics) = found.into_iter().collect::<Option<Vec<_>>>() else {
            self.unresolved_reference(node, name);
            return None;
        };
        Some(ReferenceArguments {
            generics,
            type_packs,
            defaulted,
        })
    }

    /// Neither the reference nor its receiving template supplies every generic.
    fn unresolved_reference(&mut self, node: &SourceUse, name: &TokenSite) {
        self.results.diagnostics.emit(
            error(
                Category::Type,
                codes::GENERIC_UNRESOLVED,
                node.at(),
                format!(
                    "the function type does not determine every generic argument of `{}`",
                    name.text.as_ref()
                ),
                "FN-17",
            )
            .with_note("supply the template's missing generic arguments explicitly"),
        );
    }

    pub(super) fn template_mismatch(
        &mut self,
        at: Location,
        expected: &FunctionType,
        actual: &FunctionType,
    ) {
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::TYPE_MISMATCH,
            at,
            format!(
                "the function is `{}`, and the parameter takes `{}`",
                Type::Function(Box::new(actual.clone())),
                Type::Function(Box::new(expected.clone())),
            ),
            "FN-17",
        ));
    }

    /// FN-18: a function type supplies no configuration.
    fn callback_configuration(&mut self, node: &SourceUse, parameter: &Parameter) {
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::TYPE_MISMATCH,
            node.at(),
            format!(
                "the configuration parameter `{}` has no default",
                parameter.name
            ),
            "FN-18",
        ));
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

    /// FN-4 and FN-17: the temporal template lets a callback compose.
    /// Determine whether the callback uses a connection or a temporal
    /// call, even when its committed read will report another error.
    pub(super) fn anonymous_pair_category(
        &mut self,
        node: &SourceUse,
        template: &FunctionType,
    ) -> ValueCategory {
        let outer_saw_temporal = std::mem::replace(&mut self.selection.probe_saw_temporal, false);
        let mark = self.mark();
        self.selection.probing_pair_role += 1;
        let read = self.anonymous_target(node, template, true);
        self.selection.probing_pair_role -= 1;
        let saw_temporal = self.selection.probe_saw_temporal;
        self.take_back(mark, false);
        self.selection.probe_saw_temporal = outer_saw_temporal;
        let Some((Callee::Anonymous(function), _)) = read else {
            return ValueCategory::Value;
        };
        let captured = function
            .captures
            .iter()
            .map(|&local| self.flow.locals()[local].category)
            .fold(ValueCategory::Value, super::lifting::join_categories);
        let mut temporal = captured == ValueCategory::Connection || saw_temporal;
        super::forwarded_packs::walk_nested_calls(&function.body.statements, &mut |value| {
            if let ExprKind::Call { callee, .. } = &value.kind {
                temporal |= matches!(callee, Callee::Parameter { temporal: true, .. })
                    || callee.declaration().is_some_and(|(module, declaration)| {
                        self.env.program.modules[module].declarations[declaration]
                            .kind
                            .role()
                            == Some(Role::Temporal)
                    });
            }
        });
        if temporal {
            ValueCategory::Connection
        } else {
            captured
        }
    }

    /// The phase of the declaration being read, `None` where a
    /// stand-in body is read instead (a test's, an application's).
    fn declaration_phase(&self) -> Option<Phase> {
        let position = self
            .env
            .module
            .declarations
            .iter()
            .position(|declaration| std::ptr::eq(declaration, self.env.declaration))?;
        self.env.module.phases[position]
    }

    /// FN-9: "A value function injects none", and FN-17 gives an
    /// anonymous function its kind from the function type it is given
    /// to: where a `const fn` is expected its body is value code. A
    /// value callback written in a graph therefore injects nothing, as
    /// an anonymous function written in a node injects none: an
    /// `inject` of its own body rejects. A nested anonymous function's
    /// body is its own (FN-14), and is not walked here.
    fn value_callback_injections(&mut self, function: &SourceUse) {
        use crate::body::{
            Term,
            terms::{Head, Primitive},
        };
        function.visit(|node| {
            if node != function && node.lambda() {
                return false;
            }
            // FN-9 checks the statement once, however many names it injects.
            if matches!(
                node.term(),
                Term::Apply {
                    head: Head::Primitive(Primitive::Capability),
                    ..
                }
            ) {
                self.results.diagnostics.emit(error(
                    Category::Phase,
                    codes::NODE_IN_VALUE_FUNCTION,
                    node.at(),
                    "`inject` is a node's, and this anonymous function is given where a `const fn` \
                     is expected: a value function has no capability"
                        .to_string(),
                    "FN-9",
                ));
            }
            true
        });
    }

    pub(super) fn anonymous_target(
        &mut self,
        node: &SourceUse,
        template: &FunctionType,
        probing_role: bool,
    ) -> Option<(Callee, FunctionType)> {
        // FN-9, FN-17: where a `const fn` is expected the anonymous
        // function is a value function, and a value function injects
        // none. The phase pass judges the callbacks a node or a value
        // function holds; one written in composition is judged here.
        // Composition is where the body being read composes — a
        // graph's, a temporal callback's, the call an eval takes
        // (TST-5) — or the declaration read is a graph: reading a
        // value callback's body is no longer composition, so a
        // callback nested in another callback must still see the
        // graph's phase. A node's and a value function's callbacks
        // the phase pass has already judged.
        if template.value
            && (self.modes.graph() || self.declaration_phase() == Some(Phase::Graph))
            && self.declaration_phase() != Some(Phase::Node)
            && !matches!(
                self.env.declaration.kind,
                DeclarationKind::Function(Role::Value)
                    | DeclarationKind::Implementation(Role::Value, _)
                    | DeclarationKind::NativeImplementation(Role::Value)
                    | DeclarationKind::NativeCandidateImplementation(Role::Value)
            )
        {
            self.value_callback_injections(node);
        }
        #[cfg(test)]
        super::calls::count_anonymous_read();
        let mut parameters = self.anonymous_parameters(node);
        if !takes_input_count(template, parameters.len()) {
            let count = template.parameters.len();
            let at_least = if template.named_pack.is_some() {
                "at least "
            } else {
                ""
            };
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                node.at(),
                format!(
                    "the function type takes {at_least}{count} inputs, and the anonymous function declares {}",
                    parameters.len()
                ),
                "FN-17",
            ));
            return None;
        }
        for ((_, written), expected) in parameters.iter_mut().zip(&template.parameters) {
            written.get_or_insert_with(|| expected.ty().clone());
        }
        // FN-17: a reflected pack gives no type to an unwritten
        // anonymous input beyond the template's fixed parameters.
        if let Some((name, _)) = parameters
            .iter()
            .skip(template.parameters.len())
            .find(|(_, ty)| ty.is_none())
        {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::GENERIC_UNRESOLVED,
                Location::new(self.env.file, name.span),
                format!(
                    "the function type gives no type to `{}`",
                    name.text.as_ref()
                ),
                "FN-17",
            ));
            return None;
        }
        let written = matches!(
            node.term(),
            crate::body::Term::Lambda {
                result: Some(_),
                ..
            }
        );
        let infer_result = !written && template.result_admits_none;
        // FN-17: reading the body to infer this result can infer
        // another callback result. Charge the reading before entering it.
        if infer_result && !self.may_reread() {
            return None;
        }
        let result = written
            .then(|| self.anonymous_result(node))
            .flatten()
            .or_else(|| {
                if infer_result {
                    Some(Type::Unknown)
                } else {
                    template.result.clone()
                }
            });
        let mut actual = FunctionType {
            value: template.value,
            parameters: parameters
                .iter()
                .map(|(name, ty)| FunctionParameter::Fixed {
                    name: Some(name.text.as_ref().to_string()),
                    ty: ty.clone().unwrap_or(Type::Unknown),
                })
                .collect(),
            named_pack: None,
            result: result.clone(),
            result_admits_none: false,
            reference: false,
        };
        // A value callback written in a hook reads captures under that
        // hook's admission. A temporal callback composes its own graph.
        let hook = self.modes.hook().filter(|_| template.value);
        // FN-4: during a role probe the template supplies the types
        // and lets the body compose. Its own parameters do not make a
        // call temporal merely because this template is temporal.
        let definition = self.with_callback_role(template, |typer, _| {
            typer.with_position(Modes::HOOK, hook, |typer| {
                typer.anonymous_definition(
                    node,
                    parameters,
                    (result.as_ref(), infer_result),
                    !template.value && !probing_role,
                )
            })
        });
        // FN-17 and GEN-2: known inputs can settle the body's result, even
        // if the enclosing call still needs that type.
        let (
            super::anonymous::AnonymousDefinition {
                mut body,
                captures,
                pack_captures,
                ..
            },
            settled,
        ) = definition?;
        actual.result = settled;
        super::record(self.env.program, &mut body, !template.value);
        let callee = Callee::Anonymous(Box::new(AnonymousFunction {
            at: node.at(),
            template: actual.clone(),
            body,
            captures,
            pack_captures,
            specialization: AnonymousSpecialization {
                pack_pass_keys: self
                    .flow
                    .pack_passes()
                    .iter()
                    .map(|(_, key)| key.clone())
                    .collect(),
                ..Default::default()
            },
        }));
        Some((callee, actual))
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
                self.results.diagnostics.emit(unknown(
                    given.text.as_ref(),
                    Location::new(self.env.file, given.span),
                ));
            }
        }
        if self.results.diagnostics.len() != before {
            return (ExprKind::Unread, Type::Unknown);
        }
        if template.named_pack.is_none()
            && let Some((key, at)) = self
                .forwarded_arguments(list)
                .into_iter()
                .find_map(|given| match given.key {
                    crate::hir::PackKey::Name(key) if !names(&key) => Some((key, given.value.at)),
                    _ => None,
                })
        {
            self.results.diagnostics.emit(unknown(&key, at));
            return (ExprKind::Unread, Type::Unknown);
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
                Slot {
                    configuration: parameter.configuration,
                    constant: parameter.constant,
                    name,
                    ty: project(&parameter.ty),
                    required: parameter.var
                        || !parameter.has_default && !matches!(parameter.ty, Type::Nullable(_)),
                    pack: parameter.pack,
                    pack_bounds: bounds.0,
                    written_out: bounds.1,
                    type_pack,
                    listed: value,
                }
            })
            .collect();
        let assigned = self.assign(name, list, &slots, Takes::Parameters, &[]);
        let mut checked =
            target
                .declaration()
                .map_or_else(Default::default, |(module, declaration)| {
                    super::call_checks::CheckedArguments::new(self.env.program, module, declaration)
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
                    Slot {
                        ty: packed.cloned().unwrap_or_else(|| slot.ty.clone()),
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
        let result = signature.result.as_ref().map_or(Type::Unknown, project);
        let mut kind = ExprKind::Call {
            callee: target,
            arguments,
            form: Form::Named,
            text: None,
            braced: Vec::new(),
            lifted: false,
        };
        self.finished_call(&mut kind, false, checked);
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

/// The public operator signature and its resolved generic arguments (FN-17).
struct OperatorReference<'a> {
    written_result: Option<Type>,
    sources: Vec<Option<super::Written<'a>>>,
    signature: FunctionType,
    generics: Vec<Argument>,
    defaulted: Vec<usize>,
    among: Option<Vec<Type>>,
}

/// The source and raw arguments shared across trials of a reference.
struct ReferenceBindings<'a> {
    specified: Option<&'a CallArguments>,
    explicit: ExplicitGenerics<'a>,
}

/// Generic arguments from a function reference before candidate selection (FN-17).
struct ReferenceArguments {
    generics: Vec<Argument>,
    type_packs: Vec<TypePackArgument>,
    defaulted: Vec<usize>,
}

/// The arguments the enclosing call gives the callback's own parameters.
#[derive(Default)]
pub(super) struct CallbackInputs<'a> {
    /// A dependent pack's entries in written order, including an empty pack.
    pub(super) supplied: Option<&'a [(Option<&'a str>, &'a Expr)]>,
    /// Parameters the enclosing declaration will give the callback (FN-8).
    pub(super) excluded: &'a [&'a str],
    /// Positive memberships or equalities that constrain supplied argument types.
    pub(super) evidence: Option<&'a CallbackEvidence>,
    /// GEN-5m: an enclosing candidate trial keeps the selected input
    /// types before callback selection can widen them.
    pub(super) inferred: Option<&'a std::cell::Cell<Vec<Option<Type>>>>,
    /// Known parts of the callback result required by other static arguments.
    pub(super) result_shapes: &'a [Type],
    /// Other static arguments already known to the receiver (GEN-18).
    pub(super) law_inputs: &'a [CallbackLawInput],
}

impl CallbackInputs<'_> {
    /// The enclosing requirement or candidate fixes a bare callback result.
    fn expected_result(&self, node: &SourceUse, template: &FunctionType) -> Option<&Type> {
        if !node.bare_function() {
            return None;
        }
        self.evidence?.expected_result(template.result.as_ref()?)
    }

    /// An enclosing callback trial can contribute several partial result shapes.
    fn known_result_shapes<'s>(
        &'s self,
        template: &'s FunctionType,
        use_enclosing_evidence: bool,
    ) -> impl Iterator<Item = &'s Type> {
        self.result_shapes
            .iter()
            .chain(template.result.iter().filter(|ty| !open(ty) && !whole(ty)))
            .chain(
                self.evidence
                    .map_or(&[][..], CallbackEvidence::result_shapes),
            )
            .filter(move |_| use_enclosing_evidence)
    }

    /// A known result can specialize the callback before its candidates are ranked.
    fn requested_result<'s>(
        &'s self,
        node: &SourceUse,
        template: &'s FunctionType,
        shapes: &[&'s Type],
    ) -> Option<&'s Type> {
        let result = template.result.as_ref()?;
        self.expected_result(node, template)
            .or_else(|| {
                shapes
                    .iter()
                    .copied()
                    .find(|ty| !whole(result) && whole(ty))
            })
            .or(Some(result))
    }
}

/// Learn the bindings that precede dependent argument evidence (GEN-2, FN-17).
fn infer_reference_template(
    signature: &Signature,
    template: &FunctionType,
    found: &mut [Option<Argument>],
) {
    if let (Some(pattern), Some(actual)) = (&signature.result, &template.result) {
        infer(pattern, actual, &signature.generics, found);
    }
    let ordinary = signature
        .parameters
        .iter()
        .filter(|input| !input.configuration);
    for (pattern, actual) in ordinary.zip(template.ordinary_parameters()) {
        infer(&pattern.ty, actual.ty(), &signature.generics, found);
    }
}

/// Bindings supplied by the receiving function template before pack evidence.
struct ReferenceShape {
    found: Vec<Option<Argument>>,
    unresolved: Vec<Location>,
}

impl ReferenceShape {
    fn new(signature: &Signature, template: &FunctionType) -> Self {
        Self::with_bindings(signature, template, vec![None; signature.generics.len()])
    }

    fn with_bindings(
        signature: &Signature,
        template: &FunctionType,
        mut found: Vec<Option<Argument>>,
    ) -> Self {
        infer_reference_template(signature, template, &mut found);
        let unresolved = signature
            .generics
            .iter()
            .zip(&found)
            .filter_map(|(generic, value)| value.is_none().then_some(generic.at))
            .collect();
        Self { found, unresolved }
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
    ) -> bool {
        let mut result_shapes = result_shapes.peekable();
        let mut found = self.found.clone();
        for (input, actual) in arguments.clone() {
            infer(input, actual, &signature.generics, &mut found);
        }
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
    Declared(Option<&'s ReferenceShape>),
    Operator {
        operator: OperatorRef,
        candidates: &'s [Candidate<'a>],
        written: Option<(&'s TokenSite, &'s ReferenceBindings<'a>, &'s ReferenceShape)>,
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
        .map(|(key, _)| callback_parameter(public, key).map(|slot| &public.parameters[slot].ty))
        .collect();
    let result_shapes: Vec<_> = inputs
        .known_result_shapes(template, node.bare_function() || written_shape.is_some())
        .collect();
    let choices: Vec<_> = supplied
        .iter()
        .zip(&parameters)
        .map(|((key, value), parameter)| {
            let unchanged = || vec![MemberReading::unchanged(&value.ty)];
            let Some(evidence) = evidence else {
                return unchanged();
            };
            let slot = key.public_parameter(public);
            let name = key
                .name()
                .or_else(|| slot.map(|slot| public.parameters[slot].name.as_str()));
            let position = match key {
                Key::Position(position) => position.checked_sub(fixed),
                _ => None,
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
            if declared_shape.is_some() && parameter.is_none() {
                return unchanged();
            }
            // A fixed callback input still determines shared generics
            // of the enclosing call, such as a keyed map's K (GEN-3).
            let mut readings = evidence.readings(name, position, &value.ty);
            if let Some(fixed) = fixed_type {
                readings.retain(|reading| {
                    reading.evidence_type().is_none_or(|ty| {
                        same_type(fixed, ty) != Some(false) || typer.admits(fixed, ty)
                    })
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
            if readings.is_empty() {
                return unchanged();
            }
            readings
        })
        .collect();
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
        select_readings(&choices, |trial, complete| {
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
                return true;
            };
            if !typer.may_reread() {
                return false;
            }
            if !complete {
                return true;
            }
            let (mut given, _) = reflected_operands(
                public,
                template,
                node,
                at,
                &supplied,
                trial
                    .iter()
                    .map(|reading| reading.and_then(|reading| reading.ty.as_ref())),
            );
            let mark = typer.mark();
            if let Some((name, bindings)) = written {
                let require_proof =
                    check == ReflectedTrial::Proven && !trial_result.requirements.is_empty();
                let possible = typer
                    .operator_reference((node, name), (operator, bindings), (template, &given))
                    .is_some_and(|reference| {
                        let (matches, unknown) = typer.operator_callback_matches(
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
                return typer.take_back(mark, false) && possible;
            }
            let wanted = Wanted {
                said: None,
                place: inputs.requested_result(node, template, &shapes),
                among: None,
                explicit_result: false,
                callback: Some(CallbackRequest {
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
            possible
        })
        .map(|readings| (readings, check == ReflectedTrial::Proven))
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
    .map_err(|_| {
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
    let (given, projected) = reflected_operands(
        public,
        template,
        node,
        at,
        &supplied,
        readings.iter().map(|reading| reading.ty.as_ref()),
    );
    Ok(ReflectedArguments {
        given,
        projected,
        result,
        require_receiver_proof,
    })
}

/// Turn a chosen reading into the synthetic arguments used to check its callback.
fn reflected_operands<'t>(
    public: &Signature,
    template: &FunctionType,
    node: &SourceUse,
    at: Location,
    supplied: &[(Key, &Expr)],
    readings: impl IntoIterator<Item = Option<&'t Type>>,
) -> (Vec<Given>, bool) {
    let mut projected = false;
    let mut given: Vec<_> = supplied
        .iter()
        .zip(readings)
        .map(|((key, value), ty)| {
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
    (given, projected)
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

/// FN-8 and GEN-2: a homogeneous pack's entries each supply evidence
/// for its element type.
fn callback_parameter(signature: &Signature, key: &Key) -> Option<usize> {
    key.public_parameter(signature).or_else(|| {
        let kind = match key {
            Key::Position(_) => Pack::Positional,
            Key::Name(_) => Pack::Named,
            _ => return None,
        };
        signature.parameters.iter().position(|parameter| {
            parameter.pack == Some(kind) && type_pack(parameter, &signature.generics).is_none()
        })
    })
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

/// A candidate can take its operator's configuration default (GEN-6).
fn missing_callback_configuration<'a>(
    signature: &'a Signature,
    public: Option<&Signature>,
) -> Option<&'a Parameter> {
    signature
        .parameters
        .iter()
        .enumerate()
        .find(|(index, parameter)| {
            parameter.configuration
                && !parameter.has_default
                && !public.is_some_and(|public| {
                    public
                        .parameters
                        .iter()
                        .zip(public.candidate_parameters(signature))
                        .any(|(input, slot)| slot == Some(*index) && input.has_default)
                })
        })
        .map(|(_, parameter)| parameter)
}

fn plain_parameter(parameter: &Parameter) -> bool {
    !parameter.var && !parameter.constant && !parameter.reference && parameter.pack.is_none()
}

/// A reflected pack takes the remaining slots after the fixed prefix.
fn takes_input_count(template: &FunctionType, count: usize) -> bool {
    let fixed = template.parameters.len();
    count == fixed || (template.named_pack.is_some() && count > fixed)
}

fn function_type(signature: &Signature, value: bool) -> FunctionType {
    FunctionType {
        value,
        parameters: signature
            .parameters
            .iter()
            .cloned()
            .map(FunctionParameter::Declared)
            .collect(),
        named_pack: None,
        result: signature.result.clone(),
        result_admits_none: matches!(signature.result.as_ref(),
            Some(Type::Parameter { at, .. }) if signature.generics.iter().any(|generic| generic.at == *at && generic.result_only)),
        reference: signature.reference,
    }
}

/// FN-17: a selected candidate reflects the operator's public names and defaults.
pub(super) fn operator_callback_type(
    public: &Signature,
    taken: &Signature,
    value: bool,
) -> FunctionType {
    let mut actual = function_type(taken, value);
    for (parameter, position) in public
        .parameters
        .iter()
        .zip(public.candidate_parameters(taken))
    {
        if let Some(position) = position
            && let FunctionParameter::Declared(input) = &mut actual.parameters[position]
        {
            input.name.clone_from(&parameter.name);
            input.has_default |= parameter.has_default;
        }
    }
    actual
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

/// What a lifted value function reads of an input of type `ty`, where that
/// is another type (GEN-5d): "its value, an `atomic<S>` as its S, a window
/// as the list it reads as".
fn lifted_input(ty: &Type) -> Option<Type> {
    let read = super::fit::hook_payload_type(ty);
    (matches!(
        ty.omission_removed(),
        Type::Atomic(_) | Type::RollingWindow { .. }
    ))
    .then_some(read)
}

/// FN-17's fixed input types, required names and phase. A `ref` mark on
/// either result is no part of its type (FN-16), and is not compared. A
/// value function given where `fn(...)` is expected is lifted there
/// (FN-17a), and takes each input as lifting passes it.
pub(super) fn matches_template(expected: &FunctionType, actual: &FunctionType) -> bool {
    (!expected.value || actual.value)
        && takes_input_count(expected, actual.ordinary_parameters().count())
        && (actual.named_pack.is_none() || expected.named_pack.is_some())
        && expected
            .ordinary_parameters()
            .zip(actual.ordinary_parameters())
            .all(|(input, parameter)| {
                parameter.declared().is_none_or(plain_parameter)
                    && input
                        .name()
                        .is_none_or(|name| Some(name) == parameter.name())
                    && (agree(input.ty(), parameter.ty())
                        || !expected.value
                            && actual.value
                            && lifted_input(input.ty())
                                .is_some_and(|read| agree(&read, parameter.ty())))
            })
        && match (&expected.result, &actual.result) {
            (Some(expected), Some(actual)) => agree(expected, actual),
            (None, None) => true,
            (Some(_), None) => expected.result_admits_none,
            _ => false,
        }
}

/// What a kept lambda's body holds that waits for a part check
/// ([`Typer::body_callbacks`]).
enum Kept {
    /// A function given as a value.
    Callback(Box<Expr>),
    /// A direct call at `at`: only its callee, as its reading made it.
    Call {
        /// Where the call is written.
        at: Location,
        /// The function or operator candidate it selected.
        callee: Callee,
        /// The types of its arguments, which tell its reading from
        /// another of the site (CTRL-12).
        arguments: Vec<Type>,
    },
    /// `==` or `!=` at `at` of a nullable operand: the nullable operand
    /// types, whose payloads are compared (OPS-2).
    Comparison {
        /// Where the comparison is written.
        at: Location,
        /// The nullable operand types, each once.
        nullable: Vec<Type>,
    },
}

/// True where `value` is the literal `null`: a test of presence asks no
/// part's equality (OPS-2).
fn is_null_value(value: &Expr) -> bool {
    matches!(value.kind, ExprKind::Literal(Value::Null))
}

/// True where `inner` lies within `outer`, as a grouped callback's name
/// does within its parentheses.
fn within(inner: Location, outer: Location) -> bool {
    inner.file == outer.file
        && outer.span.start <= inner.span.start
        && inner.span.end <= outer.span.end
}

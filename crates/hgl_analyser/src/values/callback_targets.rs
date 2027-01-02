//! The function a call gives to a function parameter (FN-17, layer 12): a
//! lambda, whose body is read here, or what a name or a reference stands
//! for, which [`super::function_arguments`] checks. Part of the typing pass
//! ([`super`]).

use super::callback_evidence::{CallbackInputs, ReadingFailure};
use super::dependent_packs::PackTypes;
use super::fit::{function_type, operator_callback_type, takes_input_count};
use super::modes::Modes;
use super::read_state::{Expected, Read};
use crate::values::SourceUse;
use crate::values::operands::SourceOperands;
use hgl_diagnostics::{Category, Location};
use std::borrow::Cow;

use super::Typer;
use crate::hir::{AnonymousFunction, AnonymousSpecialization, Callee, ExprKind, ValueCategory};
use crate::program::{DeclarationKind, OperatorRef, Phase, Role};
use crate::types::{FunctionParameter, FunctionType, Type};
use crate::{Detail, codes, error};

impl<'a> Typer<'a> {
    /// The function a call gives to a parameter that takes `template`, with
    /// its type: a lambda, a name or a reference (FN-17). Callers below this
    /// layer pass `Typer::function_argument_with_inputs`, the door (R1).
    pub(super) fn function_target(
        &mut self,
        node: &SourceUse,
        template: &FunctionType,
        inputs: &CallbackInputs<'_>,
    ) -> Option<(Callee, FunctionType)> {
        if node.lambda() {
            // A kept reading goes by the completed template, so one for
            // another candidate's types never stands for it (GEN-34).
            // What is ambiguous stays unresolved, and the reading reports it.
            // A search that the allowance ended has its own report (EXPR-5).
            let completed = match self.reflected_template(node, template, inputs) {
                Ok((completed, _)) => completed,
                Err(ReadingFailure::Limit) => return None,
                Err(_) => Cow::Borrowed(template),
            };
            return self.memoised_callback(node, &completed);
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
                if self.modes.given_functions()
                    && actual.named_pack.is_some()
                    && let Some(given) = self.given_function(local)
                {
                    // GEN-39g.2: placement sees no parameter here.
                    self.results.record_forwarded_call(node.at());
                    return Some(given);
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
            if let Some((module, declaration)) = self.named_callback(node, template.value) {
                if self.env.program.modules[module].declarations[declaration].kind
                    == DeclarationKind::Operator
                {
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
                return self.declared_target(
                    node,
                    &name,
                    (module, declaration),
                    (template, inputs),
                );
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

    /// The function that this instance is given at the parameter `slot`, with
    /// its type (FN-17). A parameter whose type names a pack reflects its
    /// inputs, and only the function given says what they are (GEN-17): a
    /// call that passes the parameter on selects by them (GEN-7).
    fn given_function(&self, slot: usize) -> Option<(Callee, FunctionType)> {
        let program = self.env.program;
        let mut given = self.env.inputs.pack_functions.iter();
        let (_, target) = given.find(|(parameter, _)| *parameter == slot)?;
        if let Callee::Anonymous(function) = target {
            return Some((target.clone(), function.template.clone()));
        }
        let (module, declaration) = target.declaration()?;
        let owner = &program.modules[module];
        let Detail::Callable(signature) = &owner.details[declaration] else {
            return None;
        };
        let map: Vec<_> = (signature.generics.iter())
            .map(|generic| generic.at)
            .zip(target.generics())
            .collect();
        let packs = PackTypes::new(&signature.generics, target.type_packs());
        let taken = packs.signature_in_instance(program, signature, target.generics(), &map);
        let value = owner.declarations[declaration].kind.role() == Some(Role::Value);
        let actual = match target {
            Callee::Candidate { operator, .. }
                if let Detail::Callable(public) =
                    &program.modules[operator.0].details[operator.1] =>
            {
                operator_callback_type(public, &taken, value)
            }
            _ => function_type(&taken, value),
        };
        Some((target.clone(), actual))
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
        let captured = super::lifting::captured_category(&function, |local| {
            self.flow.locals()[local].category
        });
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

    /// FN-7, FN-17a: the place of the anonymous function `function` gives
    /// it its kind, and neither kind is a node. A `const fn` (`value`) is
    /// value code, with no state, no hooks and no capability (FN-1, FN-9).
    /// A `fn` has "a body that is composed where the graph is built, as a
    /// graph's is", which injects `global_state` alone. So each node-only
    /// construct (FN-2) of its own body rejects, at its keyword.
    ///
    /// The phase pass judges what a node or a value function holds, and
    /// what composition or a test holds is judged here. Composition is
    /// where the body being read composes (a graph's, a temporal
    /// callback's, the call an eval takes, TST-5) or the declaration read
    /// is a graph or a stand-in for a body with no phase, a test's:
    /// reading a value callback's body is no longer composition, so a
    /// callback nested in another must still be judged by the body that
    /// holds both. A nested anonymous function's body is its own (FN-14),
    /// and is not walked here.
    pub(super) fn callback_constructs(&mut self, function: &SourceUse, value: bool) {
        let phase = self.env.declaration_phase();
        if !(self.modes.graph() || matches!(phase, None | Some(Phase::Graph)))
            || phase == Some(Phase::Node)
            || matches!(
                self.env.declaration.kind,
                DeclarationKind::Function(Role::Value)
                    | DeclarationKind::Implementation(Role::Value, _)
                    | DeclarationKind::NativeImplementation(Role::Value)
                    | DeclarationKind::NativeCandidateImplementation(Role::Value)
            )
        {
            return;
        }
        function.visit(|node| {
            if node != function && node.lambda() {
                return false;
            }
            let used = node.view().own().used;
            let Some((word, at)) =
                crate::phases::node_only(node.body(), used, self.env.file, !value)
            else {
                return true;
            };
            let word = word.text.as_ref();
            self.results.diagnostics.emit(if value {
                error(
                    Category::Phase,
                    codes::NODE_IN_VALUE_FUNCTION,
                    at,
                    format!(
                        "`{word}` is a node's, and this anonymous function is a `const fn` where \
                         it stands: a value function has no state, no hooks and no capability"
                    ),
                    "FN-9",
                )
            } else {
                error(
                    Category::Phase,
                    codes::NODE_IN_COMPOSITION,
                    at,
                    format!(
                        "`{word}` is a node's, and this anonymous function is a `fn` where it \
                         stands: its body is composed where the graph is built"
                    ),
                    "FN-17",
                )
                .with_note("a node is a declared function: give its name")
            });
            true
        });
    }

    pub(super) fn anonymous_target(
        &mut self,
        node: &SourceUse,
        template: &FunctionType,
        probing_role: bool,
    ) -> Option<(Callee, FunctionType)> {
        self.callback_constructs(node, template.value);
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
        // FN-17: a reflected pack gives no type to an unwritten anonymous
        // input that no argument resolved (`Typer::reflected_template`).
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
                pack_pass_keys: self.anonymous_pass_keys(),
                ..Default::default()
            },
            given: false,
        }));
        Some((callee, actual))
    }

    /// FN-17: reads the anonymous function `node` as a value of
    /// `template`, or reuses a pure reading of it made in the same
    /// context. A pure reading changed nothing, so the one it stands for
    /// may be a trial or the committed read alike.
    pub(super) fn memoised_callback(
        &mut self,
        node: &SourceUse,
        template: &FunctionType,
    ) -> Option<(Callee, FunctionType)> {
        let at = node.site();
        let expected = Expected::Callback(template.clone());
        if let Some((Read::Callback(read), _)) = self.reading(at, &expected, true) {
            return read;
        }
        let Some(context) = self.reading_context() else {
            return self.anonymous_target(node, template, false);
        };
        let read = self.anonymous_target(node, template, false);
        let clean = self.results.diagnostics.len() == context.results.diagnostics;
        // Only a pure reading of a callback is kept: its callers do not
        // say whether they take it back.
        if clean && self.unchanged_since(&context) {
            self.keep_reading(at, expected, context, Read::Callback(read.clone()), clean);
        } else {
            self.drop_reading();
        }
        read
    }
}

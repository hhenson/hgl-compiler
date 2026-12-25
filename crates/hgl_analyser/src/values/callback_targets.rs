//! The function a call gives to a function parameter (FN-17, layer 11): a
//! lambda, whose body is read here, or what a name or a reference stands
//! for, which [`super::function_arguments`] checks. Part of the typing pass
//! ([`super`]).

use super::callback_evidence::CallbackInputs;
use super::fit::takes_input_count;
use super::modes::Modes;
use super::read_state::{Expected, Read};
use crate::values::SourceUse;
use hgl_diagnostics::{Category, Location};

use super::Typer;
use crate::hir::{AnonymousFunction, AnonymousSpecialization, Callee, ExprKind, ValueCategory};
use crate::program::{DeclarationKind, OperatorRef, Phase, Role};
use crate::types::{FunctionParameter, FunctionType, Type};
use crate::{codes, error};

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
        let clean = self.results.diagnostics.len() == context.footprint.results.diagnostics;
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

//! Retain GEN-5 facts while the winning bindings, argument places and
//! source readings are still together. Ranking itself never reads a report.

use super::*;
use crate::selections as out;
use crate::values::forms::Taken;
use crate::values::reports::{Event, identity};
use std::rc::Rc;

impl<'a> Typer<'a> {
    /// Count declarations once, including across alternative readings (R2).
    pub(super) fn observed_admission(
        &mut self,
        operator: OperatorRef,
        candidates: &[Candidate<'a>],
        given: &[Given],
        wanted: &Wanted,
        options: AdmissionOptions<'_>,
    ) -> (Selection<'a>, usize) {
        if self.results.reports.is_none() {
            return (
                self.admit_candidates(operator, candidates, given, wanted, options),
                0,
            );
        }
        let admitted = RefCell::new(HashSet::new());
        let options = AdmissionOptions {
            admitted: Some(&admitted),
            ..options
        };
        let selection = self.admit_candidates(operator, candidates, given, wanted, options);
        // Ordinary selection stops as soon as a whole or i64 reading
        // settles the call. A5 still admits candidates that would lose
        // at R1, R3 or R4. Check only skipped alternatives, with a private
        // reader so the report spends no allowance and emits no diagnostic.
        if !options.requirement_probe
            && admitted.borrow().len() < candidates.len()
            && given.iter().any(|arg| {
                arg.reads_child()
                    || is_integer_literal(&arg.value)
                    || arg.by_place
                    || matches!(arg.ty(), Type::Nullable(_) | Type::Result { .. })
            })
        {
            self.count_alternatives(operator, candidates, given, wanted, options);
        }
        // GEN-5 A1 and FN-17: include visible declarations filtered out
        // by phase or callback shape before the remaining admission steps.
        let visible =
            self.selection
                .candidates(self.env.program, operator, true, self.env.test_candidates);
        (selection, visible.len() - admitted.into_inner().len())
    }

    // Keep the private reader off the stack of an ordinary call.
    fn count_alternatives(
        &self,
        operator: OperatorRef,
        candidates: &[Candidate<'a>],
        given: &[Given],
        wanted: &Wanted,
        options: AdmissionOptions<'_>,
    ) {
        let Some(admitted) = options.admitted else {
            return;
        };
        let selecting = RefCell::default();
        let mut diagnostics = hgl_diagnostics::Diagnostics::new();
        let mut probe = Typer::from_env((*self.env).clone(), &selecting, &mut diagnostics);
        probe.flow = self.flow.clone();
        probe.modes = self.modes.clone();
        for candidate in candidates {
            if admitted.borrow().contains(&(candidate.0, candidate.1)) {
                continue;
            }
            let mark = probe.mark();
            probe.with_call_requirements(
                operator,
                given,
                wanted,
                self.construct,
                |reader, frame| {
                    reader.admit_reading(
                        operator,
                        CandidateGroup::all(std::slice::from_ref(candidate)),
                        given,
                        wanted,
                        AdmissionOptions { frame, ..options },
                    )
                },
            );
            probe.take_back(mark, false);
        }
    }

    /// Called after deferrals, before post-selection checks such as call.role.
    pub(in crate::values) fn report_decision(
        &self,
        at: Location,
        operator: OperatorRef,
        wanted: &Wanted,
        given: &[Given],
        choices: &[Chosen],
        excluded: usize,
    ) {
        let Some(reports) = self.results.reports else {
            return;
        };
        let requested = wanted
            .place
            .filter(|ty| whole(ty))
            .map(|ty| out::Requested {
                ty: ty.clone(),
                written: wanted.explicit_result,
            });
        let outcome = self.report_outcome(operator, given, choices, excluded);
        reports.push(Event::Decision(
            at,
            self.env.test_candidates,
            Rc::new((requested, outcome)),
        ));
    }

    pub(in crate::values) fn report_outcome(
        &self,
        operator: OperatorRef,
        given: &[Given],
        choices: &[Chosen],
        excluded: usize,
    ) -> out::Outcome {
        if let [chosen] = choices
            && !chosen.ambiguous_reads
            && chosen.ambiguous_literal.is_none()
        {
            return out::Outcome::Selected(Box::new(
                self.selected_report(operator, given, chosen, excluded),
            ));
        }
        out::Outcome::Rejected {
            code: if choices.is_empty() {
                codes::OPERATOR_NO_CANDIDATE
            } else {
                codes::OPERATOR_AMBIGUOUS
            },
            tied: choices
                .iter()
                .map(|chosen| candidate(self.env.program, chosen))
                .collect(),
            not_admitted: excluded,
        }
    }

    fn selected_report(
        &self,
        operator: OperatorRef,
        given: &[Given],
        chosen: &Chosen,
        not_admitted: usize,
    ) -> out::Selected {
        let program = self.env.program;
        let Detail::Callable(public) =
            &program.modules[operator.module].details[operator.declaration]
        else {
            unreachable!("an admitted operator has a signature")
        };
        let candidate = candidate(program, chosen);
        let declared = chosen.declared;
        // GEN-6: the public order need not be the configuration's order
        // in the implementation. Append the implementation's own options.
        let slots: Vec<_> = public.candidate_parameters(declared).flatten().collect();
        let order = slots
            .iter()
            .copied()
            .chain((0..declared.parameters.len()).filter(|slot| !slots.contains(slot)));
        let parameters: Vec<_> = order
            .enumerate()
            .map(|(position, slot)| {
                let parameter = &declared.parameters[slot];
                let public = public.parameters.get(position);
                let arguments: Vec<_> = given
                    .iter()
                    .zip(&chosen.bound)
                    .filter_map(|(argument, &place)| {
                        if place.parameter() != Some(slot) {
                            return None;
                        }
                        let expected = parameter_type(&chosen.taken, &chosen.type_packs, place)?;
                        Some(self.argument_report(chosen, given, slot, argument, expected))
                    })
                    .collect();
                let pack = parameter
                    .pack
                    .map(|_| pack_bounds(parameter, &declared.generics, None));
                out::Parameter {
                    name: public.unwrap_or(parameter).name.clone(),
                    option: public.is_none(),
                    declared: parameter.ty.clone(),
                    bound: chosen.taken.parameters[slot].ty.clone(),
                    through: if matches!(parameter.ty, Type::Parameter { .. }) {
                        out::Through::Variable
                    } else if names_parameter(&parameter.ty) {
                        out::Through::Pattern
                    } else {
                        out::Through::Concrete
                    },
                    pack,
                    supplied: if !arguments.is_empty() {
                        out::Supplied::Argument
                    } else if pack.is_some() {
                        out::Supplied::EmptyPack
                    } else {
                        out::Supplied::Default
                    },
                    arguments,
                }
            })
            .collect();
        let lifted = self.modes.graph
            && candidate.role == Role::Value
            && !declared.parameters.iter().any(|p| p.var)
            && parameters
                .iter()
                .flat_map(|p| &p.arguments)
                .any(|argument| argument.connection);
        out::Selected {
            candidate,
            lifted,
            generics: generics(chosen),
            result: out::Output {
                declared: declared.result.clone(),
                given: chosen.taken.result.clone(),
                reads: chosen.success.iter().map(|_| out::Read::Success).collect(),
            },
            parameters,
            not_admitted,
        }
    }

    fn argument_report(
        &self,
        chosen: &Chosen,
        given: &[Given],
        slot: usize,
        argument: &Given,
        expected: &Type,
    ) -> out::Argument {
        let value = &argument.value;
        let actual = argument.ty();
        let contextual = not_null(Some(expected)).unwrap_or(expected);
        // TYPE-8: an any slot supplies no aggregate context. Its operand
        // keeps the type it had before widening, also inside a pack.
        let contextual = if matches!(contextual, Type::Scalar(Scalar::Any)) {
            actual
        } else {
            contextual
        };
        // The settled parameter (including the pack entry) carries the
        // interpretation, even when the initial, untyped read was taken back.
        let reading = argument.operand(self.env.program).and_then(|node| {
            node.ungrouped().aggregate()?;
            match contextual {
                Type::List { .. } => Some(out::Reading::List),
                Type::Set(_) => Some(out::Reading::Set),
                Type::Dict { .. } => Some(out::Reading::Dict),
                Type::Tuple(_) => Some(out::Reading::Tuple),
                _ => None,
            }
        });
        let ty = if reading.is_some() && argument.by_place || !whole(actual) {
            contextual
        } else {
            actual
        };
        let reads = match self.taken(expected, ty) {
            Some(Taken::Value) => vec![out::Read::ResultValue],
            Some(Taken::Nullable) => vec![out::Read::ResultNullable],
            Some(Taken::Read) => vec![out::Read::NullableValue],
            Some(Taken::ValueRead) => vec![out::Read::ResultValue, out::Read::NullableValue],
            None => Vec::new(),
        };
        use out::Widening::*;
        let widening = if let Type::Function(template) = expected {
            if template.result.is_none()
                && matches!(actual, Type::Function(f) if f.result.is_some())
            {
                Some(FunctionResult)
            } else if widened_callback_input(chosen, given, slot, template)
                || chosen.inferred_inputs.as_ref().is_some_and(|inputs| {
                    inputs.slot == slot
                        && inputs
                            .supplied
                            .iter()
                            .any(|input| matches!(input, Some(InputMatch::Widened(_))))
                })
            {
                Some(FunctionInput)
            } else {
                None
            }
        } else if is_integer_literal(value)
            && accepts_float(expected)
            && argument.explicit.is_none()
        {
            Some(LiteralF64)
        } else if !reads.is_empty() {
            None
        } else if reading == Some(out::Reading::List)
            && matches!(expected, Type::List { size: None, .. })
        {
            Some(ListExtent)
        } else if self.argument_widening(argument, expected, false) == Some(true) {
            match expected {
                Type::Scalar(Scalar::Any) => Some(Any),
                Type::Nullable(_) => Some(Nullable),
                Type::Delta(_) => Some(DeltaNullable),
                _ => Some(Parent),
            }
        } else {
            None
        };
        out::Argument {
            at: value.at,
            name: argument.key.name().map(str::to_owned),
            ty: ty.clone(),
            connection: self.modes.graph && self.category(value) == hir::ValueCategory::Connection,
            taken: widening.map_or(out::Taken::Exact, out::Taken::Widened),
            reads,
            reading,
        }
    }
}

// GEN-5m: in addition to reflected inputs, a fixed callback input can
// share its variable with an ordinary argument (as in callback_match).
fn widened_callback_input(
    chosen: &Chosen,
    given: &[Given],
    slot: usize,
    template: &FunctionType,
) -> bool {
    let Type::Function(written) = &chosen.declared.parameters[slot].ty else {
        return false;
    };
    written
        .ordinary_parameters()
        .zip(template.ordinary_parameters())
        .any(|(declared, actual)| {
            matches!((declared.ty(), actual.ty()), (Type::Nullable(inner), Type::Nullable(payload))
            if callback_input_from_arguments(chosen, given, inner)
                && given.iter().any(|arg| !arg.by_function && arg.ty() == payload.as_ref()))
        })
}

fn candidate(program: &Program, chosen: &Chosen) -> out::Candidate {
    let module = &program.modules[chosen.module];
    let declaration = &module.declarations[chosen.declaration];
    out::Candidate {
        identity: identity(module, declaration),
        signature: chosen.declared.clone(),
        role: declaration.kind.role().expect("a candidate has a role"),
        native: matches!(
            declaration.kind,
            crate::DeclarationKind::NativeCandidate(..)
        ),
    }
}

fn generics(chosen: &Chosen) -> Vec<out::Generic> {
    chosen
        .declared
        .generics
        .iter()
        .enumerate()
        .map(|(index, parameter)| {
            let bound = if let Some(pack) = chosen
                .type_packs
                .iter()
                .find(|pack| pack.parameter == index)
            {
                out::Binding::Pack(
                    pack.types
                        .iter()
                        .enumerate()
                        .map(|(i, ty)| {
                            let key = match pack.keys.get(i) {
                                Some(hir::PackKey::Name(name)) => Some(name.clone()),
                                _ => None,
                            };
                            (key, ty.clone())
                        })
                        .collect(),
                )
            } else if matches!(parameter.kind, GenericKind::Pack { .. }) {
                out::Binding::Pack(Vec::new())
            } else {
                match chosen.generics.get(index) {
                    Some(Argument::Type(ty)) => out::Binding::Type(Some(ty.clone())),
                    Some(Argument::Constant(value)) => out::Binding::Value(value.text.clone()),
                    Some(Argument::NoResult) | None => out::Binding::Type(None),
                }
            };
            out::Generic {
                name: parameter.name.clone(),
                bound,
            }
        })
        .collect()
}

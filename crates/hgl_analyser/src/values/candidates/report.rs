//! Retain GEN-5 facts while the winning bindings, argument places and
//! source readings are still together. Ranking itself never reads a report.

use super::*;
use crate::selections as out;
use crate::values::Written;
use crate::values::call_terms::CallKeys;
use crate::values::call_terms::GivenTerms;
use crate::values::forms::Taken;
use crate::values::lifting::{join_categories, no_else_type};
use crate::values::read_results::Event;
use crate::values::reports::identity;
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
        if self.results.reports().is_none() {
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
        let visible = self.selection.candidates(
            self.env.program,
            self.env.declaration,
            operator,
            true,
            self.env.test_candidates,
        );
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
        // GEN-5b: a private diagnostic probe must not count a
        // changing candidate as admitted on a connection.
        let lifting =
            options.template_role.is_none() && self.excludes_changing(candidates, given).is_some();
        let skipped = candidates
            .iter()
            .filter(|of| !lifting || !self.cannot_lift(of))
            .filter(|of| !admitted.borrow().contains(&(of.0, of.1)));
        self.judge_apart(operator, skipped, (given, wanted), options, |_, _| {});
    }

    /// Judges each of `candidates` as the only one of the call, and gives
    /// `judged` what its admission selects. A private reader does it: it
    /// spends no allowance of the call and emits no diagnostic. The
    /// candidates of one call of this share the reader and its allowance.
    pub(super) fn judge_apart<'c>(
        &self,
        operator: OperatorRef,
        candidates: impl Iterator<Item = &'c Candidate<'a>>,
        (given, wanted): (&[Given], &Wanted),
        options: AdmissionOptions<'_>,
        mut judged: impl FnMut(&Candidate<'a>, &Selection<'_>),
    ) where
        'a: 'c,
    {
        // GEN-5: the private reader still shares the program. It must not
        // spend the caller's witness paths.
        let _apart = crate::program::WitnessAllowance::enter(self.env.program);
        let selecting = RefCell::default();
        let mut diagnostics = hgl_diagnostics::Diagnostics::new();
        let mut probe = Typer::from_env((*self.env).clone(), &selecting, &mut diagnostics);
        probe.flow = self.flow.clone();
        probe.modes = self.modes.clone();
        for candidate in candidates {
            let mark = probe.mark();
            let (selection, _) = probe.with_call_requirements(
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
            judged(candidate, &selection);
        }
    }

    /// Called after deferrals, before post-selection checks such as call.role.
    pub(in crate::values) fn report_decision(
        &self,
        (at, role): (Location, Option<Role>),
        operator: OperatorRef,
        wanted: &Wanted,
        given: &[Given],
        choices: &[Chosen],
        excluded: usize,
    ) {
        let Some(reports) = self.results.reports() else {
            return;
        };
        let requested = wanted
            .place
            .filter(|ty| whole(ty))
            .map(|ty| out::Requested {
                ty: ty.clone(),
                written: wanted.explicit_result,
            });
        let outcome = self.report_outcome(operator, given, choices, excluded, role);
        reports.push(Event::Decision(
            at,
            self.env.test_candidates,
            Rc::new((requested, outcome)),
        ));
    }

    /// `role` is the one a template or a rule fixes for the call (FN-17,
    /// FMT-5); the operands say it elsewhere (GEN-5o).
    pub(in crate::values) fn report_outcome(
        &self,
        operator: OperatorRef,
        given: &[Given],
        choices: &[Chosen],
        excluded: usize,
        role: Option<Role>,
    ) -> out::Outcome {
        // A tie is one whether or not a default of the tied fails (GEN-2d).
        let fails = matches!(choices, [chosen] if chosen.default.failed.is_some());
        if let [chosen] = choices
            && !chosen.ambiguous_reads
            && chosen.ambiguous_literal.is_none()
            && !fails
        {
            return out::Outcome::Selected(Box::new(
                self.selected_report(operator, given, chosen, excluded, role),
            ));
        }
        out::Outcome::Rejected {
            code: if fails {
                codes::GENERIC_ARGUMENT_CONSTANT
            } else if choices.is_empty() {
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
        role: Option<Role>,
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
                let known = public.is_some_and(|public| {
                    public.ty == parameter.ty && !names_parameter(&public.ty)
                });
                let arguments: Vec<_> = given
                    .iter()
                    .zip(&chosen.bound)
                    .filter_map(|(argument, &place)| {
                        if place.parameter() != Some(slot) {
                            return None;
                        }
                        let expected = parameter_type(&chosen.taken, &chosen.type_packs, place)?;
                        Some(self.argument_report(
                            chosen,
                            given,
                            (place, known),
                            argument,
                            expected,
                        ))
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
        let lifted = self.modes.graph()
            && candidate.role == Role::Value
            && !declared.parameters.iter().any(|p| p.var)
            && parameters
                .iter()
                .flat_map(|p| &p.arguments)
                .any(|argument| argument.connection);
        out::Selected {
            candidate,
            lifted,
            core_slice: self.slices_a_row(operator, public, given),
            preferred: role.or_else(|| self.preferred_role(given)),
            generics: self.generics_report(given, chosen),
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
        // What the candidate gives it to, and whether the operator itself
        // declares that with the same concrete type.
        (place, known): (Place, bool),
        argument: &Given,
        expected: &Type,
    ) -> out::Argument {
        let value = &argument.value;
        let actual = argument.ty();
        // TYPE-14: null is typed by the entire nullable place. A written
        // aggregate instead takes its shape before TYPE-16 widening.
        let operand = argument.operand(self.env.program);
        let contextual = if operand.is_some_and(|node| node.null()) {
            expected
        } else {
            not_null(Some(expected)).unwrap_or(expected)
        };
        let aggregate = operand.and_then(|node| node.ungrouped().aggregate());
        let payload = aggregate.and_then(|_| crate::values::fit::delta_payload(contextual));
        let contextual = payload.as_ref().unwrap_or(contextual);
        // TYPE-8: an any slot supplies no aggregate context. Its operand
        // keeps the type it had before widening, also inside a pack.
        let contextual = if matches!(contextual, Type::Scalar(Scalar::Any)) {
            actual
        } else {
            contextual
        };
        // The settled parameter (including the pack entry) carries the
        // interpretation, even when the initial, untyped read was taken back.
        let reading = aggregate.and(match contextual {
            Type::List { .. } => Some(out::Reading::List),
            Type::Set(_) => Some(out::Reading::Set),
            Type::Dict { .. } => Some(out::Reading::Dict),
            Type::Tuple(_) => Some(out::Reading::Tuple),
            _ => None,
        });
        let ty = if reading.is_some() && argument.by_place || !whole(actual) {
            contextual
        } else {
            actual
        };
        // ERR-12, ERR-15: GEN-5d compares the payload after reads with
        // the destination. A child can still widen to its parent there.
        let (reads, payload) = match (self.taken(expected, ty), ty) {
            (Some(Taken::Value), Type::Result { value, .. }) => {
                (vec![out::Read::ResultValue], value.as_ref())
            }
            (Some(Taken::Nullable), Type::Result { value, .. }) => {
                (vec![out::Read::ResultNullable], value.as_ref())
            }
            (Some(Taken::Read), Type::Nullable(value)) => {
                (vec![out::Read::NullableValue], value.as_ref())
            }
            (Some(Taken::ValueRead), Type::Result { value, .. }) => (
                vec![out::Read::ResultValue, out::Read::NullableValue],
                not_null(Some(value)).unwrap_or(value),
            ),
            _ => (Vec::new(), ty),
        };
        use out::Widening::*;
        let widening = if let Type::Function(template) = expected {
            if template.result.is_none()
                && (matches!(actual, Type::Function(f) if f.result.is_some())
                    || place.parameter().is_some_and(|slot| {
                        chosen.valued_anonymous_parameters.contains(&slot)
                            || self.discards_anonymous_result(argument, template)
                    }))
            {
                Some(FunctionResult)
            } else if place.parameter().is_some_and(|slot| {
                self.widened_callback_input(chosen, given, slot, argument, template)
            }) || chosen.inferred_inputs.as_ref().is_some_and(|inputs| {
                Some(inputs.slot) == place.parameter()
                    && inputs
                        .supplied
                        .iter()
                        .any(|input| matches!(input, Some(InputMatch::Widened(_))))
            }) {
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
            self.widens(payload, contextual).then_some(Parent)
        } else if reading == Some(out::Reading::List)
            && matches!(expected, Type::List { size: None, .. })
        {
            Some(ListExtent)
        } else if self.argument_widening(argument, expected, false) == Some(true) {
            match expected {
                Type::Scalar(Scalar::Any) => Some(Any),
                Type::Nullable(_) => Some(Nullable),
                Type::Delta(of) if matches!(**of, Type::Tuple(_)) => Some(TupleDelta),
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
            connection: self.modes.graph()
                && self.category(value) == hir::ValueCategory::Connection,
            taken: widening.map_or(out::Taken::Exact, out::Taken::Widened),
            reads,
            reading,
            as_it_is: self.taken_as_it_is(argument, expected, known),
        }
    }

    /// GEN-5o: the role the ranking prefers for these operands, where an
    /// unsettled one cannot change it.
    fn preferred_role(&self, given: &[Given]) -> Option<Role> {
        let operands = given
            .iter()
            .map(|given| self.category(&given.value))
            .fold(hir::ValueCategory::Value, join_categories);
        let composing = self.modes.graph();
        (!composing || operands != hir::ValueCategory::Unsettled)
            .then(|| preferred_call_role(composing, [operands]))
    }

    /// Each generic parameter with what it is bound to. The argument of a value
    /// option is judged as a parameter's is (GEN-5e, GEN-5h, GEN-5l).
    fn generics_report(&self, given: &[Given], chosen: &Chosen) -> Vec<out::Generic> {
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
                let place = Place::Generic(index);
                let argument = given
                    .iter()
                    .zip(&chosen.bound)
                    .find(|(_, bound)| **bound == place)
                    .and_then(|(argument, _)| {
                        let expected =
                            argument_place_type(&chosen.taken, &chosen.type_packs, place)?;
                        let report =
                            self.argument_report(chosen, given, (place, false), argument, expected);
                        let GenericKind::Value(declared) = &parameter.kind else {
                            return None;
                        };
                        Some((declared.clone(), report))
                    });
                out::Generic {
                    name: parameter.name.clone(),
                    bound,
                    given: argument,
                }
            })
            .collect()
    }
}

impl Typer<'_> {
    /// FN-17, GEN-5m.1: a resultless trial can discard the value before
    /// either the public read or the selected reading records its type.
    /// Keep the selected inputs and let the body supply the result.
    fn discards_anonymous_result(&self, argument: &Given, template: &FunctionType) -> bool {
        let Some(node) = argument.node.as_ref().filter(|_| argument.by_function) else {
            return false;
        };
        if !matches!(node.ungrouped().term(), Term::Lambda { result: None, .. }) {
            return false;
        }
        self.callback_gives_value(node, template.clone())
    }

    /// FN-17: allow result inference, then require a value in the reading.
    fn callback_gives_value(&self, node: &SourceUse, mut valued: FunctionType) -> bool {
        valued.result = Some(Type::Unknown);
        valued.result_admits_none = true;
        self.callback_fits(node, &valued)
    }

    /// GEN-5m.2: the shared variable can belong to the rival alone.
    /// For a concrete input, check whether this callback can actually
    /// take the supplied type. A fixed nullable annotation cannot.
    fn widened_callback_input(
        &self,
        chosen: &Chosen,
        given: &[Given],
        slot: usize,
        argument: &Given,
        template: &FunctionType,
    ) -> bool {
        let Type::Function(written) = &chosen.declared.parameters[slot].ty else {
            return false;
        };
        let inputs = template.parameters.iter().enumerate().filter(|(_, input)| {
            input
                .declared()
                .is_none_or(|parameter| !parameter.configuration)
        });
        let mut supplied = Vec::new();
        for (declared, (index, actual)) in written.ordinary_parameters().zip(inputs) {
            let types = (declared.ty(), actual.ty());
            let (Type::Nullable(inner), Type::Nullable(payload)) = types else {
                continue;
            };
            // The rival can bind its variable inside a structured argument.
            let matches = |part: &Type| part == payload.as_ref();
            if !given
                .iter()
                .any(|arg| !arg.by_function && arg.ty().any_part(&matches, &|_| false))
            {
                continue;
            }
            if callback_input_from_arguments(chosen, given, inner) {
                return true;
            }
            supplied.push((index, payload.as_ref()));
        }
        let Some(node) = argument.node.as_ref().filter(|_| argument.by_function) else {
            return false;
        };
        // GEN-5m.2 compares inputs. The result may depend on those inputs,
        // so also let the callback determine it under the new reading.
        let fits = |plain: FunctionType| {
            self.callback_fits(node, &plain)
                || plain.result.is_some() && self.callback_gives_value(node, plain)
        };
        for &(index, payload) in &supplied {
            let mut plain = template.clone();
            *plain.parameters[index].ty_mut() = payload.clone();
            if fits(plain) {
                return true;
            }
        }
        // Repeated variables can require several inputs to change together.
        if supplied.len() < 2 {
            return false;
        }
        let mut plain = template.clone();
        for (index, payload) in supplied {
            *plain.parameters[index].ty_mut() = payload.clone();
        }
        fits(plain)
    }

    /// FN-17: a valid resultless reading alone cannot establish that
    /// another candidate could keep a result.
    fn callback_fits(&self, node: &SourceUse, template: &FunctionType) -> bool {
        self.report_probe(|reader| {
            let value = reader.ranking_callback(node, template, &CallbackInputs::default());
            let Type::Function(actual) = value.ty else {
                return false;
            };
            !reader.results.diagnostics.has_errors()
                && (actual.result.is_some() || template.result.is_none())
        })
    }

    /// Read in isolation. Roll back shared program state too, including
    /// requirement uses and reported parts. A contextual literal can
    /// report errors on its own, so the caller decides what counts.
    pub(in crate::values) fn report_probe<T>(&self, read: impl FnOnce(&mut Typer<'_>) -> T) -> T {
        let _apart = self.env.program.read_apart();
        let selecting = RefCell::default();
        let mut diagnostics = hgl_diagnostics::Diagnostics::new();
        let mut reader = Typer::from_env((*self.env).clone(), &selecting, &mut diagnostics);
        reader.flow = self.flow.clone();
        reader.modes = self.modes.clone();
        let mark = reader.mark();
        let answer = read(&mut reader);
        reader.take_back(mark, false);
        answer
    }

    /// Whether `expected`, which takes `argument` with no widening and no
    /// read, is the type it has on its own. A candidate for another could
    /// outrank the one that takes it so: a list before a set (GEN-5g), an
    /// `i64` before an `f64` in a literal (GEN-5h), the size a list has
    /// (GEN-5n). Where the call or the operator declares the type itself,
    /// `known`, its collections are what brackets are read as for every
    /// candidate (EXPR-9). Only [`crate::open_calls`] asks.
    fn taken_as_it_is(&self, argument: &Given, expected: &Type, known: bool) -> bool {
        let Some(node) = argument.operand(self.env.program) else {
            return true;
        };
        if !self.observes_every_call() || matches!(expected, Type::Function(_)) {
            return true;
        }
        if node.ungrouped().aggregate().is_none() {
            let ty = argument.ty();
            return !whole(ty) || ty == expected;
        }
        let known = known || argument.explicit.as_ref().is_some_and(whole);
        self.report_probe(|reader| reader.reads_alone_as(node, expected, known))
    }

    /// EXPR-8, EXPR-9: whether `node`, with nothing expected of it, is of
    /// the type `ty`, or brackets of the collection that is `known`. A part
    /// that takes its type from its place can tie across enums, but a
    /// contextual member still widens at a nullable entry (GEN-5l.6).
    fn reads_alone_as(&mut self, node: Written<'_>, ty: &Type, known: bool) -> bool {
        use crate::body::terms::Aggregate::{Braces, Product, Sequence};
        let node = node.ungrouped();
        let Some(written) = node.aggregate() else {
            if node.null() {
                return true;
            }
            let value = self.read_source(&node.retain(), None);
            if let Type::Nullable(payload) = ty
                && exact::writes_member(node)
                && !self.member_already_nullable(&value, payload)
                && self.placed_widening(&value, ty, false, true) == Some(true)
            {
                return false;
            }
            return !whole(&value.ty) || value.ty == *ty;
        };
        // `zip` ends with the shorter: one part for an element, two for an
        // entry `key: value`.
        let mut parts = |node: Written<'_>, types: &[&Type]| {
            node.entries()
                .zip(types)
                .all(|(part, ty)| self.reads_alone_as(part, ty, known))
        };
        match (written, ty) {
            // TYPE-5: only a schema known apart from the candidates makes
            // braces a construction, so it is the same for each of them.
            (Braces, Type::Named { .. }) => true,
            (Product, Type::Tuple(types)) => parts(node, &types.iter().collect::<Vec<_>>()),
            (Sequence, Type::List { element, size }) if size.is_some() => node
                .entries()
                .all(|part| self.reads_alone_as(part, element, known)),
            (Sequence | Braces, Type::Set(element)) if known || written == Braces => node
                .entries()
                .all(|part| self.reads_alone_as(part, element, known)),
            (Sequence | Braces, Type::Dict { key, value }) if known || written == Braces => {
                node.entries().all(|entry| parts(entry, &[key, value]))
            }
            _ => false,
        }
    }

    /// CTRL-10, CTRL-13: without its enum, a member has unknown type and
    /// `nullable(Unknown)` stays unknown. Check the branch values for null
    /// and use the enum payload to classify a missing else in a graph.
    fn member_already_nullable(&self, value: &Expr, payload: &Type) -> bool {
        if matches!(value.ty, Type::Nullable(_))
            || matches!(value.kind, ExprKind::Literal(hir::Value::Null))
        {
            return true;
        }
        if let ExprKind::If {
            condition,
            then,
            otherwise: None,
            ..
        } = &value.kind
        {
            if !self.modes.graph() {
                return true;
            }
            let selects = self.category(condition);
            let ty = no_else_type(payload.clone(), selects, self.category(then));
            if matches!(ty, Type::Nullable(_)) {
                return true;
            }
        }
        value.kind.branch_values().is_some_and(|branches| {
            branches
                .into_iter()
                .any(|branch| self.member_already_nullable(branch, payload))
        })
    }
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

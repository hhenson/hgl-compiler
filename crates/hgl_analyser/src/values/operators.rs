//! A call of an operator, by its name or where a symbol stands for it:
//! the output it requests, its arguments as they are written, and the
//! operator's value candidates (GEN-5, GEN-6, EXPR-2). Part of the typing
//! pass ([`super`]); the candidate is selected in [`super::candidates`].

mod operand_reading;
mod selection;
mod written_arguments;

pub(super) use operand_reading::non_literal_type;
use operand_reading::types_literals;
use written_arguments::{lambda_kinds, public_function};

use super::braces::{
    AsWritten, bracket_evidence, contains_braced_literal, contains_field_literal,
    settles_field_schemas, supplies_field_schema,
};
use super::call_terms::{OperatorOptions, options_of};
use super::candidates::{
    Chosen, DependentCallback, DictionaryFallback, Given, Key, Settled, contains_sequence,
    typed_by_place, undecided, unreadable,
};
use super::modes::Modes;
use super::requests::{
    OutputInputs, PlaceBinding, Requested, Unfit, each_public_input, from_place, output_parameter,
    public_inputs,
};
use crate::program_tables::LiftedPlace;
pub(super) use crate::program_tables::ReflectedCall;
use crate::services::{callable_value_pattern, callable_value_patterns};
use crate::values::call_terms::{CallKeys, GivenTerms};
use crate::values::candidates::GivenOperands;
use crate::values::operands::SourceOperands;
use std::collections::HashSet;

use super::SourceUse;
use super::operands::Read;
use crate::body::{TokenSite, terms::CoreName};
use hgl_diagnostics::{Category, Diagnostic, Location, Severity};

use super::call_terms::Wanted;
use super::callback_evidence::{CallbackEvidence, CallbackInputs, arguments_reach_unwritten};
use super::dependent_packs::{PackTypes, callback_slot, dependent_slot, pack_exclusions, reflects};
use super::expressions::ExpressionFit;
use super::fit::{
    accepts_float, aggregate_pattern, fitted_input_pattern, has_any_slot, is_integer_literal,
    no_context, open, placed, whole,
};
use super::held::null_is_omission;
use super::inference::{ExplicitGenerics, generic_value_place, mentions, tuple_pack_bindings};
use super::lifting::{contextual_type_is_pending, walk_settling};
use super::operands::argument_place;
use super::operands::{ungrouped, written_null};
use super::requirements::cycle_reported;
use super::slice_constants::Part;
use super::slots::Takes;
use super::unification::atomic_result_input;
use super::{Candidate, Typer, Written};
use crate::declared::{agree, names_parameter, substitute_within};
use crate::hir::{self, Callee, Expr, ExprKind, Form, ValueCategory};
use crate::program::{DeclarationKind, DependentPack, OperatorRef, Program};
use crate::substitution::Specialization;
use crate::type_facts::mentions_any;
use crate::types::{
    Argument, CallArguments, Constant, ConstantValue, Detail, FunctionType, GenericKind, NamedKind,
    Pack, Scalar, Signature, Type,
};
use crate::{codes, error};

/// Public input evidence known before candidate matching (GEN-2, TYPE-5).
struct OperatorContext<'a> {
    generics: Option<&'a [Option<Argument>]>,
    /// The generic arguments the call writes, for the inputs whose types
    /// they fix where `generics` is not known (GEN-8).
    said: &'a [Option<Argument>],
    brace_schemas: &'a [Option<Type>],
    /// GEN-2b: where a written input fit failure belongs in the committed read.
    call_at: Option<Location>,
    probing_callback: bool,
    /// One for each of the operator's parameters ([`lambda_kinds`]).
    lambda_kinds: &'a [LambdaKind],
}

/// The kind an anonymous function takes where the operator declares a
/// function type that reflects a pack (FN-17a, GEN-6c, GEN-6j). The
/// function is read once for the pack before a candidate is selected, and
/// each candidate may take it as `const fn(...)` or as `fn(...)`.
#[derive(Clone, Copy, Default, PartialEq)]
enum LambdaKind {
    /// The kind the operator's own function type writes.
    #[default]
    Public,
    /// Every candidate takes a `const fn(...)`.
    Value,
    /// The candidates differ: each reads the function as its own kind.
    Each,
}

/// A deferred named call's arguments and its place as written in the
/// generic body. Requirement matching still uses that source place.
#[derive(Clone, Copy)]
pub(super) struct ReplayedCall<'a> {
    pub(super) arguments: &'a [hir::Argument],
    pub(super) contextual: &'a [bool],
    pub(super) source_expected: Option<&'a Type>,
}

/// Whether a named operator can select its candidate with the current inputs.
pub(super) enum OperatorRead<'a> {
    Source,
    /// FN-19: read the written arguments while a computed spread awaits its keys.
    BeforeSpread,
    /// CORE-11: each spread's entries supposed, for one case of the call
    /// (`values::open_cases`): where the spread is written, and the entry.
    Supposed(&'a [(SourceUse, Expr)]),
    /// GEN-7: a graph operand has acquired its instance type.
    Replay(ReplayedCall<'a>),
}

/// A named call of an operator, as each phase of its reading takes it
/// ([`Typer::call_operator_with`]).
#[derive(Clone, Copy)]
struct OperatorCall<'c, 'a> {
    /// The operator's name as the call writes it.
    name: &'c TokenSite,
    /// The call's argument list.
    list: &'c SourceUse,
    operator: OperatorRef,
    /// The operator's public signature.
    public: &'a Signature,
    /// The type the call's place expects.
    expected: Option<&'c Type>,
    /// What the call writes for the operator's generic parameters.
    generics: Option<&'c CallArguments>,
    /// FN-19: true while a computed spread awaits its keys.
    before_spread: bool,
    /// The entries supposed of the spreads ([`OperatorRead::Supposed`]).
    supposed: Option<&'c [(SourceUse, Expr)]>,
    /// GEN-7: the readings an instance settles the call with.
    replay: Option<ReplayedCall<'c>>,
}

/// Expansion settings while binding arguments.
struct OperatorSpread<'a> {
    named_spread: Option<Location>,
    before_spread: bool,
    supposed: Option<&'a [(SourceUse, Expr)]>,
}

/// Whether the operator's own signature `public`, or that of one of its
/// `candidates`, says something of a callback before a call gives arguments.
fn has_callback_evidence(
    program: &Program,
    (operator, public): (OperatorRef, &Signature),
    candidates: &[Candidate<'_>],
) -> bool {
    std::iter::once((operator.module, operator.declaration, public))
        .chain(candidates.iter().copied())
        .any(|candidate| {
            !CallbackEvidence::from_callables(program, [(candidate, &[][..], &[][..])]).is_empty()
        })
}

/// What a named call asks of an operator before its arguments are read.
struct PublicRequest<'c, 'a> {
    /// The whole named pack recognized with this operator's options.
    named_spread: Option<Location>,
    /// The call, its place as the public signature takes it.
    call: OperatorCall<'c, 'a>,
    /// The operator's value candidates.
    candidates: Vec<Candidate<'a>>,
    /// How many diagnostics there were before the call's own.
    reported: usize,
    /// The parameter a pack is declared for, for a callback (FN-8).
    dependent: Option<usize>,
    /// The operator as [`Typer::read_operator_arguments`] takes it.
    signature: (OperatorRef, &'a Signature, Option<&'a DependentPack>, bool),
    /// One for each of the operator's parameters ([`lambda_kinds`]).
    lambda_kinds: Vec<LambdaKind>,
    /// The type pack the call writes.
    pack: Option<hir::TypePackArgument>,
    /// The arguments as written, each with the reading it already has.
    operands: Vec<(Key, SourceUse, Option<Expr>)>,
    /// True where a named argument gives a generic parameter (GEN-8).
    named_generics: bool,
    /// The generic arguments the call writes.
    explicit: Vec<Option<Argument>>,
    /// What the call writes, for the operator's own requirement (GEN-3).
    said_public: Vec<Option<Argument>>,
    /// The same with what the call's place says (GEN-2).
    found: Vec<Option<Argument>>,
    /// What the parameter of a lifted value function that takes the result
    /// expects of it (GEN-5c, condition 6).
    taken: Option<&'c Type>,
    /// What that says of the result (GEN-11a, condition 2).
    binding: PlaceBinding,
}

impl<'a> Typer<'a> {
    /// GEN-7b, GEN-17: an operand of an operator that is an entry of a type
    /// pack is, where value code is declared, of the pack's type at that key,
    /// `As[0]`. The body knows of it what the `requires` states. What else is
    /// made of the entry, its conversion among it, waits for the type that
    /// each instance gives it (FN-19), so only the operand is typed here. A
    /// hook reads an endpoint, which has rules of its own (GEN-19c, ERR-14).
    /// Whether the pack has the entry is asked of each instance, so the
    /// operator is judged as given one ([`Typer::with_given_entries`]).
    pub(super) fn type_pack_operand(&self, given: &mut Given) {
        if !matches!(given.value.kind, ExprKind::DeferredPackRead)
            || !given.value.ty.is_untold()
            || self.modes.graph()
            || self.env.declaration.kind.role() == Some(crate::program::Role::Temporal)
            || !self.env.instance().is_empty()
        {
            return;
        }
        if let Some(member) = self.type_pack_member(given.source()) {
            if let Type::PackMember { pack, key, .. } = &member {
                let mut entries = self.env.program.given_entries.borrow_mut();
                entries.push((*pack, key.value.clone()));
            }
            given.value.ty = member;
        }
    }

    /// Reads an operator's use, in which the entries of a pack that it is
    /// given are there ([`Typer::type_pack_operand`]), and not after it.
    pub(super) fn with_given_entries<R>(&mut self, read: impl FnOnce(&mut Self) -> R) -> R {
        let program = self.env.program;
        let outer = program.given_entries.borrow().len();
        let result = read(self);
        program.given_entries.borrow_mut().truncate(outer);
        result
    }

    /// A GEN-6 declaration witness needs every public binding, including
    /// generic defaults, to decide whether the public condition holds.
    pub(super) fn public_witness_arguments(
        &self,
        operator: OperatorRef,
        public: &Signature,
        found: Vec<Option<Argument>>,
        supplied: &[Option<&Type>],
    ) -> Option<Vec<Argument>> {
        let request = self.request_output(
            operator,
            public,
            found,
            supplied,
            false,
            OutputInputs::DeclarationWitness,
        );
        request.unfit.is_none().then_some(request.generics)
    }

    /// A call of the operator `operator` by its name.
    ///
    /// GEN-5: "Match candidates against the requested output before
    /// inputs, then check their conditions. Select exactly one
    /// most-specific admitted candidate ... No match rejects; tied
    /// most-specific candidates are ambiguous ... A call in a value
    /// function or a runtime body selects among the value candidates."
    /// FN-3: "Any body calls an operator; in a runtime body or a value
    /// function the call selects a value candidate."
    ///
    /// The arguments are given to the operator's public parameters
    /// (GEN-4: the operator "owns public names/order"), and a candidate
    /// is admitted when each fits the parameter the candidate has in
    /// that place. A candidate that fits with no integer literal
    /// widened is taken before one that needs it.
    ///
    pub(super) fn call_operator(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        operator: OperatorRef,
        expected: Option<&Type>,
        generics: Option<&CallArguments>,
    ) -> (ExprKind, Type) {
        // FN-19: spread validation can return before admission.
        self.report_site(
            operator,
            list.at(),
            Location::new(self.env.file, name.span),
            crate::selections::Form::Named,
            expected,
        );
        let unit = &self.env.program.modules[operator.module];
        use super::arguments::SpreadCheck;
        let (result, check) =
            self.spread_receiver(list, unit, operator.declaration, Some(operator));
        let reported = self.results.diagnostics.len();
        if let Some(call) = self.defer_pack_call_with(
            list,
            result,
            expected,
            check != SpreadCheck::Names,
            |typer| {
                typer
                    .call_operator_with(
                        name,
                        list,
                        operator,
                        expected,
                        generics,
                        if check == SpreadCheck::Tuple {
                            OperatorRead::Source
                        } else {
                            OperatorRead::BeforeSpread
                        },
                    )
                    .0
            },
        ) {
            self.report_spread_call(name, list, operator, expected, generics);
            // GEN-18b: a law of the body's own function does not wait for the
            // entries. An instance reads the call itself.
            if self.results.diagnostics.len() == reported && self.env.inputs.pack_inputs.is_none() {
                self.pending_operator_laws(name, operator, list, (generics, expected));
            }
            return call;
        }
        let read = |typer: &mut Self| {
            typer.call_operator_with(
                name,
                list,
                operator,
                expected,
                generics,
                OperatorRead::Source,
            )
        };
        // Only an instance that is given a function can read the call again.
        if self.env.inputs.pack_functions.is_empty() || self.modes.given_functions() {
            return read(self);
        }
        let mark = self.mark();
        let called = read(self);
        // GEN-7, FN-17: a call that passes on `f: const fn(...{Ps}) -> R` can
        // select only by the inputs of the function the instance is given. A
        // call that reports or selects as the declaration reads it stands.
        let unread = matches!(
            called.0,
            ExprKind::Call {
                callee: hir::Callee::Unread,
                ..
            }
        );
        if !unread || self.results.diagnostics.len() != mark.results.diagnostics {
            return called;
        }
        self.take_back(mark, false);
        self.with_position(Modes::GIVEN_FUNCTIONS, true, read)
    }

    /// Read the named call, reusing settled argument readings in an instance.
    pub(super) fn call_operator_with(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        operator: OperatorRef,
        expected: Option<&Type>,
        generics: Option<&CallArguments>,
        reading: OperatorRead<'_>,
    ) -> (ExprKind, Type) {
        self.with_given_entries(|typer| {
            typer.read_operator_call(name, list, operator, expected, generics, reading)
        })
    }

    fn read_operator_call(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        operator: OperatorRef,
        expected: Option<&Type>,
        generics: Option<&CallArguments>,
        reading: OperatorRead<'_>,
    ) -> (ExprKind, Type) {
        let Some(Detail::Callable(public)) = self.env.program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return self.unread_call(list);
        };
        let call = OperatorCall {
            name,
            list,
            operator,
            public,
            expected,
            generics,
            before_spread: matches!(reading, OperatorRead::BeforeSpread),
            supposed: match reading {
                OperatorRead::Supposed(entries) => Some(entries),
                _ => None,
            },
            replay: match reading {
                OperatorRead::Replay(call) => Some(call),
                _ => None,
            },
        };
        let Some(mut request) = self.operator_request(call) else {
            return self.unread_call(list);
        };
        let call = request.call;
        let mut given = self.read_operator_operands(&mut request);
        for operand in &mut given {
            self.type_pack_operand(operand);
        }
        // FN-19: the operator supplies context for written arguments. Its
        // candidate is selected once the spread supplies the remaining slots.
        // FN-8, FN-18. Reflecting a callback against the written prefix
        // alone would bind its dependent pack as empty.
        if call.before_spread || (request.dependent.is_some() && request.named_spread.is_some()) {
            // ERR-9: a written operand that was rejected is what the call stands on.
            let ty = if self.results.diagnostics.len() == request.reported {
                Type::Hole
            } else {
                Type::Unknown
            };
            return self.unselected_waiting(given, ty);
        }
        let failed_option = self.constants_given(&given, public);
        if !failed_option && self.results.diagnostics.len() == request.reported {
            self.missing_configuration(
                public,
                &given,
                name.text.as_ref(),
                Location::new(self.env.file, name.span),
            );
        }
        // An argument given to no parameter, or rejected itself, has
        // been reported, and one whose type is not known says nothing
        // of the candidates: the call is then not judged (ERR-9).
        let faulty = failed_option || self.results.diagnostics.len() != request.reported;
        // A function in a pack declared for a callback is read once the
        // callback's parameters are matched (FN-8, FN-17), below.
        let mut untyped = given.iter().filter(|given| {
            !given.by_place
                && !given.by_function
                && open(given.ty())
                && self.listed_value(&given.value).is_none()
                && !self.forwarded_function(given)
        });
        let unknown = untyped.clone().next().is_some();
        // A call that only waits for its operands waits with them.
        let waits = !faulty && unknown && untyped.all(|given| *given.ty() == Type::Hole);
        if self.modes.graph()
            && call.replay.is_none()
            && !faulty
            && given.iter().any(|given| {
                !given.by_function
                    && !self.forwarded_function(given)
                    && self.listed_value(&given.value).is_none()
                    // GEN-2e: so is a constructor whose field waits for the
                    // candidate alone, `Box(value: .buy)`.
                    && if given.by_place || undecided(given) {
                        self.contextual_operator_argument_pending(&given.value, false)
                    } else {
                        !whole(given.ty())
                    }
            })
        {
            return self.defer_operator_call(call, given);
        }
        if faulty || unknown {
            let ty = if waits { Type::Hole } else { Type::Unknown };
            return self.unselected_waiting(given, ty);
        }
        if list.spreads().next().is_some()
            && self.reject_expanded_slice_step(operator, public, &given)
        {
            return (self.unselected(given, Form::Named), Type::Unknown);
        }
        let said = (request.explicit.as_slice(), request.pack.as_ref());
        if !self.written_operator_inputs_fit(
            (name, operator),
            public,
            said,
            &mut given,
            &request.candidates,
        ) {
            return (self.unselected(given, Form::Named), Type::Unknown);
        }
        // MAP-2, FN-17: core's private `at_position` is selected by the
        // compiler, not among its candidates.
        if let Some(selected) = self.select_position(operator, &request.explicit, &mut given) {
            return selected;
        }
        let dictionary_fallback =
            match self.dictionary_get_fallback(operator, public, &request.candidates, &given) {
                Ok(DictionaryFallback::WrittenNull(index)) => {
                    given.remove(index);
                    false
                }
                Ok(DictionaryFallback::Value) => true,
                Ok(DictionaryFallback::Omitted) => false,
                Err(report) => {
                    self.results.diagnostics.emit(*report);
                    return (self.unselected(given, Form::Named), Type::Unknown);
                }
            };
        // Core's OPS-6: "`convert<list<B>>(values)` is admitted too,
        // where `values` is a `list<A>` and the struct `A` inherits from
        // the abstract struct `B`; it yields the same elements." Core
        // declares no candidate for it.
        if let Some(ty) =
            self.parent_list(operator, public, &request.explicit, &given, call.expected)
        {
            // The value as `called` has an argument: read again where
            // its first reading was taken back, so that the locals it
            // declares are this reading's.
            let value = given.swap_remove(0);
            let converted = value.value.ty.clone();
            let value = self.argument_value(value, &converted, "the value converted");
            return (ExprKind::ParentList(Box::new(value)), ty);
        }
        self.resolve_operator_call(request, given, dictionary_fallback)
    }

    /// EXPR-35 and FN-19: once a spread is expanded, check the operand
    /// bound to step. The written-slice reader handles calls without spreads.
    fn reject_expanded_slice_step(
        &mut self,
        operator: OperatorRef,
        public: &Signature,
        given: &[Given],
    ) -> bool {
        if !self.slices_a_row(operator, public, given) {
            return false;
        }
        let Some(step) = public
            .parameters
            .iter()
            .position(|parameter| parameter.name == "step")
        else {
            return false;
        };
        let Some(argument) = given
            .iter()
            .find(|argument| argument.key.public_parameter(public) == Some(step))
        else {
            return false;
        };
        // FN-19a. The typed entry retains its pass key, even after the
        // comprehension has ended. Follow immutable pack locals only.
        let mut value = &argument.value;
        if let ExprKind::NullRead { value: inner, .. } = &value.kind {
            value = inner;
        }
        let locals: Vec<_> = self
            .flow
            .bound_packs()
            .values()
            .filter_map(|pack| match pack {
                super::read_state::BoundPack::Entries(entries) => Some(entries),
                _ => None,
            })
            .flatten()
            .map(|(_, local, value)| (*local, value.clone()))
            .collect();
        if let Ok(known) = crate::known_constants::immediate_value(
            self.env.program,
            value,
            self.env.instance(),
            &locals,
        ) && let ExprKind::Literal(hir::Value::Int(step)) = known.kind
        {
            return matches!(self.stepped(step, argument.value.at), Part::Rejected);
        }
        argument
            .node
            .as_ref()
            .is_some_and(|source| matches!(self.constant_step(source.view()), Part::Rejected))
    }

    /// GEN-13a, EXPR-5: gives each of `values`, which a call writes for a
    /// plain value parameter, the type of its places in the operator's
    /// signature. A place whose type the call does not write says nothing
    /// yet. False where a value does not fit, which is reported.
    fn fit_placed_generics(
        &mut self,
        name: &TokenSite,
        public: &Signature,
        mut values: Vec<(usize, SourceUse)>,
        packs: &[hir::TypePackArgument],
        explicit: &mut [Option<Argument>],
    ) -> bool {
        let own: Vec<_> = public.generics.iter().map(|generic| generic.at).collect();
        values.retain(|(slot, _)| {
            public.generics[*slot].kind == GenericKind::Value(Type::Unknown)
                && callable_value_patterns(self.env.program, public, *slot)
                    .iter()
                    .all(|ty| whole(&generic_value_place(ty, &own, explicit)))
        });
        let reported = self.results.diagnostics.len();
        self.generic_values(&name.text, public, &values, packs, explicit);
        self.results.diagnostics.len() == reported
    }

    /// The public request of a named call: the generic arguments it
    /// writes, its arguments as they are written, and what its place says.
    /// None where the call is not read further.
    fn operator_request<'c>(
        &mut self,
        mut call: OperatorCall<'c, 'a>,
    ) -> Option<PublicRequest<'c, 'a>> {
        let program = self.env.program;
        let OperatorCall {
            name,
            list,
            operator,
            public,
            ..
        } = call;
        // GEN-8, GEN-2: written arguments fix public types first, then
        // the place, operands and defaults settle the remaining parameters.
        // `explicit` is what the call writes, before its place says anything.
        let ExplicitGenerics {
            fixed: mut explicit,
            faulty,
            pack,
            sources,
        } = self.explicit_generics(name, public, list, call.generics)?;
        if faulty || self.refused_range_name(&sources, &explicit) {
            return None;
        }
        let values = self.dependent_written_values(call.generics, public, &sources);
        if !self.fit_placed_generics(name, public, values, pack.as_slice(), &mut explicit) {
            return None;
        }
        let candidates = self.value_candidates(operator);
        if unreadable(public, &candidates) {
            return None;
        }

        // EXPR-2: "Named arguments use the selected public callable's
        // parameter names; a call of an operator may also name an
        // option its candidates declare (GEN-6)." Which parameter of a
        // candidate an argument is given to, and what a call may leave
        // out, is each candidate's to say (GEN-6: "A call is matched
        // against each candidate's own signature").
        // GEN-7b, condition 5: an option that a candidate of either kind
        // declares is one of the operator's, whichever kind this call takes.
        let declaring = self.requirement_candidates(operator, true);
        let options = options_of(public, &declaring);
        let reported = self.results.diagnostics.len();
        let unit = &program.modules[operator.module];
        let dependent = dependent_slot(unit, public);
        let named_spread = if call.supposed.is_none() && !call.before_spread {
            self.named_tuple_spread(list, public, dependent.is_some(), Some(&options))
        } else {
            None
        };
        let dependent_pack =
            dependent.map(|index| &unit.dependent_packs[&public.parameters[index].at]);
        let candidate_evidence =
            dependent.is_some() && has_callback_evidence(program, (operator, public), &candidates);
        let lambda_kinds = lambda_kinds(public, &candidates);
        let mut written = self.operator_arguments(
            name,
            list,
            (
                public,
                dependent.map(|pack| (pack, callback_slot(unit, public, pack))),
            ),
            &options,
            pack.as_ref(),
            OperatorSpread {
                named_spread,
                before_spread: call.before_spread,
                supposed: call.supposed,
            },
        );
        if self.declined_specialization(&written) {
            return None;
        }
        let named_generics = self.results.diagnostics.len() == reported
            && self.operator_generic_arguments(
                public,
                written.iter().map(|(key, node, _)| (key, node)),
                &mut explicit,
            );
        if named_generics && self.results.diagnostics.len() == reported {
            let values = (written.iter())
                .filter_map(|(key, node, _)| Some((key.generic_parameter(public)?, node.clone())))
                .collect();
            if !self.fit_placed_generics(name, public, values, pack.as_slice(), &mut explicit) {
                return None;
            }
            // GEN-13a: a braced option forwards the same domain as an explicit argument.
            self.misforwarded_in(
                &name.text,
                &public.generics,
                &super::inference::known_arguments(&public.generics, &explicit, None),
                written.iter().filter_map(|(key, node, _)| {
                    let slot = key.generic_parameter(public)?;
                    Some((slot, explicit[slot].as_ref()?, move || node.at()))
                }),
            );
            self.type_named_generic_values(public, &explicit, &mut written);
        }
        written.extend(self.values_after_name(public, &sources, &explicit));
        if call.replay.is_some() && named_generics {
            self.place_replayed_generics(&mut explicit);
        }
        self.report_bindings(
            Location::new(self.env.file, name.span),
            &explicit,
            pack.as_ref(),
        );
        if self.modes.reporting_default_slots() {
            call.expected = call
                .expected
                .and_then(|ty| self.default_operator_place(operator, public, &explicit, ty));
        }
        let said_public = self.said_generics(call, &explicit, pack.as_ref())?;
        let mut found = said_public.clone();
        let taken = call
            .expected
            .filter(|ty| self.modes.lifts_call(list.at()) && !no_context(ty));
        let binding = taken.map_or(PlaceBinding::Binds, |expected| {
            self.place_binding(operator, public, (&said_public, &said_public), expected)
        });
        // GEN-2b: where an argument can decide the result before its place, the
        // place waits for the operands (`settle_atomic_place`).
        let waits = call.expected.is_some_and(|place| {
            !no_context(place) && atomic_result_input(public, place, &found).is_some()
        });
        if binding == PlaceBinding::Binds && !waits {
            from_place(public, call.expected, &[], &mut found);
        }
        Some(PublicRequest {
            named_spread,
            call,
            candidates,
            reported,
            dependent,
            signature: (operator, public, dependent_pack, candidate_evidence),
            lambda_kinds,
            pack,
            operands: written,
            named_generics,
            explicit,
            said_public,
            found,
            taken,
            binding,
        })
    }

    /// CTRL-16, ERR-9: whether a generic argument that reads a range's name
    /// was refused where it is written. No candidate is judged without it.
    fn refused_range_name(
        &self,
        sources: &[Option<Written<'_>>],
        explicit: &[Option<Argument>],
    ) -> bool {
        let unknown = |argument: &Argument| {
            matches!(argument, Argument::Constant(constant)
                if matches!(constant.value, ConstantValue::Unknown))
        };
        explicit.iter().flatten().any(unknown)
            && sources.iter().flatten().any(|source| {
                let program = self.env.program;
                program.is_field_name_argument(source.owner, source.used)
            })
    }

    /// FN-17, ERR-9: whether an argument is a specialization the type
    /// reader already diagnosed and declined. Neither the public template
    /// nor a candidate can determine that callback's type.
    fn declined_specialization(&self, written: &[(Key, SourceUse, Option<Expr>)]) -> bool {
        written.iter().any(|(_, node, ready)| {
            let argument = node.ungrouped();
            ready.is_none()
                && argument.reference()
                && !argument.bare_function()
                && self.env.call_of(argument.owner, argument.used).is_none()
                && matches!(
                    self.env.written_of(argument.owner, argument.used),
                    Some(Type::Unknown | Type::Hole)
                )
        })
    }

    /// GEN-7: the generic arguments a replayed call names, with those of
    /// the instance that replays it in place.
    fn place_replayed_generics(&self, explicit: &mut [Option<Argument>]) {
        let map: Vec<_> = self
            .env
            .instance()
            .iter()
            .map(|(at, argument)| (*at, argument))
            .collect();
        for argument in explicit.iter_mut().flatten() {
            *argument = crate::instance::placed(argument, &map);
        }
    }

    /// GEN-8b: the types written for a pack no value pack takes say
    /// what the result asks for, ahead of the place. A pack's types are
    /// held as a tuple until `tuple_pack_bindings` moves them. None where
    /// they do not hold to the pack's bounds.
    fn said_generics(
        &mut self,
        call: OperatorCall<'_, 'a>,
        explicit: &[Option<Argument>],
        pack: Option<&hir::TypePackArgument>,
    ) -> Option<Vec<Option<Argument>>> {
        let public = call.public;
        let mut said = explicit.to_vec();
        if let Some(pack) = pack.filter(|pack| {
            !public
                .parameters
                .iter()
                .any(|parameter| parameter.type_pack(&public.generics) == Some(pack.parameter))
        }) {
            // GEN-10c: no value pack is there to hold them to its bounds.
            let at = Location::new(self.env.file, call.name.span);
            if !self.check_tuple_pack(at, &public.generics[pack.parameter], pack) {
                return None;
            }
            said[pack.parameter] = Some(Argument::Type(Type::Tuple(pack.types.clone())));
        }
        Some(said)
    }

    /// What is known of the operator's generics for its function types
    /// before the arguments are read in source order, and the generics an
    /// integer literal alone decides. None where no parameter is a function.
    fn callback_context(
        &mut self,
        request: &PublicRequest<'_, 'a>,
        brace_schemas: &[Option<Type>],
    ) -> (Option<Vec<Option<Argument>>>, Vec<Location>) {
        let public = request.call.public;
        let mut literal_only = Vec::new();
        if !public
            .parameters
            .iter()
            .any(|parameter| matches!(parameter.ty, Type::Function(_)))
        {
            return (None, literal_only);
        }
        let mut inferred = request.found.clone();
        let unknown: Vec<_> = public
            .generics
            .iter()
            .zip(&inferred)
            .filter_map(|(generic, given)| given.is_none().then_some(generic.at))
            .collect();
        if !unknown.is_empty()
            && request.operands.iter().any(|(key, _, _)| {
                public_function(public, key).is_some_and(|ty| mentions(ty, &unknown))
            })
        {
            // GEN-2, FN-17: a function's signature may say what a
            // generic stands for, while an argument later in the call
            // can complete the template needed by a bare callback or
            // lambda. The speculative read is taken back before
            // arguments are read in source order.
            let mark = self.mark();
            let probe = self.read_operator_arguments(
                request.signature,
                request.operands.iter().cloned(),
                OperatorContext {
                    generics: Some(&inferred),
                    said: &request.explicit,
                    brace_schemas,
                    call_at: None,
                    probing_callback: true,
                    lambda_kinds: &request.lambda_kinds,
                },
                request.pack.as_ref(),
                request.call.replay,
                &[],
            );
            self.take_back(mark, false);
            // GEN-2b, EXPR-5, EXPR-9: an integer literal — directly or
            // inside an aggregate literal — takes the type its candidate's
            // place gives it, so it decides a generic of the operator only
            // where no other argument does, and then for this first reading
            // alone (#823, #3065).
            let supplied = public_inputs(public, &probe);
            let mut by_literal = inferred.clone();
            self.infer_operator_inputs(public, &mut by_literal, &supplied);
            let mut non_literal: Vec<Option<Type>> = vec![None; public.parameters.len()];
            for argument in &probe {
                if let Some(index) = argument.key.public_parameter(public) {
                    let ty = if argument.explicit.is_some() {
                        argument.ty().clone()
                    } else {
                        non_literal_type(&argument.value)
                    };
                    non_literal[index] = Some(ty);
                }
            }
            let non_literal_refs: Vec<Option<&Type>> =
                non_literal.iter().map(Option::as_ref).collect();
            self.infer_operator_inputs(public, &mut inferred, &non_literal_refs);
            for (index, literal) in by_literal.iter().enumerate() {
                // GEN-2b: a later argument types the integer literals of
                // an earlier one, and nothing else that one says: its `?`
                // stands, so `if c { 1 } else { null }` beside an `i64`
                // is still an `i64?`.
                let unresolved = match (&inferred[index], literal) {
                    (None, _) => true,
                    (Some(decided @ Argument::Type(ty)), Some(Argument::Type(literal))) => {
                        !whole(ty)
                            || ty != literal
                                && !self.types_callback_literals(
                                    public,
                                    &probe,
                                    &non_literal_refs,
                                    (&request.found, &by_literal),
                                    brace_schemas,
                                    (index, decided),
                                )
                    }
                    (Some(Argument::Type(ty)), _) => !whole(ty),
                    _ => false,
                };
                if unresolved && literal.is_some() {
                    inferred[index] = literal.clone();
                    literal_only.push(public.generics[index].at);
                }
            }
        }
        (Some(inferred), literal_only)
    }

    /// GEN-2b, FN-17: the peer must type every masked argument that
    /// supplies this generic. Leave unfixed sibling type parameters open so
    /// a provisional U in tuple<T, U> cannot veto the peer's T.
    fn types_callback_literals(
        &mut self,
        public: &Signature,
        probe: &[Given],
        masked: &[Option<&Type>],
        (fixed, by_literal): (&[Option<Argument>], &[Option<Argument>]),
        brace_schemas: &[Option<Type>],
        (index, decided): (usize, &Argument),
    ) -> bool {
        let unknown = Argument::Type(Type::Hole);
        let mut matched = false;
        for argument in probe {
            let Some(slot) = argument.key.public_parameter(public) else {
                continue;
            };
            let Some(mask) = masked[slot].filter(|ty| !whole(ty)) else {
                continue;
            };
            let pattern = &public.parameters[slot].ty;
            let mut found = vec![None; public.generics.len()];
            super::unification::infer(pattern, argument.ty(), &public.generics, &mut found);
            if found[index].is_none() {
                continue;
            }
            matched = true;
            // TYPE-5: retain the public schema for this operand, including
            // sibling bindings inferred from other operands.
            found.fill(None);
            if let Some(Some(schema)) = brace_schemas.get(slot) {
                super::unification::infer(pattern, schema, &public.generics, &mut found);
            }
            let bindings: Vec<_> = public
                .generics
                .iter()
                .enumerate()
                .filter_map(|(i, generic)| {
                    let value = if i == index {
                        decided
                    } else if let Some(known) = fixed[i].as_ref().or(found[i].as_ref()) {
                        known
                    } else if matches!(generic.kind, GenericKind::Type) {
                        &unknown
                    } else {
                        by_literal[i].as_ref()?
                    };
                    Some((generic.at, value))
                })
                .collect();
            let expected = substitute_within(pattern, &bindings);
            if !types_literals(&expected, argument.ty(), mask) {
                return false;
            }
            // EXPR-9, TYPE-10: only the written brackets tell whether
            // entries are pairs and whether the fixed length is right.
            if argument
                .ty()
                .any_part(&|ty| matches!(ty, Type::List { .. }), &|_| false)
                && !self.fits_argument_place(argument, &expected, true)
            {
                return false;
            }
        }
        matched
    }

    /// GEN-7: the arguments can settle only after an earlier
    /// operator in this graph has selected its instance candidate.
    /// EXPR-2: settlement finds the call again through its list.
    fn defer_operator_call(
        &mut self,
        call: OperatorCall<'_, 'a>,
        given: Vec<Given>,
    ) -> (ExprKind, Type) {
        let list = call.list;
        let at = list.list_at();
        self.retain_site(Read::Operator, at, list.list_site().unwrap_or(list.site()));
        let deferred = hir::DeferredOperator {
            identity: call.operator,
            list: at,
            expected: call.expected.cloned(),
            generics: call.generics.cloned(),
            contextual: given
                .iter()
                .map(|given| given.by_place || given.by_function || undecided(given))
                .collect(),
            captured: self.names_captured_call(list.view()),
            lifted: self.modes.lifts_call(list.at()),
        };
        let mut kind = self.unselected(given, Form::Named);
        if let ExprKind::Call { callee, .. } = &mut kind {
            *callee = Callee::DeferredOperator(Box::new(deferred));
        }
        (kind, Type::Hole)
    }
}

/// An inherited configuration default can read the operator's generic
/// arguments even when the call writes none (GEN-6, UNIT-7).
pub(super) fn has_generic_configuration_default(public: &Signature) -> bool {
    !public.generics.is_empty()
        && public
            .parameters
            .iter()
            .any(|parameter| parameter.configuration && parameter.has_default)
}

/// The public generic named by a bare result or bare fallible success.
pub(super) fn bare_result_parameter(public: &Signature) -> Option<usize> {
    output_parameter(public, public.result.as_ref()?)
}

/// GEN-6g, condition 3: a candidate that writes no default for one of the
/// operator's configuration parameters takes the operator's. Copy the
/// checked expression to that candidate's slot, keeping the operator's
/// original bindings and source location (UNIT-7). A default the candidate
/// writes stays its own (condition 2).
pub(super) fn inherit_configuration_defaults(program: &mut Program) {
    let mut inherited = Vec::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for (index, declaration) in unit.declarations.iter().enumerate() {
            let (Some((_, Some(operator))), Some(Detail::Callable(candidate))) =
                (declaration.kind.candidate(), unit.details.get(index))
            else {
                continue;
            };
            let owner = &program.modules[operator.module];
            let Some(Detail::Callable(public)) = owner.details.get(operator.declaration) else {
                continue;
            };
            for (public_index, place) in public.candidate_parameters(candidate).enumerate() {
                if !public.parameters[public_index].configuration {
                    continue;
                }
                if let Some(place) = place
                    && !candidate.parameters[place].has_default
                    && let Some(Some(default)) =
                        owner.defaults[operator.declaration].get(public_index)
                {
                    inherited.push((module, index, place, default.clone()));
                }
            }
        }
    }
    for (module, index, place, default) in inherited {
        program.modules[module].defaults[index][place] = Some(default);
    }
}

//! A call of an operator, by its name or where a symbol stands for it:
//! the output it requests, its arguments as they are written, and the
//! operator's value candidates (GEN-5, GEN-6, EXPR-2). Part of the typing
//! pass ([`super`]); the candidate is selected in [`super::candidates`].

use super::braces::{
    AsWritten, bracket_evidence, contains_braced_literal, contains_field_literal,
    supplies_field_schema,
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
use crate::values::call_terms::{CallKeys, GivenTerms};
use crate::values::candidates::GivenOperands;
use crate::values::operands::SourceOperands;
use std::collections::HashSet;

use super::SourceUse;
use super::operands::Read;
use crate::body::{TokenSite, terms::CoreName};
use hgl_diagnostics::{Category, Diagnostic, Location, Severity};

use super::call_terms::Wanted;
use super::callback_evidence::{CallbackEvidence, CallbackInputs};
use super::dependent_packs::{PackTypes, callback_slot, dependent_slot, pack_exclusions, reflects};
use super::expressions::ExpressionFit;
use super::fit::{
    accepts_float, aggregate_pattern, fitted_input_pattern, has_any_slot, is_integer_literal,
    no_context, open, placed, whole,
};
use super::held::null_is_omission;
use super::inference::{ExplicitGenerics, generic_value_place, mentions, tuple_pack_bindings};
use super::lifting::contextual_type_is_pending;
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

/// What a call asks of the operator's candidates once its arguments are
/// read: [`Requested`], with its defaults and packs taken.
struct OperatorOutput {
    requested: Option<Type>,
    /// The place that lifting serves, as far as the call's result is known
    /// before its arguments (GEN-5c, condition 6).
    lifted: Option<LiftedPlace>,
    result_sets: Vec<Vec<Type>>,
    origins: super::reports::ResultOrigins,
    /// Arguments for the operator's defaults a candidate takes.
    generics: Vec<Argument>,
    /// The generic arguments the call writes, for a requirement to agree
    /// with (GEN-8).
    written_generics: Option<Vec<Option<Argument>>>,
    type_packs: Vec<hir::TypePackArgument>,
    /// The trial that completes a default a contextual callback leaves
    /// unresolved (FN-17, GEN-8).
    pending_default: Option<ReflectedCall>,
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
            || given.value.ty != Type::Unknown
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
            return (self.unselected(given, Form::Named), Type::Unknown);
        }
        self.constants_given(&given, public);
        if self.results.diagnostics.len() == request.reported {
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
        let faulty = self.results.diagnostics.len() != request.reported;
        // A function in a pack declared for a callback is read once the
        // callback's parameters are matched (FN-8, FN-17), below.
        let unknown = given.iter().any(|given| {
            !given.by_place
                && !given.by_function
                && open(given.ty())
                && self.listed_value(&given.value).is_none()
                && !self.forwarded_function(given)
        });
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
            return (self.unselected(given, Form::Named), Type::Unknown);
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
        // GEN-8: the generic arguments the call writes are the
        // operator's: with `operator convert<T, V>(value: V) -> T`,
        // "`convert<f64>(count)` supplies T". With them in place the
        // operator's result is the output requested, when nothing of it
        // is left to resolve: `convert<f64>(count)` asks for an `f64`.
        // They can also fix types of the operator's public parameters.
        // GEN-8: "A generic value parameter the call does not give takes
        // its default, when it has one. An operator's takes part in the
        // output requested, in GEN-2's order: what the call writes, then
        // what its place expects, then its arguments, and the default
        // where none of them says."
        // `explicit` is what the call writes, before its place says anything.
        let ExplicitGenerics {
            fixed: mut explicit,
            faulty,
            pack,
            sources,
        } = self.explicit_generics(name, public, list, call.generics)?;
        if faulty {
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
        let candidate_evidence = dependent.is_some()
            && std::iter::once((operator.module, operator.declaration, public))
                .chain(candidates.iter().copied())
                .any(|candidate| {
                    !CallbackEvidence::from_callables(program, [(candidate, &[][..], &[][..])])
                        .is_empty()
                });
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
                    Some(Type::Unknown)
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
        let unknown = Argument::Type(Type::Unknown);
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
                let actual = ready
                    .as_ref()
                    .map(|value| value.ty.clone())
                    .unwrap_or_else(|| self.expression_use(*node, Some(&Type::Unknown)).ty);
                if self.results.diagnostics.len() == before && whole(&actual) && !open(&actual) {
                    sources[slot] = if ready.is_some() {
                        Some(actual)
                    } else {
                        bracket_evidence(*node, &public.parameters[slot].ty, &actual)
                    };
                }
            }
            self.take_back(mark, false);
        }
        let own: Vec<_> = public.generics.iter().map(|generic| generic.at).collect();
        let mut schemas = vec![None; public.parameters.len()];
        let mut supplied: Vec<_> = sources.iter().map(Option::as_ref).collect();
        for slot in targets {
            let mut found = known.to_vec();
            if found.iter().any(Option::is_none) {
                let own_read = supplied[slot].take();
                self.infer_operator_inputs(public, &mut found, &supplied);
                supplied[slot] = own_read;
            }
            let bindings: Vec<_> = own
                .iter()
                .copied()
                .zip(&found)
                .filter_map(|(at, arg)| Some((at, arg.as_ref()?)))
                .collect();
            let ty = substitute_within(&public.parameters[slot].ty, &bindings);
            if whole(&ty) && !no_context(&ty) && !mentions(&ty, &own) {
                schemas[slot] = Some(self.collection_context(ty));
            } else {
                schemas[slot] =
                    self.argument_brace_schema((operator, public), slot, written, expected);
            }
        }
        schemas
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
                Expr::unsettled(ExprKind::Unread, Type::Unknown, literal.at()),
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

    /// Reads the arguments of a named call in source order, against what
    /// the operator's public signature says of them.
    fn read_operator_operands(&mut self, request: &mut PublicRequest<'_, 'a>) -> Vec<Given> {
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
                argument.value.ty = Type::Unknown;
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
            super::fit::not_null(Some(&pattern)),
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
                    super::unification::binding_pattern(&size.value)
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
                    super::fit::not_null(Some(&pattern)),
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
        (kind, Type::Unknown)
    }

    /// Resolves a call whose arguments are known: by what the enclosing
    /// declaration requires, or else by the candidate it selects.
    fn resolve_operator_call(
        &mut self,
        mut request: PublicRequest<'_, 'a>,
        mut given: Vec<Given>,
        dictionary_fallback: bool,
    ) -> (ExprKind, Type) {
        let OperatorCall {
            name,
            operator,
            public,
            expected,
            replay,
            ..
        } = request.call;
        let Some(output) =
            self.operator_output_requested(&mut request, &mut given, dictionary_fallback)
        else {
            return (self.unselected(given, Form::Named), Type::Unknown);
        };
        // FN-17e, ERR-9: a candidate that completes a dependent callback
        // also completes its pack entries. Otherwise an unread entry
        // supplies no evidence for selection.
        let pending_entry = given.iter().any(|given| self.forwarded_function(given));
        if pending_entry && !given.iter().any(|given| given.dependent_callback.is_some()) {
            return (self.unselected(given, Form::Named), Type::Unknown);
        }
        // GEN-7: "A generic body is checked under its stated
        // requirements": what the enclosing declaration requires of its
        // generic parameters is callable in its body. The requirement
        // is of the call as it asks: one that gives another output than
        // the call requests, its defaults included, is not this call.
        // Named public generics are already in `written_generics` (GEN-8).
        // One written is an option too, and so none of this: each instance
        // selects with it (GEN-7b, condition 5).
        if !pending_entry
            && let Some(result) = self.required(
                operator,
                &given.iter().collect::<Vec<_>>(),
                (
                    output.requested.as_ref(),
                    replay.map_or(expected, |call| call.source_expected),
                ),
                output.written_generics.as_deref(),
            )
        {
            // OPS-2: the call holds; its reflected callbacks are part
            // checked.
            self.check_reflected_public_callbacks(public, &given, None);
            let at = Location::new(self.env.file, name.span);
            self.report_per_instance(at);
            let called =
                self.call_required(operator, result, given, output.generics, (Form::Named, at));
            return with_operator_packs(called, output.type_packs);
        }
        self.select_operator_candidate(request, given, output)
    }

    /// The output the call requests, with what its arguments say of it, in
    /// the order the operator declares its parameters (GEN-12), and its
    /// defaults: see `Typer::output_requested`. None where the call is
    /// rejected here.
    fn operator_output_requested(
        &mut self,
        request: &mut PublicRequest<'_, 'a>,
        given: &mut [Given],
        dictionary_fallback: bool,
    ) -> Option<OperatorOutput> {
        let OperatorCall {
            name,
            list,
            operator,
            public,
            generics,
            ..
        } = request.call;
        let lifted = self.settle_place(request, given);
        let found = std::mem::take(&mut request.found);
        // The generic arguments the call writes, for a requirement to
        // agree with (GEN-8).
        // An instance's settled result is one of them (GEN-7).
        let said = generics.is_some()
            || request.named_generics
            || request.explicit.iter().any(Option::is_some);
        let written_generics = said.then(|| found.clone());
        // A candidate can supply the type of a contextual callback. Keep
        // the original request if a reflected pack or a public default
        // may need the completed callback signature (FN-17, GEN-8).
        let dependent_callback = given
            .iter()
            .any(|argument| argument.dependent_callback.is_some());
        let can_supply_default = public
            .generics
            .iter()
            .any(|generic| matches!(generic.kind, GenericKind::Value(_)))
            && given.iter().any(|argument| argument.by_function);
        let trial_call = (dependent_callback || can_supply_default).then(|| ReflectedCall {
            name: name.clone(),
            list: list.clone(),
            found: found.clone(),
            said,
        });
        if let Some(callback) = given
            .iter_mut()
            .find_map(|argument| argument.dependent_callback.as_mut())
        {
            callback.call = trial_call.clone();
        }

        let unit = &self.env.program.modules[operator.module];
        let Requested {
            place: mut requested,
            result_sets,
            origins,
            call_generics,
            type_packs: operator_type_packs,
            unfit,
            ..
        } = if !dependent_callback && reflects(unit, public) {
            match self.reflected_operator_call(
                (operator, public, request.dependent),
                (name, list),
                (found, said),
                given,
            ) {
                Ok(reflected) => {
                    reflected.guard_arguments(&mut request.said_public);
                    reflected
                }
                Err(fitting) => {
                    self.reject_reflected_callbacks(public, given, &fitting);
                    return None;
                }
            }
        } else {
            self.argument_output_requested(operator, public, found, given, said)
        };
        // IDX-4: the fallback form gives the payload type a caller
        // writes. ERR-6: a plain read still requests the whole result of
        // that payload.
        if dictionary_fallback && let Some(Type::Result { value, .. }) = requested {
            requested = Some(*value);
        }
        // GEN-13: a default the call takes is of its parameter's type
        // as the call resolves it: the `2` of
        // `operator choose<T, const fallback: T = 2>` is no `str`. One
        // that is not of the type as it is declared is reported there.
        let pending_default = match unfit {
            Some(Unfit::Unresolved { .. }) if trial_call.is_some() => trial_call,
            Some(unfit) => {
                self.results
                    .diagnostics
                    .emit(unfit.diagnostic(public, Location::new(self.env.file, name.span)));
                return None;
            }
            None => None,
        };
        Some(OperatorOutput {
            requested,
            lifted,
            result_sets,
            origins,
            // Public constraints and pack checks above use the original
            // inference. Only configuration defaults use the fitted argument
            // types completed by `called` (UNIT-8, GEN-6).
            generics: call_generics,
            written_generics,
            type_packs: operator_type_packs,
            pending_default,
        })
    }

    /// GEN-11a, condition 2: a place that waited for the types of the
    /// arguments, `given`, binds the result now, or leaves it open. Gives the
    /// place where lifting serves it.
    fn settle_place(
        &self,
        request: &mut PublicRequest<'_, 'a>,
        given: &[Given],
    ) -> Option<LiftedPlace> {
        let OperatorCall {
            operator, public, ..
        } = request.call;
        let expected = request.taken?;
        if request.binding == PlaceBinding::Waits {
            let mut known = request.said_public.clone();
            self.infer_operator_inputs(public, &mut known, &public_inputs(public, given));
            let said = (&request.said_public[..], &known[..]);
            request.binding = self.place_binding(operator, public, said, expected);
            if request.binding != PlaceBinding::Open {
                from_place(
                    public,
                    Some(expected),
                    &public_inputs(public, given),
                    &mut request.found,
                );
            }
        }
        Some(self.lifted_place(public, expected, &request.found))
    }

    /// OPS-2: a callback whose own pack holds, one of `fitting`, keeps its
    /// part check beside a sibling's pack fault.
    fn reject_reflected_callbacks(
        &mut self,
        public: &Signature,
        given: &mut [Given],
        fitting: &[usize],
    ) {
        self.check_reflected_public_callbacks(public, given, Some(fitting));
        if self.modes.defer_parts() {
            // FN-17, CTRL-12: this reading keeps no callback
            // its own pack rejected, for a kept lambda's
            // replay (#1786).
            for (index, argument) in given.iter_mut().enumerate() {
                if !fitting.contains(&index)
                    && reflected_callback(public, argument)
                    && matches!(argument.value.kind, ExprKind::StaticCallable(_))
                {
                    argument.value.kind = ExprKind::Unread;
                }
            }
        }
    }

    /// Selects the call's candidate (GEN-5, GEN-6), and calls it.
    fn select_operator_candidate(
        &mut self,
        request: PublicRequest<'_, 'a>,
        given: Vec<Given>,
        output: OperatorOutput,
    ) -> (ExprKind, Type) {
        let PublicRequest {
            call,
            candidates,
            explicit,
            said_public,
            binding,
            ..
        } = request;
        let OperatorCall {
            name,
            list,
            operator,
            public,
            expected,
            ..
        } = call;
        let requested = output.requested.as_ref();
        let result_written = requested.is_some() && writes_result_type(public, &explicit);
        // GEN-5: "the requested output before inputs". EXPR-5: an
        // integer literal is an `f64` where one is expected; it selects
        // as the `i64` it is where a candidate takes one.
        let wanted = Wanted {
            named_spread: request.named_spread,
            place: requested
                .or(expected.filter(|ty| binding != PlaceBinding::Open && !no_context(ty))),
            among: super::requirements::intersect_results(output.result_sets.iter().cloned()),
            explicit_result: result_written,
            lifted: output.lifted.map(|lifted| lifted.asking(requested)),
            said: Some(&said_public),
            callback: None,
        };
        // GEN-8: a directly supplied result takes precedence over the
        // success type a membership alone would identify (FN-17).
        let destination = self.results.reports().and_then(|_| {
            output
                .origins
                .written(public, &explicit, requested, wanted.among.as_deref())
        });
        let report = Wanted {
            named_spread: wanted.named_spread,
            said: None,
            place: destination.or(wanted.place),
            explicit_result: destination.is_some(),
            lifted: None,
            among: None,
            callback: None,
        };
        let past_requiring = self.solver.past_requiring();
        let at = Location::new(self.env.file, name.span);
        let cycles_before = self.solver.cycles();
        let ((((mut selected, untold), function_errors), excluded), unjudged) = self
            .with_call_requirements(operator, &given, &wanted, at, |typer, frame| {
                typer.admitted_with_function_errors(
                    operator,
                    &candidates,
                    &given,
                    &wanted,
                    output.pending_default.as_ref(),
                    frame,
                )
            });
        // GEN-16: a cycle found under this call's test is its rejection,
        // already reported at the call (`requires.cycle`): the call is
        // not judged further, and no candidate is said to be missing.
        if self.solver.cycles() > cycles_before {
            return (self.unselected(given, Form::Named), Type::Unknown);
        }
        // UNIT-8, GEN-8b,d: use the operand types after inference and
        // pack expansion. Only an open result reaches this operator, not
        // an unrelated type argument buried in the operand's inputs.
        if selected.len() != 1
            && (self.results.part() == crate::selections::Part::Default
                || !self.checking_defaults.is_empty())
            && given.iter().any(|arg| mentions_any(arg.ty()))
            && candidates.iter().any(|(_, _, signature)| {
                given.iter().all(|arg| {
                    !mentions_any(arg.ty())
                        || arg.key.input_parameter(signature).is_none_or(|slot| {
                            crate::declared::forwards(arg.ty(), &signature.parameters[slot].ty, &[])
                        })
                })
            })
        {
            self.report_per_instance(at);
            return (
                self.unselected(given, Form::Named),
                output.requested.unwrap_or(Type::Unknown),
            );
        }
        // EXPR-12: "Resolve configuration that selects an expression's
        // source result type during source checking." An option a
        // candidate's condition reads is given here as no constant this
        // pass reads: which candidates admit the call cannot be told,
        // and the call is not judged. GEN-7: "A generic body is checked
        // under its stated requirements": where that is for a generic
        // parameter of the declaration being read, what its `requires`
        // states settles it ([`Typer::select_per_instance`]).
        let provisional = (selected.len() == 1).then(|| &mut selected[0]);
        match self.select_per_instance(
            operator,
            &given,
            (&wanted, requested, &output.generics),
            (&output.result_sets, &output.type_packs),
            (Form::Named, list.at(), at),
            (untold, provisional),
        ) {
            Settled::Deferred(ty) => {
                self.note_selected((operator, public), &given, &selected, &ty);
                return (self.unselected(given, Form::Named), ty);
            }
            Settled::Rejected(report) => {
                self.report_rejected_selection(report);
                return (self.unselected(given, Form::Named), Type::Unknown);
            }
            Settled::Elsewhere if untold => {
                // GEN-13: a requirement tested past [`REQUIRING`] is why.
                if !self.report_past_requiring(past_requiring, at)
                    && !self.report_formal_law(
                        call,
                        &candidates,
                        &given,
                        (&wanted, &report),
                        (&selected, excluded),
                    )
                {
                    self.report_unjudged(unjudged, at);
                }
                return (self.unselected(given, Form::Named), Type::Unknown);
            }
            Settled::Provisional => {
                if let Some(ty) = selected[0].result().cloned() {
                    self.note_selected((operator, public), &given, &selected, &ty);
                }
            }
            Settled::Elsewhere => {}
        }
        // An argument could not be tried once the function's readings
        // were used up (`REREADS`): the call is then not judged.
        if self.rereads == 0 && given.iter().any(|given| given.by_place) {
            return (self.unselected(given, Form::Named), Type::Unknown);
        }
        let nullable_place = self.nullable_payload(&wanted, at);
        let Some(chosen) = self.one_candidate(
            call,
            &candidates,
            &given,
            (&wanted, &report, nullable_place.is_some()),
            (selected, function_errors, excluded),
        ) else {
            return (self.unselected(given, Form::Named), Type::Unknown);
        };
        self.call_chosen_operator(
            call,
            explicit,
            (chosen, nullable_place),
            given,
            (output.generics, output.type_packs),
        )
    }

    /// GEN-16: reports a rejected selection, but for a cycle an earlier
    /// pass of the call reported.
    fn report_rejected_selection(&mut self, report: Diagnostic) {
        if report.code.as_str() != crate::codes::REQUIRES_CYCLE
            || !cycle_reported(self.results.diagnostics, report.primary)
        {
            self.report_branch_admission(report);
        }
    }

    /// The payload of the nullable place a call at `at` is given to, where
    /// the call does not write that type for its result (GEN-8).
    fn nullable_payload<'w>(&self, wanted: &Wanted<'w>, at: Location) -> Option<&'w Type> {
        match wanted.place {
            Some(Type::Nullable(payload))
                if !wanted.explicit_result && self.modes.designating() != Some(at) =>
            {
                Some(payload.as_ref())
            }
            _ => None,
        }
    }

    /// Calls the selected candidate. `nullable_place` is the payload of the
    /// place that expects a nullable result of the call.
    fn call_chosen_operator(
        &mut self,
        call: OperatorCall<'_, 'a>,
        explicit: Vec<Option<Argument>>,
        (chosen, nullable_place): (Chosen<'a>, Option<&Type>),
        given: Vec<Given>,
        (operator_generics, type_packs): (Vec<Argument>, Vec<hir::TypePackArgument>),
    ) -> (ExprKind, Type) {
        let public = call.public;
        let at = Location::new(self.env.file, call.name.span);
        let unresolved = nullable_place
            .filter(|_| chosen.nullable_result_fallback)
            .map(|payload| {
                self.unresolved_operator_result(
                    (call.name.text.as_ref(), at),
                    public,
                    &given,
                    explicit,
                    bare_result_parameter(public),
                    payload,
                )
            });
        // OPS-2: a candidate is selected; the callbacks read against a
        // reflected public template are part checked now, after their
        // packs and the selection have said whether the call holds.
        self.check_reflected_public_callbacks(public, &given, None);
        let called = self.called_with_result_diagnostic(
            call.operator,
            chosen,
            given,
            operator_generics,
            (Form::Named, at),
            unresolved,
        );
        with_operator_packs(called, type_packs)
    }

    /// GEN-18: a formal function's unknown law is not a guarantee, even in
    /// a body with no type parameters. Reports the call that no candidate
    /// admits for one, and returns whether it did.
    fn report_formal_law(
        &mut self,
        call: OperatorCall<'_, 'a>,
        candidates: &[Candidate<'a>],
        given: &[Given],
        (wanted, report): (&Wanted, &Wanted),
        (selected, excluded): (&[Chosen<'a>], usize),
    ) -> bool {
        let formal_law = self.selection_asks_formal_law(candidates, given);
        if formal_law {
            let at = Location::new(self.env.file, call.name.span);
            self.report_decision((at, None), call.operator, report, given, selected, excluded);
            self.report_branch_admission(self.no_one_candidate(
                (call.name.text.as_ref(), at),
                call.public,
                (given, wanted),
                (!candidates.is_empty(), selected),
            ));
        }
        formal_law
    }

    /// GEN-7b.1, GEN-18b: a candidate may need a law of a formal
    /// function even where the call's argument types are concrete.
    fn selection_asks_formal_law(&self, candidates: &[Candidate<'a>], given: &[Given]) -> bool {
        let program = self.env.program;
        given
            .iter()
            .any(|argument| argument.function_parameter().is_some())
            && candidates.iter().any(|(module, declaration, _)| {
                crate::laws::writes_predicate(
                    program,
                    &program.modules[*module].declarations[*declaration],
                )
            })
    }

    /// GEN-19b: a written call with a constant name reports at that name.
    fn missing_written_member(
        &self,
        call: OperatorCall<'_, 'a>,
        given: &[Given],
    ) -> Option<Diagnostic> {
        let operator = call.operator;
        let named = [operator.declaration];
        let (_, _, name) = self.projection_operands(
            call.list.view(),
            CoreName::GetAttr,
            (operator.module, &named),
        )?;
        let super::member_calls::MemberName::Field(field) = self.member_name(name)? else {
            return None;
        };
        let base = given
            .iter()
            .find(|arg| arg.key.public_parameter(call.public) == Some(0))?;
        let report = super::places::missing_member(&base.value.ty, &field, name.at())?;
        (report.code.as_str() == codes::MEMBER_UNKNOWN).then_some(report)
    }

    /// The one candidate of those `selected` that the call takes. None
    /// where there is not one, or it cannot be called, which is reported.
    fn one_candidate(
        &mut self,
        call: OperatorCall<'_, 'a>,
        candidates: &[Candidate<'a>],
        given: &[Given],
        (wanted, report, nullable_place): (&Wanted, &Wanted, bool),
        (mut selected, function_errors, excluded): (
            Vec<Chosen<'a>>,
            super::candidates::Failure,
            usize,
        ),
    ) -> Option<Chosen<'a>> {
        let OperatorCall {
            name,
            operator,
            public,
            expected,
            ..
        } = call;
        let at = Location::new(self.env.file, name.span);
        // GEN-8: retain a real selection before any diagnostic-only retry.
        if selected.len() == 1 {
            self.report_decision((at, None), operator, report, given, &selected, excluded);
        }
        if selected.is_empty() && function_errors.is_empty() && nullable_place {
            // A nonfallible bare candidate may have no place-based
            // binding even for admission. Try the payload only to
            // diagnose an otherwise valid call.
            selected.extend(self.nullable_result_candidate(operator, candidates, given, wanted));
        }
        if selected.len() != 1 {
            // GEN-5: "the requested output before inputs". Where what
            // the place expects is not known, it may be what tells tied
            // candidates apart: the `make()` of `[make()]` given to a
            // `list<i64>`. The tie is then not reported, and the call
            // has no type.
            if selected.len() > 1 && expected.is_some_and(no_context) {
                return None;
            }
            if selected.is_empty() && !function_errors.is_empty() {
                self.report_failure(function_errors);
                return None;
            }
            self.report_decision((at, None), operator, report, given, &selected, excluded);
            let missing = if selected.is_empty() {
                self.missing_written_member(call, given)
            } else {
                None
            };
            let diagnostic = missing.unwrap_or_else(|| {
                self.no_one_candidate(
                    (name.text.as_ref(), at),
                    public,
                    (given, wanted),
                    (!candidates.is_empty(), &selected),
                )
            });
            let diagnostic = if selected.is_empty() {
                let of = (operator.module, operator.declaration);
                let diagnostic = self.with_law_note(diagnostic, of, public, given);
                self.with_missing_settings(diagnostic, operator, candidates, (given, wanted))
            } else {
                diagnostic
            };
            if self.uses_generic_field(given, wanted.place)
                || selected.is_empty() && self.selection_asks_formal_law(candidates, given)
            {
                self.report_branch_admission(diagnostic);
            } else {
                self.results.diagnostics.emit(diagnostic);
            }
            return None;
        }
        let chosen = selected.pop()?;
        if let Some(diagnostic) = self.selection_fault(&chosen, at) {
            self.results.diagnostics.emit(diagnostic);
            return None;
        }
        Some(chosen)
    }

    /// Check the operator's public reflected keys and conditions
    /// (GEN-4, GEN-17), and bind an unresolved generic its `requires`
    /// states from the reflected packs (GEN-10).
    /// OPS-2, GEN-10, FN-17: the part check of each callback given to a
    /// public parameter whose function type reflects a pack, read with
    /// its check deferred ([`Typer::read_operator_arguments`]) so that
    /// the pack's count and inputs are reported first; it runs once the
    /// reflected call holds and a candidate is selected. A callback read
    /// again under a candidate's template (`by_function`) is checked
    /// where it is read again. Where a sibling's pack rejects the call,
    /// `fitting` holds the positions of the callbacks whose own packs
    /// hold: only those are checked.
    fn check_reflected_public_callbacks(
        &mut self,
        public: &Signature,
        given: &[Given],
        fitting: Option<&[usize]>,
    ) {
        for (index, argument) in given.iter().enumerate() {
            if argument.by_function
                || argument.by_place
                || fitting.is_some_and(|fitting| !fitting.contains(&index))
            {
                continue;
            }
            if reflected_callback(public, argument) {
                self.check_selected_callback(&argument.value);
            }
        }
    }

    /// A diagnostic trial runs the selected call's own checks first.
    /// Its provisional type creates neither a store key use nor an
    /// instance when the result remains unresolved.
    pub(super) fn called_with_result_diagnostic(
        &mut self,
        operator: OperatorRef,
        chosen: Chosen,
        given: Vec<Given>,
        operator_generics: Vec<Argument>,
        form: (Form, Location),
        unresolved: Option<Diagnostic>,
    ) -> (ExprKind, Type) {
        let reported = self.results.diagnostics.len();
        let (mut kind, ty) = self.called(operator, chosen, given, operator_generics, form);
        if let Some(diagnostic) = unresolved
            && let ExprKind::Call { callee, .. } = &mut kind
        {
            if self.results.diagnostics.len() == reported && !open(&ty) {
                self.results.diagnostics.emit(diagnostic);
            }
            *callee = Callee::Unread;
            return (kind, Type::Unknown);
        }
        (kind, ty)
    }

    /// The result parameter and its written position belong to the
    /// public operator, even when the candidate calls it another name.
    pub(super) fn unresolved_operator_result(
        &self,
        (name, at): (&str, Location),
        public: &Signature,
        given: &[Given],
        mut found: Vec<Option<Argument>>,
        parameter: Option<usize>,
        payload: &Type,
    ) -> Diagnostic {
        let Some(index) = parameter else {
            return error(
                Category::Type,
                codes::GENERIC_UNRESOLVED,
                at,
                format!(
                    "this call of `{name}` leaves its result type unresolved in a nullable place"
                ),
                "GEN-8",
            );
        };
        let parameter = &public.generics[index].name;
        let diagnostic = error(
            Category::Type,
            codes::GENERIC_UNRESOLVED,
            at,
            format!("this call of `{name}` leaves `{parameter}` unresolved in a nullable place"),
            "GEN-8",
        );
        self.infer_operator_inputs(public, &mut found, &public_inputs(public, given));
        // GEN-8b: a named pack takes no written argument.
        let mut before = public.written_generics();
        before.retain(|&slot| slot < index);
        let prefix: Option<Vec<_>> = before
            .iter()
            .map(|&slot| match found[slot].as_ref()? {
                Argument::Type(ty) if !whole(ty) => None,
                Argument::Constant(value) if matches!(value.value, ConstantValue::Unknown) => None,
                argument => Some(argument.to_string()),
            })
            .collect();
        let Some(mut arguments) = prefix else {
            return diagnostic.with_note(format!(
                "write `{parameter}` as generic argument {} of `{name}`",
                before.len() + 1
            ));
        };
        arguments.push(payload.to_string());
        let plain = arguments.join(", ");
        arguments[before.len()] = Type::Nullable(Box::new(payload.clone())).to_string();
        let optional = arguments.join(", ");
        diagnostic.with_note(format!(
            "write the type argument, `{name}<{optional}>(...)` or `{name}<{plain}>(...)`"
        ))
    }

    /// A contextual literal may contain a computation or a read whose type
    /// is not settled. That dependency must settle before the call can
    /// choose a place for the literal. An empty list or null itself can
    /// still need the candidate's type.
    pub(super) fn contextual_operator_argument_pending(
        &self,
        argument: &Expr,
        replaying: bool,
    ) -> bool {
        let mut pending = false;
        argument.walk(&mut |value| {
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
                ExprKind::Local(_) | ExprKind::Narrowed(_) | ExprKind::Call { .. } => {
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
    fn read_operator_arguments(
        &mut self,
        (operator, public, dependent, candidate_evidence): (
            OperatorRef,
            &Signature,
            Option<&DependentPack>,
            bool,
        ),
        written: impl IntoIterator<Item = (Key, super::SourceUse, Option<Expr>)>,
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
                    .unwrap_or_else(|| super::inference::unknown_argument(&generic.kind).clone())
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
                        && node.ungrouped().reference()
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
                // the arguments the operator admits (GEN-17).
                let dependent_callback = (candidate_evidence
                    && dependent_function
                    && ready.is_none()
                    && self.uses_callback_evidence(&node))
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
                    .filter(|ty| *ty != Type::Unknown)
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
                            ty: Type::Unknown,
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
                    if !probing_callback {
                        given.explicit = Some(schema.clone());
                    }
                    given
                } else if dependent_positions.contains(&position)
                    && self.deferred_pack_function(&node)
                {
                    // FN-8 and FN-17: an entry of a pack declared for a
                    // function goes to that function's own parameters,
                    // one of which may take a function.
                    let value = Expr::unsettled(ExprKind::Unread, Type::Unknown, node.at());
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
                        Expr::unsettled(ExprKind::Unread, Type::Unknown, node.at())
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
        let mark = by_function.then(|| self.mark());
        let mut value = read(self, template);
        if mark.is_some_and(|mark| !self.take_back(mark, false)) {
            value.kind = ExprKind::Unread;
            value.ty = Type::Unknown;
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
    fn parent_list(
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
    pub(super) fn give(&mut self, key: Key, node: SourceUse) -> Given {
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
            && !super::position_selection::is_position_selection(self.env.program, operator)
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
            None => self.read_source(&node, Some(&Type::Unknown)),
        };
        // GEN-2, GEN-5: a nested call whose result nothing but its place
        // says, and which reported nothing, is read as the type the
        // candidate's input fixes, as a literal is.
        if !by_place
            && hint.is_none()
            && self.results.diagnostics.len() == mark.results.diagnostics
            && matches!(value.ty, Type::Unknown)
            && matches!(value.kind, ExprKind::Call { .. })
            && self.calls_operator(&node)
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
    fn written_operator_inputs_fit(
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
            super::position_selection::is_position_selection(self.env.program, operator);
        let at = Location::new(self.env.file, name.span);
        let pattern = if selects_position {
            super::expressions::ExpressionFit::InputPattern
        } else {
            super::expressions::ExpressionFit::OperatorInput(at)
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
                    || !selects_position && signature_fit && super::fit::misfit(&report)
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
                if super::fit::misfit(&mismatch) {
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
        if super::fit::not_null(Some(&expected)) == Some(&integer) {
            let mut leaves = Vec::new();
            value_leaves(&argument.value, &mut leaves);
            if (is_integer_literal(&argument.value) || argument.by_place && argument.retried)
                && super::fit::not_null(Some(&argument.value.ty)) == Some(&integer)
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
        let dependent = |argument: &Given| {
            let index = argument.key.generic_parameter(public)?;
            match &public.generics[index].kind {
                GenericKind::Value(declared) if names_parameter(declared) => {
                    Some((index, declared))
                }
                _ => None,
            }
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
            let ty = generic_value_place(declared, &own, &found);
            if !whole(&ty) || open(&ty) || names_parameter(&ty) || argument.value.ty == ty {
                continue;
            }
            if !self.may_reread() {
                return;
            }
            let mark = self.mark();
            let reported = self.results.diagnostics.len();
            let value = self.read_source(argument.source(), Some(&ty));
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
    fn type_named_generic_values(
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
                *ready = self.read_public_generic_value(&public.generics[index], &bindings, node);
            }
        }
    }

    /// Read a written option in its public type before ranking (GEN-8c).
    fn read_public_generic_value(
        &mut self,
        generic: &crate::types::GenericParameter,
        bindings: &[(Location, &Argument)],
        node: &SourceUse,
    ) -> Option<Expr> {
        let GenericKind::Value(declared) = &generic.kind else {
            return None;
        };
        let ty = substitute_within(declared, bindings);
        (whole(&ty) && !names_parameter(&ty)).then(|| {
            let value = self.read_source(node, Some(&ty));
            self.fit_input(value, &ty, &format!("the parameter `{}`", generic.name))
        })
    }

    /// GEN-8c: the values a call writes after the operator's name, each as
    /// the argument that gives it by name. A candidate then takes either
    /// spelling before its own default (GEN-8d). `read` is what each came to:
    /// one that is no value of its parameter was reported where it is written
    /// (ERR-9). Each has the type the operator declares for it, so the `1` of
    /// `score<1>(true)` is an `f64` where that is one (EXPR-5).
    fn values_after_name(
        &mut self,
        public: &Signature,
        sources: &[Option<super::Written<'_>>],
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
            let value = self.read_public_generic_value(generic, &bindings, &node);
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
        if super::shared_packs::forwards_caller_pack(&pack.types, &self.env.signature.generics) {
            let index = i64::try_from(index).ok()?;
            super::pack_lengths::tuple_element(self.env.program, &pack.types, index)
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
    fn operator_arguments(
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
    ) -> Vec<(Key, super::SourceUse, Option<Expr>)> {
        let (dependent, function) = dependent.unzip();
        let function = function.flatten();
        // Whether the parentheses have given the function (FN-18).
        let mut function_given = false;
        let mut named_seen = false;
        let mut position = 0;
        let mut names = HashSet::new();
        let mut filled = HashSet::new();
        let mut arguments = Vec::new();
        let fixed = public.positional_parameters().count();
        let has_named_pack = public
            .parameters
            .iter()
            .any(|parameter| parameter.pack == Some(Pack::Named));
        let tuple_named = |filled: &HashSet<usize>| {
            if written_pack.is_some() || !has_named_pack {
                return None;
            }
            super::arguments::tuple_named_parameter(public, |i| filled.contains(&i))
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
                    |(position, (source, value))| super::pack_entries::ForwardedArgument {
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
                    self.results.diagnostics.emit(error(
                        Category::Name,
                        codes::ARGUMENT_UNKNOWN,
                        at,
                        format!("`{}` has no parameter `{text}`", callee.text.as_ref()),
                        if brace || options.configuration.contains(text) {
                            "FN-18"
                        } else {
                            "EXPR-2"
                        },
                    ));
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
            let (bounds, written_out) = super::calls::call_pack_bounds(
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
    pub(super) fn operator_generic_arguments<'s>(
        &mut self,
        signature: &Signature,
        written: impl Iterator<Item = (&'s Key, &'s super::SourceUse)>,
        found: &mut [Option<Argument>],
    ) -> bool {
        let mut said = false;
        let mut pending: Vec<_> = written
            .filter_map(|(key, node)| Some((key.generic_parameter(signature)?, node)))
            .collect();
        while !pending.is_empty() {
            // GEN-13: named arguments may supply the parameters that fix
            // another argument's type, including a list's length. If all
            // remaining entries wait on each other, use ordinary recovery.
            let next = pending.iter().position(|&(index, _)| {
                let GenericKind::Value(ty) = &signature.generics[index].kind else {
                    return true;
                };
                !pending.iter().any(|&(other, _)| {
                    found[other].is_none() && mentions(ty, &[signature.generics[other].at])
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
            let expected = match &generic.kind {
                GenericKind::Value(ty) if mentions_any(ty) => {
                    let bindings: Vec<_> = signature
                        .generics
                        .iter()
                        .zip(&*found)
                        .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
                        .collect();
                    let ty = substitute_within(ty, &bindings);
                    (whole(&ty) && !names_parameter(&ty)).then_some(ty)
                }
                GenericKind::Value(ty) => Some(ty.clone()),
                _ => None,
            };
            let expected = expected.as_ref();
            self.remember_type_queries_in(node);
            let read = self.source_constant(node, expected);
            if let (Some(ty @ Type::Set(element)), Err(fault)) = (expected, &read)
                && **element == Type::Scalar(Scalar::Str)
                && let Some(report) = fault.report(
                    node.at(),
                    &format!("the generic value parameter `{}`", generic.name),
                    ty,
                )
            {
                // ERR-9: an expression read can already have checked the
                // very same pair of set members.
                if !self.results.diagnostics.as_slice().contains(&report) {
                    self.results.diagnostics.emit(report);
                }
            } else if let Some(why) = self.not_constant(&read, node.view(), expected) {
                let report = why.report(node.at(), &format!("`{}`", generic.name));
                self.results.diagnostics.emit(report);
            }
            found[index] = Some(Argument::Constant(Constant {
                text: super::operands::constant_text(node),
                value: read.unwrap_or(ConstantValue::Unknown),
            }));
            said = true;
        }
        said
    }

    /// FN-18: the operator owns the required entries in its braces.
    /// Candidate-only options are still judged during selection (GEN-6).
    pub(super) fn missing_configuration(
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
    pub(super) fn argument_value(&mut self, given: Given, ty: &Type, place: &str) -> Expr {
        let value = self.argument_read(given, ty);
        self.fit(value, ty, place)
    }

    /// Reads an argument before its place takes its form.
    pub(super) fn argument_read(&mut self, given: Given, ty: &Type) -> Expr {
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
fn lambda_kinds(public: &Signature, candidates: &[Candidate<'_>]) -> Vec<LambdaKind> {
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
fn public_function<'s>(public: &'s Signature, key: &Key) -> Option<&'s Type> {
    let parameter = &public.parameters[key.public_parameter(public)?];
    matches!(parameter.ty, Type::Function(_)).then_some(&parameter.ty)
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

/// GEN-6/17: public defaults keep the operator's resolved pack metadata,
/// independently of the chosen candidate's own generic packs.
fn with_operator_packs(
    (mut kind, ty): (ExprKind, Type),
    packs: Vec<hir::TypePackArgument>,
) -> (ExprKind, Type) {
    if !packs.is_empty()
        && let ExprKind::Call {
            callee:
                Callee::Candidate {
                    operator_type_packs,
                    ..
                }
                | Callee::Required {
                    operator_type_packs,
                    ..
                },
            ..
        } = &mut kind
    {
        *operator_type_packs = packs;
    }
    (kind, ty)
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
    super::fit::entry_count(node.entries().count())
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
                || match super::fit::not_null(Some(pattern)) {
                    Some(Type::Tuple(_)) => super::operands::branch_has_tail(node, |tail| {
                        tail.view().aggregate() == Some(crate::body::terms::Aggregate::Product)
                    }),
                    Some(Type::Result { .. }) => {
                        super::operands::branch_has_tail(node, |tail| tail.result_tag().is_some())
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
/// aggregate, block, or conditional) replaced by `Type::Unknown`. All else
/// is kept, so it still constrains callbacks normally (#3065): a string key,
/// a typed variable, or the `T?` of an `if` with no `else` (CTRL-10).
fn non_literal_type(value: &Expr) -> Type {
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
        return Type::Unknown;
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
fn types_literals(decided: &Type, probed: &Type, mask: &Type) -> bool {
    match (decided, probed, mask) {
        (Type::Unknown, _, _) | (_, Type::Unknown, _) => true,
        (Type::Scalar(Scalar::I64 | Scalar::F64), _, Type::Unknown) => true,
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

/// An inherited configuration default can read the operator's generic
/// arguments even when the call writes none (GEN-6, UNIT-7).
pub(super) fn has_generic_configuration_default(public: &Signature) -> bool {
    !public.generics.is_empty()
        && public
            .parameters
            .iter()
            .any(|parameter| parameter.configuration && parameter.has_default)
}

/// GEN-8. In `get<i64?>(global_state, key)` the call writes the type
/// of the bare result parameter of `get<V, S, K>(store: S, key: K) -> V`.
fn writes_result_type(public: &Signature, explicit: &[Option<Argument>]) -> bool {
    bare_result_parameter(public)
        .is_some_and(|index| matches!(explicit[index], Some(Argument::Type(_))))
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

/// True where `argument` is given for a parameter of `public` whose
/// template reflects a named pack (GEN-17).
fn reflected_callback(public: &Signature, argument: &Given) -> bool {
    argument.key.public_parameter(public).is_some_and(|slot| {
        matches!(&public.parameters[slot].ty, Type::Function(template)
            if template.named_pack.is_some())
    })
}

//! The call of one function, its arguments and generics against its
//! signature, and the construction of a struct (FN-4, EXPR-2, GEN-2,
//! TYPE-5), with what a graph settles of them later (FN-3). Part of the
//! typing pass ([`super`]); [`super::call_reads`] reads what the callee
//! names and comes here, and a call of an operator is read in
//! [`super::operators`].

use super::arguments::{applies, given_none};
use super::held::{
    connection_in_ordinary, hidden_window_rejection, holds_trace, null_is_omission, ordinary_place,
    temporal_ordinary_position_rejection,
};
use super::operands::{generic_default, has_ordered_block};
use super::shared_packs::{
    bind_packs, contextual_inputs, forwards_caller_pack, is_pack, packed_value_pattern,
    settled_packs, spreads_two_packs, supplies_pack, waiting_for_part, without_packs,
};
use crate::body::TokenSite;
use crate::declared::MemberTypes;
use crate::declared::is_optional;
use crate::layout_queries::LayoutChecks;
use crate::substitution::Specialization;
use crate::values::SourceUse;
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use std::collections::HashSet;

use hgl_diagnostics::{Category, Location};
use hgl_source::{FileId, Span};

use super::dependent_packs::{PackTypes, dependent_slot};
use super::fit::{display_sized_type, no_context, open, placed, unsized_at_sized_pattern, whole};
use super::held::trace_input_type;
use super::inference::{
    ExplicitGenerics, Inferred, Places, generic_value_place, has_tuple_equation, infer_complete,
    infer_from_place, known_arguments, may_widen, mentions, pack_bounds, partial_bindings,
    revisit_tuple_inputs, tuple_pack_bindings, widenable_parameter, widening_input,
};
use super::lifting::{fill_type, settle_type};
use super::requests::PlaceBinding;
use super::slots::{Slot, Takes, must_be_given, present, takes_any_size};
use super::unification::{
    TupleSplit, atomic_result_input, bare_parameter, expanded_pack, mentions_any,
    tuple_pack_cardinality, tuple_split, type_pack, whole_parameter,
};
use super::{Fact, Read, Typer};
use crate::declared::{
    bind_result, names_parameter, nested_delta_refuses, substitute_with_packs, substitute_within,
    with_open_deltas,
};
use crate::hir::{self, Callee, Expr, ExprKind, Form, ValueCategory};
use crate::program::{Binding, Declaration, DeclarationKind, Program, Role};
use crate::services::{callable_value_patterns, inferred_value_place};
use crate::types::{
    Argument, CallArguments, Constant, ConstantValue, Detail, GenericKind, GenericParameter,
    NamedKind, Parameter, Scalar, Signature, StructWidths, Type,
};
use crate::{codes, error};

/// GEN-13: sources of value arguments that must be checked once
/// their parameter types settle in a graph instance.
pub(super) struct DependentValues {
    name: TokenSite,
    supplied: Vec<(usize, SourceUse)>,
}

/// A call of one function, as each phase of its reading takes it
/// ([`Typer::call_function_with`]).
#[derive(Clone, Copy)]
struct FunctionCall<'c, 'a> {
    /// The callee's name as the call writes it.
    name: &'c TokenSite,
    /// The call's argument list.
    list: &'c SourceUse,
    /// The callee: the positions of its module and of its declaration.
    callee: (usize, usize),
    signature: &'a Signature,
    /// The type the call's place expects.
    expected: Option<&'c Type>,
    /// True where the call is the one an `eval` stands for (TST-5).
    evaluating: bool,
    /// TST-16: "A trace given to a `const fn` is an ordinary value
    /// there". Not in the call an eval stands for: a `const fn` that
    /// is an eval's target is lifted (FN-4), and its parameters take
    /// traces as any target's do (TST-5).
    listed: bool,
}

impl FunctionCall<'_, '_> {
    /// What a parameter takes: its type, or in an eval a trace for
    /// one that is not `const`. TST-5: "Each cell is one cycle's
    /// publication: it is read as the `delta<T>` (TYPE-16) of its
    /// parameter's type T". A type that names a generic parameter
    /// stands for its cells until they say what it is. The parts of a
    /// declared key are none of the caller's (TYPE-25.7).
    fn taken(&self, program: &Program, parameter: &Parameter, ty: Type) -> Type {
        let ty = ty.without_declared_key();
        if self.evaluating && !parameter.constant && !matches!(ty, Type::Function(_)) {
            trace_input_type(program, ty)
        } else {
            ty
        }
    }

    /// True where the callee declares a type pack (GEN-10).
    fn takes_type_pack(&self) -> bool {
        self.signature
            .generics
            .iter()
            .any(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
    }
}

/// What the phases after inference read of a generic call.
struct ReadCall<'c> {
    /// The arguments and what they say of the generic parameters.
    read: Inferred,
    slots: Vec<Slot<'c>>,
    /// What each parameter takes, generic parameters and all.
    patterns: Vec<Type>,
    /// The generic values the call writes, by their parameters (GEN-8).
    values: Vec<(usize, SourceUse)>,
    /// The type pack the call writes.
    written_pack: Option<hir::TypePackArgument>,
    /// The result and its place, kept as [`Places::result_fallback`] is.
    result_fallback: Option<(&'c Type, &'c Type)>,
    /// The default of each generic value parameter that has one (GEN-2).
    defaults: Vec<Option<Constant>>,
    /// GEN-2d: what the call and its requirements bound before any
    /// defaults, kept only when a law is unstated.
    bound: Vec<bool>,
    /// GEN-2d: indices of the defaults taken by this call, for the instance.
    taken: Vec<usize>,
    /// The defaults that rest on a law the call leaves unstated (GEN-18b).
    unstated: Vec<usize>,
    /// What was inferred, before a call that waits puts its defaults
    /// aside; empty where no law is unstated.
    inferred: Vec<Option<Argument>>,
    /// True where the call's place may yet say more (GEN-7).
    late: bool,
    /// True where a written generic argument was already reported.
    faulty: bool,
    /// How many diagnostics there were before the call's own.
    reported: usize,
}

/// The type packs of a generic call (GEN-10).
struct CallPacks {
    /// One for each generic parameter, where it is a pack that is known.
    by_generic: Vec<Option<hir::TypePackArgument>>,
    /// Those of `by_generic` that are known.
    known: Vec<hir::TypePackArgument>,
    /// True where a pack is decided once the graph types an argument.
    pending: bool,
}

/// GEN-18b, condition 5: the generic parameters of a call that are left to a
/// law the body does not state, or have no value but one that follows it.
#[derive(Default)]
struct Unstated {
    /// Nothing still to be known settles these: the call rejects (GEN-8).
    left: Vec<usize>,
    /// These wait: a default is last of all (GEN-8d).
    waiting: Vec<usize>,
}

/// GEN-2b.8: explicit arguments and a known result key fix key parts.
fn fixed_key_parameters(
    program: &Program,
    signature: &Signature,
    found: &[Option<Argument>],
    expected: Option<&Type>,
) -> Vec<Location> {
    signature
        .generics
        .iter()
        .zip(found)
        .filter(|(generic, argument)| {
            argument.is_some()
                || expected.is_some_and(|ty| !open(ty))
                    && signature.result.as_ref().is_some_and(|result| {
                        super::unification::key_mentions(program, result, generic.at)
                    })
        })
        .map(|(generic, _)| generic.at)
        .collect()
}

/// GEN-7c: whether an argument carries any of the caller's parameters.
fn forwards_any(argument: &Argument, own: &[Location]) -> bool {
    match argument {
        Argument::Type(ty) => mentions(ty, own),
        Argument::Constant(c) => c.value.names_one_of(own),
        Argument::NoResult => false,
    }
}

/// GEN-2d: an equality that used a default is itself a fallback. Keep
/// these apart from bindings that can prevent a default being taken.
fn before_defaults(found: &[Option<Argument>], fallback: &[bool]) -> Vec<bool> {
    found
        .iter()
        .zip(fallback)
        .map(|(value, fallback)| value.is_some() && !fallback)
        .collect()
}

/// What a generic call has yet to wait for before it is judged.
#[derive(Clone, Copy)]
struct Waits {
    /// GEN-10b, ERR-9: for a type pack.
    pack: bool,
    /// GEN-12, GEN-13: for the place of a written value.
    values: bool,
}

/// How far a generic call is judged (GEN-8, ERR-9).
#[derive(Clone, Copy)]
struct Judgement {
    /// True where nothing was reported and nothing is waited for.
    judged: bool,
    /// True where every generic parameter is resolved.
    resolved: bool,
    /// True where this read already reported the unresolved call or its tuple mismatch.
    reports_unresolved: bool,
    /// True where a resolved type is disallowed by a signature position.
    invalid_positions: bool,
}

/// The callee's generic parameters with what the call resolved them to.
#[derive(Clone, Copy)]
struct ResolvedCall<'r> {
    generics: &'r [Argument],
    type_packs: &'r [hir::TypePackArgument],
    /// Which of `generics`, by position, are defaults (GEN-2d).
    defaulted: &'r [usize],
    /// `generics`, each with its parameter.
    map: &'r [(Location, &'r Argument)],
    pack_types: &'r PackTypes<'r>,
}

impl Inferred {
    /// What each generic parameter is by the arguments, where they decided it.
    fn decided_by_arguments(&self) -> Vec<Option<Argument>> {
        let decided = |index: &usize| self.by_argument[*index] || self.by_tuples.contains(index);
        (self.found.iter().enumerate())
            .map(|(index, found)| found.clone().filter(|_| decided(&index)))
            .collect()
    }

    /// GEN-2b, TYPE-10: a list inferred from an argument fixes the
    /// size. Infer it again in declaration order so the instance
    /// distinguishes it from a written or expected unsized list.
    fn reopen_list_sizes(&mut self, places: &Places) {
        for argument in &self.arguments {
            if !whole(&argument.value.ty)
                && let Some(slot) = argument.parameter
                && let Some(index) = bare_parameter(present(places.patterns[slot]), places.generics)
                && self.by_argument[index]
                && matches!(&self.found[index], Some(Argument::Type(ty)) if takes_any_size(ty))
            {
                self.reopened.push(places.generics[index].at);
            }
        }
    }
}

impl<'a> Typer<'a> {
    // ---- Calls and constructions ----

    /// A direct call uses its selected signature. A callback parameter
    /// uses the function type in its local binding.
    pub(super) fn call_has_no_result(&self, callee: &Callee) -> bool {
        match callee {
            Callee::Parameter { parameter, .. } => self.flow.locals().get(*parameter).is_some_and(
                |local| matches!(&local.ty, Type::Function(template) if template.result.is_none()),
            ),
            callee => callee.has_result(self.env.program) == Some(false),
        }
    }

    /// Whether a name occupies a call's callee or a written argument
    /// position. The argument reader owns both parentheses and braces.
    pub(super) fn is_call_operand(&self, node: &SourceUse) -> bool {
        let Some(parent) = node.parent() else {
            return false;
        };
        parent.callee().is_some_and(|callee| callee == *node)
            || (parent.list_site().is_some()
                && self
                    .call_entries(&parent)
                    .into_iter()
                    .any(|(_, _, value)| value.ungrouped() == *node))
    }

    /// EXPR-10 retains the rules of intrinsic forms. Where a form has
    /// no named parameter, no brace entry can bind to it.
    pub(super) fn reject_configuration(&mut self, form: &TokenSite, list: &SourceUse) {
        self.reject_options(form, list.view());
    }

    /// EXPR-10: a form with no configurable parameters still reads each entry.
    pub(super) fn reject_options(
        &mut self,
        form: &crate::body::TokenSite,
        call: super::Written<'_>,
    ) {
        for input in call.inputs() {
            if let crate::body::terms::Role::Configuration(name) = &input.role
                && let Some(value) = call.child_use(input.value)
            {
                self.results.diagnostics.emit(error(
                    Category::Name,
                    codes::ARGUMENT_UNKNOWN,
                    Location::new(self.env.file, name.span),
                    format!("`{}` has no parameter `{}`", form.text, name.text),
                    "EXPR-10",
                ));
                self.expression_use(value, Some(&Type::Unknown));
            }
        }
    }

    /// A call this pass does not read: its arguments are read for what
    /// they report themselves, with nothing expected of them.
    pub(super) fn unread_call(&mut self, list: &SourceUse) -> (ExprKind, Type) {
        let arguments = self
            .call_entries(list)
            .into_iter()
            .map(|(_, _, value)| hir::Argument {
                parameter: None,
                pack: None,
                value: self.unknown_operand(&value),
            })
            .collect();
        (unread_call_kind(arguments), Type::Unknown)
    }

    /// A call that gives on a pack whose entries only an instance supplies
    /// (FN-19), `None` where the call can be read now. What the call leaves
    /// with nothing whatever the pack holds is reported here (FN-18).
    pub(super) fn defer_function_call(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        (module, declaration): (usize, usize),
        expected: Option<&Type>,
        given: Option<&CallArguments>,
    ) -> Option<(ExprKind, Type)> {
        let unit = &self.env.program.modules[module];
        let (result, named_tuple) = self.spread_receiver(list, unit, declaration, None);
        let reported = self.results.diagnostics.len();
        let keys = self.deferred_key_mark();
        let call = self.defer_pack_call_with(list, result, expected, named_tuple, |typer| {
            let evaluating = typer.modes.take_eval();
            typer
                .call_function_with(
                    name,
                    list,
                    (module, declaration),
                    expected,
                    given,
                    (evaluating, false),
                )
                .0
        })?;
        if self.results.diagnostics.len() == reported {
            self.check_unreached_parameters(name, list, (module, declaration));
        }
        // GEN-7c: the body is judged where it is declared, not in an instance.
        if self.results.diagnostics.len() == reported && self.env.inputs.pack_inputs.is_none() {
            let place = (given, expected);
            let read = self.deferred_key_mark() != keys;
            self.pending_call_requires(name, (module, declaration), list, place);
            self.record_deferred_keys((module, declaration), list, place, read);
        }
        Some(call)
    }

    /// FN-18, FN-19b: a call that gives on a pack is checked once an
    /// instance supplies the pack's entries. A parameter that no entry can
    /// reach is left with nothing in every instance, and is reported where
    /// the call is written, as the instance would report it (EXPR-2).
    ///
    /// FN-4: in composition the entries may decide which definition of a
    /// pair the call takes, so one of a pair is reported only where neither
    /// definition is given it. What one alone lacks is the instance's to say.
    fn check_unreached_parameters(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        (module, declaration): (usize, usize),
    ) {
        let mut missing = self.unreached_parameters(list, (module, declaration));
        if missing.is_empty() {
            return;
        }
        if self.modes.graph() {
            let declared = &self.env.program.modules[module].declarations;
            let named: Vec<usize> = (0..declared.len())
                .filter(|&index| declared[index].name == declared[declaration].name)
                .collect();
            if let (Some(value), Some(temporal)) = function_pair(self.env.program, module, &named) {
                let other = if value == declaration {
                    temporal
                } else {
                    value
                };
                let lacks = self.unreached_parameters(list, (module, other));
                missing.retain(|parameter| lacks.contains(parameter));
            }
        }
        for parameter in missing {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::ARGUMENT_MISSING,
                Location::new(self.env.file, name.span),
                given_none(name, parameter, Takes::Parameters.noun()),
                "EXPR-2",
            ));
        }
    }

    /// [`Typer::call_function`], with `evaluating` true where the call
    /// is the one an `eval` stands for (TST-5): "Const parameters
    /// receive configuration; temporal parameters receive contextually
    /// typed publication traces."
    pub(super) fn call_function_with(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        (module, declaration): (usize, usize),
        expected: Option<&Type>,
        given: Option<&CallArguments>,
        (evaluating, reads_activity): (bool, bool),
    ) -> (ExprKind, Type) {
        let flags = (evaluating, reads_activity, &mut Vec::new());
        self.read_function_call(name, list, (module, declaration), expected, given, flags)
    }

    /// [`Typer::call_function_with`], with `argued` given what the arguments
    /// themselves decide of the generic parameters, and neither the place, the
    /// `requires` nor a default.
    fn read_function_call(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        (module, declaration): (usize, usize),
        expected: Option<&Type>,
        given: Option<&CallArguments>,
        (evaluating, reads_activity, argued): (bool, bool, &mut Vec<Option<Argument>>),
    ) -> (ExprKind, Type) {
        let program = self.env.program;
        let Some(Detail::Callable(signature)) = program.modules[module].details.get(declaration)
        else {
            return self.unread_call(list);
        };
        if self.declined_expansion((module, declaration), given) {
            return self.unread_call(list);
        }
        let computed = self.deferred_computed_spread(list);
        let callee = &program.modules[module].declarations[declaration];
        let call = FunctionCall {
            name,
            list,
            callee: (module, declaration),
            signature,
            expected,
            evaluating,
            listed: !evaluating && matches!(callee.kind.role(), Some(Role::Value)),
        };
        let generics = &signature.generics;
        let explicit = self.explicit_generics(name, signature, list, given);
        let Some(ExplicitGenerics {
            fixed: mut found,
            faulty,
            pack: written_pack,
            sources,
        }) = explicit.filter(|_| !generics.is_empty())
        else {
            return self.call_without_generics(call, computed);
        };

        // GEN-8: "A call may give a generic value parameter of its
        // callee by name, among its named arguments". What the call
        // writes decides first (GEN-2).
        let value_names: Vec<&str> = generics
            .iter()
            .filter(|generic| matches!(generic.kind, GenericKind::Value(_)))
            .map(|generic| generic.name.as_str())
            .collect();
        let reported = self.results.diagnostics.len();
        let braces_only = dependent_slot(&program.modules[module], signature).is_some();
        let mut values = self.named_generics(list, signature, &mut found, braces_only);
        values.extend(self.dependent_written_values(given, signature, &sources));
        // FN-8d, EXPR-2: a generic value rejected in the braces of a call
        // with a pack declared for its callback, a `without` exclusion
        // given twice among them, leaves the pack's keys unknown (ERR-9).
        // A constant of the wrong type is read as unknown without a report
        // here; `generic_values` reports it, below or at the early return.
        let mistyped = values.iter().any(|(index, node)| {
            matches!(&found[*index], Some(Argument::Constant(constant))
                if matches!(constant.value, ConstantValue::Unknown))
                && !program.is_field_name_argument(node.owner, node.used)
        });
        let rejected_generics =
            braces_only && (self.results.diagnostics.len() != reported || mistyped);

        let expected = self.inference_place(call, given, &mut found, reads_activity);
        let call = FunctionCall { expected, ..call };

        // `let names: list<str> = repeat(3)` says what the `T` of
        // `repeat<T>(count: i64) -> list<T>` is, if the call does not write it.
        let fixed_keys = fixed_key_parameters(program, signature, &found, expected);
        let result_fallback = signature
            .result
            .as_ref()
            .zip(expected.filter(|ty| !no_context(ty)))
            .and_then(|(result, expected)| {
                infer_from_place(result, expected, false, generics, &mut found)
            });
        // The inputs.
        let slots = self.generic_slots(call, written_pack.as_ref(), &found);
        let patterns: Vec<Type> = signature
            .parameters
            .iter()
            .map(|parameter| call.taken(program, parameter, parameter.ty.clone()))
            .collect();
        let late = expected.is_some_and(|ty| self.place_settles_late(ty));
        let places = Places {
            slots: &slots,
            patterns: patterns.iter().collect(),
            generics,
            declaration: callee,
            fixed_keys,
            settled: !computed && !late,
            awaited: signature.result.as_ref().filter(|_| !computed && late),
            aside: &value_names,
            values: &values,
            written_pack: written_pack
                .as_ref()
                .map(|pack| (pack.parameter, pack.types.as_slice())),
            result_fallback,
            callable: Some((module, declaration, signature)),
            defer_endpoint_child: reads_activity && self.env.inputs.pack_inputs.is_none(),
            defaults: generics
                .iter()
                .map(|generic| self.default_constant(callee, generic))
                .collect(),
        };
        let mut read = self.infer_arguments(name, list, &places, found, Takes::Parameters);
        *argued = read.decided_by_arguments();
        if read.unknown && self.modes.graph() {
            read.reopen_list_sizes(&places);
        }
        let defaults = places.defaults;
        // GEN-2, GEN-7: the graph instance decides these.
        for (generic, found) in generics.iter().zip(&mut read.found) {
            if read.reopened.contains(&generic.at) {
                *found = None;
            }
        }
        let taken = read.omitted.defaults();
        let unstated = self.unstated_laws(call.callee, signature, &read.arguments, &taken);
        let (inferred, bound) = if unstated.is_empty() {
            (Vec::new(), Vec::new())
        } else {
            (
                read.found.clone(),
                before_defaults(&read.found, &read.omitted.fallback),
            )
        };
        let read = ReadCall {
            read,
            slots,
            patterns,
            values,
            written_pack,
            result_fallback,
            defaults,
            bound,
            taken,
            unstated,
            inferred,
            late,
            faulty,
            reported,
        };
        if computed || read.read.rejected_dependent || rejected_generics {
            return self.rejected_function_call(call, read, computed, rejected_generics);
        }
        self.judge_function_call(call, read)
    }

    /// [`Typer::binding_place`], after what goes before it: a nullable
    /// argument that decides the `T` of an `atomic<T>` result whose place is
    /// an `i64?` ([`atomic_result_input`]). The call is read on trial with no
    /// place for that alone.
    fn inference_place<'c>(
        &mut self,
        call: FunctionCall<'c, 'a>,
        given: Option<&CallArguments>,
        found: &mut [Option<Argument>],
        reads_activity: bool,
    ) -> Option<&'c Type> {
        let place = self.binding_place(call, given, found)?;
        if let Some(index) = atomic_result_input(call.signature, place, found)
            && self.may_reread()
        {
            let mark = self.mark();
            let mut argued = Vec::new();
            let flags = (call.evaluating, reads_activity, &mut argued);
            self.read_function_call(call.name, call.list, call.callee, None, given, flags);
            // ERR-9: a trial that is rejected says nothing of T.
            if self.take_back(mark, false)
                && let Some(Some(Argument::Type(ty @ Type::Nullable(_)))) = argued.get(index)
                && whole(ty)
            {
                found[index] = Some(Argument::Type(ty.clone()));
            }
        }
        Some(place)
    }

    /// The place of `call`, where it can bind the result. GEN-11a, condition
    /// 2: where the `requires` lists the type the call writes, one of `found`,
    /// and not the value that lifting passes of it, the place binds nothing
    /// and takes the result as an argument (FN-12).
    ///
    /// Where the list names a type that only the arguments say, the call is
    /// read on trial with no place for that alone.
    fn binding_place<'c>(
        &mut self,
        call: FunctionCall<'c, 'a>,
        given: Option<&CallArguments>,
        found: &[Option<Argument>],
    ) -> Option<&'c Type> {
        let place = call.expected?;
        if !self.modes.lifts_call(call.list.at()) {
            return Some(place);
        }
        let (module, declaration) = call.callee;
        let callee = crate::program::OperatorRef {
            module,
            declaration,
        };
        let mut binding = self.place_binding(callee, call.signature, (found, found), place);
        if binding == PlaceBinding::Waits && self.may_reread() {
            let mark = self.mark();
            let flags = (false, false);
            let (kind, _) =
                self.call_function_with(call.name, call.list, call.callee, None, given, flags);
            self.take_back(mark, false);
            if let ExprKind::Call { callee: read, .. } = &kind
                && read.generics().len() == found.len()
            {
                let known: Vec<_> = read.generics().iter().cloned().map(Some).collect();
                binding = self.place_binding(callee, call.signature, (found, &known), place);
            }
        }
        (binding != PlaceBinding::Open).then_some(place)
    }

    /// FN-4, GEN-29: whether the selected member of a pair, `callee`,
    /// takes no expansion the call writes, as its generic parameters have
    /// no type pack for one. What it has to say of that is reported.
    fn declined_expansion(
        &mut self,
        callee: (usize, usize),
        given: Option<&CallArguments>,
    ) -> bool {
        let Some(given) = given.filter(|given| {
            given
                .declined
                .iter()
                .any(|declined| declined.callee == callee)
        }) else {
            return false;
        };
        for declined in &given.declined {
            if declined.callee == callee
                && let Some(problem) = &declined.problem
            {
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::GENERIC_ARGUMENT_COUNT,
                    declined.at,
                    problem.clone(),
                    "GEN-29",
                ));
            }
        }
        true
    }

    /// The call of a function with no generic parameter, or with none
    /// this pass resolves: a type that names one is not known.
    fn call_without_generics(
        &mut self,
        call: FunctionCall<'_, 'a>,
        computed: bool,
    ) -> (ExprKind, Type) {
        let program = self.env.program;
        let FunctionCall {
            name,
            list,
            callee: (module, declaration),
            signature,
            ..
        } = call;
        let generics = &signature.generics;
        let enclosing = &self.env.signature.generics;
        let known = |ty: &Type| {
            if names_parameter(ty) {
                Type::Unknown
            } else {
                ty.clone()
            }
        };
        let slots: Vec<Slot> = signature
            .parameters
            .iter()
            .map(|parameter| Slot {
                name: &parameter.name,
                configuration: parameter.configuration,
                constant: parameter.constant,
                ty: call.taken(program, parameter, known(&parameter.ty)),
                required: must_be_given(parameter),
                pack: parameter.pack,
                pack_bounds: call_pack_bounds(parameter, generics, None, enclosing, program).0,
                written_out: None,
                type_pack: type_pack(parameter, generics),
                listed: call.listed,
                omits_null: null_is_omission(self.env.program, parameter),
                any_size: takes_any_size(&parameter.ty),
            })
            .collect();
        let reported = self.results.diagnostics.len();
        let mut checked = super::arguments::CheckedArguments::new(program, module, declaration);
        let arguments = self.bind_checked(name, list, &slots, Takes::Parameters, &mut checked);
        let ty = signature.result.as_ref().map_or(Type::Unknown, known);
        if computed {
            return (unread_call_kind(arguments), ty);
        }
        // GEN-3: a function with no generic parameter may state a
        // `requires` too, of types it names itself, and a call of
        // it is held to that. Not where something else was
        // reported of the call (ERR-9), nor where the function has
        // generic parameters this pass does not resolve.
        // UNIT-10: retain the entire call, including any module alias,
        // as the typed expression does when looking up this reading.
        let at = list.at();
        if generics.is_empty() && self.results.diagnostics.len() == reported {
            let laws = self.function_laws((module, declaration), &arguments);
            self.requires_met_with_laws(at, (module, declaration), &[], &laws);
        }
        let requirements = if generics.is_empty() {
            self.answers(module, declaration, &[])
        } else {
            Vec::new()
        };
        // OPS-2: a structural `==` that answers a requirement here
        // has an equality for each part (GEN-16), checked once the
        // enclosing candidates are ranked (GEN-5, FN-17).
        let given = given_types(&arguments);
        self.note_rejected_reading(reported, at, (module, declaration), (&[], &[]), &arguments);
        if !self.modes.defer_parts() {
            self.check_call_parts(at, (module, declaration), (&[], &given), &requirements);
        }
        let callee = Callee::Function {
            module,
            declaration,
            generics: Vec::new(),
            type_packs: Vec::new(),
            defaulted: Vec::new(),
            requirements,
            defer_pack_members: false,
            contextual: Vec::new(),
            test_candidates: self.env.test_candidates,
            options: None,
        };
        let mut kind = ExprKind::Call {
            callee,
            arguments,
            form: Form::Named,
            text: None,
            braced: Vec::new(),
            lifted: false,
        };
        self.finished_call(&mut kind, call.evaluating, checked);
        (kind, ty)
    }

    /// The slots of a generic call, whose types its arguments are yet to
    /// say. `found` is what the call writes and what its place expects.
    fn generic_slots(
        &self,
        call: FunctionCall<'_, 'a>,
        written_pack: Option<&hir::TypePackArgument>,
        found: &[Option<Argument>],
    ) -> Vec<Slot<'a>> {
        let generics = &call.signature.generics;
        let enclosing = &self.env.signature.generics;
        call.signature
            .parameters
            .iter()
            .map(|parameter| {
                let (pack_bounds, written_out) = call_pack_bounds(
                    parameter,
                    generics,
                    written_pack,
                    enclosing,
                    self.env.program,
                );
                Slot {
                    name: &parameter.name,
                    configuration: parameter.configuration,
                    constant: parameter.constant,
                    ty: match &parameter.ty {
                        Type::Endpoint(_) => Type::Endpoint(Box::new(Type::Unknown)),
                        _ => Type::Unknown,
                    },
                    required: must_be_given(parameter),
                    pack: parameter.pack,
                    pack_bounds,
                    written_out,
                    type_pack: type_pack(parameter, generics),
                    listed: call.listed,
                    omits_null: null_is_omission(self.env.program, parameter),
                    // GEN-2b: what the call writes and what its place expects
                    // are found already, and no argument is read yet.
                    any_size: takes_any_size(&parameter.ty)
                        || bare_parameter(present(&parameter.ty), generics)
                            .is_some_and(|index| found[index].is_some()),
                }
            })
            .collect()
    }

    /// FN-8: an argument the callback's pack rejects is reported at
    /// the call alone. Without the pack's keys the callee's body
    /// would report what follows from that rejection (#1628). A call
    /// with a `computed` spread is not judged either (FN-19).
    fn rejected_function_call(
        &mut self,
        call: FunctionCall<'_, 'a>,
        mut read: ReadCall<'_>,
        computed: bool,
        rejected_generics: bool,
    ) -> (ExprKind, Type) {
        let FunctionCall {
            name,
            callee,
            signature,
            ..
        } = call;
        // ERR-9: the mismatch of a braced value is the one report.
        if rejected_generics && !computed {
            self.generic_values(name, signature, &read.values, &[], &mut read.read.found);
        }
        if computed && !read.faulty && self.results.diagnostics.len() == read.reported {
            let left = self
                .unstated_left(call, &read, &read.read.type_packs, read.late, true)
                .left;
            self.report_unstated_defaults(name, callee, signature, &read.read.arguments, &left);
        }
        (unread_call_kind(read.read.arguments), Type::Unknown)
    }

    /// The phases of a generic call whose arguments are read: its type
    /// packs, the values that wait for them, what is left unresolved, and
    /// the call itself.
    fn judge_function_call(
        &mut self,
        call: FunctionCall<'_, 'a>,
        mut read: ReadCall<'_>,
    ) -> (ExprKind, Type) {
        let mut packs = self.call_type_packs(call, &mut read);
        let waits = self.settle_generic_values(call, &mut read, &packs);
        // GEN-31: retain sequences resolved by the final requirement pass.
        for pack in tuple_pack_bindings(
            &call.signature.generics,
            &mut read.read.found,
            &self.env.signature.generics,
        ) {
            if packs.by_generic[pack.parameter].is_none() {
                packs.by_generic[pack.parameter] = Some(pack.clone());
                packs.known.push(pack);
            }
        }
        packs.known.sort_by_key(|pack| pack.parameter);
        self.check_inferred_inputs(call, &read);
        let unstated = self.settle_unstated(call, &mut read, &packs.known, waits);
        let judgement = self.judge_unresolved(call, &read, &packs, (waits, &unstated));
        // ERR-9: a rejected input cannot make an instance from the
        // expected result alone.
        if judgement.invalid_positions
            || read.read.unknown
                && read.read.arguments.iter().any(|argument| {
                    self.flow.reads_rejected_local(&argument.value)
                        || self.results.diagnostics.as_slice().iter().any(|report| {
                            report.severity == hgl_diagnostics::Severity::Error
                                && super::requirements::contains_location(
                                    argument.value.at,
                                    report.primary,
                                )
                        })
                })
        {
            return (unread_call_kind(read.read.arguments), Type::Unknown);
        }
        self.finish_function_call(call, read, packs, (judgement, waits))
    }

    /// GEN-10: whether the pack at `index` is that of a whole tuple that
    /// settles late, and has no provisional width. Values sharing the pack
    /// must wait for that capture.
    fn is_late_tuple(&self, call: FunctionCall<'_, 'a>, read: &ReadCall<'_>, index: usize) -> bool {
        let Inferred {
            unknown,
            contextual,
            arguments,
            ..
        } = &read.read;
        (*unknown || !contextual.is_empty())
            && self.modes.graph()
            && !call.evaluating
            && !self.env.signature.generics.is_empty()
            && !read
                .written_pack
                .as_ref()
                .is_some_and(|pack| pack.parameter == index)
            && tuple_supplies(
                self.env.program,
                call.signature,
                arguments,
                contextual,
                index,
            )
    }

    /// The type packs of a generic call: those it writes, those its
    /// arguments give and those its callbacks reflect, in that order.
    fn call_type_packs(&self, call: FunctionCall<'_, 'a>, read: &mut ReadCall<'_>) -> CallPacks {
        let generics = &call.signature.generics;
        let reflected = std::mem::take(&mut read.read.type_packs);
        let read = &*read;
        let written_pack = &read.written_pack;
        let mut type_packs = vec![None; generics.len()];
        // GEN-29a (proposed): types written for the pack that expand a
        // pack of the caller's are the pack as written, not one entry for
        // each argument written out for them.
        if let Some(pack) = written_pack
            .as_ref()
            .filter(|pack| forwards_caller_pack(&pack.types, &self.env.signature.generics))
        {
            type_packs[pack.parameter] = Some(pack.clone());
        }
        // FN-8 and GEN-10: collect the individual types in capture order.
        for (slot, parameter) in call.signature.parameters.iter().enumerate() {
            if let Some(index) = type_pack(parameter, generics)
                && !self.is_late_tuple(call, read, index)
            {
                type_packs[index]
                    .get_or_insert_with(|| self.captured_pack(call, read, (slot, index)));
            }
        }
        if let Some(pack) = written_pack {
            type_packs[pack.parameter].get_or_insert_with(|| pack.clone());
        }
        for mut pack in reflected {
            let index = pack.parameter;
            // GEN-10: a tuple parameter's pack member that the graph
            // has yet to type is completed from that argument when it
            // settles, and the call is judged then.
            pack.infer_from_arguments = self.modes.graph()
                && !self.env.signature.generics.is_empty()
                && !call.evaluating
                && pack.forwarded_from.is_none()
                && pack.reflected.is_none()
                && !written_pack
                    .as_ref()
                    .is_some_and(|written| written.parameter == index)
                // FN-8: a contextual value needs the tuple's capture,
                // so it cannot prevent that capture from settling.
                && pack.types.iter().any(|ty| !whole(ty));
            type_packs[index] = Some(pack);
        }
        let known: Vec<_> = type_packs.iter().flatten().cloned().collect();
        let pending = known.iter().any(|pack| pack.infer_from_arguments)
            || generics.iter().enumerate().any(|(index, generic)| {
                matches!(generic.kind, GenericKind::Pack { .. })
                    && type_packs[index].is_none()
                    && self.is_late_tuple(call, read, index)
            });
        CallPacks {
            by_generic: type_packs,
            known,
            pending,
        }
    }

    /// The types the arguments given to the parameter at `slot` give its
    /// pack, the generic parameter at `index`, in capture order (FN-8,
    /// GEN-10).
    fn captured_pack(
        &self,
        call: FunctionCall<'_, 'a>,
        read: &ReadCall<'_>,
        (slot, index): (usize, usize),
    ) -> hir::TypePackArgument {
        let arguments = &read.read.arguments;
        let written = read
            .written_pack
            .as_ref()
            .filter(|pack| pack.parameter == index);
        let entries: Vec<_> = arguments
            .iter()
            .filter(|argument| argument.parameter == Some(slot))
            .enumerate()
            .map(|(position, argument)| {
                // GEN-17, TYPE-9, TYPE-10, TYPE-12: a fitted
                // expression can keep its own type at a fixed input.
                let fixed = written
                    .and_then(|pack| pack.types.get(position))
                    .or_else(|| {
                        super::shared_packs::fixed_input(&read.read.value_prefixes, index, position)
                    });
                let ty = if let Some(ty) = fixed {
                    ty.clone()
                } else {
                    self.pack_entry_type(&read.slots[slot], &argument.value, call.evaluating)
                };
                let key = argument
                    .pack
                    .clone()
                    .unwrap_or(hir::PackKey::Position(position));
                (key, ty)
            })
            .collect();
        let mut pack = hir::TypePackArgument::keyed(index, entries);
        let deferred_borrow = arguments.iter().any(|argument| {
            argument.parameter == Some(slot)
                && matches!(&argument.value.kind, ExprKind::ChildEndpointOf(entry)
                    if matches!(entry.kind, ExprKind::DeferredPackRead))
        });
        pack.infer_from_arguments = (self.modes.graph() || deferred_borrow)
            && !self.env.signature.generics.is_empty()
            && !call.evaluating
            && written.is_none()
            && !read.read.missing_pack_context.contains(&index)
            && pack.types.iter().any(|ty| !whole(ty));
        pack
    }

    /// Reads the generic values the call writes and the defaults it takes
    /// (GEN-2, GEN-13), or those that are ready where the call waits.
    fn settle_generic_values(
        &mut self,
        call: FunctionCall<'_, 'a>,
        read: &mut ReadCall<'_>,
        packs: &CallPacks,
    ) -> Waits {
        let program = self.env.program;
        let FunctionCall {
            name,
            callee: (module, declaration),
            signature,
            ..
        } = call;
        let generics = &signature.generics;
        let callee = &program.modules[module].declarations[declaration];
        let Inferred {
            found,
            unknown,
            omitted,
            contextual,
            ..
        } = &mut read.read;
        let values = &mut read.values;
        // GEN-10b, ERR-9: even the only witness of an `any` can still be
        // unknown. Neither a trial binding nor its absence decides the call.
        let wait_for_pack = packs.pending
            && (*unknown || !contextual.is_empty() || callee.written_condition(program).is_some());
        // GEN-12, GEN-13: an ordinary input can still decide the
        // place of a written value even if all packs are known. Keep
        // that value and the defaults it may preempt for the instance.
        let wait_for_values = *unknown
            && self.modes.graph()
            && !self.env.signature.generics.is_empty()
            && !packs.known.is_empty()
            && values.iter().any(|(slot, _)| {
                callable_value_patterns(program, signature, *slot)
                    .iter()
                    .any(|ty| {
                        generics
                            .iter()
                            .zip(&*found)
                            .any(|(generic, value)| value.is_none() && mentions(ty, &[generic.at]))
                    })
            });
        if wait_for_pack || wait_for_values {
            // GEN-2d: contextual defaults and values derived from them
            // must leave room for bindings from the settled arguments.
            for (value, provisional) in found.iter_mut().zip(&omitted.fallback) {
                if *provisional {
                    *value = None;
                }
            }
            // GEN-13: a pending witness can still supply the place
            // of a written literal. Its retained source is read then.
            let ready = ready_values(program, signature, values, found, &packs.known);
            self.generic_values(name, signature, &ready, &packs.known, found);
        } else {
            self.settle_omitted_generics(call, read, packs);
        }
        Waits {
            pack: wait_for_pack,
            values: wait_for_values,
        }
    }

    /// Reads the generic values the call writes and settles what it omits,
    /// with every pack of `packs` known (GEN-2d, GEN-10b).
    fn settle_omitted_generics(
        &mut self,
        call: FunctionCall<'_, 'a>,
        read: &mut ReadCall<'_>,
        packs: &CallPacks,
    ) {
        let FunctionCall {
            name,
            callee: (module, declaration),
            signature,
            ..
        } = call;
        let generics = &signature.generics;
        let callee = &self.env.program.modules[module].declarations[declaration];
        let Inferred {
            arguments,
            found,
            omitted,
            ..
        } = &mut read.read;
        let values = &read.values;
        // GEN-2d, GEN-10b: every pack is known now, so what an `any`
        // binds comes before the defaults taken while they were not.
        omitted.withdraw(found);
        let mut defaults = read.defaults.clone();
        let settle = |typer: &Self, defaults: &[_], found: &mut [Option<Argument>]| {
            let defaults = (defaults, &HashSet::new());
            typer.settle_omitted(callee, generics, &packs.known, defaults, found)
        };
        if !values.is_empty() {
            // GEN-13: what the call writes takes its parameter's type,
            // which a binding or a default may complete.
            let mut trial = found.clone();
            settle(self, &defaults, &mut trial);
            let open: Vec<bool> = trial.iter().map(Option::is_none).collect();
            self.generic_values(name, signature, values, &packs.known, &mut trial);
            for (index, value) in trial.into_iter().enumerate() {
                if open[index] || values.iter().any(|(written, _)| *written == index) {
                    found[index] = value;
                }
            }
        }
        let omitted = settle(self, &defaults, found);
        if !read.unstated.is_empty() {
            // GEN-10b: dependencies must use the bindings from the
            // reflected packs, before any law default is taken.
            read.bound = before_defaults(found, &omitted.fallback);
        }
        let mut defaulted = omitted.defaults();
        self.function_law_defaults(call.callee, signature, arguments, &defaulted, found);
        // GEN-18b, condition 5: a law that the body does not state has no
        // default to take again. The `requires` may still bind it.
        for &index in &defaulted {
            if found[index].is_none() {
                defaults[index] = None;
            }
        }
        // GEN-18: a law that the function given answers may complete a
        // binding or another default, which wait for its value.
        let before = found.clone();
        for (value, &resolved) in found.iter_mut().zip(&omitted.resolved) {
            if resolved
                && matches!(value, Some(Argument::Constant(constant))
                    if crate::constant::contains_unknown(&constant.value))
            {
                *value = None;
            }
        }
        let omitted = settle(self, &defaults, found);
        if read.late {
            // GEN-3: what follows such a law waits with it for the place.
            for (value, before) in found.iter_mut().zip(before) {
                *value = value.take().or(before);
            }
        }
        defaulted.extend(omitted.defaults());
        defaulted.sort_unstable();
        defaulted.dedup();
        read.taken.clone_from(&defaulted);
        read.taken
            .retain(|&index| omitted.defaulted[index] || !omitted.resolved[index]);
        if !defaulted.is_empty() {
            self.generic_defaults(
                Location::new(self.env.file, name.span),
                callee,
                generics,
                &defaulted,
                found,
            );
        }
    }

    /// Checks what was inferred against the arguments and the place it
    /// came from, and an unsized list at a sized pattern (TYPE-10).
    fn check_inferred_inputs(&mut self, call: FunctionCall<'_, 'a>, read: &ReadCall<'_>) {
        let FunctionCall {
            signature, listed, ..
        } = call;
        let generics = &signature.generics;
        let Inferred {
            arguments,
            found,
            unknown,
            ..
        } = &read.read;
        let patterns = &read.patterns;
        if !read.faulty && self.results.diagnostics.len() == read.reported {
            let inputs = self.pattern_inputs((listed, arguments), |slot| &patterns[slot]);
            let place = signature.result.as_ref().zip(call.expected);
            let at = Location::new(self.env.file, call.name.span);
            self.check_inferred_values(at, generics, place, &inputs, found);
        }

        if !read.faulty && self.results.diagnostics.len() == read.reported && !unknown {
            let resolved_map: Vec<(Location, &Argument)> = generics
                .iter()
                .zip(found)
                .filter_map(|(generic, argument)| Some((generic.at, argument.as_ref()?)))
                .collect();
            for argument in arguments {
                let Some(index) = argument.parameter else {
                    continue;
                };
                if open(&argument.value.ty) {
                    continue;
                }
                let pattern = &patterns[index];
                let name = &signature.parameters[index].name;
                if self.reject_settled_null(pattern, &argument.value, (generics, found), name) {
                    continue;
                }
                let actual = self.inferred_from(listed, &argument.value, Takes::Parameters);
                let actual =
                    self.inference_input(pattern, &actual, generics, found, read.result_fallback);
                if unsized_at_sized_pattern(pattern, actual) {
                    let shown_actual = display_sized_type(actual);
                    let expected = substitute_within(pattern, &resolved_map);
                    let shown_expected = display_sized_type(&expected);
                    self.results.diagnostics.emit(
                        error(
                            Category::Type,
                            codes::TYPE_MISMATCH,
                            argument.value.at,
                            format!(
                                "this is `{shown_actual}`, and the parameter `{}` is `{shown_expected}`",
                                signature.parameters[index].name
                            ),
                            "TYPE-10",
                        )
                        .with_note("a sized list pattern does not admit an unsized list"),
                    );
                }
            }
        }
    }

    /// FN-11, ERR-15: a connection of `T?` given to a parameter declared `T`
    /// or `atomic<T>` rejects where T was decided as a type that is not
    /// nullable (GEN-2b). True where it is reported.
    fn reject_settled_null(
        &mut self,
        pattern: &Type,
        value: &Expr,
        (generics, found): (&[GenericParameter], &[Option<Argument>]),
        name: &str,
    ) -> bool {
        let ExprKind::NullRead { value: given, .. } = &value.kind else {
            return false;
        };
        let Some(Argument::Type(decided)) =
            whole_parameter(pattern, generics).and_then(|index| found[index].as_ref())
        else {
            return false;
        };
        // TYPE-9, TYPE-14: a `?` that marks omission publishes no null. That of
        // an `atomic<T>?` does so, or waits for T to say, in the instance.
        let omits = self.omission_removed(&given.ty) != &given.ty
            || matches!(&given.ty, Type::Nullable(inner) if matches!(**inner, Type::Atomic(_)));
        if matches!(decided, Type::Nullable(_))
            || matches!(given.kind, ExprKind::Raised { .. })
            || !self.composes(given)
            || omits
        {
            return false;
        }
        self.results.diagnostics.emit(
            error(
                Category::Type,
                codes::TYPE_MISMATCH,
                value.at,
                format!(
                    "this is a connection of `{}`, and the parameter `{name}` is `{decided}`",
                    given.ty
                ),
                "ERR-15",
            )
            .with_note("a connection that can publish a null is given to a nullable parameter"),
        );
        true
    }

    /// GEN-18b, condition 5: a law that an instance may yet settle keeps
    /// its default, whose value is not known, as the arguments read with it
    /// do. One that the place alone may settle has no value until it does.
    /// What follows such a law does as the law does.
    fn settle_unstated(
        &mut self,
        call: FunctionCall<'_, 'a>,
        read: &mut ReadCall<'_>,
        packs: &[hir::TypePackArgument],
        waits: Waits,
    ) -> Unstated {
        if !read.unstated.is_empty() && !(waits.pack || waits.values) {
            for index in self.unstated_left(call, read, packs, false, false).waiting {
                if read.read.found[index].is_none() {
                    read.read.found[index] = read.inferred[index].clone();
                }
            }
        }
        let unstated = self.unstated_left(call, read, packs, read.late, false);
        // GEN-8: what follows such a law is as unresolved as the law is.
        for &index in &unstated.left {
            read.read.found[index] = None;
        }
        unstated
    }

    /// GEN-8: "A call rejects when it leaves a generic parameter
    /// unresolved." Not where something else was reported, or an
    /// argument is not known: what would have said what the
    /// parameter is may be what is missing (ERR-9).
    ///
    /// Where the call's place is not known, the type it expects may
    /// yet say what a parameter of the result is: the call then has
    /// no whole type and is read again once the place is known. A
    /// parameter the result does not name is never resolved that
    /// way, so it is reported here: the `N` of
    /// `tag<const N: i64>(x: i64) -> i64` in `same(tag(1), 2)`.
    fn judge_unresolved(
        &mut self,
        call: FunctionCall<'_, 'a>,
        read: &ReadCall<'_>,
        packs: &CallPacks,
        (waits, unstated): (Waits, &Unstated),
    ) -> Judgement {
        let FunctionCall {
            name,
            callee,
            signature,
            ..
        } = call;
        let generics = &signature.generics;
        let Inferred {
            arguments, found, ..
        } = &read.read;
        let place_unknown = call.expected.is_some_and(|ty| self.place_settles_late(ty));
        let unresolved: Vec<&str> = generics
            .iter()
            .enumerate()
            .zip(found)
            .zip(&packs.by_generic)
            .filter(|((_, found), pack)| {
                found.is_none()
                    && pack.as_ref().is_none_or(|pack| {
                        !pack.infer_from_arguments && pack.types.iter().any(|ty| !whole(ty))
                    })
            })
            .map(|((generic, _), _)| generic)
            // GEN-3, GEN-8d: nor a law that something may yet settle, nor what
            // follows that law, by an equality or by its own default.
            .filter(|(index, _)| !unstated.waiting.contains(index))
            .filter(|(_, generic)| {
                !place_unknown
                    || !signature
                        .result
                        .as_ref()
                        .is_some_and(|result| mentions(result, &[generic.at]))
            })
            .map(|(_, generic)| generic.name.as_str())
            .collect();
        let unreported = !read.faulty && self.results.diagnostics.len() == read.reported;
        let judged = unreported && !read.read.unknown && !waits.pack;
        if unreported && !judged {
            self.report_unstated_defaults(name, callee, signature, arguments, &unstated.left);
        }
        let at = Location::new(
            self.env.file,
            Span::new(name.span.start, call.list.span().end),
        );
        let requires_rejects = judged
            && !unresolved.is_empty()
            && self.pack_requires_rejects(at, callee, found, &packs.known);
        let tuple_rejects = judged
            && !unresolved.is_empty()
            && !requires_rejects
            && self.report_unfitting_argument(call, read, packs);
        let reports_unresolved = judged && !unresolved.is_empty() && !requires_rejects;
        if reports_unresolved && !tuple_rejects {
            let without: Vec<_> = (0..generics.len())
                .filter(|&index| unresolved.contains(&generics[index].name.as_str()))
                .collect();
            let laws = self.unstated_defaults(callee, signature, arguments, &without);
            self.report_unresolved(name, &unresolved, laws);
        }

        let before_positions = self.results.diagnostics.len();
        if judged && !tuple_rejects && !reports_unresolved && !requires_rejects {
            self.check_generic_positions(
                (name.text.as_ref(), call.listed),
                Location::new(self.env.file, name.span),
                signature,
                (found.iter().map(Option::as_ref), &packs.known),
            );
        }
        Judgement {
            judged,
            resolved: unresolved.is_empty(),
            reports_unresolved,
            invalid_positions: self.results.diagnostics.len() != before_positions,
        }
    }

    /// GEN-2b and GEN-31: a known tuple, and a value given to a delta of a
    /// delta (TYPE-16), must fit the shape even where
    /// inference could not decide one of its parameters. Test that shape
    /// with holes for unbound types, without adding any inferred bindings.
    fn report_unfitting_argument(
        &mut self,
        call: FunctionCall<'_, 'a>,
        read: &ReadCall<'_>,
        packs: &CallPacks,
    ) -> bool {
        let generics = &call.signature.generics;
        let mut map = partial_bindings(generics, &read.read.found);
        map.retain(|(at, _)| !generics.iter().any(|each| each.at == *at && is_pack(each)));
        let known = |index: usize| {
            packs.by_generic[index]
                .as_ref()
                .filter(|pack| !pack.infer_from_arguments && pack.forwarded_from.is_none())
                .map(|pack| pack.types.as_slice())
        };
        for argument in &read.read.arguments {
            let Some(slot) = argument.parameter else {
                continue;
            };
            let pattern = &read.patterns[slot];
            let actual = self.inferred_from(call.listed, &argument.value, Takes::Parameters);
            if nested_delta_refuses(&substitute_within(pattern, &map), &actual) {
                self.report_argument_mismatch(argument.value.at, &actual, pattern);
                return true;
            }
            let (Type::Tuple(patterns), Type::Tuple(elements)) = (pattern, &actual) else {
                continue;
            };
            if !whole(&actual)
                || elements
                    .iter()
                    .any(|element| expanded_pack(element, &self.env.signature.generics).is_some())
            {
                continue;
            }
            let split = tuple_split(
                patterns,
                elements.len(),
                |pattern| expanded_pack(pattern, generics),
                |index| known(index).map(<[Type]>::len),
            );
            let inferred = match split {
                TupleSplit::Known => None,
                TupleSplit::Inferred { index, width } => Some((index, width)),
                TupleSplit::Ambiguous => continue,
                TupleSplit::Impossible => {
                    self.report_argument_mismatch(argument.value.at, &actual, pattern);
                    return true;
                }
            };
            let pack = |at| {
                let index = generics.iter().position(|generic| generic.at == at)?;
                known(index).map(|types| types.to_vec()).or_else(|| {
                    let (inferred, length) = inferred?;
                    (index == inferred).then(|| vec![Type::Unknown; length])
                })
            };
            let expected = substitute_with_packs(pattern, &map, &|_, _, _| None, &pack, 1);
            let expected = with_open_deltas(expected);
            if !self.admits_tuple(&expected, &argument.value, &actual) {
                self.report_argument_mismatch(argument.value.at, &actual, pattern);
                return true;
            }
        }
        false
    }

    fn report_argument_mismatch(&mut self, at: Location, actual: &Type, pattern: &Type) {
        let tuple = matches!(actual, Type::Tuple(_));
        let what = if tuple { "tuple has" } else { "has" };
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::TYPE_MISMATCH,
            at,
            format!("this {what} type `{actual}`, which does not fit `{pattern}`"),
            "GEN-2b",
        ));
    }

    /// The generic call and its result, with what was found in place. A
    /// result that still names a parameter nothing resolved is not known.
    fn finish_function_call(
        &mut self,
        call: FunctionCall<'_, 'a>,
        read: ReadCall<'_>,
        packs: CallPacks,
        (judgement, waits): (Judgement, Waits),
    ) -> (ExprKind, Type) {
        let FunctionCall {
            name,
            list,
            callee: (module, declaration),
            signature,
            ..
        } = call;
        let generics = &signature.generics;
        let at = Location::new(self.env.file, Span::new(name.span.start, list.span().end));
        let own: Vec<Location> = generics.iter().map(|generic| generic.at).collect();
        let mut resolved: Vec<Argument> = read
            .read
            .found
            .into_iter()
            .map(|found| found.unwrap_or(Argument::Type(Type::Unknown)))
            .collect();
        let arguments = read.read.arguments;
        let mut type_packs: Vec<_> = packs.by_generic.into_iter().flatten().collect();
        if crate::services::parameter_kind(self.env.program, (module, declaration)).is_some() {
            self.env.program.normalize_service_arguments(
                (module, declaration),
                &mut resolved,
                &mut type_packs,
            );
        }
        let map: Vec<(Location, &Argument)> = own.iter().copied().zip(&resolved).collect();
        // TYPE-10, TYPE-11, SVC-42: the sizes and the keys the callee's
        // parameters and result have with what was resolved.
        self.instance_parts(
            (at, name.text.as_ref()),
            (module, declaration),
            (&own, &resolved, &type_packs),
            &arguments,
        );
        self.call_timeout((at, (module, declaration)), &arguments, &resolved);
        let pack_types = PackTypes::new(generics, &type_packs);
        // GEN-2b, GEN-13a: a written constant that still awaits its
        // place can change the result's type during graph replay.
        let result = signature.result.as_ref().filter(|result| {
            !(waits.pack || waits.values)
                || !read.values.iter().any(|(index, _)| {
                    callable_value_patterns(self.env.program, signature, *index)
                        .iter()
                        .any(|ty| inferred_value_place(signature, *index, ty))
                        && mentions(result, &[generics[*index].at])
                })
        });
        let mut ty = bind_result(result, &map).map_or(Type::Unknown, |result| {
            placed(
                self.env.program.resolve_instance_type(
                    pack_types.project(result, &map).unwrap_or(Type::Unknown),
                ),
                &own,
            )
        });
        let (requirements, defer_pack_members) = self.function_requirements(
            call,
            &arguments,
            ResolvedCall {
                generics: &resolved,
                type_packs: &type_packs,
                defaulted: &read.taken,
                map: &map,
                pack_types: &pack_types,
            },
            (judgement, read.reported),
        );
        // ERR-9: a rejection already reported here must not be diagnosed
        // again, by the graph when its pack settles or by the instance of
        // a callback and the inputs a pack keeps for it.
        if (packs.pending || !type_packs.is_empty())
            && (read.faulty
                || self.results.diagnostics.as_slice()[read.reported..]
                    .iter()
                    .any(|report| report.severity == hgl_diagnostics::Severity::Error))
        {
            return (unread_call_kind(arguments), ty);
        }
        // GEN-13, GEN-32: graph settlement can read dependent defaults or
        // blame a written named pack entry at its label.
        if self.modes.graph()
            && (signature.parameters.iter().any(|parameter| {
                parameter.pack == Some(crate::types::Pack::Named)
                    && type_pack(parameter, generics).is_some()
            }) || (0..generics.len()).any(|index| {
                callable_value_patterns(self.env.program, signature, index)
                    .iter()
                    .any(|ty| mentions(ty, &own))
            }))
        {
            self.retain_read(Read::Defaults, list.at(), list.view());
        }
        let callee = Callee::Function {
            module,
            declaration,
            generics: resolved,
            type_packs,
            defaulted: read.taken,
            requirements,
            defer_pack_members,
            options: None,
            test_candidates: self.env.test_candidates,
            contextual: if !read.faulty && self.results.diagnostics.len() == read.reported {
                read.read.contextual
            } else {
                Vec::new()
            },
        };
        let mut kind = ExprKind::Call {
            callee,
            arguments,
            form: Form::Named,
            text: None,
            braced: Vec::new(),
            lifted: false,
        };
        self.finished_call(&mut kind, call.evaluating, read.read.checked);
        if !call.evaluating && self.results.diagnostics.len() == read.reported {
            (kind, ty) = self.settle_where_written(call, read.late, (kind, ty));
        }
        // FN-17c, ERR-9: a rejected null-only callback leaves no payload
        // for the caller to check. Avoid a second mismatch on the `_?`.
        if matches!(&ty, Type::Nullable(inner) if **inner == Type::Unknown)
            && self.results.diagnostics.as_slice()[read.reported..]
                .iter()
                .any(|fault| fault.code.as_str() == codes::NULL_CONTEXT)
        {
            return (kind, Type::Unknown);
        }
        // ERR-9: the call already rejected its unresolved bare success. Do
        // not check that success again against the nullable place.
        if judgement.reports_unresolved
            && matches!(&ty, Type::Result { value, .. } if **value == Type::Unknown)
            && (read.result_fallback).is_some_and(|(_, place)| matches!(place, Type::Nullable(_)))
        {
            return (kind, Type::Unknown);
        }
        (kind, ty)
    }

    /// GEN-7a (D1), GEN-10b: whether a call in a generic graph that keeps
    /// arguments for their place, the `[]` of `f([], 1)`, waits for nothing an
    /// instance gives: its packs, its other arguments and all that `node`, the
    /// call as written, reads are known there. It names no generic parameter
    /// then, is judged where it is written (condition 4), and a `requires` no
    /// instance can meet rejects the declaration.
    fn settles_where_written(
        &self,
        (signature, node): (&Signature, &SourceUse),
        (arguments, contextual): (&[hir::Argument], &[hir::ContextualArgument]),
        (resolved, packs): (&[Argument], &[hir::TypePackArgument]),
        late: bool,
    ) -> bool {
        let enclosing = self.env.generic_locations();
        if contextual.is_empty()
            || enclosing.is_empty()
            || !self.modes.graph()
            || self.modes.defer_parts()
            || !self.env.instance().is_empty()
        {
            return false;
        }
        let known = |ty: &Type| whole(ty) && !mentions(ty, &enclosing);
        // The call's place may yet say what a parameter of the result is.
        let awaits_place = late
            && signature.result.as_ref().is_some_and(|result| {
                signature
                    .generics
                    .iter()
                    .zip(resolved)
                    .any(|(generic, argument)| {
                        matches!(argument, Argument::Type(Type::Unknown))
                            && mentions(result, &[generic.at])
                    })
            });
        let pack_count = signature.generics.iter().filter(|g| is_pack(g)).count();
        !awaits_place
            && pack_count > 0
            && packs.len() == pack_count
            && packs.iter().all(|pack| {
                !pack.infer_from_arguments
                    && pack.forwarded_from.is_none()
                    && pack.types.iter().all(known)
            })
            && !resolved
                .iter()
                .any(|argument| mentions_any(argument, &enclosing))
            // FN-17: a capture has a slot beyond the written arguments.
            && arguments
                .iter()
                .filter(|argument| written_input(signature, argument))
                .enumerate()
                .all(|(position, argument)| {
                    contextual.iter().any(|kept| kept.position == position)
                        || known(&argument.value.ty)
                            && self.category(&argument.value) != ValueCategory::Unsettled
                })
            && self.reads_only_known(node, &enclosing)
    }

    /// GEN-7a.4: whether `node` reads nothing that an instance gives: none of
    /// the `enclosing` generic parameters, no local whose type names one or is
    /// still to settle, and no function the enclosing declaration is given,
    /// whose target and laws are its instance's (FN-17, GEN-18b): no other
    /// local has a function type (FN-17, conditions 4 and 7). A local
    /// that `node` declares is of what `node` itself reads.
    fn reads_only_known(&self, node: &SourceUse, enclosing: &[Location]) -> bool {
        let program = self.env.program;
        let mut known = true;
        node.visit(|part| {
            if let Some(Binding::Local { at, .. }) = program.binding_of(part.owner, part.used)
                && !super::requirements::contains_location(node.at(), *at)
            {
                known &= self.flow.declared().get(at).is_some_and(|&local| {
                    let local = &self.flow.locals()[local];
                    local.category != ValueCategory::Unsettled
                        && whole(&local.ty)
                        && !matches!(local.ty, Type::Function(_))
                        && !mentions(&local.ty, enclosing)
                });
            }
            known
        });
        known
    }

    /// GEN-7a (D1), GEN-10b, EXPR-9: settles the call `kind`, of type `ty`, as
    /// a graph's instance would, where [`Typer::settles_where_written`]. Gives
    /// it with its type, or unread where it rejects (ERR-9). One that cannot
    /// settle here stays as it is, for the instances.
    fn settle_where_written(
        &mut self,
        call: FunctionCall<'_, 'a>,
        late: bool,
        (kind, ty): (ExprKind, Type),
    ) -> (ExprKind, Type) {
        let settles = matches!(&kind, ExprKind::Call {
            callee: Callee::Function { generics, type_packs, contextual, .. },
            arguments,
            ..
        } if self.settles_where_written(
            (call.signature, call.list),
            (arguments, contextual),
            (generics, type_packs),
            late,
        ));
        if !settles {
            return (kind, ty);
        }
        let reported = self.results.diagnostics.len();
        let path = self.flow.settled_path();
        let mut settled = Expr::unsettled(kind.clone(), ty.clone(), call.list.at());
        let changed = self.settle_function_call(&mut settled);
        self.flow.leave_settled(path);
        let rejected = self.results.diagnostics.as_slice()[reported..]
            .iter()
            .any(|report| report.severity == hgl_diagnostics::Severity::Error);
        match kind {
            ExprKind::Call { arguments, .. } if rejected => (unread_call_kind(arguments), ty),
            _ if changed => (settled.kind, settled.ty),
            kind => (kind, ty),
        }
    }

    /// The answers to the callee's `requires` with what the call resolved,
    /// and whether its pack members are judged later (GEN-10, GEN-16). The
    /// condition is checked first, and the parts of a structural `==` that
    /// answers a requirement after it (OPS-2).
    fn function_requirements(
        &mut self,
        call: FunctionCall<'_, 'a>,
        arguments: &[hir::Argument],
        with: ResolvedCall<'_>,
        (judgement, reported): (Judgement, usize),
    ) -> (Vec<hir::Answer>, bool) {
        let program = self.env.program;
        let callee = call.callee;
        let (module, declaration) = callee;
        let ResolvedCall {
            generics: resolved,
            type_packs,
            defaulted,
            map,
            pack_types,
        } = with;
        // UNIT-10, GEN-7: use the same qualified span as the HIR call.
        let at = call.list.at();
        let takes_pack = call.takes_type_pack();
        // GEN-3 and GEN-10: the callee's `requires` holds with what was
        // resolved, including the separate sequence in each type pack.
        // Not where something else was reported of the call (ERR-9).
        let settled = judgement.judged
            && judgement.resolved
            && type_packs.iter().all(|pack| !pack.infer_from_arguments);
        let mut defer_pack_members = false;
        if settled {
            if let Some(missing) =
                pack_types.written_member_fault(program, &program.modules[module], declaration, map)
            {
                self.pack_member_fault(at, &missing);
            } else {
                // GEN-18: the laws of the functions this call gives.
                let laws = self.function_laws(callee, arguments);
                defer_pack_members = !self.with_defaulted(callee, defaulted, |typer| {
                    if takes_pack {
                        typer.pack_requires_met_with_laws(at, callee, resolved, type_packs, &laws)
                    } else {
                        typer.requires_met_with_laws(at, callee, resolved, &laws)
                    }
                });
            }
        }
        // GEN-10, GEN-16: beside a type pack, once its types are settled
        // and nothing was reported of the call (ERR-9).
        let requirements = if !takes_pack {
            self.answers(module, declaration, resolved)
        } else if settled && self.results.diagnostics.len() == reported && !defer_pack_members {
            self.scalar_answers(callee, resolved, type_packs)
        } else {
            Vec::new()
        };
        // OPS-2: a structural `==` that answers a requirement at this
        // call, where its types are known, has an equality for each
        // part (GEN-16). Beside a type pack, where its `requires` was
        // judged with the packs settled and nothing else was reported of
        // the call (GEN-3, ERR-9; [`Typer::check_pack_call_parts`]). Not
        // while an enclosing call's candidates are ranked: the selected
        // reading checks it, a kept lambda's replay included (GEN-5,
        // FN-17).
        // Each reading decides for itself, a deferred one included.
        let given = given_types(arguments);
        self.note_rejected_reading(reported, at, callee, (resolved, type_packs), arguments);
        if self.modes.defer_parts() {
        } else if !takes_pack {
            self.check_call_parts(at, callee, (resolved, &given), &requirements);
        } else if settled && self.results.diagnostics.len() == reported && !defer_pack_members {
            self.check_pack_call_parts(at, callee, (resolved, type_packs), &given);
        }
        (requirements, defer_pack_members)
    }

    /// GEN-7: whether the type `place` that a call is given to may yet say
    /// more: none of it is known, or in a generic graph a part of it is not.
    pub(super) fn place_settles_late(&self, place: &Type) -> bool {
        open(place)
            || self.modes.graph() && !self.env.signature.generics.is_empty() && !whole(place)
    }

    /// GEN-1a, FN-1 and TYPE-12: a type that stands in an ordinary position
    /// of a function is an ordinary value type, which a window and an
    /// `atomic` are not. All of a value function's positions are ordinary,
    /// but a native endpoint's payload, and those of a `const fn` that any
    /// function takes. Temporal signatures also have ordinary positions,
    /// such as const inputs and atomic payloads, and restrict ref marks.
    fn check_generic_positions<'g>(
        &mut self,
        (name, value): (&str, bool),
        at: Location,
        signature: &Signature,
        (arguments, packs): (
            impl Iterator<Item = Option<&'g Argument>> + Clone,
            &[hir::TypePackArgument],
        ),
    ) {
        // Keep the other type slots symbolic so a rejection is attributed
        // to this pack. Its member keys still need their resolved values.
        let constants: Vec<_> = signature
            .generics
            .iter()
            .zip(arguments.clone())
            .filter_map(|(generic, argument)| match argument {
                Some(argument @ Argument::Constant(_)) => Some((generic.at, argument)),
                _ => None,
            })
            .collect();
        let inputs = || signature.parameters.iter().map(|parameter| &parameter.ty);
        for (index, (generic, found)) in signature.generics.iter().zip(arguments).enumerate() {
            let pack = packs.iter().find(|pack| pack.parameter == index);
            let given = match (pack, found) {
                (Some(pack), _) if !pack.types.is_empty() => None,
                (None, Some(given @ Argument::Type(_))) => Some(given),
                _ => continue,
            };
            let pack_types =
                pack.map(|pack| PackTypes::new(&signature.generics, std::slice::from_ref(pack)));
            let program = self.env.program;
            let substitute = |position: &Type| {
                if matches!(position, Type::Endpoint(_)) || !mentions(position, &[generic.at]) {
                    return None;
                }
                Some(if let Some(given) = given {
                    substitute_within(position, &[(generic.at, given)])
                } else if let Some(pack_types) = &pack_types {
                    // A bare variadic parameter spreads just as it does in a tuple.
                    pack_types
                        .project_known(&Type::Tuple(vec![position.clone()]), &constants, &[])
                        .0
                } else {
                    return None;
                })
            };
            let unfit = |position: &Type| {
                substitute(position).is_some_and(|placed| {
                    connection_in_ordinary(program, &placed)
                        || placed.any_part(&|part| matches!(part, Type::Signal), &|_| false)
                })
            };
            let rule = if value {
                inputs()
                    .chain(&signature.result)
                    .any(unfit)
                    .then_some("FN-1")
            } else {
                temporal_ordinary_position_rejection(signature, true, &unfit)
            };
            let rule = match rule {
                Some(rule) => Some(rule),
                None => match hidden_window_rejection(program, signature, value, &substitute) {
                    Ok(rule) => rule,
                    Err(_) => {
                        self.results
                            .diagnostics
                            .emit(crate::key_types::storage_limit(at));
                        return;
                    }
                },
            };
            let Some(rule) = rule else {
                // GEN-1a, FN-16: the mark applies to the whole resolved
                // type. A ref result can be no window, and a ref input
                // can be neither a window nor a signal.
                let invalid_ref = |position: &Type, input| {
                    let forbidden =
                        |ty: &Type| super::instance_types::invalid_ref_target(ty, input);
                    !forbidden(position)
                        && substitute(position).is_some_and(|ty| {
                            if let (Some(_), Type::Tuple(entries)) = (&pack_types, &ty) {
                                entries.iter().any(forbidden)
                            } else {
                                forbidden(&ty)
                            }
                        })
                };
                if !value
                    && (signature
                        .parameters
                        .iter()
                        .any(|parameter| parameter.reference && invalid_ref(&parameter.ty, true))
                        || signature.reference
                            && signature
                                .result
                                .iter()
                                .any(|result| invalid_ref(result, false)))
                {
                    self.results
                        .diagnostics
                        .emit(super::instance_types::ref_position_error(
                            at,
                            format!("this call binds `{}` of `{name}` to a type", generic.name),
                        ));
                }
                continue;
            };
            let problem = match given {
                Some(Argument::Type(ty)) => format!("`{ty}` is not an ordinary value type"),
                _ => "a pack member is not an ordinary value type".to_string(),
            };
            self.results.diagnostics.emit(
                error(
                    Category::Type,
                    codes::TYPE_NOT_ORDINARY,
                    at,
                    format!(
                        "{problem}, and the `{}` of the {}`{name}` stands for it here",
                        generic.name,
                        if value {
                            "value function "
                        } else {
                            "temporal declaration "
                        },
                    ),
                    rule,
                )
                .with_note(
                    "this occurrence of the generic parameter requires an ordinary value type",
                ),
            );
        }
    }

    /// Each argument given to a parameter: the parameter, its pattern, the
    /// type the argument infers from, and where the argument stands.
    fn pattern_inputs<'t>(
        &self,
        (listed, arguments): (bool, &[hir::Argument]),
        pattern: impl Fn(usize) -> &'t Type,
    ) -> Vec<(usize, &'t Type, Type, Location)> {
        arguments
            .iter()
            .filter_map(|argument| {
                let slot = argument.parameter?;
                let actual = self.inferred_from(listed, &argument.value, Takes::Parameters);
                Some((slot, pattern(slot), actual, argument.value.at))
            })
            .collect()
    }

    /// GEN-2b: [`Typer::check_inferred_values`] of a call that has settled
    /// as `resolved`, where nothing is reported of it since `before`.
    fn check_settled_values(
        &mut self,
        before: usize,
        at: Location,
        signature: &Signature,
        (listed, arguments): (bool, &[hir::Argument]),
        resolved: &[Argument],
    ) {
        if self.results.diagnostics.len() != before {
            return;
        }
        let inputs =
            self.pattern_inputs((listed, arguments), |slot| &signature.parameters[slot].ty);
        let found: Vec<_> = resolved.iter().cloned().map(Some).collect();
        self.check_inferred_values(at, &signature.generics, None, &inputs, &found);
    }

    /// GEN-2 and GEN-12: settled argument types can complete a named
    /// call that the source pass could not infer. Keep arguments already
    /// decided by the source and apply the usual checks when all are known.
    /// A construction settles the fields it kept, and a dictionary its values.
    pub(super) fn settle_function_call(&mut self, call: &mut Expr) -> bool {
        if let (ExprKind::Pairs(entries), Type::Dict { value, .. }) = (&mut call.kind, &call.ty) {
            return self.replay_entries(entries, value);
        }
        if matches!(call.kind, ExprKind::Construct { .. }) {
            return self.settle_fields(call);
        }
        let ExprKind::Call {
            callee:
                Callee::Function {
                    module,
                    declaration,
                    generics,
                    type_packs,
                    defaulted,
                    requirements,
                    defer_pack_members,
                    contextual,
                    ..
                },
            arguments,
            ..
        } = &mut call.kind
        else {
            return false;
        };
        let owner = &self.env.program.modules[*module];
        let Detail::Callable(signature) = &owner.details[*declaration] else {
            return false;
        };
        if signature.generics.len() != generics.len() {
            return false;
        }
        // FN-17: a capture can follow any callback. Restore written
        // positions before replay. Recording rebuilds the captures.
        arguments.retain(|argument| written_input(signature, argument));
        let listed = owner.declarations[*declaration].kind.role() == Some(Role::Value);
        let place = |slot: usize| Some(&signature.parameters.get(slot)?.ty);
        let place = (place, signature.generics.as_slice());
        if !self.settle_offers(contextual, arguments, place, (listed, Takes::Parameters)) {
            return false;
        }
        let mut found = Vec::new();
        // GEN-10: each pack has one entry, including an empty pack.
        // A missing entry can still be supplied by a late tuple.
        let pack_count = signature
            .generics
            .iter()
            .filter(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
            .count();
        let tuple_fed: Vec<_> = signature
            .generics
            .iter()
            .enumerate()
            .map(|(index, generic)| {
                matches!(generic.kind, GenericKind::Pack { .. })
                    && tuple_supplies(self.env.program, signature, arguments, contextual, index)
            })
            .collect();
        // EXPR-9, GEN-10b: even already typed values can supply the
        // pack after a contextual argument had to wait for its type.
        let pending = pack_count > 0
            && (!contextual.is_empty()
                || type_packs.len() < pack_count
                || type_packs.iter().any(|pack| pack.infer_from_arguments)
                // GEN-13: an ordinary input can release an equality
                // or default even when every pack is already known.
                || signature.generics.iter().zip(generics.iter()).any(|(parameter, argument)| {
                    matches!(parameter.kind, GenericKind::Value(_))
                        && matches!(argument, Argument::Type(Type::Unknown))
                }));
        for (index, (parameter, argument)) in
            signature.generics.iter().zip(generics.iter()).enumerate()
        {
            if matches!(parameter.kind, GenericKind::Pack { .. }) {
                // GEN-10: an absent capture has no known width. An
                // existing pack's types are separate from its placeholder.
                if type_packs.iter().any(|pack| pack.parameter == index) {
                    found.push(Some(argument.clone()));
                } else if tuple_fed[index] {
                    found.push(None);
                } else {
                    return false;
                }
            } else if matches!(argument, Argument::Type(Type::Unknown)) {
                // GEN-10b, GEN-13: an equality can bind a value after a
                // pack or an ordinary input gives its source a type.
                if parameter.kind != GenericKind::Type && !pending {
                    return false;
                }
                found.push(None);
            } else {
                found.push(Some(argument.clone()));
            }
        }
        let undecided = undecided_parameters(signature, &found, type_packs);
        let Some(supplied) = supplied_inputs(signature, arguments, contextual) else {
            return false;
        };
        let declared = &owner.declarations[*declaration];
        // GEN-13: recover values that depend on an undecided type or pack.
        let dependent: Vec<_> = (0..signature.generics.len())
            .filter(|&index| {
                found[index].is_some()
                    && callable_value_patterns(self.env.program, signature, index)
                        .iter()
                        .any(|ty| mentions(ty, &undecided))
            })
            .collect();
        let values = if dependent.is_empty() {
            None
        } else {
            let Some(values) =
                self.dependent_values(call.at, (*module, *declaration), signature, &dependent)
            else {
                return false;
            };
            // GEN-2d, GEN-3c.3: recover every omission afresh.
            // An equality may have copied a provisional literal even
            // when its destination has no default.
            for index in dependent {
                if !values.supplied.iter().any(|(slot, _)| *slot == index) {
                    found[index] = None;
                }
            }
            Some(values)
        };
        let mut packs = type_packs.clone();
        let Some(unsupplied) = self.settle_inputs(
            signature,
            &supplied,
            listed,
            &mut found,
            &mut packs,
            (arguments, contextual, &tuple_fed),
        ) else {
            return false;
        };
        if !unsupplied.is_empty() {
            for &index in &unsupplied {
                found[index] = None;
            }
            self.report_open_packs(
                call.at,
                (*module, *declaration),
                signature,
                (arguments, contextual),
                (&found, &packs),
            );
            call.kind = ExprKind::Unread;
            return true;
        }
        self.infer_settled_callbacks(signature, &supplied, &mut found, &packs);
        if pending || values.is_some() {
            let before = self.results.diagnostics.len();
            // GEN-10: only new captures, and those whose width was
            // provisional, still need their bounds checked.
            for (position, pack) in packs.iter_mut().enumerate() {
                if (position >= type_packs.len()
                    || type_packs[position].infer_from_arguments && tuple_fed[pack.parameter])
                    && !self.check_new_tuple_pack(call.at, signature, arguments, pack)
                {
                    call.kind = ExprKind::Unread;
                    return true;
                }
            }
            packs.sort_by_key(|pack| pack.parameter);
            // GEN-2d: a default left open before may be bound now.
            defaulted.retain(|&index| found[index].is_some());
            let taken = self.complete_function_bindings(
                call.at,
                (*module, *declaration),
                signature,
                (arguments, &packs),
                &mut found,
                values,
            );
            defaulted.extend(taken);
            if self.results.diagnostics.len() != before {
                call.kind = ExprKind::Unread;
                return true;
            }
        }
        if found.iter().any(Option::is_none) {
            if pending {
                self.report_open_packs(
                    call.at,
                    (*module, *declaration),
                    signature,
                    (arguments, contextual),
                    (&found, &packs),
                );
                call.kind = ExprKind::Unread;
                return true;
            }
            return false;
        }
        let Some(sources) = contextual
            .iter()
            .map(|argument| Some((argument, self.contextual_source(argument.at)?)))
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        let Some(resolved) = found.into_iter().collect::<Option<Vec<_>>>() else {
            return false;
        };

        let own: Vec<_> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .collect();
        let map: Vec<_> = own.iter().copied().zip(&resolved).collect();
        let before = self.results.diagnostics.len();
        self.check_generic_positions(
            (&declared.name, listed),
            call.at,
            signature,
            (resolved.iter().map(Some), &packs),
        );
        if self.results.diagnostics.len() != before {
            call.kind = ExprKind::Unread;
            call.ty = Type::Unknown;
            return true;
        }
        if !sources.is_empty() {
            self.index_instance_locals();
        }
        let pack_types = PackTypes::new(&signature.generics, &packs);
        let pattern = |slot: usize| Some(&signature.parameters.get(slot)?.ty);
        let undecided = (undecided.as_slice(), signature.generics.as_slice());
        let deciding = deciding_arguments(pattern, undecided, (arguments, contextual));
        let mut sources = sources.into_iter().peekable();
        let mut positions = vec![0; signature.parameters.len()];
        for (position, argument) in arguments.iter_mut().enumerate() {
            let slot = argument.parameter.expect("the call binds each argument");
            let parameter = &signature.parameters[slot];
            // EXPR-2, FN-8: consume each contextual source in written
            // order, including entries of a heterogeneous value pack.
            let source = sources.next_if(|(source, _)| source.position == position);
            let ty = if let Some(index) = type_pack(parameter, &signature.generics) {
                let at = positions[slot];
                positions[slot] += 1;
                // GEN-2, GEN-10: fit a shared value against the tuple's
                // settled element, just as for an ordinary parameter.
                if source.is_none() && !(pending && tuple_fed[index]) {
                    continue;
                }
                let Some(ty) = packs
                    .iter()
                    .find(|pack| pack.parameter == index)
                    .and_then(|pack| pack.types.get(at))
                else {
                    continue;
                };
                ty.clone()
            } else {
                placed(
                    pack_types
                        .project(&parameter.ty, &map)
                        .unwrap_or(Type::Unknown),
                    &own,
                )
            };
            // TYPE-10, GEN-2b: a written or expected unsized list,
            // including a written pack entry, accepts the actual size.
            let any_size = takes_any_size(&parameter.ty)
                || takes_any_size(&ty) && !mentions(&parameter.ty, undecided.0);
            if let Some((source, node)) = source {
                if !self.may_reread() {
                    continue;
                }
                // EXPR-9, ERR-2 and FN-17: use the normal argument reader
                // with its completed place, in written order (EXPR-2).
                let slot = Slot {
                    name: &parameter.name,
                    configuration: parameter.configuration,
                    constant: parameter.constant,
                    ty,
                    required: false,
                    pack: parameter.pack,
                    pack_bounds: parameter.pack_bounds,
                    written_out: None,
                    type_pack: None,
                    listed,
                    omits_null: false,
                    any_size,
                };
                let given = (signature.generics.as_slice(), deciding[position].as_slice());
                let pattern = bind_settled_packs(&parameter.ty, given, &packs);
                let place = (&pattern, &slot);
                let own = (source, &node);
                if type_pack(parameter, &signature.generics).is_some() {
                    self.replay_argument(argument, own, &slot, Takes::Parameters);
                } else if self.report_own_fields(own, &pattern, given) {
                    argument.value.kind = ExprKind::Unread;
                    argument.value.ty = slot.ty;
                } else if !self.report_own_constructor(
                    argument,
                    own,
                    place,
                    given,
                    Takes::Parameters,
                ) {
                    self.replay_argument(argument, own, &slot, Takes::Parameters);
                }
                continue;
            }
            // FN-17, GEN-7: the source held this function to what it knew
            // of the template. The types settled here can still differ.
            if let (Type::Function(template), Type::Function(actual)) = (&ty, &argument.value.ty)
                && mentions(&parameter.ty, undecided.0)
                && !self.fits_template(template, actual)
            {
                self.template_mismatch(argument.value.at, template, actual);
                argument.value.kind = ExprKind::Unread;
                argument.value.ty = ty;
                continue;
            }
            if !matches!(ty, Type::Function(_))
                && !(any_size && self.fixed_list_input(&ty, listed, &argument.value))
                && !self.lifted_window(&ty, listed, &argument.value, Takes::Parameters)
                && !self.lifted_atomic(&ty, listed, &argument.value, Takes::Parameters)
                && argument.value.ty != ty
            {
                let place = format!("the parameter `{}`", parameter.name);
                argument.value = if packs.is_empty() {
                    self.fit_input(argument.value.clone(), &ty, &place)
                } else {
                    self.fit_parts(argument.value.clone(), &ty, &place)
                };
            }
        }
        self.check_settled_values(before, call.at, signature, (listed, arguments), &resolved);
        let callee = (*module, *declaration);
        self.instance_parts(
            (call.at, &declared.name),
            callee,
            (&own, &resolved, &packs),
            arguments,
        );
        self.call_timeout((call.at, callee), arguments, &resolved);
        // GEN-10: the same quantified check applies when a graph
        // completes the pack types that source typing could not see.
        if self.results.diagnostics.len() == before {
            self.settled_requirements(
                call.at,
                callee,
                (&resolved, &packs),
                (arguments, defaulted),
                (requirements, defer_pack_members),
            );
        }
        call.ty = bind_result(signature.result.as_ref(), &map).map_or(Type::Unknown, |result| {
            placed(
                self.env.program.resolve_instance_type(
                    pack_types.project(result, &map).unwrap_or(Type::Unknown),
                ),
                &own,
            )
        });
        *generics = resolved;
        *type_packs = packs;
        contextual.clear();
        self.finished_call(
            &mut call.kind,
            false,
            super::arguments::CheckedArguments::Settled,
        );
        true
    }

    /// GEN-2, FN-17: in parameter order, let each callback decide its
    /// result after the ordinary inputs and before applying defaults.
    fn infer_settled_callbacks(
        &mut self,
        signature: &Signature,
        supplied: &[Supplied<'_>],
        found: &mut [Option<Argument>],
        packs: &[hir::TypePackArgument],
    ) {
        if found.iter().all(Option::is_some) {
            return;
        }
        let pack_types = PackTypes::new(&signature.generics, packs);
        // FN-17d, GEN-12: a later result can supply an earlier input.
        // Each further pass must have fewer undecided parameters.
        let missing = |values: &[Option<Argument>]| values.iter().filter(|v| v.is_none()).count();
        let mut open = missing(found);
        while open > 0 {
            for &(slot, _, replay) in supplied {
                let Some(source) = replay else {
                    continue;
                };
                let pattern = &signature.parameters[slot].ty;
                if !matches!(pattern, Type::Function(_)) {
                    continue;
                }
                if signature
                    .generics
                    .iter()
                    .zip(&*found)
                    .any(|(generic, value)| value.is_none() && mentions(pattern, &[generic.at]))
                    && let Some(node) = self.contextual_source(source.at)
                    && self.may_reread()
                {
                    self.index_instance_locals();
                    let previous = self.replay_facts(source);
                    // GEN-10: the scalar table holds only a placeholder
                    // for each pack. Expand settled sequences before the
                    // callback trial, keeping its result pattern for inference.
                    let projected = (!packs.is_empty()).then(|| {
                        let map = known_arguments(&signature.generics, found, None);
                        pack_types.project_known(pattern, &map, &[]).0
                    });
                    self.infer_function_argument(
                        &node,
                        projected.as_ref().unwrap_or(pattern),
                        &signature.generics,
                        found,
                        false,
                        &[],
                    );
                    self.flow.replace_facts(previous);
                }
            }
            let remaining = missing(found);
            if remaining >= open {
                break;
            }
            open = remaining;
        }
    }

    /// GEN-3, GEN-16, GEN-18: judge a graph call with all input types
    /// and callback laws known, and keep the answers for this instance.
    pub(super) fn settled_requirements(
        &mut self,
        at: Location,
        callee: (usize, usize),
        (resolved, packs): (&[Argument], &[hir::TypePackArgument]),
        (arguments, defaulted): (&[hir::Argument], &[usize]),
        (requirements, deferred): (&mut Vec<hir::Answer>, &mut bool),
    ) {
        // GEN-17b.5: a member written in the signature must exist
        // before checking requirements, even if only an ordinary input
        // waited for the instance and the call wrote the entire pack.
        if !packs.is_empty() {
            let owner = &self.env.program.modules[callee.0];
            let Detail::Callable(signature) = &owner.details[callee.1] else {
                return;
            };
            let map: Vec<_> = signature
                .generics
                .iter()
                .map(|g| g.at)
                .zip(resolved)
                .collect();
            let types = PackTypes::new(&signature.generics, packs);
            if let Some(missing) =
                types.written_member_fault(self.env.program, owner, callee.1, &map)
            {
                self.pack_member_fault(at, &missing);
                return;
            }
        }
        let before = self.results.diagnostics.len();
        let laws = self.function_laws(callee, arguments);
        *deferred = !self.with_defaulted(callee, defaulted, |typer| {
            if packs.is_empty() {
                typer.requires_met_with_laws(at, callee, resolved, &laws)
            } else {
                typer.pack_requires_met_with_laws(at, callee, resolved, packs, &laws)
            }
        });
        if self.results.diagnostics.len() != before || *deferred {
            return;
        }
        // OPS-2, GEN-10: check structural equality part by part,
        // including the requirements on the members of a type pack.
        if packs.is_empty() {
            *requirements = self.answers(callee.0, callee.1, resolved);
            self.check_call_parts(
                at,
                callee,
                (resolved, &given_types(arguments)),
                requirements,
            );
        } else {
            *requirements = self.scalar_answers(callee, resolved, packs);
            self.check_pack_call_parts(at, callee, (resolved, packs), &given_types(arguments));
        }
    }

    /// GEN-2b, TYPE-5: reads each field kept with a construction again, in
    /// written order (EXPR-2), once the type pack they share is settled. The
    /// other fields are fitted where the graph's destinations are.
    fn settle_fields(&mut self, value: &mut Expr) -> bool {
        let Expr {
            kind:
                ExprKind::Construct {
                    module,
                    declaration,
                    arguments,
                    pending,
                    ..
                },
            ty,
            at,
            ..
        } = value
        else {
            return false;
        };
        let Detail::Struct(structure) = &self.env.program.modules[*module].details[*declaration]
        else {
            return false;
        };
        if !whole(ty) {
            let fields = (arguments.as_mut_slice(), pending.contextual.as_mut_slice());
            let Some(settled) = self.settled_construction(ty, fields, structure) else {
                return false;
            };
            let fields = (arguments.as_slice(), pending.contextual.as_slice());
            if whole(&settled) && self.report_own_constructors((&settled, structure), fields) {
                value.kind = ExprKind::Unread;
                return true;
            }
            return settle_type(value, settled);
        }
        let (
            Some(types),
            Type::Named {
                arguments: applied, ..
            },
        ) = (self.env.program.field_types(ty), &*ty)
        else {
            return false;
        };
        if arguments
            .iter()
            .any(|argument| waiting_for_part(self, &argument.value))
            || !self.may_reread()
        {
            return false;
        }
        let Some(sources) = pending
            .contextual
            .iter()
            .map(|source| Some((source, self.contextual_source(source.at)?)))
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        if std::mem::take(&mut pending.width) {
            self.check_settled_pack(*at, structure, applied);
        }
        self.index_instance_locals();
        // GEN-2, TYPE-5: a field that decides a parameter keeps the type its
        // own constructor gives it, as an argument does.
        let place = |slot: usize| Some(&structure.members.get(slot)?.ty);
        let generics = structure.generics.as_slice();
        let undecided: Vec<_> = generics.iter().map(|generic| generic.at).collect();
        let fields = (arguments.as_slice(), pending.contextual.as_slice());
        let deciding = deciding_arguments(place, (&undecided, generics), fields);
        for (source, node) in sources {
            let argument = &mut arguments[source.position];
            let Some(index) = argument.parameter else {
                continue;
            };
            let slot = Slot {
                name: &structure.members[index].name,
                configuration: false,
                constant: false,
                ty: types[index].clone(),
                required: false,
                pack: None,
                pack_bounds: (0, None),
                written_out: None,
                type_pack: None,
                listed: false,
                omits_null: false,
                any_size: false,
            };
            let own = (source, &node);
            let place = (&structure.members[index].ty, &slot);
            let given = (generics, deciding[source.position].as_slice());
            if !self.report_own_constructor(argument, own, place, given, Takes::Fields) {
                self.replay_argument(argument, own, &slot, Takes::Fields);
            }
        }
        pending.contextual.clear();
        true
    }

    /// GEN-3, ERR-9, CTRL-12: records this reading of the call of
    /// `callee` at `at`, given `generics` and `type_packs`, as rejected
    /// where it reported an error since `from`, its arguments not fitting
    /// the callee as one: not an error inside an argument, which is of the
    /// call that argument holds, and leaves this one as it was written
    /// (`same(p.a, pass_pair(item))`, CTRL-12). A part check, and the
    /// replay of a kept one, find each reading of a site rejected or not
    /// by what it gives the callee ([`rejected_reading`]).
    ///
    /// [`rejected_reading`]: super::requirements::rejected_reading
    fn note_rejected_reading(
        &self,
        from: usize,
        at: Location,
        callee: (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        arguments: &[hir::Argument],
    ) {
        let inside = |report: &hgl_diagnostics::Diagnostic| {
            let site = report.primary;
            // The argument's value not fitting its parameter is this
            // call's own report, at the argument's span (EXPR-5): the
            // call that argument holds, rejected, keeps its result, and
            // that result may not fit (`same(item, pass_i(item))`).
            let fit = super::fit::misfit(report);
            arguments.iter().any(|argument| {
                let given = argument.value.at;
                if site.file != given.file
                    || site.span.start < given.span.start
                    || given.span.end < site.span.end
                {
                    return false;
                }
                if fit {
                    // CTRL-10: the block can recover the expected type
                    // even when the value supplying it failed to fit.
                    !argument_result_at(&argument.value, site)
                } else {
                    site != given
                        || super::requirements::rejected_call(self.env.program, &argument.value)
                }
            })
        };
        if self.results.diagnostics.as_slice()[from..]
            .iter()
            .any(|report| report.severity == hgl_diagnostics::Severity::Error && !inside(report))
        {
            self.record_rejected_reading(
                at,
                callee,
                (generics, type_packs),
                &given_types(arguments),
            );
        }
    }

    /// EXPR-9: the expression kept for an argument that waits for its place.
    pub(super) fn contextual_source(&self, at: Location) -> Option<SourceUse> {
        self.retained_operand(Read::Contextual, at)
            .map(super::Written::retain)
    }

    /// ERR-2, FN-17: puts back what was known present, valid or decided
    /// where the retained argument was written, and gives what is known
    /// here, for the caller to restore once the argument is read.
    fn replay_facts(&mut self, source: &hir::ContextualArgument) -> Vec<Fact> {
        self.known_facts(&source.facts)
    }

    /// [`Typer::replay_facts`] of the `known` facts alone.
    fn known_facts(&mut self, known: &[hir::ArgumentFact]) -> Vec<Fact> {
        let local = |at: &Location| self.flow.declared().get(at).copied();
        let facts = known.iter().filter_map(|fact| match fact {
            hir::ArgumentFact::Struct(at, ty) => local(at).map(|id| Fact::Struct(id, ty.clone())),
            hir::ArgumentFact::Present(at) => local(at).map(Fact::Present),
            hir::ArgumentFact::Valid(at) => local(at).map(Fact::Valid),
            hir::ArgumentFact::Success(at) => local(at).map(Fact::Success),
            hir::ArgumentFact::Failure(at) => local(at).map(Fact::Failure),
        });
        let facts = facts.collect();
        self.flow.replace_facts(facts)
    }

    /// GEN-2b, EXPR-5, EXPR-9: reads each kept value among the `entries` of a
    /// dictionary again in `place`, the type that its column has settled as,
    /// also where the type it has alone fits: the place decides the generic
    /// arguments of its calls. True where one now has another type.
    fn replay_entries(&mut self, entries: &mut [(Expr, Expr)], place: &Type) -> bool {
        let Some(kept) = self.sources.entries.clone() else {
            return false;
        };
        let owner = self.env.read_root().owner;
        let mut changed = false;
        for (_, value) in entries {
            if !whole(&value.ty) || value.ty == *place {
                continue;
            }
            let Some(facts) = kept.get(&(owner, value.at)) else {
                continue;
            };
            let Some(node) = self.contextual_source(value.at) else {
                continue;
            };
            if !self.may_reread() {
                return changed;
            }
            self.index_instance_locals();
            let mark = self.mark();
            let read = self.replay_in_place(facts, place, |typer| {
                let read = typer.read_source(&node, Some(place));
                typer.fit_parts(read, place, "a dictionary's value")
            });
            // One whose type does not turn on the place, as what `id<i64>(1)`
            // gives, stays as it is: each pass would read it again.
            if read.ty == value.ty || !whole(&read.ty) {
                self.take_back(mark, false);
            } else {
                *value = read;
                changed = true;
            }
        }
        changed
    }

    /// GEN-2, GEN-7, EXPR-9: reads each retained argument whose graph values
    /// have settled with nothing expected of it, for what it says of the
    /// parameters, as where no graph has to settle first. The reading is taken
    /// back. False while one still waits.
    fn settle_offers<'t>(
        &mut self,
        contextual: &mut [hir::ContextualArgument],
        arguments: &mut [hir::Argument],
        (place, generics): (impl Fn(usize) -> Option<&'t Type>, &[GenericParameter]),
        (listed, takes): (bool, Takes),
    ) -> bool {
        let mut settled = true;
        for source in contextual {
            if source.offers.is_some() {
                continue;
            }
            let argument = &mut arguments[source.position];
            if waiting_for_part(self, &argument.value) {
                settled = false;
                continue;
            }
            let Some(node) = self.contextual_source(source.at) else {
                return false;
            };
            // The settled place judges its branches, and nothing before it.
            argument.value.walk_mut(&mut |part| {
                if let ExprKind::If { inference, .. } = &mut part.kind {
                    *inference = hir::IfInference::None;
                }
            });
            let pattern = argument
                .parameter
                .and_then(&place)
                .filter(|pattern| !matches!(pattern, Type::Function(_)))
                .filter(|_| !super::operands::takes_its_type(&node));
            source.offers = Some(
                if let Some(pattern) = pattern
                    && self.may_reread()
                {
                    self.index_instance_locals();
                    let previous = self.replay_facts(source);
                    let mut offer = |expected: Option<&Type>| {
                        let mark = self.mark();
                        let before = self.results.diagnostics.len();
                        let value = self.read_offer(&node, (pattern, generics), expected);
                        let offered = self.inferred_from(listed, &value, takes);
                        let judged = self.reports_two_types(before);
                        self.take_back(mark, false);
                        (offered, judged)
                    };
                    // EXPR-9: where the entries of a list fit the first one,
                    // its type is that of the list, if nothing else gives one.
                    let offered = match offer(Some(&Type::Unknown)).0 {
                        open if !whole(&open) => match offer(None) {
                            (alone, false) if whole(&alone) => {
                                source.last = true;
                                alone
                            }
                            _ => open,
                        },
                        offered => offered,
                    };
                    self.flow.replace_facts(previous);
                    offered
                } else {
                    Type::Unknown
                },
            );
        }
        settled
    }

    /// TYPE-5, GEN-2: the type of the construction `ty` once each retained
    /// field says what it offers. `None` while one waits.
    fn settled_construction(
        &mut self,
        ty: &Type,
        (fields, contextual): (&mut [hir::Argument], &mut [hir::ContextualArgument]),
        structure: &crate::types::StructType,
    ) -> Option<Type> {
        let place = |slot: usize| Some(&structure.members.get(slot)?.ty);
        let place = (place, structure.generics.as_slice());
        self.settle_offers(contextual, fields, place, (false, Takes::Fields))
            .then(|| self.infer_settled_fields(ty.clone(), (fields, contextual)))?
    }

    /// GEN-2b, TYPE-5: a struct built where `pattern` names a pack that the
    /// argument is `deciding` takes its type from its own fields. True where
    /// one of them has none, which it reports.
    fn report_own_fields(
        &mut self,
        (source, node): (&hir::ContextualArgument, &SourceUse),
        pattern: &Type,
        (generics, deciding): (&[GenericParameter], &[Location]),
    ) -> bool {
        let Some(offer) = &source.offers else {
            return false;
        };
        let open: Vec<_> = generics
            .iter()
            .filter(|generic| is_pack(generic) && deciding.contains(&generic.at))
            .map(|generic| generic.at)
            .collect();
        let before = self.results.diagnostics.len();
        let previous = self.replay_facts(source);
        if !whole(offer) || !open.is_empty() {
            self.report_missing_context(node, pattern, (generics, &open), (before, false));
        }
        self.flow.replace_facts(previous);
        self.results.diagnostics.len() != before
    }

    /// GEN-2b, TYPE-5: the same for each field kept with a construction of
    /// `structure`, before the construction takes its type from them.
    fn report_own_constructors(
        &mut self,
        (ty, structure): (&Type, &crate::types::StructType),
        (fields, contextual): (&[hir::Argument], &[hir::ContextualArgument]),
    ) -> bool {
        let place = |slot: usize| Some(&structure.members.get(slot)?.ty);
        // GEN-10d: a pack that another field decides splits a tuple that spreads
        // two, and places the entries beside the one this field decides.
        let packs = structure.generics.iter().filter(|generic| is_pack(generic));
        let found = (packs.count() > 1)
            .then(|| self.fields_offer(ty, (fields, contextual)))
            .flatten()
            .unwrap_or_default();
        let generics = structure.generics.iter().map(|generic| generic.at);
        let undecided = (&generics.collect::<Vec<_>>()[..], &structure.generics[..]);
        let deciding = deciding_arguments(place, undecided, (fields, contextual));
        self.index_instance_locals();
        let before = self.results.diagnostics.len();
        for source in contextual {
            let deciding = deciding[source.position].as_slice();
            if let Some(pattern) = fields[source.position].parameter.and_then(place)
                && let Some(node) = self.contextual_source(source.at)
            {
                let settled = |index: usize| match found.get(index)? {
                    Some(Argument::Type(Type::Tuple(types)))
                        if !deciding.contains(&structure.generics[index].at) =>
                    {
                        Some(types.clone())
                    }
                    _ => None,
                };
                let pattern = bind_packs(pattern, &structure.generics, &settled);
                self.report_own_fields((source, &node), &pattern, (&structure.generics, deciding));
            }
        }
        self.results.diagnostics.len() != before
    }

    /// GEN-2, TYPE-5: a struct so built can have another type than `slot` has
    /// there, which is reported. One that decides nothing, or takes a type from
    /// its place, is read in that place instead (GEN-2e). True where it is not
    /// to be read again, also as it keeps its own type (GEN-1c).
    fn report_own_constructor(
        &mut self,
        argument: &mut hir::Argument,
        (source, node): (&hir::ContextualArgument, &SourceUse),
        (pattern, slot): (&Type, &Slot),
        given: (&[GenericParameter], &[Location]),
        takes: Takes,
    ) -> bool {
        let Some(offer) = source.offers.as_ref().filter(|offer| whole(offer)) else {
            return false;
        };
        let keeps = !source.ordered
            && argument.value.ty == *offer
            && self.keeps_own_struct((pattern, given.0), (&slot.ty, offer));
        // EXPR-8, EXPR-9: an aggregate is read again as the type of its place,
        // and so is every constructor among its entries.
        if super::candidates::typed_by_place(node)
            || !keeps && !self.builds_another(pattern, (&slot.ty, offer), given)
            || has_ordered_block(node)
            || super::inference::contains_contextual_leaf(self.env.program, node)
        {
            return false;
        }
        let of = match takes {
            Takes::Parameters => "parameter",
            Takes::Fields => "field",
        };
        let place = format!("the {of} `{}`", slot.name);
        argument.value.ty.clone_from(offer);
        let fitted = self.fit_input(argument.value.clone(), &slot.ty, &place);
        if keeps {
            argument.value = fitted;
            return true;
        }
        argument.value.kind = ExprKind::Unread;
        argument.value.ty.clone_from(&slot.ty);
        true
    }

    /// EXPR-5, EXPR-9: reads a retained argument again in its settled `slot`.
    fn replay_argument(
        &mut self,
        argument: &mut hir::Argument,
        (source, node): (&hir::ContextualArgument, &SourceUse),
        slot: &Slot,
        takes: Takes,
    ) {
        let parameter = argument.parameter;
        argument.value = self.replay_in_place(&source.facts, &slot.ty, |typer| {
            (typer.argument(parameter, node, Some((slot, false)), takes)).value
        });
    }

    /// ERR-2, ERR-9, FN-17: what `read` gives with the `facts` known where the
    /// source was written. One that reports is not judged again with the
    /// graph's destinations: it is unread, and of the type of its `place`.
    fn replay_in_place(
        &mut self,
        facts: &[hir::ArgumentFact],
        place: &Type,
        read: impl FnOnce(&mut Self) -> Expr,
    ) -> Expr {
        let before = self.results.diagnostics.len();
        let previous = self.known_facts(facts);
        let mut value = read(self);
        self.flow.replace_facts(previous);
        if self.results.diagnostics.as_slice()[before..]
            .iter()
            .any(|report| report.severity == hgl_diagnostics::Severity::Error)
        {
            value.kind = ExprKind::Unread;
            value.ty.clone_from(place);
        }
        value
    }

    /// GEN-2b (item 4), GEN-8, ERR-9: every input has settled and the
    /// packs without an entry in `found` still lack a type. Each
    /// retained argument that names one is read where the known parameters
    /// place it, so that its `null`, empty sequence or `.member` reports the
    /// context it lacks (TYPE-14, EXPR-9, TYPE-7), as it does where no graph
    /// has to settle first. A callback can fail selection even when no
    /// pack is open (FN-17d). Otherwise report what is unresolved.
    fn report_open_packs(
        &mut self,
        at: Location,
        callee: (usize, usize),
        signature: &Signature,
        (arguments, contextual): (&[hir::Argument], &[hir::ContextualArgument]),
        (found, packs): (&[Option<Argument>], &[hir::TypePackArgument]),
    ) {
        let before = self.results.diagnostics.len();
        let generics = &signature.generics;
        let open: Vec<_> = generics
            .iter()
            .zip(found)
            .filter(|(generic, argument)| is_pack(generic) && argument.is_none())
            .map(|(generic, _)| generic.at)
            .collect();
        let known = known_arguments(generics, found, None);
        let pack_types = PackTypes::new(generics, packs);
        self.index_instance_locals();
        // FN-17: these positions count only the written arguments.
        for source in contextual {
            let Some(parameter) = arguments
                .get(source.position)
                .and_then(|argument| signature.parameters.get(argument.parameter?))
            else {
                continue;
            };
            let callback = matches!(parameter.ty, Type::Function(_));
            if !callback && !mentions(&parameter.ty, &open) {
                continue;
            }
            let Some(node) = self.contextual_source(source.at) else {
                continue;
            };
            // GEN-10: a pack that the call decided has its width.
            let bound = |index: usize| {
                let pack = packs.iter().find(|pack| pack.parameter == index)?;
                (found[index].is_some() && pack.forwarded_from.is_none())
                    .then(|| pack.types.clone())
            };
            let place = if callback {
                // FN-17d: settled inputs can select the callback while
                // the result it would supply is still unknown.
                let unknown = Argument::Type(Type::Unknown);
                let map = known_arguments(generics, found, Some(&unknown));
                pack_types.project_known(&parameter.ty, &map, &open).0
            } else if type_pack(parameter, generics).is_some() {
                Type::Unknown
            } else {
                let pattern = bind_packs(&parameter.ty, generics, &bound);
                pack_types.project_known(&pattern, &known, &[]).0
            };
            let from = self.results.diagnostics.len();
            let previous = self.replay_facts(source);
            if callback {
                self.report_unsettled_argument(&node, &place, from);
            } else {
                self.report_missing_context(&node, &place, (generics, &open), (from, false));
            }
            self.flow.replace_facts(previous);
        }
        if self.results.diagnostics.len() == before {
            let known: Vec<_> = packs
                .iter()
                .filter(|pack| found[pack.parameter].is_some())
                .cloned()
                .collect();
            self.report_unresolved_after_pack(at, callee, signature, found, &known);
        }
    }

    /// GEN-8, EXPR-9: use the places recovered from the other arguments.
    /// FN-17d: the inputs can select a callback before its result is known.
    /// Keep only the reports of this reading (ERR-9).
    fn report_unsettled_argument(&mut self, node: &SourceUse, place: &Type, from: usize) {
        self.report_alone(
            node,
            from,
            |typer| {
                if let Type::Function(template) = place {
                    if template
                        .ordinary_parameters()
                        .all(|input| whole(input.ty()))
                    {
                        typer.function_argument(node, template);
                    }
                } else {
                    typer.read_source(node, whole(place).then_some(place));
                }
            },
            |_| true,
        );
    }

    /// GEN-8, ERR-9: once the graph settles, report an argument's own
    /// fault first (TYPE-14, EXPR-9). Otherwise name the parameters the
    /// call still leaves open.
    pub(super) fn report_unsettled_call(&mut self, call: &Expr, reported: usize) {
        let ExprKind::Call {
            callee:
                Callee::Function {
                    module,
                    declaration,
                    generics,
                    type_packs,
                    contextual,
                    ..
                },
            arguments,
            ..
        } = &call.kind
        else {
            return;
        };
        let Detail::Callable(signature) = &self.env.program.modules[*module].details[*declaration]
        else {
            return;
        };
        if !super::lifting::pending_function_inference(&call.kind)
            || self.explained(call.at, reported)
        {
            return;
        }
        // ERR-9: a source argument with a fault of its own (for
        // example an unplaced null in a tuple) supplies no type. It
        // has already been reported where the body was declared.
        if contextual.is_empty() && arguments.iter().any(|argument| !whole(&argument.value.ty)) {
            return;
        }
        // GEN-8: a failed inference trial commits no bindings. Recover
        // the inputs and callback results before naming what is missing.
        let mut found: Vec<_> = generics
            .iter()
            .map(|argument| {
                (!matches!(argument, Argument::Type(Type::Unknown))).then(|| argument.clone())
            })
            .collect();
        let listed = self.env.program.modules[*module].declarations[*declaration]
            .kind
            .role()
            == Some(Role::Value);
        self.index_instance_locals();
        let Some(mut supplied) = supplied_inputs(signature, arguments, contextual) else {
            return;
        };
        if self.infer_settled_inputs(signature, &supplied, listed, &mut found) {
            self.infer_settled_callbacks(signature, &supplied, &mut found, type_packs);
        }
        let own: Vec<_> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .collect();
        // EXPR-13: replay reports in source order, skipping captures.
        supplied.sort_by_key(|(_, _, source)| source.map(|source| source.position));
        for (slot, _, replay) in supplied {
            let Some(source) = replay else { continue };
            let Some(node) = self.contextual_source(source.at) else {
                continue;
            };
            let previous = self.replay_facts(source);
            let place = generic_value_place(&signature.parameters[slot].ty, &own, &found);
            self.report_unsettled_argument(&node, &place, reported);
            self.flow.replace_facts(previous);
        }
        if !self.explained(call.at, reported) {
            self.report_unresolved_after_pack(
                call.at,
                (*module, *declaration),
                signature,
                &found,
                type_packs,
            );
        }
    }

    /// GEN-2b, GEN-10: scalar and pack bindings share a single inference
    /// table. A decided sibling supplies its width before any tuple splits.
    /// `None` while an input has yet to settle. Otherwise the packs, by
    /// parameter, that no input gives all their types.
    fn settle_inputs(
        &self,
        signature: &Signature,
        supplied: &[Supplied<'_>],
        listed: bool,
        found: &mut [Option<Argument>],
        packs: &mut Vec<hir::TypePackArgument>,
        (arguments, contextual, tuple_fed): (&[hir::Argument], &[hir::ContextualArgument], &[bool]),
    ) -> Option<Vec<usize>> {
        for pack in packs.iter() {
            if pack.infer_from_arguments {
                found[pack.parameter] = None;
            } else if pack.forwarded_from.is_none() && pack.types.iter().all(whole) {
                found[pack.parameter] = Some(Argument::Type(Type::Tuple(pack.types.clone())));
            }
        }
        if !self.infer_settled_inputs(signature, supplied, listed, found) {
            return None;
        }
        let captured =
            tuple_pack_bindings(&signature.generics, found, &self.env.signature.generics);
        let mut open = Vec::new();
        // GEN-10, FN-8: a supplied tuple decides a shared pack. Without
        // one the values supply its entries in capture order.
        for pack in packs.iter_mut() {
            if pack.infer_from_arguments {
                let binding = captured
                    .iter()
                    .find(|binding| binding.parameter == pack.parameter);
                if let Some(binding) = binding.filter(|_| tuple_fed[pack.parameter]) {
                    // GEN-2b, item 4: the width came from a tuple that was
                    // not whole, and a later whole one can have another.
                    if binding.types.len() == pack.types.len() {
                        pack.types.clone_from(&binding.types);
                    } else {
                        pack.clone_from(binding);
                    }
                } else {
                    found[pack.parameter] = Some(Argument::Type(Type::Unknown));
                    if tuple_fed[pack.parameter] {
                        // GEN-2b, item 4: parts of two inputs do not combine.
                        pack.types.fill(Type::Unknown);
                    }
                    if !self.fill_from_values(signature, listed, (arguments, contextual), pack) {
                        if tuple_fed[pack.parameter] {
                            pack.types.fill(Type::Unknown);
                        }
                        open.push(pack.parameter);
                        continue;
                    }
                }
            }
            if !pack.types.iter().all(whole) {
                return None;
            }
            pack.infer_from_arguments = false;
        }
        // GEN-10: the whole argument may have settled at once. Keep the
        // new captures separate until every input has supplied its type.
        for binding in captured {
            if !packs.iter().any(|pack| pack.parameter == binding.parameter) {
                if !binding.types.iter().all(whole) {
                    return None;
                }
                packs.push(binding);
            }
        }
        Some(open)
    }

    /// GEN-10, FN-8: the types of the values given to `pack`, where no
    /// whole tuple decides it, each kept one's from what it offers. Every
    /// value has settled, so false says that
    /// nothing gives one of its types.
    fn fill_from_values(
        &self,
        signature: &Signature,
        listed: bool,
        (arguments, contextual): (&[hir::Argument], &[hir::ContextualArgument]),
        pack: &mut hir::TypePackArgument,
    ) -> bool {
        let Some(slot) = signature.parameters.iter().position(|parameter| {
            type_pack(parameter, &signature.generics) == Some(pack.parameter)
        }) else {
            return false;
        };
        let captured: Vec<_> = arguments
            .iter()
            .enumerate()
            .filter(|(_, argument)| argument.parameter == Some(slot))
            .collect();
        if captured.len() != pack.types.len() {
            return false;
        }
        for (ty, (position, argument)) in pack.types.iter_mut().zip(captured) {
            if !whole(ty) {
                let offer = contextual
                    .binary_search_by_key(&position, |source| source.position)
                    .ok()
                    .and_then(|index| contextual[index].offers.as_ref())
                    .filter(|offer| whole(offer));
                let actual = match (offer, &argument.value.ty) {
                    (Some(offer), _) => offer.clone(),
                    (None, Type::Endpoint(payload)) => payload.as_ref().clone(),
                    _ => self.inferred_from(listed, &argument.value, Takes::Parameters),
                };
                fill_type(ty, actual);
            }
        }
        pack.types.iter().all(whole)
    }

    /// GEN-2b, GEN-12: use the settled inputs in parameter order.
    /// Contextual leaves can wait, but graph values must be ready.
    fn infer_settled_inputs(
        &self,
        signature: &Signature,
        supplied: &[Supplied<'_>],
        listed: bool,
        found: &mut [Option<Argument>],
    ) -> bool {
        let inferred_here: Vec<_> = found.iter().map(Option::is_none).collect();
        let mut evidence = Vec::new();
        let mut inputs: Vec<(Type, Type, &[usize])> = Vec::new();
        // GEN-2, EXPR-9: these decide only what the others leave open.
        let mut last = Vec::new();
        for &(slot, value, replay) in supplied {
            let Some(parameter) = signature.parameters.get(slot) else {
                return false;
            };
            if let Some(source) = replay {
                let partial = source.partial.as_slice();
                match &source.offers {
                    None => return false,
                    Some(ty) if whole(ty) => {
                        let input = (parameter.ty.clone(), ty.clone(), partial);
                        if source.last {
                            last.push(input);
                        } else {
                            inputs.push(input);
                        }
                    }
                    // Its parts can still say what the whole does not.
                    Some(_) => {
                        let mut parts = Vec::new();
                        let program = self.env.program;
                        contextual_inputs(
                            program,
                            &signature.generics,
                            &parameter.ty,
                            value,
                            &mut parts,
                        );
                        inputs.extend(parts.into_iter().map(|(pattern, part)| {
                            (pattern, self.contextual_input_type(part), partial)
                        }));
                    }
                }
            } else {
                if self.category(value) == ValueCategory::Unsettled || !whole(&value.ty) {
                    return false;
                }
                let ty = self.inferred_from(listed, value, Takes::Parameters);
                inputs.push((parameter.ty.clone(), ty, &[]));
            }
        }
        inputs.append(&mut last);
        for (pattern, actual, partial) in &inputs {
            let actual = actual.clone();
            let widenable = widenable_parameter(pattern, &signature.generics)
                .filter(|&index| inferred_here[index] && may_widen(&found[index]));
            let tuple = has_tuple_equation(pattern, &signature.generics);
            if !tuple
                && widenable.is_none()
                && !signature
                    .generics
                    .iter()
                    .zip(found.iter())
                    .any(|(generic, value)| value.is_none() && mentions(pattern, &[generic.at]))
            {
                continue;
            }
            let actual = without_packs(pattern, actual, &signature.generics, partial);
            let actual = self.inference_input(pattern, &actual, &signature.generics, found, None);
            // GEN-2: a later abstract parent can widen a parameter
            // inferred from an earlier argument.
            if widenable.is_some() {
                if let Some((index, actual)) = widening_input(pattern, actual, &signature.generics)
                    && let Some(Argument::Type(decided)) = &found[index]
                    && self.widens(decided, actual)
                {
                    found[index] = Some(Argument::Type(actual.clone()));
                }
                continue;
            }
            infer_complete(pattern, actual, &signature.generics, found);
            if tuple {
                evidence.push((pattern, actual.clone()));
            }
        }
        let inputs: Vec<_> = evidence
            .iter()
            .map(|(pattern, actual): &(&Type, Type)| (*pattern, actual))
            .collect();
        revisit_tuple_inputs(&inputs, &signature.generics, found, infer_complete);
        true
    }

    /// GEN-10c, FN-8: a tuple first captured in the graph must fit
    /// its bounds. A shared value pack supplies the keys and must have
    /// exactly one argument for each captured type.
    fn check_new_tuple_pack(
        &mut self,
        at: Location,
        signature: &Signature,
        arguments: &[hir::Argument],
        pack: &mut hir::TypePackArgument,
    ) -> bool {
        let generic = &signature.generics[pack.parameter];
        if !std::mem::take(&mut pack.bounds_judged) && !self.check_tuple_pack(at, generic, pack) {
            return false;
        }
        for (slot, parameter) in signature.parameters.iter().enumerate() {
            if type_pack(parameter, &signature.generics) != Some(pack.parameter) {
                continue;
            }
            let given: Vec<_> = arguments
                .iter()
                .filter(|argument| argument.parameter == Some(slot))
                .collect();
            let width = pack.types.len();
            if given.len() != width {
                let site = given.get(width).map_or(at, |extra| {
                    // GEN-32: the source key identifies a written named entry.
                    let Some(hir::PackKey::Name(key)) = &extra.pack else {
                        return extra.value.at;
                    };
                    self.retained_operand(Read::Defaults, at)
                        .and_then(|call| {
                            call.arguments().find_map(|(name, _)| {
                                let name = name?;
                                (name.text.as_ref() == key.as_str())
                                    .then(|| Location::new(at.file, name.span))
                            })
                        })
                        .unwrap_or(extra.value.at)
                });
                let count = width as u64;
                self.check_pack_count_at(
                    site,
                    &generic.name,
                    (count, Some(count)),
                    given.len() as u64,
                );
                return false;
            }
            if parameter.pack == Some(crate::types::Pack::Named) {
                for (key, argument) in pack.keys.iter_mut().zip(given) {
                    if let Some(name) = &argument.pack {
                        key.clone_from(name);
                    }
                }
            }
        }
        true
    }

    /// GEN-8: a call of the function `name` leaves the generic parameters
    /// `unresolved` without a value. `laws` has a note for each that is left
    /// so for want of a law.
    pub(super) fn report_unresolved(
        &mut self,
        name: &TokenSite,
        unresolved: &[&str],
        laws: Vec<String>,
    ) {
        let report = super::reports::unresolved_call(
            name.text.as_ref(),
            Location::new(self.env.file, name.span),
            unresolved.iter().copied(),
        )
        .with_note(format!(
            "a call may write its generic arguments: `{}<...>(...)`",
            name.text.as_ref()
        ));
        let report = laws
            .into_iter()
            .fold(report, |report, note| report.with_note(note));
        self.results.diagnostics.emit(report);
    }

    /// GEN-18b, condition 5: which of the generic parameters `defaulted` have
    /// a default that asks a law the body does not state.
    fn unstated_laws(
        &self,
        callee: (usize, usize),
        signature: &Signature,
        arguments: &[hir::Argument],
        defaulted: &[usize],
    ) -> Vec<usize> {
        let given = |parameter: usize| given_value(arguments, parameter);
        defaulted
            .iter()
            .copied()
            .filter(|&index| self.default_unstated(callee, signature, index, &given))
            .collect()
    }

    /// GEN-18b condition 5, GEN-8: the laws and their dependents that no
    /// later binding can settle. A computed spread or a place still open
    /// may supply an argument before any default is taken (GEN-8d).
    fn unstated_left(
        &mut self,
        call: FunctionCall<'_, 'a>,
        read: &ReadCall<'_>,
        packs: &[hir::TypePackArgument],
        place_unknown: bool,
        computed: bool,
    ) -> Unstated {
        if read.unstated.is_empty() {
            return Unstated::default();
        }
        let FunctionCall {
            callee, signature, ..
        } = call;
        let arguments = &read.read.arguments;
        let generics = &signature.generics;
        let declaration = &self.env.program.modules[callee.0].declarations[callee.1];
        let in_instance = !self.env.signature.generics.is_empty();
        let late = |slot: usize| {
            let mut given = arguments
                .iter()
                .filter(|argument| argument.parameter == Some(slot))
                .peekable();
            computed && (signature.parameters[slot].pack.is_some() || given.peek().is_none())
                || given.any(|argument| {
                    computed && open(&argument.value.ty)
                        || in_instance && waiting_for_part(self, &argument.value)
                })
        };
        let mut possible = read.bound.clone();
        for (generic, bound) in generics.iter().zip(&mut possible) {
            let own = [generic.at];
            let result = signature.result.as_ref();
            let mut parameters = signature.parameters.iter().enumerate();
            *bound |= place_unknown && result.is_some_and(|result| mentions(result, &own))
                || parameters.any(|(slot, parameter)| mentions(&parameter.ty, &own) && late(slot));
        }

        // GEN-8d, GEN-10b: knowing a pack's length does not settle
        // entries that name a parameter of the caller. A forwarded value
        // is supplied before defaults but only a deferred call can use
        // its concrete value in the instance.
        let mut fixed = read.bound.clone();
        let deferred = read.read.unknown && in_instance;
        let caller = self.env.generic_locations();
        let mut has_forwarded = false;
        if deferred {
            for (fixed, value) in fixed.iter_mut().zip(&read.read.found) {
                if *fixed && value.as_ref().is_some_and(|arg| forwards_any(arg, &caller)) {
                    *fixed = false;
                    has_forwarded = true;
                }
            }
        }
        // GEN-17a: a captured graph argument has its key before its
        // type is settled. Its pack is an available but open input.
        for pack in packs {
            if pack.infer_from_arguments && pack.keys.is_empty() {
                continue;
            }
            let open = pack.infer_from_arguments
                || deferred
                    && pack
                        .types
                        .iter()
                        .any(|ty| !whole(ty) || mentions(ty, &caller));
            fixed[pack.parameter] = !open;
            possible[pack.parameter] = true;
            has_forwarded |= open;
        }

        let check = |found: &[Option<Argument>], packs: &[hir::TypePackArgument]| {
            let mut sources =
                self.binding_sources(declaration, generics, (&read.bound, &fixed), found, packs);
            // GEN-3c: a source whose inputs are fixed has already had its chance.
            sources.retain(|(_, inputs)| inputs.iter().any(|&i| !fixed[i]));
            self.unstated_from_sources(call, read, possible.clone(), sources)
        };
        if !has_forwarded {
            return check(&read.read.found, packs);
        }

        // GEN-7c.2: first restrict the callee to the conjuncts that
        // can affect the law. Then include caller parameters needed to
        // decide which of the forwarded choices are admitted.
        let Some(condition) = declaration.written_condition(self.env.program) else {
            return check(&read.read.found, packs);
        };
        let trials = self.law_trials(generics, read, packs, &condition);
        if trials.len() > crate::INSTANCES {
            // An incomplete set of trials cannot justify deferring the
            // law. ERR-9: the first check may already have reported it.
            if !read.faulty && self.results.diagnostics.len() == read.reported {
                let at = Location::new(
                    self.env.file,
                    Span::new(call.name.span.start, call.list.span().end),
                );
                let report = super::requirements::untold_with_reason(
                    self.env.program,
                    callee,
                    at,
                    &condition,
                    super::requirements::TRIAL_LIMIT,
                );
                // GEN-7c.2: the proof limit belongs to declaration-time
                // admission, even in a branch selected by a pack key.
                self.results.diagnostics.emit(report.with_rule("GEN-7c"));
            }
            return Unstated::default();
        }
        if trials.is_empty() {
            return check(&read.read.found, packs);
        }
        let mut left = vec![false; generics.len()];
        let mut waiting = vec![false; generics.len()];
        for trial in trials {
            let map: Vec<_> = trial.iter().map(|(at, arg)| (*at, arg)).collect();
            let found: Vec<_> = read
                .read
                .found
                .iter()
                .map(|arg| arg.as_ref().map(|arg| crate::instance::placed(arg, &map)))
                .collect();
            let mut placed = packs.to_vec();
            for pack in &mut placed {
                pack.place_types(|ty| substitute_within(ty, &map));
            }
            let result = check(&found, &placed);
            for slot in result.left {
                left[slot] = true;
            }
            for slot in result.waiting {
                waiting[slot] = true;
            }
        }
        let (left, waiting) = (0..generics.len())
            .filter(|&i| left[i] || waiting[i])
            .partition(|&i| left[i]);
        Unstated { left, waiting }
    }

    /// GEN-7c.2: the finite assignments relevant to an unstated law.
    /// A caller parameter outside these trials is still symbolic.
    fn law_trials(
        &self,
        generics: &[GenericParameter],
        read: &ReadCall<'_>,
        packs: &[hir::TypePackArgument],
        condition: &SourceUse,
    ) -> Vec<Vec<(Location, Argument)>> {
        let laws = read.unstated.iter().map(|&index| generics[index].at);
        let reads = self.related_parameters(condition, generics, laws);
        let relevant = |slot: usize| reads.contains(&generics[slot].at);
        let forwarded: HashSet<_> = self
            .env
            .generic_locations()
            .into_iter()
            .filter(|at| {
                let own = [*at];
                read.read.found.iter().enumerate().any(|(slot, arg)| {
                    read.bound[slot]
                        && relevant(slot)
                        && arg.as_ref().is_some_and(|arg| forwards_any(arg, &own))
                }) || packs.iter().any(|pack| {
                    relevant(pack.parameter) && pack.types.iter().any(|ty| mentions(ty, &own))
                })
            })
            .collect();
        if forwarded.is_empty() {
            return Vec::new();
        }
        let caller = &self.env.signature.generics;
        let inputs = match self.env.declaration.written_condition(self.env.program) {
            Some(own) => self.related_parameters(&own, caller, forwarded.iter().copied()),
            None => forwarded.clone(),
        };
        let domains = self.finite_domains();
        let mut choices: Vec<_> = domains
            .memberships()
            .into_iter()
            .filter(|(at, _)| inputs.contains(at))
            .collect();
        // GEN-7c.2: a forwarded Boolean has two choices even without
        // a written membership. A narrower stated domain takes priority.
        for generic in caller {
            if forwarded.contains(&generic.at)
                && matches!(generic.kind, GenericKind::Value(Type::Scalar(Scalar::Bool)))
                && !choices.iter().any(|(at, _)| *at == generic.at)
            {
                let both = [false, true].map(|value| {
                    Argument::Constant(Constant {
                        text: value.to_string(),
                        value: ConstantValue::Bool(value),
                    })
                });
                choices.push((generic.at, both.into()));
            }
        }
        self.admitted_trials(&domains, &choices)
    }

    /// GEN-2d, GEN-8: follow dependencies in one possible instance,
    /// first with the call's own inputs, then with defaults.
    fn unstated_from_sources(
        &self,
        call: FunctionCall<'_, 'a>,
        read: &ReadCall<'_>,
        mut possible: Vec<bool>,
        mut sources: Vec<(usize, Vec<usize>)>,
    ) -> Unstated {
        let generics = &call.signature.generics;
        let (module, index) = call.callee;
        let declaration = &self.env.program.modules[module].declarations[index];
        loop {
            let mut changed = false;
            for (slot, inputs) in &sources {
                if !possible[*slot] && inputs.iter().all(|&i| possible[i]) {
                    possible[*slot] = true;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }

        // GEN-2d.2-4: reserve every default together, including one blocked
        // on another input. After this point an equality can only supply
        // a parameter without a default. Keep its other links for GEN-8
        // so a cycle beside an unstated law is reported with that law.
        let mut affected = vec![false; generics.len()];
        for &index in &read.unstated {
            affected[index] = !read.bound[index];
        }
        let equalities = sources.len();
        let mut defaulted = vec![false; generics.len()];
        for (index, generic) in generics.iter().enumerate() {
            if possible[index] {
                continue;
            }
            if let Some(default) = generic_default(self.env.program, declaration, generic) {
                defaulted[index] = true;
                if !affected[index] {
                    let reads = default.generic_reads(self.env.program);
                    let inputs =
                        reads.filter_map(|at| generics.iter().position(|own| own.at == at));
                    sources.push((index, inputs.collect()));
                }
            }
        }
        loop {
            let mut changed = false;
            for (index, (slot, inputs)) in sources.iter().enumerate() {
                if !possible[*slot]
                    && (index >= equalities || !defaulted[*slot])
                    && inputs.iter().all(|&i| possible[i])
                {
                    possible[*slot] = true;
                    changed = true;
                }
                if !affected[*slot] && !read.bound[*slot] && inputs.iter().any(|&i| affected[i]) {
                    affected[*slot] = true;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let (left, waiting) = (0..generics.len())
            .filter(|&index| affected[index])
            .partition(|&index| !possible[index]);
        Unstated { left, waiting }
    }

    /// GEN-18b, condition 5: a law the body does not state has no value,
    /// whatever the arguments still to be known are. The call rejects where
    /// it is declared for the generic parameters `unstated` that are left to
    /// one ([`Self::unstated_left`]).
    fn report_unstated_defaults(
        &mut self,
        name: &TokenSite,
        callee: (usize, usize),
        signature: &Signature,
        arguments: &[hir::Argument],
        unstated: &[usize],
    ) {
        if unstated.is_empty() {
            return;
        }
        let names: Vec<_> = unstated
            .iter()
            .map(|&index| signature.generics[index].name.as_str())
            .collect();
        let laws = self.unstated_defaults(callee, signature, arguments, unstated);
        self.report_unresolved(name, &names, laws);
    }

    /// The note of [`unstated_note`](super::law_calls::unstated_note) for each
    /// of the generic parameters `without` a value that lacks it for want of
    /// a law.
    fn unstated_defaults(
        &self,
        callee: (usize, usize),
        signature: &Signature,
        arguments: &[hir::Argument],
        without: &[usize],
    ) -> Vec<String> {
        let declared = &self.env.program.modules[callee.0].declarations[callee.1];
        let given = |parameter: usize| given_value(arguments, parameter);
        without
            .iter()
            .filter(|&&index| self.default_unstated(callee, signature, index, &given))
            .filter_map(|&index| {
                let generic = &signature.generics[index];
                let default = generic_default(self.env.program, declared, generic)?;
                Some(super::law_calls::unstated_note(&generic.name, &default))
            })
            .collect()
    }

    /// GEN-18: a law default reads the actual function supplied at this call.
    fn function_law_defaults(
        &self,
        callee: (usize, usize),
        signature: &Signature,
        arguments: &[hir::Argument],
        defaulted: &[usize],
        found: &mut [Option<Argument>],
    ) {
        let given = |parameter: usize| given_value(arguments, parameter);
        self.apply_law_defaults(
            callee,
            signature,
            defaulted,
            found,
            &|typer, parameter, law| given(parameter).and_then(|value| typer.law_value(law, value)),
        );
        // GEN-18b, condition 5: such a default has no value here, and the
        // call leaves its parameter unresolved (GEN-8).
        for &index in defaulted {
            if self.default_unstated(callee, signature, index, &given) {
                found[index] = None;
            }
        }
    }

    /// GEN-10b, GEN-3c.3, GEN-2d: settle witnesses and written values
    /// before their dependents. Only then can a default fill a gap. Gives
    /// the parameters, by position, that took one.
    pub(super) fn complete_function_bindings(
        &mut self,
        at: Location,
        callee: (usize, usize),
        signature: &Signature,
        (arguments, packs): (&[hir::Argument], &[hir::TypePackArgument]),
        found: &mut [Option<Argument>],
        mut values: Option<DependentValues>,
    ) -> Vec<usize> {
        let mut taken = Vec::new();
        let program = self.env.program;
        let declared = &program.modules[callee.0].declarations[callee.1];
        let generics = &signature.generics;
        let reported = self.results.diagnostics.len();
        // GEN-13: a provisional constant reserves a written slot, but
        // its value cannot be copied by an equality or default yet.
        if let Some(values) = &values {
            for (index, _) in &values.supplied {
                if let Some(Argument::Constant(constant)) = &mut found[*index] {
                    constant.value = ConstantValue::Unevaluated;
                }
            }
        }
        let missing = |found: &[Option<Argument>]| found.iter().filter(|v| v.is_none()).count();
        loop {
            let before = missing(found);
            self.bind_by_requirement(declared, generics, packs, found);
            if let Some(values) = &mut values {
                let ready = ready_values(program, signature, &mut values.supplied, found, packs);
                if !ready.is_empty() {
                    self.generic_values(&values.name, signature, &ready, packs, found);
                    if self.results.diagnostics.len() != reported {
                        return taken;
                    }
                    // A resolved constant can enable another witness.
                    continue;
                }
            }
            if missing(found) < before {
                continue;
            }
            // GEN-2d: an independent default can unlock the place of
            // a written value. Defaults that read it must still wait.
            let supplied = values
                .as_ref()
                .map_or(&[][..], |values| values.supplied.as_slice());
            let waiting: Vec<_> = supplied
                .iter()
                .map(|(index, _)| generics[*index].at)
                .collect();
            // GEN-2d, GEN-13: a sized constant can supply a size,
            // but an unsized literal needs its default before fitting.
            for (slot, source) in supplied {
                let patterns: Vec<_> = callable_value_patterns(program, signature, *slot)
                    .iter()
                    .map(|ty| packed_value_pattern(ty, generics, packs))
                    .collect();
                self.probe_written_value(source, &patterns, generics, found);
            }
            if missing(found) < before {
                continue;
            }
            let defaults: Vec<_> = generics
                .iter()
                .enumerate()
                .filter_map(|(index, generic)| {
                    if found[index].is_some() {
                        return None;
                    }
                    let default = generic_default(program, declared, generic)?;
                    (!default
                        .generic_reads(program)
                        .any(|at| waiting.contains(&at)))
                    .then_some(index)
                })
                .collect();
            if !defaults.is_empty() {
                self.function_law_defaults(callee, signature, arguments, &defaults, found);
                self.generic_defaults(at, declared, generics, &defaults, found);
                taken.extend(defaults.into_iter().filter(|&index| found[index].is_some()));
                if self.results.diagnostics.len() != reported {
                    return taken;
                }
                if missing(found) < before {
                    continue;
                }
            }
            // No further place can become ready. Read leftovers
            // once for their own diagnostics (GEN-8, GEN-13).
            if let Some(values) = values
                && !values.supplied.is_empty()
            {
                self.generic_values(&values.name, signature, &values.supplied, packs, found);
            }
            break;
        }
        taken
    }

    /// GEN-3, GEN-8, ERR-9: a rejected requirement takes precedence.
    /// Otherwise report the remaining names once, even without a condition.
    fn report_unresolved_after_pack(
        &mut self,
        at: Location,
        callee: (usize, usize),
        signature: &Signature,
        found: &[Option<Argument>],
        packs: &[hir::TypePackArgument],
    ) {
        let declared = &self.env.program.modules[callee.0].declarations[callee.1];
        if !self.pack_requires_rejects(at, callee, found, packs) {
            // GEN-2d, GEN-8: a default waiting only for its type
            // needs no further input from the caller.
            let missing: Vec<_> = signature
                .generics
                .iter()
                .zip(found)
                .filter_map(|(generic, value)| value.is_none().then_some(generic.at))
                .collect();
            let names = signature
                .generics
                .iter()
                .filter(|generic| missing.contains(&generic.at))
                .filter(|generic| {
                    !matches!(&generic.kind, GenericKind::Value(ty)
                    if mentions(ty, &missing)
                    && generic_default(self.env.program, declared, generic).is_some())
                })
                .map(|generic| generic.name.as_str());
            self.results
                .diagnostics
                .emit(super::reports::unresolved_call(&declared.name, at, names));
        }
    }

    /// GEN-8, GEN-13: recover both generic-list and named arguments
    /// from the same retained call. Only an omitted value uses a default.
    fn dependent_values(
        &self,
        at: Location,
        (module, declaration): (usize, usize),
        signature: &Signature,
        dependent: &[usize],
    ) -> Option<DependentValues> {
        let call = self.retained_operand(Read::Defaults, at)?.retain();
        // EXPR-1: recover the declaration from the same name as the first read.
        let callee = call
            .callee()
            .or_else(|| {
                crate::body::walk::written_callee(call.body(), call.used).map(|used| call.to(used))
            })?
            .ungrouped();
        if !matches!(self.binding(&callee), Some(Binding::Declarations {
            module: bound_module,
            declarations,
        }) if *bound_module == module && declarations.contains(&declaration))
        {
            return None;
        }
        let mut values = DependentValues {
            name: callee.name()?,
            supplied: Vec::new(),
        };
        let positional = crate::read::generic_entries(call.body(), call.used);
        let entries = self.call_entries(&call);
        let owner = &self.env.program.modules[module];
        let braces_only = dependent_slot(owner, signature).is_some();
        let fixed = super::inference::fixed(&signature.generics).count();
        for &index in dependent {
            let generic = &signature.generics[index];
            if index < fixed
                && let Some(&used) = positional.get(index)
            {
                values.supplied.push((index, call.to(used)));
            } else if let Some((_, _, source)) = entries.iter().find(|(brace, name, _)| {
                (*brace || !braces_only)
                    && name
                        .as_ref()
                        .is_some_and(|name| name.text.as_ref() == generic.name)
            }) {
                values.supplied.push((index, source.clone()));
            }
        }
        Some(values)
    }
}

/// GEN-13: take each written value once, when its place is known.
fn ready_values(
    program: &Program,
    signature: &Signature,
    supplied: &mut Vec<(usize, SourceUse)>,
    found: &[Option<Argument>],
    packs: &[hir::TypePackArgument],
) -> Vec<(usize, SourceUse)> {
    if supplied.is_empty() {
        return Vec::new();
    }
    let own: Vec<_> = signature
        .generics
        .iter()
        .map(|generic| generic.at)
        .collect();
    supplied
        .extract_if(.., |(index, _)| {
            let patterns = callable_value_patterns(program, signature, *index);
            !patterns.is_empty()
                && patterns.iter().all(|ty| {
                    whole(&generic_value_place(
                        &packed_value_pattern(ty, &signature.generics, packs),
                        &own,
                        found,
                    ))
                })
        })
        .collect()
}

/// An argument whose type has settled: its parameter, its value, and how it
/// was kept where it is to be read again.
type Supplied<'a> = (usize, &'a Expr, Option<&'a hir::ContextualArgument>);

/// FN-17: captures use slots beyond the declared parameters.
fn written_input(signature: &Signature, argument: &hir::Argument) -> bool {
    argument
        .parameter
        .is_none_or(|slot| slot < signature.parameters.len())
}

/// GEN-12, EXPR-13: match contextual sources by written position,
/// then infer in declaration order without changing evaluation order.
fn supplied_inputs<'a>(
    signature: &Signature,
    arguments: &'a [hir::Argument],
    contextual: &'a [hir::ContextualArgument],
) -> Option<Vec<Supplied<'a>>> {
    let mut supplied = Vec::new();
    let written = arguments
        .iter()
        .filter(|argument| written_input(signature, argument));
    for (position, argument) in written.enumerate() {
        let replay = contextual
            .binary_search_by_key(&position, |source| source.position)
            .ok()
            .map(|index| &contextual[index]);
        supplied.push((argument.parameter?, &argument.value, replay));
    }
    supplied.sort_by_key(|(slot, ..)| *slot);
    Some(supplied)
}

/// GEN-2, GEN-10: the parameters the arguments of a call still decide.
fn undecided_parameters(
    signature: &Signature,
    found: &[Option<Argument>],
    packs: &[hir::TypePackArgument],
) -> Vec<Location> {
    let provisional = |index| {
        packs
            .iter()
            .any(|pack| pack.parameter == index && pack.infer_from_arguments)
    };
    signature
        .generics
        .iter()
        .zip(found)
        .enumerate()
        .filter(|(index, (_, found))| found.is_none() || provisional(*index))
        .map(|(_, (generic, _))| generic.at)
        .collect()
}

/// GEN-10: `pattern` with each pack written out that another argument than
/// the one `deciding` has settled, so that its width is known.
fn bind_settled_packs(
    pattern: &Type,
    (generics, deciding): (&[GenericParameter], &[Location]),
    packs: &[hir::TypePackArgument],
) -> Type {
    let bound = |index: usize| {
        let pack = packs.iter().find(|pack| pack.parameter == index)?;
        let settled = pack.forwarded_from.is_none() && pack.types.iter().all(whole);
        (settled && !deciding.contains(&generics[index].at)).then(|| pack.types.clone())
    };
    bind_packs(pattern, generics, &bound)
}

/// GEN-2: which arguments decide one of the `undecided` parameters of the
/// callee, and which of them each does: no argument of an earlier parameter
/// supplies it, nor any other where the argument is not whole itself.
/// A pack that a tuple of the argument spreads alone and supplies whole is
/// the place of the argument's other parts that spread it beside another.
fn deciding_arguments<'t, 'a>(
    place: impl Fn(usize) -> Option<&'t Type>,
    (undecided, generics): (&[Location], &[GenericParameter]),
    (arguments, contextual): (&'a [hir::Argument], &'a [hir::ContextualArgument]),
) -> Vec<Vec<Location>> {
    let pattern = |argument: &hir::Argument| {
        let slot = argument.parameter?;
        Some((slot, place(slot)?))
    };
    let offer = |position: usize, argument: &'a hir::Argument| {
        let ty = contextual
            .binary_search_by_key(&position, |source| source.position)
            .ok()
            .and_then(|index| contextual[index].offers.as_ref());
        ty.unwrap_or(&argument.value.ty)
    };
    arguments
        .iter()
        .enumerate()
        .map(|(position, argument)| {
            let Some((slot, own)) = pattern(argument) else {
                return Vec::new();
            };
            // GEN-2, EXPR-9: one that says so last decides what none does.
            let last = |position: usize| {
                contextual
                    .binary_search_by_key(&position, |source| source.position)
                    .is_ok_and(|index| contextual[index].last)
            };
            let own_last = last(position);
            let partial = own_last || !whole(offer(position, argument));
            // GEN-2b: those that can decide a pack before this one does, in
            // declared order, and what they settle.
            let mut before: Vec<_> = (arguments.iter().enumerate())
                .filter_map(|(position, given)| {
                    let (other, ty) = pattern(given)?;
                    ((other < slot || partial && other != slot) && (own_last || !last(position)))
                        .then(|| (other, (ty, offer(position, given))))
                })
                .collect();
            before.sort_by_key(|(slot, _)| *slot);
            let before: Vec<_> = before.into_iter().map(|(_, input)| input).collect();
            let settled = settled_packs(&before, generics);
            let bound: Vec<_> = (before.iter())
                .map(|(ty, offer)| {
                    let ty = bind_packs(ty, generics, &|index| settled[index].clone());
                    (ty, *offer)
                })
                .collect();
            let decided = |at: Location| {
                let index = generics.iter().position(|generic| generic.at == at);
                index.is_some_and(|index| settled[index].is_some())
                    || bound.iter().any(|(ty, offer)| {
                        mentions(ty, &[at]) && supplies_pack(ty, offer, at, generics).whole
                    })
            };
            let alone = |at: Location| {
                spreads_two_packs(own, generics)
                    && supplies_pack(own, offer(position, argument), at, generics).alone
            };
            undecided
                .iter()
                .copied()
                .filter(|&at| mentions(own, &[at]) && !decided(at) && !alone(at))
                .collect()
        })
        .collect()
}

/// GEN-2, UNIT-8: true where an argument supplies a tuple that can
/// capture the pack, even when another part of it needs context.
fn tuple_supplies(
    program: &Program,
    signature: &Signature,
    arguments: &[hir::Argument],
    contextual: &[hir::ContextualArgument],
    index: usize,
) -> bool {
    let at = signature.generics[index].at;
    arguments.iter().enumerate().any(|(position, argument)| {
        let Some(parameter) = argument
            .parameter
            .and_then(|slot| signature.parameters.get(slot))
        else {
            return false;
        };
        let pattern = &parameter.ty;
        if !has_tuple_equation(pattern, &signature.generics)
            || !mentions(pattern, &[at])
            || matches!(argument.value.kind, ExprKind::Literal(hir::Value::Null))
        {
            return false;
        }
        if contextual
            .binary_search_by_key(&position, |source| source.position)
            .is_err()
        {
            return true;
        }
        let mut inputs = Vec::new();
        contextual_inputs(
            program,
            &signature.generics,
            pattern,
            &argument.value,
            &mut inputs,
        );
        inputs
            .iter()
            .any(|(ty, _)| has_tuple_equation(ty, &signature.generics) && mentions(ty, &[at]))
    })
}

pub(super) fn unread_call_kind(arguments: Vec<hir::Argument>) -> ExprKind {
    ExprKind::Call {
        callee: Callee::Unread,
        arguments,
        form: Form::Named,
        text: None,
        braced: Vec::new(),
        lifted: false,
    }
}

/// The value and temporal definitions of one name, where declared.
pub(super) fn function_pair(
    program: &Program,
    module: usize,
    declarations: &[usize],
) -> (Option<usize>, Option<usize>) {
    let mut value = None;
    let mut temporal = None;
    for &index in declarations {
        match program.modules[module].declarations[index].kind {
            DeclarationKind::Function(Role::Value)
            | DeclarationKind::NativeFunction(Role::Value) => {
                value.get_or_insert(index);
            }
            DeclarationKind::Function(Role::Temporal)
            | DeclarationKind::Mesh
            | DeclarationKind::Dispatch
            | DeclarationKind::NativeFunction(Role::Temporal)
            | DeclarationKind::Interface(_) => {
                temporal.get_or_insert(index);
            }
            _ => {}
        }
    }
    (value, temporal)
}

/// GEN-29a (proposed), condition 3: where the types a call writes for the
/// callee's pack expand a pack of the caller's, the least and the greatest
/// number of types they stand for, for the packs the caller may be given.
/// `None` where no pack of the caller's is written.
fn written_out_bounds(
    written: &hir::TypePackArgument,
    enclosing: &[crate::types::GenericParameter],
    program: &Program,
) -> Option<(u64, Option<u64>)> {
    if !forwards_caller_pack(&written.types, enclosing) {
        return None;
    }
    Some(tuple_pack_cardinality(written, enclosing, program))
}

/// The bounds of a call's arguments for a pack parameter: the fewest and
/// the most it takes, and, for arguments written out for a caller's pack,
/// the least and the greatest that pack may hold (GEN-29a).
pub(super) type CallPackBounds = ((u64, Option<u64>), Option<(u64, Option<u64>)>);

/// GEN-10, GEN-29a (proposed): how many arguments a call gives
/// `parameter`, a parameter of a callee with `generics`, where `written`
/// are the types it writes for the callee's pack: the fewest and the most.
/// Where they expand a pack of `enclosing`, the declaration the call is
/// written in, the parameter's own bounds are kept, and the count holds
/// besides for every pack the caller may be given.
pub(super) fn call_pack_bounds(
    parameter: &Parameter,
    generics: &[crate::types::GenericParameter],
    written: Option<&hir::TypePackArgument>,
    enclosing: &[crate::types::GenericParameter],
    program: &Program,
) -> CallPackBounds {
    match written
        .filter(|pack| type_pack(parameter, generics) == Some(pack.parameter))
        .and_then(|pack| written_out_bounds(pack, enclosing, program))
    {
        Some(caller) => (pack_bounds(parameter, generics, None), Some(caller)),
        None => (pack_bounds(parameter, generics, written), None),
    }
}

#[cfg(test)]
pub(super) fn count_anonymous_read() {
    tests::ANONYMOUS_READS.with(|count| count.set(count.get() + 1));
}

/// CTRL-10, EXPR-5: a contextual mismatch can label a block tail
/// or either arm of an `if`. Earlier statements and errors inside a
/// nested call are independent of the argument's result (ERR-9).
fn argument_result_at(mut value: &Expr, site: Location) -> bool {
    while value.at != site {
        let Some(branch) = value
            .kind
            .branch_values()
            .into_iter()
            .flatten()
            .find(|branch| {
                branch.at.file == site.file
                    && branch.at.span.start <= site.span.start
                    && site.span.end <= branch.at.span.end
            })
        else {
            return false;
        };
        value = branch;
    }
    true
}

/// The types of the arguments a call gave, as they stand in the call: what
/// tells one reading of a site from another that gives the callee the same
/// generic arguments (CTRL-12).
fn given_types(arguments: &[hir::Argument]) -> Vec<Type> {
    arguments
        .iter()
        .map(|argument| argument.value.ty.clone())
        .collect()
}

/// GEN-2, GEN-2e: a construction of `name` leaves its parameters `unresolved`.
pub(super) fn unresolved_construction(
    at: Location,
    name: &str,
    unresolved: &str,
) -> hgl_diagnostics::Diagnostic {
    error(
        Category::Type,
        codes::GENERIC_UNRESOLVED,
        at,
        format!(
            "this construction of `{name}` leaves {unresolved} unresolved: no field and no \
             expected type says what it is"
        ),
        "GEN-2",
    )
    .with_note(format!(
        "a constructor may write its generic arguments: `{name}<...>(...)`"
    ))
}

/// Where a construction by `name` with the fields of `list` is written.
fn construction_at(file: FileId, name: &TokenSite, list: &SourceUse) -> Location {
    if list.view().keyed() {
        list.list_at()
    } else {
        Location::new(file, Span::new(name.span.start, list.span().end))
    }
}

impl<'a> Typer<'a> {
    /// Reports the parameters of a struct, of `generics`, that its
    /// constructor `name` leaves unresolved (GEN-2, GEN-2e): nothing is
    /// `found` for them. `packs` are those its fields give, or `None` while
    /// a graph instance has still to say.
    fn report_unresolved_construction(
        &mut self,
        name: &TokenSite,
        generics: &[GenericParameter],
        found: &[Option<Argument>],
        packs: Option<&[hir::TypePackArgument]>,
    ) -> bool {
        let unresolved: Vec<String> = generics
            .iter()
            .zip(found)
            .enumerate()
            .filter(|(index, (_, found))| {
                let given = |packs: &[hir::TypePackArgument]| {
                    packs.iter().any(|pack| pack.parameter == *index)
                };
                found.is_none() && !(is_pack(&generics[*index]) && packs.is_none_or(given))
            })
            .map(|(_, (generic, _))| format!("`{}`", generic.name))
            .collect();
        if unresolved.is_empty() {
            return false;
        }
        self.results.diagnostics.emit(unresolved_construction(
            Location::new(self.env.file, name.span),
            name.text.as_ref(),
            &unresolved.join(", "),
        ));
        true
    }

    /// TYPE-3: report construction of an abstract struct at its written site.
    pub(super) fn report_abstract_construction(&mut self, declared: &Declaration, at: Location) {
        self.results.diagnostics.emit(
            error(
                Category::Type,
                codes::STRUCT_ABSTRACT,
                at,
                format!(
                    "`{}` is an abstract struct and is not constructed",
                    declared.name
                ),
                "TYPE-3",
            )
            .with_related(declared.at, "declared here"),
        );
    }

    /// The construction of the struct `declaration` of `module`. `given`
    /// is its generic arguments, when they are written or expected.
    ///
    /// TYPE-5: "An ordinary constructor supplies complete required
    /// data." TYPE-3: "abstract values are not constructible."
    pub(super) fn construct(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        module: usize,
        declaration: usize,
        given: Option<(Vec<Argument>, Option<StructWidths>)>,
        settled: bool,
    ) -> (ExprKind, Type) {
        let program = self.env.program;
        let declared = &program.modules[module].declarations[declaration];
        let Some(Detail::Struct(read)) = program.modules[module].details.get(declaration) else {
            return self.unread_call(list);
        };
        // GEN-10d: an expected type can hold a split that its arguments do not.
        let (given, given_widths) = given.unzip();
        let given_widths = given_widths.flatten();
        let before = self.results.diagnostics.len();
        if program
            .body_tree
            .owner(declared.typing_owner())
            .declaration
            .abstract_struct
        {
            let at = if list.view().keyed() {
                list.list_at()
            } else {
                Location::new(self.env.file, name.span)
            };
            self.report_abstract_construction(declared, at);
        }
        // Arguments of the wrong number or kind have been reported
        // where they are written (GEN-2, GEN-14): the struct made is
        // then not known, and nothing more is reported of it (ERR-9).
        let mut reported =
            given_widths.is_none() && given.as_ref().is_some_and(|given| !applies(read, given));
        let given = given.filter(|_| !reported);
        // With none given, a generic struct's arguments are found from
        // the fields it is given.
        let inferring = given.is_none() && !read.generics.is_empty();
        let structure = |mut arguments: Vec<Argument>,
                         widths: Option<crate::types::StructWidths>| {
            program.normalize_key_arguments(module, declaration, &mut arguments, widths.as_deref());
            Type::Named {
                widths,
                name: declared.name.clone(),
                module,
                declaration,
                arguments,
                kind: NamedKind::Struct,
            }
        };
        // FN-19: a constructor receives the named entries through its
        // ordinary field binding once the enclosing pack is known.
        if super::pack_entries::spread_operands(list).next().is_some() {
            let result = (!inferring && !reported)
                .then(|| structure(given.clone().unwrap_or_default(), given_widths.clone()));
            if let Some(call) = self.defer_pack_call(list, result.as_ref(), None) {
                return call;
            }
        }
        // The struct's own parameters. A field's type that still names
        // one once the arguments are in place has been given none: with
        // no arguments given, or where a pack's place is not filled in.
        // It is then not known. A parameter of the function being read
        // is a type like any other.
        let own: Vec<Location> = read.generics.iter().map(|generic| generic.at).collect();
        // Each field's type, with the generic arguments in place when
        // they are given: a pack takes the ones its neighbours leave
        // (GEN-10), as a read of the field has it.
        let types: Vec<Type> = match &given {
            Some(given) => self
                .env
                .program
                .specialized_members(read, given, given_widths.as_deref())
                .unwrap_or_else(|| vec![Type::Unknown; read.members.len()]),
            None => read
                .members
                .iter()
                .map(|member| self.env.program.specialize_type(&member.ty, &[]))
                .collect(),
        };
        let slots: Vec<Slot> = read
            .members
            .iter()
            .zip(types)
            .map(|(member, ty)| {
                Slot {
                    name: &member.name,
                    configuration: false,
                    constant: false,
                    // TYPE-4: "A field is optional when its type is
                    // nullable ... or an `atomic<...>` of a nullable
                    // type", the generic arguments in place: the
                    // `value: T` of a `Box<i64?>` is.
                    required: !member.has_default && is_optional(&ty) != Some(true),
                    ty: placed(ty, &own),
                    pack: None,
                    pack_bounds: (0, None),
                    written_out: None,
                    type_pack: None,
                    listed: false,
                    omits_null: false,
                    any_size: false,
                }
            })
            .collect();
        // With the arguments given, each field's type is known and the
        // values are read against it.
        let mut pending = hir::PendingFields::default();
        let mut defaulted = Vec::new();
        let mut widths = given_widths;
        let (arguments, arguments_of_type) = match given {
            Some(given) => (self.bind_fields(name, list, &slots), given),
            None if !inferring => (self.bind_fields(name, list, &slots), Vec::new()),
            // GEN-2: "infers them from constructor fields".
            None => {
                let places = Places {
                    slots: &slots,
                    patterns: read.members.iter().map(|member| &member.ty).collect(),
                    generics: &read.generics,
                    declaration: declared,
                    fixed_keys: Vec::new(),
                    settled,
                    awaited: None,
                    aside: &[],
                    values: &[],
                    written_pack: None,
                    result_fallback: None,
                    callable: None,
                    defer_endpoint_child: false,
                    // GEN-2: "a generic value parameter that nothing
                    // says anything of takes its default".
                    defaults: read
                        .generics
                        .iter()
                        .map(|generic| self.default_constant(declared, generic))
                        .collect(),
                };
                let found = vec![None; read.generics.len()];
                let Inferred {
                    mut arguments,
                    mut found,
                    mut omitted,
                    type_packs,
                    contextual,
                    reopened,
                    unknown,
                    ..
                } = self.infer_arguments(name, list, &places, found, Takes::Fields);
                // GEN-2d, GEN-10b: with every pack known, as for a call. A
                // field that settles later still has the first word.
                if !unknown {
                    omitted.withdraw(&mut found);
                    omitted = self.settle_omitted(
                        declared,
                        &read.generics,
                        &type_packs,
                        (&places.defaults, &HashSet::new()),
                        &mut found,
                    );
                }
                // GEN-1c, GEN-7: the graph instance decides these.
                for (generic, found) in read.generics.iter().zip(&mut found) {
                    if reopened.contains(&generic.at) {
                        *found = None;
                    }
                }
                // EXPR-9: an empty nested collection can need the
                // settled field type even when no pack is involved.
                if !contextual.is_empty()
                    || !reopened.is_empty()
                    || read.generics.iter().any(is_pack)
                {
                    pending.contextual = contextual;
                    self.set_reported_aside(before, &mut arguments, &mut pending.contextual);
                    pending.width = read.generics.iter().any(is_pack)
                        && self.modes.graph()
                        && !type_packs
                            .iter()
                            .any(|pack| pack.bounds_judged || pack.types.iter().all(whole));
                }
                // GEN-13: a default the construction takes is of its
                // parameter's type as the construction resolves it: the
                // `2` of `struct Hold<T, const fallback: T = 2>` is no
                // `str`.
                let taken = omitted.defaults();
                if !taken.is_empty() {
                    self.generic_defaults(
                        Location::new(self.env.file, name.span),
                        declared,
                        &read.generics,
                        &taken,
                        &mut found,
                    );
                }
                if self.results.diagnostics.len() == before {
                    let inputs: Vec<_> = arguments
                        .iter()
                        .filter_map(|argument| {
                            let slot = argument.parameter?;
                            let pattern = &read.members[slot].ty;
                            Some((slot, pattern, argument.value.ty.clone(), argument.value.at))
                        })
                        .collect();
                    let at = Location::new(self.env.file, name.span);
                    self.check_inferred_values(at, &read.generics, None, &inputs, &found);
                }
                // GEN-2: every parameter is resolved, or the construction
                // rejects. Not where something else was reported, a field
                // is not known, or the place may yet say (ERR-9).
                if settled
                    && !reported
                    && !unknown
                    && reopened.is_empty()
                    && self.results.diagnostics.len() == before
                {
                    // GEN-10b, ERR-9: an `any` known to be false is why, as
                    // at a call, and not the parameter it leaves unresolved.
                    reported = found.iter().any(Option::is_none)
                        && self.pack_requires_rejects(
                            construction_at(self.env.file, name, list),
                            (module, declaration),
                            &found,
                            &type_packs,
                        )
                        || self.report_unresolved_construction(
                            name,
                            &read.generics,
                            &found,
                            pending.contextual.is_empty().then_some(&type_packs[..]),
                        );
                }
                // GEN-31 (proposed), GEN-2: a pack a field binds gives
                // the struct its types, in the pack's place among its
                // arguments: `Columns(cells: ([1], ["a"]))` is
                // `Columns<i64, str>`, and `Columns(cells: ())` takes none.
                let packs: Vec<_> = (type_packs.iter())
                    .map(|pack| (pack.parameter, pack.types.as_slice()))
                    .collect();
                widths = program.inferred_widths(read, &packs);
                let mut position = 0;
                let found: Vec<Argument> = found
                    .into_iter()
                    .enumerate()
                    .flat_map(|(index, found)| {
                        let given = match type_packs.iter().find(|pack| pack.parameter == index) {
                            Some(pack)
                                if matches!(
                                    read.generics[index].kind,
                                    GenericKind::Pack { .. }
                                ) =>
                            {
                                pack.types.iter().cloned().map(Argument::Type).collect()
                            }
                            _ => vec![found.unwrap_or(Argument::Type(Type::Unknown))],
                        };
                        if taken.contains(&index) {
                            defaulted.push(position);
                        }
                        position += given.len();
                        given
                    })
                    .collect();
                (arguments, found)
            }
        };
        let ty = if reported {
            Type::Unknown
        } else {
            structure(arguments_of_type, widths)
        };
        // GEN-3: the struct's `requires` holds with its arguments. Not
        // where something else was reported of the construction
        // (ERR-9).
        if let Type::Named {
            arguments: applied,
            widths,
            ..
        } = &ty
            && self.results.diagnostics.len() == before
        {
            let at = construction_at(self.env.file, name, list);
            if inferring
                && crate::key_types::check_struct_application(
                    self.env.program,
                    &ty,
                    at,
                    None,
                    self.results.diagnostics,
                )
            {
                self.results
                    .record_inferred_key(self.env.tree().annotation_key(list.owner, list.used));
            }
            let checked_from = self.results.diagnostics.len();
            self.with_defaulted((module, declaration), &defaulted, |typer| {
                typer.struct_requires_met(
                    at,
                    (module, declaration),
                    applied,
                    widths.as_deref(),
                    inferring,
                );
            });
            let deferred =
                self.defer_provisional_use((list, at), (&ty, inferring), &arguments, checked_from);
            // GEN-3, ERR-9: a rejected application supplies no type to
            // another call. A provisional read still waits for its instance.
            if !deferred
                && self.results.diagnostics.as_slice()[checked_from..]
                    .iter()
                    .any(|report| report.severity == hgl_diagnostics::Severity::Error)
            {
                return (unread_call_kind(arguments), Type::Unknown);
            }
        }
        // TST-3: a trace "is stored in no field", bare or inside a
        // value given to one.
        let stored: Vec<Location> = arguments
            .iter()
            .filter(|argument| holds_trace(&argument.value))
            .map(|argument| argument.value.at)
            .collect();
        for at in stored {
            self.trace_escape(at, Takes::Fields);
        }
        let kind = ExprKind::Construct {
            module,
            declaration,
            arguments,
            infer_types: inferring,
            defaulted,
            pending,
        };
        // TYPE-9: outside a graph what is made is an ordinary value, so a
        // `Box<atomic<Order>>(...)` is a `Box<Order>`.
        let ty = if self.modes.graph() {
            ty
        } else {
            ordinary_place(self.env.program, &ty).into_owned()
        };
        (kind, ty)
    }

    /// TYPE-5, ERR-9: the fields of a construction whose field types are all
    /// known. A graph instance does not judge one again that is reported here.
    fn bind_fields(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        slots: &[Slot],
    ) -> Vec<hir::Argument> {
        let from = self.results.diagnostics.len();
        let mut fields = self.bind(name, list, slots, Takes::Fields);
        self.set_reported_aside(from, &mut fields, &mut Vec::new());
        fields
    }
}

/// The value a function call gives the parameter `parameter` of its callee.
fn given_value(arguments: &[hir::Argument], parameter: usize) -> Option<&Expr> {
    arguments
        .iter()
        .find(|argument| argument.parameter == Some(parameter))
        .map(|argument| &argument.value)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::Cell;

    thread_local! {
        pub(crate) static PHASE_PROBES: Cell<usize> = const { Cell::new(0) };
        pub(crate) static PHASE_ROOTS: Cell<usize> = const { Cell::new(0) };
        pub(crate) static ANONYMOUS_READS: Cell<usize> = const { Cell::new(0) };
    }

    use crate::tests::{check_with_phase_count, check_with_read_counts};

    /// FN-4: phase probes can cross a computed spread without probing
    /// the same three calls again during the selected call's reading.
    #[test]
    fn phased_pairs_share_reads_around_a_pack_comprehension() {
        let (diagnostics, roots, probes) = check_with_phase_count(
            "fn compose<...Inputs>(cb: fn(...{Inputs}) -> i64, value: i64) -> i64 {
                return value + scale(scale(scale(cb(...{for key in arg_keys(Inputs): 7}))))
            }\n",
        );
        assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
        // The computed spread is read in two analysis passes. Each
        // has its own memo, with one probe per written pair call.
        assert_eq!((roots, probes), (2, 6));
    }

    /// FN-4: the same inner pair does not need another phase read when
    /// it does not read the parameter whose category changed.
    #[test]
    fn phased_pairs_share_reads_across_an_unused_formal_category_change() {
        let (diagnostics, roots, probes) = check_with_phase_count(
            "const fn quote(price: const fn(i64) -> i64, quantity: i64) -> i64 => price(quantity)
             fn quote(price: fn(i64) -> i64, quantity: i64) -> i64 => price(quantity)
             const fn surcharge(cost: const fn(i64) -> i64, units: i64) -> i64 => cost(units) * 2
             fn surcharge(cost: fn(i64) -> i64, units: i64) -> i64 => cost(units) * 3
             fn receipt(rate: i64) -> i64 =>
                 quote(fn(quantity) => quantity + surcharge(fn(fee) => fee + rate, 2), 2)",
        );
        assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
        assert_eq!((roots, probes), (1, 2));
    }

    /// FN-4: an inner pair that reads the enclosing formal must see its
    /// actual category in the committed read.
    #[test]
    fn phased_pairs_read_a_changed_formal_when_it_is_used() {
        let (diagnostics, roots, probes) = check_with_phase_count(
            "const fn quote(price: const fn(i64) -> i64, quantity: i64) -> i64 => price(quantity)
             fn quote(price: fn(i64) -> i64, quantity: i64) -> i64 => price(quantity)
             const fn surcharge(cost: const fn(i64) -> i64, units: i64) -> i64 => cost(units) * 2
             fn surcharge(cost: fn(i64) -> i64, units: i64) -> i64 => cost(units) * 3
             fn receipt(rate: i64) -> i64 =>
                 quote(fn(quantity) => rate + surcharge(fn(fee) => fee + quantity, 2), 2)",
        );
        assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
        assert_eq!((roots, probes), (1, 3));
    }

    /// FN-4 and TST-5: an eval inside a pair's argument retains its
    /// ordinary type diagnostic when the same phase probe is reused.
    #[test]
    fn phased_pairs_share_reads_around_an_eval_operand() {
        let (diagnostics, roots, probes) = check_with_phase_count(
            "fn probe(value: i64) -> i64 => value
            fn configured(const bias: i64, value: i64) -> i64 => bias + value
            test nested {
                eval configured(bias: scale(scale(scale(eval probe(value: [1])))), value: [1])
            }\n",
        );
        assert_eq!(diagnostics.as_slice().len(), 1, "{diagnostics:?}");
        assert_eq!(
            diagnostics.as_slice()[0].code,
            hgl_diagnostics::Code::Catalogued(crate::codes::TYPE_MISMATCH),
        );
        assert_eq!((roots, probes), (1, 3));
    }

    /// FN-4: deeply nested anonymous callbacks given to pairs are probed
    /// and read a bounded number of times per level at depths 16 and 32,
    /// including temporal calls, connection captures, pure callbacks,
    /// mixed forms, and scalar-wrapped temporal callbacks.
    #[test]
    fn nested_pair_callbacks_keep_bounded_reads_at_depth_16_and_32() {
        let pair_header = concat!(
            "const fn ap(f: const fn(i64) -> i64, x: i64) -> i64 => f(x) * 2\n",
            "fn ap(f: fn(i64) -> i64, x: i64) -> i64 => f(x) * 3\n",
            "fn later(n: i64) -> i64 { when { return n + 10 } }\n",
        );
        for depth in [16usize, 32] {
            let later = (0..depth).fold("1".to_string(), |acc, i| {
                format!("ap(fn(n{i}) => later(n{i}) + {acc}, 1)")
            });
            let capture = (0..depth).fold("1".to_string(), |acc, i| {
                format!("ap(fn(n{i}) => n{i} + tick + {acc}, 1)")
            });
            let pure = (0..depth).fold("1".to_string(), |acc, i| {
                format!("ap(fn(n{i}) => n{i} + {acc}, 1)")
            });
            let mixed = (0..depth).fold("1".to_string(), |acc, i| match i % 3 {
                0 => format!("ap(fn(n{i}) => later(n{i}) + {acc}, 1)"),
                1 => format!("ap(fn(n{i}) => n{i} + tick + {acc}, 1)"),
                _ => format!("ap(fn(n{i}) => n{i} + {acc}, 1)"),
            });
            for (name, expr) in [
                ("later", later),
                ("capture", capture),
                ("pure", pure),
                ("mixed", mixed),
            ] {
                let body = format!("{pair_header}fn g(tick: i64) -> i64 => tick + {expr}\n");
                let (diagnostics, roots, probes, reads) = check_with_read_counts(&body);
                assert!(
                    diagnostics.as_slice().is_empty(),
                    "{name} d={depth}: {diagnostics:?}"
                );
                assert_eq!(roots, 1, "{name} d={depth}");
                assert_eq!(probes, depth, "{name} d={depth}: probes={probes}");
                assert_eq!(reads, 2 * depth, "{name} d={depth}: reads={reads}");
            }

            let wrapped = (1..depth).fold("ap(fn(n0) => later(n0), 1)".to_string(), |acc, i| {
                format!("ap(fn(n{i}) => n{i} + 1, {acc})")
            });
            let body = format!("{pair_header}fn g(tick: i64) -> i64 => tick + {wrapped}\n");
            let (diagnostics, roots, probes, reads) = check_with_read_counts(&body);
            assert!(
                diagnostics.as_slice().is_empty(),
                "wrapped d={depth}: {diagnostics:?}"
            );
            assert_eq!(roots, 1, "wrapped d={depth}");
            assert_eq!(probes, depth, "wrapped d={depth}: probes={probes}");
            assert_eq!(reads, 2 * depth, "wrapped d={depth}: reads={reads}");
        }
    }

    /// FN-4 and FN-14: nested pair callbacks across distinct lexical
    /// environments (chained outer formals, all outer formals captured at
    /// the leaf, top-down capture cascades, unread `let`/`var` bindings
    /// from formals, runtime `if`/`switch` branches, and nullable guards)
    /// keep bounded probe and body-read counts at depths 16 and 32.
    #[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
    #[test]
    fn nested_pair_callbacks_across_lexical_environments_keep_bounded_reads() {
        let pair_header = concat!(
            "const fn ap(f: const fn(i64) -> i64, x: i64) -> i64 => f(x) * 2\n",
            "fn ap(f: fn(i64) -> i64, x: i64) -> i64 => f(x) * 3\n",
            "fn later(n: i64) -> i64 { when { return n + 10 } }\n",
        );
        let null_header = concat!(
            "const fn ap(f: const fn(i64?) -> i64, x: i64?) -> i64 => f(x) * 2\n",
            "fn ap(f: fn(i64?) -> i64, x: i64?) -> i64 => f(x) * 3\n",
            "fn later(n: i64) -> i64 { when { return n + 10 } }\n",
        );
        for depth in [16usize, 32] {
            let formal_chain =
                (1..depth).fold("ap(fn(n0) => later(n0) + n1, 1)".to_string(), |acc, i| {
                    if i == depth - 1 {
                        format!("ap(fn(n{i}) => {acc}, 1)")
                    } else {
                        format!("ap(fn(n{i}) => n{} + {acc}, 1)", i + 1)
                    }
                });
            let sum_all = (0..depth)
                .map(|i| format!("n{i}"))
                .collect::<Vec<_>>()
                .join(" + ");
            let all_at_leaf = (1..depth).fold(
                format!("ap(fn(n0) => {sum_all} + later(n0), 1)"),
                |acc, i| format!("ap(fn(n{i}) => {acc}, 1)"),
            );
            let top_down_inner = (1..depth - 1)
                .fold(format!("ap(fn(n0) => {sum_all}, 1)"), |acc, i| {
                    format!("ap(fn(n{i}) => {acc}, 1)")
                });
            let top_down = format!("ap(fn(n{}) => {top_down_inner} + tick, 1)", depth - 1);
            let let_unused = (0..depth).fold("1".to_string(), |acc, i| {
                format!("ap(fn(n{i}) => {{ let v{i} = n{i} + 1\n later(v{i}) + {acc} }}, 1)")
            });
            let var_unused = (0..depth).fold("1".to_string(), |acc, i| {
                format!("ap(fn(n{i}) => {{ var v{i} = n{i} + 1\n later(v{i}) + {acc} }}, 1)")
            });
            let if_branch = (0..depth).fold("1".to_string(), |acc, i| {
                format!("ap(fn(n{i}) => if n{i} > 0 {{ later(n{i}) + {acc} }} else {{ 0 }}, 1)")
            });
            let switch_branch = (0..depth).fold("1".to_string(), |acc, i| {
                format!(
                    "ap(fn(n{i}) => {{ switch n{i} {{\n case 0: return 0\n default: return later(n{i}) + {acc}\n }} }}, 1)"
                )
            });
            let nullable_guard = (0..depth).fold("1".to_string(), |acc, i| {
                format!("ap(fn(n{i}) => if n{i} != null {{ later(n{i}) + {acc} }} else {{ 0 }}, 1)")
            });

            for (name, header, expr, max_probes, max_reads) in [
                ("formal_chain", pair_header, formal_chain, depth, 2 * depth),
                ("all_at_leaf", pair_header, all_at_leaf, depth, 2 * depth),
                ("top_down", pair_header, top_down, 2 * depth, 3 * depth),
                ("let_unused", pair_header, let_unused, depth, 2 * depth),
                ("var_unused", pair_header, var_unused, depth, 2 * depth),
                ("if_branch", pair_header, if_branch, depth, 2 * depth),
                (
                    "switch_branch",
                    pair_header,
                    switch_branch,
                    depth,
                    2 * depth,
                ),
                (
                    "nullable_guard",
                    null_header,
                    nullable_guard,
                    depth,
                    2 * depth,
                ),
            ] {
                let body = format!("{header}fn g(tick: i64) -> i64 => tick + {expr}\n");
                let (diagnostics, roots, probes, reads) = check_with_read_counts(&body);
                assert!(
                    diagnostics.as_slice().is_empty(),
                    "{name} d={depth}: {diagnostics:?}"
                );
                assert_eq!(roots, 1, "{name} d={depth}");
                assert!(
                    probes <= max_probes,
                    "{name} d={depth}: probes={probes} > {max_probes}"
                );
                assert!(
                    reads <= max_reads,
                    "{name} d={depth}: reads={reads} > {max_reads}"
                );
            }
        }
    }

    /// A pair whose callback takes its parameter type from the call.
    const PAIR_T: &str = concat!(
        "const fn ap<T>(f: const fn(T) -> T, x: T) -> T => f(x)\n",
        "fn ap<T>(f: fn(T) -> T, x: T) -> T => f(x)\n",
        "fn later(n: i64) -> i64 { when { return n + 10 } }\n",
    );

    /// Calls of `ap` nested `depth` deep, each in the pure callback of the
    /// one around it.
    fn pure_callbacks(depth: usize) -> String {
        let mut nested = "1".to_string();
        for i in 0..depth {
            nested = format!("ap(fn(n{i}) => n{i} + {nested}, 1)");
        }
        nested
    }

    /// FN-4 and FN-17: a small form of the nightly test below, for the
    /// ordinary set. A read of each callback again for every level around it
    /// passes this limit at depth 8 already (#4508).
    #[test]
    fn nested_generic_callbacks_keep_bounded_reads_at_depth_8() {
        let depth = 8;
        let expr = pure_callbacks(depth);
        let body = format!("{PAIR_T}fn g(tick: i64) -> i64 => tick + {expr}\n");
        let (diagnostics, _, probes, reads) = check_with_read_counts(&body);
        assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
        assert!(probes <= depth, "probes={probes} > {depth}");
        assert!(reads <= 3 * depth, "reads={reads} > {}", 3 * depth);
    }

    /// FN-4, GEN-5h: while the role of `ap` is probed, `Pair(first: n, second: 1)`
    /// is still read as the `Pair<T, f64>` of a temporal candidate: the `T` is
    /// the same in both, and the literal alone is widened. So the callback is
    /// known to be temporal.
    #[test]
    fn a_probed_callback_widens_a_literal_beside_an_undecided_type() {
        let body = concat!(
            "struct Pair<A, B> {\n    first: A\n    second: B\n}\n",
            "operator op<U, B>(a: U, b: B) -> U\n",
            "impl fn op<U>(a: U, b: Pair<U, f64>) -> U => a\n",
            "const fn ap<T>(f: const fn(T) -> T, x: T) -> T => f(x)\n",
            "fn ap<T>(f: fn(T) -> T, x: T) -> T => f(x)\n",
            "fn g(tick: i64) -> i64 =>\n",
            "    tick + ap(fn(n) => op(n, Pair(first: n, second: 1)), 1)\n",
        );
        let (diagnostics, ..) = check_with_read_counts(body);
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    }

    /// GEN-5, FN-17: `pick(n, "a")` is an `i64` alone and the type of `n` where
    /// a `Box` of that is expected. So the callback selects the temporal
    /// candidate of `op`, and `choose` its temporal definition, whether the type
    /// of `n` is written or inferred (#4579). The result tells which was taken.
    #[test]
    fn a_probed_callback_selects_as_one_with_its_type_written() {
        let header = concat!(
            "struct Box<A> {\n    value: A\n}\n",
            "operator pick<X, P, R>(x: X, tag: P) -> R\n",
            "impl const fn pick<X>(x: X, tag: str) -> i64 => 0\n",
            "impl const fn pick<X>(x: X, tag: str?) -> X => x\n",
            "operator op<U, B>(a: U, b: B) -> i64\n",
            "impl const fn op<U>(a: U, b: any) -> i64 => 1\n",
            "impl fn op<U>(a: U, b: Box<U>) -> i64 => 2\n",
            "const fn choose<T>(f: const fn(T) -> i64, x: T) -> i64 => f(x)\n",
            "fn choose<T>(f: fn(T) -> i64, x: T) -> str => \"temporal\"\n",
        );
        // With an `f64`, no integer literal is widened (GEN-5h.1).
        for (input, given) in [
            ("n: f64", "2.5"),
            ("n", "2.5"),
            ("n: str", "\"s\""),
            ("n", "\"s\""),
        ] {
            let call = format!("choose(fn({input}) => op(n, Box(value: pick(n, \"a\"))), {given})");
            let body = format!(
                "{header}fn g(tick: i64) -> str {{\n    let role: str = {call}\n    return role\n}}\n"
            );
            let (diagnostics, ..) = check_with_read_counts(&body);
            assert!(
                !diagnostics.has_errors(),
                "{input}, {given}: {diagnostics:?}"
            );
        }
    }

    /// GEN-5h, GEN-5l: `Box(value: pick(n, 0, "a"))` is a `Box<i64>` alone, and
    /// a `Box<f64>` where that is expected, with the `0` an `i64` in both. So
    /// R3 counts no literal, and no place widens it at R5: an `any` does, and
    /// what the other arguments prefer stands. Where they prefer neither the
    /// call is ambiguous, as no other rule orders candidates (GEN-5). So it is
    /// in a dictionary. A literal beside the call still counts (#4579).
    #[test]
    fn an_operator_call_in_a_constructor_is_no_widened_literal() {
        let header = concat!(
            "struct Box<A> {\n    value: A\n}\n",
            "struct Pair<A, B> {\n    first: A\n    second: B\n}\n",
            "operator pick<X, P, R>(x: X, step: i64, tag: P) -> R\n",
            "impl const fn pick<X>(x: X, step: i64, tag: str) -> i64 => step\n",
            "impl const fn pick<X>(x: X, step: i64, tag: str?) -> X => x\n",
            "operator side<B, C, D, R>(b: B, c: C, d: D) -> R\n",
        );
        let boxed = "Box(value: pick(n, 0, \"a\"))";
        let paired = "Pair(first: pick(n, 0, \"a\"), second: 1)";
        // Braces name a dictionary; brackets are a list below an `any` (GEN-5g).
        let keyed = "Box(value: {\"k\": pick(n, 0, \"a\")})";
        let literal = "Box(value: {\"k\": 1})";
        // Each argument, the types of the candidate that is selected and of the
        // other, and whether one is: neither is where the call is ambiguous.
        for (argument, [b, c, d], [other_b, other_c, other_d], told) in [
            (
                boxed,
                ["Box<f64>", "f64", "f64"],
                ["any", "f64", "f64"],
                true,
            ),
            (
                boxed,
                ["Box<f64>", "f64", "f64"],
                ["Box<i64>", "any", "f64"],
                true,
            ),
            (
                boxed,
                ["Box<i64>", "f64", "f64"],
                ["Box<f64>", "f64", "f64"],
                false,
            ),
            (
                boxed,
                ["Box<i64>", "any", "f64"],
                ["Box<f64>", "f64", "any"],
                false,
            ),
            (
                paired,
                ["Pair<f64, i64>", "f64", "f64"],
                ["any", "f64", "f64"],
                true,
            ),
            (
                paired,
                ["any", "f64", "f64"],
                ["Pair<f64, f64>", "f64", "f64"],
                true,
            ),
            (
                keyed,
                ["Box<dict<str, f64>>", "f64", "f64"],
                ["any", "f64", "f64"],
                true,
            ),
            (
                literal,
                ["any", "f64", "f64"],
                ["Box<dict<str, f64>>", "f64", "f64"],
                true,
            ),
        ] {
            let taken = format!("impl const fn side(b: {b}, c: {c}, d: {d}) -> str => \"taken\"\n");
            let other = format!(
                "impl const fn side(b: {other_b}, c: {other_c}, d: {other_d}) -> bool => false\n"
            );
            for candidates in [format!("{taken}{other}"), format!("{other}{taken}")] {
                let body = format!(
                    "{header}{candidates}const fn g(n: f64) -> str {{\n    \
                     let held = side({argument}, n, n)\n    return held\n}}\n"
                );
                let (diagnostics, ..) = check_with_read_counts(&body);
                let ambiguous = diagnostics.as_slice().iter().any(|found| {
                    found.code
                        == hgl_diagnostics::Code::Catalogued(crate::codes::OPERATOR_AMBIGUOUS)
                });
                assert!(
                    diagnostics.has_errors() != told && ambiguous != told,
                    "{argument}, {candidates}: {diagnostics:?}"
                );
            }
        }
    }

    /// FN-4 and FN-17: generic pair and non-pair callbacks with inferred
    /// parameter or result types keep bounded reads at depths 16 and 32.
    #[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
    #[test]
    fn nested_generic_callbacks_keep_bounded_reads() {
        let pair_r = concat!(
            "const fn ap<R>(f: const fn(i64) -> R, x: i64) -> R => f(x)\n",
            "fn ap<R>(f: fn(i64) -> R, x: i64) -> R => f(x)\n",
            "fn later(n: i64) -> i64 { when { return n + 10 } }\n",
        );
        let pair_tr = concat!(
            "const fn ap<T,R>(f: const fn(T) -> R, x: T) -> R => f(x)\n",
            "fn ap<T,R>(f: fn(T) -> R, x: T) -> R => f(x)\n",
            "fn later(n: i64) -> i64 { when { return n + 10 } }\n",
        );
        let nonpair_r = concat!(
            "fn ap<R>(f: fn(i64) -> R, x: i64) -> R => f(x)\n",
            "fn later(n: i64) -> i64 { when { return n + 10 } }\n",
        );
        for depth in [16usize, 32] {
            let later = (0..depth).fold("1".to_string(), |acc, i| {
                format!("ap(fn(n{i}) => later(n{i}) + {acc}, 1)")
            });
            let pure = pure_callbacks(depth);
            let blocked = (0..depth).fold("1".to_string(), |inner, i| {
                format!("ap(fn(n{i}) => later(n{i}) + {inner}, {{ 1 }})")
            });
            let blocked_first = (0..depth).fold("1".to_string(), |inner, i| {
                format!("ap(x: {{ 1 }}, f: fn(n{i}) => n{i} + {inner})")
            });
            for (name, header, expr, max_probes, max_reads) in [
                ("pair_r", pair_r, &later, depth, 2 * depth),
                ("pair_t", PAIR_T, &later, depth, 2 * depth),
                ("pure_pair_r", pair_r, &pure, depth, 3 * depth),
                ("pure_pair_t", PAIR_T, &pure, depth, 3 * depth),
                ("nonpair_r", nonpair_r, &later, 0, depth),
                ("later_block", pair_tr, &blocked, depth, 2 * depth),
                ("earlier_block", pair_tr, &blocked_first, depth, 3 * depth),
            ] {
                let body = format!("{header}fn g(tick: i64) -> i64 => tick + {expr}\n");
                let (diagnostics, _, probes, reads) = check_with_read_counts(&body);
                assert!(
                    diagnostics.as_slice().is_empty(),
                    "{name} d={depth}: {diagnostics:?}"
                );
                assert!(
                    probes <= max_probes,
                    "{name} d={depth}: probes={probes} > {max_probes}"
                );
                assert!(
                    reads <= max_reads,
                    "{name} d={depth}: reads={reads} > {max_reads}"
                );
            }
        }
    }

    /// FN-17, EXPR-5 (#821, #1039): an anonymous function given to an
    /// operator is read under the call's template and again where the
    /// call is committed. Its reading is kept by node, template and the
    /// state it is read in, so each body nested that way is read once,
    /// however deep: the work is linear in the nesting, not doubled at
    /// each level. The same holds through a plain generic function. A
    /// callback with no result is read at most twice for each level: to
    /// learn that it has none, and then as a function with none.
    #[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
    #[test]
    fn nested_operator_callbacks_read_each_body_once() {
        let operator = concat!(
            "operator visit<R>(f: fn(i64) -> R, a: i64) -> R\n",
            "impl fn visit<R>(f: fn(i64) -> R, a: i64) -> R => f(a)\n",
        );
        let function = "fn visit<R>(f: fn(i64) -> R, a: i64) -> R => f(a)\n";
        let nested = |depth: usize, leaf: &str| {
            (1..=depth).rev().fold(leaf.to_string(), |inner, level| {
                let input = if level == 1 {
                    "count".to_string()
                } else {
                    format!("x{}", level - 1)
                };
                format!("visit(fn(x{level}) => {inner}, {input})")
            })
        };
        for depth in [1usize, 8, 19, 32] {
            for (name, header) in [("operator", operator), ("function", function)] {
                let valued = nested(depth, &format!("x{depth} + 1"));
                let body = format!("{header}fn d(count: i64) -> i64 => {valued}\n");
                let (diagnostics, _, _, reads) = check_with_read_counts(&body);
                assert!(
                    diagnostics.as_slice().is_empty(),
                    "{name} d={depth}: {diagnostics:?}"
                );
                assert_eq!(reads, depth, "{name} d={depth}");

                let resultless = nested(depth, &format!("record(x{depth})"));
                let body = format!(
                    "{header}fn record(value: i64) {{}}\nfn d(count: i64) {{ {resultless} }}\n"
                );
                let (diagnostics, _, _, reads) = check_with_read_counts(&body);
                assert!(
                    diagnostics.as_slice().is_empty(),
                    "{name} none d={depth}: {diagnostics:?}"
                );
                assert!(reads <= 2 * depth, "{name} none d={depth}: reads={reads}");
            }
        }
    }

    /// FN-4: a non-callback block operand that discards a temporal pair call
    /// and yields an ordinary tail value still selects the outer value overload.
    #[test]
    fn pair_operand_block_discarding_temporal_pair_stays_value() {
        let (diagnostics, _, _, _) = check_with_read_counts(concat!(
            "fn later(n: i64) -> i64 { when { return n + 10 } }\n",
            "const fn tag(x: i64) -> i64 => x + 10\n",
            "fn tag(x: i64) -> str => \"temporal\"\n",
            "const fn ap(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
            "fn ap(f: fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
            "fn g(tick: i64) -> i64 {\n",
            "    let value: i64 = tag({ let unused = ap(fn(n) => later(n), 1)\n 5 })\n",
            "    return tick + value\n",
            "}\n",
        ));
        assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
    }

    /// FN-4 and FN-17: probing an outer pair callback that enters a value
    /// callback calling an inner pair with a captured connection preserves the
    /// connection capture so the outer pair selects its temporal overload.
    #[test]
    fn value_callback_pair_preserves_captured_connection() {
        let (diagnostics, _, _, _) = check_with_read_counts(concat!(
            "const fn doubled(x: i64) -> i64 => x * 2\n",
            "fn doubled(x: i64) -> i64 => x * 3\n",
            "const fn gdoubled<T>(x: T) -> T => x\n",
            "fn gdoubled<T>(x: T) -> T => x\n",
            "const fn pair_const_cb(f: const fn(i64) -> i64, x: i64) -> i64 => f(x) * 2\n",
            "fn pair_const_cb(f: const fn(i64) -> i64, x: i64) -> i64 => f(x) * 3\n",
            "const fn apply_value(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
            "const fn choose(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
            "fn choose(f: fn(i64) -> i64, x: i64) -> str => \"temporal\"\n",
            "fn g(tick: i64) -> str {\n",
            "    let a: str = choose(fn(n) => apply_value(fn(k) => doubled(tick), n), 1)\n",
            "    let b: str = choose(fn(n) => apply_value(fn(k) => gdoubled(tick), n), 1)\n",
            "    let c: str = choose(fn(n) => pair_const_cb(fn(k) => tick, n), 1)\n",
            "    return a\n",
            "}\n",
        ));
        assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
    }

    /// FN-4: a lexical local whose type changes between an outer callback's
    /// probe and committed read still invalidates the inner pair's memo.
    #[test]
    fn phased_pairs_invalidate_when_lexical_local_type_changes() {
        let (diagnostics, roots, probes) = check_with_phase_count(
            "const fn pick(value: i64) -> i64 => value
             fn pick(value: i64) -> str => \"s\"
             const fn quote(price: const fn(i64) -> i64, quantity: i64) -> i64 => price(quantity)
             fn quote(price: fn(i64) -> i64, quantity: i64) -> i64 => price(quantity)
             const fn accept(x: i64) -> i64 => x
             fn accept(x: str) -> i64 => 1
             fn receipt(rate: i64) -> i64 =>
                 quote(fn(quantity) => { let v = pick(quantity)\n rate + accept(v) }, 2)",
        );
        assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
        // `pick(quantity)` and `accept(v)` each re-probe once when `quantity`
        // flips from `Value` (probe) to `Connection` (commit, changing `v: i64 -> str`).
        assert_eq!((roots, probes), (1, 5));
    }
}

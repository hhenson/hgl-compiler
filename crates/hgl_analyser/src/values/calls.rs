//! The call of one function: the first reading of its arguments and
//! generics against its signature (FN-4, EXPR-2, GEN-2), and the helpers
//! that more than one part of it uses. Part of the typing pass
//! ([`super`]); [`super::call_reads`] reads what the callee names and
//! comes here, and a call of an operator is read in [`super::operators`].
//!
//! The rest is in the modules below: `positions` checks the types that a
//! call binds in ordinary positions, `unstated` the laws and defaults
//! that a call does not state, `construction` reads the construction of a
//! struct (TYPE-5), and `settling` holds what a graph settles later (FN-3).

mod construction;
mod positions;
mod settling;
mod unstated;

pub(super) use construction::unresolved_construction;

use super::held::null_is_omission;
use super::shared_packs::{contextual_inputs, forwards_caller_pack, is_pack, packed_value_pattern};
use crate::body::TokenSite;
use crate::declared::MemberTypes;
use crate::layout_queries::LayoutChecks;
use crate::substitution::Specialization;
use crate::values::SourceUse;
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use std::collections::HashSet;

use hgl_diagnostics::{Category, Location};
use hgl_source::Span;

use super::dependent_packs::{PackTypes, dependent_slot};
use super::fit::{display_sized_type, no_context, open, placed, unsized_at_sized_pattern, whole};
use super::held::trace_input_type;
use super::inference::{
    ExplicitGenerics, Inferred, Places, generic_value_place, has_tuple_equation, infer_from_place,
    mentions, pack_bounds, partial_bindings, tuple_pack_bindings,
};
use super::requests::PlaceBinding;
use super::slots::{Slot, Takes, must_be_given, present, takes_any_size};
use super::unification::{
    TupleSplit, atomic_result_input, bare_parameter, expanded_pack, mentions_any,
    tuple_pack_cardinality, tuple_split, type_pack, whole_parameter,
};
use super::{Read, Typer};
use crate::declared::{
    bind_result, names_parameter, substitute_with_packs, substitute_within, with_open_deltas,
};
use crate::hir::{self, Callee, Expr, ExprKind, Form, ValueCategory};
use crate::program::{Binding, DeclarationKind, Program, Role};
use crate::services::{callable_value_patterns, inferred_value_place};
use crate::types::{
    Argument, CallArguments, Constant, ConstantValue, Detail, GenericKind, GenericParameter,
    Parameter, Signature, Type,
};
use crate::{codes, error};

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
    /// True where a resolved type is disallowed by a signature position, or an
    /// index in the `requires` is outside its tuple.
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
        use super::arguments::SpreadCheck;
        let (result, check) = self.spread_receiver(list, unit, declaration, None);
        let reported = self.results.diagnostics.len();
        let keys = self.deferred_key_mark();
        let call = self.defer_pack_call_with(
            list,
            result,
            expected,
            check != SpreadCheck::Names,
            |typer| {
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
            },
        )?;
        if self.results.diagnostics.len() == reported {
            let graph = self.modes.graph();
            let program = self.env.program;
            self.check_unreached_parameters(name, list, (module, declaration), || {
                if !graph {
                    return None;
                }
                // FN-4, TST-2: a private test helper cannot join another scope's pair.
                let declared = &program.modules[module].declarations;
                let named: Vec<_> = (0..declared.len())
                    .filter(|&index| {
                        declared[index].name == declared[declaration].name
                            && declared[index].test_owner == declared[declaration].test_owner
                    })
                    .collect();
                let (value, temporal) = function_pair(program, module, &named);
                match (value, temporal) {
                    (Some(v), Some(t)) => Some(if v == declaration { t } else { v }),
                    _ => None,
                }
            });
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
        let unit = &program.modules[module];
        let Some(Detail::Callable(signature)) = unit.details.get(declaration) else {
            return self.unread_call(list);
        };
        if self.declined_expansion((module, declaration), given) {
            return self.unread_call(list);
        }
        let braces_only = dependent_slot(unit, signature).is_some();
        let computed = self.pending_spread(list, braces_only);
        let callee = &unit.declarations[declaration];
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

        let value_names = generic_value_names(generics);
        let reported = self.results.diagnostics.len();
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
                // GEN-2b.6, GEN-7: fitting a tuple can fill its outer type
                // even though a nested input can still widen this binding.
                read.unknown = true;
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
        // GEN-8 (#5188): a parameter that no input names is open all the same,
        // where each argument with a fault inside still has a type.
        let open = leaves_an_unnamed_parameter(call.signature, &read.read.found);
        if judgement.invalid_positions
            || read.read.unknown
                && read.read.arguments.iter().any(|argument| {
                    self.flow.reads_rejected_local(&argument.value)
                        || !(open && whole(&argument.value.ty))
                            && self.results.diagnostics.as_slice().iter().any(|report| {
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
    /// parameter independent of the result is reported here: the `N` of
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
        // GEN-8d: the result can settle another parameter indirectly,
        // by an equality or a chain of defaults. An unrelated cycle
        // still rejects here, even in a waiting place.
        let mut waiting = unstated.waiting.clone();
        if place_unknown && let Some(result) = &signature.result {
            let roots: Vec<_> = generics
                .iter()
                .enumerate()
                .filter_map(|(index, generic)| {
                    (found[index].is_none() && mentions(result, &[generic.at])).then_some(index)
                })
                .collect();
            if !roots.is_empty() {
                let declaration = &self.env.program.modules[callee.0].declarations[callee.1];
                let bound: Vec<_> = found.iter().map(Option::is_some).collect();
                let mut possible = bound.clone();
                for &index in &roots {
                    possible[index] = true;
                }
                let sources = self.binding_sources(
                    declaration,
                    generics,
                    (&bound, &bound),
                    found,
                    &packs.known,
                );
                // GEN-18b.5: a later result can settle a parameter that
                // reads a law only if the law analysis allowed it to wait.
                // Following result dependencies alone treats an unstated
                // law default as having no missing generic inputs.
                waiting.extend(
                    self.waiting_from_sources(call, (&bound, &roots), possible, sources)
                        .waiting
                        .into_iter()
                        .filter(|index| !unstated.left.contains(index)),
                );
            }
        }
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
            // GEN-8d: a law or result dependency can still settle.
            .filter(|(index, _)| !waiting.contains(index))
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
        // EXPR-7: an index that this call puts outside a tuple selects no
        // type. What it leaves unresolved follows from that (ERR-9).
        if judged && let Some(report) = self.outside_written_tuple(at, callee, generics, found) {
            if let Some(report) = report {
                self.results.diagnostics.emit(report);
            }
            return Judgement {
                judged,
                resolved: unresolved.is_empty(),
                reports_unresolved: false,
                invalid_positions: true,
            };
        }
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
            let mut laws = self.unstated_defaults(callee, signature, arguments, &without);
            let missing: Vec<_> = without
                .iter()
                .map(|&i| &generics[i])
                .filter(|g| matches!(g.kind, GenericKind::Plain | GenericKind::Type))
                .map(|g| g.at)
                .collect();
            laws.extend(super::quantifiers::unresolved_choices(
                self.env.program,
                &self.env.program.modules[callee.0].declarations[callee.1],
                &missing,
            ));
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
            let open = substitute_within(pattern, &map);
            if self.open_delta_refuses(&open, &argument.value, &actual) {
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
}

/// GEN-8: true where the call has a type parameter still open that none of its
/// inputs names. What the arguments come to cannot say what that parameter is,
/// so the call reports it once the others have settled.
fn leaves_an_unnamed_parameter(signature: &Signature, found: &[Option<Argument>]) -> bool {
    signature
        .generics
        .iter()
        .zip(found)
        .any(|(generic, found)| {
            found.is_none()
                && matches!(generic.kind, GenericKind::Plain | GenericKind::Type)
                && !signature
                    .parameters
                    .iter()
                    .any(|parameter| mentions(&parameter.ty, &[generic.at]))
        })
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

/// GEN-8: named arguments may supply the callee's generic value parameters.
fn generic_value_names(generics: &[GenericParameter]) -> Vec<&str> {
    generics
        .iter()
        .filter(|generic| matches!(generic.kind, GenericKind::Value(_)))
        .map(|generic| generic.name.as_str())
        .collect()
}

/// FN-17: captures use slots beyond the declared parameters.
fn written_input(signature: &Signature, argument: &hir::Argument) -> bool {
    argument
        .parameter
        .is_none_or(|slot| slot < signature.parameters.len())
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

/// The value a function call gives the parameter `parameter` of its callee.
fn given_value(arguments: &[hir::Argument], parameter: usize) -> Option<&Expr> {
    arguments
        .iter()
        .find(|argument| argument.parameter == Some(parameter))
        .map(|argument| &argument.value)
}

#[cfg(test)]
pub(crate) mod tests;

//! What a call's generic parameters stand for: the generic arguments the
//! call writes, the generic values it names, and what its arguments say
//! of the rest (GEN-2, GEN-8, GEN-12, GEN-13). Part of the typing pass
//! ([`super`]).

mod call_packs;
mod generic_values;
mod packs;
mod placing;

pub(super) use self::generic_values::spreads;
use self::packs::pack_bindings;
use super::unification::{
    MayBind, bare_parameter, expanded_pack, infer, infer_allowed, infer_callback_parts,
    infer_key_parts, infer_whole_packs, key_mentions, tuple_pack_cardinality, type_pack,
    value_position, whole_parameter,
};
pub(super) use super::unification::{
    has_tuple_equation, infer_equations, infer_from_place, pack_bounds, revisit_tuple_inputs,
    settle_tuple_inputs, tuple_pack_bindings,
};
use crate::body::terms::{Aggregate, CoreName, Head, Operand};
use crate::body::{OwnerId, Term, TokenSite};
use crate::substitution::Specialization;
use crate::values::SourceUse;
use crate::values::operands::SourceOperands;
use crate::values::written::OperandUses;
use easy_ext::ext;
use hgl_diagnostics::{Category, Location, Severity};
use std::borrow::Cow;
use std::collections::HashSet;

use super::candidates::{is_integer_written, reads_open_value, reads_type, typed_by_place};
use super::dependent_packs::{PackTypes, names_pack, pack_and_callback};
use super::fit::{
    collected, entry_count, fixed_list_for_parameter, lacks_place, not_null, open, placed, whole,
};
use super::forms::Taken;
use super::held::{publications, trace_input_type, trace_pack_type};
use super::operands::{
    arguments_of, branch_has_tail, constant_text, contextual_leaf, field_needs_argument_place,
    generic_default, has_ordered_block, needs_argument_place, takes_its_type, ungrouped,
};
use super::requirements::Omitted;
use super::shared_packs::{
    adopt_decided_packs, may_supply, null_beside_typed_sibling, open_callback_places, open_pack,
    partial_packs, payload_of_pack, reopen, waiting_for_part, without_later_parts,
    without_partial_packs,
};
use super::slots::{Assigned, Slot, Takes, takes_any_size};
use super::typer::LiteralCalls;
use super::{Fact, Typer, Written};
use crate::constant::{Fault, NoDefault, Refused, Repeated, Unvalued};
pub(super) use crate::declared::mentions;
use crate::declared::{names_parameter, substitute_within};
use crate::hir::{self, BinaryOperator, Expr, ExprKind, UnaryOperator, ValueCategory};
use crate::program::{Binding, Declaration, DeclarationKind, LocalKind, Role};
use crate::services::{callable_value_pattern, callable_value_patterns, inferred_value_place};
use crate::signals::is_signal;
use crate::types::{
    Argument, CallArguments, Constant, ConstantValue, Detail, FunctionParameter, FunctionType,
    GenericKind, GenericParameter, NamedKind, Pack, Parameter, Scalar, Signature, Type,
};
use crate::{Program, codes, error};

/// Whether FN-17 needs a later input to complete the callback's template.
enum CallbackOrder {
    Read,
    Defer,
    Shared { index: usize, input: SourceUse },
}

/// GEN-13: substitute known generics into a value parameter's declared
/// type. An unresolved parameter leaves a hole in its place.
pub(super) fn generic_value_place(
    pattern: &Type,
    own: &[Location],
    found: &[Option<Argument>],
) -> Type {
    let hole = Argument::Type(Type::Hole);
    let map: Vec<_> = own
        .iter()
        .copied()
        .zip(found.iter().map(|value| value.as_ref().unwrap_or(&hole)))
        .collect();
    placed(substitute_within(pattern, &map), own)
}

impl<'a> Typer<'a> {
    /// FN-17 and GEN-2: the type of the function given can complete its
    /// receiving template, including a result the template leaves open.
    /// When `allow_reuse` is true and a clean anonymous callback's inferred
    /// signature already matches the resolved template, keep its typed HIR
    /// so the final argument pass does not reread the callback body.
    pub(super) fn infer_function_argument(
        &mut self,
        node: &SourceUse,
        pattern: &Type,
        generics: &[GenericParameter],
        found: &mut [Option<Argument>],
        allow_reuse: bool,
        widenable_by_later: &[bool],
    ) -> Option<Expr> {
        let hole = Argument::Type(Type::Hole);
        // The widths only shape the template: what decides a pack is the
        // type the function given turns out to have.
        let known = self.callback_widths(node, pattern, generics, found);
        let Type::Function(mut template) = self.callback_template(pattern, generics, &known) else {
            return None;
        };
        open_callback_places(pattern, generics, &known, &mut template);
        let reported = self.results.diagnostics.len();
        let mark = self.mark();
        let fn_node = node.ungrouped();
        let can_reuse =
            allow_reuse
                && fn_node.lambda()
                && template.named_pack.is_none()
                && !generics.iter().any(|g| {
                    matches!(g.kind, GenericKind::Pack { .. }) && mentions(pattern, &[g.at])
                })
                && !generics
                    .iter()
                    .zip(found.iter())
                    .enumerate()
                    .any(|(i, (generic, value))| {
                        widenable_by_later.get(i).copied().unwrap_or(false)
                            && may_widen(value)
                            && mentions(pattern, &[generic.at])
                    })
                && self.anonymous_parameters(&fn_node).iter().enumerate().all(
                    |(i, (_, written))| {
                        written.as_ref().is_some_and(whole)
                            || template.parameters.get(i).is_some_and(|p| whole(p.ty()))
                    },
                );
        let actual = self.function_argument(node, &template);
        infer_whole_packs(pattern, &actual.ty, generics, found);
        let reusable = can_reuse
            && self.results.diagnostics.len() == reported
            && matches!(actual.kind, hir::ExprKind::StaticCallable(_))
            && whole(&actual.ty)
            && {
                let resolved_map: Vec<_> = generics
                    .iter()
                    .zip(found.iter())
                    .map(|(generic, value)| (generic.at, value.as_ref().unwrap_or(&hole)))
                    .collect();
                match (substitute_within(pattern, &resolved_map), &actual.ty) {
                    (Type::Function(expected_fn), Type::Function(actual_fn)) => {
                        expected_fn.value == actual_fn.value
                            && expected_fn.named_pack == actual_fn.named_pack
                            && expected_fn.reference == actual_fn.reference
                            && expected_fn.result == actual_fn.result
                            && expected_fn.parameters.len() == actual_fn.parameters.len()
                            && expected_fn
                                .parameters
                                .iter()
                                .zip(&actual_fn.parameters)
                                .all(|(expected, actual)| expected.ty() == actual.ty())
                    }
                    _ => false,
                }
            };
        if reusable {
            Some(actual)
        } else {
            self.take_back(mark, false);
            None
        }
    }

    /// ERR-2, FN-17: what is known where a retained argument is written, for
    /// its replay in the instance (GEN-7).
    fn argument_facts(&self) -> Vec<hir::ArgumentFact> {
        self.flow
            .present()
            .iter()
            .filter_map(|fact| match fact {
                Fact::Present(local) => {
                    Some(hir::ArgumentFact::Present(self.flow.locals()[*local].at))
                }
                Fact::Valid(local) => Some(hir::ArgumentFact::Valid(self.flow.locals()[*local].at)),
                Fact::Success(local) => {
                    Some(hir::ArgumentFact::Success(self.flow.locals()[*local].at))
                }
                Fact::Failure(local) => {
                    Some(hir::ArgumentFact::Failure(self.flow.locals()[*local].at))
                }
                // EXPR-34.8: preserve a plain connection's proof on replay.
                Fact::Struct(local, ty) => Some(hir::ArgumentFact::Struct(
                    self.flow.locals()[*local].at,
                    ty.clone(),
                )),
                // Child reads consume these only in hooks
                // (TIME-1); replay is graph composition.
                Fact::AllValid(_)
                | Fact::ChildValid(_)
                | Fact::ChildAdmitted(_)
                | Fact::DeferredChildGuard { .. }
                | Fact::DeferredPackGuard { .. } => None,
            })
            .collect()
    }

    /// GEN-2b (item 4), GEN-17: a partial tuple before a callback decided
    /// nothing, so the callback has its own turn at each pack that tuple
    /// left open. True where it decides them, which `found` then holds.
    fn callback_decides_packs(
        &mut self,
        node: &SourceUse,
        pattern: &Type,
        (generics, found): (&[GenericParameter], &mut Vec<Option<Argument>>),
        pending: &HashSet<Location>,
        widenable_by_later: &[bool],
    ) -> bool {
        let Some(opened) = without_partial_packs(pattern, generics, found, pending) else {
            return false;
        };
        if !self.may_reread() {
            return false;
        }
        let mut trial = opened.clone();
        self.infer_function_argument(
            node,
            pattern,
            generics,
            &mut trial,
            false,
            widenable_by_later,
        );
        adopt_decided_packs(found, &opened, trial)
    }

    /// FN-17 and GEN-2: a later argument may supply an unwritten input.
    /// An annotation or a result competing with later evidence must still
    /// be considered at the callback's declared position.
    fn callback_order(
        &mut self,
        node: &SourceUse,
        pattern: &Type,
        (generics, found): (&[GenericParameter], &[Option<Argument>]),
        (later_positions, assigned, patterns): (&[usize], &[Assigned], &[&Type]),
    ) -> CallbackOrder {
        let fn_node = node.ungrouped();
        if !fn_node.lambda() {
            return CallbackOrder::Read;
        }
        let Type::Function(fn_pattern) = pattern else {
            return CallbackOrder::Read;
        };
        if fn_pattern.named_pack.is_some() {
            return CallbackOrder::Read;
        }
        let unfound: Vec<Location> = generics
            .iter()
            .zip(found)
            .filter(|(_, value)| value.is_none())
            .map(|(generic, _)| generic.at)
            .collect();
        let mark = self.mark();
        let params = self.anonymous_parameters(&fn_node);
        self.take_back(mark, false);
        if params.iter().any(|(_, written)| written.is_some()) {
            return CallbackOrder::Read;
        }
        let needed: Vec<_> = unfound
            .iter()
            .copied()
            .filter(|at| {
                fn_pattern
                    .parameters
                    .iter()
                    .any(|param| mentions(param.ty(), &[*at]))
            })
            .collect();
        if needed.is_empty() {
            return CallbackOrder::Read;
        }
        let mut supplied = later_positions
            .iter()
            .filter_map(|&position| Some((patterns[assigned[position].slot?], position)));
        let Some((input_pattern, position)) = supplied.clone().find(|(pattern, position)| {
            !matches!(pattern, Type::Function(_))
                && !takes_its_type(&assigned[*position].value)
                && mentions(pattern, &needed)
        }) else {
            return CallbackOrder::Read;
        };
        let Some(result) = &fn_pattern.result else {
            return CallbackOrder::Defer;
        };
        let result_generics: Vec<_> = unfound
            .into_iter()
            .filter(|at| mentions(result, &[*at]))
            .collect();
        // Written generic value arguments can supply their parameter's type
        // before the deferred callback is read.
        if generics.iter().any(|generic| {
            matches!(&generic.kind, GenericKind::Value(ty) if mentions(ty, &result_generics))
        }) {
            return CallbackOrder::Read;
        }
        let Some((_, first_competitor)) =
            supplied.find(|(pattern, _)| mentions(pattern, &result_generics))
        else {
            return CallbackOrder::Defer;
        };
        let input = &assigned[position];
        if position == first_competitor
            && result == input_pattern
            && input.forwarded.is_none()
            && input.pack.is_none()
            && let Some(index) = bare_parameter(input_pattern, generics)
            && !generics
                .iter()
                .enumerate()
                .any(|(other, generic)| other != index && mentions(pattern, &[generic.at]))
        {
            return CallbackOrder::Shared {
                index,
                input: input.value.clone(),
            };
        }
        CallbackOrder::Read
    }

    /// For `fn(T) -> T`, a later argument can supply the input type, but
    /// cannot preempt the callback's own result. Read the result without an
    /// expected type. Keep the reading only when both pieces of evidence
    /// agree; otherwise the normal declaration-order inference decides.
    fn shared_callback_input(
        &mut self,
        node: &SourceUse,
        pattern: &Type,
        generics: &[GenericParameter],
        found: &[Option<Argument>],
        index: usize,
        input: &SourceUse,
    ) -> Option<(Argument, Expr)> {
        // Looking ahead must not recursively type another call or change
        // flow state before its written position.
        let atom = input.ungrouped();
        if !(atom.literal() || atom.is_name()) && !(atom.block() && !has_ordered_block(&atom)) {
            return None;
        }
        if !self.may_reread() {
            return None;
        }
        let mark = self.mark();
        let value = self.read_source(input, None);
        if !self.take_back(mark, false) || !matches!(value.ty, Type::Scalar(_)) {
            return None;
        }
        let hint = Argument::Type(value.ty.clone());
        let hole = Argument::Type(Type::Hole);
        let map: Vec<_> = generics
            .iter()
            .zip(found)
            .enumerate()
            .map(|(position, (generic, bound))| {
                (
                    generic.at,
                    if position == index {
                        &hint
                    } else {
                        bound.as_ref().unwrap_or(&hole)
                    },
                )
            })
            .collect();
        let Type::Function(mut template) = substitute_within(pattern, &map) else {
            return None;
        };
        if !template.parameters.iter().all(|input| whole(input.ty())) {
            return None;
        }
        template.result = Some(Type::Hole);
        let mark = self.mark();
        let reported = self.results.diagnostics.len();
        let callback = self.function_argument(node, &template);
        if self.results.diagnostics.len() == reported
            && matches!(&callback.ty, Type::Function(actual) if actual.result.as_ref() == Some(&value.ty))
        {
            Some((hint, callback))
        } else {
            self.take_back(mark, false);
            None
        }
    }

    /// What a partly resolved parameter learns from an argument. Keep
    /// already resolved parts of the parameter's type (GEN-12), but
    /// leave its other parts open. For `list<T>` given a
    /// `result<list<i64>, error>`, ERR-15 gives the list, whose elements
    /// decide `T`. A bare unresolved `T` takes the whole result unless
    /// the requested output requires that parameter's payload (GEN-2).
    pub(super) fn inference_input<'t>(
        &self,
        pattern: &Type,
        actual: &'t Type,
        generics: &[GenericParameter],
        found: &[Option<Argument>],
        result_fallback: Option<(&Type, &'t Type)>,
    ) -> &'t Type {
        let payload = match actual {
            Type::Result { value, .. } | Type::Nullable(value) => value,
            _ => return actual,
        };
        if let Some((result, requested)) = result_fallback
            && pattern == result
            && !matches!(requested, Type::Nullable(_))
            && matches!(actual, Type::Result { .. })
            && let Some(index) = bare_parameter(pattern, generics)
            && found[index].is_none()
            && self.taken(requested, actual).is_some()
        {
            // `wrap<T>(value: T) -> result<T, error>` at an `i64`
            // place takes the value of a `result<i64, error>`. Binding
            // T to the whole input would produce a nested result.
            return requested;
        }
        let hole = Argument::Type(Type::Hole);
        let unknown_constant = Argument::Constant(Constant {
            text: String::new(),
            value: ConstantValue::Unknown,
        });
        let map: Vec<(Location, &Argument)> = generics
            .iter()
            .zip(found)
            .map(|(generic, argument)| {
                let unknown = match generic.kind {
                    GenericKind::Value(_) => &unknown_constant,
                    _ => &hole,
                };
                (generic.at, argument.as_ref().unwrap_or(unknown))
            })
            .collect();
        let expected = substitute_within(pattern, &map);
        match self.taken(&expected, actual) {
            Some(Taken::ValueRead) => match payload.as_ref() {
                Type::Nullable(inner) => inner,
                _ => unreachable!("ValueRead requires a nullable success"),
            },
            Some(_) => payload,
            None => actual,
        }
    }

    /// GEN-2d, GEN-13: apply the defaults left after inference. A graph
    /// can do this at the settled call without rereading written values.
    pub(super) fn generic_defaults(
        &mut self,
        at: Location,
        declaration: &Declaration,
        generics: &[GenericParameter],
        defaulted: &[usize],
        found: &mut [Option<Argument>],
    ) {
        let own: Vec<_> = generics.iter().map(|generic| generic.at).collect();
        let before_reports = self.results.diagnostics.len();
        // GEN-2d, GEN-13: a provisional value used to place arguments
        // may still need conversion (EXPR-5). Rebuild ordinary defaults
        // from their fitted dependencies, keeping callback laws (GEN-18).
        // A graph may not have a whole place yet. Preserve the provisional
        // arguments for instance replay and for recovery after a mismatch.
        let mut provisional = Vec::new();
        for &index in defaulted {
            if let Some(default) = generic_default(self.env.program, declaration, &generics[index])
                && crate::laws::predicate(default.body(), default.used).is_none()
                && let Some(argument) = found[index].take()
            {
                provisional.push((index, argument));
            }
        }
        'fit: loop {
            let mut changed = false;
            for &index in defaulted {
                if found[index].is_some() {
                    continue;
                }
                let generic = &generics[index];
                let GenericKind::Value(declared) = &generic.kind else {
                    continue;
                };
                let Some(default) = generic_default(self.env.program, declaration, generic) else {
                    continue;
                };
                // GEN-18 is evaluated against the static function argument
                // by the call reader, rather than by the cold constant reader.
                if crate::laws::predicate(default.body(), default.used).is_some() {
                    continue;
                }
                // A default that is not of the type as it is declared is
                // reported there (`signatures`). One whose type names a
                // type parameter is of it for one call and not another: the
                // `2` of `<T, const fallback: T = 2>` is no `str`.
                let expected = generic_value_place(declared, &own, found);
                // LEX-12, GEN-2d.7: whatever the call gives, one that reads a
                // zoned datetime with no offset gives it no constant.
                let read = self.read_default(&default, declared, (&own, found));
                let bound = || {
                    (default.generic_reads(self.env.program)).all(|at| {
                        own.iter()
                            .position(|own| *own == at)
                            .is_none_or(|index| found[index].is_some())
                    })
                };
                let left_out = read.fault(&own, found, (self.env.program, &self.constants))
                    == Some(NoDefault::LeftOut);
                if whole(&expected) && (read.rejected_where_declared() || left_out && bound()) {
                    let text = constant_text(&default);
                    if left_out {
                        let report = NoDefault::LeftOut.report((&generic.name, &text), "call", at);
                        self.results.diagnostics.emit(report);
                    }
                    // What has been reported says nothing more (ERR-9).
                    found[index] = Some(Argument::Constant(Constant {
                        value: ConstantValue::Unknown,
                        text,
                    }));
                    changed = true;
                    continue;
                }
                let fitted = {
                    let given = known_arguments(generics, found, None);
                    self.unfit_default(&default, &expected, declared, (generics, &given))
                };
                match fitted {
                    Some(Ok(value)) => {
                        changed |= self.apply_fitted_default(
                            (at, declaration, generics, &own),
                            (index, &default, declared, &expected),
                            value,
                            found,
                        );
                    }
                    Some(Err(Misfit::Repeats(repeated))) => {
                        let failure = NoDefault::Repeats(repeated);
                        found[index] =
                            Some(self.refused_default(&generic.name, &default, failure, at));
                        changed = true;
                    }
                    Some(Err(Misfit::Type(described))) => {
                        let report = misfit_report(&generic.name, &described, &expected, at);
                        self.results.diagnostics.emit(report);
                        break 'fit;
                    }
                    None => {}
                }
            }
            if !changed || self.results.diagnostics.len() != before_reports {
                break;
            }
        }
        for (index, argument) in provisional {
            found[index].get_or_insert(argument);
        }
        if self.results.diagnostics.len() == before_reports {
            self.check_default_operators(at, declaration, generics, defaulted, found);
        }
    }

    /// EXPR-5, GEN-2d.7: records a fitted generic value default in `found`,
    /// reporting evaluation failures, unvalued settled defaults, or duplicate
    /// collection members. Returns whether `found[index]` was updated.
    fn apply_fitted_default(
        &mut self,
        (at, declaration, generics, own): (
            Location,
            &Declaration,
            &[GenericParameter],
            &[Location],
        ),
        (index, default, declared, expected): (usize, &SourceUse, &Type, &Type),
        value: ConstantValue,
        found: &mut [Option<Argument>],
    ) -> bool {
        let generic = &generics[index];
        // EXPR-9: the brackets of a `const x: T` are a set
        // where the call makes `T` one.
        self.warn_constant_brackets(default.view(), Some(expected));
        // The default as a value of the type the call
        // resolves (EXPR-5): the `f64` 2 where `T` is one.
        let constant = Constant {
            text: constant_text(default),
            value,
        };
        let places = (declared, expected);
        let given = (generics, &*found);
        let failure = self.fitted_default_failure(default, places, &constant, given);
        if let Some(failure) = failure {
            found[index] = Some(self.refused_default(&generic.name, default, failure, at));
            return true;
        }
        let Some(Argument::Constant(mut constant)) =
            defaulted_argument(self, (constant, default.owner), index, own, found)
        else {
            return false;
        };
        // GEN-2d.7: a settled default must give a compile-time
        // constant before the call's requirement is tested.
        if self.has_no_value(&constant.value, default.owner)
            && !crate::constant::has_deferred_type_query(&constant.value)
            && self.default_inputs_settled(default, declared, own, found)
        {
            let unvalued = (index, constant.text.as_str());
            self.report_unvalued_default(at, declaration, generics, unvalued, found);
            constant.value = ConstantValue::Unknown;
        }
        let repeats = self.normalize_default(default, &mut constant, expected);
        if !repeats.is_empty() && names_parameter(declared) {
            for repeated in repeats {
                let failure = NoDefault::Repeats(repeated);
                let _ = self.refused_default(&generic.name, default, failure, at);
            }
        }
        found[index] = Some(Argument::Constant(constant));
        true
    }

    /// GEN-8c, OPS-12: whether `value`, a settled default, is no compile-time
    /// constant: it is not worked out, or holds a comparison whose candidate
    /// this compiler does not evaluate. `writer` is what writes the default.
    fn has_no_value(&self, value: &ConstantValue, writer: OwnerId) -> bool {
        let program = self.env.program;
        let constants = self.constants.of_writer(program, writer);
        !crate::constant::worked_out(value)
            || crate::constant::unsettled_comparison(value, program, constants)
    }

    /// GEN-2d: why `default`, which comes to `constant` in the type `expected`
    /// that the call gives its parameter, declared of type `declared`, has no
    /// value for a call that has `found` for the parameters `generics`.
    fn fitted_default_failure(
        &self,
        default: &SourceUse,
        (declared, expected): (&Type, &Type),
        constant: &Constant,
        (generics, found): (&[GenericParameter], &[Option<Argument>]),
    ) -> Option<NoDefault> {
        let own: Vec<_> = generics.iter().map(|generic| generic.at).collect();
        let scope = known_arguments(generics, found, None);
        // UNIT-8: a default of a type the call decides was not judged where it
        // is declared.
        if names_parameter(declared)
            && (self.typed_default(default, Some(expected), (generics, &scope)))
                .is_ok_and(|read| read.evaluation_failed())
        {
            return Some(NoDefault::Fails);
        }
        let given = crate::constant::given_to(&own, found);
        let apart = self.constants.of_default(self.env.program, default.owner);
        let known = (
            self.env.program,
            apart
                .as_ref()
                .unwrap_or_else(|| self.constants_at(default.view())),
        );
        crate::constant::default_failure(
            &constant.value,
            &given,
            known,
            Some(crate::values::part_equalities::compare_constants),
        )
    }

    /// EXPR-6: a skipped operand can lack a constant value and still have a
    /// known type. Report an invalid operator before the fallback GEN-8 error.
    fn report_unvalued_default(
        &mut self,
        at: Location,
        declaration: &Declaration,
        generics: &[GenericParameter],
        (index, text): (usize, &str),
        found: &[Option<Argument>],
    ) {
        let before = self.results.diagnostics.len();
        self.check_default_operators(at, declaration, generics, &[index], found);
        // ERR-9: an operator that no call can give a candidate is reported
        // where the default is declared, and is why it has no value.
        let declared = || {
            let own: Vec<_> = generics.iter().map(|generic| generic.at).collect();
            let default = generic_default(self.env.program, declaration, &generics[index])?;
            let GenericKind::Value(ty) = &generics[index].kind else {
                return None;
            };
            let expected = generic_value_place(ty, &own, found);
            self.omitted_operator_error(&default, None, &expected, &own, found)
        };
        if self.results.diagnostics.len() == before && declared().is_none() {
            let report = NoDefault::Unknown.report((&generics[index].name, text), "call", at);
            self.results.diagnostics.emit(report);
        }
    }

    /// GEN-8: the declaration pass handles defaults independent of
    /// generics. Check the others once their argument types are known.
    fn check_default_operators(
        &mut self,
        at: Location,
        declaration: &Declaration,
        generics: &[GenericParameter],
        defaulted: &[usize],
        found: &[Option<Argument>],
    ) {
        for &index in defaulted {
            if let Some(report) =
                self.default_operator_report(at, declaration, generics, index, found)
            {
                self.results.diagnostics.emit(report);
                break;
            }
        }
    }

    /// GEN-13, EXPR-6: check a default at the call or request that supplies
    /// its operand types, retaining the operator site in the declaration.
    pub(super) fn default_operator_report(
        &self,
        at: Location,
        declaration: &Declaration,
        generics: &[GenericParameter],
        index: usize,
        found: &[Option<Argument>],
    ) -> Option<hgl_diagnostics::Diagnostic> {
        let generic = &generics[index];
        let GenericKind::Value(ty) = &generic.kind else {
            return None;
        };
        let default = generic_default(self.env.program, declaration, generic)?;
        let own: Vec<_> = generics.iter().map(|generic| generic.at).collect();
        let expected = generic_value_place(ty, &own, found);
        if !whole(&expected)
            || names_parameter(&expected)
            || !default.has_value_operator()
            || !(names_parameter(ty)
                || reads_open_value(self.env.program, generics, &default)
                || reads_type(self.env.program, generics, &default))
            || crate::laws::predicate(default.body(), default.used).is_some()
        {
            return None;
        }
        let mut report = self.omitted_operator_error(&default, Some(ty), &expected, &own, found)?;
        let site = report.primary;
        report.primary = at;
        let note = format!("operator in the default of `{}`", generic.name);
        Some(report.with_related(site, note))
    }

    /// GEN-13, EXPR-6: use the written operands, including any skipped
    /// by evaluation. The folded argument no longer records those reads.
    /// `declared` is the parameter's type as written, to leave out what is
    /// reported at the declaration; `None` gives that too.
    fn omitted_operator_error(
        &self,
        default: &SourceUse,
        declared: Option<&Type>,
        expected: &Type,
        own: &[Location],
        found: &[Option<Argument>],
    ) -> Option<hgl_diagnostics::Diagnostic> {
        if self.checking_defaults.contains(&default.at()) {
            return None;
        }
        let _apart = self.env.program.read_apart();
        let module = self.env.program.module_of(default.owner)?;
        let (index, owner) = module
            .declarations
            .iter()
            .enumerate()
            .find(|(_, item)| item.owner == Some(default.owner))?;
        let structure;
        let signature = match &module.details[index] {
            Detail::Callable(signature) => signature,
            Detail::Struct(read) => {
                structure = Signature::of_struct(read);
                &structure
            }
            _ => return None,
        };
        let map: Vec<_> = own
            .iter()
            .zip(found)
            .filter_map(|(&at, value)| Some((at, value.as_ref()?)))
            .collect();
        self.read_default_in_instance((module, owner, signature), default, &map, |reader| {
            let declaration = declared.map(|ty| (signature, ty));
            reader.default_operator_error(default, expected, declaration)
        })
    }

    /// Reports the call at `at`, which leaves the generic value parameter
    /// `name` to `default`, that has no value for it (GEN-2d). What is given
    /// back says nothing more (ERR-9).
    fn refused_default(
        &mut self,
        name: &str,
        default: &SourceUse,
        failure: NoDefault,
        at: Location,
    ) -> Argument {
        let text = constant_text(default);
        let report = failure.report((name, &text), "call", at);
        self.results.diagnostics.emit(report);
        Argument::Constant(Constant {
            text,
            value: ConstantValue::Unknown,
        })
    }

    /// GEN-2d.7: check the dependencies of the default and its place,
    /// even if folding lost an operand. A default independent of generics
    /// is checked where it is declared (GEN-2d.8).
    fn default_inputs_settled(
        &self,
        default: &SourceUse,
        declared: &Type,
        own: &[Location],
        found: &[Option<Argument>],
    ) -> bool {
        let type_reads = own.iter().copied().filter(|at| mentions(declared, &[*at]));
        if type_reads.clone().next().is_none()
            && default.generic_reads(self.env.program).next().is_none()
        {
            return false;
        }
        let given: Vec<_> = own
            .iter()
            .zip(found)
            .filter_map(|(&at, value)| Some((at, value.as_ref()?)))
            .collect();
        let reads = self.read_by_value(default, &given);
        let mut symbolic = own.to_vec();
        symbolic.extend(self.env.signature.generics.iter().map(|generic| generic.at));
        type_reads
            .chain(reads.into_iter().map(|(at, _)| at))
            .all(|at| {
                let Some(index) = own.iter().position(|own| *own == at) else {
                    return false;
                };
                match &found[index] {
                    Some(Argument::Constant(constant)) => {
                        !matches!(constant.value, ConstantValue::Unknown)
                            && !constant.value.names_one_of(&symbolic)
                            && !crate::constant::has_deferred_type_query(&constant.value)
                    }
                    Some(Argument::Type(ty)) => {
                        whole(ty)
                            && !mentions(ty, &symbolic)
                            && !crate::constant::type_has_deferred_query(ty)
                    }
                    _ => false,
                }
            })
    }

    /// The default `default` of a generic value parameter of
    /// `declaration`, declared of type `declared`, as a value of
    /// `resolved`, the type a call resolves the parameter to (GEN-13):
    /// `Ok` with it where it is one, and `Err` with what it is where it
    /// is of another type and of the one declared, or what it repeats in the
    /// type the call gives (EXPR-9). `None` where that is
    /// not known, and where it is not of the type declared whatever a call
    /// gives, which is reported where it is declared. `scope` has the parameters it can name
    /// and what the call gives them ([`Typer::typed_default`]).
    pub(super) fn unfit_default(
        &self,
        default: &SourceUse,
        resolved: &Type,
        declared: &Type,
        scope: (&[GenericParameter], &[(Location, &Argument)]),
    ) -> Option<Result<ConstantValue, Misfit>> {
        if !whole(resolved) {
            return None;
        }
        // An implied member is of no type but an enum, and of no enum
        // but one that has it (TYPE-7: "With no enum type expected,
        // `.member` rejects"): `.slow` where the call resolves `T` to an
        // `i64`, and `.medium` where it resolves it to a `Mode` with no
        // such member. Where the declared type names a parameter, it is
        // the call's to tell; otherwise it is reported where declared.
        let no_member = |fault: &Fault| matches!(fault, Fault::NoEnum | Fault::NoMember(..));
        let as_written = || -> Option<Result<ConstantValue, Misfit>> {
            let read = self.typed_default(default, None, scope).ok()?;
            Some(Err(Misfit::Type(crate::constant::described(&read))))
        };
        // One of a type that names no parameter is reported where declared.
        let repeats = |fault: &Fault| {
            let repeated = Repeated::of(fault).filter(|_| names_parameter(declared))?;
            Some(Err(Misfit::Repeats(repeated)))
        };
        // GEN-13, ERR-9: the declaration rejects a default that its own types
        // show to be of another one. In `<U, const x: U, const y: str = x>`
        // only the call says what `x` is, and so what `y` is given.
        let by_call = || {
            names_parameter(declared)
                || self
                    .typed_default(default, Some(declared), (scope.0, &[]))
                    .and_then(|read| crate::constant::fit(read, Some(declared), self.env.program))
                    .is_ok()
        };
        let read = match self.typed_default(default, Some(resolved), scope) {
            Ok(read) => read,
            Err(fault) if no_member(&fault) && names_parameter(declared) => return as_written(),
            // EXPR-9: an entry of an aggregate is held to its place as it is read.
            Err(Fault::Mismatch(_)) if by_call() => return as_written(),
            Err(fault) => return repeats(&fault),
        };
        match crate::constant::fit(read.clone(), Some(resolved), self.env.program) {
            Ok(value) => Some(Ok(value)),
            Err(Fault::Mismatch(_)) if by_call() => {
                Some(Err(Misfit::Type(crate::constant::described(&read))))
            }
            Err(fault) if no_member(&fault) && names_parameter(declared) => as_written(),
            Err(fault) => repeats(&fault),
        }
    }

    /// Read written generic arguments once, before any dependent readings.
    pub(super) fn reference_bindings(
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

    /// Separate explicitly written generic arguments from the types of
    /// a positional pack (GEN-8, GEN-14, and the owner's ruling on #336).
    /// Named packs get their types from the named arguments they capture.
    pub(super) fn explicit_generics(
        &mut self,
        name: &TokenSite,
        signature: &Signature,
        call: &SourceUse,
        given: Option<&CallArguments>,
    ) -> Option<ExplicitGenerics<'a>> {
        // GEN-8, GEN-14: the constructor arm, reference or replay still
        // holds the original inputs, even when the types were projected.
        let entries = call
            .view()
            .inputs()
            .iter()
            .filter(|input| input.role == crate::body::terms::Role::Generic)
            .map(|input| input.value);
        let mut entries = crate::read::call_entries(call.body(), entries);
        let sources: Vec<_> = given
            .into_iter()
            .flat_map(|given| &given.arguments)
            .map(|_| {
                let source = entries.next().map(|used| call.view().to(used).site());
                self.env.program.at_site(self.carried_site(source)?)
            })
            .collect();
        // FN-4/6: call_named has selected the role. Only that signature
        // determines whether a contextual Type argument denotes a type.
        let slots = signature.written_generics();
        let contextual = given
            .and_then(|given| self.contextual_type_arguments(given, signature, &slots, &sources));
        let given = contextual.as_ref().or(given);
        let generics = &signature.generics;
        let is_pack = |&index: &usize| matches!(generics[index].kind, GenericKind::Pack { .. });
        let first_pack = slots.iter().copied().find(is_pack);
        let fixed_slots: Vec<usize> = slots
            .iter()
            .copied()
            .take_while(|index| !is_pack(index))
            .collect();
        let fixed_count = fixed_slots.len();
        let positional = written_pack(signature, first_pack);
        let supplied = given.map(|given| given.arguments.as_slice());
        let prefix = supplied.map(|supplied| {
            if positional.is_some() {
                &supplied[..fixed_count.min(supplied.len())]
            } else {
                supplied
            }
        });
        let written: Vec<GenericParameter> = fixed_slots
            .iter()
            .map(|&index| generics[index].clone())
            .collect();
        let (read, mut faulty) =
            self.generic_arguments(name, &written, prefix, &sources, (signature, &fixed_slots))?;
        let mut fixed = vec![None; generics.len()];
        for (index, argument) in fixed_slots.into_iter().zip(read) {
            fixed[index] = argument;
        }
        faulty |= self.misforwarded(
            &name.text,
            generics,
            slots
                .iter()
                .copied()
                .zip(supplied.unwrap_or_default())
                .map(|(slot, (at, argument))| (slot, argument, move || *at)),
        );
        let mut pack = None;
        if let Some(index) = positional
            && let Some(types) = supplied.and_then(|supplied| supplied.get(fixed_count..))
            && !types.is_empty()
        {
            let types = types
                .iter()
                .map(|(at, argument)| match argument {
                    Argument::Type(ty) => {
                        let ty = self.resolve_deferred_in_type(*at, ty);
                        self.project_pack_pass_type(&ty, *at)
                    }
                    Argument::NoResult => {
                        faulty = true;
                        self.results
                            .diagnostics
                            .emit(super::absent_type_argument(*at));
                        Type::Unknown
                    }
                    Argument::Constant(_) => {
                        faulty = true;
                        self.results.diagnostics.emit(error(
                            Category::Type,
                            codes::GENERIC_ARGUMENT_KIND,
                            *at,
                            format!(
                                "the pack `{}` takes types, and this is a value",
                                generics[index].name
                            ),
                            "GEN-14",
                        ));
                        Type::Unknown
                    }
                })
                .collect();
            pack = Some(self.written_type_pack(index, types));
        }
        // GEN-7, GEN-8: what the declared body settled for the result of
        // this call is its argument in the instance, as if written there.
        // It is found by the whole call, a qualifier of its name included.
        if let Some((parameter, ty)) = self
            .env
            .inputs
            .settled_results
            .and_then(|settled| settled.get(&call.at()))
            && let Some(index) = generics.iter().position(|own| own.at == *parameter)
            && fixed[index].is_none()
        {
            fixed[index] = Some(Argument::Type(ty.clone()));
        }
        // TYPE-25.7: so is a key that the declared body passes on. An argument
        // `list<K>` has its parts no longer in the instance, being no key.
        let settled_keys = self.env.inputs.settled_keys;
        for (parameter, ty) in settled_keys
            .and_then(|settled| settled.get(&call.at()))
            .into_iter()
            .flatten()
        {
            if let Some(index) = generics.iter().position(|own| own.at == *parameter)
                && fixed[index].is_none()
            {
                fixed[index] = Some(Argument::Type(ty.clone()));
            }
        }
        Some(ExplicitGenerics {
            sources,
            fixed,
            faulty,
            pack,
        })
    }

    /// GEN-14, TYPE-18: only a paired name or a descriptor in a possible
    /// value slot needs another reading.
    fn needs_contextual_arguments<'s>(
        &self,
        given: &CallArguments,
        sources: &[Option<Written<'_>>],
        has_paired: bool,
        generic_at: impl Fn(usize) -> Option<&'s GenericParameter>,
    ) -> bool {
        given
            .arguments
            .iter()
            .enumerate()
            .any(|(index, (_, argument))| {
                (has_paired
                    && sources[index].is_some_and(|node| {
                        self.env
                            .program
                            .paired_default_name_of(node.owner, node.used)
                            .is_some()
                    }))
                    || *argument == Argument::Type(Type::TypeValue)
                        && generic_at(index).is_some_and(|generic| {
                            !matches!(generic.kind, GenericKind::Type | GenericKind::Pack { .. })
                        })
            })
    }

    /// GEN-14, TYPE-18: read the value interpretation of a deferred Type
    /// spelling only after the receiving callable's kind is known.
    fn contextual_type_arguments(
        &mut self,
        given: &CallArguments,
        signature: &Signature,
        slots: &[usize],
        sources: &[Option<Written<'_>>],
    ) -> Option<CallArguments> {
        // The parameter the written argument at `index` is given to.
        let generic_at = |index: usize| slots.get(index).map(|&slot| &signature.generics[slot]);
        let has_paired = self.env.module.has_paired_default_names();
        if !self.needs_contextual_arguments(given, sources, has_paired, generic_at) {
            return None;
        }
        let map: Vec<_> = slots
            .iter()
            .map(|&slot| signature.generics[slot].at)
            .zip(given.arguments.iter().map(|(_, argument)| argument))
            .collect();
        let mut given = given.clone();
        for (index, (at, argument)) in given.arguments.iter_mut().enumerate() {
            if has_paired
                && let Some(node) = sources[index]
                && let Some(readings) = self
                    .env
                    .program
                    .paired_default_name_of(node.owner, node.used)
            {
                let kind = generic_at(index).or_else(|| {
                    signature
                        .generics
                        .last()
                        .filter(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
                });
                let Some(generic) = kind else { continue };
                self.results
                    .visit_default_name(self.env.tree().annotation_key(node.owner, node.used));
                let value_slot = matches!(generic.kind, GenericKind::Value(_))
                    || generic.kind == GenericKind::Plain
                        && matches!(
                            argument,
                            Argument::Type(Type::Unknown | Type::Hole | Type::TypeValue)
                        );
                let reports = if value_slot {
                    std::slice::from_ref(&readings.value_error)
                } else {
                    &readings.type_errors
                };
                self.results.report_all(reports);
                if value_slot {
                    *argument = Argument::Constant(Constant {
                        text: generic.name.clone(),
                        value: ConstantValue::Unknown,
                    });
                }
                continue;
            }
            if *argument != Argument::Type(Type::TypeValue) {
                continue;
            }
            let Some(generic) = generic_at(index) else {
                continue;
            };
            if matches!(generic.kind, GenericKind::Type | GenericKind::Pack { .. }) {
                continue;
            }
            let Some(node) = sources[index].map(Written::retain).filter(|node| {
                matches!(node.term(), crate::body::Term::Ref(_))
                    && !node.qualified()
                    && node.name().is_some_and(|name| name.text.as_ref() == "Type")
            }) else {
                continue;
            };
            let binding = self.binding(&node);
            let value = match binding {
                Some(Binding::Local {
                    at,
                    kind: LocalKind::GenericParameter,
                }) => self.env.signature.generics.iter().any(|parameter| {
                    parameter.at == *at
                        && (matches!(parameter.kind, GenericKind::Value(_))
                            || matches!(generic.kind, GenericKind::Value(_))
                                && parameter.kind == GenericKind::Plain)
                }),
                Some(Binding::Declarations {
                    module,
                    declarations,
                }) => declarations.iter().any(|&index| {
                    !matches!(
                        self.env.program.modules[*module].declarations[index].kind,
                        DeclarationKind::Struct
                            | DeclarationKind::Enum
                            | DeclarationKind::NativeType
                    )
                }),
                Some(_) => true,
                None => self
                    .env
                    .program
                    .contextual_type_reports_of(node.owner, node.used)
                    .is_some(),
            };
            if !value {
                continue;
            }
            if let Some(reports) = self
                .env
                .program
                .contextual_type_reports_of(node.owner, node.used)
            {
                self.results.report_all(reports);
            }
            let expected = match &generic.kind {
                GenericKind::Value(ty) => Some(substitute_within(ty, &map)),
                _ => None,
            };
            let value = match self.source_constant(&node, expected.as_ref()) {
                Ok(value) => value,
                Err(Fault::NotConstant) => ConstantValue::Unevaluated,
                Err(fault) => {
                    if let Some(expected) = expected
                        && let Some(report) = fault.report(
                            *at,
                            &format!("the generic parameter `{}`", generic.name),
                            &expected,
                        )
                    {
                        self.results.diagnostics.emit(report);
                    }
                    ConstantValue::Unknown
                }
            };
            *argument = Argument::Constant(Constant {
                text: "Type".to_string(),
                value,
            });
        }
        Some(given)
    }

    /// GEN-8: a call may supply at most the declared number of arguments.
    fn excess_generic_arguments(&mut self, name: &TokenSite, count: usize, given: usize) {
        let takes = match count {
            0 => "no generic arguments".to_string(),
            1 => "1 generic argument".to_string(),
            count => format!("{count} generic arguments"),
        };
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::GENERIC_ARGUMENT_COUNT,
            Location::new(self.env.file, name.span),
            format!("`{}` takes {takes} and is given {given}", name.text),
            "GEN-8",
        ));
    }

    /// What the generic arguments a call writes say of the callee's
    /// generic parameters `generics`: an entry for each parameter,
    /// `None` for one the call does not write, and whether an argument
    /// was reported where it is written. `None` when the arguments are
    /// rejected here.
    ///
    /// GEN-8: a call "may supply the first of them and leave the rest
    /// to be resolved". GEN-14: "Check each argument against the
    /// corresponding parameter kind."
    pub(super) fn generic_arguments(
        &mut self,
        name: &TokenSite,
        generics: &[GenericParameter],
        given: Option<&[(Location, Argument)]>,
        sources: &[Option<Written<'_>>],
        (signature, slots): (&Signature, &[usize]),
    ) -> Option<(Vec<Option<Argument>>, bool)> {
        let mut found: Vec<Option<Argument>> = vec![None; generics.len()];
        let Some(given) = given else {
            return Some((found, false));
        };
        let callee = name.text.as_ref();
        if given.len() > generics.len() {
            self.excess_generic_arguments(name, generics.len(), given.len());
            return None;
        }
        let mut faulty = false;
        let mut rejected = false;
        for (position, (at, argument)) in given.iter().enumerate() {
            let generic = &generics[position];
            if matches!(argument, Argument::NoResult) && !generic.result_only {
                self.results
                    .diagnostics
                    .emit(super::absent_type_argument(*at));
                rejected = true;
                continue;
            }
            let mismatch = match (&generic.kind, argument) {
                // Reported where it is written.
                (_, Argument::Type(Type::Unknown | Type::Hole)) => {
                    faulty = true;
                    None
                }
                (GenericKind::Value(_), Argument::Type(ty)) => Some(format!(
                    "`{callee}` takes a value for `{}`, and `{ty}` is a type",
                    generic.name
                )),
                (GenericKind::Type, Argument::Constant(_)) => Some(format!(
                    "`{callee}` takes a type for `{}`, and this is a value",
                    generic.name
                )),
                // A parameter whose kind its signature does not settle
                // is what the call gives it (GEN-13).
                _ => {
                    // GEN-8, TYPE-18 and CTRL-12: the declaration reader
                    // cannot resolve a type query or the current field name.
                    let field_argument = self.env.module.has_field_name_arguments()
                        && sources[position].is_some_and(|node| {
                            self.env
                                .program
                                .is_field_name_argument(node.owner, node.used)
                        });
                    // GEN-8, GEN-17: the declaration reader keeps a pack
                    // key as its name. Each pass gives its own constant.
                    let loop_argument = field_argument
                        || sources[position].is_some()
                            && matches!(argument, Argument::Constant(constant)
                                if self.names_pass_key(&constant.value));
                    if let Argument::Constant(constant) = argument
                        && (loop_argument
                            || crate::constant::has_deferred_type_query(&constant.value))
                    {
                        let hole = Argument::Type(Type::Hole);
                        let expected = match &generic.kind {
                            GenericKind::Value(pattern) => {
                                let map: Vec<_> = generics
                                    .iter()
                                    .zip(&found)
                                    .map(|(generic, arg)| {
                                        (generic.at, arg.as_ref().unwrap_or(&hole))
                                    })
                                    .collect();
                                let substituted = substitute_within(pattern, &map);
                                whole(&substituted).then_some(substituted)
                            }
                            _ => None,
                        };
                        let place = if loop_argument {
                            format!("`{}` of `{callee}`", generic.name)
                        } else {
                            format!("the generic parameter `{}`", generic.name)
                        };
                        // FN-7, GEN-8c: an argument that waited for the
                        // declarations and holds no `type(e)`, whose operand
                        // is checked by itself.
                        let awaited = sources[position].filter(|node| {
                            !loop_argument
                                && matches!(constant.value, ConstantValue::DeferredTypeQuery(_))
                                && !super::type_queries::holds_type_query(&node.retain())
                        });
                        // TYPE-18: a deferred expression at this input has
                        // its use here. A query inside a type or supplied
                        // by a default has its own declaration's source.
                        let value = if loop_argument
                            || matches!(constant.value, ConstantValue::DeferredTypeQuery(query) if query == *at)
                        {
                            self.resolve_deferred_constant(
                                *at,
                                sources[position],
                                expected.as_ref(),
                                awaited.is_none().then_some(place.as_str()),
                            )
                        } else {
                            self.resolve_deferred_value(
                                *at,
                                &constant.value,
                                expected.as_ref(),
                                Some(&place),
                            )
                        };
                        let resolved = Constant {
                            text: constant.text.clone(),
                            value,
                        };
                        // It is typed as any computed one is. ERR-9: what is
                        // wrong in it is reported before that it has no value.
                        if let Some(node) = awaited {
                            faulty |= if matches!(resolved.value, ConstantValue::Unknown) {
                                self.refuse_awaited(node, *at, expected.as_ref(), &place)
                            } else {
                                let slot = (signature, slots[position]);
                                !self.computed_argument_fits(node, &resolved, slot)
                            };
                        }
                        found[position] = Some(Argument::Constant(resolved));
                    } else {
                        if let Argument::Constant(constant) = argument
                            && let Some(node) = sources[position]
                        {
                            let slot = (signature, slots[position]);
                            // ERR-9: a specific fault in the expression takes
                            // precedence over a general evaluation failure.
                            if self.computed_argument_fits(node, constant, slot) {
                                self.report_unvalued_argument(node, constant, slot, *at);
                            } else {
                                faulty = true;
                            }
                        }
                        found[position] = Some(match argument {
                            Argument::Type(ty) => {
                                let ty = self.resolve_deferred_in_type(*at, ty);
                                let ty = self.project_pack_pass_type(&ty, *at);
                                Argument::Type(self.membership_type(ty))
                            }
                            Argument::Constant(constant) => {
                                // TST-26: by the candidates of what writes it.
                                let constants = match sources[position] {
                                    Some(node) => self.constants_at(node),
                                    None => self.own_constants(),
                                };
                                let read = crate::constant::compared_read(
                                    crate::constant::Typed::of(constant.value.clone(), None),
                                    self.env.program,
                                    constants,
                                    super::part_equalities::compare_constants,
                                );
                                // GEN-8c, OPS-12: core's answer would be a guess.
                                // Every `compare_` that can be evaluated here is
                                // typed by now (`comparison_helpers`).
                                let unsettled = crate::constant::unsettled_comparison(
                                    &read.value,
                                    self.env.program,
                                    constants,
                                );
                                if read.evaluation_failed() {
                                    faulty = true;
                                    self.report_failures(
                                        constant,
                                        &format!("`{}`", generic.name),
                                        *at,
                                        sources[position],
                                    );
                                }
                                if unsettled {
                                    faulty = true;
                                    let why = Refused::NoConstant(
                                        "this compiler does not work out its value",
                                    );
                                    let place = format!("`{}`", generic.name);
                                    self.results.diagnostics.emit(why.report(*at, &place));
                                }
                                // What has been reported says nothing more (ERR-9).
                                let value = if unsettled {
                                    ConstantValue::Unknown
                                } else {
                                    read.value
                                };
                                Argument::Constant(Constant {
                                    text: constant.text.clone(),
                                    value,
                                })
                            }
                            Argument::NoResult => Argument::NoResult,
                        });
                    }
                    None
                }
            };
            if let Some(message) = mismatch {
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::GENERIC_ARGUMENT_KIND,
                    *at,
                    message,
                    "GEN-14",
                ));
                rejected = true;
            }
        }
        faulty |= self.give_struct_fields_reporting(generics, &mut found);
        (!rejected).then_some((found, faulty))
    }

    /// GEN-8, ERR-9, TST-26: reports why evaluating `constant`, which a call
    /// gives its generic value parameter `place` at `at`, fails. Each member or
    /// key that it repeats is reported as that (EXPR-9), and then any other
    /// failure, both under the writer's constants scope (`node`). In an
    /// instance, the call that makes it can find the same repeat
    /// (`argument_fails`): what puts both at that call tells it once
    /// ([`repeat_told`](crate::constant::repeat_told)).
    fn report_failures(
        &mut self,
        constant: &Constant,
        place: &str,
        at: Location,
        node: Option<Written<'_>>,
    ) {
        let constants = node.map_or_else(|| self.own_constants(), |node| self.constants_at(node));
        let reports = self.results.diagnostics.as_slice();
        let repeats = crate::constant::unreported_repeats(
            &constant.value,
            (self.env.program, constants),
            Some(super::part_equalities::compare_constants),
            &|repeated| repeated.reported_in(reports, at),
        );
        for repeated in repeats {
            let repeats = Unvalued::Repeats(repeated);
            let (code, why) = repeats.for_a_call();
            let message = format!(
                "{place} is a generic value parameter, and what it is given, `{}`, {why}",
                constant.text
            );
            let report = error(Category::Type, code, at, message, "GEN-8");
            self.results.diagnostics.emit(repeats.placed_in(report));
        }
        if self.fails_unreported(&constant.value, at, node) {
            self.results
                .diagnostics
                .emit(Refused::Fails.report(at, place));
        }
    }

    /// EXPR-9, GEN-8: if `node` failed because a set or dictionary in it
    /// repeats a member or key after comparison folding, report that repeat
    /// instead of a generic `constant.failure` and return `true`.
    pub(super) fn report_repeated_argument(
        &mut self,
        node: Written<'_>,
        text: &str,
        place: &str,
        at: Location,
    ) -> bool {
        let read = self.uncompared_value(node);
        let value = read.map_or(ConstantValue::Unevaluated, |read| read.value);
        let constants = self.constants_at(node);
        let unvalued = crate::constant::unvalued_when_given(
            &value,
            &|_| None,
            (self.env.program, constants),
            Some(super::part_equalities::compare_constants),
        );
        if matches!(unvalued, Some(Unvalued::Repeats(_))) {
            let constant = Constant {
                text: text.to_string(),
                value,
            };
            self.report_failures(&constant, place, at, Some(node));
            return true;
        }
        false
    }

    /// UNIT-13, GEN-13: gives each struct constant that `found` holds by its
    /// name its fields, where its parameter is of a struct type with what
    /// `found` has for the other parameters: the `s` of `<T, const s: T>`.
    /// When `repeats` is `Some`, any EXPR-9 duplicate member or key revealed
    /// by folding is recorded there and the offending constant becomes
    /// [`ConstantValue::Unknown`]. When `repeats` is `None` (speculative
    /// candidate trials), a constant with repeats is left untouched so its
    /// entry origins survive until final reporting.
    pub(super) fn give_struct_fields(
        &self,
        generics: &[GenericParameter],
        found: &mut [Option<Argument>],
        mut repeats: Option<&mut Vec<crate::constant::Repeated>>,
    ) {
        let own: Vec<_> = generics.iter().map(|generic| generic.at).collect();
        for (index, generic) in generics.iter().enumerate() {
            let (GenericKind::Value(declared), Some(Argument::Constant(constant))) =
                (&generic.kind, &found[index])
            else {
                continue;
            };
            if !crate::constant::holds_name(&constant.value) {
                continue;
            }
            let folded = crate::constant::fold_struct_argument(
                &constant.value,
                &generic_value_place(declared, &own, found),
                self.env.program,
                &self.constants,
            );
            if !folded.repeats.is_empty() {
                if let Some(out) = repeats.as_mut() {
                    out.extend(folded.repeats);
                    if let Some(Argument::Constant(constant)) = &mut found[index] {
                        constant.value = ConstantValue::Unknown;
                    }
                }
            } else if let (Some(fields), Some(Argument::Constant(constant))) =
                (folded.value, &mut found[index])
            {
                constant.value = fields;
            }
        }
    }

    /// [`Self::give_struct_fields`], emitting any EXPR-9 repeats it found.
    /// Returns whether any repeat was reported.
    pub(super) fn give_struct_fields_reporting(
        &mut self,
        generics: &[GenericParameter],
        found: &mut [Option<Argument>],
    ) -> bool {
        let mut repeats = Vec::new();
        self.give_struct_fields(generics, found, Some(&mut repeats));
        if repeats.is_empty() {
            return false;
        }
        self.emit_struct_repeats(&repeats);
        true
    }

    /// ERR-9, EXPR-9, TST-26: whether `value`, a constant written at `at` whose
    /// evaluation fails, has a failure with no report: any but that of a set
    /// or a dictionary whose repeated member or key is reported there.
    fn fails_unreported(
        &self,
        value: &ConstantValue,
        at: Location,
        node: Option<Written<'_>>,
    ) -> bool {
        let constants = node.map_or_else(|| self.own_constants(), |node| self.constants_at(node));
        let reports = self.results.diagnostics.as_slice();
        crate::constant::fails_beside_repeats(
            value,
            (self.env.program, constants),
            Some(super::part_equalities::compare_constants),
            &|repeated| repeated.reported_in(reports, at),
        )
    }

    /// GEN-8: "The value a call gives a generic value parameter is a
    /// compile-time constant ... Any other rejects." Reports `constant`,
    /// written at `at` as `node` for the parameter `slot` of `signature`,
    /// where it is not valued. What it comes to has been read with the types
    /// (`read`), and it is read again here for what it is.
    fn report_unvalued_argument(
        &mut self,
        node: Written<'_>,
        constant: &Constant,
        (signature, slot): (&Signature, usize),
        at: Location,
    ) {
        let pattern = callable_value_pattern(self.env.program, signature, slot);
        if !matches!(constant.value, ConstantValue::Unevaluated)
            || (pattern.as_ref()).is_some_and(|ty| inferred_value_place(signature, slot, ty))
        {
            return;
        }
        // EXPR-9: a block where a set is expected may be meant as one.
        let meant = pattern.filter(|ty| {
            whole(ty) && !names_parameter(ty) && crate::brackets::one_member(node, ty).is_some()
        });
        let node = node.retain();
        let read = self.computed_constant(&node, None);
        let Some(why) = self.not_constant(&read, node.view(), meant.as_ref()) else {
            return;
        };
        let name = &signature.generics[slot].name;
        if matches!(why, Refused::Fails)
            && self.report_repeated_argument(node.view(), &constant.text, &format!("`{name}`"), at)
        {
            return;
        }
        let report = why.report(at, &format!("`{name}`"));
        self.results.diagnostics.emit(report);
    }

    /// GEN-17, CTRL-16: whether `value` names the key of a pack pass being
    /// read. What a `requires` binds is a parameter of the declaration, and
    /// is no such key.
    fn names_pass_key(&self, value: &ConstantValue) -> bool {
        if self.flow.pack_passes().is_empty() {
            return false;
        }
        let own = self.env.generic_locations();
        let keys: Vec<Location> = self
            .flow
            .bound()
            .iter()
            .map(|(at, _)| *at)
            .filter(|at| !own.contains(at))
            .collect();
        value.names_one_of(&keys)
    }

    /// An unwritten type pack takes each trace's type from its own
    /// cells. Fit the cells once that type is found, as for the traces
    /// of an eval with fixed parameters (FN-8, TST-5).
    fn infer_trace_pack_argument(
        &mut self,
        index: usize,
        node: &SourceUse,
        slot: &Slot,
    ) -> hir::Argument {
        let mark = self.mark();
        let before = self.results.diagnostics.len();
        let argument = self.argument(Some(index), node, Some((slot, true)), Takes::Parameters);
        if self.results.diagnostics.len() == before
            && matches!(argument.value.kind, hir::ExprKind::Trace(_))
            && let Some(ty) =
                trace_pack_type(&argument.value.ty).filter(|ty| whole(ty) && !open(ty))
            && self.may_reread()
        {
            let typed = Slot {
                ty: trace_input_type(self.env.program, ty.clone()),
                ..*slot
            };
            self.take_back(mark, false);
            return self.argument(Some(index), node, Some((&typed, true)), Takes::Parameters);
        }
        argument
    }

    /// GEN-12, GEN-13: let written values bind types before fitting ordinary inputs.
    fn infer_written_values(
        &mut self,
        places: &Places,
        assigned: &[Assigned],
        late: &HashSet<Location>,
        found: &mut [Option<Argument>],
    ) {
        let Some((module, declaration, signature)) = places.callable else {
            return;
        };
        let generics = places.generics;
        let mut ordered: Vec<&(usize, SourceUse)> = places.values.iter().collect();
        ordered.sort_by_key(|(index, _)| *index);
        for (index, node) in ordered {
            let patterns = callable_value_patterns(self.env.program, signature, *index);
            let unfound: Vec<Location> = generics
                .iter()
                .zip(found.iter())
                .filter(|(_, found)| found.is_none())
                .map(|(generic, _)| generic.at)
                .collect();
            if !patterns.iter().any(|ty| mentions(ty, &unfound)) {
                continue;
            }
            // GEN-10b, GEN-13: an unfinished pack can still set the literal's type.
            if self.modes.graph()
                && !self.env.signature.generics.is_empty()
                && generics
                    .iter()
                    .any(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
            {
                let evidence: Vec<_> = generics
                    .iter()
                    .zip(found.iter())
                    .enumerate()
                    .filter_map(|(index, (generic, binding))| {
                        (matches!(generic.kind, GenericKind::Pack { .. })
                            && (late.contains(&generic.at)
                                || supplies_pack(places.slots, assigned, index)
                                || matches!(binding, Some(Argument::Type(ty)) if !whole(ty))))
                        .then_some(generic.at)
                    })
                    .collect();
                let program = self.env.program;
                let missing: Vec<_> = generics
                    .iter()
                    .zip(&places.defaults)
                    .filter_map(|(generic, default)| {
                        (default.is_none() && unfound.contains(&generic.at)).then_some(generic.at)
                    })
                    .collect();
                // GEN-2b, EXPR-9: keep bindings that do not depend on late inputs.
                let mut reserved = pack_bindings(
                    program,
                    &program.modules[module].declarations[declaration],
                    &missing,
                    &evidence,
                );
                reserved.extend(late.iter().copied());
                if patterns.iter().any(|ty| mentions(ty, &reserved))
                    || !evidence.is_empty() && takes_its_type(node)
                {
                    let mut trial = found.to_vec();
                    self.probe_written_value(node, &patterns, generics, &mut trial);
                    for ((slot, binding), generic) in found.iter_mut().zip(trial).zip(generics) {
                        if slot.is_none() && !reserved.contains(&generic.at) {
                            *slot = binding;
                        }
                    }
                    // Do not propagate a provisional value through equalities.
                    if let Some(Argument::Constant(constant)) = &mut found[*index] {
                        constant.value = ConstantValue::Unevaluated;
                    }
                    continue;
                }
            }
            self.probe_written_value(node, &patterns, generics, found);
        }
    }

    /// GEN-2, GEN-13: infer bindings from a provisional read without diagnostics.
    pub(super) fn probe_written_value(
        &mut self,
        node: &SourceUse,
        patterns: &[Type],
        generics: &[GenericParameter],
        found: &mut [Option<Argument>],
    ) {
        if patterns.is_empty() || takes_its_type(node) || !self.may_reread() {
            return;
        }
        if self
            .env
            .program
            .is_field_name_argument(node.owner, node.used)
        {
            if let Ok(value) = self.typed_value(node.view(), None)
                && let Some(ty) = value.ty()
            {
                for pattern in patterns {
                    infer_complete(pattern, ty, generics, found);
                }
            }
            return;
        }
        let mark = self.mark();
        let own: Vec<_> = generics.iter().map(|generic| generic.at).collect();
        let expected = patterns
            .iter()
            .map(|ty| generic_value_place(ty, &own, found))
            .find(whole);
        let value = self.read_source(node, expected.as_ref().or(Some(&Type::Hole)));
        self.take_back(mark, false);
        for pattern in patterns {
            infer_complete(pattern, &value.ty, generics, found);
        }
    }

    /// GEN-2, GEN-12: infer bindings in declaration order and fit the inputs.
    pub(super) fn infer_arguments(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        places: &Places,
        (mut found, mut sources): (Vec<Option<Argument>>, Sources),
        takes: Takes,
    ) -> Inferred {
        // The declarations still named by an unresolved place.
        let own: Vec<Location> = places.generics.iter().map(|generic| generic.at).collect();
        if let Some((parameter, types)) = places.written_pack {
            place_written_pack((parameter, types), &mut found, &mut sources);
        }
        let mut given = self.assign_given((name, list), places, &found, takes);
        let mut learned = Learned::new(found, sources);
        for step in 0..given.order.len() {
            self.read_first(places, &mut given, &mut learned, step, takes);
        }
        // GEN-2b, item 4: a tuple whose type is not whole decides no pack.
        reopen(
            (places.generics, &places.patterns),
            &learned.evidence,
            &learned.by_argument,
            (&learned.late, &learned.pending),
            &mut learned.found,
        );
        learned.record(Source::Argument);
        self.signal_fields(std::mem::take(&mut learned.signal_fields));
        self.infer_written_values(places, &given.assigned, &learned.late, &mut learned.found);
        learned.record(Source::Written);
        self.read_late_callbacks(places, &mut given, &mut learned.found);
        learned.record(Source::Argument);
        // GEN-2b.3, FN-17: a callback can decide a list size too.
        // Record it before the result place and defaults supply types.
        for (index, found) in learned.found.iter().enumerate() {
            if !learned.placed[index]
                && matches!(found, Some(Argument::Type(ty)) if takes_any_size(ty))
            {
                learned.by_argument[index] = true;
            }
        }
        self.infer_from_result(name, places, &mut learned.found);
        learned.record(Source::Place);
        // A resolved callback determines its reflected types before
        // another place can use a keyed member of those types (GEN-17).
        // Its part check waits for the shared packs (OPS-2).
        let before_packs = self.results.diagnostics.len();
        let mut packs = self.read_callback_packs((name, list), places, &mut given, &mut learned);
        for (pack, bound_reported) in
            self.settle_call_packs(list, places, &given, &mut learned, &mut packs, takes)
        {
            let pack = self.hold_call_pack(
                (name, list),
                places,
                &given,
                &learned.pending,
                (pack, bound_reported, takes),
            );
            packs
                .bound
                .retain(|other| other.parameter != pack.parameter);
            packs.bound.push(pack);
        }
        // The callbacks whose part check waits for the arguments to take
        // their places, below. Where the pack declared for a callback did
        // not match its arguments (FN-8), the call reports that alone.
        let mut unchecked = Vec::new();
        let waiting = std::mem::take(&mut packs.deferred_parts);
        let deferred_parts: Vec<(usize, Expr)> = if given.rejected_dependent {
            unchecked = waiting;
            Vec::new()
        } else {
            waiting
                .into_iter()
                .filter_map(|position| Some((position, given.values[position].clone()?)))
                .collect()
        };
        // Where the call's sources disagree, that is the report (ERR-9).
        let open_packs = if self.results.diagnostics.len() == before_packs {
            self.settle_open_packs(name, places, &given, &mut learned, &mut packs, takes)
        } else {
            Vec::new()
        };
        let omitted = self.settle_defaults(
            places,
            &given,
            &packs.bound,
            (&learned.late, &learned.pending_values),
            &mut learned.found,
        );
        learned.record(Source::Omitted);
        // GEN-31: a requirement's sequence places arguments provisionally.
        let placing_packs =
            super::quantifiers::trial_packs(places.generics, &packs.bound, &learned.found);
        let mut placed = self.place_arguments(
            places,
            &mut given,
            &learned,
            (&placing_packs, open_packs),
            &own,
            takes,
        );
        unchecked.extend(self.check_deferred_parts(
            (deferred_parts, &packs.owned_faults),
            before_packs,
            (&given.assigned, places.slots, &places.patterns),
            places.generics,
        ));
        if self.modes.defer_parts() {
            unread_rejected(&mut placed.arguments, &unchecked);
        }
        let unknown = given
            .assigned
            .iter()
            .zip(&placed.arguments)
            .filter_map(|(assigned, argument)| Some((assigned, argument.as_ref()?)))
            .any(|(assigned, argument)| self.leaves_type_unknown(places, assigned, argument));
        // GEN-2, GEN-17: move the accepted prefixes out of the complete
        // bindings. The caller fills in the remaining types from values.
        let value_prefixes = packs
            .bound
            .extract_if(.., |pack| packs.from_values.contains(&pack.parameter))
            .collect();
        // GEN-2, GEN-17: without values the first accepted callback
        // supplies the forwarded pack in declaration order.
        packs.bound.dedup_by_key(|pack| pack.parameter);
        Inferred {
            arguments: placed.arguments.into_iter().flatten().collect(),
            checked: placed.checked,
            found: learned.found,
            by_argument: learned.by_argument,
            sources: learned.sources,
            unknown,
            omitted,
            contextual: placed.contextual,
            reopened: learned.reopened,
            missing_pack_context: placed.missing_pack_context,
            value_prefixes,
            type_packs: packs.bound,
            rejected_dependent: given.rejected_dependent,
        }
    }

    /// Ties each argument to its place, and says in what order they are
    /// read (GEN-12). `found` is what is known before any is read.
    fn assign_given<'s>(
        &mut self,
        (name, list): (&TokenSite, &SourceUse),
        places: &Places<'s>,
        found: &[Option<Argument>],
        takes: Takes,
    ) -> GivenArguments<'s> {
        let dependent = places.callable.and_then(|(module, _, signature)| {
            pack_and_callback(&self.env.program.modules[module], signature)
        });
        let assigning = self.results.diagnostics.len();
        let (assigned, computed) =
            self.assign_inferred((name, list), places, found, takes, dependent);
        // FN-8: an argument the assignment rejected, given twice for
        // one, is not in the pack declared for the callback either.
        let rejected_dependent = dependent.is_some() && self.results.diagnostics.len() != assigning;
        let values: Vec<Option<Expr>> = assigned
            .iter()
            .map(|argument| argument.forwarded.as_ref().map(|(_, value)| value.clone()))
            .collect();
        // The values that say what a parameter is are read first, out
        // of the order written. A block among the arguments may assign
        // what another reads (CTRL-10), so with one such a reading is
        // tried and taken back, and every argument is then read where
        // it is written.
        let first_block = assigned
            .iter()
            .position(|argument| has_ordered_block(&argument.value))
            .unwrap_or(assigned.len());
        // GEN-12: a call's parameters say what a generic is "in declared
        // parameter order". So do a struct's fields (GEN-2e), which may
        // be written in any order (TYPE-5).
        let order = declared_order(&assigned);
        GivenArguments {
            source_contexts: source_contexts(places, found, takes),
            replayed_fields: replayed_fields(places, &assigned, takes),
            unfitted: vec![false; assigned.len()],
            dependent_pack: dependent.map(|(pack, _)| pack),
            assigned,
            computed,
            rejected_dependent,
            values,
            first_block,
            order,
        }
    }

    /// Reads the argument at `step` of the order in which they are read
    /// first, where its place names a parameter not yet found or one it
    /// can widen, and learns from it what that is (GEN-2, GEN-12).
    fn read_first<'s>(
        &mut self,
        places: &Places<'s>,
        given: &mut GivenArguments<'s>,
        learned: &mut Learned<'s>,
        step: usize,
        takes: Takes,
    ) {
        let generics = places.generics;
        let position = given.order[step];
        let Assigned {
            slot, value: node, ..
        } = &given.assigned[position];
        let Some(index) = *slot else {
            return;
        };
        if places.slots[index].type_pack.is_some() {
            return;
        }
        let pattern = places.patterns[index];
        let unfound = unfound(generics, &learned.found);
        if let Type::Function(_) = pattern {
            if let Some(value) =
                self.read_first_callback(places, given, learned, step, (node, pattern, &unfound))
            {
                given.values[position] = Some(value);
            }
            return;
        }
        // GEN-2b.6: a later parent can occur at any depth in an
        // argument. A field can supply T through atomic<T> (GEN-1c).
        let widenable = widenable(
            pattern,
            generics,
            takes,
            &learned.by_argument,
            &learned.found,
        );
        // GEN-2: a tuple that left a type of its pack open is not the
        // last word on it, and a later tuple that settles it is read.
        let open_packs: Vec<Location> = generics
            .iter()
            .zip(&learned.found)
            .filter(|(generic, found)| {
                matches!(generic.kind, GenericKind::Pack { .. }) && open_pack(found)
            })
            .map(|(generic, _)| generic.at)
            .collect();
        self.learn_from_payload(places, given, learned, (index, node), &unfound, takes);
        if takes_its_type(node)
            || self.waits_for_schema(node, pattern, widenable)
            || !(mentions(pattern, &unfound)
                || mentions(pattern, &open_packs)
                || widenable.is_some()
                || places.has_open_key(self.env.program, pattern, &learned.found)
                    && !typed_by_place(node))
        {
            return;
        }
        let reading = FirstReading {
            index,
            node,
            pattern,
            widenable,
        };
        if let Some((value, unfitted)) = self.read_without_place(
            places,
            given,
            learned,
            &reading,
            (position, &unfound),
            takes,
        ) {
            given.values[position] = Some(value);
            given.unfitted[position] = unfitted;
        }
    }

    /// ERR-2, GEN-2b: the payload of a written `ok` or `err` says what a pack
    /// is that its side of the result names: `ok((1, 2))` for a
    /// `result<tuple<...Ps>, str>`. The reading is taken back. One that waits
    /// for a graph value is left to the instance (GEN-7).
    fn learn_from_payload<'s>(
        &mut self,
        places: &Places<'s>,
        given: &GivenArguments<'s>,
        learned: &mut Learned<'s>,
        (index, node): (usize, &SourceUse),
        unfound: &[Location],
        takes: Takes,
    ) {
        let pattern = places.patterns[index];
        let Some((payload, side)) = payload_of_pack(node, pattern, places.generics, unfound) else {
            return;
        };
        if !self.may_reread() {
            return;
        }
        let mark = self.mark();
        let offered = self.read_offer(&payload, (side, places.generics), Some(&Type::Hole));
        self.take_back(mark, false);
        let waits = self.modes.graph()
            && !whole(&offered.ty)
            && (self.category(&offered) == ValueCategory::Unsettled
                || waiting_for_part(self, &offered));
        if takes_its_type(&payload) || waits {
            return;
        }
        let reading = FirstReading {
            index,
            node: &payload,
            pattern: side,
            widenable: None,
        };
        self.learn_from(places, given, &reading, &offered, learned, takes);
    }

    /// The first reading of a callback: what its template already says of
    /// the packs, what an input it shares with a later argument says, or
    /// what the function given does (FN-17). Gives the callback, where that
    /// reading is kept.
    fn read_first_callback(
        &mut self,
        places: &Places,
        given: &GivenArguments,
        learned: &mut Learned,
        step: usize,
        (node, pattern, unfound): (&SourceUse, &Type, &[Location]),
    ) -> Option<Expr> {
        let generics = places.generics;
        let position = given.order[step];
        let known = (generics, &mut learned.found);
        if self.callback_decides_packs(node, pattern, known, &learned.pending, &learned.by_argument)
        {
            return None;
        }
        if !mentions(pattern, unfound) {
            return None;
        }
        // A callback written before any ordered block has its final capture
        // scope already, even when a later argument must be replayed.
        let scoped = position <= given.first_block;
        match self.callback_order(
            node,
            pattern,
            (generics, &learned.found),
            (&given.order[step + 1..], &given.assigned, &places.patterns),
        ) {
            CallbackOrder::Defer => return None,
            CallbackOrder::Shared { index, input }
                if scoped
                    && let Some((hint, callback)) = self.shared_callback_input(
                        node,
                        pattern,
                        generics,
                        &learned.found,
                        index,
                        &input,
                    ) =>
            {
                learned.found[index] = Some(hint);
                return Some(callback);
            }
            _ => {}
        }
        self.infer_function_argument(
            node,
            pattern,
            generics,
            &mut learned.found,
            scoped,
            &learned.by_argument,
        )
    }

    /// TYPE-5: field names cannot decide a generic schema. A later
    /// argument may supply it; an earlier inferred struct is already
    /// the literal's expected type and cannot be widened by labels.
    fn waits_for_schema(&self, node: &SourceUse, pattern: &Type, widenable: Option<usize>) -> bool {
        // EXPR-9: dictionary keys are operands. A known value type
        // cannot prevent a key from deciding its own parameter.
        if matches!(not_null(Some(pattern)), Some(Type::Dict { .. })) {
            return false;
        }
        let keyed = node.ungrouped();
        keyed.view().keyed()
            && (widenable.is_some()
                || keyed
                    .view()
                    .entries()
                    .filter_map(|entry| entry.operand(crate::body::terms::Operand::Key))
                    .any(|key| {
                        key.retain().field_name().is_some()
                            && self
                                .env
                                .program
                                .contextual_type_reports_of(key.owner, key.used)
                                .is_some()
                    }))
    }

    /// Reads an argument whose place is not known yet, and learns from
    /// its type. Gives the value where that reading is kept, and whether
    /// it is then not fitted to its place.
    fn read_without_place<'s>(
        &mut self,
        places: &Places<'s>,
        given: &GivenArguments<'s>,
        learned: &mut Learned<'s>,
        reading: &FirstReading,
        (position, unfound): (usize, &[Location]),
        takes: Takes,
    ) -> Option<(Expr, bool)> {
        let FirstReading {
            index,
            node,
            pattern,
            widenable,
        } = *reading;
        // A forwarded entry is already typed in the enclosing
        // instance. Its type informs inference like any other input.
        if let Some(value) = &given.values[position] {
            self.learn_from(places, given, reading, value, learned, takes);
            return None;
        }
        let read_as = first_place(
            (pattern, node),
            unfound,
            places.generics,
            &learned.found,
            widenable.map(|_| learned.by_argument.as_slice()),
        );
        // TST-16: what a trace is where a `const fn` is given it
        // says what the parameter is, as any value's type does.
        let as_given = |value: hir::Expr| {
            let mut value = if places.slots[index].listed {
                publications(value)
            } else {
                value
            };
            // EXPR-9: brackets given to a `set<T>` are a set, and so on for
            // each collection its place writes.
            if typed_by_place(node) {
                let read = std::mem::replace(&mut value.ty, Type::Unknown);
                value.ty = collected(pattern, &value, read);
            }
            value
        };
        // EXPR-35: its place says which fixed-size list a slice is, and what
        // it slices says what T is. It is read there, where it is written.
        if let Some(value) = self.sliced_value(node, &read_as, false) {
            let value = as_given(value);
            self.learn_from(places, given, reading, &value, learned, takes);
            return None;
        }
        // With an ordered block among the arguments, every one is read
        // where it is written (CTRL-10).
        let ordered = given.first_block != given.assigned.len();
        // GEN-2, GEN-12: an earlier graph input can still provide the
        // result type. Keep no diagnostics or calls from this probe.
        let late_result = self.modes.graph()
            && !self.env.signature.generics.is_empty()
            && learned.late.iter().any(|at| mentions(pattern, &[*at]))
            && contextual_result(self.env.program, node);
        if ordered
            || late_result
            || widenable
                .is_some_and(|at| read_only_to_widen(pattern, places.generics, &learned.found[at]))
        {
            if self.may_reread() {
                let mark = self.mark();
                let value = as_given(self.read_at_place(places, node, &read_as));
                self.learn_from(places, given, reading, &value, learned, takes);
                self.take_back(mark, false);
            }
            return None;
        }
        let reported = self.results.diagnostics.len();
        let mark = widenable.is_some().then(|| self.mark());
        let value = as_given(self.read_at_place(places, node, &read_as));
        self.learn_from(places, given, reading, &value, learned, takes);
        if let Some(mark) = mark
            && self.reads_field_again(&value, widenable, &learned.found, reported)
        {
            self.take_back(mark, false);
            return None;
        }
        // A value with no whole type while nothing is known of its
        // place, `[1, "x"]`, has not been judged. Neither has one
        // that is read as the type of its place, a sequence or a
        // tuple written out: its entries and a list's size are the
        // place's to say (EXPR-5, EXPR-9, TYPE-10), so `[1, 2]` is
        // a `list<i64>` here and a `list<i64, 2>` where one is
        // expected. Each is read again below as the place's type,
        // once the parameters are found. One that reported
        // something is read once.
        let by_place = typed_by_place(node);
        let again = (by_place || !whole(&value.ty))
            && !(places.defer_endpoint_child && matches!(*read_as, Type::Endpoint(_)))
            && self.results.diagnostics.len() == reported
            && self.may_reread();
        // Kept as it was read, with no place: it is not held to
        // the place's type, which that reading did not know.
        (!again).then_some((value, by_place))
    }

    /// Reads `node` where `expected` is. An activity query's projected
    /// pack child is checked in its instance (TIME-9).
    fn read_at_place(&mut self, places: &Places, node: &SourceUse, expected: &Type) -> Expr {
        if places.defer_endpoint_child && matches!(expected, Type::Endpoint(_)) {
            self.read_endpoint_given(node, true)
        } else {
            self.read_source(node, Some(expected))
        }
    }

    /// What the argument's type says: a parameter not yet found,
    /// or a wider one for a parameter an argument decided.
    fn learn_from<'s>(
        &self,
        places: &Places<'s>,
        given: &GivenArguments<'s>,
        reading: &FirstReading,
        value: &Expr,
        learned: &mut Learned<'s>,
        takes: Takes,
    ) {
        let generics = places.generics;
        let FirstReading {
            index,
            node,
            pattern: declared,
            widenable,
        } = *reading;
        let slot = &places.slots[index];
        let unsettled = self.modes.graph()
            && self.modes.hook().is_none()
            && !whole(&value.ty)
            && self.category(value) == ValueCategory::Unsettled;
        // FN-3, EXPR-9, TYPE-10: count a wired literal against the
        // payload's list type, just as for a candidate.
        let payload = self.payload_pattern(takes == Takes::Fields, value, declared);
        let pattern = payload.as_ref().unwrap_or(declared);
        let actual = counted(
            pattern,
            value,
            self.inferred_from(slot.listed, value, takes),
        );
        let actual = without_later_parts(actual, unsettled, (node, declared), generics);
        let pattern = self.success_pattern(pattern, value, &actual);
        let actual = self.inference_input(
            pattern,
            &actual,
            generics,
            &learned.found,
            places.result_fallback,
        );
        if has_tuple_equation(pattern, generics) {
            learned.evidence.push((pattern.clone(), actual.clone()));
            learned.evidence_slots.push(index);
        }
        if widenable.is_some() {
            visit_widening_inputs(
                pattern,
                actual,
                generics,
                &learned.by_argument,
                &mut learned.found,
                |generic, binding, actual| {
                    let at = generics[generic].at;
                    // GEN-1c: a field without a type of its own is read again
                    // in the instance, and holds the struct at nothing.
                    let fixed = given.source_contexts.iter().any(|ty| mentions(ty, &[at]));
                    if self.widen_or_reopen(binding, actual, unsettled && !fixed) {
                        learned.reopened.push(at);
                    }
                },
            );
            // A nested pattern can also bind other types, packs or sizes.
            if widenable_parameter(pattern, generics).is_some() {
                return;
            }
        }
        // TYPE-5, TYPE-12: a connection of `signal` given to a
        // field of `T` or `T?` that it would decide would make
        // the field a `signal`, which no field is. The parameter
        // is then not known, and no other field is judged
        // against it (ERR-9).
        if takes == Takes::Fields
            && signal_decides(
                (pattern, value, slot.name),
                generics,
                &mut learned.found,
                &mut learned.by_argument,
                &mut learned.signal_fields,
            )
        {
            return;
        }
        // GEN-2b, item 4 (#5380): another argument may still decide the pack,
        // and where none does the null lacks its context here.
        // Only an input that waits for the graph instance can hold a pack back.
        let pending = self.pending_packs((node, value), pattern, generics);
        let undecided = (unsettled || !pending.is_empty())
            && takes == Takes::Parameters
            && null_beside_typed_sibling((node, value), pattern, generics);
        if !undecided {
            learned.pending.extend(pending);
        }
        // GEN-2d.2: an instance-dependent value call can still supply a
        // generic value through its result type. Its fallback must not
        // constrain the result of the argument that can supply it.
        let input_waits = !self.env.signature.generics.is_empty() && waiting_for_part(self, value);
        let before: Vec<bool> = learned.found.iter().map(Option::is_some).collect();
        let program = self.env.program;
        if places.has_open_key(program, pattern, &learned.found) {
            let fixed = &places.fixed_keys;
            infer_key_parts(
                program,
                pattern,
                actual,
                generics,
                fixed,
                &mut learned.found,
            );
        }
        // GEN-2 and GEN-12: an earlier unresolved input gets the first
        // opportunity to bind its parameter, in declared order.
        let withheld = given.withheld(generics, &learned.late);
        // GEN-2, GEN-7: a literal can echo an unresolved size from
        // its provisional place. A parameter in the caller's scope,
        // including a recursive call's own N, is genuine evidence.
        let caller = &self.env.signature.generics;
        let unsaid: Vec<Location> = generics
            .iter()
            .map(|generic| generic.at)
            .filter(|at| caller.iter().all(|generic| generic.at != *at))
            .collect();
        let may = MayBind {
            withheld: &withheld,
            unsaid: &unsaid,
        };
        infer_allowed(pattern, actual, generics, may, &mut learned.found);
        for (index, was) in before.into_iter().enumerate() {
            if was {
                continue;
            }
            let generic = &generics[index];
            if learned.found[index].is_none() {
                if unsettled && !undecided && may_supply(node, pattern, generics, generic) {
                    learned.late.insert(generic.at);
                }
                if input_waits
                    && matches!(generic.kind, GenericKind::Value(_))
                    && value_position(pattern, generic.at)
                {
                    learned.pending_values.insert(generic.at);
                }
            }
            learned.by_argument[index] |= learned.found[index].is_some();
        }
    }

    /// GEN-2, GEN-17 and GEN-10: the first source of the pack in
    /// declared order binds it whole, and the others are held to it: its
    /// bounds, unless they were reported (`bound_reported`), and the count
    /// of the values given to it.
    fn hold_call_pack(
        &mut self,
        (name, list): (&TokenSite, &SourceUse),
        places: &Places,
        given: &GivenArguments,
        pending: &HashSet<Location>,
        (mut pack, bound_reported, takes): (hir::TypePackArgument, bool, Takes),
    ) -> hir::TypePackArgument {
        let generic = &places.generics[pack.parameter];
        // GEN-2b, GEN-10: the width of a tuple that is not whole stands
        // until the instance settles what decides the pack.
        let provisional = pending.contains(&generic.at) && !pack.types.iter().all(whole);
        if !bound_reported && !provisional {
            let at = Location::new(self.env.file, name.span);
            self.check_tuple_pack_for(at, generic, &pack, takes);
        }
        if provisional
            || places
                .written_pack
                .is_some_and(|(parameter, _)| parameter == pack.parameter)
        {
            return pack;
        }
        // A pack that holds the caller's holds as many as that one
        // may (GEN-29a, GEN-32); another, as many as it captured.
        let forwarded = pack.forwarded_from.map(|_| self.call_pack_widths(&pack));
        let callback_names = names_pack(places.patterns.iter().copied(), generic.at).is_some();
        for (slot, input) in places.slots.iter().enumerate() {
            if input.type_pack == Some(pack.parameter) {
                let entries = || {
                    given
                        .assigned
                        .iter()
                        .filter(move |entry| entry.slot == Some(slot))
                };
                // FN-8, GEN-10: the count is held where the call
                // closes, or at the first argument in excess.
                let sites: Vec<Location> = entries()
                    .map(|entry| {
                        // GEN-32: a written named entry is identified by its key.
                        entry.name.as_ref().map_or_else(
                            || entry.value.at(),
                            |name| Location::new(self.env.file, name.span),
                        )
                    })
                    .collect();
                let length = match forwarded {
                    Some(caller) => {
                        let spread = input.pack == Some(Pack::Named)
                            && self.env.inputs.pack_inputs.is_none()
                            && list.spreads().next().is_some();
                        if !given.computed && !spread {
                            self.check_written_out_count(list, &generic.name, caller, &sites);
                        }
                        caller.1.filter(|most| *most == caller.0)
                    }
                    None => {
                        let length = pack.types.len() as u64;
                        self.check_value_pack_count(
                            list,
                            &generic.name,
                            (length, Some(length)),
                            &sites,
                            given.computed,
                        );
                        Some(length)
                    }
                };
                // GEN-32 (proposed), condition 3: a named pack of
                // the declaration gives the types the expansion
                // decided their keys, whether it is matched
                // before the expansion or after it.
                // A pack a function argument reflects keeps the names
                // that function gave it (GEN-2, GEN-17).
                if input.pack == Some(Pack::Named)
                    && !callback_names
                    && !given.computed
                    && pack.reflected.is_none()
                    && Some(sites.len() as u64) == length
                {
                    super::arguments::capture_named_pack_keys(
                        &mut pack,
                        entries().map(Assigned::name_text),
                    );
                }
                if input.pack == Some(Pack::Named)
                    && !callback_names
                    && (given.computed || self.env.inputs.pack_inputs.is_none())
                    && self.forwards_named_spread(list, places, &given.assigned, slot, &pack)
                {
                    pack.key_source = pack.forwarded_from;
                }
            }
        }
        pack
    }

    /// FN-17b, FN-17d.5: the template can supply missing generic
    /// arguments, including those after a written operator prefix.
    /// Check the fixed parts of its signature now (GEN-7a D1).
    fn awaits_callback_template(&mut self, node: &SourceUse, place: &Type, pattern: &Type) -> bool {
        let Type::Function(template) = place else {
            return false;
        };
        let node = node.ungrouped();
        if !node.is_name() && !node.reference() {
            return false;
        }
        let Some((module, declaration)) = self.named_callback(&node, template.value) else {
            return false;
        };
        let unit = &self.env.program.modules[module];
        let Detail::Callable(signature) = &unit.details[declaration] else {
            return false;
        };
        let kind = unit.declarations[declaration].kind;
        let written = self
            .env
            .call_of(node.owner, node.used)
            .map_or(0, |call| call.arguments.len());
        if kind != DeclarationKind::Operator && signature.generics.len() <= written {
            return false;
        }
        if let Some(parameter) = super::fit::missing_reference_configuration(signature, &node) {
            self.callback_configuration(node.at(), parameter);
            return true;
        }
        let Some(name) = node.name() else {
            return false;
        };
        let Some(bindings) = self.reference_bindings(&node, &name, signature) else {
            return true;
        };
        // FN-17d: one set of bindings must satisfy every fixed input
        // and result. Only the open parts wait for the graph instance.
        let value = kind.role() == Some(Role::Value);
        let read = super::fit::lifted_template(self.env.program, template, value);
        let equations = reference_equations(signature, &read);
        let mut found = bindings.explicit.fixed;
        let generics = &signature.generics;
        let conflict = !infer_callback_parts(&equations, generics, &mut found);
        let Some(packs) = self.reference_packs(
            node.at(),
            generics,
            &mut found,
            bindings.explicit.pack.as_ref(),
        ) else {
            return true;
        };
        let Some((late, _)) = self.callback_defaults(
            (
                node.at(),
                !node.is_name() || kind == DeclarationKind::Operator,
            ),
            &unit.declarations[declaration],
            generics,
            &equations,
            &packs,
            &mut found,
        ) else {
            return true;
        };
        let open: Vec<_> = generics
            .iter()
            .enumerate()
            .filter(|(i, g)| {
                matches!(g.kind, GenericKind::Pack { .. })
                    && !packs.iter().any(|p| p.parameter == *i)
            })
            .map(|(_, g)| g.at)
            .collect();
        let map = known_arguments(generics, &found, None);
        // GEN-1b, GEN-8: substitute the function as a whole so a
        // written result also settles whether it may be absent.
        let value = kind
            .role()
            .map_or(template.value, |role| role == Role::Value);
        let mut actual = super::fit::function_type(signature, value);
        let unsupplied = generics.iter().enumerate().find(|&(index, generic)| {
            found[index].is_none()
                && !late.contains(&generic.at)
                && !packs.iter().any(|p| p.parameter == index)
                && (matches!(generic.kind, GenericKind::Value(_))
                    || !actual.types().any(|ty| mentions(ty, &[generic.at])))
        });
        if !self.callback_inputs(node.at(), &mut actual, generics, &packs) {
            return true;
        }
        let types = PackTypes::new(generics, &packs);
        let (projected, faults) =
            types.project_template(&Type::Function(Box::new(actual)), &map, &open);
        if !faults.is_empty() {
            for fault in faults {
                self.pack_member_fault(node.at(), &fault);
            }
            return true;
        }
        let Type::Function(actual) = projected else {
            return true;
        };
        if conflict
            || !(super::fit::possible_template(self.env.program, template, &actual)
                || self.fits_template(template, &actual))
            || !repeated_inputs_agree(pattern, template, &actual)
        {
            self.template_mismatch(node.at(), template, &actual);
        } else if let Some((_, generic)) = unsupplied {
            self.unresolved_reference(&node, &name, Some(&generic.name));
        }
        true
    }

    /// FN-17, GEN-8: a function given bare takes its input types from the
    /// function type, and nothing is guessed where the settled call leaves
    /// one open. A result alone still open is the function's own to give.
    fn report_open_function(
        &mut self,
        node: &SourceUse,
        (pattern, unfound): (&Type, &[Location]),
        value: &Expr,
    ) {
        let Type::Function(template) = pattern else {
            return;
        };
        let open = match &value.ty {
            Type::Function(actual) => !actual.ordinary_parameters().all(|input| whole(input.ty())),
            _ => template
                .ordinary_parameters()
                .any(|input| mentions(input.ty(), unfound)),
        };
        if open && !self.reported_within(node) {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::GENERIC_UNRESOLVED,
                node.at(),
                "the call does not determine every type in this function argument".to_string(),
                "FN-17",
            ));
        }
    }

    /// True where an error is already reported inside `node` (ERR-9).
    pub(super) fn reported_within(&self, node: &SourceUse) -> bool {
        let span = node.span();
        self.results.diagnostics.as_slice().iter().any(|report| {
            report.severity == Severity::Error
                && report.primary.file == self.env.file
                && report.primary.span.start >= span.start
                && report.primary.span.end <= span.end
        })
    }

    /// True where `argument` has no whole type and is neither `null` nor
    /// `.member`, which have none of their own.
    fn leaves_type_unknown(
        &self,
        places: &Places,
        assigned: &Assigned,
        argument: &hir::Argument,
    ) -> bool {
        if whole(&argument.value.ty) || takes_its_type(&assigned.value) {
            return false;
        }
        if argument.pack.is_some()
            && assigned
                .slot
                .is_some_and(|index| places.slots[index].type_pack.is_some())
        {
            // GEN-7, FN-19: an entry of the enclosing declaration's own
            // pack has its type in the instance, which reads the call again.
            if self.awaits_pack_entry(&argument.value) {
                return true;
            }
            // GEN-8: each captured argument must resolve its own
            // type. Report an unresolved pack unless an earlier
            // error in the argument already explains it (ERR-9).
            return self.reported_within(&assigned.value);
        }
        // Gaps in a homogeneous packed trace give no evidence for
        // inference. GEN-8 reports an unresolved generic at the call.
        let empty_trace = argument.pack.is_some()
            && assigned
                .slot
                .is_some_and(|index| matches!(places.patterns[index], Type::Trace { .. }))
            && matches!(&argument.value.kind, hir::ExprKind::Trace(cells)
                if cells.iter().all(|cell| cell.value.is_none()));
        !empty_trace
    }

    /// GEN-7: true where the type of `value` waits for the pack entries an
    /// instance of the enclosing declaration gives: it reads one, itself or
    /// through a local whose own type is still open.
    fn awaits_pack_entry(&self, value: &Expr) -> bool {
        let packed = |parameter: &Parameter| parameter.pack.is_some();
        if self.env.inputs.pack_inputs.is_some()
            || !self.env.signature.parameters.iter().any(packed)
        {
            return false;
        }
        let mut awaits = false;
        value.walk(&mut |part| {
            awaits |= hir::needs_pack_inputs(part)
                || matches!(part.kind, ExprKind::Local(_) | ExprKind::Narrowed(_))
                    && !whole(&part.ty);
        });
        awaits
    }

    /// GEN-1c: widens the struct `found` holds where a later argument of type
    /// `actual` does. True where the argument can still widen it once its type
    /// settles, and the graph instance decides it again (GEN-7), as `replayed`
    /// says. The other fields are read as the struct found meanwhile.
    fn widen_or_reopen(&self, found: &mut Option<Argument>, actual: &Type, replayed: bool) -> bool {
        let Some(Argument::Type(decided)) = found else {
            return false;
        };
        if self.widens(decided, actual) {
            *decided = actual.clone();
        }
        // GEN-7: a later occurrence in this same argument may still
        // supply a parent of the intermediate type during replay.
        replayed && self.may_widen(decided)
    }

    /// GEN-2, GEN-8, CTRL-13: a generic call can need the result type
    /// even after all its inputs settle. Two such branches can disagree
    /// without that type. Leave their source for replay instead of keeping
    /// an incomplete call or the recovery type of the first branch.
    pub(super) fn read_waiting_result(
        &mut self,
        node: &SourceUse,
        read: impl FnOnce(&mut Self) -> Expr,
    ) -> Expr {
        self.read_waiting(node, Self::call_needs_result, read)
    }

    /// [`Typer::read_waiting_result`], where `waits` says whether what was read
    /// needs its place.
    pub(super) fn read_waiting(
        &mut self,
        node: &SourceUse,
        waits: impl FnOnce(&Self, &Expr) -> bool,
        read: impl FnOnce(&mut Self) -> Expr,
    ) -> Expr {
        if node.stateful_block() {
            return read(self);
        }
        let mark = self.mark();
        let before = self.results.diagnostics.len();
        let value = read(self);
        let waits = match &self.results.diagnostics.as_slice()[before..] {
            [] => waits(self, &value),
            [report] => matches!(&value.kind, ExprKind::If { otherwise: Some(other), .. }
                if report.primary == other.at
                    && report.code.as_str() == codes::TYPE_MISMATCH
                    && report.rule == Some(self.conditional_rule())),
            _ => false,
        };
        if waits && self.may_reread() {
            self.take_back(mark, false);
            return Expr::unsettled(ExprKind::Unread, Type::Hole, node.at());
        }
        value
    }

    /// GEN-2, EXPR-5: try the partial slot before reading the call alone.
    fn read_in_part(&mut self, node: &SourceUse, slot: &Slot, takes: Takes) -> Expr {
        self.read_waiting_result(node, |typer| {
            let reported = typer.results.diagnostics.len();
            let mark = typer.mark();
            let value = typer.argument(None, node, Some((slot, false)), takes).value;
            if typer.results.diagnostics.len() == reported || !typer.may_reread() {
                return value;
            }
            typer.take_back(mark, false);
            typer.read_source(node, Some(&Type::Hole))
        })
    }

    /// GEN-1c, GEN-7: reads the field or argument `node`, whose `slot` names a
    /// struct that a later one can still widen. It is read as that struct,
    /// which a keyed literal takes its fields from (TYPE-5). One that is
    /// another struct is read alone, for the wider one may take both. The
    /// graph instance reads it again in the place it then has. For a block
    /// with statements the instance fits its value there (CTRL-10), and
    /// a keyed tail of a constructor field takes the settled struct's schema.
    /// The branches of an `if` at its tail can be structs of their own, and a
    /// tail that only the struct found so far gives a type is kept to be judged.
    /// `kept` is the reading of the argument already made.
    fn reopened_field(
        &mut self,
        (position, index): (usize, usize),
        (node, kept): (&SourceUse, Option<Expr>),
        (slot, takes): (&Slot, Takes),
        contextual: &mut Vec<hir::ContextualArgument>,
    ) -> hir::Argument {
        let facts = self.argument_facts();
        let reported = self.results.diagnostics.len();
        let mark = self.mark();
        let settled = kept.is_some();
        // Whether the value was read as the struct found so far.
        let mut placed = !settled;
        let mut argument = match kept {
            Some(value) => hir::Argument {
                parameter: Some(index),
                pack: None,
                value: if whole(&value.ty)
                    && self.may_widen(&value.ty)
                    && !self.admits(&slot.ty, &value.ty)
                {
                    value
                } else {
                    self.fit_prepared_argument(value, slot, false, takes)
                },
            },
            None => self.argument(Some(index), node, Some((slot, false)), takes),
        };
        if !settled
            && self.results.diagnostics.len() != reported
            && !node.ungrouped().view().keyed()
            && self.may_reread()
        {
            self.take_back(mark, false);
            let mark = self.mark();
            argument.value = self.read_source(node, None);
            self.keep_branch_structs(&mut argument.value, &slot.ty, reported);
            if self.results.diagnostics.len() != reported || !self.may_widen(&argument.value.ty) {
                self.take_back(mark, false);
                argument = self.argument(Some(index), node, Some((slot, false)), takes);
            } else {
                placed = false;
                if has_ordered_block(node) {
                    self.retain_tails(node, &[]);
                }
            }
        } else if !settled && self.results.diagnostics.len() == reported && has_ordered_block(node)
        {
            self.retain_placed_tails(node, &argument.value.ty);
        }
        if !has_ordered_block(node)
            && self.results.diagnostics.len() == reported
            && whole(&argument.value.ty)
        {
            self.retain_read(super::Read::Contextual, node.at(), node.view());
            contextual.push(hir::ContextualArgument {
                position,
                at: node.at(),
                facts,
                partial: Vec::new(),
                // GEN-7: a tuple fitted to a provisional parent must offer
                // its own type once its last entry settles.
                offers: (!waiting_for_part(self, &argument.value))
                    .then(|| argument.value.ty.clone()),
                last: false,
                // GEN-2e: what it took from that struct is no type of its own.
                ordered: placed && reads_by_place(self.env.program, node),
            });
        }
        argument
    }

    /// GEN-1c, GEN-7, CTRL-10: two branches of `value` that are different
    /// structs are no fault yet where a later field can widen the struct `slot`
    /// to a parent of both. Where that is all that was reported since
    /// `reported`, each branch keeps its own struct, and the whole has the type
    /// of one that `slot` does not admit, so that the settled place judges them.
    fn keep_branch_structs(&mut self, value: &mut Expr, slot: &Type, reported: usize) {
        if self.results.diagnostics.len() == reported {
            return;
        }
        let mut read = value.clone();
        let mut joined = Vec::new();
        if self
            .join_branch_structs(&mut read, slot, &mut joined)
            .is_none()
        {
            return;
        }
        let rule = self.conditional_rule();
        let only_branches = self.results.diagnostics.as_slice()[reported..]
            .iter()
            .all(|report| {
                report.code.as_str() == codes::TYPE_MISMATCH
                    && report.rule == Some(rule)
                    && joined.contains(&report.primary)
            });
        if only_branches {
            self.results.drop_diagnostics(reported);
            *value = read;
        }
    }

    /// The type [`Self::keep_branch_structs`] gives `value`, set on each block
    /// and `if` down to its tails. `joined` takes where each `else` beside
    /// another value is. `None` where a tail is no struct that can be widened.
    fn join_branch_structs(
        &self,
        value: &mut Expr,
        slot: &Type,
        joined: &mut Vec<Location>,
    ) -> Option<Type> {
        let ty = match &mut value.kind {
            ExprKind::Block {
                value: Some(tail),
                returns: false,
                ..
            } => self.join_branch_structs(tail, slot, joined)?,
            ExprKind::If {
                then,
                otherwise: Some(otherwise),
                inference,
                ..
            } => match inference {
                hir::IfInference::Both => {
                    let first = self.join_branch_structs(then, slot, joined)?;
                    let second = self.join_branch_structs(otherwise, slot, joined)?;
                    joined.push(otherwise.at);
                    // The settled place gives the type, not the branches.
                    *inference = hir::IfInference::None;
                    if self.admits(slot, &first) {
                        second
                    } else {
                        first
                    }
                }
                // CTRL-5: a branch that returns has no part in the type.
                hir::IfInference::Then => self.join_branch_structs(then, slot, joined)?,
                hir::IfInference::Otherwise => self.join_branch_structs(otherwise, slot, joined)?,
                hir::IfInference::None => return None,
            },
            _ if whole(&value.ty) && self.may_widen(&value.ty) => return Some(value.ty.clone()),
            _ => return None,
        };
        value.ty.clone_from(&ty);
        Some(ty)
    }

    /// GEN-2e, GEN-7, EXPR-5: the block `node` was read as `ty`, the struct
    /// found so far. Keeps each tail whose type turns on that struct, as of
    /// `Box(value: 1)`, with what is known there, for the instance to read
    /// again where the field is widened ([`Typer::replay_widened_tails`]). One
    /// that only that struct gives a type, as `Box(value: null)`, then rejects.
    fn retain_placed_tails(&mut self, node: &SourceUse, ty: &Type) {
        let generic = matches!(not_null(Some(ty)), Some(Type::Named { arguments, .. })
            if !arguments.is_empty());
        if !generic {
            return;
        }
        if placed_tails(node).is_empty() || !self.may_reread() {
            return;
        }
        let mark = self.mark();
        let before = self.results.diagnostics.len();
        self.read_source(node, None);
        let lacking: Vec<_> = self.results.diagnostics.as_slice()[before..]
            .iter()
            .filter(|report| lacks_place(report))
            .map(|report| report.primary.span)
            .collect();
        self.take_back(mark, false);
        self.retain_tails(node, &lacking);
    }

    /// GEN-7, CTRL-10: keeps each tail of the block `node` whose type can turn
    /// on its place, with what is known there. `lacking` is where one reported
    /// that it has no type without its place.
    fn retain_tails(&mut self, node: &SourceUse, lacking: &[hgl_source::Span]) {
        for tail in placed_tails(node) {
            let own = tail.span();
            let lacks = lacking
                .iter()
                .any(|span| own.start <= span.start && span.end <= own.end);
            if (lacks || reads_by_place(self.env.program, &tail))
                && let Some(facts) = self.tail_facts.get(&tail.at()).cloned()
            {
                self.retain_read(super::Read::Leaf, tail.at(), tail.view());
                self.keep_facts(&tail, facts);
            }
        }
    }

    /// ERR-3, ERR-12, GEN-7: notes what is known where the block tail `node` of
    /// a generic graph is about to be read. Its block's scope has ended by the
    /// time [`Self::retain_tails`] keeps the tail.
    pub(super) fn note_tail_facts(&mut self, node: &SourceUse) {
        if !self.modes.graph() || self.env.signature.generics.is_empty() {
            return;
        }
        let facts = self.argument_facts();
        self.tail_facts
            .entry(ungrouped(node.clone()).at())
            .and_modify(|known| known.retain(|fact| facts.contains(fact)))
            .or_insert(facts);
    }

    /// GEN-1c, GEN-2e: whether a field read as `value`, to see if it widens
    /// the parameter `widenable` that an earlier field decided, is read
    /// again as what `found` then says: a constructor takes its generic
    /// arguments from it, and what it lacked with nothing expected, among
    /// the reports from `reported` on, is no report.
    fn reads_field_again(
        &mut self,
        value: &Expr,
        widenable: Option<usize>,
        found: &[Option<Argument>],
        reported: usize,
    ) -> bool {
        let fits = widenable.is_some_and(|generic| {
            matches!(&found[generic], Some(Argument::Type(decided))
                if whole(&value.ty) && self.admits(decided, &value.ty))
        });
        (!fits || self.results.diagnostics.len() != reported) && self.may_reread()
    }

    /// OPS-2, GEN-16: a callback read against its reflected template is
    /// part checked once the shared packs have settled and every argument
    /// has taken its place. Each error reported since the packs were read
    /// rejects what it is about: one in a callback, that callback (a
    /// sibling that fits is still checked), but for one in a kept lambda's
    /// body, which is its reading's (FN-17, CTRL-12), not one where the
    /// lambda begins; one in another argument,
    /// each callback reflecting a pack that argument's parameter names,
    /// as `Ps[key]` or `...Ps` (GEN-10, GEN-17); one in no argument, as
    /// a count held where the call closes, the call, so every callback.
    /// A count fault of a callback's own reflected pack (`owned`, by its
    /// index among the reports) is that callback's, which is not
    /// deferred, wherever it is placed. Gives the positions of the
    /// callbacks rejected.
    fn check_deferred_parts(
        &mut self,
        (deferred, owned): (Vec<(usize, Expr)>, &[usize]),
        before: usize,
        (assigned, slots, patterns): (&[Assigned], &[Slot<'_>], &[&Type]),
        generics: &[GenericParameter],
    ) -> Vec<usize> {
        if deferred.is_empty() {
            return Vec::new();
        }
        let reflected = |position: usize| -> Option<Location> {
            let slot = assigned[position].slot?;
            match patterns[slot] {
                Type::Function(template) => Some(template.named_pack.as_ref()?.at),
                _ => None,
            }
        };
        let mut call = false;
        let mut callbacks = Vec::new();
        let mut packs = Vec::new();
        for (index, diagnostic) in self.results.diagnostics.as_slice()[before..]
            .iter()
            .enumerate()
        {
            // The owned faults are told by which report they are, not by
            // where: another count can be held at the same close.
            if diagnostic.severity != Severity::Error || owned.contains(&(before + index)) {
                continue;
            }
            let Some(position) = assigned
                .iter()
                .position(|entry| overlaps(diagnostic.primary, entry.value.at()))
            else {
                call = true;
                continue;
            };
            let Some(slot) = assigned[position].slot else {
                continue;
            };
            if matches!(patterns[slot], Type::Function(_)) {
                // FN-17, CTRL-12: an error in a kept lambda's body is one
                // reading's, as a field loop's for one field: each of its
                // callbacks is judged by its own reading
                // ([`Typer::check_selected_callback`], #1786). One that
                // begins where the lambda does, as a shared pack's
                // mismatch with it (GEN-17), rejects the lambda.
                let body = deferred.iter().any(|(at, value)| {
                    *at == position
                        && kept_lambda(value)
                        && diagnostic.primary.span.start != assigned[position].value.at().span.start
                });
                if !body {
                    callbacks.push(position);
                }
                continue;
            }
            packs.extend(super::dependent_packs::named_packs(patterns[slot]));
            if let Some(generic) = slots[slot].type_pack {
                packs.push(generics[generic].at);
            }
        }
        let mut rejected = Vec::new();
        for (position, value) in deferred {
            let pack = reflected(position);
            if !call
                && !callbacks.contains(&position)
                && pack.is_none_or(|pack| !packs.contains(&pack))
            {
                self.check_selected_callback(&value);
            } else {
                rejected.push(position);
            }
        }
        rejected
    }

    /// GEN-17c, GEN-32. A tuple holding the caller's whole named pack
    /// has the same width as the spread, including its required keys.
    pub(super) fn call_pack_widths(&self, pack: &hir::TypePackArgument) -> (u64, Option<u64>) {
        let signature = self.env.signature;
        if let [Type::Parameter { at, .. }] = pack.types.as_slice()
            && pack.forwarded_from == Some(*at)
            && signature.parameters.iter().any(|input| {
                input.pack == Some(Pack::Named)
                    && input
                        .type_pack(&signature.generics)
                        .is_some_and(|index| signature.generics[index].at == *at)
            })
        {
            return self.stated_widths(*at);
        }
        tuple_pack_cardinality(pack, &signature.generics, self.env.program)
    }

    /// GEN-10: every length the enclosing tuple admits must fit the
    /// callee's pack, rather than counting one symbolic marker as one type.
    pub(super) fn check_tuple_pack(
        &mut self,
        at: Location,
        generic: &GenericParameter,
        pack: &hir::TypePackArgument,
    ) -> bool {
        self.check_tuple_pack_for(at, generic, pack, Takes::Parameters)
    }

    /// GEN-10: an inferred struct pack uses the generic argument count code.
    pub(super) fn check_tuple_pack_for(
        &mut self,
        at: Location,
        generic: &GenericParameter,
        pack: &hir::TypePackArgument,
        takes: Takes,
    ) -> bool {
        let GenericKind::Pack { minimum, maximum } = generic.kind else {
            return true;
        };
        let (lower, upper) = self.call_pack_widths(pack);
        if super::unification::widths_fit((lower, upper), (minimum, maximum)) {
            return true;
        }
        let code = match takes {
            Takes::Fields => codes::GENERIC_ARGUMENT_COUNT,
            Takes::Parameters => codes::PACK_CARDINALITY,
        };
        if upper == Some(lower) {
            self.report_pack_width(code, at, &generic.name, (minimum, maximum), lower);
        } else {
            self.results.diagnostics.emit(error(
                Category::Type,
                code,
                at,
                format!(
                    "the tuple's forwarded pack does not guarantee the cardinality of `{}`",
                    generic.name
                ),
                "GEN-10",
            ));
        }
        false
    }
}

/// GEN-2b: an aggregate with a contextual hole may determine a scalar or
/// one side of a split. Never let a partial binding reserve a slot.
pub(super) fn infer_complete(
    pattern: &Type,
    actual: &Type,
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
) {
    if whole(actual) {
        infer(pattern, actual, generics, found);
        return;
    }
    let mut trial = found.to_vec();
    infer(pattern, actual, generics, &mut trial);
    for (slot, binding) in found.iter_mut().zip(trial) {
        if slot.is_none() && !matches!(&binding, Some(Argument::Type(ty)) if !whole(ty)) {
            *slot = binding;
        }
    }
}

impl Typer<'_> {
    /// EXPR-9, GEN-2, GEN-7: `node` read for what it says of the `generics`
    /// that `pattern`, its place, names, with nothing else expected of it but
    /// `expected`. Brackets are the collection the place writes, as they are
    /// where the source reads them.
    pub(super) fn read_offer(
        &mut self,
        node: &SourceUse,
        (pattern, generics): (&Type, &[GenericParameter]),
        expected: Option<&Type>,
    ) -> Expr {
        let found = vec![None; generics.len()];
        let own = unfound(generics, &found);
        let first = first_place((pattern, node), &own, generics, &found, None);
        let selected = matches!(*first, Type::Dict { .. }).then_some(&*first);
        let mut value = self.read_source(node, selected.or(expected));
        if typed_by_place(node) {
            let read = std::mem::replace(&mut value.ty, Type::Unknown);
            value.ty = collected(pattern, &value, read);
        }
        value
    }

    /// EXPR-9, GEN-2, GEN-7: keeps an entry of a list or a set, or a dictionary
    /// key or value, whose siblings have no type yet, for a generic graph's
    /// instance to read again in the type they settle as. One whose type does not
    /// turn on its place is not kept. Returns whether it is.
    pub(super) fn retain_entry(&mut self, node: &SourceUse) -> bool {
        if !self.modes.graph()
            || self.env.signature.generics.is_empty()
            || !reads_by_place(self.env.program, node)
        {
            return false;
        }
        let facts = self.argument_facts();
        self.retain_read(super::Read::Contextual, node.at(), node.view());
        self.keep_facts(node, facts);
        true
    }

    /// GEN-8, EXPR-9: for each of `entries` of the literal `node`, whether it
    /// holds a generic call at any depth, whose result its place may decide.
    /// The calls are found once for the outermost literal, and the literals
    /// nested in it look theirs up.
    pub(super) fn hold_generic_calls<'e>(
        &mut self,
        node: &SourceUse,
        entries: impl Iterator<Item = &'e SourceUse>,
    ) -> Vec<bool> {
        let program = self.env.program;
        let known = (self.literal_calls.take()).filter(|calls| calls.cover(node));
        let calls = known.unwrap_or_else(|| calls_in_literal(program, node));
        let held = entries.map(|entry| calls.any_in(entry.at())).collect();
        self.literal_calls = Some(calls);
        held
    }

    /// GEN-7: keeps the `facts` known at the retained `node` for its replay.
    /// Two readings of it keep what both know.
    fn keep_facts(&mut self, node: &SourceUse, facts: Vec<hir::ArgumentFact>) {
        let entries = self.sources.entries.get_or_insert_default();
        std::sync::Arc::make_mut(entries)
            .entry((node.view().site().owner, node.at()))
            .and_modify(|known| known.retain(|fact| facts.contains(fact)))
            .or_insert(facts);
    }

    /// EXPR-9, GEN-2b: keeps the argument `node`, read as `value`, for its
    /// graph instance to read again, where `facts` says that it waits for its
    /// place and it still lacks a type or can never decide a pack. One that
    /// `offers` a type of its own is kept for the place alone.
    fn keep_contextual(
        &mut self,
        node: &SourceUse,
        (pattern, generics): (&Type, &[GenericParameter]),
        (position, value): (usize, &Expr),
        (facts, offers): (Option<Vec<hir::ArgumentFact>>, Option<Type>),
    ) -> Option<hir::ContextualArgument> {
        let facts = facts?;
        let partial = partial_packs(node, pattern, generics);
        let settled = whole(&value.ty) && partial.is_empty();
        if settled && offers.is_none() {
            return None;
        }
        self.retain_read(super::Read::Contextual, node.at(), node.view());
        Some(hir::ContextualArgument {
            position,
            at: node.at(),
            facts,
            partial,
            offers: offers.filter(|_| settled),
            last: false,
            ordered: false,
        })
    }
}

/// Whether a pack takes its types from its context.
#[ext(ContextualPacks)]
impl Program {
    /// GEN-7, FN-17: a contextual pack argument can require settlement
    /// even if the graph has no operator selections. Check the retained
    /// call itself because speculative reads can also leave sources.
    pub(crate) fn has_contextual_pack(&self, (module, declaration): (usize, usize)) -> bool {
        let unit = &self.modules[module];
        let Some(Some(body)) = unit.bodies.get(declaration) else {
            return false;
        };
        if !self
            .graph_sources
            .contains_key(&unit.declarations[declaration].typing_owner())
        {
            return false;
        }
        let mut pending = false;
        hir::walk_statements(&body.statements, &mut |expression| {
            pending |= matches!(&expression.kind, hir::ExprKind::Call {
                callee: hir::Callee::Function { contextual, type_packs, .. }, ..
            } if !contextual.is_empty() && !type_packs.is_empty());
        });
        pending
    }
}

/// EXPR-8, EXPR-9, TYPE-5: an aggregate or constructor may need
/// its place only for a nested leaf. Stop at independent expressions.
pub(super) fn contains_contextual_leaf(program: &Program, node: &SourceUse) -> bool {
    let mut needed = false;
    node.visit(|part| {
        let part = part.ungrouped();
        needed |= takes_its_type(&part) || part.empty_collection();
        if needed || part.view().aggregate().is_some() {
            return !needed;
        }
        // CTRL-10: a block and an `if` pass their place to their values.
        let values = [part.tail().filter(|_| part.block())]
            .into_iter()
            .chain([true, false].map(|yes| part.branch(yes).filter(|_| part.conditional())));
        needed |= values
            .flatten()
            .any(|value| contains_contextual_leaf(program, &value));
        let Some(callee) = part.callee() else {
            return false;
        };
        matches!(program.binding_of(callee.owner, callee.used),
            Some(Binding::Declarations { module, declarations }) if declarations.iter().any(|index|
                matches!(program.modules[*module].declarations[*index].kind, DeclarationKind::Struct)))
    });
    needed
}

/// FN-8, GEN-10b: a value pack can supply a witness even though
/// its elements are collected after the ordinary inference pass.
fn supplies_pack(slots: &[Slot], assigned: &[Assigned], index: usize) -> bool {
    assigned.iter().any(|entry| {
        entry
            .slot
            .is_some_and(|slot| slots[slot].type_pack == Some(index))
            && !needs_argument_place(&entry.value)
    })
}

/// The generic calls in the list or set literal `node`.
fn calls_in_literal(program: &Program, node: &SourceUse) -> LiteralCalls {
    let calls = (node.operations())
        .filter(|part| generic_call(program, part))
        .map(|part| part.at().span.start);
    LiteralCalls::new(node, calls.collect())
}

/// GEN-2, GEN-8: a generic value call or construction, which can take its
/// arguments from its place.
fn generic_call(program: &Program, node: &SourceUse) -> bool {
    (node.ungrouped().callee()).is_some_and(|callee| result_by_place(program, &callee))
}

/// GEN-8, CTRL-10: a call or conditional whose result can take
/// its type from a sibling. Stateful blocks keep their ordered reading.
pub(super) fn contextual_result(program: &Program, node: &SourceUse) -> bool {
    let value = node.ungrouped();
    let generic_call = |part: &SourceUse| generic_call(program, part);
    generic_call(&value)
        || value.conditional()
            && !value.stateful_block()
            && [true, false].into_iter().any(|yes| {
                value.branch(yes).is_some_and(|arm| {
                    let tail = arm.tail().filter(|_| arm.block()).unwrap_or(arm);
                    generic_call(&tail)
                })
            })
}

/// CTRL-10: the tails of `node` that can be read again in its place. A keyed
/// literal and a leaf that only its place gives a type are settled apart.
fn placed_tails(node: &SourceUse) -> Vec<SourceUse> {
    let mut tails = Vec::new();
    // The visitor stops at a tail that answers true: none does here.
    branch_has_tail(node, |tail| {
        if !tail.view().keyed() && !contextual_leaf(tail.view()) {
            tails.push(tail.clone());
        }
        false
    });
    tails
}

/// GEN-2, EXPR-5, EXPR-9: whether the type `node` has turns on its place,
/// though it has one alone: the entries of an aggregate take theirs from it,
/// a generic value function or struct its arguments through the result, and
/// an operator's call the operands that do so themselves.
pub(super) fn reads_by_place(program: &Program, node: &SourceUse) -> bool {
    let node = node.ungrouped();
    if node.view().aggregate().is_some() {
        return true;
    }
    // CTRL-10: a block and an `if` pass their place to their values.
    let mut values = [node.tail().filter(|_| node.block())]
        .into_iter()
        .chain([true, false].map(|yes| node.branch(yes).filter(|_| node.conditional())))
        .flatten()
        .peekable();
    if values.peek().is_some() {
        return values.any(|value| {
            is_integer_written(&value.ungrouped()) || reads_by_place(program, &value)
        });
    }
    if node.is_operation() {
        // A long chain of symbols is as deep as it is long: no recursion.
        let mut waiting = vec![node];
        while let Some(part) = waiting.pop() {
            if part.is_operation() {
                waiting.extend(typed_operands(&part).iter().map(SourceUse::ungrouped));
            } else if reads_by_place(program, &part) {
                return true;
            }
        }
        return false;
    }
    node.callee().is_some_and(|callee| {
        result_by_place(program, &callee)
            || calls_operator(program, &callee)
                && (arguments_of(&node).iter()).any(|(_, given)| reads_by_place(program, given))
    })
}

/// EXPR-5: the operands of the symbol `node` that its place can give a type:
/// none of a comparison or a connective, which is a `bool` in any place.
fn typed_operands(node: &SourceUse) -> Vec<SourceUse> {
    let operands: &[Operand] = match node.term() {
        Term::Apply {
            head: Head::Identity(CoreName::Binary(operator)),
            ..
        } if !operator.is_comparison()
            && !matches!(operator, BinaryOperator::And | BinaryOperator::Or) =>
        {
            &[Operand::Left, Operand::Right]
        }
        Term::Apply {
            head: Head::Identity(CoreName::Unary(UnaryOperator::Negate)),
            ..
        } => &[Operand::Sole],
        _ => &[],
    };
    operands
        .iter()
        .filter_map(|&slot| node.operand(slot))
        .collect()
}

/// GEN-4: whether `callee` names an operator.
fn calls_operator(program: &Program, callee: &SourceUse) -> bool {
    matches!(program.binding_of(callee.owner, callee.used),
    Some(Binding::Declarations { module, declarations }) if declarations.iter().all(|index| {
        program.modules[*module].declarations[*index].kind == DeclarationKind::Operator
    }))
}

/// GEN-2: whether `callee` names a generic value function or struct, whose
/// result gives its generic arguments.
fn result_by_place(program: &Program, callee: &SourceUse) -> bool {
    matches!(program.binding_of(callee.owner, callee.used),
    Some(Binding::Declarations { module, declarations }) if declarations.iter().all(|index| {
        match &program.modules[*module].details[*index] {
            Detail::Callable(signature) => {
                !signature.generics.is_empty()
                    && program.modules[*module].declarations[*index].kind.role()
                        == Some(Role::Value)
            }
            Detail::Struct(structure) => !structure.generics.is_empty(),
            _ => false,
        }
    }))
}

/// EXPR-9: whether `node` writes brackets where `pattern`, its place, can say
/// that they are a set or a dictionary.
fn brackets_select(pattern: &Type, node: &SourceUse) -> bool {
    pattern.any_part(
        &|part| matches!(part, Type::Set(_) | Type::Dict { .. }),
        &|_| false,
    ) && super::braces::contains_sequence(node.view())
}

/// FN-17b/d: placing a template replaces an open P with a hole at
/// each occurrence. Its fixed inputs must still admit the same type.
/// Compare only aligned positions, before a pack or a possible lift.
fn repeated_inputs_agree(pattern: &Type, template: &FunctionType, actual: &FunctionType) -> bool {
    let Type::Function(original) = pattern else {
        return true;
    };
    if template.value != actual.value {
        return true;
    }
    let mut seen: Vec<(Location, &Type)> = Vec::new();
    for ((written, placed), supplied) in original
        .ordinary_parameters()
        .zip(template.ordinary_parameters())
        .zip(actual.ordinary_parameters())
    {
        if supplied
            .declared()
            .is_some_and(|parameter| parameter.pack.is_some())
        {
            break;
        }
        if let Type::Parameter { at, .. } = written.ty()
            && matches!(placed.ty(), Type::Unknown | Type::Hole)
        {
            if seen.iter().any(|(other, ty)| {
                other == at && super::fit::known_same(ty, supplied.ty()) == Some(false)
            }) {
                return false;
            }
            seen.push((*at, supplied.ty()));
        }
    }
    true
}

/// Each written type of `signature` beside the type the receiving template
/// gives it: its result, then its inputs in declared order (GEN-2, FN-17).
pub(super) fn reference_equations<'t>(
    signature: &'t Signature,
    template: &'t FunctionType,
) -> Vec<(&'t Type, &'t Type)> {
    let ordinary = signature
        .parameters
        .iter()
        .filter(|input| !input.configuration)
        .map(|input| &input.ty);
    signature
        .result
        .iter()
        .zip(&template.result)
        .chain(ordinary.zip(template.ordinary_parameters().map(FunctionParameter::ty)))
        .collect()
}

/// The source and raw arguments shared across trials of a reference.
pub(super) struct ReferenceBindings<'a> {
    /// The arguments at the written reference, when present.
    pub(super) specified: Option<&'a CallArguments>,
    /// Each argument at the generic parameter it supplies.
    pub(super) explicit: ExplicitGenerics<'a>,
}

/// Explicit arguments to ordinary generics and to the positional type
/// pack, which has no single type (GEN-8, GEN-10).
pub(super) struct ExplicitGenerics<'a> {
    /// The written inputs in the same order as CallArguments (GEN-8).
    pub(super) sources: Vec<Option<Written<'a>>>,
    /// Types or constants aligned with the declared generic parameters.
    pub(super) fixed: Vec<Option<Argument>>,
    /// True when one of the arguments was already reported.
    pub(super) faulty: bool,
    /// The complete type sequence the call writes for the positional pack.
    pub(super) pack: Option<hir::TypePackArgument>,
}

/// The generic parameters of `signature` that the first `count` arguments a
/// call writes give (GEN-8, GEN-8b): one for each before the first pack, then
/// the [`written_pack`], which takes all the rest.
pub(super) fn given_slots(signature: &Signature, count: usize) -> Vec<usize> {
    let slots = signature.written_generics();
    let is_pack =
        |index: &usize| matches!(signature.generics[*index].kind, GenericKind::Pack { .. });
    let first_pack = slots.iter().copied().find(is_pack);
    let mut given: Vec<_> = (slots.into_iter())
        .take_while(|index| !is_pack(index))
        .collect();
    if count > given.len() {
        given.extend(written_pack(signature, first_pack));
    } else {
        given.truncate(count);
    }
    given
}

/// The type pack whose types a call of `signature` writes: a positional
/// value pack's, or else the first that is no named pack, `first_pack`
/// (GEN-8b).
fn written_pack(signature: &Signature, first_pack: Option<usize>) -> Option<usize> {
    let generics = &signature.generics;
    signature
        .parameters
        .iter()
        .find(|parameter| parameter.pack == Some(Pack::Positional))
        .and_then(|parameter| type_pack(parameter, generics))
        .or_else(|| {
            first_pack.filter(|&index| {
                // GEN-8b, GEN-14a: a call writes a pack's types whether
                // or not a parameter uses it. A function's parameters
                // give the pack of its keys (GEN-17).
                let keys = signature.parameters.iter().any(|parameter| {
                    parameter.ty.any_part(
                        &|part| {
                            matches!(part, Type::Function(function)
                                if function.named_pack.as_ref()
                                    .is_some_and(|pack| pack.at == generics[index].at))
                        },
                        &|_| false,
                    )
                });
                !keys
                    || signature.parameters.iter().any(|parameter| {
                        // GEN-30 (proposed): `...Ts`, or a pattern of
                        // the pack, among a tuple's elements or a
                        // struct's arguments.
                        parameter.ty.any_part(
                            &|part| match part {
                                Type::Tuple(elements) => elements
                                    .iter()
                                    .any(|ty| expanded_pack(ty, generics) == Some(index)),
                                Type::Named { arguments, .. } => arguments.iter().any(|argument| {
                                    matches!(argument, Argument::Type(ty)
                                    if expanded_pack(ty, generics) == Some(index))
                                }),
                                _ => false,
                            },
                            &|_| false,
                        )
                    })
            })
        })
}

/// The places a call's arguments are given to, where their types name
/// generic parameters to be found from the arguments (GEN-2).
pub(super) struct Places<'s> {
    /// Each place: its name, whether it must be given, the pack it is.
    pub(super) slots: &'s [Slot<'s>],
    /// The type each place is declared with, generic parameters and
    /// all. One for each of `slots`.
    pub(super) patterns: Vec<&'s Type>,
    /// The generic parameters being found.
    pub(super) generics: &'s [GenericParameter],
    /// The declaration they are of, whose `requires` may bind them.
    pub(super) declaration: &'s Declaration,
    /// GEN-2b.8: arguments fixed explicitly or by a result key.
    pub(super) fixed_keys: Vec<Location>,
    /// True when nothing later says more of these places: the call's
    /// own place is known, or it has none. False while the call is read
    /// before its place is, which may yet say what a parameter is.
    pub(super) settled: bool,
    /// The result of a call whose own place is not known yet. A parameter
    /// it does not name is one that place says nothing of.
    pub(super) awaited: Option<&'s Type>,
    /// The names that are no place's: a named argument under one gives
    /// a generic value parameter of the callee (GEN-8), and is read
    /// with the call's generic arguments.
    pub(super) aside: &'s [&'s str],
    /// What the call gives those: each with the position of its
    /// parameter among `generics`.
    pub(super) values: &'s [(usize, SourceUse)],
    /// The written types of a call's positional type pack, when given.
    pub(super) written_pack: Option<(usize, &'s [Type])>,
    /// A requested result kept until the inputs determine whether they can
    /// supply its payload or leave it open.
    pub(super) result_fallback: Option<(&'s Type, &'s Type)>,
    /// The default of each generic value parameter that has one (GEN-2):
    /// an entry for each of `generics`, or none at all.
    pub(super) defaults: Vec<Option<Constant>>,
    /// A callable declaration whose callbacks may reflect parameter packs.
    pub(super) callable: Option<super::Candidate<'s>>,
    /// The core activity query checks a projected pack child's shape in
    /// its instance before rejecting it as an indirect input (TIME-9).
    pub(super) defer_endpoint_child: bool,
}

impl Places<'_> {
    /// TYPE-25.7: a collection can add parts to an already known
    /// struct, including one inside a tuple or list.
    fn has_open_key(&self, program: &Program, pattern: &Type, found: &[Option<Argument>]) -> bool {
        self.generics.iter().zip(found).any(|(generic, given)| {
            matches!(given, Some(Argument::Type(ty))
                if !self.fixed_keys.contains(&generic.at)
                    && ty.any_part(&|ty| matches!(ty, Type::Named { kind: NamedKind::Struct, .. }), &|_| false)
                    && key_mentions(program, pattern, generic.at))
        })
    }
}

/// What [`Typer::infer_arguments`] read.
pub(super) struct Inferred {
    /// The written operands needed for Core checks.
    pub(super) checked: super::arguments::CheckedArguments,
    /// Every argument, each fitted to its place.
    pub(super) arguments: Vec<hir::Argument>,
    /// What is known of each generic parameter.
    pub(super) found: Vec<Option<Argument>>,
    /// Which bindings came from arguments and can still change in a graph instance (GEN-2b).
    pub(super) by_argument: Vec<bool>,
    /// What gave each entry of `found` (GEN-2b), as the inference left it.
    /// What the caller then opens again or settles in `found` is not in it.
    pub(super) sources: Sources,
    /// True when an argument other than `null` and `.member`, which
    /// have no type of their own, has no whole type or can still widen
    /// a binding in the instance (GEN-7).
    pub(super) unknown: bool,
    /// What the `requires` and the defaults resolved of `found`.
    pub(super) omitted: Omitted,
    /// The context-dependent arguments still waiting on graph types.
    pub(super) contextual: Vec<hir::ContextualArgument>,
    /// The type parameters that a field still to settle can widen: `found`
    /// has the struct decided so far (GEN-1c).
    pub(super) reopened: Vec<Location>,
    /// Generic packs with an element that has no type of its own
    /// (GEN-8, ERR-2), even when an instance selects other argument types.
    pub(super) missing_pack_context: Vec<usize>,
    /// Fixed leading inputs of callbacks whose tails are supplied by values.
    pub(super) value_prefixes: Vec<hir::TypePackArgument>,
    /// Packs determined by static callback reflection (GEN-17).
    pub(super) type_packs: Vec<hir::TypePackArgument>,
    /// True when a pack declared for a callback rejected its arguments
    /// at the call (FN-8). Its keys are then not known, so no instance
    /// of the callee is made.
    pub(super) rejected_dependent: bool,
}

/// The arguments of one call as [`Typer::infer_arguments`] reads them.
/// The vectors that say something of each argument are in written order.
struct GivenArguments<'s> {
    /// Each argument, tied to its place.
    assigned: Vec<Assigned>,
    /// True when a spread gives a number of arguments not known here.
    computed: bool,
    /// The pack declared for a callback, by its position among the
    /// generic parameters (FN-8).
    dependent_pack: Option<usize>,
    /// True when that pack rejected its arguments.
    rejected_dependent: bool,
    /// The reading of each that is kept.
    values: Vec<Option<Expr>>,
    /// True for a value kept from its first reading that is not
    /// then fitted to its place.
    unfitted: Vec<bool>,
    /// The first argument that holds an ordered block (CTRL-10), or how
    /// many there are.
    first_block: usize,
    /// The positions in the order they are read first (GEN-12).
    order: Vec<usize>,
    /// The types of places that the source pass reads with what the
    /// arguments alone say: a parameter one names is not left for later.
    source_contexts: Vec<&'s Type>,
    /// The types of the constructor's fields that have no type of their own,
    /// as of `null` or `ok(1)`. The source pass reads these too, but a struct
    /// that a later field widens has them read again (`Typer::reopened_field`).
    replayed_fields: Vec<&'s Type>,
}

impl GivenArguments<'_> {
    /// GEN-2, GEN-12: where the type and pack parameters are declared that
    /// are left to an earlier input in `late`, one the instance settles.
    fn withheld(&self, generics: &[GenericParameter], late: &HashSet<Location>) -> Vec<Location> {
        generics
            .iter()
            .filter(|generic| {
                late.contains(&generic.at)
                    && matches!(generic.kind, GenericKind::Type | GenericKind::Pack { .. })
                    && !self.reads_at_source(generic.at)
            })
            .map(|generic| generic.at)
            .collect()
    }

    /// Whether the source pass reads a place that names the parameter
    /// declared at `at`, which is then not left for the instance to decide.
    fn reads_at_source(&self, at: Location) -> bool {
        self.source_contexts
            .iter()
            .chain(&self.replayed_fields)
            .any(|ty| mentions(ty, &[at]))
    }
}

/// What decided a generic parameter of a call. The first that says what it is
/// decides it, in the order of GEN-2b, condition 1.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Source {
    /// What the call writes, or the type of a value written for a generic
    /// value parameter (GEN-8, GEN-13).
    Written,
    /// The type that the place of the call expects of the result.
    Place,
    /// One argument: an ordinary one, a field or a callback (GEN-12, FN-17).
    Argument,
    /// The tuples among the arguments together, where none of them alone
    /// says how its types divide (GEN-3, GEN-10).
    Tuples,
    /// Nothing that the call gives: the `requires` or a default (GEN-2d).
    Omitted,
}

/// The [`Source`] of each generic parameter's binding, in declared order, as
/// of the last [`Sources::record`]. `None` is of a parameter that nothing had
/// decided then.
pub(super) struct Sources(Vec<Option<Source>>);

impl Sources {
    /// Those of `count` parameters, before any is decided.
    pub(super) fn new(count: usize) -> Self {
        Sources(vec![None; count])
    }

    /// Records that `source` gave each entry of `found` that has no source
    /// yet. An entry that is open again has none.
    pub(super) fn record(&mut self, found: &[Option<Argument>], source: Source) {
        for (recorded, entry) in self.0.iter_mut().zip(found) {
            *recorded = entry.as_ref().map(|_| recorded.unwrap_or(source));
        }
    }

    /// Whether `source` decided the parameter at `index`.
    pub(super) fn is(&self, index: usize, source: Source) -> bool {
        self.0[index] == Some(source)
    }
}

/// Binds the pack that the call writes, the parameter at `index`. It goes
/// before what the place of the call already said of it (GEN-2b.1).
fn place_written_pack(
    (index, types): (usize, &[Type]),
    found: &mut [Option<Argument>],
    sources: &mut Sources,
) {
    found[index] = Some(Argument::Type(Type::Tuple(types.to_vec())));
    sources.0[index] = Some(Source::Written);
}

/// What the arguments read so far say of a call's generic parameters.
struct Learned<'s> {
    /// What is known of each generic parameter.
    found: Vec<Option<Argument>>,
    /// What gave each entry of `found`, as of the last [`Learned::record`].
    sources: Sources,
    /// The generic parameters an argument decided: what the call
    /// writes, or its place expects, is not widened (GEN-2).
    by_argument: Vec<bool>,
    /// The generic parameters the call writes, or its place gives whole,
    /// before any argument (GEN-2b.1).
    placed: Vec<bool>,
    /// The parameters that an unsettled argument is the first to supply,
    /// in the instance (GEN-2, GEN-12).
    late: HashSet<Location>,
    /// GEN-2d: value bindings an argument can supply once its type settles.
    pending_values: HashSet<Location>,
    /// GEN-1c, GEN-2: the parameters a field or an argument can still widen in
    /// the instance.
    reopened: Vec<Location>,
    /// GEN-2b, GEN-7: packs a graph value that has yet to settle can
    /// still decide. One left open by settled inputs alone stays open.
    pending: HashSet<Location>,
    /// The tuple equations: each pattern with the type given to it.
    evidence: Vec<(Type, Type)>,
    /// The parameter each tuple equation came from, in `evidence`'s order.
    evidence_slots: Vec<usize>,
    /// TYPE-5: the connections of `signal` that would decide a
    /// field's type parameter, reported once inference is done.
    signal_fields: Vec<(Location, &'s str)>,
}

impl Learned<'_> {
    /// Starts from `found`, which `sources` gave, before any argument is read.
    fn new(found: Vec<Option<Argument>>, sources: Sources) -> Self {
        Learned {
            by_argument: vec![false; found.len()],
            placed: found
                .iter()
                .map(|value| matches!(value, Some(Argument::Type(ty)) if whole(ty)))
                .collect(),
            found,
            sources,
            late: HashSet::new(),
            pending_values: HashSet::new(),
            reopened: Vec::new(),
            pending: HashSet::new(),
            evidence: Vec::new(),
            evidence_slots: Vec::new(),
            signal_fields: Vec::new(),
        }
    }

    /// Records that `source` gave what was bound since the last record.
    fn record(&mut self, source: Source) {
        self.sources.record(&self.found, source);
    }
}

/// One argument read before its place is known.
struct FirstReading<'r> {
    /// Its place.
    index: usize,
    /// What the call writes.
    node: &'r SourceUse,
    /// The type its place is declared with.
    pattern: &'r Type,
    /// The parameter it can widen ([`widenable`]).
    widenable: Option<usize>,
}

/// Those of the `unfound` generic parameters that an ordinary argument can
/// still supply, as its own type is not known yet: a call given a pack of the
/// caller's has one only in the instance (GEN-7). One that is in error has its
/// own report (ERR-9).
fn awaited(places: &Places, given: &GivenArguments, unfound: &[Location]) -> Vec<Location> {
    let open: Vec<&Type> = given
        .assigned
        .iter()
        .zip(&given.values)
        .filter(|(assigned, value)| {
            !takes_its_type(&assigned.value) && value.as_ref().is_none_or(|value| !whole(&value.ty))
        })
        .filter_map(|(assigned, _)| Some(places.patterns[assigned.slot?]))
        .filter(|pattern| !matches!(pattern, Type::Function(_)))
        .collect();
    unfound
        .iter()
        .copied()
        .filter(|at| open.iter().any(|pattern| mentions(pattern, &[*at])))
        .collect()
}

/// FN-17d, GEN-2: a callback waiting for an ordinary graph input
/// can itself supply the input to another callback. Follow only
/// supplied callbacks and only as far as still undecided results.
fn late_callback_types(
    places: &Places,
    given: &GivenArguments,
    unfound: &[Location],
    awaited: &[Location],
    late: &HashSet<Location>,
) -> Vec<Location> {
    let mut inputs: Vec<_> = awaited
        .iter()
        .copied()
        .filter(|at| late.contains(at))
        .collect();
    // Each newly reached type joins the end of the queue just once.
    let mut next = 0;
    while next < inputs.len() && inputs.len() < unfound.len() {
        let at = inputs[next];
        next += 1;
        for slot in given.assigned.iter().filter_map(|entry| entry.slot) {
            if let Type::Function(template) = places.patterns[slot]
                && let Some(result) = &template.result
                && template
                    .ordinary_parameters()
                    .any(|p| mentions(p.ty(), &[at]))
            {
                for &parameter in unfound {
                    if !inputs.contains(&parameter) && mentions(result, &[parameter]) {
                        inputs.push(parameter);
                    }
                }
            }
        }
    }
    inputs
}

/// The type packs of a call while its arguments are read.
#[derive(Default)]
struct CallPacks {
    /// What each pack holds, as far as it is known.
    bound: Vec<hir::TypePackArgument>,
    /// The packs whose remaining types the values given supply.
    from_values: Vec<usize>,
    /// The callbacks whose part check waits, by their positions.
    deferred_parts: Vec<usize>,
    /// The count faults that are a callback's own, among the reports.
    owned_faults: Vec<usize>,
}

/// What the arguments take their places with, once the parameters and the
/// packs are resolved.
struct Placing<'r, 's> {
    places: &'r Places<'s>,
    /// [`Places::settled`], or true where what the call's own place has
    /// still to say is of none of these places.
    settled: bool,
    assigned: &'r [Assigned],
    learned: &'r Learned<'s>,
    /// The parameters being resolved.
    own: &'r [Location],
    type_packs: &'r [hir::TypePackArgument],
    /// GEN-8b: whether each pack splices types from the caller.
    written_forwards: bool,
    bound_forwards: Vec<bool>,
    /// FN-8b: for each pack, the entry of each argument given to it by name.
    bound_entries: Vec<Vec<Option<usize>>>,
    pack_types: PackTypes<'r>,
    /// What each parameter that is no pack stands for.
    map: Vec<(Location, &'r Argument)>,
    /// The parameters nothing resolved.
    unfound: Vec<Location>,
    /// Those of `unfound` that an argument can still supply ([`awaited`]).
    awaited: Vec<Location>,
    /// Types the instance can supply directly or through other callbacks.
    callback_types: Vec<Location>,
    /// The packs the call leaves open (GEN-2b).
    open_packs: Vec<Location>,
    /// True in a generic graph, which has instances that read again (GEN-7).
    generic_body: bool,
    takes: Takes,
}

impl Placing<'_, '_> {
    /// GEN-2, GEN-8: read an argument without a type when its settled
    /// place cannot supply one, so the argument reports its own error.
    fn read_without_context(
        &self,
        node: &SourceUse,
        pattern: &Type,
        slot: &Slot,
        pack_typed: bool,
        depends_on_pack: bool,
    ) -> bool {
        // An inferred pack learns each entry from that argument alone.
        // A tag, null or implied member leaves the pack unresolved (GEN-8).
        if slot.type_pack.is_some() {
            return !pack_typed && !takes_its_type(node);
        }
        if !takes_its_type(node) {
            return mentions(pattern, &self.unfound)
                || matches!(pattern, Type::Trace { .. }) && mentions(pattern, &self.open_packs);
        }
        // ERR-2: a direct tag needs both result types. Wait while another
        // argument, widening or a pack can still supply the missing type.
        node.ungrouped().result_tag().is_some()
            && !depends_on_pack
            && !mentions(pattern, &self.awaited)
            && !mentions(pattern, &self.learned.reopened)
            && self.places.generics.iter().any(|generic| {
                matches!(generic.kind, GenericKind::Type | GenericKind::Plain)
                    && self.unfound.contains(&generic.at)
                    && mentions(pattern, &[generic.at])
            })
    }

    /// GEN-2, GEN-8: whether another argument can give a parameter that
    /// `pattern`, the place of the one at `position`, leaves unresolved, and
    /// one of them can give each. Where none can, the instance finds nothing
    /// more for this one, which says here what it lacks. Brackets that are a
    /// set or a dictionary there wait for their own entries too: they are
    /// that collection only where they are read in their place (EXPR-9).
    fn instance_supplies(&self, position: usize, pattern: &Type) -> bool {
        let generics = self.places.generics;
        let supplies = |entry: &Assigned, at: Location| {
            entry.slot.is_some_and(|slot| {
                super::shared_packs::can_supply(
                    &entry.value,
                    self.places.patterns[slot],
                    generics,
                    at,
                )
            })
        };
        let mut waits = brackets_select(pattern, &self.assigned[position].value);
        for &at in self.unfound.iter().filter(|at| mentions(pattern, &[**at])) {
            let other = (self.assigned.iter().enumerate())
                .any(|(other, entry)| other != position && supplies(entry, at));
            if !other && !supplies(&self.assigned[position], at) {
                return false;
            }
            waits |= other;
        }
        waits
    }

    /// Whether a pack that a tuple or the values given supply later can
    /// give `pattern` its type. `value_pack` is the argument's own pack.
    fn supplies_context(
        &self,
        program: &Program,
        pattern: &Type,
        value_pack: Option<usize>,
    ) -> bool {
        let Some((module, declaration, _)) = self.places.callable else {
            return false;
        };
        let mut evidence = Vec::new();
        for (index, generic) in self.places.generics.iter().enumerate() {
            if !matches!(generic.kind, GenericKind::Pack { .. }) {
                continue;
            }
            let from_tuple = self.learned.late.contains(&generic.at)
                || !self.open_packs.contains(&generic.at)
                    && self
                        .type_packs
                        .iter()
                        .any(|pack| pack.parameter == index && !pack.types.iter().all(whole));
            let from_values =
                value_pack != Some(index) && supplies_pack(self.places.slots, self.assigned, index);
            if from_tuple || from_values {
                evidence.push(generic.at);
            }
        }
        mentions(
            pattern,
            &pack_bindings(
                program,
                &program.modules[module].declarations[declaration],
                &self.unfound,
                &evidence,
            ),
        )
    }
}

/// The place one argument takes.
struct ArgumentPlace<'r> {
    /// FN-17: the template awaits an input from the graph instance.
    defer_callback: bool,
    /// The argument, by its position in the call.
    position: usize,
    /// The place, among those of the call.
    index: usize,
    /// The place, with its resolved type.
    slot: Slot<'r>,
    /// True for a trace's place (TST-5).
    traced: bool,
    /// True when a type pack gives the argument its type.
    pack_typed: bool,
    /// True when nothing is expected of the argument.
    placeless: bool,
    /// True for a generic call whose place the instance can still complete.
    provisional: bool,
}

/// The arguments in their places, as [`Inferred`] gives them on.
struct PlacedArguments {
    /// Preserve source positions for deferred checks until omission is applied.
    arguments: Vec<Option<hir::Argument>>,
    checked: super::arguments::CheckedArguments,
    contextual: Vec<hir::ContextualArgument>,
    missing_pack_context: Vec<usize>,
}

/// FN-17, CTRL-12: a reading kept while part checks wait keeps no
/// callback its packs rejected, one of the positions `rejected`, so that
/// a kept lambda's replay does not check it, while another reading, as a
/// field loop's for another field, keeps its own
/// ([`Typer::check_selected_callback`], #1786).
fn unread_rejected(arguments: &mut [Option<hir::Argument>], rejected: &[usize]) {
    for &position in rejected {
        if let Some(argument) = &mut arguments[position]
            && matches!(argument.value.kind, hir::ExprKind::StaticCallable(_))
        {
            argument.value.kind = hir::ExprKind::Unread;
        }
    }
}

/// Where each generic parameter that nothing is `found` for is declared.
fn unfound(generics: &[GenericParameter], found: &[Option<Argument>]) -> Vec<Location> {
    generics
        .iter()
        .zip(found)
        .filter(|(_, found)| found.is_none())
        .map(|(generic, _)| generic.at)
        .collect()
}

/// GEN-2: substitute known scalar arguments. An undecided parameter
/// keeps its name for further inference unless given a placeholder.
pub(super) fn known_arguments<'r>(
    generics: &[GenericParameter],
    found: &'r [Option<Argument>],
    unresolved: Option<&'r Argument>,
) -> Vec<(Location, &'r Argument)> {
    generics
        .iter()
        .zip(found)
        .filter(|(generic, _)| !matches!(generic.kind, GenericKind::Pack { .. }))
        .filter_map(|(generic, argument)| Some((generic.at, argument.as_ref().or(unresolved)?)))
        .collect()
}

/// Written value arguments and static function templates are
/// checked during the source pass. Preserve the precedence of
/// argument inference over the result payload fallback, too.
fn source_contexts<'s>(
    places: &Places<'s>,
    found: &[Option<Argument>],
    takes: Takes,
) -> Vec<&'s Type> {
    let (generics, patterns) = (places.generics, &places.patterns);
    let mut contexts: Vec<_> = generics
        .iter()
        .zip(found)
        .filter_map(|(generic, value)| match (&generic.kind, value) {
            (GenericKind::Value(ty), Some(_)) => Some(ty),
            _ => None,
        })
        .chain(
            patterns
                .iter()
                .copied()
                .filter(|ty| matches!(ty, Type::Function(_))),
        )
        .chain(places.result_fallback.iter().map(|(result, _)| *result))
        .collect();
    if takes == Takes::Fields {
        // Constructor replay completes type arguments and fits typed
        // fields. Dependent generic defaults still need their original
        // source reading.
        contexts.extend(generics.iter().zip(&places.defaults).filter_map(
            |(generic, default)| match (&generic.kind, default) {
                (GenericKind::Value(ty), Some(_)) => Some(ty),
                _ => None,
            },
        ));
    }
    contexts
}

/// The types of the fields that a constructor is given with no type of their
/// own (`GivenArguments::replayed_fields`).
fn replayed_fields<'s>(places: &Places<'s>, assigned: &[Assigned], takes: Takes) -> Vec<&'s Type> {
    if takes != Takes::Fields {
        return Vec::new();
    }
    let fields = assigned.iter().filter_map(|field| {
        let slot = field.slot?;
        field_needs_argument_place(&field.value).then_some(places.patterns[slot])
    });
    fields.collect()
}

/// What an argument is read as before its place, `pattern`, is known.
/// Nothing is expected of the value,
/// but that the place is an endpoint: the argument of
/// `valid<T>(input: endpoint<T>)` is an endpoint of whatever
/// the input holds, and says what `T` is (TIME-9).
/// In an eval the place is a trace (TST-5): a sequence there
/// is one written out, and its cells say what it is of.
///
/// EXPR-9: bracket sequences and keyed braces are dictionaries in the
/// place of a `dict<K, V>`, "whether or not its element types are bound",
/// and "the entries say what `T`, `K` and `V` are, as a list's do (GEN-2)".
fn first_place<'r>(
    (pattern, node): (&'r Type, &SourceUse),
    unfound: &[Location],
    generics: &[GenericParameter],
    found: &[Option<Argument>],
    widening: Option<&[bool]>,
) -> Cow<'r, Type> {
    let known_so_far = |ty: &Type| {
        let hole = Argument::Type(Type::Hole);
        let map: Vec<(Location, &Argument)> = generics
            .iter()
            .zip(found)
            .map(|(generic, argument)| (generic.at, argument.as_ref().unwrap_or(&hole)))
            .collect();
        substitute_within(ty, &map)
    };
    let literal = node.ungrouped();
    match pattern {
        // ERR-9: the application checks the inferred set key. The
        // brace reader still learns its type from the entries.
        _ if literal.view().aggregate() == Some(Aggregate::Braces)
            && !literal.view().keyed()
            && matches!(not_null(Some(pattern)), Some(Type::Set(_)))
            && mentions(pattern, unfound) =>
        {
            Cow::Owned(Type::Set(Box::new(Type::Hole)))
        }
        Type::Endpoint(_) => Cow::Borrowed(pattern),
        // TST-5: a trace's cells take the declared shape of their
        // place even while a generic parameter in it is unknown: a
        // dictionary written as pairs is no list of abbreviated
        // tuples where its place is a `dict<K, V>`, and its entries
        // then say what the parameter is (#838).
        Type::Trace { cell, .. }
            if matches!(**cell, Type::Dict { .. }) && mentions(cell, unfound) =>
        {
            Cow::Owned(Type::Trace {
                cell: Box::new(known_so_far(cell)),
                style: None,
            })
        }
        Type::Trace { .. } => Cow::Owned(Type::Trace {
            cell: Box::new(Type::Hole),
            style: None,
        }),
        _ if (literal.sequence()
            || literal.view().aggregate() == Some(Aggregate::Braces) && literal.view().keyed())
            && (widening.is_some() || mentions(pattern, unfound))
            && let Some(Type::Dict { key, value }) = not_null(Some(pattern)) =>
        {
            // Nothing is expected of a side that is not known whole, and
            // [`collected`] then says which collection its entries are.
            let side = |declared: &Type| {
                // EXPR-9, GEN-2b.6–7: a whole expected column would hide
                // a parent supplied by its entries. Keep fixed columns.
                if widening.is_some_and(|by_argument| {
                    widenable(declared, generics, Takes::Parameters, by_argument, found).is_some()
                }) {
                    return Type::Hole;
                }
                Some(known_so_far(declared))
                    .filter(whole)
                    .unwrap_or(Type::Hole)
            };
            Cow::Owned(Type::Dict {
                key: Box::new(side(key)),
                value: Box::new(side(value)),
            })
        }
        _ => Cow::Owned(Type::Hole),
    }
}

/// The positions of a call's arguments, or of a constructor's fields, in
/// the order their places are declared in, those given to no place last.
///
/// GEN-12: "A prior binding constrains every later occurrence in
/// declared parameter order." So in `same(right: 1, left: 2.0)` it is
/// `left` that says what `T` is, and in `Pair(second: 1, first: 2.0)`
/// `first` (GEN-2e).
fn declared_order(assigned: &[Assigned]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..assigned.len()).collect();
    // A stable sort: two arguments of one place keep their written
    // order.
    order.sort_by_key(|&position| assigned[position].slot.unwrap_or(usize::MAX));
    order
}

/// Where each generic parameter before a type pack is declared: the
/// ones an argument is given to place for place (GEN-2).
pub(super) fn fixed(generics: &[GenericParameter]) -> impl Iterator<Item = Location> + '_ {
    generics
        .iter()
        .take_while(|generic| !matches!(generic.kind, GenericKind::Pack { .. }))
        .map(|generic| generic.at)
}

/// True where `value`, given to the field `name` of `pattern`, is a
/// connection of `signal` that would decide the field's type parameter:
/// `pattern` is one not yet found, `T`, or the nullable of one, `T?`
/// (TYPE-5). The parameter is then marked found and not known, and the
/// value kept in `reports`. Kept out of line: inference is on the path
/// of every nested call, and its frame stays small.
#[inline(never)]
fn signal_decides<'s>(
    (pattern, value, name): (&Type, &Expr, &'s str),
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
    by_argument: &mut [bool],
    reports: &mut Vec<(Location, &'s str)>,
) -> bool {
    if !is_signal(&value.ty) {
        return false;
    }
    let parameter = match pattern {
        Type::Nullable(inner) => inner,
        other => other,
    };
    let Some(generic) =
        bare_parameter(parameter, generics).filter(|&generic| found[generic].is_none())
    else {
        return false;
    };
    found[generic] = Some(Argument::Type(Type::Unknown));
    by_argument[generic] = true;
    if !reports.iter().any(|(at, _)| *at == value.at) {
        reports.push((value.at, name));
    }
    true
}

/// GEN-1c, GEN-2b: the parameter that an argument or field can widen
/// where an earlier input decided it as a struct.
pub(super) fn widenable(
    pattern: &Type,
    generics: &[GenericParameter],
    takes: Takes,
    by_argument: &[bool],
    found: &[Option<Argument>],
) -> Option<usize> {
    if takes == Takes::Parameters {
        return generics.iter().enumerate().position(|(index, generic)| {
            by_argument[index] && may_widen(&found[index]) && mentions(pattern, &[generic.at])
        });
    }
    whole_parameter(pattern, generics).filter(|&generic| {
        by_argument[generic]
            && matches!(&found[generic], Some(Argument::Type(ty)) if possible_struct(ty))
    })
}

/// GEN-2b.6: a single parameter under wrappers that admit a bare value.
fn widenable_parameter(ty: &Type, generics: &[GenericParameter]) -> Option<usize> {
    match ty {
        Type::Nullable(inner) | Type::Atomic(inner) => widenable_parameter(inner, generics),
        // TYPE-16: the atomic's twin, which is W itself.
        Type::Delta(inner) if matches!(**inner, Type::Atomic(_)) => {
            widenable_parameter(inner, generics)
        }
        _ => bare_parameter(ty, generics),
    }
}

/// The parameter [`widenable_parameter`] finds in `pattern`, and what
/// `actual` would widen it to: the part of `actual` that stands where
/// the parameter does. A value given at a `T?` or an `atomic<T>` place
/// is that part itself (TYPE-14, FN-3).
fn widening_input<'t>(
    pattern: &Type,
    actual: &'t Type,
    generics: &[GenericParameter],
) -> Option<(usize, &'t Type)> {
    match (pattern, actual) {
        (Type::Delta(pattern), actual) if matches!(**pattern, Type::Atomic(_)) => {
            let actual = match actual {
                Type::Delta(actual) => actual,
                actual => actual,
            };
            widening_input(pattern, actual, generics)
        }
        (Type::Nullable(pattern), Type::Nullable(actual))
        | (Type::Atomic(pattern), Type::Atomic(actual)) => {
            widening_input(pattern, actual, generics)
        }
        (Type::Nullable(pattern) | Type::Atomic(pattern), actual) => {
            widening_input(pattern, actual, generics)
        }
        _ => bare_parameter(pattern, generics).map(|generic| (generic, actual)),
    }
}

/// GEN-2b.6–7: match the same nested positions in the initial read
/// and graph replay. Keep pack widths for tuple splitting. Only a type
/// decided by a previous argument can change, and placement still checks
/// the original arguments against the resulting types.
fn visit_widening_inputs(
    pattern: &Type,
    actual: &Type,
    generics: &[GenericParameter],
    by_argument: &[bool],
    found: &mut [Option<Argument>],
    mut visit: impl FnMut(usize, &mut Option<Argument>, &Type),
) {
    if let Some((index, input)) = widening_input(pattern, actual, generics) {
        if by_argument[index] && may_widen(&found[index]) {
            visit(index, &mut found[index], input);
        }
        return;
    }
    let mut evidence: Vec<_> = generics
        .iter()
        .zip(found.iter())
        .map(|(generic, value)| {
            if matches!(generic.kind, GenericKind::Pack { .. }) {
                value.clone()
            } else {
                None
            }
        })
        .collect();
    let mut seen = vec![false; generics.len()];
    crate::substitution::infer_type_occurrences(
        pattern,
        actual,
        generics,
        &mut evidence,
        &mut |at, input| {
            if let Some(index) = generics.iter().position(|generic| generic.at == at)
                && by_argument[index]
                && may_widen(&found[index])
            {
                seen[index] = true;
                visit(index, &mut found[index], input);
            }
        },
    );
    // GEN-7: an unsettled argument can hide the entire container
    // until replay. Keep its parameter open.
    for (index, generic) in generics.iter().enumerate() {
        if !seen[index]
            && by_argument[index]
            && may_widen(&found[index])
            && mentions(pattern, &[generic.at])
        {
            visit(index, &mut found[index], &Type::Hole);
        }
    }
}

/// GEN-5, GEN-10, GEN-2b.6–7: a late tuple split can supply an
/// operator's first binding as well as evidence for widening it.
/// Preserve the origin of every binding already present.
pub(super) fn settle_argument_tuples(
    inputs: &[(&Type, &Type)],
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
    by_argument: &mut [bool],
) {
    if inputs.is_empty() {
        return;
    }
    let open: Vec<_> = found
        .iter()
        .enumerate()
        .filter_map(|(index, binding)| binding.is_none().then_some(index))
        .collect();
    settle_tuple_inputs(inputs, generics, found);
    for index in open {
        by_argument[index] |= found[index].is_some();
    }
}

/// GEN-2b.6–7, GEN-10: apply parent evidence to argument bindings
/// only. Once tuple widths settle, even a fully bound tuple can expose
/// a previously hidden parent. No further width can change by widening.
pub(super) fn widen_inputs(
    inputs: &[(&Type, &Type)],
    generics: &[GenericParameter],
    by_argument: &[bool],
    found: &mut [Option<Argument>],
    widens: &dyn Fn(&Type, &Type) -> bool,
) {
    for &(pattern, actual) in inputs {
        if widenable(pattern, generics, Takes::Parameters, by_argument, found).is_none() {
            continue;
        }
        visit_widening_inputs(
            pattern,
            actual,
            generics,
            by_argument,
            found,
            |_, binding, input| {
                if let Some(Argument::Type(decided)) = binding
                    && widens(decided, input)
                {
                    *decided = input.clone();
                }
            },
        );
    }
}

/// GEN-2b, condition 3: true where an argument decided the parameter at
/// `pattern` as a list of no fixed size and `actual` gives it one of a
/// fixed size. "A parameter an argument decided as a list takes no list of
/// another size", though a declared `list<V>` takes a list of any
/// (TYPE-10). A bare T can name the entire nullable list, so guard
/// both forms that GEN-5d would admit at a declared parameter.
pub(super) fn resized_list(
    pattern: &Type,
    actual: &Type,
    generics: &[GenericParameter],
    by_argument: &[bool],
    found: &[Option<Argument>],
) -> bool {
    widening_input(pattern, actual, generics).is_some_and(|(generic, actual)| {
        by_argument[generic]
            && matches!(&found[generic], Some(Argument::Type(decided))
                if fixed_list_for_parameter(decided, actual))
    })
}

/// GEN-2b, GEN-2e: true where the argument at `pattern` is read early only
/// to widen what `decided` says, as something is written around the
/// parameter or an atomic connection decided it. That reading has no place,
/// so it is taken back and the argument is read with the type decided,
/// which says what a constructor written there is of.
fn read_only_to_widen(
    pattern: &Type,
    generics: &[GenericParameter],
    decided: &Option<Argument>,
) -> bool {
    bare_parameter(pattern, generics).is_none()
        || matches!(decided, Some(Argument::Type(Type::Atomic(_))))
}

/// True where a later argument can widen what `found` says: a struct,
/// or an atomic connection of one (TYPE-3).
fn may_widen(found: &Option<Argument>) -> bool {
    // GEN-7d: keep a possible stated parent open until Typer::widens
    // can check the later argument against the declaration's facts.
    let Some(Argument::Type(ty)) = found else {
        return false;
    };
    let ty = match ty {
        Type::Atomic(held) => held.as_ref(),
        other => other,
    };
    possible_struct(ty)
}

/// GEN-2b, GEN-2e, GEN-7d: a stated struct can be the first value
/// at a bare parameter in either an argument or a field.
fn possible_struct(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Named { .. } | Type::Parameter { .. } | Type::PackMember { .. }
    )
}

/// GEN-16h, TYPE-10: [`counted`] for a requirement option, whose
/// written entries are available from the source before HIR exists.
pub(super) fn counted_option(pattern: &Type, node: Written<'_>, actual: &mut Type) {
    let node = node.ungrouped();
    match (node.aggregate(), not_null(Some(pattern)), actual) {
        (
            Some(Aggregate::Sequence),
            Some(Type::List {
                element: item,
                size: wanted,
            }),
            Type::List { element, size },
        ) => {
            if wanted.is_some() && size.is_none() {
                *size = entry_count(node.entries().count());
            }
            if let Some(nested) = node
                .entries()
                .find(|entry| entry.ungrouped().aggregate().is_some())
            {
                counted_option(item, nested, element);
            }
        }
        (Some(Aggregate::Product), Some(Type::Tuple(patterns)), Type::Tuple(types)) => {
            for ((ty, pattern), entry) in types.iter_mut().zip(patterns).zip(node.entries()) {
                counted_option(pattern, entry, ty);
            }
        }
        _ => {}
    }
}

/// `actual`, the type `value` was read with where nothing was expected of
/// it, with each list written out that `pattern` gives a sized place given
/// the number of its entries for its size, at any depth of lists and tuples
/// written out: `[1, 2, 3]` for a `list<T, N>` is a `list<i64, 3>`. TYPE-10
/// and EXPR-9: "The annotation selects the collection type. So does the
/// type of a parameter or a field, whether or not its element types are
/// bound". A list that is not written there, a local's `list<i64>`, has no
/// count to give, and stays as it is. A comprehension can supply the
/// number of passes established when reading its iterable (EXPR-17).
pub(super) fn counted(pattern: &Type, value: &Expr, mut actual: Type) -> Type {
    count_written(pattern, value, &mut actual);
    actual
}

/// GEN-2, TYPE-10: whether a list has no size yet: none, or the `_` that an
/// operator's open size gave it ([`unknown_argument`]).
fn uncounted(size: Option<&Constant>) -> bool {
    size.is_none_or(crate::substitution::is_unsaid)
}

/// CTRL-5, CTRL-10, TYPE-10: each missing dimension takes the first
/// count written on a path that supplies a value. Placement checks every
/// entry against those dimensions, including the other live branch.
fn count_written(pattern: &Type, value: &Expr, actual: &mut Type) {
    match (pattern, &value.kind, actual) {
        (Type::Nullable(pattern), _, actual) => count_written(pattern, value, actual),
        (
            _,
            ExprKind::Block {
                value: Some(tail),
                returns: false,
                ..
            },
            actual,
        ) => {
            count_written(pattern, tail, actual);
        }
        (
            _,
            ExprKind::If {
                then,
                otherwise,
                inference,
                ..
            },
            actual,
        ) => {
            if *inference != hir::IfInference::Otherwise {
                count_written(pattern, then, actual);
            }
            if *inference != hir::IfInference::Then
                && let Some(otherwise) = otherwise
            {
                count_written(pattern, otherwise, actual);
            }
        }
        (
            Type::List {
                element: pattern,
                size,
            },
            ExprKind::ListComprehension {
                entry,
                collection_size,
                ..
            },
            Type::List { element, size: own },
        ) => {
            // EXPR-17: an iterable whose count awaits selection supplies
            // no evidence. Its entry can still supply inner dimensions.
            if size.is_some()
                && uncounted(own.as_ref())
                && let Some(count) = collection_size.as_deref().filter(|count| {
                    crate::constant::worked_out(&count.value)
                        && !matches!(count.value, ConstantValue::Unknown)
                })
            {
                *own = Some(count.clone());
            }
            count_written(pattern, entry, element);
        }
        (
            Type::List {
                element: pattern,
                size,
            },
            ExprKind::Sequence(entries),
            Type::List { element, size: own },
        ) => {
            if size.is_some() && uncounted(own.as_ref()) {
                *own = entry_count(entries.len());
            }
            if matches!(
                not_null(Some(pattern)),
                Some(Type::List { .. } | Type::Tuple(_))
            ) {
                for entry in entries {
                    count_written(pattern, entry, element);
                }
            }
        }
        // Entries that give no one type of their own still give a count.
        (
            Type::List { size: Some(_), .. },
            ExprKind::Sequence(entries),
            actual @ (Type::Unknown | Type::Hole),
        ) => {
            // What was reported stays so (ERR-9), and a hole stays one.
            *actual = Type::list(actual.clone(), entry_count(entries.len()));
        }
        (Type::Tuple(patterns), ExprKind::Tuple(entries), Type::Tuple(actuals))
            if patterns.len() == actuals.len() && entries.len() == actuals.len() =>
        {
            for ((pattern, entry), actual) in patterns.iter().zip(entries).zip(actuals) {
                count_written(pattern, entry, actual);
            }
        }
        _ => {}
    }
}

/// GEN-2: a missing size needs a constant placeholder. Substituting a
/// type for it would leave the callee's value parameter in the result.
pub(super) fn unknown_argument(kind: &GenericKind) -> &'static Argument {
    // The map borrows these placeholders just as it borrows supplied arguments.
    static VALUE: std::sync::LazyLock<Argument> =
        std::sync::LazyLock::new(|| Argument::Constant(unsaid()));
    static TYPE: Argument = Argument::Type(Type::Hole);
    // The one placeholder of a pack's slot ([`super::fit::uninferred`]).
    static PACK: Argument = Argument::Type(Type::Unknown);
    match kind {
        GenericKind::Value(_) => &VALUE,
        GenericKind::Pack { .. } => &PACK,
        _ => &TYPE,
    }
}

/// GEN-2: substitute supplied arguments and leave a hole of the right
/// kind for each parameter that inference has yet to settle.
pub(super) fn partial_bindings<'a>(
    generics: &[GenericParameter],
    found: &'a [Option<Argument>],
) -> Vec<(Location, &'a Argument)> {
    generics
        .iter()
        .zip(found)
        .map(|(generic, value)| {
            (
                generic.at,
                value
                    .as_ref()
                    .unwrap_or_else(|| unknown_argument(&generic.kind)),
            )
        })
        .collect()
}

/// GEN-2, GEN-10: a type with no argument is a hole. A pack's slot is no type
/// to infer, and holds the placeholder that every writer puts there.
#[test]
fn a_missing_type_is_a_hole_and_a_missing_pack_its_placeholder() {
    let pack = GenericKind::Pack {
        minimum: 0,
        maximum: None,
    };
    for (kind, expected) in [
        (GenericKind::Type, Type::Hole),
        (GenericKind::Plain, Type::Hole),
        (pack, Type::Unknown),
    ] {
        assert_eq!(*unknown_argument(&kind), Argument::Type(expected));
    }
}

/// GEN-2, TYPE-10: in list<T, N>, supplying T alone must erase N.
#[test]
fn partial_bindings_replace_an_open_count_with_an_unknown_constant() {
    use hgl_source::{SourceMap, Span};
    let file = SourceMap::new().add("m.hgl", "T N").unwrap();
    let parameter = |name: &str, start, kind| GenericParameter {
        name: name.into(),
        at: Location::new(file, Span::new(start, start + 1)),
        kind,
        inferred_list_size: false,
        stated_types: None,
        result_only: false,
        keyed_by_name: false,
    };
    let item = parameter("T", 0, GenericKind::Type);
    let count = parameter("N", 2, GenericKind::Value(Type::Scalar(Scalar::I64)));
    let list = Type::List {
        element: Box::new(Type::Parameter {
            name: item.name.clone(),
            at: item.at,
        }),
        size: Some(Constant {
            text: count.name.clone(),
            value: ConstantValue::Parameter {
                name: count.name.clone(),
                at: count.at,
            },
        }),
    };
    let found = [Some(Argument::Type(Type::Scalar(Scalar::F64))), None];
    let map = partial_bindings(&[item, count], &found);
    let Type::List {
        element,
        size: Some(size),
    } = substitute_within(&list, &map)
    else {
        panic!("the sized list shape must survive substitution");
    };
    assert_eq!(*element, Type::Scalar(Scalar::F64));
    // Unknown constants have no equality proof, even against themselves.
    assert!(crate::substitution::is_unsaid(&size), "{size:?}");
}

/// ERR-9: a parameter that nothing has decided yet leaves a hole, and one
/// whose argument was reported stays unknown. Neither is a whole place.
#[test]
fn a_place_keeps_what_is_open_apart_from_what_was_reported() {
    use hgl_source::{SourceMap, Span};
    let file = SourceMap::new().add("m.hgl", "T").unwrap();
    let at = Location::new(file, Span::new(0, 1));
    let parameter = Type::Parameter {
        name: "T".into(),
        at,
    };
    let pattern = Type::Set(Box::new(parameter));
    let place = |found| generic_value_place(&pattern, &[at], &[found]);
    let open = place(None);
    assert_eq!(open, Type::Set(Box::new(Type::Hole)));
    let reported = place(Some(Argument::Type(Type::Unknown)));
    assert_eq!(reported, Type::Set(Box::new(Type::Unknown)));
    for ty in [&open, &reported] {
        assert!(!whole(ty), "{ty:?}");
        assert!(crate::substitution::incomplete(ty), "{ty:?}");
    }
}

/// The constant that stands for a generic value nothing has said
/// anything of, in an output requested in part: it agrees with any, and
/// decides nothing.
pub(super) fn unsaid() -> Constant {
    Constant {
        text: "_".to_string(),
        value: ConstantValue::Unknown,
    }
}

/// The default argument for the generic value parameter at `index`, of a
/// declaration whose generic parameters are declared at `own`, with what
/// a call has `found` for the others in place. A default that names a
/// parameter before its own, `<const N: i64 = 1, const M: i64 = N>`, is
/// of what the call gives that one. `None` for one that names its own,
/// or one the call leaves unresolved, which gives it no value: GEN-8, "A
/// call rejects when it leaves a generic parameter unresolved". A comparison
/// in it is worked out by the candidates that `writer`, the declaration that
/// writes the default, sees (GEN-2d.8, TST-1, TST-26).
pub(super) fn defaulted_argument(
    typer: &Typer<'_>,
    (mut constant, writer): (Constant, OwnerId),
    index: usize,
    own: &[Location],
    found: &[Option<Argument>],
) -> Option<Argument> {
    // Check the original references first. A recursive or forwarded call
    // can legitimately bind a parameter to a symbolic argument of its caller.
    let unavailable: Vec<_> = own
        .iter()
        .enumerate()
        .filter_map(|(i, at)| {
            (i == index || found.get(i).is_none_or(Option::is_none)).then_some(*at)
        })
        .collect();
    if constant.value.names_one_of(&unavailable) {
        return None;
    }
    let map: Vec<_> = own
        .iter()
        .zip(found)
        .filter_map(|(&at, given)| Some((at, given.as_ref()?)))
        .collect();
    let program = typer.env.program;
    let apart = typer.constants.of_default(program, writer);
    let constants = apart
        .as_ref()
        .unwrap_or_else(|| typer.constants.of_writer(program, writer));
    constant.value = program.specialize_constant(
        Some(crate::values::part_equalities::compare_constants),
        constants,
        &constant.value,
        &map,
    );
    Some(Argument::Constant(constant))
}

/// Why a default is no value of the type a call resolves its parameter to
/// ([`Typer::unfit_default`]).
pub(super) enum Misfit {
    /// It is of another type (GEN-13): what it is.
    Type(String),
    /// It is of the type, and two members or keys are one in it (EXPR-9).
    Repeats(Repeated),
}

/// GEN-13: the report of the call at `at`, which leaves the parameter `name`
/// to a default that is `described`, where the call makes it an `expected`.
fn misfit_report(
    name: &str,
    described: &str,
    expected: &Type,
    at: Location,
) -> hgl_diagnostics::Diagnostic {
    error(
        Category::Type,
        codes::TYPE_MISMATCH,
        at,
        format!(
            "this leaves `{name}` to its default, {described}, and `{name}` is `{expected}` here"
        ),
        "GEN-13",
    )
}

/// True where `value` is a lambda kept as its reading made it
/// (FN-17): one its template rejected is not.
fn kept_lambda(value: &hir::Expr) -> bool {
    matches!(&value.kind, hir::ExprKind::StaticCallable(callee)
        if matches!(callee.as_ref(), hir::Callee::Anonymous(_)))
}

/// True where the places `a` and `b` share a file and some of its text,
/// or are both empty at one offset.
pub(super) fn overlaps(a: Location, b: Location) -> bool {
    a.file == b.file
        && (a.span.start < b.span.end && b.span.start < a.span.end || a.span.start == b.span.start)
}

impl Typer<'_> {
    /// GEN-7, I3: where a generic declaration is read, the `requires` of
    /// the struct `callee` that the construction at `at` applies with
    /// `applied`, reported as failing from `from` on in the reports, is
    /// no rejection there where it fails for the provisional type of a
    /// selected result: "In the instance the call is of the type its
    /// selected candidate gives". The reports are taken back, and the use
    /// is left to each instance, which reads it with the selected type
    /// (hgl-compiler#681). A `requires` that fails whatever the selected
    /// results are, told with each generic argument they give unknown,
    /// is the declaration's (D1, D3) and stays. True where it was left.
    pub(super) fn defer_provisional_use(
        &mut self,
        (source, at): (&super::SourceUse, Location),
        (ty, inferred): (&Type, bool),
        arguments: &[hir::Argument],
        from: usize,
    ) -> bool {
        if !self.env.instance().is_empty()
            || self.env.signature.generics.is_empty()
            || !self.results.diagnostics.as_slice()[from..]
                .iter()
                .any(|report| report.severity == hgl_diagnostics::Severity::Error)
        {
            return false;
        }
        let provisional: Vec<Type> = arguments
            .iter()
            .filter(|argument| self.provisional_type(&argument.value, 0).is_some())
            .map(|argument| argument.value.ty.clone())
            .collect();
        if provisional.is_empty() {
            return false;
        }
        let Type::Named {
            module,
            declaration,
            arguments: applied,
            widths,
            ..
        } = ty
        else {
            return false;
        };
        let callee = (*module, *declaration);
        // The generic arguments a selected result gives, as holes: what
        // fails still fails for every instance.
        let masked: Vec<Argument> = applied
            .iter()
            .map(|argument| match argument {
                Argument::Type(ty)
                    if ty.any_part(&|part| provisional.contains(part), &|_| false) =>
                {
                    Argument::Type(Type::Hole)
                }
                other => other.clone(),
            })
            .collect();
        let before = self.results.diagnostics.len();
        let program = self.env.program;
        let packs = crate::key_types::construction_packs(
            program,
            callee,
            &masked,
            widths.as_deref(),
            inferred,
        );
        let slots = super::requirements::requirement_slots(program, callee, &masked, &packs);
        let told = self.requires_told_with_packs(callee, &slots, &packs, None);
        self.results.drop_diagnostics(before);
        if matches!(told, Some((_, Some(false), _))) {
            return false;
        }
        self.results.drop_diagnostics(from);
        self.leave_result_use(source, at);
        true
    }
}

#[cfg(test)]
thread_local! {
    static INPUT_REPLAYS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static PACK_INSPECTIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// GEN-2, TYPE-10: a generated schema with independent dimensions
/// should need no replay of previous list arguments.
#[test]
fn independent_list_sizes() {
    let joined = |item: fn(usize) -> String| (0..100).map(item).collect::<Vec<_>>().join(", ");
    let sizes = joined(|n| format!("const N{n}: i64"));
    let parameters = joined(|n| format!("x{n}: list<i64, N{n}>"));
    let inputs = joined(|_| "[1]".into());
    let (reports, replays) = crate::tests::analyse_with_core(
        &format!(
            "const fn sizes<{sizes}>({parameters}) -> i64 => N0\nconst fn use_it() -> i64 => sizes({inputs})\n"
        ),
        || INPUT_REPLAYS.set(0),
        || INPUT_REPLAYS.get(),
    );
    assert!(reports.is_empty(), "{:?}", reports.as_slice());
    assert_eq!(replays, 100);
}

/// GEN-8b: placing a written pack inspects its types for forwarding once.
#[test]
fn concrete_pack_placement() {
    let types = vec!["i64"; 256].join(", ");
    let inputs = vec!["1"; 256].join(", ");
    let (reports, inspections) = crate::tests::analyse_with_core(
        &format!(
            "const fn f<...Ts>(xs: ...Ts) -> i64 => 1\nconst fn use_it() -> i64 => f<{types}>({inputs})\n"
        ),
        || PACK_INSPECTIONS.set(0),
        || PACK_INSPECTIONS.get(),
    );
    assert!(reports.is_empty(), "{:?}", reports.as_slice());

    assert!((256..=512).contains(&inspections), "{inspections}");
}

/// GEN-2b.1: `echo<i64>(x)` in a place of type `tuple<i64>` has its pack from
/// what it writes and not from its place, which keeps what else it said.
#[test]
fn a_written_pack_goes_before_the_place() {
    let tuple = || Some(Argument::Type(Type::Tuple(vec![Type::Scalar(Scalar::I64)])));
    let mut found = vec![tuple(), tuple()];
    let mut sources = Sources::new(2);
    sources.record(&found, Source::Place);
    let written = [Type::Scalar(Scalar::Bool)];
    place_written_pack((0, &written), &mut found, &mut sources);
    sources.record(&found, Source::Argument);
    let pack = Some(Argument::Type(Type::Tuple(written.to_vec())));
    assert_eq!(found, [pack, tuple()]);
    assert!(sources.is(0, Source::Written));
    assert!(sources.is(1, Source::Place));

    // An entry that is open again has no source.
    found[1] = None;
    sources.record(&found, Source::Argument);
    assert!(!sources.is(1, Source::Place) && !sources.is(1, Source::Argument));
}

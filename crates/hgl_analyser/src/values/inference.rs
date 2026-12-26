//! What a call's generic parameters stand for: the generic arguments the
//! call writes, the generic values it names, and what its arguments say
//! of the rest (GEN-2, GEN-8, GEN-12, GEN-13). Part of the typing pass
//! ([`super`]).

use super::unification::{bare_parameter, expanded_pack, infer, tuple_pack_cardinality, type_pack};
use crate::body::TokenSite;
use crate::body::terms::{CollectionMode, Predicate, Term};
use crate::values::{SourceUse, operands::ungrouped};
use hgl_diagnostics::{Category, Location, Severity};
use std::borrow::Cow;
use std::collections::HashSet;

use super::candidates::{is_integer_written, typed_by_place};
use super::dependent_packs::{PackTypes, pack_and_callback};
use super::fit::{
    display_sized_type, fixed_list_for_unsized, not_null, nullable, open, placed, whole,
};
use super::forms::Taken;
use super::held::{publications, takes_ticks, trace_input_type, trace_pack_type};
use super::operands::{constant_text, generic_default};
use super::operands::{has_ordered_block, takes_its_type, written_null};
use super::quantifiers;
use super::requirements::Omitted;
use super::shared_packs::{
    PartialGiven, Reflections, SharedPack, adopt_decided_packs, forwards_caller_pack, may_supply,
    open_callback_inputs, open_pack, partial_packs, reopen, without_later_parts,
    without_partial_packs,
};
use super::slots::{Assigned, Slot, Takes, marks_omission, takes_any_size};
use super::{Fact, Typer, Written};
use crate::constant::{Fault, Typed};
pub(super) use crate::declared::mentions;
use crate::declared::{names_parameter, substitute_within};
use crate::hir::{self, Expr, ExprKind, UnaryOperator, ValueCategory};
use crate::program::{Binding, Declaration, DeclarationKind, LocalKind, Role};
use crate::signals::is_signal;
use crate::types::{
    Argument, CallArguments, Constant, ConstantValue, Detail, FunctionParameter, FunctionType,
    GenericKind, GenericParameter, Pack, Parameter, Scalar, Signature, Type,
};
use crate::{Program, codes, error};

/// Whether FN-17 needs a later input to complete the callback's template.
enum CallbackOrder {
    Read,
    Defer,
    Shared { index: usize, input: SourceUse },
}

/// GEN-13: substitute known generics into a value parameter's declared
/// type. An unresolved parameter leaves its place unknown.
pub(super) fn generic_value_place(
    pattern: &Type,
    own: &[Location],
    found: &[Option<Argument>],
) -> Type {
    let unknown = Argument::Type(Type::Unknown);
    let map: Vec<_> = own
        .iter()
        .copied()
        .zip(found.iter().map(|value| value.as_ref().unwrap_or(&unknown)))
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
        let unknown = Argument::Type(Type::Unknown);
        let map: Vec<_> = generics
            .iter()
            .zip(found.iter())
            .map(|(generic, value)| (generic.at, value.as_ref().unwrap_or(&unknown)))
            .collect();
        let Type::Function(mut template) = substitute_within(pattern, &map) else {
            return None;
        };
        open_callback_inputs(pattern, generics, found, &mut template);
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
        infer(pattern, &actual.ty, generics, found);
        let reusable = can_reuse
            && self.results.diagnostics.len() == reported
            && matches!(actual.kind, hir::ExprKind::StaticCallable(_))
            && whole(&actual.ty)
            && {
                let resolved_map: Vec<_> = generics
                    .iter()
                    .zip(found.iter())
                    .map(|(generic, value)| (generic.at, value.as_ref().unwrap_or(&unknown)))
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
                // EXPR-34: a connection in composition is proved no struct.
                Fact::Struct(..) => None,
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
        let unknown = Argument::Type(Type::Unknown);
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
                        bound.as_ref().unwrap_or(&unknown)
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
        template.result = Some(Type::Unknown);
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
        let unknown_type = Argument::Type(Type::Unknown);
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
                    _ => &unknown_type,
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

    /// The named arguments of a call that give a generic value
    /// parameter of the callee, each recorded in `found` as the
    /// constant it is. Returns each with the position of its parameter
    /// among `generics`, in the order written.
    ///
    /// GEN-8: "A call may give a generic value parameter of its callee
    /// by name, among its named arguments ... The value a call gives a
    /// generic value parameter is a compile-time constant ... Any other
    /// rejects."
    pub(super) fn named_generics(
        &mut self,
        list: &SourceUse,
        signature: &crate::types::Signature,
        found: &mut [Option<Argument>],
        braces_only: bool,
    ) -> Vec<(usize, SourceUse)> {
        let generics = &signature.generics;
        let mut named = Vec::new();
        for (brace, name, value) in self.call_entries(list) {
            let Some(name) = name.filter(|_| brace || !braces_only) else {
                continue;
            };
            // EXPR-10: only braces give a configuration parameter.
            if brace
                && signature.parameters.iter().any(|parameter| {
                    parameter.configuration && parameter.name == name.text.as_ref()
                })
            {
                continue;
            }
            let index = generics.iter().position(|generic| {
                matches!(generic.kind, GenericKind::Value(_)) && generic.name == name.text.as_ref()
            });
            let Some(index) = index else {
                continue;
            };
            // Given among the call's generic arguments too, `f<2>(N:
            // 3)`, or twice by name.
            if found[index].is_some() {
                self.results.diagnostics.emit(error(
                    Category::Name,
                    codes::ARGUMENT_DUPLICATE,
                    Location::new(self.env.file, name.span),
                    format!("`{}` is given twice", name.text.as_ref()),
                    "EXPR-2",
                ));
                // Read for what it reports itself.
                self.read_source(&value, Some(&Type::Unknown));
                continue;
            }
            // Read as a value of the parameter's type where that names
            // no other parameter: one that does is held to it once that
            // is known (`generic_values`), and its type reported there.
            let expected = match &generics[index].kind {
                GenericKind::Value(ty) if !names_parameter(ty) => Some(ty),
                _ => None,
            };
            self.remember_type_queries_in(&value);
            let read = self.source_constant(&value, expected);
            if let Some(why) = self.not_constant(&read, value.view()) {
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::GENERIC_ARGUMENT_CONSTANT,
                    value.at(),
                    format!(
                        "`{}` is a generic value parameter, and this is no compile-time \
                         constant: {why}",
                        name.text.as_ref()
                    ),
                    "GEN-8",
                ));
            }
            found[index] = Some(Argument::Constant(Constant {
                text: constant_text(&value),
                value: read.unwrap_or(ConstantValue::Unknown),
            }));
            named.push((index, value));
        }
        named
    }

    /// GEN-8/13: keep the source of a dependent written constant until
    /// the call supplies its parameter type. A field name is read in the
    /// current pass; an operator reference checks its public options
    /// here, and an ordinary written constant is held to its parameter's
    /// type once the call resolves it (EXPR-5).
    pub(super) fn dependent_written_values(
        &self,
        written: Option<&CallArguments>,
        signature: &Signature,
        sources: &[Option<Written<'_>>],
    ) -> Vec<(usize, SourceUse)> {
        let Some(written) = written else {
            return Vec::new();
        };
        // GEN-8b: a named pack takes no written argument, and another pack
        // takes every one from its place on.
        signature
            .written_generics()
            .into_iter()
            .take_while(|&slot| !matches!(signature.generics[slot].kind, GenericKind::Pack { .. }))
            .zip(&written.arguments)
            .enumerate()
            .filter_map(|(index, (slot, (_, argument)))| {
                let (GenericKind::Value(ty), Argument::Constant(value)) =
                    (&signature.generics[slot].kind, argument)
                else {
                    return None;
                };
                if !names_parameter(ty) || matches!(value.value, ConstantValue::Unknown) {
                    return None;
                }
                sources[index].map(|node| (slot, node.retain()))
            })
            .collect()
    }

    /// GEN-7/8: when a written constant's place still names one of the
    /// caller's type parameters, its type must fit throughout the caller's
    /// declared domain. The declaration constant reader leaves those places
    /// open until the ordinary call knows which caller bound is in scope.
    fn field_constant_in_place(
        &mut self,
        node: &SourceUse,
        expected: &Type,
        place: &str,
    ) -> ConstantValue {
        let at = node.at();
        let value =
            self.resolve_deferred_constant(at, Some(node.view()), Some(expected), Some(place));
        if !names_parameter(expected) || matches!(value, ConstantValue::Unknown) {
            return value;
        }
        let Some(actual) = self
            .typed_value(node.view(), None)
            .ok()
            .and_then(|read| read.ty().cloned())
        else {
            return value;
        };
        if self.admits(expected, &actual) {
            return value;
        }
        let domains = self.finite_domains();
        let choices: Vec<_> = domains
            .memberships()
            .into_iter()
            .filter(|(parameter, _)| mentions(expected, &[*parameter]))
            .collect();
        let trials = domains.ordinary_trials(&choices);
        if !trials.is_empty()
            && trials.len() <= crate::INSTANCES
            && trials.iter().all(|trial| {
                let map: Vec<_> = trial.iter().map(|(at, argument)| (*at, argument)).collect();
                let ty = substitute_within(expected, &map);
                if names_parameter(&ty) {
                    return self.admits(&ty, &actual);
                }
                self.source_constant(node, Some(&ty))
                    .is_ok_and(|read| crate::constant::worked_out(&read))
            })
        {
            return value;
        }
        if let Some(report) = Fault::Mismatch(Some(Box::new(actual))).report(at, place, expected)
            && !self.results.diagnostics.as_slice().contains(&report)
        {
            self.results.diagnostics.emit(report);
        }
        ConstantValue::Unknown
    }

    /// What the generic value parameters of a function are at a call,
    /// once its arguments are read: supplied constants that need a body
    /// context are held to their parameters' types, and each one nothing
    /// says anything of takes its default.
    ///
    /// GEN-13: a generic value parameter has an ordinary type, which
    /// may name a type parameter, the `T` of `<T, const fallback: T>`:
    /// what the call gives `fallback` says what `T` is where the
    /// parameters have not. GEN-8: "A generic value parameter the call
    /// does not give takes its default, when it has one."
    pub(super) fn generic_values(
        &mut self,
        callee: &TokenSite,
        declaration: &Declaration,
        generics: &[GenericParameter],
        (named, defaulted): (&[(usize, SourceUse)], &[usize]),
        found: &mut [Option<Argument>],
    ) {
        let own: Vec<Location> = generics.iter().map(|generic| generic.at).collect();
        // GEN-12: in the order they are declared, whatever order the
        // call writes them in.
        let mut ordered: Vec<&(usize, SourceUse)> = named.iter().collect();
        ordered.sort_by_key(|(index, _)| *index);
        for (index, node) in ordered {
            let GenericKind::Value(pattern) = &generics[*index].kind else {
                continue;
            };
            // ERR-9: a parameter passed on that does not fit has been reported.
            if self.results.diagnostics.as_slice().iter().any(|report| {
                report.primary == node.at() && report.code.as_str() == codes::TYPE_MISMATCH
            }) {
                continue;
            }
            let place = format!("the generic value parameter `{}`", generics[*index].name);
            let expected = generic_value_place(pattern, &own, found);
            if self
                .env
                .program
                .is_field_name_argument(node.owner, node.used)
            {
                // CTRL-12, GEN-8: a written field-dependent constant now has
                // its final place, even if its type parameter came later.
                if whole(&expected)
                    && let Some(Argument::Constant(constant)) = &mut found[*index]
                    && !matches!(constant.value, ConstantValue::Unknown)
                {
                    let place =
                        format!("`{}` of `{}`", generics[*index].name, callee.text.as_ref());
                    constant.value = self.field_constant_in_place(node, &expected, &place);
                }
                continue;
            }
            let expected = if whole(&expected) {
                let value = self.read_source(node, Some(&expected));
                self.fit(value, &expected, &place);
                expected
            } else {
                // Its type names a parameter nothing has said anything
                // of: what it is given says.
                let value = self.read_source(node, Some(&Type::Unknown));
                infer(pattern, &value.ty, generics, found);
                let expected = generic_value_place(pattern, &own, found);
                self.fit(value, &expected, &place);
                expected
            };
            // The constant as a value of that type (EXPR-5): `fallback:
            // 1` is the `f64` one where `T` is an `f64`.
            if whole(&expected) {
                let value = self
                    .source_constant(node, Some(&expected))
                    .unwrap_or(ConstantValue::Unknown);
                found[*index] = Some(Argument::Constant(Constant {
                    text: constant_text(node),
                    value,
                }));
            }
        }
        if !defaulted.is_empty() {
            self.generic_defaults(
                Location::new(self.env.file, callee.span),
                declaration,
                generics,
                defaulted,
                found,
            );
        }
    }

    /// The type of `value`, a constant an argument's type gives: of one
    /// that forwards a value parameter of the declaration being read, or
    /// names a module's constant, the type declared for it (TYPE-11), and
    /// of an expression over one, `d * 2`, what its symbol gives (OPS-1).
    fn inferred_value_type(&self, value: &ConstantValue) -> Option<Type> {
        match value {
            ConstantValue::Parameter { at, .. } => {
                let generics = &self.env.signature.generics;
                generics.iter().find_map(|generic| match &generic.kind {
                    GenericKind::Value(ty) if generic.at == *at => Some(ty.clone()),
                    _ => None,
                })
            }
            ConstantValue::Named {
                module,
                declaration,
                ..
            } => match &self.env.program.modules[*module].details[*declaration] {
                Detail::Constant(ty) => Some(ty.clone()),
                _ => None,
            },
            ConstantValue::Unary(UnaryOperator::Negate, operand) => {
                self.inferred_value_type(operand)
            }
            ConstantValue::Unary(UnaryOperator::Not, _) => Some(Type::Scalar(Scalar::Bool)),
            ConstantValue::Binary(operator, left, right) => crate::constant::binary_type(
                *operator,
                self.inferred_value_type(left).as_ref(),
                self.inferred_value_type(right).as_ref(),
            ),
            ConstantValue::RangeLength(..) => Some(Type::Scalar(Scalar::I64)),
            ConstantValue::Constructed { of, .. } => {
                Some(crate::constant::enum_type(self.env.program, of.declared))
            }
            ConstantValue::List(values) => {
                let mut element = Type::Unknown;
                let mut null = false;
                for value in values {
                    match self.inferred_value_type(value) {
                        _ if matches!(value, ConstantValue::Null) => null = true,
                        Some(ty) => element = ty,
                        None => {}
                    }
                }
                if null {
                    element = Type::Nullable(Box::new(element));
                }
                Some(Type::List {
                    element: Box::new(element),
                    size: None,
                })
            }
            ConstantValue::Tuple(values) => Some(Type::Tuple(
                values
                    .iter()
                    .map(|value| self.inferred_value_type(value).unwrap_or(Type::Unknown))
                    .collect(),
            )),
            value => crate::constant::ordinary_type(self.env.program, value),
        }
    }

    /// GEN-13: the type a struct declares for the value parameter that
    /// takes, in `actual`, what `pattern` names the parameter at `at` for:
    /// the `list<str>` of `Fixed<list<str>, []>` for the `K` of
    /// `Fixed<T, K>`. `None` where no struct says it.
    pub(super) fn slot_type(&self, at: Location, pattern: &Type, actual: &Type) -> Option<Type> {
        let part = |pattern: &Type, actual: &Type| self.slot_type(at, pattern, actual);
        match (pattern, actual) {
            (Type::Nullable(pattern), Type::Nullable(actual))
            | (Type::Set(pattern), Type::Set(actual))
            | (Type::Endpoint(pattern), Type::Endpoint(actual))
            | (Type::Atomic(pattern), Type::Atomic(actual))
            | (Type::Delta(pattern), Type::Delta(actual))
            | (
                Type::List {
                    element: pattern, ..
                },
                Type::List {
                    element: actual, ..
                },
            )
            | (
                Type::RollingWindow { value: pattern, .. },
                Type::RollingWindow { value: actual, .. },
            ) => part(pattern, actual),
            (Type::Nullable(pattern) | Type::Atomic(pattern), actual) => part(pattern, actual),
            (
                Type::Dict { key, value },
                Type::Dict {
                    key: actual_key,
                    value: actual_value,
                },
            )
            | (
                Type::Result {
                    value: key,
                    error: value,
                },
                Type::Result {
                    value: actual_key,
                    error: actual_value,
                },
            ) => part(key, actual_key).or_else(|| part(value, actual_value)),
            (Type::Tuple(patterns), Type::Tuple(actuals)) if patterns.len() == actuals.len() => {
                patterns
                    .iter()
                    .zip(actuals)
                    .find_map(|(pattern, actual)| part(pattern, actual))
            }
            (
                Type::Named {
                    module,
                    declaration,
                    arguments,
                    ..
                },
                Type::Named {
                    module: actual_module,
                    declaration: actual_declaration,
                    arguments: actual_arguments,
                    ..
                },
            ) if (module, declaration) == (actual_module, actual_declaration)
                && arguments.len() == actual_arguments.len() =>
            {
                let Detail::Struct(read) = &self.env.program.modules[*module].details[*declaration]
                else {
                    return None;
                };
                let map = read.single_arguments(actual_arguments);
                arguments
                    .iter()
                    .zip(actual_arguments)
                    .find_map(|(pattern, actual)| match (pattern, actual) {
                        (Argument::Type(pattern), Argument::Type(actual)) => part(pattern, actual),
                        (Argument::Constant(named), Argument::Constant(_))
                            if matches!(named.value, ConstantValue::Parameter { at: named, .. } if named == at) =>
                        {
                            read.generics.iter().find_map(|generic| match &generic.kind {
                                GenericKind::Value(ty)
                                    if map.iter().any(|(slot, given)| {
                                        *slot == generic.at && std::ptr::eq(*given, actual)
                                    }) =>
                                {
                                    Some(substitute_within(ty, &map))
                                }
                                _ => None,
                            })
                        }
                        _ => None,
                    })
            }
            _ => None,
        }
    }

    /// GEN-2b, TYPE-11: whether `value`, which a type says a generic value
    /// parameter is, is of the type `expected` declared for the parameter;
    /// what it is instead, for a message, where it is not. `slot` is the
    /// type declared where the value stands, where a struct says one
    /// ([`Typer::slot_type`]). One whose type is not known here fits.
    pub(super) fn unfit_inferred(
        &self,
        value: &ConstantValue,
        slot: Option<Type>,
        expected: &Type,
    ) -> Option<String> {
        let read = Typed::of(
            value.clone(),
            slot.or_else(|| self.inferred_value_type(value)),
        );
        let described = crate::constant::described(&read);
        crate::constant::fit(read, Some(expected), self.env.program)
            .is_err()
            .then_some(described)
    }

    /// GEN-2b: reports the first generic value parameter that the call's
    /// place or an argument's type gives a value of another type than it
    /// declares, where that is given: at `at` for the place, at the
    /// argument otherwise. `place` is the result and the type expected of
    /// it, and `inputs` are each parameter's pattern with what it is given.
    pub(super) fn check_inferred_values(
        &mut self,
        at: Location,
        generics: &[GenericParameter],
        place: Option<(&Type, &Type)>,
        inputs: &[(usize, &Type, Type, Location)],
        found: &[Option<Argument>],
    ) {
        let own: Vec<_> = generics.iter().map(|generic| generic.at).collect();
        for (index, generic) in generics.iter().enumerate() {
            let (GenericKind::Value(declared), Some(Argument::Constant(value))) =
                (&generic.kind, &found[index])
            else {
                continue;
            };
            let expected = generic_value_place(declared, &own, found);
            // Each is matched as inference matched it, with what the others
            // give known: a pack that one argument gives says how another's
            // tuple is matched (GEN-10), whichever comes first.
            // A pack kept apart from `found` is unknown in it.
            let mut said: Vec<_> = found
                .iter()
                .map(|given| {
                    given
                        .clone()
                        .filter(|given| !matches!(given, Argument::Type(Type::Unknown)))
                })
                .collect();
            said[index] = None;
            let mut inputs: Vec<_> = inputs.iter().collect();
            inputs.sort_by_key(|(slot, ..)| *slot);
            // Each pass finds a parameter the next one's split needs, or is
            // the last ([`revisit_tuple_inputs`]).
            let source = loop {
                let before = said.iter().flatten().count();
                if let Some((result, expected)) = place {
                    infer_from_place(result, expected, false, generics, &mut said);
                    if said[index].is_some() {
                        break Some((result, expected, at));
                    }
                }
                let giving = inputs.iter().find(|(_, pattern, actual, _)| {
                    infer(pattern, actual, generics, &mut said);
                    said[index].is_some()
                });
                if let Some((_, pattern, actual, at)) = giving {
                    break Some((*pattern, actual, *at));
                }
                if said.iter().flatten().count() == before {
                    break None;
                }
            };
            // What the call writes is held to its type as it is read.
            let Some((pattern, actual, source)) = source else {
                continue;
            };
            let slot = self.slot_type(generic.at, pattern, actual);
            let Some(described) = self.unfit_inferred(&value.value, slot, &expected) else {
                continue;
            };
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                source,
                format!(
                    "this gives `{}` a value that is {described}, and `{}` is `{expected}`",
                    generic.name, generic.name
                ),
                "GEN-2",
            ));
            return;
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
                match self.unfit_default(&default, &expected, declared) {
                    Some(Ok(value)) => {
                        // The default as a value of the type the call
                        // resolves (EXPR-5): the `f64` 2 where `T` is one.
                        let constant = Constant {
                            text: constant_text(&default),
                            value,
                        };
                        // UNIT-8: a default of a type the call decides was not
                        // judged where it is declared.
                        let dependent = names_parameter(declared)
                            && (self.typed_value(default.view(), Some(&expected)))
                                .is_ok_and(|read| read.evaluation_failed());
                        if dependent || default_fails(&constant, &own, found) {
                            self.results.diagnostics.emit(failing_default(
                                &generic.name,
                                &constant.text,
                                at,
                            ));
                            // What has been reported says nothing more (ERR-9).
                            found[index] = Some(Argument::Constant(Constant {
                                value: ConstantValue::Unknown,
                                ..constant
                            }));
                            changed = true;
                            continue;
                        }
                        if let Some(argument) =
                            defaulted_argument(self.env.program, constant, index, &own, found)
                        {
                            found[index] = Some(argument);
                            changed = true;
                        }
                    }
                    Some(Err(described)) => {
                        self.results.diagnostics.emit(error(
                            Category::Type,
                            codes::TYPE_MISMATCH,
                            at,
                            format!(
                                "this leaves `{}` to its default, {described}, and `{}` is \
                                 `{expected}` here",
                                generic.name, generic.name
                            ),
                            "GEN-13",
                        ));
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
    }

    /// The default `default` of a generic value parameter of
    /// `declaration`, declared of type `declared`, as a value of
    /// `resolved`, the type a call resolves the parameter to (GEN-13):
    /// `Ok` with it where it is one, and `Err` with what it is where it
    /// is of another type and of the one declared. `None` where that is
    /// not known, and where it is not of the type declared, which is
    /// reported where it is declared.
    pub(super) fn unfit_default(
        &self,
        default: &SourceUse,
        resolved: &Type,
        declared: &Type,
    ) -> Option<Result<ConstantValue, String>> {
        if !whole(resolved) {
            return None;
        }
        // An implied member is of no type but an enum, and of no enum
        // but one that has it (TYPE-7: "With no enum type expected,
        // `.member` rejects"): `.slow` where the call resolves `T` to an
        // `i64`, and `.medium` where it resolves it to a `Mode` with no
        // such member. Where the declared type names a parameter, it is
        // the call's to tell; otherwise it is reported where declared.
        let no_member = |fault: &Fault| matches!(fault, Fault::NoEnum | Fault::NoMember(_));
        let as_written = || -> Option<Result<ConstantValue, String>> {
            let read = self.typed_value(default.view(), None).ok()?;
            Some(Err(crate::constant::described(&read)))
        };
        let read = match self.typed_value(default.view(), Some(resolved)) {
            Ok(read) => read,
            Err(fault) if no_member(&fault) && names_parameter(declared) => return as_written(),
            Err(_) => return None,
        };
        let fits_declared = names_parameter(declared)
            || crate::constant::fit(read.clone(), Some(declared), self.env.program).is_ok();
        match crate::constant::fit(read.clone(), Some(resolved), self.env.program) {
            Ok(value) => Some(Ok(value)),
            Err(Fault::Mismatch(_)) if fits_declared => {
                Some(Err(crate::constant::described(&read)))
            }
            Err(fault) if no_member(&fault) && names_parameter(declared) => as_written(),
            Err(_) => None,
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
        let (read, mut faulty) = self.generic_arguments(name, &written, prefix, &sources)?;
        let mut fixed = vec![None; generics.len()];
        for (index, argument) in fixed_slots.into_iter().zip(read) {
            fixed[index] = argument;
        }
        faulty |= self.misforwarded(
            &name.text,
            generics,
            slots.iter().copied().zip(supplied.unwrap_or_default()),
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
            let mut written = hir::TypePackArgument::positional(index, types);
            // GEN-29a (proposed): a pack of the caller's among the written
            // types is a marker its types take the place of (GEN-10).
            let enclosing = &self.env.signature.generics;
            for ty in &written.types {
                if let Type::Parameter { at, .. } = ty
                    && enclosing.iter().any(|generic| {
                        generic.at == *at && matches!(generic.kind, GenericKind::Pack { .. })
                    })
                    && !written.tuple_sources.contains(at)
                {
                    written.tuple_sources.push(*at);
                }
            }
            written.forwarded_from = written.tuple_sources.first().copied();
            pack = Some(written);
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
        Some(ExplicitGenerics {
            sources,
            fixed,
            faulty,
            pack,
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
        // Ordinary calls retain the borrowed records. Only a descriptor
        // at a value/undetermined slot can need another interpretation.
        let has_paired = self.env.module.has_paired_default_names();
        if !given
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
        {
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
                        && matches!(argument, Argument::Type(Type::Unknown | Type::TypeValue));
                let reports = if value_slot {
                    std::slice::from_ref(&readings.value_error)
                } else {
                    &readings.type_errors
                };
                for report in reports {
                    if !self.results.diagnostics.as_slice().contains(report) {
                        self.results.diagnostics.emit(report.clone());
                    }
                }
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
                for report in reports {
                    if !self.results.diagnostics.as_slice().contains(report) {
                        self.results.diagnostics.emit(report.clone());
                    }
                }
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
    ) -> Option<(Vec<Option<Argument>>, bool)> {
        let mut found: Vec<Option<Argument>> = vec![None; generics.len()];
        let Some(given) = given else {
            return Some((found, false));
        };
        let callee = name.text.as_ref();
        if given.len() > generics.len() {
            let takes = match generics.len() {
                0 => "no generic arguments".to_string(),
                1 => "1 generic argument".to_string(),
                count => format!("{count} generic arguments"),
            };
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::GENERIC_ARGUMENT_COUNT,
                Location::new(self.env.file, name.span),
                format!("`{callee}` takes {takes} and is given {}", given.len()),
                "GEN-8",
            ));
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
                (_, Argument::Type(Type::Unknown)) => {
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
                    if let Argument::Constant(constant) = argument
                        && (field_argument
                            || crate::constant::has_deferred_type_query(&constant.value))
                    {
                        let unknown = Argument::Type(Type::Unknown);
                        let expected = match &generic.kind {
                            GenericKind::Value(pattern) => {
                                let map: Vec<_> = generics
                                    .iter()
                                    .zip(&found)
                                    .map(|(generic, arg)| {
                                        (generic.at, arg.as_ref().unwrap_or(&unknown))
                                    })
                                    .collect();
                                let substituted = substitute_within(pattern, &map);
                                whole(&substituted).then_some(substituted)
                            }
                            _ => None,
                        };
                        let place = if field_argument {
                            format!("`{}` of `{callee}`", generic.name)
                        } else {
                            format!("the generic parameter `{}`", generic.name)
                        };
                        // TYPE-18: a deferred expression at this input has
                        // its use here. A query inside a type or supplied
                        // by a default has its own declaration's source.
                        let value = if field_argument
                            || matches!(constant.value, ConstantValue::DeferredTypeQuery(query) if query == *at)
                        {
                            self.resolve_deferred_constant(
                                *at,
                                sources[position],
                                expected.as_ref(),
                                Some(&place),
                            )
                        } else {
                            self.resolve_deferred_value(
                                *at,
                                &constant.value,
                                expected.as_ref(),
                                Some(&place),
                            )
                        };
                        found[position] = Some(Argument::Constant(Constant {
                            text: constant.text.clone(),
                            value,
                        }));
                    } else {
                        // GEN-8: "The value a call gives a generic value
                        // parameter is a compile-time constant ... Any other
                        // rejects." What it comes to has been read with the
                        // types (`read`); one not valued is read again here
                        // for what it is.
                        if let Argument::Constant(Constant {
                            value: ConstantValue::Unevaluated,
                            ..
                        }) = argument
                            && let Some(node) = sources[position].map(Written::retain)
                            && let Some(why) =
                                self.not_constant(&self.source_constant(&node, None), node.view())
                        {
                            self.results.diagnostics.emit(error(
                                Category::Type,
                                codes::GENERIC_ARGUMENT_CONSTANT,
                                *at,
                                format!(
                                    "`{}` is a generic value parameter, and this is no \
                                     compile-time constant: {why}",
                                    generic.name
                                ),
                                "GEN-8",
                            ));
                        }
                        found[position] = Some(match argument {
                            Argument::Type(ty) => {
                                let ty = self.resolve_deferred_in_type(*at, ty);
                                let ty = self.project_pack_pass_type(&ty, *at);
                                Argument::Type(self.membership_type(ty))
                            }
                            Argument::Constant(_) | Argument::NoResult => argument.clone(),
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
        (!rejected).then_some((found, faulty))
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
                ty: trace_input_type(ty.clone()),
                ..*slot
            };
            self.take_back(mark, false);
            return self.argument(Some(index), node, Some((&typed, true)), Takes::Parameters);
        }
        argument
    }

    /// GEN-12, GEN-13: a written value can supply a type the other
    /// inputs left open. In `pick(null, fallback: 1)`, the fallback
    /// gives the null its place. Read in declaration order, before
    /// fitting ordinary arguments to their places.
    fn infer_written_values(
        &mut self,
        places: &Places,
        assigned: &[Assigned],
        late: &HashSet<Location>,
        found: &mut [Option<Argument>],
    ) {
        let generics = places.generics;
        let mut ordered: Vec<&(usize, SourceUse)> = places.values.iter().collect();
        ordered.sort_by_key(|(index, _)| *index);
        for (index, node) in ordered {
            let GenericKind::Value(pattern) = &generics[*index].kind else {
                continue;
            };
            let unfound: Vec<Location> = generics
                .iter()
                .zip(found.iter())
                .filter(|(_, found)| found.is_none())
                .map(|(generic, _)| generic.at)
                .collect();
            if !mentions(pattern, &unfound) {
                continue;
            }
            // GEN-10b, GEN-13: a literal cannot settle its own place
            // ahead of a witness in an unfinished pack.
            if self.modes.graph()
                && !self.env.signature.generics.is_empty()
                && generics
                    .iter()
                    .any(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
                && let Some((module, declaration, _)) = places.callable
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
                // GEN-2b: defer only the components an ordinary input
                // or a pack can still decide. The others can already
                // give a sibling argument its context (EXPR-9).
                let mut reserved = pack_bindings(
                    program,
                    &program.modules[module].declarations[declaration],
                    &missing,
                    &evidence,
                );
                reserved.extend(late.iter().copied());
                if mentions(pattern, &reserved) || !evidence.is_empty() && takes_its_type(node) {
                    let mut trial = found.to_vec();
                    self.probe_written_value(node, pattern, generics, &mut trial);
                    for ((slot, binding), generic) in found.iter_mut().zip(trial).zip(generics) {
                        if slot.is_none() && !reserved.contains(&generic.at) {
                            *slot = binding;
                        }
                    }
                    // An implied member has a name, but no enum yet.
                    // Do not propagate that tentative value through
                    // source equalities before the instance fits it.
                    if let Some(Argument::Constant(constant)) = &mut found[*index] {
                        constant.value = ConstantValue::Unevaluated;
                    }
                    continue;
                }
            }
            self.probe_written_value(node, pattern, generics, found);
        }
    }

    /// GEN-2, GEN-13: learn what a written constant supplies on its
    /// own. Roll back the read so only the final fit issues diagnostics.
    pub(super) fn probe_written_value(
        &mut self,
        node: &SourceUse,
        pattern: &Type,
        generics: &[GenericParameter],
        found: &mut [Option<Argument>],
    ) {
        if takes_its_type(node) || !self.may_reread() {
            return;
        }
        if self
            .env
            .program
            .is_field_name_argument(node.owner, node.used)
        {
            // A bare value generic can have type-position syntax.
            if let Ok(value) = self.typed_value(node.view(), None)
                && let Some(ty) = value.ty()
            {
                infer_complete(pattern, ty, generics, found);
            }
            return;
        }
        let mark = self.mark();
        let value = self.read_source(node, Some(&Type::Unknown));
        self.take_back(mark, false);
        infer_complete(pattern, &value.ty, generics, found);
    }

    /// Reads the arguments of a call into places whose types name
    /// generic parameters, finding what those stand for from the values
    /// given (GEN-2). `found` is what is known of each parameter
    /// before; what comes back is every argument, each fitted to its
    /// place with what was found put in, and what is known after.
    ///
    /// The value of a place whose type names a parameter not yet found
    /// says what the parameter is: `1` for `first: T`, `[1]` for
    /// `values: list<T>`. Such values are read first, in the order the
    /// parameters of a call (GEN-12) or the fields of a construction
    /// (GEN-2e) are declared in, with nothing expected of them, but for
    /// `null` and `.member`, which take their type from the place and say
    /// nothing of it.
    pub(super) fn infer_arguments(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        places: &Places,
        mut found: Vec<Option<Argument>>,
        takes: Takes,
    ) -> Inferred {
        // The parameters being resolved. A place's type that still
        // names one once what was found is in place is not known.
        let own: Vec<Location> = places.generics.iter().map(|generic| generic.at).collect();
        if let Some((parameter, types)) = places.written_pack {
            found[parameter] = Some(Argument::Type(Type::Tuple(types.to_vec())));
        }
        let mut given = self.assign_given((name, list), places, &found, takes);
        let mut learned = Learned::new(found);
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
        self.signal_fields(std::mem::take(&mut learned.signal_fields));
        self.infer_written_values(places, &given.assigned, &learned.late, &mut learned.found);
        self.read_late_callbacks(places, &mut given, &mut learned.found);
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
        // A resolved callback determines its reflected types before
        // another place can use a keyed member of those types (GEN-17).
        // Its part check waits for the shared packs (OPS-2).
        let before_packs = self.results.diagnostics.len();
        let mut packs = self.read_callback_packs((name, list), places, &mut given, &mut learned);
        for (pack, bound_reported) in
            self.settle_call_packs(list, places, &given, &mut learned, &mut packs)
        {
            let pack = self.hold_call_pack(
                (name, list),
                places,
                &given,
                &learned.pending,
                (pack, bound_reported),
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
            &learned.late,
            &mut learned.found,
        );
        let mut placed = self.place_arguments(
            places,
            &mut given,
            &learned,
            (&packs.bound, open_packs),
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
            // FN-17, CTRL-12: this reading, kept while part checks wait,
            // keeps no callback its packs rejected, so that a kept
            // lambda's replay does not check it, while another reading,
            // as a field loop's for another field, keeps its own
            // ([`Typer::check_selected_callback`], #1786).
            for position in unchecked {
                if let Some(argument) = &mut placed.arguments[position]
                    && matches!(argument.value.kind, hir::ExprKind::StaticCallable(_))
                {
                    argument.value.kind = hir::ExprKind::Unread;
                }
            }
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
            self.assign_dependent(name, list, places.slots, takes, places.aside, dependent);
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
            source_contexts: source_contexts(places, &assigned, found, takes),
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
        // GEN-2: "One later argument changes what an earlier
        // argument decided: an abstract struct that the type
        // decided inherits from widens the parameter to that
        // struct". So a parameter written with `T`, a `T?` or an
        // `atomic<T>` is read here though an earlier argument has
        // said what `T` is, where that is a struct. GEN-1c: and so is
        // a struct's field written `T`.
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
        if takes_its_type(node)
            || self.waits_for_schema(node, widenable)
            || !(mentions(pattern, &unfound)
                || mentions(pattern, &open_packs)
                || widenable.is_some())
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
    fn waits_for_schema(&self, node: &SourceUse, widenable: Option<usize>) -> bool {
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
        let contexts = &given.source_contexts;
        // A forwarded entry is already typed in the enclosing
        // instance. Its type informs inference like any other input.
        if let Some(value) = &given.values[position] {
            self.learn_from(places, contexts, reading, value, learned, takes);
            return None;
        }
        let sequence = node.ungrouped().sequence();
        let read_as = first_place(
            (pattern, sequence),
            unfound,
            places.generics,
            &learned.found,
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
        // With an ordered block among the arguments, every one is read
        // where it is written (CTRL-10).
        let ordered = given.first_block != given.assigned.len();
        if ordered
            || widenable
                .is_some_and(|at| read_only_to_widen(pattern, places.generics, &learned.found[at]))
        {
            if self.may_reread() {
                let mark = self.mark();
                let value = as_given(self.read_at_place(places, node, &read_as));
                self.learn_from(places, contexts, reading, &value, learned, takes);
                self.take_back(mark, false);
            }
            return None;
        }
        let reported = self.results.diagnostics.len();
        let mark = (takes == Takes::Fields && widenable.is_some()).then(|| self.mark());
        let value = as_given(self.read_at_place(places, node, &read_as));
        self.learn_from(places, contexts, reading, &value, learned, takes);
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
        source_contexts: &[&Type],
        reading: &FirstReading,
        value: &Expr,
        learned: &mut Learned<'s>,
        takes: Takes,
    ) {
        let generics = places.generics;
        let FirstReading {
            index,
            node,
            pattern,
            widenable,
        } = *reading;
        let slot = &places.slots[index];
        let unsettled = self.modes.graph()
            && self.modes.hook().is_none()
            && !whole(&value.ty)
            && self.category(value) == ValueCategory::Unsettled;
        let actual = counted(
            pattern,
            value,
            self.inferred_from(slot.listed, value, takes),
        );
        let actual = without_later_parts(actual, unsettled, (node, pattern), generics);
        let field_pattern = self.payload_pattern(takes == Takes::Fields, value, pattern);
        let pattern = field_pattern.as_ref().unwrap_or(pattern);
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
        if let Some(generic) = widenable {
            let at = generics[generic].at;
            let fixed = source_contexts.iter().any(|ty| mentions(ty, &[at]));
            let replayed = unsettled && !fixed;
            if let Some((_, actual)) = widening_input(pattern, actual, generics)
                && self.widen_or_reopen(&mut learned.found[generic], actual, replayed)
            {
                learned.reopened.push(at);
            }
            return;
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
        learned
            .pending
            .extend(self.pending_packs((node, value), pattern, generics));
        let before: Vec<bool> = learned.found.iter().map(Option::is_some).collect();
        infer(pattern, actual, generics, &mut learned.found);
        for (index, was) in before.into_iter().enumerate() {
            if was {
                continue;
            }
            let generic = &generics[index];
            // GEN-2, GEN-7: a literal can echo an unresolved size from
            // its provisional place. A parameter in the caller's scope,
            // including a recursive call's own N, is genuine evidence.
            if let Some(Argument::Constant(constant)) = &learned.found[index]
                && generics.iter().any(|parameter| {
                    constant.value.names_one_of(&[parameter.at])
                        && !self
                            .env
                            .signature
                            .generics
                            .iter()
                            .any(|caller| caller.at == parameter.at)
                })
            {
                learned.found[index] = None;
            }
            if learned.late.contains(&generic.at)
                && matches!(generic.kind, GenericKind::Type | GenericKind::Pack { .. })
                && !source_contexts.iter().any(|ty| mentions(ty, &[generic.at]))
            {
                // GEN-2 and GEN-12: the earlier unresolved
                // input gets the first opportunity to bind
                // this parameter, in declared order.
                learned.found[index] = None;
            }
            if unsettled
                && learned.found[index].is_none()
                && may_supply(node, pattern, generics, generic)
            {
                learned.late.insert(generic.at);
            }
            learned.by_argument[index] |= learned.found[index].is_some();
        }
    }

    /// FN-17: a later ordinary argument can supply a callback's
    /// input types. Once they are known the callback can supply its
    /// remaining types before the call takes any defaults (GEN-2).
    fn read_late_callbacks(
        &mut self,
        places: &Places,
        given: &mut GivenArguments,
        found: &mut [Option<Argument>],
    ) {
        let generics = places.generics;
        for &position in &given.order {
            let entry = &given.assigned[position];
            let Some(index) = entry.slot else {
                continue;
            };
            let pattern = places.patterns[index];
            if entry.forwarded.is_none()
                && given.values[position].is_none()
                && matches!(pattern, Type::Function(template) if template.named_pack.is_none())
                && generics
                    .iter()
                    .zip(&*found)
                    .any(|(generic, value)| value.is_none() && mentions(pattern, &[generic.at]))
                && self.may_reread()
                && let Some(value) = self.infer_function_argument(
                    &entry.value,
                    pattern,
                    generics,
                    found,
                    position <= given.first_block,
                    &[],
                )
            {
                given.values[position] = Some(value);
            }
        }
    }

    /// A nullable place supplies no final bare success type (GEN-2).
    /// The probe of a value given to a ref result still reports the
    /// endpoint mismatch when the value has no fault of its own.
    fn infer_from_result(&self, name: &TokenSite, places: &Places, found: &mut [Option<Argument>]) {
        if let Some((result, place)) = places.result_fallback
            && (!matches!(place, Type::Nullable(_))
                || self.modes.designating() == Some(Location::new(self.env.file, name.span)))
        {
            infer(
                result,
                not_null(Some(place)).unwrap_or(place),
                places.generics,
                found,
            );
        }
    }

    /// GEN-2d: what the `requires` binds, and last of all the defaults:
    /// the call, its place and its arguments have not said what these are,
    /// and each is known before any argument is held to its place. A pack
    /// that is settled only later is read again by the caller.
    fn settle_defaults(
        &mut self,
        places: &Places,
        given: &GivenArguments,
        settled_packs: &[hir::TypePackArgument],
        late: &HashSet<Location>,
        found: &mut [Option<Argument>],
    ) -> Omitted {
        let probed = self.probe_packs(places, given, found);
        let packs = self.read_packs(places, given, (&probed, settled_packs), found);
        let mut late = late.clone();
        // GEN-12: in a generic graph the instance settles the rest of an
        // argument that is not whole here, `ok(chosen)`, and that decides.
        if self.modes.graph() && !self.env.signature.generics.is_empty() {
            for (entry, value) in given.assigned.iter().zip(&given.values) {
                if let Some(slot) = entry.slot
                    && !value.as_ref().is_some_and(|value| whole(&value.ty))
                    // `null` and `.member` never say what it is.
                    && !(written_null(&entry.value) || entry.value.implied())
                {
                    let named = places.generics.iter().map(|generic| generic.at);
                    late.extend(named.filter(|at| mentions(places.patterns[slot], &[*at])));
                }
            }
        }
        self.settle_omitted(
            places.declaration,
            places.generics,
            &packs,
            (&places.defaults, &late),
            found,
        )
    }

    /// Reads what is given to the packs of types, which no other argument
    /// needs before its place, where an `any` may bind from it an unresolved
    /// parameter before arguments are placed or defaults are taken (GEN-2d,
    /// GEN-10b). Each reading is taken back: only its type is used.
    fn probe_packs(
        &mut self,
        places: &Places,
        given: &GivenArguments,
        found: &[Option<Argument>],
    ) -> Vec<Option<Expr>> {
        let mut probed = vec![None; given.assigned.len()];
        let has_open_non_pack = places.generics.iter().zip(found).any(|(generic, found)| {
            !matches!(generic.kind, GenericKind::Pack { .. }) && found.is_none()
        });
        if !has_open_non_pack || !quantifiers::may_bind(self.env.program, places.declaration) {
            return probed;
        }
        for (position, entry) in given.assigned.iter().enumerate() {
            let Some(index) = entry.slot else {
                continue;
            };
            let slot = &places.slots[index];
            if slot.type_pack.is_none()
                || given.values[position].is_some()
                || takes_its_type(&entry.value)
                || !self.may_reread()
            {
                continue;
            }
            let mark = self.mark();
            let value = if matches!(places.patterns[index], Type::Trace { .. }) {
                let slot = Slot {
                    ty: trace_input_type(Type::Unknown),
                    ..*slot
                };
                let place = Some((&slot, true));
                self.argument(Some(index), &entry.value, place, Takes::Parameters)
                    .value
            } else if matches!(slot.ty, Type::Endpoint(_)) {
                let place = Type::Endpoint(Box::new(Type::Unknown));
                self.read_at_place(places, &entry.value, &place)
            } else {
                let value = self.read_source(&entry.value, None);
                // TST-16: a const function takes a trace's publications.
                if slot.listed {
                    publications(value)
                } else {
                    value
                }
            };
            if self.take_back(mark, false) {
                probed[position] = Some(value);
            }
        }
        probed
    }

    /// The packs whose types the settled callbacks, tuples, or values read so
    /// far give, for a positive `any` to bind from before arguments are placed
    /// or defaults are taken (GEN-10b).
    fn read_packs(
        &self,
        places: &Places,
        given: &GivenArguments,
        (probed, settled_packs): (&[Option<Expr>], &[hir::TypePackArgument]),
        found: &[Option<Argument>],
    ) -> Vec<hir::TypePackArgument> {
        let mut packs = Vec::new();
        let in_generic_graph = self.modes.graph() && !self.env.signature.generics.is_empty();
        for (index, generic) in places.generics.iter().enumerate() {
            if !matches!(generic.kind, GenericKind::Pack { .. }) {
                continue;
            }
            let settled = settled_packs.iter().find(|pack| pack.parameter == index);
            // What a tuple given earlier says of the pack.
            let captured = match &found[index] {
                Some(Argument::Type(Type::Tuple(types))) => Some(types),
                _ => None,
            };
            let slot = (places.slots.iter()).position(|slot| slot.type_pack == Some(index));
            if let Some(slot) = slot {
                if given.computed {
                    continue;
                }
                let values = (given.values.iter().zip(probed))
                    .map(|(kept, probed)| kept.as_ref().or(probed.as_ref()));
                let of_pack: Vec<_> = (given.assigned.iter().zip(values))
                    .filter(|(entry, _)| entry.slot == Some(slot))
                    .collect();
                // GEN-2b: a tuple decides the width with the types.
                let captured = captured.filter(|types| types.len() == of_pack.len());
                let mut pending_entry = false;
                let entries: Vec<_> = (of_pack.into_iter().enumerate())
                    .map(|(position, (entry, value))| {
                        let given_ty = || {
                            value.map(|value| {
                                // TST-5: only the call an `eval` stands for has these.
                                let evaluating =
                                    matches!(places.patterns[slot], Type::Trace { .. });
                                self.pack_entry_type(&places.slots[slot], value, evaluating)
                            })
                        };
                        let key = entry
                            .pack
                            .clone()
                            .map(|(_, key)| key)
                            .or_else(|| settled.and_then(|pack| pack.keys.get(position).cloned()))
                            .unwrap_or(hir::PackKey::Position(position));
                        let settled_ty = settled
                            .and_then(|pack| pack.types.get(position).cloned())
                            .filter(whole);
                        // A list written out takes its size from the tuple.
                        let captured = captured.map(|types| types[position].clone());
                        let ty = captured
                            .filter(whole)
                            .or(settled_ty)
                            .or_else(given_ty)
                            .unwrap_or(Type::Unknown);
                        if !whole(&ty) && !takes_its_type(&entry.value) {
                            pending_entry = true;
                        }
                        (key, ty)
                    })
                    .collect();
                let mut pack = hir::TypePackArgument::keyed(index, entries);
                pack.infer_from_arguments = in_generic_graph
                    && places
                        .written_pack
                        .is_none_or(|(written, _)| written != index)
                    && !matches!(places.patterns[slot], Type::Trace { .. })
                    && pending_entry;
                packs.push(pack);
            } else if let Some(settled) = settled {
                if settled.forwarded_from.is_none() || settled.holds_its_source() {
                    packs.push(settled.clone());
                }
            } else if let Some(types) = captured
                && !given.computed
            {
                let entries = (types.iter().enumerate())
                    .map(|(position, ty)| (hir::PackKey::Position(position), ty.clone()))
                    .collect();
                let mut pack = hir::TypePackArgument::keyed(index, entries);
                pack.infer_from_arguments =
                    in_generic_graph && pack.types.iter().any(|ty| !whole(ty));
                packs.push(pack);
            }
        }
        packs
    }

    /// The type that `value`, given to the pack declared at `slot`, adds to
    /// it: what an endpoint carries, what a trace of an `eval` publishes, and
    /// otherwise the type it is inferred from (FN-8, TST-5).
    pub(super) fn pack_entry_type(&self, slot: &Slot, value: &Expr, evaluating: bool) -> Type {
        if matches!(slot.ty, Type::Endpoint(_)) {
            match &value.ty {
                Type::Endpoint(payload) => payload.as_ref().clone(),
                _ => Type::Unknown,
            }
        } else if evaluating {
            trace_pack_type(&value.ty).cloned().unwrap_or(Type::Unknown)
        } else {
            self.inferred_from(slot.listed, value, Takes::Parameters)
        }
    }

    /// Reads the callbacks whose parameters are a pack of the callable's,
    /// and takes from each function given what its type says (GEN-17).
    fn read_callback_packs(
        &mut self,
        (name, list): (&TokenSite, &SourceUse),
        places: &Places,
        given: &mut GivenArguments,
        learned: &mut Learned<'_>,
    ) -> CallPacks {
        let generics = places.generics;
        let mut packs = CallPacks::default();
        if let Some(callable) = places.callable
            && (given.dependent_pack.is_some()
                || callable.2.parameters.iter().any(|parameter| {
                    matches!(&parameter.ty, Type::Function(template) if template.named_pack.is_some())
                }))
        {
            // GEN-2d, GEN-17: the reflected pack may change the binding.
            // Keep the defaults for reading the callback private to this trial.
            let mut trial = learned.found.clone();
            let defaulted = self.settle_defaults(places, given, &[], &learned.late, &mut trial).defaults();
            let unresolved = Argument::Type(Type::Unknown);
            let map = known_arguments(generics, &trial, Some(&unresolved));
            let (bound, rejected, deferred) = self.read_dependent_call(
                (name, list),
                (callable, given.dependent_pack),
                (places.slots, &map, &defaulted),
                (&mut given.assigned, &mut given.values),
            );
            given.rejected_dependent |= rejected;
            packs.bound = bound;
            (packs.deferred_parts, packs.owned_faults) = deferred;
        }
        for (entry, value) in given.assigned.iter().zip(&given.values) {
            if let (Some(index), Some(value)) = (entry.slot, value)
                && matches!(value.kind, hir::ExprKind::StaticCallable(_))
            {
                infer(
                    places.patterns[index],
                    &value.ty,
                    generics,
                    &mut learned.found,
                );
            }
        }
        packs
    }

    /// The packs the call's tuples capture and its callbacks reflect, each
    /// settled between its sources (GEN-2, GEN-17), with whether its bounds
    /// were reported. `packs` keeps those that values are still to supply.
    fn settle_call_packs(
        &mut self,
        list: &SourceUse,
        places: &Places,
        given: &GivenArguments,
        learned: &mut Learned,
        packs: &mut CallPacks,
    ) -> Vec<(hir::TypePackArgument, bool)> {
        let generics = places.generics;
        // GEN-3: later tuple evidence can determine a partition that an
        // earlier argument could not yet split. Reuse settled input types;
        // do not reread literals or change GEN-2 argument precedence.
        // GEN-12: an earlier whole tuple may still decide the width
        // and types. Replay its equations in the instance, in order.
        let deferred: Vec<_> = generics
            .iter()
            .filter_map(|generic| {
                (matches!(generic.kind, GenericKind::Pack { .. })
                    && learned.late.contains(&generic.at)
                    && !given
                        .source_contexts
                        .iter()
                        .any(|ty| mentions(ty, &[generic.at])))
                .then_some(generic.at)
            })
            .collect();
        let tuple_inputs = learned
            .evidence
            .iter()
            .filter(|(pattern, _)| !mentions(pattern, &deferred))
            .map(|(pattern, actual)| (pattern, actual))
            .collect::<Vec<_>>();
        // GEN-2, GEN-12: so may an earlier argument that settles late decide a
        // type that such a tuple names beside its pack.
        let held: Vec<_> = (0..generics.len())
            .filter(|&index| {
                let at = generics[index].at;
                matches!(generics[index].kind, GenericKind::Type)
                    && learned.found[index].is_none()
                    && learned.late.contains(&at)
                    && !given.source_contexts.iter().any(|ty| mentions(ty, &[at]))
            })
            .collect();
        settle_tuple_inputs(&tuple_inputs, generics, &mut learned.found);
        for index in held {
            learned.found[index] = None;
        }
        let captures =
            tuple_pack_bindings(generics, &mut learned.found, &self.env.signature.generics);
        let captures_width: Vec<(Location, usize)> = captures
            .iter()
            .filter(|pack| pack.forwarded_from.is_none())
            .map(|pack| (generics[pack.parameter].at, pack.types.len()))
            .collect();
        let shared = SharedPack {
            generics,
            patterns: &places.patterns,
            tuples: learned
                .evidence_slots
                .iter()
                .zip(&learned.evidence)
                .map(|(slot, (pattern, actual))| (*slot, pattern, actual))
                .collect(),
            assigned: &given.assigned,
            values: &given.values,
            reflections: &packs.bound,
            widths: captures_width,
            placed: &learned.placed,
        };
        // GEN-17: a pack no tuple captures is bound by the first function
        // argument that reflects it, and the others are held to it.
        let mut uncaptured: Vec<usize> = packs
            .bound
            .iter()
            .filter(|pack| pack.reflected.is_some())
            .map(|pack| pack.parameter)
            .filter(|parameter| captures.iter().all(|pack| pack.parameter != *parameter))
            .collect();
        uncaptured.sort_unstable();
        uncaptured.dedup();
        let mut shared_packs: Vec<_> = captures
            .into_iter()
            .map(|pack| self.settle_shared_pack(list, &shared, pack))
            .collect();
        let mut open = Vec::new();
        for &parameter in &uncaptured {
            match self.settle_reflections(list, &shared, parameter, places.slots, given.computed) {
                Reflections::Bound(pack, held) => shared_packs.push((pack, held)),
                Reflections::Open(prefixes) => {
                    open.extend(prefixes);
                    if places
                        .slots
                        .iter()
                        .any(|slot| slot.type_pack == Some(parameter))
                    {
                        packs.from_values.push(parameter);
                    }
                }
            }
        }
        drop(shared);
        // GEN-17: only accepted prefixes can give the values a place.
        packs
            .bound
            .retain(|pack| !uncaptured.contains(&pack.parameter));
        packs.bound.extend(open);
        shared_packs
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
        (mut pack, bound_reported): (hir::TypePackArgument, bool),
    ) -> hir::TypePackArgument {
        let generic = &places.generics[pack.parameter];
        // GEN-2b, GEN-10: the width of a tuple that is not whole stands
        // until the instance settles what decides the pack.
        let provisional = pending.contains(&generic.at) && !pack.types.iter().all(whole);
        if !bound_reported && !provisional {
            self.check_tuple_pack(Location::new(self.env.file, name.span), generic, &pack);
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
        let forwarded = pack
            .forwarded_from
            .is_some()
            .then(|| tuple_pack_cardinality(&pack, &self.env.signature.generics, self.env.program));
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
                let sites: Vec<Location> = entries().map(|entry| entry.value.at()).collect();
                let length = match forwarded {
                    Some(caller) => {
                        if !given.computed {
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
                    && pack.reflected.is_none()
                    && Some(sites.len() as u64) == length
                {
                    pack.keys = entries()
                        .enumerate()
                        .map(|(position, entry)| {
                            entry
                                .name_text()
                                .map_or(hir::PackKey::Position(position), |name| {
                                    hir::PackKey::Name(name.to_string())
                                })
                        })
                        .collect();
                }
            }
        }
        pack
    }

    /// GEN-2b: settles the packs whose tuples leave part of them open, as
    /// far as the call can. Gives those still open.
    fn settle_open_packs(
        &mut self,
        name: &TokenSite,
        places: &Places,
        given: &GivenArguments,
        learned: &mut Learned,
        packs: &mut CallPacks,
        takes: Takes,
    ) -> Vec<Location> {
        let partial = PartialGiven {
            at: Location::new(self.env.file, name.span),
            generics: places.generics,
            slots: places.slots,
            patterns: &places.patterns,
            assigned: &given.assigned,
            values: &given.values,
            named: places.written_pack.map(|(parameter, _)| parameter),
            takes,
            evidence: &learned.evidence,
            evidence_slots: &learned.evidence_slots,
            found: &learned.found,
        };
        let (open_packs, undecided) = self.settle_partial_packs(
            &partial,
            &mut packs.bound,
            &mut learned.late,
            &mut learned.pending,
        );
        for index in undecided {
            learned.found[index] = None;
        }
        open_packs
    }

    /// Each argument now takes its place with the resolved parameters.
    fn place_arguments(
        &mut self,
        places: &Places,
        given: &mut GivenArguments,
        learned: &Learned,
        (type_packs, open_packs): (&[hir::TypePackArgument], Vec<Location>),
        own: &[Location],
        takes: Takes,
    ) -> PlacedArguments {
        let generics = places.generics;
        let unresolved = Argument::Type(Type::Unknown);
        let unfound = unfound(generics, &learned.found);
        let awaited = awaited(places, given, &unfound);
        // GEN-8, EXPR-9: where the arguments have said all that the result
        // names, as the `i64` of `in_list([]) == 1` names nothing, the
        // call's place has no more to say of these places, and none reads
        // the call again (#729).
        let settled =
            places.settled || (places.awaited).is_some_and(|result| !mentions(result, &unfound));
        let generic_body = self.modes.graph() && !self.env.signature.generics.is_empty();
        let callback_types = if generic_body && !learned.late.is_empty() {
            late_callback_types(places, given, &unfound, &awaited, &learned.late)
        } else {
            Vec::new()
        };
        let placing = Placing {
            places,
            settled,
            assigned: &given.assigned,
            learned,
            own,
            type_packs,
            pack_types: PackTypes::new(generics, type_packs),
            map: known_arguments(generics, &learned.found, Some(&unresolved)),
            unfound,
            awaited,
            open_packs,
            generic_body,
            callback_types,
            takes,
        };
        let mut placed = PlacedArguments {
            arguments: Vec::with_capacity(given.assigned.len()),
            checked: places
                .callable
                .map_or_else(Default::default, |(module, declaration, _)| {
                    super::arguments::CheckedArguments::new(self.env.program, module, declaration)
                }),
            contextual: Vec::new(),
            missing_pack_context: Vec::new(),
        };
        let mut kept = 0;
        for (position, assigned) in given.assigned.iter().enumerate() {
            let contextual = placed.contextual.len();
            let value = given.values[position].take();
            let argument = match (assigned.slot, value) {
                (Some(index), value) => {
                    // EXPR-9, ERR-9: read_without_place already discarded
                    // readings to repeat. Keep a literal that reported a
                    // fault even when its place has since been resolved.
                    let read = (value, given.unfitted[position]);
                    self.place_argument(&placing, (position, index), read, &mut placed)
                }
                (None, Some(value)) => Some(hir::Argument {
                    parameter: None,
                    pack: None,
                    value,
                }),
                (None, None) => Some(self.argument(None, &assigned.value, None, takes)),
            };
            if argument.is_some() {
                placed.checked.push(Some(&assigned.value));
                // Contextual replay indexes the arguments that survive omission.
                for source in &mut placed.contextual[contextual..] {
                    source.position = kept;
                }
                kept += 1;
            }
            placed.arguments.push(argument);
        }
        placed
    }

    /// The argument at `position`, in its place `index`: `value`, where a
    /// reading of it was kept, or what it is read as there.
    fn place_argument(
        &mut self,
        placing: &Placing,
        (position, index): (usize, usize),
        (value, unfitted): (Option<Expr>, bool),
        placed: &mut PlacedArguments,
    ) -> Option<hir::Argument> {
        let places = placing.places;
        let Assigned {
            pack,
            value: node,
            forwarded,
            ..
        } = &placing.assigned[position];
        let pattern = places.patterns[index];
        let traced = matches!(pattern, Type::Trace { .. });
        let reflected_trace = matches!(pattern, Type::Trace { cell, .. }
            if cell.any_part(&|ty| matches!(ty, Type::PackMember { .. }), &|_| false));
        let written_type = self.written_pack_type(placing, position, index);
        let declared = &places.slots[index];
        let may_omit = placing.takes == Takes::Parameters
            && forwarded.is_none()
            && !declared.constant
            && declared.pack.is_none()
            && !declared.required
            && written_null(node);
        let ty = self.placed_type(
            placing,
            (position, pattern),
            (written_type.as_ref(), declared.type_pack),
            reflected_trace,
            may_omit,
        )?;
        // GEN-2b: a pack the call writes decides its inputs before any
        // argument is read, as a type it writes does.
        let written_here = places
            .written_pack
            .is_some_and(|(written, _)| declared.type_pack == Some(written));
        let any_size =
            declared.any_size || written_here && written_type.as_ref().is_some_and(takes_any_size);
        let slot = Slot {
            ty,
            any_size,
            ..*declared
        };
        let depends_on_instance = self.depends_on_instance(placing, position, pattern, &slot);
        // A place whose type names a parameter nothing resolved
        // is not known, and where the call is settled it never
        // will be. Its argument is then read as one of which
        // nothing is expected, so that what it leaves unresolved
        // itself is reported: the `repeat(1)` of
        // `same(repeat(1), repeat(2))`. `null` and `.member`
        // have no reading of their own. An unwritten type pack
        // learns each argument's type separately (GEN-8). A
        // captured or reflected eval input stays a trace while
        // its cells' type is settled (TST-5).
        let unfound_type = match slot.type_pack {
            Some(_) => written_type.is_none(),
            None => {
                mentions(pattern, &placing.unfound)
                    || traced && mentions(pattern, &placing.open_packs)
            }
        };
        let placeless = placing.settled
            && !matches!(slot.ty, Type::Endpoint(_) | Type::Function(_))
            && !(reflected_trace || traced && pack.is_some())
            && !takes_its_type(node)
            && !depends_on_instance
            && unfound_type;
        let reported = self.results.diagnostics.len();
        let facts = (depends_on_instance
            || self.depends_on_pack(placing, position, pattern, traced))
        .then(|| self.argument_facts());
        let place = ArgumentPlace {
            defer_callback: depends_on_instance && matches!(slot.ty, Type::Function(_)),
            position,
            index,
            slot,
            traced,
            pack_typed: written_type.is_some(),
            placeless,
            provisional: facts.is_some()
                && placing.generic_body
                && placing.takes == Takes::Parameters
                && node.ungrouped().callee().is_some()
                && reads_by_place(self.env.program, node),
        };
        let mut argument =
            self.read_in_place(placing, &place, (value, unfitted), &mut placed.contextual);
        let slot = &place.slot;
        if self.results.diagnostics.len() == reported {
            self.report_resized_list(placing, pattern, slot, &argument.value);
        }
        if placing.settled && forwarded.is_none() {
            let decided = (
                &placing.pack_types,
                placing.map.as_slice(),
                placing.unfound.as_slice(),
            );
            let open = (places.generics, placing.open_packs.as_slice());
            let from = (reported, placeless);
            self.report_open_argument(node, (pattern, slot), decided, open, from);
        }
        // GEN-8: a place not known yet can still decide what the result names.
        let decided = places.settled
            || places.awaited.is_some_and(|result| {
                !placing
                    .unfound
                    .iter()
                    .any(|at| mentions(pattern, &[*at]) && mentions(result, &[*at]))
            });
        if decided
            && !depends_on_instance
            && !mentions(pattern, &placing.awaited)
            && !placing
                .learned
                .pending
                .iter()
                .any(|at| mentions(pattern, &[*at]))
        {
            self.report_open_function(node, (pattern, &placing.unfound), &argument.value);
        }
        argument.pack = pack.as_ref().map(|(_, key)| key.clone());
        if let Some(parameter) = slot.type_pack
            && !whole(&argument.value.ty)
            && takes_its_type(node)
        {
            placed.missing_pack_context.push(parameter);
        }
        if self.results.diagnostics.len() == reported {
            let read = (position, &argument.value);
            // GEN-2, EXPR-5: one that has a type already says what it is,
            // and the place that an earlier argument settles can change it.
            let offers = (facts.is_some()
                && placing.takes == Takes::Parameters
                && reads_by_place(self.env.program, node))
            .then(|| {
                self.inferred_from(slot.listed, &argument.value, placing.takes)
                    .clone()
            })
            .filter(whole);
            placed.contextual.extend(self.keep_contextual(
                node,
                (pattern, places.generics),
                read,
                (facts, offers),
            ));
        }
        Some(argument)
    }

    /// GEN-2b, condition 3: reports `value`, a list of a fixed size, in the
    /// place `slot` that an earlier argument decided as a list of none.
    fn report_resized_list(
        &mut self,
        placing: &Placing,
        pattern: &Type,
        slot: &Slot,
        value: &Expr,
    ) {
        let learned = placing.learned;
        if !resized_list(
            pattern,
            &value.ty,
            placing.places.generics,
            &learned.by_argument,
            &learned.found,
        ) {
            return;
        }
        let (actual, decided) = (display_sized_type(&value.ty), display_sized_type(&slot.ty));
        self.results.diagnostics.emit(
            error(
                Category::Type,
                codes::TYPE_MISMATCH,
                value.at,
                format!(
                    "this is `{actual}`, and the parameter `{}` is `{decided}`",
                    slot.name
                ),
                "GEN-2b",
            )
            .with_note(
                "an earlier argument decided this type, and it takes no list of another size",
            ),
        );
    }

    /// The type that a type pack, written by the call or settled, gives the
    /// argument at `position`, whose place is `index`. `None` where the
    /// place is no such pack's or nothing gives it one.
    fn written_pack_type(&self, placing: &Placing, position: usize, index: usize) -> Option<Type> {
        let places = placing.places;
        let generic = places.slots[index].type_pack?;
        let pack = &placing.assigned[position].pack;
        // GEN-29a (proposed), condition 2, and GEN-32: where the
        // types expand a pack of the caller's, the argument has the
        // type at its place among them: `Us[1]` for the second
        // under `...Us{2}`. One whose place a pack of unknown
        // length may move is not known; the count is held at the
        // call (`pack.cardinality`).
        let enclosing = &self.env.signature.generics;
        let program = self.env.program;
        let at_place = |types: &[Type]| {
            let position = pack.as_ref()?.0;
            if forwards_caller_pack(types, enclosing) {
                Some(
                    i64::try_from(position)
                        .ok()
                        .and_then(|position| {
                            super::pack_lengths::tuple_element(program, types, position)
                        })
                        .unwrap_or(Type::Unknown),
                )
            } else {
                types.get(position).cloned()
            }
        };
        // GEN-2, GEN-17: the first callback to fix an input
        // supplies its type. A later one may fix more inputs.
        places
            .written_pack
            .filter(|(written, _)| *written == generic)
            .and_then(|(_, types)| at_place(types))
            .or_else(|| {
                placing
                    .type_packs
                    .iter()
                    .filter(|bound| bound.parameter == generic)
                    .find_map(|bound| at_place(&bound.types))
            })
    }

    /// The type of the place written `pattern` that the argument at
    /// `position` takes: what was found put in, and the type its pack gives
    /// it, `written`, where it has one. `None` if a written null omits it.
    fn placed_type(
        &mut self,
        placing: &Placing,
        (position, pattern): (usize, &Type),
        (written, type_pack): (Option<&Type>, Option<usize>),
        reflected_trace: bool,
        may_omit: bool,
    ) -> Option<Type> {
        let Assigned {
            pack, value: node, ..
        } = &placing.assigned[position];
        let mut resolved_type = |ty| {
            let ty = placing
                .pack_types
                .project(ty, &placing.map)
                .unwrap_or_else(|missing| {
                    self.pack_member_fault(node.at(), &missing);
                    Type::Unknown
                });
            placed(self.env.program.resolve_instance_type(ty), placing.own)
        };
        let (ty, form_trace) = match (written, pattern) {
            (Some(ty), Type::Endpoint(_)) => (Type::Endpoint(Box::new(ty.clone())), false),
            (None, Type::Endpoint(_)) if type_pack.is_some() => {
                (Type::Endpoint(Box::new(Type::Unknown)), false)
            }
            (Some(ty), Type::Trace { .. }) => (ty.clone(), true),
            (Some(ty), _) => (ty.clone(), false),
            // TST-5 and GEN-17: form the publication type after a
            // pack input or a reflected member type is substituted.
            (None, Type::Trace { cell, .. })
                if reflected_trace || pack.is_some() && names_parameter(cell) =>
            {
                (resolved_type(cell), true)
            }
            (None, _) => (resolved_type(pattern), false),
        };
        // UNIT-8, TYPE-9, TST-5: substitute the parameter type first to
        // distinguish ordinary null from omission. A reflected window's
        // trace cell then has only the arrival type (GEN-17b).
        if may_omit
            && whole(&ty)
            && (marks_omission(&ty) || ty.trace_payload().as_ref().is_some_and(marks_omission))
        {
            return None;
        }
        let ty = if form_trace { trace_input_type(ty) } else { ty };
        // ERR-2, GEN-10: retain the selected payload even if a
        // missing pack prevents projecting the complete result.
        if placing.generic_body
            && matches!(ty, Type::Unknown)
            && let Type::Result { value, error } = pattern
            && has_tuple_equation(pattern, placing.places.generics)
        {
            Some(Type::Result {
                value: Box::new(resolved_type(value)),
                error: Box::new(resolved_type(error)),
            })
        } else {
            Some(ty)
        }
    }

    /// EXPR-9, ERR-2 and FN-17: a contextual expression or
    /// anonymous callback may need the slot another argument
    /// can settle in the graph instance (GEN-2).
    fn depends_on_instance(
        &self,
        placing: &Placing,
        position: usize,
        pattern: &Type,
        slot: &Slot,
    ) -> bool {
        let assigned = &placing.assigned[position];
        let node = &assigned.value;
        if assigned.forwarded.is_some() || matches!(pattern, Type::Trace { .. }) || whole(&slot.ty)
        {
            return false;
        }
        // FN-17d: the instance can supply an input even when the
        // callback itself must then supply the result (GEN-2).
        if matches!(slot.ty, Type::Function(_)) && mentions(pattern, &placing.callback_types) {
            return true;
        }
        let program = self.env.program;
        // FN-8, GEN-10: a tuple can be pending as a whole or have
        // unfinished members. Values are collected after this pass.
        // They can supply a pack to a sibling parameter, but cannot
        // give another entry in the same value pack its type (GEN-8).
        let in_packs = placing.generic_body
            && placing
                .places
                .generics
                .iter()
                .any(|generic| matches!(generic.kind, GenericKind::Pack { .. }));
        let late = &placing.learned.late;
        !late.is_empty()
            && {
                let mut missing = placing
                    .unfound
                    .iter()
                    .filter(|at| mentions(pattern, &[**at]))
                    .peekable();
                let needs_place = in_packs && contains_contextual_leaf(program, node)
                    || match placing.takes {
                        Takes::Parameters => {
                            needs_argument_place(node)
                                || placing.generic_body
                                    && reads_by_place(program, node)
                                    && placing.instance_supplies(position, pattern)
                                || matches!(slot.ty, Type::Function(_))
                                    && node.ungrouped().lambda()
                        }
                        Takes::Fields => {
                            field_needs_argument_place(node)
                                || placing.generic_body
                                    && brackets_select(pattern, node)
                                    && placing.instance_supplies(position, pattern)
                        }
                    };
                // FN-17d, EXPR-9: the place of an ordinary argument can
                // come from a callback result as well as a direct input.
                needs_place && missing.peek().is_some()
                    && missing.all(|at| late.contains(at) || placing.callback_types.contains(at))
            }
            // TYPE-7, TYPE-14, GEN-10b: a leaf can take its place
            // from a pack or a witness in it. An empty collection
            // still needs its EXPR-9 report if no input can help.
            // Only a generic graph has an instance to replay it (GEN-7).
            || in_packs && {
                let leaf = node.ungrouped();
                takes_its_type(&leaf)
                    || (contains_contextual_leaf(program, &leaf)
                        || matches!(slot.ty, Type::Function(_)) && leaf.lambda())
                        && placing.supplies_context(program, pattern, slot.type_pack)
            }
    }

    /// Whether the argument at `position` waits for a pack that the call
    /// leaves pending, in a generic graph.
    fn depends_on_pack(
        &self,
        placing: &Placing,
        position: usize,
        pattern: &Type,
        traced: bool,
    ) -> bool {
        let assigned = &placing.assigned[position];
        placing.generic_body
            && placing
                .learned
                .pending
                .iter()
                .any(|at| mentions(pattern, &[*at]))
            // GEN-2b, item 4: a field of a pack still to settle is read
            // again with it, or reports what it lacks where nothing
            // decides the pack.
            && (placing.takes == Takes::Fields
                && contains_contextual_leaf(self.env.program, &assigned.value)
                // EXPR-5, EXPR-9: so is any argument of such a pack that has no
                // whole type yet, whose place left its parts unjudged.
                || assigned.forwarded.is_none()
                    && !traced
                    && !matches!(pattern, Type::Function(_)))
    }

    /// Reads an argument in `place`, or fits the reading of it that was
    /// kept, `value`, to it. An `unfitted` one stays as it was read.
    fn read_in_place(
        &mut self,
        placing: &Placing,
        place: &ArgumentPlace,
        (value, unfitted): (Option<Expr>, bool),
        contextual: &mut Vec<hir::ContextualArgument>,
    ) -> hir::Argument {
        let ArgumentPlace {
            defer_callback,
            position,
            index,
            ref slot,
            traced,
            pack_typed,
            placeless,
            provisional,
        } = *place;
        let (places, takes) = (placing.places, placing.takes);
        let Assigned {
            value: node,
            forwarded,
            ..
        } = &placing.assigned[position];
        let given = |value| hir::Argument {
            parameter: Some(index),
            pack: None,
            value,
        };
        match value {
            Some(value) if forwarded.is_some() => {
                given(self.fit_argument(value, slot, traced, takes))
            }
            None if places.defer_endpoint_child && matches!(slot.ty, Type::Endpoint(_)) => {
                let value = self.read_at_place(places, node, &slot.ty);
                given(self.fit_argument(value, slot, traced, takes))
            }
            // GEN-7a D1, FN-17d: only a generic function or operator
            // needs the template to select its target. Check other
            // arguments now, including one that is no function.
            None if defer_callback && self.awaits_callback_template(node, &slot.ty) => {
                given(Expr::unsettled(ExprKind::Unread, Type::Unknown, node.at()))
            }
            None if placeless => {
                let value = self.read_source(node, None);
                // TST-16: a const function takes the publications
                // of a trace even when the slot supplies no type.
                given(if slot.listed {
                    publications(value)
                } else {
                    value
                })
            }
            Some(value)
                if unfitted
                    || matches!(slot.ty, Type::Function(_))
                        && matches!(
                            value.kind,
                            hir::ExprKind::StaticCallable(_) | hir::ExprKind::Unread
                        ) =>
            {
                given(value)
            }
            // TST-5: read before its place was known to be a `signal`, and
            // so no trace written out, which is read there again.
            Some(value) if traced && takes_ticks(&slot.ty) => {
                if !matches!(value.ty, Type::Unknown) {
                    self.bound_ticks(node.at(), slot.name);
                }
                given(Expr {
                    kind: hir::ExprKind::Unread,
                    ty: Type::Unknown,
                    ..value
                })
            }
            value @ Some(_) if mentions(places.patterns[index], &placing.learned.reopened) => {
                let place = (position, index);
                self.reopened_field(place, (node, value), (slot, takes), contextual)
            }
            Some(value) => given(self.fit_prepared_argument(value, slot, traced, takes)),
            None if traced && !pack_typed && slot.type_pack.is_some() => {
                self.infer_trace_pack_argument(index, node, slot)
            }
            None if mentions(places.patterns[index], &placing.learned.reopened) => {
                self.reopened_field((position, index), (node, None), (slot, takes), contextual)
            }
            None if provisional => given(self.read_in_part(node, slot, takes)),
            None => self.argument(Some(index), node, Some((slot, traced)), takes),
        }
    }

    /// Neither the reference nor its receiving template supplies every generic.
    pub(super) fn unresolved_reference(&mut self, node: &SourceUse, name: &TokenSite) {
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

    /// FN-17a: both the declaration check and the final reading
    /// select the same operator or function before binding a prefix.
    pub(super) fn named_callback(&self, node: &SourceUse, value: bool) -> Option<(usize, usize)> {
        let (module, declarations) = self.named_declarations(node)?;
        let kind = |index: usize| self.env.program.modules[module].declarations[index].kind;
        let find = |role| {
            declarations
                .iter()
                .copied()
                .find(|&index| kind(index).role() == Some(role))
        };
        let index = declarations
            .iter()
            .copied()
            .find(|&index| kind(index) == DeclarationKind::Operator)
            .or_else(|| {
                if value {
                    find(Role::Value).or_else(|| find(Role::Temporal))
                } else {
                    find(Role::Temporal).or_else(|| find(Role::Value))
                }
            })?;
        Some((module, index))
    }

    /// GEN-10c: check both the written pack and the widths captured
    /// from tuples, even when no value pack consumes them. A written
    /// binding wins for the final comparison of the two signatures (GEN-8).
    pub(super) fn reference_packs(
        &mut self,
        at: Location,
        generics: &[GenericParameter],
        found: &mut [Option<Argument>],
        written: Option<&hir::TypePackArgument>,
    ) -> Option<Vec<hir::TypePackArgument>> {
        let captured = tuple_pack_bindings(generics, found, &self.env.signature.generics);
        let mut packs: Vec<hir::TypePackArgument> = Vec::new();
        for pack in written.cloned().into_iter().chain(captured) {
            if !self.check_tuple_pack(at, &generics[pack.parameter], &pack) {
                return None;
            }
            if !packs.iter().any(|p| p.parameter == pack.parameter) {
                packs.push(pack);
            }
        }
        Some(packs)
    }

    /// GEN-2d, FN-17d: apply defaults together after inference. A
    /// list size may still come from a late argument. A member lookup
    /// consumes its key without supplying a binding for it.
    pub(super) fn callback_defaults(
        &mut self,
        at: Location,
        declared: &Declaration,
        generics: &[GenericParameter],
        equations: &[(&Type, &Type)],
        packs: &[hir::TypePackArgument],
        found: &mut [Option<Argument>],
    ) -> Option<(HashSet<Location>, Vec<usize>)> {
        let mut late = HashSet::new();
        let mut defaults = vec![None; generics.len()];
        for (index, generic) in generics.iter().enumerate() {
            if found[index].is_some() {
                continue;
            }
            let at = generic.at;
            if equations.iter().any(|(pattern, actual)| {
                !whole(actual)
                    && pattern.any_part_within(
                        &|part| matches!(part, Type::Parameter {at: named, ..} if *named == at),
                        &|constant| constant.value.names_one_of(&[at]),
                        &|part| !matches!(part, Type::PackMember { .. }),
                    )
            }) {
                late.insert(at);
            } else {
                defaults[index] = self.default_constant(declared, generic);
            }
        }
        // Resolve dependencies in either declaration order, then check
        // the defaults actually taken at their resolved types (GEN-8c).
        let defaulted = self
            .settle_omitted(declared, generics, packs, (&defaults, &late), found)
            .defaults();
        if !defaulted.is_empty() {
            let reported = self.results.diagnostics.len();
            self.generic_defaults(at, declared, generics, &defaulted, found);
            if self.results.diagnostics.len() != reported {
                return None;
            }
        }
        // A default that reads a late argument also waits for it. A
        // cycle with no such source supplies no value (GEN-2d.3).
        loop {
            let before = late.len();
            for (generic, default) in generics.iter().zip(&defaults) {
                if let Some(default) = default
                    && late.iter().any(|at| default.value.names_one_of(&[*at]))
                {
                    late.insert(generic.at);
                }
            }
            if late.len() == before {
                return Some((late, defaulted));
            }
        }
    }

    /// FN-8, GEN-10d: a captured tuple fixes both the number and
    /// the individual types of its pack's arguments. Expand only
    /// the template used for comparison, keeping the declaration
    /// intact for reflection and replay.
    fn callback_inputs(
        &mut self,
        at: Location,
        actual: &mut FunctionType,
        generics: &[GenericParameter],
        packs: &[hir::TypePackArgument],
    ) -> bool {
        // Take the original inputs so each can contribute zero or
        // more positions to the same function type.
        for mut input in std::mem::take(&mut actual.parameters) {
            if let FunctionParameter::Declared(parameter) = &mut input
                && parameter.pack.is_some()
            {
                parameter.pack_bounds = pack_bounds(parameter, generics, None);
                if let Some(index) = parameter.type_pack(generics)
                    && let Some(pack) = packs
                        .iter()
                        .find(|pack| pack.parameter == index && pack.forwarded_from.is_none())
                {
                    let count = pack.types.len() as u64;
                    let (min, max) = parameter.pack_bounds;
                    if count < min || max.is_some_and(|max| count > max) {
                        self.check_pack_count_at(at, &parameter.name, parameter.pack_bounds, count);
                        return false;
                    }
                    let declared = generics[index].at;
                    actual.parameters.extend(pack.types.iter().map(|ty| {
                        FunctionParameter::Fixed {
                            name: None,
                            ty: crate::declared::expand_pattern(&parameter.ty, declared, ty),
                        }
                    }));
                    continue;
                }
            }
            actual.parameters.push(input);
        }
        true
    }

    /// FN-17b, FN-17d.5: the template can supply missing generic
    /// arguments, including those after a written operator prefix.
    /// Check the fixed parts of its signature now (GEN-7a D1).
    fn awaits_callback_template(&mut self, node: &SourceUse, place: &Type) -> bool {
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
        if let Some(parameter) = super::fit::missing_callback_configuration(signature, None) {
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
        let equations = reference_equations(signature, template);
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
            node.at(),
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
        let unsupplied = generics.iter().enumerate().any(|(index, generic)| {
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
        if conflict || !super::fit::possible_template(template, &actual) {
            self.template_mismatch(node.at(), template, &actual);
        } else if unsupplied {
            self.unresolved_reference(&node, &name);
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
    fn reported_within(&self, node: &SourceUse) -> bool {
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
        let Some(Argument::Type(decided)) = &*found else {
            return false;
        };
        if self.widens(decided, actual) {
            *found = Some(Argument::Type(actual.clone()));
            return false;
        }
        replayed && self.may_widen(decided)
    }

    /// GEN-2, EXPR-5: reads the call `node` where `slot` is known in part. The
    /// part that has yet to settle can be what its own argument needs, so one
    /// that does not fit is read alone, and judged in the settled place.
    fn read_in_part(&mut self, node: &SourceUse, slot: &Slot, takes: Takes) -> Expr {
        let reported = self.results.diagnostics.len();
        let mark = self.mark();
        let value = self.argument(None, node, Some((slot, false)), takes).value;
        if self.results.diagnostics.len() == reported || !self.may_reread() {
            return value;
        }
        self.take_back(mark, false);
        self.read_source(node, Some(&Type::Unknown))
    }

    /// GEN-1c, GEN-7: reads the field or argument `node`, whose `slot` names a
    /// struct that a later one can still widen. It is read as that struct,
    /// which a keyed literal takes its fields from (TYPE-5). One that is
    /// another struct is read alone, for the wider one may take both. The
    /// graph instance reads it again in the place it then has. A block with statements is not read
    /// again, for they would run twice (CTRL-10): the instance fits the value
    /// it has to that place. `kept` is the reading of it already made.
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
            if self.results.diagnostics.len() != reported || !self.may_widen(&argument.value.ty) {
                self.take_back(mark, false);
                argument = self.argument(Some(index), node, Some((slot, false)), takes);
            }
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
                offers: Some(argument.value.ty.clone()),
                last: false,
            });
        }
        argument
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

    /// GEN-10: every length the enclosing tuple admits must fit the
    /// callee's pack, rather than counting one symbolic marker as one type.
    pub(super) fn check_tuple_pack(
        &mut self,
        at: Location,
        generic: &GenericParameter,
        pack: &hir::TypePackArgument,
    ) -> bool {
        if tuple_pack_fits(
            pack,
            generic,
            &self.env.signature.generics,
            self.env.program,
        ) {
            return true;
        }
        let GenericKind::Pack { minimum, maximum } = generic.kind else {
            return true;
        };
        let (lower, upper) =
            tuple_pack_cardinality(pack, &self.env.signature.generics, self.env.program);
        if upper == Some(lower) {
            self.check_pack_count_at(at, &generic.name, (minimum, maximum), lower);
        } else {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::PACK_CARDINALITY,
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
        let sequence = node.ungrouped().sequence();
        let first = first_place((pattern, sequence), &own, generics, &found);
        let selected = matches!(*first, Type::Dict { .. }).then_some(&*first);
        let mut value = self.read_source(node, selected.or(expected));
        if typed_by_place(node) {
            let read = std::mem::replace(&mut value.ty, Type::Unknown);
            value.ty = collected(pattern, &value, read);
        }
        value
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
        })
    }
}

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

/// GEN-3, GEN-10b: follow only positive bindings from a pack with
/// evidence. Each equality can supply a single missing parameter.
/// The actual witness is still chosen by `quantifiers::bind`.
fn pack_bindings(
    program: &Program,
    declaration: &Declaration,
    unfound: &[Location],
    evidence: &[Location],
) -> Vec<Location> {
    if evidence.is_empty() {
        return Vec::new();
    }
    let Some(condition) = declaration.written_condition(program) else {
        return evidence.to_vec();
    };
    let mut conjuncts = Vec::new();
    super::quantifiers::positive(&condition, &mut conjuncts);
    let mut reachable = evidence.to_vec();
    loop {
        let before = reachable.len();
        for term in &conjuncts {
            let any = term.quantifier() == Some(CollectionMode::Any);
            let relation = if any {
                let Some((callee, pack)) = term
                    .iteration_domain()
                    .and_then(super::requirements::pack_view)
                else {
                    continue;
                };
                if program.binding_of(callee.owner, callee.used).is_some()
                    || !matches!(program.binding_of(pack.owner, pack.used),
                    Some(Binding::Local { at, .. }) if evidence.contains(at))
                {
                    continue;
                }
                let Some(body) = term.iteration_body() else {
                    continue;
                };
                body.condition_term()
            } else {
                term.condition_term()
            };
            let Some((left, right)) = relation.predicate_pair() else {
                continue;
            };
            // GEN-3c.3: bare value operands have no written type. A
            // value equality can connect two existential patterns.
            let reads_operand = |operand: &SourceUse, locations: &[Location]| {
                if let Some(written) = program.written_of(operand.owner, operand.used) {
                    mentions(&written.ty, locations)
                } else {
                    !any && matches!(operand.term(), Term::Ref(_))
                        && operand
                            .generic_reads(program)
                            .any(|at| locations.contains(&at))
                }
            };
            let alternatives = match relation.predicate() {
                Some(Predicate::Equal) => vec![right],
                // GEN-10b: only the alternatives can bind. The subject
                // has to be known before membership can be tested.
                Some(Predicate::Membership)
                    if any
                        && right.constraint_set()
                        && !unfound
                            .iter()
                            .any(|at| !reachable.contains(at) && reads_operand(&left, &[*at])) =>
                {
                    right.parts().collect()
                }
                _ => continue,
            };
            for right in alternatives {
                let reads = |locations: &[Location]| {
                    reads_operand(&left, locations) || reads_operand(&right, locations)
                };
                if !any && !reads(&reachable) {
                    continue;
                }
                let mut missing = unfound
                    .iter()
                    .copied()
                    .filter(|at| !reachable.contains(at) && reads(&[*at]));
                if let Some(at) = missing.next()
                    && missing.next().is_none()
                {
                    reachable.push(at);
                }
            }
        }
        if reachable.len() == before {
            return reachable;
        }
    }
}

/// GEN-2, EXPR-5, EXPR-9: whether the type `node` has turns on its place,
/// though it has one alone: the entries of an aggregate take theirs from it,
/// and a generic value function or struct its arguments through the result.
fn reads_by_place(program: &Program, node: &SourceUse) -> bool {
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
    node.callee().is_some_and(|callee| {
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
    })
}

/// EXPR-9: whether `node` writes brackets where `pattern`, its place, can say
/// that they are a set or a dictionary.
fn brackets_select(pattern: &Type, node: &SourceUse) -> bool {
    pattern.any_part(
        &|part| matches!(part, Type::Set(_) | Type::Dict { .. }),
        &|_| false,
    ) && super::braces::contains_sequence(node.view())
}

/// Whether an argument has no complete type without its expected place.
fn needs_argument_place(node: &SourceUse) -> bool {
    let node = node.ungrouped();
    takes_its_type(&node) || node.empty_collection()
}

/// CTRL-10: a constructor supplies a block's tail with its field type.
/// Only the contextual leaves that field settlement can replay wait.
fn field_needs_argument_place(node: &SourceUse) -> bool {
    let mut tail = node.ungrouped();
    if !tail.block() {
        return needs_argument_place(&tail);
    }
    while let Some(value) = tail.tail() {
        tail = ungrouped(value);
    }
    written_null(&tail) || tail.implied() || tail.empty_collection()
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

/// FN-17b/d: compare the known parts of every occurrence of the
/// same parameter, without committing a partial type as its binding.
fn infer_callback_parts(
    equations: &[(&Type, &Type)],
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
) -> bool {
    // Resolve the widths first so that even a tuple split by a later
    // equation contributes every capture on the comparison pass.
    infer_equations(equations, generics, found);
    let mut parts: Vec<(Location, Type)> = Vec::new();
    let mut conflict = false;
    let mut compare = |at, ty: &Type| {
        conflict |= parts.iter().any(|(other, known)| {
            *other == at && crate::declared::same_type(known, ty) == Some(false)
        });
        parts.push((at, ty.clone()));
    };
    for (pattern, expected) in equations {
        super::unification::infer_with_parts(pattern, expected, generics, found, &mut compare);
    }
    // GEN-10d: a later tuple may fill a hole in the first capture.
    // Its type then constrains member lookups and value pack inputs.
    for (at, part) in parts {
        if let Type::Tuple(types) = part
            && let Some(index) = generics
                .iter()
                .position(|g| g.at == at && matches!(g.kind, GenericKind::Pack { .. }))
            && let Some(Argument::Type(Type::Tuple(slots))) = &mut found[index]
        {
            for (slot, ty) in slots.iter_mut().zip(types) {
                if !whole(slot) && whole(&ty) {
                    *slot = ty;
                }
            }
        }
    }
    !conflict
}

/// Learn from every equation in order, then again from those that still
/// name an unknown until none adds a binding (GEN-2, GEN-3).
pub(super) fn infer_equations(
    equations: &[(&Type, &Type)],
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
) {
    for (pattern, actual) in equations {
        infer(pattern, actual, generics, found);
    }
    settle_tuple_inputs(equations, generics, found);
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

/// A value pack observes its own bounds, those of its type pack, and
/// the length of any type sequence the call writes (GEN-10, #336).
pub(super) fn pack_bounds(
    parameter: &Parameter,
    generics: &[GenericParameter],
    written: Option<&hir::TypePackArgument>,
) -> (u64, Option<u64>) {
    let (mut minimum, mut maximum) = parameter.pack_bounds;
    if let Some(index) = type_pack(parameter, generics) {
        if let GenericKind::Pack {
            minimum: lower,
            maximum: upper,
        } = generics[index].kind
        {
            minimum = minimum.max(lower);
            maximum = maximum.into_iter().chain(upper).min();
        }
        if let Some(written) = written.filter(|pack| pack.parameter == index) {
            let count = written.types.len() as u64;
            minimum = minimum.max(count);
            maximum = Some(maximum.map_or(count, |maximum| maximum.min(count)));
        }
    }
    (minimum, maximum)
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
    /// True when an argument other than `null` and `.member`, which
    /// have no type of their own, has no whole type.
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
}

/// What the arguments read so far say of a call's generic parameters.
struct Learned<'s> {
    /// What is known of each generic parameter.
    found: Vec<Option<Argument>>,
    /// The generic parameters an argument decided: what the call
    /// writes, or its place expects, is not widened (GEN-2).
    by_argument: Vec<bool>,
    /// The generic parameters the call writes, or its place gives whole,
    /// before any argument (GEN-2b.1).
    placed: Vec<bool>,
    /// The parameters that an unsettled argument is the first to supply,
    /// in the instance (GEN-2, GEN-12).
    late: HashSet<Location>,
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
    /// Starts from `found`, before any argument is read.
    fn new(found: Vec<Option<Argument>>) -> Self {
        Learned {
            by_argument: vec![false; found.len()],
            placed: found
                .iter()
                .map(|value| matches!(value, Some(Argument::Type(ty)) if whole(ty)))
                .collect(),
            found,
            late: HashSet::new(),
            reopened: Vec::new(),
            pending: HashSet::new(),
            evidence: Vec::new(),
            evidence_slots: Vec::new(),
            signal_fields: Vec::new(),
        }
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
    assigned: &[Assigned],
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
        // Constructor replay completes type arguments and fits
        // typed fields. Context-only fields and dependent generic
        // defaults still need their original source reading.
        contexts.extend(assigned.iter().filter_map(|field| {
            let slot = field.slot?;
            field_needs_argument_place(&field.value).then_some(patterns[slot])
        }));
        contexts.extend(generics.iter().zip(&places.defaults).filter_map(
            |(generic, default)| match (&generic.kind, default) {
                (GenericKind::Value(ty), Some(_)) => Some(ty),
                _ => None,
            },
        ));
    }
    contexts
}

/// What an argument is read as before its place, `pattern`, is known.
/// Nothing is expected of the value,
/// but that the place is an endpoint: the argument of
/// `valid<T>(input: endpoint<T>)` is an endpoint of whatever
/// the input holds, and says what `T` is (TIME-9).
/// In an eval the place is a trace (TST-5): a sequence there
/// is one written out, and its cells say what it is of.
///
/// EXPR-9: brackets, where `sequence` is true, are a dictionary in the
/// place of a `dict<K, V>`, "whether or not its element types are bound",
/// and "the entries say what `T`, `K` and `V` are, as a list's do (GEN-2)".
fn first_place<'r>(
    (pattern, sequence): (&'r Type, bool),
    unfound: &[Location],
    generics: &[GenericParameter],
    found: &[Option<Argument>],
) -> Cow<'r, Type> {
    let known_so_far = |ty: &Type| {
        let unknown = Argument::Type(Type::Unknown);
        let map: Vec<(Location, &Argument)> = generics
            .iter()
            .zip(found)
            .map(|(generic, argument)| (generic.at, argument.as_ref().unwrap_or(&unknown)))
            .collect();
        substitute_within(ty, &map)
    };
    match pattern {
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
            cell: Box::new(Type::Unknown),
            style: None,
        }),
        _ if sequence
            && mentions(pattern, unfound)
            && let Some(Type::Dict { key, value }) = not_null(Some(pattern)) =>
        {
            // Nothing is expected of a side that is not known whole, and
            // [`collected`] then says which collection its entries are.
            let side = |declared: &Type| {
                Some(known_so_far(declared))
                    .filter(whole)
                    .unwrap_or(Type::Unknown)
            };
            Cow::Owned(Type::Dict {
                key: Box::new(side(key)),
                value: Box::new(side(value)),
            })
        }
        _ => Cow::Owned(Type::Unknown),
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

/// The parameter that an argument or field at `pattern` can widen, where
/// an argument decided it as a struct. A field's is `T` and nothing more
/// (GEN-1c); an argument's may have something written around it (GEN-2b).
fn widenable(
    pattern: &Type,
    generics: &[GenericParameter],
    takes: Takes,
    by_argument: &[bool],
    found: &[Option<Argument>],
) -> Option<usize> {
    if takes == Takes::Parameters {
        return widenable_parameter(pattern, generics)
            .filter(|&generic| by_argument[generic] && may_widen(&found[generic]));
    }
    bare_parameter(pattern, generics).filter(|&generic| {
        by_argument[generic] && matches!(&found[generic], Some(Argument::Type(Type::Named { .. })))
    })
}

/// GEN-2b, condition 6: the generic parameter an argument at `pattern`
/// can widen. The condition holds whatever is written around the
/// parameter: a `T?`, an `atomic<T>` or a `delta<atomic<T>>` place widens
/// as a bare `T` does.
pub(super) fn widenable_parameter(ty: &Type, generics: &[GenericParameter]) -> Option<usize> {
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
pub(super) fn widening_input<'t>(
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

/// GEN-2b, condition 3: true where an argument decided the parameter at
/// `pattern` as a list of no fixed size and `actual` gives it one of a
/// fixed size. "A parameter an argument decided as a list takes no list of
/// another size", though a declared `list<V>` takes a list of any
/// (TYPE-10). The other way round is no fit already.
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
                if fixed_list_for_unsized(decided, actual))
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
pub(super) fn may_widen(found: &Option<Argument>) -> bool {
    match found {
        Some(Argument::Type(Type::Atomic(held))) => matches!(**held, Type::Named { .. }),
        Some(Argument::Type(ty)) => matches!(ty, Type::Named { .. }),
        _ => false,
    }
}

/// GEN-3 and GEN-10: retain tuple-pack equations in these input
/// containers, including a named type's generic arguments, such as the
/// `tuple<...Us, ...Vs>` of `Boxed<tuple<...Us, ...Vs>>`. This discovers
/// evidence; infer still performs every binding.
pub(super) fn has_tuple_equation(ty: &Type, generics: &[GenericParameter]) -> bool {
    match ty {
        // GEN-31 (proposed): a struct's arguments that expand a pack are
        // an equation as a tuple's elements are.
        Type::Named { arguments, .. } => arguments.iter().any(|argument| {
            matches!(argument, Argument::Type(ty)
                if expanded_pack(ty, generics).is_some() || has_tuple_equation(ty, generics))
        }),
        Type::Tuple(elements) => elements.iter().any(|element| {
            expanded_pack(element, generics).is_some() || has_tuple_equation(element, generics)
        }),
        Type::List { element, .. } | Type::Nullable(element) | Type::Set(element) => {
            has_tuple_equation(element, generics)
        }
        Type::Dict { key, value } | Type::Result { value, error: key } => {
            has_tuple_equation(key, generics) || has_tuple_equation(value, generics)
        }
        _ => false,
    }
}

/// GEN-3, GEN-10: revisit tuple equations until no new generic is bound.
/// Once the widths are known the split can still decide a scalar.
/// Each pass adds a binding or terminates; it never guesses a partition.
pub(super) fn settle_tuple_inputs(
    inputs: &[(&Type, &Type)],
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
) {
    revisit_tuple_inputs(inputs, generics, found, infer);
}

/// GEN-2b, GEN-10: replay can require complete bindings where
/// the initial reading also records provisional pack widths.
pub(super) fn revisit_tuple_inputs(
    inputs: &[(&Type, &Type)],
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
    learn: impl Fn(&Type, &Type, &[GenericParameter], &mut [Option<Argument>]),
) {
    loop {
        let before = found.iter().filter(|argument| argument.is_some()).count();
        for (pattern, actual) in inputs {
            if generics
                .iter()
                .zip(found.iter())
                .any(|(generic, value)| value.is_none() && mentions(pattern, &[generic.at]))
            {
                learn(pattern, actual, generics, found);
            }
        }
        if before == found.iter().filter(|argument| argument.is_some()).count() {
            break;
        }
    }
}

/// GEN-7 and GEN-10: a tuple capture satisfies the callee's cardinality
/// for all lengths admitted by the declaration that forwards it.
pub(super) fn tuple_pack_fits(
    pack: &hir::TypePackArgument,
    generic: &GenericParameter,
    enclosing: &[GenericParameter],
    program: &Program,
) -> bool {
    let GenericKind::Pack { minimum, maximum } = generic.kind else {
        return true;
    };
    let (lower, upper) = tuple_pack_cardinality(pack, enclosing, program);
    lower >= minimum && maximum.is_none_or(|maximum| upper.is_some_and(|upper| upper <= maximum))
}

/// Move tuple-captured sequences into the same pack table used by value
/// packs and reflection. Generic argument slots retain the existing unknown
/// marker: a pack is never substituted as a single tuple-valued type.
pub(super) fn tuple_pack_bindings(
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
    enclosing: &[GenericParameter],
) -> Vec<hir::TypePackArgument> {
    let mut packs = Vec::new();
    for (index, generic) in generics.iter().enumerate() {
        if matches!(generic.kind, GenericKind::Pack { .. })
            && let Some(Argument::Type(Type::Tuple(types))) = &mut found[index]
        {
            let mut sources = Vec::new();
            for ty in types.iter() {
                if let Type::Parameter { at, .. } | Type::Expansion { pack: at, .. } = ty
                    && enclosing.iter().any(|generic| {
                        generic.at == *at && matches!(generic.kind, GenericKind::Pack { .. })
                    })
                    && !sources.contains(at)
                {
                    sources.push(*at);
                }
            }
            let types = std::mem::take(types);
            let mut captured = hir::TypePackArgument::positional(index, types);
            captured.forwarded_from = sources.first().copied();
            captured.tuple_sources = sources;
            packs.push(captured);
            found[index] = Some(Argument::Type(Type::Unknown));
        }
    }
    packs
}

/// The number of entries written out, as a list's size (TYPE-10).
fn entry_count(length: usize) -> Option<Constant> {
    let count = i64::try_from(length).ok()?;
    Some(Constant {
        text: count.to_string(),
        value: ConstantValue::Int(count),
    })
}

/// GEN-16h, TYPE-10: [`counted`] for a requirement option, whose
/// written entries are available from the source before HIR exists.
pub(super) fn counted_option(pattern: &Type, node: Written<'_>, actual: &mut Type) {
    use crate::body::terms::Aggregate;
    let node = node.ungrouped();
    match (
        node.aggregate(),
        super::fit::not_null(Some(pattern)),
        actual,
    ) {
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
/// count to give, and stays as it is.
pub(super) fn counted(pattern: &Type, value: &Expr, actual: Type) -> Type {
    match (pattern, &value.kind, actual) {
        (Type::Nullable(pattern), _, actual) => counted(pattern, value, actual),
        (
            Type::List {
                element: pattern,
                size,
            },
            hir::ExprKind::Sequence(entries),
            Type::List {
                element,
                size: None,
            },
        ) => {
            // The entries are of one type, which the first that is itself
            // written out gives its sizes. The others are held to it when
            // they are read again at the place's type.
            let element = match entries.iter().find(|entry| {
                matches!(
                    entry.kind,
                    hir::ExprKind::Sequence(_) | hir::ExprKind::Tuple(_)
                )
            }) {
                Some(entry) => counted(pattern, entry, *element),
                None => *element,
            };
            Type::list(
                element,
                size.as_ref().and_then(|_| entry_count(entries.len())),
            )
        }
        // Entries that give no one type of their own, `[]` or two structs
        // of one abstract, are counted all the same.
        (Type::List { size: Some(_), .. }, hir::ExprKind::Sequence(entries), Type::Unknown) => {
            Type::list(Type::Unknown, entry_count(entries.len()))
        }
        // CTRL-10: a block is its value, and an `if` its branches, each
        // held to the place when it is read again.
        (
            _,
            hir::ExprKind::Block {
                value: Some(value), ..
            },
            actual,
        )
        | (_, hir::ExprKind::If { then: value, .. }, actual) => counted(pattern, value, actual),
        (Type::Tuple(patterns), hir::ExprKind::Tuple(entries), Type::Tuple(actuals))
            if patterns.len() == actuals.len() && entries.len() == actuals.len() =>
        {
            Type::Tuple(
                patterns
                    .iter()
                    .zip(entries)
                    .zip(actuals)
                    .map(|((pattern, entry), actual)| counted(pattern, entry, actual))
                    .collect(),
            )
        }
        (_, _, actual) => actual,
    }
}

/// `actual`, the type `value` was read with where nothing was expected of
/// it, as the collection that `pattern` makes of what is written out, at any
/// depth: `[1, 2]` for a `set<T>` is a `set<i64>`, and `["a": 1]` for a
/// `dict<K, V>` a `dict<str, i64>`. EXPR-9: the type of a parameter or a
/// field selects the collection "whether or not its element types are bound
/// ... The entries say what `T`, `K` and `V` are, as a list's do (GEN-2)".
/// What this says is held to the place when the value is read again there.
fn collected(pattern: &Type, value: &Expr, actual: Type) -> Type {
    // The entries are of one type, as an `if`'s branches are, and the first
    // that is written out as another collection says which each of them is.
    fn each<'e>(pattern: &Type, mut entries: impl Iterator<Item = &'e Expr>, ty: Type) -> Type {
        let selects = |part: &Type| matches!(part, Type::Set(_) | Type::Dict { .. });
        if !pattern.any_part(&selects, &|_| false) {
            return ty;
        }
        entries
            .find_map(|entry| {
                let entry = collected(pattern, entry, ty.clone());
                (entry != ty).then_some(entry)
            })
            .unwrap_or(ty)
    }
    let dictionary = |key: Type, value: Type| Type::Dict {
        key: Box::new(key),
        value: Box::new(value),
    };
    match (pattern, &value.kind, actual) {
        // TYPE-14: a `null` among the entries or the branches makes their
        // type nullable, and says nothing of the collection.
        (pattern, _, Type::Nullable(actual)) => nullable(collected(pattern, value, *actual)),
        (Type::Nullable(pattern), _, actual) => collected(pattern, value, actual),
        (
            Type::Set(pattern),
            hir::ExprKind::Sequence(entries),
            Type::List { element, .. } | Type::Set(element),
        ) => Type::Set(Box::new(each(pattern, entries.iter(), *element))),
        (
            Type::List {
                element: pattern, ..
            },
            hir::ExprKind::Sequence(entries),
            Type::List { element, size },
        ) => Type::list(each(pattern, entries.iter(), *element), size),
        // Pairs are read as a list's abbreviated tuples.
        (
            Type::Dict { key, value },
            hir::ExprKind::Sequence(entries),
            Type::List { element, size },
        ) => match *element {
            Type::Tuple(sides) if sides.len() == 2 => {
                let pair = |side: usize| {
                    entries.iter().filter_map(move |entry| match &entry.kind {
                        hir::ExprKind::Tuple(sides) => sides.get(side),
                        _ => None,
                    })
                };
                let [first, second] =
                    <[Type; 2]>::try_from(sides).unwrap_or([Type::Unknown, Type::Unknown]);
                dictionary(each(key, pair(0), first), each(value, pair(1), second))
            }
            element => Type::list(element, size),
        },
        (
            Type::Dict { key, value },
            hir::ExprKind::Pairs(entries),
            Type::Dict {
                key: first,
                value: second,
            },
        ) => dictionary(
            each(key, entries.iter().map(|(key, _)| key), *first),
            each(value, entries.iter().map(|(_, value)| value), *second),
        ),
        // CTRL-10: a block is its value, and an `if` its branches.
        (
            _,
            hir::ExprKind::Block {
                value: Some(value), ..
            },
            actual,
        ) => collected(pattern, value, actual),
        (
            _,
            hir::ExprKind::If {
                then, otherwise, ..
            },
            actual,
        ) => each(
            pattern,
            std::iter::once(&**then).chain(otherwise.as_deref()),
            actual,
        ),
        (Type::Tuple(patterns), hir::ExprKind::Tuple(entries), Type::Tuple(actuals))
            if patterns.len() == actuals.len() && entries.len() == actuals.len() =>
        {
            Type::Tuple(
                patterns
                    .iter()
                    .zip(entries)
                    .zip(actuals)
                    .map(|((pattern, entry), actual)| collected(pattern, entry, actual))
                    .collect(),
            )
        }
        (_, _, actual) => actual,
    }
}

/// What a requested output decides about the result's type (GEN-2).
/// A nullable place alone leaves a bare type parameter open. An
/// explicit type argument decides it whole. A requested payload of a
/// fallible result can also be read from a nullable success (ERR-12,
/// ERR-15). In that case a bare success parameter can be decided by
/// the inputs first, such as a dictionary's value type in `get`.
/// The returned pair preserves that argument context during inference.
pub(super) fn infer_from_place<'r, 'p>(
    result: &'r Type,
    requested: &'p Type,
    written: bool,
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
) -> Option<(&'r Type, &'p Type)> {
    let (result, fallible) = if let Type::Result { value, error } = result
        && !matches!(not_null(Some(requested)), Some(Type::Result { .. }))
    {
        (value.as_ref(), **error == Type::Error)
    } else {
        (result, false)
    };
    if !written && matches!(result, Type::Parameter { .. }) {
        if fallible {
            return Some((result, requested));
        }
        if matches!(requested, Type::Nullable(_)) {
            return None;
        }
    }
    let place = if written || matches!(result, Type::Nullable(_)) {
        requested
    } else {
        not_null(Some(requested)).unwrap_or(requested)
    };
    infer(result, place, generics, found);
    None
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
/// call rejects when it leaves a generic parameter unresolved".
pub(super) fn defaulted_argument(
    program: &crate::Program,
    mut constant: Constant,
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
    constant.value = program.specialize_constant(&constant.value, &map);
    Some(Argument::Constant(constant))
}

/// GEN-2d, GEN-8c: whether `default`, of a declaration whose generic
/// parameters are declared at `own`, fails when it is evaluated with what
/// a call has `found` for them: `100 // parts` with `parts` 0 has no value
/// (NUM-2, NUM-12). One that fails whatever the call gives, `10 // 0`, is
/// reported where it is declared (`signatures`).
pub(super) fn default_fails(
    default: &Constant,
    own: &[Location],
    found: &[Option<Argument>],
) -> bool {
    crate::constant::fails_when_given(&default.value, &|at| {
        let index = own.iter().position(|own| *own == at)?;
        match found.get(index)?.as_ref()? {
            Argument::Constant(constant) => Some(constant.value.clone()),
            Argument::Type(_) | Argument::NoResult => None,
        }
    })
}

/// The rejection of the call at `at`, which leaves the generic value
/// parameter `name` to a default, `text`, that [`default_fails`] for it.
pub(super) fn failing_default(name: &str, text: &str, at: Location) -> hgl_diagnostics::Diagnostic {
    error(
        Category::Type,
        codes::GENERIC_ARGUMENT_CONSTANT,
        at,
        format!(
            "this leaves `{name}` to its default, `{text}`, which fails when it is evaluated for \
             this call: an operation in it is out of its type's range, divides by zero, names no \
             member of its enum, or reads what a list or a dictionary does not hold"
        ),
        "GEN-8",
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
        (callee, applied): ((usize, usize), &[Argument]),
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
        // The generic arguments a selected result gives, unknown: what
        // fails still fails for every instance.
        let masked: Vec<Argument> = applied
            .iter()
            .map(|argument| match argument {
                Argument::Type(ty)
                    if ty.any_part(&|part| provisional.contains(part), &|_| false) =>
                {
                    Argument::Type(Type::Unknown)
                }
                other => other.clone(),
            })
            .collect();
        let before = self.results.diagnostics.len();
        let told = self.requires_told_with_packs(callee, &masked, &[], None);
        self.results.drop_diagnostics(before);
        if matches!(told, Some((_, Some(false), _))) {
            return false;
        }
        self.results.drop_diagnostics(from);
        self.leave_result_use(source, at);
        true
    }
}

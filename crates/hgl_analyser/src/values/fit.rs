//! What a place expects of a value: whether a value of one type is a
//! value of another, an integer widened to an `f64`, a struct where an
//! abstract one it inherits from is expected, and the form a result or a
//! `T?` takes there (EXPR-5, TYPE-6, TYPE-14, ERR-12, ERR-15).
//! Also whether a function fits the template of a callback (FN-17).
//! Part of the typing pass ([`super`]).

use crate::declared::{MemberTypes, parents_above};
use crate::substitution::{Specialization, TypePart, for_each_part};
use crate::types::{
    Argument, Constant, ConstantValue, Detail, FunctionParameter, FunctionType, GenericKind,
    GenericParameter, NamedKind, Parameter, Scalar, Signature, Type,
};
use crate::values::operands::{DeclarationOperands, SourceOperands};
use std::borrow::Cow;
use std::collections::HashMap;

use hgl_diagnostics::{Among, Category, Diagnostic, Location};

use super::forms::{Taken, received_type};
use super::held::ordinary_place;
use super::read_flow::StatedOf;
use super::read_state::{
    ChildPath, DeferredProof, EntryKey, Step, WrittenStep, opposite_sign_possible_length,
};
use super::slots::Takes;
use super::{Fact, Typer, Written};
use crate::body::{TokenSite, walk};
use crate::declared::{
    agree, agree_with_input_pattern, mentions, names_one_of, nested_delta_refuses, same_type,
    substitute_within,
};
use crate::hir::{
    Argument as Operand, BinaryOperator, Callee, ConfigurationRead, EndpointOperation, Expr,
    ExprKind, IfInference, LocalId, UnaryOperator, Value, ValueCategory,
};
use crate::program::{Declaration, DeclarationKind, Program, Role};
use crate::{codes, error};

/// TYPE-10: give a list literal the length its place requests when it matches.
fn fit_list_length(value: &mut Expr, expected: &Type) {
    if let ExprKind::Sequence(entries) = &value.kind
        && let Type::List {
            element,
            size: None,
        } = &value.ty
        && let Type::List {
            size: Some(size), ..
        } = expected
        && i64::try_from(entries.len())
            .is_ok_and(|len| size.value.same(&ConstantValue::Int(len)) == Some(true))
    {
        value.ty = Type::list(element.as_ref().clone(), Some(size.clone()));
    }
}

/// TYPE-3: a construction at `at` of `declared`, an abstract struct.
pub(super) fn abstract_construction(declared: &Declaration, at: Location) -> Diagnostic {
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
    .with_related(declared.at, "declared here")
}

/// GEN-3e: an instance can still supply an abstract struct for an open type.
pub(super) fn abstract_struct(program: &Program, ty: &Type) -> Option<bool> {
    match ty {
        Type::Unknown
        | Type::Hole
        | Type::Parameter { .. }
        | Type::PackMember { .. }
        | Type::StripNull(_) => None,
        Type::Named {
            kind: NamedKind::Struct,
            module,
            declaration,
            ..
        } => {
            let declared = &program.modules[*module].declarations[*declaration];
            Some(
                declared.kind == DeclarationKind::Struct
                    && program
                        .body_tree
                        .owner(declared.typing_owner())
                        .declaration
                        .abstract_struct,
            )
        }
        _ => Some(false),
    }
}

/// GEN-7d: evidence from the declaration's requirements for a delta payload.
pub(super) trait PayloadFacts {
    /// Whether the requirements establish a struct or enum category.
    fn has_named_category(&self, ty: &Type) -> bool;
}

/// GEN-7d: an open payload is non-null if its category excludes null.
fn non_null_payload(facts: &impl PayloadFacts, ty: &Type) -> bool {
    never_null(ty) || matches!(ty, Type::StripNull(_)) || facts.has_named_category(ty)
}

/// Whether no instance can make a nullable type of `ty`.
pub(super) fn never_null(ty: &Type) -> bool {
    match ty {
        Type::Nullable(_)
        | Type::StripNull(_)
        | Type::Parameter { .. }
        | Type::PackMember { .. }
        | Type::Expansion { .. }
        | Type::Unknown
        | Type::Hole => false,
        // TYPE-9: `atomic<U>` of an `i64?` is an `i64?`.
        Type::Atomic(_) => !crate::declared::names_parameter(ty),
        // TYPE-16: even an open delta has its own type or reduces to
        // a non-null value. A published null is carried inside it.
        _ => true,
    }
}

/// GEN-7a.1: pack evidence supplied by generic selection for type comparison.
pub(super) trait PackFacts {
    /// Expand the splices whose entries are known.
    fn known_tuple_entries(&self, types: &[Type]) -> Option<Vec<Type>>;
    /// The positional places for a tuple with a fixed tail.
    fn projected_places(&self, types: &[Type], count: usize) -> Option<Vec<Type>>;
    /// The type established for a single projected entry.
    fn stated_projection(&self, ty: &Type) -> Option<Type>;

    /// GEN-7a.1, GEN-10: compare the same sequences used to settle the
    /// shared pack. A callback can prove a splice empty even when the
    /// generic parameter by itself allows entries.
    fn stated_tuple_agrees(&self, expected: &[Type], actual: &[Type]) -> bool {
        let left = self.known_tuple_entries(expected);
        let right = self.known_tuple_entries(actual);
        let actual = right.as_deref().unwrap_or(actual);
        let places = left.or_else(|| self.projected_places(expected, actual.len()));
        let places = places.as_deref().unwrap_or(expected);
        places.len() == actual.len()
            && places
                .iter()
                .zip(actual)
                .all(|(a, b)| crate::declared::agree(a, b) || self.stated_projection_agrees(a, b))
    }

    /// GEN-7a.1: either side may still denote a projected entry.
    fn stated_projection_agrees(&self, expected: &Type, actual: &Type) -> bool {
        self.stated_projection(actual)
            .is_some_and(|entry| crate::declared::agree(expected, &entry))
            || self
                .stated_projection(expected)
                .is_some_and(|entry| crate::declared::agree(&entry, actual))
    }
}

/// FN-17a: true for the operand that stands for an input a function type
/// writes, `fn(rolling_window<V, N>)`: the connection the function is to be
/// given (`callback_operand`). An operand of a requirement has no
/// expression either, but is taken as the type it is (GEN-16c); its
/// category is not settled.
pub(super) fn is_callback_operand(value: &Expr) -> bool {
    matches!(value.kind, ExprKind::Unread) && value.category == ValueCategory::Value
}

/// The complete fallible form of a child checked at runtime (ERR-14).
/// Operator admission uses it before the parameter chooses a read form.
pub(super) fn checked_child_result(value: &Expr) -> Option<Expr> {
    let ExprKind::CheckedChild {
        read,
        result: false,
        admitted,
    } = &value.kind
    else {
        return None;
    };
    (whole(&value.ty) && !open(&value.ty)).then(|| Expr {
        kind: ExprKind::CheckedChild {
            read: read.clone(),
            result: true,
            admitted: *admitted,
        },
        ty: Type::Result {
            value: Box::new(value.ty.clone()),
            error: Box::new(Type::Error),
        },
        at: value.at,
        category: value.category,
        widened: false,
    })
}

/// The number of entries written out, as a list's size (TYPE-10).
pub(super) fn entry_count(length: usize) -> Option<Constant> {
    let count = i64::try_from(length).ok()?;
    Some(Constant {
        text: count.to_string(),
        value: ConstantValue::Int(count),
    })
}

/// TYPE-10: an unsized `list<T>` value parameter accepts a fixed-size
/// `list<T, N>` when their element types agree. This does not reach
/// inside an element type (for example `list<list<i64>>` given
/// `list<list<i64, 2>, 3>`).
pub(super) fn fixed_list_for_unsized(expected: &Type, actual: &Type) -> bool {
    matches!(
        (expected, actual.omission_removed()),
        (
            Type::List {
                element,
                size: None,
            },
            Type::List {
                element: actual,
                size: Some(size),
            },
        ) if !matches!(size.value, ConstantValue::Unbounded) && agree(element, actual)
    )
}

/// GEN-5d, TYPE-10, TYPE-14: a nullable fixed list fits whole. Only a
/// present list needs widening to a nullable parameter. None means that
/// the fixed-to-unsized parameter rule does not apply.
pub(super) fn fixed_list_widening(expected: &Type, actual: &Type) -> Option<bool> {
    let (expected, actual, widened) = match (expected.omission_removed(), actual.omission_removed())
    {
        (Type::Nullable(place), Type::Nullable(value)) => (place.as_ref(), value.as_ref(), false),
        (Type::Nullable(place), value) => (place.as_ref(), value, true),
        (place, value) => (place, value, false),
    };
    fixed_list_for_unsized(expected, actual).then_some(widened)
}

/// GEN-5d: admission and final fitting accept either list match.
pub(super) fn fixed_list_for_parameter(expected: &Type, actual: &Type) -> bool {
    fixed_list_widening(expected, actual).is_some()
}

/// TYPE-14: "a `T` is a value where a `T?` is expected". The analyser
/// records it on the value (`Expr::widened`), so that a later stage
/// compares no types. The `?` that only marks an input that may be left
/// out is no nullable, also where the fields of a struct say so (TYPE-12).
pub(super) fn mark_widened(program: &Program, value: &mut Expr, expected: &Type) {
    if let Type::Nullable(payload) = super::held::omission_removed(program, expected)
        && !matches!(value.ty, Type::Nullable(_))
        && **payload == value.ty
    {
        value.widened = true;
    }
}

/// TYPE-10: when an operand or a component fits a public input pattern, keep
/// its extents in the type it is fitted to. Leave conversions to `fit`.
pub(super) fn fitted_input_pattern(supplied: &Expr, pattern: &Type) -> Option<Type> {
    fitted_pattern(&supplied.ty, pattern, Some(supplied))
}

/// A candidate's declared type has no checked child expression of its own.
pub(super) fn fits_declared_input_pattern(supplied: &Type, pattern: &Type) -> bool {
    fitted_pattern(supplied, pattern, None).is_some()
}

fn fitted_pattern(supplied: &Type, pattern: &Type, expression: Option<&Expr>) -> Option<Type> {
    let matching = |ty: &Type| {
        if !whole(ty) || open(ty) {
            return None;
        }
        if agree_with_input_pattern(ty, pattern) {
            return Some(ty.clone());
        }
        match pattern {
            Type::Nullable(payload) if agree_with_input_pattern(ty, payload) => {
                Some(Type::Nullable(Box::new(ty.clone())))
            }
            _ => None,
        }
    };
    // A full result can itself match before an ordinary payload read.
    matching(supplied)
        .or_else(|| {
            // ERR-14: a result slot can take a checked child whole. Its list
            // extents are still known even if the public pattern omits them.
            if matches!(not_null(Some(pattern)), Some(Type::Result { error, .. }) if **error == Type::Error) {
                checked_child_result(expression?).and_then(|result| matching(&result.ty))
            } else {
                None
            }
        })
        .or_else(|| matching(received_type(supplied, |_| true)))
}

impl<'a> Typer<'a> {
    // ---- What a place expects ----

    /// The expression `value` in a place that expects `expected`: as it
    /// is when its type is the one expected, widened when it is an
    /// `i64` where an `f64` is expected (EXPR-5: "Numeric widening
    /// follows the admitted destination relationship"), and reported
    /// otherwise. `what` names the place: `the function's result`.
    pub(super) fn fit(&mut self, value: Expr, expected: &Type, what: &str) -> Expr {
        self.fit_with(value, expected, what, None)
    }

    /// The generic value parameter `value`, of no one known type, reads:
    /// by its name, or through a binding inferred from it (GEN-7d).
    pub(super) fn untyped_parameter(&self, value: &Expr) -> Option<Location> {
        match &value.kind {
            ExprKind::GenericValue { at, .. } => Some(*at),
            ExprKind::Local(local) => self.flow.untyped_locals().get(local).copied(),
            _ => None,
        }
    }

    /// GEN-7b, GEN-13b: an operand awaiting a finite choice of value
    /// type can participate in selection before an instance supplies N.
    pub(super) fn listed_value(&self, value: &Expr) -> Option<Location> {
        if !value.ty.is_untold() {
            return None;
        }
        let at = self.untyped_parameter(value)?;
        self.env
            .signature
            .generics
            .iter()
            .any(|generic| generic.at == at && generic.stated_types.is_some())
            .then_some(at)
    }

    /// Fits a value with an optional read context from a required call
    /// that the analyser is now specializing (GEN-16, EXPR-5).
    pub(super) fn fit_with(
        &mut self,
        value: Expr,
        expected: &Type,
        what: &str,
        context: Option<&ConfigurationRead>,
    ) -> Expr {
        // GEN-7, UNIT-8: only specialization can check an open slot.
        // This also applies inside its branches (CTRL-10) and inferred
        // arguments (GEN-2). Rejecting one here would make the private
        // reader retry the entire operand without its closed contexts.
        if self.modes.reporting_default_slots()
            && open_slot(expected)
            && names_one_of(expected, &self.env.generic_locations())
        {
            return value;
        }
        let mut value = value;
        fit_list_length(&mut value, expected);
        // GEN-3b, GEN-7d: of a value parameter whose type is one of those
        // `type(N) in {i64, str}` lists, the place admits every one.
        if value.ty.is_untold()
            && let Some(at) = self.untyped_parameter(&value)
            && let Some(report) = self
                .untyped_parameter_types(at)
                .iter()
                .find_map(|ty| self.conformance_fault(ty, expected, value.at, what))
        {
            self.report_branch_admission(report);
            return value;
        }
        // TYPE-9: an ordinary value is held to the V of each atomic in the
        // place. A graph's connection is held to the atomic itself, and so
        // is a value whose own type is not yet settled past it.
        let written_place = expected;
        let ordinary = (!self.in_composition() && !self.admits(expected, &value.ty))
            .then(|| ordinary_place(self.env.program, expected));
        let expected = ordinary.as_deref().unwrap_or(expected);
        // ERR-12, ERR-15: try the type as written before its singleton bound.
        let bound = (!self.admits(expected, &value.ty)
            && self.taken(expected, &value.ty).is_none())
        .then(|| self.destination_bound(expected))
        .flatten();
        let expected = bound.as_ref().unwrap_or(expected);
        let payload = self.wired_atomic(expected, &value);
        let expected = payload.as_ref().unwrap_or(expected);
        if context.is_none() && matches!(expected, Type::Nullable(_)) {
            self.record_result_read(&value, Some((expected, what)));
        }
        let value = self.endpoint_read_form(value, expected);
        // TYPE-8, GEN-5k: keep a whole nullable distinct from widening
        // its payload at an any? place. A delta of any is any (TYPE-16).
        let any = Type::Scalar(Scalar::Any);
        let optional_box = |ty: &Type| matches!(ty, Type::Nullable(t) if **t == any);
        let boxes = *expected == any || matches!(expected, Type::Delta(of) if optional_box(of));
        // GEN-7, ERR-12: only the instance can distinguish a direct box,
        // a whole nullable box and a checked read of an `any?`.
        if boxes && pending_box(&value.ty) {
            self.results.defer_type_fit();
            return value;
        }
        // TYPE-8, TYPE-11, TYPE-16b: keep the source type even when a
        // container holds the delta. At an any? place only a present
        // nullable payload is boxed (TYPE-14).
        let optional = optional_box(expected);
        let nullable = matches!(&value.ty, Type::Nullable(t) if **t != any);
        if (boxes && nullable) || ((boxes || optional) && value.ty.contains_window_delta()) {
            let ty = if optional && nullable {
                expected.clone()
            } else {
                any
            };
            return Expr {
                at: value.at,
                kind: ExprKind::Widen(Box::new(value)),
                ty,
                category: ValueCategory::Unsettled,
                widened: false,
            };
        }
        if is_integer_literal(&value) && accepts_float(expected) {
            let at = value.at;
            let mut widened = Expr {
                kind: ExprKind::Widen(Box::new(value)),
                ty: Type::Scalar(Scalar::F64),
                at,
                category: ValueCategory::Unsettled,
                widened: false,
            };
            // TYPE-14: the `f64` it becomes may itself be taken by an `f64?`.
            mark_widened(self.env.program, &mut widened, expected);
            return widened;
        }
        if self.fits_as_published(&value, expected) {
            return value;
        }
        // GEN-7d.2: the literal is an `f64` for one listed type and an `i64`
        // for another. Each instance widens its own.
        if is_integer_literal(&value)
            && !self.admits(expected, &value.ty)
            && self.literal_fits_as_listed(expected)
        {
            return value;
        }
        // EXPR-5: "Two are the exception, read by the place and not
        // converted: a `result<T, error>`, a call's or a binding's, takes
        // its form from the place (ERR-15) ... and a `T?` where a T is
        // expected is read (ERR-12)."
        if let Some(taken) = self.taken(expected, &value.ty) {
            // ERR-15: a connection of `result<T?, error>` gives a `T?` "a
            // success's value, a null included; null for a failure", where an
            // ordinary value of that type raises the failure.
            let taken = match (taken, &value.ty) {
                (
                    Taken::Value,
                    Type::Result {
                        value: success,
                        error,
                    },
                ) if matches!(**success, Type::Nullable(_))
                    && **error == Type::Error
                    && self.composes(&value) =>
                {
                    Taken::Nullable
                }
                _ => taken,
            };
            return self.take_with(value, taken, context);
        }
        // GEN-7, ERR-12: a `T?` whose T has yet to settle in the graph is
        // read there, once its type is known. A T that cannot fit reports now.
        if self.modes.graph()
            && !self.env.signature.generics.is_empty()
            && !whole(&value.ty)
            && !self.admits(expected, &value.ty)
            && matches!(&value.ty, Type::Nullable(payload) if self.admits(expected, payload))
        {
            return value;
        }
        let mut value = as_tuple_delta(value, expected);
        self.mark_fitted_widening(&mut value, expected);
        if let Some(report) = self.conformance_fault(&value.ty, expected, value.at, what) {
            self.report_conversion_failure(report, [&value.ty, written_place]);
        }
        value
    }

    /// TYPE-14: retain the widening for both graph inputs and ordinary values.
    fn mark_fitted_widening(&self, value: &mut Expr, expected: &Type) {
        mark_widened(self.env.program, value, expected);
        // GEN-3e, TYPE-14: a singleton bound can make this exactly the
        // payload even before the graph instance substitutes its type.
        let Type::Nullable(payload) = super::held::omission_removed(self.env.program, expected)
        else {
            return;
        };
        if self.singleton_type_bound(&value.ty).as_ref() == Some(payload.as_ref()) {
            value.widened = true;
            return;
        }
        // GEN-7d: bind_required stores Box<3> for Box<N> under N == 3.
        // Compare the payload under the same equalities, even when other
        // arguments of the concrete struct are still open.
        if !self.flow.stated_structs().is_empty() {
            let placed = self.flow.equated().placed_in(payload);
            let payload = placed.as_ref().unwrap_or(payload);
            if self.has_stated_parent(&value.ty, |parent| {
                parent == payload && abstract_struct(self.env.program, parent) == Some(false)
            }) {
                value.widened = true;
            }
        }
    }

    /// TYPE-14: a connection whose `?` marks omission publishes no null, so
    /// no place that takes what is under it reads one.
    fn fits_as_published(&self, value: &Expr, expected: &Type) -> bool {
        let published = super::held::omission_removed(self.env.program, &value.ty);
        *published != value.ty && self.composes(value) && self.admits(expected, published)
    }

    /// ERR-14: true for a checked temporal read, which takes the null of a
    /// place that expects a `T?` ([`Typer::endpoint_read_form`]).
    pub(super) fn takes_nullable_form(&self, value: &Expr) -> bool {
        matches!(value.kind, ExprKind::CheckedChild { result: false, .. })
            || self.window_read(value)
            || self.checked_whole_read(value)
            || reads_delta(value)
    }

    /// FN-3, TYPE-9: in composition an ordinary V given where an
    /// `atomic<V>` is expected is wired as that connection's constant: V,
    /// which the value is then held to, as a field and a default hold
    /// theirs. `None` for every other value and place.
    pub(super) fn wired_atomic(&self, expected: &Type, value: &Expr) -> Option<Type> {
        (self.wires_constant(expected, value) && !self.admits(expected, &value.ty))
            .then(|| field_value_type(expected))
    }

    /// True where composition wires the ordinary `value` into a place of
    /// an `atomic<...>` type (FN-3), so that the atomic's payload is what
    /// the value is held to and says the generics of. An atomic is no
    /// ordinary value, whatever it is categorized as: the input a
    /// callback's function type supplies (FN-17b) is matched to the
    /// place atomic to atomic (GEN-2b).
    pub(super) fn wires_constant(&self, expected: &Type, value: &Expr) -> bool {
        self.in_composition()
            && is_atomic_field(expected)
            && self.category(value) == ValueCategory::Value
            && !matches!(value.ty.omission_removed(), Type::Atomic(_))
    }

    /// What `value` says the generics of where it is not the whole of
    /// `pattern`: the payload, for an ordinary value given to an
    /// `atomic<V>` field or wired into an `atomic<V>` parameter (FN-3,
    /// TYPE-5, TYPE-9).
    pub(super) fn payload_pattern(
        &self,
        of_field: bool,
        value: &Expr,
        pattern: &Type,
    ) -> Option<Type> {
        let field = of_field && !self.composes(value) && is_atomic_field(pattern);
        (field || self.wires_constant(pattern, value)).then(|| field_value_type(pattern))
    }

    /// END-3, TYPE-16: the type published by an endpoint in this cycle.
    /// Signals, also when omissible, have no delta. A `?` of `of` is one that
    /// is published: the caller removes a mark of omission (TYPE-14, TYPE-16a).
    pub(super) fn endpoint_delta_type(&mut self, of: &Type, at: Location) -> Option<Type> {
        if matches!(not_null(Some(of)), Some(Type::Signal)) {
            self.results.diagnostics.emit(
                error(
                    Category::Shape,
                    codes::DELTA_UNSUPPORTED_SHAPE,
                    at,
                    format!("`{of}` has no delta"),
                    "TYPE-16",
                )
                .with_note("a `signal` has no payload, and publishes no value of its own"),
            );
            return None;
        }
        Some(Type::delta(of.clone()))
    }

    /// ERR-14: a checked temporal read takes its form at this use.
    /// Reuse the result read for a nullable place, and let ERR-15
    /// discard the error. A nullable success is itself the T form.
    pub(super) fn endpoint_read_form(&mut self, value: Expr, expected: &Type) -> Expr {
        // ERR-15: an outer nullable can hold the entire checked result.
        let (result_type, nullable) = match not_null(Some(expected)) {
            Some(
                result @ Type::Result {
                    value: success,
                    error,
                },
            ) if **error == Type::Error && self.admits(success, &value.ty) => {
                (result.clone(), false)
            }
            _ if matches!(expected, Type::Nullable(payload)
                if !matches!(value.ty, Type::Nullable(_)) && self.admits(payload, &value.ty)) =>
            {
                (
                    Type::Result {
                        value: Box::new(value.ty.clone()),
                        error: Box::new(Type::Error),
                    },
                    true,
                )
            }
            _ => return value,
        };
        let taken = nullable && self.takes_nullable_form(&value);
        let value = self.checked_read(value, result_type, nullable);
        if taken {
            self.take(value, Taken::Nullable)
        } else {
            value
        }
    }

    /// ERR-14: the checked temporal read `value` as the result it gives, of
    /// type `result`; `nullable` where the place then takes that result as
    /// its `T?`. Any other value is given back as it is.
    pub(super) fn checked_read(&self, value: Expr, result: Type, nullable: bool) -> Expr {
        let at = value.at;
        let kind = match value.kind {
            ExprKind::CheckedChild {
                read,
                result: false,
                admitted,
            } => ExprKind::CheckedChild {
                read,
                result: true,
                admitted,
            },
            _ if self.window_read(&value) => ExprKind::CheckedWindow(Box::new(value)),
            _ if self.checked_whole_read(&value) => ExprKind::CheckedWhole(Box::new(value)),
            _ if reads_delta(&value) || (!nullable && reads_cycle(self.env.program, &value)) => {
                ExprKind::CheckedDelta(Box::new(value))
            }
            _ => return value,
        };
        Expr {
            kind,
            ty: result,
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        }
    }

    /// Whether a temporal place of `expected` takes a connection of `given`
    /// (`signals::crosses`), a `?` that marks omission being no part of
    /// either. The fields of a struct may say that it does (TYPE-12, TYPE-14).
    pub(super) fn crosses(&self, expected: &Type, given: &Type) -> bool {
        crate::signals::crosses(
            super::held::omission_removed(self.env.program, expected),
            super::held::omission_removed(self.env.program, given),
            &|expected, given| self.admits(expected, given),
        )
    }

    /// [`Self::fit`], for a function's argument or a graph's result. In
    /// composition a connection is taken there by a `signal`, and where
    /// the `?` of an input that may be left out is no part of it
    /// (`signals::crosses`): TYPE-12, "`signal` is a complete temporal
    /// input constraint with no readable payload". A `ref` parameter of
    /// T takes a connection of T as any parameter of T does (FN-16).
    pub(super) fn fit_input(&mut self, value: Expr, expected: &Type, what: &str) -> Expr {
        if self.composes(&value) && self.crosses(expected, &value.ty) {
            let mut value = value;
            self.mark_fitted_widening(&mut value, expected);
            return value;
        }
        self.fit(value, expected, what)
    }

    /// True where `value`, given to a parameter of type `ty`, is a
    /// window's connection given in composition to a value function's
    /// `list<V>` (`listed`), which the function is lifted over. FN-12: "A
    /// window is passed only where it is `all_valid` ... That value, read
    /// in a hook or given to a lifted helper (FN-12), is a `list<V>` of
    /// the values held" (TYPE-11). FN-11: a window "is supplied only
    /// where it is `all_valid` as well, whatever its default or null
    /// contract": a `list<V>?`, whose contract admits null, takes it as
    /// `list<V>` does.
    pub(super) fn lifted_window(
        &self,
        ty: &Type,
        listed: bool,
        value: &Expr,
        takes: Takes,
    ) -> bool {
        let given = super::held::omission_removed(self.env.program, &value.ty);
        let window = |part: &Type| matches!(part, Type::RollingWindow { .. });
        takes == Takes::Parameters
            && listed
            && (self.composes(value) || is_callback_operand(value))
            && given.any_part(&window, &|_| false)
            && {
                // FN-12: a window inside a collection is read the same way.
                let read = super::held::held_type(self.env.program, given);
                read != *given && self.admits(ty, &read)
            }
    }

    /// Reports a value of type `ty` in a place that expects `expected`
    /// when it is no value of that type.
    pub(super) fn conforms(&mut self, ty: &Type, expected: &Type, at: Location, what: &str) {
        let Some(report) = self.conformance_fault(ty, expected, at, what) else {
            return;
        };
        self.report_conversion_failure(report, [ty, expected]);
    }

    /// GEN-7d: preserve conformance checks that depend on a type bound,
    /// including finite alternatives and stated struct bounds.
    fn report_conversion_failure<'t>(
        &mut self,
        report: Diagnostic,
        types: impl IntoIterator<Item = &'t Type>,
    ) {
        if let Some(memberships) = self.modes.branch_memberships()
            && {
                let condition = self.env.declaration.stated_condition(self.env.program);
                let own = self.env.generic_locations();
                let has_bound = |part: &Type| {
                    let stated_struct = self
                        .flow
                        .stated_structs()
                        .iter()
                        .any(|(of, _)| self.stated_subject(of, part, None));
                    let finite = match part {
                        Type::Parameter { at, .. } if own.contains(at) => {
                            condition.as_ref().is_some_and(|condition| {
                                self.type_bound(condition, *at, &own).is_some()
                            })
                        }
                        _ => false,
                    };
                    stated_struct || finite
                };
                types
                    .into_iter()
                    .any(|ty| names_one_of(ty, memberships) || ty.any_part(&has_bound, &|_| false))
            }
        {
            self.report_branch_admission(report);
        } else {
            self.results.diagnostics.emit(report);
        }
    }

    /// Reports a type that cannot stand in this place without conversion.
    pub(super) fn conformance_fault(
        &self,
        ty: &Type,
        expected: &Type,
        at: Location,
        what: &str,
    ) -> Option<Diagnostic> {
        if self.admits(expected, ty) || self.converts_as_listed(expected, ty) {
            return None;
        }
        let shown_actual = display_sized_type(ty);
        let shown_expected = display_sized_type(expected);
        let mut message = format!("this is `{shown_actual}`, and {what} is `{shown_expected}`");
        // GEN-39a.4, GEN-39g.7: an entry keeps its collection's element type.
        if let Type::Atomic(inner) = expected
            && matches!(
                ty,
                Type::Named {
                    kind: NamedKind::Struct,
                    ..
                }
            )
            && self.admits(inner, ty)
        {
            message.push_str(&format!(
                ". Give a connection of `atomic<{shown_actual}>`. For a collection, declare its entries or positions as `atomic<{shown_actual}>`"
            ));
        }
        let diagnostic = if unsized_at_sized_pattern(expected, ty) {
            error(Category::Type, codes::TYPE_MISMATCH, at, message, "TYPE-10")
                .with_note("a sized list pattern does not admit an unsized list")
        } else {
            error(Category::Type, codes::TYPE_MISMATCH, at, message, "EXPR-5")
        };
        let notes = [
            told_apart(self.env.program, &shown_actual, &shown_expected),
            crate::constant::unvalued_note(self.env.program, [ty, expected]),
        ];
        let notes = notes.into_iter().flatten();
        Some(notes.fold(diagnostic, |diagnostic, note| diagnostic.with_note(note)))
    }

    /// True when an argument of type `later` widens a generic parameter
    /// that an earlier argument decided is `decided`.
    ///
    /// GEN-2: "One later argument changes what an earlier argument
    /// decided: an abstract struct that the type decided inherits from
    /// widens the parameter to that struct, so the order of two such
    /// arguments does not matter."
    pub(super) fn widens(&self, decided: &Type, later: &Type) -> bool {
        // An atomic connection widens as the struct it holds does.
        if let (Type::Atomic(decided), Type::Atomic(later)) = (decided, later) {
            return self.widens(decided, later);
        }
        let Type::Named {
            module,
            declaration,
            ..
        } = later
        else {
            return false;
        };
        let declared = &self.env.program.modules[*module].declarations[*declaration];
        let owner = declared.typing_owner();
        let descriptor = &self.env.tree().owner(owner).declaration;
        declared.kind == DeclarationKind::Struct
            && descriptor.abstract_struct
            && whole(decided)
            && !agree(later, decided)
            && (self.inherits(decided, later) || self.stated_as(decided, later))
    }

    /// GEN-1c: true where a later argument can widen the struct `decided`:
    /// it inherits from another ([`Self::widens`]).
    pub(super) fn may_widen(&self, decided: &Type) -> bool {
        if let Type::Atomic(held) = decided {
            return self.may_widen(held);
        }
        // GEN-7d: a stated parent can be supplied by a later argument.
        if matches!(decided, Type::Parameter { .. } | Type::PackMember { .. }) {
            return self.has_stated_parent(decided, |_| true);
        }
        matches!(decided, Type::Named { module, declaration, kind: NamedKind::Struct, .. }
            if matches!(&self.env.program.modules[*module].details[*declaration],
                Detail::Struct(structure) if !structure.parents.is_empty()))
    }

    /// `expected` and `ty` with one constant in the place of each that the
    /// declaration's `requires` says is the same. `None` where that changes
    /// neither. GEN-7, D1: the body is judged with "each generic parameter
    /// standing for what the `requires` says of it": under `requires n == 3`
    /// a `list<i64, n>` and a `list<i64, 3>` are one type there, under
    /// `requires n == m` so are a `list<i64, n>` and a `list<i64, m>`, and
    /// under `requires n == m + 1` a `list<i64, n>` and a `list<i64, m + 1>`.
    fn as_required(&self, expected: &Type, ty: &Type) -> Option<(Type, Type)> {
        let equated = self.flow.equated();
        let (mut expected, mut ty) = match (equated.placed_in(expected), equated.placed_in(ty)) {
            (None, None) => return None,
            (placed, other) => (
                placed.unwrap_or_else(|| expected.clone()),
                other.unwrap_or_else(|| ty.clone()),
            ),
        };
        super::pack_lengths::normalize_pack_members(self.env.program, &mut expected);
        super::pack_lengths::normalize_pack_members(self.env.program, &mut ty);
        Some((expected, ty))
    }

    /// What the list size `size` is in the body being read, with the
    /// `requires` of its declaration in place as [`Typer::as_required`] puts
    /// it in a type: 3 for `n + 1` under `requires n == 2`.
    pub(super) fn required_size(&self, size: &Constant) -> ConstantValue {
        let mut sized = Type::list(Type::Unknown, Some(size.clone()));
        // As in [`Typer::admits`], until no equality applies.
        while let Some((placed, _)) = self.as_required(&sized, &Type::Unknown) {
            sized = placed;
        }
        match sized {
            Type::List {
                size: Some(size), ..
            } => size.value,
            _ => size.value.clone(),
        }
    }

    /// True when a value of type `ty` is a value of `expected`: the same
    /// type as far as each is known; a `T` where a `T?` is expected
    /// (TYPE-14: "either a T or null"); a struct where an abstract struct it
    /// inherits from is expected; or a generic parameter that the `requires`
    /// says is such a struct (GEN-7d).
    pub(super) fn admits(&self, expected: &Type, ty: &Type) -> bool {
        // SVC-42, GEN-40: the declaration has the key's parts. A client
        // supplies the ordinary payload, or the `result` that is its own
        // atomic (TYPE-9), without those parts.
        if matches!(expected, Type::Atomic(_) | Type::Result { .. })
            && expected.any_part(&|part| matches!(part, Type::Keyed(..)), &|_| false)
        {
            let plain = expected.without_declared_key();
            if plain != *expected {
                return self.admits(&plain, ty);
            }
        }
        // TYPE-8, EXPR-5: boxing widens in one direction only. An any?
        // must first be read at an any place (ERR-12). A different
        // nullable can itself be the exact contained type (GEN-5k).
        if *expected == Type::Scalar(Scalar::Any) {
            return !matches!(ty, Type::Nullable(inner) if **inner == *expected);
        }
        if expected.is_untold() || ty.is_untold() || agree(expected, ty) {
            return true;
        }
        // GEN-7a.1, EXPR-7: fitting the argument must retain the evidence
        // used to settle a shared pack, including a rebuilt tuple's members.
        if let (Type::Tuple(places), Type::Tuple(entries)) = (expected, ty)
            && self.stated_tuple_agrees(places, entries)
        {
            return true;
        }
        if self.stated_projection_agrees(expected, ty) {
            return true;
        }
        // GEN-10: a forwarded pack bounded to no type is no place in a tuple.
        // The rewrite leaves none, so the second reading does not return here.
        if matches!((expected, ty), (Type::Tuple(_), Type::Tuple(_)))
            && (self.has_empty_splices_in(expected) || self.has_empty_splices_in(ty))
        {
            return self.admits(
                &self.without_empty_splices_in(expected),
                &self.without_empty_splices_in(ty),
            );
        }
        // TYPE-18, GEN-17: a delayed query or forwarded struct pack
        // member is decided when the making call supplies its arguments.
        let deferred = |ty: &Type| {
            crate::constant::type_has_instance_query(ty) || crate::declared::has_pack_projection(ty)
        };
        if !self.env.signature.generics.is_empty()
            && self.env.instance().is_empty()
            && self.env.inputs.pack_inputs.is_none()
            && (deferred(expected) || deferred(ty))
            && crate::declared::same_type(expected, ty) != Some(false)
        {
            self.results.defer_type_fit();
            return true;
        }
        // GEN-7: a constant the `requires` equates with another is that
        // one. A type so rewritten holds none that is rewritten again, so
        // the second reading ends.
        if let Some((expected, ty)) = self.as_required(expected, ty) {
            return self.admits(&expected, &ty);
        }
        match expected {
            // TYPE-14, TYPE-3: a null is a value of every `T?`, so a `U?`
            // is one where its U is a T. Nothing is read (ERR-12).
            Type::Nullable(inner) => match ty {
                Type::Nullable(payload) => self.admits(inner, payload),
                _ => self.admits(inner, ty),
            },
            Type::Named { .. } => self.inherits(ty, expected) || self.stated_as(ty, expected),
            // TYPE-3, TYPE-9: an atomic connection carries one whole struct,
            // which is a value of each abstract struct it inherits from.
            // Nothing inside a payload widens: "a `list<Child>` is no
            // `list<Base>`".
            Type::Atomic(parent) => {
                let Type::Atomic(child) = ty else {
                    return false;
                };
                // TYPE-3, TYPE-14: an optional whole struct retains
                // the same parent relation for every present value.
                let (child, parent) = match (&**child, &**parent) {
                    (Type::Nullable(child), Type::Nullable(parent)) => (child, parent),
                    _ => (child, parent),
                };
                self.inherits(child, parent) || self.stated_as(child, parent)
            }
            // TYPE-16: "A `delta<V>` is a value where a `delta<V?>` is
            // expected, as a T is where a `T?` is"; "The atomic's twin is
            // a `delta<atomic<W>>`, which is W, where a `delta<atomic<W?>>`
            // is expected".
            Type::Delta(of) => match &**of {
                Type::Nullable(payload) => self.admits(&Type::delta((**payload).clone()), ty),
                // GEN-7d: equality with W alone does not exclude a null
                // when an instance can still choose a nullable W.
                Type::Atomic(_) => atomic_delta_payload(of).is_some_and(|payload| {
                    non_null_payload(self.env.program, payload) && self.admits(payload, ty)
                }),
                // TYPE-16d: "A held tuple must already have that type", the
                // one of the delta's `updated`.
                Type::Tuple(positions) => {
                    matches!(ty, Type::Tuple(_)) && agree(&Type::updated_positions(positions), ty)
                }
                _ => false,
            },
            _ => false,
        }
    }

    /// EXPR-5, TYPE-14: whether `value`, of the type `actual`, fits
    /// `expected`. The place types each entry of a tuple written out, so
    /// `(1, 2)` fits a `tuple<f64, i64?>` that a held `tuple<i64, i64>`
    /// does not. It types each branch of an `if` too, but for one that
    /// returns (CTRL-10).
    pub(super) fn admits_tuple(&self, expected: &Type, value: &Expr, actual: &Type) -> bool {
        if self.admits(expected, actual)
            || fits_declared_input_pattern(actual, expected)
            || is_integer_literal(value) && accepts_float(expected)
        {
            return true;
        }
        if matches!(value.kind, ExprKind::Block { returns: true, .. }) {
            return true;
        }
        if let Some(branches) = value.kind.branch_values() {
            return !branches.is_empty()
                && (branches.into_iter())
                    .all(|branch| self.admits_tuple(expected, branch, &branch.ty));
        }
        match (expected, &value.kind, actual) {
            (Type::Tuple(places), ExprKind::Tuple(entries), Type::Tuple(types))
                if places.len() == entries.len() && types.len() == entries.len() =>
            {
                places
                    .iter()
                    .zip(entries)
                    .zip(types)
                    .all(|((place, entry), ty)| self.admits_tuple(place, entry, ty))
            }
            _ => false,
        }
    }

    /// TYPE-16a, TYPE-16d.6: whether a part of `value`, of the type `actual`,
    /// fits its open `delta<delta<T>>` in `expected` for no T
    /// ([`nested_delta_refuses`]). A tuple written out there takes the type
    /// of the `updated` of a tuple's delta, so it fits for some T. The parts
    /// of a literal, an `ok` or `err` and a construction that writes no type
    /// arguments take their places from `expected` too (EXPR-9, ERR-2). So
    /// does each branch that an `if` has, with an `else` or none, but for one
    /// that returns (CTRL-10). A held value has the type it has.
    pub(super) fn open_delta_refuses(&self, expected: &Type, value: &Expr, actual: &Type) -> bool {
        let refuses =
            |expected: &Type, part: &Expr| self.open_delta_refuses(expected, part, &part.ty);
        if matches!(value.kind, ExprKind::Block { returns: true, .. }) {
            return false;
        }
        if let Some(branches) = value.kind.branch_values() {
            return (branches.into_iter()).any(|branch| refuses(expected, branch));
        }
        let place: &Type = match expected {
            Type::Nullable(inner) => inner,
            other => other,
        };
        match (place, &value.kind) {
            (_, ExprKind::NullableValue(inner) | ExprKind::NullRead { value: inner, .. }) => {
                refuses(expected, inner)
            }
            (Type::Result { value, error }, ExprKind::Tagged { success, payload }) => {
                refuses(if *success { value } else { error }, payload)
            }
            (Type::Delta(_), ExprKind::Tuple(_)) => false,
            (Type::Tuple(places), ExprKind::Tuple(entries)) if places.len() == entries.len() => {
                (places.iter().zip(entries)).any(|(place, entry)| refuses(place, entry))
            }
            (Type::List { element, .. } | Type::Set(element), ExprKind::Sequence(entries)) => {
                entries.iter().any(|entry| refuses(element, entry))
            }
            (Type::List { element, .. }, ExprKind::ListComprehension { entry, .. }) => {
                refuses(element, entry)
            }
            (Type::Dict { key, value }, ExprKind::Pairs(pairs)) => {
                (pairs.iter()).any(|(left, right)| refuses(key, left) || refuses(value, right))
            }
            (
                Type::Named {
                    module,
                    declaration,
                    arguments,
                    widths,
                    ..
                },
                ExprKind::Construct {
                    module: made_module,
                    declaration: made,
                    arguments: fields,
                    infer_types: true,
                    ..
                },
            ) if (module, declaration) == (made_module, made) => {
                let program = self.env.program;
                let Detail::Struct(read) = &program.modules[*module].details[*declaration] else {
                    return false;
                };
                fields.iter().any(|field| {
                    field
                        .parameter
                        .and_then(|index| {
                            program.specialized_member(read, arguments, widths.as_deref(), index)
                        })
                        .is_some_and(|place| refuses(&place, &field.value))
                })
            }
            _ => nested_delta_refuses(expected, actual),
        }
    }

    /// The one type that the `requires` leaves for a place whose type is a
    /// parameter. `None` where it leaves several, or nothing (GEN-3b.5).
    fn destination_bound(&self, expected: &Type) -> Option<Type> {
        let Type::Parameter { at, .. } = expected else {
            return None;
        };
        if self.flow.nothing_left() {
            return None;
        }
        self.flow
            .only_type_left(*at)
            .or_else(|| self.singleton_type_bound(expected))
    }

    /// EXPR-5, GEN-7d.2: whether an integer literal is a value of `expected`
    /// with each type that the `requires` leaves, widened or not.
    fn literal_fits_as_listed(&self, expected: &Type) -> bool {
        self.holds_as_listed([expected, expected], |ty, _| {
            accepts_float(ty) || self.admits(ty, &Type::Scalar(Scalar::I64))
        })
    }

    /// GEN-7d, D4: whether a place of type `expected` takes a `ty` with each
    /// type that the `requires` leaves written for the parameters the two
    /// name. Each instance then fits its own (GEN-7e, I1).
    fn converts_as_listed(&self, expected: &Type, ty: &Type) -> bool {
        self.holds_as_listed([expected, ty], |expected, actual| {
            self.admits(expected, actual)
        })
    }

    /// GEN-7d, D4, FN-17: [`matches_template`], or the same with each type
    /// that the `requires` leaves written for the parameters the two name.
    pub(super) fn fits_template(&self, expected: &FunctionType, actual: &FunctionType) -> bool {
        if matches_template(self.env.program, expected, actual) {
            return true;
        }
        let of = |function: &FunctionType| Type::Function(Box::new(function.clone()));
        let (expected, actual) = (of(expected), of(actual));
        self.holds_as_listed([&expected, &actual], |expected, actual| {
            matches!(
                (expected, actual),
                (Type::Function(expected), Type::Function(actual))
                    if matches_template(self.env.program, expected, actual)
            )
        })
    }

    /// GEN-7d: check each admitted finite trial with the exact type
    /// relationships in place. The relationships may introduce parameters
    /// that the original types did not name. A successful proof is revisited
    /// on concrete instances (GEN-7e).
    pub(super) fn holds_as_listed(
        &self,
        types: [&Type; 2],
        holds: impl Fn(&Type, &Type) -> bool,
    ) -> bool {
        let [left, right] = types;
        let equal = self.flow.equal_types();
        let readings = || equal.iter().flat_map(|equal| equal.projections(types));
        // GEN-10h: selected fields also occur in the finite trials. Find
        // the trials a projection can introduce without retaining the types.
        let (mut named, mut pending): (Vec<_>, Vec<_>) = self
            .flow
            .trial_parameters()
            .partition(|at| types.iter().any(|ty| mentions(ty, &[*at])));
        if !pending.is_empty() {
            for reading in readings() {
                named.extend(
                    pending.extract_if(.., |at| reading.iter().any(|ty| mentions(ty, &[*at]))),
                );
                if pending.is_empty() {
                    break;
                }
            }
        }
        let proven = match self.flow.stated_trials(&named) {
            Some(mut pending) => {
                // One projection may settle several trials. Only keep the
                // maps for those that still need a different equality.
                pending.retain(|map| {
                    !holds(
                        &substitute_within(left, map),
                        &substitute_within(right, map),
                    )
                });
                pending.is_empty()
                    || readings().any(|reading| {
                        pending.retain(|map| {
                            let [left, right] =
                                reading.each_ref().map(|ty| substitute_within(ty, map));
                            !whole(&left) || !whole(&right) || !holds(&left, &right)
                        });
                        pending.is_empty()
                    })
            }
            None => readings()
                .any(|[left, right]| whole(&left) && whole(&right) && holds(&left, &right)),
        };
        if proven {
            self.results.defer_type_fit();
        }
        proven
    }

    /// True when the struct type `ty` inherits from `expected`, through
    /// any number of parents, each with the generic arguments the
    /// struct below gives it.
    ///
    /// TYPE-6: "A field whose type is an abstract struct holds every
    /// struct that inherits from it": a value of a struct is a value of
    /// the abstract structs it inherits from. TYPE-3: "Generic
    /// applications are invariant", so a `Child : Base<i64>` is no
    /// `Base<f64>`.
    pub(super) fn inherits(&self, ty: &Type, expected: &Type) -> bool {
        // The parents still to look at.
        let mut to_do = vec![ty.clone()];
        // The applications of each struct whose parents have been
        // looked at. A struct reached by two lines of parents is looked
        // at once for each application, so that a ladder of diamonds
        // is walked in step with its length.
        let mut followed: HashMap<(usize, usize), Vec<Type>> = HashMap::new();
        // Structs that inherit from one another have been reported;
        // the count ends the walk for them.
        let mut budget = 100_000;
        while let Some(current) = to_do.pop() {
            let Type::Named {
                module,
                declaration,
                widths,
                arguments,
                ..
            } = &current
            else {
                continue;
            };
            let Some(Detail::Struct(read)) =
                self.env.program.modules[*module].details.get(*declaration)
            else {
                continue;
            };
            let applications = followed.entry((*module, *declaration)).or_default();
            if applications.contains(&current) {
                continue;
            }
            applications.push(current.clone());
            // The struct's own parameters: one a parent still names
            // once the arguments are in place has been given none here.
            let own: Vec<Location> = read.generics.iter().map(|generic| generic.at).collect();
            for parent in &read.parents {
                let program = self.env.program;
                // Where the struct's arguments cannot be put in place, as
                // with a type pack not settled yet, the parent may be
                // the application expected, and nothing is reported of
                // it (ERR-9). A parameter of the function being read
                // is a type like any other, and is compared.
                let parent = program
                    .placed_in(read, arguments, widths.as_deref(), parent)
                    .filter(|placed| !placed.is_untold())
                    .map_or_else(
                        || parent.clone(),
                        |placed| program.resolve_instance_type(placed),
                    );
                let may_be = names_one_of(&parent, &own) && same_declaration(expected, &parent);
                if may_be || agree(expected, &parent) {
                    return true;
                }
                if budget == 0 {
                    return false;
                }
                budget -= 1;
                to_do.push(parent);
            }
        }
        false
    }

    /// GEN-3e: whether `ty` is `parent` or inherits from it, where that is
    /// known or the `requires` says so.
    pub(super) fn is_or_stated(&self, ty: &Type, parent: &Type) -> bool {
        is_or_inherits(self.env.program, ty, parent) == Some(true) || self.stated_as(ty, parent)
    }

    /// What holds where `paths` meet ([`facts_met`]).
    pub(super) fn facts_met(&self, paths: &[&[Fact]]) -> Vec<Fact> {
        facts_met(
            &|ty, parent| self.is_or_stated(ty, parent),
            &|guard, child| self.path_may_admit(guard, child),
            &|pack, found, wanted| gives_entry(found, wanted, self.pack_cardinality(pack)),
            paths,
        )
    }

    /// GEN-7d, condition 3: whether the `requires` says that a `ty`, a
    /// generic parameter, a member of a pack or the value of a loop over a
    /// struct's fields, is `expected` or a struct that inherits from it.
    pub(super) fn stated_as(&self, ty: &Type, expected: &Type) -> bool {
        self.has_stated_parent(ty, |stated| {
            is_or_inherits(self.env.program, stated, expected) == Some(true)
        })
    }

    /// GEN-7d: check only the struct facts retained for this subject.
    pub(super) fn has_stated_parent(&self, ty: &Type, accepts: impl Fn(&Type) -> bool) -> bool {
        let over = self.flow.fields().iter().find_map(|field| {
            matches!(ty, Type::Parameter { at, .. } if *at == field.at).then_some(&field.over)
        });
        self.flow
            .stated_structs()
            .iter()
            .any(|(of, stated)| self.stated_subject(of, ty, over) && accepts(stated))
    }

    /// Match a retained struct fact to its subject, including a pack
    /// element whose position is guaranteed by the minimum (GEN-10), or
    /// that the operator being read is given (GEN-17).
    fn stated_subject(&self, of: &StatedOf, ty: &Type, over: Option<&Type>) -> bool {
        match (of, over, ty) {
            (StatedOf::Type(of), None, Type::Parameter { .. } | Type::PackMember { .. }) => {
                same_type(of, ty) == Some(true)
            }
            (
                StatedOf::Fields(at),
                Some(Type::Parameter { at: over, .. }),
                Type::Parameter { .. } | Type::PackMember { .. },
            ) => at == over,
            (
                StatedOf::PackElements { pack, .. },
                None,
                Type::PackMember {
                    pack: read, key, ..
                },
            ) if pack == read && self.env.program.gives_entry(*pack, &key.value) => true,
            (
                StatedOf::PackElements {
                    pack,
                    minimum,
                    positional,
                },
                None,
                Type::PackMember {
                    pack: read,
                    key,
                    by_position,
                    sequence: None,
                    ..
                },
            ) if pack == read && (*by_position || *positional) => match key.value {
                ConstantValue::Int(index) if index >= 0 => (index as u64) < *minimum,
                ConstantValue::Int(index) => index.unsigned_abs() <= *minimum,
                _ => false,
            },
            _ => false,
        }
    }
}

/// Whether two types are one in every instance, or in none. `None` where
/// that is not known: [`same_type`] says that a type not read agrees with any
/// (ERR-9), and it takes the `Ps[k]` of a pack and a `strip_null(T)` still to
/// be resolved for types of their own.
pub(super) fn known_same(left: &Type, right: &Type) -> Option<bool> {
    match same_type(left, right) {
        Some(true) if !whole(left) || !whole(right) => None,
        Some(false) if may_be_one(left, right) => None,
        answer => answer,
    }
}

/// Whether some instance can make one type of two that [`same_type`] tells
/// apart, by what it gives a `Ps[k]` or a `strip_null(T)` anywhere in them.
fn may_be_one(left: &Type, right: &Type) -> bool {
    let unresolved = |part: &Type| matches!(part, Type::PackMember { .. } | Type::StripNull(_));
    let open = |ty: &Type| ty.any_part(&unresolved, &|_| false);
    if !open(left) && !open(right) {
        return same_type(left, right) != Some(false);
    }
    let settles = |ty: &Type| {
        // TYPE-9, TYPE-16: these can normalize to another form.
        unresolved(ty) || matches!(ty, Type::Atomic(_) | Type::Delta(_)) && open(ty)
    };
    if settles(left) || settles(right) {
        return true;
    }
    match (left, right) {
        (
            Type::Named {
                arguments: given,
                widths,
                ..
            },
            Type::Named {
                arguments: other,
                widths: other_widths,
                ..
            },
        ) => {
            let spreads = |arguments: &[Argument]| {
                (arguments.iter())
                    .any(|argument| matches!(argument, Argument::Type(Type::Expansion { .. })))
            };
            same_declaration(left, right)
                && (spreads(given)
                    || spreads(other)
                    || widths == other_widths
                        && given.len() == other.len()
                        && given.iter().zip(other).all(|pair| match pair {
                            (Argument::Type(left), Argument::Type(right)) => {
                                may_be_one(left, right)
                            }
                            _ => true,
                        }))
        }
        (Type::Tuple(left), Type::Tuple(right)) => {
            let spreads =
                |types: &[Type]| (types.iter()).any(|ty| matches!(ty, Type::Expansion { .. }));
            spreads(left)
                || spreads(right)
                || left.len() == right.len()
                    && (left.iter().zip(right)).all(|(left, right)| may_be_one(left, right))
        }
        (Type::List { element: left, .. }, Type::List { element: right, .. })
        | (Type::RollingWindow { value: left, .. }, Type::RollingWindow { value: right, .. })
        | (Type::Set(left), Type::Set(right))
        | (Type::Endpoint(left), Type::Endpoint(right))
        | (Type::Atomic(left), Type::Atomic(right))
        | (Type::Nullable(left), Type::Nullable(right)) => may_be_one(left, right),
        (
            Type::Dict { key, value },
            Type::Dict {
                key: other_key,
                value: other,
            },
        ) => may_be_one(key, other_key) && may_be_one(value, other),
        _ => std::mem::discriminant(left) == std::mem::discriminant(right),
    }
}

/// GEN-3e: whether `ty` is `parent`, or a struct that inherits from it, "through
/// any number of parents, each with the arguments the struct below gives
/// it". `None` where a type is not known far enough: [`Typer::inherits`]
/// takes that for a yes, and a `requires` may not.
pub(super) fn is_or_inherits(program: &Program, ty: &Type, parent: &Type) -> Option<bool> {
    let itself = known_same(ty, parent);
    if itself == Some(true) {
        return itself;
    }
    let mut told = itself.is_some();
    let mut found = false;
    parents_above(program, ty, &mut |above| {
        match above.map(|above| known_same(above, parent)) {
            Some(Some(true)) => found = true,
            Some(Some(false)) => {}
            Some(None) | None => told = false,
        }
        !found
    });
    if found {
        return Some(true);
    }
    told.then_some(false)
}

/// GEN-7a: a branch with an unresolved selector can support the other
/// branch's specific entry. Keep that constraint for the instance. A
/// fixed entry cannot give the same proof for every possible selector.
/// For opposite ends, keep the front position if the pack can have the
/// length at which the two positions coincide.
fn gives_entry(
    found: Option<&EntryKey>,
    wanted: Option<&EntryKey>,
    bounds: (u64, Option<u64>),
) -> bool {
    found == wanted
        || matches!(found, None | Some(EntryKey::Parameter(_)))
        || matches!(
            (found, wanted),
            (Some(from_end @ EntryKey::FromEnd(_)), Some(front @ EntryKey::Key(_)))
                if from_end.may_match(front, bounds)
        )
}

/// GEN-7a: a parameter or an opposite-sign index can match a fixed
/// child index after the arguments or the collection length are known.
fn gives_path(guard: &[WrittenStep], path: &[WrittenStep]) -> bool {
    guard.len() == path.len()
        && guard.iter().zip(path).all(|(given, wanted)| {
            given == wanted
                || matches!(
                    (given, wanted),
                    (
                        WrittenStep::Constant(ConstantValue::Parameter { .. }),
                        WrittenStep::Constant(_)
                    )
                )
                || matches!(
                    (given, wanted),
                    (
                        WrittenStep::Constant(ConstantValue::Int(a)),
                        WrittenStep::Constant(ConstantValue::Int(b))
                    ) if opposite_sign_possible_length(*a, *b)
                )
        })
}

type EntryGives<'a> = dyn Fn(LocalId, Option<&EntryKey>, Option<&EntryKey>) -> bool + 'a;

/// TIME-1, TIME-4: a branch guarding a whole collection with `all_valid`
/// also admits the immediate child tested on another branch. Preserve
/// just that child's validity when the two alternatives meet.
fn gives_deferred_child(
    entry_gives: &EntryGives<'_>,
    found: &Fact,
    pack: LocalId,
    key: Option<&EntryKey>,
    path: &[WrittenStep],
    proof: DeferredProof,
) -> bool {
    let (guard, given) = match found {
        Fact::DeferredChildGuard {
            pack: input,
            key: entry,
            path: guard,
            proof: given,
        } if *input == pack && entry_gives(pack, entry.as_ref(), key) => (guard.as_slice(), *given),
        Fact::AllValid(parent)
            if parent.input == pack
                && parent.steps.is_empty()
                && entry_gives(pack, parent.entry.as_ref(), key) =>
        {
            (&[][..], DeferredProof::AllValid)
        }
        Fact::DeferredPackGuard {
            pack: input,
            all_valid: true,
        } if *input == pack => (&[][..], DeferredProof::AllValid),
        _ => return false,
    };
    match (given, proof) {
        (DeferredProof::Valid, DeferredProof::Valid) => gives_path(guard, path),
        (DeferredProof::AllValid, DeferredProof::Valid) => {
            path.split_last().is_some_and(|(_, parent)| parent == guard)
        }
        (DeferredProof::AllValid, DeferredProof::Collection) => guard == path,
        _ => given == proof && guard == path,
    }
}

/// TIME-4, GEN-7a: one alternative may supply a fixed entry while
/// another supplies a more specific child path. Try their combination.
/// Every branch must support the candidate, and fitting checks the
/// actual entries and paths again.
fn deferred_children_at_fixed_entries(paths: &[&[Fact]]) -> Vec<Fact> {
    let facts = paths.iter().copied().flatten();
    let mut candidates = Vec::new();
    for fact in facts.clone() {
        let (pack, entry, fixed, proof) = match fact {
            Fact::DeferredChildGuard {
                pack,
                key: Some(entry),
                path,
                proof: proof @ (DeferredProof::Valid | DeferredProof::AllValid),
            } => (*pack, entry, path.as_slice(), *proof),
            Fact::AllValid(parent) if parent.steps.is_empty() => {
                let Some(entry) = parent.entry.as_ref() else {
                    continue;
                };
                (parent.input, entry, &[][..], DeferredProof::AllValid)
            }
            _ => continue,
        };
        if matches!(entry, EntryKey::Parameter(_)) {
            continue;
        }
        for child in facts.clone() {
            if let Fact::DeferredChildGuard {
                pack: input,
                key: None | Some(EntryKey::Parameter(_)),
                path,
                proof: DeferredProof::Valid,
            } = child
                && *input == pack
                && match proof {
                    DeferredProof::Valid => gives_path(fixed, path),
                    DeferredProof::AllValid => {
                        path.split_last().is_some_and(|(_, prefix)| prefix == fixed)
                    }
                    DeferredProof::Collection => false,
                }
            {
                candidates.push(Fact::DeferredChildGuard {
                    pack,
                    key: Some(entry.clone()),
                    path: path.clone(),
                    proof: DeferredProof::Valid,
                });
            }
        }
    }
    candidates
}

/// FN-19d, GEN-7a: a guard can supply a candidate only if the candidate
/// keeps every position the guard fixes. In particular, neither end of a
/// dependent row alone records what a guard at each end requires.
fn gives_sliced(
    one_child: &dyn Fn(&ChildPath, &ChildPath) -> bool,
    guard: &ChildPath,
    wanted: &ChildPath,
) -> bool {
    (guard.entry == Some(EntryKey::Sliced)
        || guard.entry == wanted.entry
            && wanted
                .steps
                .iter()
                .any(|step| matches!(step, Step::BothEnds(..))))
        && one_child(guard, wanted)
        && guard
            .steps
            .iter()
            .zip(&wanted.steps)
            .all(|(given, step)| given.intersection(step).as_ref() == Some(step))
}

/// TIME-1, TIME-4: intersect the positions fixed by guards on alternative
/// paths. One may fix the outer index and the other the inner index. An
/// `all_valid` on the parent leaves the last position to the child's guard.
fn sliced_children(paths: &[&[Fact]]) -> Vec<Fact> {
    let guards = paths
        .iter()
        .copied()
        .flatten()
        .filter_map(|fact| match fact {
            Fact::ChildValid(child) | Fact::ChildAdmitted(child) => Some((child, false)),
            Fact::AllValid(child) => Some((child, true)),
            _ => None,
        });
    let mut candidates = Vec::new();
    for (slice, all_slice) in guards.clone() {
        if slice.entry != Some(EntryKey::Sliced) {
            continue;
        }
        for (child, all_child) in guards.clone() {
            if child.input != slice.input || child.entry.is_none() || child == slice {
                continue;
            }
            let mut joined = child.clone();
            let mut sliced = slice.steps.clone();
            match (sliced.len(), joined.steps.len()) {
                (a, b) if a == b => {}
                (a, b) if all_slice && a + 1 == b => sliced.push(Step::Awaited),
                (a, b) if all_child && b + 1 == a => joined.steps.push(Step::Awaited),
                _ => continue,
            }
            let Some(steps) = joined
                .steps
                .iter()
                .zip(&sliced)
                .map(|(one, other)| one.intersection(other))
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            joined.steps = steps;
            // Only two proofs at the same depth give the child's own
            // `all_valid`. Each test also supplies its validity separately.
            let candidate = if all_slice && all_child && slice.steps.len() == child.steps.len() {
                Fact::AllValid(joined)
            } else {
                Fact::ChildAdmitted(joined)
            };
            if !candidates.contains(&candidate) {
                candidates.push(candidate);
            }
        }
    }
    candidates
}

/// What holds where `paths` meet: each fact that all of them have (ERR-3,
/// ERR-12), and of a binding's structs, with `within` as GEN-3e's relation,
/// EXPR-34's: "the struct that one of them has proved and each other has proved
/// too, as that struct or as one that inherits from it." The closest of a
/// binding comes last. Of two that are apart the rule names neither.
/// `one_child` tells whether two paths can name one child in an instance.
fn facts_met(
    within: &dyn Fn(&Type, &Type) -> bool,
    one_child: &dyn Fn(&ChildPath, &ChildPath) -> bool,
    entry_gives: &EntryGives<'_>,
    paths: &[&[Fact]],
) -> Vec<Fact> {
    let gives = |found: &Fact, fact: &Fact| match (found, fact) {
        (Fact::Struct(at, found), Fact::Struct(local, ty)) => at == local && within(found, ty),
        (
            _,
            Fact::DeferredChildGuard {
                pack,
                key,
                path,
                proof,
            },
        ) => gives_deferred_child(entry_gives, found, *pack, key.as_ref(), path, *proof),
        (Fact::ChildValid(parent), Fact::ChildValid(child))
            if parent.entry.is_some()
                && child.entry.is_some()
                && parent.steps.is_empty()
                && child.steps.is_empty() =>
        {
            parent.input == child.input
                && entry_gives(child.input, parent.entry.as_ref(), child.entry.as_ref())
        }
        (
            Fact::ChildValid(guard) | Fact::ChildAdmitted(guard),
            Fact::ChildValid(child) | Fact::ChildAdmitted(child),
        )
        | (Fact::AllValid(guard), Fact::AllValid(child))
            if gives_sliced(one_child, guard, child) =>
        {
            true
        }
        (Fact::AllValid(guard), Fact::ChildValid(child) | Fact::ChildAdmitted(child))
            if child.steps.last().is_some_and(|last| {
                // The child is in the collection both guards name.
                let mut guard = guard.clone();
                guard.steps.push(last.clone());
                gives_sliced(one_child, &guard, child)
            }) =>
        {
            true
        }
        // GEN-7a: keep the fixed selector and typed path when an
        // alternative's constant parameter could select that same entry.
        (
            Fact::ChildValid(guard) | Fact::ChildAdmitted(guard),
            Fact::ChildValid(child) | Fact::ChildAdmitted(child),
        ) if matches!(guard.entry, Some(EntryKey::Parameter(_)))
            && child.entry.is_some()
            && !matches!(child.entry, Some(EntryKey::Parameter(_)))
            && guard.input == child.input
            && guard.steps == child.steps =>
        {
            true
        }
        // TIME-1: `all_valid` of an entry that waits admits each child of it.
        (
            Fact::DeferredPackGuard {
                pack,
                all_valid: true,
            },
            Fact::ChildValid(child) | Fact::ChildAdmitted(child),
        ) if child.steps.len() == 1 => *pack == child.input && child.entry.is_some(),
        // GEN-7a: keep the fixed constraint when an unresolved alternative
        // may admit the same whole entry. A fitted join compares real keys.
        (Fact::DeferredPackGuard { pack, .. }, Fact::ChildValid(child))
        | (
            Fact::DeferredPackGuard {
                pack,
                all_valid: true,
            },
            Fact::AllValid(child),
        ) => *pack == child.input && child.entry.is_some() && child.steps.is_empty(),
        (Fact::ChildValid(known), Fact::ChildAdmitted(child)) => known == child,
        // TIME-1: the fitted path must have the very same parent.
        (Fact::AllValid(parent), Fact::ChildValid(child) | Fact::ChildAdmitted(child)) => {
            parent.input == child.input
                && parent.entry == child.entry
                && child
                    .steps
                    .split_last()
                    .is_some_and(|(_, steps)| steps == parent.steps)
        }
        _ => found == fact,
    };
    let mut met: Vec<&Fact> = Vec::new();
    let mut candidates = deferred_children_at_fixed_entries(paths);
    candidates.extend(sliced_children(paths));
    for fact in paths.iter().copied().flatten().chain(&candidates) {
        let on_each = |path: &&[Fact]| path.iter().any(|found| gives(found, fact));
        if !met.contains(&fact) && paths.iter().all(on_each) {
            met.push(fact);
        }
    }
    let apart = |one: &Fact, other: &Fact| {
        matches!((one, other), (Fact::Struct(at, _), Fact::Struct(local, _)) if at == local)
            && !gives(one, other)
            && !gives(other, one)
    };
    let mut kept = met.clone();
    kept.retain(|fact| !met.iter().any(|other| apart(fact, other)));
    // The structs of a binding are now one line of parents.
    kept.sort_by_key(|fact| met.iter().filter(|above| gives(fact, above)).count());
    // ERR-14: a parent guard admits each child that exists. Only a
    // proof about the child itself on every branch establishes presence.
    kept.into_iter()
        .map(|fact| match fact {
            Fact::ChildValid(child)
                if !child.steps.is_empty() && paths.iter().any(|branch| !branch.contains(fact)) =>
            {
                Fact::ChildAdmitted(child.clone())
            }
            _ => fact.clone(),
        })
        .collect()
}

/// The type of an endpoint read in a hook. An atomic holds its entire
/// value (TYPE-9), and a window reads as the list it holds (TYPE-11).
/// An omission mark on these inputs adds no null payload (TYPE-14).
pub(super) fn hook_payload_type(ty: &Type) -> Type {
    match ty.omission_removed() {
        Type::Atomic(payload) => payload.as_ref().clone(),
        window @ Type::RollingWindow { .. } => window_value(window),
        under => under.clone(),
    }
}

/// TYPE-4, TYPE-5, TYPE-9: what an ordinary value given to a
/// struct field of type `ty` is held to. An `atomic<V>` field holds an
/// ordinary value of `V` (so `atomic<W?>` holds `W?`, including `null`),
/// and an optional `atomic<V>?` field holds `V?`.
pub(super) fn field_value_type(ty: &Type) -> Type {
    match ty {
        Type::Atomic(payload) => payload.without_key_parts(),
        Type::Nullable(inner) => match inner.as_ref() {
            Type::Atomic(payload) => nullable(payload.without_key_parts()),
            _ => ty.clone(),
        },
        _ => ty.clone(),
    }
}

/// True when `ty` is an `atomic<...>` field type, bare or optional.
pub(super) fn is_atomic_field(ty: &Type) -> bool {
    matches!(ty, Type::Atomic(_))
        || matches!(ty, Type::Nullable(inner) if matches!(inner.as_ref(), Type::Atomic(_)))
}

/// The type of a window's value, `window` being a `rolling_window<V, ...>`;
/// any other type as it is. TYPE-11: "That value, read in a hook or given
/// to a lifted helper (FN-12), is a `list<V>` of the values held, oldest
/// first".
pub(super) fn window_value(window: &Type) -> Type {
    match window {
        Type::RollingWindow { value, .. } => Type::List {
            element: value.clone(),
            size: None,
        },
        other => other.clone(),
    }
}

/// True where `value` reads what an endpoint published in the cycle,
/// `delta_value` of an input, of `out` or of a child, or what a window
/// lost in it, core's `removed_value`: each takes its form from its place
/// (ERR-14).
pub(super) fn reads_cycle(program: &Program, value: &Expr) -> bool {
    if reads_delta(value) {
        return true;
    }
    match &value.kind {
        ExprKind::Call {
            callee:
                Callee::Function {
                    module,
                    declaration,
                    ..
                },
            ..
        } => removes(program, (*module, *declaration)),
        _ => false,
    }
}

/// True for `delta_value`, whose nullable form is admitted even for a
/// duration window. `removed_value` remains result-only (TYPE-11).
fn reads_delta(value: &Expr) -> bool {
    matches!(
        value.kind,
        ExprKind::Endpoint {
            operation: EndpointOperation::DeltaValue,
            ..
        } | ExprKind::ChildEndpoint {
            operation: EndpointOperation::DeltaValue,
            ..
        } | ExprKind::PackedEndpoint {
            operation: EndpointOperation::DeltaValue,
            ..
        }
    )
}

/// FN-17c, CTRL-10: a nullable place with an unknown payload supplies
/// no evidence for T. TYPE-14: point to the literal when one is written.
pub(super) fn null_site(value: &Expr, implicit: bool) -> Option<Location> {
    /// A returning branch contributes no value. Stop at any other value,
    /// and at a branch that ends with none, which is reported (CTRL-10).
    fn only_null(value: &Expr, implicit: bool, at: &mut Option<Location>) -> bool {
        match &value.kind {
            ExprKind::Literal(Value::Null) => {
                at.get_or_insert(value.at);
                true
            }
            // CTRL-5: a tail after a `return` is not the block's value.
            ExprKind::Block { returns: true, .. } => true,
            ExprKind::Block {
                value: Some(tail), ..
            } => only_null(tail, implicit, at),
            ExprKind::Block { value: None, .. } => false,
            ExprKind::If {
                then, otherwise, ..
            } => {
                if !only_null(then, implicit, at) {
                    return false;
                }
                if let Some(otherwise) = otherwise {
                    return only_null(otherwise, implicit, at);
                }
                if implicit {
                    at.get_or_insert(value.at);
                }
                true
            }
            _ => false,
        }
    }
    if !not_null(Some(&value.ty)).is_some_and(Type::is_untold) {
        return None;
    }
    let mut at = None;
    only_null(value, implicit, &mut at).then_some(at).flatten()
}

/// CTRL-10: in an explicit `return if ...`, a returning branch gives
/// no value and the missing else gives null on the false path.
pub(super) fn null_alone(value: &Expr) -> Option<Location> {
    null_site(value, true)
}

/// CTRL-5, CTRL-10: whether every path through `value` returns from the
/// function, so that it gives no value and says nothing of a type.
pub(super) fn only_returns(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Block { returns, .. } => *returns,
        ExprKind::If {
            then,
            otherwise: Some(otherwise),
            ..
        } => only_returns(then) && only_returns(otherwise),
        _ => false,
    }
}

/// FN-17c, TYPE-14: the null returns of one callback. The walk visits
/// an outer return before its branches, so compare literal positions
/// within the body and use an implicit null only as a fallback.
#[derive(Default)]
pub(super) struct NullReturns {
    literal: Option<Location>,
    fallback: Option<Location>,
}

impl NullReturns {
    /// Record a return that gives only null and say whether it did.
    pub(super) fn record(&mut self, value: &Expr) -> bool {
        let Some(at) = null_alone(value) else {
            return false;
        };
        self.fallback.get_or_insert(at);
        if let Some(literal) = null_site(value, false)
            && self.literal.is_none_or(|first| literal.span < first.span)
        {
            self.literal = Some(literal);
        }
        true
    }

    /// The site to report if these returns supply no payload type.
    pub(super) fn site(&self) -> Option<Location> {
        self.literal.or(self.fallback)
    }
}

/// TYPE-14: a `null`, at `at`, "rejects where nothing gives it" a type.
pub(super) fn null_context(at: Location) -> Diagnostic {
    error(
        Category::Type,
        codes::NULL_CONTEXT,
        at,
        "`null` has the type its place expects, and nothing here gives one: write the type"
            .to_string(),
        "TYPE-14",
    )
}

/// GEN-8, TYPE-7, TYPE-14, EXPR-9, ERR-2: whether `report` says that a value
/// lacks a type which its place could have given.
pub(super) fn lacks_place(report: &Diagnostic) -> bool {
    [
        codes::GENERIC_UNRESOLVED,
        codes::NULL_CONTEXT,
        codes::ENUM_CONTEXT,
        codes::SEQUENCE_CONTEXT,
        codes::RESULT_CONTEXT_TYPE,
    ]
    .contains(&report.code.as_str())
}

/// `T?` for a `T`; a type that is nullable already, or not known, as it
/// is. `any` holds no null of its own, so its nullable is `any?` (TYPE-8,
/// TYPE-14).
pub(super) fn nullable(ty: Type) -> Type {
    match ty {
        Type::Unknown | Type::Hole | Type::Nullable(_) => ty,
        other => Type::Nullable(Box::new(other)),
    }
}

/// TYPE-16: the W that a delta of `atomic<W?>` takes whole.
fn atomic_delta_payload(of: &Type) -> Option<&Type> {
    if let Type::Atomic(inner) = of
        && let Type::Nullable(payload) = inner.as_ref()
    {
        Some(payload)
    } else {
        None
    }
}

/// GEN-2b, GEN-2e, TYPE-16: a constructor or named result takes its
/// arguments from the struct that the place accepts whole.
pub(super) fn named_place(place: &Type) -> &Type {
    let place = not_null(Some(place)).unwrap_or(place);
    match place {
        Type::Delta(of) => atomic_delta_payload(of).unwrap_or(place),
        _ => place,
    }
}

/// TYPE-16: a contextual literal in a nullable delta is read as the
/// non-null delta. An atomic payload publishes the value itself. One in a
/// tuple's delta is its `updated` (TYPE-16d).
pub(super) fn delta_payload(ty: &Type) -> Option<Type> {
    let Type::Delta(of) = ty else { return None };
    match of.as_ref() {
        Type::Nullable(payload) => Some(Type::delta((**payload).clone())),
        Type::Atomic(_) => atomic_delta_payload(of).cloned(),
        Type::Tuple(positions) => Some(Type::updated_positions(positions)),
        _ => None,
    }
}

/// The type that something written out at `place` is read as: a `?` around it
/// left out, and the payload of a delta that takes what is written (TYPE-14,
/// TYPE-16). GEN-5h.2 counts a literal at any depth, so also under such a
/// delta.
pub(super) fn written_place(place: &Type) -> Type {
    match place {
        Type::Nullable(inner) => written_place(inner),
        _ => delta_payload(place).map_or_else(|| place.clone(), |payload| written_place(&payload)),
    }
}

/// The tuple's delta that a tuple of the type `ty` is widened to where
/// `expected` is, the delta of that tuple or of its nullable, under a `?` or
/// not (TYPE-16d, GEN-5d).
pub(super) fn tuple_delta(expected: &Type, ty: &Type) -> Option<Type> {
    if !matches!(ty, Type::Tuple(_)) {
        return None;
    }
    match expected {
        Type::Nullable(inner) => tuple_delta(inner, ty),
        Type::Delta(of) => match &**of {
            Type::Nullable(payload) => tuple_delta(&Type::delta((**payload).clone()), ty),
            Type::Tuple(positions) if agree(&Type::updated_positions(positions), ty) => {
                Some(expected.clone())
            }
            _ => None,
        },
        _ => None,
    }
}

/// `value` where the place expects `expected`: a tuple that widens to a
/// tuple's delta is written as that delta, with the tuple as its `updated`
/// and nothing removed, so that no later stage compares types to find the
/// widening (TYPE-16d).
pub(super) fn as_tuple_delta(value: Expr, expected: &Type) -> Expr {
    let Some(ty) = tuple_delta(expected, &value.ty) else {
        return value;
    };
    let at = value.at;
    Expr {
        kind: ExprKind::Delta {
            arguments: vec![Operand {
                parameter: Some(0),
                pack: None,
                value,
            }],
        },
        ty,
        at,
        category: ValueCategory::Unsettled,
        widened: false,
    }
}

/// `actual`, the type `value` was read with where nothing was expected of
/// it, as the collection that `pattern` makes of what is written out, at any
/// depth: `[1, 2]` for a `set<T>` is a `set<i64>`, and `["a": 1]` for a
/// `dict<K, V>` a `dict<str, i64>`. EXPR-9: the type of a parameter or a
/// field selects the collection "whether or not its element types are bound
/// ... The entries say what `T`, `K` and `V` are, as a list's do (GEN-2)".
/// What this says is held to the place when the value is read again there.
pub(super) fn collected(pattern: &Type, value: &Expr, actual: Type) -> Type {
    // Entries or branches share one type. An empty sequence can select
    // a collection without supplying the shape of its nested entries.
    fn each<'e>(pattern: &Type, entries: impl Iterator<Item = &'e Expr>, ty: Type) -> Type {
        let selects = |part: &Type| matches!(part, Type::Set(_) | Type::Dict { .. });
        if !pattern.any_part(&selects, &|_| false) {
            return ty;
        }
        entries.fold(ty, |ty, entry| collected(pattern, entry, ty))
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
            ExprKind::Sequence(entries),
            Type::List { element, .. } | Type::Set(element),
        ) => Type::Set(Box::new(each(pattern, entries.iter(), *element))),
        (
            Type::List {
                element: pattern, ..
            },
            ExprKind::Sequence(entries),
            Type::List { element, size },
        ) => Type::list(each(pattern, entries.iter(), *element), size),
        // Pairs are read as a list's abbreviated tuples.
        (Type::Dict { .. }, ExprKind::Sequence(_), Type::List { element, size }) => {
            match *element {
                Type::Tuple(sides) if sides.len() == 2 => {
                    let [first, second] =
                        <[Type; 2]>::try_from(sides).unwrap_or([Type::Unknown, Type::Unknown]);
                    collected(pattern, value, dictionary(first, second))
                }
                element => Type::list(element, size),
            }
        }
        (
            Type::Dict { key, value },
            ExprKind::Sequence(entries),
            Type::Dict {
                key: first,
                value: second,
            },
        ) => {
            let pair = |side: usize| {
                entries.iter().filter_map(move |entry| match &entry.kind {
                    ExprKind::Tuple(sides) => sides.get(side),
                    _ => None,
                })
            };
            dictionary(each(key, pair(0), *first), each(value, pair(1), *second))
        }
        (
            Type::Dict { key, value },
            ExprKind::Pairs(entries),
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
            ExprKind::Block {
                value: Some(value), ..
            },
            actual,
        ) => collected(pattern, value, actual),
        (
            _,
            ExprKind::If {
                then, otherwise, ..
            },
            actual,
        ) => each(
            pattern,
            std::iter::once(&**then).chain(otherwise.as_deref()),
            actual,
        ),
        (Type::Tuple(patterns), ExprKind::Tuple(entries), Type::Tuple(actuals))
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

/// True when a type is known all the way down: no part of it is
/// `Type::Unknown` or `Type::Hole`.
pub(super) fn whole(ty: &Type) -> bool {
    !ty.any_part(&|part| matches!(part, Type::Unknown | Type::Hole), &|_| {
        false
    })
}

/// ERR-9: only a missing type, reported or yet to be inferred, suppresses
/// further checking.
pub(super) fn open(ty: &Type) -> bool {
    matches!(ty, Type::Unknown | Type::Hole)
}

/// EXPR-5, EXPR-9, ERR-2: public places that type literal entries or
/// a result payload, including when an instance supplies their types.
pub(super) fn aggregate_pattern(pattern: &Type) -> bool {
    matches!(
        not_null(Some(pattern)),
        Some(
            Type::List { .. }
                | Type::Set(_)
                | Type::Dict { .. }
                | Type::Tuple(_)
                | Type::Result { .. }
        )
    )
}

/// GEN-5g: an any slot leaves the entry type to the candidate.
pub(super) fn has_any_slot(pattern: &Type) -> bool {
    let any = |ty: &Type| matches!(ty, Type::Scalar(Scalar::Any));
    pattern.any_part(&any, &|_| false)
}

/// TYPE-8, EXPR-5: a box gives a literal or call no payload type to infer.
pub(super) fn no_context(ty: &Type) -> bool {
    matches!(ty, Type::Unknown | Type::Hole | Type::Scalar(Scalar::Any))
}

/// True when an `i64` is widened in a place that expects `expected`: an
/// `f64`, or an `f64?`.
pub(super) fn accepts_float(expected: &Type) -> bool {
    match expected {
        Type::Scalar(Scalar::F64) => true,
        Type::Nullable(inner) => accepts_float(inner),
        // TYPE-16: an `f64` is a value where a `delta<f64?>` is
        // expected.
        Type::Delta(of) => matches!(&**of, Type::Nullable(payload) if accepts_float(payload)),
        _ => false,
    }
}

/// EXPR-5: "An integer literal is an `f64` where one is expected." True
/// when an expression is one, under a minus or not.
pub(super) fn is_integer_literal(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Literal(Value::Int(_)) => true,
        // `-1`, as it is written or as the call of core's `neg_` it
        // stands for.
        _ => negated(value).is_some_and(is_integer_literal),
    }
}

/// True for the call a symbol stands for where it is core's own and
/// nothing more: of a candidate the operator's own module declares,
/// with no argument beside its `operands` operands. What a module's own
/// candidate computes, or a call given an option as an argument, is not
/// known to this pass. An option that is a generic value parameter is
/// no argument: it selects the candidate, a division's `zero` say, and
/// what that computes is core's.
///
/// A symbol recorded as it is written, an [`ExprKind::Unary`] or an
/// [`ExprKind::Binary`], is core's own.
fn is_plain(kind: &ExprKind, operands: usize) -> bool {
    match kind {
        ExprKind::Call {
            callee: Callee::Candidate {
                operator, module, ..
            },
            arguments,
            ..
        } => operator.0 == *module && arguments.len() == operands,
        ExprKind::Call { .. } => false,
        _ => true,
    }
}

/// The operand of a minus that is core's negation: `-value` as it is
/// written, or the plain call of `neg_` it stands for (see
/// [`is_plain`]).
pub(super) fn negated(value: &Expr) -> Option<&Expr> {
    match value.kind.unary() {
        Some((UnaryOperator::Negate, operand)) if is_plain(&value.kind, 1) => Some(operand),
        _ => None,
    }
}

/// The operator and operands of a symbol between two that is core's
/// arithmetic: as it is written, or the plain call it stands for (see
/// [`is_plain`]).
pub(super) fn arithmetic(value: &Expr) -> Option<(BinaryOperator, &Expr, &Expr)> {
    value.kind.binary().filter(|_| is_plain(&value.kind, 2))
}

/// True when two named types refer to one declaration, whatever their
/// generic arguments.
pub(super) fn same_declaration(left: &Type, right: &Type) -> bool {
    match (left, right) {
        (
            Type::Named {
                module,
                declaration,
                ..
            },
            Type::Named {
                module: other_module,
                declaration: other_declaration,
                ..
            },
        ) => (module, declaration) == (other_module, other_declaration),
        _ => false,
    }
}

/// The type a value that is not `null` is expected to have: of `T?`,
/// `T` (TYPE-14: "either a T or null").
pub(super) fn not_null(expected: Option<&Type>) -> Option<&Type> {
    match expected {
        Some(Type::Nullable(inner)) => not_null(Some(inner)),
        other => other,
    }
}

/// Whether `ty` is a list of no size, or a `T?` of one.
pub(super) fn unsized_list(ty: &Type) -> bool {
    matches!(not_null(Some(ty)), Some(Type::List { size: None, .. }))
}

/// TYPE-10: true when `actual` supplies an unsized list at a position
/// where `pattern` requires a sized list (`list<T, N>`).
pub(super) fn unsized_at_sized_pattern(pattern: &Type, actual: &Type) -> bool {
    match (pattern, actual) {
        (
            Type::List {
                element: expected_element,
                size: Some(expected_size),
            },
            Type::List {
                element: actual_element,
                size: actual_size,
            },
        ) if !matches!(expected_size.value, ConstantValue::Unbounded) => {
            actual_size
                .as_ref()
                .is_none_or(|size| matches!(size.value, ConstantValue::Unbounded))
                || unsized_at_sized_pattern(expected_element, actual_element)
        }
        (
            Type::List {
                element: expected_element,
                size: None,
            },
            Type::List {
                element: actual_element,
                ..
            },
        ) => unsized_at_sized_pattern(expected_element, actual_element),
        (Type::Nullable(expected), Type::Nullable(actual)) => {
            unsized_at_sized_pattern(expected, actual)
        }
        (Type::Nullable(expected), actual) => unsized_at_sized_pattern(expected, actual),
        (Type::Tuple(expected), Type::Tuple(actual)) if expected.len() == actual.len() => expected
            .iter()
            .zip(actual)
            .any(|(expected, actual)| unsized_at_sized_pattern(expected, actual)),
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
        ) if (module, declaration) == (actual_module, actual_declaration) => arguments
            .iter()
            .zip(actual_arguments)
            .any(|pair| match pair {
                (Argument::Type(expected), Argument::Type(actual)) => {
                    unsized_at_sized_pattern(expected, actual)
                }
                _ => false,
            }),
        (
            Type::Dict { key, value },
            Type::Dict {
                key: actual_key,
                value: actual_value,
            },
        ) => {
            unsized_at_sized_pattern(key, actual_key)
                || unsized_at_sized_pattern(value, actual_value)
        }
        (Type::Set(expected), Type::Set(actual))
        | (Type::Endpoint(expected), Type::Endpoint(actual))
        | (Type::Atomic(expected), Type::Atomic(actual))
        | (Type::Delta(expected), Type::Delta(actual))
        | (
            Type::RollingWindow {
                value: expected, ..
            },
            Type::RollingWindow { value: actual, .. },
        ) => unsized_at_sized_pattern(expected, actual),
        (
            Type::Result { value, error },
            Type::Result {
                value: actual_value,
                error: actual_error,
            },
        ) => {
            unsized_at_sized_pattern(value, actual_value)
                || unsized_at_sized_pattern(error, actual_error)
        }
        (Type::Trace { cell: expected, .. }, Type::Trace { cell: actual, .. }) => match &**actual {
            Type::Delta(of) if !matches!(&**expected, Type::Delta(_)) => {
                unsized_at_sized_pattern(expected, of)
            }
            _ => unsized_at_sized_pattern(expected, actual),
        },
        (Type::Atomic(expected), actual)
            if !matches!(Type::atomic(actual.clone()), Type::Atomic(_)) =>
        {
            unsized_at_sized_pattern(expected, actual)
        }
        _ => false,
    }
}

/// What differs between two types that print the same, for a note. A message
/// writes a declared type by its name alone, and a constant with no known
/// value as the source does (TYPE-18), so two of either can read alike.
/// `None` where the types already print apart, or neither is the cause.
fn told_apart(program: &Program, actual: &Type, expected: &Type) -> Option<String> {
    if actual.to_string() != expected.to_string() {
        return None;
    }
    let (mut one, mut other) = (TypeParts::default(), TypeParts::default());
    one.add_type(actual);
    other.add_type(expected);
    let declaration = |(module, declaration): (usize, usize)| {
        let unit = &program.modules[module];
        let declared = &unit.declarations[declaration];
        let qualified = unit.qualified_declaration_name(&declared.name, declared.test_owner);
        (&declared.name, qualified)
    };
    let declared = (one.declared.iter().zip(&other.declared))
        .filter(|(one, other)| one != other)
        .map(|(one, other)| (declaration(*one), declaration(*other)))
        .find(|((name, _), (other_name, _))| name == other_name)
        .map(|((name, one), (_, other))| {
            format!("`{name}` is `{one}` in the first type and `{other}` in the second")
        });
    declared.or_else(|| {
        // Two constants of no known value are not equal, even written alike.
        let unvalued = |constant: &Constant| constant.value.canonical_spelling().is_none();
        (one.constants.iter().zip(&other.constants))
            .find(|(one, other)| one != other && unvalued(one) && unvalued(other))
            .map(|(one, _)| {
                format!(
                    "the value of `{one}` is not known here, so the two types are not known to \
                     be the same"
                )
            })
    })
}

/// The parts of a type that can print alike and differ, at any depth, in the
/// order the type has them ([`told_apart`]).
#[derive(Default)]
struct TypeParts {
    /// What a named type or an enum's member is declared as: its module and
    /// its position there.
    declared: Vec<(usize, usize)>,
    /// Each size and constant argument.
    constants: Vec<Constant>,
}

impl TypeParts {
    fn add_type(&mut self, ty: &Type) {
        // `any_part` takes `Fn` closures, so they fill a cell.
        let parts = std::cell::RefCell::new(self);
        ty.any_part(
            &|part| {
                if let Type::Named {
                    module,
                    declaration,
                    ..
                } = part
                {
                    parts.borrow_mut().declared.push((*module, *declaration));
                }
                false
            },
            &|constant| {
                let mut parts = parts.borrow_mut();
                parts.constants.push(constant.clone());
                parts.add_value(&constant.value);
                false
            },
        );
    }

    /// The types and the enum members that a constant's value holds.
    fn add_value(&mut self, value: &ConstantValue) {
        match value {
            ConstantValue::Type(ty) => self.add_type(ty),
            ConstantValue::Member(member) => {
                self.declared
                    .extend(member.of.as_ref().map(|of| of.declared));
            }
            ConstantValue::Boxed(_, value, _) => self.add_value(value),
            ConstantValue::Struct(ty, fields) => {
                self.add_type(ty);
                for (_, value) in fields {
                    self.add_value(value);
                }
            }
            ConstantValue::List(values)
            | ConstantValue::Tuple(values)
            | ConstantValue::Set(values, _)
            | ConstantValue::Dict(values, _) => {
                for value in values {
                    self.add_value(value);
                }
            }
            _ => {}
        }
    }
}

/// For diagnostics, render a list size spelled `unbounded` from an
/// in-scope integer constant as its numeric value so it is not
/// confused with the unsized `list<T, unbounded>` spelling (TYPE-10,
/// LEX-10).
pub(super) fn display_sized_type(ty: &Type) -> Cow<'_, Type> {
    let has_named_unbounded = |constant: &Constant| {
        constant.text == "unbounded" && matches!(constant.value, ConstantValue::Int(_))
    };
    if !ty.any_part(&|_| false, &has_named_unbounded) {
        return Cow::Borrowed(ty);
    }
    Cow::Owned(rewrite_named_unbounded_sizes(ty))
}

fn rewrite_named_unbounded_sizes(ty: &Type) -> Type {
    match ty {
        Type::List { element, size } => Type::List {
            element: Box::new(rewrite_named_unbounded_sizes(element)),
            size: size.as_ref().map(|constant| match constant.value {
                ConstantValue::Int(n) if constant.text == "unbounded" => Constant {
                    text: n.to_string(),
                    value: ConstantValue::Int(n),
                },
                _ => constant.clone(),
            }),
        },
        Type::Named {
            widths,
            name,
            module,
            declaration,
            arguments,
            kind,
        } => Type::Named {
            widths: widths.clone(),
            name: name.clone(),
            module: *module,
            declaration: *declaration,
            arguments: arguments
                .iter()
                .map(|argument| match argument {
                    Argument::Type(inner) => Argument::Type(rewrite_named_unbounded_sizes(inner)),
                    other => other.clone(),
                })
                .collect(),
            kind: *kind,
        },
        Type::Tuple(elements) => {
            Type::Tuple(elements.iter().map(rewrite_named_unbounded_sizes).collect())
        }
        Type::Set(inner) => Type::Set(Box::new(rewrite_named_unbounded_sizes(inner))),
        Type::Endpoint(inner) => Type::Endpoint(Box::new(rewrite_named_unbounded_sizes(inner))),
        Type::Atomic(inner) => Type::Atomic(Box::new(rewrite_named_unbounded_sizes(inner))),
        Type::Delta(inner) => Type::Delta(Box::new(rewrite_named_unbounded_sizes(inner))),
        Type::Nullable(inner) => Type::Nullable(Box::new(rewrite_named_unbounded_sizes(inner))),
        Type::Dict { key, value } => Type::Dict {
            key: Box::new(rewrite_named_unbounded_sizes(key)),
            value: Box::new(rewrite_named_unbounded_sizes(value)),
        },
        Type::RollingWindow {
            value,
            maximum,
            minimum,
        } => Type::RollingWindow {
            value: Box::new(rewrite_named_unbounded_sizes(value)),
            maximum: maximum.clone(),
            minimum: minimum.clone(),
        },
        Type::Result { value, error } => Type::Result {
            value: Box::new(rewrite_named_unbounded_sizes(value)),
            error: Box::new(rewrite_named_unbounded_sizes(error)),
        },
        Type::Trace { cell, style } => Type::Trace {
            cell: Box::new(rewrite_named_unbounded_sizes(cell)),
            style: *style,
        },
        _ => ty.clone(),
    }
}

impl<'a> Typer<'a> {
    /// The one type the values of two branches have, with nothing
    /// expected of them: the type of both; the wider of a `T` and a
    /// `T?`; or the float branch's type for integer literal tails
    /// beside an `f64` or `f64?` (EXPR-5). Two types are reported at
    /// the second branch.
    pub(super) fn one_type(&mut self, then: &mut Expr, other: &mut Expr) -> Type {
        let (first, second) = (then.ty.clone(), other.ty.clone());
        // TYPE-14: keep the wider `any?` before considering boxing (TYPE-8).
        let any = Type::Scalar(Scalar::Any);
        if first == any && second == any {
            return any;
        }
        if first == any && second == nullable(any.clone()) {
            widen_tail(self.env.program, then, &second);
            return second;
        }
        if second == any && first == nullable(any) {
            widen_tail(self.env.program, other, &first);
            return first;
        }
        if open(&first) || open(&second) {
            // ERR-9: a branch that was reported says so of the whole.
            return if first == Type::Unknown || second == Type::Unknown {
                Type::Unknown
            } else {
                Type::Hole
            };
        }
        // CTRL-10, TYPE-8: an inferred box needs the same conversion
        // as a declared one, including a whole nullable on the other arm.
        if first == Type::Scalar(Scalar::Any) {
            *other = self.fit_input(other.clone(), &first, "the conditional's result");
            return first;
        }
        if second == Type::Scalar(Scalar::Any) {
            *then = self.fit_input(then.clone(), &second, "the conditional's result");
            return second;
        }
        if agree(&first, &second) || self.admits(&first, &second) {
            widen_tail(self.env.program, other, &first);
            return first;
        }
        if self.admits(&second, &first) {
            widen_tail(self.env.program, then, &second);
            return second;
        }
        if let Some(ty) = fit_float_arms(self.env.program, then, other)
            .or_else(|| fit_float_arms(self.env.program, other, then))
        {
            return ty;
        }
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::TYPE_MISMATCH,
            other.at,
            format!("this branch is `{second}`, and the other is `{first}`"),
            self.conditional_rule(),
        ));
        first
    }

    /// The rule that says what an `if` is where this one stands:
    /// CTRL-13 in a graph, CTRL-10 in a value function and a hook.
    pub(super) fn conditional_rule(&self) -> &'static str {
        if self.modes.graph() {
            "CTRL-13"
        } else {
            "CTRL-10"
        }
    }
}

/// TYPE-14: marks the value a branch ends in as widened to `ty`, looking
/// through the blocks that hold it.
///
/// Each block on the way is marked too: a selection reads a branch
/// through one block less than the branch is written in.
pub(super) fn widen_tail(program: &Program, branch: &mut Expr, ty: &Type) {
    // TYPE-16d: a tuple beside the delta it widens to becomes that delta.
    if let Some(delta) = tuple_delta(ty, &branch.ty) {
        if let ExprKind::Block {
            value: Some(tail), ..
        } = &mut branch.kind
        {
            widen_tail(program, tail, ty);
            branch.ty = delta;
        } else {
            *branch = as_tuple_delta(branch.clone(), ty);
        }
    }
    mark_widened(program, branch, ty);
    if let ExprKind::Block {
        value: Some(tail), ..
    } = &mut branch.kind
    {
        widen_tail(program, tail, ty);
    }
}

/// CTRL-10, EXPR-5: reconcile a float arm with integer literal tails,
/// keeping the common type nullable if either arm can be null.
fn fit_float_arms(program: &Program, float: &mut Expr, integer: &mut Expr) -> Option<Type> {
    if not_null(Some(&float.ty)) != Some(&Type::Scalar(Scalar::F64)) {
        return None;
    }
    let mut widened = float_branch(program, integer)?;
    let ty = if matches!(widened.ty, Type::Nullable(_)) {
        widened.ty.clone()
    } else {
        float.ty.clone()
    };
    widen_tail(program, float, &ty);
    widen_tail(program, &mut widened, &ty);
    *integer = widened;
    Some(ty)
}

/// EXPR-5, TYPE-14: every non-null tail must be an integer literal.
/// An explicit null keeps the same path as an omitted else.
///
/// It looks at the value tails alone and copies nothing: the returns of an
/// anonymous function are each compared with the ones before.
pub(super) fn may_be_float(branch: &Expr) -> bool {
    if not_null(Some(&branch.ty)) != Some(&Type::Scalar(Scalar::I64)) {
        return false;
    }
    match &branch.kind {
        ExprKind::Block {
            value: Some(value), ..
        } => may_be_float(value),
        ExprKind::If {
            then,
            otherwise,
            inference,
            ..
        } if otherwise.is_none() || *inference != IfInference::None => {
            (*inference == IfInference::Otherwise || may_be_float(then))
                && (*inference == IfInference::Then
                    || otherwise.as_deref().is_none_or(may_be_float))
        }
        ExprKind::Literal(Value::Null) => true,
        _ => is_integer_literal(branch),
    }
}

/// CTRL-10, EXPR-5: widen the integer literals at a branch's value
/// tails. Build a replacement only when all value paths can widen
/// ([`may_be_float`]).
fn float_branch(program: &Program, branch: &Expr) -> Option<Expr> {
    may_be_float(branch).then(|| widened_branch(program, branch))
}

/// `branch`, which [`may_be_float`], with its value tails widened.
fn widened_branch(program: &Program, branch: &Expr) -> Expr {
    let float = Type::Scalar(Scalar::F64);
    let ty = if matches!(branch.ty, Type::Nullable(_)) {
        nullable(float)
    } else {
        float
    };
    let widen_arm = |arm: &Expr| {
        let mut widened = widened_branch(program, arm);
        widen_tail(program, &mut widened, &ty);
        Box::new(widened)
    };
    let kind = match &branch.kind {
        ExprKind::Block {
            statements,
            value: Some(value),
            returns,
        } => ExprKind::Block {
            statements: statements.clone(),
            value: Some(Box::new(widened_branch(program, value))),
            returns: *returns,
        },
        ExprKind::If {
            condition,
            then,
            otherwise,
            inference,
        } => ExprKind::If {
            condition: condition.clone(),
            then: if *inference == IfInference::Otherwise {
                then.clone()
            } else {
                widen_arm(then)
            },
            otherwise: match otherwise {
                Some(otherwise) if *inference != IfInference::Then => Some(widen_arm(otherwise)),
                other => other.clone(),
            },
            inference: *inference,
        },
        ExprKind::Literal(Value::Null) => ExprKind::Literal(Value::Null),
        _ => ExprKind::Widen(Box::new(branch.clone())),
    };
    Expr {
        kind,
        ty,
        at: branch.at,
        category: branch.category,
        widened: false,
    }
}

impl<'a> Typer<'a> {
    /// `.member` (TYPE-7): "names a member of the enum type its
    /// position expects and rejects where none is."
    pub(super) fn implied_member(
        &mut self,
        node: Written<'_>,
        expected: Option<&Type>,
    ) -> (ExprKind, Type) {
        let Some(name) = walk::tokens(node.body(), node.used).last() else {
            return (ExprKind::Unread, Type::Unknown);
        };
        match not_null(expected) {
            Some(Type::Named {
                module,
                declaration,
                ..
            }) if self.env.program.modules[*module].declarations[*declaration].kind
                == DeclarationKind::Enum =>
            {
                self.enum_member(name, *module, *declaration)
            }
            // What the place expects is not known.
            Some(expected) if open(expected) => (ExprKind::Unread, expected.clone()),
            expected => {
                let place = match expected {
                    Some(expected) => format!("a `{expected}` is expected here"),
                    None => "nothing here says which".to_string(),
                };
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::ENUM_CONTEXT,
                    node.at(),
                    format!(
                        "`.{}` is a member of the enum its place expects, and {place}",
                        name.text.as_ref()
                    ),
                    "TYPE-7",
                ));
                (ExprKind::Unread, Type::Unknown)
            }
        }
    }

    /// The member `name` of the enum `declaration` of `module`.
    pub(super) fn enum_member(
        &mut self,
        name: &TokenSite,
        module: usize,
        declaration: usize,
    ) -> (ExprKind, Type) {
        let program = self.env.program;
        let declared = &program.modules[module].declarations[declaration];
        let ty = Type::Named {
            widths: None,
            name: declared.name.clone(),
            module,
            declaration,
            arguments: Vec::new(),
            kind: NamedKind::Enum,
        };
        let member = match program.modules[module].details.get(declaration) {
            Some(Detail::Enum(read)) => read
                .members
                .iter()
                .position(|member| member.name == name.text.as_ref()),
            _ => None,
        };
        match member {
            Some(member) => {
                let kind = ExprKind::EnumMember {
                    module,
                    declaration,
                    member,
                };
                (kind, ty)
            }
            None => {
                self.results.diagnostics.emit(
                    error(
                        Category::Name,
                        codes::MEMBER_UNKNOWN,
                        Location::new(self.env.file, name.span),
                        format!("`{}` has no member `{}`", declared.name, name.text.as_ref()),
                        "TYPE-7",
                    )
                    .with_related(declared.at, "declared here")
                    .seeking(&name.text, Among::Members(module, declaration)),
                );
                // It is of the enum still: one report.
                (ExprKind::Unread, ty)
            }
        }
    }
}

/// True where `callee`, a module's position and a declaration's, is
/// core's `removed_value`, the value that left a window in the cycle
/// (TIME-9, TYPE-11).
pub(super) fn removes(program: &Program, (module, declaration): (usize, usize)) -> bool {
    let target = &program.modules[module].declarations[declaration];
    Some(module) == program.core()
        && target.kind == DeclarationKind::NativeFunction(Role::Value)
        && target.name == "removed_value"
}

/// TYPE-8, TYPE-9, TYPE-16: specialization can erase atomic and delta
/// wrappers. Wait until the outer form and any nullable payload settle.
pub(super) fn pending_box(mut ty: &Type) -> bool {
    while let Type::Nullable(inner) | Type::Atomic(inner) | Type::Delta(inner) = ty {
        ty = inner;
    }
    open_slot(ty) || matches!(ty, Type::StripNull(_))
}

/// TYPE-14, GEN-7: a nullable wrapper still leaves its payload open.
pub(super) fn open_slot(ty: &Type) -> bool {
    matches!(
        not_null(Some(ty)),
        Some(Type::Parameter { .. } | Type::PackMember { .. })
    )
}

/// The argument of `generic` where nothing has said one yet (GEN-2): a hole.
/// A pack's slot is no type to infer. Its types are held beside the
/// arguments, and every writer puts the one placeholder in the slot.
pub(super) fn uninferred(generic: &GenericParameter) -> Argument {
    Argument::Type(match generic.kind {
        GenericKind::Pack { .. } => Type::Unknown,
        _ => Type::Hole,
    })
}

/// `ty` of a call that was reported: what it still left to infer is not
/// inferred any more, so each hole in it is an unknown (ERR-9).
pub(super) fn rejected(mut ty: Type) -> Type {
    close(&mut ty);
    ty
}

/// The generic arguments of a call that was reported, as [`rejected`] has its
/// type (GEN-2, ERR-9).
pub(super) fn rejected_arguments(mut generics: Vec<Argument>) -> Vec<Argument> {
    for argument in &mut generics {
        match argument {
            Argument::Type(ty) => close(ty),
            Argument::Constant(constant) => close_constant(&mut constant.value),
            Argument::NoResult => {}
        }
    }
    generics
}

/// The call `kind` of type `ty` where it was reported. Neither its type nor
/// what it gives its callee is then still to be inferred (GEN-2, ERR-9).
pub(super) fn rejected_call_of(kind: &mut ExprKind, ty: Type) -> Type {
    if let ExprKind::Call {
        callee:
            Callee::Function {
                generics,
                type_packs,
                ..
            },
        ..
    } = kind
    {
        *generics = rejected_arguments(std::mem::take(generics));
        (type_packs.iter_mut())
            .flat_map(|pack| &mut pack.types)
            .for_each(close);
    }
    rejected(ty)
}

/// Makes each hole in `ty` an unknown.
fn close(ty: &mut Type) {
    if *ty == Type::Hole {
        *ty = Type::Unknown;
    }
    for_each_part(ty, &mut |part| match part {
        TypePart::Type(part) | TypePart::Key(part) => close(part),
        TypePart::Constant(constant) => close_constant(&mut constant.value),
    });
}

/// Closes each hole in a type that `value` holds, where `contains_part`
/// looks for one. Nothing is evaluated: `value` keeps its form.
fn close_constant(value: &mut ConstantValue) {
    use ConstantValue as V;
    match value {
        V::Type(ty) => close(ty),
        V::Boxed(ty, value, _) => {
            close(ty);
            close_constant(value);
        }
        V::Struct(ty, fields) => {
            close(ty);
            for (_, value) in fields {
                close_constant(value);
            }
        }
        V::InstanceTypeQuery { bindings, .. } => {
            for (_, argument) in bindings {
                match argument {
                    Argument::Type(ty) => close(ty),
                    Argument::Constant(constant) => close_constant(&mut constant.value),
                    Argument::NoResult => {}
                }
            }
        }
        V::BoxRead(_, operand)
        | V::Compared(operand)
        | V::Unary(_, operand)
        | V::Field(operand, _, _)
        | V::PackKeyMembership { key: operand, .. }
        | V::Octets { read: operand, .. }
        | V::Constructed { from: operand, .. } => close_constant(operand),
        V::Binary(_, left, right) | V::Entry(left, right, _) | V::RangeLength(left, right) => {
            close_constant(left);
            close_constant(right);
        }
        V::Choice(parts) => parts.iter_mut().for_each(close_constant),
        V::List(values) | V::Tuple(values) | V::Set(values, _) | V::Dict(values, _) => {
            values.iter_mut().for_each(close_constant);
        }
        // These hold no type.
        V::Int(_)
        | V::Float(_)
        | V::Bool(_)
        | V::Str(_)
        | V::Null
        | V::Duration(_)
        | V::Tenor(_)
        | V::Temporal(_)
        | V::Member(_)
        | V::StringSet(_)
        | V::Unbounded
        | V::Parameter { .. }
        | V::Named { .. }
        | V::DeferredTypeQuery(_)
        | V::DeferredDefaultQuery(_)
        | V::Unevaluated
        | V::Unknown => {}
    }
}

/// A type once generic arguments are put in place of the parameters
/// declared at `own`: a hole when it still names one of them, which
/// has then been given no argument.
pub(super) fn placed(ty: Type, own: &[Location]) -> Type {
    if crate::type_facts::mentions(&ty, own) {
        Type::Hole
    } else {
        ty
    }
}

/// GEN-5d, FN-17a/b: a lifted value callback infers from the held
/// values of its inputs. The result stays as requested.
pub(super) fn lifted_template<'t>(
    program: &Program,
    template: &'t FunctionType,
    value: bool,
) -> Cow<'t, FunctionType> {
    if !value || template.value {
        return Cow::Borrowed(template);
    }
    let mut lifted = template.clone();
    for input in &mut lifted.parameters {
        let given = super::held::omission_removed(program, input.ty());
        *input.ty_mut() = super::held::held_type(program, given);
    }
    Cow::Owned(lifted)
}

/// FN-17's fixed input types, required names and phase. A `ref` mark on
/// either result is no part of its type (FN-16), and is not compared. A
/// value function given where `fn(...)` is expected is lifted there
/// (FN-17a), and takes each input as lifting passes it.
pub(super) fn matches_template(
    program: &Program,
    expected: &FunctionType,
    actual: &FunctionType,
) -> bool {
    template_agrees(program, expected, actual, false)
}

/// FN-17a/b, GEN-7a D1: reject a fixed disagreement even before the
/// template supplies the callback's generic arguments. A projected
/// member or expansion still needs its pack.
pub(super) fn possible_template(
    program: &Program,
    expected: &FunctionType,
    actual: &FunctionType,
) -> bool {
    template_agrees(program, expected, actual, true)
}

fn template_agrees(
    program: &Program,
    expected: &FunctionType,
    actual: &FunctionType,
    possible: bool,
) -> bool {
    let fits = |left: &Type, right: &Type| {
        if possible {
            same_type(left, right) != Some(false)
        } else {
            agree(left, right)
        }
    };
    let fits_input = |input: &FunctionParameter, parameter: &FunctionParameter| {
        if fits(input.ty(), parameter.ty()) {
            return true;
        }
        if expected.value || !actual.value {
            return false;
        }
        let given = super::held::omission_removed(program, input.ty());
        let read = super::held::held_type(program, given);
        read != *given && fits(&read, parameter.ty())
    };
    // FN-17b, GEN-10c: the two signatures must admit a common
    // input count, including mandatory entries in either suffix.
    let fixed = || {
        actual
            .ordinary_parameters()
            .take_while(|p| !possible || p.declared().is_none_or(|p| p.pack.is_none()))
    };
    let count = fixed().count();
    let arity = if possible && count < actual.ordinary_parameters().count() {
        let (mut min, mut max) = (count as u64, count as u64);
        let mut suffix = actual.ordinary_parameters().skip(count).peekable();
        let mut slots = expected.ordinary_parameters().skip(count);
        while let Some(input) = suffix.next() {
            let (lower, upper) = input
                .declared()
                .filter(|p| p.pack.is_some())
                .map_or((1, Some(1)), |p| p.pack_bounds);
            // FN-17b: compare each mandatory slot at a fixed position.
            // The last pack must also cover any remaining fixed inputs.
            let required = if suffix.peek().is_none() {
                expected.parameters.len()
            } else {
                lower as usize
            };
            if min == max
                && slots
                    .by_ref()
                    .take(required)
                    .any(|slot| !fits_input(slot, input))
            {
                return false;
            }
            min = min.saturating_add(lower);
            max = max.saturating_add(upper.unwrap_or(u64::MAX));
        }
        let prefix = expected.parameters.len() as u64;
        let (lower, upper) = expected
            .named_pack
            .as_ref()
            .map_or((0, Some(0)), |p| p.bounds);
        min <= prefix.saturating_add(upper.unwrap_or(u64::MAX))
            && prefix.saturating_add(lower) <= max
    } else {
        takes_input_count(expected, count)
    };
    (!expected.value || actual.value)
        && arity
        && (actual.named_pack.is_none() || expected.named_pack.is_some())
        && expected
            .ordinary_parameters()
            .zip(fixed())
            .all(|(input, parameter)| {
                parameter.declared().is_none_or(plain_parameter)
                    && input
                        .name()
                        .is_none_or(|name| Some(name) == parameter.name())
                    && fits_input(input, parameter)
            })
        && match (&expected.result, &actual.result) {
            (Some(expected), Some(actual)) => fits(expected, actual),
            (None, None) => true,
            (Some(_), None) => expected.result_admits_none,
            (None, Some(_)) => possible && actual.result_admits_none,
        }
}

/// MESH-1.5: the reference itself can supply required options.
pub(super) fn missing_reference_configuration<'a>(
    signature: &'a Signature,
    node: &super::SourceUse,
) -> Option<&'a Parameter> {
    signature.parameters.iter().find(|parameter| {
        parameter.configuration
            && !parameter.has_default
            && !node
                .configuration()
                .any(|(name, _)| name.text.as_ref() == parameter.name.as_str())
    })
}

/// FN-17, GEN-5: true where `report` says that an operator given as a
/// function has no one candidate for the function type.
pub(super) fn callback_refused(report: &Diagnostic) -> bool {
    report.rule == Some("FN-17")
        && matches!(
            report.code.as_str(),
            codes::OPERATOR_NO_CANDIDATE | codes::OPERATOR_AMBIGUOUS
        )
}

/// FN-17, EXPR-5: true where `report` says that a value or a function does
/// not fit its place, an operator with no one candidate for it among them.
pub(super) fn misfit(report: &Diagnostic) -> bool {
    report.code.as_str() == codes::TYPE_MISMATCH || callback_refused(report)
}

/// A candidate can take its operator's configuration default (GEN-6).
pub(super) fn missing_callback_configuration<'a>(
    signature: &'a Signature,
    public: Option<&Signature>,
) -> Option<&'a Parameter> {
    signature
        .parameters
        .iter()
        .enumerate()
        .find(|(index, parameter)| {
            parameter.configuration
                && !parameter.has_default
                && !public.is_some_and(|public| {
                    public
                        .parameters
                        .iter()
                        .zip(public.candidate_parameters(signature))
                        .any(|(input, slot)| slot == Some(*index) && input.has_default)
                })
        })
        .map(|(_, parameter)| parameter)
}

/// True for a parameter a template's input can stand for: no `var`, `const`
/// or `ref`, and no pack (FN-17).
pub(super) fn plain_parameter(parameter: &Parameter) -> bool {
    !parameter.var && !parameter.constant && !parameter.reference && parameter.pack.is_none()
}

/// A reflected pack takes the remaining slots after the fixed prefix.
pub(super) fn takes_input_count(template: &FunctionType, count: usize) -> bool {
    let fixed = template.parameters.len();
    count == fixed || (template.named_pack.is_some() && count > fixed)
}

/// The type of a function with this signature, its parameters as declared
/// (FN-17).
pub(super) fn function_type(signature: &Signature, value: bool) -> FunctionType {
    FunctionType {
        value,
        parameters: signature
            .parameters
            .iter()
            .cloned()
            .map(|mut parameter| {
                // SVC-42: clients supply the payload, the declaration
                // alone chooses the subscription's sharing key.
                parameter.ty = parameter.ty.without_declared_key();
                FunctionParameter::Declared(parameter)
            })
            .collect(),
        named_pack: None,
        result: signature.result.clone(),
        result_admits_none: matches!(signature.result.as_ref(),
            Some(Type::Parameter { at, .. }) if signature.generics.iter().any(|generic| generic.at == *at && generic.result_only)),
        reference: signature.reference,
    }
}

/// FN-17: a selected candidate reflects the operator's public names and defaults.
pub(super) fn operator_callback_type(
    public: &Signature,
    taken: &Signature,
    value: bool,
) -> FunctionType {
    let mut actual = function_type(taken, value);
    for (parameter, position) in public
        .parameters
        .iter()
        .zip(public.candidate_parameters(taken))
    {
        if let Some(position) = position
            && let FunctionParameter::Declared(input) = &mut actual.parameters[position]
        {
            input.name.clone_from(&parameter.name);
            input.has_default |= parameter.has_default;
        }
    }
    actual
}

impl<'a> Typer<'a> {
    /// FN-18: a function type supplies no configuration.
    pub(super) fn callback_configuration(&mut self, at: Location, parameter: &Parameter) {
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::TYPE_MISMATCH,
            at,
            format!(
                "the configuration parameter `{}` has no default",
                parameter.name
            ),
            "FN-18",
        ));
    }

    /// Reports a function that does not fit the template it is given to
    /// (FN-17).
    pub(super) fn template_mismatch(
        &mut self,
        at: Location,
        expected: &FunctionType,
        actual: &FunctionType,
    ) {
        let report = error(
            Category::Type,
            codes::TYPE_MISMATCH,
            at,
            format!(
                "the function is `{}`, and the parameter takes `{}`",
                Type::Function(Box::new(actual.clone())),
                Type::Function(Box::new(expected.clone())),
            ),
            "FN-17",
        );
        self.report_conversion_failure(report, expected.types().chain(actual.types()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::octets::Octets;
    use crate::types::ProjectionType;
    use hgl_source::{SourceMap, Span};

    /// A size that is `value`, whatever a size may be.
    fn sized(value: ConstantValue) -> Type {
        Type::List {
            element: Box::new(Type::Scalar(Scalar::I64)),
            size: Some(Constant {
                text: String::new(),
                value,
            }),
        }
    }

    /// ERR-9: a hole is closed also in a type that is a constant, and in what
    /// a type query binds, at any depth.
    #[test]
    fn a_rejected_type_has_no_hole_in_a_constant() {
        let file = SourceMap::new().add("m.hgl", "").unwrap();
        let at = Location::new(file, Span::new(0, 1));
        let with = |part: Type| {
            let passed = ConstantValue::Type(Box::new(Type::Set(Box::new(part))));
            let Type::List { size, .. } = sized(passed.clone()) else {
                unreachable!("`sized` gives a list");
            };
            let bindings = vec![
                (at, Argument::Type(sized(passed.clone()))),
                (at, Argument::Constant(size.unwrap())),
            ];
            let query = ConstantValue::InstanceTypeQuery { at, bindings };
            sized(ConstantValue::Tuple(vec![passed, query]))
        };
        assert_closes(with);
    }

    /// `with` of a hole is, once it is rejected, `with` of an unknown, and
    /// differs in nothing else. A constant that is not worked out equals
    /// nothing, so the text is compared.
    fn assert_closes(with: impl Fn(Type) -> Type) {
        let text = |ty: &Type| format!("{ty:?}");
        let open = with(Type::Hole);
        assert!(text(&open).contains("Hole"));
        assert_eq!(text(&rejected(open)), text(&with(Type::Unknown)));
    }

    /// ERR-9: closing a hole evaluates nothing. A choice keeps both its arms,
    /// an entry and a field stay unread, and octets keep what names them.
    #[test]
    fn a_rejected_type_keeps_the_form_of_its_constants() {
        let passed = |part: Type| ConstantValue::Type(Box::new(part));
        let pair = |part: Type| ConstantValue::Tuple(vec![passed(part), ConstantValue::Int(1)]);
        assert_closes(|part| {
            sized(ConstantValue::Choice(Box::new([
                ConstantValue::Bool(true),
                ConstantValue::Int(1),
                passed(part),
            ])))
        });
        assert_closes(|part| {
            sized(ConstantValue::Entry(
                Box::new(pair(part)),
                Box::new(ConstantValue::Int(1)),
                ProjectionType::default(),
            ))
        });
        assert_closes(|part| {
            let of = Type::Set(Box::new(part));
            let fields = vec![("width".to_string(), ConstantValue::Int(1))];
            sized(ConstantValue::Field(
                Box::new(ConstantValue::Struct(Box::new(of), fields)),
                "width".to_string(),
                ProjectionType::default(),
            ))
        });
        assert_closes(|part| {
            sized(ConstantValue::Octets {
                read: Box::new(pair(part)),
                octets: Octets::of("a"),
            })
        });
    }
}

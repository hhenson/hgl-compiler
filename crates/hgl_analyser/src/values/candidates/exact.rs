//! Whether a candidate takes an argument as the type it is or widens it,
//! and which of two candidates that prefers (GEN-5l, R5). Part of
//! [`super`], whose ranking asks it after the reads (R1, R4).

use super::adapting::{adapted_widening, adapts, alone_match};
use super::*;
use crate::body::terms::Operand;
use crate::hir::dictionary_entries;
use crate::values::Written;
use crate::values::lifting::no_else_type;
use crate::values::operands::SourceOperands;

impl<'a> Typer<'a> {
    /// GEN-5: the exact match wins where it takes an argument as it is
    /// and the other candidate widens it. Opposite preferences across
    /// arguments leave the candidates incomparable.
    pub(super) fn exact_match(
        &self,
        left: &Chosen,
        right: &Chosen,
        given: &[Given],
        widening: bool,
    ) -> Specific {
        given.iter().zip(&left.bound).zip(&right.bound).fold(
            Specific::Same,
            |order, ((argument, &left_place), &right_place)| {
                let left_type = argument_place_type(&left.taken, &left.type_packs, left_place);
                let right_type = argument_place_type(&right.taken, &right.type_packs, right_place);
                let preference = if argument.by_function {
                    let left = (left, left_place, left_type);
                    let right = (right, right_place, right_type);
                    callback_match(left, right, given)
                } else if let (Some(left), Some(right)) = (left_type, right_type) {
                    // TYPE-14: a parameter's `?` that marks omission is
                    // no part of what it takes.
                    let (left, right) = (self.omission_removed(left), self.omission_removed(right));
                    if matches!(left_place, Place::Generic(_))
                        && matches!(right_place, Place::Generic(_))
                        && let Some(node) = &argument.node
                        // GEN-5l.6: a requirement may carry the first candidate's
                        // fitted type. A bare member has no nullable type of its own.
                        && (node.view().ungrouped().aggregate().is_some()
                            || node.view().ungrouped().implied())
                    {
                        return order.and(option_entry_match(node.view(), left, right));
                    }
                    // FN-3: a candidate that takes an ordinary value as it
                    // is outranks one that has it wired into an atomic; two
                    // that wire it rank by what their atomics hold.
                    let wired = |expected| self.wired_atomic(expected, &argument.value);
                    let widens = |expected| self.argument_widening(argument, expected, widening);
                    let lifted = |exact, parent| self.lifted_over_parent(argument, exact, parent);
                    match (wired(left), wired(right)) {
                        (None, Some(_)) => Specific::More,
                        (Some(_), None) => Specific::Less,
                        (held_left, held_right) => {
                            let left_payload = held_left.as_ref().unwrap_or(left);
                            let right_payload = held_right.as_ref().unwrap_or(right);
                            // GEN-5l.1: an argument taken as it is, or a T
                            // as a `T?`, outranks one made a success.
                            let made = |expected| {
                                self.taken_given(expected, argument) == Some(Taken::Success)
                            };
                            let kept = |expected| match widens(expected) {
                                Some(true) => matches!(expected, Type::Nullable(_)),
                                Some(false) => true,
                                None => false,
                            };
                            let outer = if made(right_payload) && kept(left_payload) {
                                Specific::More
                            } else if made(left_payload) && kept(right_payload) {
                                Specific::Less
                            } else {
                                match widening_order(widens(left_payload), widens(right_payload)) {
                                    Specific::Same if lifted(left, right) => Specific::More,
                                    Specific::Same if lifted(right, left) => Specific::Less,
                                    outer => outer,
                                }
                            };
                            // GEN-7: an instance reads what the body's candidate
                            // took it as, so the type it has alone tells what
                            // the entries are.
                            let alone = (argument.alone.as_ref())
                                .filter(|_| !self.env.instance().is_empty());
                            let entries = self.aggregate_entry_match(
                                (&argument.value, alone),
                                argument.node.as_ref().map(SourceUse::view),
                                left_payload,
                                right_payload,
                                widening && argument.explicit.is_none(),
                            );
                            outer.and(entries)
                        }
                    }
                } else {
                    Specific::Same
                };
                order.and(preference)
            },
        )
    }

    /// GEN-5l.2, GEN-5l.6 and GEN-5e.3: compare written aggregate entries
    /// in their own places. A constructor's entries are the values its
    /// fields are given, each compared as the type of its field in either
    /// struct. Keep the source alongside the first reading for contextual
    /// members whose type has yet to be read. `alone` is the type `value` has
    /// alone, where that reading does not tell it.
    fn aggregate_entry_match(
        &self,
        (value, alone): (&Expr, Option<&Type>),
        node: Option<Written<'_>>,
        left: &Type,
        right: &Type,
        widening: bool,
    ) -> Specific {
        let node = node.map(Written::ungrouped);
        let mut written = node
            .filter(|node| node.aggregate().is_some())
            .into_iter()
            .flat_map(Written::entries);
        let compare =
            |entry: (&Expr, Option<&Type>),
             node: Option<Written<'_>>,
             left: &Type,
             right: &Type| { self.entry_match(entry, node, left, right, widening) };
        let held = not_null(alone);
        match (&value.kind, not_null(Some(left)), not_null(Some(right))) {
            (ExprKind::Tagged { success, payload }, Some(left), Some(right))
                if let (Some(left), Some(right)) = (tagged_result(left), tagged_result(right)) =>
            {
                let (left_value, left_error) = left;
                let (right_value, right_error) = right;
                // ERR-2: only the written side supplies a payload to compare.
                // CTRL-10: `node` can be the block or the `if` around the tag.
                let node = node
                    .and_then(|node| {
                        node.tagged_payload()
                            .or_else(|| written_value(node, value.at)?.tagged_payload())
                    })
                    .map(|(_, payload)| payload);
                let alone = match held {
                    Some(Type::Result { value, error }) => Some(if *success {
                        value.as_ref()
                    } else {
                        error.as_ref()
                    }),
                    _ => None,
                };
                let (left, right) = if *success {
                    (left_value, right_value)
                } else {
                    (left_error, right_error)
                };
                compare((payload, alone), node, left, right)
            }
            (ExprKind::Tuple(entries), Some(Type::Tuple(left)), Some(Type::Tuple(right)))
                if entries.len() == left.len() && entries.len() == right.len() =>
            {
                let alone = |index| match held {
                    Some(Type::Tuple(types)) => types.get(index),
                    _ => None,
                };
                entries.iter().enumerate().zip(left).zip(right).fold(
                    Specific::Same,
                    |order, (((index, entry), left), right)| {
                        order.and(compare((entry, alone(index)), written.next(), left, right))
                    },
                )
            }
            (
                ExprKind::Sequence(entries),
                Some(Type::List { element: left, .. } | Type::Set(left)),
                Some(Type::List { element: right, .. } | Type::Set(right)),
            ) => entries.iter().fold(Specific::Same, |order, entry| {
                let alone = match held {
                    Some(Type::List { element, .. } | Type::Set(element)) => Some(&**element),
                    _ => None,
                };
                order.and(compare((entry, alone), written.next(), left, right))
            }),
            (
                ExprKind::Pairs(_) | ExprKind::Sequence(_),
                Some(Type::Dict {
                    key: left_key,
                    value: left_value,
                }),
                Some(Type::Dict {
                    key: right_key,
                    value: right_value,
                }),
            ) => {
                let (alone_key, alone_value) = match held {
                    Some(Type::Dict { key, value }) => (Some(&**key), Some(&**value)),
                    _ => (None, None),
                };
                let mut pairs = written.filter(|node| node.direct() && node.pair());
                dictionary_entries(value).fold(Specific::Same, |order, (key, value)| {
                    let pair = pairs.next();
                    order
                        .and(compare(
                            (key, alone_key),
                            pair.and_then(|node| node.operand(Operand::Key)),
                            left_key,
                            right_key,
                        ))
                        .and(compare(
                            (value, alone_value),
                            pair.and_then(|node| node.operand(Operand::Value)),
                            left_value,
                            right_value,
                        ))
                })
            }
            // GEN-2e: one read for a place no longer infers its types, and its
            // entries do not tell what they were alone.
            (ExprKind::Construct { infer_types, .. }, Some(left), Some(right))
                if (*infer_types || alone.is_some())
                    && [left, right]
                        .into_iter()
                        .all(|place| same_struct(&value.ty, place)) =>
            {
                self.constructor_match((value, alone), node, left, right, widening)
            }
            // CTRL-10: a block and an `if` come to the constructors and the
            // tags they hold, and to what else their branches give.
            (ExprKind::Block { .. } | ExprKind::If { .. }, Some(left), Some(right))
                if constructed_or_tagged(value) =>
            {
                (value.kind.branch_values().into_iter().flatten()).fold(
                    Specific::Same,
                    |order, branch| {
                        order.and(if constructed_or_tagged(branch) {
                            // A constructor here is compared by its fields as
                            // the direct one is, with what it writes in them.
                            let node = match branch.kind {
                                ExprKind::Construct { .. } => {
                                    node.and_then(|node| written_value(node, branch.at))
                                }
                                _ => node,
                            };
                            self.aggregate_entry_match((branch, alone), node, left, right, widening)
                        } else {
                            alone_match(alone.unwrap_or(&branch.ty), left, right)
                        })
                    },
                )
            }
            _ => Specific::Same,
        }
    }

    /// GEN-5l: one entry in its place in either candidate, and then what is
    /// written in it.
    fn entry_match(
        &self,
        entry: (&Expr, Option<&Type>),
        node: Option<Written<'_>>,
        left: &Type,
        right: &Type,
        widening: bool,
    ) -> Specific {
        let widens = |expected| self.entry_widening(entry, node, expected, widening);
        widening_order(widens(left), widens(right))
            .and(self.aggregate_entry_match(entry, node, left, right, widening))
    }

    /// GEN-2e, GEN-5l.2: the fields of the constructor `value`, whose struct
    /// `left` and `right` are too, each compared in its place in either.
    fn constructor_match(
        &self,
        (value, alone): (&Expr, Option<&Type>),
        node: Option<Written<'_>>,
        left: &Type,
        right: &Type,
        widening: bool,
    ) -> Specific {
        let ExprKind::Construct {
            module,
            declaration,
            arguments,
            ..
        } = &value.kind
        else {
            return Specific::Same;
        };
        let constructor = (*module, *declaration);
        let fields = |ty: &Type| constructor_field_places(self.env.program, constructor, ty);
        let (Some(lefts), Some(rights)) = (fields(left), fields(right)) else {
            // GEN-10d: the arguments alone do not split two packs.
            return alone_match(alone.unwrap_or(&value.ty), left, right);
        };
        // Where the struct itself is not known alone, no field is.
        let owns = alone.map(fields);
        let nodes: Vec<_> = node
            .into_iter()
            .flat_map(Written::arguments)
            .map(|(_, node)| node)
            .collect();
        let aligned = nodes.len() == arguments.len();
        (arguments.iter().enumerate()).fold(Specific::Same, |order, (index, argument)| {
            let field = |types: &'_ [Type]| types.get(argument.parameter?).cloned();
            let (Some(left), Some(right)) = (field(&lefts), field(&rights)) else {
                return order;
            };
            // Spread fields can lack a separate written operand.
            let node = if aligned {
                Some(nodes[index])
            } else {
                (nodes.iter().copied()).find(|node| node.ungrouped().at() == argument.value.at)
            };
            let alone =
                (owns.as_ref()).map(|types| types.as_deref().and_then(field).unwrap_or(Type::Hole));
            let entry = (&argument.value, alone.as_ref());
            order.and(self.entry_match(entry, node, &left, &right, widening))
        })
    }

    /// GEN-5l.2,6: whether `expected`, the place of the written `entry`, widens
    /// it. `None` where nothing tells.
    fn entry_widening(
        &self,
        (entry, alone): (&Expr, Option<&Type>),
        node: Option<Written<'_>>,
        expected: &Type,
        widening: bool,
    ) -> Option<bool> {
        let member = node.is_some_and(writes_member);
        // GEN-7: a literal is what it is in every reading.
        let literal = is_integer_literal(entry);
        let integer = Type::Scalar(Scalar::I64);
        let alone = alone.map(|alone| if literal { &integer } else { alone });
        if constructed(entry) && (alone.is_some() || adapts(self.env.program, entry)) {
            let known = alone.filter(|alone| !matches!(alone, Type::Unknown | Type::Hole));
            return outer_widening(known.unwrap_or(&entry.ty), expected);
        }
        let Some(alone) = alone.filter(|alone| whole(alone) && !aggregate(entry)) else {
            return self
                .placed_widening(entry, expected, widening, member)
                .or_else(|| self.type_widening(&entry.ty, expected, widening && literal))
                .or_else(|| {
                    // GEN-5l.2: a call among the entries too. An instance
                    // keeps no type it had alone.
                    (self.env.instance().is_empty() && adapts(self.env.program, entry))
                        .then(|| adapted_widening(&entry.ty, expected))
                        .flatten()
                });
        };
        self.type_widening(alone, expected, false)
            .or_else(|| adapted_widening(alone, expected))
    }

    /// True where `exact` takes an `atomic<S>` as its S, lifted, and
    /// `parent` takes it as an atomic of a struct S inherits from. The
    /// first is no widening and the second is one (GEN-5d, GEN-5l). A `?`
    /// that marks omission has already been removed from each parameter.
    /// A nullable value parameter still widens the payload (TYPE-14).
    fn lifted_over_parent(&self, argument: &Given, exact: &Type, parent: &Type) -> bool {
        matches!((argument.ty().omission_removed(), parent), (Type::Atomic(held), Type::Atomic(parent))
            if agree(held, exact) && self.widens(held, parent))
    }

    /// GEN-5 distinguishes exact types from nullable, parent, and `any`
    /// widenings. Literal precision is settled before admission. A `?`
    /// that marks omission, on the argument or the parameter, is no part
    /// of either type (TYPE-14), so what is under it is compared. `None`
    /// where the argument is read, or its type is not known.
    pub(in crate::values) fn argument_widening(
        &self,
        argument: &Given,
        expected: &Type,
        widening: bool,
    ) -> Option<bool> {
        let expected = self.omission_removed(expected);
        if !whole(expected) {
            return None;
        }
        // A requirement witness has the source but no literal HIR.
        let member = (argument.by_place || argument.constant.is_some())
            && argument
                .node
                .as_ref()
                .map(SourceUse::view)
                .is_some_and(writes_member);
        // GEN-5l, TYPE-10: a candidate-supplied extent is exact at R5.
        if argument.by_place || member || argument.takes_extent(expected) {
            return self.placed_widening(&argument.value, expected, widening, member);
        }
        // GEN-5d: lifting passes an atomic as its payload and a window as
        // the list it reads as, and neither is a widening (TYPE-9, TYPE-11).
        let held;
        let actual = if self.lifted_atomic(expected, true, &argument.value, Takes::Parameters)
            || self.lifted_window(expected, true, &argument.value, Takes::Parameters)
            || self.lifted_fixed_list(expected, &argument.value)
        {
            held = crate::held_type(self.env.program, self.omission_removed(argument.ty()));
            &held
        } else if let Some(alone) = &argument.alone {
            // GEN-5l.2: its fields are compared one by one, apart from it.
            if constructed(&argument.value) {
                return outer_widening(alone, expected);
            }
            // GEN-7: an instance reads what the body's candidate took it as.
            return self
                .type_widening(alone, expected, false)
                .or_else(|| adapted_widening(alone, expected));
        } else {
            argument.ty()
        };
        // GEN-5l.3,6: a requirement witness has no literal expression.
        // Admission already verified that the integer fits this float slot.
        let literal = widening && argument.explicit.is_none()
            && (is_integer_literal(&argument.value)
                || argument.constant.as_ref().is_some_and(|read| {
                    matches!(&read.original, Some((_, value)) if matches!(value.value, ConstantValue::Int(_)))
                }));
        self.type_widening(actual, expected, literal)
    }

    /// GEN-5l.6, TYPE-7: a `.member` takes its enum from each place.
    pub(super) fn placed_widening(
        &self,
        value: &Expr,
        expected: &Type,
        widening: bool,
        member: bool,
    ) -> Option<bool> {
        if member
            && let Type::Nullable(payload) = expected
            && self.member_already_nullable(value, payload)
        {
            return Some(false);
        }
        self.written_widening(value, expected, widening)
            .or_else(|| member.then_some(matches!(expected, Type::Nullable(_))))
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

    /// GEN-5l (R5): the same for an argument its place gives a type.
    /// Admission has already checked it in each candidate's reading.
    fn written_widening(&self, value: &Expr, expected: &Type, widening: bool) -> Option<bool> {
        match &value.kind {
            // EXPR-8, EXPR-9: compare the outer value here and the entries
            // separately at R5. Both list extents are exact until R6.
            _ if aggregate(value) => Some(
                matches!(expected, Type::Nullable(_) | Type::Scalar(Scalar::Any))
                    || wider_delta(expected),
            ),
            // ERR-2: the tag takes its result type from the place. TYPE-16:
            // the delta of a nullable result widens it.
            ExprKind::Tagged { .. } if tagged_result(expected).is_some() => {
                Some(matches!(expected, Type::Nullable(_)) || wider_delta(expected))
            }
            // GEN-2e, GEN-5l: contextual fields can specialize the same
            // struct without widening it. Boxing or taking a parent still
            // widens the constructed value.
            ExprKind::Construct {
                module,
                declaration,
                infer_types: true,
                ..
            } => match not_null(Some(expected)) {
                Some(Type::Named {
                    module: m,
                    declaration: d,
                    ..
                }) if (m, d) == (module, declaration) => {
                    Some(matches!(expected, Type::Nullable(_)))
                }
                _ => self.type_widening(&value.ty, expected, false),
            },
            // CTRL-10: an `if` has the one type of its branches' values,
            // and a null among them makes it a `T?`.
            ExprKind::Block { .. } | ExprKind::If { .. } => self
                .type_widening(&value.ty, expected, false)
                .or_else(|| match (&value.ty, expected) {
                    (Type::Nullable(_), Type::Nullable(expected)) => {
                        self.branch_widening(value, expected, widening)
                    }
                    (Type::Nullable(_), _) => None,
                    _ => self.branch_widening(value, expected, widening),
                }),
            // TYPE-7, TYPE-14: `null` and `.member` have no type to compare.
            _ => None,
        }
    }

    /// How the branches' values, a null left out, are taken as `expected`.
    fn branch_widening(&self, value: &Expr, expected: &Type, widening: bool) -> Option<bool> {
        if let Some(values) = value.kind.branch_values() {
            return (values.into_iter())
                .filter_map(|value| self.branch_widening(value, expected, widening))
                .reduce(|left, right| left || right);
        }
        self.written_widening(value, expected, widening)
            .or_else(|| {
                let actual = not_null(Some(&value.ty))?;
                self.type_widening(actual, expected, widening && is_integer_literal(value))
            })
    }

    /// Whether a value of type `actual` is widened as `expected`, by one
    /// of the five widenings of GEN-5d; `literal` for an integer literal
    /// that may be an `f64`. Nullable widening includes `delta<V>` to
    /// `delta<V?>` (TYPE-16), and here that of a tuple to its delta.
    fn type_widening(&self, actual: &Type, expected: &Type, literal: bool) -> Option<bool> {
        let floated = Type::Scalar(Scalar::F64);
        let actual = if literal && accepts_float(expected) {
            &floated
        } else {
            self.omission_removed(actual)
        };
        if !whole(actual) {
            return None;
        }
        // GEN-5, TYPE-10: a fixed-size list at an unsized `list<T>` is an
        // exact match, not a widening; specificity then ranks `list<T, N>`
        // over `list<T>` (GEN-12).
        if agree(actual, expected) {
            return Some(false);
        }
        if let Some(widened) = fixed_list_widening(expected, actual) {
            return Some(widened);
        }
        (matches!(expected, Type::Scalar(Scalar::Any))
            || (matches!(expected, Type::Nullable(_)) || wider_delta(expected))
                && self.admits(expected, actual)
            || self.widens(actual, expected))
        .then_some(true)
    }
}

/// Whether `value` is a constructor written out, or a block or an `if` that
/// comes to one (CTRL-10).
fn constructed(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Construct { .. } => true,
        kind => kind
            .branch_values()
            .is_some_and(|values| values.into_iter().any(constructed)),
    }
}

/// Whether `value` is a constructor or an `ok(...)` or `err(...)` written out,
/// or a block or an `if` that comes to one (CTRL-10, ERR-2).
fn constructed_or_tagged(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Construct { .. } | ExprKind::Tagged { .. } => true,
        kind => kind
            .branch_values()
            .is_some_and(|values| values.into_iter().any(constructed_or_tagged)),
    }
}

/// ERR-2, TYPE-14, TYPE-16: the success and the error type of the result that
/// a tag written at `place` is read as, under a `?` or the delta of a nullable.
fn tagged_result(place: &Type) -> Option<(&Type, &Type)> {
    match place {
        Type::Result { value, error } => Some((value, error)),
        Type::Nullable(inner) => tagged_result(inner),
        Type::Delta(of) if wider_delta(place) => match of.as_ref() {
            Type::Nullable(inner) | Type::Atomic(inner) => tagged_result(inner),
            _ => None,
        },
        _ => None,
    }
}

/// CTRL-10: what is written at `at` among the values that `node` comes to.
fn written_value(node: Written<'_>, at: Location) -> Option<Written<'_>> {
    let node = node.ungrouped();
    if node.at() == at {
        return Some(node);
    }
    node.contextual_values()
        .find_map(|value| written_value(value, at))
}

/// Whether `value` is a tuple or a collection written out (EXPR-8, EXPR-9).
fn aggregate(value: &Expr) -> bool {
    matches!(
        value.kind,
        ExprKind::Tuple(_) | ExprKind::Sequence(_) | ExprKind::Pairs(_)
    )
}

/// GEN-5l.2: whether `place` widens a constructor of type `alone` itself,
/// whatever it makes of the fields: to a `T?`, to `any` or to a struct that it
/// inherits from (GEN-5d). `None` where its type is not one.
fn outer_widening(alone: &Type, place: &Type) -> Option<bool> {
    match (alone, place) {
        (Type::Nullable(alone), Type::Nullable(place)) => outer_widening(alone, place),
        (_, Type::Nullable(_) | Type::Scalar(Scalar::Any)) => Some(true),
        (Type::Named { .. }, Type::Named { .. }) => Some(!same_struct(alone, place)),
        _ => None,
    }
}

/// Whether both are the same struct, whatever its generic arguments.
pub(super) fn same_struct(ty: &Type, other: &Type) -> bool {
    let named = |ty: &Type| match ty {
        Type::Named {
            module,
            declaration,
            ..
        } => Some((*module, *declaration)),
        _ => None,
    };
    named(ty).is_some_and(|ty| named(other) == Some(ty))
}

/// GEN-5l: the exact place outranks a widening of the same operand.
pub(super) fn widening_order(left: Option<bool>, right: Option<bool>) -> Specific {
    match (left, right) {
        (Some(false), Some(true)) => Specific::More,
        (Some(true), Some(false)) => Specific::Less,
        _ => Specific::Same,
    }
}

/// GEN-5l.2,6: once both candidates admit an aggregate, each written
/// entry compares its own places. Integer-to-float is settled by R3/R7.
fn option_entry_match(node: Written<'_>, left: &Type, right: &Type) -> Specific {
    use crate::body::terms::Aggregate;
    let node = node.ungrouped();
    let widened = |ty: &Type| matches!(ty, Type::Nullable(_) | Type::Scalar(Scalar::Any));
    let order = match (widened(left), widened(right)) {
        (true, false) => Specific::Less,
        (false, true) => Specific::More,
        _ => Specific::Same,
    };
    match (
        node.aggregate(),
        not_null(Some(left)),
        not_null(Some(right)),
    ) {
        (
            Some(Aggregate::Sequence),
            Some(Type::List { element: a, .. }),
            Some(Type::List { element: b, .. }),
        ) => node.entries().fold(order, |order, entry| {
            order.and(option_entry_match(entry, a, b))
        }),
        (Some(Aggregate::Product), Some(Type::Tuple(a)), Some(Type::Tuple(b))) => node
            .entries()
            .zip(a)
            .zip(b)
            .fold(order, |order, ((entry, a), b)| {
                order.and(option_entry_match(entry, a, b))
            }),
        _ => order,
    }
}

/// TYPE-16: a delta that takes a value of another type: a `delta<V?>`, its
/// atomic twin `delta<atomic<W?>>`, or a tuple's, which a tuple of its
/// positions' deltas widens to (GEN-5d).
fn wider_delta(ty: &Type) -> bool {
    matches!(ty, Type::Delta(of) if match of.as_ref() {
        Type::Nullable(_) | Type::Tuple(_) => true,
        Type::Atomic(inner) => matches!(inner.as_ref(), Type::Nullable(_)),
        _ => false,
    })
}

/// True where `node` is an enum member written `.member` (TYPE-7), or a
/// block or an `if` that comes to one (CTRL-10).
pub(super) fn writes_member(node: Written<'_>) -> bool {
    let node = node.ungrouped();
    match node.term() {
        Term::Region { .. } | Term::Select { .. } => node.contextual_values().any(writes_member),
        _ => node.implied(),
    }
}

/// GEN-5 and FN-17: a candidate can take an inferred callback's inputs
/// without widening and keep the value of its unwritten result.
fn callback_match(
    (left, left_place, left_type): (&Chosen, Place, Option<&Type>),
    (right, right_place, right_type): (&Chosen, Place, Option<&Type>),
    given: &[Given],
) -> Specific {
    let (
        Some(Type::Function(left_type)),
        Some(Type::Function(right_type)),
        Some(left_index),
        Some(right_index),
    ) = (
        left_type,
        right_type,
        left_place.parameter(),
        right_place.parameter(),
    )
    else {
        return Specific::Same;
    };
    let result = if right_type.result.is_none()
        && left.valued_anonymous_parameters.contains(&left_index)
    {
        Specific::More
    } else if left_type.result.is_none() && right.valued_anonymous_parameters.contains(&right_index)
    {
        Specific::Less
    } else {
        Specific::Same
    };
    let (Type::Function(left_written), Type::Function(right_written)) = (
        &left.declared.parameters[left_index].ty,
        &right.declared.parameters[right_index].ty,
    ) else {
        return result;
    };
    let fits_without_widening = |(plain, written, chosen): (
        &FunctionType,
        &FunctionType,
        &Chosen,
    ),
                                 widened: &FunctionType| {
        let arity = plain.ordinary_parameters().count();
        arity == widened.ordinary_parameters().count()
                && arity == written.ordinary_parameters().count()
                && plain
                    .ordinary_parameters()
                    .zip(widened.ordinary_parameters())
                    .zip(written.ordinary_parameters())
                    .all(|((plain, widened), written)| {
                        plain.ty() == widened.ty()
                            || matches!(widened.ty(), Type::Nullable(inner) if inner.as_ref() == plain.ty())
                                && callback_input_from_arguments(chosen, given, written.ty())
                    })
    };
    let left_exact = fits_without_widening((left_type, left_written, left), right_type);
    let right_exact = fits_without_widening((right_type, right_written, right), left_type);
    let reflected = reflected_match((left, left_index), (right, right_index));
    result.and(reflected).and(match (left_exact, right_exact) {
        (true, false) => Specific::More,
        (false, true) => Specific::Less,
        _ => Specific::Same,
    })
}

/// GEN-5e, GEN-5m: compare the same written argument in each trial.
/// Different exact readings tie only at that argument.
fn reflected_match(left: (&Chosen, usize), right: (&Chosen, usize)) -> Specific {
    use InputMatch::{Exact, Widened};

    fn inputs<'a>((chosen, slot): (&'a Chosen, usize)) -> Option<&'a InferredInputs> {
        chosen
            .inferred_inputs
            .as_deref()
            .filter(|inputs| inputs.slot == slot)
    }
    let (Some(left), Some(right)) = (inputs(left), inputs(right)) else {
        return Specific::Same;
    };
    let mut order = Specific::Same;
    for pair in left.supplied.iter().zip(&right.supplied) {
        order = order.and(match pair {
            (Some(Exact(a)), Some(Widened(b))) if a == b => Specific::More,
            (Some(Widened(a)), Some(Exact(b))) if a == b => Specific::Less,
            _ => Specific::Same,
        });
    }
    order
}

/// A callback input's type variable also occurs in an ordinary parameter
/// whose argument supplies its type, including inside a structured type
/// and when the supplied argument widens into the candidate's nullable
/// slot (GEN-5, #879): the callback takes the argument as supplied.
pub(super) fn callback_input_from_arguments(
    chosen: &Chosen,
    given: &[Given],
    input: &Type,
) -> bool {
    bare_parameter(input, &chosen.declared.generics).is_some()
        && given.iter().zip(&chosen.bound).any(|(argument, &place)| {
            !argument.by_function
                && parameter_type(&chosen.taken, &chosen.type_packs, place).is_some_and(
                    |parameter| {
                        parameter == argument.ty()
                            || matches!(
                                parameter,
                                Type::Nullable(inner) if inner.as_ref() == argument.ty()
                            )
                    },
                )
                && parameter_type(chosen.declared, &chosen.type_packs, place)
                    .is_some_and(|parameter| parameter.any_part(&|part| part == input, &|_| false))
        })
}

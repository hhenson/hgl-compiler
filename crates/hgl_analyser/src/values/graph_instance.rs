//! A graph was checked under its generic requirements (GEN-7). Check
//! the destinations that depended on a category or type not then known.

use crate::layout_queries::LayoutChecks;
pub(crate) use crate::program_tables::GraphReturnCheck;
use crate::values::deltas::DeltaProperties;
use crate::values::operands::SourceOperands;
use easy_ext::ext;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use hgl_diagnostics::{Category, Code, Diagnostics, Location};

use crate::{LocalKind, codes, error};

use super::calls::unresolved_construction;
use super::constants::enum_argument_error;
use super::control::{
    RANGE_LOWER, RANGE_UPPER, changing_sequence, changing_sequence_error,
    comprehension_extent_error, covers_every_value, duplicate_switch_label, range_connection,
    selector_type_error,
};
use super::fit::{field_value_type, not_null, open, whole};
use super::forms::{
    atomic_payload, index_collection, indexed_payload, iterates, read_source, tagged_side,
};
use super::lifting::{
    assignment_category, block_tail, composed_extent, contextual_tail_use, counted_when_built,
    iteration_types, join_categories, record, record_with, resolve_contextual_tail,
};
use super::members::{index_operand, index_uses_generic_value};
use super::operands::ungrouped;
use super::results::error_fields;
use super::shared_packs::{
    bind_packs, is_pack, offered_fields, places_pack, settled_packs, spreads_two_packs,
    waiting_for_input,
};
use super::slots::Takes;
use super::statements::{missing_return, place_assignment_category, required};
use super::unification::type_pack;
use super::{BOOL, Selected, Tables, Typer};
use crate::declared::mentions;
use crate::hir::{
    self, BinaryOperator, Body, Callee, Expr, ExprKind, IfInference, LocalId, Node, NodeMut, Stmt,
    UnaryOperator, Value, ValueCategory,
};
use crate::program::{Program, Role};
use crate::types::{Argument, Constant, Detail, Scalar, Signature, Type};

/// Source checks awaiting concrete types and categories in a graph instance.
pub(crate) struct GraphDestinations {
    sources: super::ReadSources,
    expressions: HashSet<Location>,
    /// GEN-7/8: only reads already classified as projections need a
    /// second check. An operator first classified in the instance
    /// checks its arguments there, before any implicit success read.
    projections: HashSet<Location>,
    captures: HashSet<Location>,
    /// EXPR-18: an unassigned compound read awaits its binding category.
    compound_reads: bool,
    unsettled_arguments: HashSet<Location>,
    /// GEN-7: calls whose inference will itself judge their requirements.
    inferring: HashSet<Location>,
    index_bases: HashSet<Location>,
    /// Reads whose base or tuple index category awaited selection (GEN-19e, FN-3).
    unsettled_indices: HashSet<Location>,
    list_assignments: HashSet<Location>,
    /// The sets and dictionaries whose key type the source did not know (EXPR-9).
    unsettled_keys: HashSet<Location>,
    /// EXPR-33: the values of dictionaries that fit only where a key, whose
    /// category awaited selection, is a connection ([`waiting_values`]).
    waiting_values: HashSet<Location>,
    unsettled_iterations: HashSet<Location>,
    /// The sequences of loops already reported in source (CTRL-12, CTRL-15).
    rejected_sequences: HashSet<Location>,
    replay_source: bool,
}

/// ERR-7: captures whose calls still need roles from the instance.
fn pending_captures(body: &Body) -> HashSet<Location> {
    let mut captures = HashSet::new();
    crate::instance_set::walk_nested_calls(&body.statements, &mut |value| {
        if let ExprKind::Capture { call, .. } = &value.kind
            && call.category == ValueCategory::Unsettled
        {
            captures.insert(call.at);
        }
    });
    captures
}

/// EXPR-33, EXPR-9: the values of the dictionary `value` whose type is not
/// its column's, where no key is known to be a connection and one may be. A
/// call takes what lifting passes of them (FN-12), and a literal the
/// connections as they are.
fn waiting_values(value: &Expr) -> Vec<Location> {
    let Type::Dict { value: column, .. } = &value.ty else {
        return Vec::new();
    };
    let pairs: Vec<(&Expr, &Expr)> = match &value.kind {
        ExprKind::Pairs(entries) => entries.iter().map(|(key, held)| (key, held)).collect(),
        // A program's candidate takes each pair as a tuple.
        ExprKind::Call {
            arguments,
            form: hir::Form::Written,
            ..
        } => arguments
            .iter()
            .filter_map(|argument| match &argument.value.kind {
                ExprKind::Tuple(parts) => Some((parts.first()?, parts.get(1)?)),
                _ => None,
            })
            .collect(),
        _ => return Vec::new(),
    };
    let keys = pairs.iter().map(|(key, _)| key.category);
    if keys.fold(ValueCategory::Value, join_categories) != ValueCategory::Unsettled {
        return Vec::new();
    }
    pairs
        .into_iter()
        .filter(|(_, held)| held.category == ValueCategory::Connection)
        .filter(|(_, held)| whole(&held.ty) && held.ty != **column)
        .map(|(_, held)| held.at)
        .collect()
}

impl GraphDestinations {
    /// Remembers what the generic body could not check before selection.
    pub(crate) fn pending(body: &Body, sources: super::ReadSources, compound_reads: bool) -> Self {
        let mut expressions = HashSet::new();
        let mut replay_source = false;
        let mut projections = HashSet::new();
        let mut unsettled_arguments = HashSet::new();
        let mut inferring = HashSet::new();
        let mut index_bases = HashSet::new();
        let mut unsettled_indices = HashSet::new();
        let mut list_assignments = HashSet::new();
        let mut unsettled_keys = HashSet::new();
        let mut waiting = HashSet::new();
        let mut unsettled_iterations = HashSet::new();
        let mut rejected_sequences = HashSet::new();
        hir::walk_statement_nodes(&body.statements, &mut |node| {
            if let Some((sequence, names)) = looped_over(&node)
                && !open(&sequence.ty)
                && (iteration_types(&sequence.ty, names).is_none()
                    || changing_sequence(sequence, sequence.category))
            {
                rejected_sequences.insert(sequence.at);
            }
            let value = match node {
                Node::Expression(value) => value,
                Node::Statement(Stmt::Assign {
                    local,
                    operator: None,
                    value,
                    ..
                }) => {
                    if matches!(&body.locals[*local].ty, Type::List { element, .. } if !whole(element))
                        && matches!(&value.kind, ExprKind::Sequence(_))
                    {
                        list_assignments.insert(value.at);
                    }
                    return;
                }
                _ => return,
            };
            if !whole(&value.ty) {
                expressions.insert(value.at);
            }
            if matches!((&value.kind, &value.ty), (ExprKind::Pairs(_), Type::Dict { key, .. }) | (ExprKind::Sequence(_), Type::Set(key)) if !whole(key))
            {
                unsettled_keys.insert(value.at);
            }
            waiting.extend(waiting_values(value));
            match &value.kind {
                ExprKind::Range { lower, upper } => {
                    for bound in [lower, upper] {
                        if bound.category == ValueCategory::Unsettled {
                            unsettled_iterations.insert(bound.at);
                        }
                    }
                }
                ExprKind::ListComprehension {
                    composition: true,
                    sequence,
                    ..
                } if !matches!(sequence.kind, ExprKind::Range { .. })
                    && (sequence.category == ValueCategory::Unsettled || open(&sequence.ty)) =>
                {
                    unsettled_iterations.insert(sequence.at);
                }
                _ => {}
            }
            if let ExprKind::Index { base, index } = &value.kind
                && !whole(&base.ty)
                && !matches!(
                    atomic_payload(indexed_payload(&base.ty)),
                    Type::Tuple(_) | Type::Set(_)
                )
            {
                // Source already checked a known tuple's position or
                // rejected a set, even with unknown element types.
                index_bases.insert(value.at);
                // GEN-7i: folding a retained index such as I + 1 needs
                // the instance's arguments after the base settles.
                replay_source |= index_uses_generic_value(index);
            }
            if let ExprKind::Index { base, index } = &value.kind
                && (matches!(atomic_payload(indexed_payload(&base.ty)), Type::Tuple(_))
                    && index.category == ValueCategory::Unsettled
                    || base.category == ValueCategory::Unsettled)
            {
                unsettled_indices.insert(value.at);
            }
            if let ExprKind::Call { arguments, .. } = &value.kind {
                if super::lifting::pending_function_inference(&value.kind) {
                    inferring.insert(value.at);
                }
                for argument in arguments {
                    if argument.value.category == ValueCategory::Unsettled {
                        unsettled_arguments.insert(argument.value.at);
                    }
                }
            }
            // GEN-7/8: a projection can retain a written constraint
            // even when its container already has a known shape.
            if let ExprKind::DeferredMember { base, .. }
            | ExprKind::Field { base, .. }
            | ExprKind::ErrorPart { base, .. }
            | ExprKind::Index { base, .. }
            | ExprKind::Payload { result: base, .. } = &value.kind
                && (!whole(&value.ty)
                    || !whole(&base.ty)
                    || super::attribute_reads::pending_tuple_entry(&value.kind))
            {
                projections.insert(value.at);
            }
            replay_source |= match &value.kind {
                ExprKind::DeferredBinary { configuration, .. }
                | ExprKind::DeferredNegation { configuration, .. } => !configuration.is_empty(),
                ExprKind::Call {
                    callee: Callee::DeferredOperator(_),
                    ..
                } => true,
                ExprKind::Call {
                    callee: Callee::Function { contextual, .. },
                    ..
                } => !contextual.is_empty(),
                ExprKind::Construct { pending, .. } => pending.rereads(),
                _ => false,
            };
        });
        replay_source |= !projections.is_empty()
            && sources.records.as_ref().is_some_and(|records| {
                records
                    .keys()
                    .any(|(_, role, at)| *role == super::Read::Generics && projections.contains(at))
            });
        // EXPR-9: so does a dictionary key or value kept for its column's type.
        replay_source |= sources.entries.is_some();
        // GEN-5: so do brackets whose key takes its type from a candidate.
        replay_source |= sources.brackets.is_some();
        Self {
            sources,
            expressions,
            projections,
            captures: pending_captures(body),
            compound_reads,
            unsettled_arguments,
            inferring,
            index_bases,
            unsettled_indices,
            list_assignments,
            unsettled_keys,
            waiting_values: waiting,
            unsettled_iterations,
            rejected_sequences,
            replay_source,
        }
    }

    /// CTRL-15: a sequence may turn out a connection whose members change
    /// only once its type and category have settled here. Gives the
    /// sequences that reject, which nothing more is said of.
    fn reject_changing_sequences(
        &self,
        typer: &mut Typer<'_>,
        statements: &[Stmt],
    ) -> HashSet<Location> {
        let mut rejected = HashSet::new();
        hir::walk_statement_nodes(statements, &mut |node| {
            if let Some((sequence, _)) = looped_over(&node)
                && !self.rejected_sequences.contains(&sequence.at)
                && changing_sequence(sequence, typer.category(sequence))
                && rejected.insert(sequence.at)
            {
                typer
                    .results
                    .diagnostics
                    .emit(changing_sequence_error(sequence));
            }
        });
        rejected
    }

    /// Record the concrete categories and recover the types that turn on
    /// them, then fit those types as source typing fits its known types.
    pub(crate) fn settle(
        &self,
        program: &Program,
        (module, declaration): (usize, usize),
        (signature, map, test_candidates): (
            &Signature,
            &[(Location, &Argument)],
            Option<crate::TestCandidateScope>,
        ),
        body: &mut Body,
        diagnostics: &mut Diagnostics,
        place_required: &dyn Fn(&mut Expr),
    ) {
        // In source a later assignment may have a known category while
        // the initializer still awaits selection. The first value now
        // decides the category, including for a `var` with no initializer.
        hir::walk_statement_nodes(&body.statements, &mut |node| match node {
            Node::Statement(Stmt::Declare { local, .. }) => {
                body.locals[*local].category = ValueCategory::Unsettled;
            }
            Node::Statement(Stmt::For { names, .. }) => {
                for &local in names {
                    body.locals[local].category = ValueCategory::Unsettled;
                }
            }
            Node::Expression(Expr {
                kind:
                    ExprKind::ListComprehension {
                        composition: true,
                        names,
                        ..
                    },
                ..
            }) => {
                for &binding in names {
                    body.locals[binding].category = ValueCategory::Unsettled;
                }
            }
            _ => {}
        });
        let owner = &program.modules[module];
        let (written, calls) = if self.replay_source {
            super::tables(owner)
        } else {
            (HashMap::new(), HashMap::new())
        };
        let reading = if self.replay_source
            && let Detail::Callable(declared) = &owner.details[declaration]
        {
            // EXPR-10 and GEN-8: a contextual option is still read in
            // the scope and generic instance that wrote it.
            Some(Signature {
                generics: super::candidates::in_instance(declared, map).generics,
                ..signature.clone()
            })
        } else {
            None
        };
        let selecting = RefCell::new(Vec::new());
        let found = Tables {
            annotations: &written,
            applications: &calls,
            selecting: &selecting,
        };
        let env = super::Env {
            inputs: super::InstanceInputs {
                arguments: self.replay_source.then(|| {
                    map.iter()
                        .map(|(at, argument)| (*at, (*argument).clone()))
                        .collect()
                }),
                ..Default::default()
            },
            ..super::Env::new(
                program,
                owner,
                &owner.declarations[declaration],
                reading.as_ref().unwrap_or(signature),
                found,
            )
            .with_test_candidates(test_candidates)
        };
        let reported = diagnostics.len();
        let mut typer = Typer::from_env(env, found.selecting, diagnostics);
        typer.sources = self.sources.clone();
        typer.modes.enter_graph();
        record_with(program, body, true, Some(&mut typer), Some(place_required));
        typer.flow.replace_locals(body.locals.clone());
        let rejected = self.reject_changing_sequences(&mut typer, &body.statements);
        if !self.expressions.is_empty()
            || !self.list_assignments.is_empty()
            || !self.unsettled_indices.is_empty()
            || !self.unsettled_iterations.is_empty()
            || !self.waiting_values.is_empty()
        {
            let mut matched = HashSet::new();
            hir::walk_statement_nodes_mut(&mut body.statements, &mut |node| {
                self.fit_destination(&mut typer, node, &rejected, &mut matched);
            });
            record(program, body, true);
        }
        // GEN-8, ERR-9: a call that waits for something still waits for good.
        hir::walk_statements(&body.statements, &mut |value| {
            typer.report_unsettled_call(value, reported);
        });
        if !self.captures.is_empty() {
            // ERR-7, FN-17: placement settles the calls in anonymous
            // bodies using their own parameters and captures.
            crate::instance_set::walk_nested_calls(&body.statements, &mut |value| {
                if let ExprKind::Capture { call, .. } = &value.kind
                    && self.captures.contains(&call.at)
                {
                    typer.check_capture_phase(call, call.category, None);
                }
            });
        }
        if !self.unsettled_arguments.is_empty() {
            hir::walk_statements(&body.statements, &mut |value| {
                if let kind @ ExprKind::Call { .. } = &value.kind {
                    // FN-9: use the graph's injected locals and typed
                    // aliases to recognize the same store as source typing.
                    let connected = |_: &Typer<'_>, value: &Expr| {
                        self.unsettled_arguments.contains(&value.at)
                            && value.category == ValueCategory::Connection
                    };
                    typer.store_call(kind, connected);
                    if let Some(selected) = super::Selected::of(program, kind) {
                        typer.configuration_connections(&selected, connected);
                    }
                }
            });
        }
        if self.compound_reads {
            check_compound_reads(&mut typer, body, &mut HashSet::new());
        }
        check_control(
            &mut typer,
            &body.statements,
            owner.graph_return_checks[declaration].as_ref(),
        );
    }

    fn fit_destination(
        &self,
        typer: &mut Typer<'_>,
        node: NodeMut<'_>,
        rejected: &HashSet<Location>,
        matched: &mut HashSet<usize>,
    ) {
        if let NodeMut::Expression(value) = &node
            && self.projections.contains(&value.at)
            && whole(&value.ty)
        {
            typer.check_settled_projection(value);
        }
        let (value, expected, place, input) = match node {
            NodeMut::Statement(Stmt::Return {
                value: Some(value), ..
            }) => {
                let Some(expected) = &typer.env.signature.result else {
                    return;
                };
                (value, expected.clone(), "the function's result", true)
            }
            NodeMut::Statement(Stmt::Declare {
                local,
                value: Some(value),
            }) => (
                value,
                typer.flow.locals()[*local].ty.clone(),
                "the type written for it",
                false,
            ),
            NodeMut::Statement(Stmt::Assign { local, value, .. }) => {
                let expected = typer.flow.locals()[*local].ty.clone();
                if self.list_assignments.contains(&value.at)
                    && let Type::List { element, size } = &expected
                    && matches!(&value.ty, Type::List { size: given, .. } if given == size)
                    && whole(element)
                    && let ExprKind::Sequence(entries) = &mut value.kind
                    && entries.iter().all(|entry| whole(&entry.ty))
                {
                    // EXPR-3, EXPR-5: the initializer's type is the
                    // expected type of the assigned literal and its entries.
                    for entry in entries {
                        *entry = typer.fit(entry.clone(), element, "an element");
                    }
                    value.ty = expected;
                    return;
                }
                (value, expected, "the type of the `var`", false)
            }
            NodeMut::Statement(Stmt::AssignPlace { place, value, .. }) => {
                (value, place.ty.clone(), "the type of the place", false)
            }
            NodeMut::Statement(Stmt::While {
                condition: Some(condition),
                ..
            }) => {
                self.fit_condition(typer, condition);
                return;
            }
            NodeMut::Statement(Stmt::For {
                names, sequence, ..
            }) => {
                if self.known(sequence) && !rejected.contains(&sequence.at) {
                    *sequence = typer.received(sequence.clone(), iterates);
                    typer.loop_bindings(sequence, names.len());
                }
                return;
            }
            NodeMut::Statement(Stmt::Switch {
                selector,
                cases,
                covered,
                ..
            }) => {
                self.fit_switch(typer, selector, cases);
                *covered = covers_every_value(typer.env.program, selector, cases, false);
                return;
            }
            NodeMut::Expression(Expr {
                kind: ExprKind::Range { lower, upper },
                ..
            }) => {
                for (bound, name) in [(lower, RANGE_LOWER), (upper, RANGE_UPPER)] {
                    self.fit(typer, bound, &Type::Scalar(Scalar::I64), name, false);
                    if self.unsettled_iterations.contains(&bound.at)
                        && let Some(report) = range_connection(bound, name, typer.category(bound))
                    {
                        typer.results.diagnostics.emit(report);
                    }
                }
                return;
            }
            NodeMut::Expression(Expr {
                kind:
                    ExprKind::ListComprehension {
                        composition: true,
                        names,
                        sequence,
                        entry,
                        collection_size,
                        ..
                    },
                ty,
                at,
                ..
            }) => {
                if !rejected.contains(&sequence.at) {
                    self.fit_comprehension_sequence(
                        typer,
                        sequence,
                        (names.len(), collection_size.as_deref()),
                        ty,
                        *at,
                    );
                }
                let Type::List { element, .. } = ty else {
                    return;
                };
                (entry.as_mut(), (**element).clone(), "this list entry", true)
            }
            NodeMut::Expression(Expr {
                kind:
                    ExprKind::If {
                        condition,
                        then,
                        otherwise,
                        inference,
                    },
                ty,
                ..
            }) => {
                self.fit_condition(typer, condition);
                if whole(ty) {
                    if matches!(inference, IfInference::None | IfInference::Then) {
                        self.fit_branch(typer, then, ty);
                    }
                    if matches!(inference, IfInference::None | IfInference::Otherwise)
                        && let Some(otherwise) = otherwise
                    {
                        self.fit_branch(typer, otherwise, ty);
                    }
                }
                return;
            }
            NodeMut::Expression(Expr {
                kind: ExprKind::Call {
                    callee, arguments, ..
                },
                at,
                ..
            }) => {
                let before = typer.results.diagnostics.len();
                self.fit_arguments(typer, callee, arguments);
                if typer.results.diagnostics.len() == before {
                    self.check_requires(typer, *at, callee, arguments);
                }
                return;
            }
            // EXPR-6: keep both operand reads inside the intrinsic
            // expression, so the right operand remains short-circuited.
            NodeMut::Expression(Expr {
                kind:
                    ExprKind::Unary {
                        operator: UnaryOperator::Not,
                        operand,
                    },
                ..
            }) => (operand.as_mut(), BOOL, "the operand of `!`", false),
            NodeMut::Expression(Expr {
                kind:
                    ExprKind::Binary {
                        operator: operator @ (BinaryOperator::And | BinaryOperator::Or),
                        left,
                        right,
                        ..
                    },
                ..
            }) => {
                let place = format!("an operand of `{}`", operator.symbol());
                self.fit(typer, left, &BOOL, &place, false);
                self.fit(typer, right, &BOOL, &place, false);
                return;
            }
            NodeMut::Expression(Expr {
                kind:
                    ExprKind::Binary {
                        operator: BinaryOperator::Equal | BinaryOperator::NotEqual,
                        left,
                        right,
                        ..
                    },
                ..
            }) => {
                // ERR-15: keep the intrinsic comparison in source order
                // and take the settled result's form beside `null`.
                let (operand, null) = match (&left.kind, &right.kind) {
                    (_, ExprKind::Literal(Value::Null)) => (left, right),
                    (ExprKind::Literal(Value::Null), _) => (right, left),
                    _ => return,
                };
                if self.known(operand) && matches!(operand.ty, Type::Result { .. }) {
                    **operand = typer.operand_form((**operand).clone(), &null.ty, true);
                }
                return;
            }
            NodeMut::Expression(Expr {
                kind: ExprKind::Tagged { success, payload },
                ty: Type::Result { value, error },
                ..
            }) => {
                let (side, place) = tagged_side(*success, value, error);
                (payload.as_mut(), side.clone(), place, false)
            }
            NodeMut::Expression(Expr {
                kind: ExprKind::Error { message, code },
                ..
            }) => {
                let [(text, message_place), (optional, code_place)] = error_fields();
                self.fit(typer, message, &text, message_place, false);
                if let Some(code) = code {
                    self.fit(typer, code, &optional, code_place, false);
                }
                return;
            }
            NodeMut::Expression(Expr {
                kind: ExprKind::TagTest { success, value },
                ..
            }) => {
                if self.known(value) {
                    typer.check_tag_test(*success, &value.ty, value.at);
                }
                return;
            }
            NodeMut::Expression(Expr {
                kind:
                    ExprKind::Construct {
                        arguments,
                        infer_types,
                        pending,
                        ..
                    },
                ty,
                at,
                ..
            }) => {
                self.fit_fields(typer, ty, (arguments, pending), *infer_types, *at);
                return;
            }
            // TYPE-16: the constructor already bound each named
            // property to a slot. Reuse its property types and fit.
            NodeMut::Expression(Expr {
                kind: ExprKind::Delta { arguments },
                ty: Type::Delta(of),
                ..
            }) => {
                let Some(properties) = typer.env.program.delta_properties(of) else {
                    return;
                };
                for argument in arguments {
                    if let Some((name, expected)) =
                        argument.parameter.and_then(|slot| properties.get(slot))
                        && whole(expected)
                    {
                        let place = format!("the property `{name}`");
                        self.fit(typer, &mut argument.value, expected, &place, false);
                    }
                }
                return;
            }
            // EXPR-5 and EXPR-9: use the types already established for
            // these entries, without inferring a new container shape.
            NodeMut::Expression(Expr {
                kind: ExprKind::Tuple(entries),
                ty: Type::Tuple(types),
                ..
            }) => {
                for (entry, ty) in entries.iter_mut().zip(types) {
                    if whole(ty) {
                        self.fit(typer, entry, ty, "this element of the tuple", false);
                    }
                }
                return;
            }
            NodeMut::Expression(Expr {
                kind: ExprKind::Sequence(entries),
                ty: Type::List { element, .. },
                at,
                ..
            }) if whole(element) && !self.list_assignments.contains(at) => {
                let settled = self.expressions.contains(at);
                for entry in entries {
                    self.fit_entry(typer, entry, element, "an element", (settled, false));
                }
                return;
            }
            NodeMut::Expression(Expr {
                kind: ExprKind::Sequence(entries),
                ty: ty @ Type::Set(_),
                at,
                ..
            }) => {
                self.check_key(typer, ty, *at, matched);
                let Type::Set(element) = &*ty else {
                    unreachable!()
                };
                if !whole(element) {
                    return;
                }
                let settled = self.expressions.contains(at);
                let element = &element.without_key_parts();
                for entry in entries {
                    // EXPR-33, FN-12: lifting passes its value.
                    if typer.lifted_entry(entry, element) {
                        continue;
                    }
                    self.fit_entry(typer, entry, element, "an element", (settled, false));
                }
                return;
            }
            NodeMut::Expression(Expr {
                kind: ExprKind::Pairs(entries),
                ty: ty @ Type::Dict { .. },
                at,
                ..
            }) => {
                self.check_key(typer, ty, *at, matched);
                let Type::Dict { key, value } = &*ty else {
                    unreachable!("the pattern names a dictionary");
                };
                let settled = (self.expressions.contains(at), true);
                let key = &key.without_key_parts();
                // EXPR-33, FN-12: a key that is a connection makes this a
                // call, and lifting passes the value of each part.
                let called = entries.iter().any(|(key, _)| typer.composes(key));
                let passed = |typer: &Typer<'_>, entry: &Expr, ty: &Type| {
                    called && typer.lifted_entry(entry, ty)
                };
                for (entry_key, entry_value) in entries {
                    if whole(key) && !passed(typer, entry_key, key) {
                        self.fit_entry(typer, entry_key, key, "a dictionary's key", settled);
                    }
                    if whole(value) && !passed(typer, entry_value, value) {
                        let place = "a dictionary's value";
                        if !called && self.waiting_values.contains(&entry_value.at) {
                            *entry_value = typer.fit(entry_value.clone(), value, place);
                        } else {
                            self.fit_entry(typer, entry_value, value, place, settled);
                        }
                    }
                }
                return;
            }
            NodeMut::Expression(Expr {
                kind: ExprKind::Index { base, index },
                at,
                ..
            }) => {
                let pending = (
                    self.index_bases.contains(at),
                    self.unsettled_indices.contains(at),
                );
                let writing = typer.assigns_brackets(*at);
                self.fit_index(typer, base, index, (pending, writing));
                return;
            }
            _ => return,
        };
        self.fit(typer, value, &expected, place, input);
    }

    fn fit(&self, typer: &mut Typer<'_>, value: &mut Expr, ty: &Type, place: &str, input: bool) {
        if self.known(value) && value.ty != *ty {
            *value = if input {
                typer.fit_input(value.clone(), ty, place)
            } else {
                typer.fit(value.clone(), ty, place)
            };
        }
    }

    /// EXPR-9: fits an entry of a collection to the type its entries share.
    /// One `settled` only in this graph constrains the entries that were
    /// already known as well as those that just settled. With `parts`, as in
    /// a dictionary, a later entry is read with the first one's type as its
    /// place, and otherwise it has to be of that type itself.
    fn fit_entry(
        &self,
        typer: &mut Typer<'_>,
        entry: &mut Expr,
        ty: &Type,
        place: &str,
        (settled, parts): (bool, bool),
    ) {
        if !settled {
            self.fit(typer, entry, ty, place, false);
        } else if matches!(entry.kind, ExprKind::Literal(Value::Null))
            && matches!(ty, Type::Nullable(_))
        {
            entry.ty = ty.clone();
        } else if whole(&entry.ty) && entry.ty != *ty {
            let place = format!("{place}, as the first is,");
            *entry = if parts {
                typer.fit_parts(entry.clone(), ty, &place)
            } else {
                typer.fit(entry.clone(), ty, &place)
            };
        }
    }

    fn known(&self, value: &Expr) -> bool {
        self.expressions.contains(&value.at) && whole(&value.ty)
    }

    fn fit_condition(&self, typer: &mut Typer<'_>, value: &mut Expr) {
        if self.known(value) {
            *value = typer.fit_condition(value.clone());
        }
    }

    /// EXPR-17: the result has exactly as many entries as the iterable.
    /// An expected extent may have stood in for a shape still unknown at source.
    fn fit_comprehension_sequence(
        &self,
        typer: &mut Typer<'_>,
        sequence: &mut Expr,
        (names, collection_size): (usize, Option<&Constant>),
        expected: &Type,
        at: Location,
    ) {
        if !self.unsettled_iterations.contains(&sequence.at) {
            return;
        }
        if self.known(sequence) {
            *sequence = typer.received(sequence.clone(), iterates);
            // EXPR-17, CTRL-12: the names fit the collection now known,
            // as a `for` statement's do.
            let before = typer.results.diagnostics.len();
            typer.loop_bindings(sequence, names);
            if typer.results.diagnostics.len() != before {
                return;
            }
        }
        let over = typer.category(sequence);
        if over == ValueCategory::Unsettled || open(&sequence.ty) {
            return;
        }
        let extent = composed_extent(&sequence.ty, over, collection_size);
        if extent.is_none() && !counted_when_built(sequence, over) {
            typer
                .results
                .diagnostics
                .emit(comprehension_extent_error(sequence.at));
            return;
        }
        // EXPR-17: a count known only when the graph is built gives a
        // `list<T>` with no size, which a fixed destination rejects.
        if let Type::List {
            element,
            size: Some(_),
        } = expected
        {
            let actual = Type::List {
                element: element.clone(),
                size: extent.cloned(),
            };
            typer.conforms(&actual, expected, at, "the expected list type");
        }
    }

    /// A previously unknown base may need its result or nullable value
    /// read, and a newly known index must fit the selected collection.
    /// Check fixed-list bounds when the base settles. A tuple also needs
    /// the index's category to settle (EXPR-7, GEN-21, FN-3).
    fn fit_index(
        &self,
        typer: &mut Typer<'_>,
        base: &mut Expr,
        index: &mut Expr,
        ((base_kind_pending, category_pending), writing): ((bool, bool), bool),
    ) {
        let base_settled = self.known(base);
        let received = indexed_payload(&base.ty);
        if base_kind_pending {
            typer.check_index_base(received, base.at, writing);
        }
        if base_settled && received != &base.ty && index_collection(received) {
            *base = typer.index_receiver(base.clone());
        }
        if base_kind_pending || category_pending {
            typer.check_element_read(base);
        }
        if let Some((expected, _)) = index_operand(&base.ty)
            && whole(&index.ty)
            && (base_settled || self.known(index))
            && index.ty != *expected
        {
            *index = typer.fit_index_operand(index.clone(), &base.ty);
        }
        if (base_kind_pending || category_pending)
            && whole(&index.ty)
            && matches!(atomic_payload(&base.ty), Type::Tuple(_))
        {
            typer.tuple_index(&base.ty, index, None, true);
        } else if base_kind_pending && whole(&index.ty) {
            typer.check_list_index(&base.ty, index, None);
        }
    }

    /// A deferred selector or label is checked at its concrete CTRL-15 switch.
    fn fit_switch(&self, typer: &mut Typer<'_>, selector: &mut Expr, cases: &mut [hir::Case]) {
        let selector_settled = self.known(selector);
        if !selector_settled && !cases.iter().any(|case| self.known(&case.label)) {
            return;
        }
        if selector_settled {
            *selector = typer.switch_selector(selector.clone());
        }
        let (ty, _) = typer.switch_type(selector);
        if open(&ty) {
            return;
        }
        let mut members = HashMap::<usize, (Location, bool)>::new();
        for case in cases {
            let mut replayed = false;
            if selector_settled
                && case.value.is_none()
                && case.label.ty == Type::Unknown
                && matches!(case.label.kind, ExprKind::Unread)
                && let Some(node) = typer
                    .retained_operand(super::Read::Leaf, case.label.at)
                    .map(|label| ungrouped(label.retain()))
                && node.direct()
                && node.implied()
            {
                // TYPE-7: the source label needed the selector's enum.
                case.label = typer.expression(&node, Some(&ty));
                replayed = true;
            }
            if whole(&case.label.ty) && (selector_settled || self.known(&case.label)) {
                case.label = typer.fit(case.label.clone(), &ty, "the selector");
                if case.value.is_none()
                    && case.label.ty == ty
                    && let ExprKind::EnumMember { member, .. } = case.label.kind
                {
                    case.value = Some(hir::LabelValue::Member(member));
                }
            }
            if case.label.ty == ty
                && let Some(hir::LabelValue::Member(member)) = case.value
            {
                // TYPE-7 gives each member of this enum a unique value.
                // Source already checked a repeat between its own labels.
                if let Some((first, seen_at_source)) = members.get_mut(&member) {
                    if replayed || !*seen_at_source {
                        typer
                            .results
                            .diagnostics
                            .emit(duplicate_switch_label(case.label.at, *first));
                    }
                    *seen_at_source |= !replayed;
                } else {
                    members.insert(member, (case.label.at, !replayed));
                }
            }
        }
    }

    /// CTRL-10: a block tail gives the branch its value, which must fit
    /// the type the source or the now-settled branches established.
    fn fit_branch(&self, typer: &mut Typer<'_>, branch: &mut Expr, ty: &Type) {
        if let ExprKind::Block {
            value: Some(tail), ..
        } = &mut branch.kind
            && self.known(tail)
        {
            self.fit(typer, tail, ty, "the value of this block", true);
            branch.ty = tail.ty.clone();
        }
    }

    /// GEN-2b (item 4), TYPE-5: every field of a construction of `ty` has
    /// settled and none decides its type pack. Each field kept for this
    /// reports the context it lacks, as where no graph settles first.
    fn report_open_fields(
        &self,
        typer: &mut Typer<'_>,
        (ty, at): (&Type, Location),
        (fields, contextual): (&[hir::Argument], &[hir::ContextualArgument]),
    ) {
        let Type::Named {
            module,
            declaration,
            ..
        } = ty
        else {
            return;
        };
        let program = typer.env.program;
        let Detail::Struct(structure) = &program.modules[*module].details[*declaration] else {
            return;
        };
        let open: Vec<_> = structure
            .generics
            .iter()
            .filter(|generic| is_pack(generic))
            .map(|generic| generic.at)
            .collect();
        if open.is_empty()
            || fields
                .iter()
                .any(|field| waiting_for_input(typer, &field.value))
        {
            return;
        }
        // GEN-30: a field that spreads a pack beside no other gives its width.
        let generics = structure.generics.as_slice();
        let inputs = offered_fields(structure, (fields, contextual));
        let settled = settled_packs(&inputs, generics);
        let bound = |index: usize| settled[index].clone();
        let unbound: Vec<_> = (generics.iter().enumerate())
            .filter(|(index, generic)| open.contains(&generic.at) && bound(*index).is_none())
            .map(|(_, generic)| generic.at)
            .collect();
        for source in contextual {
            let Some(member) = fields[source.position]
                .parameter
                .and_then(|slot| structure.members.get(slot))
            else {
                continue;
            };
            if let Some(node) = typer.contextual_source(source.at) {
                let from = typer.results.diagnostics.len();
                typer.index_instance_locals();
                let place = bind_packs(&member.ty, generics, &bound);
                let given = (generics, unbound.as_slice());
                typer.report_missing_context(&node, &place, given, (from, false));
                // GEN-10d: where one tuple spreads two packs, no position is
                // known, and the parts there say what they lack on their own.
                if typer.results.diagnostics.len() == from && spreads_two_packs(&place, generics) {
                    typer.read_unplaced(&node, &place, given, from);
                }
                if typer.results.diagnostics.len() == from {
                    typer.fit_known_place(&node, &place, given);
                }
            }
        }
        // A tuple that lacks a type still gives a width: what it lacks is told.
        let silent = |offer: &Type| {
            let offer = not_null(Some(offer)).unwrap_or(offer);
            matches!(offer, Type::Unknown | Type::Result { .. })
        };
        // GEN-8, ERR-9: a pack that no field says anything of, as an `err`
        // beside it does not, is told at the construction.
        let unresolved: Vec<_> = (generics.iter())
            .filter(|generic| unbound.contains(&generic.at))
            .filter(|generic| {
                (inputs.iter()).all(|(ty, offer)| {
                    let place = bind_packs(ty, generics, &bound);
                    !mentions(ty, &[generic.at])
                        || silent(offer)
                        // GEN-10d: a width that two open packs share.
                        || spreads_two_packs(&place, generics)
                            && !places_pack(&place, offer, generic.at, generics)
                })
            })
            .map(|generic| format!("`{}`", generic.name))
            .collect();
        let rejected = fields
            .iter()
            .any(|field| matches!(field.value.kind, ExprKind::Unread));
        if !unresolved.is_empty() && !rejected && !typer.explained(at, 0) {
            let name = &program.modules[*module].declarations[*declaration].name;
            typer.results.diagnostics.emit(unresolved_construction(
                at,
                name,
                &unresolved.join(", "),
            ));
        }
    }

    /// EXPR-9, TYPE-1: check the key once its type has settled.
    fn check_key(
        &self,
        typer: &mut Typer<'_>,
        ty: &Type,
        at: Location,
        matched: &mut HashSet<usize>,
    ) {
        if !self.unsettled_keys.contains(&at) {
            return;
        }
        // ERR-9: selection may already have reported this literal's key.
        // Match the failing argument and problem in either checking order.
        let mut literal = Diagnostics::new();
        crate::key_types::check_inferred_key(typer.env.program, ty, at, &mut literal);
        if literal.is_empty() {
            return;
        }
        // ERR-9: two literals in a single tuple can have identical bad
        // keys. Each earlier report accounts for just one occurrence.
        for (index, call) in typer.results.diagnostics.as_slice().iter().enumerate() {
            if !call.related.is_empty()
                && crate::key_types::call_key_already_reported(call, &literal)
                && matched.insert(index)
            {
                return;
            }
        }
        typer.results.diagnostics.emit(literal.remove(0));
    }

    /// TYPE-5: the selected struct type supplies each constructor field's type.
    fn fit_fields(
        &self,
        typer: &mut Typer<'_>,
        ty: &Type,
        (arguments, pending): (&mut [hir::Argument], &mut hir::PendingFields),
        infer_types: bool,
        at: Location,
    ) {
        let completed = self.expressions.contains(&at) && whole(ty);
        if infer_types && self.expressions.contains(&at) && !completed {
            self.report_open_fields(typer, (ty, at), (arguments, &pending.contextual));
        }
        if !completed && !arguments.iter().any(|argument| self.known(&argument.value)) {
            return;
        }
        let Type::Named {
            module,
            declaration,
            arguments: generic_arguments,
            widths,
            ..
        } = ty
        else {
            return;
        };
        let Detail::Struct(structure) = &typer.env.program.modules[*module].details[*declaration]
        else {
            return;
        };
        let Some(types) = typer.env.program.field_types(ty) else {
            return;
        };
        let before = typer.results.diagnostics.len();
        // GEN-2b, GEN-10c: a pack the fields decided only now has its final
        // width only now.
        if completed && std::mem::take(&mut pending.width) {
            typer.check_settled_pack(at, structure, generic_arguments);
        }
        for argument in arguments.iter_mut() {
            let Some(slot) = argument.parameter else {
                continue;
            };
            let Some((field, expected)) = structure.members.get(slot).zip(types.get(slot)) else {
                continue;
            };
            if !whole(expected) {
                continue;
            }
            let value = &mut argument.value;
            let field_expected = if typer.composes(value) {
                expected.clone()
            } else {
                field_value_type(expected)
            };
            let place = format!("the field `{}`", field.name);
            if (completed || self.known(value))
                && let Some(read) = contextual_field_tail(typer, block_tail(value), &field_expected)
            {
                let fitted = typer.fit(read, &field_expected, &place);
                resolve_contextual_tail(value, (fitted.kind, fitted.ty));
            } else if completed
                && infer_types
                && report_unfit_branch(typer, value, &field_expected, false)
            {
                // ERR-9: the branch is reported, and the field as a whole is not.
                value.ty = field_expected;
            } else if completed && whole(&value.ty) && value.ty != field_expected {
                // An earlier argument may decide a field's type only
                // now, even when this sibling was already known.
                if matches!(value.kind, ExprKind::Block { .. } | ExprKind::If { .. }) {
                    check_widened_tails(typer, value, &field_expected);
                }
                *value = typer.fit_parts(value.clone(), &field_expected, &place);
            } else {
                self.fit(typer, value, &field_expected, &place, false);
            }
        }
        // GEN-3, ERR-9: an inferred application checks its requirements
        // once its arguments fit and its type is concrete.
        if completed && infer_types && typer.results.diagnostics.len() == before {
            // TYPE-1: a field may use an inferred type as a key.
            crate::key_types::check_struct_application(
                typer.env.program,
                ty,
                at,
                Some((structure, arguments)),
                typer.results.diagnostics,
            );
            typer.struct_requires_met(
                at,
                (*module, *declaration),
                generic_arguments,
                widths.as_deref(),
                infer_types,
            );
        }
    }

    /// GEN-3, GEN-7: the `requires` of a function whose generic arguments
    /// the call's place gave where the body is declared, though an argument
    /// had no type yet. It was not judged there, and is once the instance
    /// gives the argument its type.
    fn check_requires(
        &self,
        typer: &mut Typer<'_>,
        at: Location,
        callee: &mut Callee,
        arguments: &[hir::Argument],
    ) {
        let Callee::Function {
            module,
            declaration,
            generics,
            type_packs,
            requirements,
            defaulted,
            defer_pack_members,
            ..
        } = callee
        else {
            return;
        };
        if generics.is_empty()
            || *defer_pack_members
            || self.inferring.contains(&at)
            || !arguments.iter().any(|argument| self.known(&argument.value))
            || generics.iter().enumerate().any(|(index, argument)| {
                matches!(argument, Argument::Type(ty) if !whole(ty))
                    && !type_packs.iter().any(|pack| pack.parameter == index)
            })
            || type_packs
                .iter()
                .any(|pack| pack.infer_from_arguments || !pack.types.iter().all(whole))
        {
            return;
        }
        typer.settled_requirements(
            at,
            (*module, *declaration),
            (generics, type_packs),
            (arguments, defaulted),
            (requirements, defer_pack_members),
        );
    }

    fn fit_arguments(
        &self,
        typer: &mut Typer<'_>,
        callee: &Callee,
        arguments: &mut [hir::Argument],
    ) {
        if !arguments.iter().any(|argument| self.known(&argument.value)) {
            return;
        }
        let Some((module, declaration)) = callee.declaration() else {
            let template = match callee {
                Callee::Anonymous(function) => &function.template,
                Callee::Parameter { parameter, .. } => {
                    let Some(slot) = typer.env.signature.parameters.get(*parameter) else {
                        return;
                    };
                    let Type::Function(template) = &slot.ty else {
                        return;
                    };
                    template
                }
                _ => return,
            };
            for argument in arguments {
                let Some(input) = argument
                    .parameter
                    .and_then(|slot| template.parameters.get(slot))
                else {
                    continue;
                };
                let place = input.name().map_or_else(
                    || "the function parameter".to_owned(),
                    |name| format!("the parameter `{name}`"),
                );
                // FN-12, FN-17: a value callback reads the same held input
                // when the connection becomes known in this instance.
                let ty = input.ty();
                if !typer.fixed_list_input(ty, template.value, &argument.value)
                    && !typer.lifted_window(ty, template.value, &argument.value, Takes::Parameters)
                    && !typer.lifted_atomic(ty, template.value, &argument.value, Takes::Parameters)
                {
                    self.fit(typer, &mut argument.value, ty, &place, true);
                }
            }
            return;
        };
        let owner = &typer.env.program.modules[module];
        let Detail::Callable(signature) = &owner.details[declaration] else {
            return;
        };
        let listed = owner.declarations[declaration].kind.role() == Some(Role::Value);
        let map: Vec<_> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .zip(callee.generics())
            .collect();
        let packs =
            super::dependent_packs::PackTypes::new(&signature.generics, callee.type_packs());
        let mut positions = HashMap::<usize, usize>::new();
        for argument in arguments {
            let Some(slot) = argument.parameter else {
                continue;
            };
            let Some(parameter) = signature.parameters.get(slot) else {
                continue;
            };
            let ty = if let Some(generic) = type_pack(parameter, &signature.generics) {
                let position = positions.entry(slot).or_default();
                let index = *position;
                *position += 1;
                let Some(ty) = callee
                    .type_packs()
                    .iter()
                    .find(|pack| pack.parameter == generic)
                    .and_then(|pack| pack.types.get(index))
                else {
                    continue;
                };
                ty.clone()
            } else {
                packs.project(&parameter.ty, &map).unwrap_or(Type::Unknown)
            };
            if self.known(&argument.value)
                && !matches!(ty, Type::Function(_))
                && !typer.fixed_list_input(&ty, listed, &argument.value)
                && !typer.lifted_window(&ty, listed, &argument.value, Takes::Parameters)
                && !typer.lifted_atomic(&ty, listed, &argument.value, Takes::Parameters)
            {
                self.fit(
                    typer,
                    &mut argument.value,
                    &ty,
                    &format!("the parameter `{}`", parameter.name),
                    true,
                );
            }
        }
    }
}

/// Whether each path of a graph returns.
#[ext(ReturnPaths)]
impl GraphReturnCheck {
    /// CTRL-6: each switch identified by source flow must cover every
    /// enum member or both values of a `bool` in the instance for every
    /// path to return.
    fn reaches_end(&self, typer: &Typer<'_>, statements: &[Stmt]) -> bool {
        let mut pending: HashSet<_> = self.0.iter().copied().collect();
        hir::walk_statement_nodes(statements, &mut |node| {
            if let Node::Statement(Stmt::Switch {
                selector,
                cases,
                at,
                ..
            }) = node
                && pending.contains(at)
                && covers_every_value(typer.env.program, selector, cases, false)
            {
                pending.remove(at);
            }
        });
        !pending.is_empty()
    }
}

/// GEN-1c, CTRL-10: two branches of a field can have kept structs of their own
/// until the field settled, and its type is then that of one of them. Judges
/// each such branch in the settled field, since the type of the whole says
/// nothing of the others. True where one does not fit, which it reports.
/// `apart` says that a branch beside this value has another type.
fn report_unfit_branch(typer: &mut Typer<'_>, value: &Expr, expected: &Type, apart: bool) -> bool {
    match &value.kind {
        ExprKind::Block {
            value: Some(tail),
            returns: false,
            ..
        } => report_unfit_branch(typer, tail, expected, apart),
        ExprKind::If {
            then,
            otherwise: Some(otherwise),
            inference,
            ..
        } => match inference {
            // CTRL-5: a branch that returns gives the field no value.
            IfInference::Then => report_unfit_branch(typer, then, expected, apart),
            IfInference::Otherwise => report_unfit_branch(typer, otherwise, expected, apart),
            IfInference::None | IfInference::Both => {
                let apart = apart || then.ty != otherwise.ty;
                report_unfit_branch(typer, then, expected, apart)
                    || report_unfit_branch(typer, otherwise, expected, apart)
            }
        },
        _ if apart && whole(&value.ty) && typer.may_widen(&value.ty) => {
            let before = typer.results.diagnostics.len();
            typer.fit_input(value.clone(), expected, "the value of this branch");
            typer.results.diagnostics.len() != before
        }
        _ => false,
    }
}

/// GEN-1c, CTRL-10: a widened field supplies the schema of keyed literals
/// at its value tails. Their operands have already been checked with the
/// facts established by the block statements and branch conditions (ERR-3).
/// A constructor that names its struct was read again before this, where
/// the fields settled ([`Typer::replay_widened_tails`], GEN-2e).
fn check_widened_tails(typer: &mut Typer<'_>, value: &Expr, expected: &Type) {
    match &value.kind {
        ExprKind::Block {
            value: Some(tail), ..
        } if whole(&value.ty) => {
            check_widened_tails(typer, tail, expected);
        }
        ExprKind::If {
            then,
            otherwise,
            inference,
            ..
        } => {
            for branch in inference.value_branches(&**then, otherwise.as_deref()) {
                check_widened_tails(typer, branch, expected);
            }
        }
        ExprKind::Construct { .. } | ExprKind::Call { .. } => {
            // TYPE-5, TYPE-14: a keyed literal takes the non-null schema.
            // The ordinary constructor check rejects an abstract one (TYPE-3).
            let schema = not_null(Some(expected)).unwrap_or(expected);
            let provisional = not_null(Some(&value.ty)).unwrap_or(&value.ty);
            if let Type::Named {
                module,
                declaration,
                ..
            } = schema
                && typer.widens(provisional, schema)
                && let Some(node) = contextual_tail_use(typer, value).map(ungrouped)
                && node.view().keyed()
            {
                let declared = &typer.env.program.modules[*module].declarations[*declaration];
                typer.report_abstract_construction(declared, node.list_at());
            }
        }
        _ => {}
    }
}

/// GEN-2 and CTRL-10: complete a field's contextual leaf without
/// rereading statements that already have their own scope and flow.
fn contextual_field_tail(typer: &mut Typer<'_>, tail: &Expr, expected: &Type) -> Option<Expr> {
    // EXPR-9, TYPE-10: selection can give a written list a count
    // before the field supplies its unsized place. As in sequence(),
    // that literal takes the field's shape. A bound list keeps its own.
    if matches!(tail.kind, ExprKind::Sequence(_))
        && whole(&tail.ty)
        && let Some(shape) = not_null(Some(expected))
        && super::fit::fixed_list_for_unsized(shape, &tail.ty)
    {
        let mut read = tail.clone();
        read.ty = shape.clone();
        return Some(read);
    }
    if whole(&tail.ty) {
        return None;
    }
    if let ExprKind::Tagged { success, payload } = &tail.kind
        && let Some(result @ Type::Result { value, error }) = not_null(Some(expected))
    {
        // ERR-2: fit the original payload to its side. Only a contextual
        // leaf can be read again, so its surrounding statements stay put.
        let (side, place) = tagged_side(*success, value, error);
        let mut value = (**payload).clone();
        if let Some(read) = contextual_field_tail(typer, block_tail(&value), side) {
            resolve_contextual_tail(&mut value, (read.kind, read.ty));
        } else if matches!(value.kind, ExprKind::Block { .. }) {
            check_widened_tails(typer, &value, side);
        }
        let payload = Box::new(typer.fit(value, side, place));
        return Some(Expr {
            at: tail.at,
            ty: result.clone(),
            kind: ExprKind::Tagged {
                success: *success,
                payload,
            },
            category: tail.category,
            widened: false,
        });
    }
    let node = ungrouped(contextual_tail_use(typer, tail)?);
    // TYPE-7, TYPE-14 and EXPR-9: the leaves themselves are contextual.
    let contextual = match () {
        _ if node.direct() && node.implied() => matches!(tail.kind, ExprKind::Unread),
        _ if node.empty_collection() => true,
        _ => matches!(tail.kind, ExprKind::Literal(Value::Null)),
    };
    contextual.then(|| {
        let mut read = typer.expression(&node, Some(expected));
        read.at = tail.at;
        read
    })
}

/// What a graph's `for` or loop form iterates, with the number of its names.
fn looped_over<'h>(node: &Node<'h>) -> Option<(&'h Expr, usize)> {
    match node {
        Node::Statement(Stmt::For {
            names, sequence, ..
        }) => Some((sequence, names.len())),
        Node::Expression(Expr {
            kind:
                ExprKind::ListComprehension {
                    composition: true,
                    names,
                    sequence,
                    ..
                },
            ..
        }) => Some((sequence, names.len())),
        _ => None,
    }
}

/// CTRL-15, TYPE-7: a payload read in these places requires an ordinary value.
fn connection_payload_error(node: &Node<'_>) -> Option<hgl_diagnostics::Diagnostic> {
    fn connection(value: &Expr) -> Option<&Expr> {
        read_source(value).filter(|source| source.category == ValueCategory::Connection)
    }
    match node {
        Node::Statement(Stmt::Switch { selector, .. }) => {
            let source = connection(selector)?;
            Some(selector_type_error(&source.ty, source.at, "CTRL-15"))
        }
        Node::Expression(Expr {
            kind: ExprKind::EnumFrom { value, .. },
            ty: Type::Named { name, .. },
            ..
        }) => {
            let source = connection(value)?;
            Some(enum_argument_error(name, &source.ty, source.at))
        }
        _ => None,
    }
}

/// EXPR-3, EXPR-18: a connection needs its binding before the right
/// operand. FN-7, FN-14: each lexical graph has its own local indices.
/// A callback supplied by a caller is checked where it was written.
fn check_compound_reads(typer: &mut Typer<'_>, body: &Body, reported: &mut HashSet<Location>) {
    hir::walk_statement_nodes(&body.statements, &mut |node| match node {
        Node::Statement(Stmt::Assign {
            local,
            operator: Some(_),
            at,
            ..
        }) => {
            let binding = &body.locals[*local];
            if binding.category == ValueCategory::Connection
                && let Some(place) = typer.retained_operand(super::Read::UnassignedPlace, *at)
                && reported.insert(place.at())
            {
                typer
                    .results
                    .diagnostics
                    .emit(super::expressions::unassigned(binding, place.at()));
            }
        }
        Node::Expression(value) => {
            if let Some(Callee::Anonymous(function)) =
                crate::instance_set::called_or_referenced(value)
                && !function.given
                && !function.template.value
            {
                check_compound_reads(typer, &function.body, reported);
            }
        }
        _ => {}
    });
}

/// CTRL-14: a deferred selector can move writes or returns into a
/// runtime branch. Recheck whole and nested assignments, including
/// ordinary values written by FN-15 calls.
fn check_control(
    typer: &mut Typer<'_>,
    statements: &[Stmt],
    check_return: Option<&GraphReturnCheck>,
) {
    let reaches_end = check_return.is_some_and(|check| check.reaches_end(typer, statements));
    // The selectors are outside the branches they select.
    let mut runtime = Regions::default();
    hir::walk_statement_nodes(statements, &mut |node| match node {
        Node::Expression(Expr {
            kind:
                ExprKind::If {
                    condition,
                    then,
                    otherwise,
                    ..
                },
            ..
        }) if condition.category == ValueCategory::Connection => {
            let mut mark = runtime.enter();
            then.walk_nodes(&mut mark);
            if let Some(otherwise) = otherwise {
                otherwise.walk_nodes(&mut mark);
            }
        }
        Node::Statement(Stmt::Switch {
            selector,
            cases,
            default,
            ..
        }) if selector.category == ValueCategory::Connection => {
            let mut mark = runtime.enter();
            for statements in cases.iter().map(|case| &case.body).chain(default) {
                hir::walk_statement_nodes(statements, &mut mark);
            }
        }
        _ => {}
    });
    hir::walk_statement_nodes(statements, &mut |node| {
        if let Some(report) = connection_payload_error(&node) {
            typer.results.diagnostics.emit(report);
        }
        match node {
            Node::Expression(Expr { kind, at, .. }) => {
                if let Some(selected) = Selected::of(typer.env.program, kind) {
                    for (local, written, inside) in typer.places_given(&selected) {
                        runtime.check_write(
                            typer,
                            local,
                            *at,
                            (ValueCategory::Value, written),
                            inside,
                        );
                    }
                }
            }
            Node::Statement(Stmt::Assign {
                local, value, at, ..
            }) => {
                runtime.check_write(typer, *local, *at, (value.category, value.at), false);
            }
            Node::Statement(Stmt::AssignPlace {
                place, value, at, ..
            }) => {
                // GEN-20e: a getter result needs a setter even when a
                // subplace of that result is also read-only.
                if let Some(report) = typer.candidate_member_place(place) {
                    let reported = typer.results.diagnostics.as_slice().iter().any(|earlier| {
                        earlier.code == report.code && earlier.primary == report.primary
                    });
                    if !reported {
                        typer.results.diagnostics.emit(report);
                    }
                } else if let Some((what, rule)) = typer.read_only_inside(place) {
                    // GEN-20, NATIVE-6, TYPE-16: a place that was deferred
                    // when it was read is checked for what it settled to.
                    // One whose root is no `var` was rejected on its root
                    // when it was read in source, and keeps that one report.
                    typer.retract_unproven_reads(0, place);
                    let writable = matches!(
                        Typer::root_through_parts(place).kind,
                        ExprKind::Local(local) | ExprKind::Narrowed(local) if Some(local) == typer.flow.out()
                            || matches!(
                                typer.flow.locals()[local].kind,
                                LocalKind::Var | LocalKind::State | LocalKind::Cache
                            )
                    );
                    let reported = typer.results.diagnostics.as_slice().iter().any(|report| {
                        report.code == Code::Catalogued(codes::BINDING_IMMUTABLE)
                            && report.primary == place.at
                    });
                    if writable && !reported {
                        typer.results.diagnostics.emit(error(
                            Category::Name,
                            codes::BINDING_IMMUTABLE,
                            place.at,
                            format!(
                                "this is a property of {what}, and a property is read and not assigned"
                            ),
                            rule,
                        ));
                    }
                } else if let ExprKind::Local(local) | ExprKind::Narrowed(local) =
                    Typer::root_through_parts(place).kind
                {
                    let given = place_assignment_category(place, value, |part| part.category);
                    runtime.check_write(typer, local, *at, given, true);
                }
            }
            _ => {}
        }
    });
    if reaches_end
        && let Some(result) = &typer.env.signature.result
        && required(result)
    {
        let at = typer.env.declaration.at;
        let name = format!("`{}`", typer.env.declaration.name);
        let report = missing_return(at, &name, result);
        if !typer.results.diagnostics.as_slice().contains(&report) {
            typer.results.diagnostics.emit(report);
        }
    }
}

/// CTRL-14: each runtime branch is a region that inherits the enclosing
/// locals. Remember the locals it introduces so only a write across its
/// entry is checked.
/// The HIR traversal visits a parent before a child, so an inner region
/// replaces the enclosing one at the same write, call or return.
#[derive(Default)]
struct Regions {
    enclosing: HashMap<Location, usize>,
    introduced: Vec<HashSet<LocalId>>,
}

impl Regions {
    fn enter(&mut self) -> impl FnMut(Node<'_>) + '_ {
        let region = self.introduced.len();
        self.introduced.push(HashSet::new());
        move |node| match node {
            Node::Statement(Stmt::Declare { local, .. } | Stmt::Inject { local, .. }) => {
                self.introduced[region].insert(*local);
            }
            Node::Expression(Expr {
                kind: ExprKind::ListComprehension { names, .. },
                ..
            }) => self.introduced[region].extend(names),
            Node::Statement(Stmt::For { names, .. }) => self.introduced[region].extend(names),
            Node::Statement(
                Stmt::Assign { at, .. } | Stmt::AssignPlace { at, .. } | Stmt::Return { at, .. },
            )
            | Node::Expression(Expr {
                kind: ExprKind::Call { .. },
                at,
                ..
            }) => {
                self.enclosing.insert(*at, region);
            }
            _ => {}
        }
    }

    fn outside(&self, local: LocalId, at: Location) -> bool {
        self.enclosing
            .get(&at)
            .is_some_and(|&region| !self.introduced[region].contains(&local))
    }

    fn check_write(
        &self,
        typer: &mut Typer<'_>,
        local: LocalId,
        at: Location,
        given: (ValueCategory, Location),
        inside: bool,
    ) {
        let binding = &typer.flow.locals()[local];
        if let Some(report) = assignment_category(binding, given, inside, self.outside(local, at)) {
            typer.results.diagnostics.emit(report);
        }
    }
}

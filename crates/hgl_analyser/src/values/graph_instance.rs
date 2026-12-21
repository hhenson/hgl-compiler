//! A graph was checked under its generic requirements (GEN-7). Check
//! the destinations that depended on a category or type not then known.

pub(crate) use crate::program_tables::GraphReturnCheck;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use hgl_diagnostics::{Category, Code, Diagnostics, Location};

use crate::body::terms::Operand;
use crate::{LocalKind, codes, error};

use super::arguments::Takes;
use super::control::{
    RANGE_LOWER, RANGE_UPPER, bound_by_loop, composed_extent, comprehension_extent_error,
    counted_when_built, duplicate_switch_label, iterates, range_connection,
};
use super::fit::{field_value_type, not_null, open, whole};
use super::inference::type_pack;
use super::lifting::{
    assignment_category, block_tail, contextual_tail_use, gives_a_value, record, record_with,
    resolve_contextual_tail,
};
use super::members::{index_collection, index_operand, index_uses_generic_value, indexed_payload};
use super::operands::ungrouped;
use super::results::{error_fields, tagged_side};
use super::shared_packs::{is_pack, waiting_for_input};
use super::statements::{
    child_loop_return, child_loop_write, missing_return, place_assignment_category,
};
use super::{BOOL, Selected, Tables, Typer};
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
    /// The type each construction among them had at the declaration, which
    /// says whether the bounds of its type pack were checked there.
    constructions: HashMap<Location, Type>,
    captures: HashSet<Location>,
    unsettled_arguments: HashSet<Location>,
    index_bases: HashSet<Location>,
    /// A known tuple's index whose category awaited selection (FN-3).
    unsettled_tuple_indices: HashSet<Location>,
    list_assignments: HashSet<Location>,
    unsettled_iterations: HashSet<Location>,
    replay_source: bool,
}

impl GraphDestinations {
    /// Remembers what the generic body could not check before selection.
    pub(crate) fn pending(body: &Body, sources: super::ReadSources) -> Self {
        let mut expressions = HashSet::new();
        let mut constructions = HashMap::new();
        let mut replay_source = false;
        let mut captures = HashSet::new();
        let mut unsettled_arguments = HashSet::new();
        let mut index_bases = HashSet::new();
        let mut unsettled_tuple_indices = HashSet::new();
        let mut list_assignments = HashSet::new();
        let mut unsettled_iterations = HashSet::new();
        hir::walk_statement_nodes(&body.statements, &mut |node| {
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
                if matches!(value.kind, ExprKind::Construct { .. }) {
                    constructions.insert(value.at, value.ty.clone());
                }
            }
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
                && !matches!(indexed_payload(&base.ty), Type::Tuple(_) | Type::Set(_))
            {
                // Source already checked a known tuple's position or
                // rejected a set, even with unknown element types.
                index_bases.insert(value.at);
                // GEN-7i: folding a retained index such as I + 1 needs
                // the instance's arguments after the base settles.
                replay_source |= index_uses_generic_value(index);
            }
            if let ExprKind::Index { base, index } = &value.kind
                && matches!(indexed_payload(&base.ty), Type::Tuple(_))
                && index.category == ValueCategory::Unsettled
            {
                unsettled_tuple_indices.insert(value.at);
            }
            if let ExprKind::Capture(call) = &value.kind
                && call.category == ValueCategory::Unsettled
            {
                captures.insert(call.at);
            }
            if let ExprKind::Call { arguments, .. } = &value.kind {
                unsettled_arguments.extend(
                    arguments
                        .iter()
                        .map(|argument| &argument.value)
                        .filter(|value| value.category == ValueCategory::Unsettled)
                        .map(|value| value.at),
                );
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
                _ => false,
            };
        });
        Self {
            sources,
            expressions,
            constructions,
            captures,
            unsettled_arguments,
            index_bases,
            unsettled_tuple_indices,
            list_assignments,
            unsettled_iterations,
            replay_source,
        }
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
        let mut typer = Typer::from_env(env, found.selecting, diagnostics);
        typer.sources = self.sources.clone();
        typer.modes.graph = true;
        record_with(program, body, true, Some(&mut typer), Some(place_required));
        typer.flow.locals.clone_from(&body.locals);
        if !self.expressions.is_empty()
            || !self.list_assignments.is_empty()
            || !self.unsettled_iterations.is_empty()
        {
            hir::walk_statement_nodes_mut(&mut body.statements, &mut |node| {
                self.fit_destination(&mut typer, node);
            });
            record(program, body, true);
        }
        if !self.captures.is_empty() || !self.unsettled_arguments.is_empty() {
            hir::walk_statements(&body.statements, &mut |value| match &value.kind {
                ExprKind::Capture(call) if self.captures.contains(&call.at) => {
                    typer.check_capture_phase(call, call.category, None);
                }
                kind @ ExprKind::Call { .. } if !self.unsettled_arguments.is_empty() => {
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
                _ => {}
            });
        }
        check_control(
            &mut typer,
            &body.statements,
            owner.graph_return_checks[declaration].as_ref(),
        );
    }

    fn fit_destination(&self, typer: &mut Typer<'_>, node: NodeMut<'_>) {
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
                typer.flow.locals[*local].ty.clone(),
                "the type written for it",
                false,
            ),
            NodeMut::Statement(Stmt::Assign { local, value, .. }) => {
                let expected = typer.flow.locals[*local].ty.clone();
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
                if self.known(sequence) {
                    *sequence = typer.received(sequence.clone(), iterates);
                    typer.loop_bindings(sequence, names.len());
                }
                return;
            }
            NodeMut::Statement(Stmt::Switch {
                selector, cases, ..
            }) => {
                self.fit_switch(typer, selector, cases);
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
                self.fit_comprehension_sequence(
                    typer,
                    sequence,
                    (names.len(), collection_size.as_deref()),
                    ty,
                    *at,
                );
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
                ..
            }) => {
                self.fit_arguments(typer, callee, arguments);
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
                        ..
                    },
                ty,
                at,
                ..
            }) => {
                self.fit_fields(typer, ty, arguments, *infer_types, *at);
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
                for entry in entries {
                    if self.expressions.contains(at) {
                        // A newly inferred type constrains earlier known
                        // entries as well as the one that just settled.
                        if matches!(entry.kind, ExprKind::Literal(Value::Null))
                            && matches!(**element, Type::Nullable(_))
                        {
                            entry.ty = (**element).clone();
                        } else if whole(&entry.ty) && entry.ty != **element {
                            *entry =
                                typer.fit(entry.clone(), element, "an element, as the first is,");
                        }
                    } else {
                        self.fit(typer, entry, element, "an element", false);
                    }
                }
                return;
            }
            NodeMut::Expression(Expr {
                kind: ExprKind::Sequence(entries),
                ty: Type::Set(element),
                ..
            }) if whole(element) => {
                for entry in entries {
                    self.fit(typer, entry, element, "an element", false);
                }
                return;
            }
            NodeMut::Expression(Expr {
                kind: ExprKind::Pairs(entries),
                ty: Type::Dict { key, value },
                ..
            }) => {
                for (entry_key, entry_value) in entries {
                    if whole(key) {
                        self.fit(typer, entry_key, key, "a dictionary's key", false);
                    }
                    if whole(value) {
                        self.fit(typer, entry_value, value, "a dictionary's value", false);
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
                    self.unsettled_tuple_indices.contains(at),
                );
                self.fit_index(typer, base, index, pending);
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
        (base_kind_pending, category_pending): (bool, bool),
    ) {
        let base_settled = self.known(base);
        let received = indexed_payload(&base.ty);
        if base_kind_pending {
            typer.check_index_base(received, base.at);
        }
        if base_settled && received != &base.ty && index_collection(received) {
            *base = typer.received(base.clone(), index_collection);
        }
        if let Some((expected, place)) = index_operand(&base.ty)
            && whole(&index.ty)
            && (base_settled || self.known(index))
            && index.ty != *expected
        {
            *index = typer.fit(index.clone(), expected, place);
        }
        if (base_kind_pending || category_pending)
            && whole(&index.ty)
            && matches!(base.ty, Type::Tuple(_))
        {
            typer.tuple_index(&base.ty, index, None, true);
        } else if base_kind_pending && whole(&index.ty) {
            typer.check_list_index(&base.ty, index, None);
        }
    }

    /// A deferred selector or label is checked at its concrete CTRL-15 switch.
    fn fit_switch(&self, typer: &mut Typer<'_>, selector: &Expr, cases: &mut [hir::Case]) {
        let selector_settled = self.known(selector);
        if !selector_settled && !cases.iter().any(|case| self.known(&case.label)) {
            return;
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
    fn report_open_fields(&self, typer: &mut Typer<'_>, ty: &Type, fields: &[hir::Argument]) {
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
        for field in fields {
            let Some(member) = field.parameter.and_then(|slot| structure.members.get(slot)) else {
                continue;
            };
            if let Some(node) = typer.contextual_source(field.value.at) {
                let from = typer.results.diagnostics.len();
                typer.index_instance_locals();
                typer.report_missing_context(
                    &node,
                    &member.ty,
                    (&structure.generics, &open),
                    (from, false),
                );
            }
        }
    }

    /// TYPE-5: the selected struct type supplies each constructor field's type.
    fn fit_fields(
        &self,
        typer: &mut Typer<'_>,
        ty: &Type,
        arguments: &mut [hir::Argument],
        infer_types: bool,
        at: Location,
    ) {
        let completed = self.expressions.contains(&at) && whole(ty);
        if infer_types && self.expressions.contains(&at) && !completed {
            self.report_open_fields(typer, ty, arguments);
        }
        if !completed && !arguments.iter().any(|argument| self.known(&argument.value)) {
            return;
        }
        let Type::Named {
            module,
            declaration,
            arguments: generic_arguments,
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
        if completed
            && infer_types
            && let Some(declared) = self.constructions.get(&at)
        {
            typer.check_settled_pack(at, &structure.generics, declared, generic_arguments);
        }
        for argument in arguments {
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
            if completed
                && let Some(read) =
                    self.contextual_field_tail(typer, block_tail(value), &field_expected)
            {
                let fitted = typer.fit(read, &field_expected, &place);
                resolve_contextual_tail(value, (fitted.kind, fitted.ty));
            } else if completed && whole(&value.ty) && value.ty != field_expected {
                // An earlier argument may decide a field's type only
                // now, even when this sibling was already known.
                *value = typer.fit_parts(value.clone(), &field_expected, &place);
            } else {
                self.fit(typer, value, &field_expected, &place, false);
            }
        }
        // GEN-3, ERR-9: an inferred application checks its requirements
        // once its arguments fit and its type is concrete.
        if completed && infer_types && typer.results.diagnostics.len() == before {
            typer.requires_met(at, (*module, *declaration), generic_arguments);
        }
    }

    /// GEN-2 and CTRL-10: complete a field's contextual leaf without
    /// rereading statements that already have their own scope and flow.
    fn contextual_field_tail(
        &self,
        typer: &mut Typer<'_>,
        tail: &Expr,
        expected: &Type,
    ) -> Option<Expr> {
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
            if let Some(read) = self.contextual_field_tail(typer, block_tail(&value), side) {
                resolve_contextual_tail(&mut value, (read.kind, read.ty));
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
        // EXPR-8, CTRL-10: the same for the entries of a tuple, and for the
        // branches of an `if` that waited for their place.
        let shape = not_null(Some(expected)).unwrap_or(expected);
        let kind = match (&tail.kind, shape) {
            (ExprKind::Tuple(entries), Type::Tuple(types)) if entries.len() == types.len() => {
                ExprKind::Tuple(
                    entries
                        .iter()
                        .zip(types)
                        .map(|(entry, ty)| {
                            self.complete_part(typer, entry, ty, "this element of the tuple")
                        })
                        .collect(),
                )
            }
            // EXPR-9: the walk fits the entries that have a type.
            (ExprKind::Sequence(entries), Type::List { element, .. } | Type::Set(element))
                if !entries.is_empty() =>
            {
                ExprKind::Sequence(
                    entries
                        .iter()
                        .map(|entry| {
                            if whole(&entry.ty) {
                                entry.clone()
                            } else {
                                self.complete_part(typer, entry, element, "an element")
                            }
                        })
                        .collect(),
                )
            }
            // GEN-10: another width is the tuple's own mismatch.
            (ExprKind::Tuple(entries), Type::Tuple(_)) => ExprKind::Tuple(entries.clone()),
            // CTRL-1, CTRL-13: a branch that returns has no value to fit,
            // and an `if` with no `else` has the one branch.
            (
                ExprKind::If {
                    condition,
                    then,
                    otherwise,
                    inference,
                },
                _,
            ) if *inference != IfInference::None || otherwise.is_none() && gives_a_value(then) => {
                let mut branch = |part: &Expr, returns| {
                    Box::new(if returns {
                        part.clone()
                    } else {
                        self.complete_part(typer, part, expected, "the value of this block")
                    })
                };
                ExprKind::If {
                    condition: condition.clone(),
                    then: branch(then, *inference == IfInference::Otherwise),
                    otherwise: otherwise
                        .as_deref()
                        .map(|part| branch(part, *inference == IfInference::Then)),
                    inference: match inference {
                        IfInference::Both => IfInference::None,
                        one_branch => *one_branch,
                    },
                }
            }
            _ => ExprKind::Unread,
        };
        if !matches!(kind, ExprKind::Unread) {
            let ty = match (&kind, shape) {
                (ExprKind::If { .. }, _) => expected,
                (ExprKind::Tuple(entries), Type::Tuple(types)) if entries.len() != types.len() => {
                    &tail.ty
                }
                _ => shape,
            };
            return Some(Expr {
                at: tail.at,
                ty: ty.clone(),
                kind,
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

    /// One part of a value completed by [`Self::contextual_field_tail`]. A
    /// part that settled with the graph is fitted where the walk meets it.
    fn complete_part(
        &self,
        typer: &mut Typer<'_>,
        part: &Expr,
        expected: &Type,
        place: &str,
    ) -> Expr {
        let mut part = part.clone();
        if let Some(read) = self.contextual_field_tail(typer, block_tail(&part), expected) {
            let fitted = typer.fit(read, expected, place);
            resolve_contextual_tail(&mut part, (fitted.kind, fitted.ty));
        } else if whole(&part.ty) && part.ty != *expected && !self.known(&part) {
            part = typer.fit_parts(part, expected, place);
        } else if !whole(&part.ty) {
            // EXPR-8, EXPR-9: the shape alone can be another type.
            let unread = Type::list(Type::Unknown, None);
            let given = match (&part.kind, &part.ty) {
                (ExprKind::Sequence(_), Type::Unknown)
                    if !matches!(not_null(Some(expected)), Some(Type::Dict { .. })) =>
                {
                    &unread
                }
                (_, ty) => ty,
            };
            typer.conforms(given, expected, part.at, place);
        }
        part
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
                self.fit(typer, &mut argument.value, input.ty(), &place, true);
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

impl GraphReturnCheck {
    /// CTRL-6: each switch identified by source flow must cover every
    /// enum member in the instance for the continuation to be complete.
    fn needs_continuation(&self, typer: &Typer<'_>, statements: &[Stmt]) -> bool {
        let Self::TailSwitches(switches) = self else {
            return true;
        };
        let mut pending: HashSet<_> = switches.iter().copied().collect();
        hir::walk_statement_nodes(statements, &mut |node| {
            if let Node::Statement(Stmt::Switch {
                selector,
                cases,
                at,
                ..
            }) = node
                && pending.contains(at)
                && covers_enum(typer, selector, cases)
            {
                pending.remove(at);
            }
        });
        !pending.is_empty()
    }
}

/// CTRL-6: the cases cover every member when all the distinct
/// positions of the selector's own enum are among the settled labels.
fn covers_enum(typer: &Typer<'_>, selector: &Expr, cases: &[hir::Case]) -> bool {
    let Some(members) = typer.enum_members(&selector.ty) else {
        return false;
    };
    let covered: HashSet<_> = cases
        .iter()
        .filter_map(|case| match case.value {
            Some(hir::LabelValue::Member(member))
                if case.label.ty == selector.ty && member < members =>
            {
                Some(member)
            }
            _ => None,
        })
        .collect();
    covered.len() == members
}

/// The nearest runtime branch and child loop enclosing a typed node.
/// The selectors and loop sequences are outside their own boundaries.
#[derive(Default)]
struct Boundaries {
    runtime: Regions,
    children: Regions,
}

/// CTRL-14 and CTRL-15: a deferred selector can move writes or returns
/// into a runtime branch or a child graph. Recheck whole and nested
/// assignments, including ordinary values written by FN-15 calls.
fn check_control(
    typer: &mut Typer<'_>,
    statements: &[Stmt],
    check_return: Option<&GraphReturnCheck>,
) {
    let check_return =
        check_return.is_some_and(|check| check.needs_continuation(typer, statements));
    let mut scopes = Boundaries::default();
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
            let mut mark = scopes.runtime.enter(&[]);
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
            let mut mark = scopes.runtime.enter(&[]);
            for statements in cases.iter().map(|case| &case.body).chain(default) {
                hir::walk_statement_nodes(statements, &mut mark);
            }
        }
        Node::Statement(Stmt::For {
            names,
            sequence,
            body,
            ..
        }) if bound_by_loop(sequence.category, &sequence.ty, names.len()).1 => {
            hir::walk_statement_nodes(body, &mut scopes.children.enter(names));
        }
        _ => {}
    });
    let mut needs_continuation = false;
    hir::walk_statement_nodes(statements, &mut |node| {
        match node {
            Node::Expression(Expr { kind, at, .. }) => {
                if let Some(selected) = Selected::of(typer.env.program, kind) {
                    for (local, written, inside) in typer.places_given(&selected) {
                        scopes.check_write(
                            typer,
                            local,
                            *at,
                            (ValueCategory::Value, written),
                            inside,
                            written,
                        );
                    }
                }
            }
            Node::Statement(Stmt::Return { value, at }) => {
                if scopes.children.enclosing.contains_key(at) {
                    typer.results.diagnostics.emit(child_loop_return(*at));
                } else if check_return
                    && value.is_some()
                    && scopes.runtime.enclosing.contains_key(at)
                {
                    needs_continuation = true;
                }
            }
            Node::Statement(Stmt::Assign {
                local, value, at, ..
            }) => {
                // EXPR-15: report the original place, including in a
                // runnable example whose positions refer to its comment.
                let written = typer
                    .retained_operand(super::Read::Assignment, *at)
                    .and_then(|assignment| assignment.operand(Operand::Place))
                    .map_or(*at, super::Written::at);
                scopes.check_write(
                    typer,
                    *local,
                    *at,
                    (value.category, value.at),
                    false,
                    written,
                );
            }
            Node::Statement(Stmt::AssignPlace {
                place, value, at, ..
            }) => {
                // GEN-20, NATIVE-6, TYPE-16: a place that was deferred
                // when it was read is checked for what it settled to.
                // One whose root is no `var` was rejected on its root
                // when it was read in source, and keeps that one report.
                if let Some((what, rule)) = Typer::read_only_inside(place) {
                    typer.retract_unproven_reads(place);
                    let writable = matches!(
                        Typer::root_through_parts(place).kind,
                        ExprKind::Local(local) | ExprKind::Narrowed(local) if Some(local) == typer.flow.out
                            || matches!(
                                typer.flow.locals[local].kind,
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
                }
                if let ExprKind::Local(local) | ExprKind::Narrowed(local) = place.place_root().kind
                {
                    let given = place_assignment_category(place, value, |part| part.category);
                    scopes.check_write(typer, local, *at, given, true, place.at);
                }
            }
            _ => {}
        }
    });
    if needs_continuation
        && let Some(result) = &typer.env.signature.result
        && !open(result)
    {
        let at = typer.env.declaration.at;
        let name = format!("`{}`", typer.env.declaration.name);
        typer
            .results
            .diagnostics
            .emit(missing_return(at, &name, result));
    }
}

impl Boundaries {
    fn check_write(
        &self,
        typer: &mut Typer<'_>,
        local: LocalId,
        at: Location,
        given: (ValueCategory, Location),
        inside: bool,
        written: Location,
    ) {
        let binding = &typer.flow.locals[local];
        let report = if self.children.outside(local, at) {
            Some(child_loop_write(binding, written))
        } else {
            assignment_category(binding, given, inside, self.runtime.outside(local, at))
        };
        if let Some(report) = report {
            typer.results.diagnostics.emit(report);
        }
    }
}

/// CTRL-14, CTRL-15: each region inherits the enclosing locals. Remember
/// the locals it introduces so only a write across its entry is checked.
/// The HIR traversal visits a parent before a child, so an inner region
/// replaces the enclosing one at the same write, call or return.
#[derive(Default)]
struct Regions {
    enclosing: HashMap<Location, usize>,
    introduced: Vec<HashSet<LocalId>>,
}

impl Regions {
    fn enter(&mut self, names: &[LocalId]) -> impl FnMut(Node<'_>) + '_ {
        let region = self.introduced.len();
        self.introduced.push(names.iter().copied().collect());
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
}

//! The central expression reader (layer 12): every expression is read by
//! [`Typer::expression_with_fit`], which hands each form to the module that
//! reads it, and keeps a reading to use again (EXPR-5, GEN-5). With it are
//! the readers that hand a call back to it: a construction or a call with
//! its generic arguments written (GEN-8), the choice of a result form
//! (ERR-13), and `capture` (ERR-7). Part of the typing pass ([`super`]).
//!
//! A module below this one reads an expression by [`Typer::expression`] or
//! [`Typer::read_source`], which come up through [`super::operands`], the
//! one door to this file.

use super::control::Outcome;
use super::fit::{field_value_type, is_atomic_field, not_null, nullable, whole};
use super::held::{ordinary_place, trace_result};
use super::modes::Modes;
use super::operands::{SourceOperands, takes_its_type, written_null};
use super::read_state::{self, Expected, ExpressionFit, ValueUse};
use super::readings::plain;
use super::written::OperandUses;
use super::{BOOL, SourceUse, Typer, Written};
use crate::RESULT_FORMS;
use crate::body::{
    Term, TokenSite, Use,
    terms::{Aggregate, CollectionMode, CoreName, Head, NameKey, Predicate, Primitive},
};
use crate::hir::{BinaryOperator, EndpointOperation, Expr, ExprKind, Value, ValueCategory};
use crate::program::{Binding, DeclarationKind, OperatorRef};
use crate::types::{Argument, Detail, Type};
use crate::{codes, error};
use easy_ext::ext;
use hgl_diagnostics::{Category, Location};
use std::borrow::Cow;

#[cfg(test)]
thread_local! {
    /// How many expressions were read from their source, each time one is read
    /// again too, on this test thread.
    pub(crate) static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl<'a> Typer<'a> {
    /// Read an expression whose control-flow context may discard its result.
    pub(super) fn expression_in_flow(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        value_use: ValueUse,
    ) -> Expr {
        self.expression_with_fit(node, expected, value_use, ExpressionFit::Value)
            .0
    }

    /// Return the occurrence that produced the expression alongside it.
    /// EXPR-1 can remove a group, TIME-9 can keep it and CTRL-16 can
    /// return a selected branch. All three stay in the operand's owner.
    pub(super) fn expression_with_fit(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        value_use: ValueUse,
        fit: ExpressionFit,
    ) -> (Expr, Use) {
        // FN-12, GEN-5c condition 6: a call here is one the lifted function
        // takes. A block or conditional says so of its tails instead.
        let lifted_call = fit
            .lifts()
            .then(|| node.ungrouped())
            .filter(|inner| !inner.block() && !inner.conditional())
            .map(|inner| match super::symbols::symbol_span(&inner) {
                Some(span) => Location::new(self.env.file, span),
                None => inner.construction().at(),
            });
        // EXPR-1, TYPE-10: a block or conditional passes its own
        // place through to the tail. GEN-5c.6 also reaches literal and EXPR-17 loop entries,
        // but never looks through a delta at its payload.
        let fit = if matches!(
            fit,
            ExpressionFit::ListParameter
                | ExpressionFit::LiftedParameter
                | ExpressionFit::LiftedPattern(_)
        ) {
            let inner = node.ungrouped();
            if inner.block()
                || inner.conditional()
                || fit.lifts()
                    && (inner.view().aggregate().is_some()
                        || matches!(
                            inner.term(),
                            Term::Iterate {
                                collect: CollectionMode::List,
                                ..
                            }
                        ))
                    && !matches!(not_null(expected), Some(Type::Delta(_)))
            {
                fit
            } else {
                ExpressionFit::Value
            }
        } else {
            fit
        };
        // TYPE-9, TST-5: eval selects a graph target, but its trace cells
        // hold ordinary values, like places outside composition.
        let ordinary = expected.map(|expected| {
            if self.in_composition() {
                Cow::Borrowed(expected)
            } else {
                ordinary_place(self.env.program, expected)
            }
        });
        let expected = ordinary.as_deref();
        // GEN-5, EXPR-5: a call whose result its place cannot shape is
        // read once, whatever its place (#1039). Reject other shapes at
        // dispatch before looking up or retaining a trial operand.
        if !self.modes.graph()
            && !self.modes.type_query()
            && node.direct()
            && (matches!(
                node.term(),
                Term::Apply {
                    head: Head::Identity(CoreName::Binary(_)),
                    ..
                }
            ) || node.callee().is_some())
            && let Some(result) = self.closed_result(node)
        {
            let value = self.memoised_closed(node, expected, (value_use, fit), result);
            return (value, node.used);
        }
        if lifted_call.is_some() {
            return self.with_position(Modes::LIFTED_CALL, lifted_call, |typer| {
                typer.expression_with_fit_read(node, expected, value_use, fit)
            });
        }
        self.expression_with_fit_read(node, expected, value_use, fit)
    }

    /// [`Typer::expression_with_fit`], read where it stands.
    pub(super) fn expression_with_fit_read(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        value_use: ValueUse,
        fit: ExpressionFit,
    ) -> (Expr, Use) {
        #[cfg(test)]
        READS.set(READS.get() + 1);
        let shape = if self.modes.reporting_default_slots() {
            super::reports::open_shape(node.view(), expected)
        } else {
            None
        };
        let expected = shape.as_ref().or(expected);
        self.expressing += 1;
        let reported = self.results.diagnostics.len();
        // ERR-7: the position is this node's alone. What is read inside it
        // is the same reading wherever the node stands.
        let holding = self.modes.holding_capture();
        let (mut value, source) = self.with_position(
            Modes::HOLDING_CAPTURE,
            holding.filter(|place| place.at() != node.at()),
            |typer| typer.expression_read(node, expected, value_use, fit),
        );
        // A call with a settled type already has a result. Only an
        // unknown type needs the callee's signature to distinguish absence.
        if value_use == ValueUse::Required
            && value.ty == Type::Unknown
            && self.results.diagnostics.len() == reported
            && let ExprKind::Call { callee, .. } = &value.kind
            && self.call_has_no_result(callee)
        {
            let rule = if callee.generics().contains(&Argument::NoResult) {
                "GEN-1"
            } else {
                "FN-7"
            };
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                value.at,
                "this call gives no result and cannot be used as a value".to_string(),
                rule,
            ));
        }
        if self.results.diagnostics.len() == reported {
            self.check_whole_capture(&value, holding);
            if (self.modes.graph() || self.reads_children() || self.node_condition())
                && !self.modes.type_query()
            {
                self.check_read_operands(&mut value, fit);
            }
        }
        self.expressing -= 1;
        let read = node.view().to(source);
        self.record_leaf(read, &value);
        // A recovered use's own site is the written call the set holds.
        if self.env.inputs.unsettled_results.is_some_and(|calls| {
            self.carried_site(Some(read.site()))
                .is_some_and(|site| calls.contains(&site))
        }) {
            value.ty = Type::Unknown;
        }
        if let Some(expected) = expected {
            value = self.endpoint_read_form(value, expected);
        }
        (value, source)
    }

    /// True where `node` writes its value out, a literal, a collection, a
    /// tuple, a keyed literal or a constructor, so that its place can give
    /// it a type (EXPR-5, EXPR-8, EXPR-9, TYPE-5).
    fn written_out(&self, node: &SourceUse) -> bool {
        if !node.direct() {
            return false;
        }
        match node.term() {
            Term::Iterate {
                collect: CollectionMode::List,
                ..
            } => true,
            Term::Apply {
                head: Head::Callable(_),
                ..
            } => node.callee().is_none_or(|callee| {
                self.named_declarations(&callee)
                    .is_some_and(|(module, declarations)| {
                        declarations.iter().all(|&declaration| {
                            self.env.program.modules[module].declarations[declaration].kind
                                == DeclarationKind::Struct
                        })
                    })
            }),
            _ => node.literal() || node.view().aggregate().is_some() && !node.view().pair(),
        }
    }

    /// [`Typer::expression`], counted.
    fn expression_read(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        value_use: ValueUse,
        fit: ExpressionFit,
    ) -> (Expr, Use) {
        // RUN-3 places an eval or run before TIME-9 reads an endpoint
        // argument. A forbidden one falls through to the placement check.
        let misplaced_run = matches!(
            node.term(),
            Term::Apply {
                head: Head::Primitive(Primitive::Eval | Primitive::Run),
                ..
            }
        ) && (!self.env.testing() || self.env.anonymous.is_some());
        // TIME-9: a place that expects an endpoint is given one, and no
        // value: the argument of an `endpoint<T>` parameter.
        if let Some(Type::Endpoint(_)) = expected
            && !misplaced_run
        {
            return (self.endpoint_given(node), node.used);
        }
        // TYPE-16: "A `delta<V>` is a value where a `delta<V?>` is
        // expected", and its atomic twin is W where a `delta<atomic<W?>>`
        // is expected. A form that takes its type from its place is read
        // as that payload: its entries and its elements are held to that
        // type, a list's delta being a dictionary and an atomic's being
        // the whole value. The place may be one that can be left out, a
        // `delta<V?>?` or `delta<atomic<W?>>?`, as a struct's delta has
        // for a field. A block and an `if` keep the place's own type, so
        // that a branch may give the whole optional delta, and each value
        // in them is read here in its turn. `null` is neither: it is left
        // to say so, or to leave the place out.
        if let Some(lifted) = not_null(expected).and_then(super::fit::delta_payload)
            // ERR-2: a member or result constructor also takes its type here.
            && (node.delta_literal() || takes_its_type(node))
            && !written_null(node)
        {
            return self.expression_with_fit(node, Some(&lifted), ValueUse::Required, fit);
        }
        // FN-3, TYPE-9: in composition a value written out where an
        // `atomic<V>` is expected is V's constant, and takes its type from
        // V. A block and an `if` keep the place's type, so that a branch
        // may give the connection itself; each value in them is read here
        // in its turn.
        if let Some(atomic) = expected.filter(|ty| is_atomic_field(ty))
            && self.in_composition()
            && self.written_out(node)
        {
            let payload = field_value_type(atomic);
            return self.expression_with_fit(node, Some(&payload), value_use, fit);
        }
        let at = node.at();
        let own = node.view().own().used;
        let origin = node.body().origin(own.at);
        let (kind, ty) = match node.term() {
            // EXPR-1: each grouping passes its fit and use through one layer.
            _ if origin.form == crate::body::WrittenForm::Paren => {
                if let Some(inner) = origin.wrapped.and_then(|at| node.child(Use { at, ..own })) {
                    return self.expression_with_fit(&inner, expected, value_use, fit);
                }
                (ExprKind::Unread, Type::Unknown)
            }
            Term::Atom(atom) if node.literal() => self.literal(node, atom, expected),
            Term::Apply {
                head: Head::Primitive(Primitive::TypeQuery),
                ..
            } => {
                let (ty, _) = self.type_query_operand(node);
                (
                    ExprKind::Literal(Value::Type(Box::new(ty))),
                    Type::TypeValue,
                )
            }
            Term::Ref(NameKey::Lexical(_)) => return (self.name(node), node.used),
            // FN-17 condition 7: a name with generic arguments and no
            // call is a function reference (`function_reference`,
            // FN-17d), written only as the argument of a parameter that
            // takes a function. Read anywhere else, it rejects as the
            // name would.
            Term::Apply {
                head: Head::Primitive(Primitive::Specialize),
                ..
            } if node.reference() => return (self.function_reference_value(node), node.used),
            Term::Apply {
                head: Head::Primitive(Primitive::Aggregate(Aggregate::Product)),
                ..
            } => self.tuple(node, expected, fit),
            Term::Apply {
                head: Head::Primitive(Primitive::Aggregate(Aggregate::Sequence)),
                ..
            } => {
                let reported = self.results.diagnostics.len();
                // GEN-7d.2: a dependent list type supplies each entry's place.
                // Keep the equality classes alive while trying a context
                // mutates the reader. Retain only the first for diagnostics.
                let equal = self.flow.equal_types();
                let mut contexts = expected
                    .filter(|ty| matches!(not_null(Some(ty)), Some(Type::Parameter { .. })))
                    .zip(equal.as_ref())
                    .into_iter()
                    .flat_map(|(ty, equal)| equal.projections([ty]))
                    .map(|[ty]| ty)
                    .filter(|ty| whole(ty) && matches!(not_null(Some(ty)), Some(Type::List { .. })))
                    .peekable();
                let first = contexts.next();
                let context = if contexts.peek().is_some() {
                    let mut fits = |context: &Type| {
                        let mark = self.mark();
                        self.sequence(node, Some(context), fit);
                        self.take_back(mark, false)
                    };
                    if first.as_ref().is_some_and(&mut fits) {
                        first
                    } else {
                        contexts.find(fits).or(first)
                    }
                } else {
                    first
                };
                if context.is_some() {
                    self.results.defer_type_fit();
                }
                let expected = context.as_ref().or(expected);
                let literal = self.sequence(node, expected, fit);
                self.warn_brackets(node, &literal.1);
                self.written_identity(node, expected, literal, reported)
            }
            Term::Apply {
                head: Head::Primitive(Primitive::Aggregate(Aggregate::Braces)),
                ..
            } if !node.view().keyed() => self.set_literal(node, expected, fit),
            _ if node.view().keyed() => {
                let reported = self.results.diagnostics.len();
                let literal = self.keyed_literal(node, not_null(expected), fit);
                self.written_identity(node, expected, literal, reported)
            }
            Term::Iterate {
                collect: CollectionMode::List,
                ..
            } => self.list_comprehension(node, expected, fit),
            Term::Iterate {
                collect: CollectionMode::Pack,
                ..
            } => {
                self.check_pack_comprehension(node);
                (ExprKind::Unread, Type::Unknown)
            }
            Term::Apply {
                head: Head::Primitive(Primitive::Predicate(Predicate::Membership)),
                ..
            } => self.pack_key_membership(node),
            Term::Apply {
                head: Head::Primitive(Primitive::Predicate(Predicate::Is | Predicate::Cast)),
                ..
            } => self.is_test(node),
            Term::Apply {
                head: Head::Identity(CoreName::Unary(_)),
                ..
            } => self.unary(node, expected),
            Term::Apply {
                head: Head::Identity(CoreName::Binary(_)),
                ..
            } => self.binary(node, expected),
            Term::Apply {
                head: Head::Callable(_),
                ..
            } if let Some(form) = self.receiving_form(node, expected) => form,
            Term::Apply {
                head: Head::Callable(_),
                ..
            } if node.callee().is_some() => self.call(node, expected, value_use.is_used(), fit),
            Term::Apply {
                head: Head::Callable(callee),
                ..
            } => match node.body().term(callee.term) {
                Term::Ref(NameKey::Builtin(word)) if word.as_ref() == "delta" => self
                    .delta_constructor(node.view())
                    .unwrap_or_else(|| self.unread_call(node)),
                Term::Ref(NameKey::Builtin(_)) => {
                    self.type_call(self.env.program.operand_use(node.owner, node.used))
                }
                _ => self.typed_constructor(node, expected),
            },
            // GEN-14: comparisons and wider choices already dispatch
            // through their selected operators and calls. A construction
            // at the original run retains its application key.
            Term::Select { .. }
                if !node.conditional()
                    && self.env.module.decided(node.owner, node.used) == Some(true) =>
            {
                self.typed_constructor(node, expected)
            }
            Term::Apply {
                head: Head::Identity(CoreName::GetAttr),
                ..
            } if node.implied() => self.implied_member(node.view(), expected),
            Term::Apply {
                head: Head::Identity(CoreName::GetAttr),
                ..
            } => self.member(node.view(), expected),
            // The body has its own scope and result (FN-7, FN-14).
            // The function itself "is no value" (FN-17): what accepts one,
            // a parameter that takes a function or a direct call, reads it
            // before this.
            Term::Lambda { .. } => self.anonymous_value(node, at),
            Term::Apply {
                head: Head::Identity(CoreName::GetItem),
                ..
            } => self.index(
                node.view(),
                expected,
                fit == ExpressionFit::FixedListPublication,
            ),
            Term::Apply {
                head: Head::Identity(CoreName::Slice),
                ..
            } => self.slice(node, expected),
            // TST-3: an eval stands among a named test's own
            // statements, not in a helper or anonymous function.
            // TST-17: "beside `eval` it writes `run call` (RUN-3),
            // whose value is the run's output as an eval's is."
            Term::Apply {
                head: Head::Primitive(Primitive::Eval | Primitive::Run),
                ..
            } => {
                if misplaced_run {
                    self.run_outside_own_statements(node)
                } else {
                    self.eval(node)
                }
            }
            // A block or an `if` whose value is used.
            _ if node.block() || node.conditional() => {
                return self.flow_value(node, expected, value_use, fit);
            }
            _ => (ExprKind::Unread, Type::Unknown),
        };
        // TST-3: a collection cannot store a trace, even in an `any` entry.
        let mut escaped = false;
        let mut check_entry = |entry: &Expr| {
            if trace_result(entry) {
                self.trace_storage(entry.at);
                escaped = true;
            }
        };
        match &kind {
            ExprKind::Tuple(entries) | ExprKind::Sequence(entries) => {
                entries.iter().for_each(&mut check_entry);
            }
            ExprKind::Pairs(entries) => {
                for (key, value) in entries {
                    check_entry(key);
                    check_entry(value);
                }
            }
            ExprKind::ListComprehension { entry, .. } => check_entry(entry),
            _ => {}
        }
        let (kind, ty) = if escaped {
            (ExprKind::Unread, Type::Unknown)
        } else {
            (kind, ty)
        };
        let kind = if self.in_composition() {
            self.cast_presence(kind)
        } else {
            kind
        };
        if matches!(kind, ExprKind::Unread) && !node.lambda() {
            self.forget();
        }
        if self.modes.graph() {
            self.constants_of(&kind);
        }
        let value = Expr {
            kind,
            ty,
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        };
        // TIME-1: a read in a hook of a temporal input's child, by the dot,
        // by brackets or by a written call (GEN-19b, GEN-19d).
        if node.projection()
            || self.reads_children()
                && (matches!(value.kind, ExprKind::Index { .. })
                    || self.member_call(node.view()).is_some())
        {
            return (self.child_read(node.view(), value), node.used);
        }
        (value, node.used)
    }

    /// EXPR-9: warns where the brackets `node` are read as `ty`, a set or a
    /// dictionary. Deferred: a reading that is tried and taken back says
    /// nothing.
    #[inline(never)]
    fn warn_brackets(&mut self, node: &SourceUse, ty: &Type) {
        if let Some(warning) = crate::brackets::warning(node.view(), ty) {
            self.results.diagnostics.defer_warning(warning);
        }
    }

    /// FN-17: an anonymous function read as a value. Out of line, as
    /// [`Typer::flow_value`] is.
    #[inline(never)]
    fn anonymous_value(&mut self, node: &SourceUse, at: Location) -> (ExprKind, Type) {
        let parameters = self.anonymous_parameters(node);
        let result = self.anonymous_result(node).unwrap_or(Type::Unknown);
        self.anonymous_body(node, parameters, &result);
        // FN-10: the parser has reported a bare operand.
        if self.modes.holding_function() != Some(at) && !node.bare_operand() {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::FUNCTION_VALUE,
                at,
                "an anonymous function cannot be read as a value: call it, or give it \
                 to a parameter that takes a function"
                    .to_string(),
                "FN-17",
            ));
        }
        (ExprKind::Unread, Type::Unknown)
    }

    /// A block or an `if` whose value is used. Out of line: reading
    /// expressions recurses, and its frames stay small.
    #[inline(never)]
    fn flow_value(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        value_use: ValueUse,
        fit: ExpressionFit,
    ) -> (Expr, Use) {
        let at = node.at();
        let (value, outcome, source) = self.flow_for_expression(node, expected, value_use, fit);
        // CTRL-10: "A block whose last statement is an
        // expression has that expression's value and type; any
        // other block has none."
        if value_use == ValueUse::Required && matches!(outcome, Some(Outcome::Nothing)) {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                at,
                "this has no value: a block's value is its last statement, when that \
                 is an expression"
                    .to_string(),
                "CTRL-10",
            ));
        }
        // TYPE-14: what is null alone is of the type its place
        // expects, and rejects where nothing gives it one.
        if matches!(outcome, Some(Outcome::Null)) {
            let mut value = value;
            match expected {
                // An `any` place makes it an `any?` (TYPE-8), and a
                // type not known leaves it unknown.
                Some(expected) => type_null_tails(&mut value, &nullable(expected.clone())),
                None => {
                    self.results.diagnostics.emit(error(
                        Category::Type,
                        codes::NULL_CONTEXT,
                        at,
                        "this is null when its condition does not hold, and nothing here \
                     gives that a type: write the type"
                            .to_string(),
                        "TYPE-14",
                    ));
                }
            }
            return (value, source);
        }
        (value, source)
    }
}

impl<'a> Typer<'a> {
    /// Reads the operator call `node`, whose result is the closed type
    /// `result` ([`Typer::closed_result`]), or uses a reading of it kept
    /// in the same context. A reading where nothing or `result` itself is
    /// expected reads as one where the other is. A trial that expects
    /// another type of it has the kept reading fitted there: that type
    /// is no form `result` takes, so the fit reports, as the reading
    /// would have; the trial asks only whether it reported.
    pub(super) fn memoised_closed(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        (value_use, fit): (ValueUse, ExpressionFit),
        result: Type,
    ) -> Expr {
        let at = node.site();
        let key = Expected::Closed(result.clone(), value_use, fit);
        let agreeing = expected.is_none_or(|ty| *ty == Type::Unknown || *ty == result);
        let trial = self.readings.trials > 0;
        if agreeing {
            if let Some((read_state::Read::Value(value), true)) = self.reading(at, &key, !trial) {
                return value;
            }
        } else if trial
            && let Some(place) = expected.filter(|place| plain(place))
            && let Some((read_state::Read::Value(value), true)) = self.reading(at, &key, false)
        {
            // What the reading would have reported is not applied.
            self.readings.unapplied += 1;
            return self.fit(value, place, "its place");
        }
        let context = if agreeing {
            self.reading_context()
        } else {
            None
        };
        let reported = self.results.diagnostics.len();
        let (value, _) = self.expression_with_fit_read(node, expected, value_use, fit);
        if let Some(context) = context {
            if value.ty == result {
                let clean = self.results.diagnostics.len() == reported;
                self.keep_reading(
                    at,
                    key,
                    context,
                    read_state::Read::Value(value.clone()),
                    clean,
                );
            } else {
                self.drop_reading();
            }
        }
        value
    }

    /// The result of the operator call written at `node`, where its
    /// place cannot shape it: the operator's result is a scalar type
    /// that names none of its generic parameters, and every candidate's
    /// is that type, so no place infers a generic parameter (GEN-2) or
    /// tells one candidate from another (GEN-5). A comparison, `==`, and
    /// a call of such an operator by name. `None` for any other node, and
    /// in composition and a type's operand, which read their own forms.
    pub(super) fn closed_result(&mut self, node: &SourceUse) -> Option<Type> {
        use crate::body::{
            Term,
            terms::{CoreName, Head, Operand},
        };
        if !node.direct() || super::braces::contains_braced_literal(node.view()) {
            return None;
        }
        let program = self.env.program;
        let operator = if let Term::Apply {
            head: Head::Identity(CoreName::Binary(symbol)),
            ..
        } = node.term()
        {
            // `&&` and `||` short-circuit, and a null presence check is
            // not a call (EXPR-6, ERR-12).
            if matches!(symbol, BinaryOperator::And | BinaryOperator::Or)
                || [Operand::Left, Operand::Right].into_iter().any(|slot| {
                    node.view()
                        .operand(slot)
                        .is_some_and(|operand| operand.null())
                })
            {
                return None;
            }
            self.selection.identity(program, symbol.identity())?
        } else {
            let callee = node.callee()?;
            if !callee.is_name() || node.result_tag().is_some() {
                return None;
            }
            let (module, declarations) = self.named_declarations(&callee)?;
            let [declaration] = declarations else {
                return None;
            };
            if program.modules[module].declarations[*declaration].kind != DeclarationKind::Operator
            {
                return None;
            }
            OperatorRef {
                module,
                declaration: *declaration,
            }
        };
        let Some(Detail::Callable(public)) = program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return None;
        };
        let result @ Type::Scalar(_) = public.result.as_ref()? else {
            return None;
        };
        self.selection
            .candidates(
                program,
                self.env.declaration,
                operator,
                true,
                self.env.test_candidates,
            )
            .iter()
            .all(|(_, _, candidate)| candidate.result.as_ref() == Some(result))
            .then(|| result.clone())
    }
}

impl<'a> Typer<'a> {
    /// `Name<arguments>(fields)`: the construction of a generic struct
    /// with its arguments written.
    pub(super) fn typed_constructor(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
    ) -> (ExprKind, Type) {
        let (Some(name), Some(_)) = (node.name(), node.list_site()) else {
            return (ExprKind::Unread, Type::Unknown);
        };
        let (owner, used) = (node.owner, node.used);
        let list = node.construction();
        // ERR-2: `ok` and `err` each take "no generic argument", and
        // no other result form has one to take. The form is read as it
        // would be without them.
        if !node.qualified() && RESULT_FORMS.contains(&name.text.as_ref()) {
            self.results.diagnostics.emit(
                error(
                    Category::Type,
                    codes::GENERIC_ARGUMENT_COUNT,
                    Location::new(self.env.file, name.span),
                    format!("`{}` takes no generic argument", name.text.as_ref()),
                    "ERR-2",
                )
                .with_note("a result's types come from the `result<T, E>` its place expects"),
            );
            if let Some(form) = self.result_form(
                &name,
                self.env.program.operand_use(list.owner, list.used),
                expected,
                ExpressionFit::Value,
            ) {
                return form;
            }
        }
        // The type the `read` pass gave `Name<arguments>`.
        let written = self.written_type_at(owner, used);
        match written.as_deref() {
            Some(Type::Named {
                module,
                declaration,
                arguments,
                widths,
                ..
            }) if self.env.program.modules[*module].declarations[*declaration].kind
                == DeclarationKind::Struct =>
            {
                self.construct(
                    &name,
                    &list,
                    *module,
                    *declaration,
                    Some((arguments.clone(), widths.clone())),
                    true,
                )
            }
            // GEN-8: "A call may supply its generic arguments as a
            // generic constructor does, `count<i64>(3)`." The `read`
            // pass kept them, the name being a function or an operator.
            _ => {
                let generics = self.call_arguments_at(owner, used);
                // TIME-9: an endpoint operation written with its generic
                // argument, `delta_value<i64>(out)`, is the form it is
                // without one, and is held to the same rules; so is one
                // named through an alias of core, `c::valid<i64>(a)`.
                if let Some(operation) = self.hook_operation(name.text.as_ref())
                    && self.language_name(node)
                {
                    let read = self.endpoint(operation, &name, &list);
                    if operation == EndpointOperation::Scheduled {
                        self.scheduled_generics(node, &name);
                    } else {
                        self.endpoint_generics(&name, generics, &read.0);
                    }
                    return read;
                }
                // So is `scheduled<T>()` where no hook stands: it is
                // judged as `scheduled()` is there (`call_read`), and
                // takes no generic argument.
                if EndpointOperation::language_form(name.text.as_ref())
                    == Some(EndpointOperation::Scheduled)
                    && self.language_name(node)
                {
                    self.scheduled_outside_hooks(node.at());
                    self.scheduled_generics(node, &name);
                    return self.unread_call(&list);
                }
                match (generics, self.named_declarations(node)) {
                    (Some(generics), Some(found)) => {
                        self.written_call(&name, &list, found, expected, Some(generics))
                    }
                    _ => self.unread_call(&list),
                }
            }
        }
    }

    /// The call of `name` as the result form it names, when it names
    /// one (ERR-13): `ok`, `err`, `is_ok`, `is_err` or `capture`.
    pub(super) fn result_form(
        &mut self,
        name: &TokenSite,
        application: Written<'a>,
        expected: Option<&Type>,
        fit: ExpressionFit,
    ) -> Option<(ExprKind, Type)> {
        // ERR-7, FN-19: a spread in a capture supplies the enclosed call.
        // That callable owns argument checks and any deferred expansion.
        if name.text.as_ref() != "capture"
            && crate::RESULT_FORMS.contains(&name.text.as_ref())
            && let Some(unread) = self.unread_pack_call(&application.retain())
        {
            return Some(unread);
        }
        Some(match name.text.as_ref() {
            "ok" => self.tagged(true, name, application, expected, fit),
            "err" => self.tagged(false, name, application, expected, fit),
            "is_ok" => self.tag_test(true, name, application),
            "is_err" => self.tag_test(false, name, application),
            "capture" => self.capture(application),
            _ => return None,
        })
    }

    /// `capture(callable, args...)` (ERR-7): "In composition,
    /// `capture(callable, args...)` creates a temporal error boundary.
    /// It names a callable and gives it the arguments its own call
    /// takes, positional or named, read, checked, and selected as that
    /// call's are (EXPR-2, FN-4, GEN-5). In a value function or a hook
    /// it rejects (`capture.phase`) ... Capture of wiring-time scalar
    /// work rejects (`capture.phase`)."
    fn capture(&mut self, application: Written<'a>) -> (ExprKind, Type) {
        // The primary location is the call: `capture` to its `)`.
        let at = application.at();
        if !self.modes.graph() {
            // TST-3: a test's statements outside an `eval` or a `run`
            // are value code.
            let place = if self.env.testing() {
                "a test, outside an `eval` or a `run`"
            } else if self.modes.value_code() {
                "an application's statement"
            } else if self.modes.hook().is_some() {
                "a hook"
            } else if self.modes.generating() {
                "a source"
            } else {
                "a value function"
            };
            self.results.diagnostics.emit(
                error(
                    Category::Phase,
                    codes::CAPTURE_PHASE,
                    at,
                    format!("`capture` is a boundary in composition, and this is {place}"),
                    "ERR-7",
                )
                .with_note("a graph captures a temporal call: `let seen = capture(node, input)`"),
            );
            return self.unread_call(&application.retain());
        }
        // ERR-8: the parser admits just one option, named restart.
        let restart = application.inputs().iter().find_map(|input| {
            if !matches!(input.role, crate::body::terms::Role::Configuration(_)) {
                return None;
            }
            let option = application.child_use(input.value)?;
            let value = self.expression_use(option, Some(&BOOL));
            Some(Box::new(self.fit(
                value,
                &BOOL,
                "the restart option of `capture`",
            )))
        });
        // "It names a callable": the first argument, by position.
        let first = application.arguments().next();
        let Some((label, callable)) = first else {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::ARGUMENT_MISSING,
                at,
                "`capture` is given nothing: it names the callable it covers".to_string(),
                "ERR-7",
            ));
            return (ExprKind::Unread, Type::Unknown);
        };
        let named = (label.is_none() && matches!(callable.term(), Term::Ref(NameKey::Lexical(_))))
            .then(|| callable.name())
            .flatten();
        let Some(callee) = named else {
            self.results.diagnostics.emit(error(
                Category::Phase,
                codes::CAPTURE_PHASE,
                callable.at(),
                "`capture` names the callable it covers, and this is no name".to_string(),
                "ERR-7",
            ));
            return self.unread_call(&application.retain());
        };
        let local = self.local_use(callable);
        // FN-17: a function parameter is called by its name, as a
        // declared function is, and the boundary covers what it is given.
        let parameter = local.and_then(|index| match &self.flow.locals()[index].ty {
            Type::Function(template) => Some((index, template.clone())),
            _ => None,
        });
        let declared = match self.env.program.binding_of(callable.owner, callable.used) {
            Some(Binding::Declarations {
                module,
                declarations,
            }) => Some((*module, declarations.as_slice())),
            _ => None,
        };
        if parameter.is_none() && declared.is_none() {
            // Another local or parameter is no callable. A name nothing
            // binds is left for the prelude, and is not judged.
            if local.is_some() {
                self.results.diagnostics.emit(error(
                    Category::Phase,
                    codes::CAPTURE_PHASE,
                    callable.at(),
                    format!(
                        "`capture` names the callable it covers, and `{}` is none",
                        callee.text.as_ref()
                    ),
                    "ERR-7",
                ));
            }
            return self.with_position(Modes::CALLABLE, Some(callable.site()), |typer| {
                typer.unread_call(&application.retain())
            });
        }
        // The call it names, read as that call is: from the same application,
        // less the name.
        let (kind, ty) = self.with_position(Modes::CALLABLE, Some(callable.site()), |typer| {
            let name = super::required(callable.name());
            let list = application.retain();
            match parameter {
                Some((index, template)) => {
                    typer.call_function_parameter(name, &list, index, &template)
                }
                None => typer.call_named(name, &list, super::required(declared), None, None),
            }
        });
        // The call is held to what any call in a graph is: a `const`
        // parameter is given no connection (FN-3).
        self.constants_of(&kind);
        let call = Expr {
            kind,
            ty,
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        };
        // "It names a callable": a struct's name constructs a value,
        // and is no call that a boundary covers.
        if matches!(call.kind, ExprKind::Construct { .. }) {
            self.results.diagnostics.emit(error(
                Category::Phase,
                codes::CAPTURE_PHASE,
                callable.at(),
                format!(
                    "`capture` names the callable it covers, and `{}` is a struct: a \
                     construction is no temporal call",
                    callee.text.as_ref()
                ),
                "ERR-7",
            ));
            return (ExprKind::Unread, Type::Unknown);
        }
        self.check_capture_phase(&call, self.category(&call), Some(callee.text.as_ref()));
        self.retain_read(super::Read::Capture, at, application);
        let kind = ExprKind::Capture {
            call: Box::new(call),
            named: callable.at(),
            restart,
        };
        (kind, Type::Unknown)
    }
}

/// The literals a delta's place gives a type.
#[ext(DeltaLiteral)]
impl SourceUse {
    /// EXPR-5, EXPR-9: literals, aggregates and prefix operations
    /// that can be read against the lifted payload of a delta.
    fn delta_literal(&self) -> bool {
        self.direct()
            && (self.literal()
                || self.view().aggregate().is_some() && !self.view().pair()
                || matches!(
                    self.term(),
                    Term::Apply {
                        head: Head::Identity(CoreName::Unary(_)),
                        ..
                    }
                ))
    }
}

/// CTRL-16, TYPE-14: gives `ty` to `value`, which is null alone, and to the
/// null at each tail of its blocks and branches. A branch that returns has no
/// value (CTRL-5), and keeps its own type.
fn type_null_tails(value: &mut Expr, ty: &Type) {
    match &mut value.kind {
        ExprKind::Block { returns: true, .. } => return,
        ExprKind::Block {
            value: Some(tail), ..
        } => type_null_tails(tail, ty),
        ExprKind::If {
            then, otherwise, ..
        } => {
            type_null_tails(then, ty);
            if let Some(otherwise) = otherwise {
                type_null_tails(otherwise, ty);
            }
        }
        _ => {}
    }
    value.ty.clone_from(ty);
}

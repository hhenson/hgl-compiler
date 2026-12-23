//! An expression, typed: a literal, a name and the read of a local, a
//! tuple, a sequence and its pairs, and what a condition proves of a
//! nullable binding (EXPR-3, EXPR-5, EXPR-9, ERR-12). Part of the typing
//! pass ([`super`]); [`Typer::expression`] hands every other form to the
//! module that reads it.

use std::borrow::Cow;

use super::{SourceUse, Written};
use crate::body::{
    Term, Use,
    terms::{
        Aggregate, CollectionMode, CoreName, Head, Literal, NameKey, Operand, Predicate, Primitive,
    },
};
use hgl_diagnostics::{Category, Location};

use super::control::{Outcome, ValueUse, branch_is_null, branch_takes_its_type};
use super::fit::{
    accepts_float, field_value_type, fitted_input_pattern, hook_payload_type, is_atomic_field,
    is_integer_literal, not_null, nullable, open, whole,
};
use super::held::{held_type, ordinary_place};
use super::node::RefRead;
use super::operands::{Read, contextual_leaf, takes_its_type, written_null};
use super::results::proof_binding;
use super::{Fact, Typer, children};
use crate::hir::{
    BinaryOperator, EndpointOperation, Expr, ExprKind, Hook, LocalId, UnaryOperator, Value,
    ValueCategory,
};
use crate::program::{Binding, DeclarationKind, LocalKind};
use crate::signals::is_signal;
use crate::types::{Argument, ConstantValue, Detail, GenericKind, Scalar, Type};
use crate::{codes, error};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ExpressionFit {
    Value,
    InputPattern,
}

impl ExpressionFit {
    pub(super) fn input_type(self, supplied: &Expr, expected: &Type) -> Option<Type> {
        match self {
            Self::Value => None,
            Self::InputPattern => fitted_input_pattern(supplied, expected),
        }
    }
}

impl<'a> Typer<'a> {
    /// Dispatch a borrowed operand with the same expected type.
    pub(super) fn expression_use(&mut self, value: Written<'_>, expected: Option<&Type>) -> Expr {
        self.expression(&value.retain(), expected)
    }
    // ---- Expressions ----

    /// The expression `node`, typed. `expected` is the type its place
    /// expects, which gives a literal or a sequence its type (EXPR-5);
    /// whether the result fits is for [`Typer::fit`].
    ///
    /// What is read inside it, a block's statements among them, is part
    /// of the construct around it, which may read it again
    /// ([`Typer::begin_construct`]): so it is counted while it is read.
    pub(super) fn expression(&mut self, node: &SourceUse, expected: Option<&Type>) -> Expr {
        self.expression_in_flow(node, expected, ValueUse::Required)
    }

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
        // TYPE-9: outside a graph a place takes an ordinary value, and a
        // literal written there is one.
        let ordinary = expected.map(|expected| {
            if self.modes.graph {
                Cow::Borrowed(expected)
            } else {
                ordinary_place(self.env.program, expected)
            }
        });
        let expected = ordinary.as_deref();
        // GEN-5, EXPR-5: a call whose result its place cannot shape is
        // read once, whatever its place (#1039). Reject other shapes at
        // dispatch before looking up or retaining a trial operand.
        if !self.modes.graph
            && !self.modes.type_query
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
        let shape = if self.modes.reporting_default_slots {
            super::reports::open_shape(node.view(), expected)
        } else {
            None
        };
        let expected = shape.as_ref().or(expected);
        self.expressing += 1;
        let reported = self.results.diagnostics.len();
        // ERR-7: the position is this node's alone. What is read inside it
        // is the same reading wherever the node stands.
        let holding = self.modes.holding_capture;
        let (mut value, source) = self.with_position(
            |modes| &mut modes.holding_capture,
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

    /// TYPE-7, TYPE-14, EXPR-9: a later walk of the HIR can give this leaf
    /// the type of its place, including a `null` a CTRL-16 `if` gives.
    pub(super) fn record_leaf(&mut self, read: Written<'_>, value: &Expr) {
        if read.at() == value.at
            && (contextual_leaf(read) || matches!(value.kind, ExprKind::Literal(Value::Null)))
        {
            self.retain_read(Read::Leaf, value.at, read);
        }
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
            } => self.sequence(node, expected, fit),
            Term::Apply {
                head: Head::Primitive(Primitive::Aggregate(Aggregate::Braces)),
                ..
            } if !node.view().keyed() => {
                let context =
                    not_null(expected).filter(|ty| matches!(ty, Type::Set(_)) || open(ty));
                let (kind, ty) = self.sequence(node, context, fit);
                let ty = match ty {
                    Type::List { element, .. } => {
                        let set = Type::Set(element);
                        self.check_collection_constants(node.view().entries(), &set);
                        self.check_inferred_key(&set, node);
                        set
                    }
                    other => other,
                };
                (kind, ty)
            }
            _ if node.view().keyed() => self.keyed_literal(node, not_null(expected), fit),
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
                Term::Ref(NameKey::Builtin(word)) if word.as_ref() == "delta" => {
                    self.delta_constructor(node.view())
                }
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
            } => self.member(node.view()),
            // The body has its own scope and result (FN-7, FN-14).
            // The function itself "is no value" (FN-17): what accepts one,
            // a parameter that takes a function or a direct call, reads it
            // before this.
            Term::Lambda { .. } => {
                let parameters = self.anonymous_parameters(node);
                let result = self.anonymous_result(node).unwrap_or(Type::Unknown);
                self.anonymous_body(node, parameters, &result);
                // FN-10: the parser has reported a bare operand.
                if self.modes.holding_function != Some(at) && !node.bare_operand() {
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
            Term::Apply {
                head: Head::Identity(CoreName::GetItem),
                ..
            } => self.index(node.view()),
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
                let (value, outcome, source) = self.flow_with_fit(node, expected, value_use, fit);
                // CTRL-10: "A block whose last statement is an
                // expression has that expression's value and type; any
                // other block has none."
                if value_use == ValueUse::Required && matches!(outcome, Outcome::Nothing) {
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
                if matches!(outcome, Outcome::Null) {
                    let mut value = value;
                    match expected {
                        // An `any` place makes it an `any?` (TYPE-8), and a
                        // type not known leaves it unknown.
                        Some(expected) => value.ty = nullable(expected.clone()),
                        None => self.results.diagnostics.emit(error(
                            Category::Type,
                            codes::NULL_CONTEXT,
                            at,
                            "this is null when its condition does not hold, and nothing here \
                             gives that a type: write the type"
                                .to_string(),
                            "TYPE-14",
                        )),
                    }
                    return (value, source);
                }
                return (value, source);
            }
            _ => (ExprKind::Unread, Type::Unknown),
        };
        if matches!(kind, ExprKind::Unread) && !node.lambda() {
            self.forget();
        }
        if self.modes.graph {
            self.constants_of(&kind);
        }
        let value = Expr {
            kind,
            ty,
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        };
        // TIME-1: a read in a hook of a temporal input's child.
        if node.projection() {
            return (self.child_read(node.view(), value), node.used);
        }
        (value, node.used)
    }

    /// TYPE-18: check a cold `type(e)` operand without runtime effects,
    /// preserving operand diagnostics while discarding local mutations.
    pub(super) fn type_query_operand(
        &mut self,
        query: &SourceUse,
    ) -> (Type, crate::constant::QueryType) {
        let at = query.at();
        if let Some(known) = self.constants.remembered_type(at) {
            let ty = match &known {
                crate::constant::QueryType::Resolved(resolved) => resolved.clone(),
                crate::constant::QueryType::Reported
                | crate::constant::QueryType::InstanceDependent(_)
                | crate::constant::QueryType::Unresolved => Type::Unknown,
            };
            return (ty, known);
        }
        let mut mark = self.mark();
        // A cold block may assign an existing local or its capability alias (TYPE-18).
        let querying = self.modes.type_query;
        let enclosing_selection = self.results.set_nested_query_selects(false);
        let selections_before = self.results.selections().len();
        let (ty, new_errors, selects, operand) = self.in_type_query(|typer| {
            let operand = query
                .operand(Operand::Sole)
                .map(|node| typer.expression(&node, None));
            let provisional_result = operand
                .as_ref()
                .and_then(|value| typer.provisional_type(value, selections_before))
                .is_some();
            let ty = operand
                .as_ref()
                .map_or(Type::Unknown, |value| value.ty.clone());
            let new_errors = typer.results.diagnostics.as_slice()[mark.results.diagnostics..]
                .iter()
                .any(|report| report.severity == hgl_diagnostics::Severity::Error);
            // The outer descriptor can contain this query as a nominal argument.
            // Retain its need for selection without adding its calls to runtime HIR.
            let selects = provisional_result || typer.results.nested_query_selects;
            typer
                .results
                .set_nested_query_selects(enclosing_selection || (querying && selects));
            typer.results.discard_selections(&mark.results);
            // TYPE-18 evaluates nothing of the operand. Its local
            // effects and deferred calls do not belong to the body.
            typer.restore_read(&mut mark, false);
            (ty, new_errors, selects, operand)
        });
        // OPS-2: the operand's callbacks are checked by its reading, or,
        // where those checks wait, kept for them, as the query becomes
        // its type (FN-17).
        if let Some(operand) = operand {
            self.keep_deferred_body(at, &[crate::hir::Stmt::Expr(operand)]);
        }
        let has_unknown = ty.any_part(&|part| matches!(part, Type::Unknown), &|_| false);
        let result = if new_errors {
            crate::constant::QueryType::Reported
        } else if !querying
            && selects
            && self.env.instance().is_empty()
            && self.env.inputs.pack_inputs.is_none()
            && !self.env.signature.generics.is_empty()
        {
            // GEN-7, TYPE-18: an open generic body's provisional operator
            // result cannot settle a Type-valued argument or its requirements.
            // Reread the cold operand with the concrete body and its locals.
            crate::constant::QueryType::InstanceDependent(self.query_bindings(query))
        } else if has_unknown {
            if self.results.diagnostics.has_errors() {
                crate::constant::QueryType::Reported
            } else if !self.env.signature.generics.is_empty()
                && self.env.instance().is_empty()
                && self.env.inputs.pack_inputs.is_none()
            {
                // TYPE-18, GEN-8: the operand of a cold query in a generic
                // body may select its result only in the concrete instance.
                // It still supplies a Type-valued constant here. Preserve the
                // partial operand type; the instance rereads the lexical query.
                crate::constant::QueryType::Resolved(ty.clone())
            } else {
                crate::constant::QueryType::Unresolved
            }
        } else if crate::constant::type_has_deferred_query(&ty) {
            crate::constant::QueryType::Unresolved
        } else {
            crate::constant::QueryType::Resolved(ty.clone())
        };
        let previous = self.constants.remember_type(at, result.clone());
        self.type_query_locations.push((at, previous));
        let value_ty = match &result {
            crate::constant::QueryType::Resolved(resolved) => resolved.clone(),
            crate::constant::QueryType::Reported
            | crate::constant::QueryType::InstanceDependent(_)
            | crate::constant::QueryType::Unresolved => Type::Unknown,
        };
        (value_ty, result)
    }

    /// Pre-evaluates every outermost `type(...)` query inside `node` in the
    /// current lexical scope so `read_constant` reads their checked types.
    pub(super) fn remember_type_queries_in(&mut self, node: &super::SourceUse) {
        let mut queries = Vec::new();
        super::type_queries::outermost_type_queries(node, &mut queries);
        for query in &queries {
            self.type_query_operand(query);
        }
    }

    /// What a form this pass does not read assigns is not followed, so
    /// every `var` may have a value after it.
    pub(super) fn forget(&mut self) {
        self.flow.assigned.fill(true);
    }

    /// A literal, with the type its form gives it. `null` has the type
    /// its place expects, which is a nullable one (TYPE-14).
    fn literal(
        &mut self,
        node: &SourceUse,
        atom: &Literal,
        expected: Option<&Type>,
    ) -> (ExprKind, Type) {
        // A literal the lexer or `forms` has reported has no value
        // here, and no type: it is reported once (ERR-9). Its value is
        // read as every constant's is (`crate::constant::literal`).
        let read = match atom {
            Literal::Null => {
                return match expected {
                    // TYPE-14: "`T?` denotes an ordinary value that is
                    // either a T or null."
                    Some(expected @ Type::Nullable(_)) => {
                        (ExprKind::Literal(Value::Null), expected.clone())
                    }
                    // "It does not make null an admitted value of
                    // unqualified T." An `any` is one too: its box holds a
                    // value (TYPE-8). Only a type not known says nothing.
                    Some(expected) if *expected != Type::Unknown => {
                        let report = error(
                            Category::Type,
                            codes::TYPE_MISMATCH,
                            node.at(),
                            format!("`null` is no value of `{expected}`: write `{expected}?`"),
                            "TYPE-14",
                        );
                        // TYPE-16: null in a delta's place is nothing
                        // published, and a published null is the delta
                        // that holds one.
                        let optional = matches!(
                            expected,
                            Type::Delta(of)
                                if matches!(**of, Type::Nullable(_))
                                    || matches!(
                                        &**of,
                                        Type::Atomic(inner) if matches!(**inner, Type::Nullable(_))
                                    )
                        );
                        self.results.diagnostics.emit(if optional {
                            report.with_note(format!("a published null is `{expected}()`"))
                        } else {
                            report
                        });
                        (ExprKind::Literal(Value::Null), Type::Unknown)
                    }
                    // What the place expects is not known.
                    Some(_) => (ExprKind::Literal(Value::Null), Type::Unknown),
                    // "`null` has the nullable type its place expects,
                    // and rejects where nothing gives it one."
                    None => {
                        self.results
                            .diagnostics
                            .emit(super::fit::null_context(node.at()));
                        (ExprKind::Literal(Value::Null), Type::Unknown)
                    }
                };
            }
            _ => crate::constant::literal(atom),
        };
        match read {
            Some((value, scalar)) => (ExprKind::Literal(value), Type::Scalar(scalar)),
            None => (ExprKind::Unread, Type::Unknown),
        }
    }

    /// A name: a parameter, a local, a constant of a module, or a
    /// generic value parameter. Calls and members resolve the names
    /// they use as callees or type names before reading ordinary values.
    fn name(&mut self, node: &SourceUse) -> Expr {
        let at = node.at();
        if node.keyed_field()
            && let Some(reports) = self
                .env
                .program
                .contextual_type_reports_of(node.owner, node.used)
        {
            for report in reports {
                self.results.diagnostics.emit(report.clone());
            }
        }
        let unread = Expr {
            kind: ExprKind::Unread,
            ty: Type::Unknown,
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        };
        if let Some(local) = self.source_local(node) {
            if self.names_pack(local) {
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::TYPE_MISMATCH,
                    at,
                    format!(
                        "`{}` is a pack and cannot be read as an ordinary value",
                        self.flow.locals[local].name
                    ),
                    "FN-19",
                ));
                return unread;
            }
            if self.reject_function_value(local, at, None) {
                return unread;
            }
            return self.read_local(local, node);
        }
        let Some(name) = node.name() else {
            return unread;
        };
        // UNIT-13: "A constant is read by its name wherever an ordinary
        // value is." Its type is the one it is written with.
        if let Some((module, &[declaration])) = self.named_declarations(node) {
            let owner = &self.env.program.modules[module];
            if let Some(Detail::Constant(ty)) = owner.details.get(declaration) {
                return Expr {
                    kind: ExprKind::Constant {
                        module,
                        declaration,
                    },
                    ty: ty.clone(),
                    at,
                    category: ValueCategory::Unsettled,
                    widened: false,
                };
            }
            let declared = &owner.declarations[declaration];
            if declared.kind.is_adaptor() {
                self.adaptor_use(name.text.as_ref(), at, declared.at, "is no value");
                return unread;
            }
            if matches!(
                declared.kind,
                DeclarationKind::Struct | DeclarationKind::Enum | DeclarationKind::NativeType
            ) {
                // The resolver already reports the malformed generic application (GEN-14).
                let rejected_application = declared.kind == DeclarationKind::Struct
                    && self
                        .env
                        .tree()
                        .owner(declared.typing_owner())
                        .declaration
                        .generic_list
                        .is_some()
                    && node.before_less(false);
                if !rejected_application {
                    self.reject_type_name_value(name.text.as_ref(), at, declared.at);
                }
                return unread;
            }
        }
        if let Some((module, first)) = self.function_name(node) {
            // FN-17: a function or an operator is given by its name only
            // as the argument of a parameter that takes a function; the
            // reader of such an argument never reads it as a value here.
            // GEN-14: a generic one before an adjacent `<` is already
            // rejected as a malformed application.
            let declared = &self.env.program.modules[module].declarations[first];
            let applied = self
                .env
                .tree()
                .owner(declared.typing_owner())
                .declaration
                .generic_list
                .is_some()
                && node.before_less(true);
            if !applied {
                let operator = declared.kind == DeclarationKind::Operator;
                self.reject_function_name_value(name.text.as_ref(), operator, at, declared.at);
            }
            return unread;
        }
        let Some(Binding::Local { at: declared, kind }) = self.binding(node) else {
            return unread;
        };
        if *kind == LocalKind::PackIterationKey {
            // CTRL-16: a computed pass binds its key as a constant, also
            // when an anonymous body inside the pass reads the key.
            let literal = self
                .bound_pack_key(*declared)
                .and_then(|value| match value {
                    ConstantValue::Int(position) => Some((Value::Int(*position), Scalar::I64)),
                    ConstantValue::Str(name) => Some((Value::Str(name.clone()), Scalar::Str)),
                    _ => None,
                });
            return literal.map_or(unread, |(value, scalar)| Expr {
                kind: ExprKind::Literal(value),
                ty: Type::Scalar(scalar),
                at,
                category: ValueCategory::Unsettled,
                widened: false,
            });
        }
        if *kind != LocalKind::GenericParameter {
            return unread;
        }
        let Some(generic) = self
            .env
            .signature
            .generics
            .iter()
            .find(|generic| generic.at == *declared)
        else {
            return unread;
        };
        let given = self
            .env
            .instance()
            .iter()
            .find(|(parameter, _)| parameter == declared)
            .map(|(_, argument)| argument);
        // GEN-13a, condition 4: nothing in the signature says what a plain
        // parameter is, and the call does.
        let ty = match &generic.kind {
            GenericKind::Value(ty) => ty,
            GenericKind::Plain if !matches!(given, Some(Argument::Type(_))) => &Type::Unknown,
            GenericKind::Plain | GenericKind::Type => {
                self.reject_type_name_value(name.text.as_ref(), at, *declared);
                return unread;
            }
            GenericKind::Pack { .. } => return unread,
        };
        // GEN-7, GEN-13 and TYPE-10: a signature's list size is read as
        // an integer constant. Other value parameters use their declared type.
        let ty = if generic.inferred_list_size {
            Type::Scalar(Scalar::I64)
        } else if *ty == Type::Unknown {
            // GEN-13b: one written without a type is of the type the
            // `requires` states. Where that is not one type, each
            // instance reads the body with the type its argument has.
            match self.untyped_parameter_types(*declared).as_slice() {
                [ty] => ty.clone(),
                _ => {
                    self.env.program.defer_to_instances(
                        self.env.declaration.typing_owner(),
                        (node.owner, node.used),
                        crate::obligations::Entry::ValueCheck,
                        at,
                    );
                    // GEN-7, D1: where nothing says what `X` is, the body
                    // reads it as a value of a type of its own, which is
                    // no other, as `a` of `a: T` is of `T`. A default is
                    // no body: the call that takes it judges it.
                    let default =
                        self.modes.default || self.env.declaration.kind == DeclarationKind::Struct;
                    if given.is_none() && !default && self.nothing_types(generic) {
                        Type::Parameter {
                            name: generic.name.clone(),
                            at: *declared,
                        }
                    } else {
                        Type::Unknown
                    }
                }
            }
        } else {
            ty.clone()
        };
        Expr {
            kind: self
                .env
                .instance()
                .iter()
                .find_map(|(parameter, argument)| {
                    // A contextual argument reread in an instance can
                    // use a value the instance has already supplied.
                    if parameter == declared
                        && let Argument::Constant(given) = argument
                    {
                        self.env.program.constant(&given.value, &ty, at)
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| ExprKind::GenericValue {
                    name: name.text.to_string(),
                    at: *declared,
                }),
            ty,
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        }
    }

    /// GEN-13: a type name does not denote an ordinary value.
    fn reject_type_name_value(&mut self, name: &str, at: Location, declared: Location) {
        self.results.diagnostics.emit(
            error(
                Category::Type,
                codes::TYPE_MISMATCH,
                at,
                format!("`{name}` names a type and cannot be read as a value"),
                "GEN-13",
            )
            .with_related(declared, "type declared here"),
        );
    }

    /// EXPR-1, FN-8, FN-17: grouping does not change whether an
    /// argument needs a callable slot before it can be read.
    pub(super) fn deferred_function(&self, node: &SourceUse) -> bool {
        let inner = node.ungrouped();
        inner.reference() || self.function_name(&inner).is_some()
    }

    /// An operand whose place is not known, as in a call this pass does
    /// not read or for a parameter whose type was rejected. A function
    /// named there may be what a parameter takes (FN-17), so it is left
    /// unread rather than reported as a value. A function reference is
    /// left so too, and an anonymous function reports only what its body
    /// does.
    pub(super) fn unknown_operand(&mut self, node: &SourceUse) -> Expr {
        if self.deferred_function(node) {
            return Expr {
                kind: ExprKind::Unread,
                ty: Type::Unknown,
                at: node.at(),
                category: ValueCategory::Unsettled,
                widened: false,
            };
        }
        self.with_position(
            |modes| &mut modes.holding_function,
            Some(node.ungrouped().at()),
            |typer| typer.expression(node, Some(&Type::Unknown)),
        )
    }

    /// The module and first declaration of a name that names only
    /// functions or operators (FN-17), and so is no ordinary value.
    pub(super) fn function_name(&self, node: &SourceUse) -> Option<(usize, usize)> {
        if !node.is_name() || self.source_local(node).is_some() {
            return None;
        }
        let (module, declarations) = self.named_declarations(node)?;
        let first = *declarations.first()?;
        declarations
            .iter()
            .all(|&declaration| {
                matches!(
                    self.env.program.modules[module].declarations[declaration].kind,
                    DeclarationKind::Function(_)
                        | DeclarationKind::NativeFunction(_)
                        | DeclarationKind::Operator
                        // SVC-3a: a service is what a function is.
                        | DeclarationKind::Interface(_)
                )
            })
            .then_some((module, first))
    }

    /// FN-17: a function or an operator named where an ordinary value
    /// is read. It is called, or given to a parameter that takes a
    /// function, and is never read, stored or returned.
    fn reject_function_name_value(
        &mut self,
        name: &str,
        operator: bool,
        at: Location,
        declared: Location,
    ) {
        let (what, kind) = if operator {
            ("an operator", "operator")
        } else {
            ("a function", "function")
        };
        self.results.diagnostics.emit(
            error(
                Category::Type,
                codes::FUNCTION_VALUE,
                at,
                format!(
                    "`{name}` names {what} and cannot be read as a value: call it, or give it \
                     to a parameter that takes a function"
                ),
                "FN-17",
            )
            .with_related(declared, format!("{kind} declared here")),
        );
    }

    /// FN-17 condition 7: a function reference (`function_reference`,
    /// FN-17d) read as an ordinary value. It is written only as the
    /// argument of a parameter that takes a function, which the
    /// argument reader takes before this one. A type's name is no
    /// ordinary value either (GEN-13).
    fn function_reference_value(&mut self, node: &SourceUse) -> Expr {
        let unread = Expr {
            kind: ExprKind::Unread,
            ty: Type::Unknown,
            at: node.at(),
            category: ValueCategory::Unsettled,
            widened: false,
        };
        let Some(callee) = node.operand(Operand::Callee) else {
            return unread;
        };
        let Some(name) = callee.name() else {
            return unread;
        };
        if let Some((module, first)) = self.function_name(&callee) {
            let declared = &self.env.program.modules[module].declarations[first];
            let operator = declared.kind == DeclarationKind::Operator;
            self.reject_function_name_value(name.text.as_ref(), operator, callee.at(), declared.at);
        } else if let Some((module, &[declaration])) = self.named_declarations(&callee) {
            let declared = &self.env.program.modules[module].declarations[declaration];
            if matches!(
                declared.kind,
                DeclarationKind::Struct | DeclarationKind::Enum | DeclarationKind::NativeType
            ) {
                self.reject_type_name_value(name.text.as_ref(), callee.at(), declared.at);
            }
        }
        unread
    }

    /// A read of the local `local`, written at `node`. EXPR-3: "every
    /// path reaching a read must assign it."
    pub(super) fn read_local(&mut self, local: LocalId, node: &SourceUse) -> Expr {
        let at = node.at();
        // TYPE-18 obtains a declared type without evaluating the local.
        if !self.modes.type_query && !self.flow.assigned[local] {
            self.results.diagnostics.emit(
                error(
                    Category::Name,
                    codes::BINDING_UNASSIGNED,
                    at,
                    format!(
                        "`{}` is read before it is given a value",
                        self.flow.locals[local].name
                    ),
                    "EXPR-3",
                )
                .with_related(self.flow.locals[local].at, "declared here"),
            );
            // One report for one `var`.
            self.flow.assigned[local] = true;
        }
        if self.flow.bound_children.contains_key(&local)
            && let Type::Endpoint(payload) = &self.flow.locals[local].ty
        {
            let value = self.child_read(
                node.view(),
                Expr {
                    kind: ExprKind::BoundChild(local),
                    ty: (**payload).clone(),
                    at,
                    category: ValueCategory::Unsettled,
                    widened: false,
                },
            );
            // ERR-12 refines the value read by this alias. Where the
            // alias names its endpoint, ERR-14 still takes the locator.
            if self.modes.naming != Some(at)
                && self.modes.binding_child != Some(at)
                && self.flow.present.contains(&Fact::Present(local))
                && let Type::Nullable(inner) = &value.ty
            {
                return Expr {
                    ty: (**inner).clone(),
                    kind: ExprKind::PresentChild(Box::new(value)),
                    at,
                    category: ValueCategory::Unsettled,
                    widened: false,
                };
            }
            return value;
        }
        if self.is_temporal_input(local)
            && (self.modes.hook.is_some() || self.modes.initializer.is_some())
        {
            // TIME-1: where a child is read, `parts[1]`, the read is the
            // child's, judged where the child is (`child_read`); and a
            // child named as an endpoint, `valid(parts[1])`, is not read.
            let child = self.reads_children()
                && self.continues_chain(node.view(), &self.flow.locals[local].ty);
            if !child && self.modes.naming != Some(at) {
                // FN-16: "A `ref` parameter and its children ... are
                // endpoints, not values". A child of one is reported where
                // it is read (`child_read`).
                if self.is_reference(local) && self.reads_children() {
                    self.ref_read(local, None, RefRead::Value, at);
                } else {
                    self.payload_read(local, at);
                }
            }
        }
        // FN-20: "A `ref` parameter of a node ... has no value to read
        // (FN-16), so a condition that reads one, or a child of one,
        // rejects where it is declared (`ref.read`)". Given to an
        // endpoint operation it is named, and not read.
        // A cold `type(low)` reads nothing of it (TYPE-18).
        if self.modes.expecting
            && self.is_reference(local)
            && self.modes.naming != Some(at)
            && !self.modes.type_query
        {
            self.ref_read(local, None, RefRead::Value, at);
        }
        // FN-16, proposed: "a read of its value rejects", of `out` of a
        // `ref` result, a part of it among them.
        if Some(local) == self.flow.out
            && self.env.signature.reference
            && self.reads_children()
            && self.modes.naming != Some(at)
        {
            self.ref_read(local, None, RefRead::Value, at);
        }
        self.signal_read(local, at, None);
        // TIME-7: "`out` is read in a `when` and in `stop` ... `start`
        // neither reads nor writes it". Nor does a `state`'s or a
        // `cache`'s initializer, which gives it its first value on
        // every start (TIME-6), before the node has published.
        if Some(local) == self.flow.out {
            if self.modes.hook == Some(Hook::Start) {
                self.out_lifecycle(
                    at,
                    "`out` is neither read nor written in `start`".to_string(),
                );
            } else if self.modes.initializer.is_some() {
                self.out_lifecycle(
                    at,
                    "`out` is read in a `when` and in `stop`, and a `state` or a `cache` is \
                     given its first value on every start, before the node has published"
                        .to_string(),
                );
            }
        }
        // TIME-3: the node's scheduler or alarm used in `start` is what
        // may wake a handler that subscribes to no input. "Any use in
        // `start` counts; what a function given the capability does
        // with it is not followed."
        if self.modes.hook == Some(Hook::Start)
            && self.capability(local).is_some_and(|capability| {
                matches!(
                    self.flow.locals[capability].kind,
                    LocalKind::Inject(injected) if injected.is_timer()
                )
            })
        {
            self.flow.driven = true;
        }
        // TIME-8: "A capability is used within the node that injects it
        // and is not retained". An injected capability other than `out`,
        // which is the node's result, and a parameter of a capability's
        // type are both one.
        if self.is_capability(local)
            && let Some(how) = self.retained(node)
        {
            self.results.diagnostics.emit(
                error(
                    Category::Injectable,
                    codes::CAPABILITY_AS_VALUE,
                    at,
                    format!(
                        "`{}` is a capability, and is not retained: this is {how}",
                        self.flow.locals[local].name
                    ),
                    "TIME-8",
                )
                .with_note(
                    "a capability is bound to a `let`, given to a parameter of its type, or \
                     read through a property, `clock.evaluation_time`",
                ),
            );
        }
        let (ty, present) = self.flow.local_read_type(local);
        let ty = self.membership_type(ty.clone());
        if let Some((_, Argument::Constant(value))) = self
            .flow
            .field_passes
            .iter()
            .find(|(binding, _)| *binding == self.flow.locals[local].at)
            && let Some(kind) = self.env.program.constant(&value.value, &ty, at)
        {
            return Expr {
                kind,
                ty,
                at,
                category: ValueCategory::Value,
                widened: false,
            };
        }
        if let Some((_, value)) = self
            .env
            .inputs
            .const_inputs
            .iter()
            .find(|(parameter, _)| *parameter == self.flow.locals[local].at)
        {
            return Expr {
                at,
                ty,
                ..value.clone()
            };
        }
        // ERR-12: a binding a test proved is not null is read as its
        // payload, which the read records (`ExprKind::Narrowed`).
        let kind = if present && !whole(&ty) && self.deferred_presence(local) {
            ExprKind::DeferredPresent(local)
        } else if present && matches!(self.flow.locals[local].ty, Type::Nullable(_)) {
            ExprKind::Narrowed(local)
        } else {
            ExprKind::Local(local)
        };
        let endpoint = self.is_temporal_input(local) || Some(local) == self.flow.out;
        // FN-20: a node's condition reads an input as a lifted function's
        // argument, its payload, as a hook does (FN-12, TYPE-11).
        let payload = self.modes.hook.is_some() || self.node_condition();
        let ty = if payload && endpoint {
            // The base of a child, and an endpoint that is named, keep the
            // types of their parts, which are endpoints themselves.
            if self.modes.naming == Some(at) || self.continues_chain(node.view(), &ty) {
                hook_payload_type(&ty)
            } else {
                held_type(self.env.program, ty.omission_removed())
            }
        } else {
            ty
        };
        Expr {
            kind,
            ty,
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        }
    }

    /// An ordinary binding may still be unknown where a generic
    /// graph is read. Keep its null test until this instance is known.
    fn deferred_presence(&self, local: LocalId) -> bool {
        self.modes.graph && self.flow.locals[local].category != ValueCategory::Connection
    }

    /// The bindings the condition `condition` proves are not null: those
    /// where it holds, and those where it does not.
    ///
    /// ERR-12: "An immutable nullable parameter or local may be tested
    /// directly against null." A `var` may be given a null after its
    /// test, and so is proved nothing of.
    pub(super) fn null_tests(&self, condition: &Expr) -> (Vec<Fact>, Vec<Fact>) {
        // ERR-12, ERR-3: "An immutable ... binding, a `let`, a
        // parameter, or an iteration binding".
        let immutable = |local: LocalId| {
            matches!(
                self.flow.locals[local].kind,
                LocalKind::Parameter | LocalKind::Let | LocalKind::Iteration
            )
        };
        let payload = |local: LocalId| match &self.flow.locals[local].ty {
            Type::Endpoint(payload) if self.flow.bound_children.contains_key(&local) => payload,
            ty => ty,
        };
        let refinable = |local: LocalId| {
            immutable(local)
                && (matches!(payload(local), Type::Nullable(_))
                    || matches!(payload(local), Type::Unknown) && self.deferred_presence(local))
        };
        // ERR-3: "In composition a test of a connection is an ordinary
        // lifted call (FN-6): it gives a connection of `bool` and no
        // fact."
        // A binding written `result<T, E>?` that a null test has proved
        // present is read as its result (ERR-12), and is tested as one.
        // The proof may stand before the condition, or be the left
        // operand of the connective the test is the right operand of:
        // `outcome != null && is_ok(outcome)`.
        let tagged = |local: LocalId, known: &[Fact]| {
            let binding = &self.flow.locals[local];
            let present = Fact::Present(local);
            let present = self.flow.present.contains(&present) || known.contains(&present);
            let ty = match payload(local) {
                Type::Nullable(inner) if present => inner,
                ty => ty,
            };
            // A deferred projection retains this lexical fact and checks
            // that its read settled to an ordinary result binding.
            immutable(local)
                && match ty {
                    Type::Result { .. } => {
                        binding.category == ValueCategory::Value || self.deferred_presence(local)
                    }
                    Type::Unknown => self.deferred_presence(local),
                    _ => false,
                }
        };
        null_tests(
            condition,
            &Proofs {
                refinable: &refinable,
                tagged: &tagged,
                inputs: &|| self.temporal_inputs(),
                child_guard: &|operation, child| self.child_guard_facts(operation, child),
                packed: &|entry| self.pack_endpoint_selection(entry),
            },
            &[],
        )
    }

    /// The temporal inputs of the function being read: its parameters
    /// that are not `const` (FN-1). A parameter's local has its
    /// position among the parameters.
    pub(super) fn temporal_inputs(&self) -> Vec<LocalId> {
        (0..self.env.signature.parameters.len())
            .filter(|&local| self.is_temporal_input(local))
            .collect()
    }

    /// True when `local` is a temporal input of a temporal function.
    pub(super) fn is_temporal_input(&self, local: LocalId) -> bool {
        self.env
            .signature
            .parameters
            .get(local)
            .is_some_and(|parameter| {
                !parameter.constant && !matches!(parameter.ty, Type::Function(_))
            })
    }

    fn keyed_literal(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        fit: ExpressionFit,
    ) -> (ExprKind, Type) {
        let items = node.entries();
        let schema = match expected {
            Some(Type::Named {
                module,
                declaration,
                arguments,
                kind: crate::types::NamedKind::Struct,
                ..
            }) if !items.is_empty() => Some((module, declaration, arguments)),
            _ => None,
        };
        self.results.record_capture_key(node.at(), schema.is_some());
        if let Some((module, declaration, arguments)) = schema {
            let declared = &self.env.program.modules[*module].declarations[*declaration];
            if let Some(name) = &self
                .env
                .tree()
                .owner(declared.typing_owner())
                .declaration
                .name
            {
                return self.construct(
                    name,
                    node,
                    *module,
                    *declaration,
                    Some(arguments.clone()),
                    true,
                );
            }
            return (ExprKind::Unread, Type::Unknown);
        }
        if matches!(expected, Some(Type::Dict { .. })) {
            return self.pairs(&items, expected, fit);
        }
        // An implied enum member, a null, or an empty nested collection can
        // take its type from a sibling. Probe both columns in written order;
        // commit the complete reads only once both types are available.
        let mut known = [Vec::new(), Vec::new()];
        let mut has_null = [false, false];
        let mark = self.mark();
        for pair in &items {
            for (side, part) in pair.entries().into_iter().take(2).enumerate() {
                has_null[side] |= branch_is_null(&part);
                if !branch_takes_its_type(&part) {
                    known[side].push(self.expression(&part, Some(&Type::Unknown)).ty);
                }
            }
        }
        self.take_back(mark, false);
        let [key, value] = std::array::from_fn(|side| {
            sequence_element(&known[side].iter().collect::<Vec<_>>(), has_null[side])
        });
        if (key.is_none() || value.is_none()) && !expected.is_some_and(open) {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::SEQUENCE_CONTEXT,
                node.at(),
                "this dictionary needs a key and value type from its entries or its context"
                    .to_string(),
                "EXPR-9",
            ));
        }
        let ty = Type::Dict {
            key: Box::new(key.unwrap_or(Type::Unknown)),
            value: Box::new(value.unwrap_or(Type::Unknown)),
        };
        self.check_inferred_key(&ty, node);
        self.pairs(&items, Some(&ty), fit)
    }

    fn check_inferred_key(&mut self, ty: &Type, node: &SourceUse) {
        if crate::key_types::check_inferred_key(
            self.env.program,
            ty,
            node.at(),
            self.results.diagnostics,
        ) {
            self.results
                .record_inferred_key(self.env.tree().annotation_key(node.owner, node.used));
        }
    }

    /// Read a literal component with the fit of the enclosing operand.
    pub(super) fn read_literal_part(
        &mut self,
        node: &SourceUse,
        ty: &Type,
        fit: ExpressionFit,
    ) -> Expr {
        self.expression_with_fit(node, Some(ty), ValueUse::Required, fit)
            .0
    }

    /// Fit a literal component after it has been read.
    pub(super) fn fit_literal_part(
        &mut self,
        value: Expr,
        expected: &Type,
        place: &str,
        fit: ExpressionFit,
    ) -> Expr {
        let pattern_type = fit.input_type(&value, expected);
        self.fit(value, pattern_type.as_ref().unwrap_or(expected), place)
    }

    /// EXPR-9, EXPR-17: how many entries the dictionary literal `node`
    /// has, where every key is a known constant of `key`. The repeat of a
    /// constant key rejects, so the keys are distinct and each makes one
    /// entry. `None` where a key is no known constant, or an entry no
    /// pair.
    pub(super) fn written_entry_count(&self, node: &SourceUse, key: &Type) -> Option<usize> {
        let items = node.ungrouped().entries();
        let keys: Vec<_> = items.iter().filter_map(SourceUse::pair_key).collect();
        (keys.len() == items.len()
            && keys.into_iter().all(|written| {
                self.read_value(written, Some(key))
                    .is_ok_and(|value| value.key().is_some())
            }))
        .then_some(items.len())
    }

    /// Read and fit the two columns of a dictionary in written order.
    fn pairs(
        &mut self,
        items: &[SourceUse],
        expected: Option<&Type>,
        fit: ExpressionFit,
    ) -> (ExprKind, Type) {
        let sides = match expected {
            Some(Type::Dict { key, value }) => Some(((**key).clone(), (**value).clone())),
            _ => None,
        };
        let unknown = Type::Unknown;
        let (key_type, value_type) = match &sides {
            Some((key, value)) => (key, value),
            None => (&unknown, &unknown),
        };
        let mut key_null = false;
        let mut value_null = false;
        let entries: Vec<(Expr, Expr)> = items
            .iter()
            .filter(|item| item.direct() && item.view().pair())
            .filter_map(|pair| {
                let (key, value) = (pair.operand(Operand::Key)?, pair.operand(Operand::Value)?);
                key_null |= branch_is_null(&key);
                value_null |= branch_is_null(&value);
                let key = self.read_literal_part(&key, key_type, fit);
                let value = self.read_literal_part(&value, value_type, fit);
                Some(if sides.is_some() {
                    let key_place = "a dictionary's key";
                    let value_place = "a dictionary's value";
                    (
                        self.fit_literal_part(key, key_type, key_place, fit),
                        self.fit_literal_part(value, value_type, value_place, fit),
                    )
                } else {
                    (key, value)
                })
            })
            .collect();
        if let Some(ty @ Type::Dict { .. }) = expected {
            self.check_collection_constants(
                items
                    .iter()
                    // EXPR-9: only an entry with a key is checked; a
                    // non-pair kept by recovery has none.
                    .filter_map(SourceUse::pair_key)
                    .collect::<Vec<_>>()
                    .into_iter(),
                ty,
            );
        }
        let ty = match (expected, &sides) {
            // TST-5 and EXPR-9: a column the place leaves open takes its
            // type from the entries, as one written with no place does
            // (`keyed_literal`): an eval cell of a generic target's
            // `dict<str, V>` says what `V` is from its values (#838).
            (Some(Type::Dict { .. }), Some((key, value))) => {
                let side = |declared: &Type, column: &[&Expr], has_null: bool| {
                    if whole(declared) {
                        return declared.clone();
                    }
                    let known: Vec<&Type> = column
                        .iter()
                        .map(|entry| &entry.ty)
                        .filter(|ty| whole(ty))
                        .collect();
                    sequence_element(&known, has_null).unwrap_or_else(|| declared.clone())
                };
                let keys: Vec<&Expr> = entries.iter().map(|(key, _)| key).collect();
                let values: Vec<&Expr> = entries.iter().map(|(_, value)| value).collect();
                Type::Dict {
                    key: Box::new(side(key, &keys, key_null)),
                    value: Box::new(side(value, &values, value_null)),
                }
            }
            (Some(expected), Some(_)) => expected.clone(),
            // A place whose type is known and is no dictionary is given
            // a dictionary of what is not known, which it reports as
            // none of what it expects.
            (Some(expected), None) if !open(expected) => Type::Dict {
                key: Box::new(Type::Unknown),
                value: Box::new(Type::Unknown),
            },
            _ => Type::Unknown,
        };
        (ExprKind::Pairs(entries), ty)
    }

    /// `(a, b)`. An expected tuple of as many elements gives each its
    /// expected type.
    fn tuple(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        fit: ExpressionFit,
    ) -> (ExprKind, Type) {
        let items = node.entries();
        // True when nothing is expected of the tuple, which is not the
        // same as what is expected not being known.
        let unexpected = expected.is_none();
        // EXPR-8: where no type is expected of its entries, or what is
        // expected is not yet known (GEN-2), each entry would be its
        // position's type.
        let entries_untyped = not_null(expected).is_none_or(open);
        let expected = match not_null(expected) {
            Some(Type::Tuple(expected)) if expected.len() == items.len() => Some(expected),
            _ => None,
        };
        let elements: Vec<Expr> = items
            .iter()
            .enumerate()
            .map(|(index, item)| match expected {
                Some(expected) => {
                    let ty = &expected[index];
                    let element = self.read_literal_part(item, ty, fit);
                    self.fit_literal_part(element, ty, "this element of the tuple", fit)
                }
                // Nothing is expected of the tuple, and so of its
                // elements: `(null, 1)` gives its `null` no type.
                None if unexpected => self.expression(item, None),
                // What the place expects is not known, or is no tuple
                // of this length: what an element is expected to be is
                // not known either, and nothing is reported of that.
                None => self.expression(item, Some(&Type::Unknown)),
            })
            .collect();
        if entries_untyped {
            self.signal_entries(&elements, "an entry of a tuple", "EXPR-8");
        }
        // An element that does not fit has been reported: the tuple is
        // of the type expected, and is not reported again.
        let ty = match expected {
            Some(expected) => Type::Tuple(expected.clone()),
            None => Type::Tuple(elements.iter().map(|element| element.ty.clone()).collect()),
        };
        (ExprKind::Tuple(elements), ty)
    }

    /// `[a, b]`: a sequence of values (EXPR-9). "The use site and
    /// expected type constrain element types": an expected list or set
    /// gives the elements their type. With none, the values are a list
    /// of the one type they have, `f64` when some are `i64` and some
    /// `f64` (NUM-1).
    ///
    /// In a list, colon entries abbreviate tuples. A dictionary or trace
    /// place reads them according to its own rules.
    fn sequence(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        fit: ExpressionFit,
    ) -> (ExprKind, Type) {
        // True when nothing is expected of the sequence, which is not
        // the same as what is expected not being known.
        let unexpected = expected.is_none();
        let items = node.entries();
        // TST-5: where a trace is expected, the sequence is one
        // written out.
        if let Some(Type::Trace { cell, .. }) = not_null(expected) {
            return self.trace(&items, cell);
        }
        // EXPR-8: "Harness `_` and timed cells exist only in test
        // traces; outside them a sequence is ordinary data and a
        // placeholder is not a value." Where what is expected is not
        // known, it may be a trace, and nothing is reported (ERR-9).
        let mut holes = Vec::new();
        for item in &items {
            if item.direct() && item.view().pair() {
                holes.extend(
                    item.view()
                        .entries()
                        .map(Written::retain)
                        .filter(SourceUse::hole),
                );
            } else if item.hole() {
                holes.push(item.clone());
            }
        }
        if !holes.is_empty() {
            if !expected.is_some_and(open) {
                for hole in &holes {
                    self.placeholder(
                        hole,
                        "`_` is no value: it stands for no publication, in a trace of a test",
                        "EXPR-8",
                    );
                }
            }
            return (ExprKind::Unread, Type::Unknown);
        }
        // A sequence is no `null`: of a `set<i64>?` expected, the set.
        let expected = not_null(expected);
        // EXPR-9: "Entries are either all values or all colon-separated
        // pairs", which the parser holds a sequence to. Pairs, and no
        // entries where a dictionary is expected, are read as one.
        let pairs = items.iter().any(|item| item.direct() && item.view().pair());
        if matches!(expected, Some(Type::Dict { .. })) && (items.is_empty() || pairs)
            || pairs && matches!(expected, Some(Type::Set(_)))
        {
            return self.pairs(&items, expected, fit);
        }
        let element = match expected {
            Some(Type::List { element, .. }) | Some(Type::Set(element)) => Some(&**element),
            _ => None,
        };
        if let (Some(element), Some(expected)) = (element, expected) {
            let elements: Vec<Expr> = items
                .iter()
                .map(|item| {
                    let value = self.read_literal_part(item, element, fit);
                    self.fit_literal_part(value, element, "an element", fit)
                })
                .collect();
            if matches!(expected, Type::Set(_)) {
                let entries: Vec<_> = items.iter().map(|item| item.view()).collect();
                self.check_collection_constants(entries.into_iter(), expected);
            }
            // TYPE-10: "Size participates in identity." A list of a
            // size that is known has that many entries.
            if let Type::List {
                size: Some(size), ..
            } = expected
                && let ConstantValue::Int(size) = size.value
                && i64::try_from(elements.len()) != Ok(size)
            {
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::TYPE_MISMATCH,
                    node.at(),
                    format!(
                        "this has {} {}, and a `{expected}` has {size}",
                        elements.len(),
                        if elements.len() == 1 {
                            "entry"
                        } else {
                            "entries"
                        }
                    ),
                    "TYPE-10",
                ));
            }
            return (ExprKind::Sequence(elements), expected.clone());
        }
        // From here the place gives the entries no type. Where it
        // expects a type that is known and holds no sequence, an `i64`,
        // the sequence is no value of it. It is then a list of what is
        // not known, which the place reports as no `i64`, and its
        // entries are not judged as well. A dictionary's entries are for
        // the pass that reads dictionaries.
        let misplaced = expected
            .is_some_and(|expected| !open(expected) && !matches!(expected, Type::Dict { .. }));
        let unjudged = if misplaced {
            Type::List {
                element: Box::new(Type::Unknown),
                size: None,
            }
        } else {
            Type::Unknown
        };
        // An entry that takes its type from its place, `null`, says
        // nothing of what the sequence holds: the others are read
        // first, and it is then read as an element of their type.
        // Where what the place expects is not known, what an entry is
        // expected to be is not known either: the `[]` of `[[]]` is
        // then not reported.
        let of_entry = if unexpected {
            None
        } else {
            Some(&Type::Unknown)
        };
        // A block among the entries may assign what another reads
        // (CTRL-10), and an entry that takes its type from its place is
        // read after the others. With a block among them the others
        // are read first only to learn their type, that reading taken
        // back, and every entry is then read where it is written.
        let ordered = items.iter().any(holds_block) && self.may_reread();
        let mut read: Vec<Option<Expr>> = items
            .iter()
            .map(|item| {
                if branch_takes_its_type(item) {
                    return None;
                }
                if !ordered {
                    return Some(self.expression(item, of_entry));
                }
                let mark = self.mark();
                let entry = self.expression(item, of_entry);
                self.take_back(mark, false);
                Some(entry)
            })
            .collect();
        // EXPR-9: an entry that is a connection of `signal` rejects as a
        // tuple's does (EXPR-8). The sequence then has no type, and its
        // entries are not judged against one another (ERR-9).
        if !misplaced && read.iter().flatten().any(|entry| is_signal(&entry.ty)) {
            let elements: Vec<Expr> = items
                .iter()
                .enumerate()
                .map(|(position, item)| match read[position].take() {
                    Some(entry) if !ordered => entry,
                    _ => self.expression(item, Some(&Type::Unknown)),
                })
                .collect();
            self.signal_entries(&elements, "an entry of a list", "EXPR-9");
            return (ExprKind::Sequence(elements), unjudged);
        }
        let known: Vec<&Type> = read.iter().flatten().map(|entry| &entry.ty).collect();
        let has_null = items.iter().any(branch_is_null);
        // GEN-7, EXPR-9: an unfinished entry can change the sequence's
        // inferred type, even when another entry supplies a type now.
        // Leave a hole for the instance's join rather than fixing the
        // types of this list and of every place that infers from it. One
        // that waits for nothing, `(1, [])`, changes no type. Pairs wait
        // for the place that reads them as a dictionary.
        let pending = self.modes.graph
            && !misplaced
            && read.iter().flatten().any(|entry| {
                !whole(&entry.ty) && (pairs || super::shared_packs::waiting_for_input(self, entry))
            });
        // EXPR-9: "Entries of two types reject, and so do entries that
        // give no type: `[]`, `[null]`." Where what the place expects
        // is not known, neither is the sequence, and nothing is
        // reported.
        let Some(mut of) = sequence_element(&known, has_null) else {
            if unexpected {
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::SEQUENCE_CONTEXT,
                    node.at(),
                    "nothing here says what this sequence holds: write its type".to_string(),
                    "EXPR-9",
                ));
            }
            let elements = items
                .iter()
                .map(|item| self.expression(item, Some(&Type::Unknown)))
                .collect();
            return (ExprKind::Sequence(elements), unjudged);
        };
        let mut rejected = false;
        if pending && unexpected && known.first().is_some_and(|ty| whole(ty)) {
            // Once the first entry supplies its type, a pending entry
            // cannot repair a conflict among the complete ones. A float
            // can widen integer literals but cannot convert i64 values.
            let known: Vec<&Type> = known.into_iter().filter(|ty| whole(ty)).collect();
            if let Some(joined) = sequence_element(&known, has_null) {
                let before = self.results.diagnostics.len();
                for entry in read.iter().flatten().filter(|entry| whole(&entry.ty)) {
                    self.fit(entry.clone(), &joined, "an element, as the first is,");
                }
                rejected = self.results.diagnostics.len() != before;
                if rejected {
                    // Keep the explicit error on the source entry. There
                    // is no pending join to recheck for this sequence.
                    of = joined;
                }
            }
        }
        // Where what the place expects is not known, it may be what
        // gives entries of two types their one type: a `list<Base>` for
        // an `A` and a `B` that inherit from it. Such entries are not
        // judged here, and the sequence has no type. Where the place
        // is known and holds no sequence, the place reports it.
        if !unexpected
            && !pending
            && read.iter().flatten().any(|entry| {
                !(self.admits(&of, &entry.ty) || is_integer_literal(entry) && accepts_float(&of))
            })
        {
            let elements = items
                .iter()
                .enumerate()
                .map(|(position, item)| match read[position].take() {
                    Some(entry) if !ordered => entry,
                    _ => self.expression(item, Some(&Type::Unknown)),
                })
                .collect();
            return (ExprKind::Sequence(elements), unjudged);
        }
        let elements: Vec<Expr> = items
            .iter()
            .enumerate()
            .map(|(position, item)| {
                let entry = match read[position].take() {
                    Some(entry) if !ordered => entry,
                    _ => self.expression(item, Some(&of)),
                };
                if pending {
                    entry
                } else {
                    self.fit(entry, &of, "an element, as the first is,")
                }
            })
            .collect();
        let element = match (pending && !rejected, has_null) {
            (false, _) => of,
            (true, false) => Type::Unknown,
            (true, true) => Type::Nullable(Box::new(Type::Unknown)),
        };
        let ty = Type::List {
            element: Box::new(element),
            size: None,
        };
        (ExprKind::Sequence(elements), ty)
    }

    /// Reports each of `entries` that is a connection of `signal` or of
    /// `signal?`, `what` saying where it stands and `rule` the rule of
    /// that form (EXPR-8, EXPR-9). Kept out of line, as the reports below
    /// are: reading expressions recurses, and its frames stay small.
    #[inline(never)]
    fn signal_entries(&mut self, entries: &[Expr], what: &str, rule: &'static str) {
        for entry in entries.iter().filter(|entry| is_signal(&entry.ty)) {
            self.signal_position(entry.at, what, rule);
        }
    }

    /// TYPE-12: "a signal is part of no other type". Reports the
    /// connection of `signal` at `at`, which would be `what`, where
    /// nothing else says what type that is (EXPR-8, EXPR-9, TYPE-5).
    #[inline(never)]
    pub(super) fn signal_position(&mut self, at: Location, what: &str, rule: &'static str) {
        self.results.diagnostics.emit(
            error(
                Category::Type,
                codes::SIGNAL_POSITION,
                at,
                format!("this is a `signal`, and would be {what}"),
                rule,
            )
            .with_note("a `signal` is the whole type of an input, and part of no other type"),
        );
    }

    /// Reports each connection of `signal` at its place that would have
    /// decided the type parameter of the field named with it (TYPE-5).
    #[inline(never)]
    pub(super) fn signal_fields(&mut self, fields: Vec<(Location, &str)>) {
        for (at, field) in fields {
            let what = format!("the type of the field `{field}`");
            self.signal_position(at, &what, "TYPE-5");
        }
    }
}

/// EXPR-9: the first entry that supplies a type fixes the element type,
/// with numeric widening and the nullable form for a literal null.
pub(super) fn sequence_element(known: &[&Type], has_null: bool) -> Option<Type> {
    let first = *known.first()?;
    let numbers = |ty: &Type| matches!(ty, Type::Scalar(Scalar::I64 | Scalar::F64));
    let ty = if known.iter().all(|ty| numbers(ty))
        && known.iter().any(|ty| **ty == Type::Scalar(Scalar::F64))
    {
        Type::Scalar(Scalar::F64)
    } else {
        first.clone()
    };
    Some(if has_null && !matches!(ty, Type::Nullable(_)) {
        Type::Nullable(Box::new(ty))
    } else {
        ty
    })
}

/// What [`null_tests`] asks of the function a condition is read in.
struct Proofs<'p> {
    /// Which bindings a null test proves anything of.
    refinable: &'p dyn Fn(LocalId) -> bool,
    /// Which bindings a tag test proves anything of, given what is
    /// known.
    tagged: &'p dyn Fn(LocalId, &[Fact]) -> bool,
    /// Every temporal input, for a `valid()` written with no argument.
    inputs: &'p dyn Fn() -> Vec<LocalId>,
    /// The admission facts from a guard on a child (TIME-1, TIME-4).
    child_guard: &'p dyn Fn(EndpointOperation, &Expr) -> Vec<Fact>,
    /// Which direct pack entry a selector names (FN-19).
    packed: &'p dyn Fn(&Expr) -> Option<crate::hir::PackEndpointSelection>,
}

/// What a condition proves: where it holds, and where it does not.
/// `refinable` says which bindings a null test proves anything of, and
/// `inputs` gives every temporal input, for a `valid()` written with no
/// argument.
///
/// ERR-12: a binding "tested directly against null": `value != null`,
/// `value == null`, with the `null` on either side. TIME-4: "A guard is
/// a test of `valid(input)` or of `modified(input)`, on the input by its
/// name". ERR-3: "Track
/// negation, short-circuit paths". A test of anything else, a field or
/// a call, proves nothing.
fn null_tests(condition: &Expr, proofs: &Proofs, assumed: &[Fact]) -> (Vec<Fact>, Vec<Fact>) {
    let Proofs {
        refinable,
        tagged,
        inputs,
        child_guard,
        packed,
    } = proofs;
    let both = |first: Vec<Fact>, second: Vec<Fact>| -> Vec<Fact> {
        first
            .into_iter()
            .filter(|fact| second.contains(fact))
            .collect()
    };
    let either = |mut first: Vec<Fact>, second: Vec<Fact>| -> Vec<Fact> {
        first.extend(second);
        first
    };
    match &condition.kind {
        // `valid(value)`, `valid([a, b])`, `valid()`: every endpoint
        // named is valid where it holds. Where it does not, one of them
        // is not, and nothing is proved of any.
        // TIME-9: `all_valid` is true "where every one is" valid, and
        // so the collection with them, as `valid` proves it; and
        // TIME-1: "`all_valid(parts)` admits every child".
        ExprKind::Endpoint {
            operation: operation @ (EndpointOperation::Valid | EndpointOperation::AllValid),
            inputs: named,
        } => {
            let valid = match named {
                Some(named) => named.clone(),
                None => inputs(),
            };
            let mut facts: Vec<Fact> = valid.iter().copied().map(Fact::Valid).collect();
            if *operation == EndpointOperation::AllValid {
                facts.extend(valid.into_iter().map(children::all_valid_fact));
            }
            (facts, Vec::new())
        }
        // TIME-4: "A guard is a test of `valid(input)` or of
        // `modified(input)`, on the input by its name ... An input is
        // not modified without being valid, so `modified` of it guards
        // what `valid` of it does; `modified(a, b)`, which holds where
        // either is, guards neither." Nor does `modified()`, of every
        // input, or `modified([])`, of none.
        ExprKind::Endpoint {
            operation: EndpointOperation::Modified,
            inputs: Some(named),
        } => match named.as_slice() {
            [input] => (vec![Fact::Valid(*input)], Vec::new()),
            _ => (Vec::new(), Vec::new()),
        },
        // The same direct-input guards keep the key of each selected
        // temporal pack entry (FN-19, TIME-4).
        ExprKind::PackedEndpoint { operation, inputs }
            if matches!(
                operation,
                EndpointOperation::Valid | EndpointOperation::AllValid
            ) || (*operation == EndpointOperation::Modified && inputs.len() == 1) =>
        {
            let mut facts = Vec::new();
            for input in inputs {
                if let ExprKind::EndpointOf(local) = input.kind {
                    facts.push(Fact::Valid(local));
                    if *operation == EndpointOperation::AllValid {
                        facts.push(children::all_valid_fact(local));
                    }
                } else if let Some(entry) = packed(input) {
                    facts.extend(children::pack_guard_facts(*operation, entry));
                }
            }
            (facts, Vec::new())
        }
        // TIME-4: "A child's guard is a test of `all_valid` of its
        // input, or of `valid` or `modified` of the child as the read
        // names it, `valid(parts[1])` for `parts[1]`". `modified` of it
        // proves what `valid` of it does. One known only when the
        // program runs proves nothing here.
        ExprKind::ChildEndpoint {
            operation:
                operation @ (EndpointOperation::Valid
                | EndpointOperation::AllValid
                | EndpointOperation::Modified),
            child,
        } => (child_guard(*operation, child), Vec::new()),
        // ERR-3: a binding "gains its tag fact from a direct
        // `is_ok`/`is_err` guard on it by its name: where `is_ok` holds
        // it is a success and where it does not a failure, and `is_err`
        // the reverse."
        ExprKind::TagTest { success, value } => {
            let Some(local) = proof_binding(value).filter(|local| tagged(*local, assumed)) else {
                return (Vec::new(), Vec::new());
            };
            let (success_where, failure_where) =
                (vec![Fact::Success(local)], vec![Fact::Failure(local)]);
            if *success {
                (success_where, failure_where)
            } else {
                (failure_where, success_where)
            }
        }
        ExprKind::Unary {
            operator: UnaryOperator::Not,
            operand,
        } => {
            let (when_true, when_false) = null_tests(operand, proofs, assumed);
            (when_false, when_true)
        }
        ExprKind::Binary {
            operator,
            left,
            right,
            ..
        } => match operator {
            BinaryOperator::Equal | BinaryOperator::NotEqual => {
                let tested = match (&left.kind, &right.kind) {
                    (_, ExprKind::Literal(Value::Null)) => left,
                    (ExprKind::Literal(Value::Null), _) => right,
                    _ => return (Vec::new(), Vec::new()),
                };
                let Some(local) = proof_binding(tested).filter(|local| refinable(*local)) else {
                    return (Vec::new(), Vec::new());
                };
                match operator {
                    BinaryOperator::NotEqual => (vec![Fact::Present(local)], Vec::new()),
                    _ => (Vec::new(), vec![Fact::Present(local)]),
                }
            }
            // Both hold where `&&` does; one or other fails where it
            // does not.
            BinaryOperator::And => {
                // The right operand is evaluated where the left
                // holds: what the left proves is known there.
                let (left_true, left_false) = null_tests(left, proofs, assumed);
                let known = [assumed, left_true.as_slice()].concat();
                let (right_true, right_false) = null_tests(right, proofs, &known);
                (either(left_true, right_true), both(left_false, right_false))
            }
            BinaryOperator::Or => {
                // The right operand is evaluated where the left does
                // not hold.
                let (left_true, left_false) = null_tests(left, proofs, assumed);
                let known = [assumed, left_false.as_slice()].concat();
                let (right_true, right_false) = null_tests(right, proofs, &known);
                (both(left_true, right_true), either(left_false, right_false))
            }
            _ => (Vec::new(), Vec::new()),
        },
        _ => (Vec::new(), Vec::new()),
    }
}

/// True when an expression holds a block, at any depth: reading it may
/// then declare a local, assign one, or return (CTRL-10).
pub(super) fn holds_block(node: &SourceUse) -> bool {
    // CTRL-10: only a written block counts. Avoid collecting and sorting
    // the operations of every nested sequence on each contextual read.
    node.body()
        .written_subtree(node.site().origin)
        .any(|(_, origin)| origin.form == crate::body::WrittenForm::Block)
}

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

    /// EXPR-5, EXPR-9: entries in the aggregate's written order.
    fn entries(&self) -> Vec<Self> {
        self.view().entries().map(Written::retain).collect()
    }
    /// EXPR-9: the key of a pair entry. A non-pair, which recovery keeps
    /// after the parser rejects a mixed sequence, has no key (#1618).
    fn pair_key(&self) -> Option<Written<'_>> {
        let view = self.view();
        if self.direct() && view.pair() {
            view.entries().next()
        } else {
            None
        }
    }
    /// GEN-14, LEX-27: a rejected generic application suppresses a second
    /// bare-name diagnostic. A function's opening angle must touch its name.
    fn before_less(&self, attached: bool) -> bool {
        self.parent().is_some_and(|parent| {
            matches!(
                parent.term(),
                Term::Apply {
                    head: Head::Identity(CoreName::Binary(_)),
                    ..
                }
            ) && parent.operand(Operand::Left).as_ref() == Some(self)
                && parent
                    .tokens()
                    .any(|t| t.is_less_than() && (!attached || t.span.start == self.span().end))
        })
    }
}

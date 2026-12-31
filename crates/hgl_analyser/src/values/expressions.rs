//! An expression, typed: a literal, a name and the read of a local, a
//! tuple, a sequence and its pairs (EXPR-3, EXPR-5, EXPR-9). Part of the
//! typing pass ([`super`]); [`Typer::expression`] hands every other form to
//! the module that reads it, and [`super::null_tests`] says what a condition
//! proves.

use super::candidates::Given;
use super::deltas::listed;
use super::endpoints::EndpointShapes;
use super::modes::Modes;
use super::read_state::{self, Expected};
use super::readings::plain;
use crate::RESULT_FORMS;
use crate::hir;
use crate::program::OperatorRef;
use crate::type_values::TypeValues;
use crate::values::call_terms::GivenTerms;
use crate::values::capabilities::KeyedFieldSource;
use crate::values::deltas::DeltaProperties;
use crate::values::operands::SourceOperands;
use crate::values::written::OperandUses;
use easy_ext::ext;
use std::borrow::Cow;

use super::lifting::sequence_element;
use super::{SourceUse, Written};
use crate::body::{
    Term, Use,
    terms::{
        Aggregate, CollectionMode, CoreName, Head, Literal, NameKey, Operand, Predicate, Primitive,
    },
};
use hgl_diagnostics::{Category, Location};

use super::constants::ConstantExpressions;
use super::control::{Outcome, ValueUse};
use super::fit::{
    accepts_float, field_value_type, fitted_input_pattern, hook_payload_type, is_atomic_field,
    is_integer_literal, no_context, not_null, nullable, open, whole,
};
use super::held::{
    connection_in_ordinary, held_type, ordinary_place, plain_struct, struct_with_a_window,
    trace_result,
};
use super::operands::{
    Read, branch_is_null, branch_needs_context, branch_takes_its_type, contextual_leaf,
    takes_its_type, written_null,
};
use super::references::RefRead;
use super::{Fact, Typer};
use crate::hir::{
    BinaryOperator, EndpointOperation, Expr, ExprKind, Hook, LocalId, Value, ValueCategory,
};
use crate::program::Naming;
use crate::program::{Binding, DeclarationKind, LocalKind, Program};
use crate::signals::is_signal;
use crate::types::{Argument, Constant, ConstantValue, Detail, GenericKind, Scalar, Type};
use crate::{codes, error};

pub(super) use super::read_state::ExpressionFit;

impl ExpressionFit {
    /// TIME-7: published collections give their entries a destination.
    /// An ordinary literal instead needs a value from every entry.
    pub(super) fn entry_place(self, collection: &Type) -> Option<&Type> {
        match (self, collection) {
            (Self::Publication, Type::List { element, .. }) => Some(element),
            (Self::Publication, Type::Dict { value, .. }) => Some(value),
            _ => None,
        }
    }

    pub(super) fn input_type(self, supplied: &Expr, expected: &Type) -> Option<Type> {
        match self {
            Self::Value | Self::Publication | Self::NullTest => None,
            Self::ListParameter | Self::LiftedParameter
                if !super::fit::fixed_list_for_parameter(expected, &supplied.ty) =>
            {
                None
            }
            Self::InputPattern
            | Self::OperatorInput(_)
            | Self::ListParameter
            | Self::LiftedParameter => fitted_input_pattern(supplied, expected),
        }
    }
}

/// One entry of a list: written in its brackets, or what a loop form over a
/// range of constant bounds gives in one pass (EXPR-9, EXPR-17).
pub(super) struct ListEntry {
    /// The entry as it is written.
    pub(super) node: SourceUse,
    /// What it ends in, which can take its type from its place: the entry, or
    /// the branch that its pass selects (CTRL-16).
    pub(super) tail: SourceUse,
    /// Its pass selects no branch, and it is null (CTRL-10).
    pub(super) null: bool,
    /// The name of its pass with where that is declared, its value there, and
    /// how many passes there are.
    pub(super) pass: Option<((String, Location), i64, usize)>,
}

impl<'a> Typer<'a> {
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
        // FN-12, GEN-5c condition 6: a call here is one the lifted function
        // takes. A block or conditional says so of its tails instead.
        let lifted_call = (fit == ExpressionFit::LiftedParameter)
            .then(|| node.ungrouped())
            .filter(|inner| !inner.block() && !inner.conditional())
            .map(|inner| match super::symbols::symbol_span(&inner) {
                Some(span) => Location::new(self.env.file, span),
                None => inner.construction().at(),
            });
        // EXPR-1, TYPE-10: a block or conditional passes its own
        // place through to the tail. Literal entries get ordinary places.
        let fit = if matches!(
            fit,
            ExpressionFit::ListParameter | ExpressionFit::LiftedParameter
        ) {
            let inner = node.ungrouped();
            if inner.block() || inner.conditional() {
                fit
            } else {
                ExpressionFit::Value
            }
        } else {
            fit
        };
        // TYPE-9: outside a graph a place takes an ordinary value, and a
        // literal written there is one.
        let ordinary = expected.map(|expected| {
            if self.modes.graph() {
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

    /// TYPE-5, TYPE-7, TYPE-14, EXPR-9: a later walk of the HIR can give this leaf
    /// the type of its place, including a `null` a CTRL-16 `if` gives.
    pub(super) fn record_leaf(&mut self, read: Written<'_>, value: &Expr) {
        if read.at() == value.at
            && (contextual_leaf(read)
                || matches!(value.kind, ExprKind::Literal(Value::Null))
                || matches!(value.kind, ExprKind::Construct { .. })
                    && whole(&value.ty)
                    && read.ungrouped().keyed())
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
            } => {
                let reported = self.results.diagnostics.len();
                // GEN-7d.2: a dependent list type supplies each entry's place.
                let context = expected
                    .filter(|ty| matches!(not_null(Some(ty)), Some(Type::Parameter { .. })))
                    .and_then(|ty| self.symbolic_conversion_type(ty))
                    .filter(|ty| {
                        whole(ty) && matches!(not_null(Some(ty)), Some(Type::List { .. }))
                    });
                if context.is_some() {
                    self.results.defer_type_fit();
                }
                let expected = context.as_ref().or(expected);
                let literal = self.sequence(node, expected, fit);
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
            } => self.index(node.view()),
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

    /// EXPR-9: a set written out. Out of line, as [`Typer::flow_value`] is.
    #[inline(never)]
    fn set_literal(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        fit: ExpressionFit,
    ) -> (ExprKind, Type) {
        let reported = self.results.diagnostics.len();
        let context = not_null(expected).filter(|ty| matches!(ty, Type::Set(_)) || no_context(ty));
        // EXPR-9: infer the member type only for an unresolved set.
        // An explicit `set<any>` still gives its entries their type.
        let read_as = match context {
            Some(Type::Set(element)) if **element == Type::Unknown => Some(&Type::Unknown),
            other => other,
        };
        let (kind, ty) = self.sequence(node, read_as, fit);
        let ty = match ty {
            Type::List { element, .. } => {
                let waiting = self.modes.graph()
                    && matches!(&*element, Type::Nullable(inner) if **inner == Type::Unknown);
                let set = Type::Set(element);
                if let ExprKind::Sequence(entries) = &kind {
                    self.check_collection_constants(node.view().entries(), entries.iter(), &set);
                }
                // ERR-9, GEN-7: the application checks a contextual
                // key, and graph replay checks an unsettled one.
                if !matches!(context, Some(Type::Set(_))) && !waiting {
                    self.check_inferred_key(&set, node);
                }
                set
            }
            other => other,
        };
        self.written_identity(node, expected, (kind, ty), reported)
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
        (value, source)
    }

    /// EXPR-34.9: a mutable binding can later hold another connection.
    pub(super) fn build_time_cast(&self, value: &Expr) -> bool {
        match &value.kind {
            ExprKind::StructCast { value, .. } => plain_struct(&value.ty),
            ExprKind::Local(local) => self.flow.holds_cast(*local),
            _ => false,
        }
    }

    /// EXPR-34.9: ask the connection once, without reading its payload.
    fn cast_presence(&self, kind: ExprKind) -> ExprKind {
        if let ExprKind::Binary {
            operator: operator @ (BinaryOperator::Equal | BinaryOperator::NotEqual),
            left,
            right,
            ..
        } = &kind
        {
            let tested = match (&left.kind, &right.kind) {
                (_, ExprKind::Literal(Value::Null)) => left,
                (ExprKind::Literal(Value::Null), _) => right,
                _ => return kind,
            };
            if self.build_time_cast(tested) && self.composes(tested) {
                return ExprKind::CastPresence {
                    value: tested.clone(),
                    present: *operator == BinaryOperator::NotEqual,
                };
            }
        }
        kind
    }

    /// EXPR-34: `T is S` is "a compile-time `bool`", which an instance knows
    /// where it names a generic parameter. `x is S` asks the value that `x`
    /// holds, "and takes it as it is": no `T?` is read for its T.
    fn is_test(&mut self, node: &SourceUse) -> (ExprKind, Type) {
        let cast = node.predicate() == Some(Predicate::Cast);
        let boolean = Type::Scalar(Scalar::Bool);
        if !cast && self.tests_type(node) {
            self.resolve_tested_types(node);
            let kind = match self.type_condition(node).flatten() {
                Some(holds) => ExprKind::Literal(Value::Bool(holds)),
                None => ExprKind::DeferredPackCondition,
            };
            return (kind, boolean);
        }
        let failed = if cast { Type::Unknown } else { boolean.clone() };
        let (Some(tested), Some(asked)) =
            (node.operand(Operand::Left), node.operand(Operand::Right))
        else {
            return (ExprKind::Unread, failed);
        };
        let before = self.results.diagnostics.len();
        let value = self.expression(&tested, None);
        // EXPR-34, TYPE-12: a hook tests the value, whereas a graph
        // can test the build-time shape of a plain struct.
        if self.results.diagnostics.len() == before
            && (self.reads_children() && self.reject_window_value(&value)
                || self.reject_abstract_read(&value))
        {
            return (ExprKind::Unread, failed);
        }
        if self.reject_given_value(&asked) {
            return (ExprKind::Unread, failed);
        }
        let Some(of) = self.written_type_at(asked.owner, asked.used) else {
            return (ExprKind::Unread, failed);
        };
        let of = self.project_pack_pass_type(&of, asked.at());
        let program = self.env.program;
        let held = &tested_type(program, &value.ty);
        let naming = self.test_naming(node.at(), held, &of);
        if !whole(held) || !whole(&of) {
            return (ExprKind::Unread, failed);
        }
        // EXPR-34.9: even a successful cast must have an ordinary payload.
        let invalid_cast = if !cast {
            false
        } else if is_signal(&of) || connection_in_ordinary(program, &of) {
            true
        } else {
            match struct_with_a_window(program, &of) {
                Ok(window) => window.is_some(),
                Err(_) => {
                    self.results
                        .diagnostics
                        .emit(crate::key_types::storage_limit(asked.at()));
                    return (ExprKind::Unread, failed);
                }
            }
        };
        if invalid_cast {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_NOT_ORDINARY,
                asked.at(),
                format!("a cast requires an ordinary value type, found `{of}`"),
                "EXPR-34",
            ));
            return (ExprKind::Unread, failed);
        }
        // Condition 3: "Where V or S names a generic parameter nothing
        // rejects, and in an instance in which it can never hold the test
        // is false."
        if naming == Naming::Nothing && !can_hold(program, held, &of) {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                asked.at(),
                format!("this is `{held}`, which is never a `{of}`"),
                "EXPR-34",
            ));
            return (ExprKind::Unread, failed);
        }
        // GEN-13a.4: the call decides the kind of an unconstrained S.
        // EXPR-34.9, GEN-7: reread a dependent cast with its actual types.
        // Even a parameter inside S can introduce a window. The input
        // decides the result wrapper and whether null tests compose.
        let connection_cast = cast && self.composes(&value);
        let pending_input =
            connection_cast && matches!(value.ty, Type::Parameter { .. } | Type::PackMember { .. });
        let pending_target = cast && crate::type_facts::mentions_any(&of);
        let pending_kind = matches!(&of, Type::Parameter { at, .. }
            if self.env.signature.generics.iter()
                .any(|generic| generic.at == *at && generic.kind == GenericKind::Plain));
        if pending_input || pending_target || pending_kind {
            program.defer_to_instances(
                self.env.declaration.typing_owner(),
                (asked.owner, asked.used),
                crate::obligations::Entry::ValueCheck,
                asked.at(),
            );
        }
        if cast {
            // EXPR-34.9: a plain struct is known at composition. A lifted
            // cast instead publishes a single nullable value on each tick.
            let lifted = connection_cast && !pending_input && !plain_struct(&value.ty);
            let result = nullable(of.clone());
            // GEN-7 D1, TYPE-9: only defer the type if the two forms
            // differ. A scalar cast gives the same nullable either way.
            let result = if pending_input && Type::atomic(result.clone()) != result {
                Type::Unknown
            } else if lifted {
                Type::atomic(result)
            } else {
                result
            };
            return (
                ExprKind::StructCast {
                    value: Box::new(value),
                    of,
                    lifted,
                },
                result,
            );
        }
        // Condition 5: not "a binding whose type is a type parameter".
        let proves = naming != Naming::Itself && self.proves_struct(&value, held, &of);
        let kind = ExprKind::StructTest {
            value: Box::new(value),
            of,
            proves,
        };
        (kind, boolean)
    }

    /// TYPE-12, TIME-9a.3: judge a whole read at its consumer. A field
    /// projection or a connection forwarded to a temporal parameter can
    /// keep its structure.
    fn check_read_operands(&mut self, expression: &mut Expr, fit: ExpressionFit) {
        let kind = &expression.kind;
        if let Some((BinaryOperator::Equal | BinaryOperator::NotEqual, left, right)) = kind.binary()
            && (matches!(left.kind, ExprKind::Literal(Value::Null))
                || matches!(right.kind, ExprKind::Literal(Value::Null)))
        {
            return;
        }
        let mut refused = false;
        let mut check = |typer: &mut Self, value: &Expr, publication: Option<&Type>| {
            if typer.reject_window_entry(value, publication) {
                refused = true;
            } else {
                typer.reject_abstract_read(value);
            }
        };
        match kind {
            ExprKind::Call {
                callee, arguments, ..
            } => {
                // TYPE-12 is checked when fitting the chosen argument,
                // before it can acquire the type of an abstract parameter.
                for argument in arguments {
                    let value = &argument.value;
                    if !value.ty.structure_only(self.env.program, callee) {
                        self.reject_abstract_read(value);
                    }
                }
            }
            // TYPE-5, EXPR-8, EXPR-9, EXPR-17: composition wires
            // structural entries. A set or a connected dictionary key
            // instead makes a lifted call that takes the values whole.
            ExprKind::Construct { arguments, .. } if !self.modes.graph() => {
                for argument in arguments {
                    check(self, &argument.value, None);
                }
            }
            ExprKind::ListComprehension { entry, .. } if !self.modes.graph() => {
                check(self, entry, fit.entry_place(&expression.ty));
            }
            ExprKind::Tuple(parts) if !self.modes.graph() => {
                for part in parts {
                    check(self, part, None);
                }
            }
            ExprKind::Sequence(parts)
                if !self.modes.graph() || matches!(expression.ty, Type::Set(_)) =>
            {
                let place = fit.entry_place(&expression.ty);
                for part in parts {
                    check(self, part, place);
                }
            }
            ExprKind::Pairs(parts) => {
                let reads_values =
                    !self.modes.graph() || parts.iter().any(|(key, _)| self.composes(key));
                // TIME-7: a published dictionary writes each entry to
                // its own place. The key still needs an ordinary value.
                let publication = fit.entry_place(&expression.ty);
                for (key, value) in parts {
                    check(self, key, None);
                    if reads_values {
                        check(self, value, publication);
                    }
                }
            }
            // ERR-2, OPS-6: both forms take the payload as a value.
            ExprKind::Tagged { payload, .. } | ExprKind::ParentList(payload) => {
                check(self, payload, None)
            }
            ExprKind::Binary { left, right, .. } => {
                check(self, left, None);
                check(self, right, None);
            }
            _ => {}
        }
        if refused {
            expression.ty = Type::Unknown;
        }
    }

    /// TIME-9a.3: a node can forward the declared fields of a plain
    /// abstract endpoint, but cannot take an ordinary value from it.
    pub(super) fn reject_abstract_read(&mut self, value: &Expr) -> bool {
        if !self.reads_children() {
            return false;
        }
        let Some(ty) = self.abstract_read_type(value) else {
            return false;
        };
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::TYPE_MISMATCH,
            value.at,
            format!("this endpoint of type `{ty}` has no whole value to read"),
            "TIME-9a",
        ));
        true
    }

    /// TIME-9a.3, CTRL-10: only result paths inherit whole-value demand.
    /// Report a single failure at the consumer even if both arms need it.
    fn abstract_read_type(&self, value: &Expr) -> Option<Type> {
        let mut read = value;
        while let ExprKind::CheckedChild { read: inner, .. }
        | ExprKind::NullRead { value: inner, .. }
        | ExprKind::PresentChild(inner)
        | ExprKind::NullableValue(inner) = &read.kind
        {
            read = inner;
        }
        let ty = match &read.kind {
            ExprKind::Block { value, .. } => return self.abstract_read_type(value.as_deref()?),
            ExprKind::If {
                then, otherwise, ..
            } => {
                return self
                    .abstract_read_type(then)
                    .or_else(|| self.abstract_read_type(otherwise.as_deref()?));
            }
            // FN-19: an entry with an empty path is the input itself.
            // Its declared type retains an atomic wrapper a hook has read.
            ExprKind::PackEntry { .. } | ExprKind::DeferredPackRead => self.packed_input(read)?,
            _ => {
                if let Some(local) = read.named_local()
                    && self.is_temporal_input(local)
                {
                    self.flow.locals()[local].ty.clone()
                } else {
                    self.child_origin(read)?;
                    self.child_type(read).unwrap_or_else(|| read.ty.clone())
                }
            }
        };
        super::held::has_abstract_child(self.env.program, &ty).then_some(ty)
    }

    /// EXPR-34, conditions 4 and 5: whether a test proves the binding that
    /// `value` reads, of the type `held`, an `of`.
    fn proves_struct(&self, value: &Expr, held: &Type, of: &Type) -> bool {
        let Some(local) = self.proof_binding(value) else {
            return false;
        };
        let binding = &self.flow.locals()[local];
        // "An immutable binding, a parameter, a `let` or an iteration
        // binding, tested by its name".
        let immutable = matches!(
            binding.kind,
            LocalKind::Parameter | LocalKind::Let | LocalKind::Iteration
        );
        // Not "an endpoint of a type with children": an input that is no
        // `atomic<S>`, or a `let` that holds one or a child.
        let input = self.held_input(local).unwrap_or(local);
        let declared = &self.flow.locals()[input].ty;
        let endpoint = self.flow.holds_child(local)
            || (self.modes.hook().is_some() || self.node_condition())
                && self.is_temporal_input(input)
                && !matches!(declared.omission_removed(), Type::Atomic(_));
        // EXPR-34.8: only the plain struct test composes a branch.
        let connection = self.modes.graph()
            && binding.category != ValueCategory::Value
            && !plain_struct(&binding.ty);
        // "That is so where S is V or inherits from V; of an S that is a type
        // parameter the `requires` states that".
        immutable && !endpoint && !connection && self.is_or_stated(of, held)
    }

    /// GEN-7d, GEN-3b.5, TYPE-14: a parameter admits a null literal when
    /// every remaining choice is nullable. An empty or incomplete set of
    /// trials proves nothing.
    fn admits_null_literal(&self, expected: &Type) -> bool {
        if !matches!(expected, Type::Parameter { .. }) {
            return matches!(expected, Type::Nullable(_));
        }
        self.holds_as_listed([expected, expected], |ty, _| {
            matches!(ty.omission_removed(), Type::Nullable(_))
        })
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
                    // Keep the declared type so a sibling expression of
                    // type P still agrees with the literal (GEN-7d).
                    Some(expected) if self.admits_null_literal(expected) => {
                        (ExprKind::Literal(Value::Null), expected.clone())
                    }
                    // "It does not make null an admitted value of
                    // unqualified T." An `any` is one too: its box holds a
                    // value (TYPE-8). Only a type not known says nothing.
                    Some(expected) if *expected != Type::Unknown => {
                        // TST-3: a trace has no written type to put a `?` on.
                        let message = if matches!(expected, Type::Trace { .. }) {
                            "`null` is no trace: one is written `[7, _, 9]`".to_string()
                        } else {
                            format!("`null` is no value of `{expected}`: write `{expected}?`")
                        };
                        let report = error(
                            Category::Type,
                            codes::TYPE_MISMATCH,
                            node.at(),
                            message,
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
                        self.flow.locals()[local].name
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
                    let default = self.modes.reading_default()
                        || self.env.declaration.kind == DeclarationKind::Struct;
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
        if !self.modes.type_query() && !self.flow.assigned()[local] {
            self.results.diagnostics.emit(
                error(
                    Category::Name,
                    codes::BINDING_UNASSIGNED,
                    at,
                    format!(
                        "`{}` is read before it is given a value",
                        self.flow.locals()[local].name
                    ),
                    "EXPR-3",
                )
                .with_related(self.flow.locals()[local].at, "declared here"),
            );
            // One report for one `var`.
            self.flow.assign(local);
        }
        if self.flow.holds_child(local)
            && let Type::Endpoint(payload) = &self.flow.locals()[local].ty
        {
            // GEN-7: a trial of a listed member reads the child as of it.
            let ty = self.membership_type((**payload).clone());
            let mut value = self.child_read(
                node.view(),
                Expr {
                    kind: ExprKind::BoundChild(local),
                    ty,
                    at,
                    category: ValueCategory::Unsettled,
                    widened: false,
                },
            );
            // GEN-7: an instance reads the operand again outside its hook,
            // where the read is still of the value held (TYPE-9, TYPE-11).
            if self.modes.hook().is_none() && !self.continues_chain(node.view(), &value.ty) {
                value.ty = held_type(self.env.program, &value.ty);
            }
            // ERR-12 refines the value read by this alias. Where the
            // alias names its endpoint, ERR-14 still takes the locator.
            let proved = match &value.ty {
                Type::Nullable(inner) if self.flow.present().contains(&Fact::Present(local)) => {
                    Some((**inner).clone())
                }
                Type::Nullable(_) => self.proved_again(&value),
                _ => None,
            };
            if self.modes.naming() != Some(at)
                && self.modes.binding_child() != Some(at)
                && let Some(ty) = proved
            {
                return Expr {
                    ty,
                    kind: ExprKind::PresentChild(Box::new(value)),
                    at,
                    category: ValueCategory::Unsettled,
                    widened: false,
                };
            }
            return value;
        }
        if self.is_temporal_input(local)
            && (self.modes.hook().is_some() || self.modes.initializer().is_some())
        {
            // TIME-1: where a child is read, `parts[1]`, the read is the
            // child's, judged where the child is (`child_read`); and a
            // child named as an endpoint, `valid(parts[1])`, is not read.
            // Nor is one whose fields a loop only names (`names_fields`).
            let ty = &self.flow.locals()[local].ty;
            let child = self.reads_children()
                && (self.continues_chain(node.view(), ty) || self.names_fields(node.view(), ty));
            if !child && self.modes.naming() != Some(at) {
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
        if self.modes.expecting()
            && self.is_reference(local)
            && self.modes.naming() != Some(at)
            && !self.modes.type_query()
        {
            self.ref_read(local, None, RefRead::Value, at);
        }
        // FN-16, proposed: "a read of its value rejects", of `out` of a
        // `ref` result, a part of it among them.
        if Some(local) == self.flow.out()
            && self.env.signature.reference
            && self.reads_children()
            && self.modes.naming() != Some(at)
        {
            self.ref_read(local, None, RefRead::Value, at);
        }
        self.signal_read(local, at, None);
        // TIME-7: "`out` is read in a `when` and in `stop` ... `start`
        // neither reads nor writes it". Nor does a `state`'s or a
        // `cache`'s initializer, which gives it its first value on
        // every start (TIME-6), before the node has published.
        if Some(local) == self.flow.out() {
            if self.modes.hook() == Some(Hook::Start) {
                self.out_lifecycle(
                    at,
                    "`out` is neither read nor written in `start`".to_string(),
                );
            } else if self.modes.initializer().is_some() {
                self.out_lifecycle(
                    at,
                    "`out` is read in a `when` and in `stop`, and a `state` or a `cache` is \
                     given its first value on every start, before the node has published"
                        .to_string(),
                );
            }
        }
        // TIME-3: the node's scheduler or alarm used in `start`, or in a
        // handler an input's wake runs, is what may wake a handler that
        // subscribes to no input. "Any use in either place counts": what
        // the use does, or a function given the capability does with it,
        // is not followed.
        if (self.modes.hook() == Some(Hook::Start)
            || self.modes.hook() == Some(Hook::When) && self.flow.input_woken())
            && self.capability(local).is_some_and(|capability| {
                matches!(
                    self.flow.locals()[capability].kind,
                    LocalKind::Inject(injected) if injected.is_timer()
                )
            })
        {
            self.flow.record_driven();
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
                        self.flow.locals()[local].name
                    ),
                    "TIME-8",
                )
                .with_note(
                    "a capability is bound to a `let`, given to a parameter of its type, or \
                     read through a property, `clock.evaluation_time`",
                ),
            );
        }
        // ERR-3, ERR-12: a test of another name of the input proves
        // nothing of this one.
        let name = self.read_name(local, node);
        let (ty, present) = self.read_type_by(local, name);
        let narrowed = present && *ty != self.flow.locals()[local].ty;
        let ty = self.membership_type(ty.into_owned());
        if let Some((_, Argument::Constant(value))) = self
            .flow
            .field_passes()
            .iter()
            .find(|(binding, _)| *binding == self.flow.locals()[local].at)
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
            .find(|(parameter, _)| *parameter == self.flow.locals()[local].at)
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
        } else if narrowed {
            ExprKind::Narrowed(local)
        } else {
            ExprKind::Local(local)
        };
        let endpoint = self.is_temporal_input(local) || Some(local) == self.flow.out();
        // FN-20: a node's condition reads an input as a lifted function's
        // argument, its payload, as a hook does (FN-12, TYPE-11).
        let payload = self.modes.hook().is_some() || self.node_condition();
        let ty = if payload && endpoint {
            // The base of a child, and an endpoint that is named, keep the
            // types of their parts, which are endpoints themselves.
            if self.modes.naming() == Some(at) || self.continues_chain(node.view(), &ty) {
                hook_payload_type(super::held::omission_removed(self.env.program, &ty))
            } else {
                held_type(self.env.program, self.omission_removed(&ty))
            }
        } else {
            ty
        };
        let read = Expr {
            kind,
            ty,
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        };
        // EXPR-34, condition 4: "Its fields are those of S there, and it is
        // given there as an S." An endpoint that is named is not read.
        match self.flow.proved_struct(name) {
            Some(proved) if self.modes.naming() != Some(at) => Expr {
                ty: proved.clone(),
                kind: ExprKind::ProvedStruct(Box::new(read)),
                at,
                category: ValueCategory::Unsettled,
                widened: false,
            },
            _ => read,
        }
    }

    /// EXPR-33, COLL-7: a set with an entry that is a connection, and a dictionary
    /// with a key that is one, are calls of core's `make_set_` and
    /// `make_dict_`. `literal` is such a form read with EXPR-9's checks,
    /// which hold for it. Where core's own candidate is selected it stays
    /// the literal, which is lifted (FN-6). Where one a program adds is
    /// (GEN-4a), it is that candidate's call. `reported` is the count of
    /// reports before `literal` was read.
    #[inline(never)]
    fn written_identity(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        literal: (ExprKind, Type),
        reported: usize,
    ) -> (ExprKind, Type) {
        let name = match &literal {
            (ExprKind::Sequence(entries), Type::Set(_))
                if entries.iter().any(|entry| self.composes(entry)) =>
            {
                "make_set_"
            }
            (ExprKind::Pairs(entries), Type::Dict { .. })
                if entries.iter().any(|(key, _)| self.composes(key)) =>
            {
                "make_dict_"
            }
            _ => return literal,
        };
        let program = self.env.program;
        let Some(operator) = self.selection.identity(program, name) else {
            return literal;
        };
        // Only a program's candidate is ever called. CORE-11 asks whether
        // one could be, so the call is then read to be observed.
        let observed = self
            .value_candidates(operator)
            .iter()
            .all(|&(module, ..)| module == operator.module);
        if self.results.diagnostics.len() != reported || observed && !self.observes_every_call() {
            return literal;
        }
        let values: Vec<Expr> = match &literal.0 {
            ExprKind::Sequence(entries) => entries.clone(),
            ExprKind::Pairs(entries) => entries
                .iter()
                .map(|(key, value)| Expr {
                    kind: ExprKind::Tuple(vec![key.clone(), value.clone()]),
                    ty: Type::Tuple(vec![key.ty.clone(), value.ty.clone()]),
                    at: key.at,
                    category: ValueCategory::Unsettled,
                    widened: false,
                })
                .collect(),
            _ => return literal,
        };
        let given = node
            .entries()
            .into_iter()
            .zip(values)
            .enumerate()
            .map(|(position, (entry, value))| Given::read(position, entry, value))
            .collect();
        let place = expected.filter(|place| !no_context(place));
        let named = crate::selections::Form::Named;
        if observed {
            let seen = self.observed_apart(|typer| {
                typer.report_site(operator, node.at(), node.at(), named, place);
                typer.call_of_literal(name, operator, given, node.at(), &literal.1, place);
            });
            if let Some(reports) = self.results.reports() {
                reports.replay(&seen);
            }
            return literal;
        }
        // The ordinary report has no site for a literal's call.
        if self.observes_every_call() {
            self.report_site(operator, node.at(), node.at(), named, place);
        }
        let (kind, ty) = self.call_of_literal(name, operator, given, node.at(), &literal.1, place);
        // GEN-7: a type of a generic declaration's own is known in an
        // instance, which selects its candidate again.
        let own = self.env.generic_locations();
        if let ExprKind::Call { callee, .. } = &kind
            && !super::inference::mentions(&literal.1, &own)
            && callee
                .declaration()
                .is_some_and(|(module, _)| module == operator.module)
        {
            return literal;
        }
        (kind, ty)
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
                widths,
                kind: crate::types::NamedKind::Struct,
                ..
            }) if !items.is_empty() => Some((module, declaration, (arguments, widths))),
            _ => None,
        };
        self.results.record_capture_key(node.at(), schema.is_some());
        if let Some((module, declaration, (arguments, widths))) = schema {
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
                    Some((arguments.clone(), widths.clone())),
                    true,
                );
            }
            return (ExprKind::Unread, Type::Unknown);
        }
        if matches!(expected, Some(Type::Dict { .. })) {
            return self.pairs(&items, expected, fit, false);
        }
        // An implied enum member, a null, or an empty nested collection can
        // take its type from a sibling. Probe both columns in written order;
        // commit the complete reads only once both types are available.
        let mut needs_context = [false; 2];
        let mut read = [Vec::new(), Vec::new()];
        let mut has_null = [false, false];
        let mark = self.mark();
        for pair in &items {
            for (side, part) in pair.entries().into_iter().take(2).enumerate() {
                has_null[side] |= branch_is_null(&part);
                if !branch_takes_its_type(&part) {
                    let entry = self.expression(&part, Some(&Type::Unknown));
                    needs_context[side] = needs_context[side] || self.needs_sibling(&entry);
                    read[side].push(entry);
                }
            }
        }
        self.take_back(mark, false);
        let known = [0, 1].map(|side| read[side].iter().map(|entry| &entry.ty).collect::<Vec<_>>());
        // EXPR-9: a key or a value that is a connection of `signal` rejects
        // where no other type is expected of it, as an entry of brackets does.
        let misplaced = expected.is_some_and(|expected| !no_context(expected));
        if !misplaced && known.iter().flatten().any(|ty| is_signal(ty)) {
            let parts: Vec<_> = items.iter().flat_map(|pair| pair.entries()).collect();
            let parts: Vec<Expr> = parts
                .iter()
                .map(|part| self.expression(part, Some(&Type::Unknown)))
                .collect();
            self.signal_entries(&parts, "an entry of a dictionary", "EXPR-9");
            return (ExprKind::Unread, Type::Unknown);
        }
        let [keys, values] = [0, 1].map(|side: usize| read[side].iter().collect::<Vec<_>>());
        let waits = self.columns_wait([&keys, &values], has_null);
        let [key, value] = std::array::from_fn(|side| {
            // EXPR-5, EXPR-9, TYPE-14: a sibling can supply a nested
            // null's place. Otherwise let the first entry settle before
            // fitting later literals, e.g. [1] after a pending list<f64>.
            let entries = &known[side];
            let first = if needs_context[side] {
                entries.iter().position(|ty| whole(ty)).unwrap_or(0)
            } else {
                0
            };
            let of = sequence_element(&entries[first..], has_null[side]);
            let nested = matches!(
                not_null(of.as_ref()),
                Some(Type::Tuple(_) | Type::Dict { .. } | Type::List { .. } | Type::Set(_))
            );
            if waits[side] && !(nested && of.as_ref().is_some_and(whole)) {
                of.map(|ty| match ty {
                    Type::Nullable(_) => Type::Nullable(Box::new(Type::Unknown)),
                    _ => Type::Unknown,
                })
            } else {
                of
            }
        });
        // ERR-9: an incompatible place reports the dictionary itself.
        // An empty dictionary still requires a dictionary context (EXPR-9).
        if (key.is_none() || value.is_none())
            && !expected.is_some_and(open)
            && (!misplaced || items.is_empty())
        {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::SEQUENCE_CONTEXT,
                node.at(),
                "this dictionary needs a key and value type from its entries or its context"
                    .to_string(),
                "EXPR-9",
            ));
        }
        // TYPE-1: only an incomplete key that waits for the instance
        // is checked there. A whole sibling already fixes the key here.
        let key = key.unwrap_or(Type::Unknown);
        let check_key = !waits[0] || whole(&key);
        let ty = Type::Dict {
            key: Box::new(key),
            value: Box::new(value.unwrap_or(Type::Unknown)),
        };
        if check_key {
            self.check_inferred_key(&ty, node);
        }
        let unexpected = not_null(expected).is_none_or(|ty| *ty == Type::Scalar(Scalar::Any));
        self.pairs(&items, Some(&ty), fit, unexpected)
    }

    /// EXPR-8, EXPR-9, TYPE-14: follow only the places a sibling can
    /// supply. A null already given a nullable place by its own collection
    /// waits for that collection to settle its payload.
    fn needs_sibling(&self, entry: &Expr) -> bool {
        if whole(&entry.ty) {
            return false;
        }
        if super::lifting::contextual_tail_use(self, entry).is_some() {
            return !matches!(
                (&entry.kind, &entry.ty),
                (ExprKind::Literal(Value::Null), Type::Nullable(_))
            );
        }
        let needs = |part: &Expr| self.needs_sibling(part);
        match &entry.kind {
            // GEN-2b: an open result can take its type from the sibling
            // when none of the call's inputs can still decide it.
            ExprKind::Call { arguments, .. } => {
                super::lifting::pending_function_inference(&entry.kind)
                    && !arguments.iter().any(|argument| {
                        super::shared_packs::waiting_for_input(self, &argument.value)
                    })
            }
            ExprKind::Tuple(parts) | ExprKind::Sequence(parts) => parts.iter().any(needs),
            ExprKind::Pairs(pairs) => pairs.iter().any(|(key, value)| needs(key) || needs(value)),
            ExprKind::Construct { arguments, .. } => {
                arguments.iter().any(|field| needs(&field.value))
            }
            ExprKind::Tagged { payload, .. } => needs(payload),
            _ => entry
                .kind
                .branch_values()
                .is_some_and(|parts| parts.into_iter().any(needs)),
        }
    }

    /// GEN-7, EXPR-9: whether an entry of each of a dictionary's `columns`
    /// waits for a graph value that can still change the type the entries
    /// share, as one of a list does. Where the first entry of either has its
    /// type, one that waits repairs no conflict among those that have theirs,
    /// and the dictionary is judged now.
    fn columns_wait(&self, columns: [&[&Expr]; 2], has_null: [bool; 2]) -> [bool; 2] {
        if !self.modes.graph() {
            return [false; 2];
        }
        let conflicts = |side: usize| {
            let settled = || columns[side].iter().filter(|entry| whole(&entry.ty));
            let known: Vec<_> = settled().map(|entry| &entry.ty).collect();
            columns[side].first().is_some_and(|first| whole(&first.ty))
                && sequence_element(&known, has_null[side]).is_some_and(|of| {
                    settled().any(|entry| {
                        !(self.admits(&of, &entry.ty)
                            || is_integer_literal(entry) && accepts_float(&of))
                    })
                })
        };
        if conflicts(0) || conflicts(1) {
            return [false; 2];
        }
        columns.map(|column| {
            column.iter().any(|entry| {
                !whole(&entry.ty) && super::shared_packs::waiting_for_input(self, entry)
            })
        })
    }

    fn check_inferred_key(&mut self, ty: &Type, node: &SourceUse) {
        // TST-3 reports a trace at the entry before its key type matters.
        if matches!(ty, Type::Set(key) | Type::Dict { key, .. } if matches!(**key, Type::Trace { .. }))
        {
            return;
        }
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

    /// Fit a literal component after it has been read.
    pub(super) fn fit_literal_part(
        &mut self,
        value: Expr,
        expected: &Type,
        place: &str,
        fit: ExpressionFit,
    ) -> Expr {
        if trace_result(&value) {
            self.trace_storage(value.at);
            return Expr::unsettled(ExprKind::Unread, Type::Unknown, value.at);
        }
        let pattern_type = fit.input_type(&value, expected);
        self.with_input_fit_report(fit, |typer| {
            typer.fit(value, pattern_type.as_ref().unwrap_or(expected), place)
        })
    }

    /// GEN-2b: label errors from the fit operation itself. Reading the
    /// expression takes place before this boundary.
    pub(super) fn with_input_fit_report<R>(
        &mut self,
        fit: ExpressionFit,
        read: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let from = self.results.diagnostics.len();
        let value = read(self);
        if let ExpressionFit::OperatorInput(at) = fit
            && self.results.diagnostics.len() != from
        {
            let reports = self.results.diagnostics.as_slice()[from..].to_vec();
            self.results.drop_diagnostics(from);
            for report in reports {
                let report = if report.code.as_str() == codes::TYPE_MISMATCH {
                    error(
                        Category::Operator,
                        codes::OPERATOR_NO_CANDIDATE,
                        at,
                        "no candidate fits the written operator input type".to_string(),
                        "GEN-5",
                    )
                    .with_related(report.primary, report.message)
                } else {
                    report
                };
                self.results.diagnostics.emit(report);
            }
        }
        value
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
        unplaced: bool,
    ) -> (ExprKind, Type) {
        let sides = match expected {
            Some(Type::Dict { key, value }) => Some(((**key).clone(), (**value).clone())),
            _ => None,
        };
        let unknown = Type::Unknown;
        let (declared_key, value_type) = match &sides {
            Some((key, value)) => (key, value),
            None => (&unknown, &unknown),
        };
        let plain_key = declared_key.without_key_parts();
        let key_type = &plain_key;
        let mut key_null = false;
        let mut value_null = false;
        let entries: Vec<(Expr, Expr)> = items
            .iter()
            .filter(|item| item.direct() && item.view().pair())
            .filter_map(|pair| {
                let (key, value) = (pair.operand(Operand::Key)?, pair.operand(Operand::Value)?);
                // EXPR-9, TYPE-14: an incomplete inferred column gives
                // no context to a null nested inside an entry. A null
                // entry itself can still take its type from a sibling.
                let mut read = |part: &SourceUse, ty: &Type, has_null: &mut bool| {
                    *has_null |= branch_is_null(part);
                    let placed = !unplaced || whole(ty) || branch_takes_its_type(part);
                    self.read_source_with_fit(part, placed.then_some(ty), fit)
                };
                let key = read(&key, key_type, &mut key_null);
                let value = read(&value, value_type, &mut value_null);
                Some(if sides.is_some() {
                    // GEN-7s: a written key type does not make its entries
                    // an instance check when only the entry's type changes.
                    if self.env.instance().is_empty() {
                        crate::key_types::check_key_value(
                            self.env.program,
                            declared_key,
                            &key,
                            "TYPE-1",
                            self.results.diagnostics,
                        );
                    }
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
                entries.iter().map(|(key, _)| key),
                ty,
            );
        }
        let ty = match (expected, &sides) {
            // TST-5 and EXPR-9: a column the place leaves open takes its
            // type from the entries, as one written with no place does
            // (`keyed_literal`): an eval cell of a generic target's
            // `dict<str, V>` says what `V` is from its values (#838).
            (Some(Type::Dict { .. }), Some((key, value))) => {
                let side = |declared: &Type, column: &[&Expr], has_null: bool, waits: bool| {
                    if whole(declared) {
                        return declared.clone();
                    }
                    if waits {
                        return awaited_element(declared, has_null);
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
                let waits = self.columns_wait([&keys, &values], [key_null, value_null]);
                Type::Dict {
                    key: Box::new(side(key, &keys, key_null, waits[0])),
                    value: Box::new(side(value, &values, value_null, waits[1])),
                }
            }
            (Some(expected), Some(_)) => expected.clone(),
            // A place whose type is known and is no dictionary is given
            // a dictionary of what is not known, which it reports as
            // none of what it expects.
            (Some(expected), None) if !no_context(expected) => Type::Dict {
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
        let unexpected = not_null(expected).is_none_or(|ty| *ty == Type::Scalar(Scalar::Any));
        // EXPR-8: where no type is expected of its entries, or what is
        // expected is not yet known (GEN-2), each entry would be its
        // position's type.
        let entries_untyped = not_null(expected).is_none_or(no_context);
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
                    let element = self.read_source_with_fit(item, Some(ty), fit);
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
        let holes = node.view().sequence_holes();
        if !holes.is_empty() {
            if !matches!(expected, Some(Type::Unknown)) {
                for hole in holes {
                    self.placeholder(
                        &hole.retain(),
                        "`_` is no value: it stands for no publication, in a trace of a test",
                        "EXPR-8",
                    );
                }
            }
            return (ExprKind::Unread, Type::Unknown);
        }
        // A sequence is no `null`: of a `set<i64>?` expected, the set.
        let place = not_null(expected);
        // EXPR-9: "Entries are either all values or all colon-separated
        // pairs", which the parser holds a sequence to. Pairs, and no
        // entries where a dictionary is expected, are read as one.
        let pairs = items.iter().any(|item| item.direct() && item.view().pair());
        if matches!(place, Some(Type::Dict { .. })) && (items.is_empty() || pairs)
            || pairs && matches!(place, Some(Type::Set(_)))
        {
            return self.pairs(&items, place, fit, false);
        }
        let items: Vec<ListEntry> = (items.into_iter())
            .map(|item| ListEntry {
                tail: item.clone(),
                node: item,
                null: false,
                pass: None,
            })
            .collect();
        self.sequence_entries(node, &items, expected, fit)
    }

    /// The entries `items` of the sequence or the loop form `node`, which are
    /// values and no dictionary's pairs, held to one type (EXPR-9, EXPR-17).
    pub(super) fn sequence_entries(
        &mut self,
        node: &SourceUse,
        items: &[ListEntry],
        expected: Option<&Type>,
        fit: ExpressionFit,
    ) -> (ExprKind, Type) {
        // True when nothing is expected of the sequence, which is not
        // the same as what is expected not being known.
        let unexpected = not_null(expected).is_none_or(|ty| *ty == Type::Scalar(Scalar::Any));
        let expected = not_null(expected);
        let pairs = (items.iter()).any(|item| item.node.direct() && item.node.view().pair());
        let has_null = (items.iter()).any(|item| item.null || branch_is_null(&item.tail));
        let element = match expected {
            Some(Type::List { element, .. }) | Some(Type::Set(element)) => Some(&**element),
            _ => None,
        };
        if let (Some(element), Some(expected)) = (element, expected) {
            // TYPE-25.7: the collection keeps its key, entries are values.
            let plain;
            let declared = element;
            let element = if matches!(expected, Type::Set(_)) {
                plain = element.without_key_parts();
                &plain
            } else {
                element
            };
            let elements: Vec<Expr> = items
                .iter()
                .map(|item| {
                    if item.pass.is_some() {
                        return self.pass_entry(item, |typer, entry| {
                            typer.list_entry(entry, Some(element), fit)
                        });
                    }
                    let value = self.read_source_with_fit(&item.node, Some(element), fit);
                    if matches!(expected, Type::Set(_)) && self.env.instance().is_empty() {
                        crate::key_types::check_key_value(
                            self.env.program,
                            declared,
                            &value,
                            "TYPE-1",
                            self.results.diagnostics,
                        );
                    }
                    self.fit_literal_part(value, element, "an element", fit)
                })
                .collect();
            if matches!(expected, Type::Set(_)) {
                let entries: Vec<_> = items.iter().map(|item| item.node.view()).collect();
                self.check_collection_constants(entries.into_iter(), elements.iter(), expected);
            }
            // TYPE-10: "Size participates in identity."
            if let Type::List {
                size: Some(size), ..
            } = expected
            {
                self.with_input_fit_report(fit, |typer| {
                    typer.check_count(node.at(), elements.len(), (size, expected));
                });
            }
            // GEN-7: a list keeps its `null` for the instance too.
            if let Type::List { size, .. } = expected
                && self.modes.graph()
                && !whole(element)
                && has_null
                && elements.iter().any(|entry| {
                    !whole(&entry.ty) && super::shared_packs::waiting_for_input(self, entry)
                })
            {
                let ty = Type::list(awaited_element(element, true), size.clone());
                return (ExprKind::Sequence(elements), ty);
            }
            return (ExprKind::Sequence(elements), expected.clone());
        }
        // From here the place gives the entries no type. Where it
        // expects a type that is known and holds no sequence, an `i64`,
        // the sequence is no value of it. It is then a list of what is
        // not known, which the place reports as no `i64`, and its
        // entries are not judged as well. A dictionary's entries are for
        // the pass that reads dictionaries.
        let misplaced =
            expected.is_some_and(|ty| !no_context(ty) && !matches!(ty, Type::Dict { .. }));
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
        let of_entry = match expected {
            None => None,
            Some(any @ Type::Scalar(Scalar::Any)) => Some(any),
            Some(_) => Some(&Type::Unknown),
        };
        // A block among the entries may assign what another reads
        // (CTRL-10), and an entry that takes its type from its place is
        // read after the others. With a block among them the others
        // are read first only to learn their type, that reading taken
        // back, and every entry is then read where it is written.
        // One in a pass is read apart from the others.
        let ordered = (items.iter()).any(|item| item.pass.is_none() && holds_block(&item.node))
            && self.may_reread();
        // EXPR-9: defer an empty collection when another entry can supply a
        // type. Otherwise read it now so the missing type is reported
        // at the empty collection, including in `[[]]`.
        let needs_context = |item: &ListEntry| item.null || branch_needs_context(&item.tail);
        let has_typed_sibling = items.iter().any(|item| !needs_context(item));
        let mut read: Vec<Option<Expr>> = items
            .iter()
            .map(|item| {
                if item.null
                    || branch_takes_its_type(&item.tail)
                    || has_typed_sibling && needs_context(item)
                {
                    return None;
                }
                if !ordered {
                    return Some(self.read_entry(item, of_entry));
                }
                let mark = self.mark();
                let entry = self.read_entry(item, of_entry);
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
                    _ => self.read_entry(item, Some(&Type::Unknown)),
                })
                .collect();
            self.signal_entries(&elements, "an entry of a list", "EXPR-9");
            return (ExprKind::Sequence(elements), unjudged);
        }
        if read.iter().flatten().any(trace_result) {
            let elements = items
                .iter()
                .enumerate()
                .map(|(position, item)| match read[position].take() {
                    Some(entry) if !ordered => entry,
                    _ => self.read_entry(item, of_entry.or(Some(&Type::Unknown))),
                })
                .collect();
            return (ExprKind::Sequence(elements), Type::Unknown);
        }
        let known: Vec<&Type> = read.iter().flatten().map(|entry| &entry.ty).collect();
        // GEN-7, EXPR-9: an unfinished entry can change the sequence's
        // inferred type, even when another entry supplies a type now.
        // Leave a hole for the instance's join rather than fixing the
        // types of this list and of every place that infers from it. One
        // that waits for nothing, `(1, [])`, changes no type. Pairs wait
        // for the place that reads them as a dictionary.
        let pending = self.modes.graph()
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
                .map(|item| self.read_entry(item, Some(&Type::Unknown)))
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
                    _ => self.read_entry(item, Some(&Type::Unknown)),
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
                    _ => self.read_entry(item, Some(&of)),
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
        // EXPR-9: in composition a connected entry fixes the length,
        // including any ordinary entries wired as constant connections.
        let size = if self.modes.graph()
            && elements
                .iter()
                .any(|entry| self.category(entry) == ValueCategory::Connection)
        {
            super::fit::entry_count(elements.len())
        } else {
            None
        };
        let ty = Type::list(element, size);
        (ExprKind::Sequence(elements), ty)
    }

    /// Reads one entry with `expected` of it, in its own pass where it has one.
    fn read_entry(&mut self, item: &ListEntry, expected: Option<&Type>) -> Expr {
        if item.pass.is_none() {
            return self.expression(&item.node, expected);
        }
        self.pass_entry(item, |typer, entry| {
            typer.entry_apart(entry, expected, ExpressionFit::Value)
        })
    }

    /// `read` of the node of `item`, in the pass that it is of (CTRL-16).
    fn pass_entry(
        &mut self,
        item: &ListEntry,
        read: impl FnOnce(&mut Self, &SourceUse) -> Expr,
    ) -> Expr {
        let Some(((name, at), value, count)) = &item.pass else {
            return read(self, &item.node);
        };
        self.in_range_pass((name.as_str(), *at), *value, *count, |typer| {
            read(typer, &item.node)
        })
    }

    /// EXPR-17: the entry of a loop form, held to be an `element` where the
    /// place gives one.
    pub(super) fn list_entry(
        &mut self,
        entry: &SourceUse,
        element: Option<&Type>,
        fit: ExpressionFit,
    ) -> Expr {
        let value = self.entry_apart(entry, element, fit);
        let Some(element) = element else {
            return value;
        };
        let pattern_type = fit.input_type(&value, element);
        let place = pattern_type.as_ref().unwrap_or(element);
        self.with_input_fit_report(fit, |typer| {
            typer.fit_input(value, place, "this list entry")
        })
    }

    /// Reads the entry of a loop form. It is possible to make no entries: what
    /// happens in one cannot prove a binding assigned, present, or returned
    /// after it.
    fn entry_apart(
        &mut self,
        entry: &SourceUse,
        expected: Option<&Type>,
        fit: ExpressionFit,
    ) -> Expr {
        let before = self.flow.assigned().to_vec();
        let returned = self.flow.returned();
        let present = self.flow.present().len();
        let value = self.read_source_with_fit(entry, expected, fit);
        self.flow.cut_facts(present);
        self.flow.resume(&before, returned, true);
        value
    }

    /// TYPE-10, GEN-7 D1: a body needs its requirements to establish
    /// that the size equals the literal's count. A dependent default
    /// is checked at the omission (UNIT-8).
    #[inline(never)]
    fn check_count(&mut self, at: Location, count: usize, (size, expected): (&Constant, &Type)) {
        let wanted = match self.required_size(size) {
            ConstantValue::Int(size) if i64::try_from(count) == Ok(size) => return,
            ConstantValue::Int(size) => format!("has {size}"),
            value
                if !self.modes.reading_default()
                    && value.names_one_of(&self.env.generic_locations()) =>
            {
                format!("has `{size}`, which the requirements do not establish as {count}")
            }
            _ => return,
        };
        let entries = if count == 1 { "entry" } else { "entries" };
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::TYPE_MISMATCH,
            at,
            format!("this has {count} {entries}, and a `{expected}` {wanted}"),
            "TYPE-10",
        ));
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
}

/// TYPE-14, EXPR-9: the type of a collection's entries, `declared` as far as
/// the place says, where one of them waits for the graph instance. A `null`
/// beside it still makes the type they come to share a `T?`, though nothing
/// of that `T` is known yet ([`nullable`] leaves such a type as it is).
fn awaited_element(declared: &Type, has_null: bool) -> Type {
    match declared {
        Type::Nullable(_) => declared.clone(),
        _ if has_null => Type::Nullable(Box::new(declared.clone())),
        _ => declared.clone(),
    }
}

/// EXPR-34, condition 3: V, "the type of the value that `x` gives there, its
/// `?` aside: `Shape`, of a `Shape?` and of an `atomic<Shape>`". Of a
/// connection that is the value it holds: a `dict<str, Round>`, of a
/// `dict<str, atomic<Round>>` (TYPE-9).
fn tested_type(program: &Program, ty: &Type) -> Type {
    match held_type(program, ty) {
        Type::Nullable(inner) => tested_type(program, &inner),
        ty => ty,
    }
}

/// EXPR-34, condition 3: the test "is admitted where V is S or inherits from
/// it, where S inherits from V, and where both are abstract structs, as one
/// struct may inherit from the two". One not known is admitted.
fn can_hold(program: &Program, held: &Type, of: &Type) -> bool {
    super::fit::is_or_inherits(program, held, of) != Some(false)
        || super::fit::is_or_inherits(program, of, held) != Some(false)
        || super::requirements::abstract_struct(program, held) != Some(false)
            && super::requirements::abstract_struct(program, of) != Some(false)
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

/// The entries of a literal.
#[ext(EntrySource)]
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
    fn entries(&self) -> Vec<SourceUse> {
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
    /// `delta<set<i64>>(added: {1, 2}, removed: {3,})`: a delta made
    /// from its properties.
    ///
    /// TYPE-16: "One that is a type of its own is constructed by its
    /// properties, by name ... A property left out is empty, or null
    /// for a struct's field, a nullable's `value`, and a list's
    /// `size_modified`. A tuple's `updated` left out is null at each
    /// position."
    ///
    /// A delta that is another type the language has, a scalar's, a
    /// `tuple<>`'s or a window's, has no constructor: the owner on
    /// hhenson/hgl_spec#163, "`delta<T>(...)` for such a T rejects with
    /// `delta.argument_name`, the empty form included". Each property
    /// it names is reported, or the constructor where it names none. The
    /// constructor whose properties depend on a generic type is checked
    /// in each instance (GEN-7). `None` where the call constructs no delta:
    /// the caller reads its arguments for what they report themselves.
    pub(super) fn delta_constructor(&mut self, node: Written<'_>) -> Option<(ExprKind, Type)> {
        // TYPE-16, ERR-9: recovery inserts a missing positional input
        // when the entire argument list is absent. Only a written `()`
        // asks the constructor to check an empty set of properties.
        if node.inputs().iter().any(|input| {
            input.role == crate::body::terms::Role::Positional
                && !node.body().origin(input.at).is_written()
        }) {
            return Some((ExprKind::Unread, Type::Unknown));
        }
        let ty = self.written_type_at(node.owner, node.used)?.into_owned();
        let properties = match &ty {
            Type::Delta(of) => {
                self.defer_optional_delta(of, Some((node.owner, node.used)), node.at());
                self.env.program.delta_properties(of)
            }
            _ => None,
        };
        let Some(properties) = properties else {
            if matches!(ty, Type::Delta(_)) && crate::type_facts::names_parameter(&ty) {
                self.leave_to_instances(node, node.at());
                let (kind, _) = self.unread_call(&node.retain());
                return Some((kind, ty));
            }
            if !matches!(ty, Type::Delta(_)) && !open(&ty) {
                self.no_delta_constructor(node, &ty);
            }
            return None;
        };
        if matches!(&ty, Type::Delta(of) if matches!(of.as_ref(), Type::Tuple(positions)
        if positions.iter().all(|position| {
            matches!(position, Type::Expansion { .. }) || self.is_pack_marker(position)
        }))) {
            // TYPE-16d, GEN-10: a pack can leave the tuple with no positions.
            self.leave_to_instances(node, node.at());
        }
        // TYPE-16/18: a delta of a Type-holding operand has been rejected
        // at the operand (`delta.unsupported_shape`). Its property types
        // cannot be used, so no argument is fitted against them: a type
        // mismatch there would cascade from that rejection (ERR-9).
        let forbidden = matches!(&ty, Type::Delta(of)
            if self.env.program.holds_type_value(of) == Ok(true));
        let mut given = vec![false; properties.len()];
        let mut arguments = Vec::new();
        // Each property given, with its value as written and its type,
        // for the constants among its entries.
        let mut written = Vec::new();
        for (name, value) in self.supplied(node) {
            let position = name.as_ref().and_then(|name| {
                properties
                    .iter()
                    .position(|(property, _)| property == name.text.as_ref())
            });
            let Some(position) = position else {
                // A name that is no property of the delta. An argument
                // with no name has none to report.
                if let Some(name) = &name {
                    self.results.diagnostics.emit(
                        error(
                            Category::Name,
                            codes::DELTA_ARGUMENT_NAME,
                            Location::new(self.env.file, name.span),
                            format!("`{ty}` has no property `{}`", name.text.as_ref()),
                            "TYPE-16",
                        )
                        .with_note(format!("it has {}", listed(&properties))),
                    );
                }
                arguments.push(hir::Argument {
                    parameter: None,
                    pack: None,
                    value: self.expression_use(value, Some(&Type::Unknown)),
                });
                continue;
            };
            if std::mem::replace(&mut given[position], true)
                && let Some(name) = &name
            {
                self.results.diagnostics.emit(error(
                    Category::Name,
                    codes::DELTA_DUPLICATE_ARGUMENT,
                    Location::new(self.env.file, name.span),
                    format!("`{}` is given twice", name.text.as_ref()),
                    "TYPE-16",
                ));
            }
            let (property, expected) = &properties[position];
            let read = self.expression_use(value, Some(expected));
            let place = format!("the property `{property}`");
            let before = self.results.diagnostics.len();
            let fitted = self.fit(read, expected, &place);
            if forbidden {
                // The operand is already rejected; what the property's
                // type reports of the argument is not kept.
                self.results.drop_diagnostics(before);
            }
            arguments.push(hir::Argument {
                parameter: Some(position),
                pack: None,
                value: fitted,
            });
            written.push((position, value, expected.clone()));
        }
        self.delta_overlap(node, &ty, &written, &arguments);
        self.delta_lost_fields(node, &ty, &written, &arguments);
        self.delta_lost_positions(node, &ty, &written, &arguments);
        self.delta_bounds(node, &ty, &written);
        Some((ExprKind::Delta { arguments }, ty))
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
}

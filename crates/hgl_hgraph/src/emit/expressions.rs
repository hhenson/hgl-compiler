//! Writes the expressions of value code as C++. Part of the transpiler,
//! the last stage.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `7`, `2.5`, `true`, `"text"`, `5m`, `1Y2M`, `2B` | `7`, `2.5`, `true`, `::hgraph::Str{"text"}`, `::hgraph::TimeDelta{300000000}`, `::hgraph::Tenor::months_days(14, 0)`, `::hgraph::Tenor::business_days(2)` |
//! | `@2026-09-03`, `@09:30`, `@2026-09-03T09:30Z`, `@2026-09-03T09:30` | hgraph's `Date`, `Time`, `DateTime` and `CivilDateTime` of them |
//! | `@2026-09-03T09:30+01:00[Europe/London]` | `ZonedDateTime::from_resolved` of the instant, the zone and the offset written |
//! | `null`, `value == null` | `std::nullopt`, `!(value).has_value()` (ERR-12: where a test has proved a binding is not null, it is read as `*binding`) |
//! | `Side.buy` | `Side::buy` |
//! | `(a, b)`, `[a, b]` | `std::tuple<A, B>{a, b}`, `::hglrt::list<T>{a, b}`, each written in order |
//! | `items[i]`, `pair[0]` | `::hglrt::item(items, i)`, which fails for a position outside the list (EXPR-3); `::hglrt::tuple_position<0>(pair)`, a copy of the position where the tuple is a temporary |
//! | `a && b`, `!a` | `(a && b)`, `(!a)` (EXPR-6) |
//! | `if c { a } else { b }` | `(c ? T(a) : T(b))`, `T` the `if`'s type (CTRL-10) |
//! | `{ statements; value }` | a lambda called where it is written, where the statements do not return |
//! | `ok(v)`, `err(e)`, `is_ok(r)`, `r.value`, `r.error` | `result<T>{v}`, `result<T>{std::unexpect, e}`, `(r).has_value()`, `(*r)`, `(r).error()` (ERR-2, ERR-3) |
//! | `error(message: m, code: c)`, `e.message`, `e.code` | `::hglrt::make_error(m, c)`, `(e).message`, `(e).code` (ERR-4) |
//! | A result or nullable given where its payload is expected | A read at the expression, raising its failure or returning an error from the enclosing value function (ERR-5, ERR-12, ERR-15) |
//! | A constant `name` | `name()` (UNIT-13) |
//! | `@[Europe/London]`, `@09:30[Europe/London]` | hgraph's `ZoneId` and `ZonedTime` of them |
//! | A struct, a field, a set, a dictionary, a delta, `Side(1)`, `maybe == 1` | `composites`' |
//!
//! A form not written yet is reported, and `0` stands in its place: the
//! piece is left out of the files.

use hgl_analyser::hir::{BinaryOperator, ErrorPart, Expr, ExprKind, Raise, Tenor, Value};
use hgl_analyser::{Detail, Scalar, Type};
use hgl_diagnostics::Location;
pub(super) use hgl_lower::code::null_only;
use hgl_lower::code::{
    Calls, Constant, Element, ElementHold, Flow, Taken, Tested, Value as Code, ValueKind, Values,
};
use hgl_lower::wire::property;

use super::Emitter;
use super::calls::changes;
use super::names;
use super::reasons;
use super::statements::Scope;
use super::types::{BYTES, enum_member};
use crate::runtime;

/// The typed form of `value`, a resolved local or question.
pub(super) fn leaf(value: &Code, kind: ExprKind) -> Expr {
    Expr {
        kind,
        ty: value.ty.clone(),
        at: value.at,
        category: hgl_analyser::hir::ValueCategory::Value,
        widened: false,
    }
}

impl Emitter<'_> {
    /// Context for typed code inside and outside written hooks.
    pub(super) fn values<'a>(&'a self, scope: &'a Scope) -> Values<'a> {
        Values {
            program: self.program,
            locals: &scope.body.locals,
            reads: self,
            selected_empty: self
                .temporal
                .as_ref()
                .is_some_and(|context| context.selected_empty),
            calls: Calls {
                instances: self.instances,
                operations: self.operations,
                copies: &scope.copies,
                pending: &self.pending,
                recorder: self
                    .temporal
                    .as_ref()
                    .is_some_and(|context| context.run_recorder),
                graph: self.kind() == Some(super::nodes::Kind::Graph),
                written: scope.read_as.as_ref().map(|(place, _)| place),
            },
        }
    }

    /// A typed parent uses the same value writer as a lowered hook. A
    /// connection still belongs to the graph's dispatch (FN-3).
    pub(super) fn expression(&mut self, scope: &mut Scope, value: &Expr) -> String {
        if !(value.is_connection() && self.kind() == Some(super::nodes::Kind::Graph))
            && let Some(lowered) = self.values(scope).lower(value)
        {
            return self.code_value(scope, &lowered);
        }
        self.typed_value(scope, value)
    }

    /// EXPR-2. Record the effects of this operation after printing its
    /// operands, so a returning operand can still precede them.
    pub(super) fn code_value(&mut self, scope: &mut Scope, value: &Code) -> String {
        use ValueKind as K;
        let at = value.at;
        let boolean = Type::Scalar(Scalar::Bool);
        match &value.kind {
            K::Typed(expr) => self.typed_value(scope, expr),
            K::Element(of) => self.element(scope, of, &value.ty, at),
            K::Format(plan) => self.format_call(scope, plan, at),
            K::Call(call) => {
                let written = self.call(scope, call, at);
                scope.acted = true;
                written
            }
            // GEN-8, TYPE-14. A specialized null must select the optional
            // overload even when its payload is read in an untaken branch.
            K::Literal(Constant::PlacedNull) => {
                scope.acted |= value.fails;
                let Some(ty) = self.written_type(&value.ty, at) else {
                    return self.missing_reason(at, &reasons::VALUE_EXPRESSION);
                };
                format!("{ty}{{::std::nullopt}}")
            }
            K::Literal(Constant::Written(literal)) => {
                scope.acted |= value.fails;
                // GEN-8, TYPE-14: a present generic constant can already
                // have nullable type, even though its literal is a scalar.
                if let Type::Nullable(payload) = &value.ty
                    && !matches!(literal, Value::Null)
                {
                    let Some(ty) = self.written_type(&value.ty, at) else {
                        return self.missing_reason(at, &reasons::VALUE_EXPRESSION);
                    };
                    let payload = self.literal(literal, payload, at);
                    format!("{ty}{{{payload}}}")
                } else {
                    self.literal(literal, &value.ty, at)
                }
            }
            K::Literal(Constant::Named(module, declaration)) => {
                scope.read = true;
                // EXPR-2, UNIT-13. Hoisting past a simple initializer is safe
                // even though argument ordering counts every named read.
                scope.acted |= !Constant::simple_initializer(self.program, *module, *declaration);
                self.piece.reach.uses.insert((*module, *declaration, None));
                let name = names::function(self.program, *module, *declaration, None);
                // GEN-13, TYPE-10: a generic slot may know more list sizes
                // than the named initializer. Keep the single UNIT-13 read.
                let payload = match &value.ty {
                    Type::Nullable(inner) => inner.as_ref(),
                    ty => ty,
                };
                if matches!(payload, Type::List { .. })
                    && let Detail::Constant(declared) =
                        &self.program.modules[*module].details[*declaration]
                    && declared != &value.ty
                {
                    let Some(target) = self.written_type(&value.ty, at) else {
                        return "0".to_string();
                    };
                    return format!("::hglrt::sized_constant<{target}>({name}())");
                }
                format!("{name}()")
            }
            K::Literal(Constant::Member(module, declaration, member)) => {
                let Some(Detail::Enum(read)) =
                    self.program.modules[*module].details.get(*declaration)
                else {
                    return self.missing_reason(at, &reasons::ENUM_MEMBER);
                };
                self.note_enum(*module, *declaration);
                enum_member(
                    self.program,
                    *module,
                    *declaration,
                    &read.members[*member].name,
                )
            }
            K::Read(local) | K::Proved(local) => {
                let narrowed = matches!(value.kind, K::Proved(_));
                let kind = if narrowed {
                    ExprKind::Narrowed(*local)
                } else {
                    ExprKind::Local(*local)
                };
                if let Some(written) = self.structure_read(scope, &leaf(value, kind.clone())) {
                    return written;
                }
                let written = self
                    .reader_value(scope, *local, narrowed, at)
                    .or_else(|| self.family_leaf(scope, value, kind))
                    .unwrap_or_else(|| {
                        scope.read = true;
                        let name = scope.local(*local);
                        if narrowed { format!("(*{name})") } else { name }
                    });
                scope.acted |= !self.certain_local(*local);
                written
            }
            K::Ask(operation, inputs) => {
                let kind = ExprKind::Endpoint {
                    operation: *operation,
                    inputs: inputs.clone(),
                };
                let written = self.family_leaf(scope, value, kind);
                scope.acted = true;
                written.unwrap_or_else(|| self.missing_reason(at, &reasons::VALUE_EXPRESSION))
            }
            // GEN-6d, TYPE-14: construct the promised optional or success
            // before a surrounding expression deduces its operand type.
            K::Convert(of) if matches!(value.ty, Type::Nullable(_) | Type::Result { .. }) => {
                let Some(ty) = self.written_type(&value.ty, at) else {
                    return "0".to_string();
                };
                // TYPE-8, TYPE-14: widen only a present payload to any.
                if hgl_lower::types::is_nullable_any(&value.ty)
                    && let Type::Nullable(payload) = &of.ty
                    && payload.contains_window_delta()
                {
                    if !self.check_boxed_equality(payload, of.at) {
                        return "0".to_string();
                    }
                    if matches!(&of.kind, K::Literal(Constant::Written(Value::Null))) {
                        return format!("{ty}{{}}");
                    }
                    let Some(identity) = payload.identity() else {
                        return self.missing_reason(at, &reasons::UNRESOLVED_TYPE_VALUE);
                    };
                    let operand = self.code_value(scope, of);
                    return format!(
                        "::hglrt::any::box_present<{}>({operand})",
                        names::string(&identity)
                    );
                }
                format!("{ty}{{{}}}", self.code_value(scope, of))
            }
            K::Convert(of) if value.ty == Type::Scalar(Scalar::Any) => {
                if !self.check_boxed_equality(&of.ty, of.at) {
                    return "0".to_string();
                }
                // TYPE-8. Template deduction needs a type for a bare null.
                let mut operand = self.code_value(scope, of);
                if !hgl_lower::types::is_nullable(&of.ty) {
                    return self
                        .window_box(&of.ty, &operand, of.at)
                        .unwrap_or_else(|| format!("::{}::any{{{operand}}}", runtime::NAMESPACE));
                }
                if matches!(&of.kind, K::Literal(Constant::Written(Value::Null))) {
                    let Some(ty) = self.written_type(&of.ty, of.at) else {
                        return self.missing_reason(at, &reasons::VALUE_EXPRESSION);
                    };
                    operand = format!("{ty}{{{operand}}}");
                }
                self.window_box(&of.ty, &operand, of.at).unwrap_or_else(|| {
                    format!("::{}::any::box_nullable({operand})", runtime::NAMESPACE)
                })
            }
            K::Convert(of) => format!(
                "static_cast<::hgraph::Float>({})",
                self.code_value(scope, of)
            ),
            K::OrNull(of) => {
                let operand = self.code_value(scope, of);
                scope.acted = true;
                format!("::{}::result_or_null({operand})", runtime::NAMESPACE)
            }
            K::Take(how, of) => {
                let operand = self.code_value(scope, of);
                scope.acted |= matches!(how, Taken::Result | Taken::Nullable | Taken::PresentChild);
                let raise = |returns| {
                    if returns {
                        Raise::Return
                    } else {
                        Raise::Execution
                    }
                };
                match how {
                    Taken::Result => {
                        self.result_value(raise(scope.propagation().result), &operand, at)
                    }
                    Taken::Nullable => self.nullable_payload(
                        raise(scope.propagation().nullable),
                        &operand,
                        &value.ty,
                        at,
                    ),
                    Taken::PresentChild => {
                        self.nullable_payload(Raise::Execution, &operand, &value.ty, at)
                    }
                    Taken::Success => format!("(*{operand})"),
                    Taken::Error => format!("({operand}).error()"),
                }
            }
            K::TestNull(of, equal, test) => self.test_null(scope, of, *equal, *test),
            K::Not(of) => {
                if !self.accepts(&boolean, of) {
                    return "0".to_string();
                }
                format!("(!{})", self.code_value(scope, of))
            }
            K::And(left, right) | K::Or(left, right) => {
                if !self.accepts(&boolean, left) || !self.accepts(&boolean, right) {
                    return "0".to_string();
                }
                let symbol = if matches!(value.kind, K::And(..)) {
                    "&&"
                } else {
                    "||"
                };
                let left = self.code_value(scope, left);
                scope.conditional += 1;
                let right = self.code_value(scope, right);
                scope.conditional -= 1;
                format!("({left} {symbol} {right})")
            }
            K::Do(block, tail, _) if block.statements.is_empty() => match tail {
                Some(tail) if self.accepts(&value.ty, tail) => self.code_value(scope, tail),
                Some(_) => "0".to_string(),
                None => self.missing_reason(at, &reasons::EMPTY_VALUE_BLOCK),
            },
            K::If(arms, Flow::Plain) => {
                if !self.accepts(&boolean, &arms.cond) {
                    return "0".to_string();
                }
                let Some(ty) = self.storage_type(&value.ty, at, |plan| {
                    plan.recording_origins(value, &scope.body.locals)
                }) else {
                    return "0".to_string();
                };
                let condition = self.code_value(scope, &arms.cond);
                if !self.accepts(&value.ty, &arms.then)
                    || arms
                        .otherwise
                        .as_ref()
                        .is_some_and(|arm| !self.accepts(&value.ty, arm))
                {
                    return "0".to_string();
                }
                scope.conditional += 1;
                let then = self.code_value(scope, &arms.then);
                let otherwise = arms
                    .otherwise
                    .as_ref()
                    .map(|arm| self.code_value(scope, arm))
                    .unwrap_or_default();
                scope.conditional -= 1;
                format!("({condition} ? {ty}({then}) : {ty}({otherwise}))")
            }
            K::If(_, flow) | K::Do(_, _, flow) => self.evaluated(scope, value, *flow, &value.ty),
        }
    }

    /// Adapt a single resolved local or question to the existing
    /// temporal families. No typed children are needed for either.
    fn family_leaf(&mut self, scope: &mut Scope, value: &Code, kind: ExprKind) -> Option<String> {
        self.form_expression(scope, &leaf(value, kind))
    }

    /// ERR-12. The optional tested may live in a port or in configuration.
    fn test_null(&mut self, scope: &mut Scope, of: &Code, equal: bool, test: Tested) -> String {
        let endpoint = match (test, of.expression()) {
            (Tested::Binding(local), _) => Some(leaf(of, ExprKind::Local(local))),
            (Tested::Optional, Some(expr)) => Some(expr.clone()),
            _ => None,
        };
        if let Some(endpoint) = endpoint
            && let Some(null) = self.null_mark(scope, &endpoint)
        {
            return if equal { null } else { format!("(!{null})") };
        }
        let name = match test {
            Tested::Null | Tested::Present => {
                let result = (test == Tested::Null) == equal;
                if let ValueKind::Literal(Constant::Written(Value::Null) | Constant::PlacedNull) =
                    of.kind
                {
                    return result.to_string();
                }
                let tested = match &of.kind {
                    ValueKind::If(_, flow) | ValueKind::Do(_, _, flow)
                        if test == Tested::Null && of.ty == Type::Unknown =>
                    {
                        // A comparison needs only presence, so any optional
                        // payload type fits a compound value that only gives null.
                        let optional = Type::Nullable(Box::new(Type::Scalar(Scalar::Bool)));
                        self.evaluated(scope, of, *flow, &optional)
                    }
                    _ => self.code_value(scope, of),
                };
                return format!("(static_cast<void>({tested}), {result})");
            }
            Tested::Optional => format!("({})", self.code_value(scope, of)),
            Tested::Binding(local) => {
                scope.read = true;
                let name = scope.local(local);
                match self.role(local) {
                    super::nodes::Role::Input => {
                        scope.acted = true;
                        self.reader_value(scope, local, false, of.at)
                            .unwrap_or_else(|| {
                                format!("::{}::checked_whole({name})", runtime::NAMESPACE)
                            })
                    }
                    // TIME-1, TIME-7: test the current optional, including
                    // a null staged by an earlier write to the result.
                    super::nodes::Role::Out => {
                        scope.acted = true;
                        self.temporal_read(&scope.body.locals[local].ty, super::nodes::OUT, of.at)
                    }
                    super::nodes::Role::Config => super::configuration::read(
                        self.program,
                        &scope.body.locals[local].ty,
                        &name,
                    ),
                    _ => name,
                }
            }
        };
        if equal {
            format!("(!{name}.has_value())")
        } else {
            format!("{name}.has_value()")
        }
    }

    /// TYPE-8, TYPE-14. Keep the target's conversion refusals at the operand.
    pub(super) fn accepts(&mut self, ty: &Type, value: &Code) -> bool {
        self.check_any_type(ty, &value.ty, value.null_only, value.at)
    }

    fn typed_value(&mut self, scope: &mut Scope, value: &Expr) -> String {
        if let Some((place, written)) = &scope.read_as
            && place == value
        {
            // EXPR-18: use the target bound after evaluating the right
            // operand. Indexing and nullable receiver checks can fail
            // (EXPR-7, GEN-20g).
            scope.read = true;
            if reads_an_element(place) || place.has_nullable_receiver() || !self.certain(value) {
                scope.acted = true;
            }
            return written.clone();
        }
        // TYPE-14, GEN-8. Only evaluating the payload can have effects.
        if let ExprKind::NullableValue(inner) = &value.kind {
            let Some(ty) = self.written_type(&value.ty, value.at) else {
                return "0".to_string();
            };
            // TYPE-8, OPS-2: a `T?` lifted to an `any?` boxes its payload.
            if !self.check_any_conversion(&value.ty, inner) {
                return "0".to_string();
            }
            let inner = self.expression(scope, inner);
            return format!("{ty}({inner})");
        }
        let written = self.expression_text(scope, value);
        if !self.certain(value) {
            scope.acted = true;
        }
        written
    }

    /// TIME-1. Even an unconverted input is a hoist barrier in C++.
    fn certain_local(&self, local: usize) -> bool {
        self.input_reader(local).is_none()
            && matches!(
                self.role(local),
                super::nodes::Role::Plain | super::nodes::Role::Config
            )
    }

    /// True for a form that cannot fail and does nothing but read ordinary
    /// bindings, once its parts are evaluated: each part answers for itself,
    /// as it is an expression of its own, and so do the arms of a block or an
    /// `if`. A form not named here is taken as one that may fail.
    fn certain(&self, value: &Expr) -> bool {
        if let Some(local) = value.local_read() {
            return self.certain_local(local);
        }
        match &value.kind {
            // EXPR-7: a tuple's position is a constant; a list's index and a
            // dictionary's key are checked.
            ExprKind::Index { base, .. } => matches!(base.ty, Type::Tuple(_)),
            // EXPR-9: a set or a dictionary checks its keys (TYPE-1).
            ExprKind::Sequence(_) => matches!(value.ty, Type::List { .. }),
            ExprKind::Tuple(_)
            | ExprKind::Field { .. }
            | ExprKind::Tagged { .. }
            | ExprKind::TagTest { .. } => true,
            // EXPR-34: a test, a cast and a proof only look at a value.
            _ => hgl_lower::code::struct_operand(value).is_some(),
        }
    }

    /// The text of [`Self::expression`].
    fn expression_text(&mut self, scope: &mut Scope, value: &Expr) -> String {
        if let Some(inner) = hgl_lower::code::struct_operand(value) {
            return self.struct_question(scope, value, inner);
        }
        // TIME-9a.3: "`value.name` is read where it stands". What has no whole
        // value is asked for its keys or its size alone.
        if !scope.shown.is_empty()
            && !self.keeps_given(&value.ty)
            && let Some(view) = self.shown_view(scope, value)
        {
            scope.read = true;
            scope.acted = true;
            let at = self.source_location(value.at);
            return format!("::{}::checked_whole({view}, {at})", runtime::NAMESPACE);
        }
        if let Some(written) = self.structure_read(scope, value) {
            return written;
        }
        // END-11: a part of `out`, whatever forms the way to it has.
        if let ExprKind::ChildEndpoint {
            operation: hgl_analyser::hir::EndpointOperation::Invalidate,
            child,
        } = &value.kind
        {
            return self.invalidated_part(scope, child);
        }
        // EXPR-7: an element of a `str` or a `bytes` is no child of one, so no
        // form of an endpoint reads it.
        let element = matches!(value.kind, ExprKind::Index { .. }) && property(value).is_some();
        if !element && let Some(written) = self.form_expression(scope, value) {
            // TIME-1, TIME-9: a read or a query of an endpoint, but for a
            // binding, whose role says what it is (`certain`).
            if value.local_read().is_none() {
                scope.acted = true;
            }
            return written;
        }
        match &value.kind {
            ExprKind::Call { .. } => self.missing_reason(value.at, &reasons::VALUE_CALL),
            ExprKind::Tuple(entries) => {
                let Some(ty) = self.written_type(&value.ty, value.at) else {
                    return "0".to_string();
                };
                if let Type::Tuple(positions) = &value.ty
                    && !positions
                        .iter()
                        .zip(entries)
                        .all(|(position, entry)| self.check_any_conversion(position, entry))
                {
                    return "0".to_string();
                }
                self.constructed(scope, &ty, entries)
            }
            // TYPE-8, TYPE-14, OPS-2: an `any` compared with another
            // `any` or boxed value (TYPE-8), or a `T?` compared with a
            // `T` (TYPE-14), which the analyser leaves to its symbol.
            ExprKind::Binary {
                operator: operator @ (BinaryOperator::Equal | BinaryOperator::NotEqual),
                left,
                right,
                test_candidates,
            } => {
                let equal = *operator == BinaryOperator::Equal;
                if let Some(written) = self.any_equality(scope, equal, left, right) {
                    written
                } else {
                    match self.nullable_equality(scope, (equal, *test_candidates), left, right) {
                        Some(written) => written,
                        None => self.missing_reason(value.at, &reasons::VALUE_EXPRESSION),
                    }
                }
            }
            ExprKind::ListComprehension {
                names,
                sequence,
                entry,
                ..
            } => self.list_comprehension(scope, value, (names, sequence, entry)),
            // EXPR-9: a sequence is what its type says it makes: a list
            // here.
            ExprKind::Sequence(entries) if matches!(value.ty, Type::List { .. }) => {
                let Some(ty) = self.written_type(&value.ty, value.at) else {
                    return "0".to_string();
                };
                if let Type::List { element, .. } = &value.ty
                    && !entries
                        .iter()
                        .all(|entry| self.check_any_conversion(element, entry))
                {
                    return "0".to_string();
                }
                self.constructed(scope, &ty, entries)
            }
            // EXPR-7: an element of a list, a `str` or a `bytes`, checked
            // when it runs; a position of a tuple, which is a constant (FN-3).
            ExprKind::Index { base, index } => match &base.ty {
                Type::Tuple(_) => {
                    let ExprKind::Literal(Value::Int(position)) = index.kind else {
                        return self.missing_reason(index.at, &reasons::TUPLE_POSITION);
                    };
                    let base = self.expression(scope, base);
                    // A copy where the tuple is a temporary, a refined
                    // nullable's payload among them (TYPE-14).
                    format!(
                        "::{}::tuple_position<{position}>({base})",
                        runtime::NAMESPACE
                    )
                }
                Type::List { .. } | Type::Scalar(Scalar::Str | Scalar::Bytes) => {
                    let of = self.values(scope).indexed(base, index);
                    self.element(scope, &of, &value.ty, value.at)
                }
                // ERR-6: a dictionary's value for a key (`composites`).
                Type::Dict { .. } => self.dict_read(scope, value, base, index),
                _ => self.missing_reason(value.at, &reasons::ELEMENT_READ),
            },
            // ERR-2: a result that owns its payload, of the result type
            // its place expects.
            ExprKind::Tagged { success, payload } => {
                let Some(ty) = self.written_type(&value.ty, value.at) else {
                    return "0".to_string();
                };
                match (&value.ty, *success) {
                    (Type::Result { value: ok_ty, .. }, true)
                        if !self.check_any_conversion(ok_ty, payload) =>
                    {
                        return "0".to_string();
                    }
                    (Type::Result { error: err_ty, .. }, false)
                        if !self.check_any_conversion(err_ty, payload) =>
                    {
                        return "0".to_string();
                    }
                    _ => {}
                }
                let payload = self.expression(scope, payload);
                if *success {
                    format!("{ty}{{{payload}}}")
                } else {
                    format!("{ty}{{::std::unexpect, {payload}}}")
                }
            }
            // ERR-3: `is_ok(value)` and `is_err(value)`.
            ExprKind::TagTest { success, value } => {
                let tested = self.expression(scope, value);
                if *success {
                    format!("({tested}).has_value()")
                } else {
                    format!("(!({tested}).has_value())")
                }
            }
            // ERR-4: `error(message: text, code: code)`, with no context.
            // EXPR-2: the two in the order written, named arguments in
            // any order; where both may fail, or one runs statements,
            // each is held in turn first.
            ExprKind::Error { message, code } => {
                if !self.check_any_conversion(&Type::Scalar(Scalar::Str), message)
                    || code.as_deref().is_some_and(|code| {
                        !self.check_any_conversion(
                            &Type::Nullable(Box::new(Type::Scalar(Scalar::Str))),
                            code,
                        )
                    })
                {
                    return "0".to_string();
                }
                let ordered = changes(message)
                    || code.as_deref().is_some_and(changes)
                    || (self.may_fail_here(message)
                        && code.as_deref().is_some_and(|code| self.may_fail_here(code)));
                let code_first = code
                    .as_deref()
                    .is_some_and(|code| code.at.span.start < message.at.span.start);
                let (message, code) = if code_first {
                    let code = code.as_deref().map(|code| self.expression(scope, code));
                    (self.expression(scope, message), code)
                } else {
                    let message = self.expression(scope, message);
                    (
                        message,
                        code.as_deref().map(|code| self.expression(scope, code)),
                    )
                };
                let code = code.unwrap_or_else(|| "::std::nullopt".to_string());
                let made = format!("::{}::make_error", runtime::NAMESPACE);
                if ordered {
                    let held = names::temporary("message", self.temporary());
                    let coded = names::temporary("code", self.temporary());
                    let message = format!("const auto {held} = {message};");
                    let code = format!("const auto {coded} = {code};");
                    let (first, second) = if code_first {
                        (code, message)
                    } else {
                        (message, code)
                    };
                    format!("[&] {{ {first} {second} return {made}({held}, {coded}); }}()")
                } else {
                    format!("{made}({message}, {code})")
                }
            }
            ExprKind::ErrorPart { base, part } => {
                let base = self.expression(scope, base);
                match part {
                    ErrorPart::Message => format!("({base}).message"),
                    ErrorPart::Code => format!("({base}).code"),
                    _ => self.missing_reason(value.at, &reasons::ERROR_PART),
                }
            }
            // An eval is the Tests family's (`forms`), which answers
            // every expression before this value-code writer; the
            // analyser rejects one outside a test or an application
            // (`run.position`, RUN-3).
            // TST-4: the harness's own comparison of two traces; what
            // either side lacks is reported first.
            ExprKind::TraceCompare { left, right, .. } => {
                self.expression(scope, left);
                self.expression(scope, right);
                self.missing_reason(value.at, &reasons::TRACE_COMPARISON)
            }
            ExprKind::Trace(_) => self.missing_reason(value.at, &reasons::TRACE_VALUE),
            // A struct, a set, a dictionary and a delta (`composites`).
            ExprKind::Construct { arguments, .. } => self.construct(scope, value, arguments),
            ExprKind::Field { base, member } => self.field(scope, value, base, *member),
            ExprKind::Delta { arguments } => self.delta(scope, value, arguments),
            ExprKind::Sequence(entries) => self.set_literal(scope, value, entries),
            ExprKind::Pairs(entries) => self.dict_literal(scope, value, entries),
            ExprKind::ParentList(inner) => self.parent_list(scope, value, inner),
            // TYPE-7: `Side(1)`, `Side("buy")`.
            ExprKind::EnumFrom {
                module,
                declaration,
                value: from,
            } => self.enum_from(scope, value, (*module, *declaration), from),
            _ => self.missing_reason(value.at, &reasons::VALUE_EXPRESSION),
        }
    }

    /// The entries of a tuple or a list, each as its place expects, in
    /// the order written: C++ evaluates the entries of a braced list in
    /// order (EXPR-13).
    /// `ty{entries...}`, a tuple or a list, its entries evaluated in
    /// the order written (EXPR-2). Where an entry after the first runs
    /// statements, which may change what an earlier one reads, each is
    /// first held as a value of its own, of its own type: `std::tuple`'s
    /// constructor would copy an earlier entry only after the later ones
    /// had run.
    pub(super) fn constructed(&mut self, scope: &mut Scope, ty: &str, entries: &[Expr]) -> String {
        if !entries.iter().skip(1).any(changes) {
            let written: Vec<String> = entries
                .iter()
                .map(|entry| self.expression(scope, entry))
                .collect();
            return format!("{ty}{{{}}}", written.join(", "));
        }
        let mut steps = String::new();
        let mut held = Vec::new();
        for entry in entries {
            let Some(entry_ty) = self.written_type(&entry.ty, entry.at) else {
                return "0".to_string();
            };
            let written = self.expression(scope, entry);
            let name = names::temporary("entry", self.temporary());
            steps.push_str(&format!("const {entry_ty} {name} = {written}; "));
            held.push(name);
        }
        format!(
            "[&]() -> {ty} {{ {steps}return {ty}{{{}}}; }}()",
            held.join(", ")
        )
    }

    /// A block or an `if` that gives a value and has statements of its
    /// own, as a lambda called where it is written, which runs them and
    /// gives the value. One whose statements may return from the
    /// function stands before the statement instead ([`Self::hoisted`]).
    fn evaluated(
        &mut self,
        scope: &mut Scope,
        value: &Code,
        flow: Flow,
        expected: &Type,
    ) -> String {
        if let Flow::Returning(outside) = flow {
            return self.hoisted(scope, value, outside, expected);
        }
        // CTRL-10: "With no `else` its value is a `T?`, null where the
        // condition does not hold", at any depth: a path that gives no value
        // reaches the end of the lambda.
        let complete = value.complete();
        if !complete && !matches!(expected, Type::Nullable(_)) {
            return self.missing_reason(value.at, &reasons::VALUE_BLOCK_STATEMENTS);
        };
        let Some(ty) = self.storage_type(expected, value.at, |plan| {
            plan.recording_origins(value, &scope.body.locals)
        }) else {
            return "0".to_string();
        };
        let mut text = format!("[&]() -> {ty} {{\n");
        let before = std::mem::take(&mut scope.before);
        let outer_result = scope.result.replace(expected.clone());
        scope.conditional += 1;
        // CTRL-10: lowering gives the statements of one that wires.
        match self.wired_inside(value.at) {
            Some(body) => self.body(scope, &body, 1, &mut text),
            None => self.settled(scope, value, None, 1, &mut text),
        }
        scope.conditional -= 1;
        scope.result = outer_result;
        scope.before = before;
        if !complete {
            text.push_str("    return ::std::nullopt;\n");
        }
        text.push_str("}()");
        scope.acted = true;
        text
    }

    /// A block or an `if` that gives a value and may return from the
    /// function (CTRL-10: a branch that returns "gives the `if` no value"):
    /// its statements stand before the statement that uses it, in the
    /// function's own body, and what a branch gives is held for it. It is
    /// evaluated there, so one that runs only sometimes, or after something
    /// that may fail, act or read what it changes (EXPR-2), is not written
    /// yet, nor is a graph's, whose `return` is a connection.
    fn hoisted(
        &mut self,
        scope: &mut Scope,
        value: &Code,
        outside: bool,
        expected: &Type,
    ) -> String {
        if self.kind() == Some(super::nodes::Kind::Graph)
            || scope.conditional > 0
            || scope.acted
            || (scope.read && outside)
        {
            return self.missing_reason(value.at, &reasons::VALUE_BLOCK_RETURN);
        }
        let Some(ty) = self.storage_type(expected, value.at, |plan| {
            plan.recording_origins(value, &scope.body.locals)
        }) else {
            return "0".to_string();
        };
        let held = names::temporary("chosen", self.temporary());
        let mut text = format!("::std::optional<{ty}> {held};\n");
        // The place an assignment writes is not what these statements write.
        let assigning = scope.assigning.take();
        self.settled(scope, value, Some((expected, &ty, &held)), 0, &mut text);
        scope.assigning = assigning;
        scope.before.push(text);
        format!("{ty}(*::std::move({held}))")
    }

    /// A result's success, eventually yielding the recorded raise
    /// (ERR-5, ERR-15). A return uses a typed carrier caught by the
    /// generated value function, so a read can stand in any expression.
    pub(super) fn result_value(&mut self, raise: Raise, value: &str, at: Location) -> String {
        let library = runtime::NAMESPACE;
        match raise {
            Raise::Return => format!("::{library}::propagate({value})"),
            _ => {
                let place = self.source_location(at);
                format!("::{library}::require_result({value}, {place})")
            }
        }
    }

    /// Read a projected argument using the consuming node's physical
    /// input. The read is evaluated only where the handler uses it.
    pub(super) fn reader_value(
        &mut self,
        scope: &Scope,
        local: usize,
        narrowed: bool,
        at: Location,
    ) -> Option<String> {
        let form = self.input_reader(local)?.clone();
        let underlying = &form.reads[0];
        let name = scope.local(local);
        let value = self.temporal_read(&underlying.input, &name, at);
        let value = self.apply_reader_chain(&form.reads, &value);
        // ERR-12: a read a test proved is not null is the reader's payload.
        Some(match &form.reads.last()?.ty {
            Type::Nullable(_) if narrowed => format!("(*({value}))"),
            _ => value,
        })
    }

    /// The contextual read written when the handler uses this parameter.
    pub(super) fn input_reader(&self, local: usize) -> Option<&hgl_lower::wire::Reading> {
        self.temporal
            .as_ref()?
            .input_reads
            .iter()
            .find(|read| read.parameter == local)
    }

    /// The payload of an optional, using the raise recorded by the
    /// analyser (ERR-5, ERR-12). Specify T so a literal null converts to
    /// the same optional type as a nullable binding.
    pub(super) fn nullable_payload(
        &mut self,
        raise: Raise,
        value: &str,
        ty: &Type,
        at: Location,
    ) -> String {
        // ERR-12, TST-16: the optional supplies the recording's exact
        // type. A recording has no ordinary HGL type to name here.
        if matches!(ty, Type::Trace { .. }) {
            let place = self.source_location(at);
            return format!(
                "::{}::require_non_null({value}, {place})",
                runtime::NAMESPACE
            );
        }
        let Some(ty) = self.written_type(ty, at) else {
            return "0".to_string();
        };
        let library = runtime::NAMESPACE;
        match raise {
            Raise::Return => format!("::{library}::propagate_non_null<{ty}>({value})"),
            _ => {
                let place = self.source_location(at);
                format!("::{library}::require_non_null<{ty}>({value}, {place})")
            }
        }
    }

    /// ERR-17.3: an index can be on a different line from its base.
    pub(super) fn index_location(&mut self, index: &Expr) -> String {
        self.location_argument(index.at)
    }

    /// An optional location for runtime operations with a default site.
    pub(super) fn location_argument(&mut self, at: Location) -> String {
        if self.position.is_some() {
            format!(", {}", self.source_location(at))
        } else {
            String::new()
        }
    }

    /// ERR-17.3-5. Enter the operation only when it is evaluated. Core
    /// inherits the external call, including across nested core calls.
    pub(super) fn located_call(&mut self, at: Location, call: String) -> String {
        // ERR-17.3, FN-17: core may emit a helper for a user callback.
        // Only operations written in core inherit the caller's location.
        if self.position.is_none()
            || self.program.core().is_some_and(|core| {
                self.program.modules[core]
                    .files
                    .iter()
                    .any(|file| file.file == at.file)
            })
        {
            return call;
        }
        let Some(line) = self.line_directive(at) else {
            return call;
        };
        format!(
            "[&]() -> decltype(auto) {{\n{line}const ::hglrt::CallSite call_site_{{::std::source_location::current()}}; return {call};\n{}\n}}()",
            super::RESTORE
        )
    }

    /// GEN-20g, ERR-12: check the receiver at lookup and keep its payload writable.
    pub(super) fn nullable_place(&mut self, raise: Raise, place: &str, at: Location) -> String {
        let library = runtime::NAMESPACE;
        match raise {
            Raise::Return => format!("::{library}::propagate_non_null_place({place})"),
            _ => {
                let at = self.source_location(at);
                format!("::{library}::non_null_place({place}, {at})")
            }
        }
    }

    /// A source location at the read itself, even inside a multiline
    /// statement or a test whose generated body has no `#line`.
    pub(super) fn source_location(&mut self, at: Location) -> String {
        let current = "::std::source_location::current()";
        self.line_directive(at).map_or_else(
            || current.to_string(),
            |line| format!("[] {{\n{line}return {current};\n{}\n}}()", super::RESTORE),
        )
    }

    /// A literal of type `ty` as C++.
    fn literal(&mut self, literal: &Value, ty: &Type, at: Location) -> String {
        match literal {
            Value::Type(ty) => match ty.identity() {
                Some(identity) => format!(
                    "::hglrt::type_value{{{}, {}}}",
                    names::string(&identity),
                    names::string(&ty.reflected_spelling(self.program)),
                ),
                None => self.missing_reason(at, &reasons::UNRESOLVED_TYPE_VALUE),
            },
            Value::Int(number) => integer_literal(*number),
            // `{:?}` writes the shortest text that reads back as the
            // same `f64`, always with a `.` or an exponent, as C++ reads
            // a double.
            Value::Float(number) if number.is_finite() => {
                let text = format!("{number:?}");
                if text.starts_with('-') {
                    format!("({text})")
                } else {
                    text
                }
            }
            Value::Bool(true) => "true".to_string(),
            Value::Bool(false) => "false".to_string(),
            Value::Str(text) => {
                let literal = names::string(text);
                // A text that holds a NUL is given its length, which the
                // literal alone would end at the NUL.
                let made = if text.contains('\0') {
                    format!("::hgraph::Str({literal}, {})", text.len())
                } else {
                    format!("::hgraph::Str{{{literal}}}")
                };
                if *ty == Type::Scalar(Scalar::Bytes) {
                    format!("{BYTES}{{{made}}}")
                } else {
                    made
                }
            }
            Value::Null => "::std::nullopt".to_string(),
            // TYPE-17: a tenor of months and days, and one of business
            // days, which are two forms: zero of one is not zero of the
            // other.
            Value::Tenor(Tenor::Moves { months, days }) => format!(
                "::hgraph::Tenor::months_days({}, {})",
                integer_literal(*months),
                integer_literal(*days)
            ),
            Value::Tenor(Tenor::BusinessDays(count)) => format!(
                "::hgraph::Tenor::business_days({})",
                integer_literal(*count)
            ),
            Value::Duration(micros) => format!("::hgraph::TimeDelta{{{micros}}}"),
            Value::Temporal(temporal) if temporal.leaves_out_offset() => {
                match self.local_zoned_literal(temporal, at) {
                    Some(written) => written,
                    None => {
                        self.missing_reason(at, reasons::with(&reasons::TEMPORAL_LITERAL, &[&ty]))
                    }
                }
            }
            Value::Temporal(temporal) => match temporal_literal(temporal, ty) {
                Some(written) => written,
                None => self.missing_reason(at, reasons::with(&reasons::TEMPORAL_LITERAL, &[&ty])),
            },
            _ => self.missing_reason(at, &reasons::VALUE_LITERAL),
        }
    }
}

impl Emitter<'_> {
    /// A `zoned_datetime` literal with no offset, written at `at` (LEX-12):
    /// the library finds the offset where it is evaluated. It is given the
    /// literal's place, which tells one literal's warning from another's,
    /// and whether the function around it acknowledges
    /// `date_time.offset_chosen` (ERR-10).
    fn local_zoned_literal(
        &mut self,
        temporal: &hgl_analyser::hir::Temporal,
        at: Location,
    ) -> Option<String> {
        let local = temporal_literal(temporal, &Type::Scalar(Scalar::CivilDatetime))?;
        let zone = names::string(temporal.zone.as_deref()?);
        let source = self.program.source(at.file)?;
        let written = source.line_col(at.span.start);
        let line = source.line_number(at.span.start);
        // The driver's own name of the place, as in a failure's.
        let (file, line) = self
            .position
            .and_then(|position| position(at, line))
            .unwrap_or_else(|| (source.name().to_string(), line));
        let acknowledged = self
            .program
            .acknowledges_warning_at(at, "date_time.offset_chosen");
        Some(format!(
            "::{library}::zoned_datetime_from_local({local}, {zone}, {{{}, {line}, {}}}, ::{library}::OffsetChoice::{})",
            names::string(&file),
            written.column,
            if acknowledged {
                "acknowledged"
            } else {
                "warned"
            },
            library = runtime::NAMESPACE,
        ))
    }

    /// TYPE-8, TYPE-11, TYPE-16b: the C++ sample list cannot distinguish
    /// window bounds. Use the same normalized identity as a Type value.
    fn window_box(&mut self, ty: &Type, operand: &str, at: Location) -> Option<String> {
        if !ty.contains_window_delta() {
            return None;
        }
        let Some(identity) = ty.identity() else {
            return Some(self.missing_reason(at, &reasons::UNRESOLVED_TYPE_VALUE));
        };
        Some(format!(
            "::hglrt::any::box_typed<{}>({operand})",
            names::string(&identity)
        ))
    }

    /// Guard against ill-typed input when emission continues after an
    /// analyser error (TYPE-8, TYPE-14).
    pub(super) fn check_any_conversion(&mut self, expected: &Type, value: &Expr) -> bool {
        self.check_any_type(expected, &value.ty, null_only(value), value.at)
    }

    /// A box has no implicit conversion to a concrete type (EXPR-5).
    /// The analyser records reads and whole nullable boxes explicitly.
    pub(super) fn check_any_type(
        &mut self,
        expected: &Type,
        value_ty: &Type,
        is_null: bool,
        at: Location,
    ) -> bool {
        let any = Type::Scalar(Scalar::Any);
        let delta = |ty: &Type| matches!(ty, Type::Delta(inner) if hgl_lower::types::is_nullable_any(inner));
        let boxed = |ty: &Type| *ty == any || delta(ty);
        let optional = matches!(expected, Type::Nullable(inner) if boxed(inner));
        if boxed(expected) && (is_null || hgl_lower::types::is_nullable(value_ty))
            || (*value_ty == any || hgl_lower::types::is_nullable_any(value_ty))
                && *expected != Type::Unknown
                && !boxed(expected)
                && !optional
        {
            let shown: &dyn std::fmt::Display = if is_null { &"null" } else { value_ty };
            self.refuse(
                at,
                reasons::with(&reasons::ANY_CONVERSION, &[shown, expected]),
            );
            return false;
        }
        // TYPE-8, TYPE-14: widening to any? boxes only a present payload.
        // A whole nullable going into any has its own Convert expression.
        let payload = match value_ty {
            Type::Nullable(inner) if optional => inner.as_ref(),
            _ => value_ty,
        };
        !(boxed(expected) || optional) || is_null || self.check_boxed_equality(payload, at)
    }

    /// `left == right` or `left != right` where at least one operand is
    /// `any` and neither is `null` or nullable (TYPE-8, OPS-2). Evaluation
    /// order follows EXPR-2: when either side runs statements or both may
    /// fail, both operands are held in source order first.
    fn any_equality(
        &mut self,
        scope: &mut Scope,
        equal: bool,
        left: &Expr,
        right: &Expr,
    ) -> Option<String> {
        let is_any = |ty: &Type| *ty == Type::Scalar(Scalar::Any);
        if (!is_any(&left.ty) && !is_any(&right.ty))
            || matches!(left.ty, Type::Nullable(_))
            || matches!(right.ty, Type::Nullable(_))
        {
            return None;
        }
        // Check both operand types before emitting a box constructor so an
        // unsupported operand refuses cleanly without a duplicate diagnostic.
        if self.written_type(&left.ty, left.at).is_none()
            || self.written_type(&right.ty, right.at).is_none()
            || !self.check_boxed_equality(&left.ty, left.at)
            || !self.check_boxed_equality(&right.ty, right.at)
            || (Self::compares_argument_boxes(left, right)
                && !self.check_argument_boxes(left, right))
        {
            return Some("0".to_string());
        }
        let symbol = if equal { "==" } else { "!=" };
        let ordered = changes(left)
            || changes(right)
            || (self.may_fail_here(left) && self.may_fail_here(right));
        let left_text = self.expression(scope, left);
        let right_text = self.expression(scope, right);
        let mut boxed = |value: &Expr, text: String| {
            if is_any(&value.ty) {
                text
            } else {
                self.window_box(&value.ty, &text, value.at)
                    .unwrap_or_else(|| format!("::{}::any({text})", runtime::NAMESPACE))
            }
        };
        let left_boxed = boxed(left, left_text);
        let right_boxed = boxed(right, right_text);
        if !ordered {
            return Some(format!("({left_boxed} {symbol} {right_boxed})"));
        }
        let first = names::temporary("left", self.temporary());
        let second = names::temporary("right", self.temporary());
        let any_type = format!("::{}::any", runtime::NAMESPACE);
        scope.acted = true;
        Some(format!(
            "[&] {{ const {any_type} {first} = {left_boxed}; const {any_type} {second} = {right_boxed}; return {first} {symbol} {second}; }}()"
        ))
    }

    /// EXPR-2, EXPR-7. A held read returns a copy, since its container
    /// may be a temporary. A borrowed window parameter needs a snapshot
    /// when the index can change what it reads (TYPE-11).
    fn element(&mut self, scope: &mut Scope, of: &Element, result: &Type, at: Location) -> String {
        if !self.check_any_type(
            &Type::Scalar(Scalar::I64),
            &of.index.ty,
            of.index.null_only,
            of.site,
        ) {
            return "0".to_string();
        }
        let read = element_read(&of.list.ty);
        let site = self.location_argument(of.site);
        if of.hold == ElementHold::Inline {
            let base = self.index_operand(scope, &of.list);
            let index = self.code_value(scope, &of.index);
            scope.acted = true;
            return format!("{read}({base}, {index}{site})");
        }
        let Some(ty) = self.written_type(result, at) else {
            return "0".to_string();
        };
        let (mut base, index) = if of.index_first {
            let index = self.code_value(scope, &of.index);
            (self.index_operand(scope, &of.list), index)
        } else {
            (
                self.index_operand(scope, &of.list),
                self.code_value(scope, &of.index),
            )
        };
        scope.acted = true;
        let held = if of.hold == ElementHold::Borrow {
            "const auto&"
        } else if of
            .list
            .local()
            .is_some_and(|local| scope.window_lists.contains(&local))
        {
            base = format!("::{}::list_operand_snapshot({base})", runtime::NAMESPACE);
            "const auto&"
        } else {
            "const auto"
        };
        let list = names::temporary("list", self.temporary());
        let position = names::temporary("index", self.temporary());
        let container = format!("{held} {list} = {base};");
        let key = format!("const auto {position} = {index};");
        let (first, second) = if of.index_first {
            (key, container)
        } else {
            (container, key)
        };
        format!("[&]() -> {ty} {{ {first} {second} return {read}({list}, {position}{site}); }}()")
    }

    /// True where an element read of the list `base` at `index` holds the
    /// list, then the index, before it reads, so that they are evaluated in
    /// that order (EXPR-2): where either runs statements, which may change
    /// what the other reads, and where both may fail, which C++ would
    /// evaluate in either order. The element read is then a value of its own.
    pub(super) fn held_read(&self, base: &Expr, index: &Expr) -> bool {
        hgl_lower::code::Reads::held_read(self, base, index)
    }
}

/// The library's read of an element of a value of type `of` (EXPR-7): core's
/// native candidates of `getitem_` for a `str` and a `bytes` (core's IDX-3),
/// and `item` of a list.
fn element_read(of: &Type) -> String {
    names::native(match of {
        Type::Scalar(Scalar::Str) => "getitem__str_i64",
        Type::Scalar(Scalar::Bytes) => "getitem__bytes_i64",
        _ => "item",
    })
}

/// True where the place `place` is, at any depth, an element of a list
/// or an entry of a dictionary, whose read is checked (EXPR-7, ERR-6).
pub(super) fn reads_an_element(place: &Expr) -> bool {
    match &place.kind {
        // A dictionary's entry is read checked as a list's element is
        // (ERR-6), through a struct's field (`composites`).
        ExprKind::Index { base, .. } => {
            matches!(base.ty, Type::List { .. } | Type::Dict { .. }) || reads_an_element(base)
        }
        ExprKind::Field { base, .. } => reads_an_element(base),
        _ => false,
    }
}

/// An `i64` as a C++ literal. The least has none: its negation is out of
/// range, so it is written as a difference.
pub(super) fn integer_literal(number: i64) -> String {
    match number {
        i64::MIN => "(-9223372036854775807 - 1)".to_string(),
        negative if negative < 0 => format!("({negative})"),
        number => number.to_string(),
    }
}

/// A temporal literal (LEX-11) of type `ty` as C++, where the target
/// writes its type: a `date`, a `time`, a `datetime`, a `civil_datetime`
/// and a `zoned_datetime`. Each part was checked where the literal was
/// read.
fn temporal_literal(temporal: &hgl_analyser::hir::Temporal, ty: &Type) -> Option<String> {
    let date = temporal.date.map(|date| {
        format!(
            "::hgraph::Date{{::std::chrono::year{{{}}}, ::std::chrono::month{{{}}}, ::std::chrono::day{{{}}}}}",
            date.year, date.month, date.day
        )
    });
    let time = temporal.time;
    match ty {
        Type::Scalar(Scalar::Date) => date,
        Type::Scalar(Scalar::Time) => {
            let time = time?;
            Some(format!(
                "::hgraph::time_of_day({}, {}, {}, {})",
                time.hour, time.minute, time.second, time.microsecond
            ))
        }
        Type::Scalar(Scalar::CivilDatetime) => {
            let time = time?;
            Some(format!(
                "::hgraph::CivilDateTime{{{}, {}, {}, {}, {}}}",
                date?, time.hour, time.minute, time.second, time.microsecond
            ))
        }
        Type::Scalar(Scalar::Datetime) => {
            let micros = instant(temporal)?;
            Some(format!(
                "::hgraph::DateTime{{::std::chrono::microseconds{{{micros}}}}}"
            ))
        }
        // TYPE-2: "named `timezone`" and "date-independent `zoned_time`".
        // LEX-12: "The selected run provider checks exact catalog
        // membership and offset consistency": the library checks each
        // zone, and a `zoned_datetime`'s offset, where it is evaluated.
        Type::Scalar(Scalar::Timezone) => Some(format!(
            "::{}::zone_literal({})",
            runtime::NAMESPACE,
            names::string(temporal.zone.as_deref()?)
        )),
        Type::Scalar(Scalar::ZonedTime) => {
            let time = time?;
            Some(format!(
                "::{}::zoned_time_literal(::hgraph::time_of_day({}, {}, {}, {}), {})",
                runtime::NAMESPACE,
                time.hour,
                time.minute,
                time.second,
                time.microsecond,
                names::string(temporal.zone.as_deref()?)
            ))
        }
        Type::Scalar(Scalar::ZonedDatetime) => {
            let micros = instant(temporal)?;
            let zone = temporal.zone.as_deref()?;
            let offset = i64::from(temporal.offset?) * 60;
            Some(format!(
                "::{}::zoned_datetime_literal(::hgraph::DateTime{{::std::chrono::microseconds{{{micros}}}}}, {offset}, {})",
                runtime::NAMESPACE,
                names::string(zone)
            ))
        }
        _ => None,
    }
}

/// The instant a literal with a date, a time and an offset writes, in
/// microseconds from the epoch in UTC.
fn instant(temporal: &hgl_analyser::hir::Temporal) -> Option<i64> {
    let date = temporal.date?;
    let time = temporal.time?;
    let offset = i64::from(temporal.offset?);
    let days = days_from_civil(
        i64::from(date.year),
        i64::from(date.month),
        i64::from(date.day),
    );
    let seconds = days * 86_400
        + i64::from(time.hour) * 3_600
        + i64::from(time.minute) * 60
        + i64::from(time.second)
        - offset * 60;
    Some(seconds * 1_000_000 + i64::from(time.microsecond))
}

/// The days from 1970-01-01 to the Gregorian date `year-month-day`
/// (Howard Hinnant's `days_from_civil`).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let of_era = year - era * 400;
    let of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let of_cycle = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_cycle - 719_468
}

#[cfg(test)]
mod tests {
    use super::days_from_civil;

    #[test]
    fn days_are_counted_from_the_epoch() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        assert_eq!(days_from_civil(1969, 12, 31), -1);
        assert_eq!(days_from_civil(2026, 9, 3), 20_699);
    }
}

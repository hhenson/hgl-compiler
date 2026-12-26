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

use hgl_analyser::hir::{
    Argument, BinaryOperator, Callee, EndpointOperation, ErrorPart, Expr, ExprKind, Node, Raise,
    Stmt, Tenor, UnaryOperator, Value,
};
use hgl_analyser::{Detail, Scalar, Type};
use hgl_diagnostics::Location;
use hgl_lower::copies::changes_in;
use hgl_lower::graphs::{plain, returning, value_statements};
use hgl_lower::wire::property;

use super::Emitter;
use super::calls::{changes, may_fail};
use super::names;
use super::reasons;
use super::statements::Scope;
use super::types::{BYTES, enum_member};
use crate::runtime;

impl Emitter<'_> {
    /// `value` as a C++ expression. A form that is not written yet is
    /// reported, and `0` stands in its place: the piece is left out.
    ///
    /// EXPR-2: after any form but a [`Self::certain`] one, nothing that
    /// follows it may be evaluated ahead of it ([`Self::hoisted`]).
    pub(super) fn expression(&mut self, scope: &mut Scope, value: &Expr) -> String {
        let written = self.expression_text(scope, value);
        if !self.certain(value) {
            scope.acted = true;
        }
        written
    }

    /// True for a form that cannot fail and does nothing but read ordinary
    /// bindings, once its parts are evaluated: each part answers for itself,
    /// as it is an expression of its own, and so do the arms of a block or an
    /// `if`. A form not named here is taken as one that may fail.
    fn certain(&self, value: &Expr) -> bool {
        match &value.kind {
            // LEX-12: the run's provider checks a zone, which may fail.
            ExprKind::Literal(Value::Temporal(temporal)) => temporal.zone.is_none(),
            // UNIT-13: a constant's value is made where it is first read.
            ExprKind::Constant {
                module,
                declaration,
            } => matches!(
                self.program.modules[*module].constants.get(*declaration),
                Some(Some(constant))
                    if matches!(constant.value.kind, ExprKind::Literal(_))
                        && self.certain(&constant.value)
            ),
            // TIME-1: a read of an input or of `out` is checked.
            ExprKind::Local(local) | ExprKind::Narrowed(local) => {
                self.input_reader(*local).is_none()
                    && matches!(
                        self.role(*local),
                        super::nodes::Role::Plain | super::nodes::Role::Config
                    )
            }
            // EXPR-7: a tuple's position is a constant; a list's index and a
            // dictionary's key are checked.
            ExprKind::Index { base, .. } => matches!(base.ty, Type::Tuple(_)),
            // EXPR-9: a set or a dictionary checks its keys (TYPE-1).
            ExprKind::Sequence(_) => matches!(value.ty, Type::List { .. }),
            // OPS-2: another `==` may be one the program declares.
            ExprKind::Binary {
                operator,
                left,
                right,
                ..
            } => match operator {
                BinaryOperator::And | BinaryOperator::Or => true,
                BinaryOperator::Equal | BinaryOperator::NotEqual => is_null(left) || is_null(right),
                _ => false,
            },
            ExprKind::Unary { operator, .. } => *operator == UnaryOperator::Not,
            ExprKind::Literal(_)
            | ExprKind::EnumMember { .. }
            | ExprKind::Widen(_)
            | ExprKind::Tuple(_)
            | ExprKind::Field { .. }
            | ExprKind::Tagged { .. }
            | ExprKind::TagTest { .. }
            | ExprKind::Payload { .. }
            | ExprKind::Block { .. }
            | ExprKind::If { .. } => true,
            _ => false,
        }
    }

    /// The text of [`Self::expression`].
    fn expression_text(&mut self, scope: &mut Scope, value: &Expr) -> String {
        if let Some((place, written)) = &scope.read_as
            && place == value
        {
            // EXPR-3: "A compound assignment reads its existing target",
            // its left operand, first (EXPR-13); a read of a list's
            // element is checked, and may fail (EXPR-7).
            scope.read = true;
            if reads_an_element(place) {
                scope.acted = true;
            }
            return written.clone();
        }
        // The temporal forms, and the reads of a hook, are the dispatch
        // point's (`forms`), which a construct lane adds to.
        if let Some(local) = value.local_read()
            && let Some(written) = self.reader_value(scope, local, value.is_narrowed(), value.at)
        {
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
        if matches!(
            value.kind,
            ExprKind::Local(_) | ExprKind::Narrowed(_) | ExprKind::Constant { .. }
        ) {
            scope.read = true;
        }
        match &value.kind {
            ExprKind::Literal(literal) => self.literal(literal, &value.ty, value.at),
            ExprKind::Local(local) => scope.local(*local),
            // ERR-12: a binding a test has proved is not null is read as
            // its payload, which the optional it holds gives.
            ExprKind::Narrowed(local) => format!("(*{})", scope.local(*local)),
            // UNIT-13: "The constant has that one value wherever it is
            // read". Its value is made where it is first read, so a read
            // can fail. A later argument's failure cannot take precedence
            // (EXPR-2).
            ExprKind::Constant {
                module,
                declaration,
            } => {
                if let Some(Some(value)) = self.program.modules[*module].constants.get(*declaration)
                    && may_fail(&value.value)
                {
                    scope.acted = true;
                }
                self.piece.reach.uses.insert((*module, *declaration, None));
                format!(
                    "{}()",
                    names::function(self.program, *module, *declaration, None)
                )
            }
            ExprKind::EnumMember {
                module,
                declaration,
                member,
            } => {
                let Some(hgl_analyser::Detail::Enum(read)) =
                    self.program.modules[*module].details.get(*declaration)
                else {
                    return self.missing_reason(value.at, &reasons::ENUM_MEMBER);
                };
                self.note_enum(*module, *declaration);
                enum_member(
                    self.program,
                    *module,
                    *declaration,
                    &read.members[*member].name,
                )
            }
            // EXPR-5, NUM-1: an `i64` taken as the `f64` of the same
            // number.
            ExprKind::Widen(inner) => {
                let inner = self.expression(scope, inner);
                format!("static_cast<::hgraph::Float>({inner})")
            }
            // EXPR-6: `&&` and `||` short-circuit left to right, as
            // C++'s do.
            ExprKind::Binary {
                operator: operator @ (BinaryOperator::And | BinaryOperator::Or),
                left,
                right,
                ..
            } => {
                if !self.check_any_conversion(&Type::Scalar(Scalar::Bool), left)
                    || !self.check_any_conversion(&Type::Scalar(Scalar::Bool), right)
                {
                    return "0".to_string();
                }
                let symbol = operator.symbol();
                let left = self.expression(scope, left);
                scope.conditional += 1;
                let right = self.expression(scope, right);
                scope.conditional -= 1;
                format!("({left} {symbol} {right})")
            }
            // ERR-12: a test against `null` is the language's own.
            ExprKind::Binary {
                operator: operator @ (BinaryOperator::Equal | BinaryOperator::NotEqual),
                left,
                right,
                ..
            } if is_null(left) || is_null(right) => {
                let tested = if is_null(left) { right } else { left };
                let equal = *operator == BinaryOperator::Equal;
                let (is, is_not) = if equal {
                    ("true", "false")
                } else {
                    ("false", "true")
                };
                // `null == null`.
                if is_null(tested) {
                    return is.to_string();
                }
                // ERR-12: a binding a test has proved is not null is read
                // as its payload's type; it is tested as the optional it
                // is declared.
                if let ExprKind::Local(local) | ExprKind::Narrowed(local) = tested.kind
                    && matches!(scope.body.locals[local].ty, Type::Nullable(_))
                {
                    scope.read = true;
                    let declared = &scope.body.locals[local];
                    // A node's `const` parameter is its `hgraph::Scalar`,
                    // whose value is the optional (`configuration`).
                    let name = if self.role(local) == super::nodes::Role::Config {
                        super::configuration::read(self.program, &declared.ty, &scope.local(local))
                    } else {
                        scope.local(local)
                    };
                    return if equal {
                        format!("(!{name}.has_value())")
                    } else {
                        format!("{name}.has_value()")
                    };
                }
                // A value of a type that is no `T?` is never null; it is
                // still evaluated, for what it does.
                if !matches!(tested.ty, Type::Nullable(_)) {
                    let tested = self.expression(scope, tested);
                    return format!("(static_cast<void>({tested}), {is_not})");
                }
                let tested = self.expression(scope, tested);
                if equal {
                    format!("(!({tested}).has_value())")
                } else {
                    format!("({tested}).has_value()")
                }
            }
            ExprKind::Unary {
                operator: UnaryOperator::Not,
                operand,
            } => {
                if !self.check_any_conversion(&Type::Scalar(Scalar::Bool), operand) {
                    return "0".to_string();
                }
                let operand = self.expression(scope, operand);
                format!("(!{operand})")
            }
            ExprKind::Call {
                callee, arguments, ..
            } => {
                if !self.check_any_call_arguments(callee, arguments) {
                    return "0".to_string();
                }
                let call = self.call(scope, callee, arguments, value);
                self.lent(callee, arguments, call)
            }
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
                // EXPR-2: the list, then the index. Where they are held
                // (`held_read`), the list is held first, and the element
                // read is a value of its own. The list is held by
                // reference only where it is what a local or a constant
                // holds (`refers`) and the index changes nothing: any
                // other may be part of a value that ends with its
                // declaration, `[[7]][0]`.
                of @ (Type::List { .. } | Type::Scalar(Scalar::Str | Scalar::Bytes))
                    if self.held_read(base, index) =>
                {
                    if !self.check_any_conversion(&Type::Scalar(Scalar::I64), index) {
                        return "0".to_string();
                    }
                    let Some(ty) = self.written_type(&value.ty, value.at) else {
                        return "0".to_string();
                    };
                    let held = if self.refers(base) && !changes(index) {
                        "const auto&"
                    } else {
                        "const auto"
                    };
                    let base = self.expression(scope, base);
                    let index = self.expression(scope, index);
                    scope.acted = true;
                    let list = names::temporary("list", self.temporary());
                    let at = names::temporary("index", self.temporary());
                    format!(
                        "[&]() -> {ty} {{ {held} {list} = {base}; const auto {at} = {index}; return {}({list}, {at}); }}()",
                        element_read(of)
                    )
                }
                of @ (Type::List { .. } | Type::Scalar(Scalar::Str | Scalar::Bytes)) => {
                    if !self.check_any_conversion(&Type::Scalar(Scalar::I64), index) {
                        return "0".to_string();
                    }
                    let base = self.expression(scope, base);
                    let index = self.expression(scope, index);
                    scope.acted = true;
                    format!("{}({base}, {index})", element_read(of))
                }
                // ERR-6: a dictionary's value for a key (`composites`).
                Type::Dict { .. } => self.dict_read(scope, value, base, index),
                _ => self.missing_reason(value.at, &reasons::ELEMENT_READ),
            },
            ExprKind::Block {
                statements,
                value: inner,
            } if statements.is_empty() => match inner {
                Some(inner) => self.expression(scope, inner),
                None => self.missing_reason(value.at, &reasons::EMPTY_VALUE_BLOCK),
            },
            ExprKind::Block { .. } => self.evaluated(scope, value),
            // CTRL-10: an `if` that gives a value. One whose branches are
            // values alone is C++'s conditional, each branch taken as the
            // `if`'s type; "With no `else` it is as if its `else` were
            // null".
            ExprKind::If {
                condition,
                then,
                otherwise,
                ..
            } if plain(then)
                && otherwise.as_deref().is_none_or(plain)
                && !returning(Some(value)) =>
            {
                if !self.check_any_conversion(&Type::Scalar(Scalar::Bool), condition) {
                    return "0".to_string();
                }
                let Some(ty) = self.written_type(&value.ty, value.at) else {
                    return "0".to_string();
                };
                let condition = self.expression(scope, condition);
                if !self.check_any_conversion(&value.ty, then)
                    || otherwise
                        .as_deref()
                        .is_some_and(|expr| !self.check_any_conversion(&value.ty, expr))
                {
                    return "0".to_string();
                }
                scope.conditional += 1;
                let then = self.expression(scope, then);
                let otherwise = otherwise
                    .as_deref()
                    .map(|expr| self.expression(scope, expr))
                    .unwrap_or_default();
                scope.conditional -= 1;
                format!("({condition} ? {ty}({then}) : {ty}({otherwise}))")
            }
            ExprKind::If { .. } => self.evaluated(scope, value),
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
            // EXPR-34: not written yet (hgl-compiler#2779, part 4).
            ExprKind::StructTest { value: inner, .. } | ExprKind::ProvedStruct(inner) => {
                self.expression(scope, inner);
                self.missing_reason(value.at, &reasons::STRUCT_TEST)
            }
            // ERR-3: the payload a guard has proved there.
            ExprKind::Payload { success, result } => {
                let result = self.expression(scope, result);
                if *success {
                    format!("(*{result})")
                } else {
                    format!("({result}).error()")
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
            // ERR-5, ERR-12 and ERR-15: the HIR records the form
            // and where a failure goes. Read it at this expression:
            // conditional and earlier effects retain their order.
            ExprKind::Raised { result, raise } => {
                let result = self.expression(scope, result);
                self.result_value(*raise, &result, value.at)
            }
            ExprKind::OrNull { result, .. } => {
                let result = self.expression(scope, result);
                format!("::{}::result_or_null({result})", runtime::NAMESPACE)
            }
            ExprKind::NullRead {
                value: operand,
                raise,
                ..
            } => {
                let operand = self.expression(scope, operand);
                self.nullable_payload(*raise, &operand, &value.ty, value.at)
            }
            ExprKind::PresentChild(read) => {
                let operand = self.expression(scope, read);
                self.nullable_payload(Raise::Execution, &operand, &value.ty, value.at)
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
    fn evaluated(&mut self, scope: &mut Scope, value: &Expr) -> String {
        if returning(Some(value)) {
            return self.hoisted(scope, value);
        }
        let Some(statements) = value_statements(value) else {
            return self.missing_reason(value.at, &reasons::VALUE_BLOCK_STATEMENTS);
        };
        let Some(ty) = self.written_type(&value.ty, value.at) else {
            return "0".to_string();
        };
        let mut text = format!("[&]() -> {ty} {{\n");
        let before = std::mem::take(&mut scope.before);
        let outer_result = scope.result.replace(value.ty.clone());
        scope.conditional += 1;
        // CTRL-10: lowering gives the statements of one that wires.
        match self.wired_inside(value.at) {
            Some(body) => self.body(scope, &body, 1, &mut text),
            None => self.statements(scope, &statements, 1, &mut text),
        }
        scope.conditional -= 1;
        scope.result = outer_result;
        scope.before = before;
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
    fn hoisted(&mut self, scope: &mut Scope, value: &Expr) -> String {
        if self.kind() == Some(super::nodes::Kind::Graph)
            || scope.conditional > 0
            || scope.acted
            || (scope.read && assigns_outside(self.program, scope, value))
        {
            return self.missing_reason(value.at, &reasons::VALUE_BLOCK_RETURN);
        }
        let Some(ty) = self.written_type(&value.ty, value.at) else {
            return "0".to_string();
        };
        let held = names::temporary("chosen", self.temporary());
        let mut text = format!("::std::optional<{ty}> {held};\n");
        // The place an assignment writes is not what these statements write.
        let assigning = scope.assigning.take();
        self.settled(scope, value, (&ty, &held), 0, &mut text);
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
                    names::string(&ty.canonical_spelling()),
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

    /// Checks `any` / `any?` conversions that `hgl_analyser` currently
    /// leaves open (`TYPE-8` analyser is planned) before emitting C++:
    /// refuses `null` or `T?` into unqualified `any` (`TYPE-14`) and refuses
    /// unboxing `any` into a narrower type. Returns `false` after reporting.
    pub(super) fn check_any_conversion(&mut self, expected: &Type, value: &Expr) -> bool {
        self.check_any_type(expected, &value.ty, null_only(value), value.at)
    }

    /// Type-level check shared by [`Self::check_any_conversion`] and struct
    /// field defaults (`TYPE-8`, `TYPE-14`).
    pub(super) fn check_any_type(
        &mut self,
        expected: &Type,
        value_ty: &Type,
        is_null: bool,
        at: Location,
    ) -> bool {
        let is_any = |ty: &Type| *ty == Type::Scalar(Scalar::Any);
        let is_opt_any =
            |ty: &Type| matches!(ty, Type::Nullable(inner) if **inner == Type::Scalar(Scalar::Any));
        let is_delta_any =
            |ty: &Type| matches!(ty, Type::Delta(inner) if is_any(inner) || is_opt_any(inner));
        let is_delta_opt_any = |ty: &Type| matches!(ty, Type::Delta(inner) if is_opt_any(inner));
        let is_opt_delta_opt_any =
            |ty: &Type| matches!(ty, Type::Nullable(inner) if is_delta_opt_any(inner));
        if is_any(expected) {
            if is_null {
                self.refuse(
                    at,
                    reasons::with(&reasons::ANY_CONVERSION, &[&"null", expected]),
                );
                return false;
            }
            if matches!(value_ty, Type::Nullable(_)) {
                self.refuse(
                    at,
                    reasons::with(&reasons::ANY_CONVERSION, &[value_ty, expected]),
                );
                return false;
            }
        }
        // TYPE-14: a recursive nullable is represented by `hglrt::recursive<T>`,
        // which `hglrt::any` excludes from its converting constructor.
        if is_opt_any(expected)
            && let Type::Nullable(inner) = value_ty
            && super::composites::indirect_payload(self.program, inner)
        {
            self.refuse(
                at,
                reasons::with(&reasons::ANY_CONVERSION, &[value_ty, expected]),
            );
            return false;
        }
        // TYPE-16g.3: `delta<any>` is `any`, so `any` converts to `delta<any?>`
        // (and `delta<any>` and `delta<any?>?`) without unboxing. An implicit
        // non-`any` value cannot chain through `any` into C++'s
        // `nullable_delta<any, any>` (or `optional<nullable_delta<any, any>>`).
        if is_delta_opt_any(expected)
            && *value_ty != *expected
            && *value_ty != Type::Unknown
            && !is_any(value_ty)
        {
            let shown: &dyn std::fmt::Display = if is_null { &"null" } else { value_ty };
            self.refuse(
                at,
                reasons::with(&reasons::ANY_CONVERSION, &[shown, expected]),
            );
            return false;
        }
        if let Type::Nullable(inner) = expected
            && is_delta_opt_any(inner)
            && !is_null
            && *value_ty != *expected
            && *value_ty != **inner
            && *value_ty != Type::Unknown
            && !is_any(value_ty)
        {
            self.refuse(
                at,
                reasons::with(&reasons::ANY_CONVERSION, &[value_ty, expected]),
            );
            return false;
        }
        if (is_any(value_ty) || is_opt_any(value_ty))
            && *expected != Type::Unknown
            && !is_any(expected)
            && !is_opt_any(expected)
            && !is_delta_any(expected)
            && !is_opt_delta_opt_any(expected)
        {
            self.refuse(
                at,
                reasons::with(&reasons::ANY_CONVERSION, &[value_ty, expected]),
            );
            return false;
        }
        true
    }

    /// Checks runtime arguments (and omitted applied defaults, UNIT-8) of
    /// `callee` for unsupported `any` / `any?` conversions
    /// (`check_any_conversion`) without modifying `calls.rs`.
    fn check_any_call_arguments(&mut self, callee: &Callee, arguments: &[Argument]) -> bool {
        let program = self.program;
        let owned_signature;
        let (signature, instance) = match callee {
            Callee::Anonymous(function) => {
                if !function.template.value {
                    return true;
                }
                owned_signature = super::anonymous::anonymous_signature(function);
                (&owned_signature, None)
            }
            Callee::Function {
                module,
                declaration,
                generics,
                ..
            }
            | Callee::Candidate {
                module,
                declaration,
                generics,
                ..
            } => {
                let Some(Detail::Callable(declared)) =
                    program.modules[*module].details.get(*declaration)
                else {
                    return true;
                };
                if self.instances.instanced_call(program, callee) {
                    let Some(instance) =
                        (self.instances).called(program, callee, arguments, self.selected)
                    else {
                        return true;
                    };
                    (&instance.signature, Some(instance))
                } else if !declared.generics.is_empty() && !generics.is_empty() {
                    // Non-instanced generic calls (native functions and
                    // candidates) keep `Type::Parameter` in the declared
                    // signature, so substitute the call's bindings before
                    // checking `any` / `any?` conversions (TYPE-8, TYPE-14,
                    // LIST-1, CAP-6).
                    let map: Vec<(Location, &hgl_analyser::Argument)> = declared
                        .generics
                        .iter()
                        .map(|generic| generic.at)
                        .zip(generics)
                        .collect();
                    let mut specialized = declared.clone();
                    for parameter in &mut specialized.parameters {
                        parameter.ty = hgl_analyser::substitute_within(&parameter.ty, &map);
                    }
                    owned_signature = specialized;
                    (&owned_signature, None)
                } else {
                    (declared, None)
                }
            }
            _ => return true,
        };
        let mut ok = true;
        let mut written_indices = Vec::new();
        for (_, argument) in hgl_lower::calls::runtime_arguments(arguments) {
            let parameter_index = instance.map_or_else(
                || argument.parameter.filter(|_| argument.pack.is_none()),
                |instance| instance.parameter(argument),
            );
            if let Some(index) = parameter_index {
                written_indices.push(index);
                if let Some(parameter) = signature.parameters.get(index)
                    && !self.check_any_conversion(&parameter.ty, &argument.value)
                {
                    ok = false;
                }
            }
        }
        if callee.declaration().is_some() {
            for (index, parameter) in signature.parameters.iter().enumerate() {
                if matches!(parameter.ty, Type::Function(_))
                    || parameter.pack.is_some()
                    || written_indices.contains(&index)
                {
                    continue;
                }
                let declared =
                    instance.map_or(index, |instance| instance.original_parameter(index));
                if let Some(hgl_lower::calls::LeftOut::Default(default)) =
                    hgl_lower::calls::left_out(program, callee, declared, parameter)
                    && !self.check_any_type(
                        &parameter.ty,
                        &default.ty,
                        null_only(&default),
                        default.at,
                    )
                {
                    ok = false;
                }
            }
        }
        ok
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
        {
            return Some("0".to_string());
        }
        let symbol = if equal { "==" } else { "!=" };
        let ordered = changes(left)
            || changes(right)
            || (self.may_fail_here(left) && self.may_fail_here(right));
        let left_text = self.expression(scope, left);
        let right_text = self.expression(scope, right);
        let boxed = |ty: &Type, text: String| {
            if is_any(ty) {
                text
            } else {
                format!("::{}::any({text})", runtime::NAMESPACE)
            }
        };
        let left_boxed = boxed(&left.ty, left_text);
        let right_boxed = boxed(&right.ty, right_text);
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

    /// True where an element read of the list `base` at `index` holds the
    /// list, then the index, before it reads, so that they are evaluated in
    /// that order (EXPR-2): where either runs statements, which may change
    /// what the other reads, and where both may fail, which C++ would
    /// evaluate in either order. The element read is then a value of its own.
    pub(super) fn held_read(&self, base: &Expr, index: &Expr) -> bool {
        changes(base) || changes(index) || (self.may_fail_here(base) && self.may_fail_here(index))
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

/// True where evaluating `value` assigns a place bound outside it (EXPR-3,
/// FN-15), or changes an endpoint (END-4, END-5), which something evaluated
/// before it may have read.
fn assigns_outside(program: &hgl_analyser::Program, scope: &Scope, value: &Expr) -> bool {
    let mut inside = Vec::new();
    let mut endpoint = false;
    value.walk_nodes(&mut |node| match node {
        Node::Statement(Stmt::Declare { local, .. }) => inside.push(*local),
        Node::Expression(Expr {
            kind:
                ExprKind::Endpoint { operation, .. }
                | ExprKind::PackedEndpoint { operation, .. }
                | ExprKind::ChildEndpoint { operation, .. },
            ..
        }) => {
            endpoint |= matches!(
                operation,
                EndpointOperation::Activate
                    | EndpointOperation::Passivate
                    | EndpointOperation::Invalidate
            );
        }
        _ => {}
    });
    let locals = &scope.body.locals;
    endpoint
        || (0..locals.len())
            .filter(|local| !inside.contains(local))
            .any(|local| changes_in(program, locals, value, local))
}

/// True for `null`, written as itself.
fn is_null(value: &Expr) -> bool {
    matches!(value.kind, ExprKind::Literal(Value::Null))
}

/// True where `value` can only be null: `null` itself, a block whose value
/// is, or an `if` whose every branch is, with an `else` or without
/// (CTRL-10, TYPE-14).
pub(super) fn null_only(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Block {
            value: Some(tail), ..
        } => null_only(tail),
        ExprKind::If {
            then, otherwise, ..
        } => null_only(then) && otherwise.as_deref().is_none_or(null_only),
        _ => is_null(value),
    }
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

//! A function's body and its statements: `let`, `var`, an assignment to
//! a local or to a place inside a value, and `return` (FN-7, EXPR-3).
//! Part of the typing pass ([`super`]); `if`, the loops and `switch` are
//! read in [`super::control`].

use super::SourceUse;
use crate::body::{
    Slot, Term, Use,
    terms::{CoreName, Head, IterationKind, Operand, Policy, Primitive},
};
use hgl_diagnostics::{Category, Diagnostic, Location};

use super::Typer;
use super::candidates::Given;
use super::control::{Outcome, ValueUse, widen_tail};
use super::fit::{accepts_float, is_integer_literal, null_context, nullable, open, whole};
use super::graph_instance::GraphReturnCheck;
use super::modes::CapturePlace;
use super::results::{captured_binding, captured_output};
use crate::hir::{
    BinaryOperator, Body, ErrorPart, Expr, ExprKind, Hook, Local, Node, NodeMut, Stmt, Value,
    ValueCategory, walk_statement_nodes, walk_statement_nodes_mut,
};
use crate::program::{DeclarationKind, Injectable, LocalKind};
use crate::types::{NamedKind, Type};
use crate::{codes, error, local_error};

/// FN-7: a function with a required result can reach its end with none.
pub(super) fn missing_return(at: Location, name: &str, result: &Type) -> Diagnostic {
    error(
        Category::Type,
        codes::RETURN_MISSING,
        at,
        format!("{name} declares a result of `{result}`, and can reach its end with no value"),
        "FN-7",
    )
}

/// FN-7: a `return` with no value where the function has a result.
fn bare_return(at: Location, result: &Type) -> Diagnostic {
    error(
        Category::Type,
        codes::TYPE_MISMATCH,
        at,
        format!("this returns no value, and the function's result is `{result}`"),
        "FN-7",
    )
}

/// True for a `null` whose place gives it no type: one written alone, or
/// where every path of a block or an `if` that gives a value gives one
/// (CTRL-10).
fn null_alone(value: &Expr) -> bool {
    /// Whether a null is given, or `None` where another value is.
    fn null(value: &Expr) -> Option<bool> {
        match &value.kind {
            ExprKind::Literal(Value::Null) => Some(true),
            ExprKind::Block { value, .. } => value.as_deref().map_or(Some(false), null),
            ExprKind::If {
                then, otherwise, ..
            } => Some(null(then)? | otherwise.as_deref().map_or(Some(false), null)?),
            _ => None,
        }
    }
    value.ty == Type::Unknown && null(value) == Some(true)
}

/// The `return` of a null the nullable `ty` gives a type.
fn null_return(mut value: Expr, ty: &Type) -> Stmt {
    let at = value.at;
    value.ty = ty.clone();
    Stmt::Return {
        value: Some(value),
        at,
    }
}

/// Gives each `return` of `body` the nullable `ty` they settle on: a null
/// is of that type, and a value of its payload is widened to it (EXPR-5).
fn widen_returns(body: &mut [Stmt], ty: &Type) {
    fn typed(value: &mut Expr, ty: &Type) {
        match &mut value.kind {
            // A branch that returns gives no value.
            ExprKind::Block { value: None, .. } => return,
            ExprKind::Block {
                value: Some(tail), ..
            } => typed(tail, ty),
            ExprKind::If {
                then, otherwise, ..
            } => {
                typed(then, ty);
                if let Some(otherwise) = otherwise {
                    typed(otherwise, ty);
                }
            }
            _ => {}
        }
        value.ty = ty.clone();
    }
    walk_statement_nodes_mut(body, &mut |node| {
        if let NodeMut::Statement(Stmt::Return {
            value: Some(value), ..
        }) = node
        {
            if null_alone(value) {
                typed(value, ty);
            } else {
                widen_tail(value, ty);
            }
        }
    });
}

impl<'a> Typer<'a> {
    /// The body, or `None` for a function with none written.
    ///
    /// FN-7: "A body that ends in an expression returns that expression,
    /// as an arrow body does: `{ value }` and `=> value` are one body.
    /// In a function that declares no result the expression is a
    /// statement and its value is dropped ... A `const fn` that declares
    /// a result ends every path in `return value` or in its body's
    /// value: one that can reach its end with no value rejects."
    /// The body of a graph: composition (FN-2, FN-3).
    ///
    /// "There a temporal parameter, and the result of a temporal or
    /// lifted call, is a connection: the argument of a call, the
    /// operand of a symbol, a condition, a bound local, or what is
    /// returned." A `const` parameter is an ordinary value, known while
    /// the graph is built.
    ///
    /// Read so far: locals, calls and symbols, and what is returned. A
    /// conditional and a loop in composition are for a later part
    /// (CTRL-1 to CTRL-8), and are not read.
    pub(super) fn graph(&mut self) -> (Option<Body>, Option<GraphReturnCheck>) {
        self.modes.graph = true;
        for (local, parameter) in self.env.signature.parameters.iter().enumerate() {
            self.flow.locals[local].category =
                if parameter.constant || matches!(parameter.ty, Type::Function(_)) {
                    ValueCategory::Value
                } else {
                    ValueCategory::Connection
                };
        }
        let body = self.function_body();
        // CTRL-14: retain the source flow result for a graph where the
        // continuation would be needed if a return becomes temporal.
        let check_return = body
            .as_ref()
            .filter(|_| {
                self.env
                    .signature
                    .result
                    .as_ref()
                    .is_some_and(|result| !open(result))
                    && !self.flow.returned
                    && !self.flow.unsure
                    && !self.flow.must_return
            })
            .map(|body| {
                self.returning_statement(body.statements.last())
                    .map_or(GraphReturnCheck::Fallthrough, |switches| {
                        GraphReturnCheck::TailSwitches(switches.to_vec())
                    })
            });
        (body, check_return)
    }

    pub(super) fn body(mut self) -> Option<Body> {
        self.function_body()
    }

    fn function_body(&mut self) -> Option<Body> {
        let body = self
            .env
            .declaration
            .source_root(self.env.program, Slot::Body)?;
        let result = self.env.signature.result.clone();
        let at = self.env.declaration.at;
        let name = format!("`{}`", self.env.declaration.name);
        let (statements, _) = self.check_body(&body, result.as_ref(), at, &name)?;
        Some(Body {
            locals: std::mem::take(&mut self.flow.locals),
            statements,
        })
    }

    /// Check a declaration's or an anonymous function's body (FN-7), and
    /// say the result it gives.
    pub(super) fn check_body(
        &mut self,
        body: &SourceUse,
        result: Option<&Type>,
        at: Location,
        name: &str,
    ) -> Option<(Vec<Stmt>, Option<Type>)> {
        let Term::Region { steps, tail } = body.term() else {
            return None;
        };
        let mut statements = self.read_statements(steps.iter().map(|step| body.to(*step)));
        let last = if body.block() {
            body.tail()
        } else {
            tail.and_then(|value| body.child(value))
        };
        let mut null_end = false;
        if let Some(last) = last {
            let (last, null) = self.final_expression(&last, result);
            statements.push(last);
            null_end = null;
        }
        // FN-7: "A `const fn` that declares a result ends every path in
        // `return value` or in its body's value". CTRL-14: a graph that
        // returns a value in a branch selected at runtime does too:
        // "the continuation returns a value too, and one that can reach
        // its end with none rejects."
        if let Some(result) = result
            && !open(result)
            && !self.flow.returned
            && !self.flow.unsure
            && (self.env.anonymous.is_some() || !self.modes.graph || self.flow.must_return)
        {
            self.results
                .diagnostics
                .emit(missing_return(at, name, result));
        }
        let result = match result {
            Some(result) if self.env.anonymous.is_some() && !whole(result) => {
                self.given_result(&mut statements, null_end, result, at, name)
            }
            _ => result.cloned(),
        };
        Some((statements, result))
    }

    /// The result an anonymous function gives, where its place leaves
    /// `result` unknown in whole or in part: "the type of its value ...
    /// or none where the body gives no value" (FN-17c). The `return`s of
    /// its `body`, just read, settle on one type.
    ///
    /// CTRL-10: a null among them "makes it `T?`", and takes no part in
    /// what T is; nulls alone have no type (TYPE-14).
    ///
    /// FN-7: a body that gives a value on one path gives one on every
    /// path: a `return` with none and an end it can reach reject. An end
    /// that is null (`null_end`) is a value where the result is a `T?`, as
    /// where that is written.
    fn given_result(
        &mut self,
        body: &mut [Stmt],
        null_end: bool,
        result: &Type,
        at: Location,
        name: &str,
    ) -> Option<Type> {
        let mut given: Option<Expr> = None;
        let mut bare = Vec::new();
        let mut null = None;
        walk_statement_nodes(body, &mut |node| {
            let Node::Statement(Stmt::Return { value, at }) = node else {
                return;
            };
            let Some(value) = value else {
                bare.push(*at);
                return;
            };
            if null_alone(value) {
                null.get_or_insert(value.at);
                return;
            }
            let mut value = value.clone();
            let Some(earlier) = &mut given else {
                given = Some(value);
                return;
            };
            if is_integer_literal(&value) && accepts_float(&earlier.ty) {
                value = self.fit(value, &earlier.ty, "the function's result");
            } else if is_integer_literal(earlier) && accepts_float(&value.ty) {
                *earlier = self.fit(earlier.clone(), &value.ty, "the function's result");
            }
            earlier.ty = self.one_type(earlier, &mut value);
        });
        if let Some(null) = null {
            match &mut given {
                Some(given) => {
                    given.ty = nullable(given.ty.clone());
                    if whole(&given.ty) {
                        widen_returns(body, &given.ty);
                    }
                }
                None if *result == Type::Unknown => {
                    self.results.diagnostics.emit(null_context(null));
                }
                None => {}
            }
        }
        let Some(given) = given else {
            let admits_none = (self.env.anonymous.as_ref()).is_some_and(|scope| scope.infer_result);
            return (!admits_none || null.is_some()).then(|| result.clone());
        };
        if null_end
            && matches!(given.ty, Type::Nullable(_))
            && let Some(end) = body.last_mut()
            && let Stmt::Expr(value) = std::mem::replace(end, Stmt::Unread { at })
        {
            *end = null_return(value, &given.ty);
            self.flow.returned = true;
        }
        // A result known in part was checked as the body was read.
        if open(result) && !open(&given.ty) {
            for at in bare {
                self.results.diagnostics.emit(bare_return(at, &given.ty));
            }
            if !self.flow.returned && !self.flow.unsure {
                self.results
                    .diagnostics
                    .emit(missing_return(at, name, &given.ty));
            }
        }
        Some(given.ty)
    }

    /// The expression a body ends in: what the function returns, when
    /// it declares a result, and a statement when it declares none
    /// (FN-7). Says too whether that statement is null alone (CTRL-10).
    fn final_expression(&mut self, node: &SourceUse, result: Option<&Type>) -> (Stmt, bool) {
        let at = node.at();
        let Some(result) = result else {
            let (value, _) = self.flow(node, None, ValueUse::Discarded);
            return (Stmt::Expr(value), false);
        };
        let value_use = if self
            .env
            .anonymous
            .as_ref()
            .is_some_and(|scope| scope.infer_result)
        {
            ValueUse::Inferred
        } else {
            ValueUse::Required
        };
        let (value, outcome) = self.flow(node, Some(result), value_use);
        let null_end = matches!(outcome, Outcome::Null);
        let last = match outcome {
            Outcome::Value(_) => {
                let value = self.fit_return(value, result);
                self.flow.returned = true;
                Stmt::Return {
                    value: Some(value),
                    at,
                }
            }
            // A null written there is one of the `return`s that settle
            // the result ([`Typer::given_result`]).
            Outcome::Null if value_use == ValueUse::Inferred && null_alone(&value) => {
                self.flow.returned = true;
                Stmt::Return {
                    value: Some(value),
                    at,
                }
            }
            // CTRL-10: an `if` with no `else` whose branch returns is
            // null where its condition does not hold. That is a value
            // of a result written `T?`, and is what the function then
            // returns.
            Outcome::Null if matches!(result, Type::Nullable(_)) => {
                self.flow.returned = true;
                null_return(value, result)
            }
            // Every path through it has returned, or it has no value
            // and the function ends with none. Null alone is no value
            // of a result that is not nullable.
            Outcome::Returns | Outcome::Nothing | Outcome::Null => Stmt::Expr(value),
        };
        let null_end = null_end && matches!(last, Stmt::Expr(_));
        (last, null_end)
    }

    // ---- Statements ----

    /// Read a statement list. A `let` pack may contribute several entry
    /// declarations, while ordinary statements contribute one (FN-19).
    pub(super) fn read_statements(
        &mut self,
        nodes: impl IntoIterator<Item = SourceUse>,
    ) -> Vec<Stmt> {
        let mut statements = Vec::new();
        for node in nodes {
            self.append_statement(&node, &mut statements);
        }
        statements
    }

    /// Read one statement into its containing list.
    pub(super) fn append_statement(&mut self, node: &SourceUse, statements: &mut Vec<Stmt>) {
        if !self.bind_let_pack(node, statements) {
            statements.push(self.statement(node));
        }
    }

    /// A statement of a block. One read where no expression is, is read
    /// once, and has its own allowance of rereads
    /// (`Typer::begin_construct`).
    pub(super) fn statement(&mut self, node: &SourceUse) -> Stmt {
        let outer = self.begin_construct(node.site());
        let statement = self.statement_read(node);
        self.end_construct(outer);
        statement
    }

    /// [`Typer::statement`], within its construct.
    fn statement_read(&mut self, node: &SourceUse) -> Stmt {
        // CTRL-10: a discarded expression keeps the statement's budget,
        // then enters flow at the wrapped expression, grouping included.
        let origin = node.store.origin(node.site());
        if origin.form == crate::body::WrittenForm::Expr {
            return match origin.wrapped.and_then(|at| {
                node.child(Use {
                    at,
                    term: node.view().own().used.term,
                })
            }) {
                Some(value) => Stmt::Expr(self.flow(&value, None, ValueUse::Discarded).0),
                None => Stmt::Unread { at: node.at() },
            };
        }
        match node.term() {
            Term::Bind { binder } if matches!(binder.policy, Policy::Var | Policy::Let) => {
                self.local(node)
            }
            // FN-9: "A graph injects `global_state` and no other, and
            // uses it where the graph is built". An `inject` of any
            // other capability has made the body a node's (FN-2).
            Term::Apply {
                head: Head::Primitive(Primitive::Capability),
                ..
            } if self.modes.graph && !self.env.testing() => {
                let mut bound = self.inject(node);
                if bound.is_empty() {
                    self.unread(node)
                } else {
                    bound.swap_remove(0)
                }
            }
            // TST-17: an integration test "may inject `run_config`,
            // before its other statements". Where that has no place, and
            // any other capability in a test, the phase pass reports.
            Term::Apply {
                head: Head::Primitive(Primitive::Capability),
                ..
            } if self.env.integration() => {
                let mut bound = self.inject(node);
                match bound.iter().position(|statement| {
                    matches!(statement, Stmt::Inject { local, .. }
                        if self.flow.locals[*local].kind
                            == LocalKind::Inject(Injectable::RunConfig))
                }) {
                    Some(position) => bound.swap_remove(position),
                    None => self.unread(node),
                }
            }
            Term::Apply {
                head: Head::Primitive(Primitive::Store),
                ..
            } => self.assignment(node),
            // An `assert` is a statement of a test's own (TST-3).
            Term::Apply {
                head: Head::Primitive(Primitive::Assert),
                ..
            } if self.env.testing() => self.assertion(node),
            // TST-3: a test "cannot itself declare state/cache, inject,
            // lifecycle hooks, when, yield, or return". The phase pass
            // reports a `return` there, and it is not read.
            Term::Leave { .. } if self.env.testing() && self.env.anonymous.is_none() => {
                self.unread(node)
            }
            // A `yield` is a statement of a source's own (SOURCE-1). In
            // a hook it is reported by the phase pass, and not read.
            Term::Apply {
                head: Head::Primitive(Primitive::Yield),
                ..
            } if self.modes.generating && self.env.anonymous.is_none() => {
                // SOURCE-4: "A valued return and yield inside a value
                // expression reject."
                if self.modes.valued > 0 {
                    self.results.diagnostics.emit(error(
                        Category::Phase,
                        codes::YIELD_IN_VALUE,
                        node.at(),
                        "a `yield` is a statement of the source, and this one stands inside \
                         a block or an `if` whose value is used"
                            .to_string(),
                        "SOURCE-4",
                    ));
                }
                self.yield_statement(node)
            }
            // SOURCE-4: "A bare return or body completion finishes the
            // source ... A valued return ... reject[s]": a source writes
            // its output with `yield` (SOURCE-1). The value is read for
            // what it reports itself.
            Term::Leave { value, .. } if self.modes.generating && self.env.anonymous.is_none() => {
                let value = value
                    .and_then(|v| node.child(v))
                    .map(|value| self.expression(&value, Some(&Type::Unknown)));
                if let Some(value) = &value {
                    self.results.diagnostics.emit(error(
                        Category::Phase,
                        codes::SOURCE_RETURN_VALUE,
                        value.at,
                        "a source writes its output with `yield`: its `return` takes no value"
                            .to_string(),
                        "SOURCE-4",
                    ));
                }
                self.flow.returned = true;
                Stmt::Return {
                    value,
                    at: node.at(),
                }
            }
            Term::Leave { value, .. } => {
                let value = value
                    .and_then(|v| node.child(v))
                    .map(|value| self.returned(&value));
                let at = node.at();
                // FN-7: "A value return yields an ordinary value." One
                // with nothing written yields none.
                // In a temporal function a `return` with no value "ends
                // the evaluation and publishes nothing itself".
                if let (None, Some(result)) = (&value, self.result_type())
                    && !open(result)
                    && (self.env.anonymous.is_some() || self.modes.hook.is_none())
                {
                    let report = bare_return(at, result);
                    self.results.diagnostics.emit(report);
                }
                // "`return value` [rejects] in a function that declares
                // no result."
                if let (Some(value), None) = (&value, self.result_type()) {
                    self.results.diagnostics.emit(error(
                        Category::Type,
                        codes::TYPE_MISMATCH,
                        value.at,
                        "this returns a value, and the function declares no result".to_string(),
                        "FN-7",
                    ));
                }
                // TIME-7: "a `return` with a value stands in neither
                // `start` nor `stop`."
                if let (Some(value), Some(hook @ (Hook::Start | Hook::Stop))) =
                    (&value, self.modes.hook)
                    && self.env.anonymous.is_none()
                {
                    self.out_lifecycle(
                        value.at,
                        format!(
                            "a `return` with a value publishes, and `{}` publishes nothing",
                            hook.as_str()
                        ),
                    );
                }
                // CTRL-14: "A `return value` in a branch of a temporal
                // `if` makes the graph's result that value while the
                // branch is selected and the continuation's otherwise".
                if value.is_some() && self.flow.temporal.is_some() {
                    self.flow.must_return = true;
                }
                // Preserve the existing check on a return from a dynamic
                // graph loop until CTRL-15's sequence check lands (#373).
                if self.flow.dynamic.is_some() {
                    self.results.diagnostics.emit(child_loop_return(at));
                }
                // CTRL-5: "Return targets the enclosing HGL function."
                self.flow.returned = true;
                Stmt::Return { value, at }
            }
            // A block or an `if` on a line of its own: its value, when
            // it has one, is dropped.
            Term::Iterate {
                kind: IterationKind::While,
                ..
            } => self.while_loop(node),
            Term::Iterate {
                kind: IterationKind::Each,
                ..
            } => self.for_loop(node),
            Term::Select {
                subject: Some(_), ..
            } => self.switch(node),
            _ => self.unread(node),
        }
    }

    /// A statement this pass does not read yet.
    pub(super) fn unread(&mut self, node: &SourceUse) -> Stmt {
        self.forget();
        self.flow.unsure = true;
        Stmt::Unread { at: node.at() }
    }

    /// FN-7: "A value return yields an ordinary value." EXPR-5: the
    /// result type is the type expected of it.
    fn returned(&mut self, node: &SourceUse) -> Expr {
        let result = self.result_type().cloned();
        // FN-16: a `return` to a `ref` result designates what it names.
        if let Some(result) = &result
            && self.env.anonymous.is_none()
            && self.env.signature.reference
            && self.modes.hook.is_some()
        {
            return self.designation(node, result);
        }
        // TIME-7: "A runtime return publishes to its result."
        if let Some(result) = &result
            && self.env.anonymous.is_none()
            && (self.modes.hook.is_some() || self.modes.generating)
        {
            return self.published(node, result, "the function's result").0;
        }
        if let Some(result) = &result {
            let value = self.expression(node, Some(result));
            self.fit_return(value, result)
        } else {
            // The return statement itself reports a value written in
            // a function with no result (FN-7).
            self.expression_in_flow(node, None, ValueUse::Discarded)
        }
    }

    fn fit_return(&mut self, value: Expr, result: &Type) -> Expr {
        let place = "the function's result";
        // A graph may already admit the provisional connection, while
        // a nullable result still decides how it reads the selected call.
        if self.modes.graph && matches!(result, Type::Nullable(_)) {
            self.record_result_read(&value, Some((result, place)));
        }
        // A projected field can be known nullable before its inferred
        // constructor arguments decide the payload. The graph instance
        // fits that result once the payload and category settle (EXPR-5).
        if self.modes.graph
            && self.modes.hook.is_none()
            && matches!(&value.ty, Type::Nullable(payload) if **payload == Type::Unknown)
            && self.category(&value) == ValueCategory::Unsettled
        {
            return value;
        }
        self.fit_input(value, result, place)
    }

    /// EXPR-3: "Initialization fixes a binding's value/connection
    /// category and type; an annotation checks that category rather
    /// than changing it ... An uninitialized typed var supplies no value
    /// or connection."
    pub(super) fn local(&mut self, node: &SourceUse) -> Stmt {
        let Term::Bind { binder } = node.term() else {
            return self.unread(node);
        };
        let Some(name) = &binder.name else {
            // The initializer is not read, but RUN-3 still places its forms.
            self.report_held_run_placement(node, false);
            return self.unread(node);
        };
        // `state` and `cache` are a node's (TIME-5, TIME-6): each is
        // assigned as a `var` is.
        let kind = match binder.policy {
            Policy::Var => LocalKind::Var,
            Policy::State => LocalKind::State,
            Policy::Cache => LocalKind::Cache,
            _ => LocalKind::Let,
        };
        // The annotation, read by the pass before this one.
        let annotation = binder
            .annotation
            .and_then(|v| node.child(v))
            .and_then(|part| {
                let ty = self.written_type_at(part.owner, part.used)?;
                if self.modes.graph && self.reject_connection_list_size(part.view()) {
                    return Some(Type::Unknown);
                }
                Some(self.project_pack_pass_type(&ty, part.at()))
            });
        let binds_child = annotation.is_none() && kind == LocalKind::Let && self.reads_children();
        let selections_before = self.results.selections().len();
        // ERR-7: "What it gives is bound with `let`".
        let binds_capture = annotation.is_none() && kind == LocalKind::Let;
        let value = binder.default.and_then(|v| node.child(v)).map(|value| {
            let initializer = Some(value.ungrouped().at());
            let binding = if binds_child {
                initializer
            } else {
                self.modes.binding_child
            };
            // FN-7: a local with no written type still takes an anonymous
            // function (#2445). One with a type takes a value of it.
            let holding_function = if annotation.is_none() {
                Some(value.ungrouped().at())
            } else {
                self.modes.holding_function
            };
            let holding_capture = initializer
                .filter(|_| binds_capture)
                .map(CapturePlace::Call);
            let value = self.with_position(
                |modes| &mut modes.binding_child,
                binding,
                |typer| {
                    typer.with_position(
                        |modes| &mut modes.holding_function,
                        holding_function,
                        |typer| {
                            typer.with_position(
                                |modes| &mut modes.holding_capture,
                                holding_capture,
                                |typer| typer.expression(&value, annotation.as_ref()),
                            )
                        },
                    )
                },
            );
            match &annotation {
                Some(annotation) => self.fit(value, annotation, "the type written for it"),
                None => value,
            }
        });
        // ERR-14: an inferred `let` captures the selected endpoint.
        // Its initializer evaluates the receiver and index, and every
        // read of the payload is represented at the consuming use.
        let child = binds_child
            .then(|| self.child_origin(value.as_ref()?))
            .flatten();
        let value = value.map(|value| {
            if child.is_some() {
                let (ty, at) = (Type::Endpoint(Box::new(value.ty.clone())), value.at);
                Expr {
                    kind: ExprKind::ChildEndpointOf(Box::new(value)),
                    ty,
                    at,
                    category: ValueCategory::Unsettled,
                    widened: false,
                }
            } else {
                value
            }
        });
        let ty = match (&annotation, &value) {
            (Some(annotation), _) => annotation.clone(),
            (None, Some(value)) => value.ty.clone(),
            (None, None) => Type::Unknown,
        };
        let at = Location::new(self.env.file, name.span);
        // CTRL-11: "A `var` whose type is written `T?` is null where it
        // is declared with no value ... it is assigned from there".
        let assigned = value.is_some() || matches!(ty, Type::Nullable(_));
        let local = self.declare(name.text.as_ref(), at, kind, ty, assigned);
        if annotation.is_none()
            && !self.env.signature.generics.is_empty()
            && self.env.instance().is_empty()
            && let Some(projected) = value
                .as_ref()
                .and_then(|value| self.provisional_type(value, selections_before))
        {
            self.flow.provisional_locals.insert(local, projected);
        }
        if annotation.is_none()
            && let Some(value) = value.as_ref().filter(|value| value.ty == Type::Unknown)
            && let Some(parameter) = self.untyped_parameter(value)
        {
            self.flow.untyped_locals.insert(local, parameter);
        }
        if let Some(origin) = child {
            self.flow.bound_children.insert(local, origin);
        }
        // TIME-8: a local a capability is bound to is that capability.
        if let Some(capability) = value.as_ref().and_then(|value| self.capability_of(value)) {
            self.flow.aliases.insert(local, capability);
        }
        if binds_capture
            && let Some(call) = value
                .as_ref()
                .and_then(|value| captured_binding(kind, value))
        {
            let output = captured_output(self.env.program, &self.flow.locals, call);
            self.flow.captures.insert(local, output);
        }
        // EXPR-3: "Initialization fixes a binding's value/connection
        // category".
        self.flow.locals[local].category = match &value {
            Some(value) if self.modes.graph => self.category(value),
            // A `var` of a graph declared with no value: its first
            // assignment says what it is.
            None if self.modes.graph => ValueCategory::Unsettled,
            _ => ValueCategory::Value,
        };
        if kind == LocalKind::Let
            && let Some(value) = &value
        {
            self.remember_immediate_local(local, value);
        }
        Stmt::Declare { local, value }
    }

    /// EXPR-3: "`let` is immutable; `var` may be assigned within the
    /// same category/type ... A compound assignment reads its existing
    /// target."
    fn assignment(&mut self, node: &SourceUse) -> Stmt {
        let (Some(place), Some(stored)) =
            (node.operand(Operand::Place), node.operand(Operand::Value))
        else {
            return self.unread(node);
        };
        // NATIVE-6: "None is assigned." A property of a native type is
        // read-only, a capability's among them (TIME-8).
        if self.assigned_property(&place) {
            return self.unread(node);
        }
        // EXPR-15: the compound update shares its left input with the
        // store's place. Read that place once and take only the right input.
        let (value, operator, operator_at) = if stored.site() == node.site()
            && let Term::Apply {
                head: Head::Identity(CoreName::Binary(op)),
                ..
            } = stored.term()
        {
            let Some(value) = stored.operand(Operand::Right) else {
                return self.unread(node);
            };
            let at = super::symbols::symbol_span(&stored)
                .map_or(node.at(), |span| Location::new(self.env.file, span));
            (value, Some(*op), at)
        } else {
            (stored, None, node.at())
        };
        if place.projection() {
            return self.place_assignment(node, &place, &value, operator, operator_at);
        }
        let local = place.is_name().then(|| self.source_local(&place)).flatten();
        let Some(local) = local else {
            // EXPR-3: "`let` is immutable; `var` may be assigned"; a
            // constant is no `var`, and a compound assignment is an
            // assignment too (EXPR-18, UNIT-13, GEN-20).
            if let Some((declaration, ty)) = self.module_constant(&place) {
                self.results.diagnostics.emit(
                    error(
                        Category::Name,
                        codes::BINDING_IMMUTABLE,
                        place.at(),
                        format!(
                            "`{}` is a constant and cannot be assigned: only a `var` can",
                            place.text()
                        ),
                        "EXPR-3",
                    )
                    .with_related(declaration.at, "declared here"),
                );
                // The value is still read, against the constant's type,
                // for what it reports itself (UNIT-13, TYPE-14).
                self.expression(&value, ty);
            }
            return self.unread(node);
        };
        let at = node.at();
        // EXPR-15: a later check of the graph reports the place.
        self.retain_read(super::Read::Assignment, at, node.view());
        let target = self.flow.locals[local].ty.clone();
        // TIME-7: "`inject out` exposes that same result for reads,
        // assignment, and admitted piecewise mutation ... `out` is read
        // in a `when` and in `stop`, and written only in a `when`".
        let is_out = Some(local) == self.flow.out;
        let out_of_phase = is_out && matches!(self.modes.hook, Some(Hook::Start | Hook::Stop));
        if let Some(hook @ (Hook::Start | Hook::Stop)) = self.modes.hook
            && is_out
        {
            self.out_lifecycle(
                place.at(),
                format!(
                    "`out` is written only in a `when`, and this is `{}`",
                    hook.as_str()
                ),
            );
        }
        if !is_out
            && !matches!(
                self.flow.locals[local].kind,
                LocalKind::Var | LocalKind::State | LocalKind::Cache
            )
        {
            self.results.diagnostics.emit(
                error(
                    Category::Name,
                    codes::BINDING_IMMUTABLE,
                    place.at(),
                    format!(
                        "`{}` is {} and cannot be assigned: only a `var` can",
                        self.flow.locals[local].name,
                        self.flow.locals[local].kind.describe()
                    ),
                    "EXPR-3",
                )
                .with_related(self.flow.locals[local].at, "declared here"),
            );
            // The value is still read, for what it reports itself.
            let value = self.expression(&value, Some(&target));
            return Stmt::Assign {
                local,
                operator,
                value,
                at,
            };
        }
        // EXPR-18: "Elsewhere than in a `when` it rejects, as a write of
        // `out` does (`out.lifecycle`, TIME-7), and so does one on `out`
        // of a `ref` result, which takes a designation and no value
        // (`binding.immutable`, FN-16)." The place is named and not
        // read, so one use draws one rejection.
        if is_out && operator.is_some() {
            if out_of_phase {
                let value = self.expression(&value, Some(&target));
                return Stmt::Assign {
                    local,
                    operator,
                    value,
                    at,
                };
            }
            if self.env.signature.reference {
                self.results.diagnostics.emit(
                    error(
                        Category::Name,
                        codes::BINDING_IMMUTABLE,
                        place.at(),
                        "`out` of a `ref` result takes a designation and no value, so a compound \
                         assignment does not read and write it"
                            .to_string(),
                        "FN-16",
                    )
                    .with_note("`out = items[idx]` or `return items[idx]` designates an endpoint"),
                );
                let value = self.expression(&value, Some(&target));
                return Stmt::Assign {
                    local,
                    operator,
                    value,
                    at,
                };
            }
        }
        let value = match operator {
            // FN-16, proposed: "`out = items[idx]` designates as `return
            // items[idx]` does".
            None if is_out && self.env.signature.reference => self.designation(&value, &target),
            // TIME-7: an assignment to `out` publishes to the result.
            None if is_out => self.published(&value, &target, "the node's result").0,
            None => {
                let value = self.expression(&value, Some(&target));
                self.fit(value, &target, "the type of the `var`")
            }
            Some(operator) => {
                // `name += value` assigns what `name + value` is: the
                // target is the left operand, and is read.
                let left = self.read_local(local, &place);
                let left = Given::read(0, place.clone(), left);
                let right = self.operand(1, value.clone());
                let identity = self.symbol_operator(operator.identity(), operator_at);
                // What the sum is given to says what it is to be.
                let (kind, result) = self.symbol(
                    (operator, operator_at),
                    identity,
                    (left, right),
                    (Vec::new(), false, false),
                    Some(&target),
                );
                // What the operator gives is given to the `var`, in the
                // form the place takes (ERR-15).
                let given = Expr {
                    kind,
                    ty: result,
                    at: value.at(),
                    category: ValueCategory::Unsettled,
                    widened: false,
                };
                let mut given = self.fit(given, &target, "the type of the `var`");
                given.at = at;
                given
            }
        };
        self.flow.assigned[local] = true;
        // Keep the existing checks for dynamic graph loops until the
        // compiler can reject their sequence under CTRL-15 (#373).
        if self.flow.dynamic.is_some_and(|outside| local < outside) {
            self.results
                .diagnostics
                .emit(child_loop_write(&self.flow.locals[local], place.at()));
        } else if self.modes.graph {
            let given = (self.category(&value), value.at);
            self.assigned_category(local, given, false);
        }
        // TIME-8: a `var` a capability is assigned to is that
        // capability from there.
        if operator.is_none()
            && let Some(capability) = self.capability_of(&value)
        {
            self.flow.aliases.insert(local, capability);
        }
        Stmt::Assign {
            local,
            operator,
            value,
            at,
        }
    }

    /// `point.x = 1`, `row[0] += 1`, `book["a"] = 1`: an assignment to
    /// a place inside a value.
    ///
    /// EXPR-3: "An assignment may name a place inside a value, at any
    /// depth ... The place's root is a `var`, a `state`, a `cache`, or,
    /// in a `when`, `out` (TIME-7). A `let`, a parameter, and an
    /// iteration binding are read-only all the way down. The value is
    /// of the field's type; of a list's element type, under an `i64`
    /// index; of a dictionary's value type, under a key of its key
    /// type; or of a tuple's position, under a constant index ... A set
    /// has no place to assign. A compound assignment reads the place
    /// first".
    ///
    /// The place is read as the expression it is: what a field or an
    /// element is said to be where it is read is what it takes where
    /// it is assigned, and a set, which has no element to read, has
    /// none to assign.
    ///
    /// EXPR-15: "In a graph, an assignment into a place of a `var` is
    /// copy on write ... `point.x = price` rebinds `point` to a new
    /// connection, which is `point` with its `x` from `price` ... The
    /// place, the type of its value, and a compound assignment are as
    /// EXPR-3 has them." So it is read as any other, and is then an
    /// assignment to the `var`: held to the `var`'s category, and to
    /// what a loop or a branch selected at runtime admits (CTRL-14,
    /// CTRL-15).
    fn place_assignment(
        &mut self,
        node: &SourceUse,
        place: &SourceUse,
        value: &SourceUse,
        operator: Option<BinaryOperator>,
        operator_at: Location,
    ) -> Stmt {
        // "place = IDENTIFIER, { index_suffix | member_suffix }": the
        // root is the name the chain begins with.
        let mut root = place.clone();
        while root.projection() {
            let Some(base) = root.operand(Operand::Base) else {
                return self.unread(node);
            };
            root = base;
        }
        let local = root.is_name().then(|| self.source_local(&root)).flatten();
        let Some(local) = local else {
            // EXPR-3: "A `let`, a parameter, and an iteration binding
            // are read-only all the way down"; UNIT-13: so is a module
            // constant, which is no `var` either.
            if let Some((declaration, _)) = self.module_constant(&root) {
                let target = self.expression(place, None);
                self.retract_unproven_reads(&target);
                self.results.diagnostics.emit(
                    error(
                        Category::Name,
                        codes::BINDING_IMMUTABLE,
                        place.at(),
                        format!(
                            "`{}` is a constant and is read-only all the way down: no field or \
                             element of it is assigned",
                            root.text()
                        ),
                        "EXPR-3",
                    )
                    .with_related(declaration.at, "declared here")
                    .with_note("copy it to a `var`, and assign into that"),
                );
                // The value is still read, for what it reports itself.
                let value = self.expression(value, Some(&target.ty));
                return Stmt::AssignPlace {
                    place: target,
                    operator,
                    value,
                    at: node.at(),
                };
            }
            return self.unread(node);
        };
        let at = node.at();
        // TIME-7: "`out` is read in a `when` and in `stop`, and written
        // only in a `when`". In `start` reading the place reports it.
        let is_out = Some(local) == self.flow.out;
        if is_out && self.modes.hook == Some(Hook::Stop) {
            self.out_lifecycle(
                place.at(),
                "`out` is written only in a `when`, and this is `stop`".to_string(),
            );
        }
        // FN-16: "A `ref` result designates one endpoint whole: an
        // assignment to a part of its `out`, `out.bid = x` or `out[0] =
        // x`, rejects. Proposed: that assignment rejects with the code
        // `binding.immutable`." The place is named and not read: `out`
        // of a `ref` result is an endpoint, and a read of it is
        // `ref.read`, which is not reported again here (ERR-9). `stop`
        // and `start` write no `out` at all (`out.lifecycle`).
        if is_out && self.env.signature.reference && self.modes.hook == Some(Hook::When) {
            self.results.diagnostics.emit(
                error(
                    Category::Name,
                    codes::BINDING_IMMUTABLE,
                    place.at(),
                    "`out` of a `ref` result designates one endpoint whole, and no part of it \
                     is assigned"
                        .to_string(),
                    "FN-16",
                )
                .with_note("`out = items[idx]` or `return items[idx]` designates an endpoint"),
            );
            let naming = Some(root.at());
            let target = self.with_position(
                |modes| &mut modes.naming,
                naming,
                |typer| typer.expression(place, None),
            );
            // The value is still read, for what it reports itself.
            let value = self.expression(value, Some(&target.ty));
            return Stmt::AssignPlace {
                place: target,
                operator,
                value,
                at,
            };
        }
        let writable = is_out
            || matches!(
                self.flow.locals[local].kind,
                LocalKind::Var | LocalKind::State | LocalKind::Cache
            );
        // TIME-7, TYPE-11: a window that is a part of `out` is named here,
        // and not read as the list it holds. A compound assignment reads it.
        let mut target = if is_out && operator.is_none() {
            self.with_position(
                |modes| &mut modes.naming,
                Some(place.at()),
                |typer| typer.expression(place, None),
            )
        } else {
            self.expression(place, None)
        };
        // TYPE-14, TYPE-16: the `?` of a window's field marks that it may be
        // left out, and is no part of what is published.
        if is_out && matches!(target.ty.omission_removed(), Type::RollingWindow { .. }) {
            target.ty = target.ty.omission_removed().clone();
        }
        // A hook reads `out` of an atomic as its whole V (`read_local`);
        // as the root of a place it is the atomic it is declared, a part
        // that publishes whole (TYPE-9).
        if is_out {
            root_as_declared(&mut target, &self.flow.locals);
        }
        // TYPE-11: "A node publishes a V to a window, an arrival, and
        // nothing else", so no value a window in `out` holds is assigned.
        // `stop` writes no `out` at all, which is reported above.
        if is_out && self.modes.hook == Some(Hook::When) && self.inside_a_window(&target) {
            self.results.diagnostics.emit(
                error(
                    Category::Name,
                    codes::BINDING_IMMUTABLE,
                    place.at(),
                    "this is inside a window of `out`, which takes a value that arrives and \
                     nothing else: no value it holds is assigned"
                        .to_string(),
                    "TYPE-11",
                )
                .with_note("assign the value that arrives to the window itself"),
            );
            // The value is still read, for what it reports itself.
            let value = self.expression(value, Some(&target.ty));
            return Stmt::AssignPlace {
                place: target,
                operator,
                value,
                at,
            };
        }
        // NATIVE-6: "None is assigned." TYPE-16: a delta that is a type
        // of its own "has properties, none is assigned". Each is
        // read-only wherever the value is reached from:
        // `items[0].size`.
        if let Some((what, rule)) = Self::read_only_inside(&target) {
            self.retract_unproven_reads(&target);
            self.results.diagnostics.emit(error(
                Category::Name,
                codes::BINDING_IMMUTABLE,
                place.at(),
                format!("this is a property of {what}, and a property is read and not assigned"),
                rule,
            ));
            let value = self.expression(value, Some(&target.ty));
            return Stmt::AssignPlace {
                place: target,
                operator,
                value,
                at,
            };
        }
        if !writable {
            self.results.diagnostics.emit(
                error(
                    Category::Name,
                    codes::BINDING_IMMUTABLE,
                    place.at(),
                    format!(
                        "`{}` is {} and is read-only all the way down: no field or element \
                         of it is assigned",
                        self.flow.locals[local].name,
                        self.flow.locals[local].kind.describe()
                    ),
                    "EXPR-3",
                )
                .with_related(self.flow.locals[local].at, "declared here")
                .with_note("copy it to a `var`, and assign into that"),
            );
            // The value is still read, for what it reports itself.
            let value = self.expression(value, Some(&target.ty));
            return Stmt::AssignPlace {
                place: target,
                operator,
                value,
                at,
            };
        }
        let value = match operator {
            // TIME-7: such a window takes what a window result takes.
            None if is_out && matches!(target.ty, Type::RollingWindow { .. }) => {
                self.published(value, &target.ty, "the place").0
            }
            None => {
                let value = self.expression(value, Some(&target.ty));
                self.fit(value, &target.ty, "the type of the place")
            }
            Some(operator) => {
                // `place += value` assigns what `place + value` is: the
                // place is the left operand, and has been read.
                let left = Given::read(0, place.clone(), target.clone());
                let right = self.operand(1, value.clone());
                let identity = self.symbol_operator(operator.identity(), operator_at);
                let (kind, result) = self.symbol(
                    (operator, operator_at),
                    identity,
                    (left, right),
                    (Vec::new(), false, false),
                    Some(&target.ty),
                );
                let given = Expr {
                    kind,
                    ty: result,
                    at: value.at(),
                    category: ValueCategory::Unsettled,
                    widened: false,
                };
                let mut given = self.fit(given, &target.ty, "the type of the place");
                given.at = at;
                given
            }
        };
        // EXPR-15: in a graph this assignment rebinds the `var`.
        // The dynamic-loop check is retained until the compiler checks
        // the sequence as CTRL-15 requires (#373).
        if self.modes.graph && self.flow.dynamic.is_some_and(|outside| local < outside) {
            self.results
                .diagnostics
                .emit(child_loop_write(&self.flow.locals[local], place.at()));
        } else if self.modes.graph {
            // What the `var` becomes turns on the value and on every
            // index of the place: `row[index] = 3.0` with `index` a
            // connection selects the element as the graph runs.
            let given = place_assignment_category(&target, &value, |part| self.category(part));
            self.assigned_category(local, given, true);
        }
        Stmt::AssignPlace {
            place: target,
            operator,
            value,
            at,
        }
    }

    /// What a place reaches into that takes no assignment, and the rule
    /// that says so: a native value, whose properties are read-only
    /// (NATIVE-6), or a delta that is a type of its own (TYPE-16). The
    /// place is a property of one or something inside one, however the
    /// value is reached: `items[0].size`, with `items` a list of a
    /// native type, is one. ERR-4: "`.context` is a read-only nullable
    /// record": an error's context and its parts are read-only too.
    /// IDX-5: an `error`'s fields are read-only (GEN-20).
    pub(super) fn read_only_inside(place: &Expr) -> Option<(String, &'static str)> {
        let mut at = place;
        loop {
            match &at.kind {
                // GEN-20: `.value` and `.error` of a result or a capture
                // are read-only whatever holds the result.
                ExprKind::Payload { .. } | ExprKind::Captured { .. } => {
                    return Some(("a `result` or a capture".to_string(), "GEN-20"));
                }
                ExprKind::ErrorPart { part, .. } => {
                    return match part {
                        ErrorPart::Context => Some(("`error`".to_string(), "ERR-4")),
                        ErrorPart::Node | ErrorPart::Phase | ErrorPart::EvaluationTime => {
                            Some(("an error's context".to_string(), "ERR-4"))
                        }
                        ErrorPart::Message | ErrorPart::Code => {
                            Some(("an `error`".to_string(), "ERR-4"))
                        }
                    };
                }
                ExprKind::Field { base, .. } | ExprKind::Index { base, .. } => {
                    match &base.ty {
                        Type::Named {
                            kind: NamedKind::Native,
                            ..
                        } => return Some((format!("`{}`, a native type", base.ty), "NATIVE-6")),
                        Type::Delta(_) => {
                            return Some((format!("`{}`, a delta", base.ty), "TYPE-16"));
                        }
                        _ => {}
                    }
                    at = base;
                }
                // The implicit read of a nullable base is no new place.
                ExprKind::NullRead { value, .. } => at = value,
                _ => return None,
            }
        }
    }

    /// The expression a place is a part of, one step toward its root:
    /// the base of a field, an index or a part of an error, the result
    /// or capture a payload is read of, or what an implicit read reads.
    /// `None` at the root.
    fn place_base(place: &Expr) -> Option<&Expr> {
        match &place.kind {
            ExprKind::Field { base, .. }
            | ExprKind::Index { base, .. }
            | ExprKind::ErrorPart { base, .. }
            | ExprKind::Payload { result: base, .. }
            | ExprKind::Captured { capture: base, .. } => Some(base),
            ExprKind::NullRead { value, .. } => Some(value),
            // ERR-15: a result read where its T is expected is no new
            // place either, whether it is raised or becomes a null.
            ExprKind::Raised { result, .. } | ExprKind::OrNull { result, .. } => Some(result),
            _ => None,
        }
    }

    /// True where `place` is a part of what a window holds, at any depth:
    /// `out.prices[0]`, and not `out.prices`, for a window `prices`.
    fn inside_a_window(&self, place: &Expr) -> bool {
        let mut at = place;
        while let Some(base) = Self::place_base(at) {
            if self.window_read(base) {
                return true;
            }
            at = base;
        }
        false
    }

    /// The root of a place, read through the parts of an error, the
    /// payload of a result or a capture and a nullable read as well as
    /// fields and indices: `f` of `f.message`, `s` of `s.error.message`
    /// (ERR-4, GEN-20). A call is its own root: what it gives is no
    /// place.
    pub(super) fn root_through_parts(place: &Expr) -> &Expr {
        let mut root = place;
        while let Some(base) = Self::place_base(root) {
            root = base;
        }
        root
    }

    /// GEN-20: a place through `.value` or `.error` of a result is
    /// read-only and reads nothing, so it is reported once, as
    /// `binding.immutable`, and the guard's report
    /// (`result.required_variant`) for each such payload along the place
    /// is taken back. A read in an index expression of the place is not
    /// along it and keeps its report.
    pub(super) fn retract_unproven_reads(&mut self, place: &Expr) {
        let mut payloads = Vec::new();
        let mut along = place;
        loop {
            if matches!(along.kind, ExprKind::Payload { .. }) {
                payloads.push(along.at);
            }
            match Self::place_base(along) {
                Some(base) => along = base,
                None => break,
            }
        }
        if payloads.is_empty() {
            return;
        }
        let diagnostics = &mut self.results.diagnostics;
        let mut index = diagnostics.len();
        while index > 0 {
            index -= 1;
            let report = &diagnostics.as_slice()[index];
            let along_the_place = payloads.iter().any(|payload| {
                report.primary.file == payload.file
                    && report.primary.span.start >= payload.span.start
                    && report.primary.span.end == payload.span.end
            });
            if along_the_place
                && report.code == hgl_diagnostics::Code::Catalogued(codes::RESULT_REQUIRED_VARIANT)
            {
                diagnostics.remove(index);
            }
        }
    }

    /// Reports an assignment whose place is a property of a native
    /// type: `clock.evaluation_time = value` (NATIVE-6, TIME-8). True
    /// when it is one.
    ///
    /// Places inside a value are not read yet, so this looks at the one
    /// form it can judge without reading: `name.property`, where the
    /// name is a local of a native type, or a capability, which is of
    /// one whether or not core has declared it.
    fn assigned_property(&mut self, place: &SourceUse) -> bool {
        if !place.direct()
            || !matches!(
                place.term(),
                Term::Apply {
                    head: Head::Identity(CoreName::GetAttr),
                    ..
                }
            )
        {
            return false;
        }
        // A place begins with a name: `place = IDENTIFIER, { index_suffix
        // | member_suffix }`.
        let Some(base) = place.operand(Operand::Base) else {
            return false;
        };
        let Some(local) = base.is_name().then(|| self.source_local(&base)).flatten() else {
            return false;
        };
        let native = match &self.flow.locals[local].ty {
            Type::Named {
                module,
                declaration,
                ..
            } => {
                self.env.program.modules[*module].declarations[*declaration].kind
                    == DeclarationKind::NativeType
            }
            _ => false,
        };
        if !native && !self.is_capability(local) {
            return false;
        }
        let property = place.tokens().last();
        self.results.diagnostics.emit(
            error(
                Category::Name,
                codes::BINDING_IMMUTABLE,
                place.at(),
                format!(
                    "`{}.{}` is a property of a native type, and a property is read and \
                     not assigned",
                    self.flow.locals[local].name,
                    property.as_ref().map_or("", |name| name.text.as_ref())
                ),
                "NATIVE-6",
            )
            .with_related(self.flow.locals[local].at, "declared here"),
        );
        true
    }
}

/// The existing CTRL-15 restriction on writing an outer binding from a child.
pub(super) fn child_loop_write(binding: &Local, at: Location) -> Diagnostic {
    local_error(
        Category::Phase,
        codes::local::LOOP_CARRIED,
        at,
        format!(
            "`{}` is declared outside this loop, which makes one child for each member: \
             nothing is carried from one child to the next",
            binding.name
        ),
        "CTRL-15",
    )
    .with_related(binding.at, "declared here")
}

/// The existing CTRL-15 restriction on returning from a child loop.
pub(super) fn child_loop_return(at: Location) -> Diagnostic {
    local_error(
        Category::Phase,
        codes::local::LOOP_CARRIED,
        at,
        "this loop makes one child for each member, and a child does not return from the graph"
            .to_string(),
        "CTRL-15",
    )
}

/// The place `place` with its root, a local, of the type the local is
/// declared with, and not of the type a hook reads it as: an atomic's
/// V (TYPE-9), or the type under a `?` that marks omission (TYPE-14).
fn root_as_declared(place: &mut Expr, locals: &[Local]) {
    if let ExprKind::Local(local) | ExprKind::Narrowed(local) = place.kind {
        place.ty = locals[local].ty.clone();
        return;
    }
    if let ExprKind::Field { base, .. } | ExprKind::Index { base, .. } = &mut place.kind {
        root_as_declared(base, locals);
    }
}

/// The value and all indices can turn a place assignment into a connection.
pub(super) fn place_assignment_category(
    place: &Expr,
    value: &Expr,
    category: impl Fn(&Expr) -> ValueCategory,
) -> (ValueCategory, Location) {
    use ValueCategory::{Connection, Unsettled, Value};
    let mut parts = vec![value];
    place_indices(place, &mut parts);
    let mut given = (Value, value.at);
    for part in parts {
        match category(part) {
            Connection => return (Connection, part.at),
            Unsettled if given.0 == Value => given = (Unsettled, part.at),
            _ => {}
        }
    }
    given
}

/// Adds to `indices` each index of the place `place`, from the
/// outermost in: the `i` and the `j` of `rows[i].cells[j]`.
fn place_indices<'e>(place: &'e Expr, indices: &mut Vec<&'e Expr>) {
    match &place.kind {
        ExprKind::Index { base, index } => {
            indices.push(index);
            place_indices(base, indices);
        }
        ExprKind::Field { base, .. } => place_indices(base, indices),
        _ => {}
    }
}

impl SourceUse {
    /// EXPR-3: a member or index written directly as a place.
    pub(super) fn projection(&self) -> bool {
        self.direct()
            && matches!(
                self.term(),
                Term::Apply {
                    head: Head::Identity(CoreName::GetAttr | CoreName::GetItem),
                    ..
                }
            )
            && !self.implied()
    }
}

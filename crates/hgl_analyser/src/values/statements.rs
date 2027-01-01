//! A function's body and its statements: `let`, `var`, an assignment to
//! a local or to a place inside a value, and `return` (FN-7, EXPR-3).
//! Part of the typing pass ([`super`]); `if`, the loops and `switch` are
//! read in [`super::control`].

use std::cell::RefCell;
use std::rc::Rc;

use super::SourceUse;
use crate::body::{
    Slot, Term, Use,
    terms::{CoreName, Head, IterationKind, Operand, Policy, Primitive},
};
use crate::values::call_terms::GivenTerms;
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location};

use super::Typer;
use super::candidates::{Given, Selecting};
use super::control::{Outcome, ValueUse};
use super::env::{BodyKind, Env, InstanceInputs};
use super::fit::{NullReturns, may_be_float, null_alone, null_site, only_returns, widen_tail};
use super::fit::{accepts_float, is_integer_literal, null_context, nullable, whole};
use super::graph_instance::GraphReturnCheck;
use super::held::{boxed_trace, held_type, ordinary_place, trace_result, trace_type};
use super::lifting::{captured_binding, captured_output, fill_type};
use super::modes::{CapturePlace, Modes};
use super::operands::written_null;
use crate::hir::{
    BinaryOperator, Body, Expr, ExprKind, Hook, Local, LocalId, Node, NodeMut, Stmt, ValueCategory,
    walk_statement_nodes, walk_statement_nodes_mut,
};
use crate::program::{Binding, DeclarationKind, Injectable, LocalKind, OperatorRef, Program};
use crate::program_tables::Entry;
use crate::types::Type;
use crate::{codes, error};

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

/// FN-7: true when a declared result must be given on every path. An
/// unknown one says nothing (ERR-9). `any` must be given like any other
/// type: that its typing is left to a later pass (TYPE-8) does not make
/// the value optional.
pub(super) fn required(result: &Type) -> bool {
    !matches!(result, Type::Unknown)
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

/// The `return` of a null the nullable `ty` gives a type.
fn null_return(mut value: Expr, ty: &Type) -> Stmt {
    let at = value.at;
    value.ty = ty.clone();
    Stmt::Return {
        value: Some(value),
        at,
    }
}

/// GEN-2, FN-17c: gives each `return` of `body` that is written as a tuple
/// the types its entries have, where its place left them unknown. A tuple
/// takes the type of its place as it is (EXPR-8), and so keeps its holes.
fn fill_returned_tuples(typer: &mut Typer<'_>, body: &mut [Stmt]) {
    fn filled(typer: &mut Typer<'_>, value: &mut Expr) {
        if whole(&value.ty) {
            return;
        }
        let own = match &mut value.kind {
            ExprKind::Block {
                value: Some(tail), ..
            } => {
                filled(typer, tail);
                tail.ty.clone()
            }
            ExprKind::Tuple(entries) => {
                for entry in &mut *entries {
                    filled(typer, entry);
                }
                Type::Tuple(entries.iter().map(|entry| entry.ty.clone()).collect())
            }
            // CTRL-10: compare the filled arms before using their type
            // as evidence for another return. A returning arm has no tail.
            ExprKind::If {
                then,
                otherwise: Some(other),
                ..
            } => {
                filled(typer, then);
                filled(typer, other);
                if only_returns(then) {
                    other.ty.clone()
                } else if only_returns(other) {
                    then.ty.clone()
                } else if matches!(then.ty, Type::Tuple(_)) && matches!(other.ty, Type::Tuple(_)) {
                    typer.one_type(then, other)
                } else {
                    return;
                }
            }
            _ => return,
        };
        fill_type(&mut value.ty, own);
    }
    walk_statement_nodes_mut(body, &mut |node| {
        if let NodeMut::Statement(Stmt::Return {
            value: Some(value), ..
        }) = node
        {
            filled(typer, value);
        }
    });
}

/// Gives each `return` of `body` the nullable `ty` they settle on: a null
/// is of that type, and a value of its payload is widened to it (EXPR-5).
fn widen_returns(program: &Program, body: &mut [Stmt], ty: &Type) {
    fn typed(value: &mut Expr, ty: &Type) {
        match &mut value.kind {
            // A branch that returns gives no value, whatever follows the
            // `return` (CTRL-5).
            ExprKind::Block { value: None, .. } | ExprKind::Block { returns: true, .. } => return,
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
            if null_alone(value).is_some() {
                typed(value, ty);
            } else {
                widen_tail(program, value, ty);
            }
        }
    });
}

impl<'a> Typer<'a> {
    /// Reads a body after the lexical parameter and application checks.
    pub(super) fn read(
        env: Env<'a>,
        selecting: &'a RefCell<Vec<Selecting>>,
        diagnostics: &'a mut Diagnostics,
    ) -> Typer<'a> {
        let mut typer = Self::from_env(
            Env {
                body: BodyKind::Ordinary,
                inputs: InstanceInputs::default(),
                ..env.clone()
            },
            selecting,
            diagnostics,
        );
        typer.prepare_body();
        // Header checks use the lexical types. The body gets its fixed inputs afterwards.
        typer.env = Rc::new(env);
        typer
    }

    /// Declares lexical parameters and checks the header before reading the body.
    pub(super) fn prepare_body(&mut self) {
        for parameter in &self.env.signature.parameters {
            // What a pack holds is for the pass that reads calls.
            let ty = match parameter.pack {
                Some(_) => Type::Unknown,
                None => parameter.ty.without_declared_key(),
            };
            // FN-15: "In the function the parameter is a `var`, whose
            // first value is the place's".
            let kind = if parameter.var {
                LocalKind::Var
            } else {
                LocalKind::Parameter
            };
            self.declare(&parameter.name, parameter.at, kind, ty, true);
        }
        self.bind_required();
        self.applications();
    }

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
        self.modes.enter_graph();
        for (local, parameter) in self.env.signature.parameters.iter().enumerate() {
            let category = if parameter.constant || matches!(parameter.ty, Type::Function(_)) {
                ValueCategory::Value
            } else {
                ValueCategory::Connection
            };
            self.flow.settle_category(local, category);
        }
        let mut body = self.function_body();
        if let (Some(body), true) = (&mut body, self.serving().is_some()) {
            let program = self.env.program;
            super::member_captures::bind_captured(body, &|body, composition| {
                super::record(program, body, composition);
            });
        }
        // CTRL-6: a tail that returns if its switches cover their enums
        // or both values of a `bool` is judged where an instance settles
        // their selectors.
        let check_return = body
            .as_ref()
            .filter(|_| {
                self.env.signature.result.as_ref().is_some_and(required)
                    && !self.flow.returned()
                    && !self.flow.unsure()
            })
            .and_then(|body| self.returning_statement(body.statements.last()))
            .map(|switches| GraphReturnCheck(switches.to_vec()));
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
        self.name_pack_tests(&body, |typer, body| {
            typer.check_body(body, result.as_ref(), at, &name);
        });
        let (statements, _) = self.check_body(&body, result.as_ref(), at, &name)?;
        Some(Body {
            locals: self.flow.take_locals(),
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
        // FN-17c: once the returns give an anonymous function a result,
        // its paths have the same coverage check as a written result.
        let given = match result {
            Some(result) if self.env.anonymous.is_some() && !whole(result) => {
                self.given_result(&mut statements, null_end, result, at)
            }
            _ => result.cloned(),
        };
        // FN-7: "A `const fn` that declares a result ends every path in
        // `return value` or in its body's value". A graph's body does
        // too, in a branch selected at runtime (CTRL-14) or not
        // (hgl_spec#61: "a path that ends with no value is
        // `return.missing`"). A tail that waits for a switch's selector
        // is judged in the instance: a graph's by its own check
        // (`Typer::graph`), any other as the instance reads its body
        // again (GEN-7, I3).
        let expected = match result {
            Some(Type::Unknown | Type::Hole) => given.as_ref(),
            _ => result,
        };
        if let Some(result) = expected
            && required(result)
            && !self.flow.returned()
            && !self.flow.unsure()
        {
            if self.returning_statement(statements.last()).is_none() {
                self.results
                    .diagnostics
                    .emit(missing_return(at, name, result));
            } else if self.env.anonymous.is_some() || !self.modes.graph() {
                self.defer_use(body, Entry::ResultUse, body.at());
            }
        }
        Some((statements, given))
    }

    /// The result an anonymous function gives, where its place leaves
    /// `result` unknown in whole or in part: "the type of its value ...
    /// or none where the body gives no value" (FN-17c). The `return`s of
    /// its `body`, just read, settle on one type.
    ///
    /// CTRL-10: a null among them "makes it `T?`", and takes no part in
    /// what T is; nulls alone have no type (TYPE-14).
    ///
    /// FN-7, FN-17c: a body that gives a value on one path gives one on
    /// every path: an end it can reach rejects, and in value code a
    /// `return` with none rejects too; in a graph a bare `return` is
    /// accepted and publishes nothing while selected (CTRL-14). An end
    /// that is null (`null_end`) is a value where the result is a `T?`,
    /// as where that is written.
    fn given_result(
        &mut self,
        body: &mut [Stmt],
        null_end: bool,
        result: &Type,
        at: Location,
    ) -> Option<Type> {
        fill_returned_tuples(self, body);
        let mut given: Option<Expr> = None;
        let mut bare = Vec::new();
        let mut nulls = NullReturns::default();
        walk_statement_nodes(body, &mut |node| {
            let Node::Statement(Stmt::Return { value, at }) = node else {
                return;
            };
            let Some(value) = value else {
                bare.push(*at);
                return;
            };
            if nulls.record(value) {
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
            // EXPR-5: an integer literal takes the type of a later `f64`,
            // and an `i64` does not. The value that settles the type stands
            // for both, so that the order of the returns does not matter.
            if may_be_float(earlier) && !may_be_float(&value) {
                value.ty = earlier.ty.clone();
                *earlier = value;
            }
        });
        let null = nulls.site();
        if let Some(null) = null {
            match &mut given {
                Some(given) => {
                    given.ty = nullable(given.ty.clone());
                    if whole(&given.ty) {
                        widen_returns(self.env.program, body, &given.ty);
                    }
                }
                None => {
                    self.results.diagnostics.emit(null_context(null));
                }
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
            self.flow.record_return();
        }
        // A result known at all was checked as the body was read.
        if !required(result) && required(&given.ty) && self.returns_values() {
            for at in bare {
                self.results.diagnostics.emit(bare_return(at, &given.ty));
            }
        }
        Some(given.ty)
    }

    /// FN-7: whether each `return` of the body being read gives a value, as
    /// value code's does. A direct call that a graph does not compose, in its
    /// condition or a compile-time constant, is a `const fn` there too.
    fn returns_values(&self) -> bool {
        !self.modes.graph()
            || !self.modes.type_query()
                && self
                    .anonymous_flow
                    .as_ref()
                    .is_some_and(|scope| scope.direct_only)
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
        let reported = self.results.diagnostics.len();
        let (value, outcome) = self.flow(node, Some(result), value_use);
        let null_end = matches!(outcome, Outcome::Null);
        let last = match outcome {
            Outcome::Value(_) => {
                self.check_return_context(node, &value, result, reported);
                let value = self.fit_return(value, result);
                self.flow.record_return();
                Stmt::Return {
                    value: Some(value),
                    at,
                }
            }
            // A null written there is one of the `return`s that settle
            // the result ([`Typer::given_result`]).
            Outcome::Null
                if value_use == ValueUse::Inferred && null_site(&value, false).is_some() =>
            {
                self.flow.record_return();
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
                self.flow.record_return();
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
        if !self.bind_let_pack(node, statements) && !self.bind_let_input(node) {
            let statement = self.statement(node);
            if !self.holds_fitted_entry(&statement) {
                statements.push(statement);
            }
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
            } if self.modes.graph() && !self.env.testing() => {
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
                        if self.flow.locals()[*local].kind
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
            } if self.env.asserting() => self.assertion(node),
            // The phase pass reports any other (`assert.position`), and it
            // is not read. An assertion neither returns nor assigns, so the
            // rest of the body is judged as if it were not there (FN-7).
            Term::Apply {
                head: Head::Primitive(Primitive::Assert),
                ..
            } => Stmt::Unread { at: node.at() },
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
            } if self.modes.generating() && self.env.anonymous.is_none() => {
                // SOURCE-4: "A valued return and yield inside a value
                // expression reject."
                if self.modes.valued() > 0 {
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
            Term::Leave { value, .. }
                if self.modes.generating() && self.env.anonymous.is_none() =>
            {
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
                self.flow.record_return();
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
                // FN-20: every path through the condition must give a
                // bool. A nested function's return targets that function.
                if self.modes.expecting() && self.env.anonymous.is_none() {
                    self.results.diagnostics.emit(error(
                        Category::Type,
                        codes::TYPE_MISMATCH,
                        at,
                        "an `expect` condition must give a bool and cannot return from the function"
                            .to_string(),
                        "FN-20",
                    ));
                    self.flow.record_return();
                    return Stmt::Return { value, at };
                }
                // FN-7: "A value return yields an ordinary value." One
                // with nothing written yields none.
                // In a temporal function a `return` with no value "ends
                // the evaluation and publishes nothing itself". A graph's
                // result is never valid while a path that ends in one is
                // selected (CTRL-14, hgl-compiler#2378).
                if let (None, Some(result)) = (&value, self.result_type())
                    && required(result)
                    && self.returns_values()
                    && (self.env.anonymous.is_some() || self.modes.hook().is_none())
                {
                    let report = bare_return(at, result);
                    self.results.diagnostics.emit(report);
                }
                // "`return value` [rejects] in a function that declares
                // no result."
                // SVC-10: any `return` of an adaptor is reported already.
                if let (Some(value), None) = (&value, self.result_type())
                    && (self.env.anonymous.is_some()
                        || self.env.declaration.kind != DeclarationKind::Adaptor)
                {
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
                    (&value, self.modes.hook())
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
                // CTRL-5: "Return targets the enclosing HGL function."
                self.flow.record_return();
                match value {
                    // Every path through the value returns before this does, so
                    // the value stands as a statement, as at a body's end.
                    Some(value) if only_returns(&value) => Stmt::Expr(value),
                    value => Stmt::Return { value, at },
                }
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
        self.flow.record_unread();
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
            && self.modes.hook().is_some()
        {
            return self.designation(node, result);
        }
        // TIME-7: "A runtime return publishes to its result."
        if let Some(result) = &result
            && self.env.anonymous.is_none()
            && (self.modes.hook().is_some() || self.modes.generating())
        {
            return self.published(node, result, "the function's result").0;
        }
        if let Some(result) = &result {
            let reported = self.results.diagnostics.len();
            let value = self.expression(node, Some(result));
            self.check_return_context(node, &value, result, reported);
            self.fit_return(value, result)
        } else {
            // The return statement itself reports a value written in
            // a function with no result (FN-7).
            self.expression_in_flow(node, None, ValueUse::Discarded)
        }
    }

    /// FN-17c, GEN-2b: an incomplete callback result supplies no type
    /// evidence. Recover the missing context at the expression that needs
    /// it, while the locals of this return are still in scope. A bare null
    /// can take its type from another return and is checked at the join. A
    /// value whose every path returns gives none (CTRL-5).
    fn check_return_context(
        &mut self,
        node: &SourceUse,
        value: &Expr,
        result: &Type,
        reported: usize,
    ) {
        if self.env.anonymous.is_some()
            && !whole(result)
            && !whole(&value.ty)
            && null_alone(value).is_none()
            && !only_returns(value)
            && !(self.modes.graph() && super::shared_packs::waiting_for_part(self, value))
        {
            self.report_missing_context(node, result, (&[], &[]), (reported, false));
        }
    }

    fn fit_return(&mut self, value: Expr, result: &Type) -> Expr {
        // TYPE-12, FN-1: a value function gives a whole value, which a wider
        // result type does not make of a struct with a window.
        if self.value_body() && self.reject_window_publication(&value, result) {
            return Expr::unsettled(ExprKind::Unread, Type::Unknown, value.at);
        }
        self.fit_result(value, result, "the function's result")
    }

    /// The type written for a local, child `written` of its binding.
    fn local_annotation(&mut self, node: &SourceUse, written: Option<Use>) -> Option<Type> {
        let part = node.child(written?)?;
        let ty = self.written_type_at(part.owner, part.used)?;
        if self.modes.graph() && self.reject_connection_list_size(part.view()) {
            return Some(Type::Unknown);
        }
        let ty = self.project_pack_pass_type(&ty, part.at());
        // TYPE-9, TST-5: locals in trace cells also hold ordinary values.
        Some(if self.in_composition() {
            ty
        } else {
            ordinary_place(self.env.program, &ty).into_owned()
        })
    }

    /// FN-1: in the body of a `const fn`, whose every local and result is an
    /// ordinary value.
    fn value_body(&self) -> bool {
        !self.modes.graph() && self.env.declaration.kind.role() == Some(crate::program::Role::Value)
    }

    /// TYPE-12: outside composition a local takes a whole value. This
    /// includes a test outside the call taken by eval or run (TST-3) and
    /// locals inside state and cache initializers (TIME-5, TIME-6).
    fn ordinary_local(&mut self, ty: Type, at: Location, initial: Option<&Expr>) -> Type {
        if self.modes.graph() {
            return ty;
        }
        // TYPE-12: a written abstract type may hide the initializer's
        // concrete fields. Report at the read if the annotation was legal.
        if self.reject_window_read(&ty, at)
            || initial.is_some_and(|value| self.reject_window_value(value))
        {
            return Type::Unknown;
        }
        ty
    }

    /// TIME-8, ERR-7: retain the capability or capture behind a binding.
    fn record_bound_source(
        &mut self,
        local: LocalId,
        kind: LocalKind,
        value: Option<&Expr>,
        binds_capture: bool,
    ) {
        // TIME-8: a local a capability is bound to is that capability.
        if let Some(capability) = value.and_then(|value| self.capability_of(value)) {
            self.flow.record_alias(local, capability);
        }
        if binds_capture && let Some(call) = value.and_then(|value| captured_binding(kind, value)) {
            let output = captured_output(self.env.program, self.flow.locals(), call);
            self.flow.record_capture(local, output);
        }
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
        let annotation = self.local_annotation(node, binder.annotation);
        let binds_child = annotation.is_none() && kind == LocalKind::Let && self.reads_children();
        // ERR-14, TIME-5: `start` too may hold an input, a pack's entry among
        // them, and each use there is reported.
        let binds_entry = annotation.is_none()
            && kind == LocalKind::Let
            && self.modes.hook().is_some()
            && self.modes.initializer().is_none();
        let selections_before = self.results.selections().len();
        // ERR-7: "What it gives is bound with `let`".
        let binds_capture = annotation.is_none() && kind == LocalKind::Let;
        let reports_before = self.results.diagnostics.len();
        let written = binder.default.and_then(|v| node.child(v));
        let value = written.as_ref().map(|value| {
            let initializer = Some(value.ungrouped().at());
            let binding = if binds_entry {
                initializer
            } else {
                self.modes.binding_child()
            };
            let holding_capture = initializer
                .filter(|_| binds_capture)
                .map(CapturePlace::Call);
            let value = self.with_position(Modes::BINDING_CHILD, binding, |typer| {
                typer.with_position(Modes::HOLDING_CAPTURE, holding_capture, |typer| {
                    typer.expression(value, annotation.as_ref())
                })
            });
            self.fit_initializer(value, annotation.as_ref())
        });
        // ERR-14: an inferred `let` captures the selected endpoint.
        // Its initializer evaluates the receiver and index, and every
        // read of the payload is represented at the consuming use.
        let child = binds_child
            .then(|| {
                let value = value.as_ref()?;
                self.child_origin(value)
                    .or_else(|| self.deferred_child_origin(value))
                    .or_else(|| self.deferred_binding_origin(value, written.as_ref()?.view()))
            })
            .flatten();
        // ERR-14, FN-19, TIME-7: a whole entry of a pack is an input, and only
        // the entry itself is an endpoint. An expression computed from it (an
        // if, a list) holds a value.
        let entry = value.as_ref().filter(|value| {
            binds_entry
                && child.is_none()
                && written
                    .as_ref()
                    .is_some_and(|node| node.ungrouped().at() == value.at)
        });
        let entry = entry.and_then(|value| self.hold_entry(value));
        // TIME-9a.3: only an inferred child binding aliases the endpoint.
        if child.is_none()
            && entry.is_none()
            && self.results.diagnostics.len() == reports_before
            && let Some(read) = &value
        {
            self.reject_abstract_read(read);
        }
        let value = value.map(|value| {
            if child.is_some() {
                let (ty, at) = (Type::Endpoint(Box::new(value.ty.clone())), value.at);
                Expr::unsettled(ExprKind::ChildEndpointOf(Box::new(value)), ty, at)
            } else {
                value
            }
        });
        let ty = match (&annotation, &entry, &value) {
            (Some(annotation), ..) => annotation.clone(),
            (None, Some(entry), _) => entry.ty.clone(),
            (None, None, Some(value)) => value.ty.clone(),
            (None, None, None) => Type::Unknown,
        };
        // CTRL-11: "A `var` whose type is written `T?` is null where it
        // is declared with no value ... it is assigned from there". Asked of
        // the type written, whether or not a local may have it.
        let assigned = value.is_some() || matches!(ty, Type::Nullable(_));
        let ty = if child.is_some() || entry.is_some() {
            ty
        } else {
            let written = binder
                .annotation
                .and_then(|written| node.child(written))
                .map(|written| written.at());
            let at = written.or_else(|| value.as_ref().map(|value| value.at));
            self.ordinary_local(ty, at.unwrap_or(node.at()), value.as_ref())
        };
        let at = Location::new(self.env.file, name.span);
        if kind == LocalKind::Var && binder.annotation.is_none() {
            self.check_trace_variable(&ty, at, reports_before);
        }
        let local = self.declare(name.text.as_ref(), at, kind, ty, assigned);
        self.record_rejected_initializer(local, kind, value.as_ref(), written.as_ref());
        if annotation.is_none() {
            self.record_inferred_held_local(local, value.as_ref());
        } else if kind == LocalKind::Let && self.modes.hook().is_some() {
            self.flow.record_typed_let(at);
        }
        if annotation.is_none()
            && !self.env.signature.generics.is_empty()
            && self.env.instance().is_empty()
            && let Some(projected) = value
                .as_ref()
                .and_then(|value| self.provisional_type(value, selections_before))
        {
            self.flow.record_provisional(local, projected);
        }
        if annotation.is_none()
            && let Some(value) = value.as_ref().filter(|value| value.ty == Type::Unknown)
            && let Some(parameter) = self.untyped_parameter(value)
        {
            self.flow.record_untyped(local, parameter);
        }
        if let Some(origin) = child {
            self.flow.record_child(local, origin);
        }
        if let Some(entry) = entry {
            (self.flow).record_held_entry(local, entry.held, entry.origin);
        }
        self.record_bound_source(local, kind, value.as_ref(), binds_capture);
        self.settle_local_category(local, value.as_ref());
        if kind == LocalKind::Let
            && let Some(value) = &value
        {
            if self.build_time_cast(value) && self.casts_connection(value) {
                self.flow.record_cast(local);
            }
            self.remember_immediate_local(local, value);
        }
        Stmt::Declare { local, value }
    }

    /// ERR-9: a rejected initializer cannot supply type evidence through a let.
    fn record_rejected_initializer(
        &mut self,
        local: LocalId,
        kind: LocalKind,
        value: Option<&Expr>,
        written: Option<&SourceUse>,
    ) {
        if kind == LocalKind::Let
            && let Some(value) = value
            && value.ty == Type::Unknown
            && (self.flow.reads_rejected_local(value)
                || written.is_some_and(|source| self.reported_within(source)))
        {
            self.flow.record_rejected_local(local);
        }
    }

    /// TST-3: an inferred binding can keep a trace directly. A trace
    /// inside an inferred `any` escapes just as in a written one.
    fn fit_initializer(&mut self, value: Expr, annotation: Option<&Type>) -> Expr {
        match annotation {
            Some(ty) => self.fit_storage(value, ty, "the type written for it"),
            None if boxed_trace(&value) => {
                self.trace_storage(value.at);
                Expr::unsettled(ExprKind::Unread, Type::Unknown, value.at)
            }
            None => value,
        }
    }

    /// TYPE-12, TIME-9a: an assignment outside a graph reads its right hand
    /// side whole, in each hook, a source and a value function. TIME-7
    /// publications take their own path.
    fn fit_assignment(&mut self, value: Expr, ty: &Type, place: &str) -> Expr {
        if !self.modes.graph() && *ty != Type::Unknown && self.reject_window_value(&value) {
            return Expr::unsettled(ExprKind::Unread, Type::Unknown, value.at);
        }
        self.reject_abstract_read(&value);
        self.fit_storage(value, ty, place)
    }

    /// TST-3, EXPR-3: only storage in ordinary data is an escape. A
    /// trace-typed `var` already reports `trace.variable` at its name.
    fn fit_storage(&mut self, value: Expr, ty: &Type, place: &str) -> Expr {
        if trace_result(&value) && !trace_type(ty) {
            self.trace_storage(value.at);
            return Expr::unsettled(ExprKind::Unread, Type::Unknown, value.at);
        }
        self.fit(value, ty, place)
    }

    /// EXPR-3: "Initialization fixes a binding's value/connection
    /// category".
    fn settle_local_category(&mut self, local: LocalId, value: Option<&Expr>) {
        let category = match value {
            Some(value) if self.modes.graph() => self.category(value),
            // A `var` of a graph declared with no value: its first
            // assignment says what it is.
            None if self.modes.graph() => ValueCategory::Unsettled,
            _ => ValueCategory::Value,
        };
        self.flow.settle_category(local, category);
        // FN-19: the local is what the pack read it is given is.
        let connects = category == ValueCategory::Unsettled
            && value.is_some_and(|value| {
                self.constant_place_category(value) == ValueCategory::Connection
            });
        let at = self.flow.locals()[local].at;
        self.record_pack_connection(at, connects);
    }

    /// TST-3: a trace is bound with `let`, even when another statement in
    /// its initializer reported a field escape. Check an inferred type
    /// containing a trace when its initializer has no escape diagnostic.
    fn check_trace_variable(&mut self, ty: &Type, at: Location, reports_before: usize) {
        let rejects = match ty {
            Type::Trace { .. } => true,
            _ => {
                let collection_trace = ty.any_part_within(
                    &|part| matches!(part, Type::Trace { .. }),
                    &|_| false,
                    &|part| {
                        matches!(
                            part,
                            Type::List { .. }
                                | Type::Tuple(_)
                                | Type::Set(_)
                                | Type::Dict { .. }
                                | Type::Nullable(_)
                        )
                    },
                );
                collection_trace
                    && !self.results.diagnostics.as_slice()[reports_before..]
                        .iter()
                        .any(|report| report.code.as_str() == codes::TRACE_ESCAPE)
            }
        };
        if rejects {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TRACE_VARIABLE,
                at,
                "a trace must be bound with `let`".to_string(),
                "TST-3",
            ));
        }
    }

    /// GEN-7d, TYPE-14: remember when a nullable inferred hook local
    /// reads a non-nullable held payload in at least one instance.
    fn record_inferred_held_local(&mut self, local: LocalId, value: Option<&Expr>) {
        if self.modes.hook().is_some()
            && matches!(self.flow.locals()[local].ty, Type::Nullable(_))
            && value
                .and_then(Expr::local_read)
                .is_some_and(|source| self.held_read_rejects_null(source))
        {
            self.flow.record_held_null_rejection(local);
        }
    }

    /// GEN-7d, TYPE-14: check each admitted held type of the input, or
    /// reuse the result for a local that already reads it.
    fn held_read_rejects_null(&self, source: LocalId) -> bool {
        self.flow.rejects_held_null(source)
            || self.is_temporal_input(source)
                && self
                    .atomic_input_projections(&self.flow.locals()[source].ty)
                    .iter()
                    .any(|ty| {
                        !matches!(
                            held_type(self.env.program, ty.omission_removed()),
                            Type::Nullable(_) | Type::Unknown
                        )
                    })
    }

    /// The options that `config`, a compound assignment with configuration,
    /// gives, as [`Typer::symbol`] takes them (EXPR-18, core's ASG-2). They are
    /// the symbol's until core declares the compound identities (#1051).
    fn compound_options(
        &mut self,
        operator: BinaryOperator,
        config: Option<&SourceUse>,
        identity: Option<OperatorRef>,
    ) -> (Vec<Given>, bool, bool) {
        let Some(config) = config else {
            return (Vec::new(), false, false);
        };
        // With no identity to ask there is nothing to read an option by.
        let (entries, faulty) = match identity {
            Some(identity) => self.configuration(operator.symbol(), config, identity),
            None => (Vec::new(), true),
        };
        (entries, faulty, true)
    }

    /// EXPR-18, core's ASG-3 and ASG-7: a configured compound assignment of
    /// an ordinary value has a candidate only for a symbol that gives the
    /// type of the place. `.error` gives a `result`, so a place that holds
    /// the plain type has none. `place` is that type, and absent for a
    /// rebinding, which has the configuration of its symbol, and for one
    /// with no configuration. Until core declares the compound identities
    /// (hgl_core#187) the symbol's own candidate stands for theirs (#1051).
    fn compound_result(
        &mut self,
        (operator, at): (BinaryOperator, Location),
        (kind, result): (ExprKind, Type),
        place: Option<&Type>,
    ) -> (ExprKind, Type) {
        let Some(place) = place.filter(|place| whole(place) && whole(&result) && **place != result)
        else {
            return (kind, result);
        };
        self.results.diagnostics.emit(
            error(
                Category::Operator,
                codes::OPERATOR_NO_CANDIDATE,
                at,
                format!(
                    "no candidate of `{0}=` with this configuration takes a place of `{place}`: \
                     `{0}` gives `{result}`",
                    operator.symbol()
                ),
                "EXPR-18",
            )
            .with_note("a compound assignment gives the place what its type holds"),
        );
        (ExprKind::Unread, Type::Unknown)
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
        let (value, operator, configured) = if stored.site() == node.site()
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
            // EXPR-18: its configuration, where it has one.
            let configured = stored.configured().then(|| stored.clone());
            (value, Some(*op), (at, configured))
        } else {
            (stored, None, (node.at(), None))
        };
        if place.projection() {
            // SVC-49 item 1: `wire.status = link` of a served channel is
            // no assignment of EXPR-3 either.
            if operator.is_none()
                && let Some(status) = self.status_assignment(node, &place, &value)
            {
                return status;
            }
            return self.place_assignment(node, &place, &value, operator, configured);
        }
        let (operator_at, config) = configured;
        // The name written: a `let` that holds an input is no `var` either.
        let local = place
            .is_name()
            .then(|| self.name_use(place.view()))
            .flatten();
        let Some(local) = local else {
            // SVC-10 item 5: the output of a served interface is no
            // assignment of EXPR-3.
            if operator.is_none()
                && let Some(output) = self.output_assignment(node, &place, &value)
            {
                return output;
            }
            // EXPR-3: "`let` is immutable; `var` may be assigned"; a
            // constant is no `var`, and a compound assignment is an
            // assignment too (EXPR-18, UNIT-13, GEN-20).
            return self.rejected_assignment(node, &place, &place, &value);
        };
        let at = node.at();
        let target = self.flow.locals()[local].ty.clone();
        // TIME-7: "`inject out` exposes that same result for reads,
        // assignment, and admitted piecewise mutation ... `out` is read
        // in a `when` and in `stop`, and written only in a `when`".
        let is_out = Some(local) == self.flow.out();
        let out_of_phase = is_out && matches!(self.modes.hook(), Some(Hook::Start | Hook::Stop));
        if let Some(hook @ (Hook::Start | Hook::Stop)) = self.modes.hook()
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
                self.flow.locals()[local].kind,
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
                        self.flow.locals()[local].name,
                        self.flow.locals()[local].kind.describe()
                    ),
                    "EXPR-3",
                )
                .with_related(self.flow.locals()[local].at, "declared here"),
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
                // TYPE-14, GEN-7d: a written null must fit every held
                // type the initializer can have, including the non-nullable
                // one. Leave the local's read type intact for other uses.
                let expected = match &target {
                    Type::Nullable(payload)
                        if written_null(&value.ungrouped())
                            && self.flow.rejects_held_null(local) =>
                    {
                        payload.as_ref()
                    }
                    _ => &target,
                };
                let value = self.expression(&value, Some(expected));
                self.fit_assignment(value, &target, "the type of the `var`")
            }
            Some(operator) => {
                let atomic_out = is_out && matches!(target, Type::Atomic(_));
                let whole = atomic_out.then(|| ordinary_place(self.env.program, &target));
                let expected = whole.as_deref().unwrap_or(&target);
                let identity = self.symbol_operator(operator.identity(), operator_at);
                self.report_compound_site(identity, node.at(), operator_at);
                // EXPR-18: a value is read after the right operand.
                // Graph connections, including ones that may settle in
                // an instance, use the binding selected before it.
                let assigned = self.flow.assigned()[local];
                let rebind = self.modes.graph()
                    && assigned
                    && self.flow.locals()[local].category != ValueCategory::Value;
                let left = rebind.then(|| self.read_local(local, &place));
                // A brace may need the left type before the right operand
                // can be checked. Roll back this probe, including any
                // unassigned read, until the actual read.
                let schema = if left.is_none()
                    && identity.is_some()
                    && super::braces::contains_braced_literal(value.view())
                {
                    let mark = self.mark();
                    let read = self.read_local(local, &place);
                    self.take_back(mark, false);
                    Some(read)
                } else {
                    left.clone()
                };
                let schema = schema.map(|read| Given::read(0, place.clone(), read));
                // EXPR-18: "its configuration entries in written order,
                // then its right operand".
                let options = self.compound_options(operator, config.as_ref(), identity);
                let right = self.right_operand(
                    value.clone(),
                    identity,
                    schema.as_ref(),
                    &options.0,
                    Some(expected),
                );
                // EXPR-3, EXPR-18: the right operand may have assigned
                // the local for the first time. Only a value can wait
                // until then for the read. Remember the source place if
                // the instance must decide. FN-19 already settles packs.
                let initialized = !assigned && self.flow.assigned()[local];
                let left = left.unwrap_or_else(|| self.read_local(local, &place));
                if initialized && self.modes.graph() && !self.modes.type_query() {
                    match self.constant_place_category(&left) {
                        ValueCategory::Connection => self.report_unassigned(local, place.at()),
                        ValueCategory::Unsettled => {
                            self.retain_site(super::Read::UnassignedPlace, at, place.site());
                        }
                        ValueCategory::Value => {}
                    }
                }
                let left = Given::read(0, place.clone(), left);
                // What the sum is given to says what it is to be.
                let (kind, result) = self.symbol(
                    (operator, operator_at),
                    identity,
                    (left, right),
                    options,
                    Some(expected),
                );
                let rebinds = self.modes.graph()
                    && self.flow.locals()[local].category != ValueCategory::Value;
                let (kind, result) = self.compound_result(
                    (operator, operator_at),
                    (kind, result),
                    config.as_ref().filter(|_| !rebinds).map(|_| expected),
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
                // TIME-7, TYPE-9: the operator gives a whole payload.
                let mut given = if atomic_out {
                    let given = self.relayed(given, expected);
                    self.fit(given, expected, "the node's result")
                } else {
                    self.fit(given, expected, "the type of the `var`")
                };
                given.at = at;
                given
            }
        };
        self.flow.assign(local);
        if self.modes.graph() {
            let mut given = self.category(&value);
            // FN-19: a pack read known to be a connection, which the general
            // category leaves to the instance.
            let connects = given == ValueCategory::Unsettled
                && self.constant_place_category(&value) == ValueCategory::Connection;
            // CTRL-14: a `var` that holds an ordinary value takes none.
            if connects && self.flow.locals()[local].category == ValueCategory::Value {
                given = ValueCategory::Connection;
            }
            self.assigned_category(local, (given, value.at), false);
            // CTRL-14: a `var` declared with no value is what it is first
            // assigned.
            if connects && self.flow.locals()[local].category == ValueCategory::Unsettled {
                let declared = self.flow.locals()[local].at;
                self.record_pack_connection(declared, true);
            }
        }
        // TIME-8: a `var` a capability is assigned to is that
        // capability from there.
        if operator.is_none()
            && let Some(capability) = self.capability_of(&value)
        {
            self.flow.record_alias(local, capability);
        }
        Stmt::Assign {
            local,
            operator,
            value,
            at,
        }
    }

    /// GEN-20e: the outer member of a plain assignment needs only a setter.
    fn read_assignment_place(&mut self, place: &SourceUse, plain: bool) -> Expr {
        let position = if plain {
            Modes::WRITING_MEMBER
        } else {
            Modes::CHANGING_MEMBER
        };
        self.with_position(position, Some(place.at()), |typer| {
            typer.expression(place, None)
        })
    }

    /// EXPR-3: a declaration or generic parameter names no writable
    /// place. Diagnose it and check the value without invalidating flow
    /// for the rest of the body. UNIT-10 reports unresolved names.
    fn rejected_assignment(
        &mut self,
        node: &SourceUse,
        root: &SourceUse,
        place: &SourceUse,
        value: &SourceUse,
    ) -> Stmt {
        let (declared, what, expected) = if let Some((declaration, ty)) = self.module_constant(root)
        {
            (declaration.at, "a constant", ty)
        } else {
            match self.binding(root) {
                Some(Binding::Local {
                    at,
                    kind:
                        kind @ (LocalKind::GenericParameter
                        | LocalKind::PackKey
                        | LocalKind::PackIterationKey),
                }) => (*at, kind.describe(), None),
                Some(Binding::Declarations {
                    module,
                    declarations,
                }) => {
                    let Some(first) = declarations.first() else {
                        return self.unread(node);
                    };
                    let declaration = &self.env.program.modules[*module].declarations[*first];
                    let what = match declaration.kind {
                        DeclarationKind::Function(_) | DeclarationKind::NativeFunction(_) => {
                            "a function"
                        }
                        DeclarationKind::Dispatch => "a dispatch",
                        DeclarationKind::Mesh => "a mesh",
                        DeclarationKind::Adaptor | DeclarationKind::NativeAdaptor => "an adaptor",
                        DeclarationKind::Operator => "an operator",
                        DeclarationKind::Struct
                        | DeclarationKind::Enum
                        | DeclarationKind::NativeType => "a type",
                        _ => return self.unread(node),
                    };
                    (declaration.at, what, None)
                }
                _ => return self.unread(node),
            }
        };
        self.results.diagnostics.emit(
            error(
                Category::Name,
                codes::BINDING_IMMUTABLE,
                place.at(),
                format!(
                    "`{}` is {what} and cannot be assigned: only a `var` can",
                    root.text()
                ),
                "EXPR-3",
            )
            .with_related(declared, "declared here"),
        );
        self.expression(value, Some(expected.unwrap_or(&Type::Unknown)));
        Stmt::Unread { at: node.at() }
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
    /// has no place to assign."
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
        (operator_at, config): (Location, Option<SourceUse>),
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
        let local = root.is_name().then(|| self.name_use(root.view())).flatten();
        let Some(local) = local else {
            // EXPR-3: "A `let`, a parameter, and an iteration binding
            // are read-only all the way down"; UNIT-13: so is a module
            // constant, which is no `var` either.
            if let Some((declaration, _)) = self.module_constant(&root) {
                let reported = self.results.diagnostics.len();
                let target = self.read_assignment_place(place, operator.is_none());
                self.retract_unproven_reads(reported, &target);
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
            return self.rejected_assignment(node, &root, place, value);
        };
        let at = node.at();
        // TIME-7: "`out` is read in a `when` and in `stop`, and written
        // only in a `when`". In `start` reading the place reports it.
        let is_out = Some(local) == self.flow.out();
        if is_out && self.modes.hook() == Some(Hook::Stop) {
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
        if is_out && self.env.signature.reference && self.modes.hook() == Some(Hook::When) {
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
            let target = self.with_position(Modes::NAMING, naming, |typer| {
                typer.read_assignment_place(place, operator.is_none())
            });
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
                self.flow.locals()[local].kind,
                LocalKind::Var | LocalKind::State | LocalKind::Cache
            );
        // TIME-7, TYPE-11: a window that is a part of `out` is named here,
        // and not read as the list it holds. A compound assignment reads it.
        let reported = self.results.diagnostics.len();
        let mut target = if is_out && operator.is_none() {
            self.with_position(Modes::NAMING, Some(place.at()), |typer| {
                typer.read_assignment_place(place, true)
            })
        } else {
            self.read_assignment_place(place, operator.is_none())
        };
        if let Some(report) = self.candidate_member_place(&target) {
            self.results.diagnostics.emit(report);
            target.kind = ExprKind::Unread;
            target.ty = Type::Unknown;
        }
        // TYPE-14, TYPE-16: the `?` of a window's field marks that it may be
        // left out, and is no part of what is published.
        if is_out && matches!(target.ty.omission_removed(), Type::RollingWindow { .. }) {
            target.ty = target.ty.omission_removed().clone();
        }
        // A hook reads `out` of an atomic as its whole V (`read_local`);
        // as the root of a place it is the atomic it is declared, a part
        // that publishes whole (TYPE-9).
        if is_out {
            root_as_declared(&mut target, self.flow.locals());
        }
        // TYPE-11: "A node publishes a V to a window, an arrival, and
        // nothing else", so no value a window in `out` holds is assigned.
        // `stop` writes no `out` at all, which is reported above.
        if is_out && self.modes.hook() == Some(Hook::When) && self.inside_a_window(&target) {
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
        if let Some((what, rule)) = self.read_only_inside(&target) {
            self.retract_unproven_reads(reported, &target);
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
                        self.flow.locals()[local].name,
                        self.flow.locals()[local].kind.describe()
                    ),
                    "EXPR-3",
                )
                .with_related(self.flow.locals()[local].at, "declared here")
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
            // TIME-7: a place in `out` passes on an input of its type.
            None if is_out => {
                // TYPE-9, TYPE-16e: a collection endpoint accepts its delta.
                // A collection read from an atomic child still takes only
                // the whole payload. A window takes an arrival.
                let declared = self.child_type(&target);
                let endpoint = declared
                    .as_ref()
                    .filter(|_| !self.inside_atomic_output(&target));
                if matches!(target.ty, Type::RollingWindow { .. })
                    || matches!(
                        target.ty,
                        Type::List { .. } | Type::Set(_) | Type::Dict { .. }
                    ) && endpoint == Some(&target.ty)
                {
                    self.published(value, &target.ty, "the place").0
                } else {
                    let value = if let Some(ty) = endpoint {
                        self.read_publication(value, ty, &target.ty)
                    } else {
                        self.read_source_with_fit(
                            value,
                            Some(&target.ty),
                            super::expressions::ExpressionFit::Publication,
                        )
                    };
                    // TIME-9a.3, TYPE-9: an atomic place takes a whole value.
                    let place = declared.as_ref().unwrap_or(&target.ty);
                    let whole = matches!(place.omission_removed(), Type::Atomic(_))
                        || self.inside_atomic_output(&target);
                    if self.reject_window_publication(&value, place)
                        || whole && self.reject_abstract_read(&value)
                    {
                        value
                    } else {
                        let whole = ordinary_place(self.env.program, &target.ty);
                        let value = self.relayed(value, &whole);
                        self.fit(value, &target.ty, "the type of the place")
                    }
                }
            }
            None => {
                let value = self.expression(value, Some(&target.ty));
                self.fit_assignment(value, &target.ty, "the type of the place")
            }
            Some(operator) => {
                // `place += value` assigns what `place + value` is: the
                // place is the left operand, and has been read.
                let left = Given::read(0, place.clone(), target.clone());
                let identity = self.symbol_operator(operator.identity(), operator_at);
                let options = self.compound_options(operator, config.as_ref(), identity);
                let right = self.right_operand(
                    value.clone(),
                    identity,
                    Some(&left),
                    &options.0,
                    Some(&target.ty),
                );
                self.report_compound_site(identity, node.at(), operator_at);
                let (kind, result) = self.symbol(
                    (operator, operator_at),
                    identity,
                    (left, right),
                    options,
                    Some(&target.ty),
                );
                let rebinds = self.modes.graph()
                    && self.flow.locals()[local].category != ValueCategory::Value;
                let (kind, result) = self.compound_result(
                    (operator, operator_at),
                    (kind, result),
                    config.as_ref().filter(|_| !rebinds).map(|_| &target.ty),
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
        if self.modes.graph() {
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

    /// TYPE-9, TIME-7: a place within an atomic payload cannot receive
    /// a child delta, even when its ordinary field type matches the input.
    fn inside_atomic_output(&self, place: &Expr) -> bool {
        let mut parent = Self::place_base(place);
        while let Some(base) = parent {
            if super::fit::is_atomic_field(&base.ty)
                || self
                    .child_type(base)
                    .as_ref()
                    .is_some_and(super::fit::is_atomic_field)
            {
                return true;
            }
            parent = Self::place_base(base);
        }
        false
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
        let Some(property) = place.tokens().last() else {
            return false;
        };
        let native = match &self.flow.locals()[local].ty {
            Type::Named {
                module,
                declaration,
                ..
            } => match self.env.program.modules[*module].details.get(*declaration) {
                Some(crate::types::Detail::Native(native)) => Some(native),
                _ => None,
            },
            _ => None,
        };
        match native {
            Some(native)
                if !native
                    .properties
                    .iter()
                    .any(|member| member.name == *property.text) =>
            {
                // Use the same lookup as a read, and suppress assignment
                // diagnostics for a place that does not exist (ERR-9).
                self.expression(place, None);
                return true;
            }
            None if !self.is_capability(local) => return false,
            _ => {}
        }
        self.results.diagnostics.emit(
            error(
                Category::Name,
                codes::BINDING_IMMUTABLE,
                place.at(),
                format!(
                    "`{}.{}` is a property of a native type, and a property is read and \
                     not assigned",
                    self.flow.locals()[local].name,
                    property.text
                ),
                "NATIVE-6",
            )
            .with_related(self.flow.locals()[local].at, "declared here"),
        );
        true
    }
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
    let mut part = place;
    loop {
        if let ExprKind::Index { index, .. } = &part.kind {
            indices.push(index);
        }
        let Some(base) = Typer::place_base(part) else {
            break;
        };
        part = base;
    }
}

//! A declaration's `expect` lines, read where the declaration is
//! (FN-20). Part of the typing pass ([`super`]), after the body.
//!
//! "A function or a candidate may state, after its signature and its
//! `requires`, what it expects of a call ... The condition is a `bool`
//! expression of the declaration's parameters, its configuration and its
//! generic value parameters, of constants, and of calls of value
//! functions and operators on them." This reads each line's condition in
//! the declaration's scope, as its kind reads a parameter, and its code
//! against the module's accepted codes (ERR-16). What a call of the
//! declaration does with the lines is for the stages after this one.

use crate::values::operands::SourceOperands;
use crate::values::written::OperandUses;
use hgl_diagnostics::{Category, Code, Location};
use hgl_lexer::literal::decode_string;

use super::{BOOL, Typer};
use crate::body::{Slot, Term, Use, terms::Literal};
use crate::hir::{Expectation, Expectations, Expr, ExprKind, ValueCategory};
use crate::program::{Declaration, LocalKind, Phase, Program};
use crate::types::{Scalar, Type};
use crate::{codes, error};

/// True when `declaration` writes an `expect` line (FN-20): never for a
/// stand-in or a declaration that has no owner.
pub(super) fn has_lines(program: &Program, declaration: &Declaration) -> bool {
    declaration.owner.is_some_and(|owner| {
        program
            .body_tree
            .owner(owner)
            .roots
            .iter()
            .any(|(slot, _)| matches!(slot, Slot::Expect(_)))
    })
}

/// The roots of each `expect` line `declaration` writes, its condition
/// and its code, in the order written: one pass over the owner's roots,
/// so each line costs the same however many there are.
fn line_roots(program: &Program, declaration: &Declaration) -> Vec<(Option<Use>, Option<Use>)> {
    let Some(owner) = declaration.owner else {
        return Vec::new();
    };
    let mut lines: Vec<(Option<Use>, Option<Use>)> = Vec::new();
    for &(slot, root) in &program.body_tree.owner(owner).roots {
        let (line, code) = match slot {
            Slot::Expect(line) => (line, false),
            Slot::ExpectCode(line) => (line, true),
            _ => continue,
        };
        let line = line as usize;
        if lines.len() <= line {
            lines.resize(line + 1, (None, None));
        }
        if code {
            lines[line].1 = Some(root);
        } else {
            lines[line].0 = Some(root);
        }
    }
    lines
}

/// What visits each part of a condition, as [`Expr::walk`] calls it.
type Visit<'v> = dyn FnMut(&Expr) + 'v;

impl Typer<'_> {
    /// The `expect` lines of the declaration being read, each checked,
    /// in the order written. `phase` is the declaration's: a graph's
    /// condition reads only what is fixed where it is built.
    ///
    /// The reader is a bare one: the body's reading has already checked
    /// what the declaration's header applies, and reports it once.
    pub(super) fn expectations(&mut self, phase: Option<Phase>) -> Expectations {
        let lines = line_roots(self.env.program, self.env.declaration);
        if lines.is_empty() {
            return Expectations::default();
        }
        let graph = phase == Some(Phase::Graph);
        self.declare_parameters(graph);
        // FN-20: "A condition is no hook": a node's hook mode stays off,
        // and its temporal parameters are read as values.
        self.modes.enter_condition(graph);
        let lines = lines
            .into_iter()
            .map(|(condition, code)| self.expectation(condition, code))
            .collect();
        // A condition's own bindings, a block's `let`, are kept with the
        // lines, after the parameters, as a body keeps its locals.
        Expectations {
            lines,
            locals: self.flow.take_locals(),
        }
    }

    /// Declares the parameters as the body's reading does, parameters
    /// first. FN-20: "A parameter is its value there, in a node and a
    /// graph as in a value function"; in a graph a temporal one is a
    /// connection, which the condition cannot read (FN-1). Even a
    /// parameter declared `var` is read-only in the condition.
    fn declare_parameters(&mut self, graph: bool) {
        let signature = self.env.signature;
        for parameter in &signature.parameters {
            let ty = match parameter.pack {
                Some(_) => Type::Unknown,
                None => parameter.ty.without_declared_key(),
            };
            let local = self.declare(
                &parameter.name,
                parameter.at,
                LocalKind::Parameter,
                ty,
                true,
            );
            if graph && !parameter.constant && !matches!(parameter.ty, Type::Function(_)) {
                self.flow.settle_category(local, ValueCategory::Connection);
            }
        }
        self.bind_required();
    }

    /// One line, from the roots of its condition and its code.
    fn expectation(&mut self, condition: Option<Use>, code: Option<Use>) -> Expectation {
        let program = self.env.program;
        let owner = self.env.declaration.typing_owner();
        let written = |root| program.operand_use(owner, root).retain();
        let (condition, condition_text) = match condition.map(written) {
            Some(condition) => {
                let reported = self.results.diagnostics.len();
                let selected = self.results.selections_recorded();
                let direct = self.results.direct_bodies();
                let value = self.expression(&condition, Some(&BOOL));
                // Each line starts on its own path, even after a rejected return.
                self.flow.begin_path();
                let value = self.boolean_condition(value);
                self.fixed_condition(&value, reported);
                // GEN-7: what each instance selects and what the selected
                // candidate asks of the call (I1, I2), and the uses of the
                // type an instance's answer gives (I3), are checked in the
                // instance, which reads its lines again
                // (`Program::checked_instance`).
                for entry in self.instance_answers(&value, (selected, direct)) {
                    program.defer_line_to_instances(
                        owner,
                        (condition.owner, condition.used),
                        entry,
                        value.at,
                    );
                }
                // EXPR-1: the typed condition's place drops a grouping
                // written around it; the line keeps the written one, as
                // its spelling (SDOC-9: a runnable example's margins go).
                (value, condition.text().to_owned())
            }
            None => {
                let at = self.env.declaration.at;
                let unread = Expr {
                    kind: ExprKind::Unread,
                    ty: Type::Unknown,
                    at,
                    category: ValueCategory::Unsettled,
                    widened: false,
                };
                // The line wrote no condition: its text is empty.
                (unread, String::new())
            }
        };
        let (code, at) = match code.map(written) {
            Some(written) => {
                let at = written.at();
                let token = written
                    .tokens()
                    .find(|token| token.is_string())
                    .map(|token| Location::new(self.env.file, token.span));
                let code = match (written.term(), token) {
                    (Term::Atom(Literal::String(raw)), Some(token)) => {
                        // A literal the lexer could not read is reported there.
                        decode_string(raw.as_ref())
                            .ok()
                            .inspect(|code| self.check_listed_code(code, token))
                    }
                    _ => None,
                };
                (code.unwrap_or_default(), at)
            }
            None => (String::new(), condition.at),
        };
        self.failure_of_error(at);
        Expectation {
            condition,
            written: condition_text,
            code,
            at,
        }
    }

    /// GEN-7: what `condition`, read where a generic declaration is,
    /// leaves to each instance. A call whose candidate each instance
    /// selects, or whose answer a call of the declaration gives (a
    /// requirement's operation), leaves the candidate and what it asks of
    /// the call (I1, I2); one of an operator whose signature declares a
    /// result leaves the uses of the type the candidate gives too (I3).
    /// A requirement written with no `->` says nothing of the operator's
    /// result: its signature does. `from` is the count of selections
    /// recorded and of directly invoked anonymous bodies kept before the
    /// condition was read: such a body's calls are no part of the typed
    /// condition, and its selections are taken back once it is read
    /// (FN-7, UNIT-8).
    fn instance_answers(
        &self,
        condition: &Expr,
        (selected, direct): (usize, usize),
    ) -> Vec<crate::obligations::Entry> {
        use crate::obligations::Entry;
        if !self.env.instance().is_empty() || self.env.signature.generics.is_empty() {
            return Vec::new();
        }
        let mut operators: Vec<(usize, usize)> = self
            .results
            .selected_operators_from(selected)
            .iter()
            .map(|operator| (operator.module, operator.declaration))
            .collect();
        let mut statements = vec![crate::hir::Stmt::Expr(condition.clone())];
        statements.extend(
            self.results
                .direct_bodies_from(direct)
                .into_iter()
                .flatten(),
        );
        // Calls at any depth, an anonymous function's body's too.
        super::forwarded_packs::walk_nested_calls(&statements, &mut |call| {
            if let ExprKind::Call {
                callee: crate::hir::Callee::Required { operator, .. },
                ..
            } = &call.kind
            {
                operators.push(*operator);
            }
        });
        if operators.is_empty() {
            return Vec::new();
        }
        let program = self.env.program;
        let gives_result = |(module, declaration): (usize, usize)| {
            matches!(
                program.modules.get(module).and_then(|unit| unit.details.get(declaration)),
                Some(crate::Detail::Callable(signature)) if signature.result.is_some()
            )
        };
        let mut entries = vec![Entry::Select, Entry::Asks];
        if operators.into_iter().any(gives_result) {
            entries.push(Entry::ResultUse);
        }
        entries
    }

    /// FN-20, TYPE-8: only a box at the root of the line gets the
    /// `expect` diagnostic. Nested conditions follow CTRL-10 or CTRL-13.
    fn boolean_condition(&mut self, condition: Expr) -> Expr {
        if condition.ty != Type::Scalar(Scalar::Any) {
            return self.fit_condition(condition);
        }
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::TYPE_MISMATCH,
            condition.at,
            format!(
                "this is `{}`, and the condition of an `expect` is a `bool`",
                condition.ty
            ),
            "FN-20",
        ));
        condition
    }

    /// FN-20: "A graph's are checked where the graph is built, and a
    /// condition there reads only what is fixed then (FN-1): a connection
    /// rejects (`connection.as_constant`)."
    ///
    /// A connection anywhere in the condition rejects, one a statement of
    /// a block reads or makes among them, a temporal call bound to a local
    /// no one reads say, and not only one its value depends on. The body
    /// of a function the condition calls where it writes it has been
    /// checked as it was read ([`Typer::fixed_body`]); one reported since
    /// `reported`, the length of the diagnostics then, is not reported
    /// again.
    fn fixed_condition(&mut self, condition: &Expr, reported: usize) {
        if !self.modes.graph() || self.reports_connection_since(reported) {
            return;
        }
        if let Some(at) = self.first_connection(|visit| condition.walk(visit)) {
            self.report_connection(at);
        }
    }

    /// FN-20, as [`Typer::fixed_condition`]: the body of an anonymous
    /// function a graph's condition calls where it writes it, checked
    /// while its locals are in scope, as the typed call keeps no body. A
    /// cold `type(...)` operand is no part of the body, and reads
    /// nothing (TYPE-18). `reported` is the length of the diagnostics
    /// before the body was read.
    pub(super) fn fixed_body(&mut self, body: &[crate::hir::Stmt], reported: usize) {
        if !self.modes.expecting()
            || !self.modes.graph()
            || self.modes.type_query()
            || self.reports_connection_since(reported)
        {
            return;
        }
        if let Some(at) = self.first_connection(|visit| crate::hir::walk_statements(body, visit)) {
            self.report_connection(at);
        }
    }

    /// True when a `connection.as_constant` has been reported since the
    /// diagnostics were `reported` long: a nested body's.
    fn reports_connection_since(&self, reported: usize) -> bool {
        self.results.diagnostics.as_slice()[reported..]
            .iter()
            .any(|report| report.code == Code::Catalogued(codes::CONNECTION_AS_CONSTANT))
    }

    /// Where the first connection among the parts `walk` visits begins:
    /// the first part that is a connection and holds none. `walk` gives
    /// an outer part before those it holds, so the part found narrows
    /// while each next one is inside it.
    fn first_connection(&self, walk: impl FnOnce(&mut Visit<'_>)) -> Option<Location> {
        let mut found: Option<Location> = None;
        let mut settled = false;
        walk(&mut |part| {
            if settled || self.category(part) != ValueCategory::Connection {
                return;
            }
            match found {
                Some(outer) if !within(part.at, outer) => settled = true,
                _ => found = Some(part.at),
            }
        });
        found
    }

    /// Reports a connection a graph's condition reads at `at` (FN-20).
    fn report_connection(&mut self, at: Location) {
        self.results.diagnostics.emit(
            error(
                Category::Phase,
                codes::CONNECTION_AS_CONSTANT,
                at,
                format!(
                    "an `expect` of `{}` is checked where the graph is built, and this \
                     condition reads a connection",
                    self.env.declaration.name
                ),
                "FN-20",
            )
            .with_note(
                "a graph's condition reads its `const` parameters, its configuration and \
                 constants",
            ),
        );
    }

    /// FN-20: "The code is a string literal that is an accepted code of
    /// the module (`error_code.unknown`, ERR-16)".
    fn check_listed_code(&mut self, code: &str, at: Location) {
        if self.env.module.accepts_code(code) {
            return;
        }
        self.results.diagnostics.emit(
            error(
                Category::Name,
                codes::ERROR_CODE_UNKNOWN,
                at,
                format!("`{code}` is no accepted code of this module"),
                "FN-20",
            )
            .with_note(
                "a module accepts the catalogue's execution codes, the codes of its `errors` \
                 block, and those of the modules it imports (ERR-16)",
            ),
        );
    }

    /// FN-20: "One that gives a `result<U, E>` of another E takes no
    /// `expect`: the line rejects where it is declared
    /// (`result.propagation_type`)". A value function raises the line's
    /// `error` as its own failure, and E has no place for it. `any` is
    /// such an E (TYPE-8), and so is `list<T>`, which no instance makes an
    /// `error`. An E that may yet be `error`, `T` or `delta<T>`, is judged
    /// in an instance (#1333); one not known has been reported.
    fn failure_of_error(&mut self, at: Location) {
        if self.env.declaration.kind.role() != Some(crate::program::Role::Value) {
            return;
        }
        let Some(result @ Type::Result { error: failure, .. }) = self.env.signature.result.as_ref()
        else {
            return;
        };
        // A part not known has been reported. One that stays open is judged
        // in each instance ([`has_dependent_failure`]).
        let undecided = may_be_error(failure)
            || failure.any_part(&|part| matches!(part, Type::Unknown | Type::Hole), &|_| {
                false
            });
        if undecided || **failure == Type::Error {
            return;
        }
        self.results.diagnostics.emit(
            error(
                Category::Type,
                codes::RESULT_PROPAGATION_TYPE,
                at,
                format!(
                    "`{}` gives `{result}`, whose failure is `{failure}`, and an `expect` \
                     raises an `error`",
                    self.env.declaration.name
                ),
                "FN-20",
            )
            .with_note("a value function with an `expect` gives a `result<U, error>` or a U"),
        );
    }
}

/// FN-20, GEN-7: whether `declaration`, a value function that gives a
/// `result<U, E>`, has an E that is an `error` in some instances only.
/// Each instance judges its lines against its own E
/// (`result.propagation_type`).
pub(crate) fn has_dependent_failure(
    program: &Program,
    (module, declaration): (usize, usize),
) -> bool {
    let unit = &program.modules[module];
    let Some(crate::Detail::Callable(signature)) = unit.details.get(declaration) else {
        return false;
    };
    unit.declarations[declaration].kind.role() == Some(crate::program::Role::Value)
        && matches!(
            &signature.result,
            Some(Type::Result { error: failure, .. })
                if **failure != Type::Error && may_be_error(failure)
        )
}

/// True when `inner` lies inside `outer`, in the same file.
fn within(inner: Location, outer: Location) -> bool {
    inner.file == outer.file
        && outer.span.start <= inner.span.start
        && inner.span.end <= outer.span.end
}

/// True when `failure` is `error` or may become it once its generic
/// parameters are known: a parameter, and a type that normalizes to its
/// operand where that is `error`. TYPE-16 makes `delta<T>` of "a scalar,
/// an enum, a `result`, an `error` ... T itself", and `atomic<error>` and
/// `strip_null(error)` are `error` too ([`Type::atomic`], GEN-3). A
/// nullable, a list or any other container is never `error`.
fn may_be_error(failure: &Type) -> bool {
    match failure {
        Type::Error | Type::Parameter { .. } | Type::PackMember { .. } => true,
        Type::Delta(of) => match of.as_ref() {
            Type::RollingWindow { value, .. } => may_be_error(value),
            other => may_be_error(other),
        },
        Type::Atomic(inner) | Type::StripNull(inner) => may_be_error(inner),
        _ => false,
    }
}

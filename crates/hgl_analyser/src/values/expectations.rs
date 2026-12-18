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

use hgl_diagnostics::{Category, Location};
use hgl_lexer::literal::decode_string;

use super::Typer;
use super::fit::open;
use crate::body::{Slot, Term, terms::Literal};
use crate::hir::{Expectation, Expr, ExprKind, ValueCategory};
use crate::program::{Declaration, LocalKind, Phase, Program};
use crate::types::Type;
use crate::{codes, error};

/// The number of `expect` lines `declaration` writes (FN-20): none for a
/// stand-in or a declaration that has no owner.
pub(super) fn lines(program: &Program, declaration: &Declaration) -> u32 {
    let Some(owner) = declaration.owner else {
        return 0;
    };
    program
        .body_tree
        .owner(owner)
        .roots
        .iter()
        .filter(|(slot, _)| matches!(slot, Slot::Expect(_)))
        .count() as u32
}

impl Typer<'_> {
    /// The `expect` lines of the declaration being read, each checked,
    /// in the order written. `phase` is the declaration's: a graph's
    /// condition reads only what is fixed where it is built.
    ///
    /// The reader is a bare one: the body's reading has already checked
    /// what the declaration's header applies, and reports it once.
    pub(super) fn expectations(mut self, phase: Option<Phase>) -> Vec<Expectation> {
        let lines = lines(self.env.program, self.env.declaration);
        if lines == 0 {
            return Vec::new();
        }
        self.declare_parameters(phase == Some(Phase::Graph));
        // FN-20: "A condition is no hook": a node's hook mode stays off,
        // and its temporal parameters are read as values.
        self.modes.expecting = true;
        (0..lines).map(|line| self.expectation(line)).collect()
    }

    /// Declares the parameters as the body's reading does, parameters
    /// first. FN-20: "A parameter is its value there, in a node and a
    /// graph as in a value function"; in a graph a temporal one is a
    /// connection, which the condition cannot read (FN-1).
    fn declare_parameters(&mut self, graph: bool) {
        let signature = self.env.signature;
        for parameter in &signature.parameters {
            let ty = match parameter.pack {
                Some(_) => Type::Unknown,
                None => parameter.ty.clone(),
            };
            let kind = if parameter.var {
                LocalKind::Var
            } else {
                LocalKind::Parameter
            };
            let local = self.declare(&parameter.name, parameter.at, kind, ty, true);
            if graph && !parameter.constant && !matches!(parameter.ty, Type::Function(_)) {
                self.flow.locals[local].category = ValueCategory::Connection;
            }
        }
        self.flow.bound = self.bindings();
        self.modes.graph = graph;
    }

    /// Line `line`: its condition and its code.
    fn expectation(&mut self, line: u32) -> Expectation {
        let program = self.env.program;
        let condition = match self
            .env
            .declaration
            .source_root(program, Slot::Expect(line))
        {
            Some(condition) => {
                let value = self.condition(&condition);
                self.fixed_condition(&value);
                value
            }
            None => Expr {
                kind: ExprKind::Unread,
                ty: Type::Unknown,
                at: self.env.declaration.at,
                category: ValueCategory::Unsettled,
            },
        };
        let (code, at) = match self
            .env
            .declaration
            .source_root(program, Slot::ExpectCode(line))
        {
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
            code,
            at,
        }
    }

    /// FN-20: "A graph's are checked where the graph is built, and a
    /// condition there reads only what is fixed then (FN-1): a connection
    /// rejects (`connection.as_constant`)."
    fn fixed_condition(&mut self, condition: &Expr) {
        if !self.modes.graph || self.category(condition) != ValueCategory::Connection {
            return;
        }
        self.results.diagnostics.emit(
            error(
                Category::Phase,
                codes::CONNECTION_AS_CONSTANT,
                condition.at,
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
    /// `error` as its own failure, and E has no place for it. An E a
    /// generic parameter stands for is known only in an instance.
    fn failure_of_error(&mut self, at: Location) {
        if self.env.declaration.kind.role() != Some(crate::program::Role::Value) {
            return;
        }
        let Some(result @ Type::Result { error: failure, .. }) = self.env.signature.result.as_ref()
        else {
            return;
        };
        if open(failure) || **failure == Type::Error {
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

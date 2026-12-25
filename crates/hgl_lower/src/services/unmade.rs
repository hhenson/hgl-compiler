//! What a graph with no instance may call of services. Part of [`super`].
//!
//! ```text
//! a call that has no instance --[Bodies::unmade]--> Unmade, where the body
//!                                it would compose may call a service
//! ```
//!
//! A graph that is written by instance has none for a generic argument that
//! is a constant the compiler does not work out (UNIT-13), nor past the
//! target's limits (FN-17). What it calls is then not known by instance, so
//! its body is read as it is declared, only for whether it may call an
//! interface: a run that reaches such a call is not admitted (SVC-11 item 7).
//!
//! A declared body leaves some calls to its instances. Where the operator is
//! known, such a call is taken to be of any graph that implements it. One
//! that is not read at all is taken to call a service.

use std::collections::BTreeSet;

use hgl_analyser::hir::{Argument, Callee, Expr, ExprKind, Node, Stmt, walk_block_nodes_if};
use hgl_analyser::monomorphise::names_instance;
use hgl_analyser::{Phase, Program};
use hgl_diagnostics::Location;

use super::bodies::{Bodies, Id};

/// A call of a graph, or the `bind` of an adaptor, that has no instance and
/// whose body may call a service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Unmade {
    /// The call, or the `bind`.
    pub at: Location,
    /// The graph or the adaptor.
    pub declaration: Id,
    /// Why it has none.
    pub why: WhyUnmade,
}

/// Why a call has no instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum WhyUnmade {
    /// An argument that tells its instance from another is not worked out.
    Argument,
    /// The target's limits declined it (FN-17).
    Limits,
    /// It is past the instances the compiler follows (GEN-13).
    Followed,
}

impl Bodies<'_> {
    /// What the call at `at` of `callee`, for which [`Bodies::called`] has
    /// no body, leaves unknown. `None` where it is no graph, or one that
    /// calls no service. The functions among `arguments` are the caller's
    /// to read.
    pub(super) fn unmade(
        self,
        callee: &Callee,
        arguments: &[Argument],
        at: Location,
    ) -> Option<Unmade> {
        let declaration = callee.declaration()?;
        if !may_call_a_service(self.program, declaration) {
            return None;
        }
        let limit = self.made.callable_limit(self.program, callee, arguments);
        let why = if limit.is_some() {
            WhyUnmade::Limits
        } else if names_instance(self.program, callee, arguments) {
            WhyUnmade::Followed
        } else {
            WhyUnmade::Argument
        };
        Some(Unmade {
            at,
            declaration,
            why,
        })
    }
}

/// True where the declared body of `declaration`, or of a graph it composes
/// at any depth, may call an interface.
fn may_call_a_service(program: &Program, declaration: Id) -> bool {
    let mut search = Search {
        program,
        seen: BTreeSet::new(),
        waiting: Vec::new(),
        in_core: false,
        found: false,
    };
    search.declaration(declaration);
    while let Some((module, declaration)) = search.waiting.pop() {
        if search.found {
            break;
        }
        search.in_core = program.core() == Some(module);
        if let Some(Some(body)) = program.modules[module].bodies.get(declaration) {
            search.nodes(&body.statements, None);
        }
    }
    search.found
}

/// The search of [`may_call_a_service`].
struct Search<'a> {
    program: &'a Program,
    /// Each graph met.
    seen: BTreeSet<Id>,
    /// Those whose bodies are still to be read.
    waiting: Vec<Id>,
    /// The body being read is core's. It names no service of a program, so
    /// what is not read there is a call of a function it is given, which the
    /// body that gives the function shows.
    in_core: bool,
    found: bool,
}

impl Search<'_> {
    /// Meets a call of `declaration`.
    fn declaration(&mut self, (module, declaration): Id) {
        let unit = &self.program.modules[module];
        if unit.declarations[declaration].kind.interface().is_some() {
            self.found = true;
        } else if unit.phases.get(declaration).copied().flatten() == Some(Phase::Graph)
            && self.seen.insert((module, declaration))
        {
            self.waiting.push((module, declaration));
        }
    }

    /// Meets a call of a candidate of `operator` that its instance selects.
    fn operator(&mut self, operator: Id) {
        for (module, unit) in self.program.modules.iter().enumerate() {
            for (position, one) in unit.declarations.iter().enumerate() {
                let of = one.kind.candidate().and_then(|(_, of)| of);
                if of.is_some_and(|of| (of.module, of.declaration) == operator) {
                    self.declaration((module, position));
                }
            }
        }
    }

    /// Meets what no pass has read before the instance is made.
    fn unread(&mut self) {
        self.found |= !self.in_core;
    }

    fn nodes(&mut self, statements: &[Stmt], tail: Option<&Expr>) {
        walk_block_nodes_if(statements, tail, &mut |node| {
            match node {
                Node::Statement(Stmt::Unread { .. }) => self.unread(),
                Node::Statement(_) => {}
                Node::Expression(value) => self.value(value),
            }
            !self.found
        });
    }

    fn value(&mut self, value: &Expr) {
        match &value.kind {
            ExprKind::Call { callee, .. } => self.callee(callee),
            ExprKind::StaticCallable(callee) => self.callee(callee),
            ExprKind::Unread
            | ExprKind::DeferredPackRead
            | ExprKind::DeferredPackKeyLoop
            | ExprKind::DeferredPackCondition => self.unread(),
            _ => {}
        }
    }

    fn callee(&mut self, callee: &Callee) {
        match callee {
            Callee::Function { .. } | Callee::Candidate { .. } => {
                if let Some(declaration) = callee.declaration() {
                    self.declaration(declaration);
                }
            }
            Callee::Required { operator, .. } => self.operator(*operator),
            Callee::DeferredOperator(deferred) => {
                self.operator((deferred.identity.module, deferred.identity.declaration));
            }
            Callee::Anonymous(function) => self.nodes(&function.body.statements, None),
            // The call that gives the function shows what it is.
            Callee::Parameter { .. } => {}
            // A value function composes nothing.
            Callee::DeferredValue => {}
            Callee::DeferredPackCall | Callee::UnreadWithConnection | Callee::Unread => {
                self.unread();
            }
        }
    }
}

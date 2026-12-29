//! What a graph with no instance may call of services. Part of [`super`].
//!
//! ```text
//! a call that has no instance --[Bodies::unmade]--> Unmade, where the body
//!                                it would compose may call a service
//! ```
//!
//! A graph that is written by instance has none for a generic argument that
//! is worked out from a constant the compiler does not work out, `N + 1`
//! (UNIT-13), nor past the target's limits (FN-17). One that is that
//! constant itself, `N`, has an instance, which reads it (GEN-2). What it calls is then not known by instance, so
//! its body is read as it is declared, only for whether it may call an
//! interface: a run that reaches such a call is not admitted (SVC-11 item 7).
//!
//! A declared body leaves some calls to its instances. Where the operator is
//! known, such a call is taken to be of any graph that implements it. One
//! that is not read at all is taken to call a service.
//!
//! A function given to such a graph is asked for by no other call, so what it
//! calls is lost with the graph's body, and is reported with it.

use std::collections::BTreeSet;

use hgl_analyser::hir::{Argument, Callee, Expr, ExprKind, Node, Stmt, walk_block_nodes_if};
use hgl_analyser::monomorphise::Missing;
use hgl_analyser::{CallableLimit, Phase, Program};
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
    Limits(CallableLimit),
    /// It is past the instances the compiler follows (GEN-13).
    Followed,
    /// No body is available for a program-specific choice (GEN-39c, GEN-40).
    Implementation,
}

impl From<Missing> for WhyUnmade {
    fn from(missing: Missing) -> Self {
        match missing {
            Missing::Argument => WhyUnmade::Argument,
            Missing::Limit(limit) => WhyUnmade::Limits(limit),
            Missing::Followed => WhyUnmade::Followed,
        }
    }
}

/// A call of a function, or a function given where the call of it is not
/// written.
#[derive(Clone, Copy)]
pub(super) enum Use<'e> {
    /// A call with these arguments.
    Call(&'e [Argument]),
    /// Given to another call.
    Given,
}

impl Bodies<'_> {
    /// The call or the `bind` at `at` of `callee`, for which
    /// [`Bodies::called`] has no body, where that is because it has no
    /// instance. `None` where it is written once, has no body of HGL, or is
    /// one the pass was never asked for: the child of a native `map` or
    /// `reduce` that the pass does not read, and what that calls.
    pub(super) fn unmade(self, callee: &Callee, used: Use<'_>, at: Location) -> Option<Unmade> {
        let declaration = callee.declaration()?;
        let unit = &self.program.modules[declaration.0];
        unit.bodies.get(declaration.1)?.as_ref()?;
        if !self.made.instanced_call(self.program, callee) {
            return None;
        }
        let missing = match used {
            Use::Call(arguments) => self.made.missing(self.program, callee, arguments),
            Use::Given => self.made.missing_given(self.program, callee),
        }?;
        Some(Unmade {
            at,
            declaration,
            why: missing.into(),
        })
    }

    /// True where the declared body of `declaration`, or of a graph it
    /// composes at any depth, may call an interface.
    pub(super) fn may_call_a_service(self, declaration: Id) -> bool {
        may_call_a_service(self.program, declaration, false)
    }

    /// The table has selected precisely this block, even where it is
    /// the public declaration's own default (MESH-8).
    pub(super) fn implementation_calls_service(self, declaration: Id) -> bool {
        may_call_a_service(self.program, declaration, true)
    }
}

/// [`Bodies::may_call_a_service`].
fn may_call_a_service(program: &Program, declaration: Id, selected: bool) -> bool {
    let mut search = Search {
        program,
        seen: BTreeSet::new(),
        waiting: Vec::new(),
        in_core: false,
        found: false,
    };
    if selected {
        search.body(declaration);
    } else {
        search.declaration(declaration);
    }
    while let Some((module, declaration)) = search.waiting.pop() {
        if search.found {
            break;
        }
        search.in_core = program.core() == Some(module);
        if let Some(Some(body)) = program.modules[module].bodies.get(declaration) {
            let mut selected = body.clone();
            super::ordinary::select(program, &mut selected);
            search.nodes(&selected.statements, None);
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
    fn declaration(&mut self, id: Id) {
        // SVC-11, MESH-8: inside an unmade graph there may be no
        // concrete arguments to select a table. Include its candidates,
        // even for a declaration without a default block.
        if self.program.modules[id.0].declarations[id.1]
            .kind
            .chooses_per_program()
        {
            self.operator(id);
        }
        self.body(id);
    }

    fn body(&mut self, (module, declaration): Id) {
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
                    self.body((module, position));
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
            // A symbol whose operand's type its instance gives.
            ExprKind::DeferredBinary { identity, .. }
            | ExprKind::DeferredNegation { identity, .. } => {
                self.operator((identity.module, identity.declaration));
            }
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
            Callee::DeferredPackCall
            | Callee::UnreadWithConnection
            | Callee::UnreadWithoutResult
            | Callee::Unread => {
                self.unread();
            }
        }
    }
}

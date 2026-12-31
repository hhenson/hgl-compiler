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

use std::collections::{BTreeMap, BTreeSet};

use hgl_analyser::hir::{Argument, Callee, Expr, ExprKind, Node, Stmt, walk_block_nodes_if};
use hgl_analyser::monomorphise::Missing;
use hgl_analyser::{CallableLimit, Phase, Program};
use hgl_diagnostics::Location;

use super::bodies::{Bodies, Id};
use crate::work::{Work, note, note_all};

/// A call of a graph, or the `bind` of an adaptor, that has no instance and
/// whose body may call a service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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

impl Unmade {
    /// The call or the `bind` at `at` of `callee`, which has no instance for
    /// `missing`.
    pub(super) fn of(callee: &Callee, missing: Missing, at: Location) -> Option<Unmade> {
        Some(Unmade {
            at,
            declaration: callee.declaration()?,
            why: missing.into(),
        })
    }
}

impl Bodies<'_> {
    /// The call or the `bind` at `at` of `callee`, where it has no instance
    /// ([`Bodies::resolved`]).
    pub(super) fn unmade(self, callee: &Callee, used: Use<'_>, at: Location) -> Option<Unmade> {
        let missing = self.resolved(callee, used).err().flatten()?;
        Unmade::of(callee, missing, at)
    }

    /// True where the declared body of `declaration`, or of a graph it
    /// composes at any depth, may call an interface. What `searched` has is
    /// not looked for again, and what is found is added to it.
    pub(super) fn may_call_a_service(self, searched: &mut Searched, declaration: Id) -> bool {
        self.search(searched, declaration, false)
    }

    /// The table has selected precisely this block, even where it is
    /// the public declaration's own default (MESH-8).
    pub(super) fn implementation_calls_service(
        self,
        searched: &mut Searched,
        declaration: Id,
    ) -> bool {
        self.search(searched, declaration, true)
    }

    /// Searches from `declaration`, or where it is `selected` from its own
    /// block alone.
    fn search(self, searched: &mut Searched, declaration: Id, selected: bool) -> bool {
        // What is kept of a mesh or a dispatch is of its candidates too.
        let kept = !(selected && chooses(self.program, declaration));
        if kept && let Some(&known) = searched.0.get(&declaration) {
            return known;
        }
        let core = self.program.core();
        // Each module is looked at up to core's.
        let modules = self.program.modules.len();
        note_all(Work::CoreLookup, core.map_or(modules, |core| core + 1));
        let mut search = Search {
            program: self.program,
            core,
            searched,
            seen: BTreeSet::new(),
            operators: BTreeSet::new(),
            waiting: Vec::new(),
            in_core: false,
            found: false,
        };
        if selected {
            search.body(declaration);
        } else {
            search.declaration(declaration);
        }
        search.run();
        let Search { seen, found, .. } = search;
        if !found {
            // Whatever it met leads to no service either. Of a mesh or a
            // dispatch its own block may be all that was met.
            let met = seen.into_iter();
            let met = met.filter(|&met| !chooses(self.program, met));
            searched.0.extend(met.map(|met| (met, false)));
        }
        if kept {
            searched.0.insert(declaration, found);
        }
        found
    }
}

/// True where each program selects the implementation that a call of
/// `declaration` runs (GEN-39c, GEN-40).
fn chooses(program: &Program, (module, declaration): Id) -> bool {
    program.modules[module].declarations[declaration]
        .kind
        .chooses_per_program()
}

/// Of the declarations searched so far, whether a call of each may call an
/// interface. The declared bodies alone say it, so it holds wherever they are
/// called.
#[derive(Debug, Default)]
pub(super) struct Searched(BTreeMap<Id, bool>);

/// The search of [`Bodies::may_call_a_service`].
struct Search<'a> {
    program: &'a Program,
    /// Core's module.
    core: Option<usize>,
    /// What earlier searches found.
    searched: &'a Searched,
    /// Each graph met.
    seen: BTreeSet<Id>,
    /// Each operator whose candidates are met.
    operators: BTreeSet<Id>,
    /// Those whose bodies are still to be read.
    waiting: Vec<Id>,
    /// The body being read is core's. It names no service of a program, so
    /// what is not read there is a call of a function it is given, which the
    /// body that gives the function shows.
    in_core: bool,
    found: bool,
}

impl Search<'_> {
    /// Reads the bodies met until a service is found, or none is left.
    fn run(&mut self) {
        while !self.found
            && let Some((module, declaration)) = self.waiting.pop()
        {
            self.in_core = self.core == Some(module);
            if let Some(Some(body)) = self.program.modules[module].bodies.get(declaration) {
                let mut selected = body.clone();
                super::ordinary::select(self.program, &mut selected);
                self.nodes(&selected.statements);
            }
        }
    }

    /// Meets a call of `declaration`.
    fn declaration(&mut self, id: Id) {
        // SVC-11, MESH-8: inside an unmade graph there may be no
        // concrete arguments to select a table. Include its candidates,
        // even for a declaration without a default block.
        if chooses(self.program, id) {
            if let Some(&known) = self.searched.0.get(&id) {
                self.found |= known;
                return;
            }
            self.operator(id);
        }
        self.body(id);
    }

    /// Meets the block of a declaration, and of a mesh or a dispatch no more.
    fn body(&mut self, (module, declaration): Id) {
        let id = (module, declaration);
        if !chooses(self.program, id)
            && let Some(&known) = self.searched.0.get(&id)
        {
            self.found |= known;
            return;
        }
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
        if !self.operators.insert(operator) {
            return;
        }
        note(Work::OperatorScan);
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

    /// SVC-11, CTRL-5, CTRL-6: follow the same reachable statements as
    /// the service plan, including inside a selected block or switch.
    fn nodes(&mut self, statements: &[Stmt]) {
        self.block(statements, None);
    }

    fn block(&mut self, statements: &[Stmt], tail: Option<&Expr>) {
        let returns = statements.iter().position(|statement| {
            crate::graphs::always_returns(self.program, std::slice::from_ref(statement))
        });
        let (statements, tail) = match returns {
            Some(last) => (&statements[..=last], None),
            None => (statements, tail),
        };
        walk_block_nodes_if(statements, tail, &mut |node| {
            if self.found {
                return false;
            }
            match node {
                Node::Statement(statement) => {
                    note(Work::SearchedStatement);
                    match statement {
                        Stmt::Unread { .. } => self.unread(),
                        Stmt::Switch {
                            selector,
                            cases,
                            default,
                            ..
                        } => {
                            self.block(&[], Some(selector));
                            for case in cases {
                                self.block(&[], Some(&case.label));
                                self.nodes(&case.body);
                            }
                            if let Some(body) = default {
                                self.nodes(body);
                            }
                            return false;
                        }
                        Stmt::For { sequence, body, .. } => {
                            self.block(&[], Some(sequence));
                            self.nodes(body);
                            return false;
                        }
                        Stmt::While {
                            condition, body, ..
                        } => {
                            self.block(&[], condition.as_ref());
                            self.nodes(body);
                            return false;
                        }
                        _ => {}
                    }
                }
                Node::Expression(value) => {
                    if let ExprKind::Block {
                        statements, value, ..
                    } = &value.kind
                    {
                        self.block(statements, value.as_deref());
                        return false;
                    }
                    self.value(value);
                }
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
        note(Work::SearchedCall);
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
            Callee::Anonymous(function) => self.nodes(&function.body.statements),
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

//! Which statements of a graph make a call in wiring that can be told from its
//! absence: of the run's store, of `write`, or of a provider's function (FN-3,
//! FN-9, DBG-2, NATIVE-7). Part of lowering: where such statements stand in or
//! after the branches of a returning selection, `selection` has a target make
//! each call once and in the order written (CTRL-5). Any other ordinary value is
//! the same however often it is evaluated.
//!
//! The answer may be yes for a statement that makes none, which costs a target a
//! second wiring of the branches, and is yes where the callee is not known.

use hgl_analyser::hir::{Callee, Expr, ExprKind, Node, Stmt, walk_statement_nodes};
use hgl_analyser::{DeclarationKind, Phase, Program};

/// Core's functions that make such a call themselves: those of the store, and
/// the one that writes to a process stream. A call of another `get` or `has` is
/// taken for one of the store's.
const CORE: &[&str] = &["get", "has", "put", "_store_put", "write"];

/// Whether wiring `statements`, and the graphs and value functions that they
/// call, can make a call that wiring has to make once.
pub(crate) fn acts(program: &Program, statements: &[Stmt]) -> bool {
    Search {
        program,
        seen: Vec::new(),
    }
    .statements(statements, false)
}

struct Search<'p> {
    program: &'p Program,
    /// The declarations followed, each once.
    seen: Vec<(usize, usize)>,
}

impl Search<'_> {
    /// `core` is true in the body of a function of core's, whose callees that an
    /// instance selects are core's operators.
    fn statements(&mut self, statements: &[Stmt], core: bool) -> bool {
        let mut called = Vec::new();
        let mut bodies = Vec::new();
        let mut unknown = false;
        walk_statement_nodes(statements, &mut |node| {
            let Node::Expression(Expr { kind, .. }) = node else {
                return;
            };
            let callee = match kind {
                // FN-6: a lifted call runs in its node.
                ExprKind::Call { lifted: true, .. } => return,
                ExprKind::Call { callee, .. } => callee,
                // FN-17: a function given to a graph, which may call it.
                ExprKind::StaticCallable(callee) => callee.as_ref(),
                ExprKind::DeferredBinary { .. } | ExprKind::DeferredNegation { .. } => {
                    unknown = true;
                    return;
                }
                _ => return,
            };
            match (callee, callee.declaration()) {
                (Callee::Anonymous(function), _) => bodies.push(&function.body),
                (_, Some(declared)) => called.push(declared),
                (_, None) => unknown = true,
            }
        });
        (unknown && !core)
            || bodies
                .into_iter()
                .any(|body| self.statements(&body.statements, core))
            || called.into_iter().any(|declared| self.declared(declared))
    }

    fn declared(&mut self, (module, declaration): (usize, usize)) -> bool {
        if self.seen.contains(&(module, declaration)) {
            return false;
        }
        self.seen.push((module, declaration));
        let program = self.program;
        let core = program.core() == Some(module);
        let unit = &program.modules[module];
        let declared = &unit.declarations[declaration];
        if core && CORE.contains(&declared.name.as_str()) {
            return true;
        }
        if let DeclarationKind::NativeFunction(role) | DeclarationKind::NativeCandidate(role, _) =
            declared.kind
        {
            return !core && role == hgl_analyser::Role::Value;
        }
        // A node's hooks run in its cycles.
        if unit.phases.get(declaration).copied().flatten() == Some(Phase::Node) {
            return false;
        }
        // FN-20: an `expect` line is evaluated where its graph is wired.
        unit.expectations
            .get(declaration)
            .is_some_and(|expected| !core && !expected.lines.is_empty())
            || unit
                .bodies
                .get(declaration)
                .and_then(Option::as_ref)
                .is_some_and(|body| self.statements(&body.statements, core))
    }
}

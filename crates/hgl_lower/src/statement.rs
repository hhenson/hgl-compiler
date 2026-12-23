//! One statement of a graph, as the steps it is (FN-3, CTRL-1). Part of
//! lowering: it asks `selection` and `wire` in turn, and says what a
//! statement is that wires nothing.
//!
//! ```text
//! graph statement --[lower]--> Walked { Statement { steps }, ends } --> (target prints)
//! ```
//!
//! A target's walk asks [`lower`] once for each statement and prints the
//! steps. What is left to the walk is [`Step::Hir`]: an `if`, a `switch`, a
//! `while` or a block over ordinary values, and a loop whose members change
//! (#1290). The next moves of #1657 take those, and then the walk.

use hgl_analyser::hir::{Expr, ExprKind, Local, Stmt};
use hgl_diagnostics::Location;

use crate::reasons::{self, Reason};
use crate::selection::{self, Site, Step};
use crate::wire::{self, Unwritten};

/// One statement of a graph as it is written. Its temps are its own.
#[derive(Debug, Clone)]
pub struct Statement {
    /// Where it is: a declaration at the name it declares.
    pub at: Location,
    /// What it does, in order. A step that is a statement whole
    /// ([`Step::Evaluate`], [`Step::Reserve`], [`Step::Leave`],
    /// [`Step::Refused`] and [`Step::Hir`]) stands alone.
    pub steps: Vec<Step>,
}

/// `let k = n + 1`, `i = i + 1`, `xs[0] = 2`, `put(global_state, "a", n)`,
/// `inject global_state`: evaluated once, where it stands, when the graph
/// it is in is built (FN-3, FN-9).
#[derive(Debug, Clone)]
pub struct Evaluate {
    /// The statement: value code stays in the analysed form. It gives and
    /// takes no connection. An `if`, a block or a loop inside its value may
    /// still hold statements that wire, which the walk writes (#1657).
    pub statement: Stmt,
}

/// A statement, and what the target's walk does after it. It goes with
/// the walk (#1657).
#[derive(Debug, Clone)]
pub struct Walked {
    /// The statement.
    pub statement: Statement,
    /// True where the statements after it are in its branches and are not
    /// written again (CTRL-5, CTRL-14). A [`Step::Hir`] is then the
    /// statement rewritten with them in it.
    pub ends: bool,
}

/// Lowers `statement`, which `rest` follows in its run. `in_value` is true
/// inside an ordinary expression, whose `return` gives that expression's
/// value and not the graph's.
pub fn lower(site: &Site, statement: &Stmt, rest: &[Stmt], in_value: bool) -> Walked {
    let (steps, ends) = match selection::statement(site, statement, rest) {
        Some((step, ends)) => (vec![step], ends),
        None => {
            let steps = match wire::statement(site, statement, in_value) {
                Ok(Some(steps)) => steps,
                Ok(None) => vec![unwired(statement, site.locals)],
                Err(error) => vec![Step::Refused {
                    error,
                    first: Vec::new(),
                }],
            };
            (steps, false)
        }
    };
    let walked = Walked {
        statement: Statement {
            at: statement_at(statement, site.locals),
            steps,
        },
        ends,
    };
    crate::check::debug_statement(&walked, site);
    walked
}

/// A statement that neither selects nor wires.
fn unwired(statement: &Stmt, locals: &[Local]) -> Step {
    match statement {
        // FN-7, CTRL-5.
        Stmt::Return { value: None, .. } => Step::Leave,
        // CTRL-1, CTRL-10 to CTRL-12: these hold statements.
        Stmt::Switch { .. }
        | Stmt::While { .. }
        | Stmt::Expr(Expr {
            kind: ExprKind::If { .. } | ExprKind::Block { .. },
            ..
        }) => Step::Hir(statement.clone()),
        // FN-3: a connection that nothing takes, or that value code would.
        Stmt::Expr(value)
        | Stmt::Return {
            value: Some(value), ..
        } if value.is_connection() => refused(value.at, &reasons::CONNECTION_HERE),
        Stmt::Declare { .. }
        | Stmt::Assign { .. }
        | Stmt::AssignPlace { .. }
        | Stmt::Expr(_)
        | Stmt::Inject { .. }
        | Stmt::Return { .. } => Step::Evaluate(Evaluate {
            statement: statement.clone(),
        }),
        // A loop is `each`'s and an adaptor's outputs are its plan's
        // (`services`). The analyser leaves no other of these in a graph
        // but a statement it could not read.
        Stmt::For { .. }
        | Stmt::Hook { .. }
        | Stmt::Assert { .. }
        | Stmt::AssertRaises { .. }
        | Stmt::Yield { .. }
        | Stmt::Bind(_)
        | Stmt::Output { .. }
        | Stmt::ChannelStatus { .. }
        | Stmt::Unread { .. } => refused(statement_at(statement, locals), &reasons::WIRE_STATEMENT),
    }
}

fn refused(at: Location, reason: &'static Reason) -> Step {
    Step::Refused {
        error: Unwritten::new(at, reason),
        first: Vec::new(),
    }
}

/// Where `statement` is written: a declaration where the name it
/// declares is, `locals` being the body's.
pub fn statement_at(statement: &Stmt, locals: &[Local]) -> Location {
    match statement {
        Stmt::Declare { local, .. } => locals[*local].at,
        Stmt::Assign { at, .. }
        | Stmt::AssignPlace { at, .. }
        | Stmt::Inject { at, .. }
        | Stmt::Hook { at, .. }
        | Stmt::Return { at, .. }
        | Stmt::Assert { at, .. }
        | Stmt::AssertRaises { at, .. }
        | Stmt::Yield { at, .. }
        | Stmt::For { at, .. }
        | Stmt::While { at, .. }
        | Stmt::Switch { at, .. }
        | Stmt::Output { at, .. }
        | Stmt::ChannelStatus { at, .. }
        | Stmt::Unread { at } => *at,
        Stmt::Bind(bind) => bind.at,
        Stmt::Expr(value) => value.at,
    }
}

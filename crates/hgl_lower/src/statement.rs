//! One statement of a graph, as the steps it is (FN-3, CTRL-1). Part of
//! lowering: it asks `selection`, `wire` and `choice` in turn, and says what
//! a statement is that wires nothing.
//!
//! ```text
//! graph statement --[lower]--> Statement { steps, ends } --> (target prints)
//! ```
//!
//! [`run`] is the walk: each statement of a graph's body
//! ([`GraphBody`](crate::body::GraphBody)), or of what one holds, with what
//! those before it bind. All that a statement holds is lowered with it: an
//! arm, a block, a selection's children and a loop's passes.

use std::borrow::Cow;

use hgl_analyser::hir::{
    BinaryOperator, Body, Expr, ExprKind, Local, LocalId, Node, Stmt, walk_block_nodes_if,
    walk_statement_nodes,
};
use hgl_diagnostics::Location;

use crate::choice;
use crate::code;
use crate::graphs::{always_evaluates_right, plain, returning, value_statements};
use crate::reasons::{self, Reason};
use crate::selection::{self, Selected, Site, Step, bind_expression, bind_statement};
use crate::wire::{self, Operand, Temp, Unwritten, Wired};
use crate::work::{Work, note_all, note_statement};

/// One statement of a graph as it is written. Its temps are its own.
#[derive(Debug, Clone)]
pub struct Statement {
    /// Where it is: a declaration at the name it declares.
    pub at: Location,
    /// What it does, in order. A step that is a statement whole
    /// ([`Step::Evaluate`], [`Step::Reserve`], [`Step::Leave`] and
    /// [`Step::Refused`]) stands alone.
    pub steps: Vec<Step>,
    /// True where the statements after it are in its branches or its arms and
    /// are not written again (CTRL-5, CTRL-14). A [`Step::Choice`] or a
    /// [`Step::Block`] is then the statement rewritten with them in it.
    pub ends: bool,
    /// ERR-10: a standalone call with a result and no assignment or return
    /// in the statement itself.
    pub(crate) discarded_call: bool,
}

impl Statement {
    /// Makes a synthetic statement at `at` that reserves a local for a
    /// switch binding (UNIT-12).
    pub fn reserve_binding(at: Location, step: Step) -> Self {
        Self {
            at,
            steps: vec![step],
            ends: false,
            discarded_call: false,
        }
    }

    /// CTRL-3, CTRL-13: true where `from`, an operand taken in it, is a
    /// connection that never ticks, which the source does not write.
    pub fn silent(&self, from: &Operand) -> bool {
        self.gives(from, |what| matches!(what, Wired::Silent { .. }))
    }

    /// FN-3: true where `from`, an operand taken in it, is an ordinary value
    /// as a constant.
    pub fn constant(&self, from: &Operand) -> bool {
        self.gives(from, |what| matches!(what, Wired::Constant { .. }))
    }

    /// Whether `test` holds of the wire `from` names, or of what that views.
    fn gives<'a>(&'a self, mut from: &'a Operand, test: impl Fn(&Wired) -> bool) -> bool {
        while let Operand::Temp {
            name: Temp(name), ..
        } = from
            && let Some(Step::Wire(wire)) = self.steps.get(*name as usize)
        {
            match &wire.what {
                Wired::View { of: Ok(of), .. } | Wired::Unsized { of: Ok(of), .. } => from = of,
                what => return test(what),
            }
        }
        false
    }
}

/// `let k = n + 1`, `i = i + 1`, `xs[0] = 2`, `put(global_state, "a", n)`,
/// `inject global_state`: evaluated once, where it stands, when the graph
/// it is in is built (FN-3, FN-9).
#[derive(Debug, Clone)]
pub struct Evaluate {
    /// The statement: value code stays in the analysed form. It gives and
    /// takes no connection outside `inside`.
    pub statement: Stmt,
    /// What of it wires.
    pub inside: Vec<Inside>,
}

impl Evaluate {
    /// FN-3, EXPR-3. What the statement does, for a target that reads no typed tree, in a
    /// graph whose locals are `locals`: a `let` or a `var`, an assignment to a `var` or to
    /// a part of one, or a call for its effect. The locals beside it keep their places.
    /// An `inject` of the run's store does nothing by itself (FN-9).
    ///
    /// `None` where something in it wires or returns from the graph, and for a form
    /// that has no plan.
    pub fn plan(
        &self,
        lowered: &crate::Lowered,
        locals: &[Local],
    ) -> Option<(Vec<crate::nodes::Local>, code::Block)> {
        let statements = std::slice::from_ref(&self.statement);
        let mut returns = false;
        walk_statement_nodes(statements, &mut |node| {
            returns |= matches!(node, Node::Statement(Stmt::Return { .. }));
        });
        if returns || !self.inside.is_empty() {
            return None;
        }
        if matches!(self.statement, Stmt::Inject { .. }) {
            return Some((Vec::new(), code::Block::default()));
        }
        let body = Body {
            locals: locals.to_vec(),
            statements: statements.to_vec(),
        };
        let (locals, block) = code::isolated_statements(lowered, &body);
        let planned = |statement: &code::Statement| {
            statement.plan.is_some() || !matches!(statement.kind, code::StatementKind::Typed(_))
        };
        let whole = block.statements.iter().all(planned);
        whole.then_some((locals, block))
    }
}

/// Value code at a place of a graph, evaluated where it stands (EXPR-2).
#[derive(Debug, Clone)]
pub struct Ordinary {
    /// The value, in the analysed form.
    pub value: Expr,
    /// What of it wires.
    pub inside: Vec<Inside>,
    /// EXPR-2: how many steps of its run come before it in the order written. An argument
    /// written after it can have producers of its own, which stand between it and the step
    /// that takes it.
    pub after: usize,
}

/// An `if` or a block of value code whose statements wire. A target that
/// reaches it there writes these statements, the last of which on each path
/// is the `return` that gives its value. A test of a plain connection's
/// struct is one too, `shape is Round` or `(shape as Round) == null`: its one
/// statement wires what is asked and ends in the question (EXPR-34.8,
/// [`StructOp::Test`](crate::wire::StructOp::Test)). Nearly every program has
/// none.
#[derive(Debug, Clone)]
pub struct Inside {
    /// Where the `if`, the block or the test is, which names it within its
    /// [`Evaluate`] or [`Ordinary`]: a continuation can copy a statement.
    pub at: Location,
    /// Its statements.
    pub body: Vec<Statement>,
}

/// Lowers one statement on its own in tests, with `rest` as its continuation.
#[cfg(test)]
pub(crate) fn lower_with_rest(
    site: &Site,
    statement: &Stmt,
    rest: &[Stmt],
    in_value: bool,
) -> Statement {
    let reads = selection::case_binding_reads(rest, None);
    lower(
        site,
        statement,
        rest,
        &|local| reads(0, local),
        None,
        in_value,
    )
}

/// Lowers `statement`, which `rest` follows in its run. Reads in `rest` and
/// `outer_reads` beyond this list are visible to ordinary cases (UNIT-12).
/// `in_value` is true inside an ordinary expression, whose `return` gives its value.
pub(crate) fn lower(
    site: &Site,
    statement: &Stmt,
    rest: &[Stmt],
    reads_rest: &dyn Fn(LocalId) -> bool,
    outer_reads: Option<&dyn Fn(LocalId) -> bool>,
    in_value: bool,
) -> Statement {
    let follows = |local| reads_rest(local) || outer_reads.is_some_and(|outer| outer(local));
    let case_reads =
        (!rest.is_empty() || outer_reads.is_some()).then_some(&follows as &dyn Fn(LocalId) -> bool);
    let (steps, ends) = match selection::statement(site, statement, rest, case_reads, in_value) {
        Some(Selected::Steps(steps, ends)) => (steps, ends),
        // CTRL-5: `Again` has copied `rest`. Its statements now account for
        // those uses at their new positions; only the outer reads carry over.
        Some(Selected::Again(statement)) => (
            lower(site, &statement, &[], &|_| false, outer_reads, in_value).steps,
            true,
        ),
        None => {
            let steps = match wire::statement(site, statement, in_value) {
                Ok(Some(steps)) => steps,
                Ok(None) => vec![unwired(site, statement, case_reads, in_value)],
                Err(error) => vec![Step::Refused {
                    error,
                    first: Vec::new(),
                }],
            };
            let ends = case_reads.is_some() && steps.iter().any(selection::refuses_case_binding);
            (steps, ends)
        }
    };
    Statement {
        at: statement_at(statement, site.locals),
        steps,
        ends,
        discarded_call: crate::dropped_calls::candidate(site.program, statement),
    }
}

/// Lowers `statements`, a run in the graph `site` is in, each with what the
/// ones before it bind. Gives them, and what is bound at their end.
pub(crate) fn run<'s>(
    site: &Site<'s>,
    statements: &[Stmt],
    in_value: bool,
) -> (Vec<Statement>, Cow<'s, [LocalId]>) {
    run_with_case_reads(site, statements, None, in_value)
}

/// Lowers the statements before a result, including uses in that result
/// when checking for escapes from temporal switches (UNIT-12).
pub(crate) fn run_with_tail<'s>(
    site: &Site<'s>,
    statements: &[Stmt],
    tail: Option<&Expr>,
    in_value: bool,
) -> (Vec<Statement>, Cow<'s, [LocalId]>) {
    let Some(tail) = tail else {
        return run(site, statements, in_value);
    };
    let reads = selection::case_binding_reads(&[], Some(tail));
    run_with_case_reads(site, statements, Some(&|local| reads(0, local)), in_value)
}

/// [`run_with_tail`] of the statements of `segments`, one list after another:
/// those of blocks that stand each in the value of the one before. None is
/// copied, and none returns from the graph (EXPR-17).
pub(crate) fn run_segments<'s>(
    site: &Site<'s>,
    segments: &[&[Stmt]],
    tail: Option<&Expr>,
    in_value: bool,
) -> (Vec<Statement>, Cow<'s, [LocalId]>) {
    let reads = selection::case_binding_reads(&[], tail);
    run_lists(site, segments, Some(&|local| reads(0, local)), in_value)
}

/// Keeps a case-binding refusal and its labels before a synthetic result
/// slot. The caller supplies a silent connection in place of the skipped result.
pub(crate) fn result_after_case_refusal(body: &mut [Statement]) -> bool {
    if let Some(last) = body.last_mut()
        && last.steps.iter().any(selection::refuses_case_binding)
    {
        last.ends = false;
        true
    } else {
        false
    }
}

/// Lowers a run with later uses in an enclosing ordinary case or a result
/// available for case-binding checks (UNIT-12, EXPR-17).
pub(crate) fn run_with_case_reads<'s>(
    site: &Site<'s>,
    statements: &[Stmt],
    outer_reads: Option<&dyn Fn(LocalId) -> bool>,
    in_value: bool,
) -> (Vec<Statement>, Cow<'s, [LocalId]>) {
    run_lists(site, &[statements], outer_reads, in_value)
}

/// The one run of the lists of `segments`, one after another. They share what
/// is bound so far and the index of later uses.
fn run_lists<'s>(
    site: &Site<'s>,
    segments: &[&[Stmt]],
    outer_reads: Option<&dyn Fn(LocalId) -> bool>,
    in_value: bool,
) -> (Vec<Statement>, Cow<'s, [LocalId]>) {
    // Copied at the first statement that something can follow.
    let mut bound = Cow::Borrowed(site.bound);
    let mut lowered = Vec::new();
    let reads = selection::case_binding_reads_in(segments);
    let mut position = 0;
    for statements in segments {
        for (index, statement) in statements.iter().enumerate() {
            note_statement(statement);
            position += 1;
            let next_position = position;
            let here = Site {
                bound: &bound,
                ..*site
            };
            let next = lower(
                &here,
                statement,
                &statements[index + 1..],
                &|local| reads(next_position, local),
                outer_reads,
                in_value,
            );
            let ends = next.ends;
            lowered.push(next);
            if ends {
                return (lowered, bound);
            }
            if !matches!(statement, Stmt::Return { .. }) {
                if let Cow::Borrowed(before) = &bound {
                    note_all(Work::CopiedBound, before.len());
                }
                bind_statement(bound.to_mut(), statement);
            }
        }
    }
    (lowered, bound)
}

/// `value`, value code at `site`.
pub(crate) fn ordinary(site: &Site, value: &Expr) -> Ordinary {
    let mut finder = Finder::new(site);
    finder.nodes(&[], Some(value));
    Ordinary {
        value: value.clone(),
        inside: finder.found,
        after: 0,
    }
}

/// `statement`, value code at `site`.
fn evaluate(site: &Site, statement: &Stmt) -> Evaluate {
    let mut finder = Finder::new(site);
    finder.nodes(std::slice::from_ref(statement), None);
    Evaluate {
        statement: statement.clone(),
        inside: finder.found,
    }
}

/// Finds the outermost `if`s and blocks of value code whose statements wire,
/// in the order they are evaluated, with what is bound at each.
struct Finder<'a, 'p> {
    site: &'a Site<'p>,
    bound: Cow<'a, [LocalId]>,
    found: Vec<Inside>,
}

impl<'a, 'p> Finder<'a, 'p> {
    fn new(site: &'a Site<'p>) -> Self {
        Self {
            site,
            bound: Cow::Borrowed(site.bound),
            found: Vec::new(),
        }
    }

    fn nodes(&mut self, statements: &[Stmt], value: Option<&Expr>) {
        walk_block_nodes_if(statements, value, &mut |node| match node {
            Node::Expression(value) => self.descends(value),
            Node::Statement(_) => true,
        });
    }

    /// Looks at `value` itself; true where what it holds is looked at next.
    fn descends(&mut self, value: &Expr) -> bool {
        let here = Site {
            bound: &self.bound,
            ..*self.site
        };
        if let Some(steps) = wire::question(&here, value) {
            if !self.found.iter().any(|found| found.at == value.at) {
                self.found.push(Inside {
                    at: value.at,
                    body: vec![Statement {
                        at: value.at,
                        steps,
                        ends: false,
                        discarded_call: false,
                    }],
                });
            }
            return false;
        }
        match &value.kind {
            // EXPR-6: what the right operand binds is bound only where it is
            // evaluated.
            ExprKind::Binary {
                operator: operator @ (BinaryOperator::And | BinaryOperator::Or),
                left,
                right,
                ..
            } => {
                self.nodes(&[], Some(left));
                let bound = self.bound.clone();
                self.nodes(&[], Some(right));
                if !always_evaluates_right(*operator, left) {
                    self.bound = bound;
                }
                false
            }
            // CTRL-10: value code writes an `if` of values alone as one value.
            ExprKind::If {
                condition,
                then,
                otherwise,
                ..
            } if plain(then) && otherwise.as_deref().is_none_or(plain) => {
                self.nodes(&[], Some(condition));
                let bound = self.bound.clone();
                for arm in std::iter::once(&**then).chain(otherwise.as_deref()) {
                    self.bound.clone_from(&bound);
                    self.nodes(&[], Some(arm));
                }
                self.bound = bound;
                bind_expression(&mut self.bound, value);
                false
            }
            ExprKind::Block { statements, .. } if statements.is_empty() => true,
            ExprKind::If { .. } | ExprKind::Block { .. } => {
                // The target refuses one that returns from the graph.
                // One already found stands in the place of a compound
                // assignment, which its value reads again (EXPR-18).
                if !self.found.iter().any(|found| found.at == value.at)
                    && let Some(statements) = value_statements(value)
                    && !returning(Some(value))
                {
                    let site = Site {
                        bound: &self.bound,
                        ..*self.site
                    };
                    let (body, _) = run(&site, &statements, true);
                    if body.iter().any(wires) {
                        self.found.push(Inside { at: value.at, body });
                    }
                }
                bind_expression(&mut self.bound, value);
                false
            }
            // EXPR-17: an entry is evaluated in each pass, with its names.
            ExprKind::ListComprehension {
                names,
                sequence,
                entry,
                ..
            } => {
                self.nodes(&[], Some(sequence));
                let mut bound = self.bound.to_vec();
                bound.extend(names);
                let site = Site {
                    bound: &bound,
                    unrolled: true,
                    ..*self.site
                };
                let mut pass = Finder::new(&site);
                pass.nodes(&[], Some(entry));
                for found in pass.found {
                    if !self.found.iter().any(|other| other.at == found.at) {
                        self.found.push(found);
                    }
                }
                false
            }
            _ => true,
        }
    }
}

/// True where writing `statement`, one inside value code, wires
/// something or reports what a graph cannot hold: it is more than the value
/// code it is written as.
fn wires(statement: &Statement) -> bool {
    let any = |body: &[Statement]| body.iter().any(wires);
    statement.steps.iter().any(|step| match step {
        Step::Evaluate(evaluate) => !evaluate.inside.is_empty(),
        Step::Leave => false,
        Step::Choice(choice) => {
            !choice.on.inside.is_empty() || choice.arms.iter().any(|arm| any(&arm.body))
        }
        Step::Block(block) => any(&block.body),
        Step::Each(each) => each.wires(any),
        _ => true,
    })
}

/// A statement that neither selects nor wires. One that holds statements
/// (CTRL-1, CTRL-10 to CTRL-12) has them lowered.
fn unwired(
    site: &Site,
    statement: &Stmt,
    case_reads: Option<&dyn Fn(LocalId) -> bool>,
    in_value: bool,
) -> Step {
    if let Some(step) = choice::statement(site, statement, case_reads, in_value) {
        return step;
    }
    match statement {
        // FN-7, CTRL-5.
        Stmt::Return { value: None, .. } => Step::Leave,
        // CTRL-12.
        Stmt::While {
            condition: Some(condition),
            body,
            at,
        } => Step::Each(crate::each::repeated(site, condition, body, in_value, *at)),
        // FN-3: a connection that nothing takes, or that value code would.
        Stmt::Expr(value)
        | Stmt::Return {
            value: Some(value), ..
        } if value.is_connection() => refused(value.at, &reasons::CONNECTION_HERE),
        // EXPR-15: `wire` rebinds the `var` that each such place is in.
        Stmt::AssignPlace { place, at, .. } if place.is_connection() => Step::Refused {
            error: Unwritten::ruled_out(*at, "EXPR-15"),
            first: Vec::new(),
        },
        Stmt::Declare { .. }
        | Stmt::Assign { .. }
        | Stmt::AssignPlace { .. }
        | Stmt::Expr(_)
        | Stmt::Inject { .. }
        | Stmt::Return { .. } => Step::Evaluate(evaluate(site, statement)),
        // A loop is `each`'s, a `switch` `choice`'s, and an adaptor's outputs are its plan's
        // (`services`). The analyser leaves no other of these in a graph
        // but a statement it could not read.
        Stmt::For { .. }
        | Stmt::While { .. }
        | Stmt::Switch { .. }
        | Stmt::Hook { .. }
        | Stmt::Assert { .. }
        | Stmt::AssertRaises { .. }
        | Stmt::Yield { .. }
        | Stmt::Bind(_)
        | Stmt::Output { .. }
        | Stmt::ChannelStatus { .. }
        | Stmt::Unread { .. } => Step::Refused {
            error: Unwritten::ruled_out(statement_at(statement, site.locals), "FN-3"),
            first: Vec::new(),
        },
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

//! Expose the continuation of a temporal return to selection lowering
//! (CTRL-5, CTRL-14, CTRL-15). Pass-local names are fresh in each copy,
//! while every pass reads and rebinds the same enclosing locals.

use hgl_analyser::ConstInputs;
use std::{borrow::Cow, collections::HashMap, rc::Rc};

use hgl_analyser::hir::{
    Body, Expr, ExprKind, Local, LocalId, Node, NodeMut, Stmt, Value, ValueCategory, remap_locals,
    walk_block_nodes_if, walk_statement_nodes, walk_statement_nodes_mut,
};
use hgl_analyser::{LocalKind, Program, Scalar, Type};
use hgl_diagnostics::Location;

use super::positions;
use crate::graphs::{always_returns, held_argument, returning_temporal_if, temporal_return};
use crate::reasons;
use crate::selection::{Unwritten, continuation_arms};
use crate::work::{Work, note_all};

/// FN-3, CTRL-5: gives each returning `if` that is an argument, and has to be
/// held ([`held_argument`]), a `let` of its own before its statement. A graph
/// with none stays borrowed.
fn hold_arguments<'a>(program: &Program, body: &'a Body) -> Cow<'a, Body> {
    let mut held = Cow::Borrowed(body);
    // Looks first, as few graphs have one and each body is asked about.
    let mut candidate = false;
    walk_statement_nodes(&body.statements, &mut |node| {
        if let Node::Expression(Expr {
            kind: ExprKind::Call { arguments, .. },
            ..
        }) = node
        {
            candidate |= arguments
                .iter()
                .any(|argument| returning_temporal_if(&argument.value));
        }
    });
    if !candidate {
        return held;
    }
    let mut changed = false;
    let mut whole = body.clone();
    let Body {
        locals, statements, ..
    } = &mut whole;
    each_run(statements, &mut |run, tail| {
        let mut out = Vec::new();
        let mut hold = |mut statement: Stmt, out: &mut Vec<Stmt>| {
            while let Some([value, rest]) =
                held_argument(program, &statement, &mut |local| fresh(locals, local))
            {
                changed = true;
                out.push(value);
                statement = rest;
            }
            statement
        };
        for statement in std::mem::take(run) {
            let statement = hold(statement, &mut out);
            out.push(statement);
        }
        if let Some(tail) = tail {
            let Stmt::Expr(value) = hold(Stmt::Expr(tail.clone()), &mut out) else {
                unreachable!("a held argument leaves its statement as it was")
            };
            *tail = value;
        }
        *run = out;
    });
    if changed {
        held = Cow::Owned(whole);
    }
    held
}

/// Calls `visit` with each run of statements of a graph, an outer one before
/// those in it, and with the value of the block that it is of.
fn each_run(statements: &mut Vec<Stmt>, visit: &mut dyn FnMut(&mut Vec<Stmt>, Option<&mut Expr>)) {
    visit(statements, None);
    walk_statement_nodes_mut(statements, &mut |node| match node {
        NodeMut::Expression(Expr {
            kind: ExprKind::Block {
                statements, value, ..
            },
            ..
        }) => visit(statements, value.as_deref_mut()),
        NodeMut::Statement(
            Stmt::For {
                body: statements, ..
            }
            | Stmt::While {
                body: statements, ..
            },
        ) => visit(statements, None),
        NodeMut::Statement(Stmt::Switch { cases, default, .. }) => cases
            .iter_mut()
            .map(|case| &mut case.body)
            .chain(default.iter_mut())
            .for_each(|body| visit(body, None)),
        _ => {}
    });
}

/// CTRL-5: put each enumerable pass in source order before the loop's tail.
/// Selection lowering can then take everything following a return into the
/// arm that continues. A graph without such loops stays borrowed. The target
/// supplies a budget for the passes its nested selection writer can print,
/// a pass counting once for each continuation that writes it (#1503). The
/// arguments that return are held first, so that a pass has a copy of each `let`.
pub(crate) fn expand_returning_loops<'a>(
    program: &Program,
    body: &'a Body,
    pass_budget: usize,
) -> Result<Cow<'a, Body>, Unwritten> {
    let body = hold_arguments(program, body);
    let mut needed = false;
    walk_statement_nodes(&body.statements, &mut |node| {
        if let Node::Statement(Stmt::For { body, .. }) = node {
            needed |= temporal_return(body);
        }
    });
    if !needed {
        return Ok(body);
    }
    let mut body = body.into_owned();
    let mut expansion = Expansion {
        program,
        locals: &mut body.locals,
        known: Vec::new(),
        remaining: pass_budget,
        loops: Vec::new(),
        passes: HashMap::new(),
        refused: None,
    };
    expansion.run(&mut body.statements);
    let Expansion {
        loops,
        passes,
        refused,
        ..
    } = expansion;
    let limit = |at| Unwritten {
        at,
        reason: &reasons::PASS_EXPANSION_LIMIT,
    };
    // A refused range has no passes to count, and what they would do to the
    // loops around it is not known: it is the one named (#1591).
    if let Some(at) = refused {
        return Err(limit(at));
    }
    // A pass in a continuing arm is written again in each arm that reaches
    // its end, so guarded passes can double what follows them (#1503).
    // Charge each pass for every copy written, adding the loops in the
    // order they were met to name the first that exceeds the budget.
    let fits = |upto: &usize| {
        Written {
            program,
            charge: Charge::Passes(&passes, *upto),
        }
        .run(&body.statements, false)
        .fixed
            <= pass_budget
    };
    if !fits(&loops.len()) {
        // The count only grows with `upto`, so a binary search finds the loop.
        let counted: Vec<usize> = (1..=loops.len()).collect();
        return Err(limit(loops[counted.partition_point(fits)]));
    }
    Ok(Cow::Owned(body))
}

struct Expansion<'a> {
    program: &'a Program,
    locals: &'a mut Vec<Local>,
    known: Vec<(LocalId, Rc<Expr>)>,
    remaining: usize,
    /// Where each loop that was expanded is, in the order it was met.
    loops: Vec<Location>,
    /// The item local that starts each pass, and the index of its loop.
    passes: HashMap<LocalId, usize>,
    /// The first loop met whose range alone was past the remaining budget. It
    /// is left unexpanded, so no pass of it is allocated.
    refused: Option<Location>,
}

/// Work written by a run of statements as a function of that written by
/// what follows it: `fixed + per * after`. The count is affine because each
/// arm that reaches its end holds one copy of the continuation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Affine {
    fixed: usize,
    per: usize,
}

impl Affine {
    /// What follows is written once, after nothing of its own.
    const AFTER: Self = Self { fixed: 0, per: 1 };

    /// `self` written before `next`.
    fn then(self, next: Self) -> Self {
        Self {
            fixed: self
                .fixed
                .saturating_add(self.per.saturating_mul(next.fixed)),
            per: self.per.saturating_mul(next.per),
        }
    }

    /// Two arms, each with its own copy of what follows.
    fn plus(self, other: Self) -> Self {
        Self {
            fixed: self.fixed.saturating_add(other.fixed),
            per: self.per.saturating_add(other.per),
        }
    }
}

/// CTRL-5, CTRL-14 (#1571): bound the extra continuations before lowering
/// builds them, even in a graph with no loops. Report the first top-level
/// statement that takes the graph over budget.
pub(crate) fn check_continuations(
    program: &Program,
    body: &Body,
    budget: usize,
) -> Result<(), Unwritten> {
    // FN-3: include nested work in a covered temporal default, even
    // where no return reaches the enclosing graph (CTRL-6).
    let mut has_return = false;
    walk_statement_nodes(&body.statements, &mut |node| {
        has_return |= matches!(node, Node::Statement(Stmt::Return { .. }));
    });
    if !has_return {
        return Ok(());
    }
    let written = Written {
        program,
        charge: Charge::Copies,
    };
    let mut total = Affine::AFTER;
    for (index, statement) in body.statements.iter().enumerate() {
        total = total.then(written.statement(statement, index + 1 < body.statements.len()));
        if total.fixed > budget {
            return Err(Unwritten {
                at: crate::statement::statement_at(statement, &body.locals),
                reason: &reasons::CONTINUATION_LIMIT,
            });
        }
    }
    Ok(())
}

/// The two independent budgets use the same continuation multiplicities.
enum Charge<'a> {
    /// Item locals of passes and how many of the first loops to count (#1503).
    Passes(&'a HashMap<LocalId, usize>, usize),
    /// Each extra arm that receives the remaining statements (#1571).
    Copies,
}

/// Count what selection lowering writes without constructing the copies.
struct Written<'a> {
    program: &'a Program,
    charge: Charge<'a>,
}

impl Written<'_> {
    /// An arm can inherit a continuation even at its last statement.
    fn run(&self, statements: &[Stmt], followed: bool) -> Affine {
        statements
            .iter()
            .enumerate()
            .fold(Affine::AFTER, |before, (index, statement)| {
                before.then(self.statement(statement, followed || index + 1 < statements.len()))
            })
    }

    fn statement(&self, statement: &Stmt, followed: bool) -> Affine {
        if let Some(arms) = continuation_arms(self.program, statement) {
            let mut sum = Affine { fixed: 0, per: 0 };
            let mut continuing = 0usize;
            for arm in &arms {
                let returns = always_returns(self.program, arm);
                let mut arm_written = self.run(arm, followed && !returns);
                if returns {
                    arm_written.per = 0;
                } else {
                    continuing += 1;
                }
                sum = sum.plus(arm_written);
            }
            // CTRL-5: the first continuing arm needs the original tail.
            // Nested splits already charged their own additional copies.
            if followed && matches!(self.charge, Charge::Copies) {
                sum.fixed = sum.fixed.saturating_add(continuing.saturating_sub(1));
            }
            return sum;
        }
        // The writer goes on past a direct `return` (`Statement::ends` is
        // false), so what follows one is written and counted too.
        Affine {
            fixed: self.within(statement),
            per: 1,
        }
    }

    /// The work `statement` holds, each statement list in it written once.
    fn within(&self, statement: &Stmt) -> usize {
        let mut count = match (&self.charge, statement) {
            (Charge::Passes(passes, upto), Stmt::Declare { local, .. }) => {
                usize::from(passes.get(local).is_some_and(|at| at < upto))
            }
            _ => 0,
        };
        let wired;
        let lists: Vec<&[Stmt]> = match statement {
            Stmt::For { body, .. }
            | Stmt::While { body, .. }
            | Stmt::Hook { body, .. }
            | Stmt::AssertRaises { body, .. } => vec![body],
            Stmt::Switch {
                selector,
                cases,
                default,
                covered,
                at,
            } => {
                let other = match default {
                    Some(body) if *covered && selector.is_connection() => {
                        wired = crate::selection::wired_default(self.program, body, false, *at);
                        Some(wired.as_slice())
                    }
                    _ => default.as_deref().filter(|_| !covered),
                };
                cases
                    .iter()
                    .map(|case| case.body.as_slice())
                    .chain(other)
                    .collect()
            }
            _ => Vec::new(),
        };
        for list in lists {
            count = count.saturating_add(self.run(list, false).fixed);
        }
        count.saturating_add(self.blocks(std::slice::from_ref(statement), None))
    }

    /// The work in the statement blocks of the expressions of `statements`
    /// and of `tail`. The statement lists of `statements` themselves are runs.
    fn blocks(&self, statements: &[Stmt], tail: Option<&Expr>) -> usize {
        let mut count = 0usize;
        walk_block_nodes_if(statements, tail, &mut |node| match node {
            // Only the root's own expressions: its statement lists are counted as runs.
            Node::Statement(statement) => statements.iter().any(|own| std::ptr::eq(own, statement)),
            Node::Expression(Expr {
                kind: ExprKind::Block {
                    statements, value, ..
                },
                ..
            }) => {
                count = count
                    .saturating_add(self.run(statements, false).fixed)
                    .saturating_add(self.blocks(&[], value.as_deref()));
                false
            }
            _ => true,
        });
        count
    }
}

impl Expansion<'_> {
    fn run(&mut self, statements: &mut Vec<Stmt>) {
        each_run(statements, &mut |run, _| self.expand_adjacent(run));
    }

    fn expand_adjacent(&mut self, statements: &mut Vec<Stmt>) {
        let mut expanded = Vec::new();
        for statement in std::mem::take(statements) {
            if let Stmt::For {
                names,
                sequence,
                body,
                at,
            } = &statement
                && let [item] = names.as_slice()
                && temporal_return(body)
                && let Ok(count) = positions(names, sequence, *at)
                && self.passes(*item, (count, sequence), body, &mut expanded)
            {
                continue;
            }
            if let Stmt::Declare {
                local,
                value: Some(value),
            } = &statement
                && matches!(
                    self.locals[*local].kind,
                    LocalKind::Let | LocalKind::Iteration
                )
                && !value.is_connection()
            {
                self.known.push((*local, Rc::new(value.clone())));
            }
            expanded.push(statement);
        }
        *statements = expanded;
    }

    /// Expands the passes of a loop over `sequence`, which has `children`
    /// where it is a connection. False for one whose passes are not known.
    fn passes(
        &mut self,
        item: LocalId,
        (children, sequence): (Option<u64>, &Expr),
        body: &[Stmt],
        out: &mut Vec<Stmt>,
    ) -> bool {
        let at = self.locals[item].at;
        let values: Box<dyn Iterator<Item = Expr>> = match (children, &sequence.kind) {
            (None, ExprKind::Range { lower, upper }) => {
                let (Some(start), Some(end)) = (
                    self.program.range_bound(lower, &self.known),
                    self.program.range_bound(upper, &self.known),
                ) else {
                    return false;
                };
                Box::new((start..end).map(move |index| integer(index, at)))
            }
            (Some(count), _) => {
                let element = self.locals[item].ty.clone();
                if let ExprKind::Sequence(entries) = &sequence.kind {
                    // FN-19: fitted packs supply separate ports in argument order.
                    let held: Vec<_> = entries
                        .iter()
                        .map(|entry| self.hold(entry.clone(), out))
                        .collect();
                    Box::new(held.into_iter())
                } else {
                    let source = self.hold(sequence.clone(), out);
                    Box::new((0..count).map(move |index| Expr {
                        kind: ExprKind::Index {
                            base: Box::new(source.clone()),
                            index: Box::new(integer(index as i64, at)),
                        },
                        ty: element.clone(),
                        category: ValueCategory::Connection,
                        at,
                        widened: false,
                    }))
                }
            }
            _ => return false,
        };
        // Each copy can put another selection on the continuation's call stack.
        // Charge the complete range before allocating or visiting its first pass.
        // A range past the budget stays a loop, and the caller reports it.
        let count = values.size_hint().0;
        let Some(remaining) = self.remaining.checked_sub(count) else {
            self.refused.get_or_insert(at);
            return false;
        };
        self.remaining = remaining;
        // CTRL-15: a loop of no pass composes nothing.
        if count == 0 {
            self.loops.push(at);
            return true;
        }
        let mut declared = vec![item];
        walk_statement_nodes(body, &mut |node| match node {
            Node::Statement(Stmt::Declare { local, .. } | Stmt::Inject { local, .. }) => {
                declared.push(*local)
            }
            Node::Statement(Stmt::For { names, .. }) => declared.extend(names),
            Node::Expression(Expr {
                kind: ExprKind::ListComprehension { names, .. },
                ..
            }) => declared.extend(names),
            _ => {}
        });
        let expanded = self.loops.len();
        self.loops.push(at);
        note_all(Work::RemappedLocal, self.locals.len());
        let mut slots: Vec<_> = (0..self.locals.len()).collect();
        for value in values {
            for &id in &declared {
                slots[id] = self.fresh(self.locals[id].clone());
            }
            self.passes.insert(slots[item], expanded);
            let mut pass = body.to_vec();
            remap_locals(&mut pass, &slots);
            pass.insert(
                0,
                Stmt::Declare {
                    local: slots[item],
                    value: Some(value),
                },
            );
            self.expand_adjacent(&mut pass);
            out.extend(pass);
        }
        true
    }

    /// Evaluate the source before a pass can return or rebind its inputs.
    fn hold(&mut self, value: Expr, out: &mut Vec<Stmt>) -> Expr {
        let local = self.fresh(Local {
            name: String::new(),
            kind: LocalKind::Let,
            ty: value.ty.clone(),
            at: value.at,
            category: ValueCategory::Connection,
            holds: None,
        });
        let read = Expr {
            kind: ExprKind::Local(local),
            ty: value.ty.clone(),
            at: value.at,
            category: ValueCategory::Connection,
            widened: false,
        };
        out.push(Stmt::Declare {
            local,
            value: Some(value),
        });
        read
    }

    fn fresh(&mut self, local: Local) -> LocalId {
        fresh(self.locals, local)
    }
}

/// Adds `local` to `locals` under a name that none has.
fn fresh(locals: &mut Vec<Local>, mut local: Local) -> LocalId {
    let id = locals.len();
    local.name = format!("pass_{id}");
    while locals.iter().any(|other| other.name == local.name) {
        local.name.push('_');
    }
    locals.push(local);
    id
}

fn integer(value: i64, at: Location) -> Expr {
    Expr {
        kind: ExprKind::Literal(Value::Int(value)),
        ty: Type::Scalar(Scalar::I64),
        category: ValueCategory::Value,
        at,
        widened: false,
    }
}

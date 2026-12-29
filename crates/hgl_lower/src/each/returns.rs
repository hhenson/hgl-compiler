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
use crate::graphs::{
    always_returns, held_argument, nested_return, returning_temporal_if, temporal_return,
};
use crate::reasons;
use crate::selection::{Unwritten, continuation_arms};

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
            kind: ExprKind::Block { statements, value },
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
        refused: HashMap::new(),
        unexpanded: None,
    };
    expansion.run(&mut body.statements);
    let Expansion {
        loops,
        passes,
        refused,
        unexpanded,
        ..
    } = expansion;
    // A pass in a continuing arm is written again in each arm that reaches
    // its end, so guarded passes can double what follows them (#1503).
    // Charge each pass for every copy written, adding the loops in the
    // order they were met to name the first that exceeds the budget. A
    // refused loop counts as the passes it stands for.
    let fits = |upto: &usize| {
        Written {
            program,
            passes: &passes,
            refused: &refused,
            upto: *upto,
        }
        .run(&body.statements)
        .fixed
            <= pass_budget
    };
    let copied = (!fits(&loops.len())).then(|| {
        // The count only grows with `upto`, so a binary search finds the loop.
        let counted: Vec<usize> = (1..=loops.len()).collect();
        counted.partition_point(fits)
    });
    // Whichever comes first: a loop whose range alone was past the budget,
    // or the loop whose written copies first exceed it.
    if let Some(first) = copied.into_iter().chain(unexpanded).min() {
        return Err(Unwritten {
            at: loops[first],
            reason: &reasons::PASS_EXPANSION_LIMIT,
        });
    }
    Ok(Cow::Owned(body))
}

struct Expansion<'a> {
    program: &'a Program,
    locals: &'a mut Vec<Local>,
    known: Vec<(LocalId, Rc<Expr>)>,
    remaining: usize,
    /// Where each loop that was expanded or refused is, in the order it was met.
    loops: Vec<Location>,
    /// The item local that starts each pass, and the index of its loop.
    passes: HashMap<LocalId, usize>,
    /// Each loop whose range alone was past the remaining budget, by its
    /// item: its index and pass count. It is left unexpanded, so no pass of
    /// it is allocated, and is counted as the passes it stands for.
    refused: HashMap<LocalId, (usize, usize)>,
    /// The first of those loops.
    unexpanded: Option<usize>,
}

/// Passes written by a run of statements as a function of those written by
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

    /// `count` copies of `self`, one after another, by repeated squaring:
    /// a refused range can be as long as `i64` allows.
    fn repeated(mut self, mut count: usize) -> Self {
        let mut all = Self::AFTER;
        while count > 0 {
            if count & 1 == 1 {
                all = all.then(self);
            }
            self = self.then(self);
            count >>= 1;
        }
        all
    }
}

/// How many passes selection lowering writes for a run of statements,
/// counting a pass once for each continuation copy that holds it
/// (CTRL-5, CTRL-14). Only passes of the first `upto` loops count.
struct Written<'a> {
    program: &'a Program,
    passes: &'a HashMap<LocalId, usize>,
    /// Each loop left unexpanded, by its item: its index and pass count.
    refused: &'a HashMap<LocalId, (usize, usize)>,
    upto: usize,
}

impl Written<'_> {
    /// `statements`, followed by what follows them.
    fn run(&self, statements: &[Stmt]) -> Affine {
        statements
            .iter()
            .rev()
            .fold(Affine::AFTER, |after, statement| {
                self.statement(statement).then(after)
            })
    }

    /// CTRL-5, CTRL-14: a loop left to stand for its passes whose expanded
    /// passes would put a returning selection directly in the enclosing arm,
    /// as `nested_return` sees it there. Its body is already expanded, so a
    /// nested range with no passes contributes nothing. A nested loop over
    /// a range read from a local the pass binds would be expanded in each
    /// pass: its returning body counts as well, though how many passes it
    /// has is not known.
    fn returning_passes(&self, statement: &Stmt) -> bool {
        let (Some((body, _, _)), Stmt::For { names, .. }) = (self.refused(statement), statement)
        else {
            return false;
        };
        let mut bound = names.clone();
        walk_statement_nodes(body, &mut |node| {
            if let Node::Statement(Stmt::Declare { local, .. }) = node {
                bound.push(*local);
            }
        });
        let per_pass = |inner: &Stmt| match inner {
            Stmt::For { sequence, body, .. } if nested_return(self.program, body) => {
                let mut reads = false;
                sequence.walk_nodes(&mut |node| {
                    if let Node::Expression(Expr {
                        kind: ExprKind::Local(local) | ExprKind::Narrowed(local),
                        ..
                    }) = node
                    {
                        reads |= bound.contains(local);
                    }
                });
                reads
            }
            _ => false,
        };
        nested_return(self.program, body)
            || body
                .iter()
                .any(|inner| self.returning_passes(inner) || per_pass(inner))
    }

    /// A loop left to stand for its passes, and how many they are.
    fn refused<'s>(&self, statement: &'s Stmt) -> Option<(&'s [Stmt], usize, usize)> {
        match statement {
            Stmt::For { names, body, .. } => {
                let [item] = names.as_slice() else {
                    return None;
                };
                let &(index, count) = self.refused.get(item)?;
                Some((body, index, count))
            }
            _ => None,
        }
    }

    fn statement(&self, statement: &Stmt) -> Affine {
        let returning = |statement: &Stmt| self.returning_passes(statement);
        if let Some(arms) = continuation_arms(self.program, statement, &returning) {
            return arms.iter().fold(Affine { fixed: 0, per: 0 }, |sum, arm| {
                let mut arm_written = self.run(arm);
                if always_returns(self.program, arm) {
                    arm_written.per = 0;
                }
                sum.plus(arm_written)
            });
        }
        // A refused range is counted as the passes it stands for, without
        // allocating them: each pass is its item and a copy of the body.
        if let Some((body, index, count)) = self.refused(statement) {
            let item = Affine {
                fixed: usize::from(index < self.upto),
                per: 1,
            };
            return item.then(self.run(body)).repeated(count);
        }
        // The writer goes on past a direct `return` (`Statement::ends` is
        // false), so what follows one is written and counted too.
        Affine {
            fixed: self.within(statement),
            per: 1,
        }
    }

    /// The passes `statement` holds, each statement list in it written once.
    fn within(&self, statement: &Stmt) -> usize {
        let mut count = match statement {
            Stmt::Declare { local, .. } => {
                usize::from(self.passes.get(local).is_some_and(|&at| at < self.upto))
            }
            _ => 0,
        };
        let lists: Vec<&[Stmt]> = match statement {
            Stmt::For { body, .. }
            | Stmt::While { body, .. }
            | Stmt::Hook { body, .. }
            | Stmt::AssertRaises { body, .. } => vec![body],
            Stmt::Switch { cases, default, .. } => cases
                .iter()
                .map(|case| case.body.as_slice())
                .chain(default.as_deref())
                .collect(),
            _ => Vec::new(),
        };
        for list in lists {
            count = count.saturating_add(self.run(list).fixed);
        }
        count.saturating_add(self.blocks(std::slice::from_ref(statement), None))
    }

    /// The passes in the statement blocks of the expressions of `statements`
    /// and of `tail`. The statement lists of `statements` themselves are runs.
    fn blocks(&self, statements: &[Stmt], tail: Option<&Expr>) -> usize {
        let mut count = 0usize;
        walk_block_nodes_if(statements, tail, &mut |node| match node {
            // Only the root's own expressions: its statement lists are counted as runs.
            Node::Statement(statement) => statements.iter().any(|own| std::ptr::eq(own, statement)),
            Node::Expression(Expr {
                kind: ExprKind::Block { statements, value },
                ..
            }) => {
                count = count
                    .saturating_add(self.run(statements).fixed)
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
        // A range past the budget stays a loop; the caller reports it unless an
        // earlier loop already writes too many copies.
        let count = values.size_hint().0;
        let Some(remaining) = self.remaining.checked_sub(count) else {
            self.unexpanded.get_or_insert(self.loops.len());
            self.refused.insert(item, (self.loops.len(), count));
            self.loops.push(at);
            return false;
        };
        self.remaining = remaining;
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

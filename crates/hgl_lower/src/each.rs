//! Composition loops in graph lowering (CTRL-7, CTRL-15). Each pass
//! runs in the enclosing graph and can rebind its locals for the next pass.

use hgl_analyser::hir::{Expr, ExprKind, LocalId, Stmt};
use hgl_analyser::{ConstantValue, Type};
use hgl_diagnostics::Location;

use crate::choice::bound_after;
use crate::reasons;
use crate::selection::{Output, Site, Step, Unwritten, bind_expression};
use crate::statement::{self, Ordinary, Statement};
use crate::types::fixed_list_size;
use crate::wire::{self, Operand};

mod returns;
pub use returns::expand_returning_loops;

/// A graph loop composed one pass at a time (CTRL-15, EXPR-17).
#[derive(Debug, Clone)]
pub struct Each {
    /// The location of the loop.
    pub at: Location,
    /// The source of the pass bindings.
    pub over: Over,
    /// The locals bound in each pass, in source order.
    pub names: Vec<LocalId>,
    /// The pass body shares the enclosing graph's locals (CTRL-7).
    pub pass: Vec<Step>,
    /// The locals with a value once what the loop iterates, or its condition,
    /// is evaluated (EXPR-2), which the target lowers its passes at until
    /// lowering does (#1657).
    pub bound: Vec<LocalId>,
    /// CTRL-15: outer bindings the next pass can read after a write.
    pub(crate) rebound: Vec<LocalId>,
    /// EXPR-17: only a comprehension collects the pass results.
    pub entry: Option<Entry>,
}

/// EXPR-17: each pass contributes one connection to the resulting list.
#[derive(Debug, Clone)]
pub struct Entry {
    /// The entry in the pass's own temporary space.
    pub from: Operand,
    /// The list in the enclosing run.
    pub gives: Output,
    /// TYPE-10: the extent required of the result, including zero.
    pub count: i64,
}

/// What a graph iterates as it is built (CTRL-15).
#[derive(Debug, Clone)]
pub enum Over {
    /// Children of a fixed-list connection, in position order.
    Positions {
        /// The list connection or fitted pack.
        list: Expr,
        /// The locals with a value where the loop stands, which the target
        /// lowers the list at until lowering does (#1657).
        bound: Vec<LocalId>,
        /// The fixed number of children (TYPE-4).
        count: u64,
    },
    /// EXPR-17: evaluate the source once in the enclosing run.
    Children {
        /// The connection supplying the positions, or its own refusal.
        list: Result<Operand, wire::Unwritten>,
        /// TYPE-10: the number of positions supplied by the source.
        count: i64,
    },
    /// An ordinary half-open range (EXPR-16).
    Range {
        /// The first value included.
        lower: Box<Ordinary>,
        /// The first value excluded.
        upper: Box<Ordinary>,
    },
    /// An ordinary collection whose members supply the bindings.
    Values(Ordinary),
    /// A condition tested before each pass, which binds no name (CTRL-12).
    While(Ordinary),
}

/// Lowers a graph's `for` to its passes. CTRL-7, CTRL-15: one over a
/// connection whose members change has rejected in the analyser.
pub(crate) fn lower(
    site: &Site,
    names: &[LocalId],
    sequence: &Expr,
    body: &[Stmt],
    at: Location,
) -> Result<Each, Unwritten> {
    Ok(Each {
        at,
        over: classify(site, names, sequence, at)?,
        names: names.to_vec(),
        bound: bound_after(site, sequence),
        entry: None,
        rebound: crate::graphs::assigned_outside(body, None),
        pass: body.iter().cloned().map(Step::Hir).collect(),
    })
}

/// CTRL-12: `while condition { body }`, a loop over no names.
pub(crate) fn repeated(site: &Site, condition: &Expr, body: &[Stmt], at: Location) -> Each {
    Each {
        at,
        over: Over::While(statement::ordinary(site, condition)),
        names: Vec::new(),
        bound: bound_after(site, condition),
        entry: None,
        rebound: crate::graphs::assigned_outside(body, Some(condition)),
        pass: body.iter().cloned().map(Step::Hir).collect(),
    }
}

impl Each {
    /// Whether a loop inside value code at `site` wires: in what it iterates,
    /// or in a pass, whose statements `any` tests once lowered.
    pub(crate) fn wires(&self, site: &Site, any: impl Fn(&[Statement]) -> bool) -> bool {
        let over = match &self.over {
            Over::Positions { .. } | Over::Children { .. } => return true,
            Over::Range { lower, upper } => lower.inside.is_empty() && upper.inside.is_empty(),
            Over::Values(value) | Over::While(value) => value.inside.is_empty(),
        };
        let pass: Vec<Stmt> = self
            .pass
            .iter()
            .filter_map(|step| match step {
                Step::Hir(statement) => Some(statement.clone()),
                _ => None,
            })
            .collect();
        let bound = [self.bound.as_slice(), &self.names].concat();
        let site = Site {
            bound: &bound,
            ..*site
        };
        !over || pass.len() < self.pass.len() || any(&statement::run(&site, &pass, true).0)
    }
}

/// What a loop over a connection iterates: `None` over an ordinary value.
/// CTRL-15: only a fixed list has a known number of children. `bound` is what
/// has a value where the loop stands.
fn positions(
    bound: &[LocalId],
    names: &[LocalId],
    sequence: &Expr,
    at: Location,
) -> Result<Option<Over>, Unwritten> {
    Ok(if sequence.is_connection() {
        let size = match (&sequence.ty, names) {
            (Type::List { size, .. }, [_]) => fixed_list_size(size.as_ref()),
            _ => None,
        };
        let Some(ConstantValue::Int(count)) = size.map(|size| &size.value) else {
            return Err(Unwritten {
                at,
                reason: &reasons::LOOP_SIZE,
            });
        };
        Some(Over::Positions {
            list: sequence.clone(),
            bound: bound.to_vec(),
            count: u64::try_from(*count).unwrap_or(0),
        })
    } else {
        None
    })
}

/// Classify the pass bindings before deciding how to lower the body.
fn classify(
    site: &Site,
    names: &[LocalId],
    sequence: &Expr,
    at: Location,
) -> Result<Over, Unwritten> {
    Ok(match positions(site.bound, names, sequence, at)? {
        Some(over) => over,
        None => ordinary(site, names, sequence),
    })
}

/// CTRL-12, EXPR-17: an ordinary iterable supplies the same bindings in
/// a statement loop and in a comprehension.
pub(crate) fn ordinary(site: &Site, names: &[LocalId], sequence: &Expr) -> Over {
    if let (ExprKind::Range { lower, upper }, [_]) = (&sequence.kind, names) {
        // EXPR-16: the bounds are held in source order.
        let mut bound = site.bound.into();
        let first = statement::ordinary(site, lower);
        bind_expression(&mut bound, lower);
        let site = Site {
            bound: &bound,
            ..*site
        };
        Over::Range {
            lower: Box::new(first),
            upper: Box::new(statement::ordinary(&site, upper)),
        }
    } else {
        Over::Values(statement::ordinary(site, sequence))
    }
}

//! Composition loops in graph lowering (CTRL-7, CTRL-15). Each pass
//! runs in the enclosing graph and can rebind its locals for the next pass.

use hgl_analyser::hir::{Expr, ExprKind, LocalId, Stmt};
use hgl_analyser::{ConstantValue, Type};
use hgl_diagnostics::Location;

use crate::reasons;
use crate::selection::{Output, Step, Unwritten};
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
        lower: Box<Expr>,
        /// The first value excluded.
        upper: Box<Expr>,
    },
    /// An ordinary collection whose members supply the bindings.
    Values(Expr),
}

/// CTRL-7, CTRL-15: changing-membership loops stay on the HIR path (#1290).
pub(crate) fn lower(
    names: &[LocalId],
    sequence: &Expr,
    body: &[Stmt],
    at: Location,
) -> Result<Option<Each>, Unwritten> {
    Ok(classify(names, sequence, at)?.map(|over| Each {
        at,
        over,
        names: names.to_vec(),
        entry: None,
        rebound: crate::graphs::assigned_outside(body, None),
        pass: body.iter().cloned().map(Step::Hir).collect(),
    }))
}

/// Classify the pass bindings before deciding how to lower the body.
fn classify(names: &[LocalId], sequence: &Expr, at: Location) -> Result<Option<Over>, Unwritten> {
    let over = if sequence.is_connection() {
        let (Type::List { size, .. }, [_]) = (&sequence.ty, names) else {
            return Ok(None);
        };
        let Some(size) = fixed_list_size(size.as_ref()) else {
            return Ok(None);
        };
        let ConstantValue::Int(count) = size.value else {
            return Err(Unwritten {
                at,
                reason: &reasons::LOOP_SIZE,
            });
        };
        Over::Positions {
            list: sequence.clone(),
            count: u64::try_from(count).unwrap_or(0),
        }
    } else {
        ordinary(names, sequence)
    };
    Ok(Some(over))
}

/// CTRL-12, EXPR-17: an ordinary iterable supplies the same bindings in
/// a statement loop and in a comprehension.
pub(crate) fn ordinary(names: &[LocalId], sequence: &Expr) -> Over {
    if let (ExprKind::Range { lower, upper }, [_]) = (&sequence.kind, names) {
        Over::Range {
            lower: lower.clone(),
            upper: upper.clone(),
        }
    } else {
        Over::Values(sequence.clone())
    }
}

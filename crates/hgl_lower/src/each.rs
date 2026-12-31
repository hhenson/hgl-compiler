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
use crate::wire::{self, Builder, Operand};

mod returns;
pub(crate) use returns::{check_continuations, expand_returning_loops};

/// A graph loop composed one pass at a time (CTRL-15, EXPR-17).
#[derive(Debug, Clone)]
pub struct Each {
    /// MAP-7: the pass composes one fixed map position. Ordinary passes
    /// share the enclosing graph's calls, including loops in the callback.
    pub map_position: bool,
    /// The location of the loop.
    pub at: Location,
    /// The source of the pass bindings.
    pub over: Over,
    /// The locals bound in each pass, in source order.
    pub names: Vec<LocalId>,
    /// The statements of one pass, which share the enclosing graph's locals
    /// (CTRL-7). A comprehension's last one is where its entry is taken.
    pub pass: Vec<Statement>,
    /// CTRL-15: outer bindings the next pass can read after a write.
    pub(crate) rebound: Vec<LocalId>,
    /// EXPR-17: only a comprehension collects the pass results.
    pub entry: Option<Entry>,
}

/// EXPR-17: each pass contributes one connection to the resulting list.
#[derive(Debug, Clone)]
pub struct Entry {
    /// The entry, taken in the last statement of the pass.
    pub from: Operand,
    /// The list in the enclosing run.
    pub gives: Output,
    /// TYPE-10: the extent required of the result, including zero. `None`
    /// of a `list<T>`, whose count is known when the graph is built.
    pub count: Option<i64>,
}

/// What a graph iterates as it is built (CTRL-15).
#[derive(Debug, Clone)]
pub enum Over {
    /// Children of a fixed-list connection, in position order.
    Positions {
        /// The list connection, or its own refusal. A fitted pack is a
        /// [`Parts::Entries`](crate::wire::Parts::Entries) in the loop's own
        /// statement, whose parts supply the passes one by one (FN-19).
        list: Result<Operand, wire::Unwritten>,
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

/// Lowers a graph's `for`, `names`, what it iterates and its body, to its
/// passes, after the producers of what it iterates. `in_value` is
/// [`statement::lower`]'s. CTRL-7, CTRL-15: one over a connection whose
/// members change was rejected in the analyser.
pub(crate) fn lower(
    site: &Site,
    (names, sequence, body): (&[LocalId], &Expr, &[Stmt]),
    in_value: bool,
    at: Location,
) -> Result<Vec<Step>, Unwritten> {
    let mut builder = Builder::new(site);
    let count = positions(names, sequence, at)?;
    let over = match count {
        // CTRL-15: the children are taken from the structural port.
        Some(count) => Over::Positions {
            list: builder.port(sequence),
            count,
        },
        None => ordinary(site, names, sequence),
    };
    // EXPR-2: what the loop iterates is evaluated before its passes.
    let bound = [bound_after(site, sequence).as_slice(), names].concat();
    // Each child of a fixed list is a connection, whatever its type.
    let is_connection =
        |local| (count.is_some() && names.contains(&local)) || (site.is_connection)(local);
    let pass = Site {
        bound: &bound,
        is_connection: &is_connection,
        unrolled: true,
        ..*site
    };
    let (pass, _) = statement::run(&pass, body, in_value);
    builder.steps.push(Step::Each(Each {
        at,
        map_position: false,
        over,
        names: names.to_vec(),
        entry: None,
        rebound: crate::graphs::assigned_outside(body, None),
        pass,
    }));
    Ok(builder.steps)
}

/// CTRL-12: `while condition { body }`, a loop over no names. `in_value` is
/// [`statement::lower`]'s.
pub(crate) fn repeated(
    site: &Site,
    condition: &Expr,
    body: &[Stmt],
    in_value: bool,
    at: Location,
) -> Each {
    let bound = bound_after(site, condition);
    let pass = Site {
        bound: &bound,
        ..*site
    };
    Each {
        at,
        map_position: false,
        over: Over::While(statement::ordinary(site, condition)),
        names: Vec::new(),
        entry: None,
        rebound: crate::graphs::assigned_outside(body, Some(condition)),
        pass: statement::run(&pass, body, in_value).0,
    }
}

impl Each {
    /// Whether a loop inside value code wires: in what it iterates, or in a
    /// pass, whose statements `any` tests.
    pub(crate) fn wires(&self, any: impl Fn(&[Statement]) -> bool) -> bool {
        let over = match &self.over {
            Over::Positions { .. } | Over::Children { .. } => return true,
            Over::Range { lower, upper } => lower.inside.is_empty() && upper.inside.is_empty(),
            Over::Values(value) | Over::While(value) => value.inside.is_empty(),
        };
        !over || any(&self.pass)
    }
}

/// How many children a loop over a connection takes: `None` over an ordinary
/// value. CTRL-15: only a fixed list has a known number of children.
fn positions(names: &[LocalId], sequence: &Expr, at: Location) -> Result<Option<u64>, Unwritten> {
    if !sequence.is_connection() {
        return Ok(None);
    }
    let size = match (&sequence.ty, names) {
        (Type::List { size, .. }, [_]) => fixed_list_size(size.as_ref()),
        _ => None,
    };
    match size.map(|size| &size.value) {
        Some(ConstantValue::Int(count)) => Ok(Some(u64::try_from(*count).unwrap_or(0))),
        _ => Err(Unwritten {
            at,
            reason: &reasons::LOOP_SIZE,
        }),
    }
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

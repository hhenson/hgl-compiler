//! The ordinary values that a target can write without reading the typed
//! tree: a literal, a literal with a minus, and a local. Part of lowering.
//!
//! ```text
//! Operand, Ordinary --[simple]--> Simple --> (hgl_rust prints)
//! a trace's Cell --[literal, micros]--> Simple, its time
//! ```
//!
//! The hgl-rust target reads no expression of the analyser's. Slice N3 of
//! `docs/design/hgl-rust/PLAN.md` lowers every ordinary value to a `Value` of
//! the node IR and takes this module away.

use hgl_analyser::hir::{Expr, ExprKind, Form, LocalId, UnaryOperator, Value};

use crate::statement::Ordinary;
use crate::wire::Operand;

/// An ordinary value that is evaluated by naming it: it cannot fail, and it
/// is the same wherever it is written (EXPR-2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Simple {
    /// An `i64` literal, its minus included: the least `i64` too (LEX-7).
    Int(i64),
    /// An `f64` literal, its minus included. It is finite.
    Float(f64),
    /// `true` or `false`.
    Bool(bool),
    /// The literal `null` (TYPE-14).
    Null,
    /// A local of the body the value stands in.
    Local(LocalId),
}

impl Ordinary {
    /// This value, where it is simple.
    pub fn simple(&self) -> Option<Simple> {
        match self.value.kind {
            ExprKind::Local(local) if !self.value.widened => Some(Simple::Local(local)),
            _ => literal(&self.value),
        }
    }
}

impl Operand {
    /// This operand, where it is an ordinary value that is simple. `None`
    /// for a connection, for the null of a parameter left out, and for a
    /// default that is no literal: its locals are its own (UNIT-7).
    pub fn simple(&self) -> Option<Simple> {
        match self {
            Operand::Value { value } => value.simple(),
            Operand::Default { value, .. } => literal(&value.value),
            _ => None,
        }
    }

    /// A literal option after numeric fitting (EXPR-5).
    pub fn fitted_literal(&self) -> Option<Simple> {
        match self {
            Operand::Value { value } => fitted_literal(&value.value),
            Operand::Default { value, .. } => fitted_literal(&value.value),
            _ => None,
        }
    }
}

/// RUN-6: a literal bound, in microseconds or explicitly null. A
/// configuration field can widen a literal to its nullable type.
pub fn bound(operand: &Operand) -> Option<Option<i64>> {
    let Operand::Value { value } = operand else {
        return None;
    };
    match &value.value.kind {
        ExprKind::Literal(Value::Null) => Some(None),
        ExprKind::Literal(Value::Duration(time)) => Some(Some(*time)),
        ExprKind::Literal(Value::Temporal(parts)) => parts.epoch_micros().map(Some),
        _ => None,
    }
}

/// `time`, the time of a cell of a timed trace (TST-7), as microseconds from the
/// run's start, where it is a duration offset or a datetime literal.
pub fn micros(time: &Expr, start: i64) -> Option<i64> {
    match time.kind {
        ExprKind::Literal(Value::Duration(micros)) if !time.widened => Some(micros),
        ExprKind::Literal(Value::Temporal(ref parts)) if !time.widened => {
            parts.epoch_micros()?.checked_sub(start)
        }
        _ => None,
    }
}

/// `value` as a literal, with a minus or without. One that is taken as a `T?`
/// (TYPE-14) or as an `f64` (EXPR-5) is none. A cell of a trace is read by it
/// too: it must be written out.
pub fn literal(value: &Expr) -> Option<Simple> {
    if value.widened {
        return None;
    }
    match &value.kind {
        ExprKind::Literal(Value::Int(value)) => Some(Simple::Int(*value)),
        ExprKind::Literal(Value::Float(value)) if value.is_finite() => Some(Simple::Float(*value)),
        ExprKind::Literal(Value::Bool(value)) => Some(Simple::Bool(*value)),
        ExprKind::Literal(Value::Null) => Some(Simple::Null),
        // A minus is a call of core's candidate for the literal's type
        // (EXPR-13). An option in braces is an argument before the operand.
        ExprKind::Call {
            form: Form::Unary(UnaryOperator::Negate),
            arguments,
            ..
        } => match arguments.as_slice() {
            [operand] => match literal(&operand.value)? {
                Simple::Int(value) => value.checked_neg().map(Simple::Int),
                Simple::Float(value) => Some(Simple::Float(-value)),
                Simple::Bool(_) | Simple::Null | Simple::Local(_) => None,
            },
            _ => None,
        },
        _ => None,
    }
}

/// A written literal, including an integer literal fitted to f64 (EXPR-5).
pub(crate) fn fitted_literal(value: &Expr) -> Option<Simple> {
    if let ExprKind::Widen(inner) = &value.kind {
        let Simple::Int(value) = literal(inner)? else {
            return None;
        };
        return Some(Simple::Float(value as f64));
    }
    literal(value)
}

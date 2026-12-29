//! EXPR-34.8–9, TIME-9a.2: an ordinary condition that asks which struct a
//! connection carries, decided once while its graph is built. Part of
//! lowering: a target prints it and reads no expression.
//!
//! ```text
//! Choice.on --[Ordinary::condition]--> Condition --> (target prints)
//! ```

use hgl_analyser::Type;
use hgl_analyser::hir::{BinaryOperator, Expr, ExprKind, LocalId, UnaryOperator};
use hgl_diagnostics::Location;

use crate::simple::{Simple, simple};
use crate::statement::Ordinary;

/// A condition over ordinary values and the structs of connections.
#[derive(Debug, Clone, PartialEq)]
pub enum Condition<'a> {
    /// An ordinary `bool`.
    Value(Simple),
    /// `shape is Round`: whether the connection carries that struct.
    Is {
        /// The connection asked.
        of: Carried<'a>,
        /// The struct asked for.
        ty: &'a Type,
        /// Where an open answer fails the build (`struct.unknown`).
        at: Location,
    },
    /// `round != null` of a cast of a plain connection.
    Present(Carried<'a>),
    /// `!c`.
    Not(Box<Condition<'a>>),
    /// `a && b`: b is asked only where a holds (EXPR-6).
    And(Box<[Condition<'a>; 2]>),
    /// `a || b`: b is asked only where a does not hold (EXPR-6).
    Or(Box<[Condition<'a>; 2]>),
}

/// The struct connection that a [`Condition`] asks.
#[derive(Debug, Clone, PartialEq)]
pub enum Carried<'a> {
    /// A binding, with what a guard proved of it or without.
    Local(LocalId),
    /// `shape as Round`, written in the condition.
    Cast {
        /// The connection cast.
        of: Box<Carried<'a>>,
        /// The struct it is cast to.
        ty: &'a Type,
        /// Where an open answer fails the build (`struct.unknown`).
        at: Location,
    },
}

impl Ordinary {
    /// This value as a condition over structs. `None` where a part of it is
    /// another expression. The condition says all that [`Self::inside`] wires,
    /// which is then its questions alone.
    pub fn condition(&self) -> Option<Condition<'_>> {
        condition(&self.value)
    }
}

fn condition(value: &Expr) -> Option<Condition<'_>> {
    if let Some(value) = simple(value) {
        return Some(Condition::Value(value));
    }
    match &value.kind {
        ExprKind::StructTest {
            value: of, of: ty, ..
        } => Some(Condition::Is {
            of: carried(of)?,
            ty,
            at: value.at,
        }),
        ExprKind::CastPresence { value: of, present } => {
            let asked = Condition::Present(carried(of)?);
            Some(if *present {
                asked
            } else {
                Condition::Not(Box::new(asked))
            })
        }
        ExprKind::Unary {
            operator: UnaryOperator::Not,
            operand,
        } => Some(Condition::Not(Box::new(condition(operand)?))),
        ExprKind::Binary {
            operator: operator @ (BinaryOperator::And | BinaryOperator::Or),
            left,
            right,
            ..
        } => {
            let both = Box::new([condition(left)?, condition(right)?]);
            Some(match operator {
                BinaryOperator::And => Condition::And(both),
                _ => Condition::Or(both),
            })
        }
        _ => None,
    }
}

fn carried(value: &Expr) -> Option<Carried<'_>> {
    match &value.kind {
        ExprKind::Local(local) | ExprKind::Narrowed(local) => Some(Carried::Local(*local)),
        // EXPR-34.8: a proof leaves the connection what it was.
        ExprKind::ProvedStruct(of) => carried(of),
        ExprKind::StructCast {
            value: of,
            of: ty,
            lifted: false,
        } => Some(Carried::Cast {
            of: Box::new(carried(of)?),
            ty,
            at: value.at,
        }),
        _ => None,
    }
}

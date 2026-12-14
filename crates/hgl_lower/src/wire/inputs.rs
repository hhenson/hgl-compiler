//! Reads and type views on inputs of graph calls in lowering (ERR-12, TYPE-14).

use hgl_analyser::Type;
use hgl_analyser::hir::{Expr, ExprKind, Raise};

/// A call's recorded input read and the parameter it supplies.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    /// The parameter position in the node's declared signature.
    pub parameter: usize,
    /// The operations on the physical input in evaluation order.
    pub reads: Vec<super::Read>,
}

/// The operand of a form specified to read in the consumer's node.
pub fn reader_inner(value: &Expr) -> Option<&Expr> {
    match &value.kind {
        ExprKind::Raised {
            result,
            raise: Raise::Reader,
        }
        | ExprKind::OrNull {
            result,
            reader: true,
        } => Some(result),
        ExprKind::NullRead {
            value,
            raise: Raise::Reader,
            ..
        } => Some(value),
        _ => None,
    }
}

/// The unconverted input of one or more reader forms. A call-node
/// form stays with its producer.
pub fn reader_operand(value: &Expr) -> &Expr {
    reader_inner(value).map_or(value, reader_operand)
}

/// The T of `expected` where it is `T?` and `given` is that T, so that a
/// connection of `given` is widened where one of `expected` is taken
/// (TYPE-14). A `T?` that only marks a temporal parameter that may be left
/// out (`Type::omission_removed`) is no nullable, and is not widened to.
pub fn widened_from<'t>(given: &Type, expected: &'t Type) -> Option<&'t Type> {
    match expected.omission_removed() {
        Type::Nullable(inner) if !matches!(given, Type::Nullable(_)) && **inner == *given => {
            Some(inner)
        }
        _ => None,
    }
}

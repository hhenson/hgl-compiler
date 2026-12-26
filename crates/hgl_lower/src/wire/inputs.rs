//! Reads and type views on inputs of graph calls in lowering (ERR-12, TYPE-14).

use super::{Read, ReadKind};
use hgl_analyser::hir::{Expr, ExprKind, Raise};

/// A call's recorded input read and the parameter it supplies.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    /// The parameter position in the node's declared signature.
    pub parameter: usize,
    /// The operations on the physical input in evaluation order.
    pub reads: Vec<Read>,
}

/// The borrowed operand and [`ReadKind`] of a form specified to read in
/// the consumer's node (ERR-12, ERR-15). Producer forms and every other
/// expression stop here.
pub(super) fn reader_read(value: &Expr) -> Option<(&Expr, ReadKind)> {
    match &value.kind {
        ExprKind::Raised {
            result,
            raise: Raise::Reader,
        } => Some((result, ReadKind::Raised(Raise::Reader))),
        ExprKind::OrNull {
            result,
            reader: true,
        } => Some((result, ReadKind::OrNull)),
        ExprKind::NullRead {
            value,
            raise: Raise::Reader,
            ..
        } => Some((value, ReadKind::NullRead(Raise::Reader))),
        _ => None,
    }
}

/// The operand of a form specified to read in the consumer's node.
pub fn reader_inner(value: &Expr) -> Option<&Expr> {
    reader_read(value).map(|(inner, _)| inner)
}

/// The unconverted input of one or more reader forms. A call-node
/// form stays with its producer.
pub fn reader_operand(value: &Expr) -> &Expr {
    reader_inner(value).map_or(value, reader_operand)
}

//! What a call of value code calls (EXPR-19, GEN-5): the first half of a
//! lowered call. Its arguments still come from the typed tree.

use crate::operations::{OperationId, Operations};
use hgl_analyser::hir::{AnonymousFunction, Callee};

/// The callee of a call, resolved.
#[derive(Debug, Clone, Copy)]
pub enum Target<'a> {
    /// One of core's natives, by its entry of the checked list (NATIVE-7).
    Operation(OperationId),
    /// A declaration with a body, or a native one of the program's own
    /// (NATIVE-5): its module and its position in it.
    Function(usize, usize),
    /// A function written in place, or given as an argument (FN-14, FN-17).
    Anonymous(&'a AnonymousFunction),
}

/// Why a call names nothing that can be called.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Open {
    /// GEN-7: what the enclosing declaration requires, which only an
    /// instance selects.
    Required,
    /// FN-17: a function parameter with no function given.
    Parameter,
    /// The analyser selected nothing.
    Unread,
}

impl<'a> Target<'a> {
    /// What `callee` calls. A native of core that the list has no row for is
    /// a function with no body: a target reports it, or has it by its name.
    pub fn of(operations: &Operations, callee: &'a Callee) -> Result<Self, Open> {
        if let Some((module, declaration)) = callee.declaration() {
            return Ok(operations
                .get(module, declaration)
                .map_or(Target::Function(module, declaration), Target::Operation));
        }
        match callee {
            Callee::Anonymous(function) => Ok(Target::Anonymous(function)),
            Callee::Required { .. } => Err(Open::Required),
            Callee::Parameter { .. } => Err(Open::Parameter),
            _ => Err(Open::Unread),
        }
    }
}

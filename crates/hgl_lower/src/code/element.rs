//! An element of an ordinary list as value code (EXPR-7): `values[i]`, and
//! `window[i]`, since a window is read as the list it holds (TYPE-11).
//!
//! The read stays a typed leaf ([`super::ValueKind::Typed`]). What it
//! evaluates stands beside it in [`Value::element`], for a target that reads
//! no typed expression.

use super::{Value, Values};
use crate::endpoints::{Declared, declared, key_before_parent};
use crate::nodes::is_out;
use hgl_analyser::Type;
use hgl_analyser::hir::{Expr, ExprKind};

/// A read of one element of a list.
#[derive(Debug, Clone)]
pub struct Element {
    /// The list. A window that is read has the type of the list it holds.
    pub list: Value,
    /// The position. One below zero counts from the end (EXPR-7).
    pub index: Value,
    /// The position is evaluated before the list: a call of `getitem_` that
    /// writes a constant `key` first (EXPR-2, IDX-2). The analyser binds any
    /// other key to a local in a block around the read.
    pub index_first: bool,
}

impl Values<'_> {
    /// The plan of `whole`. `None` where it reads no element of a list, and
    /// for a child of a temporal list, which is an endpoint (TIME-1).
    pub(super) fn element(&self, whole: &Expr) -> Option<Element> {
        let ExprKind::Index { base, index } = &whole.kind else {
            return None;
        };
        if !matches!(base.ty, Type::List { .. }) {
            return None;
        }
        let child = declared(self.program, self.locals, whole, |local| {
            (self.reads.input(local) || is_out(self.locals, local))
                .then(|| self.locals[local].ty.omission_removed().clone())
        });
        if matches!(child, Some(Declared::Endpoint(_))) {
            return None;
        }
        // Those are for the first call that the target itself lowers, and
        // no call inside this read is that.
        let pending = self.calls.pending;
        let (selected, updating) = (pending.selected.take(), pending.updating.take());
        let element = Element {
            list: self.value(base),
            index: self.value(index),
            index_first: key_before_parent(base, index),
        };
        pending.selected.set(selected);
        pending.updating.set(updating);
        Some(element)
    }
}

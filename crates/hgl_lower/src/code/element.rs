//! An element of an ordinary list as value code (EXPR-7): `values[i]`, and
//! `window[i]`, since a window is read as the list it holds (TYPE-11).

use super::{Value, Values};
use crate::endpoints::{Declared, declared, key_before_parent};
use crate::nodes::is_out;
use hgl_analyser::hir::{Expr, ExprKind};
use hgl_analyser::{EndpointShapes as _, Type};
use std::sync::Arc;

/// EXPR-2, EXPR-7. How the container survives evaluation of the index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementHold {
    /// The operands may be evaluated together.
    Inline,
    /// The index leaves the existing container unchanged.
    Borrow,
    /// Keep the container's value before evaluating the index.
    Own,
}

/// A read of one element of a sequence.
#[derive(Debug, Clone)]
pub struct Element {
    /// The list. A window that is read has the type of the list it holds.
    pub list: Value,
    /// The position. One below zero counts from the end (EXPR-7).
    /// A [`Step::Position`](super::Step::Position) in the same expression shares it.
    pub index: Arc<Value>,
    /// ERR-17.3. The whole index span, even when a call points at its operator.
    pub site: hgl_diagnostics::Location,
    /// EXPR-2. Whether the operands need separate evaluation.
    pub hold: ElementHold,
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
        // TIME-9a.3: a loop binds the child itself. A list in it whose elements
        // have no whole value is no ordinary list, and its position is a child.
        let root = whole.place_root().local_read();
        if root.is_some_and(|local| self.shown.contains(&local))
            && base.ty.has_abstract_endpoint(self.program)
        {
            return None;
        }
        Some(self.indexed(base, index))
    }

    /// EXPR-7. Typed containers (including str and bytes) use the same
    /// operand plan once endpoint dispatch has ruled out a child.
    pub fn indexed(&self, base: &Expr, index: &Expr) -> Element {
        let list = self.apart(base);
        let position = self.selector(index);
        // EXPR-2, FN-15. Even a single call can write through a var
        // parameter. Keep the list as it was before the index ran.
        let hold = if list.changes || position.changes {
            ElementHold::Own
        } else if !list.fails || !position.fails {
            ElementHold::Inline
        } else if self.reads.refers(self.program, self.locals, base) {
            ElementHold::Borrow
        } else {
            ElementHold::Own
        };
        Element {
            list,
            index: position,
            site: index.at,
            hold,
            index_first: key_before_parent(base, index),
        }
    }
}

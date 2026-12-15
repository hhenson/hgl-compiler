//! Lower graph children and structural connections into the enclosing run.
//! A designation stays inside the producer. Its reader takes a connection
//! of the selected type (FN-16, TIME-10).

use hgl_analyser::hir::{Expr, ExprKind, UnaryOperator, Value};
use hgl_analyser::{ConstantValue, Program, Type};
use hgl_diagnostics::Location;

use super::calls::Order;
use super::{Builder, Operand, Unwritten, Wired};
use crate::reasons;
use crate::selection::bind_expression;
use crate::types::fixed_list_size;

/// EXPR-7, TIME-9: how a child is identified in its parent.
#[derive(Debug, Clone)]
pub enum Selector {
    /// TYPE-9: a struct field or tuple position. An atomic parent publishes
    /// the whole value, so the selected type determines the field's output.
    Member {
        /// Position in declaration order.
        index: usize,
        /// Type of the selected field or position.
        ty: Type,
    },
    /// An ordinary list index evaluated when the graph is composed.
    At(Box<Expr>),
    /// TIME-10: readers follow the child as its designation changes.
    Followed {
        /// What can change the designation.
        by: Follow,
        /// The connection supplying the index or key, including an FN-3 constant.
        key: Result<Operand, Unwritten>,
        /// The key's own source location.
        at: Location,
    },
}

/// What a followed child tracks (EXPR-7, GEN-21).
#[derive(Debug, Clone)]
pub enum Follow {
    /// An index supplied by a live connection.
    Position,
    /// A growing list's end can move. Keep the ordinary index's type for
    /// the connection that supplies the offset.
    Offset(Type),
    /// A dictionary entry can change even for a constant key.
    Key,
}

/// The connections used to make a structural port.
#[derive(Debug, Clone)]
pub enum Parts {
    /// EXPR-9: fixed list entries, including independent input refusals.
    Entries(Vec<Result<Operand, Unwritten>>),
    /// EXPR-15: keep every other member of the previous connection.
    Replaced {
        /// The old root and the saved path to the member being replaced.
        place: Result<Replacement, Unwritten>,
        /// The replacement, evaluated before rebuilding the parent.
        part: Result<Operand, Unwritten>,
    },
}

/// GEN-21e.2, IDX-7: one path through a structural connection. Each
/// intermediate field supplies a parent used for both descent and writeback.
#[derive(Debug, Clone)]
pub struct Replacement {
    /// The connection held by the graph variable after evaluating the RHS.
    pub root: Operand,
    /// Intermediate fields, outermost first, with the type each read gives.
    pub path: Vec<(usize, Type)>,
    /// The final field or tuple position is written without reading it.
    pub member: usize,
}

impl Replacement {
    /// GEN-21e.2: project each level once, then reuse those parents in
    /// reverse order. The caller supplies its representation of a connection.
    pub fn rebuild<T>(
        &self,
        mut parent: T,
        part: T,
        mut read: impl FnMut(&T, usize, &Type) -> Option<T>,
        mut replace: impl FnMut(T, usize, T) -> T,
    ) -> Option<T> {
        let mut saved = Vec::with_capacity(self.path.len());
        for (index, ty) in &self.path {
            let child = read(&parent, *index, ty)?;
            saved.push((parent, *index));
            parent = child;
        }
        let mut updated = replace(parent, self.member, part);
        for (parent, index) in saved.into_iter().rev() {
            updated = replace(parent, index, updated);
        }
        Some(updated)
    }
}

/// EXPR-7: fields and literal tuple positions share one numbering.
fn member(value: &Expr) -> Option<(&Expr, usize)> {
    match &value.kind {
        ExprKind::Field { base, member } => Some((base, *member)),
        ExprKind::Index { base, index } if matches!(base.ty, Type::Tuple(_)) => {
            let ExprKind::Literal(Value::Int(position)) = index.kind else {
                return None;
            };
            Some((base, usize::try_from(position).ok()?))
        }
        _ => None,
    }
}

/// EXPR-7, GEN-21: a known nonnegative position is independent of length.
fn constant_index(program: &Program, value: &Expr) -> Option<i64> {
    match &value.kind {
        ExprKind::Literal(Value::Int(number)) => Some(*number),
        ExprKind::Constant {
            module,
            declaration,
        } => {
            let constant = program.modules[*module]
                .constants
                .get(*declaration)?
                .as_ref()?;
            constant_index(program, &constant.value)
        }
        _ => match value.kind.unary() {
            Some((UnaryOperator::Negate, operand)) => {
                constant_index(program, operand)?.checked_neg()
            }
            _ => None,
        },
    }
}

impl Builder<'_, '_> {
    /// EXPR-2: lower the parent before the index, including any bindings
    /// that the index can capture from it.
    pub(super) fn child(&mut self, value: &Expr) -> Option<Operand> {
        let mut order = Order::default();
        let (base, of, by) = if let Some((base, index)) = member(value) {
            let by = Selector::Member {
                index,
                ty: value.ty.clone(),
            };
            (base, self.port(base), by)
        } else {
            let ExprKind::Index { base, index } = &value.kind else {
                return None;
            };
            if !base.is_connection() {
                return None;
            }
            let follow = match &base.ty {
                Type::Dict { .. } => Some(Follow::Key),
                Type::List { .. } if index.is_connection() => Some(Follow::Position),
                Type::List { size, .. }
                    if fixed_list_size(size.as_ref()).is_none()
                        && !matches!(constant_index(self.site.program, index), Some(n) if n >= 0) =>
                {
                    Some(Follow::Offset(index.ty.clone()))
                }
                Type::List { .. } => None,
                _ => return None,
            };
            let of = self.port(base);
            if order.include(base) && of.is_ok() {
                bind_expression(&mut self.bound, base);
            }
            order.include(index);
            let by = match follow {
                Some(by) => Selector::Followed {
                    by,
                    key: self.connection(index, &index.ty),
                    at: index.at,
                },
                None => Selector::At(index.clone()),
            };
            (&**base, of, by)
        };
        Some(self.push(
            value.at,
            Wired::Child {
                parent: base.ty.clone(),
                of,
                by: Box::new(by),
            },
            &value.ty,
            order.sequenced(),
        ))
    }

    /// EXPR-9, EXPR-2: each list entry supplies its own connection in order.
    pub(super) fn list(&mut self, value: &Expr, entries: &[Expr]) -> Option<Operand> {
        let Type::List { element, size } = &value.ty else {
            return None;
        };
        if !matches!(fixed_list_size(size.as_ref())?.value, ConstantValue::Int(n) if n >= 0) {
            return None;
        }
        let mut order = Order::default();
        let mut parts = Vec::with_capacity(entries.len());
        for entry in entries {
            let part = self.connection(entry, element);
            if order.include(entry) && part.is_ok() {
                bind_expression(&mut self.bound, entry);
            }
            parts.push(part);
        }
        Some(self.push(
            value.at,
            Wired::Made {
                ty: value.ty.clone(),
                parts: Box::new(Parts::Entries(parts)),
            },
            &value.ty,
            order.sequenced(),
        ))
    }

    /// EXPR-15, GEN-21e.2: lower the RHS before reading the root. Keep
    /// the intermediate parents in one path owned by the rebinding step.
    pub(super) fn rebound_place(&mut self, place: &Expr, value: &Expr, at: Location) -> Operand {
        let mut part = self.connection(value, &place.ty);
        if let Some((mut parent, leaf)) = member(place) {
            let mut path = Vec::new();
            while let Some((base, index)) = member(parent) {
                path.push((index, parent.ty.clone()));
                parent = base;
            }
            path.reverse();
            let replacement = self.port(parent).map(|root| Replacement {
                root,
                path,
                member: leaf,
            });
            let updated = self.replace(at, &parent.ty, replacement, part);
            if matches!(parent.kind, ExprKind::Local(_)) {
                return updated;
            }
            // A selected parent such as items[i] can itself be refused.
            // Preserve that read before reporting the unsupported writeback.
            part = Ok(updated);
        }
        self.replace(
            at,
            &place.place_root().ty,
            Err(Unwritten::new(at, &reasons::WIRE_PLACE)),
            part,
        )
    }

    fn replace(
        &mut self,
        at: Location,
        ty: &Type,
        place: Result<Replacement, Unwritten>,
        part: Result<Operand, Unwritten>,
    ) -> Operand {
        self.push(
            at,
            Wired::Made {
                ty: ty.clone(),
                parts: Box::new(Parts::Replaced { place, part }),
            },
            ty,
            false,
        )
    }
}

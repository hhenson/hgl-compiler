//! Lower graph children and structural connections into the enclosing run.
//! A designation stays inside the producer. Its reader takes a connection
//! of the selected type (FN-16, TIME-10).

use hgl_analyser::hir::{Expr, ExprKind, UnaryOperator, Value};
use hgl_analyser::{ConstantValue, Program, Type};
use hgl_diagnostics::Location;

use super::calls::Order;
use super::reads::property;
use super::{Builder, Operand, Unwritten, Wired};
use crate::reasons;
use crate::selection::bind_expression;
use crate::statement::{self, Ordinary};
use crate::types::fixed_list_size;

/// EXPR-7, TIME-9: how a child is identified in its parent.
#[derive(Debug, Clone)]
pub enum Selector {
    /// TYPE-9: a struct field or tuple position. An atomic parent publishes
    /// the whole value, so the selected type determines the field's output.
    Member {
        /// GEN-21e.3: save the parent and index for compound writeback.
        save_parent: bool,
        /// Position in declaration order.
        index: usize,
        /// Type of the selected field or position.
        ty: Type,
    },
    /// An ordinary list index evaluated when the graph is composed.
    At(Box<Ordinary>),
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
    /// GEN-21e.3: write through the parents saved by the left operand.
    Compound {
        /// Parent types, outermost first. A target can check write support
        /// even when the operator is refused before visiting its inputs.
        parents: Vec<Type>,
        /// The binary operation applied to the leaf and right operand.
        part: Result<Operand, Unwritten>,
    },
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

/// GEN-21e.2–3, Core IDX-7: a run saves each parent at the read that
/// descends into it. Writing back consumes the path without another read.
#[derive(Default)]
pub struct SavedParents<T>(Vec<(T, usize)>);

impl<T> SavedParents<T> {
    /// Keep the connection and the position at which its child was read.
    pub fn save(&mut self, parent: T, index: usize) {
        self.0.push((parent, index));
    }

    /// Apply the changes innermost first. A refused read can leave a
    /// partial path, which cannot produce a replacement.
    pub fn write_back(
        self,
        depth: usize,
        part: T,
        mut replace: impl FnMut(T, usize, T) -> T,
    ) -> Option<T> {
        if self.0.len() != depth {
            return None;
        }
        Some(
            self.0
                .into_iter()
                .rev()
                .fold(part, |part, (parent, index)| replace(parent, index, part)),
        )
    }
}

impl Replacement {
    /// GEN-21e.2: project each level once, then reuse those parents in
    /// reverse order. The caller supplies its representation of a connection.
    pub fn rebuild<T>(
        &self,
        mut parent: T,
        part: T,
        mut read: impl FnMut(&T, usize, &Type) -> Option<T>,
        replace: impl FnMut(T, usize, T) -> T,
    ) -> Option<T> {
        let mut saved = SavedParents(Vec::with_capacity(self.path.len() + 1));
        for (index, ty) in &self.path {
            let child = read(&parent, *index, ty)?;
            saved.save(parent, *index);
            parent = child;
        }
        saved.save(parent, self.member);
        saved.write_back(self.path.len() + 1, part, replace)
    }
}

/// EXPR-7: fields and literal tuple positions share one numbering.
fn member(value: &Expr) -> Option<(&Expr, usize)> {
    // NATIVE-6: a property of a native value is no child of it.
    if property(value).is_some() {
        return None;
    }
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
            let of = self.port(base);
            // The binary call lowers the place first. Only its own reads
            // save parents, even if the RHS mentions the same variable.
            let save_parent = self.save_parents.pop_if(|at| *at == value.at).is_some();
            let by = Selector::Member {
                save_parent,
                index,
                ty: value.ty.clone(),
            };
            (base, of, by)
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
                None => Selector::At(Box::new(statement::ordinary(&self.here(), index))),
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

    /// EXPR-18, GEN-21e.3: the left operand reads the leaf from its
    /// temporary. Write back through those same parents even when the
    /// right operand rebinds the root.
    pub(super) fn rebound_place(
        &mut self,
        place: &Expr,
        compound: bool,
        value: &Expr,
        at: Location,
    ) -> Operand {
        let mut parents = Vec::new();
        if compound {
            let mut base = place;
            while let Some((parent, _)) = member(base) {
                self.save_parents.push(base.at);
                parents.push(parent.ty.clone());
                base = parent;
            }
            if !matches!(base.kind, ExprKind::Local(_) | ExprKind::Narrowed(_)) {
                // Writes through list or dictionary indices are unsupported.
                self.save_parents.clear();
                parents.clear();
            }
        }
        let mut part = self.connection(value, &place.ty);
        if !parents.is_empty() && self.save_parents.is_empty() {
            parents.reverse();
            let ty = &place.place_root().ty;
            return self.push(
                at,
                Wired::Made {
                    ty: ty.clone(),
                    parts: Box::new(Parts::Compound { parents, part }),
                },
                ty,
                false,
            );
        }
        // GEN-21e.2: plain assignment reads its parents after the RHS.
        // Retain the usual refusal path if the call could not be lowered.
        self.save_parents.clear();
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
            if matches!(parent.kind, ExprKind::Local(_) | ExprKind::Narrowed(_)) {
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

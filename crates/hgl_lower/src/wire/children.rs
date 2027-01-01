//! Lower graph children and structural connections into the enclosing run.
//! A designation stays inside the producer. Its reader takes a connection
//! of the selected type (FN-16, TIME-10).

use std::collections::HashMap;

use hgl_analyser::hir::{Expr, ExprKind, Raise, UnaryOperator, Value};
use hgl_analyser::{ConstantValue, NamedKind, Program, Type};
use hgl_diagnostics::Location;

use super::calls::{Order, default_operand};
use super::reads::property;
use super::shape::IndexSource;
use super::{Builder, Operand, Unwritten, Wired};
use crate::calls::{applied_field_default, field_default, fields_of};
use crate::reasons;
use crate::selection::bind_expression;
use crate::statement::{self, Ordinary};
use crate::types::{fixed_list_size, has_members};
use crate::work::{Work, note};

/// EXPR-7, TIME-9: how a child is identified in its parent.
#[derive(Debug, Clone)]
pub enum Selector {
    /// TYPE-9, TIME-9: the V of a `V?` whose V has parts or members.
    /// V's children are the nullable's own, so this selects them and is no
    /// evaluation: nothing is read, and a null leaves each of them invalid.
    Payload {
        /// GEN-21e.3: save the nullable for compound writeback.
        save_parent: bool,
    },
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
    At {
        /// GEN-21e.3: save the parent and index for compound writeback.
        save_parent: bool,
        /// The index, from the end where it is below zero (EXPR-7).
        index: Box<Ordinary>,
    },
    /// TIME-10: readers follow the child as its designation changes.
    Followed {
        /// TIME-9a: which entries can supply this child.
        source: IndexSource,
        /// What can change the designation.
        by: Follow,
        /// The connection supplying the index or key, including an FN-3 constant.
        key: Result<Operand, Unwritten>,
        /// The key's own source location.
        at: Location,
    },
    /// TYPE-9, GEN-21b.2: an entry of the dictionary an atomic holds, or a
    /// part of one. The entry has no endpoint to follow, so each publication
    /// of the dictionary or the key reads it again, and a key that is not
    /// there fails the read.
    Entry {
        /// The connection supplying the key, including an FN-3 constant.
        key: Result<Operand, Unwritten>,
        /// GEN-21a.2: the type of that connection. A key that is an ordinary
        /// value is given whole, as an atomic.
        key_ty: Box<Type>,
        /// The key's own source location.
        at: Location,
        /// The fields and tuple positions read of the entry's value,
        /// outermost first. Empty where the entry itself is read.
        path: Vec<usize>,
        /// Type of the entry or of the part read.
        ty: Type,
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
    /// A dictionary entry can change even for a constant key. GEN-21a.2: the
    /// type of the connection that supplies the key, K or `atomic<K>`.
    Key(Type),
}

/// The connections used to make a structural port.
#[derive(Debug, Clone)]
pub enum Parts {
    /// EXPR-9: list entries, including independent input refusals. The
    /// list's type says whether it has a size or grows (TYPE-10).
    Entries(Vec<Result<Operand, Unwritten>>),
    /// TYPE-5, EXPR-8: each field of a struct or position of a tuple once,
    /// in the order of evaluation: as written, then what is left out.
    Members(Vec<Member>),
    /// EXPR-9: a dictionary's ordinary keys (FN-3), each with the
    /// connection it holds, in written order.
    Keyed(Vec<(Operand, Result<Operand, Unwritten>)>),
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

/// TYPE-5, EXPR-8: what a field or a position of a made connection is.
#[derive(Debug, Clone)]
pub struct Member {
    /// Position in declaration order.
    pub index: usize,
    /// The connection it is, or the refusal in its place.
    pub from: Result<Operand, Unwritten>,
}

/// GEN-21e: where a level of an assignment's place is in its parent.
#[derive(Debug, Clone)]
pub enum Position {
    /// GEN-21c.7: the V of a connection of a `V?`. Nothing is read. Written
    /// back, the `V?` holds a null only while the original holds one and the
    /// new V is not valid (GEN-21g.5).
    Payload,
    /// A field or a tuple position, known in the source.
    Member(usize),
    /// An ordinary index into a fixed list (EXPR-3, EXPR-7).
    At(Box<Ordinary>),
    /// GEN-21g, TIME-9a: a dictionary entry, growing list or live position.
    Indexed {
        /// The key or index evaluated before the right hand side.
        key: Box<Result<Operand, Unwritten>>,
        /// GEN-21a.2: the type of the connection that supplies the key of a
        /// dictionary of K, K or `atomic<K>`. That of the index for a list.
        key_ty: Box<Type>,
        /// Location of the selector, also used for the intermediate read.
        at: Location,
        /// Which entries can receive the right hand side.
        source: IndexSource,
    },
}

/// GEN-21e.2, IDX-7: one path through a structural connection. Each
/// intermediate field supplies a parent used for both descent and writeback.
/// Its indices are evaluated once in written order, before the RHS.
#[derive(Debug, Clone)]
pub struct Replacement {
    /// The connection held by the graph variable after evaluating the RHS.
    pub root: Operand,
    /// Intermediate levels, outermost first, with the type each read gives.
    pub path: Vec<(Position, Type)>,
    /// The final position is written without reading it.
    pub member: Position,
}

/// GEN-21e.2–3, Core IDX-7: a run saves each parent at the read that
/// descends into it. Writing back consumes the path without another read.
/// `K` is the caller's representation of a position in a parent.
pub struct SavedParents<T, K>(Vec<(T, K)>);

// Not derived: `derive(Default)` would ask `Default` of `T` and `K` too.
impl<T, K> Default for SavedParents<T, K> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T, K> SavedParents<T, K> {
    /// Keep the connection and the position at which its child was read.
    pub fn save(&mut self, parent: T, index: K) {
        self.0.push((parent, index));
    }

    /// Apply the changes innermost first. A refused read can leave a
    /// partial path, which cannot produce a replacement.
    pub fn write_back(
        self,
        depth: usize,
        part: T,
        mut replace: impl FnMut(T, K, T) -> T,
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
    /// reverse order. The caller supplies its representation of a connection
    /// and `positions`, that of each of [`Self::positions`].
    pub fn rebuild<T, K>(
        &self,
        mut parent: T,
        positions: Vec<K>,
        part: T,
        mut read: impl FnMut(&T, &K, &Type) -> Option<T>,
        replace: impl FnMut(T, K, T) -> T,
    ) -> Option<T> {
        let mut saved = SavedParents(Vec::with_capacity(positions.len()));
        let mut levels = self.path.iter();
        for position in positions {
            // The last position is the one written, which no level reads.
            let child = match levels.next() {
                Some((_, ty)) => Some(read(&parent, &position, ty)?),
                None => None,
            };
            saved.save(parent, position);
            let Some(child) = child else {
                return saved.write_back(self.path.len() + 1, part, replace);
            };
            parent = child;
        }
        None
    }

    /// GEN-21e.2: the position of each level in written order, the one
    /// written last.
    pub fn positions(&self) -> impl Iterator<Item = &Position> {
        self.path
            .iter()
            .map(|(position, _)| position)
            .chain([&self.member])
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
        // TYPE-9: an atomic tuple's position is read of its whole value, as a
        // field of an atomic struct is.
        ExprKind::Index { base, index }
            if matches!(&base.ty, Type::Tuple(_))
                || matches!(base.ty.omission_removed(), Type::Atomic(payload) if matches!(**payload, Type::Tuple(_))) =>
        {
            // EXPR-7: the analyser resolves the position once all pack
            // lengths are known. Only its canonical literal is a member.
            let ExprKind::Literal(Value::Int(position)) = index.kind else {
                return None;
            };
            Some((base, usize::try_from(position).ok()?))
        }
        _ => None,
    }
}

/// EXPR-7, TYPE-9: `value` as an entry of the dictionary an atomic holds, or
/// as a plain part of that entry: the dictionary, the key and the path from
/// the entry. An entry is an ordinary value, so one read of the dictionary
/// gives the part, and the entry needs no connection of its own. A part that
/// is an atomic or a nullable is a connection, and its own parts are read of it.
fn atomic_entry(value: &Expr) -> Option<(&Expr, &Expr, Vec<usize>)> {
    let mut part = value;
    let mut path = Vec::new();
    while let Some((base, index)) = member(part) {
        if !matches!(
            base.ty,
            Type::Tuple(_)
                | Type::Named {
                    kind: NamedKind::Struct,
                    ..
                }
        ) {
            return None;
        }
        path.push(index);
        part = base;
    }
    let ExprKind::Index { base, index } = &part.kind else {
        return None;
    };
    let Type::Atomic(payload) = base.ty.omission_removed() else {
        return None;
    };
    if !base.is_connection() || !matches!(**payload, Type::Dict { .. }) {
        return None;
    }
    path.reverse();
    Some((base, index, path))
}

/// EXPR-3, GEN-21e: the parent of a place that an assignment can rebind, and
/// for an element of a fixed list its ordinary index.
fn level(value: &Expr, compound: bool) -> Option<(&Expr, Level<'_>)> {
    if let Some(nullable) = nullable_parent(value) {
        return Some((nullable, Level::Payload));
    }
    if let Some((base, index)) = member(value) {
        return Some((base, Level::Member(index)));
    }
    match &value.kind {
        ExprKind::Index { base, index } if fixed(&base.ty) && !index.is_connection() => {
            Some((base, Level::At(index)))
        }
        ExprKind::Index { base, index }
            if !compound && matches!(base.ty, Type::List { .. } | Type::Dict { .. }) =>
        {
            Some((base, Level::Indexed(index)))
        }
        _ => None,
    }
}

/// TIME-9, GEN-21c.7: the connection of a `V?` whose V, with parts of its own,
/// is `value`. The null read that the analyser records is of a value: a child
/// of the V is an endpoint of the connection, and nothing is read.
fn nullable_parent(value: &Expr) -> Option<&Expr> {
    match &value.kind {
        ExprKind::NullRead {
            value: nullable,
            raise: Raise::Reader,
            ..
        } if nullable.is_connection() && has_members(&value.ty) => Some(nullable),
        _ => None,
    }
}

/// A [`Position`] before it is lowered.
enum Level<'a> {
    Payload,
    Member(usize),
    At(&'a Expr),
    Indexed(&'a Expr),
}

/// TYPE-10: true of a list of a size known here, which has a child for each
/// position from the start.
fn fixed(ty: &Type) -> bool {
    matches!(ty, Type::List { size, .. }
        if matches!(fixed_list_size(size.as_ref()).map(|size| &size.value),
            Some(ConstantValue::Int(count)) if *count >= 0))
}

/// TYPE-5: whether a `null` written for a part of type `ty` is the part left
/// out: `ty` is a `V?` of a V that is no ordinary value type.
fn null_is_left_out(ty: &Type) -> bool {
    matches!(ty, Type::Nullable(payload)
        if matches!(**payload, Type::Atomic(_) | Type::RollingWindow { .. } | Type::Signal))
}

/// The position that each constant met so far is, by its module and its
/// place there. `None` for one that is no known position.
pub(super) type Positions = HashMap<(usize, usize), Option<i64>>;

/// EXPR-7, GEN-21: a known nonnegative position is independent of length.
fn constant_index(program: &Program, value: &Expr, known: &mut Positions) -> Option<i64> {
    match &value.kind {
        ExprKind::Literal(Value::Int(number)) => Some(*number),
        ExprKind::Constant {
            module,
            declaration,
        } => {
            let constant = (*module, *declaration);
            if let Some(&position) = known.get(&constant) {
                return position;
            }
            note(Work::IndexConstant);
            let declared = program.modules[*module].constants.get(*declaration);
            let position = declared
                .and_then(Option::as_ref)
                .and_then(|constant| constant_index(program, &constant.value, known));
            known.insert(constant, position);
            position
        }
        _ => match value.kind.unary() {
            Some((UnaryOperator::Negate, operand)) => {
                constant_index(program, operand, known)?.checked_neg()
            }
            _ => None,
        },
    }
}

/// TIME-9a.1: a key can follow a changing entry even when the key
/// itself is fixed. Only the latter determines the possible sources.
fn index_source(
    program: &Program,
    parent: &Type,
    index: &Expr,
    known: &mut Positions,
) -> IndexSource {
    if index.is_connection() {
        return IndexSource::Moving;
    }
    let offset = constant_index(program, index, known);
    if !super::shape::moving_offset(parent.omission_removed(), offset) {
        IndexSource::Fixed
    } else if offset.is_some() {
        IndexSource::Moving
    } else {
        IndexSource::AtBuild
    }
}

/// GEN-21a.2: the type of the connection that `index` is given as to a
/// dictionary with keys of the type `key`: an atomic of it where `index` is an
/// atomic, which may hold a struct that inherits it, and `key` otherwise. A key
/// that goes by parts is given as its plain value (TYPE-25.7).
fn key_form(key: &Type, index: &Expr) -> Type {
    let plain = key.without_key_parts();
    if matches!(index.ty.omission_removed(), Type::Atomic(_)) {
        Type::atomic(plain)
    } else {
        plain
    }
}

impl Builder<'_, '_> {
    /// GEN-21a.2: the connection that supplies `index`, a key given in the form
    /// `form` ([`key_form`]). An atomic of a struct that inherits the key's is
    /// converted to it.
    fn key_connection(&mut self, index: &Expr, form: &Type) -> Result<Operand, Unwritten> {
        let ty = if matches!(form, Type::Atomic(_)) {
            form
        } else {
            &index.ty
        };
        self.connection(index, ty)
    }

    /// EXPR-2: lower the parent before the index, including any bindings
    /// that the index can capture from it.
    pub(super) fn child(&mut self, value: &Expr) -> Option<Operand> {
        let mut order = Order::default();
        let (base, of, by) = if let Some((base, index, path)) = atomic_entry(value) {
            let of = self.member_parent(base);
            if order.include(self.site, base) && of.is_ok() {
                bind_expression(&mut self.bound, base);
            }
            order.include(self.site, index);
            let key_ty = if self.is_connection_expr(index) {
                index.ty.clone()
            } else {
                Type::atomic(index.ty.clone())
            };
            let by = Selector::Entry {
                key: self.connection(index, &key_ty),
                key_ty: Box::new(key_ty),
                at: index.at,
                path,
                ty: value.ty.clone(),
            };
            (base, of, by)
        } else if let Some((base, index)) = member(value) {
            let of = self.member_parent(base);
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
            let source = index_source(self.site.program, &base.ty, index, &mut self.positions);
            let follow = match base.ty.omission_removed() {
                Type::Dict { key, .. } => Some(Follow::Key(key_form(key, index))),
                Type::List { .. } if index.is_connection() => Some(Follow::Position),
                Type::List { .. } if source != IndexSource::Fixed => {
                    Some(Follow::Offset(index.ty.clone()))
                }
                Type::List { .. } => None,
                // TYPE-9, EXPR-7: an element of the list an atomic holds,
                // at an index the graph is built with.
                Type::Atomic(payload)
                    if matches!(**payload, Type::List { .. }) && !index.is_connection() =>
                {
                    None
                }
                _ => return None,
            };
            let of = self.member_parent(base);
            if order.include(self.site, base) && of.is_ok() {
                bind_expression(&mut self.bound, base);
            }
            order.include(self.site, index);
            let by = match follow {
                Some(by) => {
                    let key = match &by {
                        Follow::Key(form) => self.key_connection(index, form),
                        _ => self.connection(index, &index.ty),
                    };
                    Selector::Followed {
                        source,
                        by,
                        key,
                        at: index.at,
                    }
                }
                None => Selector::At {
                    save_parent: self.save_parents.pop_if(|at| *at == value.at).is_some(),
                    index: Box::new(statement::ordinary(&self.here(), index)),
                },
            };
            (&**base, of, by)
        };
        Some(self.push(
            value.at,
            Wired::Child {
                // TYPE-14: select from the published type. Omission only
                // determines whether the input or field must be supplied.
                parent: base.ty.omission_removed().clone(),
                of,
                by: Box::new(by),
            },
            &value.ty,
            order.sequenced(),
        ))
    }

    /// TIME-9: a child of a nullable connection is an endpoint of that
    /// connection. The null read the analyser records around the parent is of a
    /// value, and makes no step here.
    fn member_parent(&mut self, base: &Expr) -> Result<Operand, Unwritten> {
        if let Some(nullable) = nullable_parent(base) {
            let of = self.port(nullable);
            let save_parent = self.save_parents.pop_if(|at| *at == base.at).is_some();
            return Ok(self.selected_payload(base.at, of, &nullable.ty, &base.ty, save_parent));
        }
        self.port(base)
    }

    /// The V, of type `ty`, of the connection `of` of the type `parent`, a `V?`
    /// whose V has parts ([`Selector::Payload`]).
    pub(super) fn payload(
        &mut self,
        at: Location,
        of: Result<Operand, Unwritten>,
        parent: &Type,
        ty: &Type,
    ) -> Operand {
        self.selected_payload(at, of, parent, ty, false)
    }

    /// [`Self::payload`], where a compound assignment may write it back.
    fn selected_payload(
        &mut self,
        at: Location,
        of: Result<Operand, Unwritten>,
        parent: &Type,
        ty: &Type,
        save_parent: bool,
    ) -> Operand {
        self.push(
            at,
            Wired::Child {
                parent: parent.clone(),
                of,
                by: Box::new(Selector::Payload { save_parent }),
            },
            ty,
            false,
        )
    }

    /// TYPE-5, EXPR-8, EXPR-9: a struct, a tuple, a list or a dictionary
    /// written out with a connection in it is a connection of its type. Each
    /// part supplies its own connection in written order (EXPR-2). `None`
    /// for a form that is made in no such way.
    pub(super) fn made(&mut self, value: &Expr) -> Option<Operand> {
        let mut order = Order::default();
        let parts = match (&value.kind, &value.ty) {
            (ExprKind::Construct { arguments, .. }, _) => {
                let fields = fields_of(self.site.program, &value.ty)?;
                let mut members = Vec::with_capacity(fields.len());
                let mut written = vec![false; fields.len()];
                for argument in arguments {
                    let index = argument.parameter.filter(|&index| index < fields.len())?;
                    let from = self.part(&argument.value, &fields[index].1, &mut order);
                    written[index] = true;
                    members.push(Member { index, from });
                }
                for (index, (field, ty)) in fields.iter().enumerate() {
                    note(Work::FieldLookup);
                    if !written[index] {
                        let from = self.left_out_field(value, field, index, ty, &mut order);
                        members.push(Member { index, from });
                    }
                }
                Parts::Members(members)
            }
            (ExprKind::Tuple(entries), Type::Tuple(positions))
                if entries.len() == positions.len() =>
            {
                let members = entries.iter().zip(positions).enumerate();
                Parts::Members(
                    members
                        .map(|(index, (entry, ty))| Member {
                            index,
                            from: self.part(entry, ty, &mut order),
                        })
                        .collect(),
                )
            }
            (ExprKind::Sequence(entries), Type::List { element, size })
                if fixed(&value.ty) || fixed_list_size(size.as_ref()).is_none() =>
            {
                Parts::Entries(
                    entries
                        .iter()
                        .map(|entry| self.part(entry, element, &mut order))
                        .collect(),
                )
            }
            // EXPR-33: one with a key that is a connection is a call.
            (
                ExprKind::Pairs(entries),
                Type::Dict {
                    key: _,
                    value: held,
                },
            ) if !entries.iter().any(|(key, _)| key.is_connection()) => Parts::Keyed(
                entries
                    .iter()
                    .map(|(key, entry)| {
                        let from = self.ordinary(key);
                        if order.include(self.site, key) {
                            bind_expression(&mut self.bound, key);
                        }
                        (from, self.part(entry, held, &mut order))
                    })
                    .collect(),
            ),
            _ => return None,
        };
        Some(self.push(
            value.at,
            Wired::Made {
                ty: value.ty.clone(),
                parts: Box::new(parts),
            },
            &value.ty,
            order.sequenced(),
        ))
    }

    /// TYPE-5: `value` as the part of type `ty` of a made connection, taken
    /// as a temporal parameter of that type takes its argument.
    fn part(&mut self, value: &Expr, ty: &Type, order: &mut Order) -> Result<Operand, Unwritten> {
        if matches!(value.kind, ExprKind::Literal(Value::Null)) && null_is_left_out(ty) {
            return Ok(self.push(value.at, Wired::Silent { ty: ty.clone() }, ty, false));
        }
        let part = self.connection(value, ty);
        if order.include(self.site, value) && part.is_ok() {
            bind_expression(&mut self.bound, value);
        }
        part
    }

    /// TYPE-5, UNIT-8: the field `index` that the constructor `value` leaves
    /// out: the constant of its default, or a child that is never valid.
    fn left_out_field(
        &mut self,
        value: &Expr,
        field: &hgl_analyser::Member,
        index: usize,
        ty: &Type,
        order: &mut Order,
    ) -> Result<Operand, Unwritten> {
        let program = self.site.program;
        if let Some(declared) = field.default
            && let Some(written) = field_default(program, declared)
            && !matches!(written.value.kind, ExprKind::Literal(Value::Null))
        {
            let at = written.value.at;
            let default = applied_field_default(program, declared, &value.ty, ty)
                .ok_or_else(|| Unwritten::new(at, &reasons::WIRE_FIELD_DEFAULT))?
                .of_field(ty);
            order.include_default(&default);
            // FN-3, TYPE-9: that of an `atomic<V>?` is the constant of its
            // `atomic<V>`, which the field then takes (TYPE-14).
            let taken = match ty {
                Type::Nullable(payload) if matches!(**payload, Type::Atomic(_)) => payload,
                _ => ty,
            };
            // TYPE-4, TYPE-5: a field that a null is a default of is optional,
            // an `atomic<V?>` among them, and is then never valid.
            let silent_null = matches!(default.ty, Type::Nullable(_));
            let constant = Wired::Constant {
                value: default_operand(index, default, self.steps.len()),
                ty: taken.clone(),
                silent_null,
            };
            let of = self.push(at, constant, taken, false);
            if taken == ty {
                return Ok(of);
            }
            return Ok(self.push(
                at,
                Wired::View {
                    of: Ok(of),
                    ty: ty.clone(),
                },
                ty,
                false,
            ));
        }
        Ok(self.push(value.at, Wired::Silent { ty: ty.clone() }, ty, false))
    }

    /// EXPR-18, GEN-21e.3: the left operand reads the leaf from its
    /// temporary. Write back through those same parents even when the
    /// right operand rebinds the root.
    pub(super) fn rebound_place(
        &mut self,
        place: &Expr,
        root_ty: &Type,
        compound: bool,
        value: &Expr,
        at: Location,
    ) -> Operand {
        let mut parents = Vec::new();
        if compound {
            let mut base = place;
            while let Some((parent, _)) = level(base, true) {
                self.save_parents.push(base.at);
                parents.push(parent.ty.clone());
                base = parent;
            }
            if base.local_read().is_none() {
                // Compound writes through a live index, a growing list
                // or a dictionary have no saved path yet.
                self.save_parents.clear();
                parents.clear();
            }
        }
        // GEN-21e.2: a plain assignment evaluates each key once, in written
        // order, and then the RHS. A compound one's left operand has them.
        let mut levels = Vec::new();
        if parents.is_empty() {
            let mut base = place;
            while let Some((parent, level)) = level(base, compound) {
                levels.push((parent, level, &base.ty));
                base = parent;
            }
            levels.reverse();
        }
        let mut path: Vec<_> = levels
            .iter()
            .map(|(parent, level, ty)| {
                let position = match level {
                    Level::Payload => Position::Payload,
                    Level::Member(index) => Position::Member(*index),
                    Level::Indexed(index) => {
                        let source =
                            index_source(self.site.program, &parent.ty, index, &mut self.positions);
                        let key_ty = match &parent.ty {
                            Type::Dict { key, .. } => key_form(key, index),
                            _ => index.ty.clone(),
                        };
                        let key = if index.is_connection() {
                            self.key_connection(index, &key_ty)
                        } else {
                            Ok(self.ordinary(index))
                        };
                        if crate::calls::changes_in_scope(
                            self.site.program,
                            self.site.locals,
                            index,
                        ) {
                            bind_expression(&mut self.bound, index);
                        }
                        Position::Indexed {
                            key: Box::new(key),
                            key_ty: Box::new(key_ty),
                            at: index.at,
                            source,
                        }
                    }
                    Level::At(index) => {
                        let ordinary = statement::ordinary(&self.here(), index);
                        if crate::calls::changes_in_scope(
                            self.site.program,
                            self.site.locals,
                            index,
                        ) {
                            bind_expression(&mut self.bound, index);
                        }
                        Position::At(Box::new(ordinary))
                    }
                };
                (position, (*ty).clone())
            })
            .collect();
        let mut part = self.connection(value, &place.ty);
        if !parents.is_empty() && self.save_parents.is_empty() {
            parents.reverse();
            return self.push(
                at,
                Wired::Made {
                    ty: root_ty.clone(),
                    parts: Box::new(Parts::Compound { parents, part }),
                },
                root_ty,
                false,
            );
        }
        // GEN-21e.2: plain assignment reads its parents after the RHS.
        // Retain the usual refusal path if the call could not be lowered.
        self.save_parents.clear();
        if let Some((leaf, _)) = path.pop() {
            let parent = levels[0].0;
            let replacement = self.port(parent).map(|root| Replacement {
                root,
                path,
                member: leaf,
            });
            let updated = self.replace(at, &parent.ty, replacement, part);
            if parent.local_read().is_some() {
                return updated;
            }
            // A selected parent such as items[i] can itself be refused.
            // Preserve that read before reporting the unsupported writeback.
            part = Ok(updated);
        }
        self.replace(
            at,
            root_ty,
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

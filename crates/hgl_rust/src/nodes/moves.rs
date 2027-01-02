//! Rust for what value code reads of the change of a struct, a tuple or a fixed list of
//! scalars (TYPE-16c, TYPE-16i), as the `updated` of a dictionary of them has one for each
//! key. The engine keeps what became of each part in the place of that part:
//!
//! ```text
//! change.bid              change.first.update()                    f64?
//! change.updated[1]       the same of a tuple, each position in its place
//! change.updated          of a list: each position that was given, with its value
//! change.removed          lost::<P>(&change): the names of the fields, or the positions
//! ```
//!
//! Beside that, what an input of any type published in this cycle (END-3), and a change
//! that names positions or what it takes away (TYPE-16d, TYPE-16i):
//!
//! ```text
//! delta_value(x)                          (if x.modified() { Some(..) } else { None })..?
//! delta_value(quote)                      delta::<P>(&quote)..?
//! delta<list<i64, 2>>(updated: {i: x})    let mut temp2 = ..default(); temp2.0[slot(2, i)..?] = ..;
//! delta<Quote>(removed: {"ask",})         take_part(&mut temp2, 1)
//! ```

use std::fmt::Write as _;

use hgl_analyser::hir::LocalId;
use hgl_analyser::{NamedKind, Type};
use hgl_diagnostics::Location;
use hgl_lower::code::{Changes, Collection, Move, Value};
use hgl_lower::types::fields_of;

use super::Writer;
use super::parts::literal;
use super::repr::Repr;
use crate::collections::PATH as COLLECTIONS;
use crate::composites::{OUTCOME, PATH, Shape, failure_type, member, nullable_scalar, together};
use crate::graphs::{STR, single_type};
use crate::program::place;

/// When a change is written. A position that it computes must then be one that the type
/// has (TYPE-16f).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Written {
    /// Where it stands.
    Now,
    /// At the time of its `yield`, or never (SOURCE-3). Its Rust is the `Result` of the
    /// look-up.
    Later,
    /// It lies in another change or in a local, and can be read and never written.
    Elsewhere,
}

impl Writer<'_> {
    /// END-3, ERR-14. `value`, the `delta_value` of `input`. Where that published nothing the
    /// read fails, or is a failure as data in a place that takes a `result`.
    pub(super) fn received(&mut self, input: LocalId, value: &Value) -> String {
        let Some(read) = self.published(input, value.at) else {
            return self.no_delta(input, value.at);
        };
        if self.publishes_itself(input, value) || !matches!(value.ty, Type::Result { .. }) {
            return self.take(read, "value.unset_read", value.at);
        }
        let published = Type::delta(self.bindings[input].ty.omission_removed().clone());
        let read = self.widened(read, &published, value);
        let at = place(self.lowered, self.module, value.at);
        format!(
            "{OUTCOME}::from(({read}).ok_or_else(|| \
             ::hgl_engine::Fault::new(\"value.unset_read\", {at})))"
        )
    }

    /// ERR-14, TYPE-14. `read`, an `Option` or a `Result` of a value of the type `held`, for
    /// the result `value`. The success that the place asks for can be wider than that: an
    /// `i64?` for an `i64`.
    pub(super) fn widened(&mut self, read: String, held: &Type, value: &Value) -> String {
        match (self.repr(held), self.repr(&value.ty)) {
            (Some(given), Some(Repr::Checked(wanted))) if given != *wanted => {
                let Some(held) = wanted.takes(&given, "temp3".to_owned()) else {
                    let what = format!("this checked read as a `{}`", value.ty);
                    return self.missing(value.at, what);
                };
                // The change of a nullable has the Rust type of the nullable.
                if held == "temp3" {
                    return read;
                }
                format!("{read}.map(|temp3| {held})")
            }
            _ => read,
        }
    }

    /// TYPE-16a. Whether `value`, the `delta_value` of `input`, has the type of that input. One
    /// that is a `result` publishes one, and its `delta_value` is then no checked read.
    pub(super) fn publishes_itself(&self, input: LocalId, value: &Value) -> bool {
        self.bindings[input].ty.omission_removed() == &value.ty
    }

    /// ERR-15. A checked read where a `T?` is expected: null where the input published nothing.
    pub(super) fn received_or_null(&mut self, input: LocalId, at: Location) -> String {
        match self.published(input, at) {
            Some(read) => read,
            None => self.no_delta(input, at),
        }
    }

    fn no_delta(&mut self, input: LocalId, at: Location) -> String {
        let what = format!(
            "the `delta_value` of an input of the type `{}`",
            self.bindings[input].ty
        );
        self.missing(at, what)
    }

    /// END-3. An `Option` of what `input` published in this cycle. `None` for a type whose
    /// change is not written.
    fn published(&mut self, input: LocalId, at: Location) -> Option<String> {
        let view = self.view(input).to_owned();
        if let Some(keyed) = self.keyed(input) {
            return Some(format!("{view}.{}()", keyed.received()));
        }
        // TYPE-11. The change of a window is what arrived, which no read of a whole change
        // has here.
        if let Some(entries) = self.entries_of(input) {
            let plain = !entries.shape.holds_window();
            return plain.then(|| format!("{view}.changes()"));
        }
        if let Some(shape) = self.composite(input) {
            return (shape.is_kept() && !shape.holds_window())
                .then(|| format!("{PATH}::delta::<{}>(&{view})", shape.places()));
        }
        // What it published is its whole value.
        let ty = &self.bindings[input].ty;
        let whole = single_type(self.lowered.program, ty).is_some()
            || nullable_scalar(self.lowered.program, ty).is_some()
            || failure_type(self.lowered.program, ty).is_some()
            || matches!(ty, Type::Atomic(_));
        whole.then(|| {
            let read = self.read(input, at);
            format!("(if {view}.modified() {{ Some({read}) }} else {{ None }})")
        })
    }

    /// TYPE-16d, TYPE-16i. `value`, the change of what has the shape `shape` that does
    /// `moves`. Each value is evaluated once, in the order written (EXPR-2), and then the
    /// positions are looked up. A computed one that the type does not have fails the write
    /// of the change (TYPE-16f), so it is refused where the change is `written` elsewhere.
    pub(super) fn moves(
        &mut self,
        moves: &[Move],
        shape: &Shape,
        value: &Value,
        written: Written,
        depth: usize,
    ) -> String {
        const COMPUTED: &str = "a computed position in a change that is not written at once";
        if shape.holds_window() {
            return self.missing(value.at, "this change of what holds a window");
        }
        let whole = shape.entry_parts();
        let length = match shape {
            Shape::Members(members) => members.len(),
            Shape::List(_, length) => *length,
            Shape::Leaf(_) | Shape::Nullable(_) | Shape::Rolling(..) => {
                return self.missing(value.at, "the change of a scalar");
            }
        };
        let (mut text, mut given, mut lost) = (String::from("{ "), String::new(), String::new());
        if written == Written::Elsewhere
            && let Some(at) = moves.iter().find_map(computed)
        {
            return self.missing(at, COMPUTED);
        }
        for (nth, part) in moves.iter().enumerate() {
            let (held, at) = (
                format!("temp{}", 2 * nth + 3),
                format!("temp{}", 2 * nth + 4),
            );
            match (part, shape) {
                (Move::Part(place, change), Shape::Members(members)) if *place < length => {
                    let part = &members[*place];
                    let change = self.part_update(change, part, depth);
                    let ty = part.entry_parts();
                    let _ = write!(text, "let {held}: {ty}::Change = {change}; ");
                    let _ = write!(given, "temp2{} = {held}; ", member(*place));
                }
                (Move::Element(position, change), Shape::List(element, _)) => {
                    let found = format!("{PATH}::slot({length}, {at})");
                    let found = self.take(found, "value.index_out_of_range", position.at);
                    let position = self.fitted(position, Some(&Repr::Scalar("i64")), depth);
                    let change = self.entry_change(element, change, false, depth);
                    let ty = element.entry_parts();
                    let _ = write!(
                        text,
                        "let {at}: i64 = {position}; let {held}: {ty}::Change = {change}; "
                    );
                    let _ = write!(given, "temp2.0[{found}] = {held}; ");
                }
                (Move::Lost(parts), _) => {
                    let (ty, found) = match self.field_names(&value.ty) {
                        Some(names) => {
                            let found =
                                format!("{names:?}.iter().position(|temp5| *temp5 == &**temp6)");
                            (STR, self.take(found, "value.no_field", parts.at))
                        }
                        None => {
                            let found = format!("{PATH}::slot({length}, *temp6)");
                            let found = self.take(found, "value.index_out_of_range", parts.at);
                            ("i64", found)
                        }
                    };
                    let members = Repr::Members(Box::new(Repr::Scalar(ty)));
                    let parts = self.fitted(parts, Some(&members), depth);
                    let _ = write!(text, "let {held}: {COLLECTIONS}::Members<{ty}> = {parts}; ");
                    let _ = write!(
                        lost,
                        "for temp6 in {held}.iter() {{ let temp6: usize = {found}; \
                         {whole}::take_part(&mut temp2, temp6); }} "
                    );
                }
                _ => return self.missing(value.at, "this part of a change"),
            }
        }
        // TYPE-16g. A null that is no update leaves a part that `removed` names lost.
        let edits = given + &lost;
        let variable = if edits.is_empty() { "" } else { "mut " };
        let empty = format!("<{whole}::Change as ::std::default::Default>::default()");
        if written == Written::Later {
            // A look-up that fails leaves this closure, and not the source.
            return format!(
                "{text}(|| -> ::std::result::Result<{whole}::Change, ::hgl_engine::Fault> {{ \
                 let {variable}temp2 = {empty}; {edits}Ok(temp2) }})() }}"
            );
        }
        format!("{text}let {variable}temp2 = {empty}; {edits}temp2 }}")
    }

    /// The value that the change `of` of a struct gives the field at `place`, null where
    /// it gives none.
    pub(super) fn moved_field(&mut self, of: &Value, place: usize, depth: usize) -> String {
        format!("{}{}.update()", self.held_value(of, depth), member(place))
    }

    /// The property `property` of `of`, the change of what has the shape `shape`.
    pub(super) fn moved_property(
        &mut self,
        of: &Value,
        (shape, property): (&Shape, Changes),
        at: Location,
        depth: usize,
    ) -> String {
        let held = self.held_value(of, depth);
        match (shape, property) {
            (Shape::Members(members), Changes::Given) => {
                let places = 0..members.len();
                let parts = places.map(|place| format!("temp3{}.update()", member(place)));
                format!("{{ let temp3 = &{held}; {} }}", together(parts))
            }
            (Shape::List(..), Changes::Given) => format!(
                "{held}.0.iter().enumerate().filter_map(|(temp5, temp6)| \
                 Some((temp5 as i64, temp6.update()?))).collect::<::hgl_engine::collections::Entries<_, _>>()"
            ),
            (_, Changes::Removed) => {
                let (ty, place) = match self.field_names(&of.ty) {
                    Some(names) => (STR, format!("{STR}::from({names:?}[temp5])")),
                    None => ("i64", "temp5 as i64".to_owned()),
                };
                format!(
                    "{PATH}::lost::<{}>(&{held}).into_iter().map(|temp5| {place})\
                     .collect::<::hgl_engine::collections::Members<{ty}>>()",
                    shape.places()
                )
            }
            // TYPE-16e. A fixed list never changes its size.
            (Shape::List(..), Changes::Size) => format!("{{ let _ = &{held}; None::<i64> }}"),
            (Shape::Leaf(_) | Shape::Nullable(_) | Shape::Rolling(..), _) | (_, Changes::Size) => {
                self.missing(at, "a property of the change of a scalar")
            }
        }
    }

    /// The names of the fields of the struct that `change` is a change of.
    fn field_names(&self, change: &Type) -> Option<Vec<String>> {
        let Type::Delta(of) = change else {
            return None;
        };
        let Type::Named {
            kind: NamedKind::Struct,
            ..
        } = &**of
        else {
            return None;
        };
        let fields = fields_of(self.lowered.program, of)?.into_iter();
        Some(fields.map(|(field, _)| field.name.clone()).collect())
    }
}

/// What `value` does, where that is a change written out by its positions or with what it
/// takes away.
pub(super) fn moves_of(value: &Value) -> Option<&[Move]> {
    match (value.make(), value.collection()) {
        (None, Some(Collection::Moves(moves))) => Some(moves),
        _ => None,
    }
}

/// TYPE-16f, TYPE-16i. Where `part` names a position or a field that is computed.
pub(super) fn computed(part: &Move) -> Option<Location> {
    match part {
        Move::Element(position, _) if !literal(position) => Some(position.at),
        Move::Lost(parts) if !written_out(parts) => Some(parts.at),
        _ => None,
    }
}

/// Whether `parts`, the names or the positions that a change takes away, are written out, so
/// that the analyser has checked each.
fn written_out(parts: &Value) -> bool {
    use hgl_lower::code::ValueKind;
    let Some(Collection::Set(parts)) = parts.collection() else {
        return false;
    };
    let constant = |part: &Value| matches!(part.kind, ValueKind::Literal(_));
    parts.iter().all(constant)
}

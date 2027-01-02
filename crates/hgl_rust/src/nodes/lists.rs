//! Rust for the reads of a list in value code: the whole of a window (TYPE-11),
//! one element (EXPR-7) and the length (COLL-1). And for a list that a loop makes
//! (EXPR-17), a pass for each entry, as a `for` has them:
//!
//! ```text
//! [for i in 0..<n: i * i]    { let mut temp101: Vec<i64> = Vec::new();
//!                              for i in (0)..(n) { let temp3: i64 = ..; temp101.push(temp3); }
//!                              temp101 }
//! ```
//!
//! A window that is an input of the node, or a part of one, is read in place, through the
//! engine's view of it. That fails before the window is all valid (ERR-14).

use hgl_analyser::Type;
use hgl_analyser::hir::LocalId;
use hgl_diagnostics::Location;
use hgl_lower::code::{Call, Collection, Comprehension, Constant, Element, Value, ValueKind};
use hgl_lower::nodes::Role;

use super::repr::Repr;
use super::{Writer, indent};
use crate::collections::Keyed;
use crate::composites::{self, Shape};
use crate::program::place;
use crate::reasons;

/// What holds the entries of a list while a loop makes them. The head of a loop and an entry
/// use the temporaries below it.
const ENTRIES: &str = "temp101";

/// The most entries that a list gets room for before its first pass. An entry can fail at
/// once, so a long loop does not take the memory for all of them first.
const ROOM: usize = 1 << 16;

impl Writer<'_> {
    /// Whether `local` is a window endpoint.
    fn is_window(&self, local: LocalId) -> bool {
        let local = &self.bindings[local];
        matches!(local.role, Role::Input | Role::Out)
            && matches!(local.ty, Type::RollingWindow { .. })
    }

    /// ERR-14. The window that the name `local` of a `let` holds, a part of an input
    /// (`let w = d[0]`). `None` for any other local.
    pub(super) fn held_window(&self, local: LocalId) -> Option<Shape> {
        match &self.bindings[local].ty {
            Type::Endpoint(of) => Shape::rolling(self.lowered.program, of),
            _ => None,
        }
    }

    /// The values that the window of the view `view` holds, oldest first, as a list of its
    /// own. A failure is at `at`.
    pub(super) fn window_values(&self, view: &str, at: Location) -> String {
        let at = place(self.lowered, self.module, at);
        format!("{view}.read({at})?.cloned().collect::<::std::vec::Vec<_>>()")
    }

    /// The view of the window that `value` names: an endpoint by itself, a part of one or
    /// the name of a `let` for such a part (TYPE-9, TYPE-11). `None` for any other value.
    pub(super) fn window_view(&mut self, value: &Value, depth: usize) -> Option<String> {
        if let Some(local) = self.window(value) {
            return Some(self.view(local).to_owned());
        }
        let of = value.part().filter(|of| of.asks.is_none())?;
        if !matches!(self.part_shape(of), Some(Shape::Rolling(..))) {
            return None;
        }
        self.part_place(of, value.at, depth)
    }

    /// Whether `value` names the result or a part of it.
    fn names_out(&self, value: &Value) -> bool {
        let part = value.part().map(|of| of.root);
        let root = part.or_else(|| self.window(value));
        root.is_some_and(|root| self.bindings[root].role == Role::Out)
    }

    /// The endpoint that `value` reads, where that is a window.
    pub(super) fn window(&self, value: &Value) -> Option<LocalId> {
        match value.kind {
            ValueKind::Read(local) if self.is_window(local) => Some(local),
            _ => None,
        }
    }

    /// TYPE-11, ERR-14. A window read whole is a list of its own. `None` where
    /// `local` is no window.
    pub(super) fn window_list(&mut self, local: LocalId, at: Location) -> Option<String> {
        if !self.is_window(local) {
            return None;
        }
        Some(self.window_values(self.view(local), at))
    }

    /// TIME-9, END-7, END-9. A window is all valid from its minimum on, an input with
    /// parts, a dictionary or a growing list where each of them is valid, and any other where it is
    /// valid itself.
    pub(super) fn all_valid(&mut self, locals: &[LocalId], at: Location) -> String {
        if locals.iter().any(|&local| match self.bindings[local].role {
            Role::Input => false,
            Role::Out => {
                !self.is_window(local)
                    && self.edited().is_none()
                    && self.null_shape(local).is_none()
            }
            _ => true,
        }) {
            return self.missing(at, "the `all_valid` endpoint question of the result");
        }
        let tests: Vec<_> = locals
            .iter()
            .map(|&local| {
                let view = self.view(local);
                if let Some(test) = self.null_test(local, "all_valid_or_null") {
                    test
                } else if self.bindings[local].role == Role::Out && self.edited().is_some() {
                    format!("{}::all_valid(&{view}.parts())", composites::PATH)
                } else if self.composite(local).is_some() {
                    format!("{}::all_valid(&{view})", composites::PATH)
                } else if self.is_window(local)
                    || matches!(
                        self.keyed(local).or_else(|| self.null_keyed(local)),
                        Some(Keyed::Dict(..) | Keyed::List(_))
                    )
                    || self.entries_of(local).is_some()
                {
                    format!("{view}.all_valid()")
                } else {
                    format!("{view}.valid()")
                }
            })
            .collect();
        if tests.is_empty() {
            "true".into()
        } else {
            format!("({})", tests.join(" && "))
        }
    }

    /// EXPR-7. The list and the index are each evaluated once, in the order
    /// written (EXPR-2). An index below zero counts from the end.
    pub(super) fn element(&mut self, of: &Element, value: &Value, depth: usize) -> String {
        let index = self.value(&of.index, depth);
        let index = format!("let temp4: i64 = {index}; ");
        let list = if let Some(view) = self.window_view(&of.list, depth) {
            // EXPR-2, TIME-7. A later index can rewrite out. Keep both the
            // element and the length from the read before that write.
            if !of.index_first && of.index.changes && self.names_out(&of.list) {
                let snapshot = self.window_values(&view, of.list.at);
                format!("let temp3 = {snapshot}; ")
            } else {
                let at = place(self.lowered, self.module, of.list.at);
                format!("let temp3 = {view}.checked_window({at})?; ")
            }
        } else {
            let Some(repr @ Repr::Elements(_)) = self.repr(&of.list.ty) else {
                return self.missing(
                    value.at,
                    format_args!("an element of the type `{}`", of.list.ty),
                );
            };
            let list = self.borrowed_list(&of.list, of.index.changes, depth);
            format!("let temp3: &{} = {list}; ", repr.text())
        };
        let both = if of.index_first {
            index + &list
        } else {
            list + &index
        };
        let found = self.take(
            "usize::try_from(temp4).ok().and_then(|temp5| temp3.get(temp5)).cloned()".into(),
            "value.index_out_of_range",
            value.at,
        );
        format!(
            "{{ {both}let temp4 = if temp4 < 0 {{ temp4 + temp3.len() as i64 }} else {{ temp4 }}; {found} }}"
        )
    }

    /// EXPR-17. A list with an entry for each pass of a loop. An entry that fails ends the
    /// whole. One of a fixed length has the form of any other list here (TYPE-10).
    pub(super) fn made_by_loop(
        &mut self,
        of: &Comprehension,
        value: &Value,
        depth: usize,
    ) -> String {
        let Some(Repr::Elements(element)) = self.repr(&value.ty) else {
            let ty = value.ty.to_string();
            return self.missing_for(value.at, &reasons::MADE_TYPE, Some(&ty));
        };
        self.loop_with(of, &element, element.text(), value.at, depth)
    }

    /// A loop whose entries have the representation `element` and the Rust type `ty`.
    fn loop_with(
        &mut self,
        of: &Comprehension,
        element: &Repr,
        ty: String,
        at: Location,
        depth: usize,
    ) -> String {
        let Some(head) = self.loop_head(&of.names, &of.over, at, depth + 1) else {
            return String::new();
        };
        let entry = self.fitted(&of.entry, Some(element), depth + 2);
        let known = of.passes.filter(|count| *count <= ROOM);
        let room = known.map_or("new()".to_owned(), |count| {
            format!("with_capacity({count})")
        });
        let (outer, tab) = (indent(depth), indent(depth + 1));
        format!(
            "{{\n{tab}let mut {ENTRIES}: ::std::vec::Vec<{ty}> = ::std::vec::Vec::{room};\n\
             {head}{tab}    let temp3: {ty} = {entry};\n\
             {tab}    {ENTRIES}.push(temp3);\n{tab}}}\n{tab}{ENTRIES}\n{outer}}}"
        )
    }

    /// TYPE-10, EXPR-17. The same in the form of an endpoint, where `value` is made by a loop
    /// and its type is a fixed list whose parts are written. `None` for any other value.
    pub(super) fn row_by_loop(&mut self, value: &Value, depth: usize) -> Option<String> {
        let Some(Collection::Each(of)) = value.collection() else {
            return None;
        };
        let Shape::List(element, length) = self.shape(&value.ty)? else {
            return None;
        };
        let expected = Repr::part(&element);
        let ty = element.value();
        let made = self.loop_with(of, &expected, ty.clone(), value.at, depth);
        Some(format!(
            "{}::row::<{ty}, {length}>(&{made})",
            composites::PATH
        ))
    }

    /// COLL-1. The length of the one argument of `call`, a list, a set or a
    /// dictionary.
    pub(super) fn length(&mut self, call: &Call, depth: usize) -> String {
        let [argument] = call.arguments.as_slice() else {
            return self.missing(call.site, "this call of `len`");
        };
        let value = &argument.value;
        let count = if let Some(view) = self.window_view(value, depth) {
            let at = place(self.lowered, self.module, value.at);
            format!("{view}.checked_window({at})?.len()")
        } else if let Some(size) = self.listed_size(value) {
            size
        } else if let Some(held) = self.keyed_view(value) {
            format!("{held}.size()")
        } else if matches!(
            self.repr(&value.ty),
            Some(Repr::Elements(_) | Repr::Members(_) | Repr::Entries(..))
        ) || self.entries(&value.ty).is_some()
        {
            if matches!(value.ty, Type::List { .. }) {
                format!("({}).len()", self.borrowed_list(value, false, depth))
            } else {
                format!("{}.len()", self.list(value, false, depth))
            }
        } else {
            return self.missing(
                call.site,
                format_args!("the argument type `{}` of `len`", value.ty),
            );
        };
        format!("i64::try_from({count}).unwrap_or(i64::MAX)")
    }

    /// A borrow for a read-only operation. UNIT-13 constants already give a
    /// shared reference. For other lists, borrow a snapshot where necessary.
    fn borrowed_list(&mut self, value: &Value, changes: bool, depth: usize) -> String {
        if let ValueKind::Literal(Constant::Named(module, declaration)) = value.kind
            && matches!(value.ty, Type::List { .. })
            && self
                .lowered
                .constants
                .get((module, declaration), None)
                .is_some()
        {
            return self.constant((module, declaration), value.at, true);
        }
        format!("&{}", self.list(value, changes, depth))
    }

    /// A list that is only looked at: a local by its name, unless what is
    /// evaluated after it `changes` a local.
    pub(super) fn list(&mut self, value: &Value, changes: bool, depth: usize) -> String {
        match value.kind {
            ValueKind::Read(local)
                if !changes
                    && (self.plain(local) || self.bindings[local].role == Role::Setting) =>
            {
                self.name(local)
            }
            _ if !changes && let Some(place) = self.property_place(value) => place,
            _ => self.value(value, depth),
        }
    }
}

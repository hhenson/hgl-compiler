//! Rust for the reads of a list in value code: the whole of a window (TYPE-11),
//! one element (EXPR-7) and the length (COLL-1).
//!
//! A window that an input of the node holds is read in place, through the
//! engine's view of it. That fails before the window is all valid (ERR-14).

use hgl_analyser::Type;
use hgl_analyser::hir::LocalId;
use hgl_diagnostics::Location;
use hgl_lower::code::{Call, Constant, Element, Step, Value, ValueKind};
use hgl_lower::nodes::Role;

use super::repr::Repr;
use super::{Updated, Writer, indent};
use crate::collections::{Keyed, PATH};
use crate::composites;
use crate::program::place;

impl Writer<'_> {
    /// Whether `local` is a window endpoint.
    fn is_window(&self, local: LocalId) -> bool {
        let local = &self.bindings[local];
        matches!(local.role, Role::Input | Role::Out)
            && matches!(local.ty, Type::RollingWindow { .. })
    }

    /// The held values of the window `local`, as an iterator over references,
    /// oldest first. A failure is at `at`.
    fn held(&self, local: LocalId, at: Location) -> String {
        let at = place(self.lowered, self.module, at);
        format!("{}.read({at})?", self.view(local))
    }

    /// The endpoint that `value` reads, where that is a window.
    fn window(&self, value: &Value) -> Option<LocalId> {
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
        let held = self.held(local, at);
        Some(format!("{held}.cloned().collect::<::std::vec::Vec<_>>()"))
    }

    /// TIME-9, END-7, END-9. A window is all valid from its minimum on, an input with
    /// parts or a dictionary where each of them is valid, and any other where it is
    /// valid itself.
    pub(super) fn all_valid(&mut self, locals: &[LocalId], at: Location) -> String {
        if locals.iter().any(|&local| match self.bindings[local].role {
            Role::Input => false,
            Role::Out => !self.is_window(local) && self.edited().is_none(),
            _ => true,
        }) {
            return self.missing(at, "the `all_valid` endpoint question of the result");
        }
        let tests: Vec<_> = locals
            .iter()
            .map(|&local| {
                let view = self.view(local);
                if self.bindings[local].role == Role::Out && self.edited().is_some() {
                    format!("{}::all_valid(&{view}.parts())", composites::PATH)
                } else if self.composite(local).is_some() {
                    format!("{}::all_valid(&{view})", composites::PATH)
                } else if self.is_window(local)
                    || matches!(self.keyed(local), Some(Keyed::Dict(..)))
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
        let list = if let Some(local) = self.window(&of.list) {
            // EXPR-2, TIME-7. A later index can rewrite out. Keep both the
            // element and the length from the read before that write.
            if !of.index_first && of.index.changes && self.bindings[local].role == Role::Out {
                let snapshot = self.window_list(local, of.list.at).unwrap();
                format!("let temp3 = {snapshot}; ")
            } else {
                let view = self.view(local);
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

    /// EXPR-3, EXPR-18, GEN-20a. An assignment to an element of a list or to an entry
    /// of a dictionary, each in a local. The index or the key is evaluated once, then
    /// the value, and then the place is looked up. An entry that is not there is added.
    /// The last of `to` is where a compound assignment reads the place in its value.
    pub(super) fn set_part(
        &mut self,
        (local, path, updates): (LocalId, &[Step], Option<Location>),
        value: &Value,
        at: Location,
        depth: usize,
    ) -> String {
        let ty = &self.bindings[local].ty;
        let (step, step_ty, value_ty) = match (path, self.repr(ty)) {
            ([Step::Position(index)], Some(Repr::Elements(element))) => {
                (index, Box::new(Repr::Scalar("i64")), element)
            }
            ([Step::Key(key)], Some(Repr::Entries(key_ty, value_ty))) => (key, key_ty, value_ty),
            _ => return self.set_deep((local, path, updates), value, at, depth),
        };
        let step = self.fitted(step, Some(&*step_ty), depth + 1);
        // The value can hold another assignment, which has its own part.
        let updated = updates.map(|at| Updated {
            local,
            at,
            read: None,
        });
        let around = std::mem::replace(&mut self.updated, updated);
        let value = self.fitted(value, Some(&*value_ty), depth + 1);
        if std::mem::replace(&mut self.updated, around).is_some() {
            return self.missing(at, "a compound assignment that does not read its place");
        }
        let write = if matches!(path, [Step::Key(_)]) {
            format!("{PATH}::put(&mut {}, temp2, temp3)", self.locals[local])
        } else {
            format!("*{} = temp3", self.element_at(local, "get_mut", at))
        };
        let (tab, step_ty, value_ty) = (indent(depth), step_ty.text(), value_ty.text());
        format!(
            "{tab}{{\n{tab}    let temp2: {step_ty} = {step};\n\
             {tab}    let temp3: {value_ty} = {value};\n{tab}    {write};\n{tab}}}\n"
        )
    }

    /// EXPR-18. The read at `at` of the part that a compound assignment updates.
    pub(super) fn updated_part(&mut self, at: Location) -> String {
        let Some(Updated { local, read, .. }) = self.updated.take() else {
            unreachable!("the caller found the part");
        };
        if let Some(read) = read {
            return read;
        }
        if matches!(self.bindings[local].ty, Type::Dict { .. }) {
            // ERR-6. A compound assignment adds no key.
            let name = &self.locals[local];
            let found = format!("{name}.iter().find(|temp5| temp5.0 == temp2)");
            let found = format!("{found}.map(|temp5| temp5.1.clone())");
            return self.take(found, "value.missing_key", at);
        }
        format!("{}.clone()", self.element_at(local, "get", at))
    }

    /// EXPR-7. The element of the list `local` whose index is in `temp2`, by `get` or
    /// `get_mut`. An index below zero counts from the end.
    fn element_at(&self, local: LocalId, get: &str, at: Location) -> String {
        let name = &self.locals[local];
        let index = format!("if temp2 < 0 {{ temp2 + {name}.len() as i64 }} else {{ temp2 }}");
        let found = format!("usize::try_from({index}).ok().and_then(|temp5| {name}.{get}(temp5))");
        self.take(found, "value.index_out_of_range", at)
    }

    /// COLL-1. The length of the one argument of `call`, a list, a set or a
    /// dictionary.
    pub(super) fn length(&mut self, call: &Call, depth: usize) -> String {
        let [argument] = call.arguments.as_slice() else {
            return self.missing(call.site, "this call of `len`");
        };
        let value = &argument.value;
        let count = if let Some(local) = self.window(value) {
            let at = place(self.lowered, self.module, value.at);
            format!("{}.checked_window({at})?.len()", self.view(local))
        } else if let Some(held) = self.keyed_view(value) {
            format!("{held}.size()")
        } else if matches!(
            self.repr(&value.ty),
            Some(Repr::Elements(_) | Repr::Entries(..))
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
                if !changes && matches!(self.bindings[local].role, Role::Plain | Role::Setting) =>
            {
                self.locals[local].clone()
            }
            _ if !changes && let Some(place) = self.property_place(value) => place,
            _ => self.value(value, depth),
        }
    }
}

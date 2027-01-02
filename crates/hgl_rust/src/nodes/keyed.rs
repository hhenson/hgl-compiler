//! Rust for a set or a dictionary in a node: what it reads of one (TIME-1, END-8,
//! COLL-1 to COLL-3), what it publishes (TIME-7), and an `invalidate` (END-11).
//!
//! An input is read in place, through the engine's view: a loop, a size, a key and
//! an entry copy nothing else. A whole one in a local owns an indexed snapshot. The
//! engine finds the net change of an evaluation, and refuses a write after an
//! `invalidate` (END-4, END-5). What a dictionary needs whose entries have parts is in
//! `entries`.

use std::fmt::Write as _;

use hgl_analyser::hir::{EndpointOperation, LocalId};
use hgl_analyser::{DeclarationKind, Type};
use hgl_diagnostics::Location;
use hgl_lower::code::{Call, Changes, Collection, Part, Place as To, Step, Value, ValueKind};
use hgl_lower::nodes::Role;

use super::moves::Written;
use super::repr::Repr;
use super::{CLEARED, FOLLOWS, Writer, indent};
use crate::collections::{Keyed, PATH, hashed};
use crate::program::place;

impl Writer<'_> {
    /// The set or the dictionary that the input or the result `local` is.
    pub(super) fn keyed(&self, local: LocalId) -> Option<Keyed> {
        let local = &self.bindings[local];
        let endpoint = matches!(local.role, Role::Input | Role::Out);
        endpoint.then(|| Keyed::of(&local.ty)).flatten()
    }

    /// The set or the dictionary that the node gives.
    pub(super) fn publishes_keyed(&self) -> Option<Keyed> {
        let output = self.node.and_then(|node| node.output.as_ref());
        output.and_then(|output| Keyed::of(&output.ty))
    }

    /// The engine's own set or dictionary that `value` reads, by reference. `None`
    /// where it is no endpoint of the node.
    pub(super) fn keyed_view(&self, value: &Value) -> Option<String> {
        let ValueKind::Read(local) = value.kind else {
            return None;
        };
        if self.keyed(local).is_none() {
            self.entries_of(local)?;
        }
        Some(self.held_whole(local, value.at))
    }

    /// TIME-1. Even a size or key lookup reads the dictionary whole. Entries
    /// with parts need the same check as a loop. The TIME-9a exception for
    /// plain abstract structs lies outside the shapes that `entries_of` accepts.
    fn held_whole(&self, local: LocalId, at: Location) -> String {
        let view = self.view(local);
        let read = if self.entries_of(local).is_some() {
            "whole_value"
        } else {
            "value"
        };
        self.take(format!("{view}.{read}()"), "value.unset_read", at)
    }

    /// TIME-1. `local` read whole, as an indexed snapshot. `None` where it is no
    /// endpoint that is a set or a dictionary.
    pub(super) fn read_keyed(&self, local: LocalId, at: Location) -> Option<String> {
        let each = self.each_of(local, at)?;
        let ty = self.repr(&self.bindings[local].ty)?.text();
        Some(format!("{each}.collect::<{ty}>()"))
    }

    /// An iterator over the members or the entries of the endpoint `local`.
    fn each_of(&self, local: LocalId, at: Location) -> Option<String> {
        let each = match self.keyed(local)? {
            Keyed::Set(_) => "members",
            Keyed::Dict(..) => "entries",
        };
        Some(format!("{}.{each}()", self.held_whole(local, at)))
    }

    /// CTRL-12, CTRL-17. What a loop over `value` goes through, where that is an
    /// input: no statement changes one, so it is read in place.
    pub(super) fn looped(&mut self, value: &Value) -> Option<String> {
        match value.kind {
            ValueKind::Read(local) if self.bindings[local].role == Role::Input => {
                let wholes = self.whole_entries(local, value.at);
                wholes.or_else(|| self.each_of(local, value.at))
            }
            _ => None,
        }
    }

    /// COLL-2, COLL-3. Whether the first argument of `call`, a set or a dictionary,
    /// has the second one. The first is read before the second is evaluated
    /// (EXPR-2).
    pub(super) fn membership(&mut self, call: &Call, depth: usize) -> String {
        let [held, key] = call.arguments.as_slice() else {
            return self.missing(call.site, "this call of `has`");
        };
        if (held.parameter, key.parameter) != (0, 1) || key.value.changes {
            return self.missing(call.site, "this call of `has`");
        }
        const LISTED: &str = "temp3.iter().any(|temp5| temp5.0 == temp4)";
        let entries = self.entries(&held.value.ty);
        let (ty, listed) = match self.repr(&held.value.ty) {
            _ if let Some(entries) = &entries => (Box::new(Repr::Scalar(entries.key)), LISTED),
            Some(Repr::Members(ty)) => (ty, "temp3.contains(&temp4)"),
            Some(Repr::Entries(ty, _)) => (ty, LISTED),
            _ => {
                let what = format!("the argument type `{}` of `has`", held.value.ty);
                return self.missing(call.site, what);
            }
        };
        let listed = if self.property_place(&held.value).is_some() {
            listed
        } else {
            "temp3.has(&temp4)"
        };
        let (from, test) = match self.keyed_view(&held.value) {
            Some(view) => (view, "temp3.has(&temp4)"),
            None => (format!("&{}", self.list(&held.value, false, depth)), listed),
        };
        let key = self.argument(key, &ty, depth);
        let ty = ty.text();
        format!("{{ let temp3 = {from}; let temp4: {ty} = {key}; {test} }}")
    }

    /// IDX-4. The value that the dictionary in `call` has for a key, a held null too, or
    /// for a key that is not there a failure as data.
    pub(super) fn dictionary_get(&mut self, call: &Call, depth: usize) -> String {
        let (held, key, key_first) = match call.arguments.as_slice() {
            [held, key] if (held.parameter, key.parameter) == (0, 1) => (held, key, false),
            [key, held] if (held.parameter, key.parameter) == (0, 1) => (held, key, true),
            _ => return self.missing(call.site, "this call of `get`"),
        };
        let Some(Repr::Entries(ty, _)) = self.repr(&held.value.ty) else {
            let what = format!("the argument type `{}` of `get`", held.value.ty);
            return self.missing(call.site, what);
        };
        // EXPR-2. Each is evaluated once, in the order written. The dictionary is copied
        // where a key after it can change it, and the key is a value of its own.
        let changes = !key_first && key.value.changes;
        let read = if self.property_place(&held.value).is_some() && !changes {
            "delta_get_result"
        } else {
            "get_result"
        };
        let from = self.list(&held.value, changes, depth);
        let from = format!("let temp3 = &{from}; ");
        let key = self.argument(key, &ty, depth);
        let key = format!("let temp4: {} = {key}; ", ty.text());
        let (first, second) = if key_first { (key, from) } else { (from, key) };
        format!("{{ {first}{second}{PATH}::{read}(temp3, &temp4) }}")
    }

    /// IDX-4. Whether `id` is core's `get` of a dictionary with a fallback. Its body
    /// goes through a `result`, which is not needed here.
    pub(super) fn gets(&self, (module, declaration): (usize, usize)) -> bool {
        let program = self.lowered.program;
        let declared = &program.modules[module].declarations[declaration];
        self.names.core == Some(module)
            && declared.name == "get"
            && matches!(declared.kind, DeclarationKind::Implementation(..))
    }

    /// END-8. An entry of the dictionary of keys `ty` that the endpoint `of.root` is,
    /// read or asked by `key`. A key that is not there has no value.
    pub(super) fn entry(
        &mut self,
        of: &Part,
        (key, ty): (&Value, &'static str),
        at: Location,
        depth: usize,
    ) -> String {
        let result = self.bindings[of.root].role == Role::Out;
        let key = self.fitted(key, Some(&Repr::Scalar(ty)), depth);
        let (entry, valid, value) = if result {
            (format!("temp0.entry(&({key}))"), "is_some", "cloned")
        } else {
            let view = self.view(of.root);
            (format!("{view}.child({key})"), "valid", "value().cloned")
        };
        match of.asks {
            // ERR-14. An entry without a value fails the read.
            None => self.take(format!("{entry}.{value}()"), "value.unset_read", at),
            Some(EndpointOperation::Valid | EndpointOperation::AllValid) => {
                format!("{entry}.{valid}()")
            }
            Some(EndpointOperation::Modified) if !result => format!("{entry}.modified()"),
            // END-6. Of the node's own result it is that of the evaluation before.
            Some(EndpointOperation::LastModified) => {
                let time = if result {
                    format!("temp0.entry_modified(&({key}))")
                } else {
                    format!("{entry}.last_modified()")
                };
                format!("({time}).and_then(::hgl_value_rules::temporal::DateTime::from_micros)")
            }
            Some(asked) => {
                let what = format!("the `{}` endpoint question of an entry", asked.name());
                self.missing(at, what)
            }
        }
    }

    /// EXPR-9, TYPE-16, END-3, END-11. A set, a dictionary or a change that is
    /// written out, the change that an input published, and an `invalidate`.
    pub(super) fn collection(&mut self, of: &Collection, value: &Value, depth: usize) -> String {
        if let Some(written) = self.entries_written(of, value, depth) {
            return written;
        }
        match of {
            Collection::Set(members) => {
                let members_of = self.repr(&value.ty).filter(|_| hashed(&value.ty));
                let Some(Repr::Members(ty)) = members_of else {
                    return self.unheld(value);
                };
                let members: Vec<_> = members
                    .iter()
                    .map(|member| self.fitted(member, Some(&*ty), depth))
                    .collect();
                let ty = ty.text();
                format!("{PATH}::set::<{ty}>(::std::vec![{}])", members.join(", "))
            }
            Collection::Dict(entries) => {
                let entries_of = self.repr(&value.ty).filter(|_| hashed(&value.ty));
                let Some(Repr::Entries(key_ty, value_ty)) = entries_of else {
                    return self.unheld(value);
                };
                let entries: Vec<_> = entries
                    .iter()
                    .map(|(key, held)| {
                        let key = self.fitted(key, Some(&*key_ty), depth);
                        let held = self.fitted(held, Some(&*value_ty), depth);
                        format!("({key}, {held})")
                    })
                    .collect();
                format!(
                    "{PATH}::dict::<{}, {}>(::std::vec![{}])",
                    key_ty.text(),
                    value_ty.text(),
                    entries.join(", ")
                )
            }
            Collection::Each(each) => self.made_by_loop(each, value, depth),
            Collection::Delta(properties) => {
                let Some(Repr::Delta(keyed)) = self.repr(&value.ty) else {
                    return self.unheld(value);
                };
                // EXPR-2, TYPE-16d. Each is evaluated where it is written, and one
                // that is left out is empty.
                let mut text = String::from("{ ");
                let mut parts = ["::std::vec::Vec::new()"; 2];
                for (property, from) in properties {
                    let (nth, name) = match property {
                        Changes::Given => (0, "temp3"),
                        Changes::Removed => (1, "temp4"),
                    };
                    let Some(repr) = self.repr(&from.ty) else {
                        return self.unheld(from);
                    };
                    let from = self.fitted(from, Some(&repr), depth);
                    let _ = write!(
                        text,
                        "let {name}: {} = {from}; let {name} = {name}.into_vec(); ",
                        repr.text()
                    );
                    parts[nth] = name;
                }
                let [given, removed] = parts;
                text + &keyed.delta(given, removed) + " }"
            }
            Collection::Moves(moves) => match self.repr(&value.ty) {
                Some(Repr::Moved(shape)) => {
                    self.moves(moves, &shape, value, Written::Elsewhere, depth)
                }
                _ => self.unheld(value),
            },
            Collection::Published(given) => {
                let Some(Repr::Published(payload)) = self.repr(&value.ty) else {
                    return self.unheld(value);
                };
                // Its `value` is a `T?`, which Rust has as the change itself.
                let repr = Repr::Optional(payload);
                match given {
                    Some(given) => self.fitted(given, Some(&repr), depth),
                    None => format!("<{} as ::std::default::Default>::default()", repr.text()),
                }
            }
            Collection::Received(input) => self.received(*input, value),
            Collection::Invalidate(None)
                if self.publishes_keyed().is_some() || self.publishes_entries().is_some() =>
            {
                // END-9. What was to leave a window in an entry wakes the node no more.
                if self.exits {
                    "temp0.invalidate_timed(&mut self.temp6)".to_owned()
                } else {
                    "temp0.invalidate()".to_owned()
                }
            }
            // END-4. The engine bars no later write of a whole value: the node does.
            Collection::Invalidate(None) if self.clears => {
                // FN-16. A result that is cleared follows nothing.
                let left = if self.keeps_path() {
                    format!("self.{FOLLOWS} = 0; ")
                } else {
                    String::new()
                };
                format!("{{ {CLEARED}.set(true); {left}temp0.invalidate() }}")
            }
            Collection::Invalidate(None) => {
                self.missing(value.at, "an `invalidate` of this result here")
            }
            Collection::Invalidate(Some(key)) => {
                let keyed = match self.publishes_keyed() {
                    Some(Keyed::Dict(ty, _)) => Some(ty),
                    _ => self.publishes_entries().map(|entries| entries.key),
                };
                let Some(ty) = keyed else {
                    return self.missing(value.at, "an `invalidate` of this part of the result");
                };
                let key = self.fitted(key, Some(&Repr::Scalar(ty)), depth);
                if self.exits {
                    format!("temp0.invalidate_timed_entry({key}, &mut self.temp6)")
                } else {
                    format!("temp0.invalidate_entry({key})")
                }
            }
        }
    }

    fn unheld(&mut self, value: &Value) -> String {
        let what = format!("a value of the type `{}`", value.ty);
        self.missing(value.at, what)
    }

    /// TIME-7. An input passed on is published as the change it received, and where it
    /// received none nothing is written. `same` says whether an input has the type of
    /// the result. The two methods give its change and publish
    /// that, the second with the arguments `with` after its own. `None` where
    /// `value` is another one, which is to be written to the whole.
    pub(super) fn passed_on(
        &mut self,
        (to, value): (&To, &Value),
        same: impl Fn(&Self, LocalId) -> bool,
        [received, publish, with]: [&str; 3],
        at: Location,
        depth: usize,
    ) -> Option<String> {
        if !to.path.is_empty() {
            return Some(self.missing(at, "a write of this part of the result"));
        }
        let ValueKind::Read(local) = value.kind else {
            return None;
        };
        if self.bindings[local].role != Role::Input || !same(self, local) {
            return None;
        }
        let (tab, view) = (indent(depth), self.view(local));
        let place = place(self.lowered, self.module, at);
        Some(format!(
            "{tab}if let Some(temp2) = {view}.{received}() {{\n{tab}    \
             temp0.{publish}(temp2, {place}{with})?;\n{tab}}}\n"
        ))
    }

    /// TIME-7. The statements that publish `value` to the part `to` of the result,
    /// which is `keyed`.
    pub(super) fn publish_keyed(
        &mut self,
        keyed: Keyed,
        (to, value): (&To, &Value),
        at: Location,
        depth: usize,
    ) -> String {
        let tab = indent(depth);
        let place = place(self.lowered, self.module, at);
        if let ([Step::Key(key)], Keyed::Dict(key_ty, value_ty)) = (to.path.as_slice(), keyed) {
            // EXPR-2. The key, then the value, and both before the write.
            let key = self.fitted(key, Some(&Repr::Scalar(key_ty)), depth + 1);
            let value = self.fitted(value, Some(&Repr::Scalar(value_ty)), depth + 1);
            return format!(
                "{tab}{{\n{tab}    let temp2: {key_ty} = {key};\n{tab}    \
                 let temp3: {value_ty} = {value};\n{tab}    \
                 temp0.put(temp2, temp3, {place})?;\n{tab}}}\n"
            );
        }
        let same = |writer: &Self, local| writer.keyed(local) == Some(keyed);
        if let Some(passed) = self.passed_on((to, value), same, ["delta", "apply", ""], at, depth) {
            return passed;
        }
        let held = |ty| Box::new(Repr::Scalar(ty));
        let (repr, method) = match (&value.ty, keyed) {
            (Type::Delta(_), _) => (Repr::Delta(keyed), "apply"),
            (_, Keyed::Set(member)) => (Repr::Members(held(member)), "replace"),
            (_, Keyed::Dict(key, value)) => (Repr::Entries(held(key), held(value)), "replace"),
        };
        let from = self.fitted(value, Some(&repr), depth);
        let drop_index = if method == "replace" {
            ".into_vec()"
        } else {
            ""
        };
        format!(
            "{tab}let temp2: {} = {from};\n{tab}temp0.{method}(temp2{drop_index}, {place})?;\n",
            repr.text()
        )
    }
}

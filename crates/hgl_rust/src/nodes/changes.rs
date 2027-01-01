//! Rust for what value code changes in place: the collection that a native takes as a `var`
//! (LIST-1, LIST-2, COLL-4, COLL-8), and a part of a local that is assigned
//! (EXPR-3, EXPR-18). Beside them, what it reads of a change
//! (TYPE-16c) and the keys of a dictionary (SET-1).
//!
//! The place is looked up after all that the statement evaluates (FN-15). Each step borrows
//! from the one before it:
//!
//! ```text
//! book[id].bid = price    let temp10 = id; let temp4 = price;
//!                         let temp3 = &mut book;
//!                         let temp3 = entry_mut(temp3, &temp10)..?;
//!                         let temp3 = &mut temp3.first;
//!                         *temp3 = temp4;
//! ```

use std::fmt::Write as _;

use hgl_analyser::Type;
use hgl_analyser::hir::LocalId;
use hgl_diagnostics::Location;
use hgl_lower::code::{Call, Changes, Collection, Pass, Step, Value, ValueKind};
use hgl_lower::nodes::Role;

use super::repr::Repr;
use super::{Updated, Writer, indent};
use crate::collections::PATH;
use crate::composites::member;
use crate::natives::Mutation;

/// The first temporary that holds an index or a key of a place. Those below it are for the
/// statement itself.
const STEPS: usize = 10;

/// One step to a part, whose index or key is in a temporary of this number.
enum Way {
    Member(usize),
    Position(usize),
    Key(usize),
}

impl Writer<'_> {
    /// Whether `local` is an ordinary value that a statement can change.
    fn changeable(&self, local: LocalId) -> bool {
        matches!(self.bindings[local].role, Role::Plain | Role::Cell)
    }

    /// FN-15, LIST-1, LIST-2, COLL-4, COLL-8. A call of a native that changes the local in
    /// its first argument. What it is given is evaluated before the place is looked up.
    pub(super) fn change_place(
        &mut self,
        call: &Call,
        mutation: Mutation,
        name: &str,
        depth: usize,
    ) -> String {
        let [place, given] = call.order.as_slice() else {
            return self.missing(call.site, format_args!("this call of `{name}`"));
        };
        let (place, given) = (&call.arguments[*place], &call.arguments[*given]);
        // FN-15. Lowering keeps a mutable argument as a typed place.
        let local = place.value.expression().and_then(|expr| expr.named_local());
        let held = self.repr(&place.value.ty);
        let local = local
            .filter(|&local| self.changeable(local) && self.repr(&self.bindings[local].ty) == held);
        let (Some(local), Pass::Place { .. }, Some(held)) = (local, place.pass, held) else {
            return self.missing(call.site, format_args!("this place in a call of `{name}`"));
        };
        let whole = held.clone();
        let (ty, change) = match (mutation, held) {
            (Mutation::Append, Repr::Elements(ty)) => (*ty, "push(temp3)"),
            (Mutation::Extend, Repr::Elements(_)) => (whole, "extend(temp3)"),
            (Mutation::Remove, Repr::Elements(ty)) => (*ty, "retain(|temp5| *temp5 != temp3)"),
            (Mutation::Remove, Repr::Entries(ty, _)) => (*ty, "retain(|temp5| temp5.0 != temp3)"),
            (Mutation::Insert, Repr::Elements(ty)) => (*ty, ""),
            _ => return self.missing(call.site, format_args!("this call of `{name}`")),
        };
        // TYPE-10. In a local a fixed list has the form of any other.
        let listed = given.pass == Pass::Entries && self.entries_of_local(&given.value);
        if !listed
            && !matches!(
                given.pass,
                Pass::Value | Pass::Constant | Pass::Refer | Pass::Copy
            )
        {
            return self.missing(call.site, format_args!("this argument of `{name}`"));
        }
        let given = self.argument(given, &ty, depth);
        let (ty, place) = (ty.text(), self.name(local));
        let change = if mutation == Mutation::Insert {
            format!("{PATH}::insert_set_member(&mut {place}, temp3)")
        } else {
            format!("{place}.{change}")
        };
        format!("{{ let temp3: {ty} = {given}; {change} }}")
    }

    /// SET-1. The keys of a dictionary as a set. Those of an endpoint are read in place.
    pub(super) fn key_set(&mut self, call: &Call, value: &Value, depth: usize) -> String {
        let ([argument], Some(Repr::Elements(ty))) =
            (call.arguments.as_slice(), self.repr(&value.ty))
        else {
            return self.missing(call.site, "this call of `keys`");
        };
        let of = &argument.value;
        let each = if let Some(held) = self.keyed_view(of) {
            format!("{held}.valid_keys()")
        } else if matches!(self.repr(&of.ty), Some(Repr::Entries(..)))
            || self.entries(&of.ty).is_some()
        {
            let list = self.list(of, false, depth);
            format!("({list}).iter().map(|temp5| temp5.0.clone())")
        } else {
            let what = format!("the argument type `{}` of `keys`", of.ty);
            return self.missing(call.site, what);
        };
        format!("{each}.collect::<::std::vec::Vec<{}>>()", ty.text())
    }

    /// TYPE-16c. A property of `of`, the change of a set or a dictionary.
    pub(super) fn property(
        &mut self,
        of: &Value,
        property: Changes,
        at: Location,
        depth: usize,
    ) -> String {
        let name = named(of, property);
        if let Some(local) = self.change_in_local(of) {
            return format!("{local}.{name}.clone()");
        }
        // An entry with parts has a change of its own form, and only the keys that left
        // are those of any dictionary.
        let keys = property == Changes::Removed
            && matches!(of.collection.as_deref(), Some(Collection::Received(input))
                if self.entries_of(*input).is_some());
        if !keys && !matches!(self.repr(&of.ty), Some(Repr::Delta(_))) {
            let what = format!("the property `{name}` of a change of the type `{}`", of.ty);
            return self.missing(at, what);
        }
        format!("({}).{name}", self.value(of, depth))
    }

    /// The Rust place of `value`, where that is a property of a change in a local. Whoever
    /// only looks at it copies nothing.
    pub(super) fn property_place(&self, value: &Value) -> Option<String> {
        let of = value.member.as_deref()?;
        let Step::Property(property) = of.step else {
            return None;
        };
        let local = self.change_in_local(&of.of)?;
        Some(format!("{local}.{}", named(&of.of, property)))
    }

    fn change_in_local(&self, of: &Value) -> Option<&str> {
        let ValueKind::Read(local) = of.kind else {
            return None;
        };
        let held = &self.bindings[local];
        (held.role == Role::Plain && matches!(self.repr(&held.ty), Some(Repr::Delta(_))))
            .then_some(self.locals[local].as_str())
    }

    /// EXPR-3, EXPR-18, GEN-20a. An assignment to a part of a local, which one step or
    /// several lead to: a field, a position or a key. Each index and key is evaluated once, then the value,
    /// and then the place is looked up. The entry of a key that is not there is added where
    /// it is assigned whole, and fails the step where only a part of it is (ERR-6).
    /// The last of `to` is where a compound assignment reads the place in its value.
    pub(super) fn set_part(
        &mut self,
        (local, path, updates): (LocalId, &[Step], Option<Location>),
        value: &Value,
        at: Location,
        depth: usize,
    ) -> String {
        let whole = &self.bindings[local].ty;
        let what = format!("an assignment to this part of a local of the type `{whole}`");
        let Some(mut held) = self.repr(whole).filter(|_| self.changeable(local)) else {
            return self.missing(at, what);
        };
        let (outer, tab) = (indent(depth), indent(depth + 1));
        let mut text = format!("{outer}{{\n");
        let mut ways = Vec::with_capacity(path.len());
        for (number, step) in (STEPS..).zip(path) {
            let (from, ty, next) = match (step, held) {
                (Step::Member(place), Repr::Parts(mut parts)) if *place < parts.len() => {
                    ways.push(Way::Member(*place));
                    held = parts.swap_remove(*place);
                    continue;
                }
                (Step::Position(index), Repr::Elements(element)) => {
                    ways.push(Way::Position(number));
                    (index, Repr::Scalar("i64"), *element)
                }
                (Step::Key(key), Repr::Entries(key_ty, value_ty)) => {
                    ways.push(Way::Key(number));
                    (key, *key_ty, *value_ty)
                }
                _ => return self.missing(at, what),
            };
            held = next;
            let from = self.fitted(from, Some(&ty), depth + 1);
            let _ = writeln!(text, "{tab}let temp{number}: {} = {from};", ty.text());
        }
        // EXPR-18. The value of a compound assignment reads the part that it updates.
        let updated = updates.map(|read_at| {
            let way = self.way_to(local, &ways, false, read_at).join(" ");
            Updated {
                at: read_at,
                read: format!("{{ {way} temp3.clone() }}"),
            }
        });
        // The value can hold another assignment, which has its own part.
        let around = std::mem::replace(&mut self.updated, updated);
        let value = self.fitted(value, Some(&held), depth + 1);
        if std::mem::replace(&mut self.updated, around).is_some() {
            return self.missing(at, "a compound assignment that does not read its place");
        }
        let _ = writeln!(text, "{tab}let temp4: {} = {value};", held.text());
        let (ways, write) = match ways.as_slice() {
            [before @ .., Way::Key(number)] => {
                (before, format!("{PATH}::put(temp3, temp{number}, temp4);"))
            }
            ways => (ways, "*temp3 = temp4;".to_owned()),
        };
        for line in self.way_to(local, ways, true, at) {
            let _ = writeln!(text, "{tab}{line}");
        }
        let _ = write!(text, "{tab}{write}\n{outer}}}\n");
        text
    }

    /// EXPR-18. The read of the part that a compound assignment updates.
    pub(super) fn updated_part(&mut self) -> String {
        let updated = self.updated.take();
        updated.expect("the caller found the part").read
    }

    /// The statements that borrow the part of `local` that `ways` lead to as `temp3`.
    fn way_to(&self, local: LocalId, ways: &[Way], write: bool, at: Location) -> Vec<String> {
        let (borrow, suffix) = if write { ("&mut ", "_mut") } else { ("&", "") };
        let mut lines = vec![format!("let temp3 = {borrow}{};", self.name(local))];
        lines.extend(ways.iter().map(|way| {
            let found = match way {
                Way::Member(place) => format!("{borrow}temp3{}", member(*place)),
                Way::Position(number) => {
                    let found = format!("{PATH}::element{suffix}(temp3, temp{number})");
                    self.take(found, "value.index_out_of_range", at)
                }
                Way::Key(number) => {
                    let found = format!("{PATH}::entry{suffix}(temp3, &temp{number})");
                    self.take(found, "value.missing_key", at)
                }
            };
            format!("let temp3 = {found};")
        }));
        lines
    }
}

/// The engine's name of the property `property` of `of`, a change of a set or a dictionary.
fn named(of: &Value, property: Changes) -> &'static str {
    let set = matches!(&of.ty, Type::Delta(whole) if matches!(**whole, Type::Set(_)));
    match property {
        Changes::Removed => "removed",
        Changes::Given if set => "added",
        Changes::Given => "updated",
    }
}

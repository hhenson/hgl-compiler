//! Rust for what value code changes in place: the collection that a native takes as a `var`
//! (LIST-1, LIST-2, COLL-4, COLL-8), which is a local or a place inside one, and a part of
//! a local that is assigned (EXPR-3, EXPR-18). A value taken from the place before is a copy
//! of its own and keeps what it held (LIST-3). Beside them, what it reads of a change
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
//! append(rows[0], x)      the same way to temp3, and then temp3.push(temp4)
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

/// The way to a part of a local.
struct Way {
    /// The statements that evaluate each index and key, in order.
    steps: Vec<String>,
    /// The steps, by what those bind.
    by: Vec<By>,
    /// The form of the part.
    held: Repr,
}

/// One step to a part, whose index or key is in a temporary of this number.
enum By {
    Member(usize),
    Position(usize),
    Key(usize),
}

impl Writer<'_> {
    /// FN-15, LIST-1, LIST-2, COLL-4, COLL-8. A call of a native that changes the place in
    /// its first argument, a local or what is inside one. What both arguments name is
    /// evaluated in the order written (EXPR-2), and then the place is looked up.
    pub(super) fn change_place(
        &mut self,
        call: &Call,
        mutation: Mutation,
        name: &str,
        depth: usize,
    ) -> String {
        let [first, second] = *call.order.as_slice() else {
            return self.missing(call.site, format_args!("this call of `{name}`"));
        };
        let (place, given) = (&call.arguments[first], &call.arguments[second]);
        // FN-15. Lowering keeps a mutable argument as a typed place, with the way to it
        // where it is inside a local.
        let (local, path): (_, &[Step]) = match place.value.part() {
            Some(inside) => (Some(inside.root), &inside.path),
            None => {
                let whole = place.value.expression().and_then(|expr| expr.named_local());
                (whole, &[])
            }
        };
        let way = local
            .filter(|_| matches!(place.pass, Pass::Place { .. }))
            .and_then(|local| Some((local, self.way(local, path, depth)?)))
            // A nullable that a test proved present is read as another type.
            .filter(|(_, way)| self.repr(&place.value.ty).as_ref() == Some(&way.held));
        let Some((local, Way { steps, by, held })) = way else {
            return self.missing(call.site, format_args!("this place in a call of `{name}`"));
        };
        let whole = held.clone();
        let (ty, change) = match (mutation, held) {
            (Mutation::Append, Repr::Elements(ty)) => (*ty, "temp3.push(temp4)".to_owned()),
            (Mutation::Extend, Repr::Elements(_)) => (whole, "temp3.extend(temp4)".to_owned()),
            (Mutation::Remove, Repr::Members(ty)) => {
                (*ty, "temp3.remove_member(&temp4)".to_owned())
            }
            (Mutation::Remove, Repr::Entries(ty, _)) => {
                (*ty, "temp3.remove_entry(&temp4)".to_owned())
            }
            (Mutation::Insert, Repr::Members(ty)) => {
                (*ty, format!("{PATH}::insert_set_member(temp3, temp4)"))
            }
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
        let given = format!("let temp4: {} = {given};", ty.text());
        let mut lines = steps;
        lines.insert(if first < second { lines.len() } else { 0 }, given);
        lines.extend(self.way_to(local, &by, true, place.value.at));
        format!("{{ {} {change} }}", lines.join(" "))
    }

    /// SET-1. The keys of a dictionary as a set. Those of an endpoint are read in place.
    pub(super) fn key_set(&mut self, call: &Call, value: &Value, depth: usize) -> String {
        let ([argument], Some(repr @ Repr::Members(_))) =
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
        format!("{each}.collect::<{}>()", repr.text())
    }

    /// TYPE-16c. A property of `of`, a change.
    pub(super) fn property(
        &mut self,
        of: &Value,
        property: Changes,
        at: Location,
        depth: usize,
    ) -> String {
        let name = named(of, property);
        // TYPE-16e. The size is an `i64?`, and each other property a collection.
        let made = |from: String| match property {
            Changes::Size => from,
            _ if name == "updated" => format!("{PATH}::dict({from})"),
            _ => format!("{PATH}::set({from})"),
        };
        if let Some(local) = self.change_in_local(of) {
            return made(format!("{local}.{name}.clone()"));
        }
        let repr = self.repr(&of.ty);
        if let Some(Repr::Moved(shape)) = &repr {
            return self.moved_property(of, (shape, property), at, depth);
        }
        // TYPE-16g. The change of a nullable is the `T?` that it publishes, its `value`.
        if matches!(repr, Some(Repr::Published(_))) {
            return format!("{}.clone()", self.held_value(of, depth));
        }
        // The change of an entry can have no form of its own. The keys that left are
        // those of any dictionary.
        let keys = property == Changes::Removed
            && matches!(of.collection(), Some(Collection::Received(input))
                if self.entries_of(*input).is_some());
        if !keys && !matches!(repr, Some(Repr::Delta(_) | Repr::Moves(_))) {
            let what = format!("the property `{name}` of a change of the type `{}`", of.ty);
            return self.missing(at, what);
        }
        made(format!("({}).{name}", self.value(of, depth)))
    }

    /// The Rust place of `value`, where that is a property of a change in a local. Whoever
    /// only looks at it copies nothing.
    pub(super) fn property_place(&self, value: &Value) -> Option<String> {
        let of = value.member()?;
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
        let change = matches!(self.repr(&held.ty), Some(Repr::Delta(_) | Repr::Moves(_)));
        (held.role == Role::Plain && change).then_some(self.locals[local].as_str())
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
        let Some(Way { steps, by, held }) = self.way(local, path, depth + 1) else {
            let whole = &self.bindings[local].ty;
            let what = format!("an assignment to this part of a local of the type `{whole}`");
            return self.missing(at, what);
        };
        let (outer, tab) = (indent(depth), indent(depth + 1));
        let mut text = format!("{outer}{{\n");
        for step in steps {
            let _ = writeln!(text, "{tab}{step}");
        }
        // EXPR-18. The value of a compound assignment reads the part that it updates.
        let updated = updates.map(|read_at| {
            let way = self.way_to(local, &by, false, read_at).join(" ");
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
        let (by, write) = match by.as_slice() {
            [before @ .., By::Key(number)] => {
                (before, format!("{PATH}::put(temp3, temp{number}, temp4);"))
            }
            by => (by, "*temp3 = temp4;".to_owned()),
        };
        for line in self.way_to(local, by, true, at) {
            let _ = writeln!(text, "{tab}{line}");
        }
        let _ = write!(text, "{tab}{write}\n{outer}}}\n");
        text
    }

    /// EXPR-18. Whether `value` is the read of the part that a compound assignment
    /// updates. A conversion of that read can have its place, and is not it.
    pub(super) fn updates(&self, value: &Value) -> bool {
        let here = |part: &Updated| part.at == value.at;
        self.updated.as_ref().is_some_and(here)
            && (value.part().is_some()
                || value.member().is_some()
                || matches!(value.kind, ValueKind::Typed(_) | ValueKind::Element(_)))
    }

    /// EXPR-18. The read of the part that a compound assignment updates.
    pub(super) fn updated_part(&mut self) -> String {
        let updated = self.updated.take();
        updated.expect("the caller found the part").read
    }

    /// The way that `path` names in `local`. `None` where that is no value that a statement
    /// can change, or has no such part.
    fn way(&mut self, local: LocalId, path: &[Step], depth: usize) -> Option<Way> {
        let whole = self.repr(&self.bindings[local].ty);
        let mut held = whole.filter(|_| self.plain(local))?;
        let mut steps = Vec::new();
        let mut by = Vec::with_capacity(path.len());
        for (number, step) in (STEPS..).zip(path) {
            let (from, ty, next) = match (step, held) {
                (Step::Member(place), Repr::Parts(mut parts)) if *place < parts.len() => {
                    by.push(By::Member(*place));
                    held = parts.swap_remove(*place);
                    continue;
                }
                (Step::Position(index), Repr::Elements(element)) => {
                    by.push(By::Position(number));
                    (index, Repr::Scalar("i64"), *element)
                }
                (Step::Key(key), Repr::Entries(key_ty, value_ty)) => {
                    by.push(By::Key(number));
                    (key, *key_ty, *value_ty)
                }
                _ => return None,
            };
            held = next;
            let from = self.fitted(from, Some(&ty), depth);
            steps.push(format!("let temp{number}: {} = {from};", ty.text()));
        }
        Some(Way { steps, by, held })
    }

    /// The statements that borrow the part of `local` that `by` leads to as `temp3`.
    fn way_to(&self, local: LocalId, by: &[By], write: bool, at: Location) -> Vec<String> {
        let (borrow, suffix) = if write { ("&mut ", "_mut") } else { ("&", "") };
        let mut lines = vec![format!("let temp3 = {borrow}{};", self.name(local))];
        lines.extend(by.iter().map(|step| {
            let found = match step {
                By::Member(place) => format!("{borrow}temp3{}", member(*place)),
                By::Position(number) => {
                    let found = format!("{PATH}::element{suffix}(temp3, temp{number})");
                    self.take(found, "value.index_out_of_range", at)
                }
                By::Key(number) => {
                    let found = format!("{PATH}::entry{suffix}(temp3, &temp{number})");
                    self.take(found, "value.missing_key", at)
                }
            };
            format!("let temp3 = {found};")
        }));
        lines
    }
}

/// The engine's name of the property `property` of `of`, a change of a set, a dictionary or
/// a list.
fn named(of: &Value, property: Changes) -> &'static str {
    let set = matches!(&of.ty, Type::Delta(whole) if matches!(**whole, Type::Set(_)));
    match property {
        Changes::Removed => "removed",
        Changes::Given if set => "added",
        Changes::Given => "updated",
        Changes::Size => "size_modified",
    }
}

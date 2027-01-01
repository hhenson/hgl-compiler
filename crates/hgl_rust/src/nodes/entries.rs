//! Rust for a dictionary in a node whose entries are structs, tuples or fixed lists
//! (TYPE-9): a write of one, of an entry and of a part of an entry (TIME-7), a change
//! (TYPE-16), an input passed on and a loop (CTRL-12). A read or a question of an entry
//! and of a part of one is with those of any composite (`parts`).
//!
//! Each write of an entry gives the engine a change, which names what becomes of each
//! part:
//!
//! ```text
//! out[id] = Quote(..)           <P as EntryParts>::given(Both { .. })
//! out[id] = quote               <P as EntryParts>::forwarded(&quote), where that is an input
//! out[id].bid = price           Change::default(), and then `.first` of it given
//! out[id].prices = window       the same, with `Moved::from(window.arrival())`
//! ```

use std::fmt::Write as _;

use hgl_analyser::Type;
use hgl_analyser::hir::{LocalId, Value as Literal};
use hgl_diagnostics::Location;
use hgl_lower::code::{Changes, Collection, Constant, Make, Place as To, Step, Value, ValueKind};
use hgl_lower::nodes::Role;

use super::moves::Written;
use super::repr::Repr;
use super::{Writer, indent};
use crate::collections::{Entries, PATH as COLLECTIONS};
use crate::composites::{PATH, Shape, member, together};
use crate::program::place;

/// END-9. What a write of entries with windows of a duration is given besides: the exits.
const TIMED: &str = ", &mut self.temp6";

impl Writer<'_> {
    /// The dictionary that `ty` is, where its entries have parts.
    pub(super) fn entries(&self, ty: &Type) -> Option<Entries> {
        Entries::of(self.lowered.program, ty)
    }

    /// The one that the input or the result `local` is.
    pub(super) fn entries_of(&self, local: LocalId) -> Option<Entries> {
        let local = &self.bindings[local];
        let endpoint = matches!(local.role, Role::Input | Role::Out);
        endpoint.then(|| self.entries(&local.ty)).flatten()
    }

    /// The one that the node gives.
    pub(super) fn publishes_entries(&self) -> Option<Entries> {
        let output = self.node.and_then(|node| node.output.as_ref());
        output.and_then(|output| self.entries(&output.ty))
    }

    /// TIME-1, CTRL-12. The entries of the input or the result `local`, each whole, as a
    /// list of their own. The read fails where an entry has a part with no value.
    pub(super) fn whole_entries(&mut self, local: LocalId, at: Location) -> Option<String> {
        let entries = self.entries_of(local)?;
        if entries.shape.holds_window() && self.converts(&self.bindings[local].ty) {
            let what = "a read of entries with a window and a fixed list in them";
            return Some(self.missing(at, what));
        }
        let wholes = format!("{}.wholes()", self.view(local));
        let wholes = self.take(wholes, "value.unset_read", at);
        Some(self.to_ordinary(&self.bindings[local].ty, wholes))
    }

    /// TIME-7. The statements that publish `value` to the part `to` of the result,
    /// which is `entries`.
    pub(super) fn publish_entries(
        &mut self,
        entries: &Entries,
        (to, value): (&To, &Value),
        at: Location,
        depth: usize,
    ) -> String {
        let tab = indent(depth);
        let site = place(self.lowered, self.module, at);
        if let [Step::Key(key), parts @ ..] = to.path.as_slice() {
            return self.publish_part(entries, (&**key, parts), value, at, depth);
        }
        let same = |writer: &Self, local| writer.entries_of(local).as_ref() == Some(entries);
        // END-9. What is written can be the next to leave a window.
        let (change, exits) = if entries.shape.timed() {
            ("change_timed", TIMED)
        } else {
            ("change", "")
        };
        let methods = ["changes", change, exits];
        if let Some(passed) = self.passed_on((to, value), same, methods, at, depth) {
            return passed;
        }
        let of = match &value.ty {
            Type::Delta(of) => &**of,
            ty => ty,
        };
        if self.entries(of).as_ref() != Some(entries) {
            return self.unheld_entry(value);
        }
        let (ty, method) = if matches!(value.ty, Type::Delta(_)) {
            (entries.delta(), change)
        } else if entries.shape.holds_window() {
            return self.unarrived(value);
        } else {
            (entries.wholes(), "replace_wholes")
        };
        let from = self.value(value, depth);
        let from = self.to_engine(&value.ty, from);
        format!("{tab}let temp2: {ty} = {from};\n{tab}temp0.{method}(temp2, {site}{exits})?;\n")
    }

    /// TIME-7, EXPR-2. The entry of `key`, or what `parts` lead to in it: the key, each
    /// index and the value are evaluated in this order, and all before the write.
    fn publish_part(
        &mut self,
        entries: &Entries,
        (key, parts): (&Value, &[Step]),
        value: &Value,
        at: Location,
        depth: usize,
    ) -> String {
        let tab = indent(depth + 1);
        let site = place(self.lowered, self.module, at);
        let key = self.fitted(key, Some(&Repr::Scalar(entries.key)), depth + 1);
        let mut text = format!("{tab}let temp2: {} = {key};\n", entries.key);
        let Some(change) =
            self.part_change(&entries.shape, parts, Some(value), at, depth, &mut text)
        else {
            return String::new();
        };
        let outer = indent(depth);
        let call = if entries.shape.timed() {
            format!("change_timed_entry(temp2, {change}, {site}{TIMED})")
        } else {
            format!("change_entry(temp2, {change}, {site})")
        };
        format!("{outer}{{\n{text}{tab}temp0.{call}?;\n{outer}}}\n")
    }

    /// TIME-7, END-11. The same change describes a part of a fixed
    /// output and a part of an entry. Evaluate indices before the value.
    pub(super) fn part_change(
        &mut self,
        whole: &Shape,
        parts: &[Step],
        value: Option<&Value>,
        at: Location,
        depth: usize,
        text: &mut String,
    ) -> Option<&'static str> {
        let tab = indent(depth + 1);
        let mut shape = whole.clone();
        let mut path = String::new();
        let mut next = 5;
        for step in parts {
            shape = match (shape, step) {
                (Shape::Members(mut members), Step::Member(nth)) if *nth < members.len() => {
                    path.push_str(&member(*nth));
                    members.swap_remove(*nth)
                }
                (Shape::List(element, length), Step::Position(index)) => {
                    let index = self.value(index, depth + 1);
                    let found = format!("{PATH}::place_of({length}, {index})");
                    let found = self.take(found, "value.index_out_of_range", at);
                    let _ = writeln!(text, "{tab}let temp{next}: usize = {found};");
                    let _ = write!(path, ".0[temp{next}]");
                    next += 1;
                    *element
                }
                _ => {
                    self.decline(at, "a write of this part of the result");
                    return None;
                }
            };
        }
        let change = match value {
            Some(value) => self.entry_change(&shape, value, true, depth + 1),
            None => format!("{}::removed()", shape.entry_parts()),
        };
        let _ = writeln!(
            text,
            "{tab}let temp3: {}::Change = {change};",
            shape.entry_parts()
        );
        let change = if parts.is_empty() {
            "temp3"
        } else {
            let whole = whole.entry_parts();
            let _ = writeln!(
                text,
                "{tab}let mut temp4 = <{whole}::Change as ::std::default::Default>::default();\n\
                 {tab}temp4{path} = temp3;"
            );
            "temp4"
        };
        Some(change)
    }

    /// What `value`, written to a place of the shape `shape` in an entry, does to its
    /// parts: a value gives each of them, a change those that it names, and an input
    /// passed on what it received (TIME-7).
    ///
    /// `written` says that it is the whole of what is written there. In a change that lies in
    /// another one, which can be read and never written, a position is not looked up.
    pub(super) fn entry_change(
        &mut self,
        shape: &Shape,
        value: &Value,
        written: bool,
        depth: usize,
    ) -> String {
        let parts = shape.entry_parts();
        if shape.is_leaf() {
            let from = self.fitted(value, Some(&Repr::part(shape)), depth);
            return format!("{parts}::given({from})");
        }
        if let Shape::Rolling(window, arrives) = shape {
            return self.arrival(&window.element, arrives, value, depth);
        }
        // TIME-7. A whole input is known by its name: the type of its value can be another.
        if let ValueKind::Read(local) = value.kind
            && self.composite(local).as_ref() == Some(shape)
        {
            return format!("{parts}::forwarded(&{})", self.view(local));
        }
        if let Type::Delta(of) = &value.ty {
            if self.shape(of).as_ref() != Some(shape) {
                return self.unheld_entry(value);
            }
            return match (value.make(), value.collection()) {
                (Some(make), _) => self.make_change(make, shape, depth),
                (None, Some(Collection::Moves(moves))) => {
                    let written = if written {
                        Written::Now
                    } else {
                        Written::Elsewhere
                    };
                    self.moves(moves, shape, value, written, depth)
                }
                // END-3. What an input published, whatever its parts are.
                (None, Some(Collection::Received(_))) => self.value(value, depth),
                // The change of an entry that a local holds.
                _ if self.repr(&value.ty) == Some(Repr::Moved(shape.clone())) => {
                    self.value(value, depth)
                }
                _ => {
                    let what = format!("this value of the type `{}`", value.ty);
                    self.missing(value.at, what)
                }
            };
        }
        // TIME-9a. A value of another struct would lose its own fields here.
        if self.shape(&value.ty).as_ref() != Some(shape) {
            return self.unheld_entry(value);
        }
        if let Some(of) = self.passed_part(value) {
            return match self.part_views(of, value.at, depth) {
                Some(views) => format!("{parts}::forwarded(&{views})"),
                None => String::new(),
            };
        }
        if shape.holds_window() {
            return self.unarrived(value);
        }
        let from = self.fitted(value, Some(&Repr::Composite), depth);
        format!("{parts}::given({from})")
    }

    /// TIME-7, TYPE-11. What `value` does to a window of `element`s that is a part: a value of
    /// the shape `arrives` arrives, and a window passed on gives what arrived in it. A
    /// departure or another wake brings nothing.
    fn arrival(&mut self, element: &str, arrives: &Shape, value: &Value, depth: usize) -> String {
        if let Some(view) = self.window_view(value, depth) {
            return format!("{PATH}::Moved::<{element}>::from({view}.arrival().cloned())");
        }
        if matches!(value.ty, Type::Delta(_) | Type::RollingWindow { .. }) {
            return self.unheld_entry(value);
        }
        let from = self.fitted(value, Some(&Repr::part(arrives)), depth);
        format!("{PATH}::Moved::<{element}>::Given({from})")
    }

    /// TIME-7. What holds a window has no whole to publish: a list is no arrival.
    fn unarrived(&mut self, value: &Value) -> String {
        let what = format!("a whole value of the type `{}`, with a window", value.ty);
        self.missing(value.at, what)
    }

    /// TYPE-16c, EXPR-2. The change of a struct or a tuple of the shape `shape`, its properties
    /// evaluated in the order written. One that is null, or left out, changes nothing.
    pub(super) fn make_change(&mut self, make: &Make, shape: &Shape, depth: usize) -> String {
        let Shape::Members(members) = shape else {
            unreachable!("lowering plans the change of a struct or a tuple alone");
        };
        let mut parts = vec!["::std::default::Default::default()".to_owned(); members.len()];
        let mut text = String::from("{ ");
        for (nth, part) in &make.parts {
            let Some(shape) = members.get(*nth) else {
                return self.missing(part.at, "this part of a value");
            };
            let from = self.part_update(part, shape, depth);
            let name = format!("temp{}", nth + 3);
            let ty = shape.entry_parts();
            let _ = write!(text, "let {name}: {ty}::Change = {from}; ");
            parts[*nth] = name;
        }
        // A property can be read of it at once, and then nothing else gives the type of a
        // part that was left out.
        let (ty, made) = (shape.entry_parts(), together(parts.into_iter()));
        format!("{text}let temp2: {ty}::Change = {made}; temp2 }}")
    }

    /// TYPE-16c. What the property `part` of a change of a struct or a tuple does to that
    /// field or position, which has the shape `shape`. Null is no update.
    pub(super) fn part_update(&mut self, part: &Value, shape: &Shape, depth: usize) -> String {
        let null = |value: &Value| {
            matches!(
                value.kind,
                ValueKind::Literal(Constant::PlacedNull | Constant::Written(Literal::Null))
            )
        };
        if let Shape::Rolling(window, _) = shape
            && let Some(view) = self.window_view(part, depth)
        {
            let element = &window.element;
            return format!("{PATH}::Moved::<{element}>::from({view}.arrival().cloned())");
        }
        if let Some(ty) = scalar_part(shape) {
            let given = Repr::Optional(Box::new(Repr::Scalar(ty)));
            let given = self.fitted(part, Some(&given), depth);
            return format!("{PATH}::Moved::<{ty}>::from({given})");
        }
        match shape {
            Shape::Rolling(..) => {
                self.missing(part.at, "this change of a window of nullable values")
            }
            Shape::Nullable(_) => {
                // TYPE-16g. The change of a nullable is the `T?` that it publishes. A `T?` that
                // is given for one is that change where it holds a value, and its null is no
                // update. It is evaluated also where it can only be null (EXPR-2).
                let mut given = part;
                while let ValueKind::Convert(of) = &given.kind {
                    given = of;
                }
                let held = Repr::part(shape);
                let repr = self.repr(&given.ty);
                let published = match &repr {
                    Some(Repr::Scalar(_)) => !given.null_only,
                    Some(Repr::Published(of)) => Repr::Optional(of.clone()) == held,
                    _ => false,
                };
                let optional = match &repr {
                    Some(repr) => matches!(repr, Repr::Optional(_)),
                    None => given.null_only,
                };
                if published {
                    self.entry_change(shape, given, false, depth)
                } else if null(given) {
                    "::std::default::Default::default()".to_owned()
                } else if optional {
                    let ty = held.text();
                    let given = self.fitted(given, Some(&Repr::Optional(Box::new(held))), depth);
                    format!("{PATH}::Moved::<{ty}>::from({given})")
                } else {
                    self.missing(part.at, "this change of a nullable field")
                }
            }
            _ => self.entry_change(shape, part, false, depth),
        }
    }

    /// EXPR-9, TYPE-16. A dictionary of such entries that is written out and a change of
    /// one. `None` for any other collection.
    pub(super) fn entries_written(
        &mut self,
        of: &Collection,
        value: &Value,
        depth: usize,
    ) -> Option<String> {
        match (of, &value.ty) {
            (Collection::Dict(written), ty)
                if self.node.is_some()
                    && !self.converts(ty)
                    && let Some(entries) = self.entries(ty) =>
            {
                let key_ty = entries.key;
                let written = written.iter().map(|(key, held)| {
                    let key = self.fitted(key, Some(&Repr::Scalar(key_ty)), depth);
                    // An entry of a dictionary written out is a value, never an input
                    // passed on.
                    let held = self.fitted(held, Some(&Repr::Composite), depth);
                    format!("({key}, {held})")
                });
                let written: Vec<_> = written.collect();
                Some(format!(
                    "{COLLECTIONS}::dict::<{key_ty}, {}>(::std::vec![{}])",
                    entries.shape.value(),
                    written.join(", ")
                ))
            }
            (Collection::Delta(properties), Type::Delta(of))
                if let Some(entries) = self.entries(of) =>
            {
                Some(self.entries_change(&entries, properties, depth))
            }
            _ => None,
        }
    }

    /// EXPR-2, TYPE-16d. Each property is evaluated where it is written, and one that is
    /// left out is empty.
    fn entries_change(
        &mut self,
        entries: &Entries,
        properties: &[(Changes, Value)],
        depth: usize,
    ) -> String {
        let key_ty = entries.key;
        let change_ty = format!("{}::Change", entries.shape.entry_parts());
        let mut text = String::from("{ ");
        let mut parts = ["::std::vec::Vec::new()"; 2];
        for (property, from) in properties {
            let (nth, name, ty, from) = match property {
                Changes::Given => {
                    let Some(Collection::Dict(updated)) = from.collection() else {
                        return self.unheld_entry(from);
                    };
                    let updated = updated.iter().map(|(key, change)| {
                        let key = self.fitted(key, Some(&Repr::Scalar(key_ty)), depth);
                        let change = self.entry_change(&entries.shape, change, false, depth);
                        format!("({key}, {change})")
                    });
                    let updated: Vec<_> = updated.collect();
                    let from = format!(
                        "{COLLECTIONS}::dict::<{key_ty}, {change_ty}>(::std::vec![{}])",
                        updated.join(", ")
                    );
                    (0, "temp3", format!("({key_ty}, {change_ty})"), from)
                }
                Changes::Removed => {
                    let from = self.fitted(
                        from,
                        Some(&Repr::Members(Box::new(Repr::Scalar(key_ty)))),
                        depth,
                    );
                    (1, "temp4", key_ty.to_owned(), from)
                }
                Changes::Size => unreachable!("a list alone has a size"),
            };
            let _ = write!(
                text,
                "let {name}: ::std::vec::Vec<{ty}> = ({from}).into_vec(); "
            );
            parts[nth] = name;
        }
        let [updated, removed] = parts;
        // As for the change of an entry: the type of an empty property comes from here.
        format!(
            "{text}let temp5: {} = {COLLECTIONS}::DictDelta {{ updated: {updated}, \
             removed: {removed} }}; temp5 }}",
            entries.delta()
        )
    }

    fn unheld_entry(&mut self, value: &Value) -> String {
        let what = format!("a value of the type `{}` in this place", value.ty);
        self.missing(value.at, what)
    }
}

/// TYPE-16c. The Rust type of the property that the change of a struct or a tuple has for a
/// part of the shape `shape`, where that is a scalar: one of a window is what arrived.
fn scalar_part(shape: &Shape) -> Option<&'static str> {
    match shape {
        Shape::Leaf(ty) => Some(ty),
        Shape::Rolling(_, arrives) => scalar_part(arrives),
        _ => None,
    }
}

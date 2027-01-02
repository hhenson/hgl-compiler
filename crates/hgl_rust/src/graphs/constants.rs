//! An ordinary value that is worked out as the graph is built, as a connection (FN-3). Part
//! of the hgl-rust transpiler, beside `structs`, which has the values that are written out.
//!
//! ```text
//! a scalar, an enum, a `?` of one    wiring.replay(vec![(0, value)])
//! a set, a dictionary, a list<T>     the edit that gives the whole value
//! an `atomic`                        one wire of the whole value
//! a struct, a tuple, a list<T, N>    a wire for each part, from the one value
//! ```
//!
//! Each publishes once, when the graph starts. The parts do so in one cycle (TIME-7).

use hgl_analyser::Type;
use hgl_diagnostics::Location;
use hgl_lower::wire::Operand;

use super::Writer;
use super::structs::{WIRE, struct_of};
use crate::collections::{Entries, Keyed, PATH as COLLECTIONS, listed};
use crate::composites::{
    PATH, Shape, atomic_type, failure_type, leaf_type, member, nullable_scalar, together,
};
use crate::nodes::ordinary_type;

impl Writer<'_> {
    /// The connection of `ty` that publishes the ordinary `value`. Where a null is `silent`,
    /// it has no value at all (UNIT-8). `None` for a type that has no such form, and for what
    /// is no ordinary value.
    pub(super) fn published(
        &mut self,
        value: &Operand,
        ty: &Type,
        silent: bool,
        at: Location,
    ) -> Option<String> {
        let own = own_type(value)?;
        let held = match ty {
            Type::Atomic(whole) => &**whole,
            // TIME-9a.1. A parent's connection carries the struct that the value is of.
            _ if struct_of(ty).is_some() && struct_of(own).is_some() => own,
            _ => ty,
        };
        let plain = ordinary_type(self.lowered.program, held)?;
        let made = self.publication(ty, (held, &plain), silent, at)?;
        let given = self.ordinary(value, held)?;
        Some(format!("{{ let value = {given}; {made} }}"))
    }

    /// The Rust that makes the connection of `ty` of `value`, an ordinary value of the type
    /// `held`, which is `plain` in Rust.
    fn publication(
        &mut self,
        ty: &Type,
        (held, plain): (&Type, &str),
        silent: bool,
        at: Location,
    ) -> Option<String> {
        let program = self.lowered.program;
        // TYPE-10. The engine has a list of a fixed length in a form of its own.
        let engine = |engine: &str| {
            if engine == plain {
                "value".to_owned()
            } else {
                format!("{PATH}::engine::<{engine}, {plain}>(value)")
            }
        };
        if let Type::Atomic(whole) = ty {
            let (to, _) = atomic_type(program, whole)?;
            return Some(format!("wiring.replay::<{to}>(vec![(0, {})])", engine(&to)));
        }
        if silent && let Some(leaf) = nullable_scalar(program, ty) {
            return Some(format!(
                "wiring.replay::<{leaf}>(value.into_iter().map(|value| (0, Some(value))).collect())"
            ));
        }
        if let Some(leaf) = leaf_type(program, ty).or_else(|| failure_type(program, ty)) {
            return Some(format!("wiring.replay::<{leaf}>(vec![(0, value)])"));
        }
        // TYPE-10. A list that grows has an edit of its own, and no index beside its elements.
        if let Some(element) = listed(program, ty) {
            return Some(format!(
                "wiring.replay_list::<{element}>(vec![(0, {COLLECTIONS}::ListEdit::Whole(value))])"
            ));
        }
        // COLL-1, COLL-2. Value code holds an index beside the entries, and an edit does not.
        if let Some(keyed) = Keyed::of(program, ty) {
            return Some(format!(
                "wiring.replay_edits::<{}>(vec![(0, {}(value.into_vec()))])",
                keyed.endpoint(),
                keyed.made("Edit::Whole")
            ));
        }
        // TYPE-12. What holds a window is no ordinary value, and has no whole to publish.
        let whole = |entries: &Entries| !entries.shape.holds_window();
        if let Some(entries) = Entries::of(program, ty).filter(whole) {
            let Type::Dict { value: entry, .. } = held else {
                return None;
            };
            let [to, from] = entries.sequences(&ordinary_type(program, entry)?);
            let given = if to == from {
                "value.into_vec()".to_owned()
            } else {
                format!("{PATH}::engine::<{to}, {from}>(value.into_vec())")
            };
            return Some(format!(
                "wiring.replay_entries::<{}, {}>(vec![(0, {COLLECTIONS}::EntriesEdit::Whole({given}))])",
                entries.key,
                entries.shape.places()
            ));
        }
        let Some(of) = struct_of(held) else {
            let wires = constant_wires(&Shape::whole(program, ty)?);
            return Some(format!("{{ let held = &value; {wires} }}"));
        };
        let wires = constant_wires(&Shape::whole(program, of)?);
        let whole = self.joined("parts", of, at);
        let made = format!("{{ let held = &value; let parts = {wires}; {whole} }}");
        // TIME-9a.1. The connection of a null offers no struct.
        Some(if matches!(held, Type::Nullable(_)) {
            format!("match value {{ Some(value) => {made}, None => {WIRE}::default() }}")
        } else {
            made
        })
    }
}

/// The type of an ordinary value. `None` for a connection.
pub(super) fn own_type(value: &Operand) -> Option<&Type> {
    match value {
        Operand::Value { value, .. } => Some(&value.value.ty),
        Operand::Default { value, .. } => Some(&value.value.ty),
        _ => None,
    }
}

/// TYPE-5. The wires of the parts of `held`, a reference to an ordinary value of this shape:
/// each publishes its own part. The shape is a [whole](Shape::whole) one.
fn constant_wires(shape: &Shape) -> String {
    match shape {
        Shape::Leaf(_) | Shape::Nullable(_) => {
            format!(
                "wiring.replay::<{}>(vec![(0, held.clone())])",
                shape.value()
            )
        }
        Shape::Members(members) => {
            let members = members.iter().enumerate().map(|(place, part)| {
                let wires = constant_wires(part);
                format!("{{ let held = &held{}; {wires} }}", member(place))
            });
            together(members.collect::<Vec<_>>().into_iter())
        }
        Shape::List(element, length) => format!(
            "::std::array::from_fn::<_, {length}, _>(|place| {{ let held = &held[place]; {} }})",
            constant_wires(element)
        ),
        Shape::Rolling(..) => unreachable!("`Shape::whole` holds no window"),
    }
}

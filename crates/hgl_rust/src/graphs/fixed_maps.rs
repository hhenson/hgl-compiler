//! Writes a `map` over lists of one fixed size (MAP-7). Part of the hgl-rust transpiler.
//!
//! ```text
//! FixedMap --[Writer]--> { let member0: &[Wire<i64>; 2] = xs;
//!                          let member1 = factor;
//!                          wiring.each_position::<_, 2>(|wiring, position| {
//!                              if wiring.failure().is_some() { return wiring.replay::<i64>(vec![]); }
//!                              let member0 = member0[position];
//!                              crate::scaled(wiring, member0, member1)
//!                          }) }
//! ```
//!
//! It is wiring: the closure runs once for each position as the graph around it is built,
//! in that graph, and the engine has no host for it. Core writes this map in HGL, with a
//! pack of arguments that has no form here. Lowering says what that body comes to
//! ([`FixedMap`]).
//!
//! As in any `map` an input has its name again in the closure, for what the position has of
//! it: its own element, what all share, or the position.

use std::fmt::Write as _;

use hgl_diagnostics::Location;
use hgl_lower::wire::{Call, FixedMap, FixedSource, Operand, Unwritten};

use super::map_forms::UNKNOWN_JOIN;
use super::structs::struct_of;
use super::{STR, Writer, indent, scalar_type};
use crate::composites::Shape;
use crate::names;

impl Writer<'_> {
    /// MAP-7: the connections that `map`, which `call` is of, gives for its positions.
    /// `None` where a result is no connection of a list here: core's body then says what is
    /// not written.
    pub(super) fn fixed_map(
        &mut self,
        map: &FixedMap,
        call: &Call,
        at: Location,
    ) -> Option<String> {
        // TYPE-5: a position that gives a struct is not written here.
        if map.count == 0 || map.gives.as_ref().is_some_and(|ty| struct_of(ty).is_some()) {
            return None;
        }
        if map.join.is_none() {
            self.decline(at, UNKNOWN_JOIN);
            return Some(String::new());
        }
        let first = self.member_count;
        self.member_count += map.inputs.len();
        let (tab, inner) = (indent(1), indent(2));
        let mut before = String::from("{\n");
        let mut text = String::new();
        let mut inputs = vec![String::new(); map.inputs.len()];
        // EXPR-2: the arguments are taken in the order written, and the function has its own.
        let mut order: Vec<_> = map.inputs.iter().enumerate().collect();
        order.sort_by_key(|(_, input)| match input.source {
            FixedSource::Split(written)
            | FixedSource::Whole(written)
            | FixedSource::Configured(written) => written,
            FixedSource::Key | FixedSource::Captured(_) => usize::MAX,
        });
        for (slot, input) in order {
            let name = names::member(first + slot);
            let from = match &input.source {
                FixedSource::Key => {
                    // MAP-9: a connection that has the position from the start.
                    let _ = writeln!(
                        text,
                        "{inner}let {name} = wiring.replay::<i64>(vec![(0, position as i64)]);"
                    );
                    inputs[slot] = name;
                    continue;
                }
                FixedSource::Split(source)
                | FixedSource::Whole(source)
                | FixedSource::Configured(source) => given(call, *source)?,
                FixedSource::Captured(binding) => &binding.from,
            };
            let split = matches!(input.source, FixedSource::Split(_));
            let from = match from {
                Ok(from) if split => match self.borrowed_name(from) {
                    Some(name) => name,
                    None => format!("&{}", self.operand(from, at)),
                },
                Ok(from) => self.bound(from, &input.ty, at),
                Err(unwritten) => {
                    self.refuse(unwritten);
                    return Some(String::new());
                }
            };
            if split {
                // TYPE-5: a struct is its wires in a list.
                let shape = struct_of(&input.ty)
                    .and_then(|ty| Shape::of(self.lowered.program, ty))
                    .map(|shape| shape.wires());
                let whole = self.joined(&name, &input.ty, at);
                let element = match shape {
                    Some(wires) => {
                        self.piece.engine.insert("Wire");
                        wires
                    }
                    None => self.wire_type(&input.ty, at),
                };
                let _ = writeln!(
                    before,
                    "{tab}let {name}: &[{element}; {}] = {from};",
                    map.count
                );
                let _ = writeln!(text, "{inner}let {name} = {name}[position];");
                if whole != name {
                    let _ = writeln!(text, "{inner}let {name} = {whole};");
                }
            } else {
                let _ = writeln!(before, "{tab}let {name} = {from};");
            }
            // Neither a text, a list nor a struct's connection is a `Copy`, and each position
            // takes them.
            let clone = struct_of(&input.ty).is_some()
                || match input.source {
                    FixedSource::Configured(_) => self.owned(&input.ty),
                    FixedSource::Captured(_) => {
                        let configured = &map.child.captures.configured;
                        scalar_type(self.lowered.program, &input.ty) == Some(STR)
                            || (configured.contains(&slot) && self.owned(&input.ty))
                    }
                    _ => false,
                };
            inputs[slot] = if clone { name + ".clone()" } else { name };
        }
        let left = match &map.gives {
            Some(ty) => format!("return {};", self.silent(ty, at)),
            None => "return;".to_owned(),
        };
        // ERR-17: `return` leaves the closure of one position alone, and the engine calls it
        // for each. Those after a failure wire nothing and do no ordinary work.
        let guard = format!("{inner}if wiring.failure().is_some() {{ {left} }}\n");
        let made = self.child_call(&map.child, inputs, left, &mut text, 2);
        // FN-3: a position gives its tuple or list by value.
        let end = if map.gives.is_some() { "" } else { ";" };
        Some(format!(
            "{before}{tab}wiring.each_position::<_, {}>(|wiring, position| {{\n{guard}{text}{inner}{made}{end}\n{tab}}})\n}}",
            map.count
        ))
    }
}

/// What the argument at the source position `written` of `call` gives.
fn given(call: &Call, written: usize) -> Option<&Result<Operand, Unwritten>> {
    let mut inputs = call.inputs.iter();
    let input = inputs.find(|input| input.written == Some(written))?;
    Some(&input.from)
}

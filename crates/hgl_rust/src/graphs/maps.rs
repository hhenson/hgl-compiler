//! Writes a `map` over dictionaries, sets and lists that grow (MAP-1, MAP-2, MAP-5, MAP-9, MAP-10) and the
//! anonymous function that one can be given (FN-14, FN-17). Part of the hgl-rust
//! transpiler.
//!
//! ```text
//! KeyedMap --[Writer]--> let member0 = prices;
//!                        let member1 = factor;
//!                        wiring.map(.., Join::Inner, (member0,), |wiring, (member0,)| {
//!                            let member1 = wiring.outer(member1);
//!                            let result = crate::scaled(wiring, member0, member1);
//!                            wiring.owned(result)
//!                        })
//! ```
//!
//! The closure wires the graph of a member once, as the graph around it is built
//! (FN-3). The engine starts that graph for each key (MAP-7). In the closure an input
//! has its name again, for what the member has of it: its own entry of a dictionary,
//! what all members share, or the key. An ordinary value is captured as any value of a
//! closure is.
//!
//! A list that grows is the dictionary of its positions (MAP-6). A set is split as the dictionary of its members, and `keys` are the first split of a
//! left join, which no member reads. `map_forms` says what the types may be.

use std::fmt::Write as _;

use hgl_diagnostics::Location;
use hgl_lower::selection::{Graph, Output};
use hgl_lower::wire::{Call, KeyedMap, MapOperand, MapSource, Parent};

use super::map_forms::{Form, Passed};
use super::structs::struct_of;
use super::{STR, Writer, composite_input, indent, refused, scalar_type};
use crate::names;
use crate::program::place;

impl Writer<'_> {
    /// MAP-1, MAP-7: `map`, of which the engine runs a member for each key. `ends` as
    /// for the statements around it.
    pub(super) fn keyed_map(&mut self, map: &KeyedMap, depth: usize, ends: bool) -> String {
        let form = match Form::of(self.lowered.program, map) {
            Ok(form) => form,
            Err(what) => {
                self.decline(map.at, what);
                return String::new();
            }
        };
        let first = self.member_count;
        // The one after the inputs is that of the `keys`.
        self.member_count += map.inputs.len() + usize::from(map.keys.is_some());
        let given = self.given_to_map(map, first, depth);
        let mut text = self.noted(depth);
        text.push_str(&given);
        let splits: String = (0..map.inputs.len())
            .filter(|&slot| form.splits[slot].is_some())
            .map(|slot| format!("{}, ", names::member(first + slot)))
            .collect();
        let (keys, no_keys) = match map.keys {
            Some(_) => (names::member(first + map.inputs.len()) + ", ", "_, "),
            None => (String::new(), ""),
        };
        let member = self.member_graph(map, &form, first, depth);
        self.piece.engine.insert("Place");
        let made = format!(
            "wiring.{}(const {{ &::hgl_engine::NodeDesc {{ name: \"map\", at: {} }} }}, \
             ::hgl_engine::Join::{}, ({keys}{splits}), |wiring, ({no_keys}{splits})| {member})",
            form.method,
            place(self.lowered, self.module, map.at),
            form.join,
        );
        text.push_str(&self.placed(map.gives.as_ref(), false, &made, depth, ends));
        if !matches!(map.gives, Some(Output::Returned(_))) {
            text.push_str(&self.checked(depth));
        }
        text
    }

    /// EXPR-2: the lines that take each operand once, in the order that lowering gives,
    /// under the names from `first` on.
    fn given_to_map(&mut self, map: &KeyedMap, first: usize, depth: usize) -> String {
        let tab = indent(depth);
        let mut text = String::new();
        for operand in map.operands() {
            let slot = match operand {
                MapOperand::Input(slot) => slot,
                MapOperand::Keys(keys) => {
                    text.push_str(&self.given_keys(keys, first + map.inputs.len(), depth));
                    continue;
                }
            };
            let input = &map.inputs[slot];
            let from = match &input.source {
                MapSource::Split(from) | MapSource::Whole(from) | MapSource::Configured(from) => {
                    &from.binding.from
                }
                MapSource::Captured(from) => from,
                MapSource::Key => unreachable!("the key is no operand of the graph around"),
            };
            let name = names::member(first + slot);
            match from {
                Ok(from) => {
                    let from = self.operand(from, input.at);
                    let _ = writeln!(text, "{tab}let {name} = {from};");
                    if input.source.split_set().is_some() {
                        let _ = writeln!(text, "{tab}let {name} = wiring.members({name});");
                    }
                }
                Err(unwritten) => self.refuse(unwritten),
            }
        }
        text
    }

    /// The lines for the `keys` of a `map`, under the name with that number.
    fn given_keys(&mut self, keys: &Parent, number: usize, depth: usize) -> String {
        let (tab, name) = (indent(depth), names::member(number));
        match &keys.binding.from {
            Ok(from) => {
                let from = self.operand(from, keys.binding.at);
                format!("{tab}let {name} = {from};\n{tab}let {name} = wiring.members({name});\n")
            }
            Err(unwritten) => {
                self.refuse(unwritten);
                String::new()
            }
        }
    }

    /// The block that wires a member. `first` is the number of the first input.
    fn member_graph(
        &mut self,
        map: &KeyedMap,
        form: &Form<'_>,
        first: usize,
        depth: usize,
    ) -> String {
        let tab = indent(depth + 1);
        let mut text = String::from("{\n");
        let mut inputs = Vec::with_capacity(map.inputs.len());
        for (slot, input) in map.inputs.iter().enumerate() {
            let name = names::member(first + slot);
            if map.child.captures.configured.contains(&slot) {
                // A text is no `Copy`, and the callback can take it more than once.
                let text = scalar_type(&input.ty) == Some(STR);
                inputs.push(if text { name + ".clone()" } else { name });
                continue;
            }
            match input.source {
                MapSource::Key => {
                    let _ = writeln!(text, "{tab}let {name} = wiring.key::<{}>();", form.key);
                }
                // MAP-2: the whole connection, which wakes each member (TIME-3).
                MapSource::Whole(_) | MapSource::Captured(_) => {
                    let from = if struct_of(&input.ty).is_some() || composite_input(&input.ty) {
                        format!("outer_whole(&{name})")
                    } else {
                        format!("outer({name})")
                    };
                    let _ = writeln!(text, "{tab}let {name} = wiring.{from};");
                }
                MapSource::Split(_) | MapSource::Configured(_) => {}
            }
            if let Some((ty, Passed::Parts(_))) = &form.splits[slot] {
                let _ = writeln!(text, "{tab}let {name} = wiring.entry_parts({name});");
                if struct_of(ty).is_some() {
                    let whole = self.joined(&name, ty, input.at);
                    let _ = writeln!(text, "{tab}let {name} = {whole};");
                }
            }
            // A struct's connection is no `Copy` either.
            let clone = if struct_of(&input.ty).is_some() {
                ".clone()"
            } else {
                ""
            };
            inputs.push(name + clone);
        }
        let output = match &form.gives {
            Some((_, passed)) => passed.output(),
            None => "()".to_owned(),
        };
        let made = self.child_call(&map.child, inputs, &output, &mut text, depth + 1);
        let given = match &form.gives {
            // MAP-10: it runs, and has no entry with a value.
            None => format!("{tab}{made};\n{tab}wiring.silent::<()>()\n"),
            Some((_, Passed::Whole(_))) => {
                format!("{tab}let result = {made};\n{tab}wiring.owned(result)\n")
            }
            Some((ty, Passed::Parts(shape))) => {
                let mut lines = format!("{tab}let result = {made};\n");
                // TIME-9: a struct that is not there has fields that never tick.
                if struct_of(ty).is_some() {
                    let silent = self.silent_struct(ty, map.at);
                    let fields = self.apart("result", ty);
                    let _ = writeln!(
                        lines,
                        "{tab}let result = result.or_silent(|| {silent});\n\
                         {tab}let result = {fields};"
                    );
                }
                let _ = writeln!(
                    lines,
                    "{tab}wiring.owned_parts::<{}>(result)",
                    shape.places()
                );
                lines
            }
        };
        let _ = write!(text, "{given}{}}}", indent(depth));
        text
    }

    /// The call that `child` ends in, in a closure that gives a wire of a `result`: a
    /// member of a `map` or a step of a `reduce`. `inputs` are the names of what the child
    /// takes. What it makes before the call goes to `text`, at `depth`.
    pub(super) fn child_call(
        &mut self,
        child: &Graph,
        inputs: Vec<String>,
        result: &str,
        text: &mut String,
        depth: usize,
    ) -> String {
        // A failure in the child leaves its closure (ERR-17).
        let left = format!("return wiring.silent::<{result}>();");
        let abort = std::mem::replace(&mut self.abort, left);
        let around = std::mem::replace(&mut self.inputs, inputs);
        // The child numbers its connections from zero again.
        let temps = self.borrowed_temps.clone();
        let (producers, call) = child.call();
        for step in producers {
            text.push_str(&self.step(step, call.at, depth, false));
        }
        let made = self.wired(call);
        self.borrowed_temps = temps;
        self.inputs = around;
        self.abort = abort;
        made
    }

    /// FN-14, FN-17: the call of an anonymous function that wires a graph. Its Rust
    /// function stands in that of the graph around it. Its parameters are its own and
    /// then what it captures.
    pub(super) fn anonymous_call(&mut self, call: &Call, at: Location) -> String {
        let function = match call.anonymous() {
            Some(Ok(function)) => function,
            Some(Err(unwritten)) => {
                self.broken(refused(unwritten.at, unwritten.reason, None));
                return String::new();
            }
            None => {
                self.decline(at, "a call of an anonymous function");
                return String::new();
            }
        };
        let name = names::anonymous(self.anonymous_count);
        let mut inner = Writer::new(self.lowered, self.names, self.module);
        inner.name_locals(function.locals);
        let (signature, graph) = (&function.signature, function.graph);
        let piece = inner.function(&format!("fn {name}"), signature, function.at, graph);
        self.anonymous_count += 1;
        let text = self.piece.expression(piece);
        self.nodes.push_str(&text);
        self.invoked(&name, call, at, Some(signature))
    }
}

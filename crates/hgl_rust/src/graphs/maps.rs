//! Writes a `map` over dictionaries (MAP-1, MAP-2, MAP-5, MAP-9) and the anonymous
//! function that one can be given (FN-14, FN-17). Part of the hgl-rust transpiler.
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
//! Keys, split values and results are scalars. Members can share a scalar or a window.

use std::fmt::Write as _;

use hgl_analyser::Program;
use hgl_diagnostics::Location;
use hgl_lower::selection::{Graph, Output};
use hgl_lower::wire::{Call, Join, KeyedMap, MapSource};

use super::{STR, Writer, indent, refused, scalar_type};
use crate::collections::Keyed;
use crate::names;
use crate::program::place;
use crate::windows::Window;

/// The most dictionaries that the engine splits in one `map`.
const MOST_SPLITS: usize = 2;

impl Writer<'_> {
    /// MAP-1, MAP-7: `map`, of which the engine runs a member for each key. `ends` as
    /// for the statements around it.
    pub(super) fn keyed_map(&mut self, map: &KeyedMap, depth: usize, ends: bool) -> String {
        let (join, key, result) = match written(self.lowered.program, map) {
            Ok(form) => form,
            Err(what) => {
                self.decline(map.at, what);
                return String::new();
            }
        };
        let first = self.member_count;
        self.member_count += map.inputs.len();
        let name = |slot: usize| names::member(first + slot);
        // EXPR-2: each argument is taken once, in the order written.
        let mut given = String::new();
        for slot in map.evaluation_order() {
            let from = match &map.inputs[slot].source {
                MapSource::Split(from) | MapSource::Whole(from) | MapSource::Configured(from) => {
                    &from.binding.from
                }
                MapSource::Captured(from) => from,
                MapSource::Key => unreachable!("the key is no input of the graph around"),
            };
            match from {
                Ok(from) => {
                    let from = self.operand(from, map.inputs[slot].at);
                    let _ = writeln!(given, "{}let {} = {from};", indent(depth), name(slot));
                }
                Err(unwritten) => self.refuse(unwritten),
            }
        }
        let mut text = self.noted(depth);
        text.push_str(&given);
        let splits: String = (0..map.inputs.len())
            .filter(|&slot| matches!(map.inputs[slot].source, MapSource::Split(_)))
            .map(|slot| format!("{}, ", name(slot)))
            .collect();
        let member = self.member_graph(map, first, key, result, depth);
        self.piece.engine.insert("Place");
        let made = format!(
            "wiring.map(const {{ &::hgl_engine::NodeDesc {{ name: \"map\", at: {} }} }}, \
             ::hgl_engine::Join::{join}, ({splits}), |wiring, ({splits})| {member})",
            place(self.lowered, self.module, map.at),
        );
        text.push_str(&self.placed(map.gives.as_ref(), false, &made, depth, ends));
        if !matches!(map.gives, Some(Output::Returned(_))) {
            text.push_str(&self.checked(depth));
        }
        text
    }

    /// The block that wires a member, whose key is a `key` and whose result is a
    /// `result`. `first` is the number of the first input.
    fn member_graph(
        &mut self,
        map: &KeyedMap,
        first: usize,
        key: &str,
        result: &str,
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
                    let _ = writeln!(text, "{tab}let {name} = wiring.key::<{key}>();");
                }
                // MAP-2: the whole connection, which wakes each member (TIME-3).
                MapSource::Whole(_) | MapSource::Captured(_) => {
                    let _ = writeln!(text, "{tab}let {name} = wiring.outer({name});");
                }
                MapSource::Split(_) | MapSource::Configured(_) => {}
            }
            inputs.push(name);
        }
        let made = self.child_call(&map.child, inputs, result, &mut text, depth + 1);
        let _ = write!(
            text,
            "{tab}let result = {made};\n{tab}wiring.owned(result)\n{}}}",
            indent(depth)
        );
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
        let left = format!("return wiring.replay::<{result}>(vec![]);");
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

/// The join of `map`, and the Rust types of its keys and of a member's result. Where it
/// is not written, what that is.
fn written(
    program: &Program,
    map: &KeyedMap,
) -> Result<(&'static str, &'static str, &'static str), String> {
    if map.positional {
        return Err("a `map` over a list".into());
    }
    if map
        .inputs
        .iter()
        .any(|input| input.source.split_set().is_some())
    {
        return Err("a `map` over a set".into());
    }
    if map.keys.is_some() {
        return Err("a `map` with `keys`".into());
    }
    let mut splits = 0;
    for input in &map.inputs {
        match &input.source {
            MapSource::Split(from) => {
                splits += 1;
                let ty = &from.binding.ty;
                if Keyed::of(ty).is_none() || scalar_type(&input.ty).is_none() {
                    return Err(format!("a `map` over a connection of `{ty}`"));
                }
            }
            // MAP-2, END-9. A new member samples the held window through wiring.outer.
            MapSource::Whole(_) | MapSource::Captured(_)
                if Window::of(program, &input.ty).is_some() => {}
            MapSource::Whole(_) | MapSource::Captured(_) | MapSource::Configured(_)
                if scalar_type(&input.ty).is_none() =>
            {
                return Err(format!("a `map` whose members share a `{}`", input.ty));
            }
            _ => {}
        }
    }
    if splits > MOST_SPLITS {
        return Err("a `map` over more than two dictionaries".into());
    }
    let join = match map.known_join() {
        // MAP-5: all literal joins take the only split's keys. An expression
        // that needs evaluation at wiring time still needs its own support.
        Some(_) if splits == 1 => "Inner",
        Some(Join::Inner) => "Inner",
        // MAP-8: a member has an invalid input where a dictionary lacks its key.
        Some(Join::Outer) => "Outer",
        Some(Join::Left) => return Err("a `map` with the join `.left`".into()),
        None => return Err("a `map` whose join is not known in the source".into()),
    };
    let Some(gives) = &map.gives else {
        return Err("a `map` of a function with no result".into());
    };
    let ty = gives.ty(&[]);
    match Keyed::of(ty) {
        Some(Keyed::Dict(key, result)) => Ok((join, key, result)),
        _ => Err(format!("a `map` that gives a connection of `{ty}`")),
    }
}

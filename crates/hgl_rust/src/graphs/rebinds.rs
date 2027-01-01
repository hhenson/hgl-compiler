//! The operands of one step in the order written, where one of them rebinds a `var` that
//! another reads (EXPR-2, CTRL-14). Part of the hgl-rust transpiler, beside `ordinary`,
//! which does the same for ordinary arguments.
//!
//! ```text
//! current == (if gate { current = other; other } else { first })
//!
//! let ahead_0 = current;      the left operand, in its turn
//! let temp0 = if gate { .. }  the right one, which rebinds `current`
//! .. (ahead_0, temp0)         the comparison
//! ```
//!
//! A step reads a `var` by its name, which gives the connection that it has as the step
//! runs. Where no operand in between rebinds it, that is the right one and nothing is kept.
//! For an argument of a call lowering adds a step that keeps it (`Wired::Alias`).

use std::fmt::Write as _;

use hgl_diagnostics::Location;
use hgl_lower::selection::{Output, Step};
use hgl_lower::statement::Statement;
use hgl_lower::wire::{Call, MapOperand, MapSource, Operand, Parts, Selector, Wired};

use super::{Writer, indent};
use crate::names;

impl Writer<'_> {
    /// The operands of `steps`, one run, that are a `var` which an operand after them
    /// rebinds, each with the step before which its turn is, in that order.
    pub(super) fn rebound<'s>(&self, steps: &'s [Step]) -> Vec<(usize, &'s Operand)> {
        let mut found = Vec::new();
        // Where the producers of each step's operands begin: a run has them one after the
        // other, each before the step that takes it.
        let mut begins: Vec<usize> = Vec::with_capacity(steps.len());
        for (index, step) in steps.iter().enumerate() {
            let taken = operands(step);
            let begin = |operand: &&Operand| match operand {
                Operand::Temp { name, .. } => begins.get(name.0 as usize).copied(),
                _ => None,
            };
            for (place, operand) in taken.iter().enumerate() {
                let Operand::Local { local, .. } = operand else {
                    continue;
                };
                let turn = taken[place + 1..].iter().filter_map(begin).min();
                if let Some(turn) = turn
                    && self.vars[*local]
                    && steps[turn..index].iter().any(|step| rebinds(step, *local))
                {
                    found.push((turn, *operand));
                }
            }
            let first = taken.iter().filter_map(begin).min();
            begins.push(first.unwrap_or(index));
        }
        found.sort_by_key(|(turn, _)| *turn);
        found
    }

    /// The `let` that takes the connection `from` in its turn. The step then reads it by
    /// the name of that.
    pub(super) fn keep(&mut self, from: &Operand, at: Location, depth: usize) -> String {
        let stored = self.borrowed_name(from).is_some();
        let mut value = self.operand(from, at);
        if stored {
            // RUN-4. A list or a tuple lies outside the graph's frame, as its local does.
            value = format!("&*::hgl_engine::composite::stored(|| {value})");
        }
        let name = names::ahead(self.ahead_count);
        self.ahead_count += 1;
        // TIME-2. What a branch reads of the graph around it is said before the read.
        let mut text = self.noted(depth);
        let _ = writeln!(text, "{}let {name} = {value};", indent(depth));
        self.kept.insert(std::ptr::from_ref(from), name);
        text
    }

    /// Ends what [`keep`](Self::keep) began, once the steps that read `from` are written: a
    /// continuation can be written again, with names of its own.
    pub(super) fn let_go(&mut self, from: &Operand) {
        self.kept.remove(&std::ptr::from_ref(from));
    }

    /// The name of the connection `from`, where [`keep`](Self::keep) took it.
    pub(super) fn kept_name(&self, from: &Operand) -> Option<String> {
        self.kept.get(&std::ptr::from_ref(from)).cloned()
    }
}

/// What `step` takes of the run that it is in, in the order of evaluation. An operand that
/// lowering refused is left out.
fn operands(step: &Step) -> Vec<&Operand> {
    let mut found = Vec::new();
    match step {
        Step::Wire(wire) => of_wire(&wire.what, &mut found),
        Step::KeyedMap(map) => {
            for operand in map.operands() {
                let from = match operand {
                    MapOperand::Keys(keys) => &keys.binding.from,
                    MapOperand::Input(slot) => match &map.inputs[slot].source {
                        MapSource::Split(from)
                        | MapSource::Whole(from)
                        | MapSource::Configured(from) => &from.binding.from,
                        MapSource::Captured(from) => from,
                        MapSource::Key => continue,
                    },
                };
                found.extend(from);
            }
        }
        Step::Reduction(fold) => {
            let mut written: Vec<_> = std::iter::once(&fold.list).chain(&fold.seed).collect();
            written.sort_by_key(|parent| parent.position);
            let written = written.into_iter().map(|parent| &parent.binding);
            for binding in written.chain(&fold.captures) {
                found.extend(&binding.from);
            }
        }
        Step::Selection(selection) => found.push(&selection.key),
        _ => {}
    }
    found
}

/// Adds the operands of `what` to `found`. A `Result` is an iterator of what it holds, so
/// `extend` passes over a refusal.
fn of_wire<'s>(what: &'s Wired, found: &mut Vec<&'s Operand>) {
    match what {
        Wired::Call { call, .. } => of_call(call, found),
        Wired::Lifted { lifted, .. } => of_call(&lifted.call, found),
        Wired::Read { of, other, .. } => {
            found.extend(of);
            found.extend(other.iter().flatten());
        }
        Wired::Child { of, by, .. } => {
            found.extend(of);
            if let Selector::Followed { key, .. } | Selector::Entry { key, .. } = &**by {
                found.extend(key);
            }
        }
        Wired::Made { parts, .. } => match &**parts {
            Parts::Members(members) => {
                found.extend(
                    members
                        .iter()
                        .filter_map(|member| member.from.as_ref().ok()),
                );
            }
            Parts::Entries(entries) => found.extend(entries.iter().flatten()),
            Parts::Keyed(entries) => {
                for (key, entry) in entries {
                    found.push(key);
                    found.extend(entry);
                }
            }
            // EXPR-15. The value is taken first, and then what it is a part of.
            Parts::Replaced { part, .. } | Parts::Compound { part, .. } => found.extend(part),
        },
        Wired::Capture { capture, .. } => {
            found.extend(&capture.restart);
            found.extend(
                capture
                    .inputs
                    .iter()
                    .filter_map(|input| input.from.as_ref().ok()),
            );
        }
        Wired::Struct { of, .. }
        | Wired::Alias { of, .. }
        | Wired::View { of, .. }
        | Wired::Unsized { of, .. } => found.extend(of),
        Wired::Captured { capture, .. } => found.push(capture),
        _ => {}
    }
}

/// The same of a call.
fn of_call<'s>(call: &'s Call, found: &mut Vec<&'s Operand>) {
    let order = call.evaluation_order().into_iter();
    found.extend(order.filter_map(|(_, input)| input.from.as_ref().ok()));
}

/// Whether `step`, or a statement in it, gives the local `local` another connection.
fn rebinds(step: &Step, local: usize) -> bool {
    let binds = |output: &Output| matches!(output, Output::Var(of) if *of == local);
    let within = |body: &[Statement]| {
        let mut steps = body.iter().flat_map(|statement| &statement.steps);
        steps.any(|step| rebinds(step, local))
    };
    match step {
        Step::Wire(wire) => wire.gives.iter().any(binds),
        Step::KeyedMap(map) => map.gives.iter().any(binds),
        Step::Reduction(fold) => binds(&fold.gives),
        Step::Selection(selection) => selection.gives.iter().any(binds),
        Step::Choice(choice) => choice.arms.iter().any(|arm| within(&arm.body)),
        Step::Block(block) => within(&block.body),
        Step::Each(each) => within(&each.pass),
        _ => false,
    }
}

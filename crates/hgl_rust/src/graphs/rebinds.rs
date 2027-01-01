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

use std::collections::HashMap;
use std::fmt::Write as _;

use hgl_analyser::hir::LocalId;
use hgl_diagnostics::Location;
use hgl_lower::selection::{Output, Step};
use hgl_lower::statement::Statement;
use hgl_lower::wire::Operand;

use super::operands::{Taken, taken};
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
        // The last step so far that rebinds each local.
        let mut latest = HashMap::new();
        for (index, step) in steps.iter().enumerate() {
            let first_found = found.len();
            // Where the producers of the operands after this one begin.
            let mut turn: Option<usize> = None;
            for Taken { from, .. } in taken(step).into_iter().rev() {
                match from {
                    Operand::Local { local, .. } if self.vars[*local] => {
                        let rebound = |turn: &usize| latest.get(local) >= Some(turn);
                        found.extend(turn.filter(rebound).map(|turn| (turn, from)));
                    }
                    Operand::Temp { name, .. } => {
                        let begin = begins.get(name.0 as usize).copied();
                        turn = turn.into_iter().chain(begin).min();
                    }
                    _ => {}
                }
            }
            // In the order written again.
            found[first_found..].reverse();
            begins.push(turn.unwrap_or(index));
            note_rebinds(step, index, &mut latest);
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

/// Notes in `latest` that the step at `index` of a run, or a statement in it, gives a local
/// another connection, for each such local.
fn note_rebinds(step: &Step, index: usize, latest: &mut HashMap<LocalId, usize>) {
    let mut binds = |outputs: &[Output]| {
        for output in outputs {
            if let Output::Var(local) = output {
                latest.insert(*local, index);
            }
        }
    };
    let within = |body: &[Statement], latest: &mut HashMap<LocalId, usize>| {
        for step in body.iter().flat_map(|statement| &statement.steps) {
            note_rebinds(step, index, latest);
        }
    };
    match step {
        Step::Wire(wire) => binds(wire.gives.as_slice()),
        Step::KeyedMap(map) => binds(map.gives.as_slice()),
        Step::Reduction(fold) => binds(std::slice::from_ref(&fold.gives)),
        Step::Selection(selection) => binds(&selection.gives),
        Step::Choice(choice) => {
            for arm in &choice.arms {
                within(&arm.body, latest);
            }
        }
        Step::Block(block) => within(&block.body, latest),
        Step::Each(each) => {
            if let Some(entry) = &each.entry {
                binds(std::slice::from_ref(&entry.gives));
            }
            within(&each.pass, latest);
        }
        _ => {}
    }
}

//! Writes an `if` and a `switch` over a connection (CTRL-2, CTRL-13, CTRL-15),
//! and what lowering makes of the statements after one. Part of the hgl-rust
//! transpiler.
//!
//! ```text
//! Selection --[Writer]--> wiring.if_else(.., |wiring| { .. }, |wiring| { .. })
//!                         wiring.switch(.., |cases| { cases.case(.., |wiring| { .. }); })
//! ```
//!
//! Each branch is a Rust closure that wires a graph of its own, once, as the graph
//! around it is built (FN-3). In it `wiring` is the branch's, and each connection
//! that it takes has its name again, for the wire that `outer` or `held` brought in. An
//! ordinary value is captured as any value of a closure is. A selection has one
//! result, a scalar, or none. What a branch takes is a scalar too.

use std::fmt::Write as _;

use hgl_analyser::Type;
use hgl_analyser::hir::LabelValue;
use hgl_diagnostics::Location;
use hgl_lower::choice::Block;
use hgl_lower::selection::{Branch, Form, Key, Output, Selection};

use super::{STR, Writer, indent, keyword, scalar_type};
use crate::program::place;

/// The Rust of the result of a selection that has none (CTRL-3).
const NOTHING: &str = "()";

/// A connection of the Rust type `ty` that never ticks (CTRL-3).
fn silent(ty: &str) -> String {
    format!("wiring.replay::<{ty}>(vec![])")
}

impl Writer<'_> {
    /// CTRL-2, CTRL-13, CTRL-15: `selection`, of whose branches the engine runs
    /// the one that the key selects. `ends` as for the statements around it.
    pub(super) fn selection(&mut self, selection: &Selection, depth: usize, ends: bool) -> String {
        let Some(result) = self.selected(selection) else {
            return String::new();
        };
        let key = self.operand(&selection.key, selection.key_at);
        let mut text = self.noted(depth);
        // A failure in a branch leaves that branch's closure.
        let left = format!("return {};", silent(result));
        let abort = std::mem::replace(&mut self.abort, left);
        self.around.push(selection.at);
        let (method, branches) = match selection.form {
            Form::If => self.condition_branches(selection, result, depth),
            Form::Switch => self.case_branches(selection, result, depth),
        };
        self.around.pop();
        self.abort = abort;
        self.piece.engine.insert("Place");
        let made = format!(
            "wiring.{method}(const {{ &::hgl_engine::NodeDesc {{ name: {:?}, at: {} }} }}, {key}, {branches})",
            selection.form.keyword(),
            place(self.lowered, self.module, selection.at),
        );
        let gives = selection.gives.first();
        text.push_str(&self.placed(gives, false, &made, depth, ends));
        if !matches!(gives, Some(Output::Returned(_))) {
            text.push_str(&self.checked(depth));
        }
        text
    }

    /// The Rust type of what `selection` gives. `None` for one that is not
    /// written, which is declined.
    fn selected(&mut self, selection: &Selection) -> Option<&'static str> {
        let what = keyword(selection.form);
        let result = match selection.gives.as_slice() {
            [] => Ok(NOTHING),
            [output] => {
                let ty = match output {
                    Output::Var(local) => &self.types[*local],
                    Output::Returned(ty) | Output::Value { ty, .. } => ty,
                };
                scalar_type(ty).ok_or_else(|| format!("{what} that gives a connection of `{ty}`"))
            }
            _ => Err(format!("{what} that gives more than one connection")),
        };
        let mut taken = selection.captures.inputs.iter();
        let taken = taken.find(|local| scalar_type(&self.types[**local]).is_none());
        let selects = |ty: &Type| matches!(scalar_type(ty), Some("bool" | "i64" | STR));
        // CTRL-14, TIME-9a.1: a copy of what follows can know more of such a
        // struct than what all the branches have in common.
        let shared = selection.shared.as_ref();
        let settles = shared.is_some_and(|shared| !shared.settles.is_empty());
        let refused = match result {
            Err(refused) => refused,
            Ok(_) if !selects(&selection.key_ty) => {
                format!("{what} over a connection of `{}`", selection.key_ty)
            }
            Ok(_) if let Some(&local) = taken => {
                format!(
                    "{what} with a branch that takes a connection of `{}`",
                    self.types[local]
                )
            }
            Ok(_) if settles => {
                format!("{what} that chooses an abstract struct for what follows it")
            }
            Ok(result) => return Some(result),
        };
        self.decline(selection.at, refused);
        None
    }

    /// The method for an `if`, and its closures: one with no `else` has one.
    fn condition_branches(
        &mut self,
        selection: &Selection,
        result: &str,
        depth: usize,
    ) -> (&'static str, String) {
        let mut arms = [None, None];
        for branch in &selection.branches {
            let Key::Condition(holds) = branch.key else {
                unreachable!("an `if` has a branch for true and one for false");
            };
            // CTRL-3: an omitted branch does no work.
            if holds || !branch.idle() {
                let body = self.branch(selection, branch, result, depth);
                arms[usize::from(!holds)] = Some(body);
            }
        }
        match arms {
            [Some(yes), Some(no)] => ("if_else", format!("{yes}, {no}")),
            [yes, _] => ("if_then", yes.expect("the branch for true is written")),
        }
    }

    /// The method for a `switch`, and the closure that adds its cases.
    fn case_branches(
        &mut self,
        selection: &Selection,
        result: &str,
        depth: usize,
    ) -> (&'static str, String) {
        let tab = indent(depth);
        let mut cases = String::from("|cases| {\n");
        for branch in &selection.branches {
            let label = match &branch.key {
                Key::Label(_, Some(LabelValue::Int(value))) => format!("case({value}, "),
                Key::Label(_, Some(LabelValue::Bool(value))) => format!("case({value}, "),
                Key::Label(_, Some(LabelValue::Str(text))) => {
                    format!("case({STR}::from({text:?}), ")
                }
                Key::Label(label, _) => {
                    self.decline(label.at, "a `case` label whose value is not known");
                    continue;
                }
                Key::Default => "default(".to_owned(),
                // CTRL-6: the engine fails where no case matches.
                Key::Unmatched => continue,
                Key::Condition(_) => unreachable!("a `switch` has labels"),
            };
            let body = self.branch(selection, branch, result, depth + 1);
            let _ = writeln!(cases, "{tab}    cases.{label}{body});");
        }
        let _ = write!(cases, "{tab}}}");
        // CTRL-6: one with no label and no `default` has no closure that says what it
        // gives, and Rust has to be told.
        let method = if result == NOTHING {
            "switch::<_, ()>"
        } else {
            "switch"
        };
        (method, cases)
    }

    /// The closure that wires `branch`, whose text goes on at `depth`.
    fn branch(
        &mut self,
        selection: &Selection,
        branch: &Branch,
        result: &str,
        depth: usize,
    ) -> String {
        let tab = indent(depth + 1);
        let captures = &selection.captures;
        let held = self.held.clone();
        let mut text = String::from("|wiring| {\n");
        // CTRL-7: bound whole, and all of them in each branch (TIME-2).
        for &local in &captures.inputs {
            let name = &self.locals[local];
            // CTRL-14: a `var` can get another value first. Only wiring knows on
            // which path, so the engine is told of each read.
            let (mutable, take) = if self.vars[local] {
                self.held.insert(local);
                ("mut ", "held")
            } else {
                ("", "outer")
            };
            let _ = writeln!(text, "{tab}let {mutable}{name} = wiring.{take}({name});");
        }
        for &local in &branch.declares {
            if captures.configured.contains(&local) {
                // CTRL-5: what follows the selection has an ordinary `var` of its own.
                let name = &self.locals[local];
                let _ = writeln!(text, "{tab}let mut {name} = {name}.clone();");
            } else {
                text.push_str(&self.reserved(local, selection.at, depth + 1));
            }
        }
        let returns = matches!(branch.body.gives.as_slice(), [Output::Returned(_)]);
        let (wiring, body) = branch.split_wiring();
        if let Some(discarded) = &branch.discarded {
            // FN-3, CTRL-6: keep the default's wiring failure, while
            // confining its return to the closure that wires it.
            let left = match &discarded.result {
                Some(ty) => format!("return {};", self.silent(ty, selection.at)),
                None => "return;".to_owned(),
            };
            let abort = std::mem::replace(&mut self.abort, left);
            let _ = writeln!(text, "{tab}let _ = (|| {{");
            text.push_str(&self.statements(wiring, depth + 2, discarded.result.is_some()));
            let _ = writeln!(text, "{tab}}})();");
            self.abort = abort;
            text.push_str(&self.checked(depth + 1));
        }
        text.push_str(&self.statements(body, depth + 1, returns));
        if !returns {
            let given = match branch.sources.as_slice() {
                [source] => self.operand(source, selection.at),
                _ => silent(result),
            };
            text.push_str(&self.noted(depth + 1));
            let _ = writeln!(text, "{tab}{given}");
        }
        self.held = held;
        let _ = write!(text, "{}}}", indent(depth));
        text
    }

    /// TIME-2: the lines by which a branch says which `var`s of the graph around it
    /// the step at hand reads. They stand before the step.
    pub(super) fn noted(&mut self, depth: usize) -> String {
        let reads = std::mem::take(&mut self.reads);
        let lines = reads.into_iter().map(|local| {
            let name = &self.locals[local];
            format!("{}wiring.reads({name});\n", indent(depth))
        });
        lines.collect()
    }

    /// CTRL-10: a block's statements in a scope of their own, and what it gives.
    pub(super) fn block(&mut self, block: &Block, depth: usize, ends: bool) -> String {
        let tab = indent(depth);
        let mut body = String::new();
        // ERR-17, CTRL-5: the copy of what follows a selection is wired after the
        // work of all its branches, as the source has it.
        if let Some(follows) = block.shared.and_then(|mark| self.follows(mark)) {
            let _ = writeln!(
                body,
                "{tab}    if !wiring.continues({follows}) {{ {} }}",
                self.abort
            );
        }
        body.push_str(&self.statements(&block.body, depth + 1, ends && block.from.is_none()));
        let Some(from) = &block.from else {
            return format!("{tab}{{\n{body}{tab}}}\n");
        };
        let from = self.scope_tail(from, block.at, block.gives.as_ref());
        body.push_str(&self.noted(depth + 1));
        let made = format!("{{\n{body}{tab}    {from}\n{tab}}}");
        self.scope_result(block.gives.as_ref(), made, depth, ends)
    }

    /// How many selections, the innermost first, the block marked `mark` follows
    /// ([`Selection::shared`]).
    fn follows(&self, mark: Location) -> Option<usize> {
        let mut around = self.around.iter().rev();
        around
            .position(|at| at.file == mark.file && at.span.start == mark.span.start)
            .map(|place| place + 1)
    }

    /// CTRL-14: a `var` of a connection that each path gives its value later.
    pub(super) fn reserved(&mut self, local: usize, at: Location, depth: usize) -> String {
        let ty = self.types[local].clone();
        let mut ty = self.wire_type(&ty, at);
        if self.boxed.contains(&local) {
            ty = format!("::std::boxed::Box<{ty}>");
        }
        format!("{}let mut {}: {ty};\n", indent(depth), self.locals[local])
    }
}

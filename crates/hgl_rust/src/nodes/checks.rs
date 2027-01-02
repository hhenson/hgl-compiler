//! Rust for the `expect` lines of a node and of a source (FN-20). Part of the writer of
//! nodes.
//!
//! ```text
//! expect n > 0 raises "a.low"     in `start`, before the hook: it reads no input
//! expect x < n raises "a.high"    in `run`, before the first handler, where `x` is valid:
//!                                 if x.valid() { let x: i64 = ..; if !(x < n) { return Err(..); } }
//! ```
//!
//! A condition is value code, in which each parameter is an ordinary value: lowering gives
//! it so (`hgl_lower::nodes::Check`). A false one fails at the call of the node and names
//! its own line too (ERR-17.3). All calls of a node share one type of piece, so the call
//! gives its place as one more argument, which is kept with the settings. It is no part of
//! what tells two calls apart: of equal ones the first has the node (FN-3, ERR-17.5).

use std::fmt::Write as _;

use hgl_analyser::hir::LocalId;
use hgl_analyser::{Program, Type};
use hgl_lower::nodes::{Check, Node};

use super::repr::Repr;
use super::{Writer, indent};
use crate::collections::Keyed;
use crate::graphs::scalar_type;
use crate::names;
use crate::program::place;

/// The parameter and the setting that hold the place of the call. `names` keeps it from
/// those of a program.
pub(super) const CALLED: &str = "_called";

/// Whether the function that wires `node` takes the place of its call.
pub(crate) fn takes_its_call(node: &Node) -> bool {
    !node.checks.is_empty()
}

/// Whether an input of `ty` has its ordinary value wherever it is valid. One with parts
/// must be valid in all of them (FN-12), and has another form in a node.
fn whole(program: &Program, ty: &Type) -> bool {
    match ty {
        Type::Nullable(of) => scalar_type(program, of).is_some(),
        _ => scalar_type(program, ty).is_some() || Keyed::of(program, ty).is_some(),
    }
}

impl Writer<'_> {
    /// Whether the node has a line that is checked as it starts.
    pub(super) fn checks_start(&self) -> bool {
        let node = self.node.expect("node context");
        node.checks.iter().any(|check| check.reads.is_empty())
    }

    /// The lines that read no input, in the order written. They come before the statements
    /// of the `start` hook.
    pub(super) fn start_checks(&mut self, depth: usize) -> String {
        let node = self.node.expect("node context");
        let lines = node.checks.iter().filter(|check| check.reads.is_empty());
        lines.map(|check| self.check(check, &[], depth)).collect()
    }

    /// The lines that read an input, in the order written. They come before the first
    /// handler. The node has tested the inputs `required` already.
    pub(super) fn input_checks(&mut self, required: &[LocalId], depth: usize) -> String {
        let node = self.node.expect("node context");
        let lines = node.checks.iter().filter(|check| !check.reads.is_empty());
        lines
            .map(|check| self.check(check, required, depth))
            .collect()
    }

    fn check(&mut self, check: &Check, required: &[LocalId], depth: usize) -> String {
        let node = self.node.expect("node context");
        let at = check.line.at;
        // The parameters come first in both lists of locals, so each has one name.
        let names = names::locals(node.checked.iter().map(|local| local.name.as_str()));
        let tab = indent(depth);
        let mut inside = String::new();
        for &local in &check.reads {
            let ty = &self.bindings[local].ty;
            let repr =
                Repr::of(self.lowered.program, ty).filter(|_| whole(self.lowered.program, ty));
            let Some(repr) = repr else {
                let what = format!("an `expect` check of an input of the type `{ty}`");
                return self.missing(at, what);
            };
            let from = self.read(local, at);
            let _ = writeln!(
                inside,
                "{tab}    let {}: {} = {from};",
                names[local],
                repr.text()
            );
        }
        let mut condition = Writer::ordinary(self.lowered, self.names, self.module, &node.checked);
        condition.piece.text = condition.value(&check.holds, depth + 1);
        let mut made = condition.finish();
        if let Some(report) = made.reach.broken.take() {
            self.keep_report(report);
        }
        let holds = self.piece.expression(made);

        let open = check.reads.iter().copied();
        let open: Vec<_> = open.filter(|local| !required.contains(local)).collect();
        let admitted = if open.is_empty() {
            String::new()
        } else {
            format!("if {} ", self.valid(&open))
        };
        let message = format!("expect {}", check.line.written);
        let site = place(self.lowered, self.module, at);
        format!(
            "{tab}{admitted}{{\n{inside}{tab}    if !({holds}) {{ return Err(::hgl_engine::Fault::new({:?}, {site})\
             .with_message(&{message:?}).called_at(temp1.{CALLED})); }}\n{tab}}}\n",
            check.line.code
        )
    }
}

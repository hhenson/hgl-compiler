//! Writes an `if` and a `switch` over a connection (CTRL-2, CTRL-13, CTRL-15),
//! and what lowering makes of the statements after one. Part of the hgl-rust
//! transpiler.
//!
//! ```text
//! Selection --[Writer]--> wiring.if_else(.., |wiring| { .. }, |wiring| { .. })
//!                         wiring.switch(.., |cases| { cases.case(.., |wiring| { .. }); })
//!                         wiring.switch_in_order(.., |cases| { .. })
//! ```
//!
//! Each branch is a Rust closure that wires a graph of its own, as the graph around it is
//! built (FN-3). The engine calls it once. With `switch_in_order` it calls it up to what
//! follows the selection first, and then whole ([`in_order`], CTRL-5). In it `wiring` is the
//! branch's, and each connection that it takes has its name again, for the wire that `outer`
//! or `held` brought in. An ordinary value is captured as any value of a closure is.
//!
//! A result of a selection is a scalar, an enum, a nullable of one, a struct, a tuple, a
//! list of a fixed length, an `atomic` composite, a set of scalars, or a dictionary of
//! scalars or of composites. That of a struct leaves its branch as the wires of its fields
//! ([`Apart`]), since the engine has one form for whatever has parts, and is a
//! `StructWire` again after the selection. Several results are in `results`.

use std::fmt::Write as _;

use hgl_analyser::hir::LabelValue;
use hgl_analyser::{NamedKind, Type};
use hgl_diagnostics::Location;
use hgl_lower::choice::Block;
use hgl_lower::selection::{Branch, Form, Key, Output, Selection};

use super::structs::{holds_window, silent_wires, struct_of};
use super::{STR, Writer, composite_input, indent, keyword, scalar_type, single_type};
use crate::collections::{Entries, Keyed};
use crate::composites::{Shape, is_signal, nullable_scalar, port_type, together};
use crate::program::place;
use crate::windows::Window;

/// How a branch gives a struct: as the wires of its fields.
#[derive(Clone)]
pub(super) struct Apart {
    /// The struct that a null is given as, whose fields never tick (TIME-9).
    silent: String,
    /// The wires of the fields of `whole`.
    fields: String,
}

/// The Rust that makes `made` outside the graph's frame, in a box (RUN-4).
pub(super) fn stored(made: &str) -> String {
    format!("::hgl_engine::composite::stored(|| {made})")
}

/// FN-3, CTRL-5: whether the work of a later branch of `selection` can show beside what
/// follows it, which the first branch that goes on has a copy of. The engine then wires
/// each branch up to that first.
fn in_order(selection: &Selection) -> bool {
    let shared = selection.shared.as_ref();
    shared.is_some_and(|shared| shared.rehearsed)
}

/// The method of the engine for a `switch` whose closure adds its cases.
fn switch_method(selection: &Selection, results: &[Type]) -> &'static str {
    // CTRL-6: one with no label and no `default` has no closure that says what it
    // gives, and Rust has to be told.
    match (in_order(selection), results.is_empty()) {
        (false, false) => "switch",
        (false, true) => "switch::<_, ::hgl_engine::Wire<()>>",
        (true, false) => "switch_in_order",
        (true, true) => "switch_in_order::<_, ::hgl_engine::Wire<()>>",
    }
}

impl Writer<'_> {
    /// CTRL-2, CTRL-13, CTRL-15: `selection`, of whose branches the engine runs
    /// the one that the key selects. `ends` as for the statements around it.
    pub(super) fn selection(&mut self, selection: &Selection, depth: usize, ends: bool) -> String {
        let Some(results) = self.selected(selection) else {
            return String::new();
        };
        if results.len() > 1 {
            return self.several(selection, &results, depth);
        }
        let result = results.first();
        let key = self.operand(&selection.key, selection.key_at);
        let mut text = self.noted(depth);
        let apart = self.taken_apart(result, selection.at);
        let made = self.host(selection, &results, apart, &key, depth);
        let made = match result.filter(|ty| struct_of(ty).is_some()) {
            Some(ty) => {
                let whole = self.joined("whole", ty, selection.at);
                format!("{{ let whole = {made}; {whole} }}")
            }
            None => made,
        };
        let gives = selection.gives.first();
        let made = self.housed(gives, made);
        text.push_str(&self.placed(gives, false, &made, depth, ends));
        if !matches!(gives, Some(Output::Returned(_))) {
            text.push_str(&self.checked(depth));
        }
        text
    }

    /// How a graph inside this one gives a `result` that is a struct.
    pub(super) fn taken_apart(&mut self, result: Option<&Type>, at: Location) -> Option<Apart> {
        let ty = result.filter(|ty| struct_of(ty).is_some())?;
        Some(Apart {
            silent: self.silent_struct(ty, at),
            fields: self.apart("whole", ty),
        })
    }

    /// The call of the engine that wires `selection`, whose connection is `key`, with a
    /// closure for each branch. `apart` is what a branch makes of a struct that it returns.
    pub(super) fn host(
        &mut self,
        selection: &Selection,
        results: &[Type],
        apart: Option<Apart>,
        key: &str,
        depth: usize,
    ) -> String {
        // A failure in a branch leaves that branch's closure.
        let left = format!("return {};", self.nothing(results, selection.at));
        let abort = std::mem::replace(&mut self.abort, left);
        let apart = std::mem::replace(&mut self.apart, apart);
        self.around.push(selection.at);
        let (method, branches) = match selection.form {
            Form::If if in_order(selection) => self.ordered_branches(selection, results, depth),
            Form::If => self.condition_branches(selection, results, depth),
            Form::Switch => self.case_branches(selection, results, depth),
        };
        self.around.pop();
        self.abort = abort;
        self.apart = apart;
        self.piece.engine.insert("Place");
        format!(
            "wiring.{method}(const {{ &::hgl_engine::NodeDesc {{ name: {:?}, at: {} }} }}, {key}, {branches})",
            selection.form.keyword(),
            place(self.lowered, self.module, selection.at),
        )
    }

    /// FN-3, RUN-4. The connection `made` as what takes it has it: a local or a temporary
    /// of a tuple or a list has it in storage of its own.
    pub(super) fn housed(&self, gives: Option<&Output>, made: String) -> String {
        match gives {
            Some(Output::Var(local)) if self.boxed.contains(local) => stored(&made),
            Some(Output::Value { ty, .. }) if composite_input(ty) => {
                format!("&*{}", stored(&made))
            }
            _ => made,
        }
    }

    /// What a branch gives of the connection `made` of its result: for a struct, the
    /// wires of its fields. A null has fields that never tick.
    pub(super) fn leaves(&self, made: &str) -> String {
        match &self.apart {
            Some(Apart { silent, fields }) => {
                format!("{{ let whole = {made}.or_silent(|| {silent}); {fields} }}")
            }
            None => made.to_owned(),
        }
    }

    /// What a branch gives that has no value, for a selection whose results are of the
    /// types `results` (CTRL-3).
    pub(super) fn nothing(&mut self, results: &[Type], at: Location) -> String {
        let mut silent = |ty: &Type| match Shape::of(self.lowered.program, ty) {
            Some(shape) => silent_wires(&shape),
            None => self.silent(ty, at),
        };
        match results {
            [] => "wiring.replay::<()>(vec![])".to_owned(),
            [ty] => silent(ty),
            several => {
                let parts: Vec<_> = several.iter().map(silent).collect();
                together(parts.into_iter())
            }
        }
    }

    /// The types of what `selection` gives, in the order of [`Selection::gives`]. `None`
    /// for one that is not written, which is declined.
    fn selected(&mut self, selection: &Selection) -> Option<Vec<Type>> {
        let what = keyword(selection.form);
        let program = self.lowered.program;
        // What one wire carries and is published whole.
        let whole = |ty: &Type| {
            single_type(ty).is_some()
                || nullable_scalar(ty).is_some()
                || is_signal(ty)
                || (matches!(ty, Type::Atomic(_)) && port_type(program, ty).is_some())
        };
        // A window has no value to hold where a branch starts (CTRL-2), by itself or as a part.
        let gives = |ty: &Type| {
            !holds_window(program, ty)
                && (whole(ty)
                    || Keyed::of(ty).is_some()
                    || Entries::of(program, ty).is_some()
                    || Shape::of(program, ty).is_some())
        };
        let results: Vec<_> = selection
            .gives
            .iter()
            .map(|output| match output {
                Output::Var(local) => self.types[*local].clone(),
                Output::Returned(ty) | Output::Value { ty, .. } => ty.clone(),
            })
            .collect();
        let several = results.len() > 1;
        // The engine tells what changed in each of several results by its stamp alone. A
        // set or a dictionary among them would need its own change (TYPE-16).
        let apart = |ty: &Type| whole(ty) || Shape::of(program, ty).is_some();
        let result = match results.iter().find(|ty| !gives(ty)) {
            Some(ty) => Err(format!("{what} that gives a connection of `{ty}`")),
            None => match results.iter().find(|ty| several && !apart(ty)) {
                Some(ty) => Err(format!(
                    "{what} that gives more than one connection, one of them of `{ty}`"
                )),
                None => Ok(results),
            },
        };
        // Rust resolves the type of several results as it does that of a struct.
        let fits = |results: &[Type]| {
            let shapes = results.iter().map(|ty| {
                let shape = Shape::of(program, ty);
                shape.unwrap_or(Shape::Leaf("()"))
            });
            results.len() < 2 || Shape::fits(shapes)
        };
        let result = result.and_then(|results| {
            if fits(&results) {
                Ok(results)
            } else {
                Err(format!("{what} that gives so many connections"))
            }
        });
        let takes = |ty: &Type| {
            !holds_window(program, ty)
                && (struct_of(ty).is_some()
                    || gives(ty)
                    || (port_type(program, ty).is_some() && Window::of(program, ty).is_none()))
        };
        let taken = selection.captures.inputs.iter();
        let taken = taken
            .filter(|local| !self.captured.contains(*local))
            .map(|local| &self.types[*local])
            .chain(selection.fields.iter().map(|field| &field.ty))
            .find(|ty| !takes(ty));
        let selects = |ty: &Type| match ty {
            Type::Named { kind, .. } => *kind == NamedKind::Enum,
            ty => matches!(scalar_type(ty), Some("bool" | "i64" | STR)),
        };
        // CTRL-14, TIME-9a.1: a copy of what follows can know more of such a
        // struct than what all the branches have in common.
        let shared = selection.shared.as_ref();
        let settles = shared.is_some_and(|shared| !shared.settles.is_empty());
        let refused = match result {
            Err(refused) => refused,
            Ok(_) if !selects(&selection.key_ty) => {
                format!("{what} over a connection of `{}`", selection.key_ty)
            }
            Ok(_) if let Some(ty) = taken => {
                format!("{what} with a branch that takes a connection of `{ty}`")
            }
            Ok(_) if settles => {
                format!("{what} that chooses an abstract struct for what follows it")
            }
            Ok(results) => return Some(results),
        };
        self.decline(selection.at, refused);
        None
    }

    /// The method for an `if`, and its closures: one with no `else` has one.
    fn condition_branches(
        &mut self,
        selection: &Selection,
        results: &[Type],
        depth: usize,
    ) -> (&'static str, String) {
        let mut arms = [None, None];
        for branch in &selection.branches {
            let Key::Condition(holds) = branch.key else {
                unreachable!("an `if` has a branch for true and one for false");
            };
            // CTRL-3: an omitted branch does no work.
            if holds || !branch.idle() {
                let body = self.branch(selection, branch, results, depth);
                arms[usize::from(!holds)] = Some(body);
            }
        }
        match arms {
            [Some(yes), Some(no)] => ("if_else", format!("{yes}, {no}")),
            [yes, _] => ("if_then", yes.expect("the branch for true is written")),
        }
    }

    /// The same for an `if` whose branches are wired [`in_order`]: a case for each.
    fn ordered_branches(
        &mut self,
        selection: &Selection,
        results: &[Type],
        depth: usize,
    ) -> (&'static str, String) {
        let tab = indent(depth);
        let mut cases = String::from("|cases| {\n");
        for branch in &selection.branches {
            let Key::Condition(holds) = branch.key else {
                unreachable!("an `if` has a branch for true and one for false");
            };
            let body = self.branch(selection, branch, results, depth + 1);
            let _ = writeln!(cases, "{tab}    cases.case({holds}, {body});");
        }
        let _ = write!(cases, "{tab}}}");
        (switch_method(selection, results), cases)
    }

    /// The method for a `switch`, and the closure that adds its cases.
    fn case_branches(
        &mut self,
        selection: &Selection,
        results: &[Type],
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
                Key::Label(_, Some(LabelValue::Member(index))) => {
                    format!("case({}, ", self.member_of(&selection.key_ty, *index))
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
            let body = self.branch(selection, branch, results, depth + 1);
            let _ = writeln!(cases, "{tab}    cases.{label}{body});");
        }
        let _ = write!(cases, "{tab}}}");
        (switch_method(selection, results), cases)
    }

    /// The closure that wires `branch`, whose text goes on at `depth`.
    fn branch(
        &mut self,
        selection: &Selection,
        branch: &Branch,
        results: &[Type],
        depth: usize,
    ) -> String {
        let tab = indent(depth + 1);
        let captures = &selection.captures;
        let held = self.held.clone();
        let mut text = String::from("|wiring| {\n");
        // CTRL-7: bound whole, and all of them in each branch (TIME-2).
        for &local in &captures.inputs {
            if self.captured.contains(&local) {
                text.push_str(&self.brought_capture(selection, local, &tab));
                continue;
            }
            let name = &self.locals[local];
            // CTRL-14: a `var` can get another value first. Only wiring knows on
            // which path, so the engine is told of each read.
            let (mutable, take) = if self.vars[local] {
                self.held.insert(local);
                ("mut ", "held")
            } else {
                ("", "outer")
            };
            let from = if self.whole(local) {
                format!("wiring.{take}_whole({})", self.reference(local))
            } else {
                format!("wiring.{take}({name})")
            };
            // The branch has it as the graph around it does: a parameter by reference,
            // another tuple or list in a box.
            let from = if self.boxed.contains(&local) {
                stored(&from)
            } else if self.borrowed.contains(&local) {
                format!("&*{}", stored(&from))
            } else {
                from
            };
            let _ = writeln!(text, "{tab}let {mutable}{name} = {from};");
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
            // What it returns is of the graph's result, and not of the selection's.
            let apart = self.apart.take();
            let _ = writeln!(text, "{tab}let _ = (|| {{");
            text.push_str(&self.statements(wiring, depth + 2, discarded.result.is_some()));
            let _ = writeln!(text, "{tab}}})();");
            self.abort = abort;
            self.apart = apart;
            text.push_str(&self.checked(depth + 1));
        }
        text.push_str(&self.statements(body, depth + 1, returns));
        if !returns {
            let given = match branch.sources.as_slice() {
                [source] => {
                    let source = self.operand(source, selection.at);
                    self.leaves(&source)
                }
                sources if sources.len() > 1 => self.parted(sources, results, selection.at),
                _ => self.nothing(results, selection.at),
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
            let read = if self.whole(local) {
                format!("reads_whole({})", self.reference(local))
            } else {
                format!("reads({name})")
            };
            format!("{}wiring.{read};\n", indent(depth))
        });
        lines.collect()
    }

    /// A reference to the connection `local`, in whichever form the graph has it.
    fn reference(&self, local: usize) -> String {
        let name = &self.locals[local];
        if self.boxed.contains(&local) || self.borrowed.contains(&local) {
            format!("&*{name}")
        } else {
            format!("&{name}")
        }
    }

    /// Whether the connection `local` can be one of each part (TYPE-5).
    fn whole(&self, local: usize) -> bool {
        let ty = &self.types[local];
        struct_of(ty).is_some() || Shape::of(self.lowered.program, ty).is_some()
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

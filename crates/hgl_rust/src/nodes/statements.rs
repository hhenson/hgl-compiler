//! Rust for the statements of lowered value functions, ordinary assertions and node
//! hooks: each block in its order, with the blocks inside it. The expressions in them
//! are in `values`.

use std::collections::HashSet;
use std::fmt::Write as _;

use hgl_analyser::Type;
use hgl_analyser::hir::LocalId;
use hgl_lower::code::{
    Append, Block, Change, Collection, Effect, Otherwise, Over, StatementKind, ValueKind,
};
use hgl_lower::nodes::Role;
use hgl_lower::reasons::Reason;

use crate::composites::Shape;
use crate::graphs::refused;
use crate::program::place;

use super::repr::Repr;
use super::{CLEARED, Writer, indent};

/// A statement that lowering gives as the typed tree alone.
const TYPED_STATEMENT: Reason = Reason {
    name: "TYPED_STATEMENT",
    text: "a `Typed` statement",
    rule: None,
    issue: None,
    untracked: Some("it stands for every statement that lowering has not moved"),
};

impl Writer<'_> {
    /// EXPR-18. Decide the representation at declaration time. Expression
    /// blocks start a separate scan, so an append there cannot change the
    /// representation of a variable already declared outside it.
    pub(super) fn block(&mut self, block: &Block, depth: usize) -> String {
        let mut appended = HashSet::new();
        // TST-3. Nested assertions use a separate writer. Both writers
        // must agree on the shared locals' ordinary Str representation.
        if !self.testing {
            append_targets(block, &mut appended);
        }
        self.statements(block, depth, &appended)
    }

    /// CTRL-5. Preserve statement order, including Publish followed by Leave.
    fn statements(&mut self, block: &Block, depth: usize, appended: &HashSet<LocalId>) -> String {
        let mut text = String::new();
        let tab = indent(depth);
        for statement in &block.statements {
            // A `var` and a loop of a hook are typed, with what they do beside them.
            match statement.action() {
                // ERR-14, TYPE-11. The name of a part that is a window holds its view.
                StatementKind::Let { local, value, .. } if self.held_window(*local).is_some() => {
                    let of = value.part();
                    // A later write would change what a part of the result holds.
                    let of = of.filter(|of| self.bindings[of.root].role == Role::Input);
                    match of.and_then(|of| self.part_place(of, value.at, depth)) {
                        Some(view) => {
                            let _ = writeln!(text, "{tab}let {} = {view};", self.locals[*local]);
                        }
                        None => self.decline(statement.at, "a name for this window"),
                    }
                }
                StatementKind::Let { local, value, .. } => {
                    // EXPR-3, FN-13. Bind an owned snapshot.
                    let ty = &self.bindings[*local].ty;
                    if let Some((repr, ty)) = self.local_form(ty) {
                        let from = self.fitted(value, repr.as_ref(), depth);
                        let name = &self.locals[*local];
                        let _ = writeln!(text, "{tab}let {name}: {ty} = {from};");
                    } else if value.format().is_some() {
                        self.decline(value.at, "a formatter with `Call.text`");
                    } else {
                        self.decline(statement.at, format_args!("the local type `{ty}`"));
                    }
                }
                StatementKind::If(choice) => {
                    // CTRL-10. Branches keep their own scopes.
                    let cond = self.value(&choice.cond, depth);
                    let then = self.statements(&choice.then, depth + 1, appended);
                    let _ = write!(text, "{tab}if {cond} {{\n{then}{tab}}}");
                    if let Some(otherwise) = &choice.otherwise {
                        let other = self.statements(otherwise, depth + 1, appended);
                        let _ = write!(text, " else {{\n{other}{tab}}}");
                    }
                    text.push('\n');
                }
                // TIME-7, TYPE-11. Only an input passed on, or a part of one, has the type of
                // a window. One that is written to a part of the result is in `entries`.
                StatementKind::Publish {
                    to,
                    change: Change::Whole(value),
                } if to.path.is_empty() && matches!(value.ty, Type::RollingWindow { .. }) => {
                    // A departure, or a wake by another input, brings no arrival.
                    let Some(view) = self.window_view(value, depth) else {
                        self.decline(statement.at, "a part that is a window, passed on");
                        continue;
                    };
                    let publish = self.whole_write();
                    let _ = writeln!(
                        text,
                        "{tab}if let Some(temp2) = {view}.arrival().cloned() {{ temp0.{publish}; }}"
                    );
                }
                StatementKind::Publish {
                    to,
                    change: Change::Whole(value),
                } if let Some(keyed) = self.publishes_keyed() => {
                    let written = self.publish_keyed(keyed, (to, value), statement.at, depth);
                    text.push_str(&written);
                }
                StatementKind::Publish {
                    to,
                    change: Change::Whole(value),
                } if let Some(entries) = self.publishes_entries() => {
                    let written = self.publish_entries(&entries, (to, value), statement.at, depth);
                    text.push_str(&written);
                }
                StatementKind::Publish {
                    to,
                    change: Change::Whole(value),
                } if let Some(shape) = self.edited() => {
                    let edit = self.edit(&shape, &to.path, Some(value), statement.at, depth);
                    let _ = writeln!(text, "{tab}{edit}");
                }
                StatementKind::Publish {
                    to,
                    change: Change::Whole(value),
                } if let Some(keyed) = self.gives_null_keyed() => {
                    let to = (to, value);
                    let written = self.publish_null_keyed(keyed, to, statement.at, depth);
                    text.push_str(&written);
                }
                StatementKind::Publish {
                    to,
                    change: Change::Whole(value),
                } if let Some(shape) = self.gives_null_shape() => {
                    let to = (to, value);
                    let written = self.publish_null_shape(&shape, to, statement.at, depth);
                    text.push_str(&written);
                }
                StatementKind::Publish { to, .. } if !to.path.is_empty() => {
                    self.decline(statement.at, "a write of this part of the result");
                }
                StatementKind::Publish {
                    to: _,
                    change: Change::Whole(value),
                } => {
                    // TIME-7. The whole value is evaluated before it is written.
                    let expected = if self.publishes_parts() {
                        Some(Repr::Composite)
                    } else {
                        match self
                            .node
                            .and_then(|node| node.output.as_ref())
                            .map(|out| &out.ty)
                        {
                            Some(Type::RollingWindow { value, .. }) => self.repr(value),
                            // TYPE-14. Fit both a present value and a bare null.
                            Some(ty @ Type::Nullable(_)) => self.repr(ty),
                            _ => None,
                        }
                    };
                    let written = self.fitted(value, expected.as_ref(), depth);
                    let value = self.written(value, written);
                    let publish = self.whole_write();
                    // Finish the expression before borrowing the output for
                    // the write. A branch can publish and leave from inside it.
                    let _ = writeln!(text, "{tab}let temp2 = {value};");
                    if self.clears {
                        // END-4. It fails at the write, once the value is evaluated.
                        let at = place(self.lowered, self.module, statement.at);
                        let _ = writeln!(
                            text,
                            "{tab}if {CLEARED}.get() {{ return Err(::hgl_engine::Fault::new(\"value.write_after_invalidate\", {at})); }}"
                        );
                    }
                    let _ = writeln!(text, "{tab}temp0.{publish};");
                }
                StatementKind::Designate {
                    local,
                    path,
                    leaves,
                } => {
                    let named = self.designate((*local, path), *leaves, statement.at, depth);
                    text.push_str(&named);
                }
                StatementKind::Leave => {
                    // FN-7. A bare return and a publishing return both leave.
                    let _ = writeln!(text, "{tab}return {};", self.leaves);
                }
                StatementKind::Give(value) => {
                    let result = self.result.and_then(|ty| self.repr(ty));
                    let value = value.as_ref().map_or_else(
                        || "()".into(),
                        |value| self.fitted(value, result.as_ref(), depth),
                    );
                    let _ = writeln!(text, "{tab}return Ok({value});");
                }
                StatementKind::Var { local, value } => {
                    let ty = &self.bindings[*local].ty;
                    let Some((repr, ty)) = self.local_form(ty) else {
                        self.decline(statement.at, format_args!("a variable of the type `{ty}`"));
                        continue;
                    };
                    // EXPR-18. Keep mutable text in one allocation across appends.
                    if ty == crate::graphs::STR && appended.contains(local) {
                        self.buffers.insert(*local);
                        let init = value.as_ref().map_or_else(String::new, |value| {
                            format!(
                                " = ({}).to_string()",
                                self.fitted(value, repr.as_ref(), depth)
                            )
                        });
                        let _ = writeln!(
                            text,
                            "{tab}let mut {}: ::std::string::String{init};",
                            self.locals[*local]
                        );
                        continue;
                    }
                    let init = match value {
                        Some(v) => format!(" = {}", self.fitted(v, repr.as_ref(), depth)),
                        None if matches!(repr, Some(Repr::Optional(_))) => " = None".to_owned(),
                        // The analyser finds a read before the first assignment. Rust
                        // refuses that assignment in the closure of a `raises`.
                        None if self.testing && !matches!(repr, Some(Repr::Delta(_))) => {
                            " = ::std::default::Default::default()".to_owned()
                        }
                        None => String::new(),
                    };
                    let _ = writeln!(text, "{tab}let mut {}: {ty}{init};", self.locals[*local]);
                }
                StatementKind::Set { local, value }
                | StatementKind::Do {
                    value,
                    effect: Effect::Store(local),
                } => {
                    let form = self.local_form(&self.bindings[*local].ty);
                    let repr = form.and_then(|(repr, _)| repr);
                    let mut from = self.fitted(value, repr.as_ref(), depth);
                    if self.buffers.contains(local) {
                        from = format!("({from}).to_string()");
                    }
                    let _ = writeln!(text, "{tab}{} = {from};", self.name(*local));
                }
                StatementKind::SetPart {
                    local,
                    path,
                    value,
                    updates,
                } => {
                    let to = (*local, path.as_slice(), *updates);
                    let set = self.set_part(to, value, statement.at, depth);
                    text.push_str(&set);
                }
                // CTRL-5. A block that stands as a statement keeps its own scope.
                StatementKind::Do { value, .. }
                    if let ValueKind::Do(block, None, _) = &value.kind =>
                {
                    let inside = self.statements(block, depth + 1, appended);
                    let _ = writeln!(text, "{tab}{{\n{inside}{tab}}}");
                }
                StatementKind::Do { value, .. } => {
                    let _ = writeln!(text, "{tab}let _ = {};", self.value(value, depth));
                }
                StatementKind::Append {
                    local,
                    kind: Append::Text,
                    parts,
                } => {
                    let _ = writeln!(
                        text,
                        "{tab}{{ let mut temp0 = ::std::string::String::new();"
                    );
                    for part in parts {
                        let _ =
                            writeln!(text, "{tab}temp0.push_str(&({}));", self.value(part, depth));
                    }
                    let name = self.name(*local);
                    if self.buffers.contains(local) {
                        let _ = writeln!(text, "{tab}{name}.push_str(&temp0); }}");
                        continue;
                    }
                    let _ = writeln!(
                        text,
                        "{tab}{name} = ::hgl_engine::types::Str::from([&*{name}, &temp0].concat()); }}"
                    );
                }
                StatementKind::Append {
                    local,
                    kind: Append::Bytes(nullable),
                    parts,
                } => {
                    // EXPR-18. The receiver check follows evaluation of the operand.
                    let more = self.value(&parts[0], depth);
                    let mut destination = self.name(*local);
                    if let Some(site) = nullable {
                        destination =
                            self.take(format!("{destination}.as_mut()"), "value.null", *site);
                    }
                    let _ = writeln!(
                        text,
                        "{tab}{{ let temp0 = {more}; {destination}.extend(temp0); }}"
                    );
                }
                StatementKind::While { cond, body, .. } => {
                    let cond = self.value(cond, depth);
                    let pass = self.statements(body, depth + 1, appended);
                    let _ = writeln!(text, "{tab}while ({cond}) {{\n{pass}{tab}}}");
                }
                StatementKind::For {
                    binds,
                    over: Over::Range { from, to },
                    body,
                } if binds.len() == 1 => {
                    let lo = self.value(from, depth);
                    let hi = self.value(to, depth);
                    let pass = self.statements(body, depth + 1, appended);
                    let _ = writeln!(
                        text,
                        "{tab}for {} in ({lo})..({hi}) {{\n{pass}{tab}}}",
                        self.locals[binds[0].0]
                    );
                }
                StatementKind::For {
                    binds,
                    over: Over::Values { value, .. },
                    body,
                } => {
                    // CTRL-17. No statement changes an input, so its parts are read
                    // one by one.
                    if let [(local, _)] = binds.as_slice() {
                        let name = self.locals[*local].clone();
                        if let Some(head) = self.each_part(value, &name, &tab) {
                            let pass = self.statements(body, depth + 1, appended);
                            let _ = writeln!(text, "{head}{pass}{tab}}}");
                            continue;
                        }
                    }
                    // CTRL-17. Read one snapshot even if the body changes the source.
                    let sequence = match self.looped(value) {
                        Some(entries) => entries,
                        None => self.value(value, depth),
                    };
                    // A list of scalars has another form in an entry than in a local.
                    let mut first = String::new();
                    let entries = self.entries(&value.ty);
                    let pattern = match (self.repr(&value.ty), binds.as_slice()) {
                        (None, [(key, _), (held, _)]) if let Some(entries) = &entries => {
                            let held_name = &self.locals[*held];
                            if matches!(entries.shape, Shape::List(..))
                                && self.repr(&self.bindings[*held].ty).is_some()
                            {
                                first =
                                    format!("{tab}    let {held_name} = {held_name}.0.to_vec();\n");
                            }
                            format!("({}, {held_name})", self.locals[*key])
                        }
                        (Some(Repr::Elements(_) | Repr::Members(_)), [(local, _)]) => {
                            self.locals[*local].clone()
                        }
                        (Some(Repr::Entries(..)), [(key, _), (value, _)]) => {
                            format!("({}, {})", self.locals[*key], self.locals[*value])
                        }
                        _ => {
                            self.decline(statement.at, "an unsupported collection loop binding");
                            continue;
                        }
                    };
                    let pass = self.statements(body, depth + 1, appended);
                    let _ = writeln!(
                        text,
                        "{tab}for {pattern} in ({sequence}) {{\n{first}{pass}{tab}}}"
                    );
                }
                StatementKind::For { .. } => {
                    self.decline(statement.at, "a range without one binding")
                }
                StatementKind::Switch {
                    reserve,
                    on,
                    cases,
                    otherwise,
                } => {
                    text.push_str(&self.statements(reserve, depth, appended));
                    let selector = self.value(on, depth);
                    let _ = writeln!(text, "{tab}match {selector} {{");
                    for (label, arm) in cases {
                        let label = self.value(label, depth);
                        let arm = self.statements(arm, depth + 2, appended);
                        // `temp0` is the output of a node, which an arm can write.
                        let _ = writeln!(
                            text,
                            "{tab}    temp1 if temp1 == {label} => {{\n{arm}{tab}    }}"
                        );
                    }
                    let other = match otherwise {
                        Otherwise::Default(arm) => self.statements(arm, depth + 2, appended),
                        Otherwise::Covered => "unreachable!()".into(),
                        Otherwise::Unmatched => {
                            let at = place(self.lowered, self.module, statement.at);
                            let into = if self.testing { ".into()" } else { "" };
                            format!(
                                "return Err(::hgl_engine::Fault::new(\"switch.unmatched\", {at}){into});"
                            )
                        }
                    };
                    let _ = writeln!(text, "{tab}    _ => {{ {other} }}\n{tab}}}");
                }
                StatementKind::Typed(source) => match self.nested.as_mut() {
                    Some(nested) => text.push_str(&(**nested)(source, depth)),
                    None => self.keep_report(refused(statement.at, &TYPED_STATEMENT, None)),
                },
            }
        }
        text
    }

    /// TYPE-11, END-5. The call that gives the output the whole value `temp2`. In a
    /// window of a tick count it arrives.
    fn whole_write(&self) -> &'static str {
        if self.inline_time {
            "update_window(Some(temp2), &mut self.temp6)"
        } else if self.arrives {
            "arrive(temp2)"
        } else {
            "write(temp2)"
        }
    }
}

/// Visits each lowered statement of `block` once, and of the blocks in it: those of loops,
/// branches, switches and blocks that stand as statements. Where a statement has a plan, it
/// is the plan that is visited. A block inside another value is not.
fn each_statement(block: &Block, visit: &mut impl FnMut(&StatementKind)) {
    for statement in &block.statements {
        let kind = statement.action();
        visit(kind);
        match kind {
            StatementKind::For { body, .. } | StatementKind::While { body, .. } => {
                each_statement(body, visit);
            }
            StatementKind::Do { value, .. } => {
                if let ValueKind::Do(inside, None, _) = &value.kind {
                    each_statement(inside, visit);
                }
            }
            StatementKind::If(choice) => {
                each_statement(&choice.then, visit);
                if let Some(other) = &choice.otherwise {
                    each_statement(other, visit);
                }
            }
            StatementKind::Switch {
                reserve,
                cases,
                otherwise,
                ..
            } => {
                each_statement(reserve, visit);
                for (_, arm) in cases {
                    each_statement(arm, visit);
                }
                if let Otherwise::Default(arm) = otherwise {
                    each_statement(arm, visit);
                }
            }
            _ => {}
        }
    }
}

/// END-4. Whether a statement of `block`, or of a block in it, is an `invalidate(out)`.
/// One inside a value is not looked for: where no other stands beside it, the writer
/// then refuses it.
pub(super) fn clears_whole(block: &Block) -> bool {
    let mut clears = false;
    each_statement(block, &mut |kind| {
        clears |= matches!(
            kind,
            StatementKind::Do { value, .. }
                if matches!(value.collection(), Some(Collection::Invalidate(None)))
        );
    });
    clears
}

/// EXPR-18. A loop or conditional may append to a variable of its enclosing
/// block. Planned hook actions count too.
fn append_targets(block: &Block, targets: &mut HashSet<LocalId>) {
    each_statement(block, &mut |kind| {
        if let StatementKind::Append {
            local,
            kind: Append::Text,
            ..
        } = kind
        {
            targets.insert(*local);
        }
    });
}

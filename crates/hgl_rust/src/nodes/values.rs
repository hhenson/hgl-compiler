//! Rust for lowered value functions, ordinary assertions and node hooks.
//! Each translated expression evaluates its operands where the IR puts them,
//! including reads inside short-circuiting conditions and branch blocks.

use std::collections::HashSet;
use std::fmt::Write as _;

use hgl_analyser::hir::{EndpointOperation, LocalId, Value as Literal};
use hgl_analyser::{Detail, PartEqualities, Scalar, Type};
use hgl_diagnostics::Location;
use hgl_lower::code::{
    Append, Block, Call, Change, Collection, Constant, Effect, Flow, Function, Hold, Otherwise,
    Over, Pass, Raises, Source, StatementKind, Taken, Target, Tested, Value, ValueKind,
};
use hgl_lower::nodes::Role;

use crate::collections::PATH;
use crate::composites::{OUTCOME, Shape, failure_type};
use crate::graphs::MEMBER;
use crate::natives::{self, Native};
use crate::program::place;

use super::capabilities::Capability;
use super::repr::Repr;
use super::{CLEARED, Writer, indent};

/// Why [`Writer::selected`] gives no call.
pub(super) enum Uncalled {
    /// The function is not lowered. The caller declines.
    Unlowered,
    /// It does not take what the call gives it. The caller declines.
    Unfit,
    /// `may_call` has declined the call already.
    Declined,
}

impl<'a> Writer<'a> {
    /// The form of an ordinary value of `ty`, where it has one. In a node, a composite and
    /// a dictionary of some have the engine's form instead where that is another: they hold
    /// a fixed list, which is a `Vec` in other value code. What holds such a value and has no
    /// form of the engine's, a list of them say, has none: a local and its element would be of
    /// two Rust types.
    pub(super) fn repr(&self, ty: &Type) -> Option<Repr> {
        let repr = Repr::of(self.lowered.program, ty)?;
        if self.node.is_none()
            // ERR-2, ERR-4. A connection carries these as an ordinary value has them.
            || matches!(repr, Repr::Checked(_) | Repr::Error)
            || matches!(&repr, Repr::Elements(of) | Repr::Members(of) if matches!(**of, Repr::Scalar(_)))
        {
            return Some(repr);
        }
        let engines = match self.shape(ty) {
            Some(shape) => Some(shape.value()),
            None => self.entries(ty).map(|entries| entries.value()),
        };
        let formed = match engines {
            Some(engines) => engines == repr.text(),
            None => {
                let parts = self.lowered.program.equality_parts(ty);
                parts.iter().all(|part| self.repr(part).is_some())
            }
        };
        formed.then_some(repr)
    }

    /// What is expected of the value of a local of the type `ty`, and the Rust type of
    /// that. The engine's form of a composite, or of a dictionary of some, stands in a node
    /// alone, where lowering plans what is read of it. A dictionary has no other form to
    /// expect.
    pub(super) fn local_form(&self, ty: &Type) -> Option<(Option<Repr>, String)> {
        if let Some(repr) = self.repr(ty) {
            let text = repr.text();
            return Some((Some(repr), text));
        }
        self.node?;
        if let Some(shape) = self.shape(ty) {
            return Some((Some(Repr::Composite), shape.value()));
        }
        Some((None, self.entries(ty)?.value()))
    }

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
            match statement.plan.as_deref().unwrap_or(&statement.kind) {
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
                // TIME-7, TYPE-11. Only an input passed on has the type of a window.
                StatementKind::Publish {
                    change: Change::Whole(value),
                    ..
                } if matches!(value.ty, Type::RollingWindow { .. }) => {
                    self.decline(statement.at, "a window that is passed on");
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
                    // TYPE-11, END-5. A value given to a window of a tick count
                    // arrives there.
                    let publish = if self.inline_time {
                        "update_window(Some(temp2), &mut self.temp6)"
                    } else if self.arrives {
                        "arrive(temp2)"
                    } else {
                        "write(temp2)"
                    };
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
                    None => self.decline(statement.at, "a `Typed` statement"),
                },
            }
        }
        text
    }

    /// A value using Rust's evaluation order and short-circuiting forms.
    pub(super) fn value(&mut self, value: &Value, depth: usize) -> String {
        self.fitted(value, None, depth)
    }

    /// TYPE-14, ERR-15. Propagate the expected representation into an
    /// untyped null or branch, and wrap a present scalar where required.
    pub(super) fn fitted(
        &mut self,
        value: &Value,
        expected: Option<&Repr>,
        depth: usize,
    ) -> String {
        use ValueKind as K;
        let at = value.at;
        let intrinsic = self.repr(&value.ty);
        let intrinsic = intrinsic.as_ref();
        let composite = matches!(expected, Some(Repr::Composite));
        if composite && !self.composes(value) {
            let what = format!("this value of the type `{}`", value.ty);
            return self.missing(at, what);
        }
        let repr = if composite {
            expected
        } else {
            intrinsic.or(expected)
        };
        let rust = match &value.kind {
            _ if let Some(made) = self.of_run(value, depth) => made,
            K::Literal(Constant::PlacedNull) => self.literal(&Literal::Null, repr, at),
            K::Literal(Constant::Written(literal)) => {
                let written = self.literal(literal, repr, at);
                // GEN-8, TYPE-14. The literal already carries its optional place.
                if matches!(intrinsic, Some(Repr::Optional(_))) && !matches!(literal, Literal::Null)
                {
                    format!("Some({written})")
                } else {
                    written
                }
            }
            K::Literal(Constant::Member(module, declaration, index))
                if Some(*module) == self.names.core
                    && self.lowered.program.modules[*module].declarations[*declaration].name
                        == "CmpResult" =>
            {
                crate::graphs::comparison_member(*index)
            }
            K::Literal(Constant::Member(module, declaration, member)) => {
                let of = (*module, *declaration);
                crate::graphs::enum_member(self.lowered.program, of, *member)
            }
            K::Literal(Constant::Named(module, declaration)) => {
                match Constant::literal(self.lowered.program, *module, *declaration) {
                    None => self.constant((*module, *declaration), at, false),
                    Some(literal) => {
                        let written = self.literal(literal, repr, at);
                        if matches!(repr, Some(Repr::Optional(_)))
                            && !matches!(literal, Literal::Null)
                        {
                            format!("Some({written})")
                        } else {
                            written
                        }
                    }
                }
            }
            K::Read(local) if composite => self.whole(*local, at),
            K::Read(local) => {
                let read = self.read(*local, at);
                // ERR-12. A read that a test proved present has the payload's type.
                let declared = &self.bindings[*local].ty;
                if matches!(declared, Type::Nullable(_))
                    && intrinsic.is_some_and(|read| !matches!(read, Repr::Optional(_)))
                {
                    self.take(read, "value.null", at)
                } else {
                    read
                }
            }
            K::Proved(local) => {
                // ERR-12. Lowering records which read uses the refined binding.
                let read = self.read(*local, at);
                self.take(read, "value.null", at)
            }
            K::Ask(operation, inputs) => self.ask(*operation, inputs.as_deref(), at),
            K::Convert(_) if matches!(value.ty, Type::Result { .. }) => {
                self.missing(at, "a result or child payload")
            }
            // TYPE-8. A boxed nullable has no scalar representation here.
            K::Convert(_) if value.ty == Type::Scalar(Scalar::Any) => {
                self.missing(at, "a boxed nullable")
            }
            K::Convert(_) if matches!(value.ty, Type::Nullable(_)) && intrinsic.is_none() => {
                self.missing(at, "a nullable with an unsupported payload type")
            }
            K::Convert(of) => self.converted(of, value, depth),
            K::Take(Taken::Nullable, of) => {
                // ERR-12. The operand carries the optional type, even if it folded to null.
                let read = self.value(of, depth);
                self.take_present(read, at)
            }
            K::TestNull(of, equal, tested) => self.test_null(of, *equal, *tested, depth),
            K::Not(of) => format!("!({})", self.value(of, depth)),
            K::And(a, b) => {
                // EXPR-6. Keep the right operand under Rust's short circuit.
                format!("({} && {})", self.value(a, depth), self.value(b, depth))
            }
            K::Or(a, b) => {
                // EXPR-6. Parentheses keep a disjunction together inside a guard.
                format!("({} || {})", self.value(a, depth), self.value(b, depth))
            }
            K::If(arms, _) => {
                // CTRL-10. Only the selected arm is evaluated.
                let cond = self.value(&arms.cond, depth);
                let then = self.fitted(&arms.then, repr, depth);
                let other = match &arms.otherwise {
                    Some(arm) => self.fitted(arm, repr, depth),
                    None => self.literal(&Literal::Null, repr, at),
                };
                format!("(if {cond} {{ {then} }} else {{ {other} }})")
            }
            K::Do(block, tail, flow) => {
                let statements = self.block(block, depth + 1);
                let tab = indent(depth + 1);
                let tail = tail
                    .as_ref()
                    .map(|tail| {
                        if matches!(flow, Flow::Returning(_)) && block.leaves() {
                            let tail = self.value(tail, depth + 1);
                            format!("{tab}let _ = {tail};\n")
                        } else {
                            let tail = self.fitted(tail, repr, depth + 1);
                            format!("{tab}{tail}\n")
                        }
                    })
                    .unwrap_or_default();
                format!("{{\n{statements}{tail}{}}}", indent(depth))
            }
            K::Call(call) => self.call(call, value, depth),
            K::Format(Ok(plan)) => self.format(plan, at, depth),
            K::Typed(_) if let Some(op) = value.result_op.as_ref() => {
                self.result_op(op, value, depth)
            }
            K::Take(taken, of) if matches!(self.repr(&of.ty), Some(Repr::Checked(_))) => {
                self.take_result(*taken, of, at, depth)
            }
            K::OrNull(of) if matches!(self.repr(&of.ty), Some(Repr::Checked(_))) => {
                format!("({}).or_null()", self.value(of, depth))
            }
            K::Typed(_) | K::Element(_)
                if self.updated.as_ref().is_some_and(|part| part.at == at) =>
            {
                self.updated_part()
            }
            K::Element(of) => self.element(of, value, depth),
            K::Typed(_)
                if let Some(of) = &value.part
                    && (value.member.is_none() || self.through_engine(of)) =>
            {
                self.part(of, value, composite, depth)
            }
            K::Typed(_) if let Some(of) = &value.collection => self.collection(of, value, depth),
            K::Typed(_) if let Some(of) = &value.member => self.member(of, value, depth),
            K::Typed(_) if let Some(of) = &value.compare => self.compare(of, value, depth),
            K::Typed(_) if let Some(make) = &value.make => {
                if composite {
                    self.make(make, value, depth)
                } else {
                    self.make_value(make, value, depth)
                }
            }
            K::Format(Err(_)) => self.missing(at, "a formatter with `Call.text`"),
            K::Typed(_) => self.missing(at, "a `Typed` expression"),
            K::Take(..) | K::OrNull(_) => self.missing(at, "a result or child payload"),
        };
        let (Some(expected), Some(given)) = (expected, intrinsic) else {
            return rust;
        };
        match (expected, given) {
            _ if composite || expected == given => rust,
            // EXPR-5, NUM-1. The numeric conversion widens to f64.
            _ if widens(given, expected) => format!("({rust} as f64)"),
            // TYPE-14. A T is a value where a `T?` is expected.
            (Repr::Optional(payload), _) if **payload == *given => format!("Some({rust})"),
            (Repr::Optional(payload), _) if widens(given, payload) => {
                format!("Some({rust} as f64)")
            }
            _ => self.missing(
                at,
                format_args!(
                    "a value of the type `{}` where another is expected",
                    value.ty
                ),
            ),
        }
    }

    /// GEN-6d, EXPR-5, NUM-1, TYPE-14. The value `of` as one of the type of `value`: an
    /// i64 as an f64, and a T as a `T?`.
    fn converted(&mut self, of: &Value, value: &Value, depth: usize) -> String {
        let (from, to) = (self.repr(&of.ty), self.repr(&value.ty));
        let Some(to) = to else {
            let what = format!("a conversion to the type `{}`", value.ty);
            return self.missing(value.at, what);
        };
        // An untyped null takes the type of its place.
        let Some(from) = from else {
            return self.fitted(of, Some(&to), depth);
        };
        if let (Repr::Optional(held), Repr::Optional(wanted)) = (&from, &to)
            && widens(held, wanted)
        {
            let held = self.value(of, depth);
            return format!("({held}).map(|temp3| temp3 as f64)");
        }
        self.fitted(of, Some(&to), depth)
    }

    /// UNIT-13. The value of the computed constant `id`, which its function works out
    /// where it is first read and keeps.
    pub(super) fn constant(&mut self, id: (usize, usize), at: Location, borrow: bool) -> String {
        let constants = &self.lowered.constants;
        let written = constants.get(id, None).and_then(|of| of.result.as_ref());
        if written.is_none_or(|ty| self.repr(ty).is_none()) {
            return self.missing(at, "a computed named constant");
        }
        self.piece.uses((id.0, id.1, None), at, self.names.core);
        let path = self.names.path(self.module, id, None);
        if !borrow && matches!(written, Some(Type::List { .. })) {
            format!("{path}()?.clone()")
        } else {
            format!("{path}()?")
        }
    }

    /// NATIVE-7, ERR-17.3. Choose the same operation body as a lifted call
    /// and attach an escaping failure to this operation's source location.
    fn call(&mut self, call: &Call, value: &Value, depth: usize) -> String {
        let at = call.site;
        let program = self.lowered.program;
        let (module, declaration) = match &call.target {
            Ok(Target::Anonymous(_)) => return self.missing(at, "a `Target::Anonymous` call"),
            Err(open) => return self.missing(at, format_args!("an unresolved call ({open:?})")),
            _ => call.declaration.expect("a resolved named call"),
        };
        let declared = &program.modules[module].declarations[declaration];
        let name = &declared.name;
        let Detail::Callable(signature) = &program.modules[module].details[declaration] else {
            unreachable!("a resolved call has a signature");
        };
        if call.stop.is_none()
            && let Ok(Target::Operation(id)) = call.target
            && let Some(mutation) = natives::mutation(id)
        {
            return self.change_place(call, mutation, name, depth);
        }
        for argument in &call.arguments {
            let form = match argument.pass {
                Pass::Place { .. } => "Pass::Place",
                Pass::CopyBack => "Pass::CopyBack",
                Pass::Endpoint(_) => "Pass::Endpoint",
                // TYPE-10. In a local a fixed list has the form of any other.
                Pass::Entries if !self.entries_of_local(&argument.value) => "Pass::Entries",
                _ => continue,
            };
            return self.missing(at, format_args!("`{form}` in a call of `{name}`"));
        }
        if let Some((_, _, stop)) = &call.stop {
            return self.missing(at, format_args!("the call of `{name}` ({stop:?})"));
        }
        if let Ok(Target::Operation(id)) = call.target
            && let [hgl_analyser::Argument::Type(ty)] = call.generics.as_slice()
            && natives::is_structural(id, ty)
        {
            return self.structural(call, ty, depth);
        }
        // OPS-12, OPS-14: a program's compare_ is still called.
        if self.names.core == Some(module)
            && name == "eq_"
            && let [hgl_analyser::Argument::Type(ty)] = call.generics.as_slice()
            && let Some(plan) = self.collection_plan(call, ty)
        {
            return self.compared(call, ty, Some(&plan), depth);
        }
        if matches!(&call.target, Ok(Target::Operation(id)) if natives::is_length(*id)) {
            return self.length(call, depth);
        }
        if matches!(&call.target, Ok(Target::Operation(id)) if natives::is_membership(*id)) {
            return self.membership(call, depth);
        }
        if matches!(&call.target, Ok(Target::Operation(id)) if natives::is_keys(*id)) {
            return self.key_set(call, value, depth);
        }
        if let Some(text) = self.text_of(call, value, depth) {
            return text;
        }
        if matches!(&call.target, Ok(Target::Operation(id)) if natives::is_write(*id)) {
            return self.write_text(call, depth);
        }
        if matches!(call.target, Ok(Target::Function(..)))
            && !natives::native_boolean_equality(
                self.lowered,
                self.names.core == Some(module),
                declared,
                &call.generics,
                match call.instance {
                    hgl_lower::code::Instance::Made(position) => Some(position),
                    _ => None,
                },
            )
        {
            return self.invoke(call, (module, declaration), depth);
        }
        let native = match call.target {
            Ok(Target::Operation(id)) => match natives::resolve(id, signature, &call.generics) {
                Ok((_, native)) => native,
                Err(option) => {
                    let suffix =
                        option.map_or_else(String::new, |option| format!(" with {option}"));
                    return self.missing(at, format_args!("the operation `{name}`{suffix}"));
                }
            },
            _ => &natives::BOOL_EQUAL,
        };
        // ERR-15. A failure that is the value of the call stays in the result.
        let held = match self.repr(&value.ty) {
            Some(Repr::Scalar(_)) => true,
            Some(Repr::Checked(_)) => native.gives_result(),
            _ => false,
        };
        if !held {
            return self.missing(
                at,
                format_args!("the result type `{}` of `{name}`", value.ty),
            );
        }
        self.operation(call, signature, native, at, depth)
    }

    /// UNIT-7. A default has its own local IDs and can call other functions.
    pub(super) fn argument(
        &mut self,
        argument: &hgl_lower::code::Argument,
        repr: &Repr,
        depth: usize,
    ) -> String {
        if let Source::Default(scope) = &argument.source {
            let locals = scope.locals();
            let mut nested = Writer::ordinary(self.lowered, self.names, self.module, &locals);
            nested.testing = self.testing;
            nested.gives_result = self.gives_result;
            // ERR-5. hgraph has no catch in the caller for such a failure, so the two
            // targets would disagree.
            if let Some(read) = scope
                .raises
                .filter(|read| read.unsettled(self.gives_result))
            {
                return self.missing(read.at, crate::graphs::RAISING_DEFAULT);
            }
            nested.piece.text = nested.fitted(&argument.value, Some(repr), depth);
            self.piece.expression(nested.finish())
        } else {
            self.fitted(&argument.value, Some(repr), depth)
        }
    }

    /// Notes a call at `at` of a function of `module`, which can stand in a crate that uses
    /// this one: an instance of a generic function stands in the crate of its own module and
    /// can call a candidate of a module that it does not import (GEN-2, GEN-16). Whether the
    /// crates would then use each other is known once all are written
    /// (`program::decline_cycles`). `false` where the call is declined here: nearly every
    /// crate uses that of core.
    pub(super) fn may_call(&mut self, module: usize, at: Location) -> bool {
        let program = self.lowered.program;
        if module == self.module || self.names.core == Some(module) {
            return true;
        }
        if self.names.core == Some(self.module) {
            self.decline(at, "a core specialization that calls back into the program");
            return false;
        }
        let mut files = program.modules[self.module].files.iter();
        let imported = files.any(|file| file.imports.iter().any(|of| of.module == Some(module)));
        if !imported {
            self.piece.unimported.push((module, at));
        }
        true
    }

    /// The function that lowering selected for a part of a value (OPS-2, OPS-4), for a
    /// call of it at `at`: its path, and the function as lowered. `instance` is its position in the instances, and
    /// `fits` says whether the function takes what the call gives it. The use is noted
    /// only where there is a call.
    pub(super) fn selected(
        &mut self,
        id: (usize, usize),
        instance: Option<usize>,
        at: Location,
        fits: impl FnOnce(&Self, &Function) -> bool,
    ) -> Result<(String, &'a Function), Uncalled> {
        let lowered = self.lowered;
        let instance = instance.and_then(|made| lowered.instances.at(made));
        let suffix = instance.map(|made| made.suffix.as_str());
        let Some(function) = lowered.functions.get(id, suffix) else {
            return Err(Uncalled::Unlowered);
        };
        if !self.may_call(id.0, at) {
            return Err(Uncalled::Declined);
        }
        if !fits(self, function) {
            return Err(Uncalled::Unfit);
        }
        self.piece.uses(
            (id.0, id.1, function.of.instance.clone()),
            at,
            self.names.core,
        );
        let path = self.names.path(self.module, id, instance);
        Ok((path, function))
    }

    /// EXPR-2. Bind in evaluation order and invoke in parameter order.
    fn invoke(&mut self, call: &Call, id: (usize, usize), depth: usize) -> String {
        use hgl_lower::code::Instance;
        let instance = match call.instance {
            Instance::Single => None,
            Instance::Made(position) => self.lowered.instances.at(position),
            Instance::Missing(_) => {
                return self.missing(call.site, "a missing value function instance");
            }
        };
        let suffix = instance.map(|i| i.suffix.as_str());
        let Some(function) = self.lowered.functions.get(id, suffix) else {
            let name = &self.lowered.program.modules[id.0].declarations[id.1].name;
            return self.missing(
                call.site,
                format_args!("the call of `{name}` without a lowered function"),
            );
        };
        if !self.may_call(id.0, call.site) {
            return String::new();
        }
        // A `Vec` that the function gives, where this node has the engine's row.
        if let Some(ty) = &function.result
            && self.repr(ty).is_none()
            && Repr::of(self.lowered.program, ty).is_some()
        {
            let what = format!("a value of the type `{ty}` that a function gives to a node");
            return self.missing(call.site, what);
        }
        if function.parameters != call.order.len() {
            return self.missing(call.site, "an incomplete value call");
        }
        let mut before = String::new();
        let mut lent = Vec::new();
        let mut lends_timer = false;
        let get = self.gets(id) && call.order.len() == 3;
        let mut lookup = "get";
        for (index, argument) in evaluation(call) {
            let Some(parameter) = function.locals.get(argument.parameter) else {
                return self.missing(call.site, "an incomplete value call");
            };
            // TIME-8. Naming a capability evaluates nothing, and the call borrows it.
            if let Some(kind) = Capability::of(self.lowered.program, &parameter.ty) {
                // A node has one timer, and Rust lends it once at a time.
                if kind.is_timer() && std::mem::replace(&mut lends_timer, true) {
                    return self.missing(argument.value.at, "a timer given twice in one call");
                }
                lent.push((index, self.lent(kind, &argument.value)));
                continue;
            }
            let Some(ty) = self.repr(&parameter.ty) else {
                let what = format!("a function argument of the type `{}`", parameter.ty);
                return self.missing(call.site, what);
            };
            // IDX-4, EXPR-2. Borrow unless another argument can change the dictionary.
            if get && argument.parameter == 0 {
                if matches!(&ty, Repr::Entries(key, _) if key.linear()) {
                    lookup = "linear_get";
                }
                let operand = if let ValueKind::Read(local) = argument.value.kind
                    && !matches!(argument.source, Source::Default(_))
                    && self.plain(local)
                    && self.bindings[local].ty == parameter.ty
                    && !call.arguments.iter().any(|arg| arg.value.changes)
                {
                    self.name(local)
                } else {
                    self.argument(argument, &ty, depth)
                };
                let _ = write!(
                    before,
                    "let temp{}: &{} = &{operand}; ",
                    index + 3,
                    ty.text()
                );
                continue;
            }
            let operand = self.argument(argument, &ty, depth);
            let _ = write!(before, "let temp{}: {} = {operand}; ", index + 3, ty.text());
        }
        let args = call
            .order
            .iter()
            .map(|index| {
                let lent = lent.iter().find(|(place, _)| place == index);
                lent.map_or_else(|| format!("temp{}", index + 3), |(_, text)| text.clone())
            })
            .collect::<Vec<_>>()
            .join(", ");
        if natives::boolean_equality(
            self.names.core == Some(id.0),
            &self.lowered.program.modules[id.0].declarations[id.1],
            &call.generics,
        ) {
            let body =
                super::boolean_equality(self.lowered, self.names, self.module, function, &args);
            let result = self.piece.expression(body);
            return format!("{{ {before}{result} }}");
        }
        if get {
            return format!("{{ {before}{PATH}::{lookup}({args}) }}");
        }
        let path = self.names.path(self.module, id, instance);
        self.piece.uses(
            (id.0, id.1, function.of.instance.clone()),
            call.site,
            self.names.core,
        );
        let placed = self.placed_call(function, call.site);
        format!("{{ {before}{path}({args}){placed}? }}")
    }

    /// ERR-17.3. What follows a call at `at` of `function`, for the place of an `expect`
    /// of it that is false.
    pub(super) fn placed_call(&self, function: &Function, at: Location) -> String {
        called_at(function, &place(self.lowered, self.module, at))
    }

    /// EXPR-2, EXPR-13. Lowering chooses when to hold operands.
    fn operation(
        &mut self,
        call: &Call,
        signature: &hgl_analyser::Signature,
        native: &Native,
        at: Location,
        depth: usize,
    ) -> String {
        if matches!(native.name, "all_" | "any_") {
            self.piece.rules = true;
            let args = evaluation(call)
                .map(|(_, arg)| self.argument(arg, &Repr::Scalar("bool"), depth))
                .collect::<Vec<_>>()
                .join(", ");
            return format!("{{ let values = &[{args}]; {} }}", native.rust);
        }
        let hold = call.hold(false) != Hold::No || call.arguments.iter().any(|a| a.last);
        let tolerance = native.name == "eq_"
            && call.arguments.iter().any(|a| {
                signature
                    .parameters
                    .get(a.parameter)
                    .is_some_and(|p| p.configuration && natives::is_tolerance(&p.name))
                    && !natives::zero_tolerance(a.literal)
            });
        let mut before = String::new();
        let mut values = vec![String::new(); call.arguments.len()];
        let mut parameters = vec![String::new(); call.arguments.len()];
        for (index, argument) in evaluation(call) {
            let Some(parameter) = signature.parameters.get(argument.parameter) else {
                return self.missing(at, "an expanded native argument");
            };
            if !tolerance
                && native.name == "eq_"
                && parameter.configuration
                && natives::is_tolerance(&parameter.name)
            {
                continue;
            }
            let ty = argument.fits.as_ref().unwrap_or(&argument.held);
            let Some(Repr::Scalar(rust_ty)) = self.repr(ty) else {
                return self.missing(
                    at,
                    format_args!("the argument type `{ty}` of `{}`", native.name),
                );
            };
            if rust_ty == MEMBER {
                return self.missing(at, "an enum argument without a native representation");
            }
            let mut operand = self.argument(argument, &Repr::Scalar(rust_ty), depth);
            if hold {
                let temporary = format!("temp{}", index + 3);
                let _ = write!(before, "let {temporary}: {rust_ty} = {operand}; ");
                operand = temporary;
            }
            parameters[index] = format!("{}: {rust_ty}", parameter.name);
            values[index] = operand;
        }
        let ordered = |parts: &[String]| {
            call.order
                .iter()
                .map(|&index| parts[index].as_str())
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        };
        self.piece.rules |= native.uses_rules();
        self.piece.fails |= native.fails;
        let body = if tolerance {
            self.piece.rules = true;
            format!("{}(lhs, rhs, abs, rel)", native.tolerance_body())
        } else {
            native.rust.to_string()
        };
        let params = ordered(&parameters);
        let values = ordered(&values);
        // Call arguments evaluate outside the closure, so a return or
        // failure from an operand still exits the surrounding node.
        let mut result = format!("(|{params}| {{ {body} }})({values})");
        if tolerance {
            let at = place(self.lowered, self.module, at);
            result =
                format!("{result}.map_err(|fault| ::hgl_engine::Fault::new(fault.code(), {at}))?");
        }
        if native.fails {
            let at = place(self.lowered, self.module, at);
            result = format!("{result}.map_err(|fault| crate::failed(fault, {at}))?");
        }
        if native.gives_result() {
            // OPS-7, NUM-10. The failure that is a value keeps the place of its operation.
            self.piece.fails = true;
            let at = place(self.lowered, self.module, at);
            result = format!("{result}.map_err(|fault| crate::failed(fault, {at}))");
        }
        match native.result {
            "str" => result = format!("::hgl_engine::types::Str::from({result})"),
            "result<str, error>" => result.push_str(".map(::hgl_engine::types::Str::from)"),
            _ => {}
        }
        if native.gives_result() {
            result = format!("{OUTCOME}::from({result})");
        }
        format!("{{ {before}{result} }}")
    }

    /// LEX-7, TYPE-1, TYPE-14. Write decoded literals with their Rust types.
    fn literal(&mut self, literal: &Literal, repr: Option<&Repr>, at: Location) -> String {
        let held = match repr {
            Some(Repr::Optional(of)) => Some(&**of),
            repr => repr,
        };
        match literal {
            // EXPR-5. An integer written where an f64 is expected.
            Literal::Int(value) if matches!(held, Some(Repr::Scalar("f64"))) => {
                format!("({value}_i64 as f64)")
            }
            Literal::Int(value) => format!("{value}_i64"),
            // GEN-8, GEN-13. A computed argument can be non-finite. Only
            // finite floats have a Debug spelling usable as a Rust literal.
            Literal::Float(value) if value.is_nan() => "f64::NAN".into(),
            Literal::Float(value) if *value == f64::INFINITY => "f64::INFINITY".into(),
            Literal::Float(value) if *value == f64::NEG_INFINITY => "f64::NEG_INFINITY".into(),
            Literal::Float(value) => format!("{value:?}_f64"),
            Literal::Bool(value) => value.to_string(),
            Literal::Null => {
                let ty = match (repr, held) {
                    (Some(Repr::Optional(_)), Some(held)) => held.text(),
                    _ => "()".to_owned(),
                };
                format!("None::<{ty}>")
            }
            _ => crate::graphs::scalar_literal(literal)
                .unwrap_or_else(|| self.missing(at, "a literal outside the scalar node types")),
        }
    }

    /// TIME-1, TIME-7. Read the endpoint at the point the value is needed.
    pub(super) fn read(&mut self, local: LocalId, at: Location) -> String {
        match self.bindings[local].role {
            Role::Input | Role::Out => {
                if let Some(list) = self.window_list(local, at) {
                    return list;
                }
                if let Some(read) = self.read_keyed(local, at) {
                    return read;
                }
                if let Some(read) = self.whole_entries(local, at) {
                    return format!("{PATH}::dict({read})");
                }
                let binding = &self.bindings[local];
                if let Some(read) = self.read_composite(local, at) {
                    return read;
                }
                let view = self.view(local);
                let owns =
                    crate::graphs::text_payload(&binding.ty) || failure_type(&binding.ty).is_some();
                let how = if owns { "cloned" } else { "copied" };
                self.take(format!("{view}.value().{how}()"), "value.unset_read", at)
            }
            Role::Setting | Role::Plain | Role::Cell => {
                let name = self.name(local);
                if self.buffers.contains(&local) {
                    return format!("::hgl_engine::types::Str::from({name}.as_str())");
                }
                match self.repr(&self.bindings[local].ty) {
                    Some(repr) if repr.copied() => name,
                    // `None` where a node has the engine's form of it.
                    _ => format!("{name}.clone()"),
                }
            }
            _ => self.missing(at, "a read of a capability"),
        }
    }

    /// TIME-3, TIME-9. These are queries in the body, independent of
    /// subscription. For modified([]) the IR already supplies true in the
    /// body of the handler that selects it.
    fn ask(
        &mut self,
        operation: EndpointOperation,
        locals: Option<&[LocalId]>,
        at: Location,
    ) -> String {
        let Some(node) = self.node else {
            return self.missing(at, "an endpoint question outside a node");
        };
        let all: Vec<_> = node.inputs.iter().map(|input| input.local).collect();
        let selected = locals.unwrap_or(&all);
        match operation {
            EndpointOperation::Valid => format!("({})", self.valid(selected)),
            EndpointOperation::AllValid => self.all_valid(selected, at),
            EndpointOperation::Modified if locals == Some(&[]) => {
                format!("!({})", self.modified(&all))
            }
            EndpointOperation::Modified => self.modified(selected),
            EndpointOperation::IsActive if let [local] = selected => node
                .inputs
                .iter()
                .any(|input| input.local == *local && input.active)
                .to_string(),
            _ => self.missing(
                at,
                format_args!("the `{}` endpoint question", operation.name()),
            ),
        }
    }

    /// ERR-12. A test reads the declared nullable even after narrowing
    /// and still evaluates an operand whose presence is already known.
    fn test_null(&mut self, value: &Value, equal: bool, tested: Tested, depth: usize) -> String {
        let test = if equal { "is_none" } else { "is_some" };
        match tested {
            Tested::Binding(local) => format!("({}).{test}()", self.read(local, value.at)),
            Tested::Optional => format!("({}).{test}()", self.value(value, depth)),
            Tested::Null | Tested::Present => {
                let operand = self.value(value, depth);
                let result = (tested == Tested::Null) == equal;
                format!("{{ let _ = {operand}; {result} }}")
            }
        }
    }

    pub(super) fn missing(&mut self, at: Location, what: impl std::fmt::Display) -> String {
        self.decline(at, what);
        String::new()
    }
}

/// ERR-17.3. What follows a call at the place `at` of `function`: a false `expect` of it
/// fails at the call, and the report names its own line too.
pub(crate) fn called_at(function: &Function, at: &str) -> String {
    if function.checks.is_empty() || function.raises != Raises::Fails {
        return String::new();
    }
    format!(".map_err(|fault| fault.called_at({at}))")
}

/// EXPR-5, NUM-1. Whether a value of the form `from` is an i64 where an f64 is expected.
fn widens(from: &Repr, to: &Repr) -> bool {
    matches!((from, to), (Repr::Scalar("i64"), Repr::Scalar("f64")))
}

/// EXPR-18. Read the compound assignment receiver after the right operand.
pub(super) fn evaluation(call: &Call) -> impl Iterator<Item = (usize, &hgl_lower::code::Argument)> {
    let args = call.arguments.iter().enumerate();
    args.clone()
        .filter(|(_, a)| !a.last)
        .chain(args.filter(|(_, a)| a.last))
}

/// Visits each lowered statement of `block` once, and of the blocks in it: those of loops,
/// branches, switches and blocks that stand as statements. Where a statement has a plan, it
/// is the plan that is visited. A block inside another value is not.
fn each_statement(block: &Block, visit: &mut impl FnMut(&StatementKind)) {
    for statement in &block.statements {
        let kind = statement.plan.as_deref().unwrap_or(&statement.kind);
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
                if matches!(value.collection.as_deref(), Some(Collection::Invalidate(None)))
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

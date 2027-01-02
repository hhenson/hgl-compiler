//! The ordinary code of a graph: what it works out once, as it is built (FN-3). Part of the
//! hgl-rust transpiler, beside `loops`, which has the loops over ordinary values, and
//! `constants`, which has an ordinary value as a connection.
//!
//! ```text
//! var n = 1              let mut n: i64 = { let made = (|| .. Ok(1_i64))(); match made { .. } };
//! n += 1                 let made = (|| { n = ..; Ok(()) })(); if let Err(fault) = made { .. }
//! scaled(x, n + 1)       let default_arg_1 = { .. }, before the call
//! put(global_state, ..)  the same, on `wiring.global_state()` (FN-9, CAP-6)
//! ```
//!
//! The writer of value code (`nodes`) has the text of each value. Here it stands in a
//! closure, since a graph's function gives connections and no `Result`. A failure ends the
//! construction at its own place, and nothing after it is wired (ERR-17). The closure has
//! ended before that is noted, as it can borrow the wiring for its store.

use std::fmt::Write as _;

use hgl_analyser::hir::Expr;
use hgl_analyser::{Scalar, Type};
use hgl_diagnostics::Location;
use hgl_lower::code::{Block, StatementKind, Value};
use hgl_lower::nodes::Local;
use hgl_lower::selection::Step;
use hgl_lower::simple::{Simple, enum_member, scalar_literal};
use hgl_lower::statement::{Evaluate, Ordinary};
use hgl_lower::wire::{Call, Input, MapOperand, MapSource, Operand, Wired};

use super::test_body::Stands;
use super::{Writer, indent};
use crate::names;
use crate::nodes;
use crate::reasons;

/// Allows what the writer of value code has more of than Rust needs.
const LINTS: &str = "#[allow(unused_braces, unused_parens)]";

/// The type of a condition.
pub(super) const BOOL: Type = Type::Scalar(Scalar::Bool);

/// The type of an end of a range (EXPR-16).
pub(super) const INT: Type = Type::Scalar(Scalar::I64);

impl Writer<'_> {
    /// An ordinary statement of a graph at `at`.
    pub(super) fn evaluated(&mut self, evaluate: &Evaluate, at: Location, depth: usize) -> String {
        let Some((locals, block)) = evaluate.plan(self.lowered, &self.bindings) else {
            self.decline(at, "an ordinary statement in a graph");
            return String::new();
        };
        let [statement] = block.statements.as_slice() else {
            return self.ran(&locals, &block, depth);
        };
        match statement.plan.as_deref().unwrap_or(&statement.kind) {
            StatementKind::Let { local, value, .. } => {
                self.declared(*local, (&locals, Some(value)), at, depth)
            }
            StatementKind::Var { local, value } => {
                self.declared(*local, (&locals, value.as_ref()), at, depth)
            }
            _ => self.ran(&locals, &block, depth),
        }
    }

    /// EXPR-3. The Rust `let` of the ordinary `local`, whose first value is `value`.
    fn declared(
        &mut self,
        local: usize,
        (locals, value): (&[Local], Option<&Value>),
        at: Location,
        depth: usize,
    ) -> String {
        let ty = self.types[local].clone();
        let Some(rust) = nodes::ordinary_type(self.lowered.program, &ty) else {
            self.decline(at, format!("the local type `{ty}`"));
            return String::new();
        };
        let value = match value {
            Some(value) => self.computed(None, (locals, value), &ty),
            // The analyser finds a read before the first assignment. Rust refuses that
            // assignment in the closure of a statement.
            None => "::std::default::Default::default()".to_owned(),
        };
        let binds = if self.vars[local] { "let mut" } else { "let" };
        let name = &self.locals[local];
        format!("{}{binds} {name}: {rust} = {value};\n", indent(depth))
    }

    /// The statements of `block`, which give nothing: an assignment, or a call for its
    /// effect.
    fn ran(&mut self, locals: &[Local], block: &Block, depth: usize) -> String {
        if block.statements.is_empty() {
            return String::new();
        }
        let scope = (self.module, locals);
        let made = nodes::statements_in_graph(self.lowered, self.names, scope, block, depth + 2);
        let made = self.piece.expression(made);
        let tab = indent(depth);
        format!(
            "{tab}{{\n{tab}    {LINTS}\n\
             {tab}    let made = (|| -> ::std::result::Result<(), ::hgl_engine::Fault> {{\n\
             {made}{tab}        Ok(())\n{tab}    }})();\n\
             {tab}    if let Err(fault) = made {{ wiring.fail(fault); {} }}\n{tab}}}\n",
            self.abort
        )
    }

    /// The value of ordinary code as one of the type `ty` (TYPE-14, EXPR-5), or the end of
    /// the construction where it fails. It is a block, for a `let` or the head of a loop:
    /// Rust has no call of a method of `wiring` with it as an argument. `source` is the value
    /// as written, where an input of a test's run can be it.
    fn computed(
        &mut self,
        source: Option<&Expr>,
        (locals, value): (&[Local], &Value),
        ty: &Type,
    ) -> String {
        let Some(rust) = nodes::ordinary_type(self.lowered.program, ty) else {
            self.decline(value.at, format!("an ordinary value of the type `{ty}`"));
            return String::new();
        };
        let compared = source.and_then(|source| {
            let stands = Stands::Wiring { graph: true };
            self.comparing(source, (locals, value), ty, stands, 2)
        });
        let made = match compared {
            Some((made, _)) => made,
            None => {
                let scope = (self.module, locals);
                let made = nodes::in_graph(self.lowered, self.names, scope, value, ty);
                self.piece.expression(made)
            }
        };
        format!(
            "{{ {LINTS} let made = (|| -> ::std::result::Result<{rust}, ::hgl_engine::Fault> \
             {{ Ok({made}) }})(); \
             match made {{ Ok(value) => value, Err(fault) => {{ wiring.fail(fault); {} }} }} }}",
            self.abort
        )
    }

    /// FN-3. `value` as one of the type `ty`, or of its own where there is none, where it
    /// has to be worked out. It can fail and it can change a local, so the caller binds it
    /// in the order written (EXPR-2). `None` for a literal and for a local, which are
    /// written where they are used, and where a part of it wires.
    pub(super) fn worked(&mut self, value: &Ordinary, ty: Option<&Type>) -> Option<String> {
        let expression = &value.value;
        // GEN-8, TYPE-14. A literal can have the nullable type of its place.
        let placed = matches!(expression.ty, Type::Nullable(_));
        let short = match value.simple() {
            Some(Simple::Local(_)) => true,
            Some(Simple::Null) => false,
            Some(_) => !placed,
            None => !placed && (self.fitted(value) || scalar_literal(expression).is_some()),
        };
        if short {
            return None;
        }
        let (locals, lowered) = value.lowered(self.lowered, &self.bindings)?;
        let ty = ty.unwrap_or(&expression.ty);
        Some(self.computed(Some(expression), (&locals, &lowered), ty))
    }

    /// EXPR-5. Whether `value` is an integer literal that an `f64` is made of.
    fn fitted(&self, value: &Ordinary) -> bool {
        hgl_lower::simple::fitted_literal(&value.value).is_some()
    }

    /// The same for an operand, which is a connection otherwise, say.
    pub(super) fn built(&mut self, operand: &Operand, ty: Option<&Type>) -> Option<String> {
        match operand {
            Operand::Value { value, .. } => self.worked(value, ty),
            _ => None,
        }
    }

    /// EXPR-2, ERR-17. The Rust of `steps`, one run. An ordinary argument that is written
    /// before another is worked out before the producers of that, which are steps of their
    /// own: `f(n // m, g(x))` gives `n // m` its `let`, and then wires `g`.
    pub(super) fn steps(
        &mut self,
        steps: &[Step],
        at: Location,
        depth: usize,
        ends: bool,
    ) -> String {
        let mut ahead: Vec<_> = steps
            .iter()
            .enumerate()
            .flat_map(|(index, step)| {
                let arguments = arguments(step).into_iter();
                arguments.filter_map(move |(from, ty)| Some((from.after()?, index, from, ty)))
            })
            .filter(|(after, index, ..)| after < index)
            .collect();
        // Of two calls at one place the later step is the one around, whose argument is first.
        // The sort keeps the order of the arguments of one call.
        ahead.sort_by_key(|(after, index, ..)| (*after, std::cmp::Reverse(*index)));
        let mut ahead = ahead.into_iter().peekable();
        let mut text = String::new();
        for (index, step) in steps.iter().enumerate() {
            while let Some((_, _, from, ty)) = ahead.next_if(|(after, ..)| *after == index) {
                if let Some(value) = self.early(from, ty) {
                    let name = names::ahead(self.ahead_count);
                    self.ahead_count += 1;
                    let _ = writeln!(text, "{}let {name} = {value};", indent(depth));
                    self.ahead.insert(std::ptr::from_ref(from), name);
                }
            }
            let ends = ends && index + 1 == steps.len();
            text.push_str(&self.step(step, at, depth, ends));
        }
        text
    }

    /// The ordinary argument `from` of the type `ty`, where what comes after it can show
    /// whether it was taken: it can fail or have an effect, or it is a `var`. `None` for
    /// any other.
    fn early(&mut self, from: &Operand, ty: Option<&Type>) -> Option<String> {
        let expression = match from {
            Operand::Value { value, .. } => &value.value,
            Operand::Default { value, .. } => &value.value,
            _ => return None,
        };
        let changes = matches!(from.simple(), Some(Simple::Local(local)) if self.vars[local]);
        let plain = from.simple().is_some()
            || from.fitted_literal().is_some()
            || scalar_literal(expression).is_some()
            || enum_member(expression).is_some();
        if plain && !changes {
            return None;
        }
        let ty = ty.unwrap_or(&expression.ty);
        self.ordinary(from, ty)
    }

    /// The name of `from`, where [`steps`](Self::steps) took it ahead.
    pub(super) fn taken_ahead(&self, from: &Operand) -> Option<String> {
        self.ahead.get(&std::ptr::from_ref(from)).cloned()
    }

    /// What a `let` takes of `operand`, a connection or an ordinary value of the type `ty`.
    pub(super) fn bound(&mut self, operand: &Operand, ty: &Type, at: Location) -> String {
        self.taken_ahead(operand)
            .or_else(|| self.built(operand, Some(ty)))
            .unwrap_or_else(|| self.operand(operand, at))
    }

    /// The ordinary value `operand` as one of the type `ty`, whether it is worked out or
    /// not. `None` for a connection, and where a part of it wires.
    pub(super) fn ordinary(&mut self, operand: &Operand, ty: &Type) -> Option<String> {
        match operand {
            Operand::Value { value, .. } => {
                if let Some(made) = self.worked(value, Some(ty)) {
                    return Some(made);
                }
                let alone = value.inside.is_empty();
                alone.then(|| self.operand(operand, value.value.at))
            }
            // UNIT-7. It is lowered in its own scope.
            Operand::Default { .. } => {
                let (locals, value) = operand.lowered_default(self.lowered)?;
                if let Some(read) = operand.default_read().filter(|read| read.unsettled(false)) {
                    self.decline_for(read.at, &reasons::RAISING_DEFAULT, None);
                    return Some(String::new());
                }
                Some(self.computed(None, (&locals, &value), ty))
            }
            _ => None,
        }
    }

    /// The Rust type of a setting of the type `ty` that a graph takes (FN-1).
    pub(super) fn setting_type(&mut self, ty: &Type, at: Location) -> String {
        nodes::ordinary_type(self.lowered.program, ty).unwrap_or_else(|| {
            self.decline_for(at, &reasons::VALUE_TYPE, Some(&ty.to_string()));
            "()".to_owned()
        })
    }

    /// Whether an ordinary value of `ty` needs a clone for a second use.
    pub(super) fn owned(&self, ty: &Type) -> bool {
        nodes::moved(self.lowered.program, ty)
    }

    /// EXPR-2, FN-15. Whether `input` of a call is a `var` that an argument after it can
    /// change, which `inputs` has where one of them is worked out. It is then read in its
    /// turn.
    pub(super) fn changeable(&self, input: &Operand, inputs: &[Input]) -> bool {
        let Some(Simple::Local(local)) = input.simple() else {
            return false;
        };
        let works = |input: &Input| {
            let Ok(Operand::Value { value, .. }) = &input.from else {
                return false;
            };
            value.simple().is_none() && scalar_literal(&value.value).is_none()
        };
        self.vars[local] && inputs.iter().any(works)
    }

    /// EXPR-2. The argument `from` at `slot` of a call, where it has to be taken in its turn:
    /// its `let` is added to `before`, and its name given. `ty` is the type of its parameter.
    pub(super) fn in_turn(
        &mut self,
        (slot, from): (usize, &Operand),
        ty: Option<&Type>,
        inputs: &[Input],
        before: &mut String,
    ) -> Option<String> {
        if let Some(name) = self.taken_ahead(from) {
            return Some(name);
        }
        let value = match self.built(from, ty) {
            Some(value) => value,
            None if self.changeable(from, inputs) => self.value(from.simple(), written_at(from)?),
            None => return None,
        };
        let name = format!("default_arg_{slot}");
        let _ = write!(before, "let {name} = {value}; ");
        Some(name)
    }
}

/// EXPR-2. The ordinary arguments and the connections that `step` takes of the graph around it,
/// in the order in which they are evaluated, each with the type of its parameter where that is
/// known. None of a step that takes no ordinary argument, or has it alone.
fn arguments(step: &Step) -> Vec<(&Operand, Option<&Type>)> {
    match step {
        Step::Wire(wire) => match &wire.what {
            Wired::Call { call, .. } => of_call(call),
            Wired::Lifted { lifted, .. } => of_call(&lifted.call),
            Wired::Capture { capture, .. } => {
                let option = capture.restart.iter().map(|option| (option, None));
                let inputs = capture.inputs.iter();
                let inputs =
                    inputs.filter_map(|input| Some((input.from.as_ref().ok()?, Some(&input.ty))));
                option.chain(inputs).collect()
            }
            _ => Vec::new(),
        },
        Step::KeyedMap(map) => map
            .operands()
            .into_iter()
            .filter_map(|operand| {
                let MapOperand::Input(slot) = operand else {
                    return None;
                };
                let input = &map.inputs[slot];
                let from = match &input.source {
                    MapSource::Configured(from) => &from.binding.from,
                    MapSource::Captured(from) => from,
                    _ => return None,
                };
                Some((from.as_ref().ok()?, Some(&input.ty)))
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The same of a call.
fn of_call(call: &Call) -> Vec<(&Operand, Option<&Type>)> {
    let order = call.evaluation_order().into_iter();
    order
        .filter_map(|(_, input)| {
            let ty = input.constant.as_ref().map(|(ty, _)| ty);
            Some((input.from.as_ref().ok()?, ty))
        })
        .collect()
}

/// Where the ordinary value `from` is written.
fn written_at(from: &Operand) -> Option<Location> {
    match from {
        Operand::Value { value, .. } => Some(value.value.at),
        _ => None,
    }
}

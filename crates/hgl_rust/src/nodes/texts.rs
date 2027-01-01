//! Rust for the text of a value that has parts, of an enum's member and of a value whose
//! type has a conversion of the program's (FMT-5, OPS-4), and for `write` (OUT-1, OUT-2).
//! Part of the writer of value code.
//!
//! Lowering says what is written of each part (`hgl_lower::text`). The statements here
//! add it to one text, `temp2`, and copy no part that they only look at:
//!
//! ```text
//! list<i64>     temp2.push_str("["); for (temp4, temp5) in temp3.iter().enumerate() { .. }
//! Side          temp2.push_str(["buy", "sell"][temp3.index() as usize]);
//! Point         temp2.push_str(&crate::convert(temp3.clone())?);
//! ```
//!
//! What a loop or a `match` binds hides an outer binding only where that is not named
//! again.

use std::fmt::Write as _;

use hgl_analyser::{Scalar, Type};
use hgl_diagnostics::Location;
use hgl_lower::code::{Call, Target, Value};
use hgl_lower::text::{self, Declared, Each, Entry, Part, Text};

use super::Writer;
use super::repr::Repr;
use super::values::evaluation;
use crate::composites::member;
use crate::graphs::{CMP, MEMBER, STR, scalar_type};

/// Where the generated code finds `write` and its streams.
pub(crate) const OUTPUT: &str = "::hgl_value_rules::output";

/// A Rust place that a text is made of.
#[derive(Debug, Clone)]
pub(super) struct Spot {
    text: String,
    /// It is a reference to the value.
    reference: bool,
}

impl Spot {
    /// The value that `text` names itself.
    pub(super) fn own(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            reference: false,
        }
    }

    /// The value that the reference `text` leads to.
    pub(super) fn of(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            reference: true,
        }
    }

    /// The value, of a type that Rust copies.
    pub(super) fn value(&self) -> String {
        let star = if self.reference { "*" } else { "" };
        format!("{star}{}", self.text)
    }

    /// A reference to it.
    pub(super) fn borrowed(&self) -> String {
        let and = if self.reference { "" } else { "&" };
        format!("{and}{}", self.text)
    }
}

impl Writer<'_> {
    /// FMT-5, OPS-4. A call of `convert<str>` whose text is made here, and not by a
    /// function or a native with a row of its own. `None` for any other call.
    pub(super) fn text_of(&mut self, call: &Call, value: &Value, depth: usize) -> Option<String> {
        let (module, declaration) = call.declaration?;
        let name = &self.lowered.program.modules[module].declarations[declaration].name;
        let [argument] = call.arguments.as_slice() else {
            return None;
        };
        if name != "convert" || value.ty != Type::Scalar(Scalar::Str) {
            return None;
        }
        let ty = argument.fits.as_ref().unwrap_or(&argument.held);
        let plan = match text::of_call(self.lowered, call, ty) {
            Ok(Text::Scalar(_) | Text::Quoted | Text::Declared(_)) => return None,
            Ok(plan) => plan,
            // OPS-6. A native with a row of its own, that of a `bytes` say.
            Err(_) if matches!(call.target, Ok(Target::Operation(_))) => return None,
            // A part that has no text.
            Err(part) => return Some(self.no_text(&part, call.site)),
        };
        let Some(repr) = self.repr(ty) else {
            return Some(self.no_text(ty, call.site));
        };
        let from = self.argument(argument, &repr, depth);
        let written = self.text(&plan, &Spot::own("temp3"), call.site);
        Some(format!(
            "{{ let temp3: {} = {from}; let mut temp2 = ::std::string::String::new(); \
             {written}{STR}::from(temp2) }}",
            repr.text()
        ))
    }

    fn no_text(&mut self, ty: &Type, at: Location) -> String {
        self.missing(at, format_args!("the text of a value of the type `{ty}`"))
    }

    /// FMT-5. The statements that add the text of `value`, as `call` converts it, for
    /// a place of a pattern.
    pub(super) fn converted_text(
        &mut self,
        call: &Call,
        ty: &Type,
        value: &Spot,
        at: Location,
    ) -> String {
        match text::of_call(self.lowered, call, ty) {
            Ok(plan) => self.text(&plan, value, at),
            Err(part) => self.no_text(&part, at),
        }
    }

    /// The statements that add what `plan` writes of `value`.
    fn text(&mut self, plan: &Text, value: &Spot, at: Location) -> String {
        let place = &value.text;
        match plan {
            Text::Scalar(scalar) => self.field(value, &Type::Scalar(*scalar), "", None, at),
            Text::Quoted => self.field(value, &Type::Scalar(Scalar::Str), "?", None, at),
            Text::Member(ty, names) => {
                // OPS-3. Core's outcome of a comparison has a Rust enum of its own.
                let index = if scalar_type(ty) == Some(CMP) {
                    format!("{} as usize", value.value())
                } else {
                    format!("{place}.index() as usize")
                };
                format!("temp2.push_str({names:?}[{index}]); ")
            }
            Text::Nullable(payload, none) => {
                let some = self.text(payload, &Spot::of("temp5"), at);
                format!(
                    "match {} {{ Some(temp5) => {{ {some}}} None => {{ {}}} }} ",
                    value.borrowed(),
                    added(none)
                )
            }
            Text::Each(each) => self.each_text(each, place, at),
            Text::Parts(parts) => {
                let written = parts.iter().map(|part| match part {
                    Part::Literal(text) => added(text),
                    Part::Position(nth, text) => {
                        let held = Spot::own(format!("{place}{}", member(*nth)));
                        self.text(text, &held, at)
                    }
                });
                written.collect()
            }
            Text::Declared(of) => self.declared_text(of, value, at),
        }
    }

    /// The statements that add the text of the collection at `place`.
    fn each_text(&mut self, each: &Each, place: &str, at: Location) -> String {
        let (binds, entry) = match &each.entry {
            Entry::Member(text) => ("temp5", self.text(text, &Spot::of("temp5"), at)),
            Entry::Pair(key, between, held) => {
                let key = self.text(key, &Spot::of("temp5"), at);
                let held = self.text(held, &Spot::of("temp6"), at);
                ("(temp5, temp6)", format!("{key}{}{held}", added(between)))
            }
        };
        let (one, more) = (&each.one, &each.more);
        let end = if one == more {
            added(more)
        } else {
            format!("temp2.push_str(if {place}.len() == 1 {{ {one:?} }} else {{ {more:?} }}); ")
        };
        format!(
            "if {place}.is_empty() {{ {}}} else {{ {}\
             for (temp4, {binds}) in {place}.iter().enumerate() {{ \
             if temp4 > 0 {{ {}}} {entry}}} {end}}} ",
            added(&each.empty),
            added(&each.open),
            added(&each.between)
        )
    }

    /// OPS-4. A call of the function that gives the text of `value`.
    fn declared_text(&mut self, of: &Declared, value: &Spot, at: Location) -> String {
        let lowered = self.lowered;
        let id = of.declaration;
        let instance = of.instance.and_then(|made| lowered.instances.at(made));
        let suffix = instance.map(|made| made.suffix.as_str());
        let Some(function) = lowered.functions.get(id, suffix) else {
            return self.no_text(&of.ty, at);
        };
        if !self.may_call(id.0, at) {
            return String::new();
        }
        // It takes the value as it is, and no option.
        let held = self.repr(&of.ty);
        let taken = function.locals.first().map(|given| self.repr(&given.ty));
        if function.parameters != 1 || held.is_none() || taken != Some(held) {
            return self.no_text(&of.ty, at);
        }
        self.piece.uses(
            (id.0, id.1, function.of.instance.clone()),
            at,
            self.names.core,
        );
        let path = self.names.path(self.module, id, instance);
        format!("temp2.push_str(&{path}({}.clone())?); ", value.text)
    }

    /// OUT-1, OUT-2. `write`, which gives nothing. Its arguments are evaluated in the
    /// order written, and all of them before it writes (EXPR-2).
    pub(super) fn write_text(&mut self, call: &Call, depth: usize) -> String {
        let mut text = String::from("{ ");
        for (_, argument) in evaluation(call) {
            let ty = match argument.parameter {
                0 => STR,
                1 => MEMBER,
                _ => "bool",
            };
            let from = self.argument(argument, &Repr::Scalar(ty), depth);
            let _ = write!(text, "let temp{}: {ty} = {from}; ", argument.parameter + 3);
        }
        if call.arguments.len() != 3 {
            return self.missing(call.site, "this call of `write`");
        }
        self.piece.rules = true;
        let _ = write!(
            text,
            "{OUTPUT}::write(&temp3, {}, temp5) }}",
            stream("temp4.index() == 0")
        );
        text
    }
}

/// OUT-1. The stream: standard output where `out` holds, and standard error otherwise.
pub(crate) fn stream(out: &str) -> String {
    format!("if {out} {{ {OUTPUT}::Stream::Out }} else {{ {OUTPUT}::Stream::Err }}")
}

/// The statement that adds `text` as it is.
fn added(text: &str) -> String {
    format!("temp2.push_str({text:?}); ")
}

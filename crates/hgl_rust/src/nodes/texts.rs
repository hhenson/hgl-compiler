//! Rust for the text of a value that has parts, of an enum's member and of a value whose
//! type has a conversion of the program's (FMT-5, OPS-4), and for `write` (OUT-1, OUT-2).
//! Part of the writer of value code.
//!
//! Lowering says what is written of each part (`hgl_lower::text`). The statements here
//! add it to one text, `temp2`, and copy no part that they only look at:
//!
//! ```text
//! list<i64>     temp2.push('['); for (temp4, temp5) in temp3.iter().enumerate() { .. }
//! Side          temp2.push_str(["buy", "sell"][temp3]);
//! Point         temp2.push_str(&crate::convert(temp3.clone())?);
//! ```
//!
//! What a loop or a `match` binds hides an outer binding only where that is not named
//! again.

use std::fmt::Write as _;

use hgl_analyser::{Scalar, Type};
use hgl_diagnostics::Location;
use hgl_lower::code::{Call, Value};
use hgl_lower::text::{self, Declared, Text};

use super::Writer;
use super::repr::{MEMBER, Repr};
use super::values::evaluation;
use crate::composites::member;
use crate::graphs::{CMP, STR, scalar_type};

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
            // A conversion of core's that has no row, and a part that has none.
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
                    value.value()
                };
                format!("temp2.push_str({names:?}[{index}]); ")
            }
            Text::Nullable(payload) => {
                let some = self.text(payload, &Spot::of("temp5"), at);
                format!(
                    "match {} {{ Some(temp5) => {{ {some}}} \
                     None => {{ temp2.push_str(\"null\"); }} }} ",
                    value.borrowed()
                )
            }
            Text::List(element) => {
                let each = self.text(element, &Spot::of("temp5"), at);
                let each = listed(place, "temp5", &each);
                format!("temp2.push('['); {each}temp2.push(']'); ")
            }
            Text::Set(element) => {
                let each = self.text(element, &Spot::of("temp5"), at);
                let each = listed(place, "temp5", &each);
                // EXPR-9. The comma tells `{1,}` and `{,}` from a block.
                format!(
                    "temp2.push('{{'); {each}if {place}.len() < 2 {{ temp2.push(','); }} \
                     temp2.push('}}'); "
                )
            }
            Text::Dict(key, held) => {
                let key = self.text(key, &Spot::of("temp5"), at);
                let held = self.text(held, &Spot::of("temp6"), at);
                let each = format!("{key}temp2.push_str(\": \"); {held}");
                let each = listed(place, "(temp5, temp6)", &each);
                format!(
                    "temp2.push('{{'); if {place}.is_empty() {{ temp2.push(':'); }} \
                     {each}temp2.push('}}'); "
                )
            }
            Text::Tuple(parts) => {
                let mut text = String::from("temp2.push('('); ");
                for (nth, part) in parts.iter().enumerate() {
                    if nth > 0 {
                        text.push_str("temp2.push_str(\", \"); ");
                    }
                    let held = Spot::own(format!("{place}{}", member(nth)));
                    text.push_str(&self.text(part, &held, at));
                }
                // EXPR-8. A tuple of one keeps its comma.
                let end = if parts.len() == 1 { ",)" } else { ")" };
                let _ = write!(text, "temp2.push_str({end:?}); ");
                text
            }
            Text::Declared(of) => self.declared_text(of, value, at),
        }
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
            stream("temp4 == 0")
        );
        text
    }
}

/// OUT-1. The stream: standard output where `out` holds, and standard error otherwise.
pub(crate) fn stream(out: &str) -> String {
    format!("if {out} {{ {OUTPUT}::Stream::Out }} else {{ {OUTPUT}::Stream::Err }}")
}

/// `each` for every entry of `place`, which `binds` names, with a comma between two.
fn listed(place: &str, binds: &str, each: &str) -> String {
    format!(
        "for (temp4, {binds}) in {place}.iter().enumerate() {{ \
         if temp4 > 0 {{ temp2.push_str(\", \"); }} {each}}} "
    )
}

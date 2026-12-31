//! Rust for a checked call of `format` (FMT-1 to FMT-5). The specifiers are
//! read here, by the crate whose functions write them as the program runs, and
//! stand in the generated code as constants: a program parses no pattern.
//!
//! A specifier or a type that those functions do not have is reported by name.

use std::fmt::Write as _;

use hgl_analyser::{Scalar, Type};
use hgl_diagnostics::Location;
use hgl_lower::code::{Format, FormatPart};
use hgl_value_rules::format::{Of, Spec};
use hgl_value_rules::pattern::{self, Part, Pattern};

use super::Writer;
use super::values::Repr;

/// Where the generated code finds the functions of a specifier.
const FORMAT: &str = "::hgl_value_rules::format";
/// Where it finds those of a date's, a time's and a duration's.
const PATTERN: &str = "::hgl_value_rules::pattern";

impl Writer<'_> {
    /// The text of the call at `at`. Each argument is evaluated once, in the
    /// order written, before any text is made (EXPR-2).
    pub(super) fn format(&mut self, plan: &Format, at: Location, depth: usize) -> String {
        let mut text = String::from("{ ");
        for (index, argument) in plan.arguments.iter().enumerate() {
            let value = &argument.value;
            let Some(repr) = Repr::of(&value.ty) else {
                return self.missing(
                    value.at,
                    format_args!("the type `{}` in `format`", value.ty),
                );
            };
            let operand = self.fitted(value, Some(repr), depth);
            let _ = write!(
                text,
                "let {}: {} = {operand}; ",
                temporary(index),
                repr.text()
            );
        }
        text.push_str("let mut temp2 = ::std::string::String::new(); ");
        for part in &plan.parts {
            match part {
                FormatPart::Text(literal) => {
                    let _ = write!(text, "temp2.push_str({literal:?}); ");
                }
                FormatPart::Field {
                    argument,
                    specifier,
                    ..
                } => {
                    let value = &plan.arguments[*argument].value;
                    let name = temporary(*argument);
                    text.push_str(&self.field(&name, &value.ty, specifier, value.at));
                }
                FormatPart::Clock { name, .. } => {
                    return self.missing(at, format_args!("the place `{{{name}}}` in `format`"));
                }
            }
        }
        text.push_str("::hgl_engine::types::Str::from(temp2) }");
        text
    }

    /// The statement that adds `value`, a Rust place of the type `ty`.
    fn field(&mut self, value: &str, ty: &Type, specifier: &str, at: Location) -> String {
        let scalar = match ty {
            // FMT-5: a value that is there has the text of its own type.
            Type::Nullable(inner) => {
                let some = self.field("*value", inner, specifier, at);
                return format!(
                    "if let Some(value) = &{value} {{ {some}}} else {{ temp2.push_str(\"null\"); }} "
                );
            }
            Type::Scalar(scalar) => *scalar,
            _ => return self.missing(at, format_args!("the type `{ty}` in `format`")),
        };
        self.piece.rules = true;
        let written = match scalar {
            Scalar::I64 => number(value, specifier, Of::I64, "format_i64"),
            Scalar::F64 => number(value, specifier, Of::F64, "format_f64"),
            Scalar::Bool => number(value, specifier, Of::Bool, "format_bool"),
            Scalar::Str => number(&format!("&{value}"), specifier, Of::Str, "format_str"),
            Scalar::Date => moment(value, specifier, pattern::Of::Date, "format_date"),
            Scalar::Time => moment(value, specifier, pattern::Of::Time, "format_time"),
            Scalar::Datetime => moment(value, specifier, pattern::Of::DateTime, "format_datetime"),
            Scalar::Duration => moment(value, specifier, pattern::Of::Duration, "format_duration"),
            _ => return self.missing(at, format_args!("the type `{ty}` in `format`")),
        };
        written.unwrap_or_else(|| {
            self.missing(
                at,
                format_args!("the specifier `{specifier}` of the type `{ty}` in `format`"),
            )
        })
    }
}

/// What holds the argument at `index`. `temp0` to `temp2` have other uses.
fn temporary(index: usize) -> String {
    format!("temp{}", index + 3)
}

/// FMT-4 for `i64`, `f64`, `bool` and `str`. `None` for a specifier that
/// [`Spec::read`] does not read.
fn number(value: &str, specifier: &str, of: Of, function: &str) -> Option<String> {
    let spec = spec(&Spec::read(specifier, of)?);
    Some(format!(
        "{FORMAT}::{function}(&mut temp2, {value}, {spec}); "
    ))
}

/// FMT-4 for `date`, `time`, `datetime` and `duration`.
fn moment(value: &str, specifier: &str, of: pattern::Of, function: &str) -> Option<String> {
    let read = Pattern::read(specifier, of)?;
    let layout = spec(&read.layout);
    let parts: Vec<_> = read.parts.iter().map(part).collect();
    let parts = parts.join(", ");
    Some(format!(
        "{PATTERN}::{function}(&mut temp2, {value}, {layout}, &[{parts}]); "
    ))
}

/// A specifier as a constant: the fields that differ from none being given.
fn spec(spec: &Spec) -> String {
    let default = Spec::DEFAULT;
    if *spec == default {
        return format!("&{FORMAT}::Spec::DEFAULT");
    }
    // `Debug` writes a variant with no fields as its name.
    let mut fields = String::new();
    if spec.fill != default.fill {
        let _ = write!(fields, "fill: {:?}, ", spec.fill);
    }
    if let Some(align) = spec.align {
        let _ = write!(fields, "align: Some({FORMAT}::Align::{align:?}), ");
    }
    if spec.sign != default.sign {
        let _ = write!(fields, "sign: {FORMAT}::Sign::{:?}, ", spec.sign);
    }
    if spec.alternate {
        fields.push_str("alternate: true, ");
    }
    if spec.zero {
        fields.push_str("zero: true, ");
    }
    if spec.width != default.width {
        let _ = write!(fields, "width: {}, ", spec.width);
    }
    if let Some(precision) = spec.precision {
        let _ = write!(fields, "precision: Some({precision}), ");
    }
    if spec.kind != default.kind {
        let _ = write!(fields, "kind: {FORMAT}::Kind::{:?}, ", spec.kind);
    }
    if spec.upper {
        fields.push_str("upper: true, ");
    }
    format!("&{FORMAT}::Spec {{ {fields}..{FORMAT}::Spec::DEFAULT }}")
}

/// A part of a temporal pattern as a constant.
fn part(part: &Part<'_>) -> String {
    let fraction = |name: &str, places: &pattern::Fraction| {
        format!("{PATTERN}::Part::{name}({PATTERN}::Fraction::{places:?})")
    };
    match part {
        Part::Second(places) => fraction("Second", places),
        Part::Clock(places) => fraction("Clock", places),
        Part::AllSeconds(places) => fraction("AllSeconds", places),
        // `Debug` writes the text as a Rust literal, and the rest have no fields.
        plain => format!("{PATTERN}::Part::{plain:?}"),
    }
}

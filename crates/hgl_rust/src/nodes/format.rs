//! Rust for a checked call of `format` (FMT-1 to FMT-5). The specifiers are
//! read here, by the crate whose functions write them as the program runs, and
//! stand in the generated code as constants: a program parses no pattern.
//!
//! A specifier or a type that those functions do not have is reported by name.

use std::fmt::Write as _;

use hgl_analyser::{Scalar, Type};
use hgl_diagnostics::Location;
use hgl_lower::code::{
    Format, FormatArgument, FormatConversion, FormatInput, FormatOption, FormatPart, ValueKind,
};
use hgl_lower::types::fields_of;
use hgl_value_rules::format::{Of, Spec};
use hgl_value_rules::pattern::{self, Part, Pattern};

use super::Writer;
use super::texts::{OUTPUT, Spot};
use crate::composites::member;
use crate::graphs::scalar_type;
use crate::program::place;

/// The time of the cycle in the code of a node, in microseconds (FMT-9). No local of
/// HGL has the name.
pub(crate) const CYCLE: &str = "cycle_now";
/// Whether value code can name the time of its cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cycle {
    /// It stands in no cycle.
    None,
    /// It can, as [`CYCLE`], and has not.
    Given,
    /// A text asks for it, so the code around has to bind the name.
    Read,
}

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
            // FMT-7, CAP-3. A place reads an input itself, and the clock is no value.
            if plan.clock == Some(index) || matches!(argument.input, FormatInput::Endpoint(_)) {
                continue;
            }
            let value = &argument.value;
            let Some(repr) = self.repr(&value.ty) else {
                return self.missing(
                    value.at,
                    format_args!("the type `{}` in `format`", value.ty),
                );
            };
            let operand = self.fitted(value, Some(&repr), depth);
            let _ = write!(
                text,
                "let {}: {} = {operand}; ",
                temporary(index),
                repr.text()
            );
        }
        // FMT-9. Every place of one text has the one reading of the clock.
        let wall_time = temporary(plan.arguments.len());
        let reads = |part: &FormatPart| matches!(part, FormatPart::Clock { name, .. } if name == "wall_time");
        if plan.parts.iter().any(reads) {
            // TYPE-2. A clock outside the years of a datetime fails the text.
            self.piece.fails = true;
            let at = place(self.lowered, self.module, at);
            let _ = write!(
                text,
                "let {wall_time} = {OUTPUT}::wall_time().map_err(|fault| crate::failed(fault, {at}))?; "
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
                    marked,
                    specifier,
                } => {
                    let name = temporary(*argument);
                    let argument = &plan.arguments[*argument];
                    let place = Place {
                        name: &name,
                        marked: *marked,
                        specifier,
                    };
                    text.push_str(&self.place(plan, argument, &place, depth));
                }
                FormatPart::Clock { name, specifier } => {
                    let time = match (name.as_str(), self.cycle) {
                        ("wall_time", _) => wall_time.clone(),
                        (_, Cycle::Given | Cycle::Read) => {
                            self.cycle = Cycle::Read;
                            format!(
                                "::hgl_value_rules::temporal::DateTime::from_micros({CYCLE}).unwrap()"
                            )
                        }
                        _ => {
                            let what = format!("the place `{{{name}}}` in `format`");
                            return self.missing(at, what);
                        }
                    };
                    let ty = Type::Scalar(Scalar::Datetime);
                    text.push_str(&self.field(&Spot::own(time), &ty, specifier, None, at));
                }
            }
        }
        text.push_str("::hgl_engine::types::Str::from(temp2) }");
        text
    }

    /// The statements that write one place, which `argument` fills.
    fn place(
        &mut self,
        plan: &Format,
        argument: &FormatArgument,
        place: &Place<'_>,
        depth: usize,
    ) -> String {
        let (at, name) = (argument.value.at, place.name);
        let conversion = argument.conversion.as_deref();
        // FMT-7, FMT-9. What says that it ticked, and its value where it has one.
        let (ticked, held, payload) = match &argument.input {
            FormatInput::Whole => {
                let value = Spot::own(name);
                return self.field(&value, &argument.value.ty, place.specifier, conversion, at);
            }
            FormatInput::Endpoint(payload) => {
                let local = argument.endpoint();
                let Some(local) =
                    local.filter(|_| scalar_type(self.lowered.program, payload).is_some())
                else {
                    return self.missing(
                        at,
                        format_args!("an input of the type `{payload}` in `format`"),
                    );
                };
                let view = self.view(local);
                let ticked = format!("{view}.modified()");
                (ticked, format!("{view}.value()"), payload)
            }
            FormatInput::Marked(payload) => {
                let fields = fields_of(self.lowered.program, &argument.value.ty);
                let found = |wanted: &str| {
                    let fields = fields.as_ref()?;
                    let nth = fields.iter().position(|(field, _)| field.name == wanted)?;
                    Some(format!("{name}{}", member(nth)))
                };
                let (Some(ticked), Some(value)) = (found("ticked"), found("value")) else {
                    return self.missing(at, "this `Marked` in `format`");
                };
                // A `T?` of a `U?` has one null alone.
                if matches!(payload, Type::Nullable(_)) {
                    return self.missing(
                        at,
                        format_args!("the type `{}` in `format`", argument.value.ty),
                    );
                }
                (ticked, format!("&{value}"), payload)
            }
        };
        let some = self.field(&Spot::of("temp5"), payload, place.specifier, conversion, at);
        let none = self.option(&plan.not_valid, at, depth);
        let mut text = String::new();
        if place.marked {
            let mark = self.option(&plan.ticked, at, depth);
            let _ = write!(text, "if {ticked} {{ temp2.push_str(&{mark}); }} ");
        }
        let _ = write!(
            text,
            "match {held} {{ Some(temp5) => {{ {some}}} None => {{ temp2.push_str(&{none}); }} }} "
        );
        text
    }

    /// FMT-7, FMT-9. The text that an option gives. Core's defaults are literals.
    fn option(&mut self, option: &FormatOption, at: Location, depth: usize) -> String {
        match option {
            FormatOption::Given(index) => temporary(*index),
            FormatOption::Default(default) => match &default.1 {
                value if matches!(value.kind, ValueKind::Literal(_)) => self.value(value, depth),
                _ => self.missing(at, "an option of `format` whose default is computed"),
            },
        }
    }

    /// The statements that add `value`, which has the type `ty`. `conversion` is what
    /// the analyser selected where that is no type of FMT-4.
    pub(super) fn field(
        &mut self,
        value: &Spot,
        ty: &Type,
        specifier: &str,
        conversion: Option<&FormatConversion>,
        at: Location,
    ) -> String {
        let scalar = match ty {
            // FMT-5: a value that is there has the text of its own type.
            Type::Nullable(inner) => {
                let some = self.field(&Spot::of("value"), inner, specifier, conversion, at);
                return format!(
                    "if let Some(value) = {} {{ {some}}} else {{ temp2.push_str(\"null\"); }} ",
                    value.borrowed()
                );
            }
            Type::Scalar(scalar) => *scalar,
            _ => return self.converted_field(value, ty, conversion, at),
        };
        self.piece.rules = true;
        let (held, borrowed) = (value.value(), value.borrowed());
        let written = match scalar {
            Scalar::I64 => number(&held, specifier, Of::I64, "format_i64"),
            Scalar::F64 => number(&held, specifier, Of::F64, "format_f64"),
            Scalar::Bool => number(&held, specifier, Of::Bool, "format_bool"),
            Scalar::Str => number(&borrowed, specifier, Of::Str, "format_str"),
            Scalar::Date => moment(&held, specifier, pattern::Of::Date, "format_date"),
            Scalar::Time => moment(&held, specifier, pattern::Of::Time, "format_time"),
            Scalar::Datetime => moment(&held, specifier, pattern::Of::DateTime, "format_datetime"),
            Scalar::Duration => moment(&held, specifier, pattern::Of::Duration, "format_duration"),
            // TEN-9. Its one text is that of its conversion.
            Scalar::Tenor if conversion.is_none() && specifier.is_empty() => Some(format!(
                "temp2.push_str(&::std::string::ToString::to_string({borrowed})); "
            )),
            _ => return self.converted_field(value, ty, conversion, at),
        };
        written.unwrap_or_else(|| {
            self.missing(
                at,
                format_args!("the specifier `{specifier}` of the type `{ty}` in `format`"),
            )
        })
    }

    /// FMT-5. The text of a value by the conversion to `str` of its type.
    fn converted_field(
        &mut self,
        value: &Spot,
        ty: &Type,
        conversion: Option<&FormatConversion>,
        at: Location,
    ) -> String {
        match conversion.map(|conversion| &conversion.call.kind) {
            Some(ValueKind::Call(call)) => self.converted_text(call, ty, value, at),
            _ => self.missing(at, format_args!("the type `{ty}` in `format`")),
        }
    }
}

/// A place of a pattern that an argument fills.
struct Place<'a> {
    /// What holds the argument.
    name: &'a str,
    /// It asks for the prefix of one that ticked (FMT-9).
    marked: bool,
    specifier: &'a str,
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

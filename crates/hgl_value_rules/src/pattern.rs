//! A `date`, a `time`, a `datetime` or a `duration` written as a specifier of
//! a format string says (core's FMT-4): `{:%Y-%m-%d}`, `{:>12%H:%M:%S.3}`.
//!
//! As a [`Spec`] is, a [`Pattern`] is read where the call is compiled, and its
//! parts can be written out as constants. What is written is held to the
//! hgraph target's texts by `runtime/hgraph/tests/text_cases.inc`. In one thing
//! the two differ, and FMT-4 does not say which is right: a width counts
//! characters here, as that of a `str` does. The fmt library, which pads there,
//! counts a wide one, as `日`, as two.

use std::fmt::Write;

use crate::format::{Align, Spec, count, pad};
use crate::temporal::{DAY, Date, DateTime, Duration, HOUR, MINUTE, SECOND, Time};
use crate::text::{date_text, datetime_text, duration_text, time_text};

/// The type a pattern is read for: FMT-4 admits other directives for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Of {
    /// `date`.
    Date,
    /// `time`.
    Time,
    /// `datetime`.
    DateTime,
    /// `duration`.
    Duration,
}

/// How much of the fraction of a second follows it. The digits after it are
/// dropped, not rounded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fraction {
    /// None: no precision, or `.0`.
    None,
    /// `.3`.
    Millis,
    /// `.6`.
    Micros,
    /// `.9`. The last three are zeros: a microsecond is the least there is.
    Nanos,
}

/// One part of a pattern, in the order written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part<'p> {
    /// Text between directives.
    Text(&'p str),
    /// `%%`: a percent sign.
    Percent,
    /// `%Y`: the year, of four digits.
    Year,
    /// `%y`: the last two digits of the year.
    ShortYear,
    /// `%m`: the month, `01` to `12`.
    Month,
    /// `%b`: the first three letters of the month's name.
    ShortMonthName,
    /// `%B`: the month's name.
    MonthName,
    /// `%d`: the day of the month, `01` to `31`.
    Day,
    /// `%e`: the same, with a space before a single digit.
    SpacedDay,
    /// `%a`: the first three letters of the name of the day of the week.
    ShortDayName,
    /// `%A`: the name of the day of the week.
    DayName,
    /// `%j` of a date: the day of the year, `001` to `366`.
    DayOfYear,
    /// `%F`: `%Y-%m-%d`.
    IsoDate,
    /// `%D`: `%m/%d/%y`.
    SlashedDate,
    /// `%H`: the hour, `00` to `23`. Of a duration, what its days leave.
    Hour,
    /// `%I`: the hour, `01` to `12`.
    ShortHour,
    /// `%p`: `AM` or `PM`.
    HalfDay,
    /// `%M`: the minute, `00` to `59`.
    Minute,
    /// `%S`: the second, `00` to `59`.
    Second(Fraction),
    /// `%R`: `%H:%M`.
    HourMinute,
    /// `%T`: `%H:%M:%S`.
    Clock(Fraction),
    /// `%j` of a duration: its whole days.
    Days,
    /// `%[H]`: the whole of a duration in hours, of two digits or more.
    AllHours,
    /// `%[M]`: in minutes.
    AllMinutes,
    /// `%[S]`: in seconds.
    AllSeconds(Fraction),
}

/// A specifier, `[[fill]align][width]` and then directives, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern<'p> {
    /// The fill, the alignment and the width of the whole field: a value
    /// stands at the left of it unless told. The rest is as in
    /// [`Spec::DEFAULT`].
    pub layout: Spec,
    /// The directives and the text between them. With none the value is
    /// written as FMT-5 says.
    pub parts: Vec<Part<'p>>,
}

impl<'p> Pattern<'p> {
    /// Reads `text`, what stands after the `:` of a place. It is `None` where
    /// FMT-4 does not admit it for a value of the type `of`.
    pub fn read(text: &'p str, of: Of) -> Option<Self> {
        let mut layout = Spec::DEFAULT;
        let rest = layout.read_alignment(text);
        // A `0` there asks for zeros, as before a number.
        if rest.starts_with('0') {
            return None;
        }
        let (width, mut rest) = count(rest)?;
        layout.width = width.unwrap_or(0);
        if !rest.is_empty() && !rest.starts_with('%') {
            return None;
        }
        let mut parts = Vec::new();
        while let Some((before, after)) = rest.split_once('%') {
            if !before.is_empty() {
                parts.push(Part::Text(before));
            }
            let (part, after) = directive(after, of)?;
            parts.push(part);
            rest = after;
        }
        if !rest.is_empty() {
            parts.push(Part::Text(rest));
        }
        Some(Self { layout, parts })
    }
}

/// Reads one directive after its `%`, and gives what is after it.
fn directive(text: &str, of: Of) -> Option<(Part<'static>, &str)> {
    let dated = matches!(of, Of::Date | Of::DateTime);
    let timed = !matches!(of, Of::Date);
    if let Some(unit) = text.strip_prefix('[') {
        if of != Of::Duration {
            return None;
        }
        let (unit, after) = unit.split_once(']')?;
        return match unit {
            "H" => Some((Part::AllHours, after)),
            "M" => Some((Part::AllMinutes, after)),
            "S" => fraction(after).map(|(places, after)| (Part::AllSeconds(places), after)),
            _ => None,
        };
    }
    let letter = text.chars().next()?;
    let after = &text[letter.len_utf8()..];
    let part = match letter {
        '%' => Part::Percent,
        'j' if of == Of::Duration => Part::Days,
        'Y' | 'y' | 'm' | 'b' | 'B' | 'd' | 'e' | 'a' | 'A' | 'j' | 'F' | 'D' if !dated => {
            return None;
        }
        'Y' => Part::Year,
        'y' => Part::ShortYear,
        'm' => Part::Month,
        'b' => Part::ShortMonthName,
        'B' => Part::MonthName,
        'd' => Part::Day,
        'e' => Part::SpacedDay,
        'a' => Part::ShortDayName,
        'A' => Part::DayName,
        'j' => Part::DayOfYear,
        'F' => Part::IsoDate,
        'D' => Part::SlashedDate,
        _ if !timed => return None,
        'H' => Part::Hour,
        'I' => Part::ShortHour,
        'p' => Part::HalfDay,
        'M' => Part::Minute,
        'R' => Part::HourMinute,
        'S' | 'T' => {
            let (places, after) = fraction(after)?;
            let part = if letter == 'S' {
                Part::Second(places)
            } else {
                Part::Clock(places)
            };
            return Some((part, after));
        }
        _ => return None,
    };
    Some((part, after))
}

/// Reads the precision that may follow a second: a `.` and one digit. A `.`
/// with no digit after it is text.
fn fraction(text: &str) -> Option<(Fraction, &str)> {
    let digits = text.strip_prefix('.').unwrap_or("");
    let mut written = digits.chars();
    let Some(digit) = written.next().filter(char::is_ascii_digit) else {
        return Some((Fraction::None, text));
    };
    let places = match digit {
        '0' => Fraction::None,
        '3' => Fraction::Millis,
        '6' => Fraction::Micros,
        '9' => Fraction::Nanos,
        _ => return None,
    };
    let after = written.as_str();
    (!after.starts_with(|next: char| next.is_ascii_digit())).then_some((places, after))
}

/// Adds `value` as a pattern of that layout and those parts says.
pub fn format_date(out: &mut String, value: Date, layout: &Spec, parts: &[Part<'_>]) {
    let fields = Fields {
        date: value,
        ..Fields::default()
    };
    field(out, layout, parts, fields, |out| date_text(out, value));
}

/// Adds `value` as a pattern of that layout and those parts says.
pub fn format_time(out: &mut String, value: Time, layout: &Spec, parts: &[Part<'_>]) {
    let fields = Fields {
        micros: value.micros().unsigned_abs(),
        ..Fields::default()
    };
    field(out, layout, parts, fields, |out| time_text(out, value));
}

/// Adds `value` as a pattern of that layout and those parts says.
pub fn format_datetime(out: &mut String, value: DateTime, layout: &Spec, parts: &[Part<'_>]) {
    let fields = Fields {
        date: value.date(),
        micros: value.time().micros().unsigned_abs(),
        negative: false,
    };
    field(out, layout, parts, fields, |out| datetime_text(out, value));
}

/// Adds `value` as a pattern of that layout and those parts says. The `-` of
/// one below zero stands before the first number of it.
pub fn format_duration(out: &mut String, value: Duration, layout: &Spec, parts: &[Part<'_>]) {
    let fields = Fields {
        micros: value.micros().unsigned_abs(),
        negative: value.micros() < 0,
        ..Fields::default()
    };
    field(out, layout, parts, fields, |out| duration_text(out, value));
}

/// What the directives read of a value. FMT-4 admits none that reads what the
/// value has not.
#[derive(Clone, Copy, Default)]
struct Fields {
    date: Date,
    /// The time of day, or the whole of a duration without its sign.
    micros: u64,
    /// Whether a `-` is still to be written.
    negative: bool,
}

/// Adds a field: the parts, or `plain` where there are none, and what fills the
/// places left over.
fn field(
    out: &mut String,
    layout: &Spec,
    parts: &[Part<'_>],
    mut fields: Fields,
    plain: impl Fn(&mut String),
) {
    let start = out.len();
    if parts.is_empty() {
        plain(out);
    }
    for part in parts {
        fields.push(out, *part);
    }
    if layout.width > 0 {
        let length = out[start..].chars().count();
        pad(out, start, length, Align::Left, layout);
    }
}

impl Fields {
    fn push(&mut self, out: &mut String, part: Part<'_>) {
        const DAYS: [&str; 7] = [
            "Sunday",
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
        ];
        const MONTHS: [&str; 12] = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ];
        let number = !matches!(part, Part::Text(_) | Part::Percent | Part::HalfDay);
        if number && std::mem::take(&mut self.negative) {
            out.push('-');
        }
        let (year, month, day) = self.date.parts();
        // Each count is one of a day, an hour or a minute, and never negative.
        let of_week = || DAYS[self.date.of_week() as usize];
        let of_year = || MONTHS[month as usize - 1];
        let whole = |unit: i64| self.micros / unit.unsigned_abs();
        let (hour, minute, second) = (whole(HOUR) % 24, whole(MINUTE) % 60, whole(SECOND) % 60);
        // Writing to a `String` cannot fail.
        let _ = match part {
            Part::Text(text) => out.write_str(text),
            Part::Percent => out.write_str("%"),
            Part::Year => write!(out, "{year:04}"),
            Part::ShortYear => write!(out, "{:02}", year % 100),
            Part::Month => write!(out, "{month:02}"),
            Part::ShortMonthName => out.write_str(&of_year()[..3]),
            Part::MonthName => out.write_str(of_year()),
            Part::Day => write!(out, "{day:02}"),
            Part::SpacedDay => write!(out, "{day:2}"),
            Part::ShortDayName => out.write_str(&of_week()[..3]),
            Part::DayName => out.write_str(of_week()),
            Part::DayOfYear => write!(out, "{:03}", self.date.of_year()),
            Part::IsoDate => write!(out, "{year:04}-{month:02}-{day:02}"),
            Part::SlashedDate => write!(out, "{month:02}/{day:02}/{:02}", year % 100),
            Part::Hour => write!(out, "{hour:02}"),
            Part::ShortHour => write!(out, "{:02}", (hour + 11) % 12 + 1),
            Part::HalfDay => out.write_str(if hour < 12 { "AM" } else { "PM" }),
            Part::Minute => write!(out, "{minute:02}"),
            Part::Second(_) => write!(out, "{second:02}"),
            Part::HourMinute => write!(out, "{hour:02}:{minute:02}"),
            Part::Clock(_) => write!(out, "{hour:02}:{minute:02}:{second:02}"),
            Part::Days => write!(out, "{}", whole(DAY)),
            Part::AllHours => write!(out, "{:02}", whole(HOUR)),
            Part::AllMinutes => write!(out, "{:02}", whole(MINUTE)),
            Part::AllSeconds(_) => write!(out, "{:02}", whole(SECOND)),
        };
        if let Part::Second(places) | Part::Clock(places) | Part::AllSeconds(places) = part {
            let fraction = self.micros % SECOND.unsigned_abs();
            let _ = match places {
                Fraction::None => Ok(()),
                Fraction::Millis => write!(out, ".{:03}", fraction / 1000),
                Fraction::Micros => write!(out, ".{fraction:06}"),
                Fraction::Nanos => write!(out, ".{fraction:06}000"),
            };
        }
    }
}

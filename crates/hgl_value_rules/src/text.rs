//! Operations on Unicode text and the text of scalar values, shared by
//! the analyser and Rust transpiler.
//!
//! The formatting helpers append to a `String`, so a text made of parts,
//! as `format` makes one, uses a single buffer.

use std::fmt::Write;

use crate::Fault;
use crate::compare::CmpResult;
use crate::temporal::{CivilDateTime, DAY, Date, DateTime, Duration, HOUR, MINUTE, SECOND, Time};

/// Counts Unicode code points (COLL-1, FMT-4).
pub fn len(value: &str) -> i64 {
    // A Rust string slice fits in isize::MAX bytes. There are no more code points.
    value.chars().count() as i64
}

/// Joins the two texts in order (OPS-1).
pub fn concat(left: &str, right: &str) -> String {
    [left, right].concat()
}

/// Repeats text, failing for a negative count even if the text is empty
/// (OPS-1). Capacity and allocation limits are Rust's.
pub fn repeat(value: &str, count: i64) -> Result<String, Fault> {
    if count < 0 {
        return Err(Fault::OutOfRange);
    }
    if value.is_empty() {
        return Ok(String::new());
    }
    Ok(value.repeat(usize::try_from(count).expect("text repetition exceeds string capacity")))
}

/// Orders text by code point (OPS-2, OPS-3). UTF-8 preserves this order.
/// Core's default equality is the equal outcome (OPS-12).
pub fn compare(left: &str, right: &str) -> CmpResult {
    CmpResult::from_order(Some(left.cmp(right)))
}

/// Gives the decimal text of an integer (OPS-6).
pub fn str_of_i64(value: i64) -> String {
    let mut out = String::new();
    i64_text(&mut out, value);
    out
}

/// Gives the shortest round-tripping text of a float, with OPS-6's layout
/// and spellings.
pub fn str_of_f64(value: f64) -> String {
    let mut out = String::new();
    f64_text(&mut out, value);
    out
}

/// Gives the text of a Boolean (OPS-6).
pub fn str_of_bool(value: bool) -> String {
    value.to_string()
}

/// Adds the decimal digits of `value`, after a `-` where it is below zero
/// (OPS-6).
pub fn i64_text(out: &mut String, value: i64) {
    // Writing to a `String` cannot fail: `let _` says that the result, which
    // `write!` always has, is left unread.
    let _ = write!(out, "{value}");
}

/// Adds the shortest decimal text that reads back as `value`, always with a
/// `.` or an exponent (OPS-6). It has an exponent from 1e16 up and below
/// 1e-4. A NaN is `nan` whatever its sign, and the infinities are `inf` and
/// `-inf`.
///
/// Of two shortest texts equally near the value it is the one whose last
/// digit is even, as `std::to_chars` of C++ gives. OPS-6 does not say which.
pub fn f64_text(out: &mut String, value: f64) {
    let size = value.abs();
    if value.is_nan() {
        out.push_str("nan");
    } else if value.is_infinite() {
        out.push_str(if value < 0.0 { "-inf" } else { "inf" });
    } else if size >= 1e16 || (size < 1e-4 && size != 0.0) {
        // Rust's `e` form is the language's: `1e21`, `1.5e-7`.
        push_shortest(
            out,
            value,
            |out| write!(out, "{value:e}"),
            |out, decimals| write!(out, "{value:.decimals$e}"),
        );
    } else if value.fract() == 0.0 {
        // Rust writes 3.0 as `3`. Below 1e16 a whole number is written
        // exactly, so no two texts are equally near it.
        let _ = write!(out, "{value}.0");
    } else {
        push_shortest(
            out,
            value,
            |out| write!(out, "{value}"),
            |out, decimals| write!(out, "{value:.decimals$}"),
        );
    }
}

/// Adds what `shortest` writes of `value`, or, where another text of the same
/// length is as near, the even one of the two.
///
/// Rust's shortest form takes the upper one: of `1266811429.53515625` it gives
/// `1266811429.5351563`, and C++ `1266811429.5351562`. `rounded` is given a
/// number of digits after the point and writes the value rounded once to that
/// many, a tie to the even digit. Where that differs from the shortest text
/// and still reads back as `value`, there was a tie. A power of two can have
/// one that does not read back: the numbers below it are the closer ones.
fn push_shortest(
    out: &mut String,
    value: f64,
    shortest: impl Fn(&mut String) -> std::fmt::Result,
    rounded: impl Fn(&mut String, usize) -> std::fmt::Result,
) {
    /// The length of a text of 15 digits and a point, the least that can be
    /// one of two. No two decimals of up to 15 digits read as one `f64`, and
    /// in a tie the value itself is a decimal of one digit more that reads as
    /// the same one.
    const LEAST: usize = 16;
    let start = out.len();
    let _ = shortest(out);
    let end = out.len();
    let written = &out[start..];
    let digits = written.split('e').next().unwrap_or(written);
    let Some(point) = digits.find('.').filter(|_| digits.len() >= LEAST) else {
        return;
    };
    let _ = rounded(out, digits.len() - point - 1);
    let (first, second) = out[start..].split_at(end - start);
    if first != second && second.parse() == Ok(value) {
        out.replace_range(start..end, "");
    } else {
        out.truncate(end);
    }
}

/// Adds `value` as an HGL string literal in double quotes, with the escapes
/// of FMT-5: that is what `{:?}` writes (FMT-4), and a `str` inside a
/// compound value.
pub fn quoted(out: &mut String, value: &str) {
    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            // Not `is_control`, which takes U+0080 to U+009F as well: FMT-5
            // writes those as they are.
            '\0'..='\u{1f}' | '\u{7f}' => {
                let _ = write!(out, "\\u{{{:x}}}", u32::from(character));
            }
            _ => out.push(character),
        }
    }
    out.push('"');
}

/// Adds `value` in its ISO 8601 form, `2026-11-22` (FMT-5).
pub fn date_text(out: &mut String, value: Date) {
    let (year, month, day) = value.parts();
    let _ = write!(out, "{year:04}-{month:02}-{day:02}");
}

/// Adds `value` in its ISO 8601 form, `09:30:00`, with the six digits of the
/// fraction of its second where that is not zero (FMT-5).
pub fn time_text(out: &mut String, value: Time) {
    let micros = value.micros();
    let (minutes, rest) = (micros / MINUTE, micros % MINUTE);
    let (second, fraction) = (rest / SECOND, rest % SECOND);
    let _ = write!(out, "{:02}:{:02}:{second:02}", minutes / 60, minutes % 60);
    if fraction != 0 {
        let _ = write!(out, ".{fraction:06}");
    }
}

/// Adds `value` in its ISO 8601 form, `2026-11-22T09:30:00Z` (FMT-5).
pub fn datetime_text(out: &mut String, value: DateTime) {
    date_text(out, value.date());
    out.push('T');
    time_text(out, value.time());
    out.push('Z');
}

/// Adds `value` as its literal is, a whole number of each unit that is not
/// zero, the largest first, after a `-` where it is below zero: `1h30m`,
/// `-250ms`, and `0s` for none (FMT-5).
pub fn duration_text(out: &mut String, value: Duration) {
    const UNITS: [(i64, &str); 6] = [
        (DAY, "d"),
        (HOUR, "h"),
        (MINUTE, "m"),
        (SECOND, "s"),
        (1000, "ms"),
        (1, "us"),
    ];
    let mut left = value.micros().unsigned_abs();
    if left == 0 {
        return out.push_str("0s");
    }
    if value.micros() < 0 {
        out.push('-');
    }
    for (size, unit) in UNITS {
        let size = size.unsigned_abs();
        if left >= size {
            let _ = write!(out, "{}{unit}", left / size);
            left %= size;
        }
    }
}

/// Adds `value` as a program writes it, `@2026-11-22`: in what a failure says,
/// and in an application's result. A `duration` is its own literal.
pub fn date_literal(out: &mut String, value: Date) {
    out.push('@');
    date_text(out, value);
}

/// Adds `value` as a program writes it, `@09:30` or `@09:30:00.25`: with no
/// seconds where they are zero, and no zeros at the end of their fraction.
pub fn time_literal(out: &mut String, value: Time) {
    out.push('@');
    short_time(out, value);
}

/// Adds `value` as a program writes it, `@2026-11-22T09:30Z`.
pub fn datetime_literal(out: &mut String, value: DateTime) {
    date_literal(out, value.date());
    out.push('T');
    short_time(out, value.time());
    out.push('Z');
}

/// Adds `value` as a program writes it, `@2026-11-22T09:30`.
pub fn civil_datetime_literal(out: &mut String, value: CivilDateTime) {
    date_literal(out, value.date());
    out.push('T');
    short_time(out, value.time());
}

/// Adds a time with what it can do without left out.
fn short_time(out: &mut String, value: Time) {
    time_text(out, value);
    let micros = value.micros();
    if micros % SECOND != 0 {
        out.truncate(out.trim_end_matches('0').len());
    } else if micros % MINUTE == 0 {
        out.truncate(out.len() - ":00".len());
    }
}

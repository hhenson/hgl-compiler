//! The text of a value with no specifier (core's FMT-5 and OPS-6), and a
//! `str` as a literal.
//!
//! Each function adds to the end of a `String`, so that a text made of parts,
//! as `format` makes one, is built in one allocation. A `bool` needs no
//! function: Rust writes `true` and `false` too.

use std::fmt::Write;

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

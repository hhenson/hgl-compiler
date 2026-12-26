//! A value written as a specifier of a format string says (core's FMT-4), for
//! `i64`, `f64`, `bool` and `str`.
//!
//! FMT-4 takes its specifiers from the fmt library. Here is what version 12.1
//! of it, which the hgraph target uses, writes;
//! `runtime/hgraph/tests/text_cases.inc` holds both to the same texts. Two
//! forms of an `f64` are the rule's here and not that library's:
//!
//! - `#` with neither a letter nor a precision leaves the FMT-5 text.
//! - A precision is given in full. The library makes at most 767 digits from
//!   the first that is not zero on. Where more are asked for it adds too few
//!   zeros with `f`, and with `#` and `g` for a number below 1.
//!
//! And [`Spec::read`] says what is not read.
//!
//! A format string is read where the call is compiled (FMT-3), so a program
//! never reads a specifier: the compiler calls [`Spec::read`] and gives the
//! program the [`Spec`]. The specifiers of `date`, `time`, `datetime` and
//! `duration` are in [`mod@crate::pattern`].

use std::fmt::Write;

use crate::text::{f64_text, quoted};

/// The type a specifier is read for: FMT-4 admits other ones for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Of {
    /// `i64`.
    I64,
    /// `f64`.
    F64,
    /// `bool`.
    Bool,
    /// `str`.
    Str,
}

/// Where a value stands in a field wider than it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// `<`: the value first.
    Left,
    /// `^`: the value in the middle, one place to the left where the places
    /// left over are odd.
    Centre,
    /// `>`: the value last.
    Right,
}

/// What stands before a number that is not below zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    /// `-`, or no sign in the specifier: nothing.
    Minus,
    /// `+`: a `+`.
    Plus,
    /// A space: a space.
    Space,
}

/// The type letter of a specifier, whether small or a capital.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// None. An `f64` with no precision either is written as FMT-5 says.
    Default,
    /// `d`.
    Decimal,
    /// `x`.
    Hexadecimal,
    /// `o`.
    Octal,
    /// `b`.
    Binary,
    /// `e`.
    Exponent,
    /// `f`.
    Fixed,
    /// `g`.
    General,
    /// `a`: the bits of an `f64`, in hexadecimal digits and a power of two.
    HexadecimalFloat,
    /// `s`.
    Text,
    /// `?`: the literal of a `str`.
    Quoted,
}

/// A specifier, `[[fill]align][sign][#][0][width][.precision][type]`, read.
///
/// Its fields are public so that a compiler can write one out as a constant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spec {
    /// What fills the places left over, a space with none given.
    pub fill: char,
    /// The alignment, where one is given. With none a number is at the
    /// right, and a text at the left.
    pub align: Option<Align>,
    /// What stands before a number that is not below zero.
    pub sign: Sign,
    /// `#`: a base has its prefix, and an `f64` its point and its zeros.
    pub alternate: bool,
    /// `0`: zeros after the sign fill the places left over. It says nothing
    /// beside an alignment, nor for an infinity or a NaN.
    pub zero: bool,
    /// The least number of characters.
    pub width: usize,
    /// The digits of an `f64`, or the most characters of a `str`.
    pub precision: Option<usize>,
    /// The type letter.
    pub kind: Kind,
    /// Whether the letter is a capital: then each letter written is one.
    pub upper: bool,
}

impl Spec {
    /// The specifier with nothing in it.
    pub const DEFAULT: Self = Self {
        fill: ' ',
        align: None,
        sign: Sign::Minus,
        alternate: false,
        zero: false,
        width: 0,
        precision: None,
        kind: Kind::Default,
        upper: false,
    };

    /// Reads `text`, what stands after the `:` of a place. It is `None` where
    /// FMT-4 does not admit it for a value of the type `of`.
    ///
    /// `?` is read alone only: what it writes beside a width or a precision
    /// is open (hgl_core#150).
    pub fn read(text: &str, of: Of) -> Option<Self> {
        let mut spec = Self::DEFAULT;
        let number = matches!(of, Of::I64 | Of::F64);
        if text == "?" {
            spec.kind = Kind::Quoted;
            return (of == Of::Str).then_some(spec);
        }
        let mut rest = spec.read_alignment(text);
        for (letter, sign) in [('-', Sign::Minus), ('+', Sign::Plus), (' ', Sign::Space)] {
            if let Some(after) = rest.strip_prefix(letter) {
                if !number {
                    return None;
                }
                spec.sign = sign;
                rest = after;
                break;
            }
        }
        if let Some(after) = rest.strip_prefix('#') {
            if of == Of::Str {
                return None;
            }
            spec.alternate = true;
            rest = after;
        }
        if let Some(after) = rest.strip_prefix('0') {
            // A second one is no width: that begins with another digit.
            if !number || after.starts_with('0') {
                return None;
            }
            spec.zero = true;
            rest = after;
        }
        let (width, after) = count(rest)?;
        spec.width = width.unwrap_or(0);
        rest = after;
        if let Some(after) = rest.strip_prefix('.') {
            if !matches!(of, Of::F64 | Of::Str) {
                return None;
            }
            let (precision, after) = count(after)?;
            spec.precision = Some(precision?);
            rest = after;
        }
        spec.kind = match (rest, of) {
            ("", _) => Kind::Default,
            ("d", Of::I64 | Of::Bool) => Kind::Decimal,
            ("x" | "X", Of::I64 | Of::Bool) => Kind::Hexadecimal,
            ("o", Of::I64 | Of::Bool) => Kind::Octal,
            ("b" | "B", Of::I64 | Of::Bool) => Kind::Binary,
            ("e" | "E", Of::F64) => Kind::Exponent,
            ("f" | "F", Of::F64) => Kind::Fixed,
            ("g" | "G", Of::F64) => Kind::General,
            ("a" | "A", Of::F64) => Kind::HexadecimalFloat,
            ("s", Of::Bool | Of::Str) => Kind::Text,
            _ => return None,
        };
        spec.upper = rest.starts_with(|letter: char| letter.is_ascii_uppercase());
        Some(spec)
    }

    /// Takes the fill and the alignment that `text` may begin with. Gives what
    /// is after them.
    pub(crate) fn read_alignment<'t>(&mut self, text: &'t str) -> &'t str {
        let mut characters = text.chars();
        let (first, second) = (characters.next(), characters.next());
        if let (Some(fill), Some(align)) = (first, second.and_then(alignment)) {
            self.fill = fill;
            self.align = Some(align);
            &text[fill.len_utf8() + 1..]
        } else if let Some(align) = first.and_then(alignment) {
            self.align = Some(align);
            &text[1..]
        } else {
            text
        }
    }
}

/// The alignment `letter` writes.
fn alignment(letter: char) -> Option<Align> {
    match letter {
        '<' => Some(Align::Left),
        '^' => Some(Align::Centre),
        '>' => Some(Align::Right),
        _ => None,
    }
}

/// The digits `text` begins with, as a number, and what is after them. It is
/// `None` where the library refuses them: a number above the greatest `int`,
/// or more digits than that one has, 10, though the first ones be zeros.
pub(crate) fn count(text: &str) -> Option<(Option<usize>, &str)> {
    let end = text
        .find(|letter: char| !letter.is_ascii_digit())
        .unwrap_or(text.len());
    let (digits, after) = text.split_at(end);
    if digits.is_empty() {
        return Some((None, after));
    }
    if digits.len() > 10 {
        return None;
    }
    let number = digits.parse::<i32>().ok()?;
    Some((usize::try_from(number).ok(), after))
}

/// Adds `value` as `spec` says.
pub fn format_i64(out: &mut String, value: i64, spec: &Spec) {
    let start = out.len();
    push_sign(out, value < 0, spec);
    let size = value.unsigned_abs();
    let (small, capital) = match spec.kind {
        Kind::Hexadecimal => ("0x", "0X"),
        Kind::Binary => ("0b", "0B"),
        // The `0` of an octal number is a digit of it: zero has it already.
        Kind::Octal if size != 0 => ("0", "0"),
        _ => ("", ""),
    };
    if spec.alternate {
        out.push_str(if spec.upper { capital } else { small });
    }
    let digits = out.len();
    let _ = match spec.kind {
        Kind::Hexadecimal if spec.upper => write!(out, "{size:X}"),
        Kind::Hexadecimal => write!(out, "{size:x}"),
        Kind::Octal => write!(out, "{size:o}"),
        Kind::Binary => write!(out, "{size:b}"),
        _ => write!(out, "{size}"),
    };
    pad_number(out, start, digits, spec);
}

/// Adds `value` as `spec` says: with a letter of a number, as 1 or 0.
pub fn format_bool(out: &mut String, value: bool, spec: &Spec) {
    if matches!(spec.kind, Kind::Default | Kind::Text) {
        let start = out.len();
        out.push_str(if value { "true" } else { "false" });
        let length = out.len() - start;
        pad(out, start, length, Align::Left, spec);
    } else {
        format_i64(out, i64::from(value), spec);
    }
}

/// Adds `value` as `spec` says. FMT-4: "Width and precision of a `str` count
/// its characters."
pub fn format_str(out: &mut String, value: &str, spec: &Spec) {
    if spec.kind == Kind::Quoted {
        return quoted(out, value);
    }
    let kept = match spec.precision {
        // The byte at which the first character that is left out begins.
        Some(most) => value
            .char_indices()
            .nth(most)
            .map_or(value, |(end, _)| &value[..end]),
        None => value,
    };
    let start = out.len();
    out.push_str(kept);
    if spec.width > 0 {
        pad(out, start, kept.chars().count(), Align::Left, spec);
    }
}

/// The digits after the point that an `f64` has at most: those of the least
/// one, 2^-1074. A precision above it adds zeros. Rust takes none above
/// `u16::MAX`.
const MOST_DECIMALS: usize = 1074;

/// Adds `value` as `spec` says. With a precision it is the exact value rounded
/// once: a tie goes to the even digit, but in the hexadecimal form away from
/// zero.
pub fn format_f64(out: &mut String, value: f64, spec: &Spec) {
    let start = out.len();
    let default = spec.kind == Kind::Default && spec.precision.is_none();
    // FMT-4: with neither a letter nor a precision, the sign and the layout
    // are of the FMT-5 text, and in that a NaN has no sign (OPS-6). A letter
    // is the library's, which writes the sign of a NaN.
    let negative = value.is_sign_negative() && !(default && value.is_nan());
    push_sign(out, negative, spec);
    let digits = out.len();
    let size = value.abs();
    if !value.is_finite() {
        out.push_str(match (value.is_nan(), spec.upper) {
            (true, false) => "nan",
            (true, true) => "NAN",
            (false, false) => "inf",
            (false, true) => "INF",
        });
        let length = out.len() - start;
        if default {
            return pad(out, start, length, Align::Right, spec);
        }
        // Zeros are for digits: the library fills with spaces instead. With
        // a letter it also puts these at the left, as no other number,
        // unless `0` was asked for.
        let fill = if spec.fill == '0' { ' ' } else { spec.fill };
        let place = if spec.zero { Align::Right } else { Align::Left };
        return pad(out, start, length, place, &Spec { fill, ..*spec });
    }
    let precision = spec.precision.unwrap_or(6);
    match spec.kind {
        Kind::Fixed => push_fixed(out, size, precision, spec.alternate),
        Kind::Exponent => {
            let power = push_significant(out, size, precision);
            push_power(out, digits, power, precision, spec);
        }
        Kind::HexadecimalFloat => push_hexadecimal(out, size, spec),
        _ if default => f64_text(out, size),
        // A precision with no letter is that of `g`.
        _ => push_general(out, size, precision.max(1), spec),
    }
    pad_number(out, start, digits, spec);
}

/// Adds the sign of a number.
fn push_sign(out: &mut String, negative: bool, spec: &Spec) {
    match spec.sign {
        _ if negative => out.push('-'),
        Sign::Minus => {}
        Sign::Plus => out.push('+'),
        Sign::Space => out.push(' '),
    }
}

/// Adds `size` with `decimals` digits after its point.
fn push_fixed(out: &mut String, size: f64, decimals: usize, point: bool) {
    let written = decimals.min(MOST_DECIMALS);
    let _ = write!(out, "{size:.written$}");
    if decimals == 0 && point {
        out.push('.');
    }
    push_repeated(out, '0', decimals - written);
}

/// Adds the first digit of `size`, and `decimals` after it, or as many as it
/// can have, with the point between them. It gives the power of ten that the
/// text is to be multiplied by.
fn push_significant(out: &mut String, size: f64, decimals: usize) -> i32 {
    let start = out.len();
    let written = decimals.min(MOST_DECIMALS);
    let _ = write!(out, "{size:.written$e}");
    let Some(mark) = out[start..].rfind('e').map(|at| start + at) else {
        unreachable!("Rust's `e` form has an exponent")
    };
    let power = out[mark + 1..].parse().unwrap_or(0);
    out.truncate(mark);
    power
}

/// Adds what is after the digits of the `e` form, which begin at `digits`:
/// the zeros left of `decimals`, and the exponent, of two digits or more.
fn push_power(out: &mut String, digits: usize, power: i32, decimals: usize, spec: &Spec) {
    if spec.alternate && out.len() - digits == 1 {
        out.push('.');
    }
    push_repeated(out, '0', decimals.saturating_sub(MOST_DECIMALS));
    let letter = if spec.upper { 'E' } else { 'e' };
    let sign = if power < 0 { '-' } else { '+' };
    let _ = write!(out, "{letter}{sign}{:02}", power.unsigned_abs());
}

/// Adds `size` with `significant` digits, 1 or more, in the form of `g`: with
/// an exponent where that is below -4 or not below the number of digits, and
/// with no zeros at the end unless `#` asks for them.
fn push_general(out: &mut String, size: f64, significant: usize, spec: &Spec) {
    let digits = out.len();
    // The exponent is that of the rounded number: 9.99 to two digits is 10.
    let power = push_significant(out, size, significant - 1);
    let whole = i64::from(power);
    // More digits than an `i64` counts no specifier asks for.
    let count = i64::try_from(significant).unwrap_or(i64::MAX);
    if whole < -4 || whole >= count {
        if spec.alternate {
            push_power(out, digits, power, significant - 1, spec);
        } else {
            trim_zeros(out, digits);
            push_power(out, digits, power, 0, spec);
        }
        return;
    }
    // Written again with its point where it belongs: the last digit is the
    // same one, so the rounding is as well.
    out.truncate(digits);
    let decimals = usize::try_from(count - 1 - whole).unwrap_or(0);
    if spec.alternate {
        push_fixed(out, size, decimals, true);
    } else {
        push_fixed(out, size, decimals.min(MOST_DECIMALS), false);
        trim_zeros(out, digits);
    }
}

/// Takes the zeros at the end of a fraction away, and a point left last. The
/// number begins at `digits`.
fn trim_zeros(out: &mut String, digits: usize) {
    if out[digits..].contains('.') {
        let kept = out.trim_end_matches('0').trim_end_matches('.').len();
        out.truncate(kept);
    }
}

/// Adds `size` as `0x`, its bits as hexadecimal digits and a power of two.
fn push_hexadecimal(out: &mut String, size: f64, spec: &Spec) {
    /// The hexadecimal digits of the fraction of an `f64`, 52 bits.
    const DIGITS: usize = 13;
    let bits = size.to_bits();
    let fraction = bits & ((1 << 52) - 1);
    // An `f64` keeps its exponent plus 1023. One that keeps 0 is zero or a
    // subnormal: it has the exponent of 1 and no leading 1.
    let kept = bits >> 52;
    let exponent = i64::try_from(kept.max(1)).unwrap_or(0) - 1023;
    let mut significand = fraction | (u64::from(kept != 0) << 52);
    let mut shown = DIGITS;
    if let Some(precision) = spec.precision.filter(|asked| *asked < DIGITS) {
        // The library rounds a digit of 8 up whatever follows it, and lets
        // the leading 1 become a 2.
        let left_out = 4 * (DIGITS - precision);
        significand = (significand + (1 << (left_out - 1))) >> left_out << left_out;
        shown = precision;
    }
    let mut digits = format!("{fraction:013x}", fraction = significand & ((1 << 52) - 1));
    digits.truncate(shown);
    digits.truncate(digits.trim_end_matches('0').len());
    let start = out.len();
    let _ = write!(out, "0x{}", significand >> 52);
    let asked = spec.precision.unwrap_or(0);
    if spec.alternate || !digits.is_empty() || asked > 0 {
        out.push('.');
    }
    out.push_str(&digits);
    push_repeated(out, '0', asked.saturating_sub(digits.len()));
    let _ = write!(out, "p{exponent:+}");
    if spec.upper {
        out[start..].make_ascii_uppercase();
    }
}

/// Lays out a number whose sign, if any, is at `start` and whose digits begin
/// at `digits`: with zeros between the two where `spec` asks for them.
fn pad_number(out: &mut String, start: usize, digits: usize, spec: &Spec) {
    // Its characters are all ASCII, a byte each.
    let length = out.len() - start;
    if spec.zero && spec.align.is_none() {
        insert_repeated(out, digits, '0', spec.width.saturating_sub(length));
    } else {
        pad(out, start, length, Align::Right, spec);
    }
}

/// Fills the field that begins at `start` and holds `length` characters.
pub(crate) fn pad(out: &mut String, start: usize, length: usize, unless_told: Align, spec: &Spec) {
    let left_over = spec.width.saturating_sub(length);
    if left_over == 0 {
        return;
    }
    let before = match spec.align.unwrap_or(unless_told) {
        Align::Left => 0,
        Align::Centre => left_over / 2,
        Align::Right => left_over,
    };
    insert_repeated(out, start, spec.fill, before);
    push_repeated(out, spec.fill, left_over - before);
}

/// Adds `character` `times` times.
fn push_repeated(out: &mut String, character: char, times: usize) {
    out.extend(std::iter::repeat_n(character, times));
}

/// Puts `character` in at `at`, `times` times.
fn insert_repeated(out: &mut String, at: usize, character: char, times: usize) {
    // Most fields are narrow and filled so: these need no allocation.
    const SPACES: &str = "                                ";
    const ZEROS: &str = "00000000000000000000000000000000";
    let ready = match character {
        ' ' => SPACES.get(..times),
        '0' => ZEROS.get(..times),
        _ => None,
    };
    match ready {
        Some(ready) => out.insert_str(at, ready),
        None => out.insert_str(at, &character.to_string().repeat(times)),
    }
}

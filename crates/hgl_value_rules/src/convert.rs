//! Core's scalar conversions and handling of zero under checked division
//! (OPS-6 to OPS-8, NUM-3, NUM-9, NUM-10, NUM-12).

use std::borrow::Cow;

use crate::Fault;

/// The first f64 above the signed 64-bit integer range.
pub(crate) const I64_UPPER_BOUND: f64 = 9_223_372_036_854_775_808.0;

/// The rounding modes for converting f64 to i64 (OPS-8).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rounding {
    /// Round toward zero.
    #[default]
    Truncate,
    /// Round toward negative infinity.
    Floor,
    /// Round toward positive infinity.
    Ceiling,
    /// Round to nearest, choosing the even integer for a tie.
    HalfEven,
    /// Round to nearest, choosing the integer away from zero for a tie.
    HalfUp,
    /// Round to nearest, choosing the integer toward zero for a tie.
    HalfDown,
}

/// Convert an integer to the nearest f64, ties to even (OPS-6).
#[inline]
pub fn i64_to_f64(value: i64) -> f64 {
    value as f64
}

/// Convert an integer to a Boolean, with zero false (OPS-6).
#[inline]
pub fn i64_to_bool(value: i64) -> bool {
    value != 0
}

/// Convert a float to a Boolean. Both signed zeros are false and NaN is true (OPS-6).
#[inline]
pub fn f64_to_bool(value: f64) -> bool {
    value != 0.0
}

/// Convert a Boolean to its integer value, zero or one (OPS-6).
#[inline]
pub fn bool_to_i64(value: bool) -> i64 {
    i64::from(value)
}

/// Convert a Boolean to its float value, zero or one (OPS-6).
#[inline]
pub fn bool_to_f64(value: bool) -> f64 {
    f64::from(u8::from(value))
}

/// Convert a float to i64 using the given rounding mode and optional NaN
/// sentinel (OPS-7, OPS-8). The caller applies the selected invalid policy.
#[inline]
pub fn f64_to_i64(value: f64, rounding: Rounding, nan: Option<i64>) -> Result<i64, Fault> {
    if value.is_nan() {
        return nan.ok_or(Fault::InvalidConversion);
    }
    let whole = match rounding {
        Rounding::Truncate => value.trunc(),
        Rounding::Floor => value.floor(),
        Rounding::Ceiling => value.ceil(),
        Rounding::HalfEven => value.round_ties_even(),
        Rounding::HalfUp => value.round(),
        Rounding::HalfDown if value.fract().abs() == 0.5 => value.trunc(),
        Rounding::HalfDown => value.round(),
    };
    if (-I64_UPPER_BOUND..I64_UPPER_BOUND).contains(&whole) {
        Ok(whole as i64)
    } else {
        Err(Fault::InvalidConversion)
    }
}

/// Read the complete HGL integer literal, including its optional minus
/// (OPS-6, OPS-7, LEX-7, LEX-22, LEX-23).
pub fn str_to_i64(text: &str) -> Result<i64, Fault> {
    let (negative, unsigned) = sign(text);
    let (radix, digits) = radix(unsigned);
    if digit_run(digits, radix) != digits.len() || digits.is_empty() {
        return Err(Fault::InvalidConversion);
    }
    let digits = without_separators(digits);
    let magnitude = u64::from_str_radix(&digits, radix).map_err(|_| Fault::InvalidConversion)?;
    // The negative domain includes a magnitude one greater than i64::MAX.
    let signed = if negative {
        -i128::from(magnitude)
    } else {
        i128::from(magnitude)
    };
    i64::try_from(signed).map_err(|_| Fault::InvalidConversion)
}

/// Read the complete HGL number or a spelled floating special value
/// (OPS-6, OPS-7, LEX-20, LEX-22, LEX-23).
pub fn str_to_f64(text: &str) -> Result<f64, Fault> {
    match text {
        "nan" => return Ok(f64::NAN),
        "inf" => return Ok(f64::INFINITY),
        "-inf" => return Ok(f64::NEG_INFINITY),
        _ => {}
    }
    let (negative, unsigned) = sign(text);
    let (radix, digits) = radix(unsigned);
    let magnitude = if radix == 10 {
        if !decimal_number(digits) {
            return Err(Fault::InvalidConversion);
        }
        let digits = without_separators(digits);
        digits
            .parse::<f64>()
            .map_err(|_| Fault::InvalidConversion)?
    } else {
        if digit_run(digits, radix) != digits.len() || digits.is_empty() {
            return Err(Fault::InvalidConversion);
        }
        radix_to_f64(digits, radix)
    };
    if magnitude.is_infinite() {
        return Err(Fault::InvalidConversion);
    }
    Ok(if negative { -magnitude } else { magnitude })
}

/// Read exactly true or false (OPS-6, OPS-7).
pub fn str_to_bool(text: &str) -> Result<bool, Fault> {
    text.parse().map_err(|_| Fault::InvalidConversion)
}

/// Apply the checked division zero policy. A zero divisor produces an error
/// value and the calculation is skipped (NUM-3, NUM-9, NUM-10, NUM-12).
#[inline]
pub fn checked_division<T>(zero: bool, calculate: impl FnOnce() -> T) -> Result<T, Fault> {
    if zero {
        Err(Fault::ZeroDivisor)
    } else {
        Ok(calculate())
    }
}

/// Checked integer floor division can separately raise an overflow. The outer
/// result carries that failure, the inner one carries a zero divisor as data
/// (NUM-2, NUM-3, NUM-9, NUM-10).
#[inline]
pub fn checked_floor_divide(lhs: i64, rhs: i64) -> Result<Result<i64, Fault>, Fault> {
    if rhs == 0 {
        Ok(Err(Fault::ZeroDivisor))
    } else {
        crate::floor_divide(lhs, rhs).map(Ok)
    }
}

fn sign(text: &str) -> (bool, &str) {
    text.strip_prefix('-')
        .map_or((false, text), |unsigned| (true, unsigned))
}

fn radix(text: &str) -> (u32, &str) {
    if let Some(digits) = text.strip_prefix("0x") {
        (16, digits)
    } else if let Some(digits) = text.strip_prefix("0b") {
        (2, digits)
    } else {
        (10, text)
    }
}

/// Read a first digit, then digits with one optional separator between them
/// (LEX-22). The bytes consumed are ASCII, so the length is a UTF-8 boundary.
fn digit_run(text: &str, radix: u32) -> usize {
    let digit = |byte: u8| char::from(byte).is_digit(radix);
    let bytes = text.as_bytes();
    if !bytes.first().copied().is_some_and(digit) {
        return 0;
    }
    let mut end = 1;
    while let Some(&byte) = bytes.get(end) {
        if digit(byte) {
            end += 1;
        } else if byte == b'_' && bytes.get(end + 1).copied().is_some_and(digit) {
            end += 2;
        } else {
            break;
        }
    }
    end
}

/// Decimal integers or floats, with a mandatory digit run on each side
/// of a point and after an exponent marker and optional sign (LEX-18, LEX-22).
fn decimal_number(text: &str) -> bool {
    let whole = digit_run(text, 10);
    if whole == 0 {
        return false;
    }
    let mut rest = &text[whole..];
    if let Some(fraction) = rest.strip_prefix('.') {
        let digits = digit_run(fraction, 10);
        if digits == 0 {
            return false;
        }
        rest = &fraction[digits..];
    }
    if let Some(power) = rest.strip_prefix(['e', 'E']) {
        let digits = power.strip_prefix(['+', '-']).unwrap_or(power);
        !digits.is_empty() && digit_run(digits, 10) == digits.len()
    } else {
        rest.is_empty()
    }
}

fn without_separators(text: &str) -> Cow<'_, str> {
    if text.contains('_') {
        Cow::Owned(text.replace('_', ""))
    } else {
        Cow::Borrowed(text)
    }
}

/// Round a binary or hexadecimal integer directly to binary64. Keep the
/// first 53 significant bits, the following bit, and whether any later bit
/// is set. These decide the nearest value and ties to even (OPS-6).
fn radix_to_f64(digits: &str, radix: u32) -> f64 {
    let bits_per_digit = radix.ilog2();
    let mut significant = 0;
    let mut kept = 0_u64;
    let mut halfway = false;
    let mut trailing = false;
    for digit in digits.chars().filter_map(|digit| digit.to_digit(radix)) {
        for shift in (0..bits_per_digit).rev() {
            let bit = (digit >> shift) & 1;
            if significant == 0 && bit == 0 {
                continue;
            }
            significant += 1;
            match significant {
                1..=53 => kept = (kept << 1) | u64::from(bit),
                54 => halfway = bit != 0,
                55..=1024 => trailing |= bit != 0,
                _ => return f64::INFINITY,
            }
        }
    }
    if halfway && (trailing || !kept.is_multiple_of(2)) {
        kept += 1;
    }
    kept as f64 * 2.0_f64.powi((significant - 53).max(0))
}

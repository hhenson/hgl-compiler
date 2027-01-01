//! What HGL's values are by the rules of the language: the arithmetic of
//! `i64` and `f64` (core's NUM-1 to NUM-3 and NUM-12) here, dates, times and
//! durations in [`temporal`] (OPS-1, OPS-10), the text of these and of `bool`
//! and `str` in [`text`] (FMT-5, OPS-6), [`mod@format`] and [`pattern`]
//! (FMT-4), and `write` in [`output`] (OUT-1, OUT-2). [`mod@once`] keeps a call that
//! wiring makes once (FN-3). [`slices`] says what a
//! slice of a row takes (IDX-10), and [`structs`] which struct a value holds (EXPR-34.8).
//!
//! It is no stage of the pipeline: it is what a stage calls to compute a
//! value as the language says. The analyser's constant evaluator calls it,
//! lowering asks it for the struct of a connection,
//! and the Rust engine will (#2929), so that a constant has the value its
//! expression has when the program runs. It knows nothing of the compiler or
//! of a target, and depends on nothing. The hgraph target's C++ library has
//! the same rules in `runtime/hgraph/include/hglrt`: `scalar.h`, `temporal.h`
//! and `formatting.h`. Three tables of cases, `scalar_cases.inc`,
//! `temporal_cases.inc` and `text_cases.inc` in `runtime/hgraph/tests`, check
//! both.
//!
//! Of the arithmetic, here is only what Rust's own operators do not give. For
//! two `f64`, `+`, `-`, `*`, `/` and negation are Rust's: each is IEEE's, as
//! NUM-2 and the default `.ieee` of NUM-3 want. For mixed arithmetic see [`mixed`].
//!
//! Hot arithmetic paths use `#[inline]`: without it, Rust does not normally
//! inline a function into another crate, and an engine calls these in every
//! cycle. Large mixed operands take a separate cold path.

pub mod bytes;
pub mod compare;
pub mod convert;
pub mod format;
pub mod mixed;
pub mod once;
pub mod output;
pub mod pattern;
pub mod slices;
pub mod structs;
pub mod temporal;
pub mod tenors;
pub mod text;

/// Why an operation has no result. The caller reports it: this crate has no
/// diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// The result does not fit an `i64` (NUM-2), a duration or the years 1 to
    /// 9999 (OPS-10): `numeric.out_of_range`.
    OutOfRange,
    /// `//` or `%` of two `i64` or two durations by zero, or a duration `/` a
    /// number that is zero (NUM-3, NUM-12):
    /// `numeric.division_by_zero`.
    ZeroDivisor,
    /// A conversion has no value of the requested type (OPS-7, OPS-8).
    InvalidConversion,
    /// A tenor sum or difference mixes business days with months and days (TEN-2).
    MixedTenorUnits,
}

impl Fault {
    /// The operation's runtime error code (ERR-15).
    pub const fn code(self) -> &'static str {
        match self {
            Self::OutOfRange => "numeric.out_of_range",
            Self::ZeroDivisor => "numeric.division_by_zero",
            Self::InvalidConversion => "convert.invalid",
            Self::MixedTenorUnits => "tenor.mixed_units",
        }
    }
}

/// `left + right`. NUM-2: a result that does not fit is a fault; it never
/// wraps.
#[inline]
pub fn add(left: i64, right: i64) -> Result<i64, Fault> {
    // `checked_` operations give `None` where the result does not fit.
    left.checked_add(right).ok_or(Fault::OutOfRange)
}

/// `left - right`, checked as [`add`] is (NUM-2).
#[inline]
pub fn subtract(left: i64, right: i64) -> Result<i64, Fault> {
    left.checked_sub(right).ok_or(Fault::OutOfRange)
}

/// `left * right`, checked as [`add`] is (NUM-2).
#[inline]
pub fn multiply(left: i64, right: i64) -> Result<i64, Fault> {
    left.checked_mul(right).ok_or(Fault::OutOfRange)
}

/// `-value` (NUM-1). That of the least `i64` does not fit (NUM-2).
#[inline]
pub fn negate(value: i64) -> Result<i64, Fault> {
    value.checked_neg().ok_or(Fault::OutOfRange)
}

/// `left // right`. NUM-1: "Integer floor division rounds toward negative
/// infinity". The least `i64` by -1 does not fit (NUM-2).
#[inline]
pub fn floor_divide(left: i64, right: i64) -> Result<i64, Fault> {
    if right == 0 {
        return Err(Fault::ZeroDivisor);
    }
    let quotient = left.checked_div(right).ok_or(Fault::OutOfRange)?;
    // Rust's `/` rounds toward zero: the floor is one less where the
    // operands' signs differ and something remains.
    if left % right != 0 && (left < 0) != (right < 0) {
        Ok(quotient - 1)
    } else {
        Ok(quotient)
    }
}

/// `left % right`. NUM-1: "modulo has the divisor's sign when nonzero".
#[inline]
pub fn modulo(left: i64, right: i64) -> Result<i64, Fault> {
    if right == 0 {
        return Err(Fault::ZeroDivisor);
    }
    // `wrapping_rem` is `%`, but gives 0 for the least `i64` by -1, whose
    // quotient does not fit and for which `%` panics.
    let remainder = left.wrapping_rem(right);
    // Rust's `%` has the dividend's sign.
    if remainder != 0 && (remainder < 0) != (right < 0) {
        Ok(remainder + right)
    } else {
        Ok(remainder)
    }
}

/// `left / right` of two `i64`, true division (NUM-1): the `f64` nearest the
/// exact quotient, a tie to the even one (NUM-2). To make each operand an
/// `f64` first would round one past 2^53 before the division does:
/// `9007199254740993 / 3` is `3002399751580331.0`. A zero divisor gives what
/// `.ieee`, the default, says (NUM-3): a signed infinity, or a NaN for `0 / 0`.
#[inline]
pub fn divide(left: i64, right: i64) -> f64 {
    const EXACT: u64 = 1 << 53;
    if right == 0 || (left.unsigned_abs() <= EXACT && right.unsigned_abs() <= EXACT) {
        // `as` is exact for an integer of at most 53 bits, and IEEE
        // division rounds the exact quotient once.
        return left as f64 / right as f64;
    }
    if left == 0 {
        return if right < 0 { -0.0 } else { 0.0 };
    }
    let negative = (left < 0) != (right < 0);
    let (numerator, denominator) = (
        u128::from(left.unsigned_abs()),
        u128::from(right.unsigned_abs()),
    );
    let bits = |value: u128| 128 - i32::try_from(value.leading_zeros()).unwrap_or(128);
    // The quotient times 2^scale, to 53 bits: a scale that gives 53 or
    // 54, and one less where it gave 54. Each shifted value fits a
    // `u128`: the numerator is at most 64 + 64 bits wide.
    let quotient = |scale: i32| {
        let (numerator, denominator) = if scale >= 0 {
            (numerator << scale, denominator)
        } else {
            (numerator, denominator << -scale)
        };
        (
            numerator / denominator,
            numerator % denominator,
            denominator,
        )
    };
    let mut scale = 53 - (bits(numerator) - bits(denominator));
    let (mut whole, mut remainder, mut divisor) = quotient(scale);
    if whole >= 1 << 53 {
        scale -= 1;
        (whole, remainder, divisor) = quotient(scale);
    }
    // Round to nearest, a tie to the even one.
    if 2 * remainder > divisor || (2 * remainder == divisor && whole % 2 == 1) {
        whole += 1;
    }
    // `whole` is at most 2^53 and so exact as an `f64`, and a power of
    // two scales it exactly: the quotient of two `i64` is far from the
    // bounds of an `f64`.
    let magnitude = whole as f64 * 2f64.powi(-scale);
    if negative { -magnitude } else { magnitude }
}

/// `left // right` of two `f64` (NUM-1): the remainder method for finite
/// operands and a nonzero divisor, with ties rounded down. Non-finite
/// operands use the floor of the IEEE quotient. A zero divisor gives the
/// IEEE quotient, as `/` does (NUM-12).
#[inline]
pub fn floor_divide_f64(left: f64, right: f64) -> f64 {
    if !left.is_finite() || !right.is_finite() || right == 0.0 {
        // An infinity, a NaN or, of a finite number by an infinity, a zero
        // of either sign: each is its own floor.
        return left / right;
    }
    // Rust's `%` gives the exact IEEE `fmod` remainder. NUM-1 rounds
    // the subtraction and division to binary64 before the sign correction.
    let remainder = left % right;
    let mut whole = (left - remainder) / right;
    if remainder != 0.0 && (right < 0.0) != (remainder < 0.0) {
        whole -= 1.0;
    }
    if whole == 0.0 {
        return 0.0_f64.copysign(left / right);
    }
    // Round the estimate to the nearest whole number, with ties down.
    // For large quotients this can give a neighbor of the exact floor.
    let floor = whole.floor();
    if whole - floor > 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

/// `left % right` of two `f64` (NUM-1): the remainder with the divisor's
/// sign of finite operands, a zero one too, and otherwise "what IEEE `fmod`
/// gives: a remainder by an infinity is the numerator as it is, whatever its
/// sign". By a zero it is a NaN (NUM-12).
#[inline]
pub fn modulo_f64(left: f64, right: f64) -> f64 {
    // Rust's `%` of two `f64` is IEEE's `fmod`.
    let remainder = left % right;
    if !left.is_finite() || !right.is_finite() || right == 0.0 {
        return remainder;
    }
    if remainder == 0.0 {
        return 0.0_f64.copysign(right);
    }
    if (right < 0.0) != (remainder < 0.0) {
        remainder + right
    } else {
        remainder
    }
}

/// A finite `f64` exactly: `mantissa` times two to the `exponent`.
struct Exact {
    negative: bool,
    mantissa: u64,
    exponent: i32,
}

impl Exact {
    /// `None` for an infinity or a NaN.
    fn of(value: f64) -> Option<Self> {
        if !value.is_finite() {
            return None;
        }
        let bits = value.to_bits();
        let fraction = bits & ((1 << 52) - 1);
        // One that keeps the exponent 0 is zero or a subnormal: it has the
        // exponent of 1 and no leading 1.
        let kept = (bits >> 52 & 0x7ff) as i32;
        Some(Self {
            negative: value.is_sign_negative(),
            mantissa: fraction | u64::from(kept != 0) << 52,
            exponent: kept.max(1) - 1075,
        })
    }
}

/// The bits that `value` takes: none for zero.
fn width(value: u128) -> u32 {
    u128::BITS - value.leading_zeros()
}

/// `numerator / denominator`, which is not zero, to the nearest whole number, a
/// tie to the even one. The denominator has 127 bits at most.
fn rounded_quotient(numerator: u128, denominator: u128) -> u128 {
    let (whole, left) = (numerator / denominator, numerator % denominator);
    let up = 2 * left > denominator || (2 * left == denominator && whole % 2 == 1);
    whole + u128::from(up)
}

/// `value / 2^shift`, rounded in the same way.
fn rounded_shift(value: u128, shift: u32) -> u128 {
    match shift {
        0 => value,
        // Here `value` has 117 bits at most, so this is less than a half.
        127.. => 0,
        _ => rounded_quotient(value, 1 << shift),
    }
}

#[cfg(test)]
mod tests;

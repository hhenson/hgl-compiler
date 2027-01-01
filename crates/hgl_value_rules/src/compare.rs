//! Core's numeric comparisons and Boolean reductions, shared by the analyser
//! and Rust target (NUM-2, NUM-4 to NUM-6, NUM-11, OPS-3, OPS-5, OPS-12).

use std::cmp::Ordering;

/// Core's four comparison outcomes (OPS-3, NUM-6). A set can hold them (TYPE-1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(i64)]
pub enum CmpResult {
    /// The left value precedes the right.
    #[default]
    Less = 0,
    /// The values compare equal, including opposite signed zeros.
    Equivalent = 1,
    /// The left value follows the right.
    Greater = 2,
    /// The values are unordered, for example when a numeric operand is NaN.
    Unordered = 3,
}

impl CmpResult {
    /// Map Rust's partial order to core's four outcomes (OPS-3, NUM-6).
    #[inline]
    pub const fn from_order(order: Option<Ordering>) -> Self {
        match order {
            Some(Ordering::Less) => Self::Less,
            Some(Ordering::Equal) => Self::Equivalent,
            Some(Ordering::Greater) => Self::Greater,
            None => Self::Unordered,
        }
    }

    /// The member number read by core's comparison defaults (OPS-12).
    #[inline]
    pub const fn number(self) -> i64 {
        self as i64
    }
}

/// Compare an i64 with an f64 without rounding the integer (NUM-2, NUM-6).
#[inline]
pub fn i64_f64(lhs: i64, rhs: f64) -> CmpResult {
    CmpResult::from_order(mixed_order(lhs, rhs))
}

/// Compare an f64 with an i64 without rounding the integer (NUM-2, NUM-6).
#[inline]
pub fn f64_i64(lhs: f64, rhs: i64) -> CmpResult {
    CmpResult::from_order(mixed_order(rhs, lhs).map(Ordering::reverse))
}

fn mixed_order(whole: i64, real: f64) -> Option<Ordering> {
    if real.is_nan() {
        return None;
    }
    if real >= crate::convert::I64_UPPER_BOUND {
        return Some(Ordering::Less);
    }
    if real < -crate::convert::I64_UPPER_BOUND {
        return Some(Ordering::Greater);
    }
    // The truncated value fits in i64. Its fractional part breaks a tie
    // in the opposite direction for the integer operand.
    Some(whole.cmp(&(real as i64)).then_with(|| {
        if real.fract() > 0.0 {
            Ordering::Less
        } else if real.fract() < 0.0 {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    }))
}

/// An invalid absolute or relative tolerance (NUM-4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidTolerance;

impl InvalidTolerance {
    /// The runtime error code for a negative or nonfinite tolerance (NUM-4).
    pub const fn code(self) -> &'static str {
        "numeric.invalid_tolerance"
    }
}

/// Compare two integers for equality with numeric tolerances (NUM-4, NUM-11).
#[inline]
pub fn eq_i64(lhs: i64, rhs: i64, abs: f64, rel: f64) -> Result<bool, InvalidTolerance> {
    if abs == 0.0 && rel == 0.0 {
        return Ok(lhs == rhs);
    }
    check_tolerances(abs, rel)?;
    Ok(close(
        Dyadic::from_i64(lhs),
        Dyadic::from_i64(rhs),
        abs,
        rel,
    ))
}

/// Compare two floats for equality with numeric tolerances (NUM-4, NUM-5, NUM-11).
#[inline]
pub fn eq_f64(lhs: f64, rhs: f64, abs: f64, rel: f64) -> Result<bool, InvalidTolerance> {
    if abs == 0.0 && rel == 0.0 {
        return Ok(lhs == rhs);
    }
    check_tolerances(abs, rel)?;
    if !lhs.is_finite() || !rhs.is_finite() {
        return Ok(lhs == rhs);
    }
    Ok(close(
        Dyadic::from_f64(lhs),
        Dyadic::from_f64(rhs),
        abs,
        rel,
    ))
}

/// Compare an integer and float for equality with numeric tolerances
/// (NUM-2, NUM-4, NUM-5, NUM-11).
#[inline]
pub fn eq_i64_f64(lhs: i64, rhs: f64, abs: f64, rel: f64) -> Result<bool, InvalidTolerance> {
    if abs == 0.0 && rel == 0.0 {
        return Ok(i64_f64(lhs, rhs) == CmpResult::Equivalent);
    }
    check_tolerances(abs, rel)?;
    if !rhs.is_finite() {
        return Ok(false);
    }
    Ok(close(
        Dyadic::from_i64(lhs),
        Dyadic::from_f64(rhs),
        abs,
        rel,
    ))
}

fn check_tolerances(abs: f64, rel: f64) -> Result<(), InvalidTolerance> {
    if abs.is_finite() && abs >= 0.0 && rel.is_finite() && rel >= 0.0 {
        Ok(())
    } else {
        Err(InvalidTolerance)
    }
}

/// Whether every already-evaluated operand is true (OPS-5).
#[inline]
pub fn all(values: &[bool]) -> bool {
    values.iter().all(|&value| value)
}

/// Whether any already-evaluated operand is true (OPS-5).
#[inline]
pub fn any(values: &[bool]) -> bool {
    values.iter().any(|&value| value)
}

/// A finite signed operand: its unsigned significand times two to the power.
struct Dyadic {
    negative: bool,
    significand: u64,
    power: i32,
}

impl Dyadic {
    fn from_i64(value: i64) -> Self {
        Self {
            negative: value < 0,
            significand: value.unsigned_abs(),
            power: 0,
        }
    }

    fn from_f64(value: f64) -> Self {
        let bits = value.to_bits();
        let exponent = ((bits >> 52) & 0x7ff) as i32;
        let fraction = bits & ((1 << 52) - 1);
        // Subnormals use the same scale as the smallest normal number
        // and have no implicit leading bit.
        let leading = u64::from(exponent != 0) << 52;
        Self {
            negative: value.is_sign_negative(),
            significand: fraction | leading,
            power: exponent.max(1) - 1075,
        }
    }

    fn magnitude(&self) -> Exact {
        Exact::new(u128::from(self.significand), self.power)
    }

    fn scaled_by(&self, factor: &Self) -> Exact {
        Exact::new(
            u128::from(self.significand) * u128::from(factor.significand),
            self.power + factor.power,
        )
    }
}

/// NUM-4, NUM-5: the exact distance must fit either threshold. Testing
/// each relative product is equivalent to testing the greater of the two.
fn close(lhs: Dyadic, rhs: Dyadic, abs: f64, rel: f64) -> bool {
    let left = lhs.magnitude();
    let right = rhs.magnitude();
    let distance = if lhs.negative != rhs.negative {
        left.add(right)
    } else if left.at_most(&right) {
        right.subtract(left)
    } else {
        left.subtract(right)
    };
    let relative = Dyadic::from_f64(rel);
    distance.at_most(&Dyadic::from_f64(abs).magnitude())
        || distance.at_most(&lhs.scaled_by(&relative))
        || distance.at_most(&rhs.scaled_by(&relative))
}

/// Fixed-point magnitudes for the tolerance calculation. Words are stored
/// least significant first, with the least bit worth 2^-2148. The 66 words
/// cover products below 2^2048 and the sum of two finite float magnitudes.
struct Exact([u64; 66]);

impl Exact {
    fn new(significand: u128, power: i32) -> Self {
        let mut words = [0; 66];
        let shift = (power + 2148) as usize;
        let word = shift / 64;
        let bit = shift % 64;
        let low = significand as u64;
        let high = (significand >> 64) as u64;
        words[word] = low << bit;
        words[word + 1] = high << bit;
        if bit != 0 {
            words[word + 1] |= low >> (64 - bit);
            words[word + 2] = high >> (64 - bit);
        }
        Self(words)
    }

    fn at_most(&self, other: &Self) -> bool {
        self.0.iter().rev().cmp(other.0.iter().rev()).is_le()
    }

    fn add(mut self, other: Self) -> Self {
        let mut carry = false;
        for (left, right) in self.0.iter_mut().zip(other.0) {
            (*left, carry) = left.carrying_add(right, carry);
        }
        debug_assert!(!carry);
        self
    }

    fn subtract(mut self, other: Self) -> Self {
        let mut borrow = false;
        for (left, right) in self.0.iter_mut().zip(other.0) {
            (*left, borrow) = left.borrowing_sub(right, borrow);
        }
        debug_assert!(!borrow);
        self
    }
}

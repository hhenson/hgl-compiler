//! Mixed arithmetic for constant evaluation and the Rust target (NUM-1 to NUM-3).
//! Only integers beyond 2^53 need the exact path.

use super::{Exact, rounded_shift, width};

const LIMIT: u64 = 1 << 53;

/// `n + x` rounded once (NUM-2).
#[inline]
pub fn add(n: i64, x: f64) -> f64 {
    if n.unsigned_abs() <= LIMIT {
        n as f64 + x
    } else {
        sum(n.into(), x)
    }
}

/// `n - x` rounded once (NUM-2).
#[inline]
pub fn subtract(n: i64, x: f64) -> f64 {
    if n.unsigned_abs() <= LIMIT {
        n as f64 - x
    } else {
        sum(n.into(), -x)
    }
}

/// `x - n` rounded once (NUM-2).
#[inline]
pub fn subtract_from(x: f64, n: i64) -> f64 {
    if n.unsigned_abs() <= LIMIT {
        x - n as f64
    } else {
        sum(-i128::from(n), x)
    }
}

/// `n * x` rounded once (NUM-2).
#[inline]
pub fn multiply(n: i64, x: f64) -> f64 {
    if n.unsigned_abs() <= LIMIT {
        n as f64 * x
    } else {
        product(n, x)
    }
}

/// `n / x` rounded once (NUM-2, NUM-3 with IEEE zero policy).
#[inline]
pub fn divide(n: i64, x: f64) -> f64 {
    if n.unsigned_abs() <= LIMIT {
        n as f64 / x
    } else {
        quotient(n, x, false)
    }
}

/// `x / n` rounded once (NUM-2, NUM-3 with IEEE zero policy).
#[inline]
pub fn divide_by(x: f64, n: i64) -> f64 {
    if n.unsigned_abs() <= LIMIT {
        x / n as f64
    } else {
        quotient(n, x, true)
    }
}

#[cold]
fn sum(n: i128, x: f64) -> f64 {
    if x == 0.0 {
        return n as f64;
    }
    let Some(real) = Exact::of(x) else {
        return x;
    };
    // Align signed integers. Below 1/4 only the side of an integer
    // midpoint matters (|n| > 2^53), so keep a signed quarter. Above
    // exponent 65 even half the smaller adjacent spacing exceeds 2^63.
    // The aligned terms take at most 118 bits.
    let (mantissa, exponent) = match real.exponent {
        ..=-55 => (1, -2),
        66.. => return x,
        e => (i128::from(real.mantissa), e),
    };
    let signed = if real.negative { -mantissa } else { mantissa };
    let shift = (-exponent).max(0);
    let exact = (n << shift) + (signed << exponent.max(0));
    // Cancellation gives +0. Scaling by this power of two is exact.
    exact as f64 * 2.0_f64.powi(-shift)
}

#[cold]
fn product(n: i64, x: f64) -> f64 {
    let Some(real) = Exact::of(x).filter(|r| r.mantissa != 0) else {
        return n as f64 * x;
    };
    // The exact product needs at most 64 + 53 bits.
    let value = u128::from(n.unsigned_abs()) * u128::from(real.mantissa);
    rounded(value, real.exponent, (n < 0) != real.negative)
}

#[cold]
fn quotient(n: i64, x: f64, reverse: bool) -> f64 {
    let Some(real) = Exact::of(x).filter(|r| r.mantissa != 0) else {
        return if reverse { x / n as f64 } else { n as f64 / x };
    };
    let integer = u128::from(n.unsigned_abs());
    let fraction = u128::from(real.mantissa);
    let (a, b, exponent) = if reverse {
        (fraction, integer, real.exponent)
    } else {
        (integer, fraction, -real.exponent)
    };
    // Keep 55 or 56 bits (scaled numerator at most 64 + 55 bits).
    // The last bit is below the rounding bit even for normal results.
    // Set it for any remainder so only an exact halfway case ties.
    let scale = 55 + width(b) as i32 - width(a) as i32;
    let numerator = a << scale.max(0);
    let divisor = b << (-scale).max(0);
    let value = (numerator / divisor) | u128::from(!numerator.is_multiple_of(divisor));
    rounded(value, exponent - scale, (n < 0) != real.negative)
}

// NUM-2: round once to 53 significant bits or to units of 2^-1074,
// whichever is coarser. Adding the implicit leading bit to the exponent
// field also carries a rounded-up mantissa into the next exponent.
fn rounded(value: u128, exponent: i32, negative: bool) -> f64 {
    let shift = (width(value) as i32 - 53).max(-1074 - exponent);
    let units = rounded_shift(value, shift as u32) as u64;
    let biased = (exponent + shift + 1074) as u64;
    let bits = if biased >= 2046 {
        f64::INFINITY.to_bits()
    } else {
        (biased << 52) + units
    };
    f64::from_bits(bits | (u64::from(negative) << 63))
}

//! Scalar operations on constant values (layer 5).
//! The caller supplies operands. These helpers handle unary operations,
//! date and duration arithmetic, and comparisons of constant values.

use crate::hir::{BinaryOperator, Temporal, UnaryOperator};
use crate::type_facts::{from_civil_parts, instant, temporal_type};
use crate::types::{ConstantValue, Scalar};
use hgl_value_rules as rules;

/// `-value` or `!value`, worked out where it can be.
pub(crate) fn negated_or_not(operator: UnaryOperator, value: &ConstantValue) -> ConstantValue {
    use ConstantValue as V;
    // `None` where the result does not fit: NUM-2, "An unrepresentable
    // i64 result produces an HGL error".
    let worked_out = match (operator, value) {
        (_, V::Unknown) => return V::Unknown,
        (
            _,
            V::Parameter { .. }
            | V::PackKeyMembership { .. }
            | V::Named { .. }
            | V::Constructed { .. }
            | V::Unary(..)
            | V::Binary(..)
            | V::Choice(..)
            | V::Field(..)
            | V::Entry(..)
            | V::RangeLength(..),
        ) => {
            return V::Unary(operator, Box::new(value.clone()));
        }
        (UnaryOperator::Negate, V::Int(value)) => rules::negate(*value).ok().map(V::Int),
        // NUM-1: "Unary negation preserves the numeric type."
        (UnaryOperator::Negate, V::Float(value)) => Some(V::Float(-value)),
        (UnaryOperator::Negate, V::Duration(value)) => value.checked_neg().map(V::Duration),
        // TEN-2: "a negation ... appl[ies] to each count".
        (UnaryOperator::Negate, V::Tenor(tenor)) => tenor.negated().ok().map(V::Tenor),
        (UnaryOperator::Not, V::Bool(value)) => Some(V::Bool(!value)),
        _ => None,
    };
    worked_out.unwrap_or(V::Unevaluated)
}

/// OPS-10: apply core's checked date arithmetic and return the civil parts.
pub(crate) fn displaced_date(
    date: &Temporal,
    micros: i64,
    operator: BinaryOperator,
) -> Option<Temporal> {
    use rules::temporal::{Date, Duration};

    let date = date.date?;
    let date = Date::new(
        i32::from(date.year),
        i32::from(date.month),
        i32::from(date.day),
    )?;
    let duration = Duration::from_micros(micros);
    let civil = if operator == BinaryOperator::Subtract {
        date.minus(duration)
    } else {
        date.plus(duration)
    }
    .ok()?;
    let (year, month, day) = civil.date().parts();
    Some(from_civil_parts(
        year.into(),
        month.into(),
        day.into(),
        civil.time().micros().into(),
    ))
}

/// A duration of `count` microseconds divided by `divisor`: "the exact
/// result rounded to the nearest duration the type holds, a tie to the
/// even one" (OPS-10). `None` for a zero divisor, which fails (NUM-12),
/// and for a quotient out of range.
pub(crate) fn rounded_quotient(count: i64, divisor: i64) -> Option<i64> {
    // An `i128` holds every step, the least `i64` by -1 included.
    let sign = i128::from(divisor.signum());
    let (count, divisor) = (i128::from(count) * sign, i128::from(divisor) * sign);
    let floor = count.checked_div_euclid(divisor)?;
    let twice = 2 * count.rem_euclid(divisor);
    let up = twice > divisor || (twice == divisor && floor % 2 != 0);
    i64::try_from(floor + i128::from(up)).ok()
}

/// The mantissa and the power of two of a finite `f64`'s magnitude:
/// `mantissa * 2^exponent`, exactly, the mantissa of at most 53 bits.
fn exact_parts(value: f64) -> (u128, i32) {
    let bits = value.to_bits();
    let fraction = u128::from(bits & ((1 << 52) - 1));
    // The mask leaves 11 bits, which fit.
    let biased = i32::try_from((bits >> 52) & 0x7ff).unwrap_or(0);
    if biased == 0 {
        // A zero, or a subnormal, which has no leading 1.
        (fraction, -1074)
    } else {
        (fraction | (1 << 52), biased - 1075)
    }
}

/// How many bits `value` has, up to its highest 1.
fn width(value: u128) -> i32 {
    // At most 128, which fits.
    i32::try_from(u128::BITS - value.leading_zeros()).unwrap_or(0)
}

/// `numerator / denominator`, neither of more than 126 bits, rounded to
/// the nearest whole number, a tie to the even one, and given the sign:
/// a count of microseconds, `None` where it is outside a duration's
/// range (OPS-10).
fn signed_quotient(negative: bool, numerator: u128, denominator: u128) -> Option<i64> {
    let (floor, twice) = (numerator / denominator, 2 * (numerator % denominator));
    let up = twice > denominator || (twice == denominator && floor % 2 != 0);
    let magnitude = i128::try_from(floor + u128::from(up)).ok()?;
    i64::try_from(if negative { -magnitude } else { magnitude }).ok()
}

/// A duration of `count` microseconds times `factor`: "the exact result
/// rounded to the nearest duration the type holds, a tie to the even
/// one" (OPS-10), so the product is not made an `f64` first. `None` for
/// one out of range, and for a NaN or an infinity, which is out of range
/// too. Worked out as the runtime library works it out
/// (`runtime/hgraph/src/temporal.cpp`).
pub(crate) fn scaled_duration(count: i64, factor: f64) -> Option<i64> {
    if !factor.is_finite() {
        return None;
    }
    let (mantissa, exponent) = exact_parts(factor);
    // At most 64 and 53 bits: exact in a `u128`.
    let product = u128::from(count.unsigned_abs()) * mantissa;
    let negative = (count < 0) != factor.is_sign_negative();
    if product == 0 {
        return Some(0);
    }
    if exponent >= 0 {
        return (width(product) + exponent <= 64)
            .then(|| signed_quotient(negative, product << exponent, 1))?;
    }
    // A product less than half of the power of two rounds to zero.
    if width(product) < -exponent {
        return Some(0);
    }
    signed_quotient(negative, product, 1 << -exponent)
}

/// A duration of `count` microseconds divided by `divisor`, rounded as
/// [`scaled_duration`]'s is. `None` for a zero divisor, which fails
/// (NUM-12), for a NaN or an infinity, and for a quotient out of range
/// (OPS-10).
pub(crate) fn divided_duration(count: i64, divisor: f64) -> Option<i64> {
    if !divisor.is_finite() || divisor == 0.0 {
        return None;
    }
    let (mantissa, exponent) = exact_parts(divisor);
    let negative = (count < 0) != divisor.is_sign_negative();
    let count = u128::from(count.unsigned_abs());
    if count == 0 {
        return Some(0);
    }
    if exponent <= 0 {
        // The quotient is more than 2^(width(count) - 1 - exponent -
        // width(mantissa)): beyond every duration at 2^64, and below
        // that the shifted count has at most 118 bits.
        if width(count) - 1 - exponent - width(mantissa) >= 64 {
            return None;
        }
        return signed_quotient(negative, count << -exponent, mantissa);
    }
    // A divisor more than twice the count gives less than one half.
    if width(mantissa) + exponent > width(count) + 1 {
        return Some(0);
    }
    signed_quotient(negative, count, mantissa << exponent)
}

/// An `f64` result as a constant: a NaN and an infinity too (UNIT-13:
/// "any two NaNs, `0.0 / 0.0` among them, are one constant").
pub(crate) fn float(value: f64) -> Option<ConstantValue> {
    Some(ConstantValue::Float(value))
}

/// False where `left` and `right` are known to be values of two types,
/// which OPS-2 gives no `==`: `1` and `"a"`, two enums' members, a date
/// and a time, lists of those. An `i64` and an `f64` compare (OPS-2,
/// "an `i64` with an `f64` included").
pub(crate) fn one_type(left: &ConstantValue, right: &ConstantValue) -> bool {
    use ConstantValue as V;
    match (left, right) {
        (V::Int(_), V::Float(_)) | (V::Float(_), V::Int(_)) => true,
        // TYPE-14: "`null` has the nullable type its place expects":
        // beside a `T`, a `T?`'s.
        (V::Null, _) | (_, V::Null) => true,
        (V::Temporal(left), V::Temporal(right)) => temporal_type(left) == temporal_type(right),
        // TYPE-7: "Enum members are distinct typed constants"; one whose
        // enum is not given it yet may be of either.
        (V::Member(left), V::Member(right)) => match (&left.of, &right.of) {
            (Some(left), Some(right)) => left.declared == right.declared,
            _ => true,
        },
        (V::List(left), V::List(right)) => left
            .iter()
            .zip(right)
            .all(|(left, right)| one_type(left, right)),
        (V::Tuple(left), V::Tuple(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|(left, right)| one_type(left, right))
        }
        (V::Set(_, _), V::StringSet(_)) | (V::StringSet(_), V::Set(_, _)) => true,
        _ => std::mem::discriminant(left) == std::mem::discriminant(right),
    }
}

/// The order of numbers, temporal values, strings and bools
/// (OPS-2). `None` for two values of any other type.
/// The order of supported native scalar operands (NUM-2, OPS-2).
pub(crate) fn ordered(left: &ConstantValue, right: &ConstantValue) -> Option<std::cmp::Ordering> {
    match (left, right) {
        (ConstantValue::Int(left), ConstantValue::Int(right))
        | (ConstantValue::Duration(left), ConstantValue::Duration(right)) => Some(left.cmp(right)),
        (ConstantValue::Float(left), ConstantValue::Float(right)) => left.partial_cmp(right),
        // A string by its characters, which is the order of their
        // UTF-8 bytes; `false` before `true`.
        (ConstantValue::Str(left), ConstantValue::Str(right)) => Some(left.cmp(right)),
        (ConstantValue::Bool(left), ConstantValue::Bool(right)) => Some(left.cmp(right)),
        (ConstantValue::Int(whole), ConstantValue::Float(real)) => Some(mixed(*whole, *real)),
        (ConstantValue::Float(real), ConstantValue::Int(whole)) => {
            Some(mixed(*whole, *real).reverse())
        }
        // OPS-2: datetimes compare by instant. Zoned values have no order.
        (ConstantValue::Temporal(a), ConstantValue::Temporal(b))
            if temporal_type(a) == temporal_type(b) =>
        {
            let date = |d: crate::hir::CalendarDate| (d.year, d.month, d.day);
            let time = |t: crate::hir::ClockTime| (t.hour, t.minute, t.second, t.microsecond);
            match temporal_type(a) {
                Scalar::Date => Some(date(a.date?).cmp(&date(b.date?))),
                Scalar::Time => Some(time(a.time?).cmp(&time(b.time?))),
                Scalar::Datetime => Some(instant(a)?.cmp(&instant(b)?)),
                _ => None,
            }
        }
        _ => None,
    }
}

/// How the `i64` `whole` orders beside the `f64` `real`, exactly: the
/// integer is not rounded to an `f64` first (NUM-2). No constant is a
/// NaN.
fn mixed(whole: i64, real: f64) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    // 2^63 is exact as an `f64`: every `i64` is below it, and at or
    // above -2^63.
    const BOUND: f64 = 9_223_372_036_854_775_808.0;
    if real >= BOUND {
        return Ordering::Less;
    }
    if real < -BOUND {
        return Ordering::Greater;
    }
    // In range, the floor of `real` is an `i64` exactly, and `as`
    // gives it.
    let floor = real.floor();
    #[allow(clippy::cast_possible_truncation)]
    let floor_whole = floor as i64;
    match whole.cmp(&floor_whole) {
        Ordering::Equal if real > floor => Ordering::Less,
        order => order,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// OPS-10: a duration times or divided by an `f64` is the exact
    /// result rounded to the microsecond, a tie to the even one. The
    /// cases are those of the runtime library
    /// (`runtime/hgraph/tests/temporal_tests.cpp`), so that a constant
    /// has the value its expression has when the program runs.
    #[test]
    fn a_duration_is_scaled_by_a_fraction_exactly() {
        const S: i64 = 1_000_000;
        let tiny = f64::from_bits(1);
        for (count, factor, product) in [
            (10 * S, 0.5, Some(5 * S)),
            (1, 0.5, Some(0)),
            (3, 0.5, Some(2)),
            (5, 0.5, Some(2)),
            (-3, 0.5, Some(-2)),
            (3, -0.5, Some(-2)),
            (-5, -0.5, Some(2)),
            // No tie: the `f64` 0.1 is a little more than a tenth.
            (5, 0.1, Some(1)),
            (S, 1.5, Some(1_500_000)),
            (1, tiny, Some(0)),
            (i64::MIN, tiny, Some(0)),
            (1, -0.0, Some(0)),
            (i64::MIN, 1.0, Some(i64::MIN)),
            (i64::MAX, 1.0, Some(i64::MAX)),
            (1, 2f64.powi(62), Some(1 << 62)),
            (S, f64::INFINITY, None),
            (0, f64::NAN, None),
            (i64::MIN, -1.0, None),
            (1, 2f64.powi(63), None),
            (-1, 2f64.powi(63), Some(i64::MIN)),
            (S, 1e300, None),
        ] {
            assert_eq!(
                scaled_duration(count, factor),
                product,
                "{count} * {factor}"
            );
        }
        for (count, divisor, quotient) in [
            (5 * S, 2.0, Some(2_500_000)),
            (3, 2.0, Some(2)),
            (1, 3.0, Some(0)),
            (1, 1e300, Some(0)),
            (-3, 0.5, Some(-6)),
            (1, 2f64.powi(-62), Some(1 << 62)),
            (i64::MIN, 1.0, Some(i64::MIN)),
            (i64::MAX, 2f64.powi(63), Some(1)),
            (i64::MIN, 2f64.powi(64), Some(0)),
            (0, tiny, Some(0)),
            (1, 2f64.powi(-63), None),
            (S, tiny, None),
            (S, f64::INFINITY, None),
            (S, f64::NAN, None),
            (5 * S, 0.0, None),
            (5 * S, -0.0, None),
        ] {
            assert_eq!(
                divided_duration(count, divisor),
                quotient,
                "{count} / {divisor}"
            );
        }
    }
}

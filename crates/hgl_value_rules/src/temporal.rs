//! The values of `date`, `time`, `datetime`, `civil_datetime` and `duration`
//! (the language's TYPE-2), and what core's operators do with them (OPS-1,
//! OPS-4, OPS-10, OPS-13). The zoned types are not here yet (#2929).
//!
//! Each is a count, of days or of microseconds, and nothing else, so two are
//! ordered as OPS-2 says by their counts. A count outside the type's range
//! cannot be made: a result outside it is a [`Fault::OutOfRange`].
//!
//! What core's operators do here has a name of its own, and not Rust's `+`,
//! which cannot give a fault but by a panic.

use crate::{Fault, add, divide, floor_divide, modulo, multiply, negate, subtract};

/// Microseconds in a day: 86,400 seconds each (TYPE-2).
pub(crate) const DAY: i64 = 24 * HOUR;
/// Microseconds in an hour.
pub(crate) const HOUR: i64 = 60 * MINUTE;
/// Microseconds in a minute.
pub(crate) const MINUTE: i64 = 60 * SECOND;
/// Microseconds in a second.
pub(crate) const SECOND: i64 = 1_000_000;

/// The first and the last day of the years 1 to 9999, counted from
/// 1970-01-01.
const FIRST_DAY: i32 = days_from_civil(1, 1, 1);
const LAST_DAY: i32 = days_from_civil(9999, 12, 31);

/// The first and the last microsecond of those years.
const FIRST_INSTANT: i64 = FIRST_DAY as i64 * DAY;
const LAST_INSTANT: i64 = (LAST_DAY as i64 + 1) * DAY - 1;

/// The days from 1970-01-01 to a day of the Gregorian calendar.
///
/// A year is taken to begin in March, so that a leap day is its last. A cycle
/// of 400 years has 146,097 days.
const fn days_from_civil(year: i32, month: i32, day: i32) -> i32 {
    let year = if month > 2 { year } else { year - 1 };
    let cycle = year.div_euclid(400);
    let of_cycle = year.rem_euclid(400);
    let from_march = (month + 9) % 12;
    // Five months in turn have 31, 30, 31, 30 and 31 days.
    let of_year = (153 * from_march + 2) / 5 + day - 1;
    // 719,468 is the days from 0000-03-01 to 1970-01-01.
    cycle * 146_097 + of_cycle * 365 + of_cycle / 4 - of_cycle / 100 + of_year - 719_468
}

/// The year, the month and the day that are so many days from 1970-01-01.
fn civil_from_days(days: i32) -> (i32, i32, i32) {
    let days = days + 719_468;
    let cycle = days.div_euclid(146_097);
    let of_cycle = days.rem_euclid(146_097);
    // Without the leap days before it, each year has 365.
    let year = (of_cycle - of_cycle / 1460 + of_cycle / 36_524 - of_cycle / 146_096) / 365;
    let of_year = of_cycle - (365 * year + year / 4 - year / 100);
    let from_march = (5 * of_year + 2) / 153;
    let day = of_year - (153 * from_march + 2) / 5 + 1;
    let month = (from_march + 2) % 12 + 1;
    (400 * cycle + year + i32::from(month <= 2), month, day)
}

/// A `duration`: a signed count of microseconds. Its default is `0s`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Duration(i64);

impl Duration {
    /// That many microseconds: any `i64`.
    #[inline]
    pub const fn from_micros(micros: i64) -> Self {
        Self(micros)
    }

    /// The microseconds.
    #[inline]
    pub const fn micros(self) -> i64 {
        self.0
    }

    /// `-self`.
    #[inline]
    pub fn negated(self) -> Result<Self, Fault> {
        negate(self.0).map(Self)
    }

    /// `self + other`.
    #[inline]
    pub fn plus(self, other: Self) -> Result<Self, Fault> {
        add(self.0, other.0).map(Self)
    }

    /// `self - other`.
    #[inline]
    pub fn minus(self, other: Self) -> Result<Self, Fault> {
        subtract(self.0, other.0).map(Self)
    }

    /// `self * factor`.
    #[inline]
    pub fn times(self, factor: i64) -> Result<Self, Fault> {
        multiply(self.0, factor).map(Self)
    }

    /// `self * factor`: the exact product rounded once to a microsecond, a tie
    /// to the even one (OPS-10). `3us * 0.5` is `2us`. By an infinity or a NaN
    /// it is out of range.
    pub fn times_f64(self, factor: f64) -> Result<Self, Fault> {
        let factor = Exact::of(factor).ok_or(Fault::OutOfRange)?;
        // 64 bits by 53 bits at most.
        let product = u128::from(self.0.unsigned_abs()) * u128::from(factor.mantissa);
        if product == 0 {
            return Ok(Self(0));
        }
        let negative = (self.0 < 0) != factor.negative;
        let shift = factor.exponent.unsigned_abs();
        if factor.exponent < 0 {
            return Self::signed(negative, rounded_shift(product, shift));
        }
        if width(product) + shift > 64 {
            return Err(Fault::OutOfRange);
        }
        Self::signed(negative, product << shift)
    }

    /// `self / divisor`: the exact quotient rounded once to a microsecond, a
    /// tie to the even one (OPS-10). By zero it is a fault, whatever the
    /// numerator (NUM-12).
    pub fn divided_by(self, divisor: i64) -> Result<Self, Fault> {
        if divisor == 0 {
            return Err(Fault::ZeroDivisor);
        }
        let (size, by) = (self.0.unsigned_abs(), divisor.unsigned_abs());
        let negative = (self.0 < 0) != (divisor < 0);
        Self::signed(negative, rounded_quotient(size.into(), by.into()))
    }

    /// `self / divisor`, as [`divided_by`](Self::divided_by). A zero of either
    /// sign is a zero divisor. By an infinity or a NaN it is out of range.
    pub fn divided_by_f64(self, divisor: f64) -> Result<Self, Fault> {
        if divisor == 0.0 {
            return Err(Fault::ZeroDivisor);
        }
        let divisor = Exact::of(divisor).ok_or(Fault::OutOfRange)?;
        let size = u128::from(self.0.unsigned_abs());
        if size == 0 {
            return Ok(Self(0));
        }
        let negative = (self.0 < 0) != divisor.negative;
        let mantissa = u128::from(divisor.mantissa);
        let shift = divisor.exponent.unsigned_abs();
        if divisor.exponent <= 0 {
            // The quotient is above 2^(width(size) - 1 + shift - width(mantissa)).
            // Where that is within range the shifted size has 118 bits at most.
            if width(size) + shift > 64 + width(mantissa) {
                return Err(Fault::OutOfRange);
            }
            return Self::signed(negative, rounded_quotient(size << shift, mantissa));
        }
        // A divisor above twice the size gives less than a half.
        if width(mantissa) + shift > width(size) + 1 {
            return Ok(Self(0));
        }
        Self::signed(negative, rounded_quotient(size, mantissa << shift))
    }

    /// `self / other`: the `f64` nearest the ratio. By `0s` it is what `.ieee`,
    /// the default, says (NUM-3, NUM-12).
    #[inline]
    pub fn ratio(self, other: Self) -> f64 {
        divide(self.0, other.0)
    }

    /// `self / other` under `.nan`: every zero divisor gives a NaN (NUM-3).
    #[inline]
    pub fn ratio_or_nan(self, other: Self) -> f64 {
        if other.0 == 0 {
            f64::NAN
        } else {
            self.ratio(other)
        }
    }

    /// `self / other` for `.fail` and `.error`. A zero divisor is the only
    /// error, raised by `.fail` and returned as data by `.error` (NUM-3, NUM-9).
    #[inline]
    pub fn checked_ratio(self, other: Self) -> Result<f64, Fault> {
        crate::convert::checked_division(other.0 == 0, || self.ratio(other))
    }

    /// `self // other`: how many whole `other` there are, rounded toward
    /// negative infinity (NUM-1).
    #[inline]
    pub fn floor_divided_by(self, other: Self) -> Result<i64, Fault> {
        floor_divide(self.0, other.0)
    }

    /// `self % other`, with the divisor's sign where it is not zero (OPS-13).
    #[inline]
    pub fn modulo(self, other: Self) -> Result<Self, Fault> {
        modulo(self.0, other.0).map(Self)
    }

    /// The duration of that sign and size, where there is one: that of the
    /// least is 2^63.
    fn signed(negative: bool, size: u128) -> Result<Self, Fault> {
        let size = i128::try_from(size).map_err(|_| Fault::OutOfRange)?;
        let count = if negative { -size } else { size };
        i64::try_from(count)
            .map(Self)
            .map_err(|_| Fault::OutOfRange)
    }
}

/// The `.error` zero policy (NUM-9, NUM-10, NUM-12). The outer result can
/// fail execution. The inner result is the HGL value and holds a zero-divisor
/// error as data.
#[inline]
pub fn zero_as_error<T>(result: Result<T, Fault>) -> Result<Result<T, Fault>, Fault> {
    match result {
        Ok(value) => Ok(Ok(value)),
        Err(Fault::ZeroDivisor) => Ok(Err(Fault::ZeroDivisor)),
        Err(fault) => Err(fault),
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

/// A `date`: a day of the Gregorian calendar, of the years 1 to 9999. Its
/// default is 1970-01-01, day 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Date(i32);

impl Date {
    /// The date of that year, month and day, where there is one.
    pub fn new(year: i32, month: i32, day: i32) -> Option<Self> {
        if !(1..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
            return None;
        }
        // A day that the month has not is one of the next month.
        let days = days_from_civil(year, month, day);
        (civil_from_days(days) == (year, month, day)).then_some(Self(days))
    }

    /// The date so many days after 1970-01-01, where it is of those years.
    #[inline]
    pub fn from_days(days: i32) -> Option<Self> {
        (FIRST_DAY..=LAST_DAY).contains(&days).then_some(Self(days))
    }

    /// The days from 1970-01-01.
    #[inline]
    pub const fn days(self) -> i32 {
        self.0
    }

    /// The year, the month and the day.
    pub fn parts(self) -> (i32, i32, i32) {
        civil_from_days(self.0)
    }

    /// The day of its year, from 1.
    pub(crate) fn of_year(self) -> i32 {
        self.0 - days_from_civil(self.parts().0, 1, 1) + 1
    }

    /// The day of the week, from 0 for a Sunday.
    pub(crate) fn of_week(self) -> i32 {
        // 1970-01-01 was a Thursday.
        (self.0 + 4).rem_euclid(7)
    }

    /// The microsecond at which it begins, on its own clock.
    #[inline]
    fn start(self) -> i64 {
        i64::from(self.0) * DAY
    }

    /// `self + by`: the local time that far from the start of the date,
    /// whatever the duration (OPS-10).
    #[inline]
    pub fn plus(self, by: Duration) -> Result<CivilDateTime, Fault> {
        self.at(Time::default()).plus(by)
    }

    /// `self - by`, as [`plus`](Self::plus).
    #[inline]
    pub fn minus(self, by: Duration) -> Result<CivilDateTime, Fault> {
        self.at(Time::default()).minus(by)
    }

    /// `self - earlier`: whole days, and always in range.
    #[inline]
    pub fn since(self, earlier: Self) -> Duration {
        Duration(self.start() - earlier.start())
    }

    /// `self + time`: that time on that date (OPS-1).
    #[inline]
    pub fn at(self, time: Time) -> CivilDateTime {
        CivilDateTime(self.start() + time.0)
    }

    /// `convert<datetime>`: the start of the date, in UTC (OPS-4).
    #[inline]
    pub fn in_utc(self) -> DateTime {
        DateTime(self.start())
    }
}

/// A `time`: a time of day, in microseconds from midnight. Its default is
/// midnight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Time(i64);

impl Time {
    /// The time so many microseconds after midnight, where it is of that day.
    #[inline]
    pub fn from_micros(micros: i64) -> Option<Self> {
        (0..DAY).contains(&micros).then_some(Self(micros))
    }

    /// The microseconds from midnight.
    #[inline]
    pub const fn micros(self) -> i64 {
        self.0
    }
}

/// What an instant was `moved` to, where that is of the years 1 to 9999.
#[inline]
fn instant(moved: Result<i64, Fault>) -> Result<i64, Fault> {
    moved.and_then(|at| in_years(at).ok_or(Fault::OutOfRange))
}

/// `at`, where it is of the years 1 to 9999.
#[inline]
fn in_years(at: i64) -> Option<i64> {
    (FIRST_INSTANT..=LAST_INSTANT).contains(&at).then_some(at)
}

/// The day and the time of day of a microsecond of the years 1 to 9999.
#[inline]
fn split(at: i64) -> (Date, Time) {
    // Those years have less than 2^22 days.
    (Date(at.div_euclid(DAY) as i32), Time(at.rem_euclid(DAY)))
}

/// A `datetime`: an instant of the years 1 to 9999, in microseconds from
/// 1970-01-01 in UTC, which is its default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct DateTime(i64);

impl DateTime {
    /// The instant so many microseconds after 1970-01-01, where it is of those
    /// years.
    #[inline]
    pub fn from_micros(micros: i64) -> Option<Self> {
        in_years(micros).map(Self)
    }

    /// The microseconds from 1970-01-01.
    #[inline]
    pub const fn micros(self) -> i64 {
        self.0
    }

    /// `self + by`.
    #[inline]
    pub fn plus(self, by: Duration) -> Result<Self, Fault> {
        instant(add(self.0, by.0)).map(Self)
    }

    /// `self - by`.
    #[inline]
    pub fn minus(self, by: Duration) -> Result<Self, Fault> {
        instant(subtract(self.0, by.0)).map(Self)
    }

    /// `self - earlier`. Of two instants of those years it is always in range.
    #[inline]
    pub fn since(self, earlier: Self) -> Duration {
        Duration(self.0 - earlier.0)
    }

    /// `convert<date>`: the date of the instant, in UTC (OPS-4).
    #[inline]
    pub fn date(self) -> Date {
        split(self.0).0
    }

    /// The time of day of the instant, in UTC.
    #[inline]
    pub fn time(self) -> Time {
        split(self.0).1
    }
}

/// A `civil_datetime`: a local date and time in no zone, of the years 1 to
/// 9999. Its default is the start of 1970-01-01.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct CivilDateTime(i64);

impl CivilDateTime {
    /// The local time so many microseconds after the start of 1970-01-01,
    /// where it is of those years.
    #[inline]
    pub fn from_micros(micros: i64) -> Option<Self> {
        in_years(micros).map(Self)
    }

    /// The microseconds from the start of 1970-01-01 on its own clock.
    #[inline]
    pub const fn micros(self) -> i64 {
        self.0
    }

    /// `self + by`, on its own clock.
    #[inline]
    pub fn plus(self, by: Duration) -> Result<Self, Fault> {
        instant(add(self.0, by.0)).map(Self)
    }

    /// `self - by`, on its own clock.
    #[inline]
    pub fn minus(self, by: Duration) -> Result<Self, Fault> {
        instant(subtract(self.0, by.0)).map(Self)
    }

    /// `self - earlier`, both on one clock: always in range.
    #[inline]
    pub fn since(self, earlier: Self) -> Duration {
        Duration(self.0 - earlier.0)
    }

    /// Its date.
    #[inline]
    pub fn date(self) -> Date {
        split(self.0).0
    }

    /// Its time of day.
    #[inline]
    pub fn time(self) -> Time {
        split(self.0).1
    }
}

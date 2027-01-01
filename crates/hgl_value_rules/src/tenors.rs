//! Tenor values and calendar primitives shared by the analyser and Rust target.
//! Core's calendar.hgl handles business-day moves and rolling (TEN-5 to TEN-8).

use std::cmp::Ordering;
use std::fmt;

use crate::temporal::Date;
use crate::{Fault, add, multiply, subtract};

/// TYPE-17: the form is part of the value, even for 0B and 0D.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tenor {
    /// Years and weeks are already counted as months and days (LEX-28).
    Moves {
        /// The month count.
        months: i64,
        /// The day count.
        days: i64,
    },
    /// A count on a business calendar.
    BusinessDays(i64),
}

/// It only fills a local until its first value.
impl Default for Tenor {
    fn default() -> Self {
        Self::Moves { months: 0, days: 0 }
    }
}

impl Tenor {
    /// TEN-1: the count for core's business-day candidates, or null.
    #[inline]
    pub fn business_days(self) -> Option<i64> {
        match self {
            Self::BusinessDays(count) => Some(count),
            Self::Moves { .. } => None,
        }
    }

    /// TEN-2: add the corresponding counts of two tenors of the same form.
    #[inline]
    pub fn plus(self, other: Self) -> Result<Self, Fault> {
        self.combine(other, add)
    }

    /// TEN-2: subtract directly. Even the least count can be subtracted from itself.
    #[inline]
    pub fn minus(self, other: Self) -> Result<Self, Fault> {
        self.combine(other, subtract)
    }

    #[inline]
    fn combine(
        self,
        other: Self,
        op: impl Fn(i64, i64) -> Result<i64, Fault>,
    ) -> Result<Self, Fault> {
        match (self, other) {
            (Self::BusinessDays(a), Self::BusinessDays(b)) => op(a, b).map(Self::BusinessDays),
            (Self::Moves { months, days }, Self::Moves { months: m, days: d }) => Ok(Self::Moves {
                months: op(months, m)?,
                days: op(days, d)?,
            }),
            _ => Err(Fault::MixedTenorUnits),
        }
    }

    /// TEN-2: negate each count, failing if any is the least i64.
    #[inline]
    pub fn negated(self) -> Result<Self, Fault> {
        self.times(-1)
    }

    /// TEN-2: scale each count, keeping its form even for a zero factor.
    #[inline]
    pub fn times(self, factor: i64) -> Result<Self, Fault> {
        match self {
            Self::BusinessDays(count) => multiply(count, factor).map(Self::BusinessDays),
            Self::Moves { months, days } => Ok(Self::Moves {
                months: multiply(months, factor)?,
                days: multiply(days, factor)?,
            }),
        }
    }
}

/// TEN-3: different forms and counts that order in opposite directions are unordered.
impl PartialOrd for Tenor {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        match (self, other) {
            (Self::BusinessDays(a), Self::BusinessDays(b)) => Some(a.cmp(b)),
            (Self::Moves { months, days }, Self::Moves { months: m, days: d }) => {
                match (months.cmp(m), days.cmp(d)) {
                    (Ordering::Equal, order) | (order, Ordering::Equal) => Some(order),
                    (a, b) if a == b => Some(a),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

/// TEN-9: one sign for each count, followed by its nonzero units.
fn units(
    out: &mut fmt::Formatter<'_>,
    count: i64,
    size: u64,
    large: char,
    small: char,
) -> fmt::Result {
    if count < 0 {
        out.write_str("-")?;
    }
    // The magnitude of i64::MIN fits only as an unsigned count.
    let n = count.unsigned_abs();
    if n >= size {
        write!(out, "{}{large}", n / size)?;
    }
    if !n.is_multiple_of(size) {
        write!(out, "{}{small}", n % size)?;
    }
    Ok(())
}

/// TEN-9, OPS-6: the default text of a tenor.
impl fmt::Display for Tenor {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::BusinessDays(count) => write!(out, "{count}B"),
            Self::Moves { months: 0, days: 0 } => out.write_str("0D"),
            Self::Moves { months, days } => {
                units(out, months, 12, 'Y', 'M')?;
                units(out, days, 7, 'W', 'D')
            }
        }
    }
}

/// TEN-4: move by months, clamping to the last day if necessary, then by days.
/// Core calls this only for months and days. A business tenor has neither.
#[inline]
pub fn moved(day: Date, by: Tenor) -> Result<Date, Fault> {
    let Tenor::Moves { months, days } = by else {
        return Ok(day);
    };
    let (year, month, dom) = day.parts();
    // January of year 1 is month zero. Euclidean division puts even a
    // negative month in the first 400-year cycle of the Gregorian calendar.
    let index = i128::from((year - 1) * 12 + month - 1) + i128::from(months);
    let cycles = index.div_euclid(4800);
    let within = index.rem_euclid(4800) as i32;
    let year = 1 + within / 12;
    let month = 1 + within % 12;
    // At most four tries, from the 31st down to the 28th.
    let clamped = (1..=dom)
        .rev()
        .find_map(|d| Date::new(year, month, d))
        .ok_or(Fault::OutOfRange)?;
    // Only the final date must be representable. Even an i64 of months
    // converted to days, plus an i64 of days, fits in i128.
    let result = i128::from(clamped.days()) + cycles * 146_097 + i128::from(days);
    i32::try_from(result)
        .ok()
        .and_then(Date::from_days)
        .ok_or(Fault::OutOfRange)
}

/// TEN-5: Saturday or Sunday on the Weekdays calendar.
#[inline]
pub fn weekend(day: Date) -> bool {
    matches!(day.of_week(), 6 | 0)
}

/// TEN-8: a modified roll tests both year and month.
#[inline]
pub fn same_month(lhs: Date, rhs: Date) -> bool {
    let (year, month, _) = lhs.parts();
    let (other_year, other_month, _) = rhs.parts();
    (year, month) == (other_year, other_month)
}

// Core's native scalar operators of the temporal types
// (`hgl/native/scalar_operators.hgl`, core's scalar contract OPS-1, OPS-2
// and OPS-10): a duration's arithmetic, an instant moved by a duration, the
// duration between two instants, a date and a time combined, and two zoned
// datetimes compared. Each is named as scalar.h says.
//
// OPS-10: "A `duration` result is the exact result rounded to the nearest
// duration the type holds, a tie to the even one ... A `duration` or an
// instant result outside its type's range is an HGL error with code
// `numeric.out_of_range`, as an `i64` result is (NUM-2): it neither wraps nor
// saturates. So is a `duration` multiplied or divided by a NaN or an
// infinity." A duration holds any signed 64-bit count of microseconds; an
// instant, a `datetime` or a `civil_datetime`, one of the years 1 to 9999
// (TYPE-2), as does the wall clock of a `zoned_datetime`.
#pragma once

#include <hglrt/failure.h>
#include <hglrt/scalar.h>
#include <hglrt/values.h>

#include <chrono>
#include <cstdint>
#include <source_location>
#include <string_view>

namespace hglrt {

// ---- Durations (OPS-1, OPS-10) -------------------------------------------

/// `neg_(value: duration) -> duration`: the negation, checked: that of the
/// least duration is out of range.
duration neg__duration(duration value, std::source_location where = std::source_location::current());

/// `add_(lhs: duration, rhs: duration) -> duration`: the sum, checked.
duration add__duration_duration(duration lhs, duration rhs,
                                std::source_location where = std::source_location::current());

/// `sub_(lhs: duration, rhs: duration) -> duration`: the difference,
/// checked.
duration sub__duration_duration(duration lhs, duration rhs,
                                std::source_location where = std::source_location::current());

/// `mul_(lhs: duration, rhs: i64) -> duration`: the product, checked. Core's
/// HGL candidate takes the operands the other way round.
duration mul__duration_i64(duration lhs, i64 rhs,
                           std::source_location where = std::source_location::current());

/// `mul_(lhs: duration, rhs: f64) -> duration`: the exact product rounded to
/// the microsecond, a tie to the even one (`3us * 0.5` is `2us`); an infinity
/// or a NaN factor, or a product outside the range, is out of range.
duration mul__duration_f64(duration lhs, f64 rhs,
                           std::source_location where = std::source_location::current());

namespace detail {
/// `lhs / rhs`, `rhs` not zero: the exact quotient rounded to the
/// microsecond, a tie to the even one, checked.
duration duration_quotient(duration lhs, i64 rhs, std::source_location where);

/// `lhs / rhs`, `rhs` not zero: as above; an infinity or a NaN divisor is
/// out of range.
duration duration_quotient(duration lhs, f64 rhs, std::source_location where);
} // namespace detail

/// `div_<zero>(lhs: duration, rhs: i64)`: the quotient rounded to the
/// microsecond (`5m / 3` is `100s`, `2us / 3` is `1us`). It admits `.fail`,
/// the default, and `.error` (NUM-12: the result holds no infinity or NaN).
template <ZeroPolicy zero = ZeroPolicy::fail>
detail::divided<duration, zero>
div__duration_i64(duration lhs, i64 rhs, std::source_location where = std::source_location::current()) {
    static_assert(zero == ZeroPolicy::fail || zero == ZeroPolicy::error,
                  "NUM-12: a duration divided by a number admits only .fail and .error");
    if (rhs == 0) {
        if constexpr (zero == ZeroPolicy::error) {
            return std::unexpected(detail::division_by_zero());
        } else {
            detail::fail_division_by_zero(where);
        }
    }
    return detail::duration_quotient(lhs, rhs, where);
}

/// `div_<zero>(lhs: duration, rhs: f64)`: as `div__duration_i64`; a zero of
/// either sign is a zero divisor, and an infinity or a NaN is out of range.
template <ZeroPolicy zero = ZeroPolicy::fail>
detail::divided<duration, zero>
div__duration_f64(duration lhs, f64 rhs, std::source_location where = std::source_location::current()) {
    static_assert(zero == ZeroPolicy::fail || zero == ZeroPolicy::error,
                  "NUM-12: a duration divided by a number admits only .fail and .error");
    if (rhs == 0.0) {
        if constexpr (zero == ZeroPolicy::error) {
            return std::unexpected(detail::division_by_zero());
        } else {
            detail::fail_division_by_zero(where);
        }
    }
    return detail::duration_quotient(lhs, rhs, where);
}

/// `div_<zero>(lhs: duration, rhs: duration)`: the ratio of the two counts,
/// the `f64` nearest it. It admits every policy, and defaults to `.ieee`, as
/// a quotient of numbers does: `5m / 0s` is positive infinity, `0s / 0s` a
/// NaN.
template <ZeroPolicy zero = ZeroPolicy::ieee>
detail::divided<f64, zero>
div__duration_duration(duration lhs, duration rhs,
                       std::source_location where = std::source_location::current()) {
    return div__i64_i64<zero>(lhs.count(), rhs.count(), where);
}

/// `floordiv_<zero>(lhs: duration, rhs: duration)`: how many whole `rhs`
/// there are in `lhs`, rounded toward negative infinity (NUM-1), an `i64`,
/// checked. It admits `.fail`, the default, and `.error` (NUM-12).
template <ZeroPolicy zero = ZeroPolicy::fail>
detail::divided<i64, zero>
floordiv__duration_duration(duration lhs, duration rhs,
                            std::source_location where = std::source_location::current()) {
    return floordiv__i64_i64<zero>(lhs.count(), rhs.count(), where);
}

/// `mod_<zero>(lhs: duration, rhs: duration)`: the remainder of the exact
/// floor quotient (OPS-13), as microseconds: a nonzero remainder has the
/// divisor's sign (`-7m % 3m` is `2m`, `7m % -3m` is `-2m`). The least
/// duration by `-1us` is `0us`, though its quotient is out of range of an
/// `i64`. It admits `.fail`, the default, and `.error` (NUM-12).
template <ZeroPolicy zero = ZeroPolicy::fail>
detail::divided<duration, zero>
mod__duration_duration(duration lhs, duration rhs,
                       std::source_location where = std::source_location::current()) {
    static_assert(zero == ZeroPolicy::fail || zero == ZeroPolicy::error,
                  "NUM-12: a duration modulo admits only .fail and .error");
    if constexpr (zero == ZeroPolicy::error) {
        const result<i64> count = mod__i64_i64<zero>(lhs.count(), rhs.count(), where);
        if (!count) {
            return std::unexpected(count.error());
        }
        return duration{*count};
    } else {
        return duration{mod__i64_i64<zero>(lhs.count(), rhs.count(), where)};
    }
}

// ---- Instants (OPS-1, OPS-10) --------------------------------------------

/// `add_(lhs: datetime, rhs: duration) -> datetime`: the instant `rhs` after
/// `lhs`, exact to the microsecond and checked.
datetime add__datetime_duration(datetime lhs, duration rhs,
                                std::source_location where = std::source_location::current());

/// `sub_(lhs: datetime, rhs: duration) -> datetime`: the instant `rhs`
/// before `lhs`, checked.
datetime sub__datetime_duration(datetime lhs, duration rhs,
                                std::source_location where = std::source_location::current());

/// `sub_(lhs: datetime, rhs: datetime) -> duration`: the time from `rhs` to
/// `lhs`, checked.
duration sub__datetime_datetime(datetime lhs, datetime rhs,
                                std::source_location where = std::source_location::current());

/// `add_(lhs: civil_datetime, rhs: duration) -> civil_datetime`: the local
/// time `rhs` after `lhs`, checked.
civil_datetime add__civil_datetime_duration(civil_datetime lhs, duration rhs,
                                            std::source_location where = std::source_location::current());

/// `sub_(lhs: civil_datetime, rhs: duration) -> civil_datetime`: the local
/// time `rhs` before `lhs`, checked.
civil_datetime sub__civil_datetime_duration(civil_datetime lhs, duration rhs,
                                            std::source_location where = std::source_location::current());

/// `sub_(lhs: civil_datetime, rhs: civil_datetime) -> duration`: the time
/// from `rhs` to `lhs` on one clock, checked.
duration sub__civil_datetime_civil_datetime(civil_datetime lhs, civil_datetime rhs,
                                            std::source_location where = std::source_location::current());

/// `add_(lhs: date, rhs: duration) -> civil_datetime`: OPS-10, "A `date`
/// with a `duration` added or taken away is the `civil_datetime` that far
/// from the start of the date, whatever the duration": `@2026-09-03 + 36h` is
/// `@2026-09-04T12:00`.
civil_datetime add__date_duration(date lhs, duration rhs,
                                  std::source_location where = std::source_location::current());

/// `sub_(lhs: date, rhs: duration) -> civil_datetime`: the local time `rhs`
/// before the start of `lhs`.
civil_datetime sub__date_duration(date lhs, duration rhs,
                                  std::source_location where = std::source_location::current());

/// `sub_(lhs: date, rhs: date) -> duration`: the time from the start of
/// `rhs` to the start of `lhs`, whole days.
duration sub__date_date(date lhs, date rhs);

/// `add_(lhs: date, rhs: time) -> civil_datetime`: that time on that date
/// (OPS-1). Core's HGL candidate takes the operands the other way round.
civil_datetime add__date_time(date lhs, time rhs);

/// `add_(lhs: zoned_datetime, rhs: duration) -> zoned_datetime`: OPS-10, "the
/// instant that far away, in the same zone: its wall clock and offset are the
/// zone's at that instant". The offset is the one hgraph's time-zone
/// provider for the process gives (`make_time_zone_provider`), as hgraph's
/// own codecs read one: a value function is given no run's store to find a
/// provider of the run's in. A wall clock outside the years 1 to 9999 is out
/// of range.
zoned_datetime add__zoned_datetime_duration(const zoned_datetime& lhs, duration rhs,
                                            std::source_location where = std::source_location::current());

/// `sub_(lhs: zoned_datetime, rhs: duration) -> zoned_datetime`: the
/// instant `rhs` before, in the same zone.
zoned_datetime sub__zoned_datetime_duration(const zoned_datetime& lhs, duration rhs,
                                            std::source_location where = std::source_location::current());

// ---- Date and clock properties (TYPE-2, IDX-8) ----------------------------
//
// `trade.year` is `year_of(trade)`, and so on for the seven properties. A
// `datetime` is read in UTC, and a `zoned_datetime` on its own zone's clock at
// the instant, by the offset it holds: neither asks a zone provider. Any other
// value is read as it is written.

namespace detail {
/// The calendar date that a value's `year`, `month` and `day` are of.
inline date calendar_of(date value) {
    return value;
}
inline date calendar_of(datetime value) {
    return date{std::chrono::floor<std::chrono::days>(value)};
}
inline date calendar_of(const civil_datetime& value) {
    return value.date();
}
inline date calendar_of(const zoned_datetime& value) {
    return value.civil().date();
}

/// The time of day that a value's clock properties are of, in microseconds
/// from midnight.
inline i64 clock_of(time value) {
    return value.microseconds;
}
inline i64 clock_of(const zoned_time& value) {
    return value.time().microseconds;
}
inline i64 clock_of(datetime value) {
    // `floor` goes to the midnight before, for an instant before 1970 too.
    return duration{value - std::chrono::floor<std::chrono::days>(value)}.count();
}
inline i64 clock_of(const civil_datetime& value) {
    return value.time().microseconds;
}
inline i64 clock_of(const zoned_datetime& value) {
    return value.civil().time().microseconds;
}
} // namespace detail

/// `value.year`: the Gregorian year, 1 to 9999.
template <class T>
i64 year_of(const T& value) {
    return static_cast<int>(detail::calendar_of(value).year());
}

/// `value.month`: 1 for January to 12.
template <class T>
i64 month_of(const T& value) {
    return static_cast<unsigned>(detail::calendar_of(value).month());
}

/// `value.day`: the day of the month, from 1.
template <class T>
i64 day_of(const T& value) {
    return static_cast<unsigned>(detail::calendar_of(value).day());
}

/// `value.hour`: the hour of the day, 0 to 23.
template <class T>
i64 hour_of(const T& value) {
    return detail::clock_of(value) / 3'600'000'000;
}

/// `value.minute`: the minute of the hour, 0 to 59.
template <class T>
i64 minute_of(const T& value) {
    return detail::clock_of(value) / 60'000'000 % 60;
}

/// `value.second`: the second of the minute, 0 to 59.
template <class T>
i64 second_of(const T& value) {
    return detail::clock_of(value) / 1'000'000 % 60;
}

/// `value.microsecond`: the microseconds since the start of the second, 0 to
/// 999,999.
template <class T>
i64 microsecond_of(const T& value) {
    return detail::clock_of(value) % 1'000'000;
}

// ---- Zones (LEX-12) ---------------------------------------------------------
//
// LEX-12: "The selected run provider checks exact catalog membership and
// offset consistency." The provider is hgraph's time-zone provider for the
// process, as `add__zoned_datetime_duration` reads one. A literal that fails
// its check fails where it is evaluated, with `date_time.zone_resolution`.
// The first use of the provider in a process states its zone data in the
// log, `zone data 2026f`, so that a replay knows which a run had.

/// `@[Europe/London]`, a `timezone` literal: the zone `name`, where the
/// provider's catalogue has it.
hgraph::ZoneId zone_literal(std::string_view name,
                            std::source_location where = std::source_location::current());

/// `@09:30[Europe/London]`, a `zoned_time` literal: the time `at` in the zone
/// `name`, checked as `zone_literal` checks it. It is on no date, so it has
/// no offset to check.
hgraph::ZonedTime zoned_time_literal(time at, std::string_view name,
                                     std::source_location where = std::source_location::current());

/// `@2026-09-03T09:30+01:00[Europe/London]`, a `zoned_datetime` literal: the
/// instant `at`, written `offset_seconds` east of UTC, in the zone `name`,
/// checked as `zone_literal` checks it. The offset written is the zone's own
/// at the instant, or the literal fails: "A time a change of offset repeats
/// is one instant at each of its two offsets, and a time it skips is at
/// none".
zoned_datetime zoned_datetime_literal(datetime at, std::int32_t offset_seconds, std::string_view name,
                                      std::source_location where = std::source_location::current());

/// Where a literal is written, as a diagnostic says it: its file, and its
/// line and column from 1.
struct LiteralPlace {
    std::string_view file;
    std::uint32_t line;
    std::uint32_t column;
};

/// ERR-10: whether the function around a literal acknowledges
/// `date_time.offset_chosen`.
enum class OffsetChoice : bool { warned, acknowledged };

/// `@2026-09-03T09:30[Europe/London]`, a `zoned_datetime` literal with no
/// offset (LEX-12): the wall clock `local` in the zone `name`, checked as
/// `zone_literal` checks it, at the offset the zone has there. "In both cases
/// the offset in force before the change is used": of a time that occurs
/// twice the first is taken, and one that does not occur is moved forward by
/// the length of the gap. The process's log warns of either once for each
/// `place` (`date_time.offset_chosen`), unless it is `acknowledged`. An
/// instant outside the years 1 to 9999 fails.
zoned_datetime zoned_datetime_from_local(civil_datetime local, std::string_view name, LiteralPlace place,
                                         OffsetChoice choice,
                                         std::source_location where = std::source_location::current());

// ---- Conversions to a time and in a zone (TYPE-2, LEX-12) --------------------
//
// The natives that core's conversions of these types are written with
// (hgl_core#1046). They ask the provider that the literals above ask. A zone
// that it does not have fails with `date_time.zone_resolution`, and a result
// whose instant or wall clock is outside the years 1 to 9999 with
// `numeric.out_of_range`.

/// `time_after_midnight(since: duration) -> time`: the time of day `since`
/// after midnight. Core calls it with 0us to 23:59:59.999999 only.
time fn_time_after_midnight(duration since);

/// `zoned_at(instant: datetime, zone: timezone) -> zoned_datetime`: that
/// instant, at the offset `zone` has then.
zoned_datetime fn_zoned_at(datetime instant, const timezone& zone,
                           std::source_location where = std::source_location::current());

/// `zoned_from_local(local: civil_datetime, zone: timezone) -> zoned_datetime`:
/// the wall clock `local` in `zone`, by the rule of a literal with no offset
/// (LEX-12): the first of two, and one that does not occur moved forward by
/// the length of the gap. It warns of neither: ERR-10's warning is a literal's.
zoned_datetime fn_zoned_from_local(civil_datetime local, const timezone& zone,
                                   std::source_location where = std::source_location::current());

/// `zoned_instant(value: zoned_datetime) -> datetime`: its instant.
datetime fn_zoned_instant(const zoned_datetime& value);

/// `zoned_zone(value: zoned_datetime) -> timezone`: its zone, by the name it
/// was made with.
timezone fn_zoned_zone(const zoned_datetime& value);

/// `timezone_name(zone: timezone) -> str`: the name, `Europe/London`.
str fn_timezone_name(const timezone& zone);

/// `timezone_named(name: str) -> result<timezone, error>`: the zone `name`. An
/// Err with `convert.invalid` for a name that LEX-12 does not admit, or that
/// the provider does not have.
result<timezone> fn_timezone_named(std::string_view name);

/// `eq_(lhs: zoned_datetime, rhs: zoned_datetime, utc: bool = false) -> bool`
/// (OPS-2, TYPE-2): "equal when their instants and their zone names both
/// are; compared as UTC, they are equal when their instants are". Two
/// names of one zone are two zones.
bool eq__zoned_datetime_zoned_datetime_bool(const zoned_datetime& lhs, const zoned_datetime& rhs,
                                            bool utc = false);

/// `ne_(lhs: zoned_datetime, rhs: zoned_datetime, utc: bool = false) -> bool`:
/// the complement of `eq_` under the same option.
bool ne__zoned_datetime_zoned_datetime_bool(const zoned_datetime& lhs, const zoned_datetime& rhs,
                                            bool utc = false);

} // namespace hglrt

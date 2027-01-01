// Unit tests of core's native scalar operators of the temporal types
// (temporal.h), against the observations core's scalar contract lists
// (`spec/scalar-operators.md`, OPS-10) and the ends of each type's range, and by
// a table shared with Rust.
#include "operand_rows.h"

#include <hglrt/conversions.h>
#include <hglrt/temporal.h>
#include <hglrt/value_text.h>

#include <hgraph/runtime/logger.h>

#include <doctest/doctest.h>

#include <spdlog/sinks/ostream_sink.h>

#include <bit>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <format>
#include <limits>
#include <memory>
#include <optional>
#include <sstream>
#include <stdexcept>
#include <string>
#include <vector>

namespace {

using hglrt::duration;
using hglrt::f64;
using hglrt::i64;
using hglrt::ZeroPolicy;
using std::chrono::days;
using std::chrono::hours;
using std::chrono::microseconds;
using std::chrono::sys_days;
using std::chrono::year;
using std::chrono::year_month_day;
using namespace std::chrono_literals;

constexpr i64 most = std::numeric_limits<i64>::max();
constexpr i64 least = std::numeric_limits<i64>::min();
constexpr f64 infinity = std::numeric_limits<f64>::infinity();
const f64 not_a_number = std::numeric_limits<f64>::quiet_NaN();

/// The code of the HGL failure `call` raises, or none where it raises none.
template <class Call>
std::optional<std::string> code_raised(Call&& call) {
    try {
        call();
    } catch (const hglrt::Failure& failure) {
        return failure.error().code.value_or("(no code)");
    }
    return std::nullopt;
}

/// The first and the last instant of the years 1 to 9999 (TYPE-2).
const hglrt::datetime first_instant = sys_days{year{1} / 1 / 1};
const hglrt::datetime last_instant = sys_days{year{9999} / 12 / 31} + hours{24} - microseconds{1};

/// The civil datetime of the date `day` at `hour` and `minute`.
hglrt::civil_datetime civil(year_month_day day, int hour = 0, int minute = 0) {
    return hglrt::civil_datetime{day, hour, minute};
}

/// The cases shared with the Rust crate `hgl_value_rules`, as one string. The
/// file says what a row is.
constexpr const char* shared_cases =
#include "temporal_cases.inc"
    ;

/// A value as a row writes it: the count of a date, a time, an instant or a
/// duration, or the bits of an `f64`, any NaN as `nan`.
std::string written(i64 count) {
    return std::to_string(count);
}
std::string written(duration value) {
    return written(i64{value.count()});
}
std::string written(hglrt::date value) {
    return written(i64{sys_days{value}.time_since_epoch().count()});
}
std::string written(hglrt::datetime value) {
    return written(duration{value.time_since_epoch()});
}
std::string written(const hglrt::civil_datetime& value) {
    return written(value.epoch_microseconds());
}
std::string written(f64 value) {
    return std::isnan(value) ? "nan" : std::format("0x{:016x}", std::bit_cast<std::uint64_t>(value));
}

/// NUM-9, NUM-10: the result value records an error separately from a raised failure.
template <class T>
std::string written(const hglrt::result<T>& value) {
    return value ? "ok:" + written(*value) : "err:" + value.error().code.value_or("(no code)");
}

/// OPS-2, OPS-3, OPS-12: temporals are ordered and equality is equivalence.
template <class T>
std::string written_order(const T& left, const T& right) {
    using hglrt::CmpResult;
    const auto order = hglrt::compare__T_T(left, right);
    CHECK((left == right) == (order == CmpResult::equivalent));
    switch (order) {
        case CmpResult::less: return "less";
        case CmpResult::equivalent: return "equivalent";
        case CmpResult::greater: return "greater";
        case CmpResult::unordered: return "unordered";
    }
    throw std::invalid_argument("unknown comparison outcome");
}

/// The result of a row's operation on its operands, or the name that the table
/// gives its failure.
std::string result_of(const std::string& operation, const std::string& left, const std::string& right) {
    const bool unary = operation == "negate" || operation == "date_in_utc" || operation == "datetime_date";
    REQUIRE(right.empty() == unary);
    const auto count = [](const std::string& text) { return i64{std::stoll(text)}; };
    const auto real = [](const std::string& text) { return std::bit_cast<f64>(std::stoull(text, nullptr, 16)); };
    const auto time = [&](const std::string& text) { return duration{count(text)}; };
    const auto date = [&](const std::string& text) {
        return hglrt::date{sys_days{days{static_cast<int>(count(text))}}};
    };
    const auto instant = [&](const std::string& text) { return hglrt::datetime{time(text)}; };
    const auto local = [&](const std::string& text) {
        return hglrt::civil_datetime::from_epoch_microseconds(count(text));
    };
    const auto apply = [&]() -> std::string {
        if (operation == "negate") return written(hglrt::neg__duration(time(left)));
        if (operation == "add") return written(hglrt::add__duration_duration(time(left), time(right)));
        if (operation == "subtract") return written(hglrt::sub__duration_duration(time(left), time(right)));
        if (operation == "multiply") return written(hglrt::mul__duration_i64(time(left), count(right)));
        if (operation == "multiply_f64") return written(hglrt::mul__duration_f64(time(left), real(right)));
        if (operation == "divide") return written(hglrt::div__duration_i64(time(left), count(right)));
        if (operation == "divide_f64") return written(hglrt::div__duration_f64(time(left), real(right)));
        if (operation == "divide_error") {
            return written(hglrt::div__duration_i64<ZeroPolicy::error>(time(left), count(right)));
        }
        if (operation == "divide_f64_error") {
            return written(hglrt::div__duration_f64<ZeroPolicy::error>(time(left), real(right)));
        }
        if (operation == "ratio") return written(hglrt::div__duration_duration(time(left), time(right)));
        if (operation == "ratio_nan") {
            return written(hglrt::div__duration_duration<ZeroPolicy::nan>(time(left), time(right)));
        }
        if (operation == "ratio_fail") {
            return written(hglrt::div__duration_duration<ZeroPolicy::fail>(time(left), time(right)));
        }
        if (operation == "ratio_error") {
            return written(hglrt::div__duration_duration<ZeroPolicy::error>(time(left), time(right)));
        }
        if (operation == "floor_divide") {
            return written(hglrt::floordiv__duration_duration(time(left), time(right)));
        }
        if (operation == "floor_divide_error") {
            return written(hglrt::floordiv__duration_duration<ZeroPolicy::error>(time(left), time(right)));
        }
        if (operation == "modulo") return written(hglrt::mod__duration_duration(time(left), time(right)));
        if (operation == "modulo_error") {
            return written(hglrt::mod__duration_duration<ZeroPolicy::error>(time(left), time(right)));
        }
        if (operation == "datetime_add") {
            return written(hglrt::add__datetime_duration(instant(left), time(right)));
        }
        if (operation == "datetime_subtract") {
            return written(hglrt::sub__datetime_duration(instant(left), time(right)));
        }
        if (operation == "datetime_since") {
            return written(hglrt::sub__datetime_datetime(instant(left), instant(right)));
        }
        if (operation == "civil_add") {
            return written(hglrt::add__civil_datetime_duration(local(left), time(right)));
        }
        if (operation == "civil_subtract") {
            return written(hglrt::sub__civil_datetime_duration(local(left), time(right)));
        }
        if (operation == "civil_since") {
            return written(hglrt::sub__civil_datetime_civil_datetime(local(left), local(right)));
        }
        if (operation == "date_add") return written(hglrt::add__date_duration(date(left), time(right)));
        if (operation == "date_subtract") return written(hglrt::sub__date_duration(date(left), time(right)));
        if (operation == "date_since") return written(hglrt::sub__date_date(date(left), date(right)));
        if (operation == "date_at") {
            return written(hglrt::add__date_time(date(left), hglrt::time{count(right)}));
        }
        if (operation == "date_in_utc") return written(hglrt::convert_date<hglrt::datetime>(date(left)));
        if (operation == "datetime_date") {
            return written(hglrt::convert_datetime<hglrt::date>(instant(left)));
        }
        if (operation == "duration_compare") return written_order(time(left), time(right));
        if (operation == "date_compare") return written_order(date(left), date(right));
        if (operation == "time_compare") {
            return written_order(hglrt::time{count(left)}, hglrt::time{count(right)});
        }
        if (operation == "datetime_compare") return written_order(instant(left), instant(right));
        if (operation == "civil_compare") return written_order(local(left), local(right));
        throw std::invalid_argument("no operation of a row: " + operation);
    };
    std::string found;
    const auto code = code_raised([&] { found = apply(); });
    if (code == "numeric.out_of_range") {
        return "OutOfRange";
    }
    if (code == "numeric.division_by_zero") {
        return "ZeroDivisor";
    }
    return code.value_or(found);
}

} // namespace

TEST_CASE("the shared cases hold (OPS-1 to OPS-4, OPS-10, OPS-12, OPS-13, NUM-3, NUM-9, NUM-10, NUM-12)") {
    std::istringstream lines{shared_cases};
    const auto rows = hglrt::testing::for_operand_rows(lines, [](const std::vector<std::string>& words) {
        // The operation, one operand or two, and the result.
        REQUIRE((words.size() == 3 || words.size() == 4));
        CHECK(result_of(words[0], words[1], words.size() == 4 ? words[2] : "") == words.back());
    });
    CHECK(rows > 500);
}

TEST_CASE("a duration's arithmetic is exact and checked (OPS-1, OPS-10)") {
    CHECK(hglrt::add__duration_duration(5min, 30s) == 330s);
    CHECK(hglrt::sub__duration_duration(5min, 30s) == 270s);
    CHECK(hglrt::neg__duration(5min) == -5min);
    CHECK(hglrt::mul__duration_i64(5min, 2) == 10min);
    CHECK(hglrt::mul__duration_i64(5min, -2) == -10min);
    const duration longest{most};
    const duration shortest{least};
    CHECK(hglrt::add__duration_duration(longest - 1us, 1us) == longest);
    CHECK(code_raised([&] { (void)hglrt::add__duration_duration(longest, 1us); }) == "numeric.out_of_range");
    CHECK(code_raised([&] { (void)hglrt::sub__duration_duration(shortest, 1us); }) == "numeric.out_of_range");
    CHECK(code_raised([&] { (void)hglrt::neg__duration(shortest); }) == "numeric.out_of_range");
    CHECK(hglrt::neg__duration(longest) == shortest + 1us);
    CHECK(code_raised([&] { (void)hglrt::mul__duration_i64(longest, 2); }) == "numeric.out_of_range");
    CHECK(code_raised([&] { (void)hglrt::mul__duration_i64(shortest, -1); }) == "numeric.out_of_range");
}

TEST_CASE("a duration times an f64 is rounded to the microsecond, a tie to even (OPS-10)") {
    // core's case reverse_scaling: `mul_(10s, 0.5) == 5s`.
    CHECK(hglrt::mul__duration_f64(10s, 0.5) == 5s);
    // "`1us * 0.5`; `3us * 0.5`": `0us`; `2us`.
    CHECK(hglrt::mul__duration_f64(1us, 0.5) == 0us);
    CHECK(hglrt::mul__duration_f64(3us, 0.5) == 2us);
    CHECK(hglrt::mul__duration_f64(5us, 0.5) == 2us);
    CHECK(hglrt::mul__duration_f64(-3us, 0.5) == -2us);
    CHECK(hglrt::mul__duration_f64(3us, -0.5) == -2us);
    CHECK(hglrt::mul__duration_f64(-5us, -0.5) == 2us);
    // Not a tie: the exact product of 0.1, a little more than a tenth.
    CHECK(hglrt::mul__duration_f64(5us, 0.1) == 1us);
    CHECK(hglrt::mul__duration_f64(1s, 1.5) == 1500ms);
    CHECK(hglrt::mul__duration_f64(1us, 0x1p-1074) == 0us);
    CHECK(hglrt::mul__duration_f64(1us, -0.0) == 0us);
    CHECK(hglrt::mul__duration_f64(duration{least}, 1.0) == duration{least});
    CHECK(hglrt::mul__duration_f64(duration{1}, 0x1p62) == duration{i64{1} << 62});
    // "A duration times an infinity or a NaN": numeric.out_of_range; so is a
    // product outside the range.
    CHECK(code_raised([] { (void)hglrt::mul__duration_f64(1s, infinity); }) == "numeric.out_of_range");
    CHECK(code_raised([] { (void)hglrt::mul__duration_f64(0s, not_a_number); }) == "numeric.out_of_range");
    CHECK(code_raised([] { (void)hglrt::mul__duration_f64(duration{least}, -1.0); }) ==
          "numeric.out_of_range");
    CHECK(code_raised([] { (void)hglrt::mul__duration_f64(duration{1}, 0x1p63); }) == "numeric.out_of_range");
    CHECK(code_raised([] { (void)hglrt::mul__duration_f64(1s, 1e300); }) == "numeric.out_of_range");
}

TEST_CASE("a duration divided by a number is rounded to the microsecond (OPS-10, NUM-12)") {
    // "`5m / 3`": `100s`, exactly; "`1us / 3`; `2us / 3`": `0us`; `1us`.
    CHECK(hglrt::div__duration_i64(5min, 3) == 100s);
    CHECK(hglrt::div__duration_i64(1us, 3) == 0us);
    CHECK(hglrt::div__duration_i64(2us, 3) == 1us);
    CHECK(hglrt::div__duration_i64(-2us, 3) == -1us);
    // A tie goes to the even one.
    CHECK(hglrt::div__duration_i64(1us, 2) == 0us);
    CHECK(hglrt::div__duration_i64(3us, 2) == 2us);
    CHECK(hglrt::div__duration_i64(-3us, -2) == 2us);
    CHECK(hglrt::div__duration_i64(duration{least}, 1) == duration{least});
    CHECK(code_raised([] { (void)hglrt::div__duration_i64(duration{least}, -1); }) == "numeric.out_of_range");
    CHECK(hglrt::div__duration_f64(5s, 2.0) == 2500ms);
    CHECK(hglrt::div__duration_f64(3us, 2.0) == 2us);
    CHECK(hglrt::div__duration_f64(1us, 3.0) == 0us);
    CHECK(hglrt::div__duration_f64(1us, 1e300) == 0us);
    CHECK(hglrt::div__duration_f64(-3us, 0.5) == -6us);
    CHECK(hglrt::div__duration_f64(1us, 0x1p-62) == duration{i64{1} << 62});
    CHECK(code_raised([] { (void)hglrt::div__duration_f64(1us, 0x1p-63); }) == "numeric.out_of_range");
    CHECK(code_raised([] { (void)hglrt::div__duration_f64(1s, 0x1p-1074); }) == "numeric.out_of_range");
    // "So is a `duration` multiplied or divided by a NaN or an infinity."
    CHECK(code_raised([] { (void)hglrt::div__duration_f64(1s, infinity); }) == "numeric.out_of_range");
    CHECK(code_raised([] { (void)hglrt::div__duration_f64(1s, not_a_number); }) == "numeric.out_of_range");
    // "`5m / 0`": numeric.division_by_zero, and `.error` an Err of it; a
    // divisor that is not zero gives `ok`, whatever then fails.
    CHECK(code_raised([] { (void)hglrt::div__duration_i64(5min, 0); }) == "numeric.division_by_zero");
    CHECK(code_raised([] { (void)hglrt::div__duration_f64(5min, -0.0); }) == "numeric.division_by_zero");
    CHECK(hglrt::div__duration_i64<ZeroPolicy::error>(5min, 0).error().code == "numeric.division_by_zero");
    CHECK(hglrt::div__duration_f64<ZeroPolicy::error>(5min, 0.0).error().code == "numeric.division_by_zero");
    CHECK(*hglrt::div__duration_i64<ZeroPolicy::error>(5min, 3) == 100s);
    CHECK(code_raised([] { (void)hglrt::div__duration_f64<ZeroPolicy::error>(5min, infinity); }) ==
          "numeric.out_of_range");
}

TEST_CASE("two durations divided (OPS-1, NUM-12)") {
    // `5m / 2m` is an f64; "`5m / 0s`": positive infinity.
    CHECK(hglrt::div__duration_duration(5min, 2min) == 2.5);
    CHECK(hglrt::div__duration_duration(1us, 3us) == 1.0 / 3.0);
    CHECK(hglrt::div__duration_duration(5min, 0s) == infinity);
    CHECK(hglrt::div__duration_duration(-5min, 0s) == -infinity);
    CHECK(std::isnan(hglrt::div__duration_duration(0s, 0s)));
    CHECK(std::isnan(hglrt::div__duration_duration<ZeroPolicy::nan>(5min, 0s)));
    CHECK(code_raised([] { (void)hglrt::div__duration_duration<ZeroPolicy::fail>(5min, 0s); }) ==
          "numeric.division_by_zero");
    CHECK(hglrt::div__duration_duration<ZeroPolicy::error>(5min, 0s).error().code ==
          "numeric.division_by_zero");
    // `//` is the whole count, toward negative infinity; "`5m // 0s`":
    // numeric.division_by_zero.
    CHECK(hglrt::floordiv__duration_duration(5min, 2min) == 2);
    CHECK(hglrt::floordiv__duration_duration(-5min, 2min) == -3);
    CHECK(code_raised([] { (void)hglrt::floordiv__duration_duration(5min, 0s); }) ==
          "numeric.division_by_zero");
    CHECK(hglrt::floordiv__duration_duration<ZeroPolicy::error>(5min, 0s).error().code ==
          "numeric.division_by_zero");
    CHECK(code_raised([] { (void)hglrt::floordiv__duration_duration(duration{least}, -1us); }) ==
          "numeric.out_of_range");
    // OPS-13: `%` is the floor remainder, with the divisor's sign.
    CHECK(hglrt::mod__duration_duration(7min, 3min) == 1min);
    CHECK(hglrt::mod__duration_duration(-7min, 3min) == 2min);
    CHECK(hglrt::mod__duration_duration(7min, -3min) == -2min);
    CHECK(hglrt::mod__duration_duration(-7min, -3min) == -1min);
    CHECK(hglrt::mod__duration_duration(6min, -3min) == 0s);
    CHECK(hglrt::mod__duration_duration(0s, 3min) == 0s);
    CHECK(hglrt::mod__duration_duration(90s, 1min) == 30s);
    CHECK(hglrt::mod__duration_duration(duration{least}, -1us) == 0us);
    CHECK(hglrt::mod__duration_duration(duration{least}, 1us) == 0us);
    CHECK(hglrt::mod__duration_duration(duration{least}, 3us) == 1us);
    CHECK(hglrt::mod__duration_duration(duration{least}, -3us) == -2us);
    CHECK(code_raised([] { (void)hglrt::mod__duration_duration(5min, 0s); }) ==
          "numeric.division_by_zero");
    CHECK(hglrt::mod__duration_duration<ZeroPolicy::error>(-7min, 3min).value() == 2min);
    CHECK(hglrt::mod__duration_duration<ZeroPolicy::error>(5min, 0s).error().code ==
          "numeric.division_by_zero");
}

TEST_CASE("an instant moved by a duration stays in the years 1 to 9999 (OPS-10)") {
    // core's case reverse_instant_addition.
    const hglrt::datetime instant = sys_days{year{2026} / 9 / 3} + 9h + 30min;
    CHECK(hglrt::add__datetime_duration(instant, 5min) == instant + 5min);
    CHECK(hglrt::sub__datetime_duration(instant, 5min) == instant - 5min);
    CHECK(hglrt::add__datetime_duration(last_instant - microseconds{5}, microseconds{5}) == last_instant);
    CHECK(hglrt::sub__datetime_duration(first_instant + 1us, 1us) == first_instant);
    // "`@9999-12-31T23:59:59Z + 1d`": numeric.out_of_range.
    CHECK(code_raised([] {
              (void)hglrt::add__datetime_duration(sys_days{year{9999} / 12 / 31} + 23h + 59min + 59s, 24h);
          }) == "numeric.out_of_range");
    CHECK(code_raised([] { (void)hglrt::add__datetime_duration(last_instant, microseconds{1}); }) ==
          "numeric.out_of_range");
    CHECK(code_raised([] { (void)hglrt::add__datetime_duration(first_instant, -microseconds{1}); }) ==
          "numeric.out_of_range");
    CHECK(code_raised([] { (void)hglrt::sub__datetime_duration(first_instant, microseconds{1}); }) ==
          "numeric.out_of_range");
    CHECK(code_raised([] {
              (void)hglrt::add__datetime_duration(hglrt::datetime{microseconds{1}}, duration{most});
          }) == "numeric.out_of_range");
    CHECK(code_raised([] { (void)hglrt::sub__datetime_duration(first_instant, duration{least}); }) ==
          "numeric.out_of_range");
    // Two instants: the duration from one to the other.
    CHECK(hglrt::sub__datetime_datetime(instant + 90s, instant) == 90s);
    CHECK(hglrt::sub__datetime_datetime(instant, instant + 90s) == -90s);
    CHECK(hglrt::sub__datetime_datetime(last_instant, first_instant) == last_instant - first_instant);
    CHECK(code_raised([] {
              (void)hglrt::sub__datetime_datetime(hglrt::datetime{duration{most}}, hglrt::datetime{-1us});
          }) == "numeric.out_of_range");
}

TEST_CASE("a date and a duration give a civil datetime (OPS-1, OPS-10)") {
    const year_month_day day = year{2026} / 9 / 3;
    // "`@2026-09-03 + 2d`": `@2026-09-05T00:00`; "`@2026-09-03 + 36h`":
    // `@2026-09-04T12:00`; "`@2026-09-03 - 1h`": `@2026-09-02T23:00`.
    CHECK(hglrt::add__date_duration(day, 48h) == civil(year{2026} / 9 / 5));
    CHECK(hglrt::add__date_duration(day, 36h) == civil(year{2026} / 9 / 4, 12));
    CHECK(hglrt::sub__date_duration(day, 1h) == civil(year{2026} / 9 / 2, 23));
    CHECK(hglrt::add__date_duration(day, 0us) == civil(day));
    CHECK(hglrt::add__date_duration(year{9999} / 12 / 31, 24h - 1us) ==
          hglrt::civil_datetime{year{9999} / 12 / 31, hgraph::time_of_day(23, 59, 59, 999'999)});
    CHECK(code_raised([] { (void)hglrt::add__date_duration(year{9999} / 12 / 31, 24h); }) ==
          "numeric.out_of_range");
    CHECK(code_raised([] { (void)hglrt::sub__date_duration(year{1} / 1 / 1, 1us); }) ==
          "numeric.out_of_range");
    CHECK(code_raised([] { (void)hglrt::add__date_duration(year{2026} / 9 / 3, duration{most}); }) ==
          "numeric.out_of_range");
    // `@2026-09-04 - @2026-09-03` is a duration, whole days.
    CHECK(hglrt::sub__date_date(year{2026} / 9 / 4, year{2026} / 9 / 3) == 24h);
    CHECK(hglrt::sub__date_date(year{2026} / 3 / 1, year{2026} / 2 / 1) == days{28});
    CHECK(hglrt::sub__date_date(year{1} / 1 / 1, year{9999} / 12 / 31) == -days{3'652'058});
    // core's case reverse_date_time_addition: `@2026-09-03 + @09:30`.
    CHECK(hglrt::add__date_time(day, hgraph::time_of_day(9, 30)) == civil(day, 9, 30));
    CHECK(hglrt::add__date_time(year{9999} / 12 / 31, hgraph::time_of_day(23, 59, 59, 999'999)) ==
          hglrt::add__date_duration(year{9999} / 12 / 31, 24h - 1us));
}

TEST_CASE("a civil datetime is moved on its own clock, in the years 1 to 9999 (OPS-10)") {
    const hglrt::civil_datetime morning = civil(year{2026} / 9 / 3, 9, 30);
    CHECK(hglrt::add__civil_datetime_duration(morning, 5min) == civil(year{2026} / 9 / 3, 9, 35));
    CHECK(hglrt::sub__civil_datetime_duration(morning, 10h) == civil(year{2026} / 9 / 2, 23, 30));
    CHECK(hglrt::sub__civil_datetime_civil_datetime(civil(year{2026} / 9 / 4), morning) == 14h + 30min);
    CHECK(hglrt::sub__civil_datetime_civil_datetime(morning, civil(year{2026} / 9 / 4)) == -(14h + 30min));
    const hglrt::civil_datetime latest = hglrt::add__date_duration(year{9999} / 12 / 31, 24h - 1us);
    CHECK(code_raised([&] { (void)hglrt::add__civil_datetime_duration(latest, 1us); }) ==
          "numeric.out_of_range");
    CHECK(code_raised([] { (void)hglrt::sub__civil_datetime_duration(civil(year{1} / 1 / 1), 1us); }) ==
          "numeric.out_of_range");
    CHECK(code_raised([&] { (void)hglrt::sub__civil_datetime_duration(latest, duration{least}); }) ==
          "numeric.out_of_range");
}

TEST_CASE("a duration moves a zoned datetime's instant, in its zone (OPS-10, TYPE-2)") {
    const auto zones = hgraph::make_time_zone_provider();
    const hgraph::ZoneId london{"Europe/London"};
    const hgraph::ZoneId utc{"UTC"};
    const auto at = [&](hglrt::datetime instant, hgraph::ZoneId zone) {
        return hgraph::at_zone(instant, zone, *zones);
    };
    // London's clocks go forward an hour at 01:00 UTC on 29 March 2026.
    // "`@2026-03-28T12:00+00:00[Europe/London] + 1d`":
    // `@2026-03-29T13:00+01:00[Europe/London]`, 86,400 seconds later.
    const hglrt::zoned_datetime before = at(sys_days{year{2026} / 3 / 28} + 12h, london);
    const hglrt::zoned_datetime after = hglrt::add__zoned_datetime_duration(before, 24h);
    CHECK(after.instant() == before.instant() + 24h);
    CHECK(after.zone() == london);
    CHECK(after.offset_seconds() == 3600);
    CHECK(after.civil() == civil(year{2026} / 3 / 29, 13));
    // "`@2026-03-29T00:30+00:00[Europe/London] + 1h`":
    // `@2026-03-29T02:30+01:00[Europe/London]`.
    const hglrt::zoned_datetime half_past = at(sys_days{year{2026} / 3 / 29} + 30min, london);
    CHECK(hglrt::add__zoned_datetime_duration(half_past, 1h).civil() == civil(year{2026} / 3 / 29, 2, 30));
    CHECK(hglrt::sub__zoned_datetime_duration(after, 24h) == before);
    // core's case reverse_instant_addition:
    // `@2026-09-03T09:30+01:00[Europe/London] + 5m`.
    const hglrt::zoned_datetime summer = at(sys_days{year{2026} / 9 / 3} + 8h + 30min, london);
    CHECK(hglrt::add__zoned_datetime_duration(summer, 5min).civil() == civil(year{2026} / 9 / 3, 9, 35));
    // The instant stays in the years 1 to 9999, and so does its wall clock.
    CHECK(code_raised([&] { (void)hglrt::add__zoned_datetime_duration(at(last_instant, utc), 1us); }) ==
          "numeric.out_of_range");
    const hglrt::zoned_datetime tokyo = at(last_instant - 10h, hgraph::ZoneId{"Asia/Tokyo"});
    CHECK(code_raised([&] { (void)hglrt::add__zoned_datetime_duration(tokyo, 2h); }) ==
          "numeric.out_of_range");
}

TEST_CASE("zoned datetimes are equal by instant and zone, or as UTC by instant (OPS-2, TYPE-2)") {
    const auto zones = hgraph::make_time_zone_provider();
    const hglrt::datetime instant = sys_days{year{2026} / 9 / 3} + 8h + 30min;
    const hglrt::zoned_datetime london = hgraph::at_zone(instant, hgraph::ZoneId{"Europe/London"}, *zones);
    const hglrt::zoned_datetime utc = hgraph::at_zone(instant, hgraph::ZoneId{"UTC"}, *zones);
    // "`... [Europe/London] == ... [UTC]`": false; "`=={utc: true}`": true.
    CHECK_FALSE(hglrt::eq__zoned_datetime_zoned_datetime_bool(london, utc));
    CHECK(hglrt::ne__zoned_datetime_zoned_datetime_bool(london, utc));
    CHECK(hglrt::eq__zoned_datetime_zoned_datetime_bool(london, utc, true));
    CHECK_FALSE(hglrt::ne__zoned_datetime_zoned_datetime_bool(london, utc, true));
    CHECK(hglrt::eq__zoned_datetime_zoned_datetime_bool(london, london));
    // Two names of one zone are two zones.
    const hglrt::zoned_datetime alias = hgraph::at_zone(instant, hgraph::ZoneId{"GB"}, *zones);
    CHECK_FALSE(hglrt::eq__zoned_datetime_zoned_datetime_bool(london, alias));
    CHECK(hglrt::eq__zoned_datetime_zoned_datetime_bool(london, alias, true));
    const hglrt::zoned_datetime later = hglrt::add__zoned_datetime_duration(london, 1us);
    CHECK_FALSE(hglrt::eq__zoned_datetime_zoned_datetime_bool(london, later, true));
}

namespace {
/// The message of the failure to resolve a zone that `call` raises.
template <class Call>
std::optional<std::string> unresolved_zone(Call&& call) {
    try {
        call();
    } catch (const hglrt::Failure& failure) {
        CHECK(failure.error().code == "date_time.zone_resolution");
        return failure.error().message;
    }
    return std::nullopt;
}
} // namespace

TEST_CASE("a zone literal is checked by the provider's catalogue, and its offset by the zone (LEX-12)") {
    const std::string absent = "the zone `Nowhere/Atlantis` is not in the run provider's zone catalogue";
    CHECK(unresolved_zone([] { (void)hglrt::zone_literal("Nowhere/Atlantis"); }) == absent);
    CHECK(unresolved_zone([] {
              (void)hglrt::zoned_time_literal(hgraph::time_of_day(9, 30), "Nowhere/Atlantis");
          }) == absent);
    const hglrt::datetime instant = sys_days{year{2026} / 9 / 3} + 8h + 30min;
    CHECK(unresolved_zone([&] { (void)hglrt::zoned_datetime_literal(instant, 3600, "Nowhere/Atlantis"); }) ==
          absent);
    // `@2026-09-03T09:30+01:00[Europe/London]` is the zone's own offset;
    // `@2026-09-03T08:30+00:00[Europe/London]` is not.
    const hglrt::zoned_datetime london = hglrt::zoned_datetime_literal(instant, 3600, "Europe/London");
    CHECK(london ==
          hgraph::at_zone(instant, hgraph::ZoneId{"Europe/London"}, *hgraph::make_time_zone_provider()));
    CHECK(unresolved_zone([&] { (void)hglrt::zoned_datetime_literal(instant, 0, "Europe/London"); }) ==
          "the offset of `2026-09-03T08:30:00` is not the offset of the zone `Europe/London` at that time");
    CHECK(unresolved_zone([&] { (void)hglrt::zoned_datetime_literal(instant + 7us, 0, "Europe/London"); }) ==
          "the offset of `2026-09-03T08:30:00.000007` is not the offset of the zone `Europe/London` at that "
          "time");
    CHECK(hglrt::zone_literal("Europe/London") == hgraph::ZoneId{"Europe/London"});
    // An alias the catalogue has is a zone of its own name.
    CHECK(hglrt::zone_literal("GB") == hgraph::ZoneId{"GB"});
    CHECK(hglrt::zoned_time_literal(hgraph::time_of_day(9, 30), "UTC").zone() == hgraph::ZoneId{"UTC"});
}

TEST_CASE("the date and clock properties are read in UTC, in the value's zone or as written (TYPE-2, IDX-8)") {
    const hglrt::date leap = year{2024} / 2 / 29;
    CHECK(hglrt::year_of(leap) == 2024);
    CHECK(hglrt::month_of(leap) == 2);
    CHECK(hglrt::day_of(leap) == 29);
    const hglrt::time clock = hgraph::time_of_day(9, 30, 5, 12'000);
    CHECK(hglrt::hour_of(clock) == 9);
    CHECK(hglrt::minute_of(clock) == 30);
    CHECK(hglrt::second_of(clock) == 5);
    CHECK(hglrt::microsecond_of(clock) == 12'000);
    CHECK(hglrt::minute_of(hglrt::zoned_time_literal(clock, "Europe/London")) == 30);
    CHECK(hglrt::day_of(civil(leap, 23, 59)) == 29);
    CHECK(hglrt::hour_of(civil(leap, 23, 59)) == 23);

    // One instant: the 2nd in UTC, and the 3rd in London.
    const hglrt::datetime instant = sys_days{year{2026} / 9 / 2} + 23h + 30min;
    CHECK(hglrt::day_of(instant) == 2);
    CHECK(hglrt::hour_of(instant) == 23);
    const hglrt::zoned_datetime london = hglrt::zoned_datetime_literal(instant, 3600, "Europe/London");
    CHECK(hglrt::day_of(london) == 3);
    CHECK(hglrt::hour_of(london) == 0);

    CHECK(hglrt::year_of(first_instant) == 1);
    CHECK(hglrt::hour_of(first_instant) == 0);
    CHECK(hglrt::year_of(last_instant) == 9999);
    CHECK(hglrt::microsecond_of(last_instant) == 999'999);
    const hglrt::datetime early = sys_days{year{1969} / 12 / 31} + 23h + 59min + 58s + 7us;
    CHECK(hglrt::year_of(early) == 1969);
    CHECK(hglrt::day_of(early) == 31);
    CHECK(hglrt::hour_of(early) == 23);
    CHECK(hglrt::second_of(early) == 58);
    CHECK(hglrt::microsecond_of(early) == 7);
}

TEST_CASE("a timezone and a zoned_time name themselves and write as HGL writes them (TYPE-2)") {
    CHECK(hglrt::type_name<hglrt::timezone>() == "timezone");
    CHECK(hglrt::type_name<hglrt::zoned_time>() == "zoned_time");
    const hglrt::timezone london = hglrt::zone_literal("Europe/London");
    CHECK(hglrt::text_of(london) == "@[Europe/London]");
    const hglrt::zoned_time opening = hglrt::zoned_time_literal(hgraph::time_of_day(9, 30), "UTC");
    CHECK(hglrt::text_of(opening) == "@09:30:00[UTC]");
}

namespace {

using hglrt::OffsetChoice;
using hglrt::text_of;

/// `local` as a literal of column `column` of one file writes it.
hglrt::zoned_datetime from_local(hgraph::CivilDateTime local, std::string_view zone, std::uint32_t column = 1,
                                 OffsetChoice choice = OffsetChoice::acknowledged) {
    return hglrt::zoned_datetime_from_local(local, zone, {"offset_tests.hgl", 7, column}, choice);
}

hgraph::CivilDateTime clock_at(int y, unsigned m, unsigned d, int hour, int minute) {
    return hgraph::CivilDateTime{year_month_day{year{y} / m / d}, hour, minute, 0, 0};
}

/// The warnings of the process's log while `call` runs.
template <class Call>
std::string warned(Call&& call) {
    std::ostringstream text;
    auto logger = std::make_shared<spdlog::logger>(
        "test", std::make_shared<spdlog::sinks::ostream_sink_mt>(text));
    logger->set_pattern("%l %v");
    logger->set_level(spdlog::level::warn);
    hgraph::log::set_logger(logger);
    call();
    hgraph::log::set_logger(nullptr);
    return text.str();
}

} // namespace

TEST_CASE("a zoned datetime with no offset takes its zone's (LEX-12)") {
    const auto london = [](unsigned month, unsigned day, int hour, int minute) {
        return text_of(from_local(clock_at(2026, month, day, hour, minute), "Europe/London"));
    };
    CHECK(from_local(clock_at(2026, 9, 3, 9, 30), "Europe/London") ==
          hglrt::zoned_datetime_literal(sys_days{year{2026} / 9 / 3} + 8h + 30min, 3600, "Europe/London"));
    // The clocks go back at 01:00 UTC: 01:00 to 01:59 occur twice.
    CHECK(london(10, 25, 0, 59) == "@2026-10-25T00:59:00+01:00[Europe/London]");
    CHECK(london(10, 25, 1, 0) == "@2026-10-25T01:00:00+01:00[Europe/London]");
    CHECK(london(10, 25, 1, 30) == "@2026-10-25T01:30:00+01:00[Europe/London]");
    CHECK(london(10, 25, 2, 0) == "@2026-10-25T02:00:00+00:00[Europe/London]");
    // They go forward at 01:00 UTC: 01:00 to 01:59 do not occur.
    CHECK(london(3, 29, 0, 59) == "@2026-03-29T00:59:00+00:00[Europe/London]");
    CHECK(london(3, 29, 1, 0) == "@2026-03-29T02:00:00+01:00[Europe/London]");
    CHECK(london(3, 29, 1, 30) == "@2026-03-29T02:30:00+01:00[Europe/London]");
    CHECK(london(3, 29, 2, 0) == "@2026-03-29T02:00:00+01:00[Europe/London]");
    // A gap of half an hour, and one of a day.
    CHECK(text_of(from_local(clock_at(2026, 10, 4, 2, 15), "Australia/Lord_Howe")) ==
          "@2026-10-04T02:45:00+11:00[Australia/Lord_Howe]");
    CHECK(text_of(from_local(clock_at(2011, 12, 30, 12, 0), "Pacific/Apia")) ==
          "@2011-12-31T12:00:00+14:00[Pacific/Apia]");
}

TEST_CASE("a zone's yearly changes go on after 2037 (LEX-12)") {
    const auto london = [](int y, unsigned month, unsigned day, int hour, int minute) {
        return text_of(from_local(clock_at(y, month, day, hour, minute), "Europe/London"));
    };
    CHECK(london(2037, 7, 1, 0, 0) == "@2037-07-01T00:00:00+01:00[Europe/London]");
    CHECK(london(2038, 7, 1, 0, 0) == "@2038-07-01T00:00:00+01:00[Europe/London]");
    const auto summer = hglrt::zoned_datetime_literal(sys_days{year{2050} / 7 / 1} + 8h + 30min, 3600,
                                                      "Europe/London");
    CHECK(from_local(clock_at(2050, 7, 1, 9, 30), "Europe/London") == summer);
    CHECK(from_local(clock_at(2050, 1, 1, 9, 30), "Europe/London") ==
          hglrt::zoned_datetime_literal(sys_days{year{2050} / 1 / 1} + 9h + 30min, 0, "Europe/London"));
    // The clocks go forward on 27 March and back on 30 October, at 01:00 UTC.
    CHECK(london(2050, 3, 27, 0, 59) == "@2050-03-27T00:59:00+00:00[Europe/London]");
    CHECK(london(2050, 3, 27, 1, 30) == "@2050-03-27T02:30:00+01:00[Europe/London]");
    CHECK(london(2050, 10, 30, 1, 30) == "@2050-10-30T01:30:00+01:00[Europe/London]");
    CHECK(london(2050, 10, 30, 2, 0) == "@2050-10-30T02:00:00+00:00[Europe/London]");
    // The south: its summer runs over the new year.
    CHECK(text_of(from_local(clock_at(2050, 1, 1, 0, 0), "Australia/Lord_Howe")) ==
          "@2050-01-01T00:00:00+11:00[Australia/Lord_Howe]");
    CHECK(text_of(from_local(clock_at(9999, 7, 1, 0, 0), "Europe/London")) ==
          "@9999-07-01T00:00:00+01:00[Europe/London]");
    CHECK(text_of(from_local(clock_at(9999, 12, 31, 23, 59), "UTC")) == "@9999-12-31T23:59:00+00:00[UTC]");
}

TEST_CASE("a zoned datetime with no offset fails for its zone and its instant (LEX-12)") {
    CHECK(unresolved_zone([] { (void)from_local(clock_at(2026, 9, 3, 9, 30), "Nowhere/Atlantis"); }) ==
          "the zone `Nowhere/Atlantis` is not in the run provider's zone catalogue");
    // Midnight in Tokyo is the day before in UTC, in the year 0.
    CHECK(unresolved_zone([] { (void)from_local(clock_at(1, 1, 1, 0, 0), "Asia/Tokyo"); }) ==
          "the instant of `0001-01-01T00:00` in the zone `Asia/Tokyo` is outside the years 1 to 9999");
    CHECK(text_of(from_local(clock_at(1, 1, 1, 0, 0), "UTC")) == "@0001-01-01T00:00:00+00:00[UTC]");
    // Late on the last day in New York is the year 10000 in UTC.
    CHECK(unresolved_zone([] { (void)from_local(clock_at(9999, 12, 31, 23, 59), "America/New_York"); }) ==
          "the instant of `9999-12-31T23:59` in the zone `America/New_York` is outside the years 1 to 9999");
}

TEST_CASE("a repeated or skipped local time is warned of once for each literal (LEX-12, ERR-10)") {
    const auto twice = [](std::uint32_t column, OffsetChoice choice) {
        (void)from_local(clock_at(2026, 10, 25, 1, 30), "Europe/London", column, choice);
    };
    CHECK(warned([&] {
              for (int count = 0; count < 3; ++count) {
                  twice(10, OffsetChoice::warned);
              }
          }) ==
          "warning date_time.offset_chosen: offset_tests.hgl:7:10: `2026-10-25T01:30` occurs twice in "
          "`Europe/London`. The first is taken, `+01:00`. Write `+01:00` or `+00:00` after the time to say "
          "which\n");
    // Again in the process: none. Another literal: its own.
    CHECK(warned([&] { twice(10, OffsetChoice::warned); }).empty());
    CHECK(warned([&] { twice(11, OffsetChoice::acknowledged); }).empty());
    CHECK_FALSE(warned([&] { twice(11, OffsetChoice::warned); }).empty());
    CHECK(warned([] {
              (void)from_local(clock_at(2026, 3, 29, 1, 30), "Europe/London", 12, OffsetChoice::warned);
          }) ==
          "warning date_time.offset_chosen: offset_tests.hgl:7:12: `2026-03-29T01:30` does not occur in "
          "`Europe/London`: the clocks go forward. `2026-03-29T02:30+01:00` is taken\n");
    CHECK(warned([] {
              (void)from_local(clock_at(2026, 9, 3, 9, 30), "Europe/London", 13, OffsetChoice::warned);
              (void)from_local(clock_at(2026, 10, 25, 2, 0), "Europe/London", 14, OffsetChoice::warned);
              (void)from_local(clock_at(2026, 3, 29, 2, 0), "Europe/London", 15, OffsetChoice::warned);
          }).empty());
    // The same of a year after 2037.
    CHECK(warned([] {
              (void)from_local(clock_at(2050, 10, 30, 1, 30), "Europe/London", 17, OffsetChoice::warned);
              (void)from_local(clock_at(2050, 3, 27, 1, 30), "Europe/London", 18, OffsetChoice::warned);
              (void)from_local(clock_at(2050, 7, 1, 9, 30), "Europe/London", 19, OffsetChoice::warned);
          }) ==
          "warning date_time.offset_chosen: offset_tests.hgl:7:17: `2050-10-30T01:30` occurs twice in "
          "`Europe/London`. The first is taken, `+01:00`. Write `+01:00` or `+00:00` after the time to say "
          "which\n"
          "warning date_time.offset_chosen: offset_tests.hgl:7:18: `2050-03-27T01:30` does not occur in "
          "`Europe/London`: the clocks go forward. `2050-03-27T02:30+01:00` is taken\n");
    // An offset with seconds is one that no literal can write (LEX-19).
    CHECK(warned([] {
              (void)from_local(clock_at(1883, 11, 18, 12, 1), "America/New_York", 16, OffsetChoice::warned);
          }) ==
          "warning date_time.offset_chosen: offset_tests.hgl:7:16: `1883-11-18T12:01` occurs twice in "
          "`America/New_York`. The first is taken, `-04:56:02`.\n");
}

TEST_CASE("a zoned datetime's text keeps non-zero offset seconds and omits zero ones (TYPE-2, LEX-12)") {
    // New York before standard time had LMT offset -04:56:02 (#2563).
    const hglrt::zoned_datetime ny_1884 =
        hglrt::zoned_datetime_literal(sys_days{year{1884} / 1 / 1} + 5h, -5 * 3600, "America/New_York");
    CHECK(text_of(ny_1884) == "@1884-01-01T00:00:00-05:00[America/New_York]");
    const hglrt::zoned_datetime ny_lmt = hglrt::add__zoned_datetime_duration(ny_1884, -days{60});
    CHECK(text_of(ny_lmt) == "@1883-11-02T00:03:58-04:56:02[America/New_York]");
    CHECK(text_of(hglrt::add__zoned_datetime_duration(ny_lmt, 250ms)) ==
          "@1883-11-02T00:03:58.250000-04:56:02[America/New_York]");
    // London on 1 November 1847 had LMT offset -00:01:15 (#2563).
    const hglrt::zoned_datetime london_lmt = from_local(clock_at(1847, 11, 1, 12, 0), "Europe/London");
    CHECK(text_of(london_lmt) == "@1847-11-01T12:00:00-00:01:15[Europe/London]");
    // Positive sub-minute offsets: Tokyo LMT (+09:18:59) and Paris PMT (+00:09:21).
    const hglrt::zoned_datetime tokyo_1888 =
        hglrt::zoned_datetime_literal(sys_days{year{1888} / 1 / 2} - 9h, 9 * 3600, "Asia/Tokyo");
    CHECK(text_of(tokyo_1888) == "@1888-01-02T00:00:00+09:00[Asia/Tokyo]");
    const hglrt::zoned_datetime tokyo_lmt = hglrt::add__zoned_datetime_duration(tokyo_1888, -days{2});
    CHECK(text_of(tokyo_lmt) == "@1887-12-31T00:18:59+09:18:59[Asia/Tokyo]");
    const hglrt::zoned_datetime paris_lmt = from_local(clock_at(1911, 1, 1, 0, 9), "Europe/Paris");
    CHECK(text_of(paris_lmt) == "@1911-01-01T00:09:00+00:09:21[Europe/Paris]");
    // Whole-minute offsets stay ±HH:MM (UTC, whole-hour and half-hour offsets).
    const hglrt::datetime instant = sys_days{year{2026} / 9 / 3} + 8h + 30min;
    CHECK(text_of(hglrt::zoned_datetime_literal(instant, 0, "UTC")) == "@2026-09-03T08:30:00+00:00[UTC]");
    CHECK(text_of(hglrt::zoned_datetime_literal(instant, 3600, "Europe/London")) ==
          "@2026-09-03T09:30:00+01:00[Europe/London]");
    CHECK(text_of(hglrt::zoned_datetime_literal(instant, 19800, "Asia/Kolkata")) ==
          "@2026-09-03T14:00:00+05:30[Asia/Kolkata]");
}

TEST_CASE("a time of day is made from the time since midnight (TYPE-2)") {
    CHECK(hglrt::fn_time_after_midnight(0us) == hgraph::time_of_day(0, 0));
    CHECK(hglrt::fn_time_after_midnight(9h + 30min + 5s + 7us) == hgraph::time_of_day(9, 30, 5, 7));
    CHECK(hglrt::fn_time_after_midnight(24h - 1us) == hgraph::time_of_day(23, 59, 59, 999'999));
}

TEST_CASE("an instant is read in a zone, and gives its parts back (TYPE-2, LEX-12)") {
    const hglrt::timezone london{"Europe/London"};
    const hglrt::timezone new_york{"America/New_York"};
    const auto at = [](hglrt::datetime instant, const hglrt::timezone& zone) {
        return text_of(hglrt::fn_zoned_at(instant, zone));
    };
    // 01:30 comes twice in London on 25 October 2026: at each of two instants.
    const hglrt::datetime october = sys_days{year{2026} / 10 / 25};
    CHECK(at(october + 30min, london) == "@2026-10-25T01:30:00+01:00[Europe/London]");
    CHECK(at(october + 1h + 30min, london) == "@2026-10-25T01:30:00+00:00[Europe/London]");
    // The clocks go from 00:59 to 02:00 on 29 March 2026.
    const hglrt::datetime march = sys_days{year{2026} / 3 / 29};
    CHECK(at(march + 1h - 1us, london) == "@2026-03-29T00:59:59.999999+00:00[Europe/London]");
    CHECK(at(march + 1h, london) == "@2026-03-29T02:00:00+01:00[Europe/London]");
    // New York went from -04:56:02 to -05:00 at 17:00 UTC.
    const hglrt::datetime november = sys_days{year{1883} / 11 / 18};
    CHECK(at(november + 17h - 1s, new_york) == "@1883-11-18T12:03:57-04:56:02[America/New_York]");
    CHECK(at(november + 17h, new_york) == "@1883-11-18T12:00:00-05:00[America/New_York]");

    const hglrt::zoned_datetime value = hglrt::fn_zoned_at(october + 30min + 7us, london);
    CHECK(hglrt::fn_zoned_instant(value) == october + 30min + 7us);
    CHECK(hglrt::fn_zoned_zone(value) == london);
    // An alias keeps its own name.
    CHECK(hglrt::fn_timezone_name(hglrt::fn_zoned_zone(hglrt::fn_zoned_at(october, hglrt::timezone{"GB"}))) ==
          "GB");
}

TEST_CASE("a local time is placed in a zone by LEX-12's rule, with no warning") {
    const hglrt::timezone london{"Europe/London"};
    const auto placed = [](hglrt::civil_datetime local, const hglrt::timezone& zone) {
        return text_of(hglrt::fn_zoned_from_local(local, zone));
    };
    CHECK(placed(clock_at(2026, 9, 3, 9, 30), london) == "@2026-09-03T09:30:00+01:00[Europe/London]");
    CHECK(warned([&] {
              // The first of two.
              CHECK(placed(clock_at(2026, 10, 25, 1, 30), london) ==
                    "@2026-10-25T01:30:00+01:00[Europe/London]");
              CHECK(placed(clock_at(2026, 10, 25, 2, 0), london) ==
                    "@2026-10-25T02:00:00+00:00[Europe/London]");
              // Moved on by the gap, not to its end.
              CHECK(placed(clock_at(2026, 3, 29, 1, 0), london) ==
                    "@2026-03-29T02:00:00+01:00[Europe/London]");
              CHECK(placed(clock_at(2026, 3, 29, 1, 30), london) ==
                    "@2026-03-29T02:30:00+01:00[Europe/London]");
              CHECK(placed(clock_at(1883, 11, 18, 12, 1), hglrt::timezone{"America/New_York"}) ==
                    "@1883-11-18T12:01:00-04:56:02[America/New_York]");
          }).empty());
}

TEST_CASE(
    "a conversion in a zone fails for an absent zone and outside the years 1 to 9999 (LEX-12, TYPE-2)") {
    const hglrt::timezone absent{"Nowhere/Atlantis"};
    const std::string message = "the zone `Nowhere/Atlantis` is not in the run provider's zone catalogue";
    CHECK(unresolved_zone([&] { (void)hglrt::fn_zoned_at(first_instant, absent); }) == message);
    CHECK(unresolved_zone([&] { (void)hglrt::fn_zoned_from_local(clock_at(2026, 9, 3, 9, 30), absent); }) ==
          message);

    const hglrt::timezone utc{"UTC"};
    const hglrt::timezone tokyo{"Asia/Tokyo"};
    const hglrt::timezone new_york{"America/New_York"};
    const hglrt::civil_datetime first = civil(year{1} / 1 / 1);
    const hglrt::civil_datetime last{year{9999} / 12 / 31, hgraph::time_of_day(23, 59, 59, 999'999)};
    CHECK(hglrt::fn_zoned_at(first_instant, utc).civil() == first);
    CHECK(hglrt::fn_zoned_at(last_instant, utc).civil() == last);
    CHECK(hglrt::fn_zoned_from_local(first, utc).instant() == first_instant);
    CHECK(hglrt::fn_zoned_from_local(last, utc).instant() == last_instant);
    // The wall clock is in the year 0, and in the year 10000.
    CHECK(code_raised([&] { (void)hglrt::fn_zoned_at(first_instant, new_york); }) == "numeric.out_of_range");
    CHECK(code_raised([&] { (void)hglrt::fn_zoned_at(last_instant, tokyo); }) == "numeric.out_of_range");
    // And so is the instant.
    CHECK(code_raised([&] { (void)hglrt::fn_zoned_from_local(first, tokyo); }) == "numeric.out_of_range");
    CHECK(code_raised([&] { (void)hglrt::fn_zoned_from_local(last, new_york); }) == "numeric.out_of_range");
}

TEST_CASE("a zone is found by its name, or the name is refused as data (LEX-12, OPS-8)") {
    for (const std::string name : {"Europe/London", "GB", "UTC", "Etc/GMT+1"}) {
        const hglrt::result<hglrt::timezone> zone = hglrt::fn_timezone_named(name);
        REQUIRE(zone.has_value());
        CHECK(hglrt::fn_timezone_name(*zone) == name);
    }
    const auto refused = [](const std::string& name) {
        const hglrt::result<hglrt::timezone> zone = hglrt::fn_timezone_named(name);
        REQUIRE_FALSE(zone.has_value());
        CHECK(zone.error().code == "convert.invalid");
        return zone.error().message;
    };
    CHECK(refused("Nowhere/Atlantis") ==
          "the zone `Nowhere/Atlantis` is not in the run provider's zone catalogue");
    for (const std::string& name :
         {std::string{}, std::string{"/Europe"}, std::string{"Europe/"}, std::string{"Europe//London"},
          std::string{"."}, std::string{"../UTC"}, std::string{"Europe/./London"},
          std::string{"Europe London"}, std::string{"UTC\0", 4}, std::string{"Z\xC3\xBCrich"},
          std::string(256, 'a')}) {
        CHECK(refused(name) == "`" + name + "` is not the name of a zone");
    }
    // 255 bytes have the form, and name no zone.
    const std::string longest(255, 'a');
    CHECK(refused(longest) == "the zone `" + longest + "` is not in the run provider's zone catalogue");
}

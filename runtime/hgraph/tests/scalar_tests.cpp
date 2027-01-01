// Unit tests of core's native scalar operators of numbers and of the ordered
// types (scalar.h), against the observations core's numeric contract lists
// (`spec/numeric-operators.md`) and the edges of each rule.
#include <hglrt/scalar.h>

#include <doctest/doctest.h>

#include <bit>
#include <charconv>
#include <chrono>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <limits>
#include <optional>
#include <sstream>
#include <stdexcept>
#include <string>
#include <string_view>
#include <system_error>
#include <utility>
#include <vector>

namespace {

using hglrt::f64;
using hglrt::i64;
using hglrt::ZeroPolicy;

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

/// The cases shared with the Rust crate `hgl_value_rules`, as one string. The
/// file says what a row is.
constexpr const char* shared_cases =
#include "scalar_cases.inc"
    ;

/// The number that is the whole of `text`, in `base`.
template <class Number>
Number number_in(const std::string& text, std::size_t from, int base) {
    Number value{};
    const char* const end = text.data() + text.size();
    const auto [stopped, problem] = std::from_chars(text.data() + from, end, value, base);
    if (problem != std::errc{} || stopped != end) {
        throw std::invalid_argument("no operand: " + text);
    }
    return value;
}

/// An operand of a row that is an `i64`.
i64 whole(const std::string& text) { return number_in<i64>(text, 0, 10); }

/// An operand of a row that is an `f64`, written by its bits.
f64 real(const std::string& text) {
    if (!text.starts_with("0x")) {
        throw std::invalid_argument("no bits of an f64: " + text);
    }
    return std::bit_cast<f64>(number_in<std::uint64_t>(text, 2, 16));
}

/// An `f64` result as a row writes it: any NaN is `nan` (UNIT-13).
std::string written(f64 value) {
    if (std::isnan(value)) {
        return "nan";
    }
    std::string digits(16, '0');
    char buffer[16];
    const auto end = std::to_chars(buffer, buffer + 16, std::bit_cast<std::uint64_t>(value), 16).ptr;
    const auto length = static_cast<std::size_t>(end - buffer);
    digits.replace(16 - length, length, buffer, length);
    return "0x" + digits;
}

/// What the library gives for a row's operation, as a row writes it. `right`
/// is empty for a negation.
std::string found_for(const std::string& operation, const std::string& left, const std::string& right) {
    try {
        if (operation == "negate") {
            return std::to_string(hglrt::neg__i64(whole(left)));
        }
        if (operation == "add_if") {
            return written(hglrt::add__i64_f64(whole(left), real(right)));
        }
        if (operation == "sub_if") {
            return written(hglrt::sub__i64_f64(whole(left), real(right)));
        }
        if (operation == "sub_fi") {
            return written(hglrt::sub__f64_i64(real(left), whole(right)));
        }
        if (operation == "mul_if") {
            return written(hglrt::mul__i64_f64(whole(left), real(right)));
        }
        if (operation == "div_if") {
            return written(hglrt::div__i64_f64(whole(left), real(right)));
        }
        if (operation == "div_fi") {
            return written(hglrt::div__f64_i64(real(left), whole(right)));
        }
        if (operation == "add") {
            return std::to_string(hglrt::add__i64_i64(whole(left), whole(right)));
        }
        if (operation == "subtract") {
            return std::to_string(hglrt::sub__i64_i64(whole(left), whole(right)));
        }
        if (operation == "multiply") {
            return std::to_string(hglrt::mul__i64_i64(whole(left), whole(right)));
        }
        if (operation == "floor_divide") {
            return std::to_string(hglrt::floordiv__i64_i64(whole(left), whole(right)));
        }
        if (operation == "modulo") {
            return std::to_string(hglrt::mod__i64_i64(whole(left), whole(right)));
        }
        if (operation == "divide") {
            return written(hglrt::div__i64_i64(whole(left), whole(right)));
        }
        if (operation == "floor_divide_f64") {
            return written(hglrt::floordiv__f64_f64(real(left), real(right)));
        }
        if (operation == "modulo_f64") {
            return written(hglrt::mod__f64_f64(real(left), real(right)));
        }
    } catch (const hglrt::Failure& failure) {
        const std::string code = failure.error().code.value_or("(no code)");
        return code == "numeric.out_of_range"       ? "OutOfRange"
               : code == "numeric.division_by_zero" ? "ZeroDivisor"
                                                    : code;
    }
    throw std::invalid_argument("no operation: " + operation);
}

/// NUM-9, NUM-10: a checked result distinguishes returned Err from failure.
template <class T>
std::string checked_value(const hglrt::result<T>& result) {
    if (!result) {
        return "err:" + result.error().code.value();
    }
    if constexpr (std::same_as<T, i64>) {
        return "ok:" + std::to_string(*result);
    } else {
        return "ok:" + written(*result);
    }
}

std::string checked_division(const std::string& operation, const std::string& left, const std::string& right) {
    using enum ZeroPolicy;
    if (operation == "div_ii") return checked_value(hglrt::div__i64_i64<error>(whole(left), whole(right)));
    if (operation == "div_ff") return checked_value(hglrt::div__f64_f64<error>(real(left), real(right)));
    if (operation == "div_if") return checked_value(hglrt::div__i64_f64<error>(whole(left), real(right)));
    if (operation == "div_fi") return checked_value(hglrt::div__f64_i64<error>(real(left), whole(right)));
    if (operation == "floor_ii") return checked_value(hglrt::floordiv__i64_i64<error>(whole(left), whole(right)));
    if (operation == "floor_ff") return checked_value(hglrt::floordiv__f64_f64<error>(real(left), real(right)));
    if (operation == "floor_if") return checked_value(hglrt::floordiv__i64_f64<error>(whole(left), real(right)));
    if (operation == "floor_fi") return checked_value(hglrt::floordiv__f64_i64<error>(real(left), whole(right)));
    if (operation == "mod_ii") return checked_value(hglrt::mod__i64_i64<error>(whole(left), whole(right)));
    if (operation == "mod_ff") return checked_value(hglrt::mod__f64_f64<error>(real(left), real(right)));
    if (operation == "mod_if") return checked_value(hglrt::mod__i64_f64<error>(whole(left), real(right)));
    if (operation == "mod_fi") return checked_value(hglrt::mod__f64_i64<error>(real(left), whole(right)));
    throw std::invalid_argument("no checked division: " + operation);
}

bool flag(const std::string& word) {
    if (word == "true") return true;
    if (word == "false") return false;
    throw std::invalid_argument("no bool: " + word);
}

std::string written(bool value) { return value ? "true" : "false"; }

std::string outcome(hglrt::CmpResult value) {
    return std::to_string(hglrt::fn_cmp_outcome_number(value));
}

std::string numeric_case(const std::vector<std::string>& words) {
    using namespace hglrt;
    const std::string& operation = words.at(0);
    if (operation == "outcome") {
        return outcome(words.at(1) == "less" ? CmpResult::less
                       : words.at(1) == "equivalent" ? CmpResult::equivalent
                       : words.at(1) == "greater" ? CmpResult::greater : CmpResult::unordered);
    }
    if (operation == "all" || operation == "any") {
        // The fixture uses empty, unary and three-argument packs (OPS-5).
        const auto reduce = [&](auto... values) {
            return written(operation == "all" ? all__bool(values...) : any__bool(values...));
        };
        if (words.size() == 1) return reduce();
        if (words.size() == 2) return reduce(flag(words.at(1)));
        return reduce(flag(words.at(1)), flag(words.at(2)), flag(words.at(3)));
    }
    const auto& lhs = words.at(1);
    if (operation == "not") return written(not__bool(flag(lhs)));
    const auto& rhs = words.at(2);
    if (operation == "and") return written(and__bool_bool(flag(lhs), flag(rhs)));
    if (operation == "or") return written(or__bool_bool(flag(lhs), flag(rhs)));
    if (operation == "cmp_ii") return outcome(compare__T_T(whole(lhs), whole(rhs)));
    if (operation == "cmp_ff") return outcome(compare__T_T(real(lhs), real(rhs)));
    if (operation == "cmp_bb") return outcome(compare__T_T(flag(lhs), flag(rhs)));
    if (operation == "cmp_if") return outcome(compare__i64_f64(whole(lhs), real(rhs)));
    if (operation == "cmp_fi") return outcome(compare__f64_i64(real(lhs), whole(rhs)));
    if (operation.starts_with("eq_")) {
        const f64 absolute = real(words.at(3));
        const f64 relative = real(words.at(4));
        if (operation == "eq_ii") return written(eq__i64_i64_f64_f64(whole(lhs), whole(rhs), absolute, relative));
        if (operation == "eq_ff") return written(eq__f64_f64_f64_f64(real(lhs), real(rhs), absolute, relative));
        if (operation == "eq_if") return written(eq__i64_f64_f64_f64(whole(lhs), real(rhs), absolute, relative));
    }
    return checked_division(operation, lhs, rhs);
}

} // namespace

TEST_CASE("the cases shared with hgl_value_rules hold (NUM-1, NUM-2, NUM-3, NUM-12)") {
    std::istringstream lines{shared_cases};
    int rows = 0;
    for (std::string line; std::getline(lines, line);) {
        std::istringstream words{line};
        std::string operation, left, right, expected, more;
        if (!(words >> operation) || operation.starts_with('#')) {
            continue;
        }
        words >> left;
        if (operation != "negate") {
            words >> right;
        }
        words >> expected >> more;
        INFO(line);
        REQUIRE_FALSE(expected.empty());
        REQUIRE(more.empty());
        CHECK(found_for(operation, left, right) == expected);
        ++rows;
    }
    CHECK(rows > 500);
}

TEST_CASE("the shared comparison, Boolean and checked division cases hold (NUM-2 to NUM-6, NUM-9 to NUM-12, OPS-2, OPS-3, OPS-5, OPS-12)") {
    constexpr std::string_view prefix = "# numbers ";
    std::istringstream lines{shared_cases};
    for (std::string line; std::getline(lines, line);) {
        if (!line.starts_with(prefix)) continue;
        INFO(line);
        std::istringstream fields{line.substr(prefix.size())};
        std::vector<std::string> words;
        for (std::string field; fields >> field;) words.push_back(std::move(field));
        REQUIRE(words.size() >= 2);
        const std::string expected = words.back();
        words.pop_back();
        std::string found;
        try {
            found = numeric_case(words);
        } catch (const hglrt::Failure& failure) {
            found = "raise:" + failure.error().code.value();
        }
        CHECK(found == expected);
    }
}

TEST_CASE("i64 arithmetic is checked (NUM-2)") {
    CHECK(hglrt::add__i64_i64(2, 3) == 5);
    CHECK(hglrt::sub__i64_i64(2, 3) == -1);
    CHECK(hglrt::mul__i64_i64(-4, 3) == -12);
    CHECK(hglrt::neg__i64(7) == -7);
    CHECK(hglrt::add__i64_i64(most - 1, 1) == most);
    // "Maximum i64 plus one; negation of minimum i64": numeric.out_of_range.
    CHECK(code_raised([] { (void)hglrt::add__i64_i64(most, 1); }) == "numeric.out_of_range");
    CHECK(code_raised([] { (void)hglrt::neg__i64(least); }) == "numeric.out_of_range");
    CHECK(code_raised([] { (void)hglrt::sub__i64_i64(least, 1); }) == "numeric.out_of_range");
    CHECK(code_raised([] { (void)hglrt::mul__i64_i64(most / 2 + 1, 2); }) == "numeric.out_of_range");
    CHECK(code_raised([] { (void)hglrt::mul__i64_i64(least, -1); }) == "numeric.out_of_range");
}

TEST_CASE("a failure carries where it was raised") {
    const auto check_failure = [](auto&& call, unsigned expected_line, const char* expected_code,
                                  const char* expected_message) {
        try {
            call();
            FAIL("nothing was raised");
        } catch (const hglrt::Failure& failure) {
            CHECK(failure.where().line() == expected_line);
            CHECK(std::string{failure.where().file_name()}.ends_with("scalar_tests.cpp"));
            CHECK(failure.error().code == expected_code);
            CHECK(failure.error().message == expected_message);
        }
    };

    constexpr const char* range_msg = "an i64 result is outside the signed 64-bit range";
    constexpr const char* zero_msg = "a division by zero";
    constexpr const char* abs_msg = "the tolerance `abs` is not finite and nonnegative";
    constexpr const char* rel_msg = "the tolerance `rel` is not finite and nonnegative";

    // i64 arithmetic overflow (NUM-2)
    const unsigned add_line = __LINE__ + 1;
    check_failure([] { (void)hglrt::add__i64_i64(most, 1); }, add_line, "numeric.out_of_range", range_msg);
    const unsigned sub_line = __LINE__ + 1;
    check_failure([] { (void)hglrt::sub__i64_i64(least, 1); }, sub_line, "numeric.out_of_range", range_msg);
    const unsigned mul_line = __LINE__ + 1;
    check_failure([] { (void)hglrt::mul__i64_i64(least, -1); }, mul_line, "numeric.out_of_range", range_msg);
    const unsigned neg_line = __LINE__ + 1;
    check_failure([] { (void)hglrt::neg__i64(least); }, neg_line, "numeric.out_of_range", range_msg);

    // Division and modulo failures (NUM-2, NUM-3, NUM-12)
    const unsigned floordiv_range_line = __LINE__ + 1;
    check_failure([] { (void)hglrt::floordiv__i64_i64(least, -1); }, floordiv_range_line,
                  "numeric.out_of_range", range_msg);
    const unsigned floordiv_zero_line = __LINE__ + 1;
    check_failure([] { (void)hglrt::floordiv__i64_i64(7, 0); }, floordiv_zero_line,
                  "numeric.division_by_zero", zero_msg);
    const unsigned mod_zero_line = __LINE__ + 1;
    check_failure([] { (void)hglrt::mod__i64_i64(7, 0); }, mod_zero_line, "numeric.division_by_zero",
                  zero_msg);
    const unsigned div_f64_zero_line = __LINE__ + 1;
    check_failure([] { (void)hglrt::div__f64_f64<ZeroPolicy::fail>(1.0, 0.0); }, div_f64_zero_line,
                  "numeric.division_by_zero", zero_msg);
    const unsigned div_i64_zero_line = __LINE__ + 1;
    check_failure([] { (void)hglrt::div__i64_i64<ZeroPolicy::fail>(1, 0); }, div_i64_zero_line,
                  "numeric.division_by_zero", zero_msg);
    const unsigned floordiv_f64_zero_line = __LINE__ + 1;
    check_failure([] { (void)hglrt::floordiv__f64_f64<ZeroPolicy::fail>(7.0, 0.0); }, floordiv_f64_zero_line,
                  "numeric.division_by_zero", zero_msg);
    const unsigned mod_f64_zero_line = __LINE__ + 1;
    check_failure([] { (void)hglrt::mod__f64_f64<ZeroPolicy::fail>(7.0, -0.0); }, mod_f64_zero_line,
                  "numeric.division_by_zero", zero_msg);

    // Invalid tolerance failures (NUM-4)
    const unsigned eq_i64_abs_line = __LINE__ + 1;
    check_failure([] { (void)hglrt::eq__i64_i64_f64_f64(1, 1, -1.0); }, eq_i64_abs_line,
                  "numeric.invalid_tolerance", abs_msg);
    const unsigned ne_i64_rel_line = __LINE__ + 1;
    check_failure([] { (void)hglrt::ne__i64_i64_f64_f64(1, 1, 0.0, not_a_number); }, ne_i64_rel_line,
                  "numeric.invalid_tolerance", rel_msg);
    const unsigned eq_f64_abs_line = __LINE__ + 1;
    check_failure([] { (void)hglrt::eq__f64_f64_f64_f64(1.0, 1.0, infinity); }, eq_f64_abs_line,
                  "numeric.invalid_tolerance", abs_msg);
    const unsigned ne_f64_rel_line = __LINE__ + 1;
    check_failure([] { (void)hglrt::ne__f64_f64_f64_f64(1.0, 1.0, 0.0, -0.25); }, ne_f64_rel_line,
                  "numeric.invalid_tolerance", rel_msg);
    const unsigned eq_mixed_abs_line = __LINE__ + 1;
    check_failure([] { (void)hglrt::eq__i64_f64_f64_f64(1, 1.0, not_a_number); }, eq_mixed_abs_line,
                  "numeric.invalid_tolerance", abs_msg);
    const unsigned ne_mixed_rel_line = __LINE__ + 1;
    check_failure([] { (void)hglrt::ne__i64_f64_f64_f64(1, 1.0, 0.0, infinity); }, ne_mixed_rel_line,
                  "numeric.invalid_tolerance", rel_msg);
}

TEST_CASE("i64 floor division and modulo (NUM-1, NUM-12)") {
    // "`-7 // 3`; `-7 % 3`": `-3`; `2`.
    CHECK(hglrt::floordiv__i64_i64(-7, 3) == -3);
    // TYPE-10: a struct's template works out a size with them.
    static_assert(hglrt::floordiv__i64_i64(-7, 3) == -3);
    static_assert(hglrt::mod__i64_i64(-7, 3) == 2);
    CHECK(hglrt::mod__i64_i64(-7, 3) == 2);
    CHECK(hglrt::floordiv__i64_i64(7, -2) == -4);
    CHECK(hglrt::mod__i64_i64(7, -2) == -1);
    CHECK(hglrt::floordiv__i64_i64(6, 3) == 2);
    CHECK(hglrt::mod__i64_i64(6, -3) == 0);
    CHECK(hglrt::mod__i64_i64(least, -1) == 0);
    CHECK(code_raised([] { (void)hglrt::floordiv__i64_i64(least, -1); }) == "numeric.out_of_range");
    // "`7 // 0`; `7 % 0`": numeric.division_by_zero.
    CHECK(code_raised([] { (void)hglrt::floordiv__i64_i64(7, 0); }) == "numeric.division_by_zero");
    CHECK(code_raised([] { (void)hglrt::mod__i64_i64(7, 0); }) == "numeric.division_by_zero");
    // "`7 //{zero: .error} 2`; `7 //{zero: .error} 0`": `ok(3)`; an Err.
    const hglrt::result<i64> three = hglrt::floordiv__i64_i64<ZeroPolicy::error>(7, 2);
    REQUIRE(three.has_value());
    CHECK(*three == 3);
    const hglrt::result<i64> none = hglrt::floordiv__i64_i64<ZeroPolicy::error>(7, 0);
    REQUIRE_FALSE(none.has_value());
    CHECK(none.error().code == "numeric.division_by_zero");
    CHECK(hglrt::mod__i64_i64<ZeroPolicy::error>(7, 0).error().code == "numeric.division_by_zero");
}

TEST_CASE("f64 division under each zero policy (NUM-3, NUM-9)") {
    // "`1.0 / 0.0`; `1.0 / -0.0`; `0.0 / 0.0`": +inf; -inf; NaN.
    CHECK(hglrt::div__f64_f64(1.0, 0.0) == infinity);
    CHECK(hglrt::div__f64_f64(1.0, -0.0) == -infinity);
    CHECK(hglrt::div__f64_f64(-1.0, -0.0) == infinity);
    CHECK(std::isnan(hglrt::div__f64_f64(0.0, 0.0)));
    CHECK(std::isnan(hglrt::div__f64_f64(not_a_number, 0.0)));
    CHECK(hglrt::div__f64_f64(7.0, 2.0) == 3.5);
    // "`1.0 /{zero: .not_a_number} 0.0`": NaN.
    CHECK(std::isnan(hglrt::div__f64_f64<ZeroPolicy::nan>(1.0, 0.0)));
    // "`1.0 /{zero: .fail} 0.0`": numeric.division_by_zero.
    CHECK(code_raised([] { (void)hglrt::div__f64_f64<ZeroPolicy::fail>(1.0, 0.0); }) ==
          "numeric.division_by_zero");
    // NUM-10: checked division returns Ok or Err data without an execution failure.
    CHECK(*hglrt::div__f64_f64<ZeroPolicy::error>(6.0, 2.0) == 3.0);
    CHECK(hglrt::div__f64_f64<ZeroPolicy::error>(1.0, 0.0).error().code == "numeric.division_by_zero");
    CHECK(hglrt::div__f64_f64<ZeroPolicy::error>(0.0, -0.0).error().code == "numeric.division_by_zero");
    // ERR-11: checked division of NaN by a nonzero value gives Ok containing NaN.
    CHECK(std::isnan(*hglrt::div__f64_f64<ZeroPolicy::error>(not_a_number, 2.0)));
    CHECK(hglrt::div__f64_f64<ZeroPolicy::error>(not_a_number, 0.0).error().code ==
          "numeric.division_by_zero");
}

TEST_CASE("i64 true division is the nearest f64 of the exact quotient (NUM-1, NUM-2)") {
    // "`7 / 2`": 3.5.
    CHECK(hglrt::div__i64_i64(7, 2) == 3.5);
    CHECK(hglrt::div__i64_i64(-7, 2) == -3.5);
    CHECK(hglrt::div__i64_i64(1, 3) == 0x1.5555555555555p-2);
    CHECK(hglrt::div__i64_i64(9007199254740993, 1) == 9007199254740992.0);
    CHECK(hglrt::div__i64_i64(9007199254740993, 3) == 0x1.5555555555556p+51);
    // Quotients that rounding each operand first would give one step off.
    CHECK(hglrt::div__i64_i64(-1491621378785028714, -1086441597939901421) == 0x1.5f7921b357bd3p+0);
    CHECK(hglrt::div__i64_i64(5161945549082021012, -5298123596289569600) == -0x1.f2d70c0ce6109p-1);
    CHECK(hglrt::div__i64_i64(7992424660898182485, 361623101239487594) == 0x1.619fe05b81482p+4);
    CHECK(hglrt::div__i64_i64(least, -1) == 9223372036854775808.0);
    CHECK(hglrt::div__i64_i64(1, least) == -0x1p-63);
    CHECK(std::signbit(hglrt::div__i64_i64(0, -5)));
    CHECK(hglrt::div__i64_i64(3, 0) == infinity);
    CHECK(std::isnan(hglrt::div__i64_i64(0, 0)));
    CHECK(hglrt::div__i64_i64<ZeroPolicy::error>(3, 0).error().code == "numeric.division_by_zero");
}

TEST_CASE("f64 arithmetic keeps IEEE special values (NUM-2)") {
    CHECK(hglrt::add__f64_f64(0.1, 0.2) == 0.1 + 0.2);
    CHECK(hglrt::sub__f64_f64(1.0, 3.0) == -2.0);
    CHECK(hglrt::mul__f64_f64(1e308, 10.0) == infinity);
    CHECK(std::signbit(hglrt::neg__f64(0.0)));
    CHECK(std::isnan(hglrt::neg__f64(not_a_number)));
}

TEST_CASE("f64 square root is IEEE correctly rounded and never fails (NUM-14)") {
    static_assert(noexcept(hglrt::sqrt_f64(2.0)));
    CHECK(hglrt::sqrt_f64(2.0) == 1.4142135623730951);
    CHECK(hglrt::sqrt_f64(0.25) == 0.5);
    CHECK(hglrt::sqrt_f64(9007199254740992.0) == 94906265.62425156);
    // Negative numbers, negative infinity and NaN give NaN with no failure.
    CHECK(std::isnan(hglrt::sqrt_f64(-1.0)));
    CHECK(std::isnan(hglrt::sqrt_f64(-infinity)));
    CHECK(std::isnan(hglrt::sqrt_f64(not_a_number)));
    // Zero preserves its sign bit: `sqrt(-0.0)` is `-0.0`.
    const f64 neg_zero = hglrt::sqrt_f64(-0.0);
    CHECK(neg_zero == 0.0);
    CHECK(std::signbit(neg_zero));
    const f64 pos_zero = hglrt::sqrt_f64(0.0);
    CHECK(pos_zero == 0.0);
    CHECK_FALSE(std::signbit(pos_zero));
    // Positive infinity gives positive infinity.
    CHECK(hglrt::sqrt_f64(infinity) == infinity);
}

TEST_CASE("plain numeric equality is exact (NUM-2, NUM-4, NUM-5)") {
    CHECK(hglrt::eq__i64_i64_f64_f64(3, 3));
    CHECK(hglrt::ne__i64_i64_f64_f64(3, 4));
    // "`1.0 == 1.005`": false.
    CHECK_FALSE(hglrt::eq__f64_f64_f64_f64(1.0, 1.005));
    // "NaN compared with itself by `==` and `!=`": false; true.
    CHECK_FALSE(hglrt::eq__f64_f64_f64_f64(not_a_number, not_a_number));
    CHECK(hglrt::ne__f64_f64_f64_f64(not_a_number, not_a_number));
    // "opposite signed zeros are equal".
    CHECK(hglrt::eq__f64_f64_f64_f64(0.0, -0.0));
    CHECK(hglrt::eq__f64_f64_f64_f64(infinity, infinity));
    CHECK_FALSE(hglrt::eq__f64_f64_f64_f64(infinity, -infinity));
    // "`9007199254740993 == 9007199254740992.0`": false.
    CHECK_FALSE(hglrt::eq__i64_f64_f64_f64(9007199254740993, 9007199254740992.0));
    CHECK(hglrt::eq__i64_f64_f64_f64(9007199254740992, 9007199254740992.0));
    CHECK(hglrt::eq__i64_f64_f64_f64(least, -9223372036854775808.0));
    CHECK_FALSE(hglrt::eq__i64_f64_f64_f64(most, 9223372036854775808.0));
    CHECK_FALSE(hglrt::eq__i64_f64_f64_f64(3, 3.5));
    CHECK(hglrt::eq__i64_f64_f64_f64(-3, -3.0));
    CHECK_FALSE(hglrt::eq__i64_f64_f64_f64(0, not_a_number));
    CHECK(hglrt::ne__i64_f64_f64_f64(0, not_a_number));
}

// NUM-11: the native receives scalar tolerance arguments at invocation.
TEST_CASE("numeric equality within tolerances is exact (NUM-4, NUM-5)") {
    // "`1.0 =={abs: 0.01} 1.005`": true.
    CHECK(hglrt::eq__f64_f64_f64_f64(1.0, 1.005, 0.01));
    // "Relative-only tolerance comparing a nonzero value to zero, with rel
    // less than one": false.
    CHECK_FALSE(hglrt::eq__f64_f64_f64_f64(1.0, 0.0, 0.0, 0.5));
    // "Same signed infinities compared with a tolerance": true.
    CHECK(hglrt::eq__f64_f64_f64_f64(infinity, infinity, 1.0));
    CHECK_FALSE(hglrt::eq__f64_f64_f64_f64(infinity, -infinity, 1.0));
    CHECK_FALSE(hglrt::eq__f64_f64_f64_f64(not_a_number, not_a_number, 1.0, 1.0));
    // "`1e308 =={rel: 1.9} -1e308`": false, despite overflow in a naive
    // difference or threshold.
    CHECK_FALSE(hglrt::eq__f64_f64_f64_f64(1e308, -1e308, 0.0, 1.9));
    CHECK(hglrt::eq__f64_f64_f64_f64(1e308, -1e308, 0.0, 2.0));
    // "Tolerance 1 applied to 0/0.75, 0.75/1.5, and 0/1.5": true; true; false.
    CHECK(hglrt::eq__f64_f64_f64_f64(0.0, 0.75, 1.0));
    CHECK(hglrt::eq__f64_f64_f64_f64(0.75, 1.5, 1.0));
    CHECK_FALSE(hglrt::eq__f64_f64_f64_f64(0.0, 1.5, 1.0));
    // At the bound, the exact difference decides: this one is a little more
    // than the f64 nearest it, which a rounded difference would admit.
    CHECK(hglrt::eq__f64_f64_f64_f64(0.5, 0.75, 0.25));
    CHECK_FALSE(
        hglrt::eq__f64_f64_f64_f64(0x1.e759ff97b7508p-3, 0x1.1d5535cb1b7dcp-11, 0x1.e63caa61ec350p-3));
    CHECK(hglrt::eq__f64_f64_f64_f64(0x1.e759ff97b7508p-3, 0x1.1d5535cb1b7dcp-11, 0x1.e63caa61ec351p-3));
    CHECK(hglrt::eq__f64_f64_f64_f64(0x1p-1074, -0x1p-1074, 0x1p-1073));
    CHECK_FALSE(hglrt::eq__f64_f64_f64_f64(0x1p-1074, -0x1p-1074, 0.0, 0.5));
    CHECK(hglrt::eq__f64_f64_f64_f64(0x1p-1074, -0x1p-1074, 0.0, 2.0));
    CHECK(hglrt::eq__f64_f64_f64_f64(1e300, 1e-300, 1e300));
    CHECK_FALSE(hglrt::eq__f64_f64_f64_f64(1e300, -1e-300, 1e300));
    // An i64 against an i64 or an f64 is not rounded first.
    CHECK(hglrt::eq__i64_i64_f64_f64(most, most - 2, 2.0));
    CHECK_FALSE(hglrt::eq__i64_i64_f64_f64(most, most - 3, 2.0));
    CHECK(hglrt::eq__i64_i64_f64_f64(least, most, 0.0, 2.0));
    CHECK_FALSE(hglrt::eq__i64_i64_f64_f64(least, most, 0.0, 1.0));
    CHECK(hglrt::eq__i64_f64_f64_f64(9007199254740993, 9007199254740992.0, 1.0));
    CHECK_FALSE(hglrt::eq__i64_f64_f64_f64(9007199254740993, 9007199254740992.0, 0.5));
    CHECK_FALSE(hglrt::eq__i64_f64_f64_f64(0, infinity, 1.0));
    CHECK(hglrt::ne__i64_f64_f64_f64(0, 1.5, 1.0));
}

TEST_CASE("a negative or non-finite tolerance fails with numeric.invalid_tolerance (NUM-4)") {
    CHECK(code_raised([] { (void)hglrt::eq__f64_f64_f64_f64(1.0, 1.0, -1.0); }) == "numeric.invalid_tolerance");
    CHECK(code_raised([] { (void)hglrt::eq__f64_f64_f64_f64(1.0, 1.0, 0.0, infinity); }) == "numeric.invalid_tolerance");
    CHECK(code_raised([] { (void)hglrt::ne__i64_i64_f64_f64(1, 1, not_a_number); }) == "numeric.invalid_tolerance");
    CHECK(code_raised([] { (void)hglrt::eq__i64_f64_f64_f64(1, 1.0, 0.0, -0.5); }) == "numeric.invalid_tolerance");
    CHECK(hglrt::eq__f64_f64_f64_f64(1.0, 1.0, -0.0));
}

TEST_CASE("equality and order of one type (OPS-2, NUM-6)") {
    CHECK(hglrt::eq__T_T<hglrt::str>("a", "a"));
    CHECK(hglrt::ne__T_T<bool>(true, false));
    CHECK_FALSE(hglrt::eq__T_T<f64>(not_a_number, not_a_number));
    CHECK(hglrt::eq__T_T<hglrt::list<f64>>({1.0, 2.0}, {1.0, 2.0}));
    CHECK_FALSE(hglrt::eq__T_T<hglrt::list<f64>>({1.0, not_a_number}, {1.0, not_a_number}));
    CHECK(hglrt::lt__T_T<i64>(-1, 0));
    CHECK(hglrt::le__T_T<i64>(0, 0));
    CHECK(hglrt::gt__T_T<f64>(1.0, -infinity));
    CHECK(hglrt::ge__T_T<f64>(-0.0, 0.0));
    // A NaN is unordered: no `<`, `<=`, `>` or `>=` holds.
    CHECK_FALSE(hglrt::lt__T_T<f64>(not_a_number, 1.0));
    CHECK_FALSE(hglrt::le__T_T<f64>(not_a_number, not_a_number));
    CHECK_FALSE(hglrt::gt__T_T<f64>(1.0, not_a_number));
    CHECK_FALSE(hglrt::ge__T_T<f64>(not_a_number, 1.0));
    // Text is ordered by its code points: `Z` before `a` before `é`.
    CHECK(hglrt::lt__T_T<hglrt::str>("Z", "a"));
    CHECK(hglrt::lt__T_T<hglrt::str>("z", "é"));
    CHECK(hglrt::lt__T_T<hglrt::str>("ab", "abc"));
    CHECK(hglrt::lt__T_T<bool>(false, true));
    CHECK(hglrt::lt__T_T<hglrt::duration>(hglrt::duration{-1}, hglrt::duration{0}));
}

TEST_CASE("bytes order raw unsigned octets (TYPE-1, OPS-2, OPS-3)") {
    using hglrt::bytes;
    using hglrt::CmpResult;
    const bytes empty{};
    const bytes prefix{std::string{"\0", 1}};
    const bytes low{std::string{"\0\x7f", 2}};
    const bytes high{std::string{"\0\x80", 2}};
    const bytes highest{std::string{"\0\xff", 2}};

    CHECK(hglrt::lt__bytes_bytes(empty, prefix));
    CHECK(hglrt::lt__bytes_bytes(prefix, low));
    CHECK(hglrt::lt__bytes_bytes(low, high));
    CHECK(hglrt::lt__bytes_bytes(high, highest));
    CHECK(hglrt::le__bytes_bytes(high, high));
    CHECK(hglrt::gt__bytes_bytes(high, low));
    CHECK(hglrt::ge__bytes_bytes(high, high));
    CHECK(hglrt::compare__bytes_bytes(low, high) == CmpResult::less);
    CHECK(hglrt::compare__bytes_bytes(high, high) == CmpResult::equivalent);
    CHECK(hglrt::compare__bytes_bytes(high, low) == CmpResult::greater);
}

TEST_CASE("Boolean forms (OPS-5)") {
    CHECK(hglrt::and__bool_bool(true, true));
    CHECK_FALSE(hglrt::and__bool_bool(true, false));
    CHECK(hglrt::or__bool_bool(false, true));
    CHECK_FALSE(hglrt::or__bool_bool(false, false));
    CHECK(hglrt::not__bool(false));
    CHECK_FALSE(hglrt::not__bool(true));
    // A chain of three or more: `all_` and `any_`.
    CHECK(hglrt::all__bool(true, true, true));
    CHECK_FALSE(hglrt::all__bool(true, false, true));
    CHECK(hglrt::any__bool(false, false, true));
    CHECK_FALSE(hglrt::any__bool(false, false, false));
    CHECK(hglrt::all__bool());
    CHECK_FALSE(hglrt::any__bool());
}

TEST_CASE("mixed arithmetic rounds the result once (NUM-1, NUM-2)") {
    // core's case mixed_numeric_arithmetic.
    CHECK(hglrt::add__i64_f64(2, 0.5) == 2.5);
    CHECK(hglrt::mul__i64_f64(2, 0.5) == 1.0);
    CHECK(hglrt::sub__i64_f64(2, 0.5) == 1.5);
    CHECK(hglrt::sub__f64_i64(0.5, 2) == -1.5);
    // IEEE special values are kept, the sign of a zero among them.
    CHECK(hglrt::add__i64_f64(1, infinity) == infinity);
    CHECK(std::isnan(hglrt::sub__f64_i64(not_a_number, 1)));
    CHECK(std::signbit(hglrt::mul__i64_f64(0, -1.0)));
    CHECK(std::signbit(hglrt::mul__i64_f64(-1, 0.0)));
    CHECK(std::isnan(hglrt::mul__i64_f64(0, infinity)));
    CHECK(hglrt::sub__i64_f64(0, 0.0) == 0.0);
    CHECK_FALSE(std::signbit(hglrt::sub__i64_f64(0, 0.0)));
    // The sum ties and rounds to even: 2^53 + 1 is 2^53.
    CHECK(hglrt::add__i64_f64(9007199254740993, 0.0) == 9007199254740992.0);
    CHECK(hglrt::mul__i64_f64(most, 2.0) == 0x1p64);
    CHECK(hglrt::mul__i64_f64(most, 1e300) == infinity);
}

TEST_CASE("mixed true division under each zero policy (NUM-1, NUM-3, NUM-9)") {
    CHECK(hglrt::div__i64_f64(7, 2.0) == 3.5);
    CHECK(hglrt::div__f64_i64(7.0, 2) == 3.5);
    CHECK(hglrt::div__i64_f64(1, 0.0) == infinity);
    CHECK(hglrt::div__i64_f64(1, -0.0) == -infinity);
    // A zero i64 divisor is a positive zero.
    CHECK(hglrt::div__f64_i64(1.0, 0) == infinity);
    CHECK(hglrt::div__f64_i64(-1.0, 0) == -infinity);
    CHECK(std::isnan(hglrt::div__f64_i64(0.0, 0)));
    CHECK(std::isnan(hglrt::div__i64_f64(0, -0.0)));
    CHECK(std::isnan(hglrt::div__i64_f64<ZeroPolicy::nan>(1, 0.0)));
    CHECK(code_raised([] { (void)hglrt::div__f64_i64<ZeroPolicy::fail>(1.0, 0); }) ==
          "numeric.division_by_zero");
    CHECK(hglrt::div__i64_f64<ZeroPolicy::error>(1, -0.0).error().code == "numeric.division_by_zero");
    CHECK(*hglrt::div__f64_i64<ZeroPolicy::error>(6.0, 2) == 3.0);
    CHECK(std::isnan(*hglrt::div__f64_i64<ZeroPolicy::error>(not_a_number, 2)));
}

TEST_CASE("f64 floor division and modulo (NUM-1, NUM-12)") {
    // With finite operands and a nonzero divisor, floor division uses the
    // binary64 remainder method and modulo has the divisor's sign.
    CHECK(hglrt::floordiv__f64_f64(-7.0, 3.0) == -3.0);
    CHECK(hglrt::mod__f64_f64(-7.0, 3.0) == 2.0);
    CHECK(hglrt::floordiv__f64_f64(7.0, -2.0) == -4.0);
    CHECK(hglrt::mod__f64_f64(7.0, -2.0) == -1.0);
    CHECK(hglrt::floordiv__f64_f64(7.5, 2.0) == 3.0);
    CHECK(hglrt::mod__f64_f64(7.5, 2.0) == 1.5);
    // 0.1 is a little more than a tenth: five of it are more than 0.5.
    CHECK(hglrt::floordiv__f64_f64(0.5, 0.1) == 4.0);
    CHECK(hglrt::mod__f64_f64(0.5, 0.1) == 0.09999999999999998);
    // A zero remainder has the divisor's sign, and a zero quotient the
    // quotient's.
    CHECK(std::signbit(hglrt::mod__f64_f64(6.0, -3.0)));
    CHECK_FALSE(std::signbit(hglrt::mod__f64_f64(-6.0, 3.0)));
    CHECK(std::signbit(hglrt::floordiv__f64_f64(-0.0, 3.0)));
    // "`7.0 // 0.0`; `7.0 % 0.0`": positive infinity; NaN.
    CHECK(hglrt::floordiv__f64_f64(7.0, 0.0) == infinity);
    CHECK(std::isnan(hglrt::mod__f64_f64(7.0, 0.0)));
    CHECK(hglrt::floordiv__f64_f64(-7.0, 0.0) == -infinity);
    CHECK(hglrt::floordiv__f64_f64(7.0, -0.0) == -infinity);
    CHECK(std::isnan(hglrt::floordiv__f64_f64(0.0, 0.0)));
    // "Positive infinity `// 2.0`; positive infinity `% 2.0`": positive
    // infinity; NaN.
    CHECK(hglrt::floordiv__f64_f64(infinity, 2.0) == infinity);
    CHECK(std::isnan(hglrt::mod__f64_f64(infinity, 2.0)));
    // "`1.0 //` positive infinity; `-1.0 //` positive infinity": `0.0`; `-0.0`.
    CHECK(hglrt::floordiv__f64_f64(1.0, infinity) == 0.0);
    CHECK_FALSE(std::signbit(hglrt::floordiv__f64_f64(1.0, infinity)));
    CHECK(std::signbit(hglrt::floordiv__f64_f64(-1.0, infinity)));
    // "`1.0 %` positive infinity; `-1.0 %` positive infinity": `1.0`; `-1.0`.
    CHECK(hglrt::mod__f64_f64(1.0, infinity) == 1.0);
    CHECK(hglrt::mod__f64_f64(-1.0, infinity) == -1.0);
    CHECK(hglrt::mod__f64_f64(-1.0, -infinity) == -1.0);
    // "Infinity `//` infinity; `//` or `%` with a NaN operand": NaN; NaN.
    CHECK(std::isnan(hglrt::floordiv__f64_f64(infinity, infinity)));
    CHECK(std::isnan(hglrt::floordiv__f64_f64(not_a_number, 2.0)));
    CHECK(std::isnan(hglrt::mod__f64_f64(2.0, not_a_number)));
    CHECK(std::isnan(hglrt::mod__f64_f64(not_a_number, 0.0)));
}

TEST_CASE("f64 floor division and modulo under each zero policy (NUM-9, NUM-12)") {
    CHECK(std::isnan(hglrt::floordiv__f64_f64<ZeroPolicy::nan>(7.0, 0.0)));
    CHECK(std::isnan(hglrt::mod__f64_f64<ZeroPolicy::nan>(7.0, 0.0)));
    CHECK(code_raised([] { (void)hglrt::floordiv__f64_f64<ZeroPolicy::fail>(7.0, 0.0); }) ==
          "numeric.division_by_zero");
    CHECK(code_raised([] { (void)hglrt::mod__f64_f64<ZeroPolicy::fail>(7.0, -0.0); }) ==
          "numeric.division_by_zero");
    CHECK(hglrt::floordiv__f64_f64<ZeroPolicy::error>(7.0, 0.0).error().code == "numeric.division_by_zero");
    CHECK(hglrt::mod__f64_f64<ZeroPolicy::error>(7.0, -0.0).error().code == "numeric.division_by_zero");
    CHECK(*hglrt::floordiv__f64_f64<ZeroPolicy::error>(-7.0, 3.0) == -3.0);
    CHECK(std::isnan(*hglrt::mod__f64_f64<ZeroPolicy::error>(infinity, 3.0)));
    // An i64 operand is taken as the f64 nearest it; a zero i64 divisor is
    // a positive zero.
    CHECK(hglrt::floordiv__i64_f64(-7, 2.0) == -4.0);
    CHECK(hglrt::floordiv__f64_i64(-7.0, 2) == -4.0);
    CHECK(hglrt::mod__i64_f64(-7, 2.0) == 1.0);
    CHECK(hglrt::mod__f64_i64(7.5, -2) == -0.5);
    CHECK(hglrt::floordiv__f64_i64(7.0, 0) == infinity);
    CHECK(std::isnan(hglrt::mod__i64_f64(-7, 0.0)));
    CHECK(hglrt::mod__f64_i64<ZeroPolicy::error>(7.0, 0).error().code == "numeric.division_by_zero");
    CHECK(code_raised([] { (void)hglrt::floordiv__i64_f64<ZeroPolicy::fail>(7, 0.0); }) ==
          "numeric.division_by_zero");
}

TEST_CASE("the order of an i64 and an f64 is exact (NUM-2, NUM-6)") {
    // Rounding 2^53 + 1 to an f64 would make the two equal.
    CHECK_FALSE(hglrt::lt__i64_f64(9007199254740993, 9007199254740992.0));
    CHECK_FALSE(hglrt::le__i64_f64(9007199254740993, 9007199254740992.0));
    CHECK(hglrt::gt__i64_f64(9007199254740993, 9007199254740992.0));
    CHECK(hglrt::ge__i64_f64(9007199254740993, 9007199254740992.0));
    CHECK(hglrt::lt__f64_i64(9007199254740992.0, 9007199254740993));
    CHECK(hglrt::compare__i64_f64(9007199254740993, 9007199254740992.0) == hglrt::CmpResult::greater);
    CHECK(hglrt::compare__f64_i64(9007199254740992.0, 9007199254740993) == hglrt::CmpResult::less);
    // At the ends of i64: 2^63 is above every i64, -2^63 is the least.
    CHECK(hglrt::lt__i64_f64(most, 9223372036854775808.0));
    CHECK(hglrt::compare__i64_f64(least, -9223372036854775808.0) == hglrt::CmpResult::equivalent);
    CHECK(hglrt::gt__i64_f64(least, -infinity));
    CHECK(hglrt::lt__i64_f64(most, infinity));
    CHECK(hglrt::gt__f64_i64(infinity, most));
    // A fraction decides where the whole parts are equal.
    CHECK(hglrt::lt__i64_f64(3, 3.5));
    CHECK(hglrt::gt__i64_f64(-3, -3.5));
    CHECK(hglrt::le__f64_i64(3.0, 3));
    CHECK(hglrt::ge__f64_i64(3.0, 3));
    // The two zeros are one number.
    CHECK(hglrt::le__f64_i64(-0.0, 0));
    CHECK_FALSE(hglrt::lt__f64_i64(-0.0, 0));
    CHECK(hglrt::compare__f64_i64(-0.0, 0) == hglrt::CmpResult::equivalent);
    // A NaN is unordered: no `<`, `<=`, `>` or `>=` holds.
    CHECK_FALSE(hglrt::lt__i64_f64(0, not_a_number));
    CHECK_FALSE(hglrt::le__i64_f64(0, not_a_number));
    CHECK_FALSE(hglrt::gt__f64_i64(not_a_number, 0));
    CHECK_FALSE(hglrt::ge__f64_i64(not_a_number, 0));
    CHECK(hglrt::compare__i64_f64(0, not_a_number) == hglrt::CmpResult::unordered);
    CHECK(hglrt::compare__f64_i64(not_a_number, 0) == hglrt::CmpResult::unordered);
}

TEST_CASE("the four-way comparison of one ordered type (OPS-3, NUM-6)") {
    using hglrt::CmpResult;
    using namespace std::chrono;
    CHECK(hglrt::compare__T_T<i64>(1, 2) == CmpResult::less);
    CHECK(hglrt::compare__T_T<i64>(2, 2) == CmpResult::equivalent);
    CHECK(hglrt::compare__T_T<i64>(most, least) == CmpResult::greater);
    // "NaN compared with itself by `<=>`": unordered; "Opposite signed
    // zeros compared by `<=>`": equivalent.
    CHECK(hglrt::compare__T_T<f64>(not_a_number, not_a_number) == CmpResult::unordered);
    CHECK(hglrt::compare__T_T<f64>(1.0, not_a_number) == CmpResult::unordered);
    CHECK(hglrt::compare__T_T<f64>(-0.0, 0.0) == CmpResult::equivalent);
    CHECK(hglrt::compare__T_T<f64>(infinity, 1e308) == CmpResult::greater);
    // Text by its code points, empty text first.
    CHECK(hglrt::compare__T_T<hglrt::str>("", "a") == CmpResult::less);
    CHECK(hglrt::compare__T_T<hglrt::str>("é", "z") == CmpResult::greater);
    CHECK(hglrt::compare__T_T<hglrt::str>("é", "é") == CmpResult::equivalent);
    CHECK(hglrt::compare__T_T<bool>(false, true) == CmpResult::less);
    CHECK(hglrt::compare__T_T<hglrt::date>(year{2026} / 9 / 3, year{2026} / 9 / 4) == CmpResult::less);
    CHECK(hglrt::compare__T_T<hglrt::time>(hgraph::time_of_day(9, 30), hgraph::time_of_day(9, 30)) ==
          CmpResult::equivalent);
    const hglrt::civil_datetime morning{year{2026} / 9 / 3, 9, 30};
    const hglrt::civil_datetime evening{year{2026} / 9 / 3, 21, 0};
    CHECK(hglrt::compare__T_T<hglrt::civil_datetime>(evening, morning) == CmpResult::greater);
    CHECK(hglrt::lt__T_T<hglrt::civil_datetime>(morning, evening));
    CHECK(hglrt::compare__T_T<hglrt::datetime>(hglrt::datetime{1s}, hglrt::datetime{2s}) == CmpResult::less);
    CHECK(hglrt::compare__T_T<hglrt::duration>(-1us, 0us) == CmpResult::less);
    // The members are core's, in its order.
    CHECK(static_cast<int>(CmpResult::less) == 0);
    CHECK(static_cast<int>(CmpResult::unordered) == 3);
}

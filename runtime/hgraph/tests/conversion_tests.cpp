// Unit tests of core's native conversions (conversions.h), against core's
// conversion cases (`tests/core_conformance/conversions.hgl`) and the edges of
// each rule of OPS-6 to OPS-8.
#include <hglrt/conversions.h>
#include <hglrt/formatting.h>

#include <doctest/doctest.h>

#include <bit>
#include <charconv>
#include <chrono>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <initializer_list>
#include <limits>
#include <optional>
#include <sstream>
#include <string>
#include <string_view>
#include <tuple>
#include <utility>
#include <vector>

namespace {

using hglrt::ByteOrder;
using hglrt::bytes;
using hglrt::f64;
using hglrt::i64;
using hglrt::InvalidPolicy;
using hglrt::Rounding;
using hglrt::str;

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

/// `whole(value, rounding)` of core's case: `convert<i64>(value, rounding:
/// rounding, invalid: .fail)`.
i64 whole(f64 value, Rounding rounding) {
    return hglrt::convert_f64_Rounding_i64_<InvalidPolicy::fail>(value, rounding);
}

/// Whether the text `text` is no `i64`: `is_err(convert<i64>(text))`.
bool no_integer(const str& text) {
    const hglrt::result<i64> made = hglrt::convert_str<i64>(text);
    return !made.has_value() && made.error().code == "convert.invalid";
}

/// Whether the text `text` is no `f64`.
bool no_number(const str& text) {
    const hglrt::result<f64> made = hglrt::convert_str<f64>(text);
    return !made.has_value() && made.error().code == "convert.invalid";
}

/// `again(text)` of core's case: the text of the `f64` that `text` is.
str again(const str& text) {
    return hglrt::convert_f64<str>(hglrt::convert_str<f64, InvalidPolicy::fail>(text));
}

/// `bytes` built from an explicit list of unsigned octet values.
bytes octets_of(std::initializer_list<unsigned char> values) {
    std::string raw;
    raw.reserve(values.size());
    for (const unsigned char value : values) {
        raw.push_back(static_cast<char>(value));
    }
    return bytes{raw};
}

/// Checks that `made` failed with `convert.invalid` and exact message `expected`.
template <class T>
void check_invalid(const hglrt::result<T>& made, std::string_view expected) {
    REQUIRE_FALSE(made.has_value());
    CHECK(made.error().code == "convert.invalid");
    CHECK(made.error().message == expected);
}

constexpr const char* shared_cases =
#include "conversion_cases.inc"
    ;

f64 shared_real(const std::string& bits) {
    return std::bit_cast<f64>(static_cast<std::uint64_t>(std::stoull(bits, nullptr, 16)));
}

std::string shared_value(i64 value) { return std::to_string(value); }
std::string shared_value(bool value) { return value ? "true" : "false"; }
std::string shared_value(f64 value) {
    if (std::isnan(value)) return "nan";
    char buffer[16];
    const auto end = std::to_chars(buffer, buffer + 16, std::bit_cast<std::uint64_t>(value), 16).ptr;
    const std::string digits(buffer, end);
    return "0x" + std::string(16 - digits.size(), '0') + digits;
}

/// OPS-7, OPS-8: report if a conversion returned an Err or raised a failure.
template <class Convert>
std::string with_policy(const std::string& policy, Convert&& convert) {
    if (policy == "error") {
        const auto made = convert.template operator()<InvalidPolicy::error>();
        if (made) return "ok:" + shared_value(*made);
        return "err:" + made.error().code.value();
    }
    REQUIRE(policy == "fail");
    try {
        return shared_value(convert.template operator()<InvalidPolicy::fail>());
    } catch (const hglrt::Failure& failure) {
        return "raise:" + failure.error().code.value();
    }
}

Rounding shared_rounding(const std::string& name) {
    if (name == "truncate") return Rounding::truncate;
    if (name == "floor") return Rounding::floor;
    if (name == "ceiling") return Rounding::ceiling;
    if (name == "half_even") return Rounding::half_even;
    if (name == "half_up") return Rounding::half_up;
    REQUIRE(name == "half_down");
    return Rounding::half_down;
}

std::string shared_conversion(const std::vector<std::string>& fields) {
    using namespace hglrt;
    const auto& operation = fields.at(0);
    const auto& first = fields.at(1);
    if (operation == "i64_to_f64") return shared_value(convert_i64<f64>(std::stoll(first)));
    if (operation == "i64_to_bool") return shared_value(convert_i64<bool>(std::stoll(first)));
    if (operation == "f64_to_bool") return shared_value(convert_f64<bool>(shared_real(first)));
    if (operation == "bool_to_i64") return shared_value(convert_bool<i64>(first == "true"));
    if (operation == "bool_to_f64") return shared_value(convert_bool<f64>(first == "true"));
    const auto& value = fields.at(2);
    if (operation == "str_to_i64") {
        return with_policy(first, [&]<InvalidPolicy policy> { return convert_str<i64, policy>(value); });
    }
    if (operation == "str_to_f64") {
        return with_policy(first, [&]<InvalidPolicy policy> { return convert_str<f64, policy>(value); });
    }
    if (operation == "str_to_bool") {
        return with_policy(first, [&]<InvalidPolicy policy> { return convert_str<bool, policy>(value); });
    }
    REQUIRE(operation == "f64_to_i64");
    const auto rounding = shared_rounding(fields.at(3));
    const auto& sentinel = fields.at(4);
    const std::optional<i64> nan = sentinel == "null" ? std::nullopt : std::optional<i64>(std::stoll(sentinel));
    return with_policy(first, [&]<InvalidPolicy policy> {
        return convert_f64_Rounding_i64_<policy>(shared_real(value), rounding, nan);
    });
}

} // namespace

TEST_CASE("the conversion cases shared with hgl_value_rules hold (OPS-6 to OPS-8)") {
    std::istringstream lines{shared_cases};
    for (std::string line; std::getline(lines, line);) {
        if (line.empty() || line.starts_with('#')) continue;
        INFO(line);
        std::istringstream fields{line};
        std::vector<std::string> row;
        for (std::string field; std::getline(fields, field, '|');) row.push_back(std::move(field));
        REQUIRE(row.size() >= 3);
        const std::string expected = row.back();
        row.pop_back();
        CHECK(shared_conversion(row) == expected);
    }
}

TEST_CASE("a number is a flag and back, and an i64 an f64 (OPS-6)") {
    // core's case a_number_is_a_flag_and_back.
    CHECK(hglrt::convert_i64<f64>(3) == 3.0);
    CHECK(hglrt::convert_i64<bool>(7));
    CHECK_FALSE(hglrt::convert_i64<bool>(0));
    CHECK(hglrt::convert_i64<bool>(least));
    CHECK(hglrt::convert_f64<bool>(0.5));
    CHECK_FALSE(hglrt::convert_f64<bool>(0.0));
    CHECK_FALSE(hglrt::convert_f64<bool>(-0.0));
    CHECK(hglrt::convert_f64<bool>(not_a_number));
    CHECK(hglrt::convert_f64<bool>(-infinity));
    CHECK(hglrt::convert_bool<i64>(true) == 1);
    CHECK(hglrt::convert_bool<i64>(false) == 0);
    CHECK(hglrt::convert_bool<f64>(true) == 1.0);
    CHECK(hglrt::convert_bool<f64>(false) == 0.0);
    // "The nearest `f64`", a tie to the even one.
    CHECK(hglrt::convert_i64<f64>(9007199254740993) == 9007199254740992.0);
    CHECK(hglrt::convert_i64<f64>(9007199254740995) == 9007199254740996.0);
    CHECK(hglrt::convert_i64<f64>(most) == 0x1p63);
    CHECK(hglrt::convert_i64<f64>(least) == -0x1p63);
}

TEST_CASE("an f64 is rounded to an i64 as asked (OPS-7, OPS-8)") {
    // core's case an_f64_is_rounded_as_asked.
    CHECK(whole(2.9, Rounding::truncate) == 2);
    CHECK(whole(-2.9, Rounding::truncate) == -2);
    CHECK(whole(-2.5, Rounding::floor) == -3);
    CHECK(whole(-2.5, Rounding::ceiling) == -2);
    CHECK(whole(2.5, Rounding::half_even) == 2);
    CHECK(whole(3.5, Rounding::half_even) == 4);
    CHECK(whole(-2.5, Rounding::half_even) == -2);
    CHECK(whole(-3.5, Rounding::half_even) == -4);
    CHECK(whole(2.5, Rounding::half_up) == 3);
    CHECK(whole(-2.5, Rounding::half_up) == -3);
    CHECK(whole(2.5, Rounding::half_down) == 2);
    CHECK(whole(-2.5, Rounding::half_down) == -2);
    CHECK(whole(2.6, Rounding::half_down) == 3);
    CHECK(whole(2.4, Rounding::half_up) == 2);
    // Just below a half is no tie.
    CHECK(whole(0.49999999999999994, Rounding::half_up) == 0);
    CHECK(whole(-0.49999999999999994, Rounding::half_up) == 0);
    CHECK(whole(0.5000000000000001, Rounding::half_down) == 1);
    // A number of 2^52 or more is whole already.
    CHECK(whole(4503599627370497.0, Rounding::half_even) == 4503599627370497);
    CHECK(whole(-0.0, Rounding::ceiling) == 0);
    // `.truncate` where none is given, and a `result` where `invalid` is not.
    CHECK(hglrt::convert_f64_Rounding_i64_<InvalidPolicy::fail>(2.9) == 2);
    const hglrt::result<i64> made = hglrt::convert_f64_Rounding_i64_(2.9);
    REQUIRE(made.has_value());
    CHECK(*made == 2);
    // The ends of i64 once rounded.
    CHECK(*hglrt::convert_f64_Rounding_i64_(-9223372036854775808.0) == least);
    CHECK(*hglrt::convert_f64_Rounding_i64_(9223372036854774784.0) == 9223372036854774784);
}

TEST_CASE("an f64 that is no i64 fails, and `nan` is what a NaN is (OPS-7, OPS-8)") {
    // core's case an_f64_that_is_no_i64_fails.
    CHECK(hglrt::convert_f64_Rounding_i64_(not_a_number).error().code == "convert.invalid");
    CHECK_FALSE(hglrt::convert_f64_Rounding_i64_(infinity).has_value());
    CHECK_FALSE(hglrt::convert_f64_Rounding_i64_(-infinity).has_value());
    CHECK_FALSE(hglrt::convert_f64_Rounding_i64_(9223372036854775808.0).has_value());
    CHECK(hglrt::convert_f64_Rounding_i64_(-9223372036854775808.0).has_value());
    CHECK(hglrt::convert_f64_Rounding_i64_<InvalidPolicy::fail>(not_a_number, Rounding::truncate, -1) == -1);
    CHECK(code_raised([] { (void)hglrt::convert_f64_Rounding_i64_<InvalidPolicy::fail>(not_a_number); }) ==
          "convert.invalid");
    CHECK(code_raised([] { (void)hglrt::convert_f64_Rounding_i64_<InvalidPolicy::fail>(1e19); }) ==
          "convert.invalid");
    // "With `nan: 0` a NaN converts to 0; an infinity still fails."
    CHECK(*hglrt::convert_f64_Rounding_i64_(not_a_number, Rounding::floor, 0) == 0);
    CHECK_FALSE(hglrt::convert_f64_Rounding_i64_(infinity, Rounding::floor, 0).has_value());
    // The f64 below the least i64 is no i64 however it is rounded.
    CHECK_FALSE(hglrt::convert_f64_Rounding_i64_(-9223372036854777856.0, Rounding::ceiling).has_value());
}

TEST_CASE("an integer and a flag are written (OPS-6)") {
    // core's case an_integer_and_a_flag_are_written.
    CHECK(hglrt::convert_i64<str>(42) == "42");
    CHECK(hglrt::convert_i64<str>(-3) == "-3");
    CHECK(hglrt::convert_i64<str>(0) == "0");
    CHECK(hglrt::convert_i64<str>(least) == "-9223372036854775808");
    CHECK(hglrt::convert_i64<str>(most) == "9223372036854775807");
    CHECK(hglrt::convert_bool<str>(true) == "true");
    CHECK(hglrt::convert_bool<str>(false) == "false");
}

TEST_CASE("an f64 is written as the shortest text that reads back (OPS-6)") {
    // core's case an_f64_is_written_as_the_shortest_text_that_reads_back.
    CHECK(hglrt::convert_f64<str>(3.0) == "3.0");
    CHECK(hglrt::convert_f64<str>(0.1) == "0.1");
    CHECK(hglrt::convert_f64<str>(-2.5) == "-2.5");
    CHECK(hglrt::convert_f64<str>(0.1 + 0.2) == "0.30000000000000004");
    CHECK(hglrt::convert_f64<str>(-0.0) == "-0.0");
    CHECK(hglrt::convert_f64<str>(0.0) == "0.0");
    // An exponent from 1e16 up, and below 1e-4.
    CHECK(hglrt::convert_f64<str>(1000000000000000.0) == "1000000000000000.0");
    CHECK(hglrt::convert_f64<str>(9999999999999998.0) == "9999999999999998.0");
    CHECK(hglrt::convert_f64<str>(10000000000000000.0) == "1e16");
    CHECK(hglrt::convert_f64<str>(1e21) == "1e21");
    CHECK(hglrt::convert_f64<str>(1.5e300) == "1.5e300");
    CHECK(hglrt::convert_f64<str>(-1.5e300) == "-1.5e300");
    CHECK(hglrt::convert_f64<str>(0.0001) == "0.0001");
    CHECK(hglrt::convert_f64<str>(0.00001) == "1e-5");
    CHECK(hglrt::convert_f64<str>(1.5e-7) == "1.5e-7");
    CHECK(hglrt::convert_f64<str>(123.456) == "123.456");
    CHECK(hglrt::convert_f64<str>(0.001234) == "0.001234");
    CHECK(hglrt::convert_f64<str>(std::numeric_limits<f64>::max()) == "1.7976931348623157e308");
    CHECK(hglrt::convert_f64<str>(std::numeric_limits<f64>::denorm_min()) == "5e-324");
    CHECK(hglrt::convert_f64<str>(not_a_number) == "nan");
    CHECK(hglrt::convert_f64<str>(infinity) == "inf");
    CHECK(hglrt::convert_f64<str>(-infinity) == "-inf");
}

TEST_CASE("a default f64 takes its sign from the converted text (FMT-4, OPS-6)") {
    const auto format = [](f64 value, hglrt::TextPadding padding,
                           std::optional<char> sign = std::nullopt, bool zero = false) {
        str text;
        hglrt::format_float_text(text, value, padding, sign, zero);
        return text;
    };
    const hglrt::TextPadding right{" ", 8, '>'};
    const hglrt::TextPadding no_width{" ", 0, '>'};
    CHECK(format(3.0, no_width, '+') == "+3.0");
    CHECK(format(3.0, no_width, '-') == "3.0");
    CHECK(format(3.0, no_width, ' ') == " 3.0");
    CHECK(format(3.0, no_width, std::nullopt, true) == "3.0");
    CHECK(format(-0.0, no_width, '+') == "-0.0");
    CHECK(format(1e21, no_width, '+') == "+1e21");
    for (f64 nan : {std::copysign(not_a_number, 1.0), std::copysign(not_a_number, -1.0)}) {
        CHECK(format(nan, right) == "     nan");
        CHECK(format(nan, right, '-') == "     nan");
        CHECK(format(nan, right, '+') == "    +nan");
        CHECK(format(nan, right, ' ') == "     nan");
        CHECK(format(nan, right, std::nullopt, true) == "     nan");
        CHECK(format(nan, {"*", 9, '^'}, '+') == "**+nan***");
        CHECK(format(nan, no_width, '+') == "+nan");
        CHECK(format(nan, no_width, '-') == "nan");
        CHECK(format(nan, no_width, ' ') == " nan");
    }
    CHECK(format(-0.0, right, '+', true) == "-00000.0");
    CHECK(format(-infinity, right, '+', true) == "    -inf");
}

TEST_CASE("text is an i64 where it is an integer literal, after one `-` (OPS-6, OPS-7)") {
    // core's case text_is_read_as_an_integer.
    CHECK(hglrt::convert_str<i64, InvalidPolicy::fail>("42") == 42);
    CHECK(hglrt::convert_str<i64, InvalidPolicy::fail>("-3") == -3);
    CHECK(hglrt::convert_str<i64, InvalidPolicy::fail>("0x1F") == 31);
    CHECK(hglrt::convert_str<i64, InvalidPolicy::fail>("0x1f") == 31);
    CHECK(hglrt::convert_str<i64, InvalidPolicy::fail>("-0b101") == -5);
    CHECK(hglrt::convert_str<i64, InvalidPolicy::fail>("1_000") == 1000);
    CHECK(hglrt::convert_str<i64, InvalidPolicy::fail>("0xFFFF_FFFF") == 4294967295);
    CHECK(hglrt::convert_str<i64, InvalidPolicy::fail>("-9223372036854775808") == least);
    CHECK(hglrt::convert_str<i64, InvalidPolicy::fail>("9223372036854775807") == most);
    CHECK(hglrt::convert_str<i64, InvalidPolicy::fail>("0x7FFF_FFFF_FFFF_FFFF") == most);
    CHECK(hglrt::convert_str<i64, InvalidPolicy::fail>("-0x8000000000000000") == least);
    CHECK(hglrt::convert_str<i64, InvalidPolicy::fail>("007") == 7);
    CHECK(hglrt::convert_str<i64, InvalidPolicy::fail>("-0") == 0);
    CHECK(hglrt::convert_str<i64, InvalidPolicy::fail>("000000000000000000000000000000000001") == 1);
    // Text that is no such literal, and a number outside i64.
    CHECK(no_integer("9223372036854775808"));
    CHECK(no_integer("-9223372036854775809"));
    CHECK(no_integer("0x8000000000000000"));
    CHECK(no_integer("99999999999999999999999999999999999999999999"));
    CHECK(no_integer("three"));
    CHECK(no_integer(""));
    CHECK(no_integer("-"));
    CHECK(no_integer(" 3"));
    CHECK(no_integer("3 "));
    CHECK(no_integer("+3"));
    CHECK(no_integer("--3"));
    CHECK(no_integer("3.0"));
    CHECK(no_integer("1__0"));
    CHECK(no_integer("1_"));
    CHECK(no_integer("_1"));
    CHECK(no_integer("0x"));
    CHECK(no_integer("0x_1"));
    CHECK(no_integer("0X1F"));
    CHECK(no_integer("0b102"));
    CHECK(no_integer("٣"));
    CHECK(code_raised([] { (void)hglrt::convert_str<i64, InvalidPolicy::fail>("three"); }) ==
          "convert.invalid");
}

TEST_CASE("text is an f64 where it is a float or an integer literal, or names one (OPS-6, OPS-7)") {
    // core's case text_is_read_as_a_float.
    CHECK(hglrt::convert_str<f64, InvalidPolicy::fail>("2.5") == 2.5);
    CHECK(hglrt::convert_str<f64, InvalidPolicy::fail>("-1e5") == -100000.0);
    CHECK(hglrt::convert_str<f64, InvalidPolicy::fail>("3") == 3.0);
    CHECK(hglrt::convert_str<f64, InvalidPolicy::fail>("1_0.5E1") == 105.0);
    CHECK(hglrt::convert_str<f64, InvalidPolicy::fail>("1e+2") == 100.0);
    CHECK(hglrt::convert_str<f64, InvalidPolicy::fail>("inf") == infinity);
    CHECK(hglrt::convert_str<f64, InvalidPolicy::fail>("-inf") == -infinity);
    CHECK(std::isnan(hglrt::convert_str<f64, InvalidPolicy::fail>("nan")));
    // The text a number converts to converts back to that number.
    CHECK(again("0.30000000000000004") == "0.30000000000000004");
    CHECK(again("1e21") == "1e21");
    CHECK(again("-0.0") == "-0.0");
    CHECK(again("nan") == "nan");
    CHECK(again("-inf") == "-inf");
    CHECK(again("5e-324") == "5e-324");
    CHECK(again("1.7976931348623157e308") == "1.7976931348623157e308");
    // The nearest f64, a tie to the even one; an integer literal of any
    // base, and of more digits than an f64 holds.
    CHECK(hglrt::convert_str<f64, InvalidPolicy::fail>("9007199254740993") == 9007199254740992.0);
    CHECK(hglrt::convert_str<f64, InvalidPolicy::fail>("9007199254740995") == 9007199254740996.0);
    CHECK(hglrt::convert_str<f64, InvalidPolicy::fail>("0x1F") == 31.0);
    CHECK(hglrt::convert_str<f64, InvalidPolicy::fail>("-0b1_01") == -5.0);
    CHECK(hglrt::convert_str<f64, InvalidPolicy::fail>("0b1" + std::string(52, '0') + "1") ==
          9007199254740992.0);
    CHECK(hglrt::convert_str<f64, InvalidPolicy::fail>("0x20000000000003") == 9007199254740996.0);
    CHECK(hglrt::convert_str<f64, InvalidPolicy::fail>("99999999999999999999") == 1e20);
    // LEX-20: "A nonzero literal that rounds to zero or to a subnormal is
    // accepted".
    CHECK(hglrt::convert_str<f64, InvalidPolicy::fail>("1e-400") == 0.0);
    CHECK(std::signbit(hglrt::convert_str<f64, InvalidPolicy::fail>("-1e-400")));
    CHECK(hglrt::convert_str<f64, InvalidPolicy::fail>("0.000000000000000000000000000000001e-300") == 0.0);
    CHECK(hglrt::convert_str<f64, InvalidPolicy::fail>("4e-324") == 5e-324);
    // Text that is neither, and a number that rounds to an infinity.
    CHECK(no_number("1e999"));
    CHECK(no_number("-1e999"));
    CHECK(no_number("1.7976931348623159e308"));
    CHECK(no_number("100000000000000000000e290"));
    CHECK(no_number("0x" + std::string(300, 'F')));
    CHECK(no_number(".5"));
    CHECK(no_number("5."));
    CHECK(no_number("NaN"));
    CHECK(no_number("+inf"));
    CHECK(no_number("-nan"));
    CHECK(no_number("infinity"));
    CHECK(no_number("2.5 "));
    CHECK(no_number("1e"));
    CHECK(no_number("1e_5"));
    CHECK(no_number("1._5"));
    CHECK(no_number("0x1p3"));
    CHECK(no_number(""));
    CHECK(code_raised([] { (void)hglrt::convert_str<f64, InvalidPolicy::fail>("two"); }) ==
          "convert.invalid");
}

TEST_CASE("text and a bool, text and bytes, a date and a datetime (OPS-6, OPS-7)") {
    using namespace std::chrono;
    // core's case the_other_conversions.
    CHECK(hglrt::convert_str<bool, InvalidPolicy::fail>("true"));
    CHECK_FALSE(hglrt::convert_str<bool, InvalidPolicy::fail>("false"));
    CHECK_FALSE(hglrt::convert_str<bool>("True").has_value());
    CHECK_FALSE(hglrt::convert_str<bool>("").has_value());
    CHECK(code_raised([] { (void)hglrt::convert_str<bool, InvalidPolicy::fail>("yes"); }) ==
          "convert.invalid");
    // UTF-8 both ways.
    const str text = "héllo";
    const bytes encoded = hglrt::convert_str<bytes>(text);
    CHECK(encoded.text().size() == 6);
    CHECK(hglrt::convert_bytes<str, InvalidPolicy::fail>(encoded) == text);
    CHECK(hglrt::convert_bytes<str, InvalidPolicy::fail>(bytes{""}).empty());
    CHECK(hglrt::convert_bytes<str, InvalidPolicy::fail>(bytes{std::string{"a\0b", 3}}).size() == 3);
    CHECK(hglrt::convert_bytes<str, InvalidPolicy::fail>(bytes{"\U0010FFFF"}) == "\U0010FFFF");
    // Bytes that are not well-formed UTF-8: a lone continuation byte, a
    // lead cut short, an overlong form, a surrogate, and beyond U+10FFFF.
    for (const char* malformed : {"\x80", "\xc3", "a\xe2\x82", "\xc0\xaf", "\xe0\x80\xaf", "\xed\xa0\x80",
                                  "\xf4\x90\x80\x80", "\xf5\x80\x80\x80", "\xff"}) {
        CAPTURE(malformed);
        CHECK(hglrt::convert_bytes<str>(bytes{malformed}).error().code == "convert.invalid");
    }
    CHECK(code_raised([] { (void)hglrt::convert_bytes<str, InvalidPolicy::fail>(bytes{"\xff"}); }) ==
          "convert.invalid");
    // "`convert<datetime>(@2026-03-01) == @2026-03-01T00:00:00Z`";
    // "`convert<date>(@2026-03-01T23:59:59Z) == @2026-03-01`".
    CHECK(hglrt::convert_date<hglrt::datetime>(year{2026} / 3 / 1) == sys_days{year{2026} / 3 / 1});
    // A name no other candidate has is called with no template argument.
    CHECK(hglrt::convert_date(year{2026} / 3 / 1) == sys_days{year{2026} / 3 / 1});
    CHECK(hglrt::convert_datetime(sys_days{year{2026} / 3 / 1}) == year{2026} / 3 / 1);
    CHECK(hglrt::convert_bytes(bytes{"ok"}).value() == "ok");
    CHECK(hglrt::convert_datetime<hglrt::date>(sys_days{year{2026} / 3 / 1} + 23h + 59min + 59s) ==
          year{2026} / 3 / 1);
    // Before the epoch, the date is the day the instant is in.
    CHECK(hglrt::convert_datetime<hglrt::date>(sys_days{year{1969} / 12 / 31} + 23h) == year{1969} / 12 / 31);
    CHECK(hglrt::convert_date<hglrt::datetime>(year{1} / 1 / 1) == sys_days{year{1} / 1 / 1});
    CHECK(hglrt::convert_datetime<hglrt::date>(sys_days{year{9999} / 12 / 31} + 24h - 1us) ==
          year{9999} / 12 / 31);
}

TEST_CASE("the members of the conversions' enums are core's, in its order (OPS-8)") {
    CHECK(static_cast<int>(Rounding::truncate) == 0);
    CHECK(static_cast<int>(Rounding::half_down) == 5);
    CHECK(static_cast<int>(ByteOrder::big) == 0);
    CHECK(static_cast<int>(ByteOrder::little) == 1);
    CHECK(static_cast<int>(InvalidPolicy::error) == 0);
    CHECK(static_cast<int>(InvalidPolicy::fail) == 1);
    CHECK(hglrt::hgl_enum(ByteOrder::big).type == "core::ByteOrder");
    CHECK(hglrt::hgl_enum(ByteOrder::big).members[0].second == "big");
    CHECK(hglrt::hgl_enum(ByteOrder::big).members[1].second == "little");
}

TEST_CASE("i64 and bytes convert there and back for sizes 1 to 8 (OPS-6, OPS-8)") {
    for (i64 size = 1; size <= 8; ++size) {
        CAPTURE(size);
        for (const ByteOrder order : {ByteOrder::big, ByteOrder::little}) {
            CAPTURE(order);
            // Unsigned endpoints and interior values.
            const i64 unsigned_max = size == 8 ? most : (i64{1} << (size * 8)) - 1;
            const std::vector<i64> unsigned_values = {0, 1, unsigned_max / 2, unsigned_max};
            for (const i64 value : unsigned_values) {
                CAPTURE(value);
                const hglrt::result<bytes> encoded = hglrt::fn_bytes_of_int(value, size, order, false);
                REQUIRE(encoded.has_value());
                CHECK(encoded->size() == static_cast<std::size_t>(size));
                const hglrt::result<i64> decoded = hglrt::fn_int_in_bytes(*encoded, order, false);
                REQUIRE(decoded.has_value());
                CHECK(*decoded == value);
            }
            // Signed endpoints and interior values.
            const i64 signed_min = size == 8 ? least : -(i64{1} << (size * 8 - 1));
            const i64 signed_max = size == 8 ? most : (i64{1} << (size * 8 - 1)) - 1;
            const std::vector<i64> signed_values = {signed_min, -1, 0, 1, signed_max};
            for (const i64 value : signed_values) {
                CAPTURE(value);
                const hglrt::result<bytes> encoded = hglrt::fn_bytes_of_int(value, size, order, true);
                REQUIRE(encoded.has_value());
                CHECK(encoded->size() == static_cast<std::size_t>(size));
                const hglrt::result<i64> decoded = hglrt::fn_int_in_bytes(*encoded, order, true);
                REQUIRE(decoded.has_value());
                CHECK(*decoded == value);
            }
        }
    }
}

TEST_CASE("i64 and bytes octet order, 258, lowest i64 and -1 (OPS-6, OPS-8)") {
    // 258 in 4 octets is 0, 0, 1, 2 (big) and 2, 1, 0, 0 (little).
    const hglrt::result<bytes> big_258 = hglrt::fn_bytes_of_int(258, 4, ByteOrder::big, false);
    REQUIRE(big_258.has_value());
    CHECK(*big_258 == octets_of({0, 0, 1, 2}));
    CHECK(hglrt::fn_int_in_bytes(*big_258, ByteOrder::big, false) == 258);

    const hglrt::result<bytes> little_258 = hglrt::fn_bytes_of_int(258, 4, ByteOrder::little, false);
    REQUIRE(little_258.has_value());
    CHECK(*little_258 == octets_of({2, 1, 0, 0}));
    CHECK(hglrt::fn_int_in_bytes(*little_258, ByteOrder::little, false) == 258);

    // Three octets 0, 1, 2 are 258 in big-endian, and 0 + 256 + 2*65536 in little-endian.
    CHECK(hglrt::fn_int_in_bytes(octets_of({0, 1, 2}), ByteOrder::big, false) == 258);
    CHECK(hglrt::fn_int_in_bytes(octets_of({0, 1, 2}), ByteOrder::little, false) == 131328);

    // The lowest i64 in 8 octets, signed; the same octets unsigned fail.
    const bytes least_big = octets_of({0x80, 0, 0, 0, 0, 0, 0, 0});
    const bytes least_little = octets_of({0, 0, 0, 0, 0, 0, 0, 0x80});
    CHECK(hglrt::fn_bytes_of_int(least, 8, ByteOrder::big, true) == least_big);
    CHECK(hglrt::fn_bytes_of_int(least, 8, ByteOrder::little, true) == least_little);
    CHECK(hglrt::fn_int_in_bytes(least_big, ByteOrder::big, true) == least);
    CHECK(hglrt::fn_int_in_bytes(least_little, ByteOrder::little, true) == least);
    check_invalid(hglrt::fn_int_in_bytes(least_big, ByteOrder::big, false),
                  "the number in these 8 octets is outside `i64`");
    check_invalid(hglrt::fn_int_in_bytes(least_little, ByteOrder::little, false),
                  "the number in these 8 octets is outside `i64`");
    check_invalid(
        hglrt::fn_int_in_bytes(octets_of({0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF}),
                               ByteOrder::big, false),
        "the number in these 8 octets is outside `i64`");
    check_invalid(
        hglrt::fn_int_in_bytes(octets_of({0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF}),
                               ByteOrder::little, false),
        "the number in these 8 octets is outside `i64`");
    // Same bit pattern in the opposite order has its top bit clear, so unsigned succeeds.
    CHECK(hglrt::fn_int_in_bytes(least_little, ByteOrder::big, false) == 128);
    CHECK(hglrt::fn_int_in_bytes(least_big, ByteOrder::little, false) == 128);

    // -1 in one octet, signed, is 255 (0xFF).
    CHECK(hglrt::fn_bytes_of_int(-1, 1, ByteOrder::big, true) == octets_of({255}));
    CHECK(hglrt::fn_bytes_of_int(-1, 1, ByteOrder::little, true) == octets_of({255}));
    CHECK(hglrt::fn_int_in_bytes(octets_of({255}), ByteOrder::big, true) == -1);
    CHECK(hglrt::fn_int_in_bytes(octets_of({255}), ByteOrder::little, true) == -1);
    CHECK(hglrt::fn_int_in_bytes(octets_of({255}), ByteOrder::big, false) == 255);
}

TEST_CASE("i64 and bytes conversion failures report convert.invalid and exact messages (OPS-7, OPS-8)") {
    // fn_int_in_bytes: empty bytes and more than 8 octets.
    check_invalid(hglrt::fn_int_in_bytes(bytes{}, ByteOrder::big, false),
                  "an `i64` is read from 1 to 8 octets, and these bytes hold 0");
    check_invalid(hglrt::fn_int_in_bytes(bytes{}, ByteOrder::little, true),
                  "an `i64` is read from 1 to 8 octets, and these bytes hold 0");
    check_invalid(hglrt::fn_int_in_bytes(octets_of({0, 0, 0, 0, 0, 0, 0, 0, 1}), ByteOrder::big, false),
                  "an `i64` is read from 1 to 8 octets, and these bytes hold 9");
    check_invalid(hglrt::fn_int_in_bytes(octets_of({1, 2, 3, 4, 5, 6, 7, 8, 9, 10}), ByteOrder::little, true),
                  "an `i64` is read from 1 to 8 octets, and these bytes hold 10");

    // fn_bytes_of_int: size outside 1 to 8 (including 0, -1, 9, INT64_MAX, INT64_MIN).
    check_invalid(hglrt::fn_bytes_of_int(0, 0, ByteOrder::big, false),
                  "`size` is 0, and a number is written in 1 to 8 octets");
    check_invalid(hglrt::fn_bytes_of_int(0, -1, ByteOrder::little, true),
                  "`size` is -1, and a number is written in 1 to 8 octets");
    check_invalid(hglrt::fn_bytes_of_int(0, 9, ByteOrder::big, false),
                  "`size` is 9, and a number is written in 1 to 8 octets");
    check_invalid(hglrt::fn_bytes_of_int(0, most, ByteOrder::big, false),
                  "`size` is 9223372036854775807, and a number is written in 1 to 8 octets");
    check_invalid(hglrt::fn_bytes_of_int(0, least, ByteOrder::little, true),
                  "`size` is -9223372036854775808, and a number is written in 1 to 8 octets");
    // Size is checked before sign.
    check_invalid(hglrt::fn_bytes_of_int(-1, 9, ByteOrder::big, false),
                  "`size` is 9, and a number is written in 1 to 8 octets");

    // fn_bytes_of_int: negative value without signed: true.
    check_invalid(hglrt::fn_bytes_of_int(-1, 1, ByteOrder::big, false),
                  "-1 is below zero, which takes `signed: true`");
    check_invalid(hglrt::fn_bytes_of_int(-1, 8, ByteOrder::little, false),
                  "-1 is below zero, which takes `signed: true`");
    check_invalid(hglrt::fn_bytes_of_int(least, 8, ByteOrder::big, false),
                  "-9223372036854775808 is below zero, which takes `signed: true`");

    // fn_bytes_of_int: out-of-range for size, unsigned and signed, for every size 1 to 7.
    check_invalid(hglrt::fn_bytes_of_int(256, 1, ByteOrder::big, false),
                  "256 does not fit in a `size` of 1");
    check_invalid(hglrt::fn_bytes_of_int(128, 1, ByteOrder::big, true),
                  "128 does not fit in a `size` of 1, signed");
    check_invalid(hglrt::fn_bytes_of_int(-129, 1, ByteOrder::little, true),
                  "-129 does not fit in a `size` of 1, signed");
    for (i64 size = 1; size <= 7; ++size) {
        CAPTURE(size);
        const i64 unsigned_over = i64{1} << (size * 8);
        check_invalid(hglrt::fn_bytes_of_int(unsigned_over, size, ByteOrder::big, false),
                      std::to_string(unsigned_over) + " does not fit in a `size` of " +
                          std::to_string(size));
        const i64 signed_limit = i64{1} << (size * 8 - 1);
        check_invalid(hglrt::fn_bytes_of_int(signed_limit, size, ByteOrder::little, true),
                      std::to_string(signed_limit) + " does not fit in a `size` of " +
                          std::to_string(size) + ", signed");
        check_invalid(hglrt::fn_bytes_of_int(-signed_limit - 1, size, ByteOrder::big, true),
                      std::to_string(-signed_limit - 1) + " does not fit in a `size` of " +
                          std::to_string(size) + ", signed");
    }
}

TEST_CASE("fn_int_in_bytes handles multi-block bytes with a cut inside the number and empty bytes (OPS-6)") {
    // Two 600-octet blocks joined stay separate blocks (each > short_part), with a block boundary at 600.
    constexpr std::size_t half = 600;
    std::string raw(half * 2, '\0');
    const bytes empty_multi = (bytes{std::string_view{raw}.substr(0, half)} +
                               bytes{std::string_view{raw}.substr(half)})
                                  .slice(half, half);
    CHECK(empty_multi.empty());
    check_invalid(hglrt::fn_int_in_bytes(empty_multi, ByteOrder::big, false),
                  "an `i64` is read from 1 to 8 octets, and these bytes hold 0");

    // Direct call on a multi-block bytes longer than 8 octets fails without joining.
    const bytes long_multi =
        bytes{std::string_view{raw}.substr(0, half)} + bytes{std::string_view{raw}.substr(half)};
    REQUIRE_FALSE(long_multi.is_contiguous());
    check_invalid(hglrt::fn_int_in_bytes(long_multi, ByteOrder::big, false),
                  "an `i64` is read from 1 to 8 octets, and these bytes hold 1200");

    // Place a number straddling the cut at offset 600 for sizes 2..8, every cut position, both orders and
    // both signedness settings.
    const i64 samples[7] = {
        0x0102,
        -0x010203,
        0x01020304,
        -0x0102030405LL,
        0x010203040506LL,
        -0x01020304050607LL,
        0x0102030405060708LL,
    };
    for (i64 size = 2; size <= 8; ++size) {
        const i64 value = samples[size - 2];
        const bool is_signed = value < 0;
        for (const ByteOrder order : {ByteOrder::big, ByteOrder::little}) {
            const hglrt::result<bytes> encoded = hglrt::fn_bytes_of_int(value, size, order, is_signed);
            REQUIRE(encoded.has_value());
            const std::string octets = encoded->text();
            for (std::size_t before = 1; before < static_cast<std::size_t>(size); ++before) {
                CAPTURE(size);
                CAPTURE(order);
                CAPTURE(before);
                std::string frame(half * 2, '\x55');
                const std::size_t start = half - before;
                frame.replace(start, octets.size(), octets);
                const bytes multi = bytes{std::string_view{frame}.substr(0, half)} +
                                    bytes{std::string_view{frame}.substr(half)};
                REQUIRE_FALSE(multi.is_contiguous());
                const bytes part = multi.slice(start, start + octets.size());
                CHECK(hglrt::fn_int_in_bytes(part, order, is_signed) == value);
            }
        }
    }
}

TEST_CASE("production block accumulator decodes explicit multi-block splits (OPS-6, OPS-8)") {
    // absl::Cord stores 1..8 octets inline in one block, so test the production
    // `detail::IntFromBlocks` accumulator directly with explicit block splits.
    const auto decode_blocks = [](const std::vector<std::string_view>& blocks, ByteOrder order,
                                  bool is_signed) {
        hglrt::detail::IntFromBlocks accumulator{order};
        std::size_t non_empty = 0;
        for (const std::string_view block : blocks) {
            if (!block.empty()) {
                ++non_empty;
            }
            accumulator.add(block);
        }
        return std::pair{accumulator.finish(is_signed), non_empty};
    };

    // Two explicit 1-octet blocks: catches resetting shift per block in little-endian (`02 | 01 -> 258`,
    // not `3`) and verifies big-endian (`01 | 02 -> 258`).
    {
        const std::string b01{"\x01", 1};
        const std::string b02{"\x02", 1};
        const auto [le, le_blocks] = decode_blocks({b02, b01}, ByteOrder::little, false);
        REQUIRE(le_blocks == 2);
        CHECK(le == 258);
        const auto [be, be_blocks] = decode_blocks({b01, b02}, ByteOrder::big, false);
        REQUIRE(be_blocks == 2);
        CHECK(be == 258);
        const auto [le_s, le_s_blocks] = decode_blocks({b02, b01}, ByteOrder::little, true);
        REQUIRE(le_s_blocks == 2);
        CHECK(le_s == 258);
        const auto [be_s, be_s_blocks] = decode_blocks({b01, b02}, ByteOrder::big, true);
        REQUIRE(be_s_blocks == 2);
        CHECK(be_s == 258);
    }

    // Signed negative vs unsigned across two explicit blocks, plus interspersed empty blocks.
    {
        const std::string bff{"\xff", 1};
        const std::string b80{"\x80", 1};
        const std::string b00{"\x00", 1};
        const auto [neg1_be, n1] = decode_blocks({"", bff, "", bff, ""}, ByteOrder::big, true);
        REQUIRE(n1 == 2);
        CHECK(neg1_be == -1);
        const auto [neg1_le, n2] = decode_blocks({bff, "", bff}, ByteOrder::little, true);
        REQUIRE(n2 == 2);
        CHECK(neg1_le == -1);
        const auto [u65535, n3] = decode_blocks({bff, bff}, ByteOrder::little, false);
        REQUIRE(n3 == 2);
        CHECK(u65535 == 65535);
        const auto [min16_be, n4] = decode_blocks({b80, b00}, ByteOrder::big, true);
        REQUIRE(n4 == 2);
        CHECK(min16_be == -32768);
        const auto [min16_le, n5] = decode_blocks({b00, b80}, ByteOrder::little, true);
        REQUIRE(n5 == 2);
        CHECK(min16_le == -32768);
    }

    // Sizes 2..8 at every 2-block cut (and 1-octet-per-block), both orders, signed and unsigned,
    // including 8-byte splits of INT64_MIN (signed ok, unsigned fails) and INT64_MAX.
    const std::vector<std::tuple<i64, i64, bool>> cases = {
        {2, 258, false},
        {2, -258, true},
        {3, 0x010203, false},
        {4, -0x01020304, true},
        {5, 0x0102030405LL, false},
        {6, -0x010203040506LL, true},
        {7, 0x01020304050607LL, false},
        {8, 0x0102030405060708LL, false},
        {8, most, false},
        {8, most, true},
        {8, least, true},
        {8, -1, true},
    };
    for (const auto& [size, value, is_signed] : cases) {
        for (const ByteOrder order : {ByteOrder::big, ByteOrder::little}) {
            const hglrt::result<bytes> encoded = hglrt::fn_bytes_of_int(value, size, order, is_signed);
            REQUIRE(encoded.has_value());
            const std::string octets = encoded->text();
            for (std::size_t cut = 1; cut < octets.size(); ++cut) {
                CAPTURE(size);
                CAPTURE(order);
                CAPTURE(cut);
                const std::string_view first{octets.data(), cut};
                const std::string_view second{octets.data() + cut, octets.size() - cut};
                const auto [got, count] = decode_blocks({first, second}, order, is_signed);
                REQUIRE(count == 2);
                CHECK(got == value);
            }
            // One octet per block.
            std::vector<std::string_view> singles;
            for (std::size_t at = 0; at < octets.size(); ++at) {
                singles.emplace_back(octets.data() + at, 1);
            }
            const auto [got, count] = decode_blocks(singles, order, is_signed);
            REQUIRE(count == octets.size());
            CHECK(got == value);
        }
    }

    // 8-byte unsigned with top bit set split across two blocks fails with the exact message.
    for (const ByteOrder order : {ByteOrder::big, ByteOrder::little}) {
        const std::string octets = hglrt::fn_bytes_of_int(least, 8, order, true)->text();
        for (std::size_t cut = 1; cut < 8; ++cut) {
            CAPTURE(order);
            CAPTURE(cut);
            const std::string_view first{octets.data(), cut};
            const std::string_view second{octets.data() + cut, 8 - cut};
            const auto [got, count] = decode_blocks({first, second}, order, false);
            REQUIRE(count == 2);
            check_invalid(got, "the number in these 8 octets is outside `i64`");
        }
    }

    // Empty and >8-octet multi-block feeds fail with the exact message without UB.
    {
        const auto [empty_res, empty_count] = decode_blocks({"", ""}, ByteOrder::little, false);
        REQUIRE(empty_count == 0);
        check_invalid(empty_res, "an `i64` is read from 1 to 8 octets, and these bytes hold 0");
        const auto [over_res, over_count] = decode_blocks({"1234", "56789"}, ByteOrder::little, false);
        REQUIRE(over_count == 2);
        check_invalid(over_res, "an `i64` is read from 1 to 8 octets, and these bytes hold 9");
    }
}

// The text of an `i64`, an `f64`, a `bool`, a `str`, a date, a time and a
// duration, with a specifier and with none (core's FMT-4, FMT-5 and OPS-6), by a
// table shared with Rust.
#include <hglrt/conversions.h>
#include <hglrt/formatting.h>
#include <hglrt/value_text.h>

#include <doctest/doctest.h>

#include <fmt/format.h>

#include <bit>
#include <charconv>
#include <chrono>
#include <cstddef>
#include <cstdint>
#include <optional>
#include <sstream>
#include <stdexcept>
#include <string>
#include <string_view>
#include <system_error>
#include <vector>

namespace {

using hglrt::f64;
using hglrt::i64;
using hglrt::str;

/// The cases shared with the Rust crate `hgl_value_rules`, as strings of whole
/// lines. The file says what a row is.
constexpr const char* shared_cases[] = {
#include "text_cases.inc"
};

/// The number that is the whole of `text`, in `base`.
template <class Number>
Number number_in(std::string_view text, int base) {
    Number value{};
    const char* const end = text.data() + text.size();
    const auto [stopped, problem] = std::from_chars(text.data(), end, value, base);
    if (problem != std::errc{} || stopped != end) {
        throw std::invalid_argument("no number: " + std::string{text});
    }
    return value;
}

/// The digits `rest` begins with, as a number, taken off it.
std::optional<std::size_t> take_number(std::string_view& rest) {
    std::size_t length = 0;
    while (length < rest.size() && rest[length] >= '0' && rest[length] <= '9') {
        ++length;
    }
    if (length == 0) {
        return std::nullopt;
    }
    const auto number = number_in<std::size_t>(rest.substr(0, length), 10);
    rest.remove_prefix(length);
    return number;
}

/// The parts of a specifier that the emitter gives the library's own
/// functions (`text_layout` in `crates/hgl_analyser/src/formatting.rs`).
struct Layout {
    hglrt::TextPadding padding{" ", 0, '\0'};
    std::optional<char> sign;
    bool zero = false;
    std::optional<std::size_t> precision;
    std::string_view type;
};

Layout layout_of(std::string_view specifier) {
    const auto aligns = [](char letter) { return letter == '<' || letter == '^' || letter == '>'; };
    Layout layout;
    std::string_view rest = specifier;
    // The fill is one character of UTF-8, so of one to four octets.
    std::size_t fill = rest.empty() ? 0 : 1;
    while (fill < rest.size() && (static_cast<unsigned char>(rest[fill]) & 0xc0) == 0x80) {
        ++fill;
    }
    if (fill != 0 && fill < rest.size() && aligns(rest[fill])) {
        layout.padding.fill = rest.substr(0, fill);
        layout.padding.align = rest[fill];
        rest.remove_prefix(fill + 1);
    } else if (!rest.empty() && aligns(rest.front())) {
        layout.padding.align = rest.front();
        rest.remove_prefix(1);
    }
    if (!rest.empty() && (rest.front() == '+' || rest.front() == '-' || rest.front() == ' ')) {
        layout.sign = rest.front();
        rest.remove_prefix(1);
    }
    if (rest.starts_with('0')) {
        layout.zero = layout.padding.align == '\0';
        rest.remove_prefix(1);
    }
    layout.padding.width = take_number(rest).value_or(0);
    if (rest.starts_with('.')) {
        rest.remove_prefix(1);
        layout.precision = take_number(rest);
    }
    layout.type = rest;
    return layout;
}

/// `value` as the pinned fmt library writes it at `{:specifier}`. The emitter
/// compiles the same pattern.
template <class T>
std::string by_library(const std::string& specifier, const T& value) {
    return fmt::format(fmt::runtime("{:" + specifier + "}"), value);
}

/// `value` as a specifier of directives says, by the calls that the emitter
/// writes for it: one for each part, and then the library's own padding.
template <class T>
std::string by_directives(const std::string& specifier, T value) {
    std::string_view rest = layout_of(specifier).type;
    const std::string padding = specifier.substr(0, specifier.size() - rest.size());
    std::string text;
    if (rest.empty()) {
        text = hglrt::format_default(value);
    }
    auto clock = hglrt::format_clock(value);
    while (!rest.empty()) {
        if (rest.front() != '%') {
            const auto literal = rest.substr(0, rest.find('%'));
            text += literal;
            rest.remove_prefix(literal.size());
            continue;
        }
        const bool total = rest.at(1) == '[';
        const char letter = rest.at(total ? 2 : 1);
        rest.remove_prefix(total ? 4 : 2);
        unsigned precision = 0;
        if ((letter == 'S' || letter == 'T') && rest.size() > 1 && rest[0] == '.' && rest[1] >= '0' &&
            rest[1] <= '9') {
            precision = static_cast<unsigned>(rest[1] - '0');
            rest.remove_prefix(2);
        }
        hglrt::format_directive(text, clock, letter, total, precision);
    }
    return padding.empty() ? text : by_library(padding, text);
}

/// The value of a row that is a date, a time or a duration, by its count.
hglrt::date date_of(const std::string& days) {
    return hglrt::date{std::chrono::sys_days{std::chrono::days{number_in<int>(days, 10)}}};
}
hglrt::duration micros_of(const std::string& count) {
    return hglrt::duration{number_in<i64>(count, 10)};
}

/// What a generated program writes for a row's value, by the calls that
/// `crates/hgl_hgraph/src/emit/formatting.rs` writes for its specifier.
std::string found_for(const std::string& type, const std::string& specifier, const std::string& value) {
    if (type == "i64") {
        const auto number = number_in<i64>(value, 10);
        return specifier.empty() ? hglrt::convert_i64<str>(number) : by_library(specifier, number);
    }
    if (type == "bool") {
        const bool flag = value == "true";
        return specifier.empty() ? hglrt::convert_bool<str>(flag) : by_library(specifier, flag);
    }
    if (type == "date") {
        return specifier == "@" ? hglrt::text_of(date_of(value)) : by_directives(specifier, date_of(value));
    }
    if (type == "time") {
        const hglrt::time time{micros_of(value).count()};
        return specifier == "@" ? hglrt::text_of(time) : by_directives(specifier, time);
    }
    if (type == "datetime") {
        const hglrt::datetime instant{micros_of(value)};
        return specifier == "@" ? hglrt::text_of(instant) : by_directives(specifier, instant);
    }
    if (type == "civil_datetime" && specifier == "@") {
        return hglrt::text_of(hglrt::civil_datetime::from_epoch_microseconds(micros_of(value).count()));
    }
    if (type == "duration") {
        return by_directives(specifier, micros_of(value));
    }
    Layout layout = layout_of(specifier);
    if (type == "f64") {
        if (!value.starts_with("0x")) {
            throw std::invalid_argument("no bits of an f64: " + value);
        }
        const auto number = std::bit_cast<f64>(number_in<std::uint64_t>(std::string_view{value}.substr(2), 16));
        if (specifier.empty()) {
            return hglrt::convert_f64<str>(number);
        }
        if (layout.type.empty() && !layout.precision) {
            layout.padding.align = layout.padding.align == '\0' ? '>' : layout.padding.align;
            std::string text;
            hglrt::format_float_text(text, number, layout.padding, layout.sign, layout.zero);
            return text;
        }
        return by_library(specifier, number);
    }
    if (type == "str") {
        if (specifier == "?") {
            return hglrt::format_quoted(value);
        }
        layout.padding.align = layout.padding.align == '\0' ? '<' : layout.padding.align;
        std::string text;
        hglrt::format_text(text, value, layout.padding, layout.precision);
        return text;
    }
    if (type == "quoted") {
        // The characters by their numbers, those up to U+007F.
        std::string text;
        std::istringstream numbers{value};
        for (std::string number; numbers >> number;) {
            text += static_cast<char>(number_in<unsigned char>(number, 16));
        }
        return hglrt::format_quoted(text);
    }
    throw std::invalid_argument("no type of a row: " + type);
}

/// The fields of a row, each of which ends in a `;`.
std::vector<std::string> fields_of(const std::string& line) {
    std::vector<std::string> fields;
    std::istringstream row{line};
    for (std::string field; std::getline(row, field, ';');) {
        fields.push_back(field);
    }
    return fields;
}

} // namespace

TEST_CASE("a value's text is that of the shared cases (FMT-4, FMT-5, OPS-6)") {
    std::string cases;
    for (const char* const part : shared_cases) {
        cases += part;
    }
    std::istringstream lines{cases};
    int rows = 0;
    for (std::string line; std::getline(lines, line);) {
        if (line.empty() || line.starts_with('#')) {
            continue;
        }
        const auto fields = fields_of(line);
        CAPTURE(line);
        REQUIRE(fields.size() == 4);
        CHECK(found_for(fields[0], fields[1], fields[2]) == fields[3]);
        ++rows;
    }
    CHECK(rows > 500);
}

// A `str` counts its characters (FMT-4). What directives write is padded by the
// fmt library, which counts a wide one as two. hgl_value_rules counts it as
// one, and FMT-4 does not say which (docs/rules/core.md, FMT-4).
TEST_CASE("a wide character between directives takes two places of a width") {
    CHECK(found_for("str", ">5", "\u6642") == "    \u6642");
    CHECK(found_for("time", ">5%H\u6642", "0") == " 00\u6642");
    CHECK(found_for("time", ">5%H\u00e9", "0") == "  00\u00e9");
}

TEST_CASE("a precision has at most ten digits (FMT-4)") {
    CHECK(by_library(".0000000001f", 0.5) == "0.5");
    CHECK_THROWS_AS(by_library(".00000000001f", 0.5), fmt::format_error);
    CHECK_THROWS_AS(by_library(".00000000001", std::string{"ab"}), fmt::format_error);
}

// FMT-4 wants as many digits as the precision says. fmt 12.1 makes at most 767,
// from the first that is not zero on, and then adds too few zeros: a gap of this
// target (docs/rules/core.md, FMT-4). hgl_value_rules gives them all.
TEST_CASE("more than 767 digits are too few of them in fmt 12.1") {
    const auto places = [](const std::string& specifier, f64 value) {
        const auto text = by_library(specifier, value);
        return text.substr(0, text.find('e')).size() - text.find('.') - 1;
    };
    CHECK(places(".767f", 0.5) == 767);
    CHECK(places(".768f", 0.5) == 767);
    CHECK(places(".766f", 1.5) == 766);
    CHECK(places(".767f", 1.5) == 766);
    CHECK(places(".800f", 1.5) == 799);
    CHECK(places(".800f", 0.0) == 800);
    CHECK(places(".800e", 1.5) == 800);
    CHECK(places("#.768g", 0.5) == 767);
}

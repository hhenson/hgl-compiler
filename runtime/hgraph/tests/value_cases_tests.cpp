// Same pairs as the Rust engine's tests/types.rs. TYPE-1, OPS-2, OPS-3,
// OPS-6, NUM-5, NUM-6 and FMT-5. A hash is local to its target.
#include "value_case_readers.h"

#include <hglrt/conversions.h>
#include <hglrt/formatting.h>
#include <hglrt/scalar.h>
#include <hglrt/value_text.h>

#include <doctest/doctest.h>

#include <array>
#include <bit>
#include <cstdint>
#include <optional>
#include <set>
#include <sstream>
#include <string>

namespace {

using hglrt::f64;
using hglrt::i64;
using hglrt::str;

constexpr const char* cases =
#include "value_cases.inc"
    ;

using Row = std::array<std::string, 7>;

template <class Read, class Print>
void check_pair(const Row& row, Read read, Print print) {
    const auto a = read(row[1]);
    const auto b = read(row[2]);
    const bool equal = hglrt::eq__T_T(a, b);
    CHECK(row[3] == (equal ? "true" : "false"));
    constexpr std::array outcomes{"less", "equivalent", "greater", "unordered"};
    const auto order = hglrt::compare__T_T(a, b);
    CHECK(row[4] == outcomes.at(static_cast<std::size_t>(hglrt::fn_cmp_outcome_number(order))));
    CHECK(row[5] == print(a));
    CHECK(row[6] == print(b));
    if (equal) {
        CHECK(hglrt::hash_of(a) == hglrt::hash_of(b));
    }
}

i64 whole(const str& s) { return value_cases::number_in<i64>(s, 10); }

} // namespace

TEST_CASE("Value pairs shared with hgl-rust (OPS-2, NUM-6, FMT-5)") {
    std::set<std::string> missing{"i64", "f64", "bool", "str", "date", "time",
                                  "datetime", "civil_datetime", "duration"};
    std::istringstream lines{cases};
    std::string line;
    while (std::getline(lines, line)) {
        if (line.empty() || line.front() == '#') {
            continue;
        }
        CAPTURE(line);
        std::istringstream fields{line};
        Row row;
        for (auto& field : row) {
            REQUIRE(static_cast<bool>(std::getline(fields, field, ';')));
        }
        REQUIRE(fields.eof());
        const auto temporal = [](auto value) { return hglrt::format_default(value); };
        const auto& type = row[0];
        const auto check = [&](auto read, auto print) {
            check_pair(row, read, print);
            missing.erase(type);
        };
        if (type == "i64") {
            check(whole, [](i64 n) { return hglrt::convert_i64<str>(n); });
        } else if (type == "f64") {
            check([](const str& s) {
                return std::bit_cast<f64>(value_cases::number_in<std::uint64_t>(s, 16));
            }, [](f64 n) { return hglrt::convert_f64<str>(n); });
        } else if (type == "bool") {
            check([](const str& s) { return s == "true"; },
                  [](bool b) { return hglrt::convert_bool<str>(b); });
        } else if (type == "str") {
            check([](const str& s) { return s; }, [](const str& s) {
                str out;
                hglrt::format_text(out, s, {" ", 0, '<'}, std::nullopt);
                return out;
            });
        } else if (type == "date") {
            check(value_cases::date_of, temporal);
        } else if (type == "time") {
            check(value_cases::time_of, temporal);
        } else if (type == "datetime") {
            check(value_cases::datetime_of, temporal);
        } else if (type == "civil_datetime") {
            check(value_cases::civil_datetime_of,
                  [](const hglrt::civil_datetime& t) { return hglrt::text_of(t); });
        } else if (type == "duration") {
            check(value_cases::micros_of, temporal);
        } else {
            FAIL("unknown value type");
        }
    }
    for (const auto& type : missing) {
        FAIL_CHECK("missing value pairs for " << type);
    }
}

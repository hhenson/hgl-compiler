// Same pairs as the Rust engine's tests/types.rs. TYPE-1, OPS-2, OPS-3,
// OPS-6, NUM-5, NUM-6 and FMT-5. A hash is local to its target.
#include <hglrt/conversions.h>
#include <hglrt/formatting.h>
#include <hglrt/scalar.h>
#include <hglrt/value_text.h>

#include <doctest/doctest.h>

#include <array>
#include <bit>
#include <chrono>
#include <cstdint>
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

i64 whole(const str& s) { return std::stoll(s); }

} // namespace

TEST_CASE("Value pairs shared with hgl-rust (OPS-2, NUM-6, FMT-5)") {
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
        if (type == "i64") {
            check_pair(row, whole, [](i64 n) { return hglrt::convert_i64<str>(n); });
        } else if (type == "f64") {
            check_pair(row, [](const str& s) {
                return std::bit_cast<f64>(static_cast<std::uint64_t>(std::stoull(s, nullptr, 16)));
            }, [](f64 n) { return hglrt::convert_f64<str>(n); });
        } else if (type == "bool") {
            check_pair(row, [](const str& s) { return s == "true"; },
                       [](bool b) { return hglrt::convert_bool<str>(b); });
        } else if (type == "str") {
            const auto identity = [](const str& s) { return s; };
            check_pair(row, identity, identity);
        } else if (type == "date") {
            check_pair(row, [](const str& s) {
                return hglrt::date{std::chrono::sys_days{std::chrono::days{whole(s)}}};
            }, temporal);
        } else if (type == "time") {
            check_pair(row, [](const str& s) { return hglrt::time{whole(s)}; }, temporal);
        } else if (type == "datetime") {
            check_pair(row, [](const str& s) { return hglrt::datetime{hglrt::duration{whole(s)}}; }, temporal);
        } else if (type == "civil_datetime") {
            check_pair(row, [](const str& s) {
                return hglrt::civil_datetime::from_epoch_microseconds(whole(s));
            }, [](const hglrt::civil_datetime& t) { return hglrt::text_of(t); });
        } else if (type == "duration") {
            check_pair(row, [](const str& s) { return hglrt::duration{whole(s)}; }, temporal);
        } else {
            FAIL("unknown value type");
        }
    }
}

// Unit tests of core's native collection operations (collection_operations.h,
// COLL-1 to COLL-4): `len`, `has` of a dictionary and of a set, and `remove`.
#include <hglrt/collection_operations.h>

#include <doctest/doctest.h>

#include <array>
#include <cstddef>
#include <initializer_list>
#include <limits>
#include <optional>
#include <string>
#include <string_view>
#include <utility>

namespace {

using hglrt::bytes;
using hglrt::dict;
using hglrt::f64;
using hglrt::i64;
using hglrt::list;
using hglrt::set;
using hglrt::str;

/// `size` distinct octets for multi-block `bytes` tests.
std::string octets(std::size_t size) {
    std::string text(size, '\0');
    for (std::size_t at = 0; at < size; ++at) {
        text[at] = static_cast<char>(at * 131 + at / 251);
    }
    return text;
}

/// `text` cut at `cuts` into blocks of more than 510 octets so `append`
/// keeps them in separate blocks.
bytes cut_at(const std::string& text, std::initializer_list<std::size_t> cuts) {
    bytes joined;
    std::size_t from = 0;
    for (const std::size_t cut : cuts) {
        joined.append(bytes{std::string_view{text}.substr(from, cut - from)});
        from = cut;
    }
    joined.append(bytes{std::string_view{text}.substr(from)});
    return joined;
}

} // namespace

TEST_CASE("len counts entries of growing and fixed-size lists (COLL-1, TYPE-10)") {
    const list<i64> empty{};
    const list<i64> three{10, 20, 30};
    CHECK(hglrt::len_list_T_<i64>(empty) == 0);
    CHECK(hglrt::len_list_T_<i64>(three) == 3);
    CHECK(hglrt::len_list_T_(three) == 3);

    const std::array<i64, 0> fixed_empty{};
    const std::array<i64, 3> fixed_three{1, 2, 3};
    CHECK(hglrt::len_list_T_<i64>(fixed_empty) == 0);
    CHECK(hglrt::len_list_T_<i64>(fixed_three) == 3);
    CHECK(hglrt::len_list_T_(fixed_three) == 3);
}

TEST_CASE("len counts members of a set and keys of a dictionary (COLL-1)") {
    const set<str> empty_set{};
    const set<str> weekend{"sat", "sun"};
    CHECK(hglrt::len_set_T_<str>(empty_set) == 0);
    CHECK(hglrt::len_set_T_<str>(weekend) == 2);

    const dict<str, i64> empty_dict{};
    const dict<str, i64> limits{{"ask", 101}, {"bid", 100}};
    const dict<str, std::optional<i64>> with_null{{"ask", std::nullopt}, {"bid", 100}};
    CHECK(hglrt::len_dict_K__V_<str, i64>(empty_dict) == 0);
    CHECK(hglrt::len_dict_K__V_<str, i64>(limits) == 2);
    CHECK(hglrt::len_dict_K__V_<str, std::optional<i64>>(with_null) == 2);
}

TEST_CASE("len of str counts UTF-8 code points (COLL-1, FMT-4)") {
    CHECK(hglrt::len_str("") == 0);
    CHECK(hglrt::len_str("abc") == 3);
    CHECK(hglrt::len_str("日本") == 2);
    // Letter 'e' + combining acute accent U+0301: two Unicode scalar values.
    CHECK(hglrt::len_str("e\xcc\x81") == 2);
    // 4-byte scalar value (U+1F600) is one code point.
    CHECK(hglrt::len_str("\U0001F600") == 1);
    // Embedded NUL is a single ASCII scalar value.
    CHECK(hglrt::len_str(std::string_view{"a\0b", 3}) == 3);
    const str owned{"日本"};
    CHECK(hglrt::len_str(owned) == 2);
}

TEST_CASE("len of bytes counts octets across single and multiple blocks (COLL-1)") {
    CHECK(hglrt::len_bytes(bytes{}) == 0);
    CHECK(hglrt::len_bytes(bytes{"PING"}) == 4);
    CHECK(hglrt::len_bytes(bytes{std::string_view{"\0\xff\0", 3}}) == 3);

    const bytes multi = cut_at(octets(3'000), {1'000, 2'000});
    REQUIRE_FALSE(multi.is_contiguous());
    CHECK(hglrt::len_bytes(multi) == 3'000);
}

TEST_CASE("checked_length bounds unsigned sizes to i64::MAX (COLL-1, NUM-2)") {
    constexpr i64 max_i64 = std::numeric_limits<i64>::max();
    CHECK(hglrt::detail::checked_length(0) == 0);
    if constexpr (std::cmp_greater(std::numeric_limits<std::size_t>::max(), max_i64)) {
        constexpr std::size_t at_limit = static_cast<std::size_t>(max_i64);
        CHECK(hglrt::detail::checked_length(at_limit) == max_i64);

        for (const std::size_t too_large : {at_limit + 1, std::numeric_limits<std::size_t>::max()}) {
            CAPTURE(too_large);
            try {
                static_cast<void>(hglrt::detail::checked_length(too_large));
                FAIL("expected numeric.out_of_range");
            } catch (const hglrt::Failure& failure) {
                CHECK(failure.error().code == hglrt::codes::out_of_range);
                CHECK(std::string{failure.where().file_name()}.ends_with("collection_operations_tests.cpp"));
            }
        }
    }
}

TEST_CASE("has checks dictionary key presence including null entries (COLL-2)") {
    const dict<str, i64> limits{{"ask", 101}, {"bid", 100}};
    CHECK(hglrt::has_dict_K__V__K<str, i64>(limits, "bid"));
    CHECK_FALSE(hglrt::has_dict_K__V__K<str, i64>(limits, "mid"));

    const dict<str, std::optional<i64>> unset{{"ask", std::nullopt}};
    CHECK(hglrt::has_dict_K__V__K<str, std::optional<i64>>(unset, "ask"));
    CHECK_FALSE(hglrt::has_dict_K__V__K<str, std::optional<i64>>(unset, "bid"));

    const f64 nan = std::numeric_limits<f64>::quiet_NaN();
    const dict<f64, i64> numbers{{0.0, 1}, {nan, 2}};
    CHECK(hglrt::has_dict_K__V__K<f64, i64>(numbers, -0.0));
    CHECK_FALSE(hglrt::has_dict_K__V__K<f64, i64>(numbers, nan));
}

TEST_CASE("has checks set membership (COLL-3)") {
    const set<str> empty{};
    CHECK_FALSE(hglrt::has_set_T__T<str>(empty, "sat"));

    const set<str> weekend{"sat", "sun"};
    CHECK(hglrt::has_set_T__T<str>(weekend, "sat"));
    CHECK_FALSE(hglrt::has_set_T__T<str>(weekend, "mon"));

    const f64 nan = std::numeric_limits<f64>::quiet_NaN();
    const set<f64> numbers{0.0, nan};
    CHECK(hglrt::has_set_T__T<f64>(numbers, -0.0));
    CHECK_FALSE(hglrt::has_set_T__T<f64>(numbers, nan));
}

TEST_CASE("remove deletes from a dictionary or set place and keeps copies isolated (COLL-4)") {
    dict<str, i64> limits{{"ask", 101}, {"bid", 100}};
    const dict<str, i64> before_dict = limits;
    hglrt::remove_dict_K__V__K<str, i64>(limits, "bid");
    CHECK(limits == dict<str, i64>{{"ask", 101}});
    CHECK(before_dict == dict<str, i64>{{"ask", 101}, {"bid", 100}});
    // Absent key leaves the dictionary unchanged and does not fail.
    hglrt::remove_dict_K__V__K<str, i64>(limits, "mid");
    CHECK(limits == dict<str, i64>{{"ask", 101}});

    dict<str, std::optional<i64>> unset{{"ask", std::nullopt}};
    hglrt::remove_dict_K__V__K<str, std::optional<i64>>(unset, "ask");
    CHECK(unset.empty());

    set<str> days{"sat", "sun"};
    const set<str> before_set = days;
    hglrt::remove_set_T__T<str>(days, "sat");
    CHECK(days == set<str>{"sun"});
    CHECK(before_set == set<str>{"sat", "sun"});
    // Absent member leaves the set unchanged and does not fail.
    hglrt::remove_set_T__T<str>(days, "mon");
    CHECK(days == set<str>{"sun"});
}

// Unit tests of core's native scalar operators of text (text.h), and of the
// equality and order of text and bytes (scalar.h, OPS-2, TYPE-1).
#include <hglrt/scalar.h>
#include <hglrt/text.h>

#include <doctest/doctest.h>

#include <limits>
#include <stdexcept>
#include <string>

namespace {

using hglrt::bytes;
using hglrt::i64;
using hglrt::str;

/// The error that `call` raises.
template <class Call>
hglrt::error raised(Call&& call) {
    try {
        call();
    } catch (const hglrt::Failure& failure) {
        return hglrt::error::from_sdk(failure.error(), failure.place());
    }
    return hglrt::make_error("nothing was raised", "none");
}

} // namespace

TEST_CASE("text is concatenated (OPS-1)") {
    CHECK(hglrt::add__str_str("a", "b") == "ab");
    CHECK(hglrt::add__str_str("", "") == "");
    CHECK(hglrt::add__str_str("hé", "llo") == "héllo");
    // A byte that is no character on its own stays as it is.
    CHECK(hglrt::add__str_str(str{"\xc3"}, str{"\xa9"}) == "é");
    CHECK(hglrt::add__str_str(str{"a\0b", 3}, "c").size() == 4);
}

TEST_CASE("bytes are joined, no octet checked or changed (OPS-1)") {
    const bytes left{"PI"};
    const bytes right{"NG"};
    CHECK(hglrt::add__bytes_bytes(left, right) == bytes{"PING"});
    CHECK(hglrt::add__bytes_bytes(right, left) == bytes{"NGPI"});
    CHECK(hglrt::add__bytes_bytes(left, bytes{}) == left);
    CHECK(hglrt::add__bytes_bytes(bytes{}, left) == left);
    CHECK(hglrt::add__bytes_bytes(bytes{}, bytes{}) == bytes{});
    // Two halves of one character join to it, and an octet that is no
    // UTF-8, or is zero, stays as it is.
    CHECK(hglrt::add__bytes_bytes(bytes{"\xc3"}, bytes{"\xa9"}) == bytes{"é"});
    CHECK(hglrt::add__bytes_bytes(bytes{std::string{"\0\xff", 2}}, bytes{std::string{"\0", 1}}) ==
          bytes{std::string{"\0\xff\0", 3}});
}

TEST_CASE("text is repeated a count of times (OPS-1)") {
    // core's case reverse_scaling: `mul_("ab", 2) == "abab"`.
    CHECK(hglrt::mul__str_i64("ab", 2) == "abab");
    CHECK(hglrt::mul__str_i64("ab", 0).empty());
    CHECK(hglrt::mul__str_i64("ab", 1) == "ab");
    CHECK(hglrt::mul__str_i64("", std::numeric_limits<i64>::max()).empty());
    CHECK(hglrt::mul__str_i64("é", 3) == "ééé");
    // "a count below zero is an HGL error with code `numeric.out_of_range`",
    // of empty text too, raised where it is called.
    for (const str& text : {str{"ab"}, str{}}) {
        for (const i64 count : {i64{-1}, std::numeric_limits<i64>::min()}) {
            try {
                (void)hglrt::mul__str_i64(text, count);
                FAIL("nothing was raised");
            } catch (const hglrt::Failure& failure) {
                CHECK(failure.error().code == "numeric.out_of_range");
                CHECK(std::string{failure.where().file_name()}.ends_with("text_tests.cpp"));
            }
        }
    }
    // Text no string can hold is no HGL failure.
    CHECK_THROWS_AS((void)hglrt::mul__str_i64("ab", std::numeric_limits<i64>::max()), std::length_error);
}

TEST_CASE("text and bytes are equal and ordered by their bytes (OPS-2, TYPE-1)") {
    CHECK(hglrt::eq__T_T<str>("", ""));
    CHECK(hglrt::ne__T_T<str>("e", "é"));
    // Unicode text by its code points: UTF-8's bytes keep their order.
    CHECK(hglrt::lt__T_T<str>("z", "é"));
    CHECK(hglrt::lt__T_T<str>("é", "€"));
    CHECK(hglrt::lt__T_T<str>("€", "\U0001F600"));
    CHECK(hglrt::le__T_T<str>("", ""));
    CHECK(hglrt::gt__T_T<str>("ab", "a"));
    CHECK(hglrt::ge__T_T<str>("b", "abc"));
    // "Bytes admit values 0 through 255; length and ordering use unsigned
    // octets."
    CHECK(hglrt::eq__T_T<bytes>(bytes{"\xff"}, bytes{"\xff"}));
    CHECK(hglrt::ne__T_T<bytes>(bytes{std::string{"a\0", 2}}, bytes{"a"}));
    CHECK(bytes{"\x7f"} < bytes{"\x80"});
}

TEST_CASE("an element of a text is one character, from either end (IDX-3, EXPR-7)") {
    CHECK(hglrt::getitem__str_i64("abc", 0) == "a");
    CHECK(hglrt::getitem__str_i64("abc", 2) == "c");
    CHECK(hglrt::getitem__str_i64("abc", -1) == "c");
    CHECK(hglrt::getitem__str_i64("abc", -3) == "a");
    // Characters of one to four octets, each counted once.
    const str text{"aé€😀z"};
    const str characters[] = {"a", "é", "€", "😀", "z"};
    for (i64 at = 0; at < 5; ++at) {
        CHECK(hglrt::getitem__str_i64(text, at) == characters[at]);
        CHECK(hglrt::getitem__str_i64(text, at - 5) == characters[at]);
    }
    CHECK(hglrt::getitem__str_i64("né", -1) == "é");
    // A combining accent is a character of its own, and a zero octet is one.
    CHECK(hglrt::getitem__str_i64("e\u0301", 0) == "e");
    CHECK(hglrt::getitem__str_i64(str{"a\0b", 3}, 1) == str{"\0", 1});
}

TEST_CASE("an index outside a text fails (IDX-3)") {
    constexpr i64 lowest = std::numeric_limits<i64>::min();
    constexpr i64 highest = std::numeric_limits<i64>::max();
    for (const i64 outside : {i64{2}, i64{-3}, lowest, highest}) {
        const auto failed = raised([&] { (void)hglrt::getitem__str_i64("né", outside); });
        CHECK(failed.code == hglrt::codes::index_out_of_range);
        CHECK(failed.message ==
              "the index " + std::to_string(outside) + " is outside a `str` of 2 characters");
    }
    for (const i64 any : {i64{0}, i64{-1}, lowest, highest}) {
        CHECK_THROWS(hglrt::getitem__str_i64("", any));
    }
}

TEST_CASE("an element of bytes is its octet, and never below zero (IDX-3, TYPE-1)") {
    const bytes data{std::string{"\x00\x7f\x80\xff", 4}};
    const i64 octets[] = {0, 127, 128, 255};
    for (i64 at = 0; at < 4; ++at) {
        CHECK(hglrt::getitem__bytes_i64(data, at) == octets[at]);
        CHECK(hglrt::getitem__bytes_i64(data, at - 4) == octets[at]);
    }
    CHECK(hglrt::getitem__bytes_i64(bytes{"PING"}, 0) == 80);
    CHECK(hglrt::getitem__bytes_i64(bytes{"PING"}, -1) == 71);
}

TEST_CASE("an octet is found in whichever block holds it (IDX-3, TYPE-24)") {
    // Pieces too long to be copied into the block before.
    bytes data{std::string(3000, '\x01')};
    data.append(bytes{std::string(3000, '\xfe')});
    REQUIRE(!data.is_contiguous());
    CHECK(hglrt::getitem__bytes_i64(data, 0) == 1);
    CHECK(hglrt::getitem__bytes_i64(data, 2999) == 1);
    CHECK(hglrt::getitem__bytes_i64(data, 3000) == 254);
    CHECK(hglrt::getitem__bytes_i64(data, 5999) == 254);
    CHECK(hglrt::getitem__bytes_i64(data, -1) == 254);
    CHECK(hglrt::getitem__bytes_i64(data, -3000) == 254);
    CHECK(hglrt::getitem__bytes_i64(data, -3001) == 1);
    CHECK(hglrt::getitem__bytes_i64(data, -6000) == 1);
    CHECK_THROWS(hglrt::getitem__bytes_i64(data, 6000));
    CHECK_THROWS(hglrt::getitem__bytes_i64(data, -6001));
}

TEST_CASE("an index outside bytes fails (IDX-3)") {
    constexpr i64 lowest = std::numeric_limits<i64>::min();
    constexpr i64 highest = std::numeric_limits<i64>::max();
    for (const i64 outside : {i64{1}, i64{-2}, lowest, highest}) {
        const auto failed = raised([&] { (void)hglrt::getitem__bytes_i64(bytes{"a"}, outside); });
        CHECK(failed.code == hglrt::codes::index_out_of_range);
        CHECK(failed.message == "the index " + std::to_string(outside) + " is outside a `bytes` of 1 octet");
    }
    for (const i64 any : {i64{0}, i64{-1}, lowest, highest}) {
        CHECK_THROWS(hglrt::getitem__bytes_i64(bytes{}, any));
    }
}

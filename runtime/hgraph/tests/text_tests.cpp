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

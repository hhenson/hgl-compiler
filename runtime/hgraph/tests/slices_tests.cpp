// Unit tests of the natives behind core's operator `slice` (slices.h): EXPR-35 and hgl_core#835.
#include <hglrt/slices.h>

#include <doctest/doctest.h>

#include <algorithm>
#include <array>
#include <cstddef>
#include <limits>
#include <optional>
#include <source_location>
#include <string>
#include <string_view>
#include <tuple>
#include <vector>

namespace {

using hglrt::bytes;
using hglrt::ClosedEnds;
using hglrt::i64;
using hglrt::str;

using End = std::optional<i64>;
using Row = std::vector<i64>;

constexpr i64 least = std::numeric_limits<i64>::min();
constexpr i64 most = std::numeric_limits<i64>::max();
constexpr std::nullopt_t none = std::nullopt;
constexpr std::array all_closed{ClosedEnds::begin, ClosedEnds::end, ClosedEnds::both, ClosedEnds::neither};

/// The ends and the steps around the row and at the limits of an `i64`.
const std::vector<End> far_ends{none, least, least + 1, -7, -6, -1, 0, 5, 6, 7, most - 1, most};
const std::vector<i64> far_steps{least, least + 1, -2, -1, 1, 2, most - 1, most};

/// The row 10, 11 and on, of `size` elements.
Row row_of(std::size_t size) {
    Row row(size);
    for (std::size_t at = 0; at < size; ++at) {
        row[at] = 10 + static_cast<i64>(at);
    }
    return row;
}

/// The slice of a list as core's loop makes it. A position outside the row would fail.
Row taken(const Row& row, End begin, End end, i64 step, ClosedEnds closed = ClosedEnds::begin) {
    const auto [first, count] = hglrt::fn_slice_walk(row, step, closed, begin, end);
    Row out;
    for (i64 k = 0; k < count; ++k) {
        out.push_back(row.at(static_cast<std::size_t>(first + k * step)));
    }
    return out;
}

/// The rule in its plainest form, a step at a time and in numbers that cannot overflow: the elements at `begin` and at
/// `end` are taken as `closed` says, that at `begin` where the walk begins at the position written.
Row walked(const Row& row, End begin, End end, i64 step, ClosedEnds closed) {
    // Of GCC and clang, and no ISO C++.
    __extension__ typedef __int128 wide;
    const wide size = static_cast<wide>(row.size());
    const bool up = step > 0;
    const bool takes_begin = closed == ClosedEnds::begin || closed == ClosedEnds::both;
    const bool takes_end = closed == ClosedEnds::end || closed == ClosedEnds::both;
    const auto from_start = [size](i64 position) { return position < 0 ? position + size : wide{position}; };
    wide at = up ? wide{0} : size - 1;
    bool skip = false;
    if (begin) {
        const wide written = from_start(*begin);
        at = up ? std::max(written, wide{0}) : std::min(written, size - 1);
        skip = !takes_begin && at == written;
    }
    Row out;
    for (; at >= 0 && at < size; at += step) {
        if (end) {
            const wide stop = from_start(*end);
            if ((up ? at > stop : at < stop) || (at == stop && !takes_end)) {
                break;
            }
        }
        if (!skip) {
            out.push_back(row.at(static_cast<std::size_t>(at)));
        }
        skip = false;
    }
    return out;
}

/// The slices of rows of these sizes, by every pair of ends and every step, as one number.
template <class Slice>
i64 number_of(const std::vector<std::size_t>& sizes, const std::vector<End>& ends, const std::vector<i64>& steps,
              Slice&& slice) {
    constexpr i64 modulus = 1000003;
    i64 number = 7;
    for (const std::size_t size : sizes) {
        for (const End begin : ends) {
            for (const End end : ends) {
                for (const i64 step : steps) {
                    const Row part = slice(row_of(size), begin, end, step);
                    number = (number * 31 + static_cast<i64>(part.size()) + 1) % modulus;
                    for (const i64 value : part) {
                        number = (number * 31 + value) % modulus;
                    }
                }
            }
        }
    }
    return number;
}

/// The ends -6 to 6, and null first.
std::vector<End> near_ends() {
    std::vector<End> ends{none};
    for (i64 end = -6; end <= 6; ++end) {
        ends.emplace_back(end);
    }
    return ends;
}

/// A text with a character of each length in UTF-8, by position: 10 is `a`, 11 `é`, 12 `€`, 13 an emoji, and so on.
const std::array<std::string, 6> characters{"a", "é", "€", "😀", "b", "ß"};

std::string text_of(const Row& row) {
    std::string text;
    for (const i64 value : row) {
        text += characters.at(static_cast<std::size_t>(value - 10));
    }
    return text;
}

/// The octets `text` in blocks of `size`. A block this library joins to another stays its own where it is long.
bytes in_blocks(const std::string& text, std::size_t size) {
    bytes joined;
    for (std::size_t at = 0; at < text.size(); at += size) {
        joined = joined + bytes{std::string{text.substr(at, size)}};
    }
    return joined;
}

std::vector<std::string_view> blocks_of(const bytes& value) {
    std::vector<std::string_view> blocks;
    value.each_block([&](std::string_view block) { blocks.push_back(block); });
    return blocks;
}

/// Whether `part` lies in the memory of `whole`.
bool lies_in(std::string_view part, std::string_view whole) {
    return part.data() >= whole.data() && part.data() + part.size() <= whole.data() + whole.size();
}

/// Whether `call` fails for a step of 0, from `line` of this file.
template <class Call>
void check_step_fails(Call&& call, unsigned line) {
    try {
        call();
        FAIL("nothing was raised");
    } catch (const hglrt::Failure& failure) {
        CHECK(failure.error().code == "numeric.out_of_range");
        CHECK(std::string{failure.where().file_name()}.ends_with("slices_tests.cpp"));
        CHECK(failure.where().line() == line);
    }
}

} // namespace

TEST_CASE("a slice of a list takes what the specification's examples show (EXPR-35)") {
    const Row row = row_of(6);
    CHECK(taken(row, 1, 3, 1) == Row{11, 12});
    CHECK(taken(row, -2, none, 1) == Row{14, 15});
    CHECK(taken(row, 4, 99, 1) == Row{14, 15});
    CHECK(taken(row, 3, 1, 1).empty());
    CHECK(taken(row, 2, 1, 1).empty());
    CHECK(taken(row, none, none, -1) == Row{15, 14, 13, 12, 11, 10});
    // The walk begins at the nearest position, and not where steps from 10 would come to.
    CHECK(taken(row, 10, none, -2) == Row{15, 13, 11});
    CHECK(taken(row, 1, none, 2) == Row{11, 13, 15});
    CHECK(taken({}, none, none, 1).empty());
    CHECK(taken({}, 3, -4, -2).empty());
}

TEST_CASE("the first position and the count of an empty slice are 0") {
    using Walk = std::tuple<i64, i64>;
    CHECK(hglrt::fn_slice_walk(row_of(6), 1, ClosedEnds::begin, 3, 1) == Walk{0, 0});
    CHECK(hglrt::fn_slice_walk(row_of(6), 1, ClosedEnds::end, 3, 3) == Walk{0, 0});
    CHECK(hglrt::fn_slice_walk(row_of(6), 1, ClosedEnds::begin, 99, none) == Walk{0, 0});
    CHECK(hglrt::fn_slice_walk(Row{}, -1, ClosedEnds::both, none, none) == Walk{0, 0});
    // A fixed-size list has the walk of any other (TYPE-10).
    CHECK(hglrt::fn_slice_walk(std::array<i64, 3>{1, 2, 3}, -2, ClosedEnds::begin, none, none) == Walk{2, 2});
}

TEST_CASE("every slice takes what Python's takes (EXPR-35, conditions 2 and 3)") {
    // Each number is computed by Python 3 from its own slices of the same rows, in the same order.
    const auto slice = [](const Row& row, End begin, End end, i64 step) { return taken(row, begin, end, step); };
    CHECK(number_of({0, 1, 2, 3, 4, 5}, near_ends(), {-3, -2, -1, 1, 2, 3}, slice) == 824143);
    CHECK(number_of({0, 1, 6}, far_ends, far_steps, slice) == 184489);
}

TEST_CASE("closed says whether the elements at the ends are taken (hgl_core#835)") {
    const Row row = row_of(7);
    CHECK(taken(row, 0, 6, 2, ClosedEnds::begin) == Row{10, 12, 14});
    CHECK(taken(row, 0, 6, 2, ClosedEnds::end) == Row{12, 14, 16});
    CHECK(taken(row, 0, 6, 2, ClosedEnds::both) == Row{10, 12, 14, 16});
    CHECK(taken(row, 0, 6, 2, ClosedEnds::neither) == Row{12, 14});
    CHECK(taken(row, 5, 1, -2, ClosedEnds::end) == Row{13, 11});
    // The walk does not come to 5, so nothing is taken for it.
    CHECK(taken(row, 0, 5, 2, ClosedEnds::both) == Row{10, 12, 14});
    // One element at both ends is taken where both are.
    CHECK(taken(row, 3, 3, 1, ClosedEnds::both) == Row{13});
    CHECK(taken(row, 3, 3, 1, ClosedEnds::end).empty());
    CHECK(taken(row, 3, 3, 1, ClosedEnds::begin).empty());
    // The element left out is that at the position written, and not the nearest one, nor that of an end left out.
    CHECK(taken(row_of(6), 10, none, -2, ClosedEnds::end) == Row{15, 13, 11});
    CHECK(taken(row_of(6), -9, none, 2, ClosedEnds::neither) == Row{10, 12, 14});
    CHECK(taken(row_of(6), none, none, 1, ClosedEnds::neither) == row_of(6));
    CHECK(taken(row_of(6), -6, none, 2, ClosedEnds::end) == Row{12, 14});
}

TEST_CASE("each closed is the plain walk, for ends and steps near the row and at the limits of an i64") {
    for (const ClosedEnds closed : all_closed) {
        const auto same = [closed](const Row& row, End begin, End end, i64 step) {
            const Row part = taken(row, begin, end, step, closed);
            REQUIRE(part == walked(row, begin, end, step, closed));
            return part;
        };
        (void)number_of({0, 1, 2, 3, 4, 5}, near_ends(), {-3, -2, -1, 1, 2, 3}, same);
        (void)number_of({0, 1, 6}, far_ends, far_steps, same);
    }
}

TEST_CASE("the smallest and the largest i64 are ends and steps (EXPR-35, condition 3)") {
    const Row row = row_of(6);
    CHECK(taken(row, least, most, 1) == row);
    CHECK(taken(row, most, least, -1) == Row{15, 14, 13, 12, 11, 10});
    CHECK(taken(row, none, none, most) == Row{10});
    CHECK(taken(row, none, none, least) == Row{15});
    CHECK(taken(row, 2, none, least) == Row{12});
    CHECK(taken(row, 2, none, most, ClosedEnds::end).empty());
    CHECK(hglrt::fn_slice_str("aé€", least, ClosedEnds::begin, none, none) == "€");
    CHECK(hglrt::fn_slice_bytes(bytes{"PING"}, least, ClosedEnds::begin, most, least) == bytes{"G"});
}

TEST_CASE("a step of 0 fails, of an empty row too (EXPR-35, condition 4)") {
    for (const ClosedEnds closed : all_closed) {
        for (const std::size_t size : {std::size_t{0}, std::size_t{3}}) {
            const Row row = row_of(size);
            const str text{text_of(row)};
            const bytes data{std::string{text_of(row)}};
            const auto where = std::source_location::current();
            check_step_fails([&] { (void)hglrt::fn_slice_walk(row, 0, closed, none, none, where); }, where.line());
            check_step_fails([&] { (void)hglrt::fn_slice_str(text, 0, closed, none, none, where); }, where.line());
            check_step_fails([&] { (void)hglrt::fn_slice_bytes(data, 0, closed, 1, 1, where); }, where.line());
        }
    }
    // Left out, the place is the caller's.
    constexpr unsigned line = __LINE__ + 1;
    check_step_fails([] { (void)hglrt::fn_slice_walk(Row{}, 0, ClosedEnds::begin, none, none); }, line);
    check_step_fails([] { (void)hglrt::fn_slice_str("", 0, ClosedEnds::begin, none, none); }, line + 1);
    check_step_fails([] { (void)hglrt::fn_slice_bytes(bytes{}, 0, ClosedEnds::begin, none, none); }, line + 2);
}

TEST_CASE("a position in a text counts characters (EXPR-35)") {
    const auto slice = [](const char* text, End begin, End end, i64 step = 1) {
        return hglrt::fn_slice_str(text, step, ClosedEnds::begin, begin, end);
    };
    CHECK(slice("abcdef", 2, 5) == "cde");
    CHECK(slice("abcdef", -2, none) == "ef");
    CHECK(slice("abcdef", none, none, -2) == "fdb");
    CHECK(slice("née", none, 2) == "né");
    CHECK(slice("a€😀b", 1, 3) == "€😀");
    CHECK(slice("a€😀b", none, none, -1) == "b😀€a");
    CHECK(slice("a€😀b", none, none, 2) == "a😀");
    CHECK(slice("", none, none, -1).empty());
    // A zero octet is a character as any other.
    CHECK(hglrt::fn_slice_str(str{"a\0b", 3}, -1, ClosedEnds::begin, none, none) == str{"b\0a", 3});
}

TEST_CASE("a text and a bytes are sliced as a list of their elements is") {
    for (const ClosedEnds closed : all_closed) {
        const auto same = [closed](const Row& row, End begin, End end, i64 step) {
            const Row part = taken(row, begin, end, step, closed);
            REQUIRE(hglrt::fn_slice_str(str{text_of(row)}, step, closed, begin, end) == text_of(part));
            const std::string octets(row.begin(), row.end());
            const std::string wanted(part.begin(), part.end());
            // Text of one byte to a character has a way of its own.
            REQUIRE(hglrt::fn_slice_str(str{octets}, step, closed, begin, end) == wanted);
            REQUIRE(hglrt::fn_slice_bytes(bytes{std::string{octets}}, step, closed, begin, end) ==
                    bytes{std::string{wanted}});
            return part;
        };
        (void)number_of({0, 1, 2, 3, 4, 5}, near_ends(), {-3, -2, -1, 1, 2, 3}, same);
        (void)number_of({0, 1, 6}, far_ends, far_steps, same);
    }
}

TEST_CASE("a slice of a bytes in several blocks takes the octets across them") {
    constexpr std::size_t block = 5000;
    std::string octets(3 * block, '\0');
    for (std::size_t at = 0; at < octets.size(); ++at) {
        octets[at] = static_cast<char>(at * 7 % 251);
    }
    const bytes data = in_blocks(octets, block);
    REQUIRE(blocks_of(data).size() == 3);
    const Row positions = row_of(octets.size());
    const auto size = static_cast<i64>(octets.size());
    // A cut in a block, at the edge of one, and steps within a block, of a block and beyond one.
    for (const End begin : {End{}, End{0}, End{4999}, End{5000}, End{5001}, End{-5000}, End{size - 1}, End{most}}) {
        for (const End end : {End{}, End{0}, End{5000}, End{9999}, End{-1}, End{least}}) {
            for (const i64 step : {i64{1}, i64{-1}, i64{3}, i64{-3}, i64{5000}, i64{-5000}, i64{7001}, i64{-7001}}) {
                std::string wanted;
                for (const i64 value : taken(positions, begin, end, step)) {
                    wanted.push_back(octets[static_cast<std::size_t>(value - 10)]);
                }
                REQUIRE(hglrt::fn_slice_bytes(data, step, ClosedEnds::begin, begin, end).text() == wanted);
            }
        }
    }
}

TEST_CASE("a slice of a bytes shares its blocks, but for a short end of one (hgl-compiler#2823)") {
    constexpr i64 block = 8000;
    const std::string octets(static_cast<std::size_t>(2 * block), 'x');
    const bytes data = in_blocks(octets, static_cast<std::size_t>(block));
    const auto whole = blocks_of(data);
    REQUIRE(whole.size() == 2);
    const auto slice = [&](End begin, End end, i64 step = 1) {
        return hglrt::fn_slice_bytes(data, step, ClosedEnds::begin, begin, end);
    };
    SUBCASE("all of it") {
        const bytes part = slice(none, none);
        const auto blocks = blocks_of(part);
        REQUIRE(blocks.size() == 2);
        CHECK(blocks[0].data() == whole[0].data());
        CHECK(blocks[1].data() == whole[1].data());
    }
    SUBCASE("a long part of each block") {
        const bytes part = slice(block / 2, -block / 2);
        const auto blocks = blocks_of(part);
        REQUIRE(blocks.size() == 2);
        CHECK(lies_in(blocks[0], whole[0]));
        CHECK(lies_in(blocks[1], whole[1]));
    }
    SUBCASE("an eighth of a single block is copied, and more is shared") {
        const bytes eighth = slice(none, block / 8);
        CHECK_FALSE(lies_in(blocks_of(eighth).at(0), whole[0]));
        CHECK(eighth.memory() < static_cast<std::size_t>(block) / 2);
        const bytes more = slice(none, block / 8 + 1);
        CHECK(lies_in(blocks_of(more).at(0), whole[0]));
    }
    SUBCASE("both ends of a slice follow the one-eighth cutoff") {
        for (const i64 length : {block / 8, block / 8 + 1}) {
            const bytes part = slice(block - length, block + length);
            const auto blocks = blocks_of(part);
            REQUIRE(blocks.size() == 2);
            CHECK(blocks[0].size() == static_cast<std::size_t>(length));
            CHECK(blocks[1].size() == static_cast<std::size_t>(length));
            CHECK(lies_in(blocks[0], whole[0]) == (length > block / 8));
            CHECK(lies_in(blocks[1], whole[1]) == (length > block / 8));
        }
    }
    SUBCASE("the short end of a long slice is copied alone") {
        const bytes part = slice(none, block + 10);
        const auto blocks = blocks_of(part);
        REQUIRE(blocks.size() == 2);
        CHECK(blocks[0].data() == whole[0].data());
        CHECK_FALSE(lies_in(blocks[1], whole[1]));
    }
    SUBCASE("with another step the octets are a copy") {
        const bytes part = slice(none, none, -1);
        REQUIRE(part.size() == octets.size());
        for (const std::string_view piece : blocks_of(part)) {
            CHECK_FALSE(lies_in(piece, whole[0]));
            CHECK_FALSE(lies_in(piece, whole[1]));
        }
    }
}

TEST_CASE("a bytes slice uses the capacity of a partially filled flat block (hgl-compiler#2823)") {
    constexpr std::size_t live = 128;
    // Appending to an empty value requests twice the live length. Abseil rounds
    // this small allocation up by fewer than eight octets, so its eighth is 32.
    constexpr std::size_t cutoff = (2 * live) / 8;
    const std::string octets(live, 'x');
    bytes data;
    data += bytes{std::string_view{octets}};
    const auto whole = blocks_of(data);
    REQUIRE(whole.size() == 1);
    REQUIRE(whole[0].size() == live);

    const bytes eighth = data.slice(0, cutoff);
    const bytes more = data.slice(0, cutoff + 1);
    const auto copied = blocks_of(eighth);
    const auto shared = blocks_of(more);
    REQUIRE(copied.size() == 1);
    REQUIRE(shared.size() == 1);
    CHECK(copied[0] == whole[0].substr(0, cutoff));
    CHECK(shared[0] == whole[0].substr(0, cutoff + 1));
    CHECK(copied[0].data() != whole[0].data());
    CHECK(shared[0].data() == whole[0].data());
}

TEST_CASE("ClosedEnds has core's members in core's order (TYPE-7)") {
    constexpr auto names = hgl_enum(ClosedEnds::begin);
    CHECK(names.type == "core::ClosedEnds");
    // Generated code gives the number of a member as core counts them.
    CHECK(static_cast<int>(ClosedEnds::begin) == 0);
    CHECK(static_cast<int>(ClosedEnds::end) == 1);
    CHECK(static_cast<int>(ClosedEnds::both) == 2);
    CHECK(static_cast<int>(ClosedEnds::neither) == 3);
}

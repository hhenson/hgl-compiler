// Unit tests of `bytes` (bytes.h, TYPE-1, hgl-compiler#2823): that equal octets are one value however they are cut into
// blocks, what its copies and parts share, and how hgraph holds, writes and reads one.
#include "case_numbers.h"
#include "operand_rows.h"

#include <hglrt/collections.h>
#include <hglrt/hglrt.h>

#include <doctest/doctest.h>
#include <hgraph/runtime/checkpoint_codec.h>
#include <hgraph/types/primitive_types.h>
#include <hgraph/types/time_series/ts_data/checkpoint.h>
#include <hgraph/types/time_series/ts_data/storage.h>
#include <hgraph/types/time_series/ts_output.h>
#include <hgraph/types/value/binary_codec.h>
#include <hgraph/types/value/value.h>
#include <hgraph/types/value/value_builder.h>

#include <algorithm>
#include <bit>
#include <compare>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <initializer_list>
#include <memory>
#include <optional>
#include <sstream>
#include <string>
#include <string_view>
#include <thread>
#include <tuple>
#include <utility>
#include <vector>

namespace {

using hglrt::bytes;
using hglrt_test::number_in;

/// The same operands and expectations as in hgl_value_rules.
constexpr const char* shared_cases =
#include "bytes_cases.inc"
    ;

std::string decode_hex(std::string_view word) {
    if (word == "-") {
        return {};
    }
    REQUIRE(word.size() % 2 == 0);
    std::string data;
    for (std::size_t at = 0; at < word.size(); at += 2) {
        data.push_back(static_cast<char>(number_in<unsigned>(word.substr(at, 2), 16)));
    }
    return data;
}

void check_order(hglrt::CmpResult order, bool equal, const std::string& expected) {
    using hglrt::CmpResult;
    const auto named = order == CmpResult::less         ? "less"
                       : order == CmpResult::greater    ? "greater"
                       : order == CmpResult::equivalent ? "equivalent"
                                                        : "unordered";
    CHECK(named == expected);
    CHECK(equal == (expected == "equivalent"));
}

void check_shared_case(const std::vector<std::string>& row) {
    using namespace hglrt;
    const auto& op = row.front();
    const std::size_t fields = op == "bytes_of_int"      ? 5
                               : op == "int_in_bytes"   ? 4
                               : op.ends_with("_add")   ? 4
                               : op.ends_with("_cmp")   ? 4
                               : op == "str_mul"        ? 4
                                                        : 3;
    REQUIRE(row.size() == fields);
    const auto& value = row.at(1);
    const auto& expected = row.back();
    const auto read_bytes = [&] { return bytes{decode_hex(value)}; };
    try {
        if (op == "str_len") {
            CHECK(len_str(decode_hex(value)) == number_in<i64>(expected));
        } else if (op == "bytes_len") {
            CHECK(len_bytes(read_bytes()) == number_in<i64>(expected));
        } else if (op == "str_add") {
            CHECK(add__str_str(decode_hex(value), decode_hex(row.at(2))) == decode_hex(expected));
        } else if (op == "bytes_add") {
            CHECK(add__bytes_bytes(read_bytes(), bytes{decode_hex(row.at(2))}).text() == decode_hex(expected));
        } else if (op == "str_mul") {
            const auto found = mul__str_i64(decode_hex(value), number_in<i64>(row.at(2)));
            CHECK(found == decode_hex(expected));
        } else if (op == "str_cmp") {
            const auto left = decode_hex(value);
            const auto right = decode_hex(row.at(2));
            check_order(compare__T_T(left, right), eq__T_T(left, right), expected);
        } else if (op == "bytes_cmp") {
            const auto left = read_bytes();
            const auto right = bytes{decode_hex(row.at(2))};
            check_order(compare__bytes_bytes(left, right), eq__T_T(left, right), expected);
        } else if (op == "i64_str") {
            CHECK(convert_i64<str>(number_in<i64>(value)) == expected);
        } else if (op == "f64_str") {
            CHECK(convert_f64<str>(std::bit_cast<f64>(number_in<std::uint64_t>(value, 16))) == expected);
        } else if (op == "bool_str") {
            CHECK(convert_bool<str>(value == "true") == expected);
        } else if (op == "encode") {
            CHECK(convert_str<bytes>(decode_hex(value)).text() == decode_hex(expected));
        } else if (op == "decode_error") {
            const auto found = convert_bytes<str, InvalidPolicy::error>(read_bytes());
            if (expected == "convert.invalid") {
                REQUIRE_FALSE(found.has_value());
                CHECK(found.error().code == expected);
            } else {
                REQUIRE(found.has_value());
                CHECK(*found == decode_hex(expected));
            }
        } else if (op == "decode_fail") {
            const auto found = convert_bytes<str, InvalidPolicy::fail>(read_bytes());
            CHECK(found == decode_hex(expected));
        } else if (op == "contiguous") {
            const auto found = fn_contiguous(read_bytes());
            CHECK(found.is_contiguous());
            CHECK(found.text() == decode_hex(expected));
        } else if (op == "int_in_bytes" || op == "bytes_of_int") {
            const auto& mode = row.at(op == "int_in_bytes" ? 2 : 3);
            const auto order = mode.front() == 'b' ? ByteOrder::big : ByteOrder::little;
            const bool signed_value = mode.back() == 's';
            const auto check = [&](const auto& found, const auto& parse) {
                if (expected == "convert.invalid") {
                    REQUIRE_FALSE(found.has_value());
                    CHECK(found.error().code == expected);
                } else {
                    REQUIRE(found.has_value());
                    CHECK(*found == parse(expected));
                }
            };
            if (op == "int_in_bytes") {
                check(fn_int_in_bytes(read_bytes(), order, signed_value),
                      [](const auto& word) { return number_in<i64>(word); });
            } else {
                check(fn_bytes_of_int(number_in<i64>(value), number_in<i64>(row.at(2)), order, signed_value),
                      [](const auto& word) { return bytes{decode_hex(word)}; });
            }
        } else {
            FAIL("unknown operand case " << op);
        }
    } catch (const Failure& failure) {
        // OPS-1 and the .fail policy of OPS-8 are the escaping rows.
        REQUIRE((op == "str_mul" || op == "decode_fail"));
        CHECK(failure.error().code == expected);
    }
}

std::vector<std::string_view> blocks_of(const bytes& value) {
    std::vector<std::string_view> blocks;
    value.each_block([&](std::string_view block) { blocks.push_back(block); });
    return blocks;
}

/// Octets of every value, `size` of them.
std::string octets(std::size_t size) {
    std::string text(size, '\0');
    for (std::size_t at = 0; at < size; ++at) {
        text[at] = static_cast<char>(at * 131 + at / 251);
    }
    return text;
}

/// `text` in blocks that end at `cuts`, in ascending order, and at its end. Pieces of more than 510 octets, which
/// `append` shares and does not copy into the block before.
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

/// What hgraph's codec writes of `value`.
std::string stored(const hgraph::Value& value) {
    std::string out;
    hgraph::bind_binary_converter(value.schema()).write(value.view(), out);
    return out;
}

/// The value of `schema` that `text` holds.
hgraph::Value read_back(const hgraph::ValueTypeMetaData* schema, const std::string& text) {
    hgraph::BinaryReader in{std::string_view{text}};
    return hgraph::bind_binary_converter(schema).read(in);
}

/// An abstract struct with one field, as the compiler writes one, and a struct that inherits from it.
struct Note {
    bytes data;
    friend bool operator==(const Note&, const Note&) = default;
};
class Message {
  public:
    struct of_ : hglrt::held_value {
        [[nodiscard]] virtual const bytes& data() const = 0;
    };
    template <class S>
    struct as_ final : hglrt::held_as<of_, S> {
        using hglrt::held_as<of_, S>::held_as;
        [[nodiscard]] const bytes& data() const override { return this->held_.data; }
        [[nodiscard]] std::shared_ptr<hglrt::held_value> copy_() const override {
            return std::make_shared<as_>(this->held_);
        }
    };

    Message() = default;
    explicit Message(Note value) : held_{std::make_shared<as_<Note>>(std::move(value))} {}
    [[nodiscard]] const bytes& data() const { return held_->data(); }

    hglrt::shared_held<of_> held_;
};

std::size_t octets_read = 0;
void count_octets(std::string_view block) { octets_read += block.size(); }

} // namespace

TEST_CASE("shared text and byte operands (COLL-1, TYPE-1, TYPE-24, OPS-1 to OPS-3, OPS-6 to OPS-8, OPS-12, OPS-16)") {
    std::istringstream lines{shared_cases};
    const auto rows = hglrt::testing::for_operand_rows(lines, check_shared_case);
    CHECK(rows > 0);
}

template <>
struct hglrt::fields<Note> {
    static constexpr auto members = std::tuple{&Note::data};
};
template <>
struct hglrt::parents<Note> {
    using type = std::tuple<Message>;
};
template <>
struct std::hash<Note> {
    std::size_t operator()(const Note& note) const { return hglrt::hash_of(note.data); }
};

TEST_CASE("several threads may be the first to ask for the schema of bytes") {
    // Alone in a process, as with doctest's -tc, this is the first use. hgraph's library makes its registry here, as a
    // thread sanitizer does not see how it is made.
    (void)hgraph::TypeRegistry::instance();
    std::vector<const hgraph::ValueTypeMetaData*> found(4);
    {
        std::vector<std::jthread> threads;
        for (auto& each : found) {
            threads.emplace_back([&each] { each = hgraph::scalar_descriptor<bytes>::value_meta(); });
        }
    }
    for (const auto* each : found) {
        CHECK(each == found.front());
        CHECK_NOTHROW((void)hgraph::bind_binary_converter(each));
    }
}

TEST_CASE("each block is given to a function as to an object") {
    const bytes value = cut_at(octets(3'000), {1'000, 2'000});
    octets_read = 0;
    value.each_block(count_octets);
    value.each_block(&count_octets);
    CHECK(octets_read == 6'000);
}

TEST_CASE("bytes take octets of any length in one block, and give them back") {
    CHECK(bytes{}.empty());
    CHECK(bytes{} == bytes{""});
    CHECK(blocks_of(bytes{}).empty());
    for (const std::size_t size : {1, 15, 16, 2048, 2049, 5000, 100'000}) {
        CAPTURE(size);
        const std::string text = octets(size);
        const bytes copied{text};
        const bytes moved{std::string{text}};
        CHECK(copied.size() == size);
        CHECK(copied.one_block() == std::optional<std::string_view>{text});
        CHECK(moved.one_block() == std::optional<std::string_view>{text});
        CHECK(copied.text() == text);
    }
    // Each size about that of Abseil's own blocks, past which it would cut the octets (TYPE-24).
    for (std::size_t size = 4'000; size <= 4'100; ++size) {
        CAPTURE(size);
        const std::string text = octets(size);
        CHECK(bytes{text}.one_block() == std::optional<std::string_view>{text});
        CHECK(bytes{std::string{text}}.one_block() == std::optional<std::string_view>{text});
    }
    // A long text that is given away is not copied, and one with much room left is.
    std::string text = octets(10'000);
    const char* const memory = text.data();
    CHECK(bytes{std::move(text)}.one_block()->data() == memory);
    std::string roomy = octets(10'000);
    roomy.reserve(1'000'000);
    const char* const room = roomy.data();
    CHECK(bytes{std::move(roomy)}.one_block()->data() != room);
}

TEST_CASE("equal octets are one value however they are cut (TYPE-1, OPS-2)") {
    const std::string text = octets(20'000);
    const bytes whole{text};
    std::string later = text;
    later[15'000] = static_cast<char>(later[15'000] ^ 1);
    const std::vector<bytes> cuts{
        cut_at(text, {10'000}),
        cut_at(text, {600, 1'201, 1'803, 2'406, 3'010}),
        cut_at(text, {4'097, 19'001}),
        cut_at(text, {5'003, 10'007, 15'011}),
    };
    CHECK(whole.one_block().has_value());
    for (const bytes& cut : cuts) {
        CHECK(blocks_of(cut).size() > 1);
        CHECK_FALSE(cut.one_block().has_value());
        CHECK(cut == whole);
        CHECK((cut <=> whole) == std::strong_ordering::equal);
        CHECK(hglrt::compare__bytes_bytes(cut, whole) == hglrt::CmpResult::equivalent);
        CHECK(std::hash<bytes>{}(cut) == std::hash<bytes>{}(whole));
        CHECK(cut.text() == text);
        CHECK(cut != bytes{later});
        CHECK((cut < bytes{later}) == (whole < bytes{later}));
        CHECK(cut.hash() != bytes{later}.hash());

        hglrt::set<bytes> members;
        members.insert(whole);
        members.insert(cut);
        CHECK(members.size() == 1);
        const hglrt::dict<bytes, hglrt::i64> held{{whole, 7}};
        CHECK(hglrt::entry_at(held, cut) == 7);
    }
    // Every cut of a short value, whose pieces the hash puts together.
    const std::string word = octets(1'200);
    for (std::size_t at = 520; at < 540; ++at) {
        CHECK(cut_at(word, {at}).hash() == bytes{word}.hash());
    }
}

TEST_CASE("the hash of bytes is the same in every run, and tells lengths apart") {
    // Written down: a hash with a seed of the run's own would differ from it.
    CHECK(bytes{}.hash() == 7531954027938863254ULL);
    CHECK(bytes{"same in every run"}.hash() == 1203334253750541541ULL);
    CHECK(bytes{std::string_view{"\0", 1}}.hash() != bytes{}.hash());
    CHECK(bytes{std::string_view{"a\0", 2}}.hash() != bytes{"a"}.hash());
    CHECK(bytes{std::string_view{"abcdefgh\0", 9}}.hash() != bytes{"abcdefgh"}.hash());
}

TEST_CASE("a copy shares the blocks, and a change of one leaves the other") {
    const std::string text = octets(50'000);
    bytes first{text};
    const bytes copy = first;
    CHECK(copy.one_block()->data() == first.one_block()->data());
    first.append(bytes{"more"});
    CHECK(copy == bytes{text});
    CHECK(first == bytes{text + "more"});
    // A value put after itself.
    first = copy;
    first.append(first);
    CHECK(first == bytes{text + text});
    CHECK(blocks_of(first).front().data() == blocks_of(first).back().data());
    // Assigned to itself, and moved from.
    bytes& same = first;
    first = same;
    CHECK(first.size() == 2 * text.size());
    const bytes moved = std::move(first);
    CHECK(moved == bytes{text + text});
}

TEST_CASE("a part shares its blocks, and an end of an eighth or less is copied") {
    const std::string text = octets(80'000);
    const bytes block{text};
    const char* const memory = block.one_block()->data();
    CHECK(block.slice(100, 60'000).one_block()->data() == memory + 100);
    const bytes small = block.slice(100, 100 + 9'000);
    CHECK(small.one_block()->data() != memory + 100);
    CHECK(small == bytes{std::string_view{text}.substr(100, 9'000)});

    bytes chain = block;
    chain.append(block);
    chain.append(block);
    const bytes middle = chain.slice(79'000, 161'000);
    const std::vector<std::string_view> blocks = blocks_of(middle);
    REQUIRE(blocks.size() == 3);
    CHECK(blocks[0].data() != memory + 79'000);
    CHECK(blocks[1].data() == memory);
    CHECK(blocks[2].data() != memory);
    CHECK(middle.text() == (text + text + text).substr(79'000, 82'000));

    CHECK(block.slice(5, 5).empty());
    CHECK(block.slice(9, 5).empty());
    CHECK(block.slice(79'999, 1'000'000) == bytes{std::string_view{text}.substr(79'999)});
    CHECK(block.slice(1'000'000, 2'000'000).empty());
    CHECK(chain.slice(0, chain.size()) == chain);
}

TEST_CASE("a value in many blocks is in one block after contiguous (TYPE-24, OPS-16)") {
    CHECK(bytes{}.is_contiguous());
    CHECK(hglrt::fn_contiguous(bytes{}).is_contiguous());
    for (const std::size_t size : {1'200, 4'000, 20'000}) {
        CAPTURE(size);
        const std::string text = octets(size);
        const bytes cut = cut_at(text, {600});
        CHECK_FALSE(cut.is_contiguous());
        const bytes one = hglrt::fn_contiguous(cut);
        CHECK(one.is_contiguous());
        CHECK(one == cut);
        CHECK(one.text() == text);
        // One block already: nothing is copied.
        CHECK(hglrt::fn_contiguous(one).one_block()->data() == one.one_block()->data());
    }
}

TEST_CASE("the sum of two bytes shares the blocks of both (OPS-1)") {
    const std::string text = octets(20'000);
    const bytes first{std::string_view{text}.substr(0, 12'000)};
    const bytes second{std::string_view{text}.substr(12'000)};
    const bytes sum = first + second;
    CHECK(sum == bytes{text});
    const std::vector<std::string_view> blocks = blocks_of(sum);
    REQUIRE(blocks.size() == 2);
    CHECK(blocks[0].data() == first.one_block()->data());
    CHECK(blocks[1].data() == second.one_block()->data());
    CHECK((first + bytes{}).one_block()->data() == first.one_block()->data());
    CHECK((bytes{} + first).one_block()->data() == first.one_block()->data());
    // A short one is copied, with no more room than it needs.
    const bytes ended = first + bytes{"end"};
    CHECK(blocks_of(ended).size() == 2);
    CHECK(ended.memory() < first.memory() + 1'000);
    CHECK((bytes{"PI"} + bytes{"NG"}).is_contiguous());
}

TEST_CASE("octets that come a few at a time fill blocks, and cost no more than their own number (TYPE-1, EXPR-3)") {
    const std::string piece = octets(10);
    std::string text;
    bytes value;
    for (int count = 0; count < 100'000; ++count) {
        value += bytes{piece};
        text += piece;
    }
    CHECK(value.size() == 1'000'000);
    CHECK(value == bytes{text});
    CHECK(blocks_of(value).size() < 300);
    CHECK(value.memory() < 1'200'000);
}

TEST_CASE("a value given on after each piece makes no chain of small blocks") {
    const std::string piece = octets(10);
    std::string text;
    bytes value;
    bytes given;
    for (int count = 0; count < 100'000; ++count) {
        value += bytes{piece};
        text += piece;
        // As a node does that returns its `state`: what it gave before is held until then.
        given = value;
    }
    CHECK(given == bytes{text});
    CHECK(blocks_of(value).size() < 2'500);
    CHECK(value.memory() < 4'000'000);
}

TEST_CASE("what was taken of a variable before is as it was (TYPE-1)") {
    // The sizes cross the end of an inline value, of a short one and of a block.
    for (const std::size_t step : {1, 7, 100, 510, 511, 700, 5'000}) {
        CAPTURE(step);
        const std::string text = octets(step * 40);
        bytes value;
        std::vector<bytes> taken;
        for (std::size_t at = 0; at < text.size(); at += step) {
            taken.push_back(value);
            value.append(bytes{std::string_view{text}.substr(at, step)});
        }
        CHECK(value == bytes{text});
        bool same = true;
        for (std::size_t count = 0; count < taken.size(); ++count) {
            same = same && taken[count].text() == text.substr(0, count * step);
        }
        CHECK(same);
        // A copy that is written to leaves the variable as it is.
        bytes copy = value;
        copy.append(bytes{"more"});
        value.append(bytes{"less"});
        CHECK(copy == bytes{text + "more"});
        CHECK(value == bytes{text + "less"});
    }
}

TEST_CASE("a variable is put after itself, and after one that is written to") {
    for (const std::size_t size : {3, 300, 600, 9'000}) {
        CAPTURE(size);
        const std::string text = octets(size);
        bytes value;
        value.append(bytes{std::string_view{text}.substr(0, 1)});
        value.append(bytes{std::string_view{text}.substr(1)});
        value += value;
        CHECK(value == bytes{text + text});
        bytes other{"start"};
        other += value;
        value += bytes{"!"};
        other += bytes{"?"};
        CHECK(value == bytes{text + text + "!"});
        CHECK(other == bytes{"start" + text + text + "?"});
        const bytes moved = std::move(value);
        CHECK(moved == bytes{text + text + "!"});
    }
}

TEST_CASE("a short value takes no whole block of memory (hgl-compiler#2824)") {
    std::vector<bytes> states(100'000);
    for (bytes& state : states) {
        state += bytes{"01234"};
        state += bytes{"56789"};
    }
    std::size_t memory = 0;
    for (const bytes& state : states) {
        memory += state.memory();
    }
    CHECK(memory <= 100'000 * 64);
    // It grows with what it holds.
    bytes value;
    while (value.size() < 500) {
        value += bytes{"0123456789"};
        CHECK(value.is_contiguous());
        CHECK(value.memory() <= 3 * value.size() + 128);
    }
}

TEST_CASE("a nullable that holds bytes is written to where it is, once the value is there (EXPR-18, ERR-12)") {
    std::optional<bytes> data = bytes{"a"};
    hglrt::non_null_place(data) += bytes{"b"};
    CHECK(data == bytes{"ab"});
    hglrt::non_null_place(data) += [&] {
        data = bytes{"c"};
        return bytes{"d"};
    }();
    CHECK(data == bytes{"cd"});
    try {
        hglrt::non_null_place(data) += [&] {
            data = std::nullopt;
            return bytes{"d"};
        }();
        FAIL("expected value.null");
    } catch (const hglrt::Failure& failure) {
        CHECK(failure.error().code == hglrt::codes::null_read);
    }
}

TEST_CASE("a bytes that a constant is or holds is in one block (TYPE-24, conditions 3 and 5)") {
    const std::string text = octets(12'000);
    const bytes half{std::string_view{text}.substr(0, 6'000)};
    const bytes rest{std::string_view{text}.substr(6'000)};
    CHECK_FALSE((half + rest).is_contiguous());
    // Those made on the way too, and what is read of them.
    CHECK(hglrt::constant_value<bool>([&] { return (half + rest).is_contiguous(); }));
    const bytes constant = hglrt::constant_value<bytes>([&] { return half + rest; });
    CHECK(constant.one_block().has_value());
    CHECK(constant == bytes{text});
    using parts = std::tuple<hglrt::list<bytes>, std::optional<bytes>, hglrt::dict<bytes, bytes>, hglrt::any>;
    const parts held = hglrt::constant_value<parts>([&] {
        const bytes sum = half + rest;
        return parts{{sum, half}, sum, {{sum, sum}}, hglrt::any{sum}};
    });
    CHECK(std::get<0>(held)[0].one_block().has_value());
    CHECK(std::get<1>(held)->one_block().has_value());
    CHECK(std::get<2>(held).begin()->first.one_block().has_value());
    CHECK(std::get<2>(held).begin()->second.one_block().has_value());
    CHECK(std::get<3>(held).get_if<bytes>()->one_block().has_value());
    // An abstract struct shares what it holds with its copies, but for the one that is kept.
    const Message message{Note{half + rest}};
    CHECK_FALSE(message.data().is_contiguous());
    CHECK(&Message{message}.data() == &message.data());
    CHECK(hglrt::constant_value<Message>([&] { return message; }).data().one_block().has_value());
    CHECK_FALSE(message.data().is_contiguous());
    CHECK(hglrt::constant_value<Message>([] { return Message{}; }).held_ == nullptr);
    Message assigned;
    assigned = message;
    CHECK(&assigned.data() == &message.data());
    {
        const hglrt::detail::constant_scope kept{hglrt::detail::constant_stage::kept};
        assigned = message;
        CHECK(assigned.data().one_block().has_value());
        const Message empty;
        assigned = empty;
        CHECK(assigned.held_ == nullptr);
    }
    // One constant that reads another, and one whose expression fails, leave the thread as it was.
    CHECK(hglrt::constant_value<bool>([&] {
        const bytes inner = hglrt::constant_value<bytes>([&] { return half + rest; });
        return inner.is_contiguous() && (half + inner).is_contiguous();
    }));
    CHECK_THROWS((void)hglrt::constant_value<bool>([]() -> bool { throw 1; }));
    CHECK_FALSE((half + rest).is_contiguous());
    bool elsewhere = true;
    (void)hglrt::constant_value<bool>([&] {
        std::jthread{[&] { elsewhere = (half + rest).is_contiguous(); }}.join();
        return true;
    });
    CHECK_FALSE(elsewhere);
}

TEST_CASE("the last reader of bytes may be on another thread") {
    const std::string text = octets(30'000);
    for (int round = 0; round < 50; ++round) {
        bytes value = cut_at(text, {7'000, 21'000});
        std::vector<std::size_t> sizes(4);
        std::vector<std::thread> readers;
        for (std::size_t& size : sizes) {
            readers.emplace_back([held = value, &size]() mutable {
                const bytes part = held.slice(6'000, 29'000);
                held = bytes{};
                part.each_block([&](std::string_view block) { size += block.size(); });
            });
        }
        value = bytes{};
        for (std::thread& reader : readers) {
            reader.join();
        }
        CHECK(std::ranges::all_of(sizes, [](std::size_t size) { return size == 23'000; }));
    }
}

TEST_CASE("bytes in several blocks convert and print as in one (OPS-6, OPS-7)") {
    // A character of two octets, cut by the end of a block.
    std::string text;
    while (text.size() < 1'400) {
        text += "\u00e9";
    }
    const bytes cut = cut_at(text, {701});
    REQUIRE(blocks_of(cut).size() == 2);
    CHECK(hglrt::convert_bytes<hglrt::str, hglrt::InvalidPolicy::fail>(cut) == text);
    CHECK(hglrt::convert_bytes<hglrt::str>(cut.slice(0, 701)).error().code == "convert.invalid");
    CHECK(hglrt::detail::scalar_text(cut) == hglrt::detail::scalar_text(bytes{text}));
    std::ostringstream ours;
    std::ostringstream theirs;
    ours << cut;
    theirs << hgraph::Bytes{text};
    CHECK(ours.str() == theirs.str());
}

TEST_CASE("hgraph takes bytes as a scalar of its own, a key among them") {
    // What wires a graph asks for the schema of each of its types first, which registers it.
    const auto* meta = hgraph::scalar_descriptor<bytes>::value_meta();
    const std::string text = octets(3'000);
    const hgraph::Value whole{bytes{text}};
    const hgraph::Value cut{cut_at(text, {1'000, 2'000})};
    CHECK(whole.schema() == meta);
    CHECK(whole.schema() != hgraph::scalar_descriptor<hgraph::Bytes>::value_meta());
    CHECK(whole.schema()->is_hashable());
    CHECK(whole.schema()->is_equatable());
    CHECK(whole.schema()->is_comparable());
    CHECK(whole.view().equals(cut.view()));
    CHECK(whole.view().hash() == cut.view().hash());
    CHECK(cut.view().checked_as<bytes>() == bytes{text});
}

TEST_CASE("the octets that hgraph stores are those of its own Bytes, in either direction (hgl-compiler#2823)") {
    auto& types = hgraph::TypeRegistry::instance();
    const auto* ours = hgraph::scalar_descriptor<bytes>::value_meta();
    const auto* theirs = hgraph::scalar_descriptor<hgraph::Bytes>::value_meta();
    for (const std::size_t size : {0, 1, 127, 128, 3'000, 70'000}) {
        CAPTURE(size);
        const std::string text = octets(size);
        const hgraph::Value before{hgraph::Bytes{text}};
        const hgraph::Value now{size < 3'000 ? bytes{text} : cut_at(text, {1'000, 2'000})};
        CHECK(stored(now) == stored(before));
        // One written before `bytes` was a type of this library.
        const hgraph::Value read = read_back(ours, stored(before));
        CHECK(read.view().checked_as<bytes>() == bytes{text});
        CHECK(read.view().checked_as<bytes>().one_block().has_value());
        CHECK(read_back(theirs, stored(now)).view().checked_as<hgraph::Bytes>().data == text);
    }
    // In a list, a set and a dictionary.
    hgraph::ListBuilder list{types.scalar_type<bytes>()};
    hgraph::ListBuilder listed{types.scalar_type<hgraph::Bytes>()};
    hgraph::MapBuilder map{types.scalar_type<bytes>(), types.scalar_type<bytes>()};
    hgraph::MapBuilder mapped{types.scalar_type<hgraph::Bytes>(), types.scalar_type<hgraph::Bytes>()};
    for (const std::string text : {"first", "second"}) {
        list.push_back(bytes{text});
        listed.push_back(hgraph::Bytes{text});
    }
    map.set_item(hgraph::Value{bytes{"key"}}.view(), hgraph::Value{bytes{"value"}}.view());
    mapped.set_item(hgraph::Value{hgraph::Bytes{"key"}}.view(), hgraph::Value{hgraph::Bytes{"value"}}.view());
    const hgraph::Value ours_listed = list.build();
    const hgraph::Value ours_mapped = map.build();
    const std::string before_listed = stored(listed.build());
    const std::string before_mapped = stored(mapped.build());
    CHECK(stored(ours_listed) == before_listed);
    CHECK(stored(ours_mapped) == before_mapped);
    CHECK(read_back(ours_listed.schema(), before_listed).view().equals(ours_listed.view()));
    CHECK(read_back(ours_mapped.schema(), before_mapped).view().equals(ours_mapped.view()));
}

TEST_CASE("a checkpoint and a window of bytes are written and read back") {
    auto& types = hgraph::TypeRegistry::instance();
    const auto* meta = hgraph::scalar_descriptor<bytes>::value_meta();
    const std::string text = octets(3'000);

    hgraph::TSCheckpointImage image;
    image.schema = types.ts(meta);
    image.last_modified_time = hgraph::MIN_ST;
    image.payload = hgraph::Value{cut_at(text, {1'000, 2'000})};
    hgraph::NodeCheckpointImage node;
    node.output = image;
    hgraph::ComponentCheckpoint checkpoint;
    checkpoint.component_id = "component";
    checkpoint.graph_signature = "signature";
    checkpoint.cut = hgraph::MIN_ST + hgraph::MIN_TD * 5;
    checkpoint.completed_until = hgraph::MIN_ST + hgraph::MIN_TD * 6;
    checkpoint.graph.nodes.push_back(node);
    std::string written;
    hgraph::encode_component_checkpoint(checkpoint, written);
    const auto back = hgraph::decode_component_checkpoint(written);
    CHECK(back.graph.nodes.at(0).output->payload.view().checked_as<bytes>() == bytes{text});

    const auto* window = types.tsw(meta, 3, 1);
    hgraph::TSOutput first{window};
    hgraph::TSOutput second{window};
    auto taking = first.data_view();
    for (int at = 0; at < 5; ++at) {
        const hgraph::Value arrival{bytes{std::string(600, static_cast<char>('a' + at))}};
        taking.as_window().begin_mutation(hgraph::MIN_ST + hgraph::MIN_TD * at).push(arrival.view());
    }
    hgraph::restore_ts_checkpoint(second.data_view(), hgraph::capture_ts_checkpoint(first.data_view()));
    CHECK(second.data_view().value().equals(first.data_view().value()));
}

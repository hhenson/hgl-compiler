// Unit tests of `bytes` (bytes.h, TYPE-1, hgl-compiler#2823): that equal octets are one value however they are cut into
// blocks, what its copies and parts share, and how hgraph holds, writes and reads one.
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
#include <compare>
#include <cstddef>
#include <functional>
#include <initializer_list>
#include <optional>
#include <sstream>
#include <string>
#include <string_view>
#include <thread>
#include <utility>
#include <vector>

namespace {

using hglrt::bytes;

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

/// `text` in blocks that end at `cuts`, in ascending order, and at its end. Pieces of more than 511 octets, which
/// Abseil's Cord shares and does not copy into the block before.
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

std::size_t octets_read = 0;
void count_octets(std::string_view block) { octets_read += block.size(); }

} // namespace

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

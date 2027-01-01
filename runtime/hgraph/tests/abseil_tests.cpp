// Abseil's Cord as this library compiles it (third_party/abseil, hgl-compiler#2823), under the library's own
// standard, warnings and sanitizers. `bytes`, which is over it, has its own tests (bytes_tests.cpp).
#include <absl/strings/cord.h>
#include <absl/strings/cord_buffer.h>

#include <hglrt/bytes.h>

#include <algorithm>
#include <cstddef>
#include <cstring>
#include <doctest/doctest.h>
#include <mutex>
#include <string>
#include <string_view>
#include <thread>
#include <utility>
#include <vector>

namespace {

constexpr std::size_t block_size = 8192;

/// The thread that gave back each block, in order. `threads` is read only while no other thread can record.
struct releases {
    std::mutex guard;
    std::vector<std::thread::id> threads;

    void record() {
        const std::lock_guard lock{guard};
        threads.push_back(std::this_thread::get_id());
    }
};

/// A chain of `blocks` blocks of memory of its own, with its octets in `flat`. `given_back` records each
/// block that is given back.
absl::Cord chain_of(std::size_t blocks, std::string& flat, releases& given_back) {
    absl::Cord chain;
    for (std::size_t block = 0; block < blocks; ++block) {
        char* memory = new char[block_size];
        std::memset(memory, static_cast<int>('a' + block % 26), block_size);
        flat.append(memory, block_size);
        chain.Append(absl::MakeCordFromExternal(std::string_view{memory, block_size}, [memory, &given_back] {
            delete[] memory;
            given_back.record();
        }));
    }
    return chain;
}

} // namespace

TEST_CASE("a cord joins, cuts and compares blocks, and gives them back on the last reader's thread") {
    for (const std::size_t blocks : {std::size_t{0}, std::size_t{1}, std::size_t{7}, std::size_t{200}}) {
        CAPTURE(blocks);
        releases given_back;
        std::string flat;
        absl::Cord chain = chain_of(blocks, flat, given_back);
        CHECK(chain.size() == flat.size());
        CHECK(chain == flat);
        CHECK(chain.TryFlat().has_value() == (blocks < 2));
        {
            // A chain sorts before a longer one that begins with it and shares its blocks.
            absl::Cord longer = chain;
            longer.Append("a");
            CHECK(chain.Compare(longer) < 0);
            CHECK(longer.Compare(chain) > 0);
        }
        {
            // The part shares blocks with the chain: it ends here, so the reader is the last to hold them.
            const std::size_t cut = flat.size() / 3;
            const absl::Cord part = chain.Subcord(cut, flat.size() - cut);
            CHECK(part == std::string_view{flat}.substr(cut));
        }
        CHECK(given_back.threads.empty());
        bool same = false;
        std::thread reader{[held = std::move(chain), &flat, &same]() mutable {
            // A local of the call, so that the blocks are given back on this thread before it ends.
            const absl::Cord last{std::move(held)};
            std::string read;
            for (const std::string_view piece : last.Chunks()) {
                read += piece;
            }
            same = read == flat;
        }};
        const std::thread::id reader_id = reader.get_id();
        reader.join();
        CHECK(same);
        CHECK(given_back.threads.size() == blocks);
        CHECK(std::ranges::all_of(given_back.threads, [&](std::thread::id id) { return id == reader_id; }));
    }
}

TEST_CASE("bytes copy a text that is given away where Abseil gives the copy one block, and keep a longer one") {
    constexpr std::size_t most = absl::CordBuffer::kDefaultLimit;
    for (const std::size_t size : {most, most + 1}) {
        CAPTURE(size);
        std::string text(size, 'a');
        // No room is left over, for which a text of any length is copied.
        REQUIRE(text.capacity() < 2 * size);
        const char* const memory = text.data();
        const hglrt::bytes given{std::move(text)};
        REQUIRE(given.one_block().has_value());
        CHECK((given.one_block()->data() == memory) == (size > most));
    }
}

// Unit tests of the buffer pool (buffer_pool.h, core's CAP-9) and of the pools of a run (run_pools.h, the language's
// TIME-13, condition 3): what a pool keeps and gives back, a buffer as a `bytes`, `+=`, and which reads are of one pool.
#include "../src/buffer_pool.h"

#include <hglrt/hglrt.h>

#include <doctest/doctest.h>

#include <algorithm>
#include <atomic>
#include <cstddef>
#include <cstring>
#include <fstream>
#include <latch>
#include <limits>
#include <list>
#include <map>
#include <memory>
#include <mutex>
#include <optional>
#include <stdexcept>
#include <string>
#include <string_view>
#include <thread>
#include <utility>
#include <vector>

namespace {

using hglrt::BufferPool;
using hglrt::bytes;
using hglrt::open_buffer;
using hglrt::pool_settings;
using hglrt::run_pools;
using hglrt::detail::pool_memory;
using hglrt::detail::system_pieces;

/// An operating system that counts, and refuses what it is told to. A pool asks from any thread.
class counted_system final : public hglrt::detail::system_memory {
  public:
    char* map(std::size_t size) noexcept override {
        if (refuses_map) {
            return nullptr;
        }
        const std::lock_guard lock{mutex};
        ++maps;
        char* const memory = new char[size];
        held[memory] = size;
        return memory;
    }
    bool unmap(char* memory, std::size_t size) noexcept override {
        if (refuses_unmap) {
            return false;
        }
        const std::lock_guard lock{mutex};
        const auto found = held.find(memory);
        matched = matched && found != held.end() && found->second == size;
        held.erase(found);
        delete[] memory;
        return true;
    }
    void empty(char*, std::size_t) noexcept override { ++emptied; }

    std::mutex mutex;
    std::map<char*, std::size_t> held;
    std::size_t maps = 0;
    std::size_t emptied = 0;
    bool refuses_map = false;
    bool refuses_unmap = false;
    /// Whether all that came back was what was given.
    bool matched = true;
};

/// A pool over a `counted_system`. Declared before what holds its buffers, it is destroyed after them.
struct counted {
    counted_system system;
    system_pieces pieces{system};

    BufferPool pool(const pool_settings& settings) {
        return BufferPool{std::make_shared<pool_memory>(settings, pieces)};
    }
};

/// Buffers of 100 octets, of which the pool has 2 from its first use and keeps 4, and pieces of 3 above.
constexpr pool_settings small{.buffer_size = 100, .low_water_mark = 200, .high_water_mark = 400, .system_piece = 300};

/// A value that fills a buffer of `pool` with `each`.
bytes filled(const BufferPool& pool, char each) {
    open_buffer buffer = pool.take();
    std::memset(buffer.data(), each, buffer.capacity());
    const std::size_t size = buffer.capacity();
    return std::move(buffer).close(size);
}

void check_code(hgraph::Int buffer_size, hgraph::Int low, hgraph::Int high) {
    try {
        (void)hglrt::fn_make_buffer_pool(buffer_size, low, high);
        FAIL("expected numeric.out_of_range");
    } catch (const hglrt::Failure& failure) {
        CHECK(failure.error().code == hglrt::codes::out_of_range);
    }
}

} // namespace

TEST_CASE("a pool takes its low mark at its first use, keeps up to its high mark, and gives back what is above (CAP-9)") {
    counted with;
    const BufferPool pool = with.pool(small);
    CHECK(pool.buffer_size() == 100);
    CHECK(pool.used_bytes() == 0);
    CHECK(pool.kept_bytes() == 0);
    std::vector<open_buffer> taken;
    const std::vector<hgraph::Int> kept{200, 200, 300, 400, 400, 400, 400, 400};
    for (std::size_t count = 0; count < kept.size(); ++count) {
        taken.push_back(pool.take());
        CHECK(taken.back().capacity() == 100);
        std::memset(taken.back().data(), static_cast<int>('a' + count), 100);
        CHECK(pool.used_bytes() == static_cast<hgraph::Int>(100 * (count + 1)));
        CHECK(pool.kept_bytes() == kept[count]);
    }
    // Four above the high mark are in two pieces of three.
    CHECK(with.system.held.size() == 2);
    // No two share an octet.
    for (std::size_t count = 0; count < taken.size(); ++count) {
        const std::string_view held{taken[count].data(), 100};
        CHECK(std::ranges::all_of(held, [&](char each) { return each == static_cast<char>('a' + count); }));
    }
    taken.clear();
    CHECK(pool.used_bytes() == 0);
    CHECK(pool.kept_bytes() == 400);
    CHECK(with.system.held.empty());
    CHECK(with.system.matched);
    // What the pool keeps is used again before any is asked of the system.
    for (int count = 0; count < 4; ++count) {
        taken.push_back(pool.take());
    }
    CHECK(pool.kept_bytes() == 400);
    CHECK(with.system.maps == 2);
}

TEST_CASE("a piece goes back when its last buffer is free, and its free buffers are used first") {
    counted with;
    const BufferPool pool =
        with.pool({.buffer_size = 10, .low_water_mark = 0, .high_water_mark = 0, .system_piece = 1'300});
    std::vector<open_buffer> taken;
    for (int count = 0; count < 260; ++count) {
        taken.push_back(pool.take());
    }
    CHECK(with.system.held.size() == 2);
    CHECK(pool.kept_bytes() == 0);
    // Every second one goes back: no piece is free, and the next 130 take no other.
    std::vector<open_buffer> left;
    for (std::size_t at = 0; at < taken.size(); at += 2) {
        left.push_back(std::move(taken[at]));
    }
    taken.clear();
    CHECK(with.system.held.size() == 2);
    std::vector<char*> at;
    for (int count = 0; count < 130; ++count) {
        left.push_back(pool.take());
    }
    for (open_buffer& each : left) {
        at.push_back(each.data());
    }
    std::ranges::sort(at);
    CHECK(std::ranges::adjacent_find(at) == at.end());
    CHECK(with.system.maps == 2);
    left.clear();
    CHECK(with.system.held.empty());
}

TEST_CASE("marks that are no whole number of buffers, and a buffer larger than a mark or a piece") {
    counted with;
    // Two buffers hold the low mark, and the high mark has room for one.
    const BufferPool one =
        with.pool({.buffer_size = 100, .low_water_mark = 150, .high_water_mark = 199, .system_piece = 300});
    const BufferPool none =
        with.pool({.buffer_size = 1'000, .low_water_mark = 500, .high_water_mark = 999, .system_piece = 300});
    const open_buffer first = one.take();
    CHECK(one.kept_bytes() == 100);
    const open_buffer large = none.take();
    CHECK(none.kept_bytes() == 0);
    CHECK(none.used_bytes() == 1'000);
    REQUIRE(with.system.held.size() == 1);
    CHECK(with.system.held.begin()->second == 1'000);
}

TEST_CASE("a piece that the system refuses to take back is kept, used again, and offered again") {
    counted with;
    const BufferPool pool =
        with.pool({.buffer_size = 100, .low_water_mark = 0, .high_water_mark = 0, .system_piece = 100});
    std::list<open_buffer> taken;
    for (int count = 0; count < 5; ++count) {
        taken.push_back(pool.take());
    }
    with.system.refuses_unmap = true;
    taken.pop_back();
    taken.pop_back();
    taken.pop_back();
    CHECK(with.pieces.refused() == 3);
    CHECK(with.system.emptied == 3);
    CHECK(pool.used_bytes() == 200);
    // The next one that is needed is one of these, for another pool too.
    const BufferPool other =
        with.pool({.buffer_size = 50, .low_water_mark = 0, .high_water_mark = 0, .system_piece = 100});
    taken.push_back(pool.take());
    taken.push_back(other.take());
    CHECK(with.system.maps == 5);
    CHECK(with.pieces.refused() == 1);
    // Once the system takes one, it is offered the others.
    with.system.refuses_unmap = false;
    taken.clear();
    CHECK(with.pieces.refused() == 0);
    CHECK(with.system.held.empty());
    CHECK(with.system.matched);
}

TEST_CASE("a pool refuses no memory where the system maps none") {
    counted with;
    with.system.refuses_map = true;
    const BufferPool pool =
        with.pool({.buffer_size = 100, .low_water_mark = 0, .high_water_mark = 0, .system_piece = 200});
    {
        const bytes value = filled(pool, 'a');
        CHECK(value == bytes{std::string(100, 'a')});
        CHECK(pool.used_bytes() == 100);
    }
    CHECK(pool.used_bytes() == 0);
    CHECK(with.system.held.empty());
}

#if defined(__linux__)
TEST_CASE("many buffers above the high mark, every second one given back, are few mappings (hgl-compiler#2825)") {
    const auto mappings = [] {
        std::ifstream maps{"/proc/self/maps"};
        std::size_t count = 0;
        for (std::string line; std::getline(maps, line);) {
            ++count;
        }
        return count;
    };
    constexpr std::size_t buffers = 32'768; // 256 MiB of addresses, of which each buffer uses a page
    const BufferPool pool;
    std::vector<open_buffer> taken;
    taken.reserve(buffers);
    const std::size_t before = mappings();
    for (std::size_t count = 0; count < buffers; ++count) {
        taken.push_back(pool.take());
        taken.back().data()[0] = 'x';
    }
    std::vector<open_buffer> left;
    left.reserve(buffers / 2);
    for (std::size_t at = 0; at < buffers; at += 2) {
        left.push_back(std::move(taken[at]));
    }
    taken.clear();
    const std::size_t after = mappings();
    CHECK(pool.used_bytes() == static_cast<hgraph::Int>(buffers / 2 * pool.buffer_size()));
    CHECK(pool.kept_bytes() == 4'194'304);
    // There are 252 pieces, each a mapping at most, and a sanitizer may have some of its own beside each. Were each
    // buffer that is left a mapping, there would be 15,872 more.
    CHECK(after <= before + 4 * 252);
}
#endif

TEST_CASE("a buffer becomes a value with no copy, and goes back with the last that uses it") {
    counted with;
    const BufferPool pool = with.pool(small);
    std::optional<bytes> value;
    const char* at = nullptr;
    {
        open_buffer buffer = pool.take();
        std::memcpy(buffer.data(), "0123456789012345678901234567890123456789", 40);
        at = buffer.data();
        value = std::move(buffer).close(40);
        CHECK(buffer.capacity() == 0);
        CHECK_THROWS_AS((void)std::move(buffer).close(0), std::invalid_argument);
    }
    CHECK(value->one_block()->data() == at);
    CHECK(value->text() == "0123456789012345678901234567890123456789");
    // What it keeps is the whole buffer.
    CHECK(value->memory() >= 100);
    bytes copy = *value;
    const bytes part = copy.slice(10, 40);
    CHECK(part.one_block()->data() == at + 10);
    value.reset();
    copy = bytes{};
    CHECK(pool.used_bytes() == 100);
    // A part of an eighth of the buffer or less is a copy.
    const bytes end = part.slice(0, 10);
    CHECK(end.text() == "0123456789");
    CHECK(end.one_block()->data() != at + 10);
}

TEST_CASE("a buffer that is dropped, moved or closed short goes back by itself") {
    counted with;
    const BufferPool pool = with.pool(small);
    (void)pool.take();
    CHECK(pool.used_bytes() == 0);
    {
        open_buffer first = pool.take();
        open_buffer second = pool.take();
        const char* const at = second.data();
        first = std::move(second);
        CHECK(first.data() == at);
        const open_buffer third{std::move(first)};
        CHECK(pool.used_bytes() == 200);
    }
    CHECK(pool.used_bytes() == 0);
    open_buffer buffer = pool.take();
    std::memset(buffer.data(), 'a', 12);
    const bytes value = std::move(buffer).close(12);
    CHECK(value == bytes{std::string(12, 'a')});
    CHECK(pool.used_bytes() == 0);
    CHECK_THROWS_AS((void)pool.take().close(101), std::invalid_argument);
    CHECK(pool.used_bytes() == 0);
    CHECK(pool.take().close(0).empty());
}

TEST_CASE("make_buffer_pool makes a new pool at each call, and fails for what no pool has (CAP-9, item 5)") {
    const BufferPool first = hglrt::fn_make_buffer_pool(100, 200, 400);
    const BufferPool second = hglrt::fn_make_buffer_pool(100, 200, 400);
    CHECK(first.same(BufferPool{first}));
    CHECK_FALSE(first.same(second));
    const open_buffer buffer = first.take();
    CHECK(first.used_bytes() == 100);
    CHECK(second.used_bytes() == 0);
    CHECK(second.kept_bytes() == 0);
    // The bounds themselves are taken.
    CHECK(hglrt::fn_make_buffer_pool(1, 0, 0).take().capacity() == 1);
    CHECK(hglrt::fn_make_buffer_pool(1, 1, 1).take().capacity() == 1);
    constexpr hgraph::Int most = std::numeric_limits<hgraph::Int>::max();
    CHECK(hglrt::fn_make_buffer_pool(100, 0, most).take().capacity() == 100);
    CHECK(hglrt::fn_make_buffer_pool(most, 0, 0).kept_bytes() == 0);
    check_code(0, 0, 0);
    check_code(-1, 0, 0);
    check_code(1, -1, 0);
    check_code(1, 0, -1);
    check_code(1, -2, -1);
    check_code(1, 2, 1);
    CHECK_THROWS_AS(BufferPool{pool_settings{.buffer_size = 0}}, std::invalid_argument);
}

TEST_CASE("a pool outlives its run until its last buffer is back (CAP-9, item 7)") {
    std::optional<bytes> kept;
    std::optional<open_buffer> open;
    {
        const run_pools pools;
        kept = filled(run_pools::own(), 'k');
        open = run_pools::own().take();
    }
    CHECK(run_pools::current() == nullptr);
    std::memset(open->data(), 'o', open->capacity());
    const std::size_t size = open->capacity();
    const bytes last = std::move(*open).close(size);
    CHECK(last == bytes{std::string(size, 'o')});
    CHECK(*kept == bytes{std::string(size, 'k')});
}

TEST_CASE("the last reader of a pool's buffer may be on another thread, and any thread may take one") {
    counted with;
    // Two buffers are kept, so the threads use the system's pieces as well.
    std::optional<BufferPool> pool =
        with.pool({.buffer_size = 1'000, .low_water_mark = 1'000, .high_water_mark = 2'000, .system_piece = 4'000});
    const BufferPool counts = *pool;
    constexpr int threads = 4;
    std::latch start{threads};
    std::atomic<std::size_t> wrong{0};
    std::vector<bytes> given;
    for (int at = 0; at < threads; ++at) {
        given.push_back(filled(*pool, static_cast<char>('a' + at)));
    }
    std::vector<std::thread> readers;
    for (int at = 0; at < threads; ++at) {
        readers.emplace_back([&, at, own = *pool, held = given]() mutable {
            start.arrive_and_wait();
            for (int round = 0; round < 200; ++round) {
                bytes value = filled(own, static_cast<char>('0' + at));
                const bytes copy = value;
                value = bytes{};
                copy.each_block([&](std::string_view block) {
                    wrong += static_cast<std::size_t>(
                        std::ranges::count_if(block, [&](char each) { return each != static_cast<char>('0' + at); }));
                });
            }
            for (std::size_t each = 0; each < held.size(); ++each) {
                if (held[each] != bytes{std::string(1'000, static_cast<char>('a' + each))}) {
                    ++wrong;
                }
            }
            // The last of these is dropped on whichever thread is last.
            held.clear();
        });
    }
    given.clear();
    pool.reset();
    for (std::thread& reader : readers) {
        reader.join();
    }
    CHECK(wrong == 0);
    CHECK(counts.used_bytes() == 0);
    CHECK(counts.kept_bytes() <= 2'000);
    CHECK(with.system.held.empty());
}

TEST_CASE("a constant is one pool in each run, and another in the next (TIME-13, condition 3)") {
    static const char feeds{};
    static const char other{};
    int made = 0;
    const auto make = [&] {
        ++made;
        return hglrt::fn_make_buffer_pool(100, 200, 400);
    };
    const auto read = [&] { return run_pools::constant(&feeds, make); };
    const auto named = [&] { return run_pools::constant(&other, read); };
    CHECK_THROWS_AS((void)read(), std::logic_error);
    std::vector<BufferPool> of_run;
    for (int run = 0; run < 2; ++run) {
        const run_pools pools;
        // One that is given the name of another is that pool, whichever is read first.
        const BufferPool first = run == 0 ? read() : named();
        CHECK(first.same(read()));
        CHECK(first.same(named()));
        CHECK_FALSE(first.same(run_pools::own()));
        CHECK(run_pools::own().same(run_pools::own()));
        of_run.push_back(first);
        of_run.push_back(run_pools::own());
    }
    CHECK(made == 2);
    CHECK_FALSE(of_run[0].same(of_run[2]));
    CHECK_FALSE(of_run[1].same(of_run[3]));
    // One whose expression fails is evaluated again at the next read.
    const run_pools pools;
    CHECK_THROWS_AS((void)run_pools::constant(&feeds, []() -> BufferPool { throw std::runtime_error("no"); }),
                    std::runtime_error);
    CHECK(read().same(read()));
}

TEST_CASE("an option of null is the run's own pool, and any other is the one given") {
    const run_pools pools;
    const BufferPool given = hglrt::fn_make_buffer_pool(100, 200, 400);
    CHECK(hglrt::given_pool(given).same(given));
    CHECK(hglrt::given_pool(std::nullopt).same(run_pools::own()));
}

TEST_CASE("+= takes its full blocks from the run's own pool, and a short value takes none (CAP-9)") {
    const bytes piece{"0123456789"};
    const auto grown = [&](std::size_t size) {
        bytes value;
        while (value.size() < size) {
            value += piece;
        }
        return value;
    };
    std::string text;
    while (text.size() < 100'000) {
        text += "0123456789";
    }
    {
        // Outside a run every block is ordinary memory.
        CHECK(grown(100'000) == bytes{text});
    }
    const run_pools pools;
    const BufferPool own = run_pools::own();
    {
        // Values that fill no buffer take nothing of the pool, however many they are.
        std::vector<bytes> states(1'000);
        for (bytes& state : states) {
            state = grown(1'000);
        }
        CHECK(own.used_bytes() == 0);
        CHECK(own.kept_bytes() == 0);
        // Nor does a constant, whatever its expression appends (TYPE-24, condition 3).
        const bytes constant = hglrt::constant_value<bytes>([&] { return grown(100'000); });
        CHECK(constant == bytes{text});
        CHECK(constant.one_block().has_value());
        CHECK(own.kept_bytes() == 0);
    }
    {
        bytes value = grown(100'000);
        CHECK(value == bytes{text});
        // What came before the first full block, and the open end, are ordinary memory.
        CHECK(own.used_bytes() >= 88'000);
        CHECK(own.used_bytes() <= 100'000);
        // A value given on is unchanged by what is appended after, and shares the buffers.
        const hgraph::Int before = own.used_bytes();
        const bytes taken = value;
        value += piece;
        CHECK(taken == bytes{text});
        CHECK(value.size() == 100'010);
        CHECK(own.used_bytes() == before);
    }
    CHECK(own.used_bytes() == 0);
    CHECK(own.kept_bytes() == 2'097'152);
}

TEST_CASE("pieces of any short length fill buffers one after another, and change no octet") {
    const run_pools pools;
    for (const std::size_t step : {1, 7, 100, 501, 510}) {
        CAPTURE(step);
        std::string text;
        bytes value;
        std::vector<std::pair<std::size_t, bytes>> taken;
        for (std::size_t at = 0; text.size() < 40'000; ++at) {
            const std::string piece(step, static_cast<char>('a' + at % 23));
            text += piece;
            value += bytes{piece};
            // Some of what is given on shares the open block, which is then written to no more.
            if (text.size() / 9'000 != (text.size() - step) / 9'000) {
                taken.emplace_back(text.size(), value);
            }
        }
        CHECK(value == bytes{text});
        CHECK(std::ranges::all_of(taken, [&](const auto& each) {
            return each.second == bytes{std::string_view{text}.substr(0, each.first)};
        }));
        CHECK(run_pools::own().used_bytes() >= 8'192);
    }
    CHECK(run_pools::own().used_bytes() == 0);
}

TEST_CASE("each run has its own pools, and a run joins those that are open for its options") {
    const auto noop = [](hgraph::Wiring&, hglrt::datetime) {};
    std::vector<BufferPool> seen;
    const auto entry = [&](hgraph::Wiring& wiring, hglrt::datetime start) {
        noop(wiring, start);
        seen.push_back(run_pools::own());
    };
    const hglrt::testing::Bounds none{.length = hglrt::duration{0}};
    (void)hglrt::testing::run(entry, none);
    CHECK(run_pools::current() == nullptr);
    (void)hglrt::testing::run(entry, none);
    {
        const run_pools pools;
        const BufferPool option = hglrt::given_pool(std::nullopt);
        (void)hglrt::testing::run(entry, none);
        CHECK(seen.back().same(option));
    }
    CHECK_FALSE(seen[0].same(seen[1]));
    CHECK_FALSE(seen[1].same(seen[2]));
    // A run that fails leaves none open.
    CHECK_THROWS((void)hglrt::testing::run([](hgraph::Wiring&, hglrt::datetime) { throw std::runtime_error("no"); }));
    CHECK(run_pools::current() == nullptr);
}

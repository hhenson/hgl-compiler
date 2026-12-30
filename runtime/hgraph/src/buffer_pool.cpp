// The buffer pool (hglrt/buffer_pool.h) and the pools of a run (hglrt/run_pools.h). `open_buffer::close` is in
// bytes.cpp, as it makes a block of a `bytes`.
#include "buffer_pool.h"

#include <hglrt/continuation.h>
#include <hglrt/failure.h>
#include <hglrt/run_pools.h>

#include <algorithm>
#include <bit>
#include <functional>
#include <new>
#include <stdexcept>
#include <utility>

#include <sys/mman.h>

namespace hglrt {
namespace detail {
namespace {

/// The process's own system, by `mmap`.
class mapped_memory final : public system_memory {
  public:
    char* map(std::size_t size) noexcept override {
        void* const memory = ::mmap(nullptr, size, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        return memory == MAP_FAILED ? nullptr : static_cast<char*>(memory);
    }
    bool unmap(char* memory, std::size_t size) noexcept override { return ::munmap(memory, size) == 0; }
    void empty(char* memory, std::size_t size) noexcept override {
        // Where this fails too, the memory is used again with what it holds.
        (void)::madvise(memory, size, MADV_DONTNEED);
    }
};

constexpr std::size_t bits_of_word = 64;

} // namespace

// ---- The system's pieces --------------------------------------------------------

system_pieces& system_pieces::of_process() {
    static mapped_memory* const system = new mapped_memory;
    static system_pieces* const pieces = new system_pieces{*system};
    return *pieces;
}

system_pieces::~system_pieces() {
    for (const piece& each : refused_) {
        (void)system_.unmap(each.memory, each.size);
    }
}

system_pieces::one system_pieces::take(std::size_t size) {
    one taken;
    {
        const std::lock_guard held{mutex_};
        const auto again = std::ranges::find(refused_, size, &piece::size);
        if (again != refused_.end()) {
            taken.splice(taken.begin(), refused_, again);
            return taken;
        }
    }
    taken.push_back({.memory = nullptr, .size = size, .mapped = true});
    piece& made = taken.front();
    made.memory = system_.map(size);
    if (made.memory == nullptr) {
        // A pool refuses no memory: the process may still have some of its own.
        made.mapped = false;
        made.memory = static_cast<char*>(::operator new(size));
    }
    return taken;
}

void system_pieces::give_back(one taken) noexcept {
    const piece& given = taken.front();
    if (!given.mapped) {
        ::operator delete(given.memory);
        return;
    }
    if (!system_.unmap(given.memory, given.size)) {
        system_.empty(given.memory, given.size);
        const std::lock_guard held{mutex_};
        refused_.splice(refused_.end(), taken);
        return;
    }
    // There may be room for another now. They are offered with no lock held, up to the first that is refused again.
    one again;
    {
        const std::lock_guard held{mutex_};
        again.swap(refused_);
    }
    while (!again.empty() && system_.unmap(again.front().memory, again.front().size)) {
        again.pop_front();
    }
    if (!again.empty()) {
        const std::lock_guard held{mutex_};
        refused_.splice(refused_.end(), again);
    }
}

std::size_t system_pieces::refused() const {
    const std::lock_guard held{mutex_};
    return refused_.size();
}

// ---- A pool's memory ------------------------------------------------------------

pool_memory::pool_memory(const pool_settings& settings, system_pieces& system)
    : settings_(settings), system_(system), most_kept_(settings.high_water_mark / settings.buffer_size),
      // Whole buffers that hold the low mark, but no more than the high mark has room for.
      low_count_(std::min(most_kept_, settings.low_water_mark / settings.buffer_size +
                                          (settings.low_water_mark % settings.buffer_size == 0 ? 0 : 1))) {}

// Every buffer is back, so no piece of the system's is left.
pool_memory::~pool_memory() = default;

pool_memory::taken pool_memory::take() {
    lock held{mutex_};
    taken given{nullptr, nullptr};
    if (!std::exchange(begun_, true) && low_count_ != 0) {
        given.data = take_low_mark(held);
    }
    if (given.data == nullptr && !free_.empty()) {
        given.data = free_.back();
        free_.pop_back();
    }
    if (given.data == nullptr && kept_.load(std::memory_order_relaxed) < most_kept_) {
        expect_kept(1);
        grown_.push_back(std::make_unique_for_overwrite<char[]>(settings_.buffer_size));
        kept_.fetch_add(1, std::memory_order_relaxed);
        given.data = grown_.back().get();
    }
    if (given.data == nullptr) {
        if (with_room_.empty()) {
            // The system is asked with the lock free. Another thread may then ask as well, for a piece more.
            held.unlock();
            const std::size_t count = std::max<std::size_t>(settings_.system_piece / settings_.buffer_size, 1);
            std::list<pool_piece> made;
            made.push_back({.memory = {}, .count = count, .free = {}});
            pool_piece& piece = made.front();
            piece.self = made.begin();
            piece.free.assign((count + bits_of_word - 1) / bits_of_word, ~std::uint64_t{0});
            if (const std::size_t rest = count % bits_of_word; rest != 0) {
                piece.free.back() = (std::uint64_t{1} << rest) - 1;
            }
            piece.memory = system_.take(count * settings_.buffer_size);
            held.lock();
            with_room_.splice(with_room_.begin(), made);
        }
        given.piece = &with_room_.front();
        given.data = take_from(*given.piece);
    }
    used_.fetch_add(1, std::memory_order_relaxed);
    return given;
}

/// The low mark, at the first use: one of its buffers, or null where the process has no such memory. The pool then
/// grows as it does above the low mark. The memory is taken with the lock free, so that no other thread waits for it.
char* pool_memory::take_low_mark(lock& held) {
    expect_kept(low_count_);
    kept_.fetch_add(low_count_, std::memory_order_relaxed);
    held.unlock();
    std::unique_ptr<char[]> low{new (std::nothrow) char[low_count_ * settings_.buffer_size]};
    held.lock();
    if (low == nullptr) {
        kept_.fetch_sub(low_count_, std::memory_order_relaxed);
        return nullptr;
    }
    low_ = std::move(low);
    for (std::size_t at = low_count_ - 1; at != 0; --at) {
        free_.push_back(low_.get() + at * settings_.buffer_size);
    }
    return low_.get();
}

/// Has room in `free_` for `more` buffers beside those that the pool keeps now.
void pool_memory::expect_kept(std::size_t more) {
    const std::size_t wanted = kept_.load(std::memory_order_relaxed) + more;
    if (free_.capacity() < wanted) {
        free_.reserve(std::max(wanted, 2 * free_.capacity()));
    }
}

/// A buffer of `piece`, which has one free, with the lock held.
char* pool_memory::take_from(pool_piece& piece) noexcept {
    while (piece.free[piece.first_word] == 0) {
        ++piece.first_word;
    }
    std::uint64_t& word = piece.free[piece.first_word];
    const auto bit = static_cast<std::size_t>(std::countr_zero(word));
    word &= word - 1;
    if (++piece.used == piece.count) {
        full_.splice(full_.begin(), with_room_, piece.self);
    }
    return piece.memory.front().memory + (piece.first_word * bits_of_word + bit) * settings_.buffer_size;
}

void pool_memory::give_back(char* data, pool_piece* piece) noexcept {
    std::list<pool_piece> emptied;
    {
        const std::lock_guard held{mutex_};
        used_.fetch_sub(1, std::memory_order_relaxed);
        if (piece == nullptr) {
            free_.push_back(data);
            return;
        }
        const std::size_t at = static_cast<std::size_t>(data - piece->memory.front().memory) / settings_.buffer_size;
        piece->free[at / bits_of_word] |= std::uint64_t{1} << (at % bits_of_word);
        piece->first_word = std::min(piece->first_word, at / bits_of_word);
        const bool was_full = piece->used-- == piece->count;
        std::list<pool_piece>& standing = was_full ? full_ : with_room_;
        if (piece->used == 0) {
            emptied.splice(emptied.begin(), standing, piece->self);
        } else if (was_full) {
            with_room_.splice(with_room_.end(), standing, piece->self);
        }
    }
    if (!emptied.empty()) {
        system_.give_back(std::move(emptied.front().memory));
    }
}

} // namespace detail

// ---- A buffer and a pool --------------------------------------------------------

open_buffer::open_buffer(std::shared_ptr<detail::pool_memory> pool, char* data, detail::pool_piece* piece) noexcept
    : pool_(std::move(pool)), data_(data), piece_(piece) {}

open_buffer::open_buffer(open_buffer&& other) noexcept
    : pool_(std::move(other.pool_)), data_(std::exchange(other.data_, nullptr)), piece_(other.piece_) {}

open_buffer& open_buffer::operator=(open_buffer&& other) noexcept {
    // The other then gives back what this had.
    std::swap(pool_, other.pool_);
    std::swap(data_, other.data_);
    std::swap(piece_, other.piece_);
    return *this;
}

open_buffer::~open_buffer() {
    if (data_ != nullptr) {
        pool_->give_back(data_, piece_);
    }
}

std::size_t open_buffer::capacity() const noexcept { return data_ == nullptr ? 0 : pool_->buffer_size(); }

BufferPool::BufferPool(const pool_settings& settings) {
    if (settings.buffer_size == 0 || settings.low_water_mark > settings.high_water_mark) {
        throw std::invalid_argument("hglrt: a buffer pool has buffers of no size, or a low mark above its high one");
    }
    memory_ = std::make_shared<detail::pool_memory>(settings, detail::system_pieces::of_process());
}

open_buffer BufferPool::take() const {
    const auto [data, piece] = memory_->take();
    return open_buffer{memory_, data, piece};
}

std::size_t BufferPool::buffer_size() const noexcept { return memory_->buffer_size(); }
hgraph::Int BufferPool::used_bytes() const noexcept { return static_cast<hgraph::Int>(memory_->used()); }
hgraph::Int BufferPool::kept_bytes() const noexcept { return static_cast<hgraph::Int>(memory_->kept()); }

BufferPool fn_make_buffer_pool(hgraph::Int buffer_size, hgraph::Int low_water_mark, hgraph::Int high_water_mark) {
    if (buffer_size < 1) {
        fail(codes::out_of_range, "the `buffer_size` of a buffer pool is below 1");
    }
    if (low_water_mark < 0 || high_water_mark < 0) {
        fail(codes::out_of_range, "a mark of a buffer pool is below zero");
    }
    if (low_water_mark > high_water_mark) {
        fail(codes::out_of_range, "the `low_water_mark` of a buffer pool is above its `high_water_mark`");
    }
    return BufferPool{pool_settings{.buffer_size = static_cast<std::size_t>(buffer_size),
                                    .low_water_mark = static_cast<std::size_t>(low_water_mark),
                                    .high_water_mark = static_cast<std::size_t>(high_water_mark)}};
}

// ---- The pools of a run ---------------------------------------------------------

namespace {
/// Those of the run that this thread makes and evaluates.
constinit thread_local run_pools* under_way = nullptr;
} // namespace

run_pools::run_pools() : before_(under_way) { under_way = this; }
run_pools::~run_pools() { under_way = before_; }

run_pools* run_pools::current() noexcept { return under_way; }

BufferPool run_pools::own() { return under_way != nullptr ? under_way->own_ : BufferPool{}; }

const BufferPool& run_pools::constant(const void* which, const std::function<BufferPool()>& make) {
    if (under_way == nullptr) {
        throw std::logic_error("hglrt: a constant that is a buffer pool is read outside a run");
    }
    std::map<const void*, BufferPool>& known = under_way->constants_;
    if (const auto found = known.find(which); found != known.end()) {
        return found->second;
    }
    // It may be the name of another, which is then read here.
    return known.emplace(which, module_constant(std::cref(make))).first->second;
}

} // namespace hglrt

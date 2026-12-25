// The buffer pool (core's CAP-9, the language's TIME-13; hgl-compiler#2825): the memory that blocks of `bytes` come
// from, for a native adaptor, and for what `+=` writes.
//
// A pool gives its memory in buffers of one size. A buffer goes back to its pool by itself, with the last value that
// uses it, on whichever thread that is. The pool keeps up to its high mark. Above it a buffer comes straight from the
// operating system and goes straight back. No one waits for a buffer, and none is refused.
//
// A provider's author sees this header where an adaptor has an option of the type `BufferPool`:
//
//     ::hglrt::open_buffer buffer = given.pool_hgl.take();
//     const std::size_t read = socket.read(buffer.data(), buffer.capacity());
//     (void)out.try_send(std::move(buffer).close(read));
//
// How a run has its pools is run_pools.h's. Each class is marked as exported, as src/bytes.cpp, which is compiled with
// everything else hidden, uses it.
#pragma once

#include <hglrt/bytes.h>

#include <hgraph/types/primitive_types.h>

#include <cstddef>
#include <memory>
#include <utility>

namespace hglrt {

namespace detail {
class pool_memory;
struct pool_piece;
} // namespace detail

/// What a pool is made with: what core's `make_buffer_pool` takes, with its defaults, which the run's own pool has.
struct pool_settings {
    /// The size of each buffer.
    std::size_t buffer_size = 8'192;
    /// What the pool takes at its first use, and keeps.
    std::size_t low_water_mark = 2'097'152;
    /// The most that it keeps.
    std::size_t high_water_mark = 4'194'304;
    /// How much it takes from the operating system at a time above the high mark, or one buffer where that is more. A
    /// process may have only so many separate mappings, so a buffer is none of its own.
    std::size_t system_piece = 1'048'576;
};

/// One buffer, with one writer. `close` makes a `bytes` of it. One that is dropped unclosed goes back by itself.
class [[gnu::visibility("default")]] open_buffer {
  public:
    open_buffer(open_buffer&& other) noexcept;
    open_buffer& operator=(open_buffer&& other) noexcept;
    ~open_buffer();

    /// Where to write, `capacity` octets. They have no value yet.
    [[nodiscard]] char* data() noexcept { return data_; }
    [[nodiscard]] std::size_t capacity() const noexcept;

    /// The first `size` octets as a value, with no copy: the buffer goes back with the last value that uses it. Up to
    /// an eighth of the buffer is copied, and the buffer goes back now, so that a short value keeps no whole one.
    /// Throws `std::invalid_argument` where `size` is more than the capacity, or the buffer was closed or moved from.
    [[nodiscard]] bytes close(std::size_t size) &&;

  private:
    friend class BufferPool;
    open_buffer(std::shared_ptr<detail::pool_memory> pool, char* data, detail::pool_piece* piece) noexcept;

    std::shared_ptr<detail::pool_memory> pool_;
    char* data_;
    /// The piece of the system's memory that it is in, or none where the pool keeps it.
    detail::pool_piece* piece_;
};

/// Core's `BufferPool`: a pool, which its copies share. It is safe on any thread, and is never empty. The memory lives
/// until the last buffer is back, also where the run has ended.
class [[gnu::visibility("default")]] BufferPool {
  public:
    /// A new pool. It takes no memory before its first `take`. Throws `std::invalid_argument` where a buffer has no size
    /// or the low mark is above the high one.
    explicit BufferPool(const pool_settings& settings = {});
    /// The pool of `memory`.
    explicit BufferPool(std::shared_ptr<detail::pool_memory> memory) noexcept : memory_(std::move(memory)) {}
    // A copy only, so that no handle is ever empty: what is moved from keeps its pool.
    BufferPool(const BufferPool&) = default;
    BufferPool& operator=(const BufferPool&) = default;

    /// A buffer to write to.
    [[nodiscard]] open_buffer take() const;

    /// The size of each buffer.
    [[nodiscard]] std::size_t buffer_size() const noexcept;
    /// The size of all the buffers in use, those above the high mark among them (CAP-9, item 4).
    [[nodiscard]] hgraph::Int used_bytes() const noexcept;
    /// The size of the buffers that the pool keeps, in use or not (CAP-9, item 4).
    [[nodiscard]] hgraph::Int kept_bytes() const noexcept;

    /// Whether two handles are of one pool.
    [[nodiscard]] bool same(const BufferPool& other) const noexcept { return memory_ == other.memory_; }

  private:
    std::shared_ptr<detail::pool_memory> memory_;
};

/// Core's `make_buffer_pool` (CAP-9): a new pool. It fails with `numeric.out_of_range` where `buffer_size` is below 1,
/// a mark is below zero, or the low mark is above the high one.
[[nodiscard]] BufferPool fn_make_buffer_pool(hgraph::Int buffer_size, hgraph::Int low_water_mark,
                                             hgraph::Int high_water_mark);

} // namespace hglrt

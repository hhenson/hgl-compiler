// How a buffer pool (hglrt/buffer_pool.h) has its memory. Private to libhglrt, and included by its tests, which give a
// pool an operating system of their own.
#pragma once

#include <hglrt/buffer_pool.h>

#include <atomic>
#include <cstddef>
#include <cstdint>
#include <list>
#include <memory>
#include <mutex>
#include <vector>

namespace hglrt::detail {

/// What the operating system does for a pool.
class system_memory {
  public:
    virtual ~system_memory() = default;
    /// `size` octets that belong to no allocator, or null where the system refuses them.
    [[nodiscard]] virtual char* map(std::size_t size) noexcept = 0;
    /// Gives back what `map` gave, or says that the system refused to take it. Linux does where a process has as many
    /// separate mappings as it may, as one that is given back can cut another in two.
    [[nodiscard]] virtual bool unmap(char* memory, std::size_t size) noexcept = 0;
    /// Gives the system what is stored in `memory`, whose addresses stay taken.
    virtual void empty(char* memory, std::size_t size) noexcept = 0;
};

/// The pieces that pools take from one system. What the system refuses to take back is emptied and kept here, for the
/// next pool that needs a piece, and is offered to the system again with each piece that comes back.
class system_pieces {
  public:
    explicit system_pieces(system_memory& system) noexcept : system_(system) {}
    system_pieces(const system_pieces&) = delete;
    system_pieces& operator=(const system_pieces&) = delete;
    ~system_pieces();

    /// Those of the process, which are never destroyed: a value may outlive everything else.
    static system_pieces& of_process();

    struct piece {
        char* memory;
        std::size_t size;
        /// False where the system refused to map it, and it is ordinary memory.
        bool mapped;
    };
    /// A list of one, so that nothing that gives a piece back has to allocate.
    using one = std::list<piece>;

    [[nodiscard]] one take(std::size_t size);
    void give_back(one taken) noexcept;
    /// How many pieces the system refused to take back, and still has not taken.
    [[nodiscard]] std::size_t refused() const;

  private:
    system_memory& system_;
    mutable std::mutex mutex_;
    std::list<piece> refused_;
};

/// A piece of the system's memory, cut into buffers of one pool.
struct pool_piece {
    system_pieces::one memory;
    /// How many buffers it has, and how many of them are in use.
    std::size_t count;
    std::size_t used = 0;
    /// A bit for each buffer, set while it is free.
    std::vector<std::uint64_t> free;
    /// No word of `free` before this one has a bit set.
    std::size_t first_word = 0;
    /// Where it stands in its pool's list.
    std::list<pool_piece>::iterator self{};
};

/// The memory of one pool. Every buffer in use holds it.
class pool_memory {
  public:
    pool_memory(const pool_settings& settings, system_pieces& system);
    pool_memory(const pool_memory&) = delete;
    pool_memory& operator=(const pool_memory&) = delete;
    ~pool_memory();

    /// A buffer, and the piece it is in, or none where the pool keeps it.
    struct taken {
        char* data;
        pool_piece* piece;
    };
    [[nodiscard]] taken take();
    void give_back(char* data, pool_piece* piece) noexcept;

    [[nodiscard]] std::size_t buffer_size() const noexcept { return settings_.buffer_size; }
    [[nodiscard]] std::size_t used() const noexcept {
        return used_.load(std::memory_order_relaxed) * settings_.buffer_size;
    }
    [[nodiscard]] std::size_t kept() const noexcept {
        return kept_.load(std::memory_order_relaxed) * settings_.buffer_size;
    }

  private:
    using lock = std::unique_lock<std::mutex>;

    [[nodiscard]] char* take_low_mark(lock& held);
    [[nodiscard]] char* take_from(pool_piece& piece) noexcept;
    void expect_kept(std::size_t more);

    const pool_settings settings_;
    system_pieces& system_;
    /// The most buffers that the pool keeps, and how many of them it takes at its first use.
    const std::size_t most_kept_;
    const std::size_t low_count_;

    std::atomic<std::size_t> used_{0};
    std::atomic<std::size_t> kept_{0};

    std::mutex mutex_;
    bool begun_ = false;
    /// The buffers of the low mark, in one block.
    std::unique_ptr<char[]> low_;
    /// Those that the pool has taken since, one by one.
    std::vector<std::unique_ptr<char[]>> grown_;
    /// Those of both that are not in use. It has room for all of them, so that giving one back allocates nothing.
    std::vector<char*> free_;
    /// The pieces above the high mark: those that have a buffer free, and those that have none.
    std::list<pool_piece> with_room_;
    std::list<pool_piece> full_;
};

} // namespace hglrt::detail

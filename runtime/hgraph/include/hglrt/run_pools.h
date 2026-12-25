// The buffer pools of a run (the language's TIME-13, condition 3; core's CAP-9): its own, and one for each constant
// that is a pool.
//
// A pool belongs to one run, and a program may have several, one after another, as an integration test does. So the
// generated code reads a constant that is a pool through the run under way on its thread, and not from a `static`:
//
//     const ::hglrt::BufferPool& FEEDS()
//     {
//         static const char which_{};
//         return ::hglrt::run_pools::constant(&which_, [&]() -> ::hglrt::BufferPool { return ...; });
//     }
//
// `testing::run` gives each run its pools. The options of a `bind` come before the run (SVC-11, item 4), and one of
// them may be a pool. There the generated code opens the run's pools ahead of them, and the run joins those:
//
//     const ::hglrt::run_pools pools_;
//     const ::hglrt::BufferPool option_00_ = ::hglrt::given_pool(m::FEEDS());
//     return ::hglrt::testing::run(...);
#pragma once

#include <hglrt/buffer_pool.h>

#include <functional>
#include <map>
#include <optional>

namespace hglrt {

/// The pools of the run that this thread makes and evaluates, for as long as this lives. A run is made and evaluated on
/// one thread.
class [[gnu::visibility("default")]] run_pools {
  public:
    run_pools();
    run_pools(const run_pools&) = delete;
    run_pools& operator=(const run_pools&) = delete;
    ~run_pools();

    /// The pools of the run under way on this thread, or none.
    [[nodiscard]] static run_pools* current() noexcept;

    /// What `inject buffer_pool` gives: the pool of the run under way. Outside a run, a pool of the caller's alone.
    [[nodiscard]] static BufferPool own();

    /// The pool of the constant that `which` stands for, which `make` makes at its first read in the run under way.
    [[nodiscard]] static const BufferPool& constant(const void* which, const std::function<BufferPool()>& make);

  private:
    run_pools* before_;
    /// It takes no memory before its first use.
    BufferPool own_{};
    std::map<const void*, BufferPool> constants_;
};

/// The pool that an option of the type `BufferPool?` gives its adaptor: the one given, and the run's own for null
/// (hgl-compiler#2825, item 4).
[[nodiscard]] inline BufferPool given_pool(const std::optional<BufferPool>& given) {
    return given.has_value() ? *given : run_pools::own();
}

} // namespace hglrt

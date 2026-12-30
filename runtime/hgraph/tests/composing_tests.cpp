// Unit tests of the bound on the graph calls wired one inside another
// (composing.h).
#include <hglrt/composing.h>
#include <hglrt/failure.h>

#include <doctest/doctest.h>

#include <array>
#include <cstddef>
#include <cstdint>
#include <optional>
#include <pthread.h>
#include <string>
#include <string_view>
#include <vector>

namespace {

template <std::size_t Bytes = 16>
std::optional<hglrt::error> nested(std::size_t calls, std::string_view graph = "m::f",
                                   void (*helper)() = nullptr);

/// The body of a graph that takes `Bytes` of the stack, which wires `calls`
/// more of `graph`, the last of which calls `helper` where one is given.
/// Never inlined, as a generated body is not.
template <std::size_t Bytes>
[[gnu::noinline]] std::optional<hglrt::error> body(std::size_t calls, std::string_view graph,
                                                   void (*helper)()) {
    std::array<char, Bytes> frame;
    frame.fill(1);
    // The compiler cannot see what reads the frame, so it keeps all of it,
    // here and until the call has ended.
    asm volatile("" : : "r"(frame.data()) : "memory");
    hglrt::check_graph_body();
    std::optional<hglrt::error> inner;
    if (calls > 0) {
        inner = nested<Bytes>(calls, graph, helper);
    } else if (helper != nullptr) {
        helper();
    }
    asm volatile("" : : "r"(frame.data()) : "memory");
    return inner;
}

/// What wiring `calls` of `graph`, one inside another, fails with; none where
/// it is wired. Each call takes `Bytes` of the stack besides its count, once
/// it is counted, as a generated `compose` does.
template <std::size_t Bytes>
std::optional<hglrt::error> nested(std::size_t calls, std::string_view graph, void (*helper)()) {
    try {
        const hglrt::ComposedGraph composed{graph};
        return body<Bytes>(calls - 1, graph, helper);
    } catch (const hglrt::Failure& failure) {
        return hglrt::error::from_sdk(failure.error(), failure.place());
    }
}

/// Runs `work` on a thread with `size` bytes of stack, to its end.
void on_a_stack_of(std::size_t size, void (*work)()) {
    pthread_attr_t attributes;
    REQUIRE(pthread_attr_init(&attributes) == 0);
    REQUIRE(pthread_attr_setstacksize(&attributes, size) == 0);
    pthread_t thread;
    REQUIRE(pthread_create(
                &thread, &attributes,
                [](void* given) -> void* {
                    (*static_cast<void (**)()>(given))();
                    return nullptr;
                },
                &work) == 0);
    REQUIRE(pthread_join(thread, nullptr) == 0);
    REQUIRE(pthread_attr_destroy(&attributes) == 0);
}

/// Checks that `failed` is the stack's bound, passed `deep` calls deep.
void check_half_used(const std::optional<hglrt::error>& failed, std::string_view deep) {
    REQUIRE(failed.has_value());
    CHECK(failed->code == "graph.depth_limit");
    CHECK(failed->message.starts_with(
        "graph calls are wired one inside another past what half of the stack holds, " +
        std::string(deep)));
}

} // namespace

TEST_CASE("graph calls nest up to the bound and no further (FN-3)") {
    CHECK_FALSE(nested(hglrt::graph_depth_limit).has_value());

    const auto failed = nested(hglrt::graph_depth_limit + 1);
    REQUIRE(failed.has_value());
    CHECK(failed->code == "graph.depth_limit");
    CHECK(failed->message ==
          "graph calls are wired one inside another past the bound of 512, at the call of `m::f` "
          "in `m::f`; the graphs that repeat: `m::f`");

    // A call whose wiring has ended, a failed one among them, counts no more.
    CHECK(hglrt::detail::graphs_being_wired().empty());
    CHECK_FALSE(nested(hglrt::graph_depth_limit).has_value());
}

TEST_CASE("a child built later is wired as deep as the graph around it (FN-9)") {
    const hglrt::ComposedGraph outer{"m::outer"};
    const auto within = hglrt::detail::graphs_being_wired();
    {
        const hglrt::detail::WiredWithin resumed{
            std::vector<std::string_view>(hglrt::graph_depth_limit - 1, "m::ping")};
        const auto failed = nested(2, "m::pong");
        REQUIRE(failed.has_value());
        CHECK(failed->message.ends_with(
            "at the call of `m::pong` in `m::pong`; the graphs that repeat: `m::ping`, `m::pong`"));
    }
    CHECK(hglrt::detail::graphs_being_wired() == within);
}

TEST_CASE("calls that need much stack fail while there is stack left") {
    // Calls that would pass the end of a small stack long before the count.
    static std::optional<hglrt::error> failed;
    failed.reset();
    on_a_stack_of(1024 * 1024, [] { failed = nested<16 * 1024>(hglrt::graph_depth_limit); });
    check_half_used(failed, "");
}

TEST_CASE("a second frame that the stack cannot hold is not entered") {
    // One frame fits the stack and two do not.
    static std::optional<hglrt::error> one;
    static std::optional<hglrt::error> two;
    one.reset();
    two.reset();
    on_a_stack_of(1024 * 1024, [] {
        one = nested<600 * 1024>(1);
        two = nested<600 * 1024>(2);
    });
    CHECK_FALSE(one.has_value());
    check_half_used(two, "1 deep, at the call of `m::f` in `m::f`");
}

TEST_CASE("a nested body checks the stack again before what it calls (#2538)") {
    // FN-3, RUN-4: Two frames fit the stack and a third, of a helper that makes
    // no check, does not. The thread's own stack is larger, so that a check
    // that is missing fails the test and not the process.
    static constexpr std::size_t held_bytes = 1024 * 1024;
    static constexpr std::size_t frame_bytes = 384 * 1024;
    static std::optional<hglrt::error> failed;
    static bool helped;
    static bool worker_wiring_empty;
    failed.reset();
    helped = false;
    worker_wiring_empty = false;
    on_a_stack_of(4 * held_bytes, [] {
        const auto here = reinterpret_cast<std::uintptr_t>(__builtin_frame_address(0));
        const hglrt::detail::WithinStack held{hglrt::detail::Stack{here - held_bytes, here}};
        failed = nested<frame_bytes>(2, "m::f", [] {
            std::array<char, frame_bytes> frame;
            frame.fill(1);
            asm volatile("" : : "r"(frame.data()) : "memory");
            helped = true;
        });
        worker_wiring_empty = hglrt::detail::graphs_being_wired().empty();
    });
    check_half_used(failed, "1 deep, at the call of `m::f` in `m::f`");
    CHECK_FALSE(helped);
    CHECK(worker_wiring_empty);
}

TEST_CASE("the outermost graph is held to the stack too") {
    // A stack all but used where the first graph is called.
    const auto here = reinterpret_cast<std::uintptr_t>(__builtin_frame_address(0));
    constexpr std::uintptr_t used = 1024 * 1024;
    const hglrt::detail::WithinStack held{hglrt::detail::Stack{here - used / 2, here + used}};
    const auto failed = nested(1);
    check_half_used(failed, "0 deep, at the call of `m::f`");
    CHECK(failed->message.ends_with("at the call of `m::f`"));
    CHECK(hglrt::detail::graphs_being_wired().empty());
}

TEST_CASE("a thread whose stack is not known is held to a small one") {
    // The calls would pass the end of this stack before they pass the count.
    static std::optional<hglrt::error> small;
    static std::optional<hglrt::error> large;
    small.reset();
    large.reset();
    on_a_stack_of(2 * hglrt::detail::assumed_stack_size, [] {
        const hglrt::detail::WithinStack unknown{std::nullopt};
        small = nested<16 * 1024>(hglrt::graph_depth_limit);
        large = nested<600 * 1024>(3);
    });
    check_half_used(small, "");
    check_half_used(large, "1 deep, at the call of `m::f` in `m::f`");
}

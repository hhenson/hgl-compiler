// Unit tests of the bound on the graph calls wired one inside another
// (composing.h).
#include <hglrt/composing.h>
#include <hglrt/failure.h>

#include <doctest/doctest.h>

#include <cstddef>
#include <optional>
#include <pthread.h>
#include <string>
#include <string_view>
#include <vector>

namespace {

/// What wiring `calls` of `graph`, one inside another, fails with; none where
/// it is wired. Each call takes `Bytes` of the stack besides its count.
template <std::size_t Bytes = 16>
std::optional<hglrt::error> nested(std::size_t calls, std::string_view graph = "m::f") {
    volatile char frame[Bytes];
    frame[0] = 0;
    try {
        const hglrt::ComposedGraph composed{graph};
        if (calls > 1) {
            std::optional<hglrt::error> inner = nested<Bytes>(calls - 1, graph);
            // Read after the call, so that the frame outlives it.
            static_cast<void>(frame[0]);
            return inner;
        }
    } catch (const hglrt::Failure& failure) {
        return failure.error();
    }
    return std::nullopt;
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
    // A thread of a known small stack, and calls that would pass its end long
    // before they pass the count.
    static constexpr std::size_t stack_size = 1024 * 1024;
    static constexpr std::size_t frame = 16 * 1024;
    static std::optional<hglrt::error> failed;
    failed.reset();

    pthread_attr_t attributes;
    REQUIRE(pthread_attr_init(&attributes) == 0);
    REQUIRE(pthread_attr_setstacksize(&attributes, stack_size) == 0);
    pthread_t thread;
    REQUIRE(pthread_create(
                &thread, &attributes,
                [](void*) -> void* {
                    failed = nested<frame>(hglrt::graph_depth_limit);
                    return nullptr;
                },
                nullptr) == 0);
    REQUIRE(pthread_join(thread, nullptr) == 0);
    REQUIRE(pthread_attr_destroy(&attributes) == 0);

    REQUIRE(failed.has_value());
    CHECK(failed->code == "graph.depth_limit");
    CHECK(failed->message.starts_with(
        "graph calls are wired one inside another past what half of the stack holds, "));
}

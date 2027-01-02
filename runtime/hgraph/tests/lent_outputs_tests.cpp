// The nodes of `lent_outputs.inc`, which the compiler writes, against a native that
// writes the endpoint it is given (FN-15, EXPR-2, ERR-17.3).
#include "core_nodes.h"

#include <hglrt/endpoints.h>
#include <hglrt/part_writes.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <type_traits>
#include <vector>

namespace hglrt {

/// `native const fn set_both(var target: endpoint<i64>, a: i64, b: i64)`. Core has no
/// such native yet. A `const` target is one that it cannot write.
template <class E>
void fn_set_both(E& target, i64 a, i64 b) {
    static_assert(!std::is_const_v<E>, "a native that writes its target is given one it can write");
    publish(target, a * 10 + b);
}

} // namespace hglrt

namespace {

#include "lent_outputs.inc"

using hglrt::i64;
using Whole = hgraph::TS<i64>;
using Pair = hgraph::UnNamedTSB<hgraph::Field<"0", hgraph::TS<i64>>, hgraph::Field<"1", hgraph::TS<i64>>>;

std::vector<i64> seen;

struct WatchWhole {
    static constexpr auto name = "test::watch_lent_whole";

    static void eval(hgraph::In<"input", Whole> input) { seen.push_back(hglrt::checked_whole(input)); }
};

struct WatchPart {
    static constexpr auto name = "test::watch_lent_part";

    static void eval(hgraph::In<"input", Pair> input) {
        seen.push_back(hglrt::checked_whole(hglrt::child<0>(input)));
    }
};

/// What `Watch` sees of the result of `Node` for `x = 7` and `y = 2`.
template <class Node, class Watch>
std::vector<i64> written() {
    using hglrt::testing::Dense;
    seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        const auto x = hglrt_test::replayed(wiring, Dense<i64>{7});
        const auto y = hglrt_test::replayed(wiring, Dense<i64>{2});
        hgraph::wire<Watch>(wiring, hgraph::wire<Node>(wiring, x, y));
    });
    return seen;
}

TEST_CASE("a native writes the result it is lent after its arguments are kept in order (FN-15, EXPR-2)") {
    // `7 // 2` and `2 // 7`: the native's write takes the place of the 1 before it.
    const std::vector<i64> expected{30};
    CHECK(written<whole::impl_, WatchWhole>() == expected);
    CHECK(written<whole_with_positions::impl_, WatchWhole>() == expected);
    CHECK(written<part::impl_, WatchPart>() == expected);
    CHECK(written<part_with_positions::impl_, WatchPart>() == expected);
}

TEST_CASE("a native writes the part it is lent where no argument has to be kept in order (FN-15)") {
    CHECK(written<part_alone::impl_, WatchPart>() == std::vector<i64>{72});
}

} // namespace

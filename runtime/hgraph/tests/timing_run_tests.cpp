// Integration tests of timing.h's `LossWatch` (TIME-3, TIME-11, END-4): what
// a node sees of a collection that a producer clears, run in an hgraph graph
// in simulation.
#include "timing_nodes.h"

#include <hglrt/hglrt.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <chrono>
#include <vector>

namespace {

using hglrt::datetime;
using hglrt::i64;
using namespace std::chrono_literals;

using hglrt_test::Commands;
using hglrt_test::Later;
using hglrt_test::start;

/// Publishes a dictionary for each command but 0, and loses it at a 0.
struct ProduceDict {
    static constexpr auto name = "test::produce_dict";

    static void eval(hgraph::In<"command", hgraph::TS<i64>> command, hgraph::DateTime now,
                     hgraph::Out<hgraph::TSD<i64, hgraph::TS<i64>>> out) {
        if (command.value() == 0) {
            static_cast<void>(out.base().begin_mutation(now).invalidate());
        } else {
            out.set(command.value(), command.value());
        }
    }
};

/// What a node that keeps its input's validity saw in one evaluation: its
/// time, and whether the input ticked, by hgraph alone and by the watch.
struct Loss {
    datetime at;
    bool hgraph;
    bool watched;

    friend bool operator==(const Loss&, const Loss&) = default;
};

std::vector<Loss> losses;

/// Watches a dictionary for its loss, beside an input that wakes it later.
struct WatchLoss {
    static constexpr auto name = "test::watch_loss";
    static inline hglrt::InputRecord record;
    /// The cycle it says it started in.
    static inline datetime started{};
    /// Whether it forgets what it held, as if it had missed the cycle the
    /// value came in.
    static inline bool forgets = false;

    static void eval(hgraph::In<"input", hgraph::TSD<i64, hgraph::TS<i64>>, hgraph::InputValidity::Unchecked> input,
                     hgraph::In<"other", hgraph::TS<i64>, hgraph::InputValidity::Unchecked>,
                     hgraph::DateTime now) {
        record.valid = record.valid && !forgets;
        const hglrt::LossWatch loss{input, record, started};
        losses.push_back(Loss{now, hglrt::ticked(input), hglrt::ticked(input, loss)});
    }
};

/// What `WatchLoss` sees of a dictionary published at the start and lost a
/// microsecond later.
std::vector<Loss> watched(datetime started, bool forgets) {
    losses.clear();
    WatchLoss::record = {};
    WatchLoss::started = started;
    WatchLoss::forgets = forgets;
    (void)hglrt::testing::run(
        [](hgraph::Wiring& wiring, datetime) {
            hgraph::wire<WatchLoss>(wiring,
                                    hgraph::wire<ProduceDict>(wiring, hgraph::wire<Commands>(wiring)),
                                    hgraph::wire<Later>(wiring));
        },
        {});
    return losses;
}

TEST_CASE("a collection's loss is a wake, once (TIME-3, TIME-11, END-4, hgl-compiler#1708)") {
    // hgraph wakes the node for the loss and reports neither event.
    const std::vector<Loss> once{{start, true, true}, {start + 1us, false, true}, {start + 2us, false, false}};
    CHECK(watched({}, false) == once);
    // So it is for a node that missed the cycle the value came in (ERR-8).
    CHECK(watched({}, true) == once);
}

TEST_CASE("a node that starts as its input's producer clears lost nothing (CTRL-2, END-4)") {
    CHECK(watched(start + 1us, false) ==
          std::vector<Loss>{{start, true, true}, {start + 1us, false, false}, {start + 2us, false, false}});
}

}  // namespace

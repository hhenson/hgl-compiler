// The sources that the tests of timing.h wire: timing_tests.cpp, and
// timing_run_tests.cpp in the integration tier.
#pragma once

#include "core_nodes.h"

#include <hglrt/hglrt.h>

#include <hgraph/types/generated.h>

#include <chrono>

namespace hglrt_test {

using hglrt::i64;
using namespace std::chrono_literals;

/// A source of commands: 7 at the start and 0 a microsecond later.
struct Commands {
    static constexpr auto name = "test::commands";
    static constexpr bool schedule_on_start = true;

    static void eval(hgraph::DateTime now, hgraph::NodeScheduler scheduler,
                     hgraph::Out<hgraph::TS<i64>> out) {
        out.set(now == start ? i64{7} : i64{0});
        if (now == start) {
            scheduler.schedule(start + 1us);
        }
    }
};

/// A source that publishes 1 two microseconds after the start, and nothing
/// before.
struct Later {
    static constexpr auto name = "test::later";
    static constexpr bool schedule_on_start = true;

    static void eval(hgraph::DateTime now, hgraph::NodeScheduler scheduler,
                     hgraph::Out<hgraph::TS<i64>> out) {
        if (now == start) {
            scheduler.schedule(start + 2us);
            return;
        }
        out.set(i64{1});
    }
};

}  // namespace hglrt_test

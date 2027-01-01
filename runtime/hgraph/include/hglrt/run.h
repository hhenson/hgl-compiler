// Shared execution and output retrieval for application runs and test evals
// (RUN-4, CRUN-1 to CRUN-8, CEVAL-1 to CEVAL-6).
#pragma once

#include <hglrt/capabilities.h>
#include <hglrt/failure.h>
#include <hglrt/temporal.h>
#include <hglrt/traces.h>
#include <hglrt/values.h>

#include <hgraph/runtime/executor.h>
#include <hgraph/runtime/global_state.h>

#include <functional>
#include <optional>
#include <source_location>
#include <string_view>
#include <utility>

// Keep the C++ names shared with existing generated code and providers.
namespace hglrt::testing {

using ::hglrt::run_output;

/// How a run keeps time (RUN-3): a simulation's cycles are at the times its
/// nodes ask for, one after the other; a run in real time, an integration
/// test's `run(call, config)` (TST-17), is at the host clock's.
enum class Mode { simulation, real_time };

/// The bounds a run's configuration, core's `RunConfig`, gives it (CRUN-2):
/// each null where the configuration gives none.
struct Bounds {
    std::optional<datetime> start{};
    std::optional<datetime> end{};
    std::optional<duration> length{};
    std::source_location where{}; // ERR-17.5: the run or eval
};

/// The start a run of `mode` has, and the end its bounds give it, none
/// where they give none (CRUN-2: "A null `start` is the earliest start in
/// simulation and the host clock's present time in real time. ... `length`
/// gives the end counted from the start the run has ... A `RunConfig` with
/// both an `end` and a `length` is refused before the run's graph is built,
/// an HGL error with code `run.end_and_length`"). CRUN-3: "a run's start is
/// no earlier than the first [`earliest_start`] and its end no later than the
/// second [`latest_end`]": a start before the one and an end, given or from
/// a length, after the other each fail with `run.bounds`.
std::pair<datetime, std::optional<datetime>> resolved(const Bounds& bounds, Mode mode = Mode::simulation);

/// What wires a run's entry: given the run's graph and the instant it
/// starts at, it wires the entry's nodes, core's `record` among them.
using Entry = std::function<void(hgraph::Wiring& wiring, datetime start)>;

/// A run that has stopped (CRUN-1): its start, and its store (CRUN-7), which
/// holds what its nodes put there.
class Run {
  public:
    /// A run from `start` that its executor `executor` has run.
    Run(datetime start, hgraph::GraphExecutorValue executor);

    /// The instant the run started at.
    [[nodiscard]] datetime start() const noexcept { return start_; }

    /// Whether `key` holds a value in the run's store.
    [[nodiscard]] bool has(std::string_view key) const;

    /// A copy of the value under `key` in the run's store, of the type `V`;
    /// one that is absent or of another type fails (CAP-6).
    template <class V>
    [[nodiscard]] V get(std::string_view key) const {
        return get_GlobalState_str<V>(GlobalState{store()}, key);
    }

  private:
    [[nodiscard]] hgraph::GlobalStateView store() const;

    datetime start_;
    hgraph::GraphExecutorValue executor_;
};

/// Runs the entry `entry` within `bounds`, in simulation or in real time
/// (CRUN-1: "It builds the entry's graph, starts it, evaluates zero or more
/// cycles, and stops it, once each"; CRUN-2: "`start` is inclusive and `end`
/// exclusive"). A run with no end ends at the latest end (CRUN-3: "no cycle
/// runs at" `forever`). A run whose end is not after its start runs no
/// cycle. Its graph is built, started and stopped. A run of a test
/// whose time limit has passed (TST-17, host.h) is stopped, at once where it
/// starts after the limit, and ends as it does at its end. A failure of the
/// run escapes, as hgraph gives it. The host records that it ran (record.h).
Run run(const Entry& entry, const Bounds& bounds = {}, Mode mode = Mode::simulation);

/// Asks the run under way to stop, as its host may (CRUN-2): the cycle under
/// way is completed, none follows, and the run has its output. For the native
/// provider of a test, called in a cycle, so that a run in real time ends with
/// what the test waits for and not by the clock. Does nothing where no run is
/// under way.
void stop_run() noexcept;

/// The recording that the run `ran` put under `"run.output"`, of a result
/// whose type is `T` (CEVAL-4). CEVAL-6: "A failed run or a missing
/// recording makes eval fail."
template <class T, class D = delta_t<T>>
Recording<T, D> recording(const Run& ran) {
    if (!ran.has(run_output)) {
        fail_uncoded("the run stopped with no recording");
    }
    return Recording<T, D>{ran.start(), ran.get<Recorded<D>>(run_output)};
}

} // namespace hglrt::testing

// The test host's assertions, traces and runs (testing.h, traces.h).
#include "capture_run.h"
#include "host_state.h"
#include "list_growth.h"
#include "nested.h"

#include <hglrt/calls.h>
#include <hglrt/control.h>
#include <hglrt/run_pools.h>
#include <hglrt/testing.h>
#include <hglrt/value_text.h>

#include <hgraph/runtime/graph.h>
#include <hgraph/runtime/lifecycle_observer.h>

#include <algorithm>
#include <chrono>
#include <cstdint>
#include <exception>
#include <format>
#include <mutex>
#include <optional>
#include <stdexcept>
#include <string>
#include <utility>

namespace hglrt::testing {

std::atomic<std::uint_least32_t> detail::running_line{0};
thread_local detail::DeadlineStatement* detail::deadline_statement = nullptr;

// ---- Assertions --------------------------------------------------------------

void check(bool holds) {
    if (!holds) {
        throw AssertionFailed("the assertion does not hold");
    }
}

void statement(std::source_location where) noexcept {
    detail::running_line = where.line();
    if (auto* marker = detail::deadline_statement) {
        if (std::chrono::steady_clock::now() < marker->deadline) {
            marker->line.store(where.line());
        }
    }
}

std::optional<std::string> detail::escaping_code(const std::exception_ptr& failure) {
    try {
        std::rethrow_exception(failure);
    } catch (const std::exception& escaped) {
        std::optional<std::string> code;
        hglrt::detail::each_nested(escaped, [&](const std::exception& part) {
            if (dynamic_cast<const AssertionFailed*>(&part) != nullptr) {
                return true;
            }
            if (const auto* carried = dynamic_cast<const hgraph::ExecutionFailure*>(&part)) {
                code = carried->error().code;
                return true;
            }
            return false;
        });
        return code;
    } catch (...) {
        return std::nullopt;
    }
}

std::string detail::described(const std::exception_ptr& failure, bool* difference) {
    try {
        std::rethrow_exception(failure);
    } catch (const AssertionFailed& assertion) {
        if (difference != nullptr) {
            *difference = dynamic_cast<const TraceDifference*>(&assertion) != nullptr;
        }
        return assertion.what();
    } catch (const std::exception& other) {
        return describe(other);
    } catch (...) {
        return "an exception that is no std::exception";
    }
}

std::string detail::refused(std::string_view code, const std::exception_ptr& failure) {
    return std::format("the block raised {}, and `{}` was expected", described(failure), code);
}

namespace {
/// The innermost `assert raises` under way on this thread.
thread_local detail::Cleanup* current_cleanup = nullptr;
} // namespace

detail::Cleanup::Cleanup() noexcept : before_(current_cleanup) {
    current_cleanup = this;
}

detail::Cleanup::~Cleanup() {
    current_cleanup = before_;
}

void detail::Cleanup::failed(std::string node) {
    if (!node_.has_value()) {
        node_ = std::move(node);
    }
}

void detail::Cleanup::check(const std::exception_ptr& failure) const {
    if (node_.has_value()) {
        throw AssertionFailed(std::format("the block raised {}, and the `stop` of {} then failed",
                                          described(failure), *node_));
    }
}

// ---- Traces --------------------------------------------------------------------

duration smallest_step() noexcept {
    return hgraph::MIN_TD;
}

datetime earliest_start() noexcept {
    return hgraph::MIN_ST;
}

datetime latest_end() noexcept {
    return datetime{std::chrono::sys_days{std::chrono::year{2262} / std::chrono::April / 11}} -
           smallest_step();
}

void detail::unordered_keys() {
    fail_uncoded("the keys of a timed trace must strictly increase");
}

void detail::before_start() {
    fail_uncoded("a timed trace has a key before the run's start");
}

void detail::nothing_held() {
    throw std::logic_error(
        "hglrt: a cell written whole is compared with an eval whose entry kept no value its "
        "result held (hglrt::testing::hold)");
}

void detail::window_written_whole() {
    throw std::logic_error(
        "hglrt: a cell written whole replays a window's samples, which name no arrival "
        "(a window's delta)");
}

TraceKey detail::relative_key(const TraceKey& key, const std::optional<datetime>& start) {
    if (const datetime* instant = std::get_if<datetime>(&key); instant != nullptr && start.has_value()) {
        return *instant - *start;
    }
    return key;
}

bool detail::before(const TraceKey& earlier, const TraceKey& later) {
    if (earlier.index() != later.index()) {
        fail_uncoded("a timed trace with durations and instants is read against no run");
    }
    return earlier < later;
}

std::string detail::key_text(const TraceKey& key) {
    if (const duration* after = std::get_if<duration>(&key)) {
        return hglrt::detail::scalar_text(*after) + " from the start";
    }
    return hglrt::detail::scalar_text(std::get<datetime>(key));
}

// ---- Runs ----------------------------------------------------------------------

namespace {

/// The runs of the test under way, which its host stops once its limit has
/// passed (TST-17): the executor of the run under way, whether runs are
/// watched (a run made while they are has `StopAtStart` observe it), and
/// whether they are to stop.
struct Runs {
    std::mutex mutex;
    std::optional<hgraph::GraphExecutorView> under_way;
    std::atomic<bool> watched{false};
    std::atomic<bool> stopping{false};
};

Runs& runs() {
    static Runs kept;
    return kept;
}

/// Asks the run under way to stop, where runs are to stop.
void stop_if_stopping() noexcept {
    Runs& all = runs();
    const std::lock_guard lock(all.mutex);
    if (all.stopping && all.under_way.has_value()) {
        all.under_way->request_stop();
    }
}

/// Asks a run to stop as it starts, where runs are to stop. It stands in for
/// a stop that holds across the start of `run()`: hgraph 0.9.12 clears
/// `stop_requested` as `run()` begins (`run_storage` in its executor), so a
/// stop asked for before then runs every cycle, in simulation and in real
/// time alike.
class StopAtStart final : public hgraph::LifecycleObserver {
  public:
    void on_after_start_graph(const hgraph::GraphView&) override { stop_if_stopping(); }
};

/// The run of `executor` as the one under way while it lives.
class UnderWay {
  public:
    explicit UnderWay(hgraph::GraphExecutorView executor) {
        const std::lock_guard lock(runs().mutex);
        runs().under_way.emplace(std::move(executor));
    }
    ~UnderWay() {
        const std::lock_guard lock(runs().mutex);
        runs().under_way.reset();
    }
    UnderWay(const UnderWay&) = delete;
    UnderWay& operator=(const UnderWay&) = delete;
};

/// Per-run state tracking the active evaluation time when a graph registers
/// deferred children, so failures while building a selected child keep their
/// selection time without adding observer overhead to other runs (RUN-4, CRUN-6).
struct RunClock {
    explicit RunClock(datetime start) : active_time(start) {}
    datetime active_time;
    bool needed = false;
};

thread_local RunClock* current_clock = nullptr;

class ClockGuard {
  public:
    explicit ClockGuard(RunClock& clock) : previous_(current_clock) { current_clock = &clock; }
    ~ClockGuard() { current_clock = previous_; }
    ClockGuard(const ClockGuard&) = delete;
    ClockGuard& operator=(const ClockGuard&) = delete;

  private:
    RunClock* previous_;
};

/// Records the latest valid evaluation time seen before each graph lifecycle
/// step so a deferred child built during selection reports that instant.
class ConstructionClock final : public hgraph::LifecycleObserver {
  public:
    explicit ConstructionClock(RunClock& clock) : clock_(clock) {}

    void on_before_start_graph(const hgraph::GraphView& graph) override { record(graph); }
    void on_before_graph_evaluation(const hgraph::GraphView& graph) override { record(graph); }
    void on_before_stop_graph(const hgraph::GraphView& graph) override { record(graph); }

  private:
    void record(const hgraph::GraphView& graph) noexcept {
        const datetime when = graph.evaluation_time();
        if (when >= earliest_start()) {
            clock_.active_time = when;
        }
    }

    RunClock& clock_;
};

/// Tells `cleanup` of a node whose `stop` fails after another failure of the
/// run (TST-10): one on its way out, or that of another node's `stop`, as the
/// run or a graph in it is torn down. hgraph stops every node and lets the
/// first failure out. No capture takes the failure of a `stop` (ERR-8), so a
/// first one always ends the run. A `stop` that fails by itself is the run's
/// own failure, and is let out.
class StopFailures final : public hgraph::LifecycleObserver {
  public:
    explicit StopFailures(detail::Cleanup& cleanup)
        : cleanup_(cleanup), in_flight_(std::uncaught_exceptions()) {}

    void on_stop_graph_failed(const hgraph::GraphView& graph) override {
        if (graph.is_nested()) {
            carrier_ = graph.as_nested().parent_node().data();
        }
    }

    void on_stop_node_failed(const hgraph::NodeView& node) override {
        // The failure of a graph the node holds leaves the node as well.
        if (node.data() == carrier_) {
            return;
        }
        // Called as the failure of the `stop` itself leaves the node.
        const bool escaping = std::uncaught_exceptions() > in_flight_ + 1;
        const bool later = std::exchange(failed_, true);
        if (escaping || later) {
            const auto* schema = node.schema();
            cleanup_.failed(schema != nullptr && schema->display_name != nullptr ? schema->display_name
                                                                                 : "a node");
        }
    }

  private:
    detail::Cleanup& cleanup_;
    int in_flight_;
    bool failed_ = false;
    const void* carrier_ = nullptr;
};

/// Registers `observer` on the executor's shared list for the guarded scope so
/// `Run` (which keeps the executor alive for its store) holds no dangling pointer.
class ObserverGuard {
  public:
    ObserverGuard(hgraph::GraphExecutorView executor, hgraph::LifecycleObserver* observer)
        : observers_(executor.graph().lifecycle_observers()), observer_(observer) {
        if (observer_ != nullptr) {
            observers_.add(observer_);
        }
    }
    ~ObserverGuard() {
        if (observer_ != nullptr) {
            observers_.remove(observer_);
        }
    }
    ObserverGuard(const ObserverGuard&) = delete;
    ObserverGuard& operator=(const ObserverGuard&) = delete;

  private:
    hgraph::LifecycleObserverList& observers_;
    hgraph::LifecycleObserver* observer_;
};

/// Wraps `failure` with a `ConstructionFailure` naming `graph`, the
/// `construction` phase and `when`. When `populate_context` is true, fills
/// `carried->context` only if absent so an original context survives (ERR-4,
/// ERR-8). Deferred composition leaves `carried->context` untouched until the
/// failure escapes uncaught to the host.
[[noreturn]] void rethrow_as_construction(const std::exception_ptr& failure, std::string_view graph,
                                          datetime when, bool populate_context) {
    try {
        std::rethrow_exception(failure);
    } catch (const std::exception& escaped) {
        if (const std::optional<hgraph::ErrorContext> existing = construction_context(escaped);
            existing.has_value()) {
            if (!populate_context) {
                std::rethrow_exception(failure);
            }
            std::optional<error> carried = carried_error(escaped);
            if (!carried.has_value()) {
                carried = make_error(escaped.what());
            }
            if (carried->context.has_value()) {
                std::rethrow_exception(failure);
            }
            carried->context = *existing;
            const auto where = raised_at(escaped).value_or(std::source_location::current());
            std::throw_with_nested(
                hglrt::detail::ConstructionFailure(std::move(*carried), where, *existing));
        }
        std::optional<error> carried = carried_error(escaped);
        if (!carried.has_value()) {
            carried = make_error(escaped.what());
        }
        hgraph::ErrorContext construction{std::string{graph}, "construction", when};
        if (populate_context && !carried->context.has_value()) {
            carried->context = construction;
        }
        const auto where = raised_at(escaped).value_or(std::source_location::current());
        std::throw_with_nested(
            hglrt::detail::ConstructionFailure(std::move(*carried), where, std::move(construction)));
    } catch (...) {
    }
    std::rethrow_exception(failure);
}

} // namespace

void detail::runs_watched(bool watched) noexcept {
    runs().watched = watched;
}

void detail::stop_runs() noexcept {
    runs().stopping = true;
    stop_if_stopping();
}

void detail::stops_withdrawn() noexcept {
    runs().stopping = false;
}

void stop_run() noexcept {
    Runs& all = runs();
    const std::lock_guard lock(all.mutex);
    if (all.under_way.has_value()) {
        all.under_way->request_stop();
    }
}

std::pair<datetime, std::optional<datetime>> resolved(const Bounds& bounds, Mode mode) {
    if (bounds.end.has_value() && bounds.length.has_value()) {
        fail(codes::end_and_length, "a run's configuration gives both an `end` and a `length`", bounds.where);
    }
    const datetime unstated = mode == Mode::simulation
                                  ? earliest_start()
                                  : std::chrono::floor<duration>(hgraph::engine_clock::now());
    const datetime start = bounds.start.value_or(unstated);
    if (start < earliest_start()) {
        fail(codes::run_bounds, "the run's start is before the earliest evaluation time", bounds.where);
    }
    const auto past_latest_end = [&] {
        fail(codes::run_bounds, "the run's end is after the latest end", bounds.where);
    };
    std::optional<datetime> end = bounds.end;
    if (bounds.length.has_value()) {
        // A length that puts the end after the latest end, one too long for
        // any instant among them, fails before the sum is taken. The start
        // is after the epoch, so `latest_end() - start` does not overflow.
        if (*bounds.length > latest_end() - start) {
            past_latest_end();
        }
        if (*bounds.length < duration::zero()) {
            // CRUN-2, CRUN-3: an end before start runs no cycles. The
            // positive start and negative length can be added without overflow.
            constexpr datetime first_instant{std::chrono::sys_days{std::chrono::year{1} / 1 / 1}};
            end = std::max(first_instant, start + *bounds.length);
        } else {
            end = add__datetime_duration(start, *bounds.length);
        }
    }
    if (end.has_value() && *end > latest_end()) {
        past_latest_end();
    }
    return {start, end};
}

Run::Run(datetime start, hgraph::GraphExecutorValue executor)
    : start_(start), executor_(std::move(executor)) {}

bool Run::has(std::string_view key) const {
    return store().contains(key);
}

hgraph::GlobalStateView Run::store() const {
    return executor_.view().graph().global_state();
}

Run run(const Entry& entry, const Bounds& bounds, Mode mode) {
    detail::RunRecord record(mode == Mode::simulation);
    try {
        Run ran = detail::run_into(record, entry, bounds, mode);
        record.ended();
        return ran;
    } catch (...) {
        record.broke(std::current_exception());
        throw;
    }
}

Run detail::run_into(RunRecord& record, const Entry& entry, const Bounds& bounds, Mode mode,
                     const std::function<void(const Run&)>& partial) {
    // TIME-13, condition 3: a run has its own pools. Where an option of a `bind` is one, they are open already.
    std::optional<run_pools> pools;
    if (run_pools::current() == nullptr) {
        pools.emplace();
    }
    const auto [start, given_end] = resolved(bounds, mode);
    // CRUN-3: "`forever` ... after every [evaluation time]: no cycle runs at
    // either": a run with no end ends at the latest end, which hgraph's own
    // last time is later than.
    const datetime end = given_end.value_or(latest_end());
    hglrt::detail::CaptureRun captures;
    RunClock clock(start);
    const ClockGuard tracking(clock);
    hglrt::detail::ListGrowth list_growth;
    hgraph::GraphExecutorValue executor = [&] {
        try {
            hgraph::Wiring wiring;
            {
                Calls calls;
                entry(wiring, start);
            }
            hgraph::GraphExecutorBuilder builder;
            builder.graph_builder(std::move(wiring).finish())
                .mode(mode == Mode::simulation ? hgraph::GraphExecutorMode::Simulation
                                               : hgraph::GraphExecutorMode::RealTime)
                .start_time(start)
                .end_time(end);
            if (runs().watched) {
                // One for the process: an executor keeps its observers for as long
                // as it lives, and a run's is kept for its store.
                static StopAtStart stopper;
                builder.add_lifecycle_observer(&stopper);
            }
            return builder.make_executor();
        } catch (...) {
            // RUN-4 and CRUN-6: this is the run's construction phase. Keep the
            // original failure nested so its message, code, original context and
            // HGL raise site survive.
            rethrow_as_construction(std::current_exception(), "graph", start, true);
        }
    }();
    record.begin();
    try {
        const ObserverGuard capture_operations(executor.view(), captures.needed ? &captures : nullptr);
        ConstructionClock construction_clock(clock);
        const ObserverGuard observing(executor.view(),
                                      clock.needed ? &construction_clock : nullptr);
        std::optional<StopFailures> stop_failures;
        if (current_cleanup != nullptr) {
            stop_failures.emplace(*current_cleanup);
        }
        const ObserverGuard noting(executor.view(),
                                   stop_failures.has_value() ? &*stop_failures : nullptr);
        const UnderWay registered(executor.view());
        const auto view = executor.view();
        if (end <= start) {
            // The SDK's run loop requires end > start. Drive just the graph's
            // lifecycle with the original executor mode and bounds (CRUN-1).
            const auto graph = view.graph();
            graph.start(start);
            graph.stop();
        } else {
            view.run();
        }
    } catch (...) {
        // RUN-4 and CRUN-6: populate the error context on an uncaught deferred
        // child construction failure when none was already attached, keeping
        // any original context and the separate construction report intact.
        const auto failure = captures.escaping ? captures.escaping : std::current_exception();
        if (record.on() && partial) {
            // What cannot be read of a failed run is left out of its record,
            // and hides no failure.
            try {
                partial(Run(start, std::move(executor)));
            } catch (...) {
            }
        }
        try {
            std::rethrow_exception(failure);
        } catch (const std::exception& escaped) {
            if (const std::optional<hgraph::ErrorContext> construction =
                    construction_context(escaped);
                construction.has_value()) {
                rethrow_as_construction(failure, construction->node, construction->evaluation_time,
                                        true);
            }
            // ERR-8, ERR-17: the SDK replaces evaluation failures and
            // some hook failures with canonical exceptions. Preserve its
            // node, phase and time while restoring the first HGL location.
            if (captures.pending && captures.pending->place.where.line() != 0 && !raised_at(escaped)) {
                auto carried = carried_error(escaped);
                if (carried) {
                    carried->place = captures.pending->place;
                    std::throw_with_nested(Failure{std::move(*carried), captures.pending->place.where});
                }
            }
        } catch (...) {
        }
        std::rethrow_exception(failure);
    }
    return Run(start, std::move(executor));
}

} // namespace hglrt::testing

namespace hglrt::detail {

void mark_deferred_composition() noexcept {
    // ERR-8: the first capture may be wired only when a deferred map
    // member or branch starts. Register its observer before the run so
    // it can retire the stopped part before the member evaluates again.
    if (CaptureRun::active != nullptr) {
        CaptureRun::active->needed = true;
    }
    if (testing::current_clock != nullptr) {
        testing::current_clock->needed = true;
    }
}

[[noreturn]] void rethrow_construction_failure(std::exception_ptr failure, std::string_view graph) {
    const datetime when =
        testing::current_clock != nullptr ? testing::current_clock->active_time : datetime{};
    try {
        testing::rethrow_as_construction(failure, graph, when, false);
    } catch (...) {
        if (CaptureRun::active && !CaptureRun::active->escaping) {
            CaptureRun::active->escaping = std::current_exception();
        }
        throw;
    }
}

} // namespace hglrt::detail

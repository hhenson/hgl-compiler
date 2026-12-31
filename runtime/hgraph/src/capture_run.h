// ERR-4, ERR-8: identify the operation that raised an HGL failure before
// hgraph unwinds a nested graph or attaches a propagated error's context.
#pragma once

#include <hglrt/failure.h>

#include <hgraph/runtime/graph.h>
#include <hgraph/runtime/lifecycle_observer.h>
#include <hgraph/types/generated.h>

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <exception>
#include <map>
#include <optional>
#include <source_location>
#include <string_view>
#include <utility>
#include <vector>

namespace hglrt::detail {

/// Exclude the recorded raise once a capture contains it (ERR-8).
void contain_evaluation_failure() noexcept;

struct CaptureRun final : hgraph::LifecycleObserver {
    // ERR-17: preserve the first escaping exception across enclosing
    // try hosts, whose error streams cannot carry its exception chain.
    std::exception_ptr escaping;

    struct Operation {
        hgraph::GraphValue* graph = nullptr;
        std::size_t slot = 0;
    };

    inline static thread_local CaptureRun* active = nullptr;
    CaptureRun* previous = std::exchange(active, this);
    bool needed = false;
    Operation current;
    // ERR-17: one raise, with its location and the operation it is of: the one
    // that raised it, or the one it left, where native code kept it until then.
    struct Raised {
        std::uint64_t sequence;
        Operation operation;
        bool propagated;
        error failure;
        // How many exceptions hold it, a copy of one among them.
        std::size_t alive = 1;
        // Not zero once it left the code that raised it: when, in order.
        std::uint64_t left = 0;
        // Whether a capture has taken it. It was counted once, however often
        // native code throws it again.
        bool contained = false;
    };
    // Those not yet handled, and those that native code holds and can throw
    // again, in a later evaluation or cycle too. The SDK returns an error
    // without its exception, so the destruction of that one tells what became
    // of it (`RaiseTrace`).
    std::vector<Raised> raised;
    std::uint64_t departures = 0;
    // The time of the cycle under way, where a capture has this observe it.
    std::optional<hgraph::DateTime> cycle;
    // The last failure raised as hgraph's own exception (`count_failure`),
    // whose end nothing tells.
    std::optional<Raised> counted;

    void record(Raised event) {
        // A run with no capture has no observer to forget what native code
        // caught after it had left a handler, so keep the last few alone.
        constexpr std::size_t most = 64;
        if (raised.size() == most) {
            raised.erase(raised.begin());
        }
        raised.push_back(std::move(event));
    }

    void copied(std::uint64_t sequence) noexcept {
        const auto event = std::ranges::find(raised, sequence, &Raised::sequence);
        if (event != raised.end()) {
            ++event->alive;
        }
    }

    /// `event` left the operation under way.
    void leave(Raised& event) noexcept {
        if (event.left == 0) {
            event.operation = current;
        }
        event.left = ++departures;
    }

    /// An exception of the raise `sequence` is no more. The SDK replaces one
    /// that leaves a node, so that one ends while its successor unwinds. One
    /// that a handler took to its end does so with nothing in flight.
    ///
    /// Native code that keeps a caught one can end it as a later failure
    /// unwinds. It then counts as having left, but before that failure does.
    void destroyed(std::uint64_t sequence) noexcept {
        const auto event = std::ranges::find(raised, sequence, &Raised::sequence);
        if (event == raised.end()) {
            return;
        }
        if (std::uncaught_exceptions() > in_flight) {
            leave(*event);
        }
        if (--event->alive == 0 && event->left == 0) {
            raised.erase(event);
        }
    }

    /// Whether `returned`, an error from the SDK, can be of `event`. The SDK
    /// keeps a context that the raise had, and gives one to the others.
    static bool matches(const Raised& event, const error& returned) {
        return event.failure == returned && (!event.propagated || event.failure.context == returned.context);
    }

    static bool same_place(const Place& left, const Place& right) {
        const auto same = [](const std::source_location& a, const std::source_location& b) {
            return a.line() == b.line() && a.column() == b.column() &&
                   std::string_view{a.file_name()} == b.file_name();
        };
        return same(left.where, right.where) && same(left.expectation, right.expectation);
    }

    /// The raise that `returned` comes from: the last match that left its node
    /// and is no more, as the SDK ends what it replaces. Else a match that
    /// native code still holds, else a counted one, or none. It gives the place
    /// (ERR-17), and does not tell whether to capture (`evaluate_part`).
    ///
    /// The SDK replaces an exception inside the node that threw it. Where
    /// matches from different places are left, nothing tells which it was, and
    /// the place is `unknown_site`: never one that may be wrong (#5032).
    [[nodiscard]] std::optional<Raised> raise_of(const error& returned) const {
        // One that had this very context goes before those that had none, but
        // for one that the SDK can have given the same in this cycle.
        const auto had_it = [&](const Raised& event) { return event.propagated && matches(event, returned); };
        const bool exact = std::ranges::any_of(raised, had_it) || (counted && had_it(*counted));
        const bool given_now = !cycle || !returned.context || returned.context->evaluation_time == *cycle;
        const auto fits = [&](const Raised& event) {
            return matches(event, returned) && (event.propagated || !exact || given_now);
        };
        const Raised* ended = nullptr;
        const Raised* held = nullptr;
        bool unclear = false;
        for (const auto& event : raised) {
            if (!fits(event)) {
                continue;
            }
            if (event.alive == 0) {
                if (!ended || event.left > ended->left) {
                    ended = &event;
                }
                continue;
            }
            unclear = unclear || (held && !same_place(held->failure.place, event.failure.place));
            // Contain one of them at most (`contain`): the others may never
            // have been thrown again.
            if (!held || event.contained) {
                held = &event;
            }
        }
        const bool of_sdk = counted && fits(*counted);
        if (!ended && !held) {
            return of_sdk ? counted : std::nullopt;
        }
        unclear = unclear || of_sdk || (ended && held && !same_place(ended->failure.place, held->failure.place));
        // Which one to contain is a question of its own, also where the place
        // is unknown. One that ended cannot fail anything again. A counted one
        // can still be held, so a held one goes first: where that was contained
        // before, the counted one stays counted, which errs safely (ERR-8).
        auto given = ended ? *ended : *held;
        if (unclear) {
            given.failure.place = {.where = unknown_site()};
        }
        return given;
    }

    /// A capture has taken `event`, which `raise_of` gave.
    void contain(const Raised& event) noexcept {
        const auto kept = std::ranges::find(raised, event.sequence, &Raised::sequence);
        if (kept == raised.end() || !std::exchange(kept->contained, true)) {
            contain_evaluation_failure();
        }
    }

    /// Forgets the handled raises that `chosen` picks. One that is still held
    /// stays, as if it had not left yet.
    template <class Chosen>
    void forget(Chosen chosen) {
        std::erase_if(raised, [&](const Raised& event) { return event.alive == 0 && chosen(event); });
        for (auto& event : raised) {
            if (chosen(event)) {
                event.left = 0;
            }
        }
        if (counted && chosen(*counted)) {
            counted.reset();
        }
    }

    void forget_raises() {
        forget([](const Raised&) { return true; });
    }

    const int in_flight = std::uncaught_exceptions();

    // A stopped try child must be switched out before its host can run
    // again. Queue the selector in its own graph, without making another
    // cycle due. A containing branch can disappear before that evaluation.
    std::map<hgraph::GraphValue*, std::vector<std::size_t>> retiring;

    void retire(const hgraph::NodeView& selector) {
        retiring[selector.graph_value()].push_back(selector.node_index());
    }

    void on_before_graph_evaluation(const hgraph::GraphView& graph) override {
        // No failure goes on past its cycle: what is left was handled.
        if (!graph.is_nested()) {
            cycle = graph.evaluation_time();
            forget_raises();
        }
        if (retiring.empty() || graph.node_count() == 0) {
            return;
        }
        auto due = retiring.extract(graph.node_at(0).graph_value());
        if (!due.empty()) {
            for (const auto slot : due.mapped()) {
                due.key()->view().schedule_node(slot, graph.evaluation_time());
            }
        }
    }

    CaptureRun() = default;
    ~CaptureRun() override { active = previous; }
    CaptureRun(const CaptureRun&) = delete;
    CaptureRun& operator=(const CaptureRun&) = delete;

    void on_before_start_graph(const hgraph::GraphView&) override { current = {}; }
    void on_before_stop_graph(const hgraph::GraphView& graph) override {
        current = {};
        if (!retiring.empty() && graph.node_count() != 0) {
            retiring.erase(graph.node_at(0).graph_value());
        }
    }
    void on_before_node_evaluation(const hgraph::NodeView& node) override {
        current = {node.graph_value(), static_cast<std::size_t>(node.node_index())};
    }
    void on_after_node_evaluation(const hgraph::NodeView& node) override {
        if (std::uncaught_exceptions() > in_flight) {
            // The node failed. An SDK host lets an exception out as it is, and
            // the capture's host is where that one ends.
            for (auto& event : raised) {
                if (event.alive != 0 && event.left == 0) {
                    leave(event);
                }
            }
            return;
        }
        // The node completed, so it handled what it raised.
        forget([&](const Raised& event) {
            return event.operation.graph == node.graph_value() &&
                   event.operation.slot == static_cast<std::size_t>(node.node_index());
        });
    }
};

} // namespace hglrt::detail

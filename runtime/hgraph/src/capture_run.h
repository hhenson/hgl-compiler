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
        bool hook = false;
    };

    inline static thread_local CaptureRun* active = nullptr;
    CaptureRun* previous = std::exchange(active, this);
    bool needed = false;
    Operation current;
    // ERR-17: one raise, with its operation and location.
    struct Raised {
        std::uint64_t sequence;
        Operation operation;
        bool propagated;
        error failure;
        // How many exceptions hold it, a copy of one among them.
        std::size_t alive = 1;
        // Not zero once it left the code that raised it: when, in order.
        std::uint64_t left = 0;
    };
    // Those not yet handled. The SDK returns an error without its exception,
    // so the destruction of that one tells what became of it (`RaiseTrace`).
    std::vector<Raised> raised;
    std::uint64_t departures = 0;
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

    /// An exception of the raise `sequence` is no more. The SDK replaces one
    /// that leaves a node, so that one ends while its successor unwinds. One
    /// that a handler took to its end does so with nothing in flight.
    ///
    /// Native code that keeps a caught one, or throws from its handler, can end
    /// it as a later exception unwinds. It then counts as having left. Only an
    /// equal text can confuse the two, and to end the run for a failure of
    /// HGL's would be worse than to capture an exception of the host.
    void destroyed(std::uint64_t sequence) noexcept {
        const auto event = std::ranges::find(raised, sequence, &Raised::sequence);
        if (event == raised.end()) {
            return;
        }
        if (std::uncaught_exceptions() > in_flight) {
            event->left = ++departures;
        }
        if (--event->alive == 0 && event->left == 0) {
            raised.erase(event);
        }
    }

    /// The raise that `returned`, an error from the SDK, comes from: the last
    /// equal one that left its node. Else a counted one, or none for an
    /// exception that is no failure of HGL's or hgraph's (ERR-1).
    [[nodiscard]] std::optional<Raised> raise_of(const error& returned) const {
        const Raised* found = nullptr;
        for (const auto& event : raised) {
            if (event.left != 0 && event.failure == returned && (!found || event.left > found->left)) {
                found = &event;
            }
        }
        return found ? std::optional{*found} : counted;
    }

    void forget_raises() {
        raised.clear();
        counted.reset();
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
        // No failure outlives its cycle: what is left was handled.
        if (!graph.is_nested()) {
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

    void on_before_start_graph(const hgraph::GraphView&) override { current = {.hook = true}; }
    void on_before_stop_graph(const hgraph::GraphView& graph) override {
        current = {.hook = true};
        if (!retiring.empty() && graph.node_count() != 0) {
            retiring.erase(graph.node_at(0).graph_value());
        }
    }
    void on_before_node_evaluation(const hgraph::NodeView& node) override {
        current = {node.graph_value(), static_cast<std::size_t>(node.node_index()), false};
    }
    void on_after_node_evaluation(const hgraph::NodeView& node) override {
        if (std::uncaught_exceptions() > in_flight) {
            // The node failed. An SDK host lets an exception out as it is, and
            // the capture's host is where that one ends.
            for (auto& event : raised) {
                if (event.alive != 0 && event.left == 0) {
                    event.left = ++departures;
                }
            }
            return;
        }
        // The node completed, so it handled what it raised.
        const auto handled = [&](const Raised& event) {
            return event.operation.graph == node.graph_value() &&
                   event.operation.slot == static_cast<std::size_t>(node.node_index());
        };
        std::erase_if(raised, handled);
        if (counted && handled(*counted)) {
            counted.reset();
        }
    }
};

} // namespace hglrt::detail

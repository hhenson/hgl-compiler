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
    // The SDK returns an error without its exception. Record each raise with
    // its operation and location, to be found again by what it says.
    struct Raised {
        std::uint64_t sequence;
        Operation operation;
        bool propagated;
        error failure;
    };
    std::vector<Raised> raised;

    void record(Raised event) {
        // Native code can catch any number of failures, and a run with no
        // capture has no observer to forget them. The one that escapes and
        // those of its cleanup are the last few.
        constexpr std::size_t most = 64;
        if (raised.size() == most) {
            raised.erase(raised.begin());
        }
        raised.push_back(std::move(event));
    }

    /// ERR-1: the raise of `failure`, an error that the SDK returned, or none
    /// where HGL raised no such failure. One that native code caught does not
    /// stand for a later exception. ERR-17.6: cleanup can raise an equal error
    /// before the SDK returns the original, so the first one counts.
    [[nodiscard]] std::optional<Raised> raise_of(const error& failure) const {
        const auto found = std::ranges::find(raised, failure, &Raised::failure);
        return found == raised.end() ? std::nullopt : std::optional{*found};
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
            raised.clear();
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
};

} // namespace hglrt::detail

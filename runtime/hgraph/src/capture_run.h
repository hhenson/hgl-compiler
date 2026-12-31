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

/// The number of the raise that `returned` comes from, where `Failure` raised
/// it in a run. The SDK copies an error from one exception to the next and
/// drops the exception, so the number travels in the error's code.
/// `error::from_sdk` takes it off.
[[nodiscard]] std::optional<std::uint64_t> raise_number(const hgraph::CanonicalError& returned);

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
        Place place;
    };
    std::vector<Raised> raised;
    // The last failure raised as hgraph's own exception (`count_failure`). Its
    // error bears no number of its own.
    std::optional<Raised> counted;

    void record(const Raised& event) {
        // Native code can catch any number of failures, and a run with no
        // capture has no observer to forget them. The one that escapes and
        // those of its cleanup are the last few.
        constexpr std::size_t most = 64;
        if (raised.size() == most) {
            raised.erase(raised.begin());
        }
        raised.push_back(event);
    }

    /// The raise that `returned`, an error from the SDK, comes from. None for
    /// an exception that is no failure of HGL's or hgraph's (ERR-1).
    [[nodiscard]] std::optional<Raised> raise_of(const hgraph::CanonicalError& returned) const {
        const auto sequence = raise_number(returned);
        // Native code may give such a failure the raw code of one that it
        // caught. The number is then older, and the raise is the later one.
        if (!sequence || (counted && counted->sequence > *sequence)) {
            return counted;
        }
        const auto found = std::ranges::find(raised, *sequence, &Raised::sequence);
        return found == raised.end() ? std::nullopt : std::optional{*found};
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
        // The node that raised it completed, so it handled the failure.
        if (counted && std::uncaught_exceptions() == in_flight &&
            counted->operation.graph == node.graph_value() &&
            counted->operation.slot == static_cast<std::size_t>(node.node_index())) {
            counted.reset();
        }
    }
};

} // namespace hglrt::detail

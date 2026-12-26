// ERR-4, ERR-8: identify the operation that raised an HGL failure before
// hgraph unwinds a nested graph or attaches a propagated error's context.
#pragma once

#include <hglrt/failure.h>

#include <hgraph/runtime/graph.h>
#include <hgraph/runtime/lifecycle_observer.h>
#include <hgraph/types/generated.h>

#include <cstddef>
#include <exception>
#include <map>
#include <optional>
#include <source_location>
#include <utility>
#include <vector>

namespace hglrt::detail {

// ERR-8.1: the initial try host starts with its parent. Consume its
// error at the end of that node's evaluation, before any parent sibling
// can run. Only the public result copy waits for key observers.
struct InitialHosts : hgraph::LifecycleObserver {
    std::map<const void*, std::size_t> results;
    // ERR-17: SDK lifecycle notifications do not propagate exceptions.
    // Keep the first escaping failure until an ordinary node can throw it.
    std::exception_ptr escaping;

    void rethrow_if_failed() const {
        if (escaping) {
            std::rethrow_exception(escaping);
        }
    }

    void on_after_node_evaluation(const hgraph::NodeView& node) override;
};

struct CaptureRun final : InitialHosts {
    struct Operation {
        hgraph::GraphValue* graph = nullptr;
        std::size_t slot = 0;
        bool hook = false;
    };

    inline static thread_local CaptureRun* active = nullptr;
    CaptureRun* previous = std::exchange(active, this);
    bool needed = false;
    Operation current;
    // ERR-17.6: cleanup can raise again before the SDK returns the
    // original error. Record its operation and location as one event.
    struct Raised {
        Operation operation;
        bool propagated;
        std::source_location where;
    };
    std::optional<Raised> pending;
    const int in_flight = std::uncaught_exceptions();

    // A stopped try child must be switched out before its host can run
    // again. Queue the selector in its own graph, without making another
    // cycle due. A containing branch can disappear before that evaluation.
    std::map<hgraph::GraphValue*, std::vector<std::size_t>> retiring;

    void retire(const hgraph::NodeView& selector) {
        retiring[selector.graph_value()].push_back(selector.node_index());
    }

    void on_before_graph_evaluation(const hgraph::GraphView& graph) override {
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

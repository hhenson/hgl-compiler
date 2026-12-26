// ERR-4, ERR-8: identify the operation that raised an HGL failure before
// hgraph unwinds a nested graph or attaches a propagated error's context.
#pragma once

#include <hgraph/runtime/graph.h>
#include <hgraph/runtime/lifecycle_observer.h>
#include <hgraph/types/generated.h>

#include <cstddef>
#include <utility>

namespace hglrt::detail {

struct CaptureRun final : hgraph::LifecycleObserver {
    struct Operation {
        hgraph::GraphValue* graph = nullptr;
        std::size_t slot = 0;
        bool hook = false;
    };

    inline static thread_local CaptureRun* active = nullptr;
    CaptureRun* previous = std::exchange(active, this);
    bool lifecycle_only;
    bool needed = false;
    Operation current;
    Operation failed;

    explicit CaptureRun(bool empty) : lifecycle_only(empty) {}
    ~CaptureRun() override { active = previous; }
    CaptureRun(const CaptureRun&) = delete;
    CaptureRun& operator=(const CaptureRun&) = delete;

    void on_before_start_graph(const hgraph::GraphView&) override { current = {.hook = true}; }
    void on_before_stop_graph(const hgraph::GraphView&) override { current = {.hook = true}; }
    void on_before_node_evaluation(const hgraph::NodeView& node) override {
        current = {node.graph_value(), static_cast<std::size_t>(node.node_index()), false};
    }
};

} // namespace hglrt::detail

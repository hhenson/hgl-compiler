// The bound on the graph calls wired one inside another (composing.h).
#include <hglrt/composing.h>
#include <hglrt/failure.h>

#include <algorithm>
#include <cstdint>
#include <format>
#include <pthread.h>
#include <string>
#include <utility>

namespace hglrt {

namespace {

/// The graphs being wired on this thread, the outermost first.
thread_local std::vector<std::string_view> wiring_graphs;

/// The addresses a thread's stack lies between, both zero where the platform
/// does not say. A stack grows down, from `high`.
struct Stack {
    std::uintptr_t low = 0;
    std::uintptr_t high = 0;
};

Stack this_threads_stack() {
    Stack stack;
#if defined(__APPLE__)
    const pthread_t self = pthread_self();
    stack.high = reinterpret_cast<std::uintptr_t>(pthread_get_stackaddr_np(self));
    stack.low = stack.high - pthread_get_stacksize_np(self);
#else
    pthread_attr_t attributes;
    if (pthread_getattr_np(pthread_self(), &attributes) == 0) {
        void* low = nullptr;
        std::size_t size = 0;
        if (pthread_attr_getstack(&attributes, &low, &size) == 0) {
            stack.low = reinterpret_cast<std::uintptr_t>(low);
            stack.high = stack.low + size;
        }
        pthread_attr_destroy(&attributes);
    }
#endif
    return stack;
}

/// True where more than half of this thread's stack is used.
bool half_the_stack_is_used() {
    static thread_local const Stack stack = this_threads_stack();
    // The frame's address, as a sanitizer may keep a local off the stack.
    const auto here = reinterpret_cast<std::uintptr_t>(__builtin_frame_address(0));
    return here < stack.high && stack.high - here > (stack.high - stack.low) / 2;
}

/// The graphs that would be wired inside themselves were `graph` called next,
/// each once, the outermost first; empty where none would be.
std::string repeating(std::string_view graph) {
    std::vector<std::string_view> chain = wiring_graphs;
    chain.push_back(graph);
    std::vector<std::string_view> found;
    std::string listed;
    for (auto at = chain.begin(); at != chain.end(); ++at) {
        if (std::find(found.begin(), found.end(), *at) == found.end() &&
            std::find(at + 1, chain.end(), *at) != chain.end()) {
            listed += std::format("{}`{}`", found.empty() ? "" : ", ", *at);
            found.push_back(*at);
        }
    }
    return listed;
}

/// Fails for the call of `graph` that passes the bound, which `bound` says.
[[noreturn]] void too_deep(std::string_view graph, std::string bound, std::source_location where) {
    std::string message =
        std::format("graph calls are wired one inside another past {}, at the call of `{}` in `{}`",
                    bound, graph, wiring_graphs.back());
    if (const std::string repeated = repeating(graph); !repeated.empty()) {
        message += "; the graphs that repeat: " + repeated;
    }
    fail(codes::graph_depth_limit, std::move(message), where);
}

} // namespace

ComposedGraph::ComposedGraph(std::string_view graph, std::source_location where) {
    // The outermost graph is wired inside no other.
    if (!wiring_graphs.empty()) {
        if (wiring_graphs.size() >= graph_depth_limit) {
            too_deep(graph, std::format("the bound of {}", graph_depth_limit), where);
        }
        if (half_the_stack_is_used()) {
            too_deep(graph,
                     std::format("what half of the stack holds, {} deep", wiring_graphs.size()),
                     where);
        }
    }
    wiring_graphs.push_back(graph);
}

ComposedGraph::~ComposedGraph() {
    wiring_graphs.pop_back();
}

namespace detail {

std::vector<std::string_view> graphs_being_wired() {
    return wiring_graphs;
}

WiredWithin::WiredWithin(std::vector<std::string_view> within)
    : before_(std::exchange(wiring_graphs, std::move(within))) {}

WiredWithin::~WiredWithin() {
    wiring_graphs = std::move(before_);
}

} // namespace detail

} // namespace hglrt

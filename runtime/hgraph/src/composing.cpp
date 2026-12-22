// The bound on the graph calls wired one inside another (composing.h).
#include <hglrt/composing.h>
#include <hglrt/failure.h>

#include <algorithm>
#include <cstdint>
#include <format>
#include <optional>
#include <pthread.h>
#include <string>
#include <utility>

namespace hglrt {

namespace {

/// The graphs being wired on this thread, the outermost first.
thread_local std::vector<std::string_view> wiring_graphs;

using detail::Stack;

/// The addresses this thread's stack lies between; none where the platform
/// does not say.
std::optional<Stack> this_threads_stack() {
#if defined(__APPLE__)
    const pthread_t self = pthread_self();
    const auto high = reinterpret_cast<std::uintptr_t>(pthread_get_stackaddr_np(self));
    return Stack{high - pthread_get_stacksize_np(self), high};
#else
    pthread_attr_t attributes;
    if (pthread_getattr_np(pthread_self(), &attributes) != 0) {
        return std::nullopt;
    }
    void* low = nullptr;
    std::size_t size = 0;
    const bool said = pthread_attr_getstack(&attributes, &low, &size) == 0;
    pthread_attr_destroy(&attributes);
    if (!said || low == nullptr || size == 0) {
        return std::nullopt;
    }
    const auto from = reinterpret_cast<std::uintptr_t>(low);
    return Stack{from, from + size};
#endif
}

/// The stack this thread's graphs are held to, found at its first graph.
std::optional<Stack>& held_to() {
    static thread_local std::optional<Stack> stack;
    return stack;
}

/// `found`, or where it is none a small stack that ends at `here`, an address
/// in use now: a bound that is too low fails a building, and none would end
/// the process.
Stack known_or_assumed(std::optional<Stack> found, std::uintptr_t here) {
    return found.value_or(Stack{here - std::min(here, detail::assumed_stack_size), here});
}

/// True where more than half of this thread's stack is used.
bool half_the_stack_is_used() {
    // The frame's address, as a sanitizer may keep a local off the stack.
    const auto here = reinterpret_cast<std::uintptr_t>(__builtin_frame_address(0));
    std::optional<Stack>& stack = held_to();
    if (!stack) {
        stack = known_or_assumed(this_threads_stack(), here);
    }
    return here < stack->high && stack->high - here > (stack->high - stack->low) / 2;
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
    std::string message = std::format(
        "graph calls are wired one inside another past {}, at the call of `{}`", bound, graph);
    // The outermost graph is called in no other.
    if (!wiring_graphs.empty()) {
        message += std::format(" in `{}`", wiring_graphs.back());
    }
    if (const std::string repeated = repeating(graph); !repeated.empty()) {
        message += "; the graphs that repeat: " + repeated;
    }
    fail(codes::graph_depth_limit, std::move(message), where);
}

} // namespace

ComposedGraph::ComposedGraph(std::string_view graph, std::source_location where) {
    if (wiring_graphs.size() >= graph_depth_limit) {
        too_deep(graph, std::format("the bound of {}", graph_depth_limit), where);
    }
    // The outermost graph too: what called it may have used the stack.
    if (half_the_stack_is_used()) {
        too_deep(graph, std::format("what half of the stack holds, {} deep", wiring_graphs.size()),
                 where);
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

WithinStack::WithinStack(std::optional<Stack> found)
    : before_(std::exchange(
          held_to(),
          known_or_assumed(found, reinterpret_cast<std::uintptr_t>(__builtin_frame_address(0))))) {}

WithinStack::~WithinStack() {
    held_to() = before_;
}

} // namespace detail

} // namespace hglrt

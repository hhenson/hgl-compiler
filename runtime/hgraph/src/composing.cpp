// The bound on the graph calls wired one inside another (composing.h).
#include <hglrt/calls.h>
#include <hglrt/composing.h>
#include <hgraph/types/graph_wiring.h>
#include <hglrt/failure.h>

#include <algorithm>
#include <atomic>
#include <cstdint>
#include <format>
#include <optional>
#include <pthread.h>
#include <span>
#include <string>
#include <utility>

namespace hglrt {

// The shared library and the generated units enter the same wiring scope.
thread_local Calls* Calls::current_ = nullptr;

std::size_t detail::producer_id() {
    static std::atomic_size_t next{1};
    return next.fetch_add(1, std::memory_order_relaxed);
}

namespace detail {

// FN-3, TIME-10. WiringPortRef exposes the path but the slot of a boundary
// source is opaque. Match the source with a boundary made for each incoming
// slot. Strip the path on both sides, since the child appends it separately.
// The private wiring interns only these scalar-free slot markers. It never
// receives an HGL node, is never run and dies with the child composition.
struct BoundarySlots {
    using Schema = hgraph::TS<hgraph::Int>;
    struct Marker {
        static constexpr auto name = "hgl.boundary_slot";
        static void eval(hgraph::In<"input", Schema> input, hgraph::Out<Schema> out) {
            out.set(static_cast<hgraph::Int>(input.value()));
        }
    };

    hgraph::Wiring wiring;
    std::unordered_map<const hgraph::WiringInstance*, std::size_t> indices;

    const hgraph::WiringInstance* marker(const PortRef& source) {
        const hgraph::Port<Schema> input{wiring, source};
        return hgraph::wire<Marker>(wiring, input).erased().peered_node();
    }

    explicit BoundarySlots(std::size_t count) {
        const auto* schema = hgraph::schema_descriptor<Schema>::ts_meta();
        for (std::size_t i = 0; i < count; ++i) {
            indices.emplace(marker(PortRef::boundary_source(i, {}, schema)), i);
        }
    }
};

std::size_t Connections::boundary_slot(const PortRef& port) {
    if (!slots) slots = std::make_shared<BoundarySlots>(inputs.size());
    const auto* schema = hgraph::schema_descriptor<BoundarySlots::Schema>::ts_meta();
    const auto* marker = slots->marker(port.projected_boundary_source({}, schema));
    // A child can capture additional sources while its body is composed.
    return slots->indices.try_emplace(marker, inputs.size()).first->second;
}

} // namespace detail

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
/// Never inlined, so that its frame lies past its caller's.
[[gnu::noinline]] bool half_the_stack_is_used() {
    // The frame's address, as a sanitizer may keep a local off the stack.
    const auto here = reinterpret_cast<std::uintptr_t>(__builtin_frame_address(0));
    std::optional<Stack>& stack = held_to();
    if (!stack) {
        stack = known_or_assumed(this_threads_stack(), here);
    }
    return here < stack->high && stack->high - here > (stack->high - stack->low) / 2;
}

/// The graphs of `chain` that are wired inside themselves, each once, the
/// outermost first; empty where none is.
std::string repeating(std::span<const std::string_view> chain) {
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

/// Fails for the call of the last graph of `chain`, inside those before it,
/// that passes the bound, which `bound` says.
[[noreturn]] void too_deep(std::span<const std::string_view> chain, std::string_view bound,
                           std::source_location where) {
    std::string message =
        std::format("graph calls are wired one inside another past {}, at the call of `{}`", bound,
                    chain.back());
    // The outermost graph is called in no other.
    if (chain.size() > 1) {
        message += std::format(" in `{}`", chain[chain.size() - 2]);
    }
    if (const std::string repeated = repeating(chain); !repeated.empty()) {
        message += "; the graphs that repeat: " + repeated;
    }
    fail(codes::graph_depth_limit, std::move(message), where);
}

/// [`too_deep`] where half of the stack is used.
[[noreturn]] void past_half_the_stack(std::span<const std::string_view> chain,
                                      std::source_location where) {
    too_deep(chain, std::format("what half of the stack holds, {} deep", chain.size() - 1), where);
}

/// The graphs being wired, and `graph` called next.
std::vector<std::string_view> with_next(std::string_view graph) {
    std::vector<std::string_view> chain = wiring_graphs;
    chain.push_back(graph);
    return chain;
}

} // namespace

ComposedGraph::ComposedGraph(std::string_view graph, std::source_location where) {
    if (wiring_graphs.size() >= graph_depth_limit) {
        too_deep(with_next(graph), std::format("the bound of {}", graph_depth_limit), where);
    }
    // The outermost graph too: what called it may have used the stack.
    if (half_the_stack_is_used()) {
        past_half_the_stack(with_next(graph), where);
    }
    wiring_graphs.push_back(graph);
}

ComposedGraph::~ComposedGraph() {
    wiring_graphs.pop_back();
}

void check_graph_body(std::source_location where) {
    if (wiring_graphs.size() > 1 && half_the_stack_is_used()) {
        past_half_the_stack(wiring_graphs, where);
    }
}

namespace detail {

hgraph::WiringPortRef add_unique(hgraph::Wiring& wiring, std::type_index type, hgraph::NodeBuilder builder,
                                 std::span<const hgraph::WiringPortRef> inputs, hgraph::Value scalars) {
    // SVC-51, EXPR-9: build the input endpoint from the sources as `wire` does,
    // so a structural port (e.g. a struct literal at a `publish` call) wires
    // each field's source rather than assuming one peered output.
    const auto* node = builder.type().schema();
    builder.input_endpoint(hgraph::graph_wiring_detail::input_endpoint_for_sources(
        node != nullptr ? node->input_schema : nullptr, inputs));
    return wiring.add_unique_node(type, std::move(builder), inputs, std::move(scalars));
}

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

// The bound on the graph calls being wired one inside another (FN-3, RUN-4).
//
// Wiring composes what a graph calls, so a graph that calls itself nests one
// `compose` inside another until a value ends the calls. Where none does, or
// not soon enough, the calls would use up the stack and the process would
// end. So each generated `compose` counts its graph here, and the building
// fails with `graph.depth_limit` while there is stack left.
#pragma once

#include <cstddef>
#include <cstdint>
#include <optional>
#include <source_location>
#include <string_view>
#include <vector>

namespace hglrt {

/// The most graph calls wired one inside another, the outermost among them.
/// The specification gives no number, as GEN-13d gives none for instances.
/// A graph with a large body needs more stack for each call, so the building
/// also fails where half of the thread's stack is used, however few the
/// calls: the other half is left to run what was built.
inline constexpr std::size_t graph_depth_limit = 512;

/// A graph being wired: the first statement of each generated `compose`,
/// which counts the graph until the `compose` ends. The `compose` then calls
/// the graph's body, a function of its own that is never inlined: a function
/// takes its whole frame as it is entered, so a large body that checked the
/// stack itself would do so too late.
class ComposedGraph {
  public:
    /// Counts `graph`, its name a literal. A call that passes the bound, the
    /// outermost among them, fails with `graph.depth_limit`, raised at `where`.
    explicit ComposedGraph(std::string_view graph,
                           std::source_location where = std::source_location::current());
    ~ComposedGraph();
    ComposedGraph(const ComposedGraph&) = delete;
    ComposedGraph& operator=(const ComposedGraph&) = delete;
};

/// The first statement of each generated graph body, before its `expect`
/// lines and its wiring: checks the stack again, with the body's own frame
/// taken. What the body calls next, a value function say, makes no check of
/// its own. The graph is not counted again. Fails with `graph.depth_limit`,
/// raised at `where`, for a graph wired inside another; the outermost graph's
/// frame may be more than half of the stack.
void check_graph_body(std::source_location where = std::source_location::current());

namespace detail {
/// The names of the graphs being wired on this thread, the outermost first.
[[nodiscard]] std::vector<std::string_view> graphs_being_wired();

/// Stands `within` in place of the thread's graphs being wired, while a child
/// built later than the graph around it is composed (FN-9): the child is
/// wired as deep as that graph is.
class WiredWithin {
  public:
    explicit WiredWithin(std::vector<std::string_view> within);
    ~WiredWithin();
    WiredWithin(const WiredWithin&) = delete;
    WiredWithin& operator=(const WiredWithin&) = delete;

  private:
    std::vector<std::string_view> before_;
};

/// The addresses a thread's stack lies between. It grows down, from `high`.
struct Stack {
    std::uintptr_t low = 0;
    std::uintptr_t high = 0;
};

/// The size, in bytes, taken for a thread's stack where the platform does not
/// say what it is, counted from the thread's first graph. No platform's
/// default for a program's main thread is smaller.
inline constexpr std::uintptr_t assumed_stack_size = 1024 * 1024;

/// Holds this thread's graphs to the stack `found`, as if the platform had
/// said it; none is a platform that does not say. For the unit tests.
class WithinStack {
  public:
    explicit WithinStack(std::optional<Stack> found);
    ~WithinStack();
    WithinStack(const WithinStack&) = delete;
    WithinStack& operator=(const WithinStack&) = delete;

  private:
    std::optional<Stack> before_;
};
} // namespace detail

} // namespace hglrt

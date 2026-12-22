// The bound on the graph calls being wired one inside another (FN-3, RUN-4).
//
// Wiring composes what a graph calls, so a graph that calls itself nests one
// `compose` inside another until a value ends the calls. Where none does, or
// not soon enough, the calls would use up the stack and the process would
// end. So each generated `compose` counts its graph here, and the building
// fails with `graph.depth_limit` while there is stack left.
#pragma once

#include <cstddef>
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
/// which counts the graph until the `compose` ends.
class ComposedGraph {
  public:
    /// Counts `graph`, its name a literal. A call of a graph inside another
    /// that passes the bound fails with `graph.depth_limit`, raised at
    /// `where`.
    explicit ComposedGraph(std::string_view graph,
                           std::source_location where = std::source_location::current());
    ~ComposedGraph();
    ComposedGraph(const ComposedGraph&) = delete;
    ComposedGraph& operator=(const ComposedGraph&) = delete;
};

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
} // namespace detail

} // namespace hglrt

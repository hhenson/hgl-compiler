// The previous validity of lists and their composite positions in this cycle.
// The HGL writer records it before growing the list or clearing its storage.
#pragma once

#include <hgraph/types/time_series/ts_data/base_view.h>

#include <cstddef>
#include <optional>
#include <unordered_map>

namespace hglrt::detail {

/// Per-run, per-cycle evidence for TIME-3, END-7 and ERR-8. A reader that
/// missed an evaluation can still tell whether the producer held [].
class ListGrowth {
  public:
    ListGrowth();
    ~ListGrowth();
    ListGrowth(const ListGrowth&) = delete;
    ListGrowth& operator=(const ListGrowth&) = delete;

    /// Records an owned list's validity before a clear or growth from zero.
    static void record(const hgraph::TSDataView& list, hgraph::DateTime now);
    /// Reads that evidence for the same list in the same cycle, when known.
    [[nodiscard]] static std::optional<bool> was_valid(const hgraph::TSDataView& list, hgraph::DateTime now);

    /// TIME-7, END-5: writers create the sparse record, readers only consult it.
    using Positions = std::unordered_map<std::size_t, bool>;
    static Positions* positions(const hgraph::TSDataView& list, hgraph::DateTime now, bool create);

  private:
    void begin_cycle(hgraph::DateTime now);
    std::unordered_map<const void*, Positions> positions_;
    ListGrowth* previous_;
    hgraph::DateTime time_{hgraph::MIN_DT};
    std::unordered_map<const void*, bool> lists_;
};

} // namespace hglrt::detail

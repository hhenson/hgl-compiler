// The previous validity of a list that grew from zero in the current cycle.
// The HGL writer records it before growing the list or clearing its storage.
#pragma once

#include <hgraph/types/time_series/ts_data/base_view.h>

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

  private:
    ListGrowth* previous_;
    hgraph::DateTime time_{hgraph::MIN_DT};
    std::unordered_map<const void*, bool> lists_;
};

} // namespace hglrt::detail

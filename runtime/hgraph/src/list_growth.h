// The previous validity of a zero-length list that grew in the current cycle.
// The HGL publisher sees it before the resize overwrites hgraph's evidence.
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

    /// Records the validity an owned list had before its first resize.
    static void record(const hgraph::TSDataView& list, hgraph::DateTime now);
    /// Reads that evidence for the same list in the same cycle, when known.
    [[nodiscard]] static std::optional<bool> was_empty(const hgraph::TSDataView& list, hgraph::DateTime now);

  private:
    ListGrowth* previous_;
    hgraph::DateTime time_{hgraph::MIN_DT};
    std::unordered_map<const void*, bool> lists_;
};

} // namespace hglrt::detail

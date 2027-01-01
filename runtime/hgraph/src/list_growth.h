// The previous validity of lists and dictionaries, of the composite positions
// of lists and of the parts of structs and tuples in this cycle. The HGL writer records it before
// changing the list or giving a part its first value.
#pragma once

#include <hgraph/runtime/graph.h>
#include <hgraph/types/time_series/ts_data/base_view.h>

#include <cstddef>
#include <optional>
#include <unordered_map>
#include <unordered_set>

namespace hglrt::detail {

#ifdef HGLRT_COUNT_COPY_VISITS
/// MAP-6: position probes before filtering by modification or validity.
struct CopyVisits {
    std::size_t withdrawals = 0;
    std::size_t vacancies = 0;
};

/// Shared by the runtime and its test on the evaluation thread.
CopyVisits& copy_visits();
#endif

/// TYPE-16: whether the type contains a growing list, possibly without a value.
bool can_hold_size(const hgraph::TSValueTypeMetaData& schema);

/// Per-run, per-cycle evidence for TIME-3, END-7 and ERR-8. A reader that
/// missed an evaluation can still tell whether the producer held [].
class ListGrowth {
  public:
    ListGrowth();
    ~ListGrowth();
    ListGrowth(const ListGrowth&) = delete;
    ListGrowth& operator=(const ListGrowth&) = delete;

    /// Records the validity of an owned growing list or dictionary before its
    /// first mutation.
    static void record(const hgraph::TSDataView& list, hgraph::DateTime now);
    /// Reads that evidence for the same one in the same cycle, when known.
    [[nodiscard]] static std::optional<bool> was_valid(const hgraph::TSDataView& list, hgraph::DateTime now);
    /// CTRL-13.4: the size of the growing list `list` before that mutation, when known.
    [[nodiscard]] static std::optional<std::size_t> size_before(const hgraph::TSDataView& list, hgraph::DateTime now);

    /// TIME-7, END-5: readers check these rows for nested resizes, so writers
    /// must also record a drop when restoring the row itself can be quiet.
    static constexpr bool tracks_positions(hgraph::TSTypeKind kind) {
        return kind == hgraph::TSTypeKind::TSL || kind == hgraph::TSTypeKind::TSB ||
               kind == hgraph::TSTypeKind::TSD;
    }

    /// TIME-7, END-5: writers create the sparse record, readers only consult it.
    struct Positions {
        std::unordered_map<std::size_t, bool> before;
        /// A restored position can hold an empty value without ticking itself.
        std::optional<std::size_t> first_dropped;
    };
    static Positions* positions(const hgraph::TSDataView& list, hgraph::DateTime now, bool create);

    /// END-3: records that `part`, which holds no value, held none before the cycle
    /// `now` either, unless it was cleared in it. hgraph keeps the time of a part's
    /// last publication alone, so its first one cannot be told afterwards.
    static void record_vacant(const hgraph::TSDataView& part, hgraph::DateTime now);
    [[nodiscard]] static bool was_vacant(const hgraph::TSDataView& part, hgraph::DateTime now);

    /// CTRL-13.5: the terminal of a branch that starts in this cycle. Its
    /// first input still has the publication before switch reconciliation.
    static void record_terminal(const hgraph::TSDataView& result, hgraph::DateTime now, hgraph::NodePtr terminal);
    /// CTRL-13.6: only a branch selected after a gap uses that original publication.
    static void record_restart(const hgraph::TSDataView& result, hgraph::DateTime now);
    struct Restart {
        bool after_gap = false;
        std::optional<hgraph::NodePtr> terminal;
    };
    static Restart restart(const hgraph::TSDataView& result, hgraph::DateTime now);

  private:
    /// What a list or a dictionary was before its first mutation of the cycle. Only
    /// a growing list has a size here.
    struct Recorded {
        bool valid;
        std::size_t size;
    };
    static const Recorded* recorded(const hgraph::TSDataView& list, hgraph::DateTime now);
    void begin_cycle(hgraph::DateTime now);
    /// By the address of the tracking record, as `vacant_` is. hgraph gives the
    /// scalars, structs, tuples and fixed lists inside one output the `data()` of that
    /// output, and each a tracking record of its own (END-3). The record stays where it
    /// is for the cycle: hgraph keeps a dropped position or entry until the cycle ends.
    std::unordered_map<const void*, Positions> positions_;
    ListGrowth* previous_;
    hgraph::DateTime time_{hgraph::MIN_DT};
    /// By `data()`: a growing list and a dictionary have storage of their own.
    std::unordered_map<const void*, Recorded> lists_;
    std::unordered_set<const void*> vacant_;
    std::unordered_map<const void*, Restart> restarts_;
};

} // namespace hglrt::detail

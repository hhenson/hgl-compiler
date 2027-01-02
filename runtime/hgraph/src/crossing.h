// TIME-7, ERR-7, RED-5: the same recursive representation also carries
// same-cycle struct samples across capture hosts and ordered steps.
// What crosses the feedback of a `publish` (SVC-53, item 7; core's CSVC-5,
// item 6, and CSVC-46): how the far dictionary must change to hold, one
// smallest step later, what the near one holds. Private to libhglrt.
//
// hgraph's own feedback is not used: its delta has no place for a field that
// lost its value, and it does not sample a window inside an entry that joins.
#pragma once

#include <hgraph/types/time_series/ts_input.h>
#include <hgraph/types/time_series/ts_output.h>
#include <hgraph/types/value/value.h>

#include <cstddef>
#include <cstdint>
#include <optional>
#include <set>
#include <utility>
#include <vector>

namespace hglrt::services::detail {

/// What one part of the dictionary changes by, at any depth.
struct Crossing {
    enum class Kind {
        /// It has no value from now on. A dictionary can still hold keys, which
        /// `keyed` has (SET-1).
        withdrawn,
        /// It takes the place of what the window held, with no delta (TYPE-11).
        sample,
        /// A value arrives in the window (END-9).
        arrival,
        /// A value of a `TS`.
        value,
        /// The members that a set gains and loses.
        members,
        /// The parts of a struct, a tuple or a list.
        indexed,
        /// The entries of a dictionary.
        keyed,
    };

    Kind kind;
    /// The value, the value that arrives, or the list of what a window holds.
    std::optional<hgraph::Value> value{};
    /// What a window held before the value that arrives, where the far one has
    /// none of it: first the value that left in that cycle, if one did (END-9).
    std::optional<hgraph::Value> history{};
    /// When each value of a sample, or of `history`, arrived for the far reader:
    /// one smallest step after it arrived for the near one.
    std::vector<hgraph::DateTime> times{};
    /// The window is empty before the value arrives.
    bool restart{false};
    std::vector<std::pair<std::size_t, Crossing>> parts{};
    std::vector<std::pair<hgraph::Value, Crossing>> entries{};
    std::vector<hgraph::Value> added{};
    std::vector<hgraph::Value> removed{};
    /// The dictionary ticks, whether or not an entry of it does (END-4).
    bool ticked{false};
    /// END-9: a same-cycle snapshot can also have an arrival to send
    /// to a reader already following this window.
    std::optional<hgraph::Value> arrival{};
    /// The size of a list that has none in its type.
    std::optional<std::size_t> size{};
};

/// What `far`, which holds what `near` held one step before, changes by, or
/// none where it changes by nothing: where values only left a window by their
/// age, which leave the far one of themselves.
std::optional<Crossing> captured(const hgraph::TSInputView& near, const hgraph::TSInputView& far,
                                 const std::set<std::uint64_t>& rekeyed);

/// Count outer client visits during dictionary capture, including clients
/// discarded before delivery (SVC-53, CSVC-46).
std::size_t capture_visits(const hgraph::TSInputView& near, const hgraph::TSInputView& far,
                           const std::set<std::uint64_t>& rekeyed, bool sampled);

/// Changes `far` by `crossing`.
void deliver(const hgraph::TSOutputView& far, const Crossing& crossing);

} // namespace hglrt::services::detail

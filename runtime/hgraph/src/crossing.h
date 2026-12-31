// What crosses the feedback of a `publish` (SVC-53, item 7; core's CSVC-5,
// item 6, and CSVC-46): how the far dictionary must change to hold, one
// smallest step later, what the near one holds. Private to libhglrt.
//
// hgraph's own feedback is not used: its delta has no place for a field that
// lost its value, and it does not sample a window inside an entry that joins.
#pragma once

#include <hglrt/service_ids.h>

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
    /// What a window holds before the value that arrives, where the far one
    /// has none of it.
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
    /// The size of a list that has none in its type.
    std::optional<std::size_t> size{};
};

/// SVC-53, CSVC-46: visit the whole dictionary on a sample. Otherwise
/// include clients whose keys changed silently (SET-1) once, even if they
/// ticked too. Only the outer dictionary has client ids.
template <class Take>
void visit_clients(const hgraph::TSInputView& near, bool sampled, const std::set<std::uint64_t>& rekeyed,
                   Take take) {
    const auto entries = near.as_dict();
    if (sampled) {
        for (const auto& [key, child] : entries.items()) {
            take(key, child);
        }
        return;
    }
    if (near.modified()) {
        for (const auto& [key, child] : entries.modified_items()) {
            if (rekeyed.empty() || !rekeyed.contains(key.checked_as<requestor_id>().number)) {
                take(key, child);
            }
        }
    }
    for (const auto number : rekeyed) {
        const hgraph::Value key{requestor_id{number}};
        if (entries.contains(key.view())) {
            take(key.view(), entries.at(key.view()));
        }
    }
}

/// What `far`, which holds what `near` held one step before, changes by, or
/// none where it changes by nothing: where values only left a window by their
/// age, which leave the far one of themselves.
std::optional<Crossing> captured(const hgraph::TSInputView& near, const hgraph::TSInputView& far,
                                 const std::set<std::uint64_t>& rekeyed);

/// Changes `far` by `crossing`.
void deliver(const hgraph::TSOutputView& far, const Crossing& crossing);

} // namespace hglrt::services::detail

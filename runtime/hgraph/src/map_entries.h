// The writes of a dictionary's keys and entries that hgraph's own mutations do
// not have, shared by the copy of a map's result (map_entries.cpp) and by what
// crosses the feedback of a `publish` (crossing.cpp). Private to libhglrt.
#pragma once

#include <hglrt/keyed.h>

#include <optional>
#include <vector>

namespace hglrt::keyed_detail {

/// Whether `schema` has a dictionary in it, at any depth, whose keys
/// can change with no tick of what is around it (SET-1).
bool holds_dictionary(const hgraph::TSValueTypeMetaData& schema);

/// SET-1: whether a dictionary in `source`, at any depth, holds a key, with a
/// value or without one.
bool has_keys(const hgraph::TSInputView& source);

/// TYPE-16, SET-1: give the copy `target` the positions of `source`, and give
/// their number. A growing list has them with no value in any, as its
/// dictionaries can hold keys.
std::size_t match_size(const hgraph::TSOutputView& target, const hgraph::TSInputView& source);

/// SET-1, MAP-10: hold `key` with no value. Its key set ticks if the key is
/// new, and the dictionary itself does not.
hgraph::TSOutputView hold_key(const hgraph::TSOutputView& dictionary, const hgraph::ValueView& key);

/// Remove `key`. The dictionary ticks only if the entry had a value (TIME-7).
void drop_key(const hgraph::TSOutputView& dictionary, const hgraph::ValueView& key);

/// Remove keys missing from the input, except a valid extra key supplied
/// by an indexed write (IDX-7). Snapshot them before mutating the output.
void drop_absent(const hgraph::TSOutputView& target, const hgraph::TSDInputView& wanted,
                 const hgraph::ValueView& retained = {});

/// TIME-9: a dictionary with entries and no valid one is not valid. This wakes
/// its readers without a tick (TIME-3) and keeps the keys, which hgraph's own
/// `invalidate` would remove.
void withdraw_value(const hgraph::TSOutputView& dictionary);

/// Take the value of an entry that keeps its key (END-4, END-5).
void withdraw_entry(const hgraph::TSOutputView& entry);

/// SET-1: bring the keys of each dictionary in `target`, at any depth, in step
/// with those of `source`, where they changed with no tick. The parts that have
/// a value are left to the caller.
void forward_silent_keys(const hgraph::TSOutputView& target, const hgraph::TSInputView& source);

/// The samples of a window, oldest first, and when each arrived.
struct WindowHistory {
    hgraph::Value values;
    std::vector<hgraph::DateTime> times;
};

/// What `source` held before this cycle's arrival: first the value that left in
/// the cycle, if one did, or the arrival takes nothing out of a copy. It has no
/// value that a sample or a clear hides. None where it held nothing.
std::optional<WindowHistory> prior_samples(const hgraph::TSWInputView& source, hgraph::DateTime now);

/// Give the empty window `target` the samples `values`, which arrived at
/// `times`, with no tick: what an arrival written next is added to.
void restore_history(const hgraph::TSOutputView& target, hgraph::Value values, std::vector<hgraph::DateTime> times);

} // namespace hglrt::keyed_detail

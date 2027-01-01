// What an endpoint published or lost in the present cycle (TIME-3, END-4,
// END-5), by hgraph's record of the cycle's changes.

#include "list_growth.h"

#include <hglrt/endpoints.h>
#include <hglrt/timing.h>

#include <hgraph/types/time_series/ts_data/dict_view.h>
#include <hgraph/types/time_series/ts_data/indexed_view.h>
#include <hgraph/types/time_series/ts_data/ops.h>
#include <hgraph/types/time_series/ts_delta.h>
#include <hgraph/types/time_series/ts_input/detail.h>
#include <hgraph/types/time_series/ts_input/target_link.h>
#include <hgraph/types/time_series/ts_output/forwarding.h>

#include <algorithm>
#include <cstddef>
#include <optional>
#include <vector>

namespace hglrt {

#ifdef HGLRT_COUNT_COPY_VISITS
detail::CopyVisits& detail::copy_visits() {
    static thread_local CopyVisits visits;
    return visits;
}
#endif

/// Whether a value of `schema` has a growing list in it, at any depth, and so
/// can have a size and hold no value (TYPE-16).
bool detail::can_hold_size(const hgraph::TSValueTypeMetaData& schema) {
    switch (schema.kind) {
    case hgraph::TSTypeKind::TSD: return can_hold_size(*schema.element_ts());
    case hgraph::TSTypeKind::TSL: return schema.is_unbounded_tsl() || can_hold_size(*schema.element_ts());
    case hgraph::TSTypeKind::TSB:
        return std::any_of(schema.fields(), schema.fields() + schema.field_count(),
                           [](const auto& field) { return can_hold_size(*field.type); });
    default: return false;
    }
}

namespace {

thread_local detail::ListGrowth* list_growth = nullptr;

using detail::can_hold_size;

/// Whether `schema` is a dictionary whose entries can have a size and no value.
bool has_sized_entries(const hgraph::TSValueTypeMetaData& schema) {
    return schema.kind == hgraph::TSTypeKind::TSD && can_hold_size(*schema.element_ts());
}

/// Whether `schema` is, or has in it, such a dictionary.
bool holds_sized_entries(const hgraph::TSValueTypeMetaData& schema) {
    switch (schema.kind) {
    case hgraph::TSTypeKind::TSD: return can_hold_size(*schema.element_ts());
    case hgraph::TSTypeKind::TSL: return holds_sized_entries(*schema.element_ts());
    case hgraph::TSTypeKind::TSB:
        return std::any_of(schema.fields(), schema.fields() + schema.field_count(),
                           [](const auto& field) { return holds_sized_entries(*field.type); });
    default: return false;
    }
}

/// Validity by the schema (END-7): hgraph takes a struct or a tuple for valid
/// once a write reached it, whether or not a part of it holds a value, and so a
/// list of them. It takes a dictionary for valid whatever its entries hold.
bool holds_value(const hgraph::TSDataView& data) {
    if (!data.valid() || !data.has_current_value()) {
        return false;
    }
    const auto kind = data.schema()->kind;
    if (has_sized_entries(*data.schema())) {
        const auto entries = data.as_dict();
        if (entries.empty()) {
            return true;
        }
        // An entry written last is the likely one to hold a value.
        for (auto slot = entries.next_modified_slot(); slot != hgraph::TS_DATA_NO_CHILD_ID;
             slot = entries.next_modified_slot(slot)) {
            detail::count_slot();
            if (entries.slot_live(slot) && holds_value(entries.at_slot(slot))) {
                return true;
            }
        }
        // Then each other one. The slots come in the same order here and above.
        auto asked = entries.next_modified_slot();
        const auto capacity = entries.slot_capacity();
        for (std::size_t slot = 0; slot < capacity; ++slot) {
            detail::count_slot();
            if (slot == asked) {
                asked = entries.next_modified_slot(slot);
            } else if (entries.slot_live(slot) && holds_value(entries.at_slot(slot))) {
                return true;
            }
        }
        return false;
    }
    if (kind != hgraph::TSTypeKind::TSB && kind != hgraph::TSTypeKind::TSL) {
        return true;
    }
    const auto count = data.indexed_child_count();
    for (std::size_t index = 0; index < count; ++index) {
        if (holds_value(data.indexed_child_at(index))) {
            return true;
        }
    }
    // A published one that has no part is a value: an empty list, `tuple<>`,
    // a struct with no field.
    return count == 0;
}

bool lost_entry(const hgraph::TSDDataView& entries, std::size_t slot, hgraph::DateTime now);

/// Whether `data`, which holds no value, held one before the cycle `now`.
/// Nothing where the data does not say: a list cleared in the cycle no longer
/// tells whether one of its positions held a value. `empty` answers for a list
/// of no positions that was given some, which was empty, a value, or held none.
std::optional<bool> had_value(const hgraph::TSDataView& data, hgraph::DateTime now, bool empty) {
    if (!data.valid()) {
        return false;
    }
    const bool cleared = data.tracking().cleared_at(now);
    const auto kind = data.schema()->kind;
    if (has_sized_entries(*data.schema())) {
        // The writer's record also tells an empty dictionary, a value, from one
        // that was not valid. Without it, only the entries of the cycle can.
        if (const auto held = detail::ListGrowth::was_valid(data, now)) {
            return held;
        }
        if (cleared || !data.has_current_value()) {
            return cleared;
        }
        const auto entries = data.as_dict();
        if (entries.structural_delta_current(now)) {
            for (auto slot = entries.next_removed_slot(); slot != hgraph::TS_DATA_NO_CHILD_ID;
                 slot = entries.next_removed_slot(slot)) {
                detail::count_slot();
                if (lost_entry(entries, slot, now)) {
                    return true;
                }
            }
        }
        if (entries.modified(now)) {
            for (auto slot = entries.next_modified_slot(); slot != hgraph::TS_DATA_NO_CHILD_ID;
                 slot = entries.next_modified_slot(slot)) {
                detail::count_slot();
                if (entries.slot_live(slot) && had_value(entries.at_slot(slot), now, empty) == true) {
                    return true;
                }
            }
        }
        return false;
    }
    if (kind != hgraph::TSTypeKind::TSB && kind != hgraph::TSTypeKind::TSL) {
        return cleared;
    }
    // hgraph also marks a struct, a tuple or a list with no value as cleared,
    // so that mark is not asked: the parts say whether it held one (END-7).
    std::optional<bool> had{false};
    auto count = data.indexed_child_count();
    if (data.schema()->is_unbounded_tsl()) {
        const auto list = data.as_list();
        const auto before = list.previous_size(now);
        if (cleared) {
            // END-5, END-7: the writer saved the list's validity before
            // its slots went away. Its enclosing field may still be allocated.
            return detail::ListGrowth::was_valid(data, now);
        }
        if (before == 0 && count != 0) {
            return detail::ListGrowth::was_valid(data, now).value_or(empty);
        }
        // A position cut off keeps its value to the cycle's end.
        for (const auto& [index, child] : list.removed_items(now)) {
            const auto part = holds_value(child) ? std::optional{true} : had_value(child, now, empty);
            if (part == true) {
                return true;
            }
            if (!part.has_value()) {
                had = std::nullopt;
            }
        }
        // One added in the cycle held nothing before it.
        count = std::min(count, before);
    } else if (count == 0) {
        // A fixed list of size zero, `tuple<>` or a struct with no field has no
        // part to ask.
        return cleared;
    }
    for (std::size_t index = 0; index < count; ++index) {
        const auto part = had_value(data.indexed_child_at(index), now, empty);
        if (part == true) {
            return true;
        }
        if (!part.has_value()) {
            had = std::nullopt;
        }
    }
    return had;
}

/// Whether a part lost its value in the cycle `now`, `had` saying whether it
/// held one before. A clear can discard the slots that would have proved a
/// loss. An unbound part with no data supplies no evidence of one.
bool lost_value(const hgraph::TSDataView& part, std::optional<bool> had, hgraph::DateTime now) {
    return had == true || (!had.has_value() && part.valid() && part.tracking().cleared_at(now));
}

/// TIME-3, TIME-7: whether the entry at `slot`, which hgraph lists as removed,
/// held a value. hgraph lists a struct, a tuple, a list or a dictionary that a
/// write reached, one with a list that has only a size among them. The slot
/// keeps its child until the cycle ends.
bool lost_entry(const hgraph::TSDDataView& entries, std::size_t slot, hgraph::DateTime now) {
    if (!entries.slot_occupied(slot)) {
        return true;
    }
    const auto part = entries.at_slot(slot);
    if (!part.valid() || part.ops().is_target_link) {
        // A link does not say what its source held.
        return true;
    }
    const auto kind = part.schema()->kind;
    if (kind != hgraph::TSTypeKind::TSB && kind != hgraph::TSTypeKind::TSL &&
        !has_sized_entries(*part.schema())) {
        return true;
    }
    return holds_value(part) || lost_value(part, had_value(part, now, false), now);
}

/// END-5, END-7: a child with no value can still be allocated to keep
/// vacant list sizes. Its parent ticks only if the child held a value.
template <class View>
bool lost_part(const View& child) {
    const auto& part = child.data_view();
    const auto now = child.evaluation_time();
    const auto lost = [&] {
        if constexpr (requires { lost_in_cycle(child, false); }) {
            return lost_in_cycle(child, false);
        } else {
            return had_value(part, now, false);
        }
    }();
    return lost_value(part, lost, now);
}

template <class View>
bool changed(const View& view);

bool part_held_before(const hgraph::TSDataView& part, hgraph::DateTime now);

/// Whether the dictionary `data`, which held a value before the cycle `now` and
/// lost none with an entry, holds none now. It was empty, or was cleared, so the
/// cycle wrote each key that it has. With a key that the cycle did not write it
/// still holds what it held, and no entry is asked.
bool lost_to_keys(const hgraph::TSDDataView& data, hgraph::DateTime now) {
    const bool structural = data.structural_delta_current(now);
    std::size_t written = 0;
    if (structural) {
        for (auto slot = data.next_membership_added_slot(); slot != hgraph::TS_DATA_NO_CHILD_ID;
             slot = data.next_membership_added_slot(slot)) {
            detail::count_slot();
            written += data.slot_live(slot) ? 1 : 0;
        }
    }
    for (auto slot = data.next_modified_slot(); slot != hgraph::TS_DATA_NO_CHILD_ID;
         slot = data.next_modified_slot(slot)) {
        detail::count_slot();
        written += data.slot_live(slot) && !(structural && data.membership_slot_added(slot)) ? 1 : 0;
    }
    return written == data.size() && !holds_value(data.base());
}

/// Whether `view` was given another source in the cycle.
template <class View>
bool given_another(const View& view) {
    if constexpr (requires { view.delta_is_sampled_rebind(); }) {
        const auto* link = hgraph::detail::target_link_storage(view.input_data_view());
        return view.delta_is_sampled_rebind() ||
               (link != nullptr && link->structural_transition_active() &&
                link->structural_transition_time() == view.evaluation_time());
    } else {
        return false;
    }
}

/// TIME-3, TIME-7: whether a value came to `child`, changed in it or left it,
/// where `child` is or has in it a dictionary whose entries can have a size and
/// no value. It asks only what the cycle wrote: a dictionary can have any number
/// of such entries, and one that the cycle did not reach keeps its validity.
/// `before` is whether `child` held a value before the cycle, where the writer
/// kept that. Nothing for a child that has to be asked whole: one of another
/// form, one with no storage or cleared, one given another source, or a list
/// that got another size.
template <class View>
std::optional<bool> keyed_tick(const View& child, std::optional<bool> before) {
    const auto& part = child.data_view();
    if (!part.valid() || !holds_sized_entries(*part.schema()) || !part.has_current_value() ||
        given_another(child)) {
        return std::nullopt;
    }
    const auto now = child.evaluation_time();
    if (!child.modified()) {
        if constexpr (requires { child.is_bindable(); }) {
            if (!child.is_bindable()) {
                // Its parts have bindings of their own, and one can move alone.
                return changed(child) && !holds_value(part);
            }
        }
        return before == true ? std::nullopt : std::optional{false};
    }
    if (part.schema()->is_unbounded_tsl()) {
        const auto count = part.indexed_child_count();
        if (count == 0 || part.as_list().previous_size(now) != count) {
            return std::nullopt;
        }
    }
    if (changed(child)) {
        // A value that came and went in the cycle is no change.
        return before != false || holds_value(part);
    }
    if (part.schema()->kind != hgraph::TSTypeKind::TSD) {
        return false;
    }
    const bool held = before == true || detail::ListGrowth::was_valid(part, now) == true;
    return held && lost_to_keys(part.as_dict(), now);
}

/// `detail::held_nothing`: the record is of the data that `part` shows. None is
/// kept of a part that was given another source in the cycle.
template <class View>
bool was_vacant(const View& part) {
    const auto now = part.evaluation_time();
    const auto& data = part.data_view();
    const auto* link = hgraph::detail::target_link_storage(data);
    if (link == nullptr) {
        return detail::ListGrowth::was_vacant(data, now);
    }
    return link->structural_transition_time() != now &&
           detail::ListGrowth::was_vacant(link->producer_view(), now);
}

/// TIME-7: `changed` of a list that kept its size, whose positions have no parts.
/// It did not where all that the cycle did was to give values to positions that
/// had none and take them away again.
template <class View>
bool changed_positions(const View& view) {
    const auto list = view.as_list();
    const auto modified = list.modified_items();
    if (modified.begin() != modified.end()) {
        return true;
    }
    const auto count = view.data_view().indexed_child_count();
    bool cancelled = false;
    for (const std::size_t index : list.removed_positions()) {
        if (index >= count || !was_vacant(view.indexed_child_at(index))) {
            return true;
        }
        cancelled = true;
    }
    return !cancelled;
}

/// TIME-7, END-5, END-7: a write reached this valid endpoint. A held
/// sibling can keep it valid through a resize that published nothing.
/// Ask each part about its own publication or loss, down to the list
/// whose size changed. A sample gives the reader the whole value.
template <class View>
bool changed(const View& view) {
    if constexpr (requires { view.delta_is_sampled_rebind(); }) {
        if (view.delta_is_sampled_rebind()) {
            return true;
        }
    }
    const auto* schema = view.schema();
    if (schema->kind == hgraph::TSTypeKind::TSD) {
        // TIME-7, END-5: a value can come or go while its key stays.
        // Check the value delta, then only the entries written this cycle.
        // TIME-3: a key can also come or go with no value, or with only the
        // size of a list, so ask each entry that hgraph lists.
        const auto data = view.data_view().as_dict();
        const auto now = view.evaluation_time();
        const bool structural = data.structural_delta_current(now);
        bool listed = false;
        if (structural) {
            for (auto slot = data.next_added_slot(); slot != hgraph::TS_DATA_NO_CHILD_ID;
                 slot = data.next_added_slot(slot)) {
                detail::count_slot();
                if (!data.slot_occupied(slot)) {
                    return true;
                }
                if (const auto part = data.at_slot(slot); !part.valid() || holds_value(part)) {
                    return true;
                }
                listed = true;
            }
            for (auto slot = data.next_removed_slot(); slot != hgraph::TS_DATA_NO_CHILD_ID;
                 slot = data.next_removed_slot(slot)) {
                detail::count_slot();
                if (lost_entry(data, slot, now)) {
                    return true;
                }
                listed = true;
            }
            listed = listed || data.next_membership_added_slot() != hgraph::TS_DATA_NO_CHILD_ID ||
                     data.next_membership_removed_slot() != hgraph::TS_DATA_NO_CHILD_ID;
        }
        // A dictionary can publish on its own, including its first empty value.
        if (!data.modified(now) || (!listed && data.next_modified_slot() == hgraph::TS_DATA_NO_CHILD_ID)) {
            return !has_sized_entries(*schema) || holds_value(data.base());
        }
        const auto entries = view.as_dict();
        for (auto slot = data.next_modified_slot(); slot != hgraph::TS_DATA_NO_CHILD_ID;
             slot = data.next_modified_slot(slot)) {
            detail::count_slot();
            if (data.slot_live(slot)) {
                detail::count_probe();
                const auto child = entries.at(data.key_at_slot(slot));
                auto tick = keyed_tick(child, std::nullopt);
                if (!tick.has_value()) {
                    tick = holds_value(child.data_view()) ? changed(child) : lost_part(child);
                }
                if (*tick) {
                    return true;
                }
            }
        }
        // END-7: the last keys left, none with a value, and an empty dictionary
        // is valid. One that has keys and no value is not, and does not tick.
        return structural && data.empty();
    }
    if (schema->kind != hgraph::TSTypeKind::TSB && schema->kind != hgraph::TSTypeKind::TSL) {
        return true;
    }
    const auto& data = view.data_view();
    const auto count = data.indexed_child_count();
    const auto now = view.evaluation_time();
    if (count == 0 || (schema->is_unbounded_tsl() && data.as_list().previous_size(now) != count)) {
        return true;
    }
    if (schema->kind == hgraph::TSTypeKind::TSL &&
        !detail::ListGrowth::tracks_positions(schema->element_ts()->kind)) {
        return changed_positions(view);
    }
    const auto* positions = schema->kind == hgraph::TSTypeKind::TSL
                                ? detail::ListGrowth::positions(data, now, false)
                                : nullptr;
    for (std::size_t index = 0; index < count; ++index) {
        const auto child = view.indexed_child_at(index);
        const auto& part = child.data_view();
        std::optional<bool> before;
        if (positions) {
            if (const auto it = positions->before.find(index); it != positions->before.end()) {
                before = it->second;
            }
        }
        const bool dropped = positions && positions->first_dropped && index >= *positions->first_dropped;
        if (!dropped) {
            if (const auto tick = keyed_tick(child, before)) {
                if (*tick) {
                    return true;
                }
                continue;
            }
        }
        if (holds_value(part)) {
            // TIME-7, END-5: a shrink and regrowth can restore the original
            // size. Giving back a valid empty row publishes on the list
            // even when the row stays quiet and contributes no update.
            if (dropped) {
                return true;
            }
            if (child.modified() && changed(child)) {
                return true;
            }
            continue;
        }
        // A nested removal can leave the child allocated. Prefer the
        // writer's first observation where the list recorded the slot.
        if (before.has_value()) {
            if (*before) {
                return true;
            }
            continue;
        }
        // A fixed list that a selection forwards part by part has no record. A
        // position that got a value and lost it in the cycle is no change.
        if (lost_part(child) && (positions || schema->kind != hgraph::TSTypeKind::TSL ||
                                 detail::child_before_cycle(view, index) == detail::Before::Held ||
                                 part_held_before(part, now))) {
            return true;
        }
    }
    return false;
}

/// `keys_that_lost_a_value`, by the tests that `changed` makes for the wake.
template <class View>
std::vector<hgraph::Value> lost_keys(const View& dictionary) {
    std::vector<hgraph::Value> lost;
    const auto data = dictionary.data_view().as_dict();
    const auto entries = dictionary.as_dict();
    const auto now = dictionary.evaluation_time();
    const bool structural = data.structural_delta_current(now);
    if (structural) {
        for (auto slot = data.next_removed_slot(); slot != hgraph::TS_DATA_NO_CHILD_ID;
             slot = data.next_removed_slot(slot)) {
            detail::count_slot();
            if (!data.slot_occupied(slot)) {
                continue;
            }
            const auto key = data.key_at_slot(slot);
            // A key can come back in the cycle, or stay as its value leaves.
            if (data.slot_live(slot)) {
                detail::count_probe();
                if (holds_value(entries.at(key).data_view())) {
                    continue;
                }
            }
            if (lost_entry(data, slot, now)) {
                lost.emplace_back(key);
            }
        }
    }
    if (!data.modified(now)) {
        return lost;
    }
    for (auto slot = data.next_modified_slot(); slot != hgraph::TS_DATA_NO_CHILD_ID;
         slot = data.next_modified_slot(slot)) {
        detail::count_slot();
        if (!data.slot_live(slot) || (structural && data.slot_removed(slot))) {
            continue;
        }
        const auto key = data.key_at_slot(slot);
        detail::count_probe();
        const auto child = entries.at(key);
        if (holds_value(child.data_view())) {
            continue;
        }
        const auto tick = keyed_tick(child, std::nullopt);
        if (tick.has_value() ? *tick : lost_part(child)) {
            lost.emplace_back(key);
        }
    }
    return lost;
}

} // namespace

bool detail::holds_entry_value(const hgraph::TSDataView& data) { return holds_value(data); }

std::vector<hgraph::Value> detail::keys_that_lost_a_value(const hgraph::TSInputView& dictionary) {
    return lost_keys(dictionary);
}
std::vector<hgraph::Value> detail::keys_that_lost_a_value(const hgraph::TSOutputView& dictionary) {
    return lost_keys(dictionary);
}

bool detail::entry_is_held(const hgraph::TSInputView& entry) {
    return entry.valid() && (!can_hold_size(*entry.schema()) || holds_value(entry.data_view()));
}

bool detail::value_moved(const hgraph::TSInputView& view) {
    return keyed_tick(view, std::nullopt).value_or(true);
}

bool detail::published_change(const hgraph::TSInputView& view) { return changed(view); }
bool detail::published_change(const hgraph::TSOutputView& view) { return changed(view); }

detail::ListGrowth::ListGrowth() : previous_(list_growth) { list_growth = this; }
detail::ListGrowth::~ListGrowth() { list_growth = previous_; }

void detail::ListGrowth::begin_cycle(hgraph::DateTime now) {
    if (time_ != now) {
        lists_.clear();
        positions_.clear();
        vacant_.clear();
        restarts_.clear();
        time_ = now;
    }
}

detail::ListGrowth::Positions* detail::ListGrowth::positions(const hgraph::TSDataView& list,
                                                           hgraph::DateTime now, bool create) {
    if (!list_growth || !list.valid()) {
        return nullptr;
    }
    if (create) {
        list_growth->begin_cycle(now);
        return &list_growth->positions_[&list.tracking()];
    }
    auto& entries = list_growth->positions_;
    if (list_growth->time_ != now) {
        return nullptr;
    }
    if (const auto found = entries.find(&list.tracking()); found != entries.end()) {
        return &found->second;
    }
    // The writer's record is under the list that it owns. A growing list in the
    // result of a selection is a link to that one.
    const auto* link = hgraph::detail::target_link_storage(list);
    return link != nullptr && link->structural_transition_time() != now
               ? positions(link->producer_view(), now, false)
               : nullptr;
}

void detail::ListGrowth::record(const hgraph::TSDataView& list, hgraph::DateTime now) {
    // END-4, END-5: if the first observation came after a write, leave
    // the prior validity unknown for the reader's loss check.
    if (list_growth == nullptr || list.last_modified_time() == now || list.tracking().cleared_at(now)) {
        return;
    }
    const bool restructured = list.schema()->kind == hgraph::TSTypeKind::TSD
                                  ? list.as_dict().structural_delta_current(now)
                                  : list.as_list().structural_delta(now).time == now;
    if (restructured) {
        return;
    }
    list_growth->begin_cycle(now);
    // Keep the first observation even if the writer visits several positions.
    if (!list_growth->lists_.contains(list.data())) {
        const auto size = list.schema()->is_unbounded_tsl() ? list.indexed_child_count() : 0;
        list_growth->lists_.emplace(list.data(), Recorded{.valid = holds_value(list), .size = size});
    }
}

const detail::ListGrowth::Recorded* detail::ListGrowth::recorded(const hgraph::TSDataView& list,
                                                                hgraph::DateTime now) {
    if (list_growth == nullptr || list_growth->time_ != now) {
        return nullptr;
    }
    const auto found = list_growth->lists_.find(list.data());
    return found == list_growth->lists_.end() ? nullptr : &found->second;
}

std::optional<bool> detail::ListGrowth::was_valid(const hgraph::TSDataView& list, hgraph::DateTime now) {
    const auto* before = recorded(list, now);
    return before == nullptr ? std::nullopt : std::optional{before->valid};
}

std::optional<std::size_t> detail::ListGrowth::size_before(const hgraph::TSDataView& list, hgraph::DateTime now) {
    const auto* before = recorded(list, now);
    return before == nullptr ? std::nullopt : std::optional{before->size};
}

void detail::ListGrowth::record_vacant(const hgraph::TSDataView& part, hgraph::DateTime now) {
    if (list_growth == nullptr || part.tracking().cleared_at(now)) {
        return;
    }
    list_growth->begin_cycle(now);
    list_growth->vacant_.insert(&part.tracking());
}

bool detail::ListGrowth::was_vacant(const hgraph::TSDataView& part, hgraph::DateTime now) {
    return list_growth != nullptr && list_growth->time_ == now &&
           list_growth->vacant_.contains(&part.tracking());
}

void detail::ListGrowth::record_terminal(const hgraph::TSDataView& result, hgraph::DateTime now,
                                         hgraph::NodePtr terminal) {
    if (list_growth) {
        list_growth->begin_cycle(now);
        list_growth->restarts_[&result.tracking()].terminal = terminal;
    }
}

void detail::ListGrowth::record_restart(const hgraph::TSDataView& result, hgraph::DateTime now) {
    if (list_growth) {
        list_growth->begin_cycle(now);
        list_growth->restarts_[&result.tracking()].after_gap = true;
    }
}

detail::ListGrowth::Restart detail::ListGrowth::restart(const hgraph::TSDataView& result, hgraph::DateTime now) {
    if (list_growth && list_growth->time_ == now) {
        const auto found = list_growth->restarts_.find(&result.tracking());
        if (found != list_growth->restarts_.end() && found->second.after_gap) {
            return found->second;
        }
    }
    return {};
}

void detail::remember_vacant(const hgraph::TSOutputView& part) {
    const auto owner = hgraph::resolve_forwarding_source(part.borrowed_ref());
    if (owner.bound() && !owner.forwarding()) {
        ListGrowth::record_vacant(owner.data_view(), part.evaluation_time());
    }
}

void detail::remember_first_value(const hgraph::TSOutputView& target) {
    const auto* schema = target.schema();
    if (schema->is_unbounded_tsl()) {
        remember_list_value(target);
    } else if (schema->kind != hgraph::TSTypeKind::TSB && schema->kind != hgraph::TSTypeKind::TSL &&
               !target.valid()) {
        remember_vacant(target);
    }
}

void detail::remember_vacant_parts(const hgraph::TSOutputView& target, const hgraph::TSInputView& source,
                                   Copied copied) {
    const auto written = [copied](const hgraph::TSInputView& part) {
        return part.valid() && (copied == Copied::All || part.modified());
    };
    remember_first_value(target);
    switch (source.schema()->kind) {
    case hgraph::TSTypeKind::TSB:
    case hgraph::TSTypeKind::TSL: {
        // A position the target has not yet is new to its readers too.
        const auto count =
            std::min(source.data_view().indexed_child_count(), target.data_view().indexed_child_count());
        const auto remember = [&](std::size_t index) {
#ifdef HGLRT_COUNT_COPY_VISITS
            ++copy_visits().vacancies;
#endif
            if (const auto part = source.indexed_child_at(index); written(part)) {
                remember_vacant_parts(target.indexed_child_at(index), part, copied);
            }
        };
        // MAP-6, END-3: a continuing growing list owns its positions.
        // Samples and fixed composites can change the source of any part.
        if (copied == Copied::Changed && source.schema()->is_unbounded_tsl() &&
            !source.delta_is_sampled_rebind()) {
            const auto list = source.as_list();
            for (const auto& [index, child] : list.modified_items()) {
                static_cast<void>(child);
                if (index < count) {
                    remember(index);
                }
            }
        } else {
            for (std::size_t index = 0; index < count; ++index) {
                remember(index);
            }
        }
        return;
    }
    case hgraph::TSTypeKind::TSD: {
        remember_dictionary_value(target);
        const auto entries = target.as_dict();
        const auto parts = source.as_dict();
        const auto remember = [&](const auto& items) {
            for (const auto& [key, part] : items) {
                if (written(part) && entries.contains(key)) {
                    remember_vacant_parts(entries.at(key), part, copied);
                }
            }
        };
        if (copied == Copied::All) {
            remember(parts.items());
        } else {
            remember(parts.modified_items());
        }
        return;
    }
    default: return;
    }
}

void detail::forward_change(const hgraph::TSOutputView& target, const hgraph::TSInputView& source) {
    remember_vacant_parts(target, source, Copied::Changed);
    hgraph::forward_delta(target, source);
}

namespace {

using TargetLink = hgraph::detail::TSInputTargetLinkStorage;

/// Whether `link` was given another producer in the cycle, or sampled its own.
bool moved_in(const TargetLink& link, hgraph::DateTime now) {
    return link.structural_transition_time() == now;
}

bool part_held_before(const hgraph::TSDataView& part, hgraph::DateTime now);

/// CTRL-13.2: whether `shown`, the data a reader followed as the cycle `now`
/// began, held a value then. What its producer did to it in the cycle does not
/// count. A first value that no HGL writer recorded cannot be told from a held
/// one.
bool held_before(const hgraph::TSDataView& shown, hgraph::DateTime now) {
    if (!shown.valid() || detail::ListGrowth::was_vacant(shown, now)) {
        return false;
    }
    const auto* schema = shown.schema();
    if (schema->is_unbounded_tsl() || has_sized_entries(*schema)) {
        // The writer noted it before its first write of the cycle. A dictionary
        // can have entries, and so be valid to hgraph, and hold no value (END-7).
        if (const auto held = detail::ListGrowth::was_valid(shown, now)) {
            return *held;
        }
    } else if (schema->kind == hgraph::TSTypeKind::TSB || schema->kind == hgraph::TSTypeKind::TSL) {
        // END-7: each part says it, as a copy notes the first value of a part
        // and not of what holds it.
        const auto count = shown.indexed_child_count();
        for (std::size_t index = 0; index < count; ++index) {
            if (part_held_before(shown.indexed_child_at(index), now)) {
                return true;
            }
        }
        if (count != 0) {
            return false;
        }
    }
    return holds_value(shown) || had_value(shown, now, false).value_or(true);
}

/// The data that `part` of a source showed as the cycle `now` began: its own, or that
/// of the source which it followed then.
hgraph::TSDataView followed_before(const hgraph::TSDataView& part, hgraph::DateTime now) {
    const auto* link = hgraph::detail::target_link_storage(part);
    return link == nullptr        ? part.borrowed_ref()
           : moved_in(*link, now) ? link->previous_target_view()
                                  : link->producer_view();
}

/// `held_before` of a part of a source, which can follow a source of its own.
bool part_held_before(const hgraph::TSDataView& part, hgraph::DateTime now) {
    return held_before(followed_before(part, now), now);
}

/// Whether `data` is a growing list that was cleared in the cycle `now`, and not
/// written since.
bool list_cleared(const hgraph::TSDataView& data, hgraph::DateTime now) {
    return data.schema()->is_unbounded_tsl() && data.tracking().cleared_at(now);
}

/// Whether hgraph still has the memory of the position `place` of the growing list
/// `list`, in use or kept until the cycle ends. Its positions have no gap.
bool keeps_position(const hgraph::TSDataView& list, std::size_t place) {
    const auto& ops = static_cast<const hgraph::IndexedTSDataOps&>(list.ops());
    return ops.retained_element_memory_impl != nullptr &&
           ops.retained_element_memory_impl(ops.context, list.data(), place) != nullptr;
}

/// CTRL-13.4: the size that the list `list` had before the cycle `now`. A clear takes
/// the time of a growing list's last change, and with it hgraph's `previous_size`,
/// which is then the size after the clear. The positions stay until the cycle ends.
std::size_t size_before(const hgraph::TSDataView& list, hgraph::DateTime now) {
    if (!list_cleared(list, now) || list.ops().is_target_link) {
        return list.as_list().previous_size(now);
    }
    if (const auto size = detail::ListGrowth::size_before(list, now)) {
        return *size;
    }
    // No writer of this library reached the list itself before the clear, as where
    // what holds it was cleared. So it did not grow, and each position kept is one
    // that it had.
    std::size_t size = 0;
    while (keeps_position(list, size)) {
        ++size;
    }
    return size;
}

/// Whether the list `list`, cleared in the cycle `now`, had the position `place`
/// before it: `place < size_before(list, now)`, with no walk over the positions. Each
/// position of a list asks this, so a walk would take the square of its size.
bool had_position(const hgraph::TSDataView& list, std::size_t place, hgraph::DateTime now) {
    if (list.ops().is_target_link) {
        return place < list.as_list().previous_size(now);
    }
    const auto size = detail::ListGrowth::size_before(list, now);
    return size.has_value() ? place < *size : keeps_position(list, place);
}

/// CTRL-13.2: the data that the reader of `view` had there before it moved to another
/// source in the cycle, none where it did not move. hgraph's `sampled_move` tells it,
/// but for what is in a growing list that the source left behind cleared in the cycle:
/// hgraph counts no position of such a list. What is in an entry of a dictionary in a
/// list of that kind is not looked for.
hgraph::TSDataView moved_from(const hgraph::TSInputView& view) {
    if (auto before = view.sampled_move().prior; before.valid()) {
        return before;
    }
    const auto& data = view.data_view();
    if (!view.has_parent_input() || !data.valid()) {
        return {};
    }
    const auto parent = view.parent_input();
    if (!parent.is_bindable() || parent.schema()->kind == hgraph::TSTypeKind::TSD) {
        return {};
    }
    const auto now = view.evaluation_time();
    const auto around = moved_from(parent);
    if (!around.valid() || around.schema()->kind != parent.schema()->kind) {
        return {};
    }
    const bool cleared = list_cleared(around, now);
    if (!cleared && parent.sampled_move().prior.valid()) {
        // hgraph looked there, and the reader had nothing in this place.
        return {};
    }
    const auto place = data.child_id();
    const auto& shown = parent.data_view();
    if (place >= shown.indexed_child_count() || shown.indexed_child_at(place).data() != data.data()) {
        return {};
    }
    if (cleared) {
        return had_position(around, place, now) ? followed_before(around.as_list().retained_at(place), now)
                                                : hgraph::TSDataView{};
    }
    return place < around.indexed_child_count() ? followed_before(around.indexed_child_at(place), now)
                                                : hgraph::TSDataView{};
}

/// `detail::lost_its_value`: the cycle took a value from `part`, and the value was
/// there before it. A part that its writer gave a first value and then cleared lost
/// none (TIME-7, TYPE-16i).
template <class View>
bool lost_since_before(const View& part) {
    return lost_part(part) && part_held_before(part.data_view(), part.evaluation_time());
}

/// What the reader held through `link`, which moved in the cycle, and whose
/// source holds no value now. hgraph keeps the producer that the link left also
/// where neither one has a value, and `sampled_move` does not tell of it then.
detail::Before before_move(const TargetLink& link, hgraph::DateTime now) {
    if (link.previous_target_output().bound()) {
        return held_before(link.previous_target_view(), now) ? detail::Before::Held : detail::Before::Nothing;
    }
    // hgraph keeps no producer for a first source, nor for a sample of the
    // source that the link has already. The clear reached the second alone.
    return link.state()->producer_notified && link.last_sample_time != now ? detail::Before::Unmoved
                                                                          : detail::Before::Nothing;
}

/// The nearest link at or above `view` that `accept` takes, or null.
template <class F>
const TargetLink* link_above(const hgraph::TSInputView& view, F accept) {
    for (auto at = view.borrowed_ref();; at = at.parent_input()) {
        const auto* link = hgraph::detail::target_link_storage(at.input_data_view());
        if (link != nullptr && accept(*link)) {
            return link;
        }
        if (!at.has_parent_input() || !at.parent_input().is_bindable()) {
            return nullptr;
        }
    }
}

/// The link at or above `view` that a selection sampled in the cycle `now` with the
/// source that it had already (CTRL-13), or null. hgraph records no move of such a
/// link, as it records none of a first source. A binding older than the cycle was
/// told of its source (`note_held` in `control.cpp`, or a change of the source).
/// One made in the cycle came after that.
const TargetLink* resampled_above(const hgraph::TSInputView& view, hgraph::DateTime now) {
    const auto* link = link_above(view, [now](const TargetLink& at) { return at.last_sample_time == now; });
    return link != nullptr && !link->previous_target_output().bound() && link->state()->producer_notified ? link
                                                                                                          : nullptr;
}

/// The data of the source that the reader of `view` had before the cycle and was
/// given again in it, none where there is no such sample. What the source did in
/// the cycle is in its own record, as it is for a source that a reader left.
hgraph::TSDataView sampled_again(const hgraph::TSInputView& view) {
    const auto now = view.evaluation_time();
    const auto* sampled = resampled_above(view, now);
    if (sampled == nullptr) {
        // An entry or a position below such a sample can move by itself in the
        // cycle. Its own link knows what it followed, and nothing for a new one.
        if (!view.has_parent_input()) {
            return {};
        }
        const auto parent = view.parent_input();
        const auto shown = view.input_data_view();
        const auto* moved = hgraph::detail::target_link_storage(shown);
        return moved != nullptr && moved_in(*moved, now) && parent.is_bindable() &&
                       resampled_above(parent, now) != nullptr
                   ? moved->previous_target_view()
                   : hgraph::TSDataView{};
    }
    const auto& data = view.data_view();
    const auto* own = hgraph::detail::target_link_storage(data);
    if (own == nullptr) {
        return data.borrowed_ref();
    }
    return own == sampled || !moved_in(*own, now) ? own->producer_view() : own->previous_target_view();
}

/// CTRL-13.1: whether the entry of `entries` that shows `part` held a value before
/// the cycle `now`. hgraph's `slot_added` is of values, not of keys: it is true also
/// of a key that was there with no value and gets its first one in the cycle
/// (`membership_slot_added` is the one of keys).
bool entry_held_before(const hgraph::TSDDataView& entries, const hgraph::TSDataView& part,
                       hgraph::DateTime now) {
    const bool changed = entries.structural_delta_current(now);
    const auto place = part.child_id();
    if (place < entries.slot_capacity() && entries.slot_occupied(place) &&
        entries.at_slot(place).data() == part.data()) {
        return entries.slot_published(place) && !(changed && entries.slot_added(place));
    }
    // The entry follows a source of its own, as a map's result does, and `place` is
    // not its slot. It is new if a slot that got its first value follows that source.
    // A link that moved in the cycle is another entry's: `part` is what one that
    // moved had before.
    if (changed) {
        for (auto slot = entries.next_added_slot(); slot != hgraph::TS_DATA_NO_CHILD_ID;
             slot = entries.next_added_slot(slot)) {
            detail::count_slot();
            const auto added = entries.at_slot(slot);
            const auto* link = hgraph::detail::target_link_storage(added);
            if (link != nullptr && !moved_in(*link, now) && link->producer_view().data() == part.data()) {
                return false;
            }
        }
    }
    return true;
}

/// CTRL-13.1: whether the place of `view` in what holds it held a value before the
/// cycle, at every depth, where a selection samples the source that the reader has
/// already (`sampled_again`). An entry can be new in the cycle, and so can a position
/// of a growing list. The time of a publication does not tell: a source can publish
/// a value that it held. A position that was there with no value is told by its
/// writer (`writing_position`), which `held_before` asks. False also of a position
/// that follows a source of its own, which does not know its index here.
bool place_was_held(const hgraph::TSInputView& view) {
    if (!view.has_parent_input()) {
        return true;
    }
    const auto parent = view.parent_input();
    if (!parent.is_bindable()) {
        return true;
    }
    const auto around = sampled_again(parent);
    if (!around.valid()) {
        // The sample is of `view` alone.
        return true;
    }
    const auto now = view.evaluation_time();
    const auto part = sampled_again(view);
    if (around.schema()->kind == hgraph::TSTypeKind::TSD) {
        if (!entry_held_before(around.as_dict(), part, now)) {
            return false;
        }
    } else if (around.schema()->is_unbounded_tsl()) {
        const auto place = part.child_id();
        if (place >= around.as_list().previous_size(now) || place >= around.indexed_child_count() ||
            around.indexed_child_at(place).data() != part.data()) {
            return false;
        }
    }
    return place_was_held(parent);
}

/// END-7: whether the reader held a part of `child`, a struct, a tuple or a
/// fixed list whose parts each follow a source of their own.
bool part_was_held(const hgraph::TSInputView& child) {
    const auto* schema = child.schema();
    if (schema == nullptr || (schema->kind != hgraph::TSTypeKind::TSB &&
                              (schema->kind != hgraph::TSTypeKind::TSL || schema->is_unbounded_tsl()))) {
        return false;
    }
    const auto& data = child.data_view();
    if (!data.valid()) {
        return false;
    }
    const auto count = data.indexed_child_count();
    for (std::size_t index = 0; index < count; ++index) {
        if (detail::before_cycle(child, index) == detail::Before::Held) {
            return true;
        }
    }
    return false;
}

} // namespace

bool detail::lost_its_value(const hgraph::TSInputView& part) { return lost_since_before(part); }
bool detail::lost_its_value(const hgraph::TSOutputView& part) { return lost_since_before(part); }

bool detail::held_nothing(const hgraph::TSInputView& part) { return was_vacant(part); }
bool detail::held_nothing(const hgraph::TSOutputView& part) { return was_vacant(part); }

bool detail::entry_was_held(const hgraph::TSDataView& dictionary, std::size_t slot, hgraph::DateTime now) {
    if (!has_sized_entries(*dictionary.schema())) {
        return true;
    }
    const auto entries = dictionary.as_dict();
    return entries.slot_removed(slot) ? lost_entry(entries, slot, now) : part_held_before(entries.at_slot(slot), now);
}

hgraph::TSDataView detail::shown_before(const hgraph::TSInputView& view) {
    if (auto before = moved_from(view); before.valid()) {
        return before;
    }
    return sampled_again(view);
}

bool detail::held_a_value(const hgraph::TSInputView& child) {
    const auto now = child.evaluation_time();
    if (const auto before = moved_from(child); before.valid()) {
        return held_before(before, now);
    }
    // One that its source did not publish in the cycle is as it was.
    if (const auto before = sampled_again(child);
        before.valid() && (before.last_modified_time() != now || place_was_held(child)) &&
        held_before(before, now)) {
        return true;
    }
    // TIME-10: the parts of one followed through a reference move by themselves.
    return part_was_held(child);
}

detail::Before detail::before_cycle(const hgraph::TSInputView& parent, std::size_t index) {
    const auto now = parent.evaluation_time();
    const auto child = parent.indexed_child_at(index);
    if (!parent.is_bindable()) {
        // A child with a binding of its own.
        const auto projection = hgraph::detail::input_child_projection(parent.data_view(), index);
        const auto* link = hgraph::detail::target_link_storage(projection.target_link);
        if (link == nullptr) {
            return part_was_held(child) ? Before::Held : Before::Unmoved;
        }
        if (moved_in(*link, now)) {
            return before_move(*link, now);
        }
        // hgraph records a sample only of a source that has a value, and the
        // child's `delta_is_sampled_rebind` takes a clear for one. The binding
        // was never modified until its source first had a value. The link of a
        // growing list need not carry that time itself: its source's notice
        // also says that the link was there as the source changed.
        const bool told = link->tracking.last_modified_time != hgraph::MIN_DT || link->state()->producer_notified;
        return !told || link->last_sample_time == now ? Before::Nothing : Before::Unmoved;
    }
    // The reader moved from a source that has the child too, whole or in this
    // child alone.
    if (const auto before = moved_from(child); before.valid()) {
        return held_before(before, now) ? Before::Held : Before::Nothing;
    }
    // TIME-10: a struct or a fixed list followed through a reference has a link
    // for each child. The whole has then no sample of its own, so the child's
    // link is asked first. A child with no source is seen at a link above it.
    const auto* own = hgraph::detail::target_link_storage(child.input_data_view());
    if (own != nullptr && moved_in(*own, now) &&
        link_above(parent, [own](const TargetLink& link) { return &link == own; }) == nullptr) {
        return before_move(*own, now);
    }
    if (part_was_held(child)) {
        return Before::Held;
    }
    // One source for the whole: a child is sampled with it.
    if (!parent.delta_is_sampled_rebind()) {
        return Before::Unmoved;
    }
    // CTRL-13: a selection also samples the source that a continuing reader
    // has already, of which hgraph records no move, as it records none of a
    // first source. A binding older than the cycle was told of the change that
    // its source made in it. One made in the cycle came after that change.
    return resampled_above(parent, now) == nullptr ? Before::Nothing : Before::Unmoved;
}

std::optional<detail::ListBefore> detail::list_before(const hgraph::TSInputView& list) {
    const auto now = list.evaluation_time();
    const auto before = shown_before(list);
    if (!before.valid() || before.schema()->kind != hgraph::TSTypeKind::TSL) {
        return std::nullopt;
    }
    const auto items = before.as_list();
    ListBefore result;
    result.size = size_before(before, now);
    const auto live = before.indexed_child_count();
    for (std::size_t index = 0; index < result.size; ++index) {
        // A position cut off keeps its value to the cycle's end.
        const auto child = index < live ? before.indexed_child_at(index) : items.retained_at(index);
        if (part_held_before(child, now)) {
            result.held.push_back(index);
        }
    }
    // CTRL-13.6: from a list that held no value the reader held nothing, though
    // the list had positions.
    if (result.held.empty() && result.size != 0) {
        return std::nullopt;
    }
    return result;
}

namespace {

/// Whether `schema` is a struct, a tuple or a fixed list.
bool is_fixed_composite(const hgraph::TSValueTypeMetaData* schema) {
    return schema != nullptr && (schema->kind == hgraph::TSTypeKind::TSB ||
                                 (schema->kind == hgraph::TSTypeKind::TSL && !schema->is_unbounded_tsl()));
}

/// Calls `visit` with each part, down to the ones with no parts of their own,
/// that a struct, a tuple or a fixed list followed through a reference has a
/// link for. Stops where `visit` returns true, and returns whether one did.
template <class F>
bool any_linked_part(const hgraph::TSInputView& input, F visit) {
    const auto& data = input.data_view();
    if (!is_fixed_composite(input.schema()) || !data.valid() || !hgraph::detail::has_input_children(data)) {
        return false;
    }
    const auto count = data.indexed_child_count();
    for (std::size_t index = 0; index < count; ++index) {
        auto part = input.indexed_child_at(index);
        // A part that is a composite too can follow a reference of its own.
        const bool found = is_fixed_composite(part.schema()) ? any_linked_part(part, visit)
                                                             : part.is_bindable() && visit(part);
        if (found) {
            return true;
        }
    }
    return false;
}

} // namespace

void detail::watch_parts(const hgraph::TSInputView& input, bool watch) {
    any_linked_part(input, [watch](hgraph::TSInputView& part) {
        if (watch) {
            part.make_active();
        } else {
            part.make_passive();
        }
        return false;
    });
}

bool detail::has_unbound_part(const hgraph::TSInputView& input) {
    return any_linked_part(input, [](const hgraph::TSInputView& part) {
        // hgraph gives the part's own link here where it has no source.
        const auto* link = hgraph::detail::target_link_storage(part.input_data_view());
        return link != nullptr && !link->producer_view().valid();
    });
}

std::optional<bool> lost_in_cycle(const hgraph::TSInputView& input, bool empty) {
    const auto now = input.evaluation_time();
    const auto endpoint = input.input_data_view();
    const auto* link = hgraph::detail::target_link_storage(endpoint);
    if (link != nullptr && link->structural_transition_active() && link->structural_transition_time() == now) {
        const auto before = link->previous_target_view();
        if (!before.valid()) {
            return false;
        }
        if (!holds_value(before)) {
            return had_value(before, now, empty);
        }
        // A write to the departing target does not establish that the reader
        // held it before the switch (TIME-3, TIME-10).
        return before.last_modified_time() == now ? std::nullopt : std::optional{true};
    }
    const auto& data = input.data_view();
    const auto* schema = input.schema();
    if (schema != nullptr && (schema->kind == hgraph::TSTypeKind::TSB ||
                              (schema->kind == hgraph::TSTypeKind::TSL && !schema->is_unbounded_tsl()))) {
        if (!data.valid()) {
            return false;
        }
        const auto count = data.indexed_child_count();
        if (count == 0) {
            // With no child binding to walk, the composite's own clear
            // records whether it lost a valid empty value (END-5).
            return had_value(data, now, empty);
        }
        // A struct or a fixed list can be made of parts, each with a binding
        // of its own.
        std::optional<bool> lost{false};
        for (std::size_t index = 0; index < count; ++index) {
            const auto child = lost_in_cycle(input.indexed_child_at(index), empty);
            if (child == true) {
                return true;
            }
            if (!child.has_value()) {
                lost = std::nullopt;
            }
        }
        return lost;
    }
    if (!data.valid()) {
        // TIME-3, ERR-8: an empty forwarding endpoint alone supplies no
        // evidence of a withdrawal after an unrelated failure.
        const auto source = input.bound_output();
        if (source.bound() && source.forwarding()) {
            return false;
        }
        return std::nullopt;
    }
    return had_value(data, now, empty);
}

} // namespace hglrt

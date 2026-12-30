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

namespace hglrt {

namespace {

thread_local detail::ListGrowth* list_growth = nullptr;

/// Whether a value of `schema` has a growing list in it, at any depth, and so
/// can have a size and hold no value (TYPE-16).
bool can_hold_size(const hgraph::TSValueTypeMetaData& schema) {
    switch (schema.kind) {
    case hgraph::TSTypeKind::TSD: return can_hold_size(*schema.element_ts());
    case hgraph::TSTypeKind::TSL: return schema.is_unbounded_tsl() || can_hold_size(*schema.element_ts());
    case hgraph::TSTypeKind::TSB:
        return std::any_of(schema.fields(), schema.fields() + schema.field_count(),
                           [](const auto& field) { return can_hold_size(*field.type); });
    default: return false;
    }
}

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
            if (entries.slot_live(slot) && holds_value(entries.at_slot(slot))) {
                return true;
            }
        }
        // Then each other one. The slots come in the same order here and above.
        auto asked = entries.next_modified_slot();
        const auto capacity = entries.slot_capacity();
        for (std::size_t slot = 0; slot < capacity; ++slot) {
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
                if (lost_entry(entries, slot, now)) {
                    return true;
                }
            }
        }
        if (entries.modified(now)) {
            for (auto slot = entries.next_modified_slot(); slot != hgraph::TS_DATA_NO_CHILD_ID;
                 slot = entries.next_modified_slot(slot)) {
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
            written += data.slot_live(slot) ? 1 : 0;
        }
    }
    for (auto slot = data.next_modified_slot(); slot != hgraph::TS_DATA_NO_CHILD_ID;
         slot = data.next_modified_slot(slot)) {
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
            if (data.slot_live(slot)) {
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
        return true;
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
        if (lost_part(child)) {
            return true;
        }
    }
    return false;
}

} // namespace

bool detail::holds_entry_value(const hgraph::TSDataView& data) { return holds_value(data); }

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
        return &list_growth->positions_[list.data()];
    }
    auto& entries = list_growth->positions_;
    const auto found = entries.find(list.data());
    return list_growth->time_ == now && found != entries.end() ? &found->second : nullptr;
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
        list_growth->lists_.emplace(list.data(), holds_value(list));
    }
}

std::optional<bool> detail::ListGrowth::was_valid(const hgraph::TSDataView& list, hgraph::DateTime now) {
    if (list_growth == nullptr || list_growth->time_ != now) {
        return std::nullopt;
    }
    const auto found = list_growth->lists_.find(list.data());
    return found == list_growth->lists_.end() ? std::nullopt : std::optional{found->second};
}

void detail::ListGrowth::record_vacant(const hgraph::TSDataView& part, hgraph::DateTime now) {
    if (list_growth == nullptr || part.tracking().cleared_at(now)) {
        return;
    }
    list_growth->begin_cycle(now);
    list_growth->vacant_.insert(part.data());
}

bool detail::ListGrowth::was_vacant(const hgraph::TSDataView& part, hgraph::DateTime now) {
    return list_growth != nullptr && list_growth->time_ == now && list_growth->vacant_.contains(part.data());
}

void detail::remember_vacant(const hgraph::TSOutputView& part) {
    const auto owner = hgraph::resolve_forwarding_source(part.borrowed_ref());
    if (owner.bound() && !owner.forwarding()) {
        ListGrowth::record_vacant(owner.data_view(), part.evaluation_time());
    }
}

void detail::remember_vacant_parts(const hgraph::TSOutputView& target, const hgraph::TSInputView& source,
                                   Copied copied) {
    const auto written = [copied](const hgraph::TSInputView& part) {
        return part.valid() && (copied == Copied::All || part.modified());
    };
    switch (source.schema()->kind) {
    case hgraph::TSTypeKind::TS:
        if (!target.valid()) {
            remember_vacant(target);
        }
        return;
    case hgraph::TSTypeKind::TSB:
    case hgraph::TSTypeKind::TSL: {
        if (target.schema()->is_unbounded_tsl()) {
            remember_list_value(target);
        }
        // A position the target has not yet is new to its readers too.
        const auto count =
            std::min(source.data_view().indexed_child_count(), target.data_view().indexed_child_count());
        for (std::size_t index = 0; index < count; ++index) {
            if (const auto part = source.indexed_child_at(index); written(part)) {
                remember_vacant_parts(target.indexed_child_at(index), part, copied);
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

bool detail::newly_given(const hgraph::TSInputView& parent, std::size_t index) {
    const auto now = parent.evaluation_time();
    if (!parent.is_bindable()) {
        // A child with a binding of its own. hgraph records a sample only of a
        // source that has a value, and the child's `delta_is_sampled_rebind`
        // takes a clear for one. The binding was never modified until its
        // source first had a value.
        const auto projection = hgraph::detail::input_child_projection(parent.data_view(), index);
        const auto* link = hgraph::detail::target_link_storage(projection.target_link);
        return link != nullptr &&
               (link->tracking.last_modified_time == hgraph::MIN_DT || link->last_sample_time == now);
    }
    // One source for the whole: a child is sampled with it.
    if (!parent.delta_is_sampled_rebind()) {
        return false;
    }
    // The reader moved from a source that has the child too (CTRL-13.2). What
    // counts is what the child held there before the cycle.
    if (const auto before = parent.indexed_child_at(index).sampled_move().prior; before.valid()) {
        return ListGrowth::was_vacant(before, now) ||
               (!holds_value(before) && had_value(before, now, false) == false);
    }
    // CTRL-13: a selection also samples the source that a continuing reader
    // has already, of which hgraph records no move, as it records none of a
    // first source. A binding older than the cycle was told of the change that
    // its source made in it. One made in the cycle came after that change.
    for (auto at = parent.borrowed_ref();; at = at.parent_input()) {
        const auto* link = hgraph::detail::target_link_storage(at.input_data_view());
        if (link != nullptr && link->last_sample_time == now) {
            return link->previous_target_output().bound() || !link->state()->producer_notified;
        }
        if (!at.has_parent_input() || !at.parent_input().is_bindable()) {
            return true;
        }
    }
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
    return data.valid() ? had_value(data, now, empty) : std::nullopt;
}

} // namespace hglrt

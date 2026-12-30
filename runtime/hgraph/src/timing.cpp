// What an endpoint published or lost in the present cycle (TIME-3, END-4,
// END-5), by hgraph's record of the cycle's changes.

#include "list_growth.h"

#include <hglrt/endpoints.h>
#include <hglrt/timing.h>

#include <hgraph/types/time_series/ts_data/dict_view.h>
#include <hgraph/types/time_series/ts_data/indexed_view.h>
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

/// `fn_valid` by the schema (END-7): hgraph takes a struct or a tuple for
/// valid once a write reached it, whether or not a part of it holds a value,
/// and so a list of them.
bool holds_value(const hgraph::TSDataView& data) {
    if (!data.valid() || !data.has_current_value()) {
        return false;
    }
    const auto kind = data.schema()->kind;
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
    // A clear can discard the slots that would have proved a loss.
    // An unbound part with no data supplies no evidence of one.
    return lost == true || (!lost.has_value() && part.valid() && part.tracking().cleared_at(now));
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
        const auto data = view.data_view().as_dict();
        const auto now = view.evaluation_time();
        if (data.structural_delta_current(now)) {
            const auto added = data.added_keys();
            const auto removed = data.removed_keys();
            if (added.begin() != added.end() || removed.begin() != removed.end()) {
                return true;
            }
        }
        // A dictionary can publish on its own, including its first empty value.
        if (!data.modified(now) || data.next_modified_slot() == hgraph::TS_DATA_NO_CHILD_ID) {
            return true;
        }
        const auto entries = view.as_dict();
        for (auto slot = data.next_modified_slot(); slot != hgraph::TS_DATA_NO_CHILD_ID;
             slot = data.next_modified_slot(slot)) {
            if (data.slot_live(slot)) {
                const auto child = entries.at(data.key_at_slot(slot));
                if (holds_value(child.data_view()) ? changed(child) : lost_part(child)) {
                    return true;
                }
            }
        }
        return false;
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
        if (holds_value(part)) {
            // TIME-7, END-5: a shrink and regrowth can restore the original
            // size. Giving back a valid empty row publishes on the list
            // even when the row stays quiet and contributes no update.
            if (positions && positions->first_dropped && index >= *positions->first_dropped) {
                return true;
            }
            if (child.modified() && changed(child)) {
                return true;
            }
            continue;
        }
        // A nested removal can leave the child allocated. Prefer the
        // writer's first observation where the list recorded the slot.
        if (positions) {
            if (const auto it = positions->before.find(index); it != positions->before.end()) {
                if (it->second) {
                    return true;
                }
                continue;
            }
        }
        if (lost_part(child)) {
            return true;
        }
    }
    return false;
}

} // namespace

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
    if (list_growth == nullptr || list.last_modified_time() == now ||
        list.as_list().structural_delta(now).time == now || list.tracking().cleared_at(now)) {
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
        for (std::size_t index = 0; index < count; ++index) {
            if (const auto part = source.indexed_child_at(index); written(part)) {
                remember_vacant_parts(target.indexed_child_at(index), part, copied);
            }
        }
        return;
    }
    case hgraph::TSTypeKind::TSD: {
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
    if (schema->is_unbounded_tsl()) {
        // The writer noted it before its first write of the cycle.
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

/// `held_before` of a part of a source, which can follow a source of its own.
bool part_held_before(const hgraph::TSDataView& part, hgraph::DateTime now) {
    const auto* link = hgraph::detail::target_link_storage(part);
    return held_before(link == nullptr        ? part.borrowed_ref()
                       : moved_in(*link, now) ? link->previous_target_view()
                                              : link->producer_view(),
                       now);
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
        // was never modified until its source first had a value.
        return link->tracking.last_modified_time == hgraph::MIN_DT || link->last_sample_time == now
                   ? Before::Nothing
                   : Before::Unmoved;
    }
    // The reader moved from a source that has the child too, whole or in this
    // child alone.
    if (const auto before = child.sampled_move().prior; before.valid()) {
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
    const auto* sampled =
        link_above(parent, [now](const TargetLink& link) { return link.last_sample_time == now; });
    return sampled == nullptr || sampled->previous_target_output().bound() ||
                   !sampled->state()->producer_notified
               ? Before::Nothing
               : Before::Unmoved;
}

std::optional<detail::ListBefore> detail::list_before(const hgraph::TSInputView& list) {
    const auto now = list.evaluation_time();
    const auto before = list.sampled_move().prior;
    if (!before.valid() || before.schema()->kind != hgraph::TSTypeKind::TSL) {
        return std::nullopt;
    }
    const auto items = before.as_list();
    ListBefore result;
    result.size = items.previous_size(now);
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

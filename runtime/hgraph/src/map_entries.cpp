// MAP-10, TYPE-11, END-3. Materialise and update a mapped child's result.
// An entry can contain both sampled windows and the child's own arrivals.
//
// A dictionary has two clocks in hgraph, its key set's and its values'. The
// public `at` and `erase` of a mutation move both. A map's key comes and goes
// with its child (SET-1), and the dictionary ticks with what the children
// publish (TIME-7), so an entry without a value moves only the first here.
#include "map_entries.h"
#include "list_growth.h"

#include <hglrt/keyed.h>

#include <hgraph/types/time_series/ts_data/checkpoint.h>
#include <hgraph/types/time_series/ts_input/target_link.h>
#include <hgraph/types/time_series/ts_output/forwarding.h>

#include <algorithm>
#include <optional>
#include <utility>
#include <vector>

namespace hglrt::keyed_detail {
namespace {

/// END-9: whether a value left `source` in the cycle, by displacement or by age,
/// for a reader that follows it. A sample has no departure (CTRL-2, TYPE-11),
/// and what a clear discarded is not brought back (END-4).
bool has_departure(const hgraph::TSWInputView& source, hgraph::DateTime now) {
    const auto data = source.data_view();
    return !detail::window_sampled(source) && !data.cleared(now) && data.has_removed_value(now);
}

/// Give the empty `target` what `source` held before this cycle's arrival, with
/// no tick.
void restore_prior(const hgraph::TSOutputView& target, const hgraph::TSWInputView& source) {
    if (auto prior = prior_samples(source, target.evaluation_time())) {
        restore_history(target, std::move(prior->values), std::move(prior->times));
    }
}

/// A returning child can still hold earlier samples. Import that history
/// quietly into the fresh slot before publishing the one arrival. Replaying
/// the source delta alone would assume the dictionary still had its history.
void publish_arrival(const hgraph::TSOutputView& target, const hgraph::TSWInputView& source) {
    const auto now = target.evaluation_time();
    if (source.size() == 1 && target.data_view().modified(now)) {
        // ERR-8.5, END-9: a value of the window that `target` held until now has left
        // it in this cycle, by age, and hgraph takes one change of a window in a cycle.
        const auto owner = hgraph::resolve_forwarding_source(target.borrowed_ref());
        if (owner.as_window().data_view().cleared(now)) {
            // The handover of a capture has emptied it (`clear_windows`), which hgraph
            // takes once. Withdrawing what is left admits the arrival, as in
            // `window_invalidate`.
            static_cast<void>(owner.begin_mutation(now).invalidate());
            owner.as_window().begin_mutation(now).push(source.delta_value());
        } else {
            auto mutation = owner.as_window().begin_mutation(now);
            mutation.clear();
            mutation.push(source.delta_value());
        }
        return;
    }
    restore_prior(target, source);
    target.as_window().begin_mutation(now).push(source.delta_value());
}

/// The storage that `target` writes. A child's result can be a link to its
/// entry in the map, whose own operations always tick.
hgraph::TSDataView storage_of(const hgraph::TSOutputView& target) {
    const auto owner = hgraph::resolve_forwarding_source(target.borrowed_ref());
    return owner.data_view().borrowed_ref();
}

const hgraph::TSDDataOps& operations(const hgraph::TSDataView& dictionary) {
    return static_cast<const hgraph::TSDDataOps&>(dictionary.ops());
}

bool is_dictionary(const hgraph::TSValueTypeMetaData* schema) {
    return schema->kind == hgraph::TSTypeKind::TSD;
}

} // namespace

std::optional<WindowHistory> prior_samples(const hgraph::TSWInputView& source, hgraph::DateTime now) {
    const auto data = source.data_view();
    hgraph::ListBuilder values{data.layout().element_binding};
    std::vector<hgraph::DateTime> times;
    if (has_departure(source, now)) {
        values.push_back(data.removed_value(now));
        times.push_back(*data.removed_value_times(now).begin());
    }
    const std::size_t arrived = detail::window_has_arrival(source) ? 1 : 0;
    for (std::size_t i = 0; i + arrived < data.size(); ++i) {
        values.push_back(data.at(i));
        times.push_back(data.time_at(i));
    }
    if (times.empty()) {
        return std::nullopt;
    }
    return WindowHistory{values.build(), std::move(times)};
}

bool holds_dictionary(const hgraph::TSValueTypeMetaData& schema) {
    switch (schema.kind) {
    case hgraph::TSTypeKind::TSD: return true;
    case hgraph::TSTypeKind::TSL: return holds_dictionary(*schema.element_ts());
    case hgraph::TSTypeKind::TSB:
        return std::any_of(schema.fields(), schema.fields() + schema.field_count(),
                           [](const auto& field) { return holds_dictionary(*field.type); });
    default: return false;
    }
}

bool has_keys(const hgraph::TSInputView& source) {
    if (is_dictionary(source.schema())) {
        return !source.as_dict().empty();
    }
    if (holds_dictionary(*source.schema())) {
        const auto size = source.data_view().indexed_child_count();
        for (std::size_t i = 0; i < size; ++i) {
            if (has_keys(source.indexed_child_at(i))) {
                return true;
            }
        }
    }
    return false;
}

std::size_t match_size(const hgraph::TSOutputView& target, const hgraph::TSInputView& source) {
    const auto size = source.data_view().indexed_child_count();
    const auto held = target.data_view().indexed_child_count();
    if (size != held && source.schema()->is_unbounded_tsl()) {
        detail::withdraw_tail(target, size);
        if (size > held) {
            detail::resize_keeping(target, size);
        }
    }
    return size;
}

hgraph::TSOutputView hold_key(const hgraph::TSOutputView& dictionary, const hgraph::ValueView& key) {
    const auto entries = dictionary.as_dict();
    if (!entries.contains(key)) {
        const auto data = storage_of(dictionary);
        const auto& ops = operations(data);
        static_cast<void>(ops.insert_key_impl(ops.context, data.mutable_data(), key, dictionary.evaluation_time()));
    }
    return entries.at(key);
}

void drop_key(const hgraph::TSOutputView& dictionary, const hgraph::ValueView& key) {
    const auto entries = dictionary.as_dict();
    if (!entries.contains(key)) {
        return;
    }
    const auto now = dictionary.evaluation_time();
    const auto entry = entries.at(key);
    const bool valued = entry.valid();
    detail::withdraw_leaving(entry);
    if (valued) {
        static_cast<void>(entries.begin_mutation(now).erase(key));
    } else {
        const auto data = storage_of(dictionary);
        const auto& ops = operations(data);
        static_cast<void>(ops.remove_key_impl(ops.context, data.mutable_data(), key, now));
    }
}

void withdraw_value(const hgraph::TSOutputView& dictionary) {
    if (!dictionary.valid()) {
        return;
    }
    const auto now = dictionary.evaluation_time();
    const auto data = storage_of(dictionary);
    const auto& ops = operations(data);
    auto& state = *ops.mutable_tracking_impl(ops.context, data.mutable_data());
    state.observers.notify(now);
    state.last_modified_time = hgraph::MIN_DT;
    state.last_empty_delta_time = now;
    // END-5: an enclosing dictionary records an entry that is told of now as
    // one that lost its value, and one told of before as one that changed.
    state.parent.notify_child_modified(now);
}

void withdraw_entry(const hgraph::TSOutputView& entry) {
    if (entry.valid()) {
        const auto now = entry.evaluation_time();
        static_cast<void>(entry.begin_mutation(now).invalidate());
        // hgraph tells the dictionary while the value is still there.
        storage_of(entry).tracking().parent.notify_child_modified(now);
    }
    detail::clear_windows(entry, detail::WindowReset::Withdrawn);
}

void restore_history(const hgraph::TSOutputView& target, hgraph::Value values, std::vector<hgraph::DateTime> times) {
    hgraph::TSCheckpointImage history;
    history.schema = target.schema();
    history.last_modified_time = times.back();
    history.window_times = std::move(times);
    history.payload = std::move(values);
    // Restore into the same owned storage that receives the arrival.
    const auto owner = hgraph::resolve_forwarding_source(target.borrowed_ref());
    hgraph::restore_ts_checkpoint(owner.data_view(), history);
}

/// Drop the keys of `target` that `wanted` has not.
void drop_absent(const hgraph::TSOutputView& target, const hgraph::TSDInputView& wanted,
                 const hgraph::ValueView& retained) {
    const auto entries = target.as_dict();
    std::vector<hgraph::Value> gone;
    for (const auto key : entries.keys()) {
        if (!(retained.valid() && key == retained) && !wanted.contains(key)) {
            gone.emplace_back(key);
        }
    }
    for (const auto& key : gone) {
        drop_key(target, key.view());
    }
}

namespace {

/// Whether some entry has a value. This asks the entries themselves, as an
/// output's `valid_keys` can give the key of one held without a value.
bool has_valid_entry(const hgraph::TSDOutputView& entries) {
    for ([[maybe_unused]] const auto& entry : entries.valid_values()) {
        return true;
    }
    return false;
}

/// MAP-6, MAP-10, TYPE-16: a vacant list still has positions. Match its
/// length and visit only parts that can themselves have positions or keys.
std::size_t vacant_parts(const hgraph::TSOutputView& target, const hgraph::TSInputView& source) {
    const auto& schema = *source.schema();
    if (schema.is_unbounded_tsl()) {
        detail::remember_list_value(target);
        const auto size = match_size(target, source);
        const auto& element = *schema.element_ts();
        return holds_dictionary(element) || detail::can_hold_size(element) ? size : 0;
    }
    return holds_dictionary(schema) || detail::can_hold_size(schema) ? source.data_view().indexed_child_count() : 0;
}

/// Give an entry without a value its child's keys and list positions.
void hold_shape(const hgraph::TSOutputView& target, const hgraph::TSInputView& source) {
    if (is_dictionary(source.schema())) {
        const auto input = source.as_dict();
        for (const auto& [key, child] : input.items()) {
            hold_shape(hold_key(target, key), child);
        }
    } else {
        const auto size = vacant_parts(target, source);
        for (std::size_t i = 0; i < size; ++i) {
            hold_shape(target.indexed_child_at(i), source.indexed_child_at(i));
        }
    }
}

/// SET-1: take the key changes of `source`, whether its entries have values
/// or not. Those that have are left to the caller.
void forward_keys(const hgraph::TSOutputView& target, const hgraph::TSInputView& source) {
    const auto data = source.data_view().as_dict();
    if (!data.structural_delta_current(target.evaluation_time())) {
        return;
    }
    for (auto slot = data.next_membership_removed_slot(); slot != hgraph::TS_DATA_NO_CHILD_ID;
         slot = data.next_membership_removed_slot(slot)) {
        // A removed slot retains its key even if the child never published.
        drop_key(target, data.key_at_slot(slot));
    }
    const auto input = source.as_dict();
    for (auto slot = data.next_membership_added_slot(); slot != hgraph::TS_DATA_NO_CHILD_ID;
         slot = data.next_membership_added_slot(slot)) {
        if (data.slot_live(slot)) {
            const auto child = input.at_slot(slot);
            if (!child.valid()) {
                hold_shape(hold_key(target, data.key_at_slot(slot)), child);
            }
        }
    }
}

/// Leave `target` with the keys that `source`, which has no value, holds at
/// every depth, and with no value, whatever it held before (SET-1, MAP-8).
void silence(const hgraph::TSOutputView& target, const hgraph::TSInputView& source) {
    if (!is_dictionary(source.schema())) {
        withdraw_entry(target);
        // Withdrawal can clear the length along with the last value.
        const auto size = vacant_parts(target, source);
        for (std::size_t i = 0; i < size; ++i) {
            silence(target.indexed_child_at(i), source.indexed_child_at(i));
        }
        return;
    }
    const auto input = source.as_dict();
    if (input.empty()) {
        withdraw_entry(target);
        drop_left_keys(target);
        return;
    }
    drop_absent(target, input);
    for (const auto& [key, child] : input.items()) {
        silence(hold_key(target, key), child);
    }
    withdraw_value(target);
}

/// When the keys of the dictionary `data` last changed.
hgraph::DateTime keys_changed(const hgraph::TSDataView& data) {
    return data.as_dict().key_set().last_modified_time();
}

/// Whether the keys to bring in step are those that changed after the copy did,
/// or all: where the copy followed another source, the times tell nothing.
enum class Keys { Changed, All };

bool forward_silent_rows(const hgraph::TSOutputView& target, const hgraph::TSInputView& source,
                         Keys which = Keys::Changed);

/// [`forward_silent_keys`] of the keys of `which`.
void forward_keys_within(const hgraph::TSOutputView& target, const hgraph::TSInputView& source, Keys which);

/// Bring the keys of the dictionary `held`, and of the rows in it, in step with
/// `row`, and give whether one of these has no value. A node that copies `row`
/// need not have run when a key changed, so this goes by the time of the last
/// change and not by the changes of this cycle.
bool forward_silent_row(const hgraph::TSOutputView& held, const hgraph::TSInputView& row, Keys which) {
    const bool behind = which == Keys::All || keys_changed(row.data_view()) > keys_changed(storage_of(held));
    if (!row.valid()) {
        if (held.valid() || behind) {
            silence(held, row);
        } else {
            forward_silent_rows(held, row, which);
        }
        return true;
    }
    if (behind) {
        const auto wanted = row.as_dict();
        drop_absent(held, wanted);
        for (const auto& [name, child] : wanted.items()) {
            if (!child.valid() && !held.as_dict().contains(name)) {
                silence(hold_key(held, name), child);
            }
        }
    }
    return forward_silent_rows(held, row, which);
}

/// SET-1: a row, at any depth, can change its keys with no tick, which marks no
/// entry of the dictionary around it. Bring the keys of such rows in step, and
/// give whether some row has no value.
bool forward_silent_rows(const hgraph::TSOutputView& target, const hgraph::TSInputView& source, Keys which) {
    if (!holds_dictionary(*source.schema()->element_ts())) {
        return false;
    }
    bool found = false;
    const auto output = target.as_dict();
    const auto input = source.as_dict();
    if (!is_dictionary(source.schema()->element_ts())) {
        // A tuple or a list with a dictionary in it.
        for (const auto& [key, part] : input.items()) {
            if (output.contains(key)) {
                forward_keys_within(output.at(key), part, which);
            }
        }
        return false;
    }
    for (const auto& [key, row] : input.items()) {
        found = found || !row.valid();
        if (output.contains(key)) {
            found = forward_silent_row(output.at(key), row, which) || found;
        }
    }
    return found;
}

// TYPE-16, MAP-10. Membership changes include keys with no valid value.
// Only the modified entries need their window histories updated.
void forward_dictionary(const hgraph::TSOutputView& target, const hgraph::TSInputView& source) {
    detail::remember_dictionary_value(target);
    forward_keys(target, source);
    const auto input = source.as_dict();
    const auto output = target.as_dict();
    const auto now = target.evaluation_time();
    // END-5: an entry can lose its value and keep its key.
    const auto data = source.data_view().as_dict();
    if (data.structural_delta_current(now)) {
        for (auto slot = data.next_removed_slot(); slot != hgraph::TS_DATA_NO_CHILD_ID;
             slot = data.next_removed_slot(slot)) {
            if (data.slot_live(slot)) {
                const auto child = input.at_slot(slot);
                if (!child.valid()) {
                    forward_map_entry(hold_key(target, data.key_at_slot(slot)), child);
                }
            }
        }
    }
    auto mutation = output.begin_mutation(now);
    for (const auto key : input.added_keys()) {
        static_cast<void>(mutation.at(key));
    }
    for (const auto& [key, child] : input.modified_items()) {
        forward_map_entry({target.output(), mutation.at(key), now}, child);
    }
    forward_silent_rows(target, source);
    // The first value of a dictionary that had only keys can be the empty
    // one, and a dictionary can tick with no change (TIME-7, END-4).
    if (!target.valid() || (source.modified() && !target.data_view().modified(now))) {
        mutation.touch();
    }
}

/// Whether the entry at `slot` had a value before this cycle, of which `changed`
/// says whether the dictionary records any change.
bool had_value(const hgraph::TSDDataView& dictionary, std::size_t slot, bool changed) {
    // TIME-10, CTRL-13, END-5: slot_published includes a removal until the
    // next mutation. Only a removal this cycle was still held before it.
    if (dictionary.slot_removed(slot)) {
        return changed;
    }
    return dictionary.slot_live(slot) && !(changed && dictionary.slot_added(slot)) && dictionary.slot_published(slot);
}

detail::ListGrowth::Restart dictionary_restart(const hgraph::TSInputView& dictionary) {
    if (dictionary.is_bindable() && !dictionary.delta_is_sampled_rebind()) {
        const auto owner = hgraph::resolve_forwarding_source(dictionary.bound_output().borrowed_ref());
        if (owner.bound() && !owner.forwarding()) {
            return detail::ListGrowth::restart(owner.data_view(), dictionary.evaluation_time());
        }
    }
    return {};
}
} // namespace

std::optional<hgraph::TSInputView> restarted_dictionary(const hgraph::TSInputView& dictionary) {
    if (const auto terminal = dictionary_restart(dictionary).terminal) {
        return hgraph::NodeView{*terminal}.input(dictionary.evaluation_time()).indexed_child_at(0);
    }
    return std::nullopt;
}

bool was_vacant_dictionary(const hgraph::TSInputView& dictionary) {
    return dictionary_restart(dictionary).after_gap;
}

std::vector<hgraph::Value> keys_lost_by_a_switch(const hgraph::TSDInputView& view) {
    std::vector<hgraph::Value> lost;
    // TIME-10, CTRL-13, END-5: a row can inherit the switch. shown_before
    // follows its key in the previous dictionary, even if its slot changed.
    // removed_items reports key exits there, including keys that had no value.
    const auto before = detail::shown_before(view.base());
    if (!before.valid()) {
        return lost;
    }
    const auto entries = before.as_dict();
    const bool changed = entries.structural_delta_current(view.evaluation_time());
    const auto size = entries.slot_capacity();
    for (std::size_t slot = 0; slot < size; ++slot) {
        detail::count_slot();
        if (entries.slot_occupied(slot) && had_value(entries, slot, changed) &&
            detail::entry_was_held(before, slot, view.evaluation_time())) {
            const auto key = entries.key_at_slot(slot);
            detail::count_probe();
            const auto shown = view.find_slot(key);
            if (shown == hgraph::TS_DATA_NO_CHILD_ID || !detail::entry_is_held(view.at_slot(shown))) {
                lost.emplace_back(key);
            }
        }
    }
    return lost;
}

std::optional<MemberMove> members_moved(const hgraph::TSSInputView& view) {
    const auto before = detail::shown_before(view.base());
    if (!before.valid() || before.schema()->kind != hgraph::TSTypeKind::TSS) {
        return std::nullopt;
    }
    const auto members = before.as_set();
    const auto now = view.evaluation_time();
    // CTRL-13.2: hgraph does not call a set modified in the cycle that clears
    // it, and still marks the members that the clear took.
    const bool changed = members.modified(now) || before.tracking().cleared_at(now);
    const auto capacity = members.slot_capacity();
    const auto was_held = [&](std::size_t slot) {
        if (!members.slot_occupied(slot)) {
            return false;
        }
        return members.slot_live(slot) ? !(changed && members.slot_added(slot))
                                       : changed && members.slot_removed(slot);
    };
    MemberMove move;
    for (std::size_t slot = 0; slot < capacity; ++slot) {
        if (was_held(slot)) {
            const auto member = members.at_slot(slot);
            if (!view.contains(member)) {
                move.removed.emplace_back(member);
            }
        }
    }
    for (const auto& member : view.values()) {
        auto slot = members.find_slot(member);
        if (slot >= capacity) {
            // One that left in the cycle keeps its slot until the cycle ends.
            slot = members.find_stored_slot(member);
        }
        if (slot >= capacity || !was_held(slot)) {
            move.added.emplace_back(member);
        }
    }
    return move;
}

void forward_silent(const hgraph::TSOutputView& target, const hgraph::TSInputView& source,
                    const hgraph::TSSInputView& keys) {
    // A value to take back has to be looked for, and so has a row that
    // changed: neither is among the changes of the keys.
    if (target.valid() || holds_dictionary(*source.schema()->element_ts())) {
        silence(target, source);
        return;
    }
    for (const auto& key : keys.removed()) {
        if (!keys.contains(key)) {
            drop_key(target, key);
        }
    }
    for (const auto& key : keys.added()) {
        hold_key(target, key);
    }
    // CTRL-2: a set that takes the place of another reports each of its keys
    // as added and none as removed. Only then are there keys to look for.
    const auto entries = source.as_dict();
    if (target.as_dict().size() != entries.size()) {
        drop_absent(target, entries);
    }
}

/// END-5, CTRL-2: take the value of each part of `target`, at any depth, that
/// `source` has with none. hgraph's sample leaves a position its value, and
/// does not tell that a key which stays lost one. What `source` does not have,
/// the sample drops, and it is cleared first (END-10).
void withdraw_missing(const hgraph::TSOutputView& target, const hgraph::TSInputView& source) {
    const auto take = [](const hgraph::TSOutputView& held, const hgraph::TSInputView& child) {
        if (!held.valid()) {
            return;
        }
        if (child.valid()) {
            withdraw_missing(held, child);
        } else {
            withdraw_entry(held);
        }
    };
    const auto kind = source.schema()->kind;
    if (kind == hgraph::TSTypeKind::TSD) {
        const auto held = target.as_dict();
        const auto input = source.as_dict();
        for (const auto key : held.keys()) {
            if (!input.contains(key)) {
                detail::withdraw_leaving(held.at(key));
            }
        }
        for (const auto& [key, child] : input.items()) {
            if (held.contains(key)) {
                take(held.at(key), child);
            }
        }
    } else if (kind == hgraph::TSTypeKind::TSB || kind == hgraph::TSTypeKind::TSL) {
        const auto size =
            std::min(target.data_view().indexed_child_count(), source.data_view().indexed_child_count());
        for (std::size_t i = 0; i < size; ++i) {
            if (kind == hgraph::TSTypeKind::TSL) {
                // TYPE-16: the reader of the copy asks what a position held.
                detail::writing_position(target, i, detail::PositionWrite::Invalidate);
            }
            take(target.indexed_child_at(i), source.indexed_child_at(i));
        }
        if (source.schema()->is_unbounded_tsl()) {
            detail::withdraw_tail(target, source.data_view().indexed_child_count());
        }
    }
}

namespace {

void forward_keys_within(const hgraph::TSOutputView& target, const hgraph::TSInputView& source, Keys which) {
    const auto kind = source.schema()->kind;
    if (kind == hgraph::TSTypeKind::TSD) {
        forward_silent_row(target, source, which);
    } else if (holds_dictionary(*source.schema())) {
        const auto size = match_size(target, source);
        for (std::size_t i = 0; i < size; ++i) {
            forward_keys_within(target.indexed_child_at(i), source.indexed_child_at(i), which);
        }
    }
}

} // namespace

void forward_silent_keys(const hgraph::TSOutputView& target, const hgraph::TSInputView& source) {
    forward_keys_within(target, source, Keys::Changed);
}

void sample_map_entry(const hgraph::TSOutputView& target, const hgraph::TSInputView& source) {
    detail::remember_first_value(target);
    const auto* schema = source.schema();
    if (is_dictionary(schema) && is_dictionary(schema->element_ts())) {
        // SET-1: hgraph's sample leaves out the keys of a row without a value.
        const auto input = source.as_dict();
        drop_absent(target, input);
        for (const auto& [key, row] : input.items()) {
            const auto entry = hold_key(target, key);
            if (row.valid()) {
                sample_map_entry(entry, row);
            } else {
                silence(entry, row);
            }
        }
    } else {
        withdraw_missing(target, source);
        if (is_dictionary(schema) && !target.valid()) {
            // SET-1, ERR-8.5: even an invalid slot can own silent keys
            // from the previous part. Retire them at handover.
            drop_absent(target, source.as_dict());
        }
        detail::remember_vacant_parts(target, source, detail::Copied::All);
        hgraph::reconcile_current_state(target, source, {
            .scope = hgraph::TSCurrentReconcileScope::Sample,
            .sample_all = true,
            .membership = true,
        });
        detail::clear_windows(target, detail::WindowReset::Withdrawn);
        if (holds_dictionary(is_dictionary(schema) ? *schema->element_ts() : *schema)) {
            // SET-1: it leaves the keys of a dictionary without a value as they
            // are here.
            forward_keys_within(target, source, Keys::All);
        }
    }
    // MAP-10, TIME-7: an empty dictionary is itself a publication.
    const auto now = target.evaluation_time();
    if (is_dictionary(schema) && (!target.valid() || !target.data_view().modified(now))) {
        target.as_dict().begin_mutation(now).touch();
    }
}

void publish_map_entry(const hgraph::TSOutputView& target, const hgraph::TSInputView& source) {
    if (!source.valid()) {
        return;
    }
    detail::remember_first_value(target);
    const auto* schema = source.schema();
    const auto now = target.evaluation_time();
    if (schema->kind == hgraph::TSTypeKind::TSW) {
        const auto window = source.as_window();
        if (window.modified() && has_departure(window, now)) {
            // END-9: the fresh slot has to hold what leaves, or neither the
            // arrival nor the expiry takes anything out of it.
            restore_prior(target, window);
            hgraph::forward_delta(target, source);
            return;
        }
        if (window.modified() && detail::window_has_arrival(window)) {
            publish_arrival(target, window);
            return;
        }
    } else if (schema->contains_window() && !source.delta_is_sampled_rebind()) {
        // CTRL-2. A dynamic collection owns its children. Only its root
        // knows about a rebind. Descend only when it was not sampled.
        if (schema->kind == hgraph::TSTypeKind::TSD) {
            const auto input = source.as_dict();
            // ERR-8.5: handover can reuse a slot held by a previous part.
            drop_absent(target, input);
            auto mutation = target.as_dict().begin_mutation(now);
            for (const auto& [key, child] : input.items()) {
                // Even a still-invalid child occupies its key.
                if (child.valid()) {
                    publish_map_entry({target.output(), mutation.at(key), now}, child);
                } else {
                    silence(hold_key(target, key), child);
                }
            }
            if (!target.valid()) {
                mutation.touch();
            }
        } else {
            // Bundles and both list forms have indexed children.
            const auto size = source.data_view().indexed_child_count();
            if (schema->is_unbounded_tsl()) {
                detail::withdraw_tail(target, size);
                detail::resize_keeping(target, size);
            }
            for (std::size_t i = 0; i < size; ++i) {
                const auto child = source.indexed_child_at(i);
                const auto entry = target.indexed_child_at(i);
                if (child.valid()) {
                    publish_map_entry(entry, child);
                } else {
                    silence(entry, child);
                }
            }
            if (!target.valid()) {
                target.data_view().begin_mutation(now).mark_empty_delta();
            }
        }
        return;
    }

    sample_map_entry(target, source);
}

/// Whether a position of `source`, at any depth, follows another connection from
/// this cycle on. A fixed list that does so says it of its positions alone. A
/// growing one owns its elements and says it of itself, so its length is not
/// looked through: what this costs is set by the type.
bool a_part_moved(const hgraph::TSInputView& source) {
    const auto* schema = source.schema();
    if (schema->kind != hgraph::TSTypeKind::TSB &&
        (schema->kind != hgraph::TSTypeKind::TSL || schema->is_unbounded_tsl())) {
        return false;
    }
    const auto size = source.data_view().indexed_child_count();
    for (std::size_t i = 0; i < size; ++i) {
        const auto child = source.indexed_child_at(i);
        if (child.delta_is_sampled_rebind() || a_part_moved(child)) {
            return true;
        }
    }
    return false;
}

void forward_map_entry(const hgraph::TSOutputView& target, const hgraph::TSInputView& source) {
    detail::remember_first_value(target);
    if (!source.valid()) {
        // SET-1: a dictionary at any depth of it can still hold keys.
        silence(target, source);
    } else if (target.valid() && source.schema()->kind != hgraph::TSTypeKind::TS && source.delta_is_sampled_rebind()) {
        // CTRL-2: the delta of a source that follows another connection now
        // does not name what the one before held and this one does not.
        publish_map_entry(target, source);
    } else if (!target.schema()->contains_window() && !holds_dictionary(*target.schema()) &&
               !(target.valid() && a_part_moved(source))) {
        // hgraph's delta of a dictionary does not tell of a key that stays and
        // loses its value (END-5), so a type with one in it goes by its parts.
        detail::withdraw_lost(target, source);
        detail::forward_change(target, source);
    } else if (is_dictionary(target.schema()) && !source.delta_is_sampled_rebind() &&
               (target.valid() || !target.as_dict().empty())) {
        // An entry with keys and no value takes the changes too, so that a
        // reader of one of those keys sees its first value arrive (END-3).
        forward_dictionary(target, source);
    } else if (!target.valid() || source.delta_is_sampled_rebind()) {
        publish_map_entry(target, source);
    } else if (target.schema()->kind == hgraph::TSTypeKind::TSW) {
        // TYPE-11, CTRL-2, MAP-10. An arrival alone, with no departure,
        // leaves no earlier history to carry across this binding. A single
        // retained sample can also be a continuing window's rollover or
        // simultaneous expiry and arrival. Forward those departures intact.
        const auto window = source.as_window();
        if (window.size() == 1 && !window.has_removed_value() && detail::window_has_arrival(window)) {
            // END-9. Even an empty destination can have an exit from the
            // old producer this cycle. Clear and push in one mutation so
            // the slot publishes just the arrival, including through a link.
            const auto owner = hgraph::resolve_forwarding_source(target.borrowed_ref());
            auto mutation = owner.as_window().begin_mutation(target.evaluation_time());
            mutation.clear();
            mutation.push(window.delta_value());
        } else {
            hgraph::forward_delta(target, source);
        }
    } else {
        // CTRL-2, TYPE-11, TYPE-16c. A field or position can rebind or
        // withdraw in place while its siblings continue to take arrivals.
        const auto size = source.data_view().indexed_child_count();
        if (target.schema()->is_unbounded_tsl() && size != target.data_view().indexed_child_count()) {
            detail::withdraw_tail(target, size);
            detail::resize_keeping(target, size);
        }
        for (std::size_t i = 0; i < size; ++i) {
            const auto child = source.indexed_child_at(i);
            if (!child.valid() || child.modified() || child.delta_is_sampled_rebind()) {
                if (target.schema()->kind == hgraph::TSTypeKind::TSL) {
                    // TYPE-16: the copy can take the position's last value.
                    detail::writing_position(target, i, detail::PositionWrite::Invalidate);
                }
                forward_map_entry(target.indexed_child_at(i), child);
            } else if (holds_dictionary(*child.schema())) {
                // SET-1: the keys of a dictionary in it change with no tick of
                // it, also in a cycle in which a sibling ticks.
                forward_silent_keys(target.indexed_child_at(i), child);
            }
        }
    }
}

void drop_left_keys(const hgraph::TSOutputView& target) {
    const auto entries = target.as_dict();
    if (target.valid() || entries.empty()) {
        return;
    }
    std::vector<hgraph::Value> left;
    for (const auto key : entries.keys()) {
        left.emplace_back(key);
    }
    for (const auto& key : left) {
        drop_key(target, key.view());
    }
}

void drop_left_parts(const hgraph::TSOutputView& target) {
    if (is_dictionary(target.schema())) {
        drop_left_keys(target);
    } else if (holds_dictionary(*target.schema())) {
        const auto size = target.data_view().indexed_child_count();
        for (std::size_t i = 0; i < size; ++i) {
            drop_left_parts(target.indexed_child_at(i));
        }
    }
}

void forward_parts(const hgraph::TSOutputView& target, const hgraph::TSInputView& source, bool whole) {
    // CTRL-2: the times of another connection's keys tell nothing here.
    whole = whole || source.delta_is_sampled_rebind() || a_part_moved(source);
    forward_map_entry(target, source);
    forward_keys_within(target, source, whole ? Keys::All : Keys::Changed);
}

void pass_keys_on(const hgraph::TSOutputView& target) {
    const auto now = target.evaluation_time();
    if (target.data_view().modified(now)) {
        // The tick itself reaches the enclosing map.
        return;
    }
    const auto data = storage_of(target);
    const auto& parent = data.tracking().parent;
    if (parent.has_ts_data_parent() && parent.parent_storage_type().ops_ref().kind == hgraph::TSTypeKind::TSD) {
        parent.notify_child_modified(now);
    }
}

bool publish_map_entries(const hgraph::TSOutputView& target, const hgraph::TSInputView& children, bool silent_rows) {
    const auto result = target.as_dict();
    // This input is bound directly to the compiled map's output. Its
    // output data has sparse cursors for removals and modified slots.
    const auto input = children.as_dict();
    const auto data = children.bound_output().data_view().as_dict();
    const auto now = target.evaluation_time();
    // Only from empty, or by losing a value, can it come to have none.
    bool lost = result.empty();
    const auto withdraw = [&](const hgraph::ValueView& key, const hgraph::TSInputView& child) {
        // MAP-10, SET-1: a child that clears its value is still there, and so
        // is its key. One yet to publish has no value to withdraw.
        if (!result.contains(key)) {
            return;
        }
        const auto entry = result.at(key);
        if (entry.valid()) {
            lost = true;
            forward_map_entry(entry, child);
        } else if (detail::can_hold_size(*child.schema())) {
            // MAP-6, MAP-7: growth or shrinkage alone starts or stops children.
            hold_shape(entry, child);
        }
    };
    // SET-1: a child's struct, tuple or list can have a dictionary in it whose
    // keys changed with no tick. Its writer told the map of that.
    const auto* element = target.schema()->element_ts();
    const bool dictionary_rows = is_dictionary(element);
    const bool part_keys = !dictionary_rows && holds_dictionary(*element);
    bool scan_rows = silent_rows;
    const auto forward_part_keys = [&](const hgraph::ValueView& key, const hgraph::TSInputView& child) {
        if (part_keys && result.contains(key)) {
            forward_silent_keys(result.at(key), child);
        }
    };
    if (data.structural_delta_current(now)) {
        const bool left = data.next_membership_removed_slot() != hgraph::TS_DATA_NO_CHILD_ID;
        lost = lost || left;
        scan_rows = scan_rows || part_keys || left ||
                    data.next_membership_added_slot() != hgraph::TS_DATA_NO_CHILD_ID;
        // MAP-7, SET-1: a key enters as its child starts and leaves as it stops.
        forward_keys(target, children);
        // END-4, END-5, END-9: a child can clear its window without
        // leaving the map or marking its slot modified. Retire the
        // published history only if the live child ended invalid.
        for (auto slot = data.next_removed_slot(); slot != hgraph::TS_DATA_NO_CHILD_ID;
             slot = data.next_removed_slot(slot)) {
            if (data.slot_live(slot)) {
                const auto child = input.at_slot(slot);
                if (!child.valid()) {
                    scan_rows = scan_rows || dictionary_rows;
                    withdraw(data.key_at_slot(slot), child);
                }
            }
        }
    }
    if (data.modified(now)) {
        auto mutation = result.begin_mutation(now);
        for (auto slot = data.next_modified_slot(); slot != hgraph::TS_DATA_NO_CHILD_ID;
             slot = data.next_modified_slot(slot)) {
            if (!data.slot_live(slot)) {
                continue;
            }
            const auto key = data.key_at_slot(slot);
            const auto source = input.at_slot(slot);
            if (!source.valid()) {
                scan_rows = scan_rows || dictionary_rows;
                withdraw(key, source);
                forward_part_keys(key, source);
                continue;
            }
            if (source.schema()->kind == hgraph::TSTypeKind::TS) {
                mutation.set(key, source.value());
                continue;
            }
            // An entry held since its child started takes the child's first
            // value in place, so its readers see that arrival (END-3).
            const hgraph::TSOutputView entry{target.output(), mutation.at(key), now};
            if (entry.valid() || (is_dictionary(source.schema()) && !entry.as_dict().empty())) {
                forward_map_entry(entry, source);
            } else {
                publish_map_entry(entry, source);
            }
            forward_part_keys(key, source);
            if (dictionary_rows && !scan_rows) {
                silent_rows = forward_silent_row(entry, source, Keys::Changed) || silent_rows;
            }
        }
    }
    // Value writes also open a structural delta. On a value-only update,
    // visit the modified rows above; rescan after membership or validity
    // changes, or while a previously silent row can change keys off-delta.
    if (scan_rows) {
        silent_rows = forward_silent_rows(target, children);
    }
    if (result.empty()) {
        if (!target.valid() && children.valid()) {
            result.begin_mutation(now).touch();
        }
    } else if (lost && !has_valid_entry(result)) {
        withdraw_value(target);
    }
    pass_keys_on(target);
    return silent_rows;
}

} // namespace hglrt::keyed_detail

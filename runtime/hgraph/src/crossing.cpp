// See crossing.h. The rules cited are the language's, but for CSVC and END.
#include "crossing.h"

#include "map_entries.h"

#include <hglrt/control.h>
#include <hglrt/service_ids.h>
#include <hglrt/windows.h>

#include <hgraph/types/value/value_builder.h>

#include <algorithm>
#include <type_traits>
#include <unordered_set>

namespace hglrt::services::detail {
namespace {

using hgraph::TSTypeKind;
using Kind = Crossing::Kind;

/// The far side of a part, or null where the far dictionary has no such part.
using Far = const hgraph::TSInputView*;

std::optional<Crossing> capture(const hgraph::TSInputView& near, Far far, bool sampled);

/// Whether the far part has a value.
bool holds(Far far) {
    return far != nullptr && far->valid();
}

bool is_dictionary(const hgraph::TSInputView& view) {
    return view.schema()->kind == TSTypeKind::TSD;
}

/// The values of `window`, and when each arrived for the far side.
hgraph::Value values_of(const hgraph::TSWDataView& window, std::vector<hgraph::DateTime>& times) {
    hgraph::ListBuilder values{window.layout().element_binding};
    for (std::size_t i = 0; i < window.size(); ++i) {
        values.push_back(window.at(i));
        times.push_back(window.time_at(i) + hgraph::MIN_TD);
    }
    return values.build();
}

/// Gives `arrival` what `window` held before the value that arrives, each time as
/// it is for the far side. END-9: what left in the cycle comes first, or the far
/// arrival takes nothing out. All times move by the one step that the delivery
/// is later, so the same value is due to leave there, and no other.
void add_history(Crossing& arrival, const hgraph::TSWInputView& window, hgraph::DateTime now) {
    const auto data = window.data_view();
    hgraph::ListBuilder values{data.layout().element_binding};
    if (keyed_detail::has_departure(window, now)) {
        values.push_back(data.removed_value(now));
        arrival.times.push_back(*data.removed_value_times(now).begin() + hgraph::MIN_TD);
    }
    for (std::size_t i = 0; i + 1 < data.size(); ++i) {
        values.push_back(data.at(i));
        arrival.times.push_back(data.time_at(i) + hgraph::MIN_TD);
    }
    if (!arrival.times.empty()) {
        arrival.history = values.build();
    }
}

/// SET-1: a part with no value, and the keys that its dictionaries hold, at any
/// depth.
Crossing without_value(const hgraph::TSInputView& near) {
    Crossing crossing{.kind = Kind::withdrawn};
    if (is_dictionary(near)) {
        const auto entries = near.as_dict();
        for (const auto& [key, child] : entries.items()) {
            crossing.entries.emplace_back(hgraph::Value{key}, without_value(child));
        }
    } else if (keyed_detail::holds_dictionary(*near.schema())) {
        const auto size = near.data_view().indexed_child_count();
        if (near.schema()->is_unbounded_tsl()) {
            crossing.size = size;
        }
        for (std::size_t i = 0; i < size; ++i) {
            crossing.parts.emplace_back(i, without_value(near.indexed_child_at(i)));
        }
    }
    return crossing;
}

/// SVC-52, item 5; TYPE-11.
std::optional<Crossing> capture_window(const hgraph::TSInputView& near, Far far, bool sampled) {
    const auto window = near.as_window();
    const auto data = window.data_view();
    if (!sampled && hglrt::detail::window_has_arrival(window)) {
        Crossing arrival{.kind = Kind::arrival, .value = hgraph::Value{window.delta_value()}};
        arrival.restart = data.cleared(near.evaluation_time());
        // A child that returns can bring what its window held with it (MAP-10).
        if (!holds(far)) {
            add_history(arrival, window, near.evaluation_time());
        }
        return arrival;
    }
    if (sampled || hglrt::detail::window_sampled(window) || !holds(far)) {
        Crossing sample{.kind = Kind::sample};
        sample.value = values_of(data, sample.times);
        return sample;
    }
    return std::nullopt;
}

std::optional<Crossing> capture_set(const hgraph::TSInputView& near, Far far, bool sampled) {
    if (!sampled && !near.modified()) {
        return std::nullopt;
    }
    Crossing change{.kind = Kind::members};
    const auto members = near.as_set();
    if (!sampled && holds(far)) {
        for (const auto& member : members.added()) {
            change.added.emplace_back(member);
        }
        for (const auto& member : members.removed()) {
            change.removed.emplace_back(member);
        }
        return change;
    }
    const auto lacks = [](Far view, const hgraph::ValueView& member) {
        return !holds(view) || !view->as_set().contains(member);
    };
    for (const auto& member : members.values()) {
        if (lacks(far, member)) {
            change.added.emplace_back(member);
        }
    }
    if (holds(far)) {
        const auto before = far->as_set();
        for (const auto& member : before.values()) {
            if (!members.contains(member)) {
                change.removed.emplace_back(member);
            }
        }
    }
    return change;
}

/// Whether the keys of `near` have changed since the far side was last brought
/// in step with them. A row can change its keys with no tick (SET-1), so this
/// cycle's changes do not tell: the far key set changes one step after.
bool keys_behind(const hgraph::TSInputView& near, Far far) {
    const auto changed = [](const hgraph::TSInputView& view) {
        return view.data_view().as_dict().key_set().last_modified_time();
    };
    return changed(near) >= changed(*far);
}

/// [`keys_behind`] of a dictionary in `near`, which has no value, at any depth. A
/// row's keys change with no change to those of the dictionary around it.
bool keys_behind_within(const hgraph::TSInputView& near, Far far) {
    if (far == nullptr) {
        return true;
    }
    if (is_dictionary(near)) {
        if (keys_behind(near, far)) {
            return true;
        }
        if (!keyed_detail::holds_dictionary(*near.schema()->element_ts())) {
            return false;
        }
        const auto entries = near.as_dict();
        const auto before = far->as_dict();
        for (const auto& [key, child] : entries.items()) {
            if (!before.contains(key)) {
                return true;
            }
            const auto held = before.at(key);
            if (keys_behind_within(child, &held)) {
                return true;
            }
        }
        return false;
    }
    if (!keyed_detail::holds_dictionary(*near.schema())) {
        return false;
    }
    const auto size = near.data_view().indexed_child_count();
    if (size != far->data_view().indexed_child_count()) {
        return true;
    }
    for (std::size_t i = 0; i < size; ++i) {
        const auto held = far->indexed_child_at(i);
        if (keys_behind_within(near.indexed_child_at(i), &held)) {
            return true;
        }
    }
    return false;
}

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

/// `clients`: this is the whole dictionary. Each of its entries has a value
/// (CSVC-45), so its keys change with a tick alone.
template <class OnVisit = std::nullptr_t>
std::optional<Crossing> capture_dictionary(const hgraph::TSInputView& near, Far far, bool sampled,
                                           const std::set<std::uint64_t>* clients, OnVisit on_visit = nullptr) {
    const bool ticked = sampled || near.modified();
    const bool rows = !clients && keyed_detail::holds_dictionary(*near.schema()->element_ts());
    const bool behind = !clients && (far == nullptr || keys_behind(near, far));
    if (!ticked && !behind && !rows && (!clients || clients->empty())) {
        return std::nullopt;
    }
    Crossing change{.kind = Kind::keyed};
    const auto entries = near.as_dict();
    bool left_by_age = false;
    const auto take = [&](const hgraph::ValueView& key, const hgraph::TSInputView& child) {
        // Only the counting instantiation observes visits. Recursive captures
        // and the runtime feedback have no counter.
        if constexpr (!std::is_same_v<OnVisit, std::nullptr_t>) {
            on_visit();
        }
        std::optional<Crossing> crossing;
        if (far != nullptr && far->as_dict().contains(key)) {
            const auto before = far->as_dict();
            const auto held = before.at(key);
            crossing = capture(child, &held, sampled);
        } else {
            crossing = capture(child, nullptr, sampled);
        }
        if (crossing.has_value()) {
            change.entries.emplace_back(hgraph::Value{key}, std::move(*crossing));
        } else {
            left_by_age = left_by_age || child.modified();
        }
    };
    if (clients != nullptr) {
        visit_clients(near, sampled, *clients, take);
    } else if (sampled || behind || rows) {
        // A row can change with no tick of the dictionary around it (SET-1).
        for (const auto& [key, child] : entries.items()) {
            take(key, child);
        }
    } else {
        for (const auto& [key, child] : entries.modified_items()) {
            take(key, child);
        }
    }
    if (!sampled && !behind && !rows) {
        // END-5: an entry can lose its value and keep its key, which is no
        // tick of the entry.
        const auto data = near.data_view().as_dict();
        if (data.structural_delta_current(near.evaluation_time())) {
            for (auto slot = data.next_removed_slot(); slot != hgraph::TS_DATA_NO_CHILD_ID;
                 slot = data.next_removed_slot(slot)) {
                if (data.slot_live(slot) && !entries.at_slot(slot).valid()) {
                    take(data.key_at_slot(slot), entries.at_slot(slot));
                }
            }
        }
    }
    if (far != nullptr) {
        const auto before = far->as_dict();
        const auto drop = [&](const auto& keys) {
            for (const auto& key : keys) {
                if (!entries.contains(key) && before.contains(key)) {
                    change.removed.emplace_back(key);
                }
            }
        };
        if (sampled || behind) {
            drop(before.keys());
        } else {
            drop(entries.removed_keys());
        }
    }
    change.ticked = ticked && !left_by_age;
    const bool nothing = change.entries.empty() && change.removed.empty();
    // An entry can tick with no change to its dictionary (END-4). The whole
    // dictionary does so as it becomes valid, which the far one is from the
    // start.
    return nothing && (!change.ticked || clients) ? std::nullopt : std::optional{std::move(change)};
}

/// A struct, a tuple and a list. A part that loses its value does not tick, so
/// each is looked at (END-5).
std::optional<Crossing> capture_indexed(const hgraph::TSInputView& near, Far far, bool sampled) {
    const bool ticked = sampled || near.modified();
    Crossing change{.kind = Kind::indexed};
    const auto size = near.data_view().indexed_child_count();
    const auto before = far == nullptr ? 0 : far->data_view().indexed_child_count();
    if (near.schema()->is_unbounded_tsl() && (size != before || !holds(far))) {
        change.size = size;
    }
    bool left_by_age = false;
    for (std::size_t i = 0; i < size; ++i) {
        const auto child = near.indexed_child_at(i);
        std::optional<Crossing> crossing;
        if (i < before) {
            const auto held = far->indexed_child_at(i);
            crossing = capture(child, &held, sampled);
        } else {
            crossing = capture(child, nullptr, sampled);
        }
        if (crossing.has_value()) {
            change.parts.emplace_back(i, std::move(*crossing));
        } else {
            left_by_age = left_by_age || (child.valid() && child.modified());
        }
    }
    const bool nothing = change.parts.empty() && !change.size.has_value();
    return nothing && (left_by_age || !ticked) ? std::nullopt : std::optional{std::move(change)};
}

/// `sampled`: a part around this one follows another connection from this
/// cycle on, so each window in it is a sample (SVC-52, item 5). hgraph does
/// not tell a window inside an entry of that.
std::optional<Crossing> capture(const hgraph::TSInputView& near, Far far, bool sampled) {
    if (!near.valid()) {
        // A key of its own, or one with keys inside, is held with no value.
        if (far == nullptr || far->valid() || keys_behind_within(near, far)) {
            return without_value(near);
        }
        return std::nullopt;
    }
    sampled = sampled || near.delta_is_sampled_rebind();
    switch (near.schema()->kind) {
    case TSTypeKind::TSW: return capture_window(near, far, sampled);
    case TSTypeKind::TSS: return capture_set(near, far, sampled);
    case TSTypeKind::TSD: return capture_dictionary(near, far, sampled, nullptr);
    case TSTypeKind::TSB:
    case TSTypeKind::TSL: return capture_indexed(near, far, sampled);
    default: break;
    }
    if (!sampled && !near.modified()) {
        return std::nullopt;
    }
    return Crossing{.kind = Kind::value, .value = hgraph::Value{near.value()}};
}

/// Takes the value of `far`, and leaves it with the keys of `crossing` alone.
void withdraw(const hgraph::TSOutputView& far, const Crossing& crossing) {
    if (far.schema()->kind != TSTypeKind::TSD) {
        keyed_detail::withdraw_entry(far);
        // MAP-10, SET-1: withdrawal can clear the list even when a row
        // still owns keys. Restore its extent before descending into it.
        if (crossing.size) {
            hglrt::detail::remember_list_value(far);
            const auto held = far.data_view().indexed_child_count();
            if (*crossing.size < held) {
                hglrt::detail::withdraw_tail(far, *crossing.size);
            } else if (*crossing.size > held) {
                far.as_list().resize(*crossing.size);
            }
        }
        for (const auto& [index, child] : crossing.parts) {
            withdraw(far.indexed_child_at(index), child);
        }
        return;
    }
    const auto entries = far.as_dict();
    const auto data = far.data_view().as_dict();
    // Resolve keys with the dictionary's own equality before mutating it,
    // while the slot numbers still identify the same entries.
    std::unordered_set<std::size_t> retained;
    retained.reserve(crossing.entries.size());
    for (const auto& [key, child] : crossing.entries) {
        const auto slot = data.find_slot(key.view());
        if (slot != hgraph::TS_DATA_NO_CHILD_ID) {
            retained.insert(slot);
        }
    }
    std::vector<hgraph::Value> gone;
    for (const auto& key : entries.keys()) {
        if (!retained.contains(data.find_slot(key))) {
            gone.emplace_back(key);
        }
    }
    if (crossing.entries.empty()) {
        keyed_detail::withdraw_entry(far);
    }
    for (const auto& key : gone) {
        keyed_detail::drop_key(far, key.view());
    }
    for (const auto& [key, child] : crossing.entries) {
        withdraw(keyed_detail::hold_key(far, key.view()), child);
    }
    if (!crossing.entries.empty()) {
        keyed_detail::withdraw_value(far);
    }
}

void deliver_window(const hgraph::TSOutputView& far, const Crossing& crossing) {
    const auto now = far.evaluation_time();
    if (crossing.kind == Kind::sample) {
        far.as_window().begin_mutation(now).replace_samples(crossing.value->view(), crossing.times);
        return;
    }
    if (crossing.history.has_value()) {
        keyed_detail::restore_history(far, hgraph::Value{crossing.history->view()}, crossing.times);
    }
    auto mutation = far.as_window().begin_mutation(now);
    if (crossing.restart) {
        mutation.clear();
    }
    mutation.push(crossing.value->view());
}

void deliver_entries(const hgraph::TSOutputView& far, const Crossing& crossing) {
    const auto now = far.evaluation_time();
    for (const auto& key : crossing.removed) {
        keyed_detail::drop_key(far, key.view());
    }
    for (const auto& [key, child] : crossing.entries) {
        if (child.kind == Kind::withdrawn) {
            withdraw(keyed_detail::hold_key(far, key.view()), child);
        } else {
            auto mutation = far.as_dict().begin_mutation(now);
            deliver({far.output(), mutation.at(key.view()), now}, child);
        }
    }
    if (crossing.ticked && !far.data_view().modified(now)) {
        far.as_dict().begin_mutation(now).touch();
    }
}

} // namespace

std::optional<Crossing> captured(const hgraph::TSInputView& near, const hgraph::TSInputView& far,
                                 const std::set<std::uint64_t>& rekeyed) {
    return near.valid() ? capture_dictionary(near, &far, near.delta_is_sampled_rebind(), &rekeyed) : std::nullopt;
}

std::size_t capture_visits(const hgraph::TSInputView& near, const hgraph::TSInputView& far,
                           const std::set<std::uint64_t>& rekeyed, bool sampled) {
    std::size_t visits = 0;
    static_cast<void>(capture_dictionary(near, &far, sampled, &rekeyed, [&] { ++visits; }));
    return visits;
}

void deliver(const hgraph::TSOutputView& far, const Crossing& crossing) {
    const auto now = far.evaluation_time();
    hglrt::detail::remember_first_value(far);
    switch (crossing.kind) {
    case Kind::withdrawn: withdraw(far, crossing); return;
    case Kind::sample:
    case Kind::arrival: deliver_window(far, crossing); return;
    case Kind::value:
        static_cast<void>(far.begin_mutation(now).copy_value_from(crossing.value->view()));
        return;
    case Kind::members: {
        auto mutation = far.as_set().begin_mutation(now);
        for (const auto& member : crossing.removed) {
            static_cast<void>(mutation.remove(member.view()));
        }
        for (const auto& member : crossing.added) {
            static_cast<void>(mutation.add(member.view()));
        }
        if (crossing.removed.empty() && crossing.added.empty()) {
            mutation.touch();
        }
        return;
    }
    case Kind::keyed: deliver_entries(far, crossing); return;
    case Kind::indexed:
        if (crossing.size.has_value()) {
            hglrt::detail::withdraw_tail(far, static_cast<std::size_t>(*crossing.size));
            far.as_list().resize(*crossing.size);
        }
        for (const auto& [index, child] : crossing.parts) {
            deliver(far.indexed_child_at(index), child);
        }
        if (!far.valid()) {
            far.data_view().begin_mutation(now).mark_empty_delta();
        }
        return;
    }
}

} // namespace hglrt::services::detail

namespace hglrt::detail {

/// ERR-7, RED-5: a complete snapshot for a new reader, with the ticks of
/// the current cycle for a reader that kept the same source.
struct FieldSample {
    SampleSource source;
    bool valid;
    bool modified;
    services::detail::Crossing fields;
};

bool sample_valid(const FieldSample& sample) { return sample.valid; }
bool sample_modified(const FieldSample& sample) { return sample.valid && sample.modified; }

namespace {
using Snapshot = services::detail::Crossing;
using PartKind = Snapshot::Kind;

/// TIME-7: the feedback copier samples every child. Mark the actual
/// publications separately and undo feedback's one-step window delay.
void mark_ticks(Snapshot& part, const hgraph::TSInputView& input, bool sampled) {
    sampled = sampled || input.delta_is_sampled_rebind();
    part.ticked = sampled || input.modified();
    if (part.kind == PartKind::indexed) {
        for (auto& [index, child] : part.parts) {
            mark_ticks(child, input.indexed_child_at(index), sampled);
        }
    } else if (part.kind == PartKind::keyed) {
        const auto entries = input.as_dict();
        for (auto& [key, child] : part.entries) {
            mark_ticks(child, entries.at(key.view()), sampled);
        }
    } else if (part.kind == PartKind::sample) {
        const auto window = input.as_window();
        // END-9: a continuing window expires its own samples at the
        // original times. Replacing them would erase its removed_value.
        part.ticked = sampled || window_sampled(window);
        if (!sampled && window_has_arrival(window)) {
            part.arrival.emplace(window.delta_value());
            part.restart = window.data_view().cleared(input.evaluation_time());
        }
        for (auto& time : part.times) {
            time = time - hgraph::MIN_TD;
        }
    }
}

/// TYPE-9, TIME-7: validity and membership are independent of a value
/// tick. Compare them against this reader, which may have switched away.
void apply_fields(const hgraph::TSOutputView& out, const Snapshot& part, bool fresh) {
    if (part.kind == PartKind::withdrawn) {
        if (out.valid() || keyed_detail::holds_dictionary(*out.schema())) {
            services::detail::deliver(out, part);
        }
        return;
    }
    fresh = fresh || !out.valid();
    const auto now = out.evaluation_time();
    if (part.kind == PartKind::indexed) {
        remember_first_value(out);
        if (part.size && (fresh || *part.size != out.data_view().indexed_child_count())) {
            withdraw_tail(out, *part.size);
            out.as_list().resize(*part.size);
        }
        for (const auto& [index, child] : part.parts) {
            apply_fields(out.indexed_child_at(index), child, fresh);
        }
        if (!out.valid()) {
            out.data_view().begin_mutation(now).mark_empty_delta();
        }
    } else if (part.kind == PartKind::keyed) {
        remember_first_value(out);
        std::vector<hgraph::Value> removed;
        const auto entries = out.as_dict();
        for (const auto& key : entries.keys()) {
            if (std::ranges::none_of(part.entries, [&](const auto& entry) { return entry.first.equals(key); })) {
                removed.emplace_back(key);
            }
        }
        for (const auto& key : removed) {
            keyed_detail::drop_key(out, key.view());
        }
        for (const auto& [key, child] : part.entries) {
            apply_fields(keyed_detail::hold_key(out, key.view()), child, fresh);
        }
        if ((fresh || part.ticked) && !out.data_view().modified(now)) {
            entries.begin_mutation(now).touch();
        }
    } else if (part.kind == PartKind::members && (fresh || part.ticked)) {
        Snapshot delta{.kind = PartKind::members};
        const auto members = out.as_set();
        for (const auto& member : members.values()) {
            if (std::ranges::none_of(part.added, [&](const auto& item) { return item.equals(member); })) {
                delta.removed.emplace_back(member);
            }
        }
        for (const auto& member : part.added) {
            if (!members.begin_mutation(now).contains(member.view())) {
                delta.added.emplace_back(member.view());
            }
        }
        services::detail::deliver(out, delta);
    } else if (!fresh && part.arrival) {
        auto mutation = out.as_window().begin_mutation(now);
        if (part.restart) {
            mutation.clear();
        }
        mutation.push(part.arrival->view());
    } else if (fresh || part.ticked) {
        services::detail::deliver(out, part);
    }
}
} // namespace

SamplePtr sample_fields(const hgraph::TSInputView& input, const SampleSource& source, bool valid, bool modified) {
    auto snapshot = services::detail::capture(input, nullptr, true);
    mark_ticks(snapshot.value(), input, false);
    return std::make_shared<FieldSample>(FieldSample{source, valid, modified, std::move(*snapshot)});
}

void deliver_fields(const hgraph::TSOutputView& output, const FieldSample& sample, SampleSource& previous) {
    apply_fields(output, sample.fields, previous != sample.source);
    previous = sample.source;
}

} // namespace hglrt::detail

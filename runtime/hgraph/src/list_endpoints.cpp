// The temporal forms of a list and of a tuple (list_endpoints.h).
#include <hglrt/list_endpoints.h>

#include <hgraph/runtime/graph.h>
#include <hgraph/runtime/lifecycle_observer.h>
#include <hgraph/types/time_series/ts_data/ops.h>
#include <hgraph/types/time_series/ts_output/forwarding.h>

#include <algorithm>
#include <cstddef>
#include <utility>
#include <vector>

namespace hglrt {

namespace {

bool is_fixed_composite(const hgraph::TSOutputView& part) {
    const auto* schema = part.schema();
    return schema->kind == hgraph::TSTypeKind::TSB ||
           (schema->kind == hgraph::TSTypeKind::TSL && !schema->is_unbounded_tsl());
}

/// `fn_valid` by the schema (END-7): hgraph takes a struct for valid once a
/// write reached it, whether or not a field of it holds a value.
bool holds_value(const hgraph::TSOutputView& part) {
    if (!part.valid()) {
        return false;
    }
    const auto kind = part.schema()->kind;
    if (kind != hgraph::TSTypeKind::TSB && kind != hgraph::TSTypeKind::TSL) {
        return true;
    }
    const auto size = part.data_view().indexed_child_count();
    for (std::size_t index = 0; index < size; ++index) {
        if (holds_value(part.indexed_child_at(index))) {
            return true;
        }
    }
    return size == 0;
}

/// Whether `part`, which holds no value now, lost one earlier in the cycle: it
/// was cleared, or a write to it cleared or dropped a part of it. Such a write
/// leaves `part` itself stamped as modified, not as cleared.
bool lost_value(const hgraph::TSOutputView& part) {
    const auto now = part.evaluation_time();
    const auto& tracking = part.data_view().tracking();
    if (tracking.cleared_at(now)) {
        return true;
    }
    const auto kind = part.schema()->kind;
    if (tracking.last_modified_time != now ||
        (kind != hgraph::TSTypeKind::TSB && kind != hgraph::TSTypeKind::TSL)) {
        return false;
    }
    if (kind == hgraph::TSTypeKind::TSL) {
        const auto list = part.as_list();
        const auto removed = list.removed_positions();
        if (removed.begin() != removed.end()) {
            return true;
        }
    }
    const auto size = part.data_view().indexed_child_count();
    for (std::size_t index = 0; index < size; ++index) {
        if (lost_value(part.indexed_child_at(index))) {
            return true;
        }
    }
    return false;
}

/// Clears `part`. hgraph marks what it clears as cleared in the cycle, and a
/// list then names the position in `removed`. One that held no value before the
/// clear, and lost none earlier in the cycle, has the mark taken off (TIME-7).
void withdraw(const hgraph::TSOutputView& part) {
    // The writer of a mapped result can be a link to its parent's slot: the
    // mark is on what it designates (`clear_windows`, windows.cpp).
    const auto owner = hgraph::resolve_forwarding_source(part.borrowed_ref());
    const auto now = part.evaluation_time();
    const bool owned = owner.bound() && !owner.forwarding();
    const bool lost = holds_value(part) || (owned && lost_value(owner));
    static_cast<void>(part.begin_mutation(now).invalidate());
    if (!lost && owned) {
        const auto& data = owner.data_view();
        const auto& ops = data.ops();
        auto& tracking = *ops.mutable_tracking_impl(ops.context, data.mutable_data());
        if (tracking.cleared_at(now)) {
            tracking.last_empty_delta_time = hgraph::MIN_DT;
        }
    }
}

/// Whether `schema` has a dictionary or a growing list in it, at any depth,
/// which can drop what it holds.
bool can_drop(const hgraph::TSValueTypeMetaData& schema) {
    switch (schema.kind) {
    case hgraph::TSTypeKind::TSD: return true;
    case hgraph::TSTypeKind::TSL: return schema.is_unbounded_tsl() || can_drop(*schema.element_ts());
    case hgraph::TSTypeKind::TSB:
        return std::any_of(schema.fields(), schema.fields() + schema.field_count(),
                           [](const auto& field) { return can_drop(*field.type); });
    default: return false;
    }
}

/// Whether `schema` has a dictionary in it, at any depth.
bool has_dictionary(const hgraph::TSValueTypeMetaData& schema) {
    switch (schema.kind) {
    case hgraph::TSTypeKind::TSD: return true;
    case hgraph::TSTypeKind::TSL: return has_dictionary(*schema.element_ts());
    case hgraph::TSTypeKind::TSB:
        return std::any_of(schema.fields(), schema.fields() + schema.field_count(),
                           [](const auto& field) { return has_dictionary(*field.type); });
    default: return false;
    }
}

/// Clears any silent keys and key set on a dictionary (at any depth) that
/// holds no valid value, where hgraph's `invalidate` skips its contents
/// (SET-1, MAP-1, TIME-10, END-10).
void clear_silent_dictionaries(const hgraph::TSOutputView& part) {
    if (!has_dictionary(*part.schema())) {
        return;
    }
    const auto kind = part.schema()->kind;
    if (kind == hgraph::TSTypeKind::TSD) {
        const auto entries = part.as_dict();
        const bool silent = !part.valid();
        std::vector<hgraph::Value> keys;
        for (const auto key : entries.keys()) {
            clear_silent_dictionaries(entries.at(key));
            if (silent) {
                keys.emplace_back(key);
            }
        }
        if (!silent) {
            return;
        }
        const auto owner = hgraph::resolve_forwarding_source(part.borrowed_ref());
        if (!owner.bound() || owner.forwarding()) {
            return;
        }
        const auto now = part.evaluation_time();
        const auto& data = owner.data_view();
        const auto& dict_ops = static_cast<const hgraph::TSDDataOps&>(data.ops());
        for (const auto& key : keys) {
            static_cast<void>(
                dict_ops.remove_key_impl(dict_ops.context, data.mutable_data(), key.view(), now));
        }
        const auto key_set = data.as_dict().key_set().base();
        const auto& ks_ops = key_set.ops();
        auto& ks_tracking = *ks_ops.mutable_tracking_impl(ks_ops.context, data.mutable_data());
        if (ks_tracking.last_modified_time != hgraph::MIN_DT) {
            ks_tracking.last_modified_time = hgraph::MIN_DT;
            ks_tracking.last_empty_delta_time = now;
            ks_tracking.observers.notify_keys(now);
            ks_tracking.observers.notify(now);
        }
        return;
    }
    if (kind == hgraph::TSTypeKind::TSB || kind == hgraph::TSTypeKind::TSL) {
        const auto size = part.data_view().indexed_child_count();
        for (std::size_t index = 0; index < size; ++index) {
            clear_silent_dictionaries(part.indexed_child_at(index));
        }
    }
}

/// Clears the size of each growing list in the fixed `part` that lost every
/// value, which clearing `part` itself would leave.
void clear_vacant_sizes(const hgraph::TSOutputView& part) {
    const auto size = part.data_view().indexed_child_count();
    for (std::size_t index = 0; index < size; ++index) {
        const auto child = part.indexed_child_at(index);
        if (is_fixed_composite(child)) {
            clear_vacant_sizes(child);
        } else if (child.schema()->is_unbounded_tsl() && !child.valid() &&
                   child.data_view().indexed_child_count() != 0) {
            withdraw(child);
        }
    }
}

/// Clears `part`, which its list has dropped, and all it holds (TIME-10,
/// END-10, SET-1, MAP-1). Because the list has already shrunk, clearing `part`
/// wakes the readers of each part and its key set without marking the list's
/// live entries.
void clear_dropped(const hgraph::TSOutputView& part) {
    clear_silent_dictionaries(part);
    if (is_fixed_composite(part)) {
        clear_vacant_sizes(part);
    }
    if (part.valid() || (part.schema()->is_unbounded_tsl() && part.data_view().indexed_child_count() != 0)) {
        withdraw(part);
    }
    detail::clear_windows(part, detail::WindowReset::Withdrawn);
}

/// Whether `part` is a valid empty collection or empty fixed composite
/// (`list<T, 0>`, `tuple<>`, empty struct). Deferring its clear until the
/// evaluating node finishes preserves its pre-evaluation state if a later
/// write in the same evaluation restores the position (TIME-7, END-5), while
/// still clearing a final drop or a gap (TIME-10, END-10).
bool is_valid_empty(const hgraph::TSOutputView& part) {
    if (!part.valid()) {
        return false;
    }
    switch (part.schema()->kind) {
    case hgraph::TSTypeKind::TSS: return part.as_set().empty();
    case hgraph::TSTypeKind::TSD: return part.as_dict().empty();
    case hgraph::TSTypeKind::TSL:
    case hgraph::TSTypeKind::TSB: return part.data_view().indexed_child_count() == 0;
    default: return false;
    }
}

/// Clears valid empty tail elements that remain dropped when the evaluating
/// node finishes (TIME-7, END-5, TIME-10, END-10, SET-1, MAP-1).
struct DeferredEmptyTail final : hgraph::LifecycleObserver {
    struct Entry {
        hgraph::TSOutputView list;
        std::size_t index;
        hgraph::TSOutputView child;
    };

    hgraph::LifecycleObserverList* registered{nullptr};
    std::vector<Entry> entries{};

    void defer(hgraph::LifecycleObserverList& observers, const hgraph::TSOutputView& list, std::size_t index,
               const hgraph::TSOutputView& child) {
        if (registered != &observers) {
            flush();
            observers.add(this);
            registered = &observers;
        }
        const void* storage = list.data_view().data();
        for (auto& existing : entries) {
            if (existing.list.data_view().data() == storage && existing.index == index) {
                existing.list = list.borrowed_ref();
                existing.child = child.borrowed_ref();
                return;
            }
        }
        entries.push_back(Entry{list.borrowed_ref(), index, child.borrowed_ref()});
    }

    void flush() {
        if (registered != nullptr) {
            registered->remove(this);
            registered = nullptr;
        }
        if (entries.empty()) {
            return;
        }
        auto pending = std::move(entries);
        entries.clear();
        for (const auto& entry : pending) {
            if (entry.index >= entry.list.data_view().indexed_child_count()) {
                clear_dropped(entry.child);
            }
        }
    }

    void discard() {
        if (registered != nullptr) {
            registered->remove(this);
            registered = nullptr;
        }
        entries.clear();
    }

    void on_after_node_evaluation(const hgraph::NodeView&) override { flush(); }
    void on_after_graph_evaluation(const hgraph::GraphView&) override { flush(); }
    void on_before_stop_graph(const hgraph::GraphView&) override { discard(); }
};

DeferredEmptyTail& deferred_empty_tail() {
    thread_local DeferredEmptyTail pending;
    return pending;
}

} // namespace

// By the schema, as `clear_windows` (windows.cpp): the forms of the parts do
// not matter to what is cleared.
void detail::renewed(const hgraph::TSOutputView& part) {
    const auto* schema = part.schema();
    if (schema->kind == hgraph::TSTypeKind::TSW) {
        window_invalidate(part.as_window());
    } else if (schema->kind == hgraph::TSTypeKind::TSS) {
        if (!part.as_set().empty()) {
            withdraw(part);
        }
    } else if (schema->kind == hgraph::TSTypeKind::TSD) {
        if (!part.as_dict().empty()) {
            withdraw(part);
        }
    } else if (schema->is_unbounded_tsl()) {
        // Not `valid`: a list that lost every value still has its size.
        if (part.data_view().indexed_child_count() != 0) {
            withdraw(part);
        }
    } else if (is_fixed_composite(part)) {
        // One with no parts is empty.
        if (part.data_view().indexed_child_count() == 0) {
            return;
        }
        // The parts first: a clear of one writes to the part that holds it.
        clear_vacant_sizes(part);
        clear_windows(part, WindowReset::All);
        if (part.valid()) {
            withdraw(part);
        }
    } else if (part.valid()) {
        withdraw(part);
    }
}

void detail::withdraw_leaving(const hgraph::TSOutputView& child) {
    // hgraph's clear reaches the entries, positions and fields of `child` at
    // every depth, and wakes the readers of each.
    clear_silent_dictionaries(child);
    if (child.valid()) {
        withdraw(child);
    }
    clear_windows(child, WindowReset::Withdrawn);
}

void detail::withdraw_leaving_key(const hgraph::TSOutputView& dictionary, const hgraph::ValueView& key) {
    if (const auto entries = dictionary.as_dict(); entries.contains(key)) {
        withdraw_leaving(entries.at(key));
    }
}

void detail::withdraw_tail(const hgraph::TSOutputView& list, std::size_t size) {
    const auto held = list.data_view().indexed_child_count();
    if (size >= held) {
        return;
    }
    const auto graph = list.owner_graph();
    const bool defer_empty = graph.valid() && graph.evaluating();
    // The list shrinks first. Cleared before, its last value would leave it with
    // none for a moment, which a dictionary around it records as a loss (END-5).
    std::vector<hgraph::TSOutputView> immediate;
    std::vector<std::pair<std::size_t, hgraph::TSOutputView>> deferred;
    for (std::size_t index = size; index < held; ++index) {
        auto child = list.indexed_child_at(index);
        if (defer_empty && is_valid_empty(child)) {
            deferred.emplace_back(index, std::move(child));
        } else {
            immediate.push_back(std::move(child));
        }
    }
    list.as_list().resize(size);
    for (const auto& child : immediate) {
        clear_dropped(child);
    }
    if (!deferred.empty()) {
        const auto resolved = hgraph::resolve_forwarding_source(list.borrowed_ref());
        const auto& storage_view = resolved.bound() && !resolved.forwarding() ? resolved : list;
        auto& pending = deferred_empty_tail();
        auto& observers = graph.lifecycle_observers();
        for (const auto& [index, child] : deferred) {
            pending.defer(observers, storage_view, index, child);
        }
    }
}

void detail::revived(const hgraph::TSOutputView& part) {
    const auto owner = hgraph::resolve_forwarding_source(part.borrowed_ref());
    if (!owner.bound() || owner.forwarding()) {
        return;
    }
    const auto now = part.evaluation_time();
    const auto& tracking = owner.data_view().tracking();
    if (!part.valid() && tracking.cleared_at(now)) {
        tracking.parent.notify_child_modified(now);
    }
}

void detail::withdraw_lost(const hgraph::TSOutputView& target, const hgraph::TSInputView& source) {
    const auto* schema = target.schema();
    if (!can_drop(*schema)) {
        return;
    }
    // CTRL-2: the delta of a source that follows another connection now does
    // not name all that the one before held. hgraph says it of each part of
    // what moved.
    const bool moved = source.delta_is_sampled_rebind();
    if (schema->kind == hgraph::TSTypeKind::TSD) {
        const auto held = target.as_dict();
        const auto input = source.as_dict();
        if (moved) {
            for (const auto key : held.keys()) {
                if (!input.contains(key)) {
                    withdraw_leaving(held.at(key));
                }
            }
        } else {
            for (const auto key : input.removed_keys()) {
                if (!input.contains(key)) {
                    withdraw_leaving_key(target, key);
                }
            }
        }
        if (can_drop(*schema->element_ts())) {
            for (const auto& [key, child] : input.items()) {
                if ((moved || child.modified() || child.delta_is_sampled_rebind()) && held.contains(key)) {
                    withdraw_lost(held.at(key), child);
                }
            }
        }
        return;
    }
    const auto size = source.data_view().indexed_child_count();
    if (schema->is_unbounded_tsl()) {
        withdraw_tail(target, size);
    }
    const auto both = std::min(size, target.data_view().indexed_child_count());
    for (std::size_t index = 0; index < both; ++index) {
        const auto child = source.indexed_child_at(index);
        if (moved || child.modified() || child.delta_is_sampled_rebind()) {
            withdraw_lost(target.indexed_child_at(index), child);
        }
    }
}

bool detail::keeps_size(const hgraph::TSOutputView& part) {
    const auto size = part.data_view().indexed_child_count();
    for (std::size_t index = 0; index < size; ++index) {
        const auto child = part.indexed_child_at(index);
        if (is_fixed_composite(child) ? keeps_size(child)
                                      : child.schema()->is_unbounded_tsl() && !child.valid() &&
                                            child.data_view().indexed_child_count() != 0) {
            return true;
        }
    }
    return false;
}

void detail::refused_delta(std::string message, std::source_location where) {
    fail_uncoded(std::move(message), where);
}

} // namespace hglrt

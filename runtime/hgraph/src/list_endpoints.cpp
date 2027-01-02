// The temporal forms of a list and of a tuple (list_endpoints.h).
#include "list_growth.h"

#include <hglrt/list_endpoints.h>

#include <hgraph/runtime/executor.h>
#include <hgraph/runtime/graph.h>
#include <hgraph/runtime/lifecycle_observer.h>
#include <hgraph/types/time_series/ts_data/ops.h>
#include <hgraph/types/time_series/ts_output/forwarding.h>

#include <algorithm>
#include <cstddef>
#include <memory>
#include <unordered_map>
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

/// Record before the first write, including a shrink. Regrowth reuses the
/// index and must not replace its initial validity (TIME-7, END-5).
void remember_position(const hgraph::TSOutputView& storage, std::size_t index, bool dropped = false) {
    const auto kind = storage.schema()->element_ts()->kind;
    if (!detail::ListGrowth::tracks_positions(kind)) {
        return;
    }
    auto* positions = detail::ListGrowth::positions(storage.data_view(), storage.evaluation_time(), true);
    if (!positions) {
        return;
    }
    if (dropped && (!positions->first_dropped || index < *positions->first_dropped)) {
        positions->first_dropped = index;
    }
    if (!positions->before.contains(index)) {
        const auto child = storage.indexed_child_at(index);
        // END-7: hgraph calls a dictionary valid whatever its entries hold.
        positions->before.emplace(index, detail::holds_entry_value(child.data_view()));
    }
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

/// Whether `part` is an empty collection or a composite with no children.
bool is_empty_collection(const hgraph::TSOutputView& part) {
    switch (part.schema()->kind) {
    case hgraph::TSTypeKind::TSS: return part.as_set().empty();
    case hgraph::TSTypeKind::TSD: return part.as_dict().empty();
    case hgraph::TSTypeKind::TSL:
    case hgraph::TSTypeKind::TSB: return part.data_view().indexed_child_count() == 0;
    default: return false;
    }
}

/// Whether the writer can give `part`, which its list drops, back with no tick: an
/// empty collection, or a set, whose members net to no change (TIME-7, END-5).
bool can_return_quietly(const hgraph::TSOutputView& part) {
    return part.valid() && (part.schema()->kind == hgraph::TSTypeKind::TSS || is_empty_collection(part));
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

/// TIME-7, END-5. A vacant list still has an addressable extent. Shrink
/// the owned storage without publishing a child modification to its parent.
/// The SDK retains truncated slots for the rest of the cycle (TIME-10).
void clear_silent_sizes(const hgraph::TSOutputView& part) {
    const auto* schema = part.schema();
    if (schema->kind != hgraph::TSTypeKind::TSL && schema->kind != hgraph::TSTypeKind::TSB) {
        return;
    }
    const auto size = part.data_view().indexed_child_count();
    // END-7: a struct or a tuple that lost every value stays valid to hgraph,
    // and so does a list of them. Asked before the parts lose their sizes.
    const bool vacant = schema->is_unbounded_tsl() && size != 0 && !holds_value(part);
    for (std::size_t index = 0; index < size; ++index) {
        clear_silent_sizes(part.indexed_child_at(index));
    }
    if (!vacant) {
        return;
    }
    const auto owner = hgraph::resolve_forwarding_source(part.borrowed_ref());
    if (owner.bound() && !owner.forwarding()) {
        const auto& data = owner.data_view();
        const auto& ops = static_cast<const hgraph::IndexedTSDataOps&>(data.ops());
        // The choice is of growth alone, and this shrinks.
        ops.resize_impl(ops.context, data.mutable_data(), 0, part.evaluation_time(), hgraph::TSLRegrowth::Keep);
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
            const auto entry = entries.at(key);
            clear_silent_dictionaries(entry);
            if (silent) {
                // TIME-10, END-10, TYPE-16. A saved reference can read this
                // slot until cycle end. Clear vacant sizes and warming windows
                // while the entry is still reachable through the dictionary.
                detail::clear_windows(entry, detail::WindowReset::Withdrawn);
                clear_silent_sizes(entry);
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

/// Clears `part`, which its list has dropped, and all it holds (TIME-10,
/// END-10, SET-1, MAP-1). Because the list has already shrunk, clearing `part`
/// wakes the readers of each part and its key set without marking the list's
/// live entries.
void clear_dropped(const hgraph::TSOutputView& part) {
    clear_silent_dictionaries(part);
    detail::clear_vacant_sizes(part);
    if (part.valid()) {
        withdraw(part);
    }
    detail::clear_windows(part, detail::WindowReset::Withdrawn);
}

/// TIME-7, END-5: the writer can give an empty child or a set back with no tick. Keep
/// its value until this writer leaves, then clear positions still removed
/// or out of range (TIME-10, END-10). hgraph retains dropped storage this cycle.
class QuietTail final : public hgraph::LifecycleObserver {
    struct Entry {
        hgraph::TSOutputView list;
        std::size_t index;
        hgraph::TSOutputView child;
        bool removed;
    };

  public:
    explicit QuietTail(hgraph::LifecycleObserverList& observers) : observers_(observers) {}
    ~QuietTail() override {
        if (registered_) {
            observers_.remove(this);
        }
    }

    /// The root's after-evaluation queue owns the observer for this cycle
    /// (ERR-8). Even if a lifecycle callback throws before ours can run,
    /// dropping the queued callable unregisters us and releases the views.
    static std::shared_ptr<QuietTail> for_cycle(const hgraph::GraphView& graph, bool create = true) {
        auto& observers = graph.lifecycle_observers();
        thread_local std::unordered_map<hgraph::LifecycleObserverList*, std::weak_ptr<QuietTail>> cycles;
        if (auto found = cycles.find(&observers); found != cycles.end()) {
            if (auto current = found->second.lock()) {
                return current;
            }
        }
        if (!create) {
            return {};
        }
        std::erase_if(cycles, [](const auto& cycle) { return cycle.second.expired(); });
        auto pending = std::make_shared<QuietTail>(observers);
        graph.executor().engine_control().add_after_evaluation_notification(
            [pending] { static_cast<void>(pending); });
        cycles.emplace(&observers, pending);
        return pending;
    }

    void defer(const hgraph::GraphView& graph, const hgraph::NodeView& writer,
               const hgraph::TSOutputView& list, std::size_t index, hgraph::TSOutputView child,
               bool removed = false) {
        if (!registered_) {
            observers_.add(this);
            registered_ = true;
        }
        auto [pending, first] = graphs_[graph.data()].try_emplace(writer.data());
        writer_count_ += first;
        // A shrink and regrowth can leave the same slot pending again.
        // The parts of one output can share `data()`, so the tracking record
        // names the slot (END-3).
        const auto* slot = &child.data_view().tracking();
        pending->second.insert_or_assign(slot, Entry{list.borrowed_ref(), index, std::move(child), removed});
    }

    static std::shared_ptr<QuietTail> pending_for(const hgraph::NodeView& writer) {
        const auto graph = writer.valid() ? writer.graph() : hgraph::GraphView{};
        return graph.valid() && graph.evaluating() ? for_cycle(graph, false) : nullptr;
    }

    Entry* find(const hgraph::NodeView& writer, const void* slot) {
        const auto graph = graphs_.find(writer.graph().data());
        if (graph == graphs_.end()) {
            return nullptr;
        }
        const auto pending = graph->second.find(writer.data());
        if (pending == graph->second.end()) {
            return nullptr;
        }
        const auto entry = pending->second.find(slot);
        return entry == pending->second.end() ? nullptr : &entry->second;
    }

    void on_after_node_evaluation(const hgraph::NodeView& writer) override {
        auto graph = graphs_.find(writer.graph().data());
        if (graph == graphs_.end()) {
            return;
        }
        if (auto pending = graph->second.extract(writer.data()); !pending.empty()) {
            if (graph->second.empty()) {
                graphs_.erase(graph);
            }
            release_writers(1);
            clear(pending.mapped());
        }
    }

    void on_after_graph_evaluation(const hgraph::GraphView& graph) override {
        // The SDK calls the after-node hook on unwind, but an earlier
        // observer can interrupt that dispatch. Clear before capture resumes
        // its parent, and only for the graph leaving its evaluation (ERR-8).
        if (auto pending = graphs_.extract(graph.data()); !pending.empty()) {
            release_writers(pending.mapped().size());
            for (const auto& [writer, entries] : pending.mapped()) {
                clear(entries);
            }
        }
    }

    void on_before_stop_graph(const hgraph::GraphView& graph) override {
        // Teardown can follow a failed dispatch. Discard borrowed cursors
        // here because the graph may be stopping at a different time.
        if (auto pending = graphs_.extract(graph.data()); !pending.empty()) {
            release_writers(pending.mapped().size());
        }
    }

  private:
    using Entries = std::unordered_map<const void*, Entry>;
    using Writers = std::unordered_map<const void*, Entries>;

    static void clear(const Entries& entries) {
        for (const auto& [slot, entry] : entries) {
            if (entry.removed || entry.index >= entry.list.data_view().indexed_child_count()) {
                clear_dropped(entry.child);
            }
        }
    }

    void release_writers(std::size_t count) {
        writer_count_ -= count;
        if (writer_count_ == 0) {
            observers_.remove(this);
            registered_ = false;
        }
    }

    hgraph::LifecycleObserverList& observers_;
    std::unordered_map<const void*, Writers> graphs_;
    std::size_t writer_count_ = 0;
    bool registered_ = false;
};

} // namespace

void detail::clear_vacant_sizes(const hgraph::TSOutputView& part) {
    if (is_fixed_composite(part)) {
        const auto size = part.data_view().indexed_child_count();
        for (std::size_t index = 0; index < size; ++index) {
            clear_vacant_sizes(part.indexed_child_at(index));
        }
    } else if (part.schema()->is_unbounded_tsl() && !part.valid() && part.data_view().indexed_child_count() != 0) {
        withdraw(part);
        // IDX-7: invalidating an already invalid row can leave its storage
        // untouched. Its end moved even though it lost no value. Wake the
        // row's readers without publishing a value on its parent.
        if (part.data_view().indexed_child_count() != 0) {
            clear_silent_sizes(part);
        }
        const auto owner = hgraph::resolve_forwarding_source(part.borrowed_ref());
        if (owner.bound() && !owner.forwarding()) {
            const auto& data = owner.data_view();
            const auto& ops = data.ops();
            ops.mutable_tracking_impl(ops.context, data.mutable_data())->observers.notify(part.evaluation_time());
        }
    }
}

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
    // every depth, and wakes the readers of each. A reader of the dictionary
    // asks what the lists of a removed entry held (TIME-3, TIME-7).
    remember_lists_before_clear(child);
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

const detail::PositionValues* detail::position_values(const hgraph::TSDataView& list, datetime now) {
    const auto* positions = ListGrowth::positions(list, now, false);
    return positions ? &positions->before : nullptr;
}

bool detail::pending_removal(const hgraph::TSOutputView& child) {
    const auto writer = child.owner_node();
    const auto pending = QuietTail::pending_for(writer);
    if (!pending) {
        return false;
    }
    const auto storage = hgraph::resolve_forwarding_source(child.borrowed_ref());
    if (!storage.bound() || storage.forwarding()) {
        return false;
    }
    const auto* entry = pending->find(writer, &storage.data_view().tracking());
    return entry && entry->removed;
}

void detail::writing_position(const hgraph::TSOutputView& list, std::size_t index, PositionWrite action) {
    const auto kind = list.schema()->element_ts()->kind;
    const auto storage = hgraph::resolve_forwarding_source(list.borrowed_ref());
    if (!storage.bound() || storage.forwarding()) {
        return;
    }
    // CTRL-13.2: a reader that leaves the list in this cycle never held what is
    // written to a position with no value, unless the position lost one earlier
    // in the cycle. `list_before` leaves out what the list grew by.
    const auto& data = storage.data_view();
    if (!list.schema()->is_unbounded_tsl() ||
        index < data.as_list().previous_size(storage.evaluation_time())) {
        if (const auto part = storage.indexed_child_at(index); !holds_value(part) && !lost_value(part)) {
            remember_vacant(part);
        }
    }
    if (!ListGrowth::tracks_positions(kind)) {
        return;
    }
    remember_position(storage, index);
    if (action != PositionWrite::Supply) {
        return;
    }
    const auto writer = list.owner_node();
    if (auto pending = QuietTail::pending_for(writer)) {
        if (auto* entry = pending->find(writer, &storage.indexed_child_at(index).data_view().tracking())) {
            entry->removed = false;
        }
    }
}

// TIME-7, END-5: clearing a published [], () or struct with no field would wake its readers immediately.
// Settle the removal at the writer boundary unless another write supplies it.
bool detail::removing_position(const hgraph::TSOutputView& list, std::size_t index) {
    const auto storage = hgraph::resolve_forwarding_source(list.borrowed_ref());
    if (!storage.bound() || storage.forwarding()) {
        return false;
    }
    remember_position(storage, index);
    auto child = storage.indexed_child_at(index);
    if (child.schema()->kind == hgraph::TSTypeKind::TSD || !is_empty_collection(child)) {
        return false;
    }
    const auto writer = list.owner_node();
    const auto graph = writer.valid() ? writer.graph() : hgraph::GraphView{};
    if (!graph.valid() || !graph.evaluating()) {
        return false;
    }
    QuietTail::for_cycle(graph)->defer(graph, writer, storage, index, std::move(child), true);
    return true;
}

void detail::withdraw_tail(const hgraph::TSOutputView& list, std::size_t size) {
    const auto held = list.data_view().indexed_child_count();
    if (size >= held) {
        return;
    }
    // Even when the output forwards into a parent slot, the evaluation to
    // await is that of the node publishing through the original output.
    const auto writer = list.owner_node();
    const auto graph = writer.valid() ? writer.graph() : hgraph::GraphView{};
    auto storage = hgraph::resolve_forwarding_source(list.borrowed_ref());
    const bool defer = graph.valid() && graph.evaluating() && storage.bound() && !storage.forwarding();
    // The list shrinks first. Cleared before, its last value would leave it with
    // none for a moment, which a dictionary around it records as a loss (END-5).
    std::vector<hgraph::TSOutputView> dropped;
    std::shared_ptr<QuietTail> pending;
    for (std::size_t index = size; index < held; ++index) {
        if (storage.bound() && !storage.forwarding()) {
            remember_position(storage, index, true);
        }
        auto child = list.indexed_child_at(index);
        if (defer && can_return_quietly(child)) {
            if (!pending) {
                pending = QuietTail::for_cycle(graph);
            }
            pending->defer(graph, writer, storage, index, storage.indexed_child_at(index));
        } else {
            dropped.push_back(std::move(child));
        }
    }
    list.as_list().resize(size);
    for (const auto& child : dropped) {
        clear_dropped(child);
    }
}

void detail::resize_keeping(const hgraph::TSOutputView& list, std::size_t size, RegrownSets sets) {
    const auto held = list.data_view().indexed_child_count();
    list.as_list().resize(size, hgraph::TSLRegrowth::Keep);
    if (sets == RegrownSets::Net || list.schema()->element_ts()->kind != hgraph::TSTypeKind::TSS) {
        return;
    }
    for (std::size_t index = held; index < size; ++index) {
        if (const auto child = list.indexed_child_at(index); child.valid() && !child.as_set().empty()) {
            withdraw(child);
        }
    }
}

void detail::remember_list_value(const hgraph::TSOutputView& list) {
    const auto owner = hgraph::resolve_forwarding_source(list.borrowed_ref());
    if (owner.bound() && !owner.forwarding()) {
        ListGrowth::record(owner.data_view(), list.evaluation_time());
    }
}

void detail::remember_dictionary_value(const hgraph::TSOutputView& dictionary) {
    const auto owner = hgraph::resolve_forwarding_source(dictionary.borrowed_ref());
    if (owner.bound() && !owner.forwarding()) {
        ListGrowth::record(owner.data_view(), dictionary.evaluation_time());
    }
}

void detail::remember_lists_before_clear(const hgraph::TSOutputView& target) {
    const auto* schema = target.schema();
    if (schema->is_unbounded_tsl()) {
        // Clearing a growing list drops its slots. Its own storage survives.
        remember_list_value(target);
    } else if (schema->kind == hgraph::TSTypeKind::TSD) {
        remember_dictionary_value(target);
    } else if (is_fixed_composite(target) && can_drop(*schema)) {
        const auto count = target.data_view().indexed_child_count();
        for (std::size_t index = 0; index < count; ++index) {
            remember_lists_before_clear(target.indexed_child_at(index));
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

namespace {

/// Whether a write of the cycle left the list `part` with no value. hgraph calls
/// such a list unmodified, so `modified_items` of what holds it leaves it out, and
/// the view's `last_modified_time` gives no time for it. Its tracking record does.
bool emptied(const hgraph::TSInputView& part) {
    if (part.schema()->kind != hgraph::TSTypeKind::TSL || part.valid() || !part.data_view().valid()) {
        return false;
    }
    const auto now = part.evaluation_time();
    const auto& tracking = part.data_view().tracking();
    return tracking.last_modified_time == now || tracking.cleared_at(now);
}

} // namespace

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
        remember_dictionary_value(target);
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
    const auto visit = [&](std::size_t index) {
#ifdef HGLRT_COUNT_COPY_VISITS
        ++copy_visits().withdrawals;
#endif
        const auto child = source.indexed_child_at(index);
        if (moved || child.modified() || child.delta_is_sampled_rebind() || emptied(child)) {
            if (schema->kind == hgraph::TSTypeKind::TSL) {
                // TYPE-16: the copy can take the position's last value.
                writing_position(target, index, PositionWrite::Invalidate);
            }
            withdraw_lost(target.indexed_child_at(index), child);
        }
    };
    if (schema->is_unbounded_tsl() && !moved) {
        // MAP-6, TYPE-16: the tail was withdrawn above. Only overlapping
        // positions need a record of their previous value before the copy.
        const auto list = source.as_list();
        if (schema->element_ts()->kind == hgraph::TSTypeKind::TSL) {
            // TIME-7, END-5: `modified_items` leaves out a row that lost its last
            // value, which the reader of the copy finds in `removed` by what is
            // recorded here. The list's own record of the cycle has each row that
            // was written, that one too.
            const auto rows = source.data_view().as_list();
            for (const std::size_t index : rows.modified_indices()) {
                if (index < both) {
                    visit(index);
                }
            }
        } else {
            for (const auto& [index, child] : list.modified_items()) {
                static_cast<void>(child);
                if (index < both) {
                    visit(index);
                }
            }
        }
        for (const std::size_t index : list.removed_positions()) {
            if (index < both) {
                writing_position(target, index, PositionWrite::Invalidate);
            }
        }
    } else {
        for (std::size_t index = 0; index < both; ++index) {
            visit(index);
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
    fail(codes::size_mismatch, std::move(message), where);
}

} // namespace hglrt

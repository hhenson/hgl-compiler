// MAP-10, TYPE-11, END-3. Materialise and update a mapped child's result.
// An entry can contain both sampled windows and the child's own arrivals.
#include <hglrt/keyed.h>

#include <hgraph/types/time_series/ts_data/checkpoint.h>
#include <hgraph/types/time_series/ts_output/forwarding.h>

namespace hglrt::keyed_detail {
namespace {

/// A returning child can still hold earlier samples. Import that history
/// quietly into the fresh slot before publishing the one arrival. Replaying
/// the source delta alone would assume the dictionary still had its history.
void publish_arrival(const hgraph::TSOutputView& target, const hgraph::TSWInputView& source) {
    const auto output = target.as_window();
    if (source.size() > 1) {
        hgraph::TSCheckpointImage history;
        history.schema = target.schema();
        hgraph::ListBuilder values{output.data_view().layout().element_binding};
        for (std::size_t i = 0; i + 1 < source.size(); ++i) {
            values.push_back(source.at(i));
            history.window_times.push_back(source.time_at(i));
        }
        history.payload = values.build();
        history.last_modified_time = history.window_times.back();
        // Restore into the same owned storage that receives the arrival.
        const auto owner = hgraph::resolve_forwarding_source(target.borrowed_ref());
        hgraph::restore_ts_checkpoint(owner.data_view(), history);
    }
    output.begin_mutation(target.evaluation_time()).push(source.delta_value());
}

// TYPE-16, MAP-10. Membership changes include keys with no valid value.
// Only the modified entries need their window histories updated.
void forward_dictionary(const hgraph::TSOutputView& target, const hgraph::TSInputView& source) {
    const auto input = source.as_dict();
    const auto output = target.as_dict();
    const auto now = target.evaluation_time();
    auto mutation = output.begin_mutation(now);
    for (const auto key : input.removed_keys()) {
        if (output.contains(key) && !input.contains(key)) {
            static_cast<void>(mutation.erase(key));
        }
    }
    for (const auto key : input.added_keys()) {
        static_cast<void>(mutation.at(key));
    }
    for (const auto& [key, child] : input.modified_items()) {
        forward_map_entry({target.output(), mutation.at(key), now}, child);
    }
}

} // namespace

void publish_map_entry(const hgraph::TSOutputView& target, const hgraph::TSInputView& source) {
    if (!source.valid()) {
        return;
    }
    const auto* schema = source.schema();
    const auto now = target.evaluation_time();
    if (schema->kind == hgraph::TSTypeKind::TSW) {
        const auto window = source.as_window();
        if (window.modified() && detail::window_has_arrival(window)) {
            publish_arrival(target, window);
            return;
        }
    } else if (schema->contains_window() && !source.delta_is_sampled_rebind()) {
        // CTRL-2. A dynamic collection owns its children. Only its root
        // knows about a rebind. Descend only when it was not sampled.
        if (schema->kind == hgraph::TSTypeKind::TSD) {
            auto mutation = target.as_dict().begin_mutation(now);
            const auto input = source.as_dict();
            for (const auto& [key, child] : input.items()) {
                // Even a still-invalid child occupies its key.
                publish_map_entry({target.output(), mutation.at(key), now}, child);
            }
            if (!target.valid()) {
                mutation.touch();
            }
        } else {
            // Bundles and both list forms have indexed children.
            const auto size = source.data_view().indexed_child_count();
            if (schema->is_unbounded_tsl()) {
                target.as_list().resize(size);
            }
            for (std::size_t i = 0; i < size; ++i) {
                publish_map_entry(target.indexed_child_at(i), source.indexed_child_at(i));
            }
            if (!target.valid()) {
                target.data_view().begin_mutation(now).mark_empty_delta();
            }
        }
        return;
    }

    hgraph::reconcile_current_state(target, source, {
        .scope = hgraph::TSCurrentReconcileScope::Sample,
        .sample_all = true,
        .membership = true,
    });
    detail::clear_windows(target, detail::WindowReset::Withdrawn);
    // MAP-10, TIME-7: an empty dictionary is itself a publication.
    if (schema->kind == hgraph::TSTypeKind::TSD && !target.valid()) {
        target.as_dict().begin_mutation(now).touch();
    }
}

void forward_map_entry(const hgraph::TSOutputView& target, const hgraph::TSInputView& source) {
    if (!source.valid()) {
        if (target.valid()) {
            static_cast<void>(target.begin_mutation(target.evaluation_time()).invalidate());
        }
        detail::clear_windows(target, detail::WindowReset::Withdrawn);
    } else if (!target.schema()->contains_window()) {
        hgraph::forward_delta(target, source);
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
    } else if (target.schema()->kind == hgraph::TSTypeKind::TSD) {
        forward_dictionary(target, source);
    } else {
        // CTRL-2, TYPE-11, TYPE-16c. A field or position can rebind or
        // withdraw in place while its siblings continue to take arrivals.
        const auto size = source.data_view().indexed_child_count();
        if (target.schema()->is_unbounded_tsl() && size != target.data_view().indexed_child_count()) {
            target.as_list().resize(size);
        }
        for (std::size_t i = 0; i < size; ++i) {
            const auto child = source.indexed_child_at(i);
            if (!child.valid() || child.modified() || child.delta_is_sampled_rebind()) {
                forward_map_entry(target.indexed_child_at(i), child);
            }
        }
    }
}

} // namespace hglrt::keyed_detail

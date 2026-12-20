// MAP-10, TYPE-11, END-3. Materialise and update a mapped child's result.
// An entry can contain both sampled windows and the child's own arrivals.
#include <hglrt/keyed.h>

#include <hgraph/types/time_series/ts_data/checkpoint.h>

namespace hglrt::keyed_detail {
namespace {

bool fixed_children(const hgraph::TSOutputView& target) {
    const auto* schema = target.schema();
    return schema->kind == hgraph::TSTypeKind::TSB ||
           (schema->kind == hgraph::TSTypeKind::TSL && !schema->is_unbounded_tsl());
}

// END-4, END-9. Invalidation drops dynamic members but reuses fixed
// storage. Discard the windows there before withdrawing their parent.
void withdraw(const hgraph::TSOutputView& target) {
    if (target.schema()->kind == hgraph::TSTypeKind::TSW) {
        window_invalidate(target.as_window());
        return;
    }
    if (!target.valid()) {
        return;
    }
    if (fixed_children(target) && target.schema()->contains_window()) {
        for (std::size_t i = 0; i < target.data_view().indexed_child_count(); ++i) {
            const auto child = target.indexed_child_at(i);
            if (child.schema()->contains_window()) {
                withdraw(child);
            }
        }
    }
    static_cast<void>(target.begin_mutation(target.evaluation_time()).invalidate());
}

// CTRL-2, END-4, END-9. Sampling a collection can invalidate a position
// without clearing its window. Drop those samples now, before a duration
// expiry can wake the new branch. A gap can itself be a fixed composite.
void clear_sample_gaps(const hgraph::TSOutputView& target) {
    const auto* schema = target.schema();
    if (!schema->contains_window()) {
        return;
    }
    const bool valid = target.valid();
    if (schema->kind == hgraph::TSTypeKind::TSW) {
        if (!valid) {
            withdraw(target);
        }
        return;
    }
    if (schema->kind == hgraph::TSTypeKind::TSD) {
        const auto dict = target.as_dict();
        for (const auto& child : dict.values()) {
            clear_sample_gaps(child);
        }
    } else {
        const auto size = target.data_view().indexed_child_count();
        for (std::size_t i = 0; i < size; ++i) {
            clear_sample_gaps(target.indexed_child_at(i));
        }
    }
    // Clearing a leaf can mark its enclosing result as published.
    if (!valid && target.valid()) {
        static_cast<void>(target.begin_mutation(target.evaluation_time()).invalidate());
    }
}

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
        hgraph::restore_ts_checkpoint(target.data_view(), history);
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
    clear_sample_gaps(target);
    // MAP-10, TIME-7: an empty dictionary is itself a publication.
    if (schema->kind == hgraph::TSTypeKind::TSD && !target.valid()) {
        target.as_dict().begin_mutation(now).touch();
    }
}

void forward_map_entry(const hgraph::TSOutputView& target, const hgraph::TSInputView& source) {
    if (!source.valid()) {
        withdraw(target);
    } else if (!target.schema()->contains_window()) {
        hgraph::forward_delta(target, source);
    } else if (!target.valid() || source.delta_is_sampled_rebind()) {
        publish_map_entry(target, source);
    } else if (target.schema()->kind == hgraph::TSTypeKind::TSW) {
        hgraph::forward_delta(target, source);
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

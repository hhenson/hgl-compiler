// MAP-10, TYPE-11, END-3. Materialise a newly published map entry.
// An entry can contain both sampled windows and the child's own arrivals.
#include <hglrt/keyed.h>

#include <hgraph/types/time_series/ts_data/checkpoint.h>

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
        hgraph::restore_ts_checkpoint(target.data_view(), history);
    }
    output.begin_mutation(target.evaluation_time()).push(source.delta_value());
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
    } else if (schema->contains_window()) {
        // Decide separately at each window. Sampling a whole composite
        // would turn every arrival in it into a replacement.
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
    // MAP-10, TIME-7: an empty dictionary is itself a publication.
    if (schema->kind == hgraph::TSTypeKind::TSD && !target.valid()) {
        target.as_dict().begin_mutation(now).touch();
    }
}

} // namespace hglrt::keyed_detail

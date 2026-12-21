// Window storage shared by output invalidation and mapped collection updates.
#include <hglrt/endpoints.h>

#include <hgraph/types/time_series/ts_data/ops.h>
#include <hgraph/types/time_series/ts_output/forwarding.h>

namespace hglrt::detail {

// END-4, END-9, TYPE-11. The SDK keeps the samples of a window under a
// fixed parent across invalidation. A sampled collection can also leave
// such windows behind in gaps (CTRL-2).
void clear_windows(const hgraph::TSOutputView& target, WindowReset reset) {
    const auto* schema = target.schema();
    if (!schema->contains_window()) {
        return;
    }
    // The SDK discards child history when invalidation drops the slots
    // of a dynamic collection. Sampling can leave those slots in place.
    if (reset == WindowReset::All &&
        (schema->kind == hgraph::TSTypeKind::TSD || schema->is_unbounded_tsl())) {
        return;
    }
    if (schema->kind == hgraph::TSTypeKind::TSW) {
        // TYPE-16c, MAP-10. A map writer can be a link to its parent's
        // slot. Even clear_impl on that link publishes a modification,
        // reviving an empty window or cancelling an enclosing row removal.
        // Only the owner's storage operation is silent.
        const auto owner = hgraph::resolve_forwarding_source(target.borrowed_ref());
        if (!owner.bound() || owner.forwarding()) {
            return;
        }
        // Even an empty valid window can have an exit in this cycle.
        const bool valid = owner.valid();
        if ((valid && reset == WindowReset::Withdrawn) || (!valid && owner.as_window().empty())) {
            return;
        }
        const auto& data = owner.data_view();
        const auto& ops = static_cast<const hgraph::TSWDataOps&>(data.ops());
        ops.clear_impl(ops.context, data.mutable_data(), owner.evaluation_time());
    } else if (schema->kind == hgraph::TSTypeKind::TSD) {
        const auto dict = target.as_dict();
        for (const auto& child : dict.values()) {
            clear_windows(child, reset);
        }
    } else {
        const auto size = target.data_view().indexed_child_count();
        for (std::size_t i = 0; i < size; ++i) {
            clear_windows(target.indexed_child_at(i), reset);
        }
    }
}

} // namespace hglrt::detail

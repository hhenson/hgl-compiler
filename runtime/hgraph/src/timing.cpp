// What an input lost in the present cycle (TIME-3, END-4): timing.h's
// `lost_in_cycle`, by hgraph's record of the cycle's changes.

#include <hglrt/timing.h>

#include <hgraph/types/time_series/ts_data/dict_view.h>
#include <hgraph/types/time_series/ts_data/indexed_view.h>
#include <hgraph/types/time_series/ts_input/target_link.h>

namespace hglrt {

namespace {

/// Whether `data`, which holds no value, held one before the cycle `now`.
bool had_value(const hgraph::TSDataView& data, hgraph::DateTime now) {
    if (!data.valid()) {
        return false;
    }
    if (data.tracking().cleared_at(now)) {
        return true;
    }
    switch (data.schema()->kind) {
        case hgraph::TSTypeKind::TSB:
        case hgraph::TSTypeKind::TSL: {
            const auto count = data.indexed_child_count();
            for (std::size_t index = 0; index < count; ++index) {
                if (had_value(data.indexed_child_at(index), now)) {
                    return true;
                }
            }
            if (data.schema()->is_unbounded_tsl()) {
                // A position cut off keeps its value to the cycle's end.
                const auto list = data.as_list();
                for (const auto& [index, child] : list.removed_items(now)) {
                    if (child.has_current_value() || had_value(child, now)) {
                        return true;
                    }
                }
            }
            return false;
        }
        default:
            return false;
    }
}

} // namespace

std::optional<bool> lost_in_cycle(const hgraph::TSInputView& input) {
    const auto now = input.evaluation_time();
    const auto endpoint = input.input_data_view();
    const auto* link = hgraph::detail::target_link_storage(endpoint);
    if (link != nullptr && link->structural_transition_active() && link->structural_transition_time() == now) {
        const auto before = link->previous_target_view();
        if (!before.valid()) {
            return std::nullopt;
        }
        if (!before.has_current_value()) {
            return had_value(before, now);
        }
        // One that published in this cycle may have had no value before it.
        return before.last_modified_time() == now ? std::nullopt : std::optional{true};
    }
    const auto& data = input.data_view();
    const auto* schema = input.schema();
    if (schema != nullptr && (schema->kind == hgraph::TSTypeKind::TSB ||
                              (schema->kind == hgraph::TSTypeKind::TSL && !schema->is_unbounded_tsl()))) {
        // A struct or a fixed list can be made of parts, each with a binding
        // of its own.
        std::optional<bool> lost{false};
        const auto count = data.valid() ? data.indexed_child_count() : 0;
        for (std::size_t index = 0; index < count; ++index) {
            const auto child = lost_in_cycle(input.indexed_child_at(index));
            if (child == true) {
                return true;
            }
            if (!child.has_value()) {
                lost = std::nullopt;
            }
        }
        return lost;
    }
    return data.valid() ? std::optional{had_value(data, now)} : std::nullopt;
}

} // namespace hglrt

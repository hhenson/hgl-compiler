// The temporal forms of a list and of a tuple (list_endpoints.h).
#include <hglrt/list_endpoints.h>

#include <hgraph/types/time_series/ts_data/ops.h>
#include <hgraph/types/time_series/ts_output/forwarding.h>

#include <cstddef>
#include <utility>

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

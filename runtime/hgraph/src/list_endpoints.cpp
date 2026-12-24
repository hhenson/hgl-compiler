// The temporal forms of a list and of a tuple (list_endpoints.h).
#include <hglrt/list_endpoints.h>

#include <utility>

namespace hglrt {

// By the schema at each depth, as `clear_windows` (windows.cpp): the forms of
// the parts do not matter to what is cleared.
void detail::renewed(const hgraph::TSOutputView& part) {
    const auto* schema = part.schema();
    const auto withdraw = [&] {
        static_cast<void>(part.begin_mutation(part.evaluation_time()).invalidate());
    };
    if (schema->kind == hgraph::TSTypeKind::TSW) {
        window_invalidate(part.as_window());
    } else if (schema->kind == hgraph::TSTypeKind::TSS) {
        if (!part.as_set().empty()) {
            withdraw();
        }
    } else if (schema->kind == hgraph::TSTypeKind::TSD) {
        if (!part.as_dict().empty()) {
            withdraw();
        }
    } else if (schema->is_unbounded_tsl()) {
        // Not `valid`: a list that lost every value still has its size.
        if (part.data_view().indexed_child_count() != 0) {
            withdraw();
        }
    } else {
        if (part.valid()) {
            clear_windows(part, WindowReset::All);
            withdraw();
        }
        if (schema->kind == hgraph::TSTypeKind::TSB || schema->kind == hgraph::TSTypeKind::TSL) {
            const auto size = part.data_view().indexed_child_count();
            for (std::size_t index = 0; index < size; ++index) {
                renewed(part.indexed_child_at(index));
            }
        }
    }
}

void detail::refused_delta(std::string message, std::source_location where) {
    fail_uncoded(std::move(message), where);
}

} // namespace hglrt

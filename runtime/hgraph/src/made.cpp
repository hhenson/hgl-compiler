// The children of a growing list and of a dictionary made of connections
// (EXPR-9, EXPR-17), each in step with the connection it was given.

#include <hglrt/made.h>

#include "map_entries.h"

#include <hgraph/types/subgraph_wiring.h>

#include <algorithm>
#include <cstddef>

namespace hglrt::detail {
namespace {

/// Whether `part` has something for its child: a change, the loss of its
/// value, or another connection than last cycle's (CTRL-2).
bool has_news(const hgraph::TSInputView& part) {
    return !part.valid() || part.modified() || part.delta_is_sampled_rebind();
}

/// SET-1: the keys of a dictionary in `part`, at any depth, can change with no
/// tick of it, so with no news. Bring those of `child`, its copy, in step.
void follow_keys(const hgraph::TSOutputView& child, const hgraph::TSInputView& part) {
    if (part.valid() && keyed_detail::holds_dictionary(*part.schema())) {
        keyed_detail::forward_silent_keys(child, part);
    }
}

/// EXPR-17, TIME-9: bring the growing list `target` in step with the fixed
/// list `parts`, whose positions it has. It has them from the first cycle in
/// which one is valid, and is not valid before.
void publish_made_list(const hgraph::TSOutputView& target, const hgraph::TSInputView& parts) {
    const auto size = parts.data_view().indexed_child_count();
    const auto held = target.data_view().indexed_child_count();
    if (held != size) {
        bool some = false;
        for (std::size_t at = 0; at < size && !some; ++at) {
            some = parts.indexed_child_at(at).valid();
        }
        if (!some) {
            return;
        }
        target.as_list().resize(size);
    }
    for (std::size_t at = 0; at < size; ++at) {
        const auto part = parts.indexed_child_at(at);
        if (held != size ? part.valid() : has_news(part)) {
            keyed_detail::forward_map_entry(target.indexed_child_at(at), part);
        } else if (held == size) {
            follow_keys(target.indexed_child_at(at), part);
        }
    }
}

/// The node of a growing list made of connections ([`made_list`]).
struct MadeList {
    using Element = hgraph::TsVar<"C">;
    static constexpr auto name = "hgl.made_list";

    static void eval(hgraph::In<"parts", hgraph::TSL<Element, hgraph::SIZE<"N">>, hgraph::InputValidity::Unchecked> parts,
                     hgraph::Out<hgraph::TSL<Element>> out) {
        publish_made_list(out.base(), parts.base());
    }
};

/// [`MadeList`] of elements with a dictionary in them, whose keys `moved`
/// ticks for (SET-1).
struct MadeListKeyed {
    using Element = hgraph::TsVar<"C">;
    static constexpr auto name = "hgl.made_list_keyed";

    static void eval(hgraph::In<"parts", hgraph::TSL<Element, hgraph::SIZE<"N">>, hgraph::InputValidity::Unchecked> parts,
                     hgraph::In<"moved", hgraph::SIGNAL, hgraph::InputValidity::Unchecked>,
                     hgraph::Out<hgraph::TSL<Element>> out) {
        publish_made_list(out.base(), parts.base());
    }
};

/// MAP-6, MAP-10: bring `target` in step with a map's result over positions.
void publish_positions(const hgraph::TSOutputView& target, const hgraph::TSInputView& children) {
    const auto size = children.data_view().indexed_child_count();
    if (children.valid() || size == 0) {
        keyed_detail::forward_map_entry(target, children);
    } else {
        // TYPE-16, SET-1: a list has its positions where none holds a value, as
        // each lost its own or has only the keys of a dictionary in it.
        withdraw_tail(target, size);
        if (size > target.data_view().indexed_child_count()) {
            target.as_list().resize(size);
        }
        for (std::size_t at = 0; at < size; ++at) {
            keyed_detail::forward_map_entry(target.indexed_child_at(at), children.indexed_child_at(at));
        }
    }
    if (keyed_detail::holds_dictionary(*children.schema()->element_ts())) {
        const auto held = std::min(size, target.data_view().indexed_child_count());
        for (std::size_t at = 0; at < held; ++at) {
            // Not `follow_keys`: a position without a value can have keys.
            keyed_detail::forward_silent_keys(target.indexed_child_at(at), children.indexed_child_at(at));
        }
    }
}

/// The node of a map's result over positions ([`published_map_positions`]).
struct CopiedPositions {
    using Element = hgraph::TsVar<"C">;
    static constexpr auto name = "hgl.published_map_positions";

    static void eval(hgraph::In<"children", hgraph::TSL<Element>, hgraph::InputValidity::Unchecked> children,
                     hgraph::Out<hgraph::TSL<Element>> out) {
        publish_positions(out.base(), children.base());
    }
};

/// [`CopiedPositions`] of elements with a dictionary in them, whose keys
/// `moved` ticks for (SET-1).
struct CopiedPositionsKeyed {
    using Element = hgraph::TsVar<"C">;
    static constexpr auto name = "hgl.published_map_positions_keyed";

    static void eval(hgraph::In<"children", hgraph::TSL<Element>, hgraph::InputValidity::Unchecked> children,
                     hgraph::In<"moved", hgraph::SIGNAL, hgraph::InputValidity::Unchecked>,
                     hgraph::Out<hgraph::TSL<Element>> out) {
        publish_positions(out.base(), children.base());
    }
};

} // namespace

hgraph::WiringPortRef copied_positions(hgraph::Wiring& wiring, const hgraph::WiringPortRef& children,
                                       const hgraph::WiringPortRef* keys) {
    if (keys == nullptr) {
        return hgraph::wire<CopiedPositions>(wiring, hgraph::Port<void>{wiring, children}).erased();
    }
    return hgraph::wire<CopiedPositionsKeyed>(wiring, hgraph::Port<void>{wiring, children},
                                              hgraph::Port<void>{wiring, *keys})
        .erased();
}

hgraph::WiringPortRef grown_list(hgraph::Wiring& wiring, const hgraph::WiringPortRef& parts,
                                 const hgraph::WiringPortRef* keys) {
    if (keys == nullptr) {
        return hgraph::wire<MadeList>(wiring, hgraph::Port<void>{wiring, parts}).erased();
    }
    return hgraph::wire<MadeListKeyed>(wiring, hgraph::Port<void>{wiring, parts}, hgraph::Port<void>{wiring, *keys})
        .erased();
}

void publish_made_entries(const hgraph::TSOutputView& target, const hgraph::TSInputView& parts,
                          std::span<const hgraph::Value> keys) {
    const auto entries = target.as_dict();
    const auto now = target.evaluation_time();
    const bool fresh = entries.empty();
    if (fresh) {
        for (const auto& key : keys) {
            keyed_detail::hold_key(target, key.view());
        }
    }
    bool some = false;
    for (std::size_t at = 0; at < keys.size(); ++at) {
        const auto part = parts.indexed_child_at(at);
        const auto key = keys[at].view();
        if (part.valid()) {
            some = true;
            if (fresh || has_news(part) || !entries.at(key).valid()) {
                auto mutation = entries.begin_mutation(now);
                keyed_detail::forward_map_entry({target.output(), mutation.at(key), now}, part);
            } else {
                follow_keys(entries.at(key), part);
            }
        } else {
            // SET-1: an entry that loses its value keeps its key.
            keyed_detail::forward_map_entry(entries.at(key), part);
        }
    }
    if (!some && target.valid()) {
        keyed_detail::withdraw_value(target);
    }
    keyed_detail::pass_keys_on(target);
}

} // namespace hglrt::detail

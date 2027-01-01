// The children of a growing list and of a dictionary made of connections
// (EXPR-9, EXPR-17), each in step with the connection it was given.
// Indexed writes switch one child to the assigned connection (IDX-7).

#include <hglrt/made.h>

#include "map_entries.h"

#include <hgraph/types/subgraph_wiring.h>

#include <algorithm>
#include <cstddef>
#include <cstdint>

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
/// which one is valid or, with no value, holds a key (SET-1). It is valid only
/// while one is.
void publish_made_list(const hgraph::TSOutputView& target, const hgraph::TSInputView& parts) {
    remember_first_value(target);
    const auto size = parts.data_view().indexed_child_count();
    const auto held = target.data_view().indexed_child_count();
    if (held != size) {
        bool some = false;
        for (std::size_t at = 0; at < size && !some; ++at) {
            const auto part = parts.indexed_child_at(at);
            some = part.valid() || keyed_detail::has_keys(part);
        }
        if (!some) {
            return;
        }
        detail::resize_keeping(target, size);
    }
    for (std::size_t at = 0; at < size; ++at) {
        const auto part = parts.indexed_child_at(at);
        if (held != size ? part.valid() || keyed_detail::has_keys(part) : has_news(part)) {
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

/// SET-1, IDX-7: an invalid child can still own keys or list positions.
void clear_child(const hgraph::TSOutputView& child) {
    keyed_detail::withdraw_entry(child);
    keyed_detail::drop_left_parts(child);
    clear_vacant_sizes(child);
}

/// MAP-6, MAP-10, IDX-7: copy a mapped or assigned list with its positions.
void publish_positions(const hgraph::TSOutputView& target, const hgraph::TSInputView& children) {
    remember_first_value(target);
    const auto size = children.data_view().indexed_child_count();
    if (children.valid()) {
        keyed_detail::forward_map_entry(target, children);
    } else if (size == 0) {
        // Returning to a gap also discards positions retained by an
        // already invalid list from the previous producer.
        clear_child(target);
        return;
    } else {
        // TYPE-16, SET-1: a list has its positions where none holds a value, as
        // each lost its own or has only the keys of a dictionary in it.
        keyed_detail::match_size(target, children);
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

namespace {
/// IDX-7, MAP-7: switching producers needs a sample even when the new producer is
/// silent. A continuing producer gives only its changes (TIME-7, SET-1).
void write_child(const hgraph::TSOutputView& target, const hgraph::TSInputView& source, bool switched) {
    if (source.valid() && (switched || !target.valid())) {
        keyed_detail::sample_map_entry(target, source);
    } else if (!source.valid() && source.schema()->is_unbounded_tsl()) {
        // TYPE-16, IDX-7: losing the last value can leave positions
        // that still count when a later write indexes from the end.
        publish_positions(target, source);
    } else if (has_news(source)) {
        keyed_detail::forward_map_entry(target, source);
    } else {
        follow_keys(target, source);
    }
}

/// IDX-7, MAP-2: a position or key can exist without a value. Only a
/// publication takes the mutation route, which marks the dictionary slot.
void write_member(const hgraph::TSOutputView& target, const hgraph::ValueView& key,
                  const hgraph::TSInputView& child, bool switched) {
    const auto entry = keyed_detail::hold_key(target, key);
    if (child.valid() && (switched || !entry.valid() || has_news(child))) {
        const auto now = target.evaluation_time();
        const auto entries = target.as_dict();
        auto mutation = entries.begin_mutation(now);
        write_child({target.output(), mutation.at(key), now}, child, switched);
    } else {
        write_child(entry, child, switched);
    }
}

/// TIME-9a.1: select one concrete field. A fixed pair lets hgraph infer
/// the field schema even when only the graph builder knows the struct.
/// A missing side has no value to copy.
struct ChosenLeaf {
    using Field = hgraph::TsVar<"Field">;
    static constexpr auto name = "hgl.chosen_leaf";

    static void start(hgraph::State<hgraph::Int> previous) { previous.set(hgraph::Int{-1}); }

    static void eval(hgraph::In<"choose", hgraph::TS<hgraph::Bool>, hgraph::InputValidity::Unchecked> choose,
                     hgraph::In<"fields", hgraph::TSL<Field, 2>, hgraph::InputValidity::Unchecked> fields,
                     hgraph::In<"keys", hgraph::SIGNAL, hgraph::InputValidity::Unchecked>,
                     hgraph::Scalar<"missing", hgraph::Int> missing, hgraph::State<hgraph::Int> previous,
                     hgraph::Out<hgraph::TSL<Field, 1>> out) {
        const hgraph::Int at = choose.valid() && choose.value() ? 1 : 0;
        const auto target = out.base().indexed_child_at(0);
        if (missing.value() == at) {
            clear_child(target);
        } else {
            // TIME-10: the designation may change without changing sides.
            // Sample the new entry even when its producer stayed silent.
            const bool sample = previous.get() != at || (at == 1 && choose.modified());
            write_child(target, fields.base().indexed_child_at(static_cast<std::size_t>(at)), sample);
        }
        previous.set(at);
    }
};
} // namespace

hgraph::WiringPortRef chosen_leaf(hgraph::Wiring& wiring, const GivenChoice& condition,
                                 const hgraph::WiringPortRef* before, const hgraph::WiringPortRef* after) {
    const auto& field = before ? *before : *after;
    const auto* pair = hgraph::TypeRegistry::instance().tsl(field.schema, 2);
    std::vector<hgraph::WiringPortRef> children{before ? *before : field, after ? *after : field};
    const auto inputs = hgraph::WiringPortRef::structural_source(pair, std::move(children));
    const i64 missing = !before ? 0 : !after ? 1 : -1;
    const auto& wake = condition.keys && keyed_detail::holds_dictionary(*field.schema)
                           ? *condition.keys
                           : condition.selector;
    // FN-3: a child given one connection twice has a boundary for each, which
    // hgraph would take for two sources. hgraph itself wires a new node, as it
    // finds the type of `Field` from the inputs.
    const auto selected = Calls::lookup<ChosenLeaf>(
        [&] {
            return hgraph::wire<ChosenLeaf>(wiring, hgraph::Port<void>{wiring, condition.selector},
                                            hgraph::Port<void>{wiring, inputs}, hgraph::Port<void>{wiring, wake},
                                            missing)
                .erased();
        },
        condition.selector, inputs, wake, missing, static_cast<i64>(reinterpret_cast<std::intptr_t>(pair)));
    return projected_child(selected, 0, field.schema, "hglrt: selected field is not bound");
}

void write_entry(const hgraph::TSOutputView& target, const hgraph::TSInputView& book,
                 const hgraph::ValueView& key, const hgraph::ValueView& previous,
                 const hgraph::TSInputView& part) {
    const auto input = book.as_dict();
    const auto entries = target.as_dict();
    const auto now = target.evaluation_time();
    // IDX-7: the original keeps even its silent keys. A new key exists
    // only while the assignment supplies a valid child.
    if (part.valid()) {
        keyed_detail::drop_absent(target, input, key);
    } else {
        keyed_detail::drop_absent(target, input);
    }
    bool some = false;
    const auto give = [&](const hgraph::ValueView& name, const hgraph::TSInputView& child, bool switched) {
        some = some || child.valid();
        write_member(target, name, child, switched);
    };
    for (const auto& [name, child] : input.items()) {
        if (!(key.valid() && name == key)) {
            give(name, child, book.delta_is_sampled_rebind() || (previous.valid() && name == previous));
        }
    }
    if (key.valid() && (part.valid() || input.contains(key))) {
        const bool switched = !previous.valid() || !(key == previous);
        if (input.contains(key)) {
            // TYPE-25.4: an entry written under another value of its key keeps
            // the one that the original holds.
            const hgraph::Value held{book.data_view().as_dict().key_at_slot(input.find_slot(key))};
            give(held.view(), part, switched);
        } else {
            give(key, part, switched);
        }
    }
    if (!some) {
        if (entries.empty() && book.valid()) {
            if (!target.valid()) {
                entries.begin_mutation(now).touch();
            }
        } else {
            keyed_detail::withdraw_value(target);
        }
    }
    keyed_detail::pass_keys_on(target);
}

std::optional<i64> write_index(std::optional<i64> index, std::size_t count, Caller site) {
    if (index && *index < 0) {
        return static_cast<i64>(list_position(*index, count, site.where));
    }
    return index;
}

void write_position(const hgraph::TSOutputView& target, const hgraph::TSInputView& list,
                    std::optional<i64> index, std::optional<i64>& previous, const hgraph::TSInputView& part,
                    Caller site) {
    remember_first_value(target);
    const auto count = list.data_view().indexed_child_count();
    index = write_index(index, count, site);
    const auto size = index && part.valid() ? std::max(count, static_cast<std::size_t>(*index) + 1) : count;
    const auto held = target.data_view().indexed_child_count();
    if (size < held) {
        withdraw_tail(target, size);
    } else if (size > held) {
        detail::resize_keeping(target, size);
    }
    for (std::size_t at = 0; at < size; ++at) {
        const auto position = static_cast<i64>(at);
        const auto child = target.indexed_child_at(at);
        if (index == position) {
            write_child(child, part, previous != index);
        } else if (at < count) {
            write_child(child, list.indexed_child_at(at), previous == position || list.delta_is_sampled_rebind());
        } else if (at < held) {
            // An earlier extension or original position is now a hole.
            clear_child(child);
        }
    }
    if (size == 0) {
        if (!list.valid()) {
            keyed_detail::withdraw_entry(target);
        } else if (!target.valid()) {
            target.data_view().begin_mutation(target.evaluation_time()).mark_empty_delta();
        }
    }
    previous = index;
}

namespace {

using List = hgraph::TSL<hgraph::TsVar<"C">>;
using Positions = hgraph::TSD<hgraph::Int, hgraph::TsVar<"C">>;

// MAP-6, MAP-7: a split owns every position up to its own length. The
// separate join controls lifetime, so stop sees even a peer's last update.
void copy_positions(const hgraph::TSOutputView& target, const hgraph::TSInputView& source) {
    const auto size = source.data_view().indexed_child_count();
    const auto entries = target.as_dict();
    const auto held = entries.size();
    const auto now = target.evaluation_time();
    for (auto end = held; end > size; --end) {
        keyed_detail::drop_key(target, hgraph::Value{static_cast<i64>(end - 1)}.view());
    }
    bool some = false;
    for (std::size_t at = 0; at < size; ++at) {
        const hgraph::Value key{static_cast<i64>(at)};
        const auto part = source.indexed_child_at(at);
        const bool sample = at >= held || source.delta_is_sampled_rebind();
        some = some || part.valid();
        write_member(target, key.view(), part, sample);
    }
    if (size == 0 && source.valid()) {
        if (!target.valid()) {
            entries.begin_mutation(now).touch();
        }
    } else if (!some) {
        keyed_detail::withdraw_value(target);
    }
}

struct IndexedPositions {
    static constexpr auto name = "hgl.index_positions";

    static void eval(hgraph::In<"items", List, hgraph::InputValidity::Unchecked> items,
                     hgraph::Out<Positions> out) {
        copy_positions(out.base(), items.base());
    }
};

struct IndexedPositionsKeyed {
    static constexpr auto name = "hgl.index_positions_keyed";

    static void eval(hgraph::In<"items", List, hgraph::InputValidity::Unchecked> items,
                     hgraph::In<"moved", hgraph::SIGNAL, hgraph::InputValidity::Unchecked>,
                     hgraph::Out<Positions> out) {
        copy_positions(out.base(), items.base());
    }
};

// MAP-10: the live integer keys are contiguous even when their values
// have holes. Read by key, since the SDK may reuse a retired dictionary slot.
struct PositionList {
    static constexpr auto name = "hgl.position_list";

    static void eval(hgraph::In<"children", Positions, hgraph::InputValidity::Unchecked> children,
                     hgraph::In<"positions", hgraph::TSS<hgraph::Int>, hgraph::InputValidity::Unchecked> positions,
                     hgraph::Out<List> out) {
        const auto& target = out.base();
        const auto entries = children.base().as_dict();
        const auto size = entries.size();
        const auto held = target.data_view().indexed_child_count();
        remember_first_value(target);
        if (size < held) {
            withdraw_tail(target, size);
        } else if (size > held) {
            detail::resize_keeping(target, size);
        }
        for (std::size_t at = 0; at < size; ++at) {
            const hgraph::Value key{static_cast<i64>(at)};
            write_child(target.indexed_child_at(at), entries.at(key.view()), at >= held);
        }
        if (size == 0 && positions.valid() && !target.valid()) {
            target.data_view().begin_mutation(target.evaluation_time()).mark_empty_delta();
        }
    }
};

} // namespace

hgraph::WiringPortRef index_positions(hgraph::Wiring& wiring, const hgraph::WiringPortRef& list,
                                      const hgraph::WiringPortRef* moved) {
    const hgraph::Port<void> items{wiring, list};
    if (moved) {
        return hgraph::wire<IndexedPositionsKeyed>(wiring, items, hgraph::Port<void>{wiring, *moved}).erased();
    }
    return hgraph::wire<IndexedPositions>(wiring, items).erased();
}

} // namespace hglrt::detail

namespace hglrt {

hgraph::WiringPortRef position_list(hgraph::Wiring& wiring, const hgraph::WiringPortRef& children,
                                   const hgraph::WiringPortRef& positions) {
    return hgraph::wire<detail::PositionList>(wiring, hgraph::Port<void>{wiring, children},
                                              hgraph::Port<void>{wiring, positions}).erased();
}

} // namespace hglrt

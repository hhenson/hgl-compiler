// Sampling a connection made of parts (FN-16), and the children of
// a growing list and of a dictionary made of connections
// (EXPR-9, EXPR-17), each in step with the connection it was given.
// Indexed writes switch one child to the assigned connection (IDX-7).

#include <hglrt/made.h>

#include "map_entries.h"

#include <hgraph/types/subgraph_wiring.h>
#include <hgraph/types/time_series/ts_output/forwarding.h>

#include <algorithm>
#include <cstddef>
#include <utility>
#include <vector>

namespace hglrt::detail {

hgraph::TimeSeriesReference sample_parts(const hgraph::TimeSeriesReference& reference,
                                         const hgraph::TSValueTypeMetaData* schema, hgraph::DateTime now) {
    // CTRL-13: a selected bundle or fixed list can forward child by child
    // even when the whole has a single output. Keep that output's identity
    // when none of its children needs a different designation.
    const auto sample_children = [&](auto part) -> hgraph::TimeSeriesReference {
        const bool bundle = schema->kind == hgraph::TSTypeKind::TSB;
        if (!bundle && (schema->kind != hgraph::TSTypeKind::TSL || schema->is_unbounded_tsl())) {
            return reference;
        }
        const auto count = bundle ? schema->field_count() : schema->fixed_size();
        std::vector<hgraph::TimeSeriesReference> children;
        children.reserve(count);
        bool changed = false;
        for (std::size_t i = 0; i < count; ++i) {
            const auto* child = bundle ? schema->fields()[i].type : schema->element_ts();
            const auto original = part(i);
            children.push_back(sample_parts(original, child, now));
            changed = changed || !(children.back() == original);
        }
        return changed ? hgraph::TimeSeriesReference{schema, std::move(children)} : reference;
    };
    if (reference.is_non_peered()) {
        return sample_children([&](std::size_t i) { return reference[i]; });
    }
    if (!reference.is_peered()) {
        return reference;
    }
    // FN-16: the ordinary view of a REF output forwards to its current
    // endpoint. Save that endpoint even if it has yet to publish a value.
    const auto target = reference.target_output().view(now);
    if (!target.bound()) {
        return hgraph::TimeSeriesReference::empty();
    }
    if (target.schema()->kind == hgraph::TSTypeKind::REF) {
        return target.valid() ? sample_parts(target.value().checked_as<hgraph::TimeSeriesReference>(), schema, now)
                              : hgraph::TimeSeriesReference::empty();
    }
    if (target.forwarding()) {
        if (!target.forwarding_bound()) {
            return hgraph::TimeSeriesReference::empty();
        }
        return sample_parts(hgraph::TimeSeriesReference{target.forwarding_target().view(now)}, schema, now);
    }
    return sample_children([&](std::size_t i) {
        return hgraph::TimeSeriesReference{target.indexed_child_at(i)};
    });
}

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

/// SET-1, IDX-7: an invalid child can still own keys or list positions.
void clear_child(const hgraph::TSOutputView& child) {
    keyed_detail::withdraw_entry(child);
    keyed_detail::drop_left_parts(child);
    clear_vacant_sizes(child);
}

/// MAP-6, MAP-10, IDX-7: copy a mapped or assigned list with its positions.
void publish_positions(const hgraph::TSOutputView& target, const hgraph::TSInputView& children) {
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

namespace {
/// IDX-7: switching producers needs a sample even when the new producer is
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
    const auto selected = hgraph::wire<ChosenLeaf>(wiring, hgraph::Port<void>{wiring, condition.selector},
                                                   hgraph::Port<void>{wiring, inputs}, hgraph::Port<void>{wiring, wake},
                                                   missing);
    return projected_child(selected.erased(), 0, field.schema, "hglrt: selected field is not bound");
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
        const auto entry = keyed_detail::hold_key(target, name);
        some = some || child.valid();
        if (child.valid() && (switched || !entry.valid() || has_news(child))) {
            auto mutation = entries.begin_mutation(now);
            write_child({target.output(), mutation.at(name), now}, child, switched);
        } else {
            write_child(entry, child, switched);
        }
    };
    for (const auto& [name, child] : input.items()) {
        if (!(key.valid() && name == key)) {
            give(name, child, book.delta_is_sampled_rebind() || (previous.valid() && name == previous));
        }
    }
    if (key.valid() && (part.valid() || input.contains(key))) {
        give(key, part, !previous.valid() || !(key == previous));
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
    const auto count = list.data_view().indexed_child_count();
    index = write_index(index, count, site);
    const auto size = index && part.valid() ? std::max(count, static_cast<std::size_t>(*index) + 1) : count;
    const auto held = target.data_view().indexed_child_count();
    if (size < held) {
        withdraw_tail(target, size);
    } else if (size > held) {
        target.as_list().resize(size);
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

} // namespace hglrt::detail

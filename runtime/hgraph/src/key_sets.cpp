// Core's SET-1 dictionary key projection and MAP-5 lifecycle key joins.

#include <hglrt/key_sets.h>

#include <hgraph/types/subgraph_wiring.h>
#include <hgraph/types/time_series/ts_delta.h>

#include <iterator>
#include <utility>
#include <vector>

namespace hglrt::key_sets_detail {

hgraph::WiringPortRef dictionary_keys(const hgraph::WiringPortRef& dictionary) {
    return hgraph::subgraph_wiring_detail::tsd_key_set_ref(dictionary);
}

bool owned_dictionary(const hgraph::WiringPortRef& dictionary) {
    // The port's logical schema alone can hide a REF, so check the producer.
    const auto* node = dictionary.peered_node_or_null();
    if (!node || !dictionary.peered_path_or_empty().empty()) {
        return false;
    }
    const auto* type = node->builder.type().schema();
    return type && type->output_schema == dictionary.schema && dictionary.schema->kind == hgraph::TSTypeKind::TSD &&
           node->builder.output_endpoint().empty() && type->output_endpoint_schema.empty();
}

} // namespace hglrt::key_sets_detail

namespace hglrt {
namespace {

// A set of its own that holds the members of `keys` and publishes a change of
// membership alone, also where `keys` comes to be another set. `enters` gives
// the value held for a key that comes. One that stays keeps its value.
struct FollowMembers {
    template <class Enters>
    static void run(const hgraph::TSSInputView& now_held, const hgraph::TSSOutputView& held, Enters enters) {
        if (!now_held.valid()) {
            if (held.valid()) {
                static_cast<void>(held.base().begin_mutation(held.evaluation_time()).invalidate());
            }
            return;
        }
        const bool first = !held.valid();
        auto mutation = held.begin_mutation(held.evaluation_time());
        if (first || now_held.base().delta_is_sampled_rebind()) {
            std::vector<hgraph::Value> gone;
            for (const auto& key : held.values()) {
                if (!now_held.contains(key)) {
                    gone.emplace_back(key);
                }
            }
            for (const auto& key : gone) {
                static_cast<void>(mutation.remove(key.view()));
            }
            for (const auto& key : now_held.values()) {
                if (!mutation.contains(key)) {
                    enters(mutation, key);
                }
            }
            if (first) {
                mutation.touch();
            }
            return;
        }
        // Between switches the set's own changes, which name a key without a
        // value too (MAP-10).
        for (const auto& key : now_held.removed()) {
            if (!now_held.contains(key) && mutation.contains(key)) {
                static_cast<void>(mutation.remove(key));
            }
        }
        for (const auto& key : now_held.added()) {
            if (now_held.contains(key) && !mutation.contains(key)) {
                enters(mutation, key);
            }
        }
    }
};

template <hgraph::fixed_string Name>
struct MembershipAlone {
    using Keys = hgraph::TSS<hgraph::ScalarVar<"K">>;
    static constexpr const char* name = Name.value;

    static void eval(hgraph::In<"keys", Keys, hgraph::InputValidity::Unchecked> keys,
                     hgraph::Out<Keys> out) {
        FollowMembers::run(keys, out, [](auto& mutation, const auto& key) {
            static_cast<void>(mutation.add(key));
        });
    }
};

// MAP-5, TYPE-25: the same keys, each as `split` holds it when it enters, or as
// `keys` does where `split` has not the key. A chain of these, the last split
// first, adds a key in one cycle throughout, so the first split's value wins.
struct SplitKeyValues {
    using Key = hgraph::ScalarVar<"K">;
    using Keys = hgraph::TSS<Key>;
    using Dictionary = hgraph::TSD<Key, hgraph::TsVar<"V">>;
    static constexpr auto name = "hgl.map_split_key_values";

    static void eval(hgraph::In<"keys", Keys, hgraph::InputValidity::Unchecked> keys,
                     hgraph::In<"split", Dictionary, hgraph::InputActivity::Passive,
                                hgraph::InputValidity::Unchecked> split,
                     hgraph::Out<Keys> out) {
        const hgraph::TSDInputView& entries = split;
        FollowMembers::run(keys, out, [&](auto& mutation, const hgraph::ValueView& key) {
            // SET-1: a map's result can hold a key and no value.
            if (!entries.empty() && entries.contains(key)) {
                const auto data = entries.base().data_view().as_dict();
                const hgraph::Value held{data.key_at_slot(entries.find_slot(key))};
                static_cast<void>(mutation.add(held.view()));
            } else {
                static_cast<void>(mutation.add(key));
            }
        });
    }
};

// MAP-5, MAP-7: the map indexes children by slot. Only its lifecycle
// reader cares about membership alone. Other readers still get the
// TIME-10 sample of the selected set, even for identical membership.
using ExplicitMapKeys = MembershipAlone<"hgl.map_keys">;

// SET-1, TIME-7, TIME-10: `keys` of a dictionary that is given for another is
// one set, which changes by its members alone (hgl-compiler#2060).
using PublishedKeys = MembershipAlone<"hgl.dictionary_keys">;

// MAP-2, MAP-7, TIME-10: a map can silently repoint an unchanged key
// when its dictionary switches. Give each split a stable dictionary whose
// entries publish the sample, including held values equal to the old ones.
// Its key projection also supplies stable slots for single and left joins.
struct MapSplit {
    using Dictionary = hgraph::TSD<hgraph::ScalarVar<"K">, hgraph::TsVar<"V">>;
    static constexpr auto name = "hgl.map_split";

    static void eval(hgraph::In<"source", Dictionary, hgraph::InputValidity::Unchecked> source,
                     hgraph::In<"keys", hgraph::TSS<hgraph::ScalarVar<"K">>, hgraph::InputValidity::Unchecked> keys,
                     hgraph::Out<Dictionary> out) {
        // SET-1, MAP-10: another map's result has a key for each live child,
        // which can come and go with no tick, and while none has a value.
        const hgraph::TSDInputView& entries = source;
        const hgraph::TSDOutputView& result = out;
        const bool rebound = source.base().delta_is_sampled_rebind();
        if (!source.valid() && !entries.empty()) {
            keyed_detail::forward_silent(out.base(), source.base(), keys);
        } else if (source.valid() && (rebound || (!out.valid() && result.empty()))) {
            keyed_detail::sample_map_entry(out.base(), source.base());
        } else if (!source.valid()) {
            // SET-1: neither a value nor a key. hgraph clears only a value.
            keyed_detail::drop_left_keys(out.base());
            hgraph::reconcile_current_state(out.base(), source.base(), {
                .scope = hgraph::TSCurrentReconcileScope::Sample,
                .sample_all = true,
                .membership = true,
            });
        } else {
            // END-2, END-5: ordinary writes tick only the changed entries.
            keyed_detail::forward_map_entry(out.base(), source.base());
        }
    }
};

// The same where the values hold dictionaries: a key of one can come and go with
// no tick, which reaches the copy in that cycle (SET-1, MAP-10, hgl-compiler#2507).
struct MapRowsSplit {
    using Dictionary = MapSplit::Dictionary;
    static constexpr auto name = "hgl.map_split";

    static void eval(hgraph::In<"source", Dictionary, hgraph::InputValidity::Unchecked> source,
                     hgraph::In<"keys", hgraph::TSS<hgraph::ScalarVar<"K">>, hgraph::InputValidity::Unchecked> keys,
                     hgraph::In<"rows", hgraph::SIGNAL, hgraph::InputValidity::Unchecked>,
                     hgraph::Out<Dictionary> out) {
        MapSplit::eval(std::move(source), std::move(keys), std::move(out));
    }
};

// MAP-2, FN-16, END-10: keep the slot for a common key, but let its REF
// designate the selected entry itself. A write to that entry is silent
// for a reference reader. An ordinary reader follows it through the REF.
struct MapSplitReferences {
    using Key = hgraph::ScalarVar<"K">;
    using Entry = hgraph::TsVar<"V">;
    using Dictionary = hgraph::TSD<Key, Entry>;
    using References = hgraph::TSD<Key, hgraph::TS<hgraph::TimeSeriesReference>>;
    static constexpr auto name = "hgl.map_split_references";

    static void eval(hgraph::In<"source", Dictionary, hgraph::InputValidity::Unchecked> source,
                     hgraph::In<"keys", hgraph::TSS<Key>, hgraph::InputValidity::Unchecked> keys,
                     hgraph::Out<References> out) {
        const hgraph::TSDInputView& entries = source;
        const hgraph::TSDOutputView& result = out;
        // SET-1: a map's result with keys and no value yet has its entries.
        if (!entries.valid() && entries.empty()) {
            // MAP-7, TIME-7: losing the source invalidates the split. Clearing
            // a valid dictionary would publish a valid empty one.
            if (result.valid()) {
                static_cast<void>(out.base().begin_mutation(result.evaluation_time()).invalidate());
            } else {
                keyed_detail::drop_left_keys(out.base());
            }
            return;
        }
        auto mutation = result.begin_mutation(result.evaluation_time());
        const auto follow = [&](const hgraph::ValueView& key, const hgraph::TSInputView& entry) {
            const auto reference = entry.reference();
            if (result.contains(key) && result.at(key).value().checked_as<hgraph::TimeSeriesReference>() == reference) {
                return;
            }
            mutation.set(key, hgraph::Value{reference}.view());
        };
        if (!result.valid() || entries.base().delta_is_sampled_rebind() || keys.base().delta_is_sampled_rebind()) {
            // MAP-7: compare by key before erasing any old slots.
            std::vector<hgraph::Value> removed;
            for (const auto& key : result.keys()) {
                if (!entries.contains(key)) {
                    removed.emplace_back(key);
                }
            }
            for (const auto& key : removed) {
                static_cast<void>(mutation.erase(key.view()));
            }
            for (const auto& [key, entry] : entries.items()) {
                follow(key, entry);
            }
            if (!result.valid()) {
                mutation.touch();
            }
        } else {
            for (const auto& [key, entry] : entries.removed_items()) {
                static_cast<void>(mutation.erase(key));
            }
            for (const auto& [key, entry] : entries.added_items()) {
                follow(key, entry);
            }
            for (const auto& [key, entry] : entries.modified_items()) {
                follow(key, entry);
            }
        }
    }
};

// MAP-5, SET-2: reconcile each key against the current input memberships.
// An invalid input contributes no keys, and an unchanged set stays silent.
template <bool Outer>
struct JoinSplitKeys {
    using Keys = hgraph::TSS<hgraph::ScalarVar<"K">>;
    static constexpr auto name = Outer ? "hgl.map_union_keys" : "hgl.map_intersect_keys";

    static void eval(hgraph::In<"left", Keys, hgraph::InputValidity::Unchecked> left_input,
                     hgraph::In<"right", Keys, hgraph::InputValidity::Unchecked> right_input,
                     hgraph::State<hgraph::Int> prior_validity,
                     hgraph::Out<Keys> result) {
        const hgraph::TSSInputView& left = left_input;
        const hgraph::TSSInputView& right = right_input;
        const hgraph::TSSOutputView& out = result;
        const bool left_valid = left.valid();
        const bool right_valid = right.valid();
        const hgraph::Int validity = (left_valid ? 1 : 0) | (right_valid ? 2 : 0);
        const auto included = [&](const hgraph::ValueView& key) {
            const bool in_left = left_valid && left.contains(key);
            const bool in_right = right_valid && right.contains(key);
            return Outer ? in_left || in_right : in_left && in_right;
        };
        const auto now = out.evaluation_time();
        const bool initial = !out.valid();
        auto output = out.begin_mutation(now);
        const auto refresh = [&](const hgraph::ValueView& key) {
            const bool present = output.contains(key);
            if (included(key)) {
                if (!present) {
                    static_cast<void>(output.add(key));
                }
            } else if (present) {
                static_cast<void>(output.remove(key));
            }
        };

        // A validity change or sampled binding can replace all input keys.
        if (initial || validity != prior_validity.get() || left.base().delta_is_sampled_rebind()
            || right.base().delta_is_sampled_rebind()) {
            prior_validity.set(validity);
            // Snapshot removals before mutating the set being traversed.
            std::vector<hgraph::Value> removed;
            for (const auto& key : out.values()) {
                if (!included(key)) {
                    removed.emplace_back(key);
                }
            }
            for (const auto& key : removed) {
                static_cast<void>(output.remove(key.view()));
            }
            if (left_valid) {
                for (const auto& key : left.values()) {
                    refresh(key);
                }
            }
            if constexpr (Outer) {
                if (right_valid) {
                    for (const auto& key : right.values()) {
                        refresh(key);
                    }
                }
            }
        } else {
            // The source's sparse cursors visit only this cycle's membership
            // changes, including removals that still retain their keys.
            const auto apply_changes = [&](const hgraph::TSSInputView& input) {
                if (!input.valid() || !input.modified()) {
                    return;
                }
                const auto data = input.base().bound_output().data_view().as_set();
                if (!data.modified(now)) {
                    return;
                }
                for (auto slot = data.next_added_slot(); slot != hgraph::TS_DATA_NO_CHILD_ID;
                     slot = data.next_added_slot(slot)) {
                    refresh(data.at_slot(slot));
                }
                for (auto slot = data.next_removed_slot(); slot != hgraph::TS_DATA_NO_CHILD_ID;
                     slot = data.next_removed_slot(slot)) {
                    refresh(data.at_slot(slot));
                }
            };
            apply_changes(left);
            apply_changes(right);
        }
        if (initial) {
            output.touch();
        }
    }
};

} // namespace

hgraph::WiringPortRef map_split(hgraph::Wiring& wiring, const hgraph::WiringPortRef& dictionary) {
    // A direct, owned dictionary already has stable entries.
    if (key_sets_detail::owned_dictionary(dictionary)) {
        return dictionary;
    }
    return hgraph::wire<MapSplit>(wiring, hgraph::Port<void>{wiring, dictionary},
                                  hgraph::Port<void>{wiring, key_sets_detail::dictionary_keys(dictionary)}).erased();
}

hgraph::WiringPortRef map_split(hgraph::Wiring& wiring, const hgraph::WiringPortRef& dictionary,
                                const hgraph::WiringPortRef& row_keys) {
    return hgraph::wire<MapRowsSplit>(wiring, hgraph::Port<void>{wiring, dictionary},
                                      hgraph::Port<void>{wiring, key_sets_detail::dictionary_keys(dictionary)},
                                      hgraph::Port<void>{wiring, row_keys})
        .erased();
}

hgraph::WiringPortRef map_split_references(hgraph::Wiring& wiring, const hgraph::WiringPortRef& dictionary) {
    return hgraph::wire<MapSplitReferences>(wiring, hgraph::Port<void>{wiring, dictionary},
                                            hgraph::Port<void>{wiring, key_sets_detail::dictionary_keys(dictionary)})
        .erased();
}

hgraph::WiringPortRef key_sets_detail::published_keys(hgraph::Wiring& wiring,
                                                      const hgraph::WiringPortRef& dictionary) {
    const auto keys = dictionary_keys(dictionary);
    if (owned_dictionary(dictionary)) {
        return keys;
    }
    return hgraph::wire<PublishedKeys>(wiring, hgraph::Port<void>{wiring, keys}).erased();
}

hgraph::WiringPortRef explicit_map_keys(hgraph::Wiring& wiring, const hgraph::WiringPortRef& keys) {
    return hgraph::wire<ExplicitMapKeys>(wiring, hgraph::Port<void>{wiring, keys}).erased();
}

hgraph::WiringPortRef joined_map_keys(
    hgraph::Wiring& wiring,
    std::span<const hgraph::WiringPortRef> inputs,
    std::span<const std::size_t> split,
    MapKeyJoin join
) {
    const auto first = key_sets_detail::dictionary_keys(inputs[split.front()]);
    if (join == MapKeyJoin::Left) {
        return first;
    }
    hgraph::Port<void> keys{wiring, first};
    for (auto index : split.subspan(1)) {
        hgraph::Port<void> next{wiring, key_sets_detail::dictionary_keys(inputs[index])};
        keys = join == MapKeyJoin::Outer
            ? hgraph::wire<JoinSplitKeys<true>>(wiring, keys, next)
            : hgraph::wire<JoinSplitKeys<false>>(wiring, keys, next);
    }
    return keys.erased();
}

hgraph::WiringPortRef first_split_keys(
    hgraph::Wiring& wiring,
    const hgraph::WiringPortRef& keys,
    std::initializer_list<hgraph::WiringPortRef> dictionaries
) {
    hgraph::Port<void> chosen{wiring, keys};
    for (auto dictionary = std::rbegin(dictionaries); dictionary != std::rend(dictionaries); ++dictionary) {
        chosen = hgraph::wire<SplitKeyValues>(wiring, chosen, hgraph::Port<void>{wiring, *dictionary});
    }
    return chosen.erased();
}

} // namespace hglrt

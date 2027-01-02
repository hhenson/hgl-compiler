// Core's SET-1 dictionary key projection, SET-3 difference and MAP-5 lifecycle key joins.

#include <hglrt/key_sets.h>
#include <hglrt/keyed.h>

#include "map_entries.h"

#include <hgraph/types/subgraph_wiring.h>
#include <hgraph/types/time_series/ts_delta.h>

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

using keyed_detail::FollowMembers;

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
        keyed_detail::split_entries(out.base(), source.base(), keys);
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

// Which members of two sets a `JoinSets` holds.
enum class SetJoin { Union, Intersection, Difference };

// MAP-5, SET-2, SET-3: reconcile each key against the current input memberships.
// An invalid input contributes no keys, and an unchanged set stays silent.
template <SetJoin Join>
struct JoinSets {
    using Keys = hgraph::TSS<hgraph::ScalarVar<"K">>;
    static constexpr auto name = Join == SetJoin::Union          ? "hgl.map_union_keys"
                                 : Join == SetJoin::Intersection ? "hgl.map_intersect_keys"
                                                                 : "hgl.set_difference";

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
            if constexpr (Join == SetJoin::Union) {
                return in_left || in_right;
            } else if constexpr (Join == SetJoin::Intersection) {
                return in_left && in_right;
            } else {
                return in_left && !in_right;
            }
        };
        const auto now = out.evaluation_time();
        const bool initial = !out.valid();
        auto output = out.begin_mutation(now);
        const auto refresh = [&](const hgraph::ValueView& key) {
            const bool present = output.contains(key);
            if (included(key)) {
                if (present) {
                    return;
                }
                if constexpr (Join == SetJoin::Difference) {
                    // SET-3: the value that `left` holds, also where the key
                    // enters because `right` has lost it.
                    static_cast<void>(output.add(left.at_slot(left.find_slot(key))));
                } else {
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
            if constexpr (Join == SetJoin::Union) {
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

void keyed_detail::split_entries(const hgraph::TSOutputView& target, const hgraph::TSInputView& source,
                                 const hgraph::TSSInputView& keys) {
    // SET-1, MAP-10: another map's result has a key for each live child,
    // which can come and go with no tick, and while none has a value.
    const auto entries = source.as_dict();
    const auto result = target.as_dict();
    const bool rebound = source.delta_is_sampled_rebind();
    if (!source.valid() && !entries.empty()) {
        forward_silent(target, source, keys);
    } else if (source.valid() && (rebound || (!result.valid() && result.empty()))) {
        // MAP-7, CTRL-13: the old endpoint can lose a key before the switch.
        // Compare against the held slots. sample_map_entry already does
        // this for dictionary rows and for an invalid destination.
        if (result.valid() && source.schema()->element_ts()->kind != hgraph::TSTypeKind::TSD) {
            drop_absent(target, entries);
        }
        sample_map_entry(target, source);
    } else if (!source.valid()) {
        // SET-1: neither a value nor a key. hgraph clears only a value.
        drop_left_keys(target);
        hgraph::reconcile_current_state(target, source, {
            .scope = hgraph::TSCurrentReconcileScope::Sample,
            .sample_all = true,
            .membership = true,
        });
    } else {
        // MAP-7: the key set can rebind while the dictionary sends a delta.
        if (keys.base().delta_is_sampled_rebind()) {
            drop_absent(target, entries);
        }
        // END-2, END-5: ordinary writes tick only the changed entries.
        forward_map_entry(target, source);
        // A newly selected map can publish its own sparse delta. Once
        // arrivals are in place, even a one-for-one exchange exposes
        // a missed departure as an extra slot (MAP-7).
        if (result.size() > entries.size()) {
            drop_absent(target, entries);
        }
    }
}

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

hgraph::WiringPortRef key_sets_detail::set_difference(hgraph::Wiring& wiring, const hgraph::WiringPortRef& a,
                                                      const hgraph::WiringPortRef& b) {
    return hgraph::wire<JoinSets<SetJoin::Difference>>(wiring, hgraph::Port<void>{wiring, a},
                                                       hgraph::Port<void>{wiring, b})
        .erased();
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
            ? hgraph::wire<JoinSets<SetJoin::Union>>(wiring, keys, next)
            : hgraph::wire<JoinSets<SetJoin::Intersection>>(wiring, keys, next);
    }
    return keys.erased();
}

hgraph::WiringPortRef first_split_keys(
    hgraph::Wiring& wiring,
    const hgraph::WiringPortRef& keys,
    const hgraph::WiringPortRef& dictionary
) {
    return hgraph::wire<SplitKeyValues>(wiring, hgraph::Port<void>{wiring, keys},
                                        hgraph::Port<void>{wiring, dictionary}).erased();
}

} // namespace hglrt

// Core's SET-1 dictionary key set and MAP-5 lifecycle key joins.
#pragma once

#include <hglrt/collections.h>

#include <hgraph/types/generated.h>

#include <cstddef>
#include <span>

namespace hglrt {

/// MAP-5: select the keys of every split input, any split input, or the first.
enum class MapKeyJoin { Inner, Outer, Left };

/// MAP-2, TIME-10: sample a changed dictionary binding for its mapped readers.
hgraph::WiringPortRef map_split(hgraph::Wiring& wiring, const hgraph::WiringPortRef& dictionary);

/// MAP-2, FN-16: carry each split entry's designation to a reference reader.
hgraph::WiringPortRef map_split_references(hgraph::Wiring& wiring, const hgraph::WiringPortRef& dictionary);

/// MAP-5, MAP-7: keep the map's lifecycle slots stable across explicit set switches.
hgraph::WiringPortRef explicit_map_keys(hgraph::Wiring& wiring, const hgraph::WiringPortRef& keys);

/// MAP-5: derive lifecycle keys from the split ports in callback parameter order.
hgraph::WiringPortRef joined_map_keys(
    hgraph::Wiring& wiring,
    std::span<const hgraph::WiringPortRef> inputs,
    std::span<const std::size_t> split,
    MapKeyJoin join
);

namespace key_sets_detail {
// MAP-2, FN-16: the SDK dereferences split schemas at the map boundary.
// Carry the designation as a scalar through that boundary, then expose
// the original endpoint as a REF inside the child.
template <class V>
struct SplitReference {
    static constexpr auto name = "hgl.split_reference";

    static void eval(hgraph::In<"entry", hgraph::TS<hgraph::TimeSeriesReference>,
                                hgraph::InputValidity::Unchecked> entry,
                     hgraph::Out<hgraph::REF<V>> out) {
        // MAP-8: an absent split is invalid even if another input keeps
        // this child alive. Publishing an empty REF would tick modified().
        if (!entry.valid()) {
            if (out.valid()) {
                static_cast<void>(out.begin_mutation(out.evaluation_time()).invalidate());
            }
            return;
        }
        const auto reference = entry.value();
        if (!out.valid() || !(out.value().template checked_as<hgraph::TimeSeriesReference>() == reference)) {
            out.set(reference);
        }
    }
};

/// The membership port of a dictionary, with the full wiring front end
/// confined to the runtime's implementation.
hgraph::WiringPortRef dictionary_keys(const hgraph::WiringPortRef& dictionary);
} // namespace key_sets_detail

/// END-10: follow the selected split entry for the lifetime of the child.
template <class V>
hgraph::Port<V> split_reference(hgraph::Wiring& wiring, hgraph::Port<hgraph::TS<hgraph::TimeSeriesReference>> entry) {
    return hgraph::wire<key_sets_detail::SplitReference<V>>(wiring, entry).template as<V>();
}

/// SET-1: the keys of an ordinary dictionary, independent of its values.
template <class K, class V>
set<K> keys_dict_K__V_(const dict<K, V>& dictionary) {
    set<K> result;
    result.reserve(dictionary.size());
    for (const auto& entry : dictionary) {
        result.insert(entry.first);
    }
    return result;
}

/// SET-1: hgraph's TSD key-set port observes membership, not value updates.
template <class K, class V>
hgraph::Port<hgraph::TSS<K>> wire_keys_dict_K__V_(
    hgraph::Wiring& wiring,
    hgraph::Port<hgraph::TSD<K, V>> dictionary
) {
    return hgraph::Port<hgraph::TSS<K>>{
        wiring, key_sets_detail::dictionary_keys(dictionary.erased())
    };
}

} // namespace hglrt

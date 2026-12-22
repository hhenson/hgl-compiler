// Core's SET-1 dictionary key set and MAP-5 lifecycle key joins.
#pragma once

#include <hglrt/collections.h>

#include <hgraph/types/generated.h>

#include <cstddef>
#include <span>
#include <type_traits>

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

namespace keyed_detail {
/// Bring a dictionary without a value in step with `source`, which holds keys
/// and no value either: a map whose children are all still silent (SET-1,
/// TIME-9). `keys` is the key set of `source`, whose changes stay true where
/// `source` is another dictionary than last time (CTRL-2).
void forward_silent(const hgraph::TSOutputView& target, const hgraph::TSInputView& source,
                    const hgraph::TSSInputView& keys);

/// MAP-10, TYPE-11: keep an owned map result in step with its source
/// across withdrawals, republications and changes of binding.
void forward_map_entry(const hgraph::TSOutputView& target, const hgraph::TSInputView& source);

/// TIME-10, CTRL-2: take what the valid `source` holds, as a reader that comes
/// to follow it does, with the keys of its entries without a value (SET-1).
void sample_map_entry(const hgraph::TSOutputView& target, const hgraph::TSInputView& source);

/// SET-1, CTRL-2: drop the keys that `target` holds without a value, as a
/// writer before this one or a source before this one left them. hgraph empties
/// a dictionary only where it is valid.
void drop_left_keys(const hgraph::TSOutputView& target);
} // namespace keyed_detail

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

namespace keyed_detail {
/// Whether `S` is the temporal form of a dictionary.
template <class S>
struct is_dictionary_form : std::false_type {};
template <class K, class V>
struct is_dictionary_form<hgraph::TSD<K, V>> : std::true_type {};

/// The names of the nodes that give a map's result and a copy of a dictionary.
inline constexpr auto published_map_entries_name = "hgl.map_published_entries";
inline constexpr auto dictionary_result_name = "hgl.dictionary_result";

/// Where `target` is a row of an enclosing map and has not ticked, its keys may
/// have changed. Wake that map, which holds a copy of the row (SET-1).
void pass_keys_on(const hgraph::TSOutputView& target);

/// Copies the dictionary a child graph gives to a result of the child's own
/// (FN-9, MAP-8). The keys are an input too, as those of a map's result can
/// change without a tick of the dictionary (SET-1, MAP-10).
template <class K, class V>
struct DictionaryForward {
    using Schema = hgraph::TSD<K, V>;
    static constexpr auto name = dictionary_result_name;

    static void start(hgraph::Out<Schema> out) { drop_left_keys(out.base()); }

    static void eval(hgraph::In<"source", Schema, hgraph::InputValidity::Unchecked> source,
                     hgraph::In<"keys", hgraph::TSS<K>, hgraph::InputValidity::Unchecked> keys,
                     hgraph::Out<Schema> out) {
        if (!source.valid() && !source.empty()) {
            forward_silent(out.base(), source.base(), keys);
        } else {
            forward_map_entry(out.base(), source.base());
        }
        pass_keys_on(out.base());
    }
};

/// A result of the child's own for the dictionary `source`.
template <class K, class V>
hgraph::Port<hgraph::TSD<K, V>> dictionary_result(hgraph::Wiring& wiring, hgraph::Port<hgraph::TSD<K, V>> source) {
    const hgraph::Port<void> keys{wiring, key_sets_detail::dictionary_keys(source.erased())};
    return hgraph::wire<DictionaryForward<K, V>>(wiring, source, keys).template as<hgraph::TSD<K, V>>();
}
} // namespace keyed_detail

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

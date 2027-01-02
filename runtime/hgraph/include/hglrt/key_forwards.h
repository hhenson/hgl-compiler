// The nodes that copy a dictionary, or what holds one, where a key can come or
// go with no tick (SET-1, MAP-10). A map's result has a key for each live child,
// with a value or without, and hgraph ticks a dictionary for its values alone.
// Each takes the ticks of key_ticks.h as an input.
#pragma once

#include <hglrt/key_sets.h>
#include <hglrt/key_ticks.h>

#include <hgraph/types/compiled_subgraph.h>
#include <hgraph/types/generated.h>

#include <type_traits>
#include <utility>

namespace hglrt {

namespace keyed_detail {

/// The untyped view of `out`, which is one itself or has one.
template <class S>
const hgraph::TSOutputView& output_view(const hgraph::Out<S>& out) {
    if constexpr (std::is_base_of_v<hgraph::TSOutputView, hgraph::Out<S>>) {
        return out;
    } else {
        return out.base();
    }
}

/// CTRL-13.5: retain access to a starting branch's own window arrivals.
void note_dictionary_terminal(const hgraph::NodeView& node, hgraph::DateTime now);

/// Copies the dictionary a child graph gives to a result of the child's own
/// (FN-9, MAP-8). The keys are an input too, as those of a map's result can
/// change without a tick of the dictionary (SET-1, MAP-10).
template <class K, class V, bool Selected>
struct DictionaryForward {
    using Schema = hgraph::TSD<K, V>;
    static constexpr auto name = dictionary_result_name;

    static void start(hgraph::Out<Schema> out, hgraph::NodeView node, hgraph::DateTime now) {
        drop_left_keys(out.base());
        if constexpr (Selected) {
            if (out.base().schema()->contains_window()) {
                note_dictionary_terminal(node, now);
            }
        }
    }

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

/// The same of a dictionary whose values hold dictionaries: `rows` ticks as the
/// keys of one of those change.
template <class K, class V, bool Selected>
struct RowsForward {
    using Schema = hgraph::TSD<K, V>;
    static constexpr auto name = dictionary_result_name;

    static void start(hgraph::Out<Schema> out, hgraph::NodeView node, hgraph::DateTime now) {
        DictionaryForward<K, V, Selected>::start(std::move(out), std::move(node), now);
    }

    static void eval(hgraph::In<"source", Schema, hgraph::InputValidity::Unchecked> source,
                     hgraph::In<"keys", hgraph::TSS<K>, hgraph::InputValidity::Unchecked> keys,
                     hgraph::In<"rows", hgraph::SIGNAL, hgraph::InputValidity::Unchecked>,
                     hgraph::Out<Schema> out) {
        DictionaryForward<K, V, Selected>::eval(std::move(source), std::move(keys), std::move(out));
    }
};

/// The same of a struct, a tuple or a list with a dictionary in it: `keys` ticks
/// as those of one change.
template <class S>
struct PartsForward {
    static constexpr auto name = parts_result_name;

    static void start(hgraph::State<hgraph::Bool> held, hgraph::Out<S> out) {
        held.set(false);
        drop_left_parts(output_view(out));
    }

    static void eval(hgraph::In<"source", S, hgraph::InputValidity::Unchecked> source,
                     hgraph::In<"keys", hgraph::SIGNAL, hgraph::InputValidity::Unchecked>,
                     hgraph::State<hgraph::Bool> held, hgraph::Out<S> out) {
        forward_parts(output_view(out), source.base(), !held.get());
        held.set(true);
        pass_keys_on(output_view(out));
    }
};

/// A result of the child's own for the dictionary `source`.
template <bool Selected = false, class K, class V>
hgraph::Port<hgraph::TSD<K, V>> dictionary_result(hgraph::Wiring& wiring, hgraph::Port<hgraph::TSD<K, V>> source) {
    using Schema = hgraph::TSD<K, V>;
    const hgraph::Port<void> keys{wiring, key_sets_detail::dictionary_keys(source.erased())};
    if constexpr (key_ticks::KeyTicks<V>::any) {
        const hgraph::Port<void> rows{wiring, key_ticks::row_key_ticks<V>(wiring, source.erased())};
        return hgraph::wire<RowsForward<K, V, Selected>>(wiring, source, keys, rows).template as<Schema>();
    } else {
        return hgraph::wire<DictionaryForward<K, V, Selected>>(wiring, source, keys).template as<Schema>();
    }
}

/// A result of the child's own for `source`, which has a dictionary in it.
template <class S>
hgraph::Port<S> parts_result(hgraph::Wiring& wiring, hgraph::Port<S> source) {
    return hgraph::wire<PartsForward<S>>(wiring, source, key_ticks::KeyTicks<S>::of(wiring, source)).template as<S>();
}

} // namespace keyed_detail

/// MAP-2, MAP-10: [`map_split`] of a dictionary whose values `V` hold
/// dictionaries.
template <class V>
hgraph::WiringPortRef map_rows_split(hgraph::Wiring& wiring, const hgraph::WiringPortRef& dictionary) {
    if constexpr (key_ticks::KeyTicks<V>::any) {
        if (!key_sets_detail::owned_dictionary(dictionary)) {
            return map_split(wiring, dictionary, key_ticks::row_key_ticks<V>(wiring, dictionary));
        }
    }
    return map_split(wiring, dictionary);
}

} // namespace hglrt

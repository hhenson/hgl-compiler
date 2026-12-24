// What a node that copies a dictionary goes by where a key comes or goes with
// no tick (SET-1, MAP-10). A map's result has a key for each live child, with a
// value or without, and hgraph ticks a dictionary for its values alone. `KeyTicks`
// tells of the keys at any depth, and the nodes below take it as an input.
#pragma once

#include <hglrt/key_sets.h>
#include <hglrt/list_endpoints.h>
#include <hglrt/structs.h>

#include <hgraph/types/compiled_subgraph.h>
#include <hgraph/types/generated.h>

#include <cstddef>
#include <type_traits>
#include <utility>
#include <vector>

namespace hglrt {

namespace keyed_detail {

/// Ticks as `one` or `other` does.
struct EitherTicks {
    static constexpr auto name = "hgl.either_key_ticks";

    static void eval(hgraph::In<"one", hgraph::SIGNAL, hgraph::InputValidity::Unchecked>,
                     hgraph::In<"other", hgraph::SIGNAL, hgraph::InputValidity::Unchecked>, hgraph::DateTime now,
                     hgraph::Out<hgraph::TS<hgraph::DateTime>> out) {
        out.set(now);
    }
};

/// Where `any`, `of` gives a connection that ticks as the keys of a dictionary
/// in a connection of `S` change, at any depth. A key with no value changes
/// them with no other tick (SET-1).
template <class S>
struct KeyTicks {
    static constexpr bool any = false;
};

/// The key ticks of each of `parts` that has any, as one connection.
inline hgraph::Port<void> all_key_ticks(hgraph::Wiring& wiring, const std::vector<hgraph::Port<void>>& parts) {
    hgraph::Port<void> all = parts.front();
    for (std::size_t i = 1; i < parts.size(); ++i) {
        all = hgraph::Port<void>{wiring, hgraph::wire<EitherTicks>(wiring, all, parts[i]).erased()};
    }
    return all;
}

/// The key ticks of a value of a dictionary, in a child of its own for each key.
template <class V>
struct RowKeyTicks {
    static constexpr auto name = "hgl.row_key_ticks";

    static hgraph::Port<hgraph::TS<hgraph::DateTime>> compose(hgraph::Wiring& wiring, hgraph::Port<V> row) {
        const hgraph::Port<void> ticks = KeyTicks<V>::of(wiring, row);
        return hgraph::wire<EitherTicks>(wiring, ticks, ticks);
    }
};

template <class K, class V>
struct KeyTicks<hgraph::TSD<K, V>> {
    static constexpr bool any = true;

    static hgraph::Port<void> of(hgraph::Wiring& wiring, const hgraph::Port<hgraph::TSD<K, V>>& dictionary) {
        std::vector<hgraph::Port<void>> parts{{wiring, key_sets_detail::dictionary_keys(dictionary.erased())}};
        if constexpr (KeyTicks<V>::any) {
            parts.emplace_back(wiring, hgraph::compiled::map_(wiring, dictionary.erased(), {},
                                                              hgraph::compile_subgraph<RowKeyTicks<V>>(wiring)));
        }
        return all_key_ticks(wiring, parts);
    }
};

template <class S>
    requires hglrt::detail::bundle<S>
struct KeyTicks<S> {
    using positions = std::make_index_sequence<hglrt::detail::field_count<S>>;

    static constexpr bool any = []<std::size_t... I>(std::index_sequence<I...>) {
        return (KeyTicks<typename hglrt::detail::field_of<I, S>::schema>::any || ...);
    }(positions{});

    static hgraph::Port<void> of(hgraph::Wiring& wiring, const hgraph::Port<S>& whole)
        requires any
    {
        std::vector<hgraph::Port<void>> parts;
        const auto add_part = [&]<std::size_t I>(std::integral_constant<std::size_t, I>) {
            if constexpr (KeyTicks<typename hglrt::detail::field_of<I, S>::schema>::any) {
                parts.push_back(KeyTicks<typename hglrt::detail::field_of<I, S>::schema>::of(wiring, field_port<I>(whole)));
            }
        };
        [&]<std::size_t... I>(std::index_sequence<I...>) {
            (add_part(std::integral_constant<std::size_t, I>{}), ...);
        }(positions{});
        return all_key_ticks(wiring, parts);
    }
};

template <class V, auto N>
struct KeyTicks<hgraph::TSL<V, N>> {
    static constexpr bool any = KeyTicks<V>::any;

    static hgraph::Port<void> of(hgraph::Wiring& wiring, const hgraph::Port<hgraph::TSL<V, N>>& list)
        requires any
    {
        if constexpr (hglrt::detail::list_schema<hgraph::TSL<V, N>>::growing) {
            return {wiring, hgraph::compiled::map_(wiring, list.erased(), {},
                                                   hgraph::compile_subgraph<RowKeyTicks<V>>(wiring))};
        } else {
            // One with no position never changes.
            std::vector<hgraph::Port<void>> parts;
            for (std::size_t i = 0; i < hglrt::detail::list_schema<hgraph::TSL<V, N>>::size; ++i) {
                parts.push_back(KeyTicks<V>::of(wiring, element_port(list, static_cast<i64>(i))));
            }
            return parts.empty() ? hgraph::Port<void>{wiring, list.erased()} : all_key_ticks(wiring, parts);
        }
    }
};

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

/// The same of a dictionary whose values hold dictionaries: `rows` ticks as the
/// keys of one of those change.
template <class K, class V>
struct RowsForward {
    using Schema = hgraph::TSD<K, V>;
    static constexpr auto name = dictionary_result_name;

    static void start(hgraph::Out<Schema> out) { drop_left_keys(out.base()); }

    static void eval(hgraph::In<"source", Schema, hgraph::InputValidity::Unchecked> source,
                     hgraph::In<"keys", hgraph::TSS<K>, hgraph::InputValidity::Unchecked> keys,
                     hgraph::In<"rows", hgraph::SIGNAL, hgraph::InputValidity::Unchecked>,
                     hgraph::Out<Schema> out) {
        DictionaryForward<K, V>::eval(std::move(source), std::move(keys), std::move(out));
    }
};

/// The same of a struct, a tuple or a list with a dictionary in it: `keys` ticks
/// as those of one change.
template <class S>
struct PartsForward {
    static constexpr auto name = "hgl.parts_result";

    static const hgraph::TSOutputView& view(const hgraph::Out<S>& out) {
        if constexpr (std::is_base_of_v<hgraph::TSOutputView, hgraph::Out<S>>) {
            return out;
        } else {
            return out.base();
        }
    }

    static void start(hgraph::State<hgraph::Bool> held, hgraph::Out<S> out) {
        held.set(false);
        drop_left_parts(view(out));
    }

    static void eval(hgraph::In<"source", S, hgraph::InputValidity::Unchecked> source,
                     hgraph::In<"keys", hgraph::SIGNAL, hgraph::InputValidity::Unchecked>,
                     hgraph::State<hgraph::Bool> held, hgraph::Out<S> out) {
        forward_parts(view(out), source.base(), !held.get());
        held.set(true);
        pass_keys_on(view(out));
    }
};

/// The key ticks inside the values of `dictionary`, whose values are `V`.
template <class V>
hgraph::WiringPortRef row_key_ticks(hgraph::Wiring& wiring, const hgraph::WiringPortRef& dictionary) {
    return hgraph::compiled::map_(wiring, dictionary, {}, hgraph::compile_subgraph<RowKeyTicks<V>>(wiring));
}

/// A result of the child's own for the dictionary `source`.
template <class K, class V>
hgraph::Port<hgraph::TSD<K, V>> dictionary_result(hgraph::Wiring& wiring, hgraph::Port<hgraph::TSD<K, V>> source) {
    using Schema = hgraph::TSD<K, V>;
    const hgraph::Port<void> keys{wiring, key_sets_detail::dictionary_keys(source.erased())};
    if constexpr (KeyTicks<V>::any) {
        const hgraph::Port<void> rows{wiring, row_key_ticks<V>(wiring, source.erased())};
        return hgraph::wire<RowsForward<K, V>>(wiring, source, keys, rows).template as<Schema>();
    } else {
        return hgraph::wire<DictionaryForward<K, V>>(wiring, source, keys).template as<Schema>();
    }
}

/// A result of the child's own for `source`, which has a dictionary in it.
template <class S>
hgraph::Port<S> parts_result(hgraph::Wiring& wiring, hgraph::Port<S> source) {
    return hgraph::wire<PartsForward<S>>(wiring, source, KeyTicks<S>::of(wiring, source)).template as<S>();
}

} // namespace keyed_detail

/// MAP-2, MAP-10: [`map_split`] of a dictionary whose values `V` hold
/// dictionaries.
template <class V>
hgraph::WiringPortRef map_rows_split(hgraph::Wiring& wiring, const hgraph::WiringPortRef& dictionary) {
    if constexpr (keyed_detail::KeyTicks<V>::any) {
        if (!key_sets_detail::owned_dictionary(dictionary)) {
            return map_split(wiring, dictionary, keyed_detail::row_key_ticks<V>(wiring, dictionary));
        }
    }
    return map_split(wiring, dictionary);
}

} // namespace hglrt

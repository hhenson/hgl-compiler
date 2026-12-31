// A tick for each change of a dictionary's keys in a connection (SET-1). A
// key with no value changes them with no tick of the dictionary, or of what
// is around it, so a node that copies a connection watches them beside it.
#pragma once

#include <hglrt/calls.h>
#include <hglrt/key_sets.h>
#include <hglrt/list_endpoints.h>
#include <hglrt/structs.h>
#include <hglrt/values.h>

#include <hgraph/types/generated.h>

#include <cstddef>
#include <type_traits>
#include <utility>
#include <vector>

namespace hglrt::key_ticks {

/// Ticks as `one` or `other` does.
struct EitherTicks {
    static constexpr auto name = "hgl.either_ticks";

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
        all = hgraph::Port<void>{wiring, ::hglrt::shared_node<EitherTicks>(wiring, all, parts[i]).erased()};
    }
    return all;
}

/// The key ticks of a value of a dictionary, in a child of its own for each key.
template <class V>
struct RowKeyTicks {
    static constexpr auto name = "hgl.row_key_ticks";

    static hgraph::Port<hgraph::TS<hgraph::DateTime>> compose(hgraph::Wiring& wiring, hgraph::Port<V> row) {
        const hgraph::Port<void> ticks = KeyTicks<V>::of(wiring, row);
        return ::hglrt::shared_node<EitherTicks>(wiring, ticks, ticks);
    }
};

/// The key ticks inside the values `V` of `rows`, a dictionary or a growing
/// list. One map for equal sources in a graph (FN-3). Its child is a graph of
/// its own, with its own table of calls.
template <class V>
hgraph::WiringPortRef row_key_ticks(hgraph::Wiring& wiring, const hgraph::WiringPortRef& rows) {
    return Calls::lookup<RowKeyTicks<V>>(
        [&] {
            return hgraph::compiled::map_(wiring, rows, {},
                                          ::hglrt::compile_child<RowKeyTicks<V>>(wiring, Calls::Inputs{}));
        },
        rows);
}

template <class K, class V>
struct KeyTicks<hgraph::TSD<K, V>> {
    static constexpr bool any = true;

    static hgraph::Port<void> of(hgraph::Wiring& wiring, const hgraph::Port<hgraph::TSD<K, V>>& dictionary) {
        std::vector<hgraph::Port<void>> parts{{wiring, key_sets_detail::dictionary_keys(dictionary.erased())}};
        if constexpr (KeyTicks<V>::any) {
            parts.emplace_back(wiring, row_key_ticks<V>(wiring, dictionary.erased()));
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
            return {wiring, row_key_ticks<V>(wiring, list.erased())};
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

/// The two sources of a fixed read through a moving write (IDX-7).
/// Watch the original fields directly, as the read can bypass the writer.
template <class S>
hglrt::detail::GivenChoice watch_choice(hgraph::Wiring& wiring, const hglrt::detail::GivenChoice& choice,
                                       const hgraph::WiringPortRef* before, const hgraph::WiringPortRef* after) {
    if constexpr (KeyTicks<S>::any) {
        std::vector<hgraph::Port<void>> keys;
        for (const auto* source : {before, after}) {
            if (source) {
                keys.push_back(KeyTicks<S>::of(wiring, hgraph::Port<S>{wiring, *source}));
            }
        }
        return {choice.selector, all_key_ticks(wiring, keys).erased()};
    }
    return choice;
}

} // namespace hglrt::key_ticks

// A connection made of connections: a struct, a tuple, a list and a
// dictionary written out in a graph with an entry that is a connection
// (TYPE-5, EXPR-8, EXPR-9), a list that a loop makes (EXPR-17), and a fixed
// list with one element replaced (EXPR-15).
//
// A struct, a tuple and a fixed list are structural ports: each child is the
// connection given, and no node is made. hgraph has no structural port of a
// growing list or of a dictionary. A node of its own holds the children of
// one, and gives each the changes of its connection in the cycle in which
// they come, so that a reader sees what it would of the connections.
#pragma once

#include <hglrt/collections.h>
#include <hglrt/control.h>
#include <hglrt/key_ticks.h>
#include <hglrt/keyed.h>
#include <hglrt/list_endpoints.h>
#include <hglrt/sources.h>
#include <hglrt/structs.h>
#include <hglrt/values.h>

#include <hgraph/types/generated.h>

#include <cstddef>
#include <source_location>
#include <span>
#include <type_traits>
#include <utility>
#include <vector>

namespace hglrt {

namespace detail {

/// The structural port of `S` whose children are `children`, in order.
template <class S>
hgraph::Port<S> structural(hgraph::Wiring& wiring, std::vector<hgraph::WiringPortRef> children) {
    return hgraph::Port<S>{wiring, hgraph::WiringPortRef::structural_source(hgraph::schema_descriptor<S>::ts_meta(),
                                                                            std::move(children))};
}
template <class S>
    requires holds_abstract<S>
hgraph::Port<S> structural(hgraph::Wiring& wiring, std::vector<GivenSource> children) {
    return given_port<S>(&wiring, structural_given(hgraph::schema_descriptor<S>::ts_meta(), std::move(children)));
}

/// The structural port of a fixed list of `C` of as many children as there
/// are, a count known when the graph is built.
template <class C>
hgraph::Port<void> structural_list(hgraph::Wiring& wiring, std::vector<hgraph::WiringPortRef> children) {
    const auto* schema =
        hgraph::TypeRegistry::instance().tsl(hgraph::schema_descriptor<C>::ts_meta(), children.size());
    return hgraph::Port<void>{wiring, hgraph::WiringPortRef::structural_source(schema, std::move(children))};
}

/// EXPR-9, SET-1, TIME-9: bring the dictionary `target` in step with the
/// fixed list `parts`, the entry of each of `keys` in order. It holds every
/// key from the first call, and is valid while an entry is.
void publish_made_entries(const hgraph::TSOutputView& target, const hgraph::TSInputView& parts,
                          std::span<const hgraph::Value> keys);

/// The growing list whose elements are those of the fixed list `parts`. `keys`,
/// where given, ticks as the keys of a dictionary in one of them change.
hgraph::WiringPortRef grown_list(hgraph::Wiring& wiring, const hgraph::WiringPortRef& parts,
                                 const hgraph::WiringPortRef* keys);

/// A copy of the growing list `children`, the result of hgraph's own map over
/// positions. `keys` is as in [`grown_list`].
hgraph::WiringPortRef copied_positions(hgraph::Wiring& wiring, const hgraph::WiringPortRef& children,
                                       const hgraph::WiringPortRef* keys);

/// The node of a dictionary made of connections ([`made_dictionary`]).
template <class K, class V, std::size_t N>
struct MadeDictionary {
    using Schema = hgraph::TSD<K, V>;
    static constexpr auto name = "hgl.made_dictionary";
    // EXPR-9: "Each key is present from when the graph starts".
    static constexpr bool schedule_on_start = true;

    static void start(hgraph::Out<Schema> out) { keyed_detail::drop_left_keys(out.base()); }

    static void eval(hgraph::In<"parts", hgraph::TSL<V, N>, hgraph::InputValidity::Unchecked> parts,
                     hgraph::Scalar<"keys", configured<list<K>>> keys, hgraph::Out<Schema> out) {
        std::vector<hgraph::Value> held;
        for (const auto& key : keys.value().held) {
            held.emplace_back(K(key));
        }
        publish_made_entries(out.base(), parts.base(), held);
    }
};

/// [`MadeDictionary`] of values with a dictionary in them. `moved` ticks as the
/// keys of one change, which the value need not (SET-1).
template <class K, class V, std::size_t N>
struct MadeDictionaryKeyed {
    using Made = MadeDictionary<K, V, N>;
    static constexpr auto name = "hgl.made_dictionary_keyed";
    static constexpr bool schedule_on_start = true;

    static void start(hgraph::Out<typename Made::Schema> out) { Made::start(std::move(out)); }

    static void eval(hgraph::In<"parts", hgraph::TSL<V, N>, hgraph::InputValidity::Unchecked> parts,
                     hgraph::Scalar<"keys", configured<list<K>>> keys,
                     hgraph::In<"moved", hgraph::SIGNAL, hgraph::InputValidity::Unchecked>,
                     hgraph::Out<typename Made::Schema> out) {
        Made::eval(std::move(parts), std::move(keys), std::move(out));
    }
};

} // namespace detail

/// `Quote(bid: bid, ask: ask)` and `(bid, ask)` given connections (TYPE-5,
/// EXPR-8): the connection of the struct or tuple `S` whose fields are
/// `parts`, in the order of its fields. No node is made: "Each field is the
/// connection it was given, in the same cycle".
template <class S, class... P>
    requires(sizeof...(P) == detail::field_count<S>)
hgraph::Port<S> made(hgraph::Wiring& wiring, const P&... parts) {
    std::vector<detail::child_source_t<S>> children;
    children.reserve(sizeof...(P));
    [&]<std::size_t... I>(std::index_sequence<I...>) {
        const auto add = [&]<std::size_t J>(const hgraph::Port<typename detail::field_of<J, S>::schema>& part) {
            children.push_back(own_source(part));
        };
        (add.template operator()<I>(parts), ...);
    }(std::index_sequence_for<P...>{});
    return detail::structural<S>(wiring, std::move(children));
}

/// The field of the schema `S` that a constructor leaves out, whose default is
/// `value` (TYPE-5): `constant` of it, or, where it is null, "a child that is
/// never valid". `T` is the nullable the default is held as.
template <class S, class T, class F>
hgraph::Port<S> left_out(hgraph::Wiring& wiring, const T& value, F constant) {
    if (!value) {
        return never<S>(wiring);
    }
    return constant(value);
}

/// `whole` with its element `index` from `part` (EXPR-15: "rebinds `point` to
/// a new connection"), as `replaced_field` is of a struct. An index below zero
/// counts from the end, and one outside the list fails as the graph is built,
/// with `value.index_out_of_range` (EXPR-3, EXPR-7).
template <class C, auto N>
    requires(!detail::list_schema<hgraph::TSL<C, N>>::growing)
hgraph::Port<hgraph::TSL<C, N>> replaced_element(const hgraph::Port<hgraph::TSL<C, N>>& whole, i64 index,
                                                 const std::type_identity_t<hgraph::Port<C>>& part,
                                                 std::source_location where = std::source_location::current()) {
    constexpr auto size = detail::list_schema<hgraph::TSL<C, N>>::size;
    const auto position = detail::list_position(index, size, where);
    std::vector<detail::child_source_t<C>> children;
    children.reserve(size);
    for (std::size_t at = 0; at < size; ++at) {
        children.push_back(at == position ? own_source(part)
                                          : own_source(element_port(whole, static_cast<i64>(at))));
    }
    return detail::structural<hgraph::TSL<C, N>>(whole.checked_wiring(), std::move(children));
}

/// `[bid, ask]` where a `list<T>` is expected, and a list that a loop makes
/// whose count is known when the graph is built (EXPR-9, EXPR-17): the
/// connection of the growing list whose elements are `made_of`. One with no
/// element is the constant empty list, valid from when the graph starts.
template <class C>
hgraph::Port<hgraph::TSL<C>> made_list(hgraph::Wiring& wiring, std::vector<detail::child_source_t<C>> made_of) {
    if (made_of.empty()) {
        using Whole = schema_value_t<hgraph::TSL<C>>;
        return constant<Whole, hgraph::TSL<C>>(wiring, Whole{});
    }
    detail::GivenParts given;
    std::vector<hgraph::WiringPortRef> children;
    if constexpr (detail::holds_abstract<C>) {
        // TIME-9a.1: a reader of a position in this graph has what it was given.
        for (auto& part : made_of) {
            children.push_back(detail::declared_view(part.source, hgraph::schema_descriptor<C>::ts_meta()));
            given.emplace_back(hgraph::Value{}, std::move(part));
        }
    } else {
        children = std::move(made_of);
    }
    std::vector<hgraph::Port<void>> moved;
    if constexpr (key_ticks::KeyTicks<C>::any) {
        for (const auto& child : children) {
            moved.push_back(key_ticks::KeyTicks<C>::of(wiring, hgraph::Port<C>{wiring, child}));
        }
    }
    const auto parts = detail::structural_list<C>(wiring, std::move(children)).erased();
    const auto grown = [&] {
        if (moved.empty()) {
            return detail::grown_list(wiring, parts, nullptr);
        }
        const auto keys = key_ticks::all_key_ticks(wiring, moved).erased();
        return detail::grown_list(wiring, parts, &keys);
    }();
    auto made = hgraph::Port<void>{wiring, grown}.template as<hgraph::TSL<C>>();
    if constexpr (detail::holds_abstract<C>) {
        made.set_parts(std::move(given));
    }
    return made;
}

/// MAP-6, END-10: a map's result over positions, published by HGL's own writer.
/// hgraph drops the end of its own list and tells no reader, so a reader of a
/// saved position would use the dropped value for that cycle.
template <class V>
hgraph::Port<hgraph::TSL<V>> published_map_positions(hgraph::Wiring& wiring,
                                                     const hgraph::Port<hgraph::TSL<V>>& children) {
    const auto copied = [&] {
        if constexpr (key_ticks::KeyTicks<V>::any) {
            const auto keys = key_ticks::KeyTicks<hgraph::TSL<V>>::of(wiring, children).erased();
            return detail::copied_positions(wiring, children.erased(), &keys);
        } else {
            return detail::copied_positions(wiring, children.erased(), nullptr);
        }
    }();
    return hgraph::Port<void>{wiring, copied}.template as<hgraph::TSL<V>>();
}

/// `["bid": bid, "ask": ask]` with ordinary keys and a value that is a
/// connection (EXPR-9): the connection of the dictionary that holds each of
/// `keys` from when the graph starts, with the child at its position in
/// `children`. "In either dictionary two keys of one value hold the value
/// written last".
template <class K, class V, std::size_t N>
hgraph::Port<hgraph::TSD<K, V>> made_dictionary(hgraph::Wiring& wiring, const K (&keys)[N],
                                                const detail::child_source_t<V> (&children)[N]) {
    list<K> held;
    std::vector<detail::child_source_t<V>> made_of;
    dict<K, std::size_t> positions;
    for (std::size_t at = 0; at < N; ++at) {
        const auto [found, added] = positions.try_emplace(keys[at], made_of.size());
        if (added) {
            held.push_back(keys[at]);
            made_of.push_back(children[at]);
        } else {
            made_of[found->second] = children[at];
        }
    }
    detail::GivenParts given;
    std::vector<hgraph::WiringPortRef> parts;
    if constexpr (detail::holds_abstract<V>) {
        for (std::size_t at = 0; at < made_of.size(); ++at) {
            parts.push_back(detail::declared_view(made_of[at].source, hgraph::schema_descriptor<V>::ts_meta()));
            given.emplace_back(hgraph::Value{K(held[at])}, std::move(made_of[at]));
        }
    } else {
        parts = std::move(made_of);
    }
    const auto with_given = [&](hgraph::Port<hgraph::TSD<K, V>> made) {
        if constexpr (detail::holds_abstract<V>) {
            made.set_parts(std::move(given));
        }
        return made;
    };
    // The node reads one part for each key held, so a part past them, for a
    // key written twice, only fills the input.
    parts.resize(N, parts.front());
    const auto whole = detail::structural<hgraph::TSL<V, N>>(wiring, std::move(parts));
    if constexpr (key_ticks::KeyTicks<V>::any) {
        return with_given(
            hgraph::wire<detail::MadeDictionaryKeyed<K, V, N>>(wiring, whole, configured<list<K>>{std::move(held)},
                                                               key_ticks::KeyTicks<hgraph::TSL<V, N>>::of(wiring, whole)));
    } else {
        return with_given(
            hgraph::wire<detail::MadeDictionary<K, V, N>>(wiring, whole, configured<list<K>>{std::move(held)}));
    }
}

namespace detail {
/// A connection that `select` wires, selected from every one of `parts`
/// (TIME-9a.1).
template <class V, class Select>
hgraph::Port<V> selected_from(const GivenParts& parts, const Select& select) {
    hgraph::Port<V> made = select();
    if constexpr (plain_abstract<V>) {
        SelectedStruct selected{hgraph::schema_descriptor<V>::ts_meta()};
        for (const auto& part : parts) {
            selected.take(part.second);
        }
        made.set_facts({.known = selected.common(), .none = selected.none()});
    }
    return made;
}

/// A connection that `select` wires, selected from `whole`, whose parts the graph
/// does not know. One of none is none.
template <class V, class S, class Select>
hgraph::Port<V> selected_of(const hgraph::Port<S>& whole, const Select& select) {
    hgraph::Port<V> made = select();
    if (whole.stands_for_none()) {
        made.set_facts({.none = true});
    }
    return made;
}
} // namespace detail

/// `xs[index]` in a graph of a growing list whose elements have a plain abstract
/// struct in them, as [`given_entry`]. `index` is null for a live one.
template <class V, class Select>
hgraph::Port<V> given_element(const hgraph::Port<hgraph::TSL<V>>& values, const i64* index, IndexSource source,
                              const Select& select) {
    const auto* parts = values.parts();
    if (parts == nullptr) {
        return detail::selected_of<V>(values, select);
    }
    if (index == nullptr || moves(source, *index)) {
        return detail::selected_from<V>(*parts, select);
    }
    if (*index >= 0 && static_cast<std::size_t>(*index) < parts->size()) {
        return values.part((*parts)[static_cast<std::size_t>(*index)].second);
    }
    return select();
}

/// `book[key]` in a graph of a dictionary whose entries have a plain abstract
/// struct in them (TIME-9a.1). `select` wires the entry that a key selects, and
/// `source` says what it selects from. `key` is null for one that moves.
template <class K, class V, class Select>
hgraph::Port<V> given_entry(const hgraph::Port<hgraph::TSD<K, V>>& book, const std::type_identity_t<K>* key,
                            IndexSource source, const Select& select) {
    const auto* parts = book.parts();
    if (parts == nullptr) {
        return detail::selected_of<V>(book, select);
    }
    if (key == nullptr || source == IndexSource::moving) {
        return detail::selected_from<V>(*parts, select);
    }
    for (const auto& [held, given] : *parts) {
        if (held.view().template checked_as<K>() == *key) {
            return book.part(given);
        }
    }
    return select();
}

} // namespace hglrt

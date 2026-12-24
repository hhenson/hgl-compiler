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
#include <hglrt/keyed.h>
#include <hglrt/list_endpoints.h>
#include <hglrt/sources.h>
#include <hglrt/structs.h>
#include <hglrt/values.h>

#include <hgraph/types/generated.h>

#include <cstddef>
#include <source_location>
#include <span>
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

/// The growing list whose elements are those of the fixed list `parts`.
hgraph::WiringPortRef grown_list(hgraph::Wiring& wiring, const hgraph::WiringPortRef& parts);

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

} // namespace detail

/// `Quote(bid: bid, ask: ask)` and `(bid, ask)` given connections (TYPE-5,
/// EXPR-8): the connection of the struct or tuple `S` whose fields are
/// `parts`, in the order of its fields. No node is made: "Each field is the
/// connection it was given, in the same cycle".
template <class S, class... P>
    requires(sizeof...(P) == detail::field_count<S>)
hgraph::Port<S> made(hgraph::Wiring& wiring, const P&... parts) {
    std::vector<hgraph::WiringPortRef> children;
    children.reserve(sizeof...(P));
    [&]<std::size_t... I>(std::index_sequence<I...>) {
        const auto add = [&]<std::size_t J>(const hgraph::Port<typename detail::field_of<J, S>::schema>& part) {
            children.push_back(part.erased());
        };
        (add.template operator()<I>(parts), ...);
    }(std::index_sequence_for<P...>{});
    return detail::structural<S>(wiring, std::move(children));
}

/// `whole` with its element `index` from `part` (EXPR-15: "rebinds `point` to
/// a new connection"), as `replaced_field` is of a struct. An index below zero
/// counts from the end, and one outside the list fails as the graph is built,
/// with `value.index_out_of_range` (EXPR-3, EXPR-7).
template <class C, auto N>
    requires(!detail::list_schema<hgraph::TSL<C, N>>::growing)
hgraph::Port<hgraph::TSL<C, N>> replaced_element(const hgraph::Port<hgraph::TSL<C, N>>& whole, i64 index,
                                                 const hgraph::Port<C>& part,
                                                 std::source_location where = std::source_location::current()) {
    constexpr auto size = detail::list_schema<hgraph::TSL<C, N>>::size;
    const auto position = detail::list_position(index, size, where);
    std::vector<hgraph::WiringPortRef> children;
    children.reserve(size);
    for (std::size_t at = 0; at < size; ++at) {
        children.push_back(at == position ? part.erased() : element_port(whole, static_cast<i64>(at)).erased());
    }
    return detail::structural<hgraph::TSL<C, N>>(whole.checked_wiring(), std::move(children));
}

/// `[bid, ask]` where a `list<T>` is expected, and a list that a loop makes
/// whose count is known when the graph is built (EXPR-9, EXPR-17): the
/// connection of the growing list whose elements are `children`. One with no
/// element is the constant empty list, valid from when the graph starts.
template <class C>
hgraph::Port<hgraph::TSL<C>> made_list(hgraph::Wiring& wiring, std::vector<hgraph::WiringPortRef> children) {
    if (children.empty()) {
        using Whole = schema_value_t<hgraph::TSL<C>>;
        return constant<Whole, hgraph::TSL<C>>(wiring, Whole{});
    }
    const auto parts = detail::structural_list<C>(wiring, std::move(children)).erased();
    return hgraph::Port<void>{wiring, detail::grown_list(wiring, parts)}.template as<hgraph::TSL<C>>();
}

/// `["bid": bid, "ask": ask]` with ordinary keys and a value that is a
/// connection (EXPR-9): the connection of the dictionary that holds each of
/// `keys` from when the graph starts, with the child at its position in
/// `children`. "In either dictionary two keys of one value hold the value
/// written last".
template <class K, class V, std::size_t N>
hgraph::Port<hgraph::TSD<K, V>> made_dictionary(hgraph::Wiring& wiring, const K (&keys)[N],
                                                const hgraph::WiringPortRef (&children)[N]) {
    list<K> held;
    std::vector<hgraph::WiringPortRef> parts;
    dict<K, std::size_t> positions;
    for (std::size_t at = 0; at < N; ++at) {
        const auto [found, added] = positions.try_emplace(keys[at], parts.size());
        if (added) {
            held.push_back(keys[at]);
            parts.push_back(children[at]);
        } else {
            parts[found->second] = children[at];
        }
    }
    // The node reads one part for each key held, so a part past them, for a
    // key written twice, only fills the input.
    parts.resize(N, parts.front());
    return hgraph::wire<detail::MadeDictionary<K, V, N>>(
        wiring, detail::structural<hgraph::TSL<V, N>>(wiring, std::move(parts)), configured<list<K>>{std::move(held)});
}

} // namespace hglrt

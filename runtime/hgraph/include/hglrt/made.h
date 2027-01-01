// A connection made of connections: a struct, a tuple, a list and a
// dictionary written out in a graph with an entry that is a connection
// (TYPE-5, EXPR-8, EXPR-9), a list that a loop makes (EXPR-17), and a fixed
// list with one element replaced (EXPR-15). A write through a dictionary
// or growing list follows its key or index as the inputs change (IDX-7), and so
// does one at a live index of a fixed list. A write through a `V?` keeps the null
// only while nothing under it has a value (GEN-21g).
//
// A struct, a tuple and a fixed list are structural ports: each child is the
// connection given, and no node is made. hgraph has no structural port of a
// growing list or of a dictionary. A node of its own holds the children of
// one, and gives each the changes of its connection in the cycle in which
// they come, so that a reader sees what it would of the connections.
#pragma once

#include <hglrt/calls.h>
#include <hglrt/collections.h>
#include <hglrt/control.h>
#include <hglrt/key_parts.h>
#include <hglrt/key_ticks.h>
#include <hglrt/keyed.h>
#include <hglrt/list_endpoints.h>
#include <hglrt/nullables.h>
#include <hglrt/references.h>
#include <hglrt/sources.h>
#include <hglrt/structs.h>
#include <hglrt/values.h>

#include <hgraph/types/generated.h>

#include <cstddef>
#include <optional>
#include <source_location>
#include <span>
#include <type_traits>
#include <typeindex>
#include <unordered_map>
#include <utility>
#include <vector>

namespace hglrt {

namespace detail {

/// MAP-6: index a complete split by position, independently of the join.
hgraph::WiringPortRef index_positions(hgraph::Wiring& wiring, const hgraph::WiringPortRef& list,
                                      const hgraph::WiringPortRef* moved);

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

/// FN-11: a possible source holds back a whole read only while its
/// position exists. Resolve relative writes against their own input,
/// but check the resulting extent after all writes. SET-1 includes keys
/// whose children have never published.
template <class S, class Key>
struct PartPresent {
    static constexpr auto name = "hgl.part_present";
    using K = schema_value_t<Key>;

    static void eval(hgraph::In<"collection", S, hgraph::InputValidity::Unchecked> collection,
                     hgraph::In<"original", S, hgraph::InputValidity::Unchecked> original,
                     hgraph::In<"key", Key, hgraph::InputValidity::Unchecked> key,
                     hgraph::In<"keys", hgraph::SIGNAL, hgraph::InputValidity::Unchecked>,
                     hgraph::Scalar<"site", Caller> site, hgraph::Out<hgraph::TS<hgraph::Bool>> out) {
        auto current = whole<Key>::read(key);
        bool present = false;
        if constexpr (list_schema<S>::value) {
            current = write_index(current, original.base().data_view().indexed_child_count(), site.value());
            present = current && static_cast<std::size_t>(*current) < collection.base().data_view().indexed_child_count();
        } else if (current) {
            present = collection.base().as_dict().contains(hgraph::Value{*current}.view());
        }
        if (!out.valid() || out.value().template checked_as<hgraph::Bool>() != present) {
            out.set(present);
        }
    }

    static hgraph::WiringPortRef wire(hgraph::Wiring& wiring, const hgraph::WiringPortRef& collection,
                                      const hgraph::ValueView& name, const MovingPart* moving) {
        const auto key = moving ? hgraph::Port<Key>{wiring, moving->key}
                                : constant<K, Key>(wiring, name.template checked_as<K>());
        const auto keys = list_schema<S>::value ? collection : key_sets_detail::dictionary_keys(collection);
        return ::hglrt::shared_node<PartPresent>(wiring, hgraph::Port<S>{wiring, collection},
                                                 hgraph::Port<S>{wiring, moving ? moving->parent : collection}, key,
                                                 hgraph::Port<void>{wiring, keys}, moving ? moving->site : Caller{})
            .erased();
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

/// The connection `held` of a struct, a tuple or a collection where its nullable
/// is expected (TYPE-14): the same connection beside a null mark that is never
/// valid, so each part keeps its own validity and delta (TYPE-9, TIME-9). The mark
/// has a source, as a branch can give the nullable on (CTRL-2), and hgraph has
/// nothing to bind there for a position with none.
template <class S>
hgraph::Port<null_or<S>> as_nullable(hgraph::Wiring& wiring, const hgraph::Port<S>& held) {
    return made<null_or<S>>(wiring, never<hgraph::TS<hgraph::Bool>>(wiring), held);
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

namespace detail {

/// Wires the struct at `held` as a constant, and gives its source.
using StructConstant = GivenSource (*)(hgraph::Wiring& wiring, const void* held);

/// How each struct that the program makes is wired, by its type.
inline std::unordered_map<std::type_index, StructConstant>& struct_constants() {
    static std::unordered_map<std::type_index, StructConstant> wired;
    return wired;
}

} // namespace detail

/// FN-3, TIME-9a.1: split an ordinary composite at its abstract children.
template <class S, class V>
hgraph::Port<S> composite_constant(hgraph::Wiring& wiring, const V& value);

/// Has `given_constant` wire the struct of the schema `Leaf` (TIME-9a.1). The
/// compiler calls it as the program starts, in each unit that makes one.
template <class Leaf>
bool register_constant() {
    using T = detail::struct_of_schema_t<Leaf>;
    detail::struct_constants().try_emplace(
        std::type_index{typeid(T)}, +[](hgraph::Wiring& wiring, const void* held) {
            detail::register_given<Leaf>();
            return GivenSource{own_source(composite_constant<Leaf>(wiring, *static_cast<const T*>(held)))};
        });
    return true;
}

/// `value`, of an abstract struct, wired as a connection of `S` (FN-3, TIME-9a.1:
/// "The value's own"): the constant of the struct that it holds, given for an `S`.
template <class S>
hgraph::Port<S> given_constant(hgraph::Wiring& wiring, const detail::struct_of_schema_t<S>& value,
                               std::source_location where = std::source_location::current()) {
    const auto& wired = detail::struct_constants();
    const auto found = value.held_ ? wired.find(std::type_index{value.held_->struct_type_()}) : wired.end();
    if (found == wired.end()) {
        fail_uncoded("a constant connection of this struct is not written yet", where);
    }
    return hgraph::Port<S>{wiring, found->second(wiring, value.held_->struct_())};
}

/// The cast `cast` as a connection of `S?`, `Form` (EXPR-34, condition 9): "`x`
/// itself where its struct is an S, and else one that holds a null". The struct's
/// own children are the nullable's (`null_or`), beside a null mark that is never
/// valid, so no node is made of them and some may be valid alone (TYPE-9). One of
/// an abstract struct keeps the struct given (TIME-9a.1).
template <class Form, class R>
hgraph::Port<Form> cast_port(hgraph::Wiring& wiring, const GraphCast<R>& cast,
                             std::source_location = std::source_location::current()) {
    // Condition 3: a type that is no struct is never present.
    if constexpr (!std::is_void_v<detail::struct_of_schema_t<R>>) {
        if (cast.present()) {
            return made<Form>(wiring, never<hgraph::TS<hgraph::Bool>>(wiring), cast.value());
        }
    }
    // TYPE-14: the type of the null is that of `Form`, as S can be nullable.
    return composite_constant<Form>(wiring, schema_value_t<Form>{});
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
            given.emplace_back(hgraph::Value{static_cast<i64>(given.size())}, std::move(part));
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
        made.set_parts(std::move(given), &detail::PartPresent<hgraph::TSL<C>, hgraph::TS<i64>>::wire);
    }
    return made;
}

/// The fixed-size list `held` given to a temporal parameter of an unsized list
/// (TYPE-10, GEN-5d): the connection of the growing list `To` whose elements are
/// those of `held`, of the form `From`. Either can be a nullable's: a null stays
/// one, and a list that is no null is widened (TYPE-14).
template <class To, class From>
hgraph::Port<To> unsized_list(hgraph::Wiring& wiring, const std::type_identity_t<hgraph::Port<From>>& held) {
    if constexpr (detail::null_or_schema<To>::value) {
        using Grown = typename detail::null_or_schema<To>::held;
        if constexpr (detail::null_or_schema<From>::value) {
            using Fixed = typename detail::null_or_schema<From>::held;
            return made<To>(wiring, field_port<0>(held), unsized_list<Grown, Fixed>(wiring, field_port<1>(held)));
        } else {
            return as_nullable<Grown>(wiring, unsized_list<Grown, From>(wiring, held));
        }
    } else {
        using List = detail::list_schema<From>;
        using C = typename List::element;
        static_assert(!List::growing && std::is_same_v<To, hgraph::TSL<C>>);
        std::vector<detail::child_source_t<C>> children;
        children.reserve(List::size);
        for (std::size_t at = 0; at < List::size; ++at) {
            children.push_back(own_source(element_port(held, static_cast<i64>(at))));
        }
        return made_list<C>(wiring, std::move(children));
    }
}

template <class S, class V>
hgraph::Port<S> composite_constant(hgraph::Wiring& wiring, const V& value) {
    if constexpr (!detail::holds_abstract<S>) {
        return constant<schema_value_t<S>, S>(wiring, value);
    } else if constexpr (detail::plain_abstract<S>) {
        return given_constant<S>(wiring, value);
    } else if constexpr (detail::null_or_schema<S>::value) {
        // TIME-9a.1: "A null has none": its V is a connection that stands for none.
        using Held = typename detail::null_or_schema<S>::held;
        using Mark = hgraph::TS<hgraph::Bool>;
        if (!value.has_value()) {
            return made<S>(wiring, constant<hgraph::Bool, Mark>(wiring, true), never<Held>(wiring));
        }
        return made<S>(wiring, never<Mark>(wiring), composite_constant<Held>(wiring, *value));
    } else if constexpr (detail::bundle<S>) {
        return [&]<std::size_t... I>(std::index_sequence<I...>) {
            const auto field = [&]<std::size_t J>() {
                using C = typename detail::field_of<J, S>::schema;
                const auto& part = detail::held_part<J>(value);
                if constexpr (detail::may_be_left_out<V, J>()) {
                    if (!part) {
                        return never<C>(wiring);
                    }
                    return composite_constant<C>(wiring, *part);
                } else {
                    return composite_constant<C>(wiring, part);
                }
            };
            return made<S>(wiring, field.template operator()<I>()...);
        }(std::make_index_sequence<detail::field_count<S>>{});
    } else if constexpr (detail::list_schema<S>::value) {
        using C = typename detail::list_schema<S>::element;
        std::vector<GivenSource> parts;
        for (const auto& part : value) {
            parts.push_back(composite_constant<C>(wiring, part).given());
        }
        if constexpr (detail::list_schema<S>::growing) {
            return made_list<C>(wiring, std::move(parts));
        } else {
            return detail::structural<S>(wiring, std::move(parts));
        }
    } else {
        using C = typename detail::dict_schema<S>::entry;
        auto result = constant<schema_value_t<S>, S>(wiring, value);
        detail::GivenParts parts;
        for (const auto& [key, entry] : value) {
            parts.emplace_back(hgraph::Value{key}, composite_constant<C>(wiring, entry).given());
        }
        result.set_parts(std::move(parts), &detail::PartPresent<S, hgraph::TS<typename V::key_type>>::wire);
        return result;
    }
}

namespace detail {
/// IDX-7: resolve each surviving write against the list before that write.
/// A masked write has no destination, represented by -1 after resolution.
template <class S>
struct MovingPosition {
    static constexpr auto name = "hgl.moving_position";

    static void eval(hgraph::In<"original", S, hgraph::InputValidity::Unchecked> original,
                     hgraph::In<"key", hgraph::TS<i64>, hgraph::InputValidity::Unchecked> key,
                     hgraph::In<"active", hgraph::TS<hgraph::Bool>, hgraph::InputValidity::Unchecked> active,
                     hgraph::Scalar<"site", Caller> site, hgraph::Out<hgraph::TS<i64>> out) {
        i64 position = -1;
        if (active.valid() && active.value()) {
            position = write_index(whole<hgraph::TS<i64>>::read(key),
                                   original.base().data_view().indexed_child_count(), site.value()).value_or(-1);
        }
        if (!out.valid() || out.value().template checked_as<i64>() != position) {
            out.set(position);
        }
    }
};

/// TIME-9a.1, IDX-7: parts name possible producers. Only the live
/// collection determines the length, including gaps and a selected prefix.
template <class S, class C>
struct LivePositions {
    static constexpr auto name = "hgl.live_positions";

    static void eval(hgraph::In<"extent", S, hgraph::InputValidity::Unchecked> extent,
                     hgraph::In<"slots", hgraph::TSL<C>, hgraph::InputValidity::Unchecked> slots,
                     hgraph::In<"moving", hgraph::TSL<hgraph::TS<i64>>, hgraph::InputValidity::Unchecked> moving,
                     hgraph::Scalar<"indices", configured<list<i64>>> indices, hgraph::Out<hgraph::TSL<C>> out) {
        if (!fn_valid(extent)) {
            if (fn_valid(out)) {
                fn_invalidate(out);
            }
            return;
        }
        const bool sample = !out.valid() || extent.base().delta_is_sampled_rebind();
        if (out.size() != extent.size() || !out.valid()) {
            resized(out, extent.size());
        }
        const auto& keys = indices.value().held;
        std::vector<std::optional<std::size_t>> producers(extent.size());
        for (std::size_t i = 0; i < moving.size(); ++i) {
            if (fn_valid(moving[i])) {
                const auto index = static_cast<std::size_t>(endpoint_read<hgraph::TS<i64>>::delta(moving[i]));
                if (index < producers.size()) {
                    producers[index] = keys.size() + i;
                }
            }
        }
        // A fixed reader already follows all writes to its position.
        for (std::size_t slot = 0; slot < keys.size(); ++slot) {
            const auto index = static_cast<std::size_t>(keys[slot]);
            if (index < producers.size()) {
                producers[index] = slot;
            }
        }
        for (std::size_t index = 0; index < producers.size(); ++index) {
            const auto slot = producers[index].value_or(slots.size());
            const auto target = out[index];
            if (slot >= slots.size() || !fn_valid(slots[slot])) {
                if (fn_valid(target)) {
                    invalidated(target);
                }
            } else if (sample || !fn_valid(target) || fn_modified(slots[slot]) ||
                       (slot >= keys.size() && fn_modified(moving[slot - keys.size()]))) {
                publisher<C>::change(target, endpoint_read<C>::delta(slots[slot]), std::source_location::current());
            }
        }
    }
};

/// Wire the known producers by key, independent of their enumeration order.
/// Each slot is a scalar whole value or a field sample for an ordered step.
template <class C, class S, class Convert>
hgraph::Port<hgraph::TSL<C>> live_positions(hgraph::Wiring& wiring, const hgraph::Port<S>& source, Convert convert) {
    list<i64> indices;
    std::vector<hgraph::WiringPortRef> slots;
    if (source.parts()) {
        for (const auto& [name, part] : *source.parts()) {
            if (name.has_value()) {
                const auto index = name.view().template checked_as<i64>();
                indices.push_back(index);
                slots.push_back(convert(element_port(source, index)).erased());
            }
        }
    }
    std::vector<hgraph::WiringPortRef> moving;
    if (const auto& facts = source.facts(); facts && facts->has_moving_parts()) {
        if (!facts->moving_parts) {
            fail(codes::struct_unknown, "a moving list position has no known producer", std::source_location::current());
        }
        for (const auto& write : facts->moving_parts(wiring, facts->reach)) {
            auto index = hgraph::wire<MovingPosition<S>>(wiring, hgraph::Port<S>{wiring, write.parent},
                hgraph::Port<hgraph::TS<i64>>{wiring, write.key},
                hgraph::Port<hgraph::TS<hgraph::Bool>>{wiring, write.active}, write.site);
            moving.push_back(index.erased());
            slots.push_back(convert(given_port<part_schema_t<S>>(&wiring, write.value)).erased());
        }
    }
    auto values = made_list<C>(wiring, std::move(slots));
    auto positions = made_list<hgraph::TS<i64>>(wiring, std::move(moving));
    return hgraph::wire<LivePositions<S, C>>(wiring, source, values, positions,
                                             configured<list<i64>>{std::move(indices)});
}

/// FN-11: read the children of a lifted argument after each abstract
/// child has been wired as its concrete value. The tuple is internal to
/// this node and never changes the declared shape seen by a user node.
template <class S, class Parts>
struct CompositeValue {
    static constexpr auto name = "hgl.whole_parts";
    using Value = schema_value_t<S>;

    static void eval(hgraph::In<"parts", Parts, hgraph::InputValidity::Unchecked> parts,
                     hgraph::Out<hgraph::TS<Value>> out) {
        if (admits_whole(parts)) {
            if constexpr (bundle<S> && !tuple_schema<S>) {
                Value held{};
                [&]<std::size_t... I>(std::index_sequence<I...>) {
                    ((held_part<I>(held) = value_of(child<I>(parts))), ...);
                }(std::make_index_sequence<field_count<S>>{});
                hglrt::publish(out, held);
            } else {
                hglrt::publish(out, value_of(parts));
            }
        } else if (fn_valid(out)) {
            fn_invalidate(out);
        }
    }
};

/// A `V?` of a V with a plain abstract struct in it, of its null mark and the
/// whole values of the V, as a lifted call reads it (TIME-9a.2). One whose V is not
/// whole has no value.
template <class N>
struct NullableWhole {
    static constexpr auto name = "hgl.nullable_whole";
    using V = typename N::value_type;

    static void eval(hgraph::In<"null", hgraph::TS<hgraph::Bool>, hgraph::InputValidity::Unchecked> null,
                     hgraph::In<"held", hgraph::TS<V>, hgraph::InputValidity::Unchecked> held,
                     hgraph::Out<hgraph::TS<N>> out) {
        if (null.valid()) {
            hglrt::publish(out, N{});
        } else if (held.valid()) {
            hglrt::publish(out, N{std::in_place, value_of(held)});
        } else if (fn_valid(out)) {
            fn_invalidate(out);
        }
    }
};

template <class S>
using WholeChild = std::conditional_t<holds_abstract<S>, hgraph::TS<schema_value_t<S>>, S>;

/// The same of a child of what a lifted call takes. A `V?` keeps its null mark
/// beside the whole value of its V, so one that is not valid reads as null (TIME-1)
/// and gives its parent no value (END-7).
template <class S>
struct whole_part {
    using type = WholeChild<S>;
};
template <class S>
    requires holds_abstract<S>
struct whole_part<null_or<S>> {
    using type = null_or<WholeChild<S>>;
};
template <class S>
using WholePart = typename whole_part<S>::type;
} // namespace detail

template <class S>
hgraph::Port<detail::WholePart<S>> composite_part(hgraph::Wiring& wiring, const hgraph::Port<S>& port,
                                                  std::source_location where);

/// TIME-9a.2: a lifted value function needs each concrete field, including
/// fields invisible to a reader of the declared structure.
template <class S>
hgraph::Port<detail::WholeChild<S>> composite_port(hgraph::Wiring& wiring, const hgraph::Port<S>& port,
                                                 std::source_location where) {
    if constexpr (!detail::holds_abstract<S>) {
        return port;
    } else if constexpr (detail::plain_abstract<S>) {
        return whole_port(wiring, port, where);
    } else if constexpr (detail::null_or_schema<S>::value) {
        return ::hglrt::shared_node<detail::NullableWhole<schema_value_t<S>>>(
            wiring, field_port<0>(port), composite_port(wiring, field_port<1>(port), where));
    } else {
        if (port.stands_for_none()) {
            return never<detail::WholeChild<S>>(wiring);
        }
        if (!detail::is_whole(port.given())) {
            fail(codes::struct_unknown, "a connection has no whole value to give", where);
        }
        if constexpr (detail::bundle<S>) {
            return [&]<std::size_t... I>(std::index_sequence<I...>) {
                using Parts = hgraph::UnNamedTSB<hgraph::Field<detail::position_name<I>,
                    detail::WholePart<typename detail::field_of<I, S>::schema>>...>;
                auto parts = made<Parts>(wiring, composite_part(wiring, field_port<I>(port), where)...);
                return hgraph::wire<detail::CompositeValue<S, Parts>>(wiring, parts);
            }(std::make_index_sequence<detail::field_count<S>>{});
        } else if constexpr (detail::list_schema<S>::value) {
            using List = detail::list_schema<S>;
            using C = detail::WholePart<typename List::element>;
            if constexpr (List::growing) {
                auto parts = detail::live_positions<C>(wiring, port, [&](const auto& child) {
                    return composite_part(wiring, child, where);
                });
                return hgraph::wire<detail::CompositeValue<S, hgraph::TSL<C>>>(wiring, parts);
            } else {
                std::vector<hgraph::WiringPortRef> children;
                for (std::size_t i = 0; i < List::size; ++i) {
                    children.push_back(composite_part(wiring, element_port(port, static_cast<i64>(i)), where).erased());
                }
                using Parts = hgraph::TSL<C, List::size>;
                auto parts = detail::structural<Parts>(wiring, std::move(children));
                return hgraph::wire<detail::CompositeValue<S, Parts>>(wiring, parts);
            }
        } else {
            fail_uncoded("a whole dictionary with abstract entries is not written yet", where);
        }
    }
}

/// `composite_port` of a child of what the function takes (`WholePart`).
template <class S>
hgraph::Port<detail::WholePart<S>> composite_part(hgraph::Wiring& wiring, const hgraph::Port<S>& port,
                                                  std::source_location where) {
    if constexpr (detail::null_or_schema<S>::value && detail::holds_abstract<S>) {
        return made<detail::WholePart<S>>(wiring, field_port<0>(port),
                                          composite_port(wiring, field_port<1>(port), where));
    } else {
        return composite_port(wiring, port, where);
    }
}

namespace detail {
/// `CompareNullable` of two nullables of a plain abstract struct, each given as its
/// whole values and as whether it is held back: valid, and no null, with a V that
/// is not whole (LIFT-11). `S` is the form of the whole values.
template <class S, bool Equal, class Same>
struct CompareGiven {
    using comparison = CompareGiven<S, Equal, void>;
    using predicate = Same;
    using Held = hgraph::TS<hgraph::Bool>;
    static constexpr auto name = "hgl.compare_given";

    static void eval(hgraph::In<"lhs", S, hgraph::InputValidity::Unchecked> lhs,
                     hgraph::In<"rhs", S, hgraph::InputValidity::Unchecked> rhs,
                     hgraph::In<"lhs_held", Held, hgraph::InputValidity::Unchecked> lhs_held,
                     hgraph::In<"rhs_held", Held, hgraph::InputValidity::Unchecked> rhs_held,
                     hgraph::Out<hgraph::TS<hgraph::Bool>> out) {
        if ((lhs_held.valid() && lhs_held.value()) || (rhs_held.valid() && rhs_held.value())) {
            return;
        }
        CompareNullable<S, Equal, Same>::eval(std::move(lhs), std::move(rhs), std::move(out));
    }
};
} // namespace detail

/// `a == b` of two connections of `Shape?`, `Shape` a plain abstract struct (OPS-2,
/// TIME-9a.2): the values that the two were given, whole.
template <class S, bool Equal, class Same = void, class Form>
auto compare_given(hgraph::Wiring& wiring, const hgraph::Port<Form>& lhs, const hgraph::Port<Form>& rhs,
                   std::source_location where) {
    return ::hglrt::shared_node<detail::CompareGiven<S, Equal, Same>>(
        wiring, composite_port(wiring, lhs, where), composite_port(wiring, rhs, where),
        held_back_port(wiring, held_port(lhs), where), held_back_port(wiring, held_port(rhs), where));
}

/// MAP-2, SET-1: a dictionary within a position can gain a key without a
/// value tick on the list. Watch those changes while copying the split.
template <class V>
hgraph::WiringPortRef position_entries(hgraph::Wiring& wiring, const hgraph::WiringPortRef& list) {
    using List = hgraph::TSL<V>;
    if constexpr (key_ticks::KeyTicks<List>::any) {
        const auto moved = key_ticks::KeyTicks<List>::of(wiring, hgraph::Port<List>{wiring, list}).erased();
        return detail::index_positions(wiring, list, &moved);
    } else {
        return detail::index_positions(wiring, list, nullptr);
    }
}

/// MAP-6, MAP-10: restore list order from the children of a positional join.
hgraph::WiringPortRef position_list(hgraph::Wiring& wiring, const hgraph::WiringPortRef& children,
                                   const hgraph::WiringPortRef& positions);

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
            made.set_parts(std::move(given), &detail::PartPresent<hgraph::TSD<K, V>, hgraph::TS<K>>::wire);
        }
        return made;
    };
    // The node reads one part for each key held, so a part past them, for a
    // key written twice, only fills the input.
    parts.resize(N, parts.front());
    const auto whole = detail::structural<hgraph::TSL<V, N>>(wiring, std::move(parts));
    const configured<list<K>> named{std::move(held)};
    // TYPE-25.4: equal keys with parts can hold other values, and a node shared
    // between two such literals would publish those of the first.
    const auto wired = [&]<class Node>(std::type_identity<Node>,
                                       const auto&... inputs) -> hgraph::Port<hgraph::TSD<K, V>> {
        if constexpr (detail::holds_key_parts<K>) {
            return hgraph::Port<hgraph::TSD<K, V>>{wiring, detail::add<Node>(wiring, whole, named, inputs...)};
        } else {
            return hgraph::wire<Node>(wiring, whole, named, inputs...);
        }
    };
    if constexpr (key_ticks::KeyTicks<V>::any) {
        return with_given(wired(std::type_identity<detail::MadeDictionaryKeyed<K, V, N>>{},
                                key_ticks::KeyTicks<hgraph::TSL<V, N>>::of(wiring, whole)));
    } else {
        return with_given(wired(std::type_identity<detail::MadeDictionary<K, V, N>>{}));
    }
}

namespace detail {
template <class S, class Key>
std::optional<GivenSource> live_part(const hgraph::Port<S>& collection, const hgraph::Port<Key>& key);

/// IDX-6, TIME-10: use the ordinary reader's designation, including
/// changes of membership that have no value tick. Moving to another
/// present entry publishes true again, even for the same producer.
template <class V>
struct SelectedEntryPresent {
    static constexpr auto name = "hgl.selected_entry_present";

    static void eval(hgraph::In<"entry", hgraph::REF<V>, hgraph::InputValidity::Unchecked> entry,
                     hgraph::Out<hgraph::TS<hgraph::Bool>> out) {
        out.set(!designation(entry).is_empty());
    }
};

/// Only an existing position contributes fields to a read or a later write.
template <class V>
GivenSource present_source(hgraph::Wiring& wiring, const hgraph::WiringPortRef& present, const GivenSource& source) {
    const auto choice = key_ticks::watch_choice<V>(wiring, {present, std::nullopt}, nullptr, &source.source);
    return choose_given(wiring, hgraph::schema_descriptor<V>::ts_meta(), choice, std::nullopt, source);
}

/// TIME-9a.1: keep the reader's declared view and make the concrete
/// fields follow its actual reference, including a silent key's lifetime.
template <class V>
void follow_selected(hgraph::Port<V>& reader, const GivenSource& source) {
    auto& wiring = reader.checked_wiring();
    const auto present = hgraph::wire<SelectedEntryPresent<V>>(wiring, reader);
    reader.set_selected(present_source<V>(wiring, present.erased(), source));
}

/// A connection that `select` wires, selected from every one of the parts of
/// `collection` (TIME-9a.1). `live` gives the part that is selected as the
/// program runs, and wires what it needs only where the parts share a struct.
template <class V, class S, class Select, class Live>
hgraph::Port<V> selected_by(const hgraph::Port<S>& collection, const Select& select, const Live& live) {
    hgraph::Port<V> made = select();
    if constexpr (plain_abstract<V>) {
        SelectedStruct selected{hgraph::schema_descriptor<V>::ts_meta()};
        for (const auto& part : *collection.parts()) {
            selected.take(part.second);
        }
        if (!selected.common()) {
            made.set_facts({.none = selected.none()});
            return made;
        }
    }
    // A concrete container can itself have abstract children. Join each
    // child independently, even when the container has no derived type.
    if (auto source = live()) {
        follow_selected(made, *source);
    }
    return made;
}

/// The same at `key`, in the graph that `collection` is in.
template <class V, class S, class Key, class Select>
hgraph::Port<V> selected_from(const hgraph::Port<S>& collection, const hgraph::Port<Key>& key, const Select& select) {
    return selected_by<V>(collection, select, [&] { return live_part(collection, key); });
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

/// IDX-7, TIME-10: a fixed key or position can disappear when a write
/// withdraws. Sample its concrete fields only while the reader designates it.
template <class S, class K, class Select>
hgraph::Port<part_schema_t<S>> fixed_part(const hgraph::Port<S>& collection, const K& key, const Select& select) {
    using V = part_schema_t<S>;
    if (auto given = given_at(collection, key)) {
        // Literal dictionary keys exist from graph start. A made list
        // first acquires its positions when a declared child publishes.
        if (list_schema<S>::value || collection.facts()->lookup) {
            hgraph::Port<V> reader = select();
            follow_selected(reader, given->given());
            return reader;
        }
        return *given;
    }
    return select();
}
} // namespace detail

/// MAP-6, MAP-7, TIME-10: a selector can first designate a list whose
/// positions are all vacant. Wake the copy on that designation too, so the
/// positional map sees a resize on its own input even without a value tick.
/// A direct list already reports its own resizes.
template <class V>
hgraph::WiringPortRef map_list_split(hgraph::Wiring& wiring, const hgraph::WiringPortRef& source) {
    using List = hgraph::TSL<V>;
    const hgraph::Port<List> list{wiring, source};
    const auto* node = list.node();
    const auto* type = node ? node->builder.type().schema() : nullptr;
    if (!type || !type->output_schema || type->output_schema->kind != hgraph::TSTypeKind::REF) {
        return source;
    }
    const auto selected = hgraph::wire<detail::SelectedEntryPresent<List>>(wiring, list);
    std::vector<hgraph::Port<void>> ticks{{wiring, selected.erased()}};
    if constexpr (key_ticks::KeyTicks<List>::any) {
        ticks.push_back(key_ticks::KeyTicks<List>::of(wiring, list));
    }
    const auto moved = key_ticks::all_key_ticks(wiring, ticks).erased();
    return detail::copied_positions(wiring, source, &moved);
}

/// `xs[index]` in a graph of a growing list whose elements have a plain abstract
/// struct in them, as [`given_entry`]. `index` is null for a live one.
template <class V, class Key, class Select>
hgraph::Port<V> given_element(const hgraph::Port<hgraph::TSL<V>>& values, const hgraph::Port<Key>& selector,
                              const i64* index, IndexSource source, const Select& select) {
    const auto* parts = values.parts();
    if (parts == nullptr) {
        return detail::selected_of<V>(values, select);
    }
    if (index == nullptr || moves(source, *index)) {
        return values.facts()->open_parts ? select() : detail::selected_from<V>(values, selector, select);
    }
    return detail::fixed_part(values, *index, select);
}

/// `book[key]` in a graph of a dictionary whose entries have a plain abstract
/// struct in them (TIME-9a.1). `select` wires the entry that a key selects, and
/// `source` says what it selects from. `key` is null for one that moves.
template <class K, class V, class Key, class Select>
hgraph::Port<V> given_entry(const hgraph::Port<hgraph::TSD<K, V>>& book, const hgraph::Port<Key>& selector,
                            const std::type_identity_t<K>* key, IndexSource source, const Select& select) {
    const auto* parts = book.parts();
    if (parts == nullptr) {
        return detail::selected_of<V>(book, select);
    }
    if (key == nullptr || source == IndexSource::moving) {
        return book.facts()->open_parts ? select() : detail::selected_from<V>(book, selector, select);
    }
    return detail::fixed_part(book, *key, select);
}

namespace detail {

/// IDX-7: publish one replacement over the current input collection.
void write_entry(const hgraph::TSOutputView& target, const hgraph::TSInputView& book,
                 const hgraph::ValueView& key, const hgraph::ValueView& previous, const hgraph::TSInputView& part);
void write_position(const hgraph::TSOutputView& target, const hgraph::TSInputView& list,
                    std::optional<i64> index, std::optional<i64>& previous, const hgraph::TSInputView& part,
                    Caller site);

/// What names a part of `S` in a write whose selector is of `Key`: the value it
/// gives, or the key of a dictionary that goes by its parts (TYPE-25).
template <class S, class Key>
struct written_key {
    using type = schema_value_t<Key>;
};
template <class T, class By, class V, class Key>
struct written_key<hgraph::TSD<keyed<T, By>, V>, Key> {
    using type = keyed<T, By>;
};
template <class S, class Key>
using written_key_t = typename written_key<S, Key>::type;

/// The saved key is the only state. The value at the old key comes from
/// this cycle's input, including changes masked by the previous write.
template <class S, class Key>
struct IndexedWrite {
    using V = part_schema_t<S>;
    using K = written_key_t<S, Key>;
    using Saved = configured<std::optional<K>>;
    static constexpr auto name = "hgl.indexed_write";

    static void start(hgraph::State<Saved> saved, hgraph::Out<S> out) {
        saved.set(Saved{});
        if constexpr (!list_schema<S>::value) {
            keyed_detail::drop_left_keys(out.base());
        }
    }

    static void eval(hgraph::In<"original", S, hgraph::InputValidity::Unchecked> original,
                     hgraph::In<"key", Key, hgraph::InputValidity::Unchecked> key,
                     hgraph::In<"part", V, hgraph::InputValidity::Unchecked> part,
                     hgraph::Scalar<"site", Caller> site, hgraph::State<Saved> saved, hgraph::Out<S> out) {
        auto& previous = saved.modify().held;
        std::optional<K> current = whole<Key>::read(key);
        if constexpr (list_schema<S>::value) {
            if constexpr (!list_schema<S>::growing) {
                // IDX-7: "any index outside a `list<V, N>`" fails the write.
                if (current) {
                    current = static_cast<i64>(list_position(*current, list_schema<S>::size, site.value().where));
                }
            }
            write_position(out.base(), original.base(), current, previous, part.base(), site.value());
        } else {
            if (current) {
                check_selected_key(*current);
            }
            const auto wanted = current ? hgraph::Value{*current} : hgraph::Value{};
            const auto left = previous ? hgraph::Value{*previous} : hgraph::Value{};
            write_entry(out.base(), original.base(), wanted.view(), left.view(), part.base());
            previous = std::move(current);
        }
    }
};

/// SET-1: a change of keys anywhere inside either input can be silent.
template <class S, class Key>
struct KeyedWrite {
    using Write = IndexedWrite<S, Key>;
    static constexpr auto name = "hgl.keyed_write";

    static void start(hgraph::State<typename Write::Saved> saved, hgraph::Out<S> out) {
        Write::start(std::move(saved), std::move(out));
    }

    static void eval(hgraph::In<"original", S, hgraph::InputValidity::Unchecked> original,
                     hgraph::In<"key", Key, hgraph::InputValidity::Unchecked> key,
                     hgraph::In<"part", part_schema_t<S>, hgraph::InputValidity::Unchecked> part,
                     hgraph::In<"keys", hgraph::SIGNAL, hgraph::InputValidity::Unchecked>,
                     hgraph::Scalar<"site", Caller> site, hgraph::State<typename Write::Saved> saved,
                     hgraph::Out<S> out) {
        Write::eval(std::move(original), std::move(key), std::move(part), std::move(site), std::move(saved),
                    std::move(out));
    }
};

/// IDX-7: a moving write owns its position until another write masks
/// it. IDX-6: a live read selects it only when the read reaches it.
template <class S, class Key, bool Read>
struct ActiveWrite {
    using Flag = hgraph::TS<hgraph::Bool>;
    static constexpr auto name = Read ? "hgl.read_write" : "hgl.active_write";

    static void eval(hgraph::In<"original", S, hgraph::InputValidity::Unchecked> original,
                     hgraph::In<"key", Key, hgraph::InputValidity::Unchecked> key,
                     hgraph::In<"later", S, hgraph::InputValidity::Unchecked> later,
                     hgraph::In<"next", Key, hgraph::InputValidity::Unchecked> next,
                     hgraph::In<"prior", Flag, hgraph::InputValidity::Unchecked> prior,
                     hgraph::Scalar<"site", Caller> site, hgraph::Scalar<"next_site", Caller> next_site,
                     hgraph::Out<Flag> out) {
        using K = written_key_t<S, Key>;
        std::optional<K> current = whole<Key>::read(key);
        std::optional<K> other = whole<Key>::read(next);
        if constexpr (list_schema<S>::value) {
            current = write_index(current, original.base().data_view().indexed_child_count(), site.value());
            const auto count = later.base().data_view().indexed_child_count();
            other = Read ? read_index(other, count) : write_index(other, count, next_site.value());
        }
        const bool matches = Read ? current == other : current != other;
        const bool active = current && prior.valid() && prior.value() && matches;
        if (!out.valid() || out.value().template checked_as<hgraph::Bool>() != active) {
            out.set(active);
        }
    }
};

template <bool Read, class S, class Key>
hgraph::WiringPortRef active_write(const MovingPart& part, const hgraph::Port<S>& parent,
                                   const hgraph::Port<Key>& key, Caller next_site = {}) {
    auto& wiring = parent.checked_wiring();
    using Flag = hgraph::TS<hgraph::Bool>;
    const hgraph::Port<Flag> prior{wiring, part.active};
    return ::hglrt::shared_node<ActiveWrite<S, Key, Read>>(wiring, hgraph::Port<S>{wiring, part.parent},
                                                          hgraph::Port<Key>{wiring, part.key}, parent, key, prior,
                                                          part.site, next_site)
        .erased();
}

/// TIME-9a.1: carry the concrete fields through a live selection. A
/// subsequent member write can then replace just that input (EXPR-15).
template <class S, class Key>
std::optional<GivenSource> live_part(const hgraph::Port<S>& collection, const hgraph::Port<Key>& key) {
    auto& wiring = collection.checked_wiring();
    const auto& facts = collection.facts();
    std::optional<GivenSource> selected;
    for (const auto& [name, part] : *facts->parts) {
        if (!name.has_value()) {
            continue;
        }
        const auto& position = name.view().template checked_as<schema_value_t<Key>>();
        if (!facts->lookup) {
            select_part(collection, key, position, given_part(*facts, part), selected);
        } else if (auto child = given_at_key(wiring, facts, name.view())) {
            select_part(collection, key, position, *child, selected);
        }
    }
    if (facts->moving_parts) {
        const auto* schema = hgraph::schema_descriptor<part_schema_t<S>>::ts_meta();
        for (const auto& part : facts->moving_parts(wiring, facts->reach)) {
            const auto here = active_write<true>(part, collection, key);
            const auto choice = key_ticks::watch_choice<part_schema_t<S>>(
                wiring, {here, std::nullopt}, selected ? &selected->source : nullptr, &part.value.source);
            selected = choose_given(wiring, schema, choice, selected, part.value);
        }
    }
    return selected;
}

/// TIME-9a.1: parts enumerate every source for a moving read. For a fixed
/// read, resolve the previous writes to that key in order, then use the
/// current selector to follow either the original or the replacement.
template <class S, class Key>
void written_parts(hgraph::Port<S>& made, const hgraph::Port<S>& original, const hgraph::Port<Key>& selector,
                   const schema_value_t<Key>* key, IndexSource source, const hgraph::Port<part_schema_t<S>>& part,
                   Caller site) {
    using V = part_schema_t<S>;
    using K = schema_value_t<Key>;
    bool moving = key == nullptr || source == IndexSource::moving;
    if constexpr (list_schema<S>::value) {
        moving = moving || moves(source, *key);
    }
    GivenParts parts;
    if (const auto* old = original.parts()) {
        for (const auto& [name, given] : *old) {
            if (!moving && name.has_value() && name.view().template checked_as<K>() == *key) {
                continue;
            }
            parts.emplace_back(name.has_value() ? hgraph::Value{name.view()} : hgraph::Value{},
                               original.part(given).given());
        }
    }
    parts.emplace_back(moving ? hgraph::Value{} : hgraph::Value{*key}, part.given());
    GivenFacts facts;
    facts.parts = std::make_shared<const GivenParts>(std::move(parts));
    facts.open_parts = original.parts() == nullptr ? !original.stands_for_none() : original.facts()->open_parts;
    const auto fixed = moving ? std::optional<K>{} : std::optional<K>{*key};
    facts.candidates = [fixed, old = original.facts(), value = part.given()](
                           const hgraph::ValueView& name, std::vector<GivenSource>& into) {
        const bool replaces = fixed && name.valid() && name.template checked_as<K>() == *fixed;
        // IDX-7: only a fixed replacement rules out an unknown prior source.
        if (!replaces && !part_candidates(old, name, into)) {
            return false;
        }
        if (!fixed || replaces) {
            into.push_back(value);
        }
        return true;
    };
    facts.moving_parts = [moving, old = original.given(), value = part.given(), index = selector.erased(),
                          result = made.erased(), site](hgraph::Wiring& wiring, const Reach& reach) {
        std::vector<MovingPart> writes;
        if (const auto prior = reached(old.facts, reach); prior && prior->moving_parts) {
            writes = prior->moving_parts(wiring, prior->reach);
        }
        const hgraph::Port<S> parent{wiring, reach ? reach(old.source) : old.source};
        const hgraph::Port<Key> key{wiring, reach ? reach(index) : index};
        for (auto& write : writes) {
            write.active = active_write<false>(write, parent, key, site);
        }
        if (moving) {
            const auto incoming = reach ? GivenSource{reach(value.source), reached(value.facts, reach)} : value;
            writes.push_back({parent.erased(), key.erased(), {}, incoming, site});
            // A later extension cannot turn an absent write into the
            // producer of a gap. Start with this write's own membership.
            writes.back().active = PartPresent<S, Key>::wire(wiring, reach ? reach(result) : result,
                                                              hgraph::ValueView{}, &writes.back());
        }
        return writes;
    };
    facts.present = &PartPresent<S, Key>::wire;
    facts.lookup = [fixed, open = facts.open_parts, old = original.given(), value = part.given(),
                    index = selector.erased(), site](hgraph::Wiring& wiring, const hgraph::ValueView& name,
                                                     const Reach& reach) -> std::optional<GivenSource> {
        const K wanted = name.template checked_as<K>();
        const auto incoming = [&] {
            return reach ? GivenSource{reach(value.source), reached(value.facts, reach)} : value;
        };
        if (fixed && *fixed == wanted) {
            return incoming();
        }
        auto prior = given_at_key(wiring, reached(old.facts, reach), name);
        if constexpr (list_schema<S>::value) {
            // IDX-7: only positions already present in the input survive
            // an extension. A gap has no concrete fields, even when an
            // earlier write to this index has a partially valid subtype.
            if (prior) {
                const auto present = PartPresent<S, Key>::wire(wiring, reach ? reach(old.source) : old.source,
                                                               name, nullptr);
                prior = present_source<V>(wiring, present, *prior);
            }
        }
        if (fixed || (!prior && open)) {
            return prior;
        }
        const hgraph::Port<S> parent{wiring, reach ? reach(old.source) : old.source};
        const hgraph::Port<Key> key_port{wiring, reach ? reach(index) : index};
        const auto here =
            ::hglrt::shared_node<SelectsPart<S, Key, true>>(wiring, parent, key_port, configured<K>{wanted}, site);
        const auto next = incoming();
        const auto choice = key_ticks::watch_choice<V>(wiring, {here.erased(), std::nullopt},
                                                      prior ? &prior->source : nullptr, &next.source);
        return choose_given(wiring, hgraph::schema_descriptor<V>::ts_meta(), choice, prior, next);
    };
    made.set_facts(std::move(facts));
}

} // namespace detail

namespace detail {
/// GEN-21g.5: the null mark of a `V?` with a part of its V written. It is valid
/// while the original holds a null and the new V, `held`, has no value: under a
/// null no other child has one, so a valid value written takes the null away.
template <class S>
struct KeptNull {
    static constexpr auto name = "hgl.kept_null";

    static void eval(hgraph::In<"null", hgraph::TS<hgraph::Bool>, hgraph::InputValidity::Unchecked> null,
                     hgraph::In<"held", S, hgraph::InputValidity::Unchecked> held,
                     hgraph::Out<hgraph::TS<hgraph::Bool>> out) {
        if (null.valid() && !fn_valid(held)) {
            // TYPE-16: a null published again is a tick.
            if (!out.valid() || fn_modified(null)) {
                out.set(true);
            }
        } else if (out.valid()) {
            fn_invalidate(out);
        }
    }
};
} // namespace detail

/// GEN-21c.7, IDX-7: `whole`, a connection of a `V?` with parts, with its V from
/// `held`, which is the V of `whole` with a part written. Each child of `held` is
/// its own connection, and no cycle reads the null.
template <class S>
hgraph::Port<S> replaced_held(const hgraph::Port<S>& whole,
                              const hgraph::Port<typename detail::null_or_schema<S>::held>& held) {
    using Held = typename detail::null_or_schema<S>::held;
    auto& wiring = whole.checked_wiring();
    const hgraph::Port<hgraph::TS<hgraph::Bool>> mark =
        ::hglrt::shared_node<detail::KeptNull<Held>>(wiring, field_port<0>(whole), held);
    return made<S>(wiring, mark, held);
}

/// EXPR-15, IDX-7: the new binding, leaving earlier aliases untouched.
template <class S, class Key>
hgraph::Port<S> replaced_index(const hgraph::Port<S>& original, const hgraph::Port<Key>& key,
                               const schema_value_t<Key>* ordinary, IndexSource source,
                               const hgraph::Port<detail::part_schema_t<S>>& part,
                               std::source_location where = std::source_location::current()) {
    auto& wiring = original.checked_wiring();
    using V = detail::part_schema_t<S>;
    auto made = [&] {
        if constexpr (key_ticks::KeyTicks<S>::any) {
            std::vector<hgraph::Port<void>> keys{key_ticks::KeyTicks<S>::of(wiring, original)};
            if constexpr (key_ticks::KeyTicks<V>::any) {
                keys.push_back(key_ticks::KeyTicks<V>::of(wiring, part));
            }
            return hgraph::wire<detail::KeyedWrite<S, Key>>(wiring, original, key, part,
                                                            key_ticks::all_key_ticks(wiring, keys), Caller{where})
                .template as<S>();
        } else {
            return hgraph::wire<detail::IndexedWrite<S, Key>>(wiring, original, key, part, Caller{where})
                .template as<S>();
        }
    }();
    if constexpr (detail::holds_abstract<S>) {
        detail::written_parts(made, original, key, ordinary, source, part, Caller{where});
    }
    return made;
}

/// GEN-21e.2, TIME-10: read a bracket selection, including a parent of a nested write.
template <class Reader, class S, class Key>
hgraph::Port<detail::part_schema_t<S>> indexed_child(const hgraph::Port<S>& original, const hgraph::Port<Key>& key,
                                                   const schema_value_t<Key>* ordinary, IndexSource source) {
    const auto read = [&] {
        return ::hglrt::shared_node<Reader>(original.checked_wiring(), original, key)
            .template as<detail::part_schema_t<S>>();
    };
    if constexpr (!detail::holds_abstract<S>) {
        return read();
    } else if constexpr (detail::list_schema<S>::value) {
        return given_element(original, key, ordinary, source, read);
    } else {
        return given_entry(original, key, ordinary, source, read);
    }
}

} // namespace hglrt

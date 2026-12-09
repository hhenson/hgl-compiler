// The temporal form of a list (TYPE-9, TYPE-10): what the generated code
// calls to read one, to read and wire a child of one, to
// publish to one, and to read what one published in a cycle as HGL's delta
// (TYPE-16, TIME-1, TIME-7, TIME-9; core's END-3, END-7, END-8).
//
// A growing `list<V>` is hgraph's `TSL<S>`, of the size `unbounded_tsl_size`,
// a child for each position, S the temporal form of V; a `list<V, N>` is
// `TSL<S, N>`. A `list<V, 0>` is hgraph's `TSL<S, 0>`, which hgraph's
// registry refuses as a runtime schema (a fixed `TSL` must have a positive
// size): it is written as the growing list that holds no position, with the
// fixed list's empty value and delta (hgl-compiler#829, below). A tuple's
// form is structs.h's.
//
// hgraph's `TSL` gives what TIME-7, TIME-9 and TYPE-16 say of a list,
// and this library builds on it with no adaptation: an empty list published
// first, or a delta that names no change published to a list that is not
// valid, makes it valid and ticks; an empty list given to a valid empty one,
// a resize to the size it has, and the removal of a position that holds no
// value are no tick; a list whose every position lost its value is not
// valid; an invalidation empties a growing list; and its delta names each
// position updated, each that lost its value (the tail a shrink drops among
// them), and the new size where it moved (hgraph issues 1822 and 1827, fixed
// in 0.9.12 and 0.9.13).
//
// A list's value is `schema_value<S>`, an `hglrt::list` or a `std::array`;
// it is read whole through `whole<S>`, published through `publisher<S>`, and
// read as its delta through `endpoint_read<S>` (endpoints.h), and each of its
// elements through the element's own form's (TYPE-9): a scalar's or a
// nullable's (endpoints.h), a list's (here), a struct's or a tuple's
// (structs.h).
#pragma once

#include <hglrt/checked.h>
#include <hglrt/endpoints.h>
#include <hglrt/failure.h>
#include <hglrt/values.h>
#include <hglrt/windows.h>

#include <hgraph/types/generated.h>

#include <array>
#include <cstddef>
#include <format>
#include <limits>
#include <optional>
#include <source_location>
#include <string>
#include <type_traits>
#include <utility>

namespace hgraph {

/// hgraph's `TSL` of a fixed size requires a positive extent
/// (`validate_tsl_size`), so a zero-size fixed list has no runtime schema of
/// its own. The target writes `TSL<C, 0>` for one, a C++ type that keeps the
/// zero extent in its identity (TYPE-10), and hgraph sees it as the growing
/// list that holds no position: the one shape hgraph has for an empty list
/// (hgl-compiler#829). The list forms below give it the fixed list's value
/// and delta.
template <class C>
struct schema_descriptor<TSL<C, 0>> {
    [[nodiscard]] static constexpr bool is_concrete() noexcept
    {
        return schema_descriptor<C>::is_concrete();
    }

    [[nodiscard]] static const TSValueTypeMetaData* ts_meta()
    {
        if constexpr (is_concrete())
        {
            return TypeRegistry::instance().tsl(schema_descriptor<C>::ts_meta());
        }
        else
        {
            return nullptr;
        }
    }
};

} // namespace hgraph

namespace hglrt {

// ---- The shapes of the forms ------------------------------------------------

namespace detail {

/// What a list's schema `S` is: its element's schema, whether it grows, and
/// a fixed list's size.
template <class S>
struct list_schema : std::false_type {};
template <class C, auto N>
struct list_schema<hgraph::TSL<C, N>> : std::true_type {
    static_assert(std::is_integral_v<decltype(N)>, "hglrt: a list's size is a number");
    using element = C;
    /// TYPE-10: "`list<T>` denotes a growing shape", hgraph's `TSL` of
    /// `unbounded_tsl_size`.
    static constexpr bool growing = static_cast<std::size_t>(N) == hgraph::unbounded_tsl_size;
    static constexpr std::size_t size = growing ? 0 : static_cast<std::size_t>(N);
};

} // namespace detail

/// A growing list's value is an `hglrt::list` of its element's, and a fixed
/// one's a `std::array` (TYPE-10): a fixed list of size zero's the empty one.
template <class C, auto N>
struct schema_value<hgraph::TSL<C, N>> {
    using type =
        std::conditional_t<detail::list_schema<hgraph::TSL<C, N>>::growing, list<schema_value_t<C>>,
                           std::array<schema_value_t<C>, detail::list_schema<hgraph::TSL<C, N>>::size>>;
};

// ---- Children (TIME-1, TIME-9) --------------------------------------------

/// `values[index]`, the child at `index` of the temporal list `values`, a
/// view or a child of one (TIME-1, TIME-9): an endpoint whether or not it is
/// valid. A position past a growing list's end is a child that is not valid,
/// as one between its positions that holds no value is (TYPE-16). Negative
/// indices count from the end (EXPR-7). An index before the first position,
/// or at or past a fixed list's size, fails with `value.index_out_of_range`
/// (EXPR-3).
template <class E>
    requires detail::list_schema<schema_of<E>>::value
auto child(const E& values, i64 index, std::source_location where = std::source_location::current()) {
    using Shape = detail::list_schema<schema_of<E>>;
    using View = std::remove_cvref_t<decltype(std::declval<const detail::viewed_t<E>&>()[std::size_t{}])>;
    const std::size_t held = detail::present(values) ? detail::viewed(values).size() : 0;
    const auto position = !Shape::growing || index < 0
                              ? detail::list_position(index, Shape::growing ? held : Shape::size, where)
                              : static_cast<std::uint64_t>(index);
    if (position >= held) {
        return Child<View>{};
    }
    return Child<View>{detail::viewed(values)[static_cast<std::size_t>(position)]};
}

// ---- Reading whole (TIME-1, FN-12) -----------------------------------------

namespace detail {

/// What a position of a growing list of `V` that holds no value reads as in
/// the whole list (TIME-1's table): NaN for an `f64`, null for a `V?`, and
/// none for any other.
template <class V>
std::optional<V> hole() {
    if constexpr (std::is_same_v<V, f64>) {
        return std::numeric_limits<f64>::quiet_NaN();
    } else if constexpr (is_optional<V>::value) {
        return V{};
    } else {
        return std::nullopt;
    }
}

/// The value of the child `child`, of the schema `C`, in a whole fixed list:
/// null for an optional child that is not valid, and otherwise its
/// own whole read.
template <class C, class V>
std::optional<schema_value_t<C>> part(const V& child) {
    if constexpr (nullable_schema<C>::value) {
        if (!child.valid()) {
            return schema_value_t<C>{};
        }
    }
    return whole<C>::read(child);
}

} // namespace detail

template <class C, auto N>
struct whole<hgraph::TSL<C, N>> {
    using Shape = detail::list_schema<hgraph::TSL<C, N>>;
    using V = schema_value_t<C>;

    template <class E>
    static std::optional<schema_value_t<hgraph::TSL<C, N>>> read(const E& endpoint) {
        if constexpr (Shape::growing) {
            if (!endpoint.valid()) {
                return std::nullopt;
            }
            const auto& view = detail::viewed(endpoint);
            list<V> out;
            out.reserve(view.size());
            for (std::size_t index = 0; index < view.size(); ++index) {
                const auto element = view[index];
                std::optional<V> read = element.valid() ? whole<C>::read(element) : detail::hole<V>();
                if (!read.has_value()) {
                    return std::nullopt;
                }
                out.push_back(std::move(*read));
            }
            return out;
        } else {
            if (!endpoint_read<hgraph::TSL<C, N>>::all_valid(endpoint)) {
                return std::nullopt;
            }
            const auto& view = detail::viewed(endpoint);
            std::array<V, Shape::size> out{};
            for (std::size_t index = 0; index < Shape::size; ++index) {
                std::optional<V> read = detail::part<C>(view[index]);
                if (!read.has_value()) {
                    return std::nullopt;
                }
                out[index] = std::move(*read);
            }
            return out;
        }
    }
};

namespace detail {
/// ERR-14: a child read identifies the child in its failure message.
template <class E>
constexpr const char* checked_read_message() {
    if constexpr (is_child<E>::value) {
        return "the child read has no complete value";
    }
    return "a value read whole that may not be read whole there";
}
} // namespace detail

/// The value of the endpoint `endpoint` read whole where the read is checked
/// when it runs (TIME-1, ERR-14): a read of a temporal input in a hook, of a
/// child named at an index known only then, and what a lifted helper is
/// given (FN-12). One that may not be read whole fails with
/// `value.unset_read`.
template <class E>
schema_value_t<schema_of<E>> checked_whole(const E& endpoint,
                                           std::source_location where = std::source_location::current()) {
    std::optional<schema_value_t<schema_of<E>>> read = whole<schema_of<E>>::read(endpoint);
    if (!read.has_value()) {
        unset_read(detail::checked_read_message<E>(), where);
    }
    return std::move(*read);
}

/// The same read where its place takes `result<T, error>` (ERR-14): `ok` of
/// the value, or `err` of an `error` whose code is `value.unset_read`.
template <class E>
result<schema_value_t<schema_of<E>>> checked_whole_result(const E& endpoint) {
    std::optional<schema_value_t<schema_of<E>>> read = whole<schema_of<E>>::read(endpoint);
    if (!read.has_value()) {
        return detail::unset_result(detail::checked_read_message<E>());
    }
    return std::move(*read);
}

// ---- Validity and deltas (TIME-9, TYPE-16; core's END-3, END-7) ------------

/// A temporal list. `valid` is hgraph's own, as TIME-9 has it: "`valid` of a
/// collection is true where any element ... is valid", and "A published empty
/// list ... is valid".
template <class C, auto N>
struct endpoint_read<hgraph::TSL<C, N>> {
    using Shape = detail::list_schema<hgraph::TSL<C, N>>;
    using delta_type = list_delta<schema_value_t<hgraph::TSL<C, N>>, typename endpoint_read<C>::delta_type>;

    /// END-7, TIME-9: "`all_valid` is true where every one is, by its own
    /// `valid`, one level deep, an optional child aside ... It is true of a
    /// valid empty collection. `all_valid` of a collection that is not valid
    /// is false."
    template <class E>
    static bool all_valid(const E& endpoint) {
        if (!endpoint.valid()) {
            return false;
        }
        if constexpr (detail::nullable_schema<C>::value) {
            return true;
        } else {
            const auto& view = detail::viewed(endpoint);
            for (std::size_t index = 0; index < view.size(); ++index) {
                if (!view[index].valid()) {
                    return false;
                }
            }
            return true;
        }
    }

    /// END-3, TYPE-16: "`updated`, each changed position with its delta;
    /// `removed`, the positions that lost their value ... and
    /// `size_modified`, set only when the size moves up or down, to the new
    /// size ... The delta read gives the new size where it moves, never a
    /// negative one, and on a shrink names the tail positions it drops in
    /// `removed`": hgraph's own delta of a `TSL`, each position's delta read
    /// as its form reads one.
    template <class E>
    static delta_type delta(const E& endpoint) {
        const auto& view = detail::viewed(endpoint);
        delta_type change;
        for (const auto& [index, element] : view.modified_items()) {
            static_cast<void>(element);
            const auto child = view[index];
            // TYPE-11: a window can tick with no arrival.
            if (has_delta(child)) {
                change.updated.emplace(static_cast<i64>(index), endpoint_read<C>::delta(child));
            }
        }
        for (const std::size_t index : view.removed_positions()) {
            change.removed.insert(static_cast<i64>(index));
        }
        if constexpr (Shape::growing) {
            if (const std::optional<std::size_t> size = view.size_modified(); size.has_value()) {
                change.size_modified = static_cast<i64>(*size);
            }
        }
        return change;
    }
};

// ---- Publishing (TIME-7, TYPE-16) ------------------------------------------

namespace detail {

/// END-4: a child of an output loses its value.
template <class O>
void invalidated(const O& child) {
    if constexpr (window_view<O>) {
        // TYPE-11, END-4: reusing a position starts with no held samples.
        window_invalidate(child);
    } else {
        static_cast<void>(child.begin_mutation(child.evaluation_time()).invalidate());
    }
}

/// Fails publication when a delta tries to resize a fixed list (TYPE-16).
/// The catalogue assigns no code to this size change.
[[noreturn]] void refused_delta(std::string message, std::source_location where);

} // namespace detail

template <class C, auto N>
struct publisher<hgraph::TSL<C, N>> {
    using Shape = detail::list_schema<hgraph::TSL<C, N>>;
    using L = schema_value_t<hgraph::TSL<C, N>>;

    /// TIME-7: "A collection published whole is published as its change from
    /// what the result holds. Each ... position of a list that it gives is
    /// published, the same value again included, as an equal scalar is ... a
    /// position that it leaves out is removed. Where that leaves nothing to
    /// publish ... an empty list ... given to a valid empty one, the value is
    /// unchanged, and it is no tick. Where a `list<V>` ... is not valid, an
    /// empty one given whole makes it valid, and ticks": a growing list is
    /// given the size of the value, and each position its element.
    template <class O>
    static void whole(const O& out, const L& value, std::source_location where) {
        if constexpr (Shape::growing) {
            out.resize(value.size());
        }
        for (std::size_t index = 0; index < value.size(); ++index) {
            publish_part(out[index], value[index], where);
        }
    }

    /// TIME-7: "a `delta<T>` (TYPE-16), published as that change". TYPE-16:
    /// "A delta written with a smaller `size_modified` and no `removed`
    /// shrinks the list. A negative `size_modified` written reduces the list
    /// by that count ... a count more than the list holds leaves it empty,
    /// which is no failure. An `updated` entry written at the position after a
    /// `list<V>`'s last, with no `size_modified`, extends the list to hold it.
    /// One written further past it extends the list as well, and the positions
    /// between hold no value and are not valid ... A `list<V, N>` keeps its
    /// bounds: ... one in a delta made as the program runs fails the write
    /// that publishes it, as an index outside a list does (EXPR-3). An
    /// `updated` entry at or past the size that a `size_modified` written in
    /// the same delta gives contradicts it: ... the write that publishes it
    /// fails ... [A `removed` that names] a position of a list that holds no
    /// value, never set or already removed [is ignored]". A delta that names
    /// no change gives a growing list the size it has, which makes one that is
    /// not valid valid and empty, and ticks, and is no tick of a valid one
    /// (TIME-7); a fixed list's sets no child, and is never a tick.
    template <class O>
    static void change(const O& out, const typename endpoint_read<hgraph::TSL<C, N>>::delta_type& delta,
                       std::source_location where) {
        // TYPE-16: positions in updated and removed are absolute.
        for (const auto& [index, element] : delta.updated) {
            static_cast<void>(element);
            if (index < 0) {
                detail::check_absolute_index(index, out.size(), where);
            }
        }
        for (const i64 index : delta.removed) {
            if (index < 0) {
                detail::check_absolute_index(index, out.size(), where);
            }
        }
        std::size_t size = 0;
        if constexpr (Shape::growing) {
            // The size the list holds: a list whose every position lost its
            // value keeps its positions, not valid (TYPE-16), and one
            // invalidated holds none, as hgraph empties it (END-4).
            size = detail::list_size_after(out.size(), delta);
            if (delta.size_modified.has_value() && !delta.updated.empty() &&
                static_cast<std::uint64_t>(delta.updated.rbegin()->first) >= size) {
                // TYPE-16: an update outside the new size is a position failure.
                fail(codes::index_out_of_range,
                     std::format("the delta updates the position {} and gives the list a size of {}",
                                 delta.updated.rbegin()->first, size),
                     where);
            }
            out.resize(size);
        } else {
            size = Shape::size;
            for (const auto& [index, element] : delta.updated) {
                static_cast<void>(element);
                detail::check_absolute_index(index, size, where);
            }
            for (const i64 index : delta.removed) {
                detail::check_absolute_index(index, size, where);
            }
            if (delta.size_modified.has_value()) {
                const i64 written = *delta.size_modified;
                const bool kept = written >= 0 && static_cast<std::uint64_t>(written) == size;
                if (!kept) {
                    detail::refused_delta(
                        std::format("a list of {} keeps its size, which the delta moves", size), where);
                }
            }
        }
        for (const i64 index : delta.removed) {
            if (static_cast<std::uint64_t>(index) < size) {
                detail::invalidated(out[static_cast<std::size_t>(index)]);
            }
        }
        for (const auto& [index, element] : delta.updated) {
            change_part(out[static_cast<std::size_t>(index)], element, where);
        }
    }

  private:
    template <class P, class V>
    static void publish_part(const P& part, const V& value, std::source_location where) {
        publisher<C>::whole(part, value, where);
    }
    template <class P, class D>
    static void change_part(const P& part, const D& delta, std::source_location where) {
        publisher<C>::change(part, delta, where);
    }
};

/// A fixed list of size zero (TYPE-10). hgraph has no fixed `TSL` of size
/// zero (`ts_meta` above), so the list is the growing one that holds no
/// position, and its empty publication is hgraph's: it makes a list that is
/// not valid valid and ticks, and is no tick of a valid one (TIME-7, TST-9:
/// "empty values are present publications"). It still keeps the fixed list's
/// bounds: a delta that names a position, or moves the size, fails its
/// publication (TYPE-16, EXPR-3).
template <class C>
struct publisher<hgraph::TSL<C, 0>> {
    using L = std::array<schema_value_t<C>, 0>;

    template <class O>
    static void whole(const O& out, const L& value, std::source_location where) {
        static_cast<void>(value);
        publisher<hgraph::TSL<C>>::whole(out, list<schema_value_t<C>>{}, where);
    }

    template <class O>
    static void change(const O& out, const typename endpoint_read<hgraph::TSL<C, 0>>::delta_type& delta,
                       std::source_location where) {
        for (const auto& [index, element] : delta.updated) {
            static_cast<void>(element);
            detail::check_absolute_index(index, 0, where);
        }
        for (const i64 index : delta.removed) {
            detail::check_absolute_index(index, 0, where);
        }
        if (delta.size_modified.has_value()) {
            const i64 written = *delta.size_modified;
            if (written != 0) {
                detail::refused_delta(
                    std::format("a list of 0 keeps its size, which the delta moves to {}", written),
                    where);
            }
        }
        publisher<hgraph::TSL<C>>::change(out, typename endpoint_read<hgraph::TSL<C>>::delta_type{}, where);
    }
};

/// `return value` or `out = value` to the list output `out` (TIME-7): a
/// complete value of the result's type T, published whole, or a `delta<T>`,
/// published as that change, each as the output's form publishes
/// (`publisher`). A struct's and a tuple's `publish` is structs.h's.
template <class O, class V>
    requires detail::list_schema<schema_of<O>>::value
void publish(const O& out, const V& value, std::source_location where = std::source_location::current()) {
    publish_as_form(out, value, where);
}

// ---- Wiring a child (TIME-1, TIME-9) ---------------------------------------

/// The node that designates position `index` of a growing list, for a
/// connection of it in a graph (`element_port`): its result is a reference
/// to the position where the list holds it, and the empty reference where
/// it does not, published again only where that changes. A reader of it
/// observes the position as an ordinary reader does (TIME-1: "A child of a
/// collection ... is an endpoint whether or not it is valid"), and is not
/// valid while the list does not reach it. It is hgraph's own form of a
/// position of a growing list (its standard library's
/// `getitem_tsl_by_index`): the list active, so that a position bound again
/// is designated again.
template <class C>
struct GrowingElement {
    static constexpr auto name = "hgl.list_element";

    static void eval(hgraph::In<"values", hgraph::TSL<C>, hgraph::InputValidity::Unchecked> values,
                     hgraph::Scalar<"index", i64> index, hgraph::Out<hgraph::REF<C>> out) {
        const auto position = static_cast<std::size_t>(index.value());
        const hgraph::TSLInputView& list = values;
        hgraph::TimeSeriesReference reference = hgraph::TimeSeriesReference::empty();
        if (position < list.size()) {
            reference = list.at(position).reference();
        }
        if (out.valid() && out.value().template checked_as<hgraph::TimeSeriesReference>() == reference) {
            return;
        }
        out.set(reference);
    }
};

/// The node that designates the element of a fixed list that a live index
/// selects, for a connection of it in a graph (`element_port` of a port):
/// its result is a reference to the position the index names, published
/// again only where that changes, so that a reader of it moves to another
/// child as the index ticks, and is not valid where the index is not
/// (TIME-10, TIME-1: "A child of a collection ... is an endpoint whether
/// or not it is valid"). A fixed list has every position it will have: an
/// index below zero counts from the end, and one outside the list fails the
/// read in that cycle with `value.index_out_of_range` (EXPR-3, EXPR-7). The
/// index's input validity is unchecked and read as the evaluation itself
/// has it, so that a tick to an index that is not valid publishes the
/// empty designation, which hgraph's own scheduling of a checked input
/// would not.
template <class C, auto N>
struct FixedElement {
    static constexpr auto name = "hgl.list_element";

    static void eval(hgraph::In<"values", hgraph::TSL<C, N>, hgraph::InputValidity::Unchecked> values,
                     hgraph::In<"index", hgraph::TS<i64>, hgraph::InputValidity::Unchecked> index,
                     hgraph::Out<hgraph::REF<C>> out) {
        hgraph::TimeSeriesReference reference = hgraph::TimeSeriesReference::empty();
        if (index.valid()) {
            const auto position = detail::list_position(index.value(), static_cast<std::size_t>(N),
                                                        std::source_location::current());
            const hgraph::TSLInputView& list = values;
            reference = list.at(position).reference();
        }
        if (out.valid() && out.value().template checked_as<hgraph::TimeSeriesReference>() == reference) {
            return;
        }
        out.set(reference);
    }
};

/// The connection of the element `index` of the temporal list `values`, a
/// connection of a graph: `pair[0]` (TIME-9: "a child of one, `parts[1]`").
/// Of a fixed list, and of a list made of connections, it is the projection
/// hgraph's own `tsl_element` makes, of any source a port is, written here
/// so that generated code needs no more of hgraph's wiring than
/// `generated.h` gives. A growing list that a node publishes has no
/// position when the graph is wired, which hgraph's edge into it refuses:
/// its element is designated by a node of its own (`GrowingElement`), and a
/// reader of it is bound through that reference, as hgraph binds a reader of
/// a `REF`. A fixed list's negative index counts from the end (EXPR-7).
/// This overload takes an absolute position for a growing list, whose
/// relative subscripts are wired through `select_element`.
template <class C, auto N>
hgraph::Port<C> element_port(const hgraph::Port<hgraph::TSL<C, N>>& values, i64 index,
                             std::source_location where = std::source_location::current()) {
    using Shape = detail::list_schema<hgraph::TSL<C, N>>;
    if constexpr (Shape::growing) {
        if (index < 0) {
            detail::check_absolute_index(index, 0, where);
        }
    }
    const auto position = Shape::growing ? static_cast<std::size_t>(index)
                                         : detail::list_position(index, Shape::size, where);
    const hgraph::WiringPortRef list = values.erased();
    if constexpr (Shape::growing) {
        switch (list.source_kind()) {
        case hgraph::WiringPortRef::SourceKind::Peered:
        case hgraph::WiringPortRef::SourceKind::Boundary:
        case hgraph::WiringPortRef::SourceKind::Delayed:
            return hgraph::wire<GrowingElement<C>>(values.checked_wiring(), values, index).template as<C>();
        default:
            break;
        }
    }
    const hgraph::TSValueTypeMetaData* schema = hgraph::schema_descriptor<C>::ts_meta();
    return hgraph::Port<C>{
        values.wiring(),
        detail::projected_child(list, position, schema, "a child of a connection that is not bound")};
}

/// The connection of the element of a fixed temporal list `values` that the
/// live `index` selects, `items[idx]` (EXPR-7: "Structural projection
/// selects a child connection", "Brackets read an element of a list ... by
/// an `i64` index"): a node of its own (`FixedElement`) designates it,
/// whatever the list's source, as a reader bound to a fixed position cannot
/// follow an index that moves. Its result is the child's connection, which
/// a reader observes and follows as the index ticks (TIME-10).
template <class C, auto N>
    requires(!detail::list_schema<hgraph::TSL<C, N>>::growing)
hgraph::Port<C> element_port(const hgraph::Port<hgraph::TSL<C, N>>& values,
                             const hgraph::Port<hgraph::TS<i64>>& index) {
    return hgraph::wire<FixedElement<C, N>>(values.checked_wiring(), values, index).template as<C>();
}

} // namespace hglrt

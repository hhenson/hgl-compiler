// The temporal form of a nullable set, dictionary or growing list, `set<T>?`,
// `dict<K, V>?` and `list<T>?` (TYPE-9, TYPE-14, TIME-9): `NullOr<S>`, S the
// collection's own form. A mark says that a null is held, and `held` is the
// collection, whose members, entries and positions are the endpoints that they
// are where it is not nullable.
//
// The mark is valid while a null is held, and at no other time. A null clears
// `held` first, with the size and the keys that a collection with no value
// keeps, and then sets the mark, again at each null (ERR-15). A value or a
// delta is published to `held` by the collection's own form, and clears the
// mark once `held` is valid.
//
// A nullable of a scalar, a struct or a tuple is one endpoint (nullables.h,
// structs.h).
#pragma once

#include <hglrt/checked.h>
#include <hglrt/collections.h>
#include <hglrt/endpoints.h>
#include <hglrt/keyed.h>
#include <hglrt/list_endpoints.h>
#include <hglrt/nullables.h>
#include <hglrt/structs.h>
#include <hglrt/traces.h>
#include <hglrt/values.h>

#include <hgraph/types/generated.h>

#include <optional>
#include <source_location>
#include <type_traits>
#include <utility>
#include <variant>
#include <vector>

namespace hglrt {

/// The form of a nullable collection whose own form is `S`.
template <class S>
using NullOr =
    hgraph::UnNamedTSB<hgraph::Field<"null", hgraph::TS<hgraph::Bool>>, hgraph::Field<"held", S>>;

namespace detail {

/// Whether a schema is a `NullOr`, and the collection's form in it.
template <class S>
struct null_or : std::false_type {};
template <class S>
struct null_or<NullOr<S>> : std::true_type {
    using held = S;
};

} // namespace detail

/// The mark of the nullable collection `view`: valid while it holds a null.
template <class E>
    requires detail::null_or<schema_of<E>>::value
auto null_mark(const E& view) {
    return child<0>(view);
}

/// The collection in the nullable collection `view`, an endpoint whether or not
/// it is valid (TIME-1).
template <class E>
    requires detail::null_or<schema_of<E>>::value
auto held_collection(const E& view) {
    return child<1>(view);
}

/// `row == null` of an input (ERR-12): whether it holds a null. The mark alone
/// is asked, so a collection that is not complete is no null and no failure.
template <class E>
    requires detail::null_or<schema_of<E>>::value
bool fn_holds_null(const E& view, std::source_location where = std::source_location::current()) {
    if (!fn_valid(view)) {
        unset_read("the nullable read is not valid", where);
    }
    return null_mark(view).valid();
}

/// A connection of the collection `held` where a nullable of it is expected
/// (TYPE-14): the same connection beside a mark that no source sets.
template <class S>
hgraph::Port<NullOr<S>> as_nullable(const hgraph::Port<S>& held) {
    std::vector<hgraph::WiringPortRef> children;
    children.reserve(2);
    children.push_back(
        hgraph::WiringPortRef::null_source(hgraph::schema_descriptor<hgraph::TS<hgraph::Bool>>::ts_meta()));
    children.push_back(held.erased());
    return hgraph::Port<NullOr<S>>{
        held.wiring(), hgraph::WiringPortRef::structural_source(hgraph::schema_descriptor<NullOr<S>>::ts_meta(),
                                                                std::move(children))};
}

template <class S>
struct schema_value<NullOr<S>> {
    using type = std::optional<schema_value_t<S>>;
};

template <class S>
struct endpoint_read<NullOr<S>> {
    using delta_type = nullable_delta<schema_value_t<S>, typename endpoint_read<S>::delta_type>;

    /// TYPE-15: a null is a value.
    template <class E>
    static bool valid(const E& view) {
        return null_mark(view).valid() || fn_valid(held_collection(view));
    }

    /// TIME-9: a null has no part that could be missing.
    template <class E>
    static bool all_valid(const E& view) {
        if (null_mark(view).valid()) {
            return true;
        }
        const auto held = held_collection(view);
        if constexpr (requires { endpoint_read<S>::all_valid(held); }) {
            return endpoint_read<S>::all_valid(held);
        } else {
            return fn_valid(held);
        }
    }

    template <class E>
    static bool has_delta(const E& view) {
        const auto mark = null_mark(view);
        return mark.valid() ? mark.modified() : hglrt::has_delta(held_collection(view));
    }

    /// END-3, TYPE-16: a null, or what the collection published.
    template <class E>
    static delta_type delta(const E& view) {
        if (null_mark(view).valid()) {
            return delta_type{};
        }
        return delta_type(endpoint_read<S>::delta(held_collection(view)));
    }
};

template <class S>
struct whole<NullOr<S>> {
    static const char* read_error(const auto& view) {
        const auto held = held_collection(view);
        if constexpr (requires { hglrt::whole<S>::read_error(held); }) {
            if (fn_valid(held)) {
                return hglrt::whole<S>::read_error(held);
            }
        }
        return "the nullable read has no complete value";
    }

    template <class E>
    static std::optional<schema_value_t<NullOr<S>>> read(const E& view) {
        using Value = schema_value_t<NullOr<S>>;
        if (null_mark(view).valid()) {
            return std::optional<Value>{std::in_place, std::nullopt};
        }
        auto held = hglrt::whole<S>::read(held_collection(view));
        if (!held.has_value()) {
            return std::nullopt;
        }
        return std::optional<Value>{std::in_place, *std::move(held)};
    }
};

template <class S>
struct publisher<NullOr<S>> {
    using Value = schema_value_t<NullOr<S>>;
    using Delta = typename endpoint_read<NullOr<S>>::delta_type;

    template <class O>
    static void whole(const O& out, const Value& value, std::source_location where) {
        if (!value.has_value()) {
            null(out, where);
            return;
        }
        hglrt::publish(held_collection(out), *value, where);
        given(out);
    }

    template <class O>
    static void change(const O& out, const Delta& delta, std::source_location where) {
        if (!delta.value.has_value()) {
            null(out, where);
            return;
        }
        hglrt::publish(held_collection(out), *delta.value, where);
        given(out);
    }

  private:
    /// The collection first: its readers find no value left of it, and a later
    /// delta starts from nothing.
    template <class O>
    static void null(const O& out, std::source_location where) {
        detail::cleared_child(held_collection(out));
        hglrt::publish(null_mark(out), true, where);
    }

    /// A delta that gives a null no value leaves it a null (TIME-7).
    template <class O>
    static void given(const O& out) {
        const auto mark = null_mark(out);
        if (mark.valid() && fn_valid(held_collection(out))) {
            detail::invalidated(mark);
        }
    }
};

/// A null gives a value, and a delta where it gives the collection one (TIME-7).
template <class S>
struct gives_value<NullOr<S>> {
    template <class E, class V>
    static bool of(const E& endpoint, const V& value) {
        using Delta = typename endpoint_read<NullOr<S>>::delta_type;
        if constexpr (std::is_same_v<V, Delta>) {
            return !value.value.has_value() || of(endpoint, *value.value);
        } else if constexpr (std::is_same_v<V, typename Delta::delta_type>) {
            if constexpr (std::is_same_v<E, not_held>) {
                return gives_value<S>::of(endpoint, value);
            } else {
                return gives_value<S>::of(held_collection(endpoint), value);
            }
        } else {
            return true;
        }
    }
};

namespace detail {

/// The mark and the collection are no positions of the value (END-11).
template <class S>
struct parts<NullOr<S>> {};

} // namespace detail

/// `row == null` and `row != null` of a connection (ERR-12, FN-11), as
/// `CompareNull` of a scalar's: the mark alone is asked.
template <class S, bool Equal>
struct CompareNull<NullOr<S>, Equal> {
    static constexpr auto name = "hgl.compare_null";

    static void eval(hgraph::In<"value", NullOr<S>, hgraph::InputValidity::Unchecked> input,
                     hgraph::Out<hgraph::TS<hgraph::Bool>> out) {
        const bool present = !null_mark(input).valid() && fn_valid(held_collection(input));
        out.set(Equal ? !present : present);
    }
};

} // namespace hglrt

namespace hglrt::testing::detail {

/// What each cell of a trace of a nullable collection publishes (TST-9): a null,
/// after which nothing is held, and otherwise what the collection's own cell
/// does from what the earlier cells left.
template <class V>
class NullablePublisher {
  public:
    delta_t<std::optional<V>> operator()(const Cell<std::optional<V>>& cell) {
        if (const auto* change = std::get_if<0>(&cell)) {
            if (!change->value.has_value()) {
                return null();
            }
            static_cast<void>(held_(Cell<V>{std::in_place_index<0>, *change->value}));
            null_ = null_ && !held_.valid();
            return *change;
        }
        const std::optional<V>& value = std::get<1>(cell).value;
        if (!value.has_value()) {
            return null();
        }
        null_ = false;
        return delta_t<std::optional<V>>(held_(Cell<V>{std::in_place_index<1>, Whole<V>{*value}}));
    }

    /// Whether the cells so far leave a value, a null among them (TYPE-15).
    [[nodiscard]] bool valid() const { return null_ || held_.valid(); }

  private:
    delta_t<std::optional<V>> null() {
        held_ = Publisher<V>{};
        null_ = true;
        return {};
    }

    Publisher<V> held_{};
    bool null_ = false;
};

template <class K>
class Publisher<std::optional<set<K>>> : public NullablePublisher<set<K>> {};
template <class K, class V>
class Publisher<std::optional<dict<K, V>>> : public NullablePublisher<dict<K, V>> {};
template <class V>
class Publisher<std::optional<list<V>>> : public NullablePublisher<list<V>> {};

} // namespace hglrt::testing::detail

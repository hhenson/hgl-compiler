// The temporal form of a nullable scalar, `T?` (TYPE-14, TYPE-15, TIME-7):
// hgraph's `TS<Optional<T>>`, whose published null is a value that holds
// nothing, valid and modified as any publication is. What the generated
// code reads of one and how it publishes to one are here; its delta is
// endpoints.h's (`endpoint_read<TS<Optional<T>>>`), a nullable's
// `delta<T?>`, `nullable_delta`, which holds the optional of what was
// published (TYPE-16).
#pragma once

#include <hglrt/checked.h>
#include <hglrt/endpoints.h>
#include <hglrt/failure.h>
#include <hglrt/values.h>

#include <hgraph/types/generated.h>
#include <hgraph/types/metadata/type_realization.h>
#include <hgraph/types/value/native_value_impl.h>
#include <hgraph/types/value/specialized_views.h>

#include <optional>
#include <source_location>
#include <string>
#include <type_traits>
#include <utility>

namespace hglrt {

/// TYPE-9, TYPE-14 and TYPE-15: compare each publication of a nullable
/// connection with null. An input that is not valid reads as null, as a
/// lifted call's parameter does (FN-11), so one that loses its value gives
/// `true` for `== null`. Before its first publication nothing has notified
/// the node, and it gives no tick (LIFT-8).
template <class S, bool Equal>
struct CompareNull {
    static constexpr auto name = "hgl.compare_null";

    static void eval(hgraph::In<"value", S, hgraph::InputValidity::Unchecked> input,
                     hgraph::Out<hgraph::TS<hgraph::Bool>> out) {
        bool present = false;
        if (fn_valid(input)) {
            if constexpr (detail::nullable_schema<S>::value) {
                present = input.value().as_optional().has_value();
            } else {
                // TYPE-9: atomic<T?> stores a std::optional<T> as one value.
                present = endpoint_read<S>::value(input).has_value();
            }
        }
        out.set(Equal ? !present : present);
    }
};

/// The payload of the nullable endpoint `input`, read in
/// a hook (TIME-1): the `std::optional<T>` it holds, which holds nothing for
/// a published null (TYPE-15: "A present null is ordinary data, distinct
/// from an invalid temporal input or silence"). The read is checked when it
/// runs: one of an endpoint that is not valid fails with `value.unset_read`.
template <class E>
std::optional<typename endpoint_delta_t<E>::payload_type>
nullable_value(const E& input, std::source_location where = std::source_location::current()) {
    if (!input.valid()) {
        unset_read("the nullable read is not valid", where);
    }
    return endpoint_read<schema_of<E>>::value(input);
}

/// TYPE-14, TYPE-15 and OPS-2: compare two nullable scalar connections
/// whole on each publication of either, the lifted `eq_<T>` and `ne_<T>`
/// (FN-6): two nullables are equal where both hold nothing or both hold
/// equal values, and a null raises nothing (ERR-15). An input that is not
/// valid reads as null, as a lifted call's parameter does (FN-11), so the
/// node runs while only one of them publishes. `Same`, where it is given,
/// is the payload's equality the program selects (OPS-2: "A field, a
/// position, and a value is equal as `==` of its own type has it"): its
/// static `same(lhs, rhs)` compares the two optionals in place of C++'s `==`.
template <class S, bool Equal, class Same = void>
struct CompareNullable {
    // FN-3: two generated comparator structs can select the same equality.
    using comparison = CompareNullable<S, Equal>;
    using predicate = Same;
    static constexpr auto name = "hgl.compare_nullable";

    static void eval(hgraph::In<"lhs", S, hgraph::InputValidity::Unchecked> lhs,
                     hgraph::In<"rhs", S, hgraph::InputValidity::Unchecked> rhs,
                     hgraph::Out<hgraph::TS<hgraph::Bool>> out) {
        using value_t = schema_value_t<S>;
        const value_t left = fn_valid(lhs) ? value_t{nullable_value(lhs)} : value_t{};
        const value_t right = fn_valid(rhs) ? value_t{nullable_value(rhs)} : value_t{};
        bool same = false;
        if constexpr (std::is_void_v<Same>) {
            same = left == right;
        } else {
            same = Same::same(left, right);
        }
        out.set(Equal ? same : !same);
    }
};

/// ERR-12: project the payload of a connection the analyser has refined
/// in a graph. The original port may lose its value as the branch changes.
/// The payload is published as its form takes a whole value: a scalar's
/// set, a tuple's position by position, or an atomic's whole value
/// (TYPE-9, `publisher`).
template <class Input, class Output>
struct ProjectNullablePayload {
    static constexpr auto name = "hgl.project_nullable_payload";

    static void eval(hgraph::In<"value", Input, hgraph::InputValidity::Unchecked> input,
                     hgraph::Out<Output> out) {
        if (input.valid()) {
            if (auto payload = nullable_value(input)) {
                publish_as_form(out, *std::move(payload), std::source_location::current());
                return;
            }
        }
        if (out.valid()) {
            fn_invalidate(out);
        }
    }
};

/// The payload of the nullable endpoint `input` where a test against null
/// has proved it holds a value (ERR-12: "a binding a test has proved is not
/// null is read as its payload's type there"): the T. One that holds
/// nothing, which the analyser has ruled out, fails with no code.
template <class E>
auto nullable_payload(const E& input, std::source_location where = std::source_location::current()) ->
    typename endpoint_delta_t<E>::payload_type {
    std::optional<typename endpoint_delta_t<E>::payload_type> held = nullable_value(input, where);
    if (!held.has_value()) {
        fail_uncoded("a null is read where a test proved a value", where);
    }
    return *std::move(held);
}

/// `return value` and `out = value` of a nullable result (TIME-7): "`return
/// null` for an `i64?` result a null, as `return delta<i64?>()` does". The
/// value, a T, the nullable or its delta (`nullable_delta`), ticks the
/// output as a nullable publishes (`publisher`, endpoints.h): a held T as
/// that T, and one that holds nothing as hgraph's published null.
template <class E, class V>
void publish_nullable(const E& out, const V& value, std::source_location where = std::source_location::current()) {
    using S = schema_of<E>;
    using Payload = typename schema_value_t<S>::value_type;
    // TYPE-16b: a nullable delta can itself be the ordinary payload.
    if constexpr (detail::is_nullable_delta<V>::value && !std::is_same_v<V, Payload>) {
        publisher<S>::change(out, value, where);
    } else if constexpr (!std::is_same_v<delta_t<Payload>, Payload> && std::is_same_v<V, delta_t<Payload>>) {
        // TYPE-16: "A `delta<V>` is a value where a `delta<V?>` is expected":
        // a payload's own delta, a struct's, is the nullable's that holds it.
        publisher<S>::change(out, delta_t<schema_value_t<S>>(value), where);
    } else {
        publisher<S>::whole(out, schema_value_t<S>(value), where);
    }
}

// ---- An atomic of a nullable composite, `atomic<Quote?>` (TYPE-9, TYPE-16) --
//
// One endpoint of the whole optional, `TS<std::optional<V>>`: a value of
// hgraph's that `scalar_descriptor` below registers. `Quote?` has another
// schema, `TS<Optional<Quote>>`, as its delta is `delta<Quote>`'s, field by
// field, where this one's holds the whole V: "`atomic<W?>`: ... an optional,
// with the property `value`, a `W?`".

template <class T>
struct endpoint_read<hgraph::TS<std::optional<T>>> {
    using delta_type = nullable_delta<T, T>;

    template <class E>
    static std::optional<T> value(const E& endpoint) {
        if constexpr (std::is_same_v<std::remove_cvref_t<decltype(endpoint.value())>, std::optional<T>>) {
            return endpoint.value();
        } else {
            return endpoint.value().template checked_as<std::optional<T>>();
        }
    }

    template <class E>
    static delta_type delta(const E& endpoint) {
        return delta_type::of(value(endpoint));
    }
};

template <class T>
struct whole<hgraph::TS<std::optional<T>>> {
    template <class E>
    static std::optional<std::optional<T>> read(const E& endpoint) {
        if (!endpoint.valid()) {
            return std::nullopt;
        }
        return std::optional<std::optional<T>>{std::in_place, endpoint_read<hgraph::TS<std::optional<T>>>::value(endpoint)};
    }
};

template <class T>
struct publisher<hgraph::TS<std::optional<T>>> {
    template <class O>
    static void whole(const O& out, const std::optional<T>& value, std::source_location) {
        out.set(value);
    }
    template <class O>
    static void change(const O& out, const nullable_delta<T, T>& delta, std::source_location where) {
        whole(out, delta.value, where);
    }
};

} // namespace hglrt

/// A nullable value is registered with hgraph as an atomic, under `hgl.` and
/// its HGL type's name (`i64?`), the first time hgraph asks for its schema,
/// as a list is (values.h): so that hgraph holds one where it holds a value,
/// under a key of the run's store (CAP-6) and in a node's configuration. Its
/// equality and hash are the optional's own. This is the ordinary value
/// `T?`; a temporal one is hgraph's `TS<Optional<T>>` (above).
template <class T>
struct hgraph::scalar_descriptor<std::optional<T>> {
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta() {
        return hglrt::detail::named_scalar_meta<std::optional<T>>();
    }
};

namespace hglrt::detail {

/// A tuple or a fixed list, which hgraph holds natively (hgraph#2000).
template <class T>
concept tuple_or_fixed_list = is_tuple<T>::value || is_fixed_list<T>::value;

} // namespace hglrt::detail

/// A nullable of a tuple or of a fixed list is hgraph's `Optional` of the
/// native value, not the atomic above: the standard library hashes neither
/// payload, and hgraph's interning reads an `f64`'s zero sign through a
/// native value only (NUM-2). hgraph maps the standard containers and no
/// `std::optional` of one, so the three parts of that mapping are given
/// here: that it is mapped, its schema, and its packing and unpacking.
template <class T>
    requires hglrt::detail::tuple_or_fixed_list<T>
struct hgraph::native_value_detail::std_container<std::optional<T>> : std::true_type {};

template <class T>
    requires hglrt::detail::tuple_or_fixed_list<T>
struct hgraph::scalar_descriptor<std::optional<T>> : hgraph::scalar_descriptor<hgraph::Optional<T>> {};

template <class T>
    requires hglrt::detail::tuple_or_fixed_list<T>
struct hgraph::native_value_detail::container<std::optional<T>> {
    // TYPE-9, TYPE-14: realize the enclosing optional as well as T.
    // Its emplacement copies the payload into the optional's own layout.
    static void resolve(resolved_type& type) {
        type.binding = value_type_for_wiring(type.schema);
    }

    static Value pack(const std::optional<T>& value) {
        Value packed{resolved<std::optional<T>>().binding};
        if (value.has_value()) {
            packed.view().as_optional().begin_mutation().emplace(box<T>(*value).view());
        }
        return packed;
    }

    static std::optional<T> unpack(const ValueView& value) {
        const OptionalView held = value.as_optional();
        if (!held.has_value()) {
            return std::nullopt;
        }
        return unbox<T>(held.value());
    }
};

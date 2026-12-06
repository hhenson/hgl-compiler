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

#include <optional>
#include <source_location>
#include <string>
#include <utility>

namespace hglrt {

/// TYPE-14 and TYPE-15: compare each publication of a nullable scalar
/// connection with null. Only a valid input can run this node.
template <class S, bool Equal>
struct CompareNull {
    static constexpr auto name = "hgl.compare_null";

    static void eval(hgraph::In<"value", S> input, hgraph::Out<hgraph::TS<hgraph::Bool>> out) {
        const bool present = input.value().as_optional().has_value();
        out.set(Equal ? !present : present);
    }
};

/// The payload of the nullable endpoint `input`, `TS<Optional<T>>`, read in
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
/// node runs while only one of them publishes.
template <class S, bool Equal>
struct CompareNullable {
    static constexpr auto name = "hgl.compare_nullable";

    static void eval(hgraph::In<"lhs", S, hgraph::InputValidity::Unchecked> lhs,
                     hgraph::In<"rhs", S, hgraph::InputValidity::Unchecked> rhs,
                     hgraph::Out<hgraph::TS<hgraph::Bool>> out) {
        using value_t = schema_value_t<S>;
        const value_t left = fn_valid(lhs) ? value_t{nullable_value(lhs)} : value_t{};
        const value_t right = fn_valid(rhs) ? value_t{nullable_value(rhs)} : value_t{};
        out.set(Equal ? (left == right) : (left != right));
    }
};

/// ERR-12: project the payload of a connection the analyser has refined
/// in a graph. The original port may lose its value as the branch changes.
template <class Input, class Output>
struct ProjectNullablePayload {
    static constexpr auto name = "hgl.project_nullable_payload";

    static void eval(hgraph::In<"value", Input, hgraph::InputValidity::Unchecked> input,
                     hgraph::Out<Output> out) {
        if (input.valid()) {
            if (auto payload = nullable_value(input)) {
                out.set(*std::move(payload));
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
    if constexpr (detail::is_nullable_delta<V>::value) {
        publisher<S>::change(out, value, where);
    } else if constexpr (!std::is_same_v<delta_t<Payload>, Payload> && std::is_same_v<V, delta_t<Payload>>) {
        // TYPE-16: "A `delta<V>` is a value where a `delta<V?>` is expected":
        // a payload's own delta, a struct's, is the nullable's that holds it.
        publisher<S>::change(out, delta_t<schema_value_t<S>>(value), where);
    } else {
        publisher<S>::whole(out, schema_value_t<S>(value), where);
    }
}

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

// The ids that a run gives the clients of its services and their requests
// (core's CSVC-6, CSVC-14, CSVC-23): `requestor_id` and `request_id`. What
// serves a service is services.h, which only units that use one include. The
// ids are types that any declaration may name, so hglrt.h includes this header.
#pragma once

#include <hglrt/value_text.h>
#include <hglrt/values.h>

#include <hgraph/types/generated.h>

#include <concepts>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <string>
#include <tuple>

namespace hglrt {

/// `requestor_id` (CSVC-6, CSVC-14): the id of one client of a run. It is
/// compared with `==` and `!=`, held in a key and written as text, and has no
/// order and no arithmetic (CSVC-23).
struct requestor_id {
    std::uint64_t number = 0;

    friend bool operator==(const requestor_id&, const requestor_id&) = default;
};

/// `request_id` (CSVC-6, CSVC-14): the id of one request of a run.
struct request_id {
    std::uint64_t number = 0;

    friend bool operator==(const request_id&, const request_id&) = default;
};

/// The key of a request (CSVC-6): its client's id and its own.
using request_key = std::tuple<requestor_id, request_id>;

/// The name, hash and text of each id (CSVC-23): "equal ids of one type give
/// equal text and unequal ids unequal text, and nothing more of it is stated".
template <>
struct value_form<requestor_id> {
    static std::string name() { return "requestor_id"; }
    static std::size_t hash(const requestor_id& id) { return std::hash<std::uint64_t>{}(id.number); }
    static std::string text(const requestor_id& id) { return std::to_string(id.number); }
};
template <>
struct value_form<request_id> {
    static std::string name() { return "request_id"; }
    static std::size_t hash(const request_id& id) { return std::hash<std::uint64_t>{}(id.number); }
    static std::string text(const request_id& id) { return std::to_string(id.number); }
};

} // namespace hglrt

template <>
struct std::hash<hglrt::requestor_id> {
    std::size_t operator()(const hglrt::requestor_id& id) const { return hglrt::hash_of(id); }
};
template <>
struct std::hash<hglrt::request_id> {
    std::size_t operator()(const hglrt::request_id& id) const { return hglrt::hash_of(id); }
};
template <>
struct hgraph::scalar_descriptor<hglrt::requestor_id> {
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta() {
        return hglrt::detail::named_scalar_meta<hglrt::requestor_id>();
    }
};
template <>
struct hgraph::scalar_descriptor<hglrt::request_id> {
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta() {
        return hglrt::detail::named_scalar_meta<hglrt::request_id>();
    }
};

namespace hglrt {

/// `convert<str>(value)` of each id (CSVC-23), the only conversion it has.
template <class To>
To convert_requestor_id(const requestor_id& value) {
    static_assert(std::same_as<To, str>, "CSVC-23: an id converts to a str");
    return value_form<requestor_id>::text(value);
}
template <class To>
To convert_request_id(const request_id& value) {
    static_assert(std::same_as<To, str>, "CSVC-23: an id converts to a str");
    return value_form<request_id>::text(value);
}

} // namespace hglrt

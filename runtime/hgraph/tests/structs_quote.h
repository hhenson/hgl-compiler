// `Quote` and `Envelope`, structs that several of the structs tests use, as the compiler
// writes them. The tests are several files, as one compile of them all takes 2.3 GB
// under the sanitizers.
#pragma once

#include "core_nodes.h"

#include <hglrt/any.h>
#include <hglrt/keyed.h>
#include <hglrt/list_endpoints.h>
#include <hglrt/nullables.h>
#include <hglrt/structs.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <array>
#include <cstddef>
#include <functional>
#include <optional>
#include <string_view>
#include <tuple>

namespace hglrt_structs_test {

using hglrt::i64;

/// `struct Quote { bid: i64, ask: i64 }`.
struct Quote {
    i64 bid;
    i64 ask;

    friend bool operator==(const Quote&, const Quote&) = default;
};

namespace d_ {

/// `delta<Quote>`.
struct Quote {
    std::optional<i64> bid{};
    std::optional<i64> ask{};
    hglrt::set<hglrt::str> removed_{};

    friend bool operator==(const Quote&, const Quote&) = default;
};

} // namespace d_

/// `struct Envelope { quote: atomic<Quote>, size: i64 }`: an atomic field
/// holds its payload, and its delta's property holds the payload too.
struct Envelope {
    Quote quote;
    i64 size;

    friend bool operator==(const Envelope&, const Envelope&) = default;
};

namespace d_ {

/// `delta<Envelope>`.
struct Envelope {
    std::optional<hglrt_structs_test::Quote> quote;
    std::optional<i64> size;
    hglrt::set<hglrt::str> removed_{};

    friend bool operator==(const Envelope&, const Envelope&) = default;
};

} // namespace d_

} // namespace hglrt_structs_test

namespace t = hglrt_structs_test;

template <>
struct hglrt::delta_of<t::Envelope> {
    using type = t::d_::Envelope;
};
template <>
struct hglrt::fields<t::Envelope> {
    static constexpr auto members = std::tuple{&t::Envelope::quote, &t::Envelope::size};
};
template <>
struct hglrt::fields<t::d_::Envelope> {
    static constexpr auto members = std::tuple{&t::d_::Envelope::quote, &t::d_::Envelope::size};
};
template <>
struct hglrt::type_named<t::d_::Envelope> {
    static constexpr std::string_view name = "delta<test::Envelope>";
    static constexpr std::array<std::string_view, 2> fields{"quote", "size"};
    static constexpr bool delta = true;
};

template <>
struct hglrt::delta_of<t::Quote> {
    using type = t::d_::Quote;
};
template <>
struct hglrt::fields<t::Quote> {
    static constexpr auto members = std::tuple{&t::Quote::bid, &t::Quote::ask};
};
template <>
struct hglrt::fields<t::d_::Quote> {
    static constexpr auto members = std::tuple{&t::d_::Quote::bid, &t::d_::Quote::ask};
};
template <>
struct std::hash<t::Quote> {
    std::size_t operator()(const t::Quote& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct std::hash<t::d_::Quote> {
    std::size_t operator()(const t::d_::Quote& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct hgraph::native_bundle<t::Quote> {
    using schema = NominalBundle<"test.structs", "Quote", false, BundleParents<>, BundleArguments<>,
                                 Field<"bid", Int>, Field<"ask", Int>>;
    static constexpr auto members = ::hglrt::fields<t::Quote>::members;
};
template <>
struct hgraph::native_bundle<t::Envelope> {
    using schema = NominalBundle<"test.structs", "Envelope", false, BundleParents<>, BundleArguments<>,
                                 Field<"quote", native_bundle<t::Quote>::schema>, Field<"size", Int>>;
    static constexpr auto members = ::hglrt::fields<t::Envelope>::members;
};
template <>
struct hglrt::type_named<t::Quote> {
    static constexpr std::string_view name = "test.structs::Quote";
};
template <>
struct hglrt::type_named<t::d_::Quote> {
    static constexpr std::string_view name = "delta<test.structs::Quote>";
    static constexpr std::array<std::string_view, 2> fields{"bid", "ask"};
    static constexpr bool delta = true;
};

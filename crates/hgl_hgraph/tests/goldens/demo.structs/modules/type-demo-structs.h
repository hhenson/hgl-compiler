// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>

namespace hgl::demo_hgl::structs_hgl::m_
{

struct MarketQuote_hgl;
struct NotedQuote_hgl;
struct Inner_hgl;
struct Outer_hgl;
struct PlainQuote_hgl;
struct Wrapped_hgl;
struct Holding_hgl;
namespace d_
{
struct MarketQuote_hgl;
struct NotedQuote_hgl;
struct Inner_hgl;
struct Outer_hgl;
struct PlainQuote_hgl;
struct Wrapped_hgl;
struct Holding_hgl;
}  // namespace d_
}  // namespace hgl::demo_hgl::structs_hgl::m_

template <>
struct hglrt::delta_of<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>
{
    using type = ::hgl::demo_hgl::structs_hgl::m_::d_::MarketQuote_hgl;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>
{
    using type = ::hgl::demo_hgl::structs_hgl::m_::d_::NotedQuote_hgl;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::structs_hgl::m_::Inner_hgl>
{
    using type = ::hgl::demo_hgl::structs_hgl::m_::d_::Inner_hgl;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::structs_hgl::m_::Outer_hgl>
{
    using type = ::hgl::demo_hgl::structs_hgl::m_::d_::Outer_hgl;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::structs_hgl::m_::PlainQuote_hgl>
{
    using type = ::hgl::demo_hgl::structs_hgl::m_::d_::PlainQuote_hgl;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>
{
    using type = ::hgl::demo_hgl::structs_hgl::m_::d_::Wrapped_hgl;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::structs_hgl::m_::Holding_hgl>
{
    using type = ::hgl::demo_hgl::structs_hgl::m_::d_::Holding_hgl;
};

namespace hgl::demo_hgl::structs_hgl::m_
{

// struct MarketQuote (TYPE-3), module demo.structs, line 9
struct MarketQuote_hgl
{
    ::hgraph::Int bid_hgl;
    ::hgraph::Int ask_hgl;

    friend bool operator==(const struct MarketQuote_hgl&, const struct MarketQuote_hgl&) = default;
};

namespace d_
{
// delta<MarketQuote> (TYPE-16)
struct MarketQuote_hgl
{
    ::std::optional<::hgraph::Int> bid_hgl;
    ::std::optional<::hgraph::Int> ask_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct MarketQuote_hgl&, const struct MarketQuote_hgl&) = default;
};
}  // namespace d_

// struct NotedQuote (TYPE-3), module demo.structs, line 135
struct NotedQuote_hgl
{
    ::hgraph::Int bid_hgl;
    ::std::optional<::hgraph::Str> note_hgl;

    friend bool operator==(const struct NotedQuote_hgl&, const struct NotedQuote_hgl&) = default;
};

namespace d_
{
// delta<NotedQuote> (TYPE-16)
struct NotedQuote_hgl
{
    ::std::optional<::hgraph::Int> bid_hgl;
    ::std::optional<::hglrt::nullable_delta<::hgraph::Str, ::hgraph::Str>> note_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct NotedQuote_hgl&, const struct NotedQuote_hgl&) = default;
};
}  // namespace d_

// struct Inner (TYPE-3), module demo.structs, line 170
struct Inner_hgl
{
    ::hgraph::Int low_hgl;
    ::hgraph::Int high_hgl;

    friend bool operator==(const struct Inner_hgl&, const struct Inner_hgl&) = default;
};

namespace d_
{
// delta<Inner> (TYPE-16)
struct Inner_hgl
{
    ::std::optional<::hgraph::Int> low_hgl;
    ::std::optional<::hgraph::Int> high_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Inner_hgl&, const struct Inner_hgl&) = default;
};
}  // namespace d_

// struct Outer (TYPE-3), module demo.structs, line 175
struct Outer_hgl
{
    ::hgl::demo_hgl::structs_hgl::m_::Inner_hgl inner_hgl;
    ::hgraph::Int size_hgl;

    friend bool operator==(const struct Outer_hgl&, const struct Outer_hgl&) = default;
};

namespace d_
{
// delta<Outer> (TYPE-16)
struct Outer_hgl
{
    ::std::optional<::hgl::demo_hgl::structs_hgl::m_::d_::Inner_hgl> inner_hgl;
    ::std::optional<::hgraph::Int> size_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Outer_hgl&, const struct Outer_hgl&) = default;
};
}  // namespace d_

// struct PlainQuote (TYPE-3), module demo.structs, line 299
struct PlainQuote_hgl
{
    ::hgraph::Int bid_hgl;
    ::hgraph::Int ask_hgl;

    friend bool operator==(const struct PlainQuote_hgl&, const struct PlainQuote_hgl&) = default;
};

namespace d_
{
// delta<PlainQuote> (TYPE-16)
struct PlainQuote_hgl
{
    ::std::optional<::hgraph::Int> bid_hgl;
    ::std::optional<::hgraph::Int> ask_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct PlainQuote_hgl&, const struct PlainQuote_hgl&) = default;
};
}  // namespace d_

// struct Wrapped (TYPE-3), module demo.structs, line 330
struct Wrapped_hgl
{
    ::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl noted_hgl;
    ::hgraph::Int count_hgl;

    friend bool operator==(const struct Wrapped_hgl&, const struct Wrapped_hgl&) = default;
};

namespace d_
{
// delta<Wrapped> (TYPE-16)
struct Wrapped_hgl
{
    ::std::optional<::hgl::demo_hgl::structs_hgl::m_::d_::NotedQuote_hgl> noted_hgl;
    ::std::optional<::hgraph::Int> count_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Wrapped_hgl&, const struct Wrapped_hgl&) = default;
};
}  // namespace d_

// struct Holding (TYPE-3), module demo.structs, line 419
struct Holding_hgl
{
    ::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl quote_hgl;
    ::hgraph::Int count_hgl;

    friend bool operator==(const struct Holding_hgl&, const struct Holding_hgl&) = default;
};

namespace d_
{
// delta<Holding> (TYPE-16)
struct Holding_hgl
{
    ::std::optional<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl> quote_hgl;
    ::std::optional<::hgraph::Int> count_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Holding_hgl&, const struct Holding_hgl&) = default;
};
}  // namespace d_

}  // namespace hgl::demo_hgl::structs_hgl::m_

template <>
struct hglrt::fields<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl::bid_hgl, &::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl::ask_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::structs_hgl::m_::d_::MarketQuote_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::structs_hgl::m_::d_::MarketQuote_hgl::bid_hgl, &::hgl::demo_hgl::structs_hgl::m_::d_::MarketQuote_hgl::ask_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::structs_hgl::m_::d_::MarketQuote_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::structs_hgl::m_::d_::MarketQuote_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `MarketQuote` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.structs", "MarketQuote", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"bid", ::hgraph::Int>, ::hgraph::Field<"ask", ::hgraph::Int>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>
{
    static constexpr ::std::string_view name = "demo.structs::MarketQuote";
    static constexpr ::std::array<::std::string_view, 2> fields{"bid", "ask"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::structs_hgl::m_::d_::MarketQuote_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.structs::MarketQuote>";
    static constexpr ::std::array<::std::string_view, 2> fields{"bid", "ask"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl::bid_hgl, &::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl::note_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::structs_hgl::m_::d_::NotedQuote_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::structs_hgl::m_::d_::NotedQuote_hgl::bid_hgl, &::hgl::demo_hgl::structs_hgl::m_::d_::NotedQuote_hgl::note_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::structs_hgl::m_::d_::NotedQuote_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::structs_hgl::m_::d_::NotedQuote_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `NotedQuote` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.structs", "NotedQuote", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"bid", ::hgraph::Int>, ::hgraph::Field<"note", ::hgraph::Optional<::hgraph::Str>>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>
{
    static constexpr ::std::string_view name = "demo.structs::NotedQuote";
    static constexpr ::std::array<::std::string_view, 2> fields{"bid", "note"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::structs_hgl::m_::d_::NotedQuote_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.structs::NotedQuote>";
    static constexpr ::std::array<::std::string_view, 2> fields{"bid", "note"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo_hgl::structs_hgl::m_::Inner_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::structs_hgl::m_::Inner_hgl::low_hgl, &::hgl::demo_hgl::structs_hgl::m_::Inner_hgl::high_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::structs_hgl::m_::d_::Inner_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::structs_hgl::m_::d_::Inner_hgl::low_hgl, &::hgl::demo_hgl::structs_hgl::m_::d_::Inner_hgl::high_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::structs_hgl::m_::Inner_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::structs_hgl::m_::Inner_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::structs_hgl::m_::d_::Inner_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::structs_hgl::m_::d_::Inner_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Inner` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::structs_hgl::m_::Inner_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.structs", "Inner", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"low", ::hgraph::Int>, ::hgraph::Field<"high", ::hgraph::Int>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::structs_hgl::m_::Inner_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::structs_hgl::m_::Inner_hgl>
{
    static constexpr ::std::string_view name = "demo.structs::Inner";
    static constexpr ::std::array<::std::string_view, 2> fields{"low", "high"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::structs_hgl::m_::d_::Inner_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.structs::Inner>";
    static constexpr ::std::array<::std::string_view, 2> fields{"low", "high"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo_hgl::structs_hgl::m_::Outer_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::structs_hgl::m_::Outer_hgl::inner_hgl, &::hgl::demo_hgl::structs_hgl::m_::Outer_hgl::size_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::structs_hgl::m_::d_::Outer_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::structs_hgl::m_::d_::Outer_hgl::inner_hgl, &::hgl::demo_hgl::structs_hgl::m_::d_::Outer_hgl::size_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::structs_hgl::m_::Outer_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::structs_hgl::m_::Outer_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::structs_hgl::m_::d_::Outer_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::structs_hgl::m_::d_::Outer_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Outer` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::structs_hgl::m_::Outer_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.structs", "Outer", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"inner", ::hgraph::native_bundle<::hgl::demo_hgl::structs_hgl::m_::Inner_hgl>::schema>, ::hgraph::Field<"size", ::hgraph::Int>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::structs_hgl::m_::Outer_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::structs_hgl::m_::Outer_hgl>
{
    static constexpr ::std::string_view name = "demo.structs::Outer";
    static constexpr ::std::array<::std::string_view, 2> fields{"inner", "size"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::structs_hgl::m_::d_::Outer_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.structs::Outer>";
    static constexpr ::std::array<::std::string_view, 2> fields{"inner", "size"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo_hgl::structs_hgl::m_::PlainQuote_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::structs_hgl::m_::PlainQuote_hgl::bid_hgl, &::hgl::demo_hgl::structs_hgl::m_::PlainQuote_hgl::ask_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::structs_hgl::m_::d_::PlainQuote_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::structs_hgl::m_::d_::PlainQuote_hgl::bid_hgl, &::hgl::demo_hgl::structs_hgl::m_::d_::PlainQuote_hgl::ask_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::structs_hgl::m_::PlainQuote_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::structs_hgl::m_::PlainQuote_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::structs_hgl::m_::d_::PlainQuote_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::structs_hgl::m_::d_::PlainQuote_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `PlainQuote` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::structs_hgl::m_::PlainQuote_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.structs", "PlainQuote", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"bid", ::hgraph::Int>, ::hgraph::Field<"ask", ::hgraph::Int>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::structs_hgl::m_::PlainQuote_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::structs_hgl::m_::PlainQuote_hgl>
{
    static constexpr ::std::string_view name = "demo.structs::PlainQuote";
    static constexpr ::std::array<::std::string_view, 2> fields{"bid", "ask"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::structs_hgl::m_::d_::PlainQuote_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.structs::PlainQuote>";
    static constexpr ::std::array<::std::string_view, 2> fields{"bid", "ask"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl::noted_hgl, &::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl::count_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::structs_hgl::m_::d_::Wrapped_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::structs_hgl::m_::d_::Wrapped_hgl::noted_hgl, &::hgl::demo_hgl::structs_hgl::m_::d_::Wrapped_hgl::count_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::structs_hgl::m_::d_::Wrapped_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::structs_hgl::m_::d_::Wrapped_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Wrapped` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.structs", "Wrapped", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"noted", ::hgraph::native_bundle<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>::schema>, ::hgraph::Field<"count", ::hgraph::Int>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>
{
    static constexpr ::std::string_view name = "demo.structs::Wrapped";
    static constexpr ::std::array<::std::string_view, 2> fields{"noted", "count"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::structs_hgl::m_::d_::Wrapped_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.structs::Wrapped>";
    static constexpr ::std::array<::std::string_view, 2> fields{"noted", "count"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo_hgl::structs_hgl::m_::Holding_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::structs_hgl::m_::Holding_hgl::quote_hgl, &::hgl::demo_hgl::structs_hgl::m_::Holding_hgl::count_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::structs_hgl::m_::d_::Holding_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::structs_hgl::m_::d_::Holding_hgl::quote_hgl, &::hgl::demo_hgl::structs_hgl::m_::d_::Holding_hgl::count_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::structs_hgl::m_::Holding_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::structs_hgl::m_::Holding_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::structs_hgl::m_::d_::Holding_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::structs_hgl::m_::d_::Holding_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Holding` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::structs_hgl::m_::Holding_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.structs", "Holding", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"quote", ::hgraph::native_bundle<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>::schema>, ::hgraph::Field<"count", ::hgraph::Int>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::structs_hgl::m_::Holding_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::structs_hgl::m_::Holding_hgl>
{
    static constexpr ::std::string_view name = "demo.structs::Holding";
    static constexpr ::std::array<::std::string_view, 2> fields{"quote", "count"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::structs_hgl::m_::d_::Holding_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.structs::Holding>";
    static constexpr ::std::array<::std::string_view, 2> fields{"quote", "count"};
    static constexpr bool delta = true;
};

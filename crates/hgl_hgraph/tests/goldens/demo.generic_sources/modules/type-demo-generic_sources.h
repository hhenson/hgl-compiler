// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>

namespace hgl::demo_hgl::generic_sources_hgl::m_
{

struct Quote_hgl;
namespace d_
{
struct Quote_hgl;
}  // namespace d_
}  // namespace hgl::demo_hgl::generic_sources_hgl::m_

template <>
struct hglrt::delta_of<::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl>
{
    using type = ::hgl::demo_hgl::generic_sources_hgl::m_::d_::Quote_hgl;
};

namespace hgl::demo_hgl::generic_sources_hgl::m_
{

// struct Quote (TYPE-3), module demo.generic_sources, line 9
struct Quote_hgl
{
    ::hgraph::Float bid_hgl;
    ::hgraph::Float ask_hgl;

    friend bool operator==(const struct Quote_hgl&, const struct Quote_hgl&) = default;
};

namespace d_
{
// delta<Quote> (TYPE-16)
struct Quote_hgl
{
    ::std::optional<::hgraph::Float> bid_hgl;
    ::std::optional<::hgraph::Float> ask_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Quote_hgl&, const struct Quote_hgl&) = default;
};
}  // namespace d_

}  // namespace hgl::demo_hgl::generic_sources_hgl::m_

template <>
struct hglrt::fields<::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl::bid_hgl, &::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl::ask_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::generic_sources_hgl::m_::d_::Quote_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::generic_sources_hgl::m_::d_::Quote_hgl::bid_hgl, &::hgl::demo_hgl::generic_sources_hgl::m_::d_::Quote_hgl::ask_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::generic_sources_hgl::m_::d_::Quote_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::generic_sources_hgl::m_::d_::Quote_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Quote` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.generic_sources", "Quote", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"bid", ::hgraph::Float>, ::hgraph::Field<"ask", ::hgraph::Float>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl>
{
    static constexpr ::std::string_view name = "demo.generic_sources::Quote";
    static constexpr ::std::array<::std::string_view, 2> fields{"bid", "ask"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::generic_sources_hgl::m_::d_::Quote_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.generic_sources::Quote>";
    static constexpr ::std::array<::std::string_view, 2> fields{"bid", "ask"};
    static constexpr bool delta = true;
};

// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>

// Names this file writes, which no macro of a header above takes.
#undef Quote
#undef audit
#undef name
#undef price
#undef raise_temporal_branch
#undef value

namespace hgl::audit::raise_temporal_branch::m_
{

struct Quote;
namespace d_
{
struct Quote;
}  // namespace d_
}  // namespace hgl::audit::raise_temporal_branch::m_

template <>
struct hglrt::delta_of<::hgl::audit::raise_temporal_branch::m_::Quote>
{
    using type = ::hgl::audit::raise_temporal_branch::m_::d_::Quote;
};

namespace hgl::audit::raise_temporal_branch::m_
{

// struct Quote (TYPE-3), module audit.raise_temporal_branch, line 28
struct Quote
{
    ::hgraph::Int price;

    friend bool operator==(const struct Quote&, const struct Quote&) = default;
};

namespace d_
{
// delta<Quote> (TYPE-16)
struct Quote
{
    ::std::optional<::hgraph::Int> price;

    friend bool operator==(const struct Quote&, const struct Quote&) = default;
};
}  // namespace d_

}  // namespace hgl::audit::raise_temporal_branch::m_

template <>
struct hglrt::fields<::hgl::audit::raise_temporal_branch::m_::Quote>
{
    static constexpr auto members = ::std::tuple{&::hgl::audit::raise_temporal_branch::m_::Quote::price};
};
template <>
struct hglrt::fields<::hgl::audit::raise_temporal_branch::m_::d_::Quote>
{
    static constexpr auto members = ::std::tuple{&::hgl::audit::raise_temporal_branch::m_::d_::Quote::price};
};
template <>
struct std::hash<::hgl::audit::raise_temporal_branch::m_::Quote>
{
    ::std::size_t operator()(const ::hgl::audit::raise_temporal_branch::m_::Quote& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct std::hash<::hgl::audit::raise_temporal_branch::m_::d_::Quote>
{
    ::std::size_t operator()(const ::hgl::audit::raise_temporal_branch::m_::d_::Quote& value) const { return ::hglrt::hash_of(value); }
};
// TYPE-9: `Quote` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::audit::raise_temporal_branch::m_::Quote>
{
    using schema = ::hgraph::NominalBundle<"audit.raise_temporal_branch", "Quote", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"price", ::hgraph::Int>>;
    static constexpr auto members = ::hglrt::fields<::hgl::audit::raise_temporal_branch::m_::Quote>::members;
};
template <>
struct hglrt::type_named<::hgl::audit::raise_temporal_branch::m_::Quote>
{
    static constexpr ::std::string_view name = "audit.raise_temporal_branch::Quote";
    static constexpr ::std::array<::std::string_view, 1> fields{"price"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::audit::raise_temporal_branch::m_::d_::Quote>
{
    static constexpr ::std::string_view name = "delta<audit.raise_temporal_branch::Quote>";
    static constexpr ::std::array<::std::string_view, 1> fields{"price"};
    static constexpr bool delta = true;
};

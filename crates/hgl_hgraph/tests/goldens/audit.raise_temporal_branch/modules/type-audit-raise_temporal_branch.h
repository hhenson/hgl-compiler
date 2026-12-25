// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>

namespace hgl::audit_hgl::raise_temporal_branch_hgl::m_
{

struct Quote_hgl;
namespace d_
{
struct Quote_hgl;
}  // namespace d_
}  // namespace hgl::audit_hgl::raise_temporal_branch_hgl::m_

template <>
struct hglrt::delta_of<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl>
{
    using type = ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::d_::Quote_hgl;
};

namespace hgl::audit_hgl::raise_temporal_branch_hgl::m_
{

// struct Quote (TYPE-3), module audit.raise_temporal_branch, line 28
struct Quote_hgl
{
    ::hgraph::Int price_hgl;

    friend bool operator==(const struct Quote_hgl&, const struct Quote_hgl&) = default;
};

namespace d_
{
// delta<Quote> (TYPE-16)
struct Quote_hgl
{
    ::std::optional<::hgraph::Int> price_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Quote_hgl&, const struct Quote_hgl&) = default;
};
}  // namespace d_

}  // namespace hgl::audit_hgl::raise_temporal_branch_hgl::m_

template <>
struct hglrt::fields<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl::price_hgl};
};
template <>
struct hglrt::fields<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::d_::Quote_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::audit_hgl::raise_temporal_branch_hgl::m_::d_::Quote_hgl::price_hgl};
};
template <>
struct std::hash<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl>
{
    ::std::size_t operator()(const ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::d_::Quote_hgl>
{
    ::std::size_t operator()(const ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::d_::Quote_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Quote` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl>
{
    using schema = ::hgraph::NominalBundle<"audit.raise_temporal_branch", "Quote", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"price", ::hgraph::Int>>;
    static constexpr auto members = ::hglrt::fields<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl>
{
    static constexpr ::std::string_view name = "audit.raise_temporal_branch::Quote";
    static constexpr ::std::array<::std::string_view, 1> fields{"price"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::d_::Quote_hgl>
{
    static constexpr ::std::string_view name = "delta<audit.raise_temporal_branch::Quote>";
    static constexpr ::std::array<::std::string_view, 1> fields{"price"};
    static constexpr bool delta = true;
};

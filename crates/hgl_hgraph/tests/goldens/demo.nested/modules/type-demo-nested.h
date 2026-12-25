// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>

namespace hgl::demo_hgl::nested_hgl::m_
{

struct Basket_hgl;
namespace d_
{
struct Basket_hgl;
}  // namespace d_
}  // namespace hgl::demo_hgl::nested_hgl::m_

template <>
struct hglrt::delta_of<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>
{
    using type = ::hgl::demo_hgl::nested_hgl::m_::d_::Basket_hgl;
};

namespace hgl::demo_hgl::nested_hgl::m_
{

// struct Basket (TYPE-3), module demo.nested, line 128
struct Basket_hgl
{
    ::hgraph::Str name_hgl;
    ::hglrt::list<::hgraph::Int> counts_hgl;

    friend bool operator==(const struct Basket_hgl&, const struct Basket_hgl&) = default;
};

namespace d_
{
// delta<Basket> (TYPE-16)
struct Basket_hgl
{
    ::std::optional<::hgraph::Str> name_hgl;
    ::std::optional<::hglrt::list_delta<::hglrt::list<::hgraph::Int>>> counts_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Basket_hgl&, const struct Basket_hgl&) = default;
};
}  // namespace d_

}  // namespace hgl::demo_hgl::nested_hgl::m_

template <>
struct hglrt::fields<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::nested_hgl::m_::Basket_hgl::name_hgl, &::hgl::demo_hgl::nested_hgl::m_::Basket_hgl::counts_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::nested_hgl::m_::d_::Basket_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::nested_hgl::m_::d_::Basket_hgl::name_hgl, &::hgl::demo_hgl::nested_hgl::m_::d_::Basket_hgl::counts_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::nested_hgl::m_::Basket_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::nested_hgl::m_::d_::Basket_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::nested_hgl::m_::d_::Basket_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Basket` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.nested", "Basket", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"name", ::hgraph::Str>, ::hgraph::Field<"counts", ::hglrt::list_value<::hgraph::Int>>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>
{
    static constexpr ::std::string_view name = "demo.nested::Basket";
    static constexpr ::std::array<::std::string_view, 2> fields{"name", "counts"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::nested_hgl::m_::d_::Basket_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.nested::Basket>";
    static constexpr ::std::array<::std::string_view, 2> fields{"name", "counts"};
    static constexpr bool delta = true;
};

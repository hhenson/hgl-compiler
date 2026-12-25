// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>

namespace hgl::demo_hgl::configurations_hgl::m_
{

struct Holder_hgl;
struct Tagged_hgl;
struct Noted_hgl;
struct Scale_hgl;
struct NestedScale_hgl;
struct TaggedScale_hgl;
namespace d_
{
struct Holder_hgl;
struct Tagged_hgl;
struct Noted_hgl;
struct Scale_hgl;
struct NestedScale_hgl;
struct TaggedScale_hgl;
}  // namespace d_
}  // namespace hgl::demo_hgl::configurations_hgl::m_

template <>
struct hglrt::delta_of<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl>
{
    using type = ::hgl::demo_hgl::configurations_hgl::m_::d_::Holder_hgl;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl>
{
    using type = ::hgl::demo_hgl::configurations_hgl::m_::d_::Tagged_hgl;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::configurations_hgl::m_::Noted_hgl>
{
    using type = ::hgl::demo_hgl::configurations_hgl::m_::d_::Noted_hgl;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>
{
    using type = ::hgl::demo_hgl::configurations_hgl::m_::d_::Scale_hgl;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl>
{
    using type = ::hgl::demo_hgl::configurations_hgl::m_::d_::NestedScale_hgl;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::configurations_hgl::m_::TaggedScale_hgl>
{
    using type = ::hgl::demo_hgl::configurations_hgl::m_::d_::TaggedScale_hgl;
};

namespace hgl::demo_hgl::configurations_hgl::m_
{

// struct Holder (TYPE-3), module demo.configurations, line 8
struct Holder_hgl
{
    ::hglrt::list<::hgraph::Int> xs_hgl;
    ::hgraph::Int n_hgl;

    friend bool operator==(const struct Holder_hgl&, const struct Holder_hgl&) = default;
};

namespace d_
{
// delta<Holder> (TYPE-16)
struct Holder_hgl
{
    ::std::optional<::hglrt::list_delta<::hglrt::list<::hgraph::Int>>> xs_hgl;
    ::std::optional<::hgraph::Int> n_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Holder_hgl&, const struct Holder_hgl&) = default;
};
}  // namespace d_

// struct Tagged (TYPE-3), module demo.configurations, line 13
struct Tagged_hgl
{
    ::hglrt::set<::hgraph::Int> tags_hgl;
    ::hgraph::Int n_hgl;

    friend bool operator==(const struct Tagged_hgl&, const struct Tagged_hgl&) = default;
};

namespace d_
{
// delta<Tagged> (TYPE-16)
struct Tagged_hgl
{
    ::std::optional<::hglrt::set_delta<::hgraph::Int>> tags_hgl;
    ::std::optional<::hgraph::Int> n_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Tagged_hgl&, const struct Tagged_hgl&) = default;
};
}  // namespace d_

// struct Noted (TYPE-3), module demo.configurations, line 18
struct Noted_hgl
{
    ::hgraph::Int bid_hgl;
    ::std::optional<::hgraph::Str> note_hgl;

    friend bool operator==(const struct Noted_hgl&, const struct Noted_hgl&) = default;
};

namespace d_
{
// delta<Noted> (TYPE-16)
struct Noted_hgl
{
    ::std::optional<::hgraph::Int> bid_hgl;
    ::std::optional<::hglrt::nullable_delta<::hgraph::Str, ::hgraph::Str>> note_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Noted_hgl&, const struct Noted_hgl&) = default;
};
}  // namespace d_

// struct Scale (TYPE-3), module demo.configurations, line 23
struct Scale_hgl
{
    ::hgraph::Float factor_hgl;
    ::hgraph::Str label_hgl;

    friend bool operator==(const struct Scale_hgl&, const struct Scale_hgl&) = default;
};

namespace d_
{
// delta<Scale> (TYPE-16)
struct Scale_hgl
{
    ::std::optional<::hgraph::Float> factor_hgl;
    ::std::optional<::hgraph::Str> label_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Scale_hgl&, const struct Scale_hgl&) = default;
};
}  // namespace d_

// struct NestedScale (TYPE-3), module demo.configurations, line 28
struct NestedScale_hgl
{
    ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl scale_hgl;
    ::hglrt::list<::hgraph::Float> weights_hgl;

    friend bool operator==(const struct NestedScale_hgl&, const struct NestedScale_hgl&) = default;
};

namespace d_
{
// delta<NestedScale> (TYPE-16)
struct NestedScale_hgl
{
    ::std::optional<::hgl::demo_hgl::configurations_hgl::m_::d_::Scale_hgl> scale_hgl;
    ::std::optional<::hglrt::list_delta<::hglrt::list<::hgraph::Float>>> weights_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct NestedScale_hgl&, const struct NestedScale_hgl&) = default;
};
}  // namespace d_

// struct TaggedScale (TYPE-3), module demo.configurations, line 33
struct TaggedScale_hgl
{
    ::hglrt::set<::hglrt::set<::hgraph::Int>> tags_hgl;
    ::hgraph::Float factor_hgl;

    friend bool operator==(const struct TaggedScale_hgl&, const struct TaggedScale_hgl&) = default;
};

namespace d_
{
// delta<TaggedScale> (TYPE-16)
struct TaggedScale_hgl
{
    ::std::optional<::hglrt::set_delta<::hglrt::set<::hgraph::Int>>> tags_hgl;
    ::std::optional<::hgraph::Float> factor_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct TaggedScale_hgl&, const struct TaggedScale_hgl&) = default;
};
}  // namespace d_

}  // namespace hgl::demo_hgl::configurations_hgl::m_

template <>
struct hglrt::fields<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl::xs_hgl, &::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl::n_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::configurations_hgl::m_::d_::Holder_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::configurations_hgl::m_::d_::Holder_hgl::xs_hgl, &::hgl::demo_hgl::configurations_hgl::m_::d_::Holder_hgl::n_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::configurations_hgl::m_::d_::Holder_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::configurations_hgl::m_::d_::Holder_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Holder` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.configurations", "Holder", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"xs", ::hglrt::list_value<::hgraph::Int>>, ::hgraph::Field<"n", ::hgraph::Int>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl>
{
    static constexpr ::std::string_view name = "demo.configurations::Holder";
    static constexpr ::std::array<::std::string_view, 2> fields{"xs", "n"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::configurations_hgl::m_::d_::Holder_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.configurations::Holder>";
    static constexpr ::std::array<::std::string_view, 2> fields{"xs", "n"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl::tags_hgl, &::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl::n_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::configurations_hgl::m_::d_::Tagged_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::configurations_hgl::m_::d_::Tagged_hgl::tags_hgl, &::hgl::demo_hgl::configurations_hgl::m_::d_::Tagged_hgl::n_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::configurations_hgl::m_::d_::Tagged_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::configurations_hgl::m_::d_::Tagged_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Tagged` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.configurations", "Tagged", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"tags", ::hgraph::Set<::hgraph::Int>>, ::hgraph::Field<"n", ::hgraph::Int>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl>
{
    static constexpr ::std::string_view name = "demo.configurations::Tagged";
    static constexpr ::std::array<::std::string_view, 2> fields{"tags", "n"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::configurations_hgl::m_::d_::Tagged_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.configurations::Tagged>";
    static constexpr ::std::array<::std::string_view, 2> fields{"tags", "n"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo_hgl::configurations_hgl::m_::Noted_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::configurations_hgl::m_::Noted_hgl::bid_hgl, &::hgl::demo_hgl::configurations_hgl::m_::Noted_hgl::note_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::configurations_hgl::m_::d_::Noted_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::configurations_hgl::m_::d_::Noted_hgl::bid_hgl, &::hgl::demo_hgl::configurations_hgl::m_::d_::Noted_hgl::note_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::configurations_hgl::m_::Noted_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::configurations_hgl::m_::Noted_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::configurations_hgl::m_::d_::Noted_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::configurations_hgl::m_::d_::Noted_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Noted` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::configurations_hgl::m_::Noted_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.configurations", "Noted", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"bid", ::hgraph::Int>, ::hgraph::Field<"note", ::hgraph::Optional<::hgraph::Str>>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::configurations_hgl::m_::Noted_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::configurations_hgl::m_::Noted_hgl>
{
    static constexpr ::std::string_view name = "demo.configurations::Noted";
    static constexpr ::std::array<::std::string_view, 2> fields{"bid", "note"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::configurations_hgl::m_::d_::Noted_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.configurations::Noted>";
    static constexpr ::std::array<::std::string_view, 2> fields{"bid", "note"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl::factor_hgl, &::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl::label_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::configurations_hgl::m_::d_::Scale_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::configurations_hgl::m_::d_::Scale_hgl::factor_hgl, &::hgl::demo_hgl::configurations_hgl::m_::d_::Scale_hgl::label_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::configurations_hgl::m_::d_::Scale_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::configurations_hgl::m_::d_::Scale_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Scale` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.configurations", "Scale", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"factor", ::hgraph::Float>, ::hgraph::Field<"label", ::hgraph::Str>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>
{
    static constexpr ::std::string_view name = "demo.configurations::Scale";
    static constexpr ::std::array<::std::string_view, 2> fields{"factor", "label"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::configurations_hgl::m_::d_::Scale_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.configurations::Scale>";
    static constexpr ::std::array<::std::string_view, 2> fields{"factor", "label"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl::scale_hgl, &::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl::weights_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::configurations_hgl::m_::d_::NestedScale_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::configurations_hgl::m_::d_::NestedScale_hgl::scale_hgl, &::hgl::demo_hgl::configurations_hgl::m_::d_::NestedScale_hgl::weights_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::configurations_hgl::m_::d_::NestedScale_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::configurations_hgl::m_::d_::NestedScale_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `NestedScale` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.configurations", "NestedScale", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"scale", ::hgraph::native_bundle<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>::schema>, ::hgraph::Field<"weights", ::hglrt::list_value<::hgraph::Float>>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl>
{
    static constexpr ::std::string_view name = "demo.configurations::NestedScale";
    static constexpr ::std::array<::std::string_view, 2> fields{"scale", "weights"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::configurations_hgl::m_::d_::NestedScale_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.configurations::NestedScale>";
    static constexpr ::std::array<::std::string_view, 2> fields{"scale", "weights"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo_hgl::configurations_hgl::m_::TaggedScale_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::configurations_hgl::m_::TaggedScale_hgl::tags_hgl, &::hgl::demo_hgl::configurations_hgl::m_::TaggedScale_hgl::factor_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::configurations_hgl::m_::d_::TaggedScale_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::configurations_hgl::m_::d_::TaggedScale_hgl::tags_hgl, &::hgl::demo_hgl::configurations_hgl::m_::d_::TaggedScale_hgl::factor_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::configurations_hgl::m_::TaggedScale_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::configurations_hgl::m_::TaggedScale_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::configurations_hgl::m_::d_::TaggedScale_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::configurations_hgl::m_::d_::TaggedScale_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::configurations_hgl::m_::TaggedScale_hgl>
{
    static constexpr bool is_concrete() noexcept { return true; }
    static const ::hgraph::ValueTypeMetaData* value_meta() { return ::hglrt::detail::named_scalar_meta<::hgl::demo_hgl::configurations_hgl::m_::TaggedScale_hgl>(); }
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::configurations_hgl::m_::TaggedScale_hgl>
{
    static constexpr ::std::string_view name = "demo.configurations::TaggedScale";
    static constexpr ::std::array<::std::string_view, 2> fields{"tags", "factor"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::configurations_hgl::m_::d_::TaggedScale_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.configurations::TaggedScale>";
    static constexpr ::std::array<::std::string_view, 2> fields{"tags", "factor"};
    static constexpr bool delta = true;
};

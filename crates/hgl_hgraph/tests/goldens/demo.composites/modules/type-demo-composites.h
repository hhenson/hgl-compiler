// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>

namespace hgl::demo_hgl::composites_hgl::m_
{

// enum Side (TYPE-7)
enum class Side_hgl
{
    buy_hgl,
    sell_hgl,
};
constexpr ::hglrt::EnumNames<Side_hgl, 2> hgl_enum(Side_hgl) noexcept
{
    return {"demo.composites::Side", {{Side_hgl::buy_hgl, "buy"}, {Side_hgl::sell_hgl, "sell"}}, {0, 5}};
}

struct Point_hgl;
struct Line_hgl;
struct Tag_hgl;
struct Book_hgl;
template <class T_p_>
struct Box_hgl;
struct Empty_hgl;
template <::hgl::demo_hgl::composites_hgl::m_::Side_hgl side_p_>
struct Sided_hgl;
struct Outcome_hgl;
struct Flags_hgl;
class Base_hgl;
class Shape_hgl;
struct Round_hgl;
template <class T_p_>
struct Tagged_hgl;
class Noted_hgl;
struct Memo_hgl;
template <class T_p_>
class Holder_hgl;
template <::hgraph::Int n_p_>
class Sized_hgl;
struct Pair_hgl;
struct std_hgl;
struct Stocked_hgl;
template <class T_p_>
struct Shelf_hgl;
template <class T_p_>
class Slot_hgl;
struct Filled_hgl;
struct Reading_hgl;
namespace d_
{
struct Point_hgl;
struct Line_hgl;
struct Tag_hgl;
struct Book_hgl;
template <class T_p_>
struct Box_hgl;
struct Empty_hgl;
template <::hgl::demo_hgl::composites_hgl::m_::Side_hgl side_p_>
struct Sided_hgl;
struct Outcome_hgl;
struct Flags_hgl;
struct Base_hgl;
struct Shape_hgl;
struct Round_hgl;
template <class T_p_>
struct Tagged_hgl;
struct Noted_hgl;
struct Memo_hgl;
template <class T_p_>
struct Holder_hgl;
template <::hgraph::Int n_p_>
struct Sized_hgl;
struct Pair_hgl;
struct std_hgl;
struct Stocked_hgl;
template <class T_p_>
struct Shelf_hgl;
template <class T_p_>
struct Slot_hgl;
struct Filled_hgl;
struct Reading_hgl;
}  // namespace d_
}  // namespace hgl::demo_hgl::composites_hgl::m_

template <>
struct hglrt::delta_of<::hgl::demo_hgl::composites_hgl::m_::Point_hgl>
{
    using type = ::hgl::demo_hgl::composites_hgl::m_::d_::Point_hgl;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::composites_hgl::m_::Line_hgl>
{
    using type = ::hgl::demo_hgl::composites_hgl::m_::d_::Line_hgl;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::composites_hgl::m_::Tag_hgl>
{
    using type = ::hgl::demo_hgl::composites_hgl::m_::d_::Tag_hgl;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::composites_hgl::m_::Book_hgl>
{
    using type = ::hgl::demo_hgl::composites_hgl::m_::d_::Book_hgl;
};
template <class T_p_>
struct hglrt::delta_of<::hgl::demo_hgl::composites_hgl::m_::Box_hgl<T_p_>>
{
    using type = ::hgl::demo_hgl::composites_hgl::m_::d_::Box_hgl<T_p_>;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::composites_hgl::m_::Empty_hgl>
{
    using type = ::hgl::demo_hgl::composites_hgl::m_::d_::Empty_hgl;
};
template <::hgl::demo_hgl::composites_hgl::m_::Side_hgl side_p_>
struct hglrt::delta_of<::hgl::demo_hgl::composites_hgl::m_::Sided_hgl<side_p_>>
{
    using type = ::hgl::demo_hgl::composites_hgl::m_::d_::Sided_hgl<side_p_>;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::composites_hgl::m_::Outcome_hgl>
{
    using type = ::hgl::demo_hgl::composites_hgl::m_::d_::Outcome_hgl;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::composites_hgl::m_::Flags_hgl>
{
    using type = ::hgl::demo_hgl::composites_hgl::m_::d_::Flags_hgl;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::composites_hgl::m_::Base_hgl>
{
    using type = ::hgl::demo_hgl::composites_hgl::m_::d_::Base_hgl;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::composites_hgl::m_::Shape_hgl>
{
    using type = ::hgl::demo_hgl::composites_hgl::m_::d_::Shape_hgl;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::composites_hgl::m_::Round_hgl>
{
    using type = ::hgl::demo_hgl::composites_hgl::m_::d_::Round_hgl;
};
template <>
struct hglrt::parents<::hgl::demo_hgl::composites_hgl::m_::Round_hgl>
{
    using type = ::std::tuple<::hgl::demo_hgl::composites_hgl::m_::Shape_hgl, ::hgl::demo_hgl::composites_hgl::m_::Base_hgl>;
};
template <class T_p_>
struct hglrt::delta_of<::hgl::demo_hgl::composites_hgl::m_::Tagged_hgl<T_p_>>
{
    using type = ::hgl::demo_hgl::composites_hgl::m_::d_::Tagged_hgl<T_p_>;
};
template <class T_p_>
struct hglrt::parents<::hgl::demo_hgl::composites_hgl::m_::Tagged_hgl<T_p_>>
{
    using type = ::std::tuple<::hgl::demo_hgl::composites_hgl::m_::Shape_hgl, ::hgl::demo_hgl::composites_hgl::m_::Base_hgl>;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::composites_hgl::m_::Noted_hgl>
{
    using type = ::hgl::demo_hgl::composites_hgl::m_::d_::Noted_hgl;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::composites_hgl::m_::Memo_hgl>
{
    using type = ::hgl::demo_hgl::composites_hgl::m_::d_::Memo_hgl;
};
template <>
struct hglrt::parents<::hgl::demo_hgl::composites_hgl::m_::Memo_hgl>
{
    using type = ::std::tuple<::hgl::demo_hgl::composites_hgl::m_::Noted_hgl>;
};
template <class T_p_>
struct hglrt::delta_of<::hgl::demo_hgl::composites_hgl::m_::Holder_hgl<T_p_>>
{
    using type = ::hgl::demo_hgl::composites_hgl::m_::d_::Holder_hgl<T_p_>;
};
template <::hgraph::Int n_p_>
struct hglrt::delta_of<::hgl::demo_hgl::composites_hgl::m_::Sized_hgl<n_p_>>
{
    using type = ::hgl::demo_hgl::composites_hgl::m_::d_::Sized_hgl<n_p_>;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::composites_hgl::m_::Pair_hgl>
{
    using type = ::hgl::demo_hgl::composites_hgl::m_::d_::Pair_hgl;
};
template <>
struct hglrt::parents<::hgl::demo_hgl::composites_hgl::m_::Pair_hgl>
{
    using type = ::std::tuple<::hgl::demo_hgl::composites_hgl::m_::Sized_hgl<2>, ::hgl::demo_hgl::composites_hgl::m_::Holder_hgl<::std::array<::hgraph::Int, 2>>>;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::composites_hgl::m_::std_hgl>
{
    using type = ::hgl::demo_hgl::composites_hgl::m_::d_::std_hgl;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::composites_hgl::m_::Stocked_hgl>
{
    using type = ::hgl::demo_hgl::composites_hgl::m_::d_::Stocked_hgl;
};
template <class T_p_>
struct hglrt::delta_of<::hgl::demo_hgl::composites_hgl::m_::Shelf_hgl<T_p_>>
{
    using type = ::hgl::demo_hgl::composites_hgl::m_::d_::Shelf_hgl<T_p_>;
};
template <class T_p_>
struct hglrt::delta_of<::hgl::demo_hgl::composites_hgl::m_::Slot_hgl<T_p_>>
{
    using type = ::hgl::demo_hgl::composites_hgl::m_::d_::Slot_hgl<T_p_>;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::composites_hgl::m_::Filled_hgl>
{
    using type = ::hgl::demo_hgl::composites_hgl::m_::d_::Filled_hgl;
};
template <>
struct hglrt::parents<::hgl::demo_hgl::composites_hgl::m_::Filled_hgl>
{
    using type = ::std::tuple<::hgl::demo_hgl::composites_hgl::m_::Slot_hgl<::hglrt::list<::hgraph::Int>>>;
};
template <>
struct hglrt::delta_of<::hgl::demo_hgl::composites_hgl::m_::Reading_hgl>
{
    using type = ::hgl::demo_hgl::composites_hgl::m_::d_::Reading_hgl;
};

namespace hgl::demo_hgl::composites_hgl::m_
{

// struct Point (TYPE-3), module demo.composites, line 17
struct Point_hgl
{
    ::hgraph::Float x_hgl;
    ::hgraph::Float y_hgl;

    friend bool operator==(const struct Point_hgl&, const struct Point_hgl&) = default;
};

namespace d_
{
// delta<Point> (TYPE-16)
struct Point_hgl
{
    ::std::optional<::hgraph::Float> x_hgl;
    ::std::optional<::hgraph::Float> y_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Point_hgl&, const struct Point_hgl&) = default;
};
}  // namespace d_

// struct Line (TYPE-3), module demo.composites, line 10
struct Line_hgl
{
    ::hgl::demo_hgl::composites_hgl::m_::Point_hgl start_hgl;
    ::hgl::demo_hgl::composites_hgl::m_::Point_hgl end_hgl;
    ::hgraph::Int class_hgl;
    ::std::optional<::hgraph::Str> note_hgl;

    friend bool operator==(const struct Line_hgl&, const struct Line_hgl&) = default;
};

namespace d_
{
// delta<Line> (TYPE-16)
struct Line_hgl
{
    ::std::optional<::hgl::demo_hgl::composites_hgl::m_::d_::Point_hgl> start_hgl;
    ::std::optional<::hgl::demo_hgl::composites_hgl::m_::d_::Point_hgl> end_hgl;
    ::std::optional<::hgraph::Int> class_hgl;
    ::std::optional<::hglrt::nullable_delta<::hgraph::Str, ::hgraph::Str>> note_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Line_hgl&, const struct Line_hgl&) = default;
};
}  // namespace d_

// struct Tag (TYPE-3), module demo.composites, line 22
struct Tag_hgl
{
    ::hgraph::Str name_hgl;
    ::hgraph::Int rank_hgl;

    friend bool operator==(const struct Tag_hgl&, const struct Tag_hgl&) = default;
};

namespace d_
{
// delta<Tag> (TYPE-16)
struct Tag_hgl
{
    ::std::optional<::hgraph::Str> name_hgl;
    ::std::optional<::hgraph::Int> rank_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Tag_hgl&, const struct Tag_hgl&) = default;
};
}  // namespace d_

// struct Book (TYPE-3), module demo.composites, line 27
struct Book_hgl
{
    ::hgraph::Str owner_hgl;
    ::hglrt::set<::hgraph::Str> tags_hgl;
    ::hglrt::dict<::hgraph::Str, ::hgraph::Int> prices_hgl;
    ::std::optional<::hgl::demo_hgl::composites_hgl::m_::Side_hgl> side_hgl;
    ::hglrt::list<::hgl::demo_hgl::composites_hgl::m_::Point_hgl> points_hgl;

    friend bool operator==(const struct Book_hgl&, const struct Book_hgl&) = default;
};

namespace d_
{
// delta<Book> (TYPE-16)
struct Book_hgl
{
    ::std::optional<::hgraph::Str> owner_hgl;
    ::std::optional<::hglrt::set_delta<::hgraph::Str>> tags_hgl;
    ::std::optional<::hglrt::dict_delta<::hgraph::Str, ::hgraph::Int>> prices_hgl;
    ::std::optional<::hglrt::nullable_delta<::hgl::demo_hgl::composites_hgl::m_::Side_hgl, ::hgl::demo_hgl::composites_hgl::m_::Side_hgl>> side_hgl;
    ::std::optional<::hglrt::list_delta<::hglrt::list<::hgl::demo_hgl::composites_hgl::m_::Point_hgl>>> points_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Book_hgl&, const struct Book_hgl&) = default;
};
}  // namespace d_

// struct Box (TYPE-3), module demo.composites, line 35
template <class T_p_>
struct Box_hgl
{
    T_p_ value_hgl;
    ::hgraph::Int count_hgl;

    friend bool operator==(const struct Box_hgl&, const struct Box_hgl&) = default;
};

namespace d_
{
// delta<Box> (TYPE-16)
template <class T_p_>
struct Box_hgl
{
    ::std::optional<::hglrt::delta_t<T_p_>> value_hgl;
    ::std::optional<::hgraph::Int> count_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Box_hgl&, const struct Box_hgl&) = default;
};
}  // namespace d_

// struct Empty (TYPE-3), module demo.composites, line 40
struct Empty_hgl
{
    friend bool operator==(const struct Empty_hgl&, const struct Empty_hgl&) = default;
};

namespace d_
{
// delta<Empty> (TYPE-16)
struct Empty_hgl
{
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Empty_hgl&, const struct Empty_hgl&) = default;
};
}  // namespace d_

// struct Sided (TYPE-3), module demo.composites, line 43
template <::hgl::demo_hgl::composites_hgl::m_::Side_hgl side_p_>
struct Sided_hgl
{
    ::hgraph::Int count_hgl;

    friend bool operator==(const struct Sided_hgl&, const struct Sided_hgl&) = default;
};

namespace d_
{
// delta<Sided> (TYPE-16)
template <::hgl::demo_hgl::composites_hgl::m_::Side_hgl side_p_>
struct Sided_hgl
{
    ::std::optional<::hgraph::Int> count_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Sided_hgl&, const struct Sided_hgl&) = default;
};
}  // namespace d_

// struct Outcome (TYPE-3), module demo.composites, line 48
struct Outcome_hgl
{
    ::std::expected<::hgraph::Int, ::hgraph::Str> kept_hgl;

    friend bool operator==(const struct Outcome_hgl&, const struct Outcome_hgl&) = default;
};

namespace d_
{
// delta<Outcome> (TYPE-16)
struct Outcome_hgl
{
    ::std::optional<::std::expected<::hgraph::Int, ::hgraph::Str>> kept_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Outcome_hgl&, const struct Outcome_hgl&) = default;
};
}  // namespace d_

// struct Flags (TYPE-3), module demo.composites, line 52
struct Flags_hgl
{
    ::hglrt::list<::hgraph::Bool> on_hgl;
    ::hgraph::Bool first_hgl;

    friend bool operator==(const struct Flags_hgl&, const struct Flags_hgl&) = default;
};

namespace d_
{
// delta<Flags> (TYPE-16)
struct Flags_hgl
{
    ::std::optional<::hglrt::list_delta<::hglrt::list<::hgraph::Bool>>> on_hgl;
    ::std::optional<::hgraph::Bool> first_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Flags_hgl&, const struct Flags_hgl&) = default;
};
}  // namespace d_

// abstract struct Base (TYPE-3), module demo.composites, line 59
class Base_hgl
{
  public:
    struct of_ : ::hglrt::held_value
    {
        [[nodiscard]] virtual ::hgraph::Value bundle_() const = 0;
        [[nodiscard]] virtual const ::hgraph::Int& id_hgl() const = 0;
        [[nodiscard]] virtual ::hgraph::Int& id_hgl_place_() = 0;
    };
    template <class S_>
    struct as_ final : ::hglrt::held_as<of_, S_>
    {
        using ::hglrt::held_as<of_, S_>::held_as;
        [[nodiscard]] ::hgraph::Value bundle_() const override { return ::hglrt::detail::leaf_bundle(this->held_); }
        [[nodiscard]] const ::hgraph::Int& id_hgl() const override { return this->held_.id_hgl; }
        [[nodiscard]] ::hgraph::Int& id_hgl_place_() override { return this->held_.id_hgl; }
        [[nodiscard]] ::std::shared_ptr<::hglrt::held_value> copy_() const override { return ::std::make_shared<as_>(this->held_); }
    };

    Base_hgl() = default;
    template <class S_>
        requires ::hglrt::inherits<S_, Base_hgl>
    Base_hgl(S_ value_) : held_{::std::make_shared<as_<S_>>(::std::move(value_))}
    {
        ::hglrt::detail::register_leaf<S_>();
    }

    [[nodiscard]] const ::hgraph::Int& id_hgl() const { return held_->id_hgl(); }
    [[nodiscard]] ::hgraph::Int& id_hgl_place_() { return ::hglrt::owned(held_).id_hgl_place_(); }
    friend bool operator==(const Base_hgl& lhs_, const Base_hgl& rhs_) { return lhs_.held_ && rhs_.held_ ? lhs_.held_->equal_(*rhs_.held_) : !lhs_.held_ && !rhs_.held_; }

    ::hglrt::shared_held<of_> held_;
};

namespace d_
{
// delta<Base> (TYPE-16)
struct Base_hgl
{
    ::std::optional<::hgraph::Int> id_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Base_hgl&, const struct Base_hgl&) = default;
};
}  // namespace d_

// abstract struct Shape (TYPE-3), module demo.composites, line 63
class Shape_hgl
{
  public:
    struct of_ : ::hglrt::held_value
    {
        [[nodiscard]] virtual ::hgraph::Value bundle_() const = 0;
        [[nodiscard]] virtual const ::hgraph::Int& id_hgl() const = 0;
        [[nodiscard]] virtual ::hgraph::Int& id_hgl_place_() = 0;
        [[nodiscard]] virtual const ::hgraph::Str& name_hgl() const = 0;
        [[nodiscard]] virtual ::hgraph::Str& name_hgl_place_() = 0;
        [[nodiscard]] virtual ::hgl::demo_hgl::composites_hgl::m_::Base_hgl as_0_() const = 0;
    };
    template <class S_>
    struct as_ final : ::hglrt::held_as<of_, S_>
    {
        using ::hglrt::held_as<of_, S_>::held_as;
        [[nodiscard]] ::hgraph::Value bundle_() const override { return ::hglrt::detail::leaf_bundle(this->held_); }
        [[nodiscard]] const ::hgraph::Int& id_hgl() const override { return this->held_.id_hgl; }
        [[nodiscard]] ::hgraph::Int& id_hgl_place_() override { return this->held_.id_hgl; }
        [[nodiscard]] const ::hgraph::Str& name_hgl() const override { return this->held_.name_hgl; }
        [[nodiscard]] ::hgraph::Str& name_hgl_place_() override { return this->held_.name_hgl; }
        [[nodiscard]] ::std::shared_ptr<::hglrt::held_value> copy_() const override { return ::std::make_shared<as_>(this->held_); }
        [[nodiscard]] ::hgl::demo_hgl::composites_hgl::m_::Base_hgl as_0_() const override { return ::hgl::demo_hgl::composites_hgl::m_::Base_hgl(this->held_); }
    };

    Shape_hgl() = default;
    template <class S_>
        requires ::hglrt::inherits<S_, Shape_hgl>
    Shape_hgl(S_ value_) : held_{::std::make_shared<as_<S_>>(::std::move(value_))}
    {
        ::hglrt::detail::register_leaf<S_>();
    }

    [[nodiscard]] const ::hgraph::Int& id_hgl() const { return held_->id_hgl(); }
    [[nodiscard]] ::hgraph::Int& id_hgl_place_() { return ::hglrt::owned(held_).id_hgl_place_(); }
    [[nodiscard]] const ::hgraph::Str& name_hgl() const { return held_->name_hgl(); }
    [[nodiscard]] ::hgraph::Str& name_hgl_place_() { return ::hglrt::owned(held_).name_hgl_place_(); }
    operator ::hgl::demo_hgl::composites_hgl::m_::Base_hgl() const { return held_->as_0_(); }
    friend bool operator==(const Shape_hgl& lhs_, const Shape_hgl& rhs_) { return lhs_.held_ && rhs_.held_ ? lhs_.held_->equal_(*rhs_.held_) : !lhs_.held_ && !rhs_.held_; }

    ::hglrt::shared_held<of_> held_;
};

namespace d_
{
// delta<Shape> (TYPE-16)
struct Shape_hgl
{
    ::std::optional<::hgraph::Int> id_hgl;
    ::std::optional<::hgraph::Str> name_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Shape_hgl&, const struct Shape_hgl&) = default;
};
}  // namespace d_

// struct Round (TYPE-3), module demo.composites, line 67
struct Round_hgl
{
    ::hgraph::Int id_hgl;
    ::hgraph::Str name_hgl;
    ::hgraph::Float radius_hgl;

    friend bool operator==(const struct Round_hgl&, const struct Round_hgl&) = default;
};

namespace d_
{
// delta<Round> (TYPE-16)
struct Round_hgl
{
    ::std::optional<::hgraph::Int> id_hgl;
    ::std::optional<::hgraph::Str> name_hgl;
    ::std::optional<::hgraph::Float> radius_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Round_hgl&, const struct Round_hgl&) = default;
};
}  // namespace d_

// struct Tagged (TYPE-3), module demo.composites, line 71
template <class T_p_>
struct Tagged_hgl
{
    ::hgraph::Int id_hgl;
    ::hgraph::Str name_hgl;
    T_p_ tag_hgl;

    friend bool operator==(const struct Tagged_hgl&, const struct Tagged_hgl&) = default;
};

namespace d_
{
// delta<Tagged> (TYPE-16)
template <class T_p_>
struct Tagged_hgl
{
    ::std::optional<::hgraph::Int> id_hgl;
    ::std::optional<::hgraph::Str> name_hgl;
    ::std::optional<::hglrt::delta_t<T_p_>> tag_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Tagged_hgl&, const struct Tagged_hgl&) = default;
};
}  // namespace d_

// abstract struct Noted (TYPE-3), module demo.composites, line 76
class Noted_hgl
{
  public:
    struct of_ : ::hglrt::held_value
    {
        [[nodiscard]] virtual ::hgraph::Value bundle_() const = 0;
        [[nodiscard]] virtual const ::std::optional<::hgraph::Str>& note_hgl() const = 0;
        [[nodiscard]] virtual ::std::optional<::hgraph::Str>& note_hgl_place_() = 0;
    };
    template <class S_>
    struct as_ final : ::hglrt::held_as<of_, S_>
    {
        using ::hglrt::held_as<of_, S_>::held_as;
        [[nodiscard]] ::hgraph::Value bundle_() const override { return ::hglrt::detail::leaf_bundle(this->held_); }
        [[nodiscard]] const ::std::optional<::hgraph::Str>& note_hgl() const override { return this->held_.note_hgl; }
        [[nodiscard]] ::std::optional<::hgraph::Str>& note_hgl_place_() override { return this->held_.note_hgl; }
        [[nodiscard]] ::std::shared_ptr<::hglrt::held_value> copy_() const override { return ::std::make_shared<as_>(this->held_); }
    };

    Noted_hgl() = default;
    template <class S_>
        requires ::hglrt::inherits<S_, Noted_hgl>
    Noted_hgl(S_ value_) : held_{::std::make_shared<as_<S_>>(::std::move(value_))}
    {
        ::hglrt::detail::register_leaf<S_>();
    }

    [[nodiscard]] const ::std::optional<::hgraph::Str>& note_hgl() const { return held_->note_hgl(); }
    [[nodiscard]] ::std::optional<::hgraph::Str>& note_hgl_place_() { return ::hglrt::owned(held_).note_hgl_place_(); }
    friend bool operator==(const Noted_hgl& lhs_, const Noted_hgl& rhs_) { return lhs_.held_ && rhs_.held_ ? lhs_.held_->equal_(*rhs_.held_) : !lhs_.held_ && !rhs_.held_; }

    ::hglrt::shared_held<of_> held_;
};

namespace d_
{
// delta<Noted> (TYPE-16)
struct Noted_hgl
{
    ::std::optional<::hglrt::nullable_delta<::hgraph::Str, ::hgraph::Str>> note_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Noted_hgl&, const struct Noted_hgl&) = default;
};
}  // namespace d_

// struct Memo (TYPE-3), module demo.composites, line 80
struct Memo_hgl
{
    ::std::optional<::hgraph::Str> note_hgl;

    friend bool operator==(const struct Memo_hgl&, const struct Memo_hgl&) = default;
};

namespace d_
{
// delta<Memo> (TYPE-16)
struct Memo_hgl
{
    ::std::optional<::hglrt::nullable_delta<::hgraph::Str, ::hgraph::Str>> note_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Memo_hgl&, const struct Memo_hgl&) = default;
};
}  // namespace d_

// abstract struct Holder (TYPE-3), module demo.composites, line 83
template <class T_p_>
class Holder_hgl
{
  public:
    struct of_ : ::hglrt::held_value
    {
        [[nodiscard]] virtual ::hgraph::Value bundle_() const = 0;
        [[nodiscard]] virtual const T_p_& value_hgl() const = 0;
        [[nodiscard]] virtual T_p_& value_hgl_place_() = 0;
    };
    template <class S_>
    struct as_ final : ::hglrt::held_as<of_, S_>
    {
        using ::hglrt::held_as<of_, S_>::held_as;
        [[nodiscard]] ::hgraph::Value bundle_() const override { return ::hglrt::detail::leaf_bundle(this->held_); }
        [[nodiscard]] const T_p_& value_hgl() const override { return this->held_.value_hgl; }
        [[nodiscard]] T_p_& value_hgl_place_() override { return this->held_.value_hgl; }
        [[nodiscard]] ::std::shared_ptr<::hglrt::held_value> copy_() const override { return ::std::make_shared<as_>(this->held_); }
    };

    Holder_hgl() = default;
    template <class S_>
        requires ::hglrt::inherits<S_, Holder_hgl>
    Holder_hgl(S_ value_) : held_{::std::make_shared<as_<S_>>(::std::move(value_))}
    {
        ::hglrt::detail::register_leaf<S_>();
    }

    [[nodiscard]] const T_p_& value_hgl() const { return held_->value_hgl(); }
    [[nodiscard]] T_p_& value_hgl_place_() { return ::hglrt::owned(held_).value_hgl_place_(); }
    friend bool operator==(const Holder_hgl& lhs_, const Holder_hgl& rhs_) { return lhs_.held_ && rhs_.held_ ? lhs_.held_->equal_(*rhs_.held_) : !lhs_.held_ && !rhs_.held_; }

    ::hglrt::shared_held<of_> held_;
};

namespace d_
{
// delta<Holder> (TYPE-16)
template <class T_p_>
struct Holder_hgl
{
    ::std::optional<::hglrt::delta_t<T_p_>> value_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Holder_hgl&, const struct Holder_hgl&) = default;
};
}  // namespace d_

// abstract struct Sized (TYPE-3), module demo.composites, line 87
template <::hgraph::Int n_p_>
class Sized_hgl
{
  public:
    struct of_ : ::hglrt::held_value
    {
        [[nodiscard]] virtual ::hgraph::Value bundle_() const = 0;
        [[nodiscard]] virtual const ::std::array<::hgraph::Int, n_p_>& value_hgl() const = 0;
        [[nodiscard]] virtual ::std::array<::hgraph::Int, n_p_>& value_hgl_place_() = 0;
        [[nodiscard]] virtual ::hgl::demo_hgl::composites_hgl::m_::Holder_hgl<::std::array<::hgraph::Int, n_p_>> as_0_() const = 0;
    };
    template <class S_>
    struct as_ final : ::hglrt::held_as<of_, S_>
    {
        using ::hglrt::held_as<of_, S_>::held_as;
        [[nodiscard]] ::hgraph::Value bundle_() const override { return ::hglrt::detail::leaf_bundle(this->held_); }
        [[nodiscard]] const ::std::array<::hgraph::Int, n_p_>& value_hgl() const override { return this->held_.value_hgl; }
        [[nodiscard]] ::std::array<::hgraph::Int, n_p_>& value_hgl_place_() override { return this->held_.value_hgl; }
        [[nodiscard]] ::std::shared_ptr<::hglrt::held_value> copy_() const override { return ::std::make_shared<as_>(this->held_); }
        [[nodiscard]] ::hgl::demo_hgl::composites_hgl::m_::Holder_hgl<::std::array<::hgraph::Int, n_p_>> as_0_() const override { return ::hgl::demo_hgl::composites_hgl::m_::Holder_hgl<::std::array<::hgraph::Int, n_p_>>(this->held_); }
    };

    Sized_hgl() = default;
    template <class S_>
        requires ::hglrt::inherits<S_, Sized_hgl>
    Sized_hgl(S_ value_) : held_{::std::make_shared<as_<S_>>(::std::move(value_))}
    {
        ::hglrt::detail::register_leaf<S_>();
    }

    [[nodiscard]] const ::std::array<::hgraph::Int, n_p_>& value_hgl() const { return held_->value_hgl(); }
    [[nodiscard]] ::std::array<::hgraph::Int, n_p_>& value_hgl_place_() { return ::hglrt::owned(held_).value_hgl_place_(); }
    operator ::hgl::demo_hgl::composites_hgl::m_::Holder_hgl<::std::array<::hgraph::Int, n_p_>>() const { return held_->as_0_(); }
    friend bool operator==(const Sized_hgl& lhs_, const Sized_hgl& rhs_) { return lhs_.held_ && rhs_.held_ ? lhs_.held_->equal_(*rhs_.held_) : !lhs_.held_ && !rhs_.held_; }

    ::hglrt::shared_held<of_> held_;
};

namespace d_
{
// delta<Sized> (TYPE-16)
template <::hgraph::Int n_p_>
struct Sized_hgl
{
    ::std::optional<::hglrt::list_delta<::std::array<::hgraph::Int, n_p_>>> value_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Sized_hgl&, const struct Sized_hgl&) = default;
};
}  // namespace d_

// struct Pair (TYPE-3), module demo.composites, line 89
struct Pair_hgl
{
    ::std::array<::hgraph::Int, 2> value_hgl;

    friend bool operator==(const struct Pair_hgl&, const struct Pair_hgl&) = default;
};

namespace d_
{
// delta<Pair> (TYPE-16)
struct Pair_hgl
{
    ::std::optional<::hglrt::list_delta<::std::array<::hgraph::Int, 2>>> value_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Pair_hgl&, const struct Pair_hgl&) = default;
};
}  // namespace d_

// struct std (TYPE-3), module demo.composites, line 95
struct std_hgl
{
    ::hgraph::Int x_hgl;

    friend bool operator==(const struct std_hgl&, const struct std_hgl&) = default;
};

namespace d_
{
// delta<std> (TYPE-16)
struct std_hgl
{
    ::std::optional<::hgraph::Int> x_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct std_hgl&, const struct std_hgl&) = default;
};
}  // namespace d_

// struct Stocked (TYPE-3), module demo.composites, line 102
struct Stocked_hgl
{
    ::std::optional<::hglrt::list<::hgraph::Int>> items_hgl;
    ::std::optional<::hglrt::set<::hgraph::Str>> tags_hgl;
    ::std::optional<::hglrt::dict<::hgraph::Str, ::hgraph::Int>> book_hgl;
    ::std::optional<::hglrt::list<::hgraph::Int>> kept_hgl;

    friend bool operator==(const struct Stocked_hgl&, const struct Stocked_hgl&) = default;
};

namespace d_
{
// delta<Stocked> (TYPE-16)
struct Stocked_hgl
{
    ::std::optional<::hglrt::nullable_delta<::hglrt::list<::hgraph::Int>, ::hglrt::list_delta<::hglrt::list<::hgraph::Int>>>> items_hgl;
    ::std::optional<::hglrt::nullable_delta<::hglrt::set<::hgraph::Str>, ::hglrt::set_delta<::hgraph::Str>>> tags_hgl;
    ::std::optional<::hglrt::nullable_delta<::hglrt::dict<::hgraph::Str, ::hgraph::Int>, ::hglrt::dict_delta<::hgraph::Str, ::hgraph::Int>>> book_hgl;
    ::std::optional<::hglrt::list<::hgraph::Int>> kept_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Stocked_hgl&, const struct Stocked_hgl&) = default;
};
}  // namespace d_

// struct Shelf (TYPE-3), module demo.composites, line 109
template <class T_p_>
struct Shelf_hgl
{
    ::std::optional<::hglrt::list<T_p_>> items_hgl;

    friend bool operator==(const struct Shelf_hgl&, const struct Shelf_hgl&) = default;
};

namespace d_
{
// delta<Shelf> (TYPE-16)
template <class T_p_>
struct Shelf_hgl
{
    ::std::optional<::hglrt::nullable_delta<::hglrt::list<::hglrt::held_t<T_p_>>, ::hglrt::list_delta<::hglrt::list<::hglrt::held_t<T_p_>>, ::hglrt::delta_t<T_p_>>>> items_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Shelf_hgl&, const struct Shelf_hgl&) = default;
};
}  // namespace d_

// abstract struct Slot (TYPE-3), module demo.composites, line 113
template <class T_p_>
class Slot_hgl
{
  public:
    struct of_ : ::hglrt::held_value
    {
        [[nodiscard]] virtual ::hgraph::Value bundle_() const = 0;
        [[nodiscard]] virtual const ::std::optional<T_p_>& held_hgl() const = 0;
        [[nodiscard]] virtual ::std::optional<T_p_>& held_hgl_place_() = 0;
    };
    template <class S_>
    struct as_ final : ::hglrt::held_as<of_, S_>
    {
        using ::hglrt::held_as<of_, S_>::held_as;
        [[nodiscard]] ::hgraph::Value bundle_() const override { return ::hglrt::detail::leaf_bundle(this->held_); }
        [[nodiscard]] const ::std::optional<T_p_>& held_hgl() const override { return this->held_.held_hgl; }
        [[nodiscard]] ::std::optional<T_p_>& held_hgl_place_() override { return this->held_.held_hgl; }
        [[nodiscard]] ::std::shared_ptr<::hglrt::held_value> copy_() const override { return ::std::make_shared<as_>(this->held_); }
    };

    Slot_hgl() = default;
    template <class S_>
        requires ::hglrt::inherits<S_, Slot_hgl>
    Slot_hgl(S_ value_) : held_{::std::make_shared<as_<S_>>(::std::move(value_))}
    {
        ::hglrt::detail::register_leaf<S_>();
    }

    [[nodiscard]] const ::std::optional<T_p_>& held_hgl() const { return held_->held_hgl(); }
    [[nodiscard]] ::std::optional<T_p_>& held_hgl_place_() { return ::hglrt::owned(held_).held_hgl_place_(); }
    friend bool operator==(const Slot_hgl& lhs_, const Slot_hgl& rhs_) { return lhs_.held_ && rhs_.held_ ? lhs_.held_->equal_(*rhs_.held_) : !lhs_.held_ && !rhs_.held_; }

    ::hglrt::shared_held<of_> held_;
};

namespace d_
{
// delta<Slot> (TYPE-16)
template <class T_p_>
struct Slot_hgl
{
    ::std::optional<::hglrt::nullable_delta<::hglrt::held_t<T_p_>, ::hglrt::delta_t<T_p_>>> held_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Slot_hgl&, const struct Slot_hgl&) = default;
};
}  // namespace d_

// struct Filled (TYPE-3), module demo.composites, line 117
struct Filled_hgl
{
    ::std::optional<::hglrt::list<::hgraph::Int>> held_hgl;

    friend bool operator==(const struct Filled_hgl&, const struct Filled_hgl&) = default;
};

namespace d_
{
// delta<Filled> (TYPE-16)
struct Filled_hgl
{
    ::std::optional<::hglrt::nullable_delta<::hglrt::list<::hgraph::Int>, ::hglrt::list_delta<::hglrt::list<::hgraph::Int>>>> held_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Filled_hgl&, const struct Filled_hgl&) = default;
};
}  // namespace d_

// struct Reading (TYPE-3), module demo.composites, line 123
struct Reading_hgl
{
    ::std::optional<::hgraph::Int> level_hgl;

    friend bool operator==(const struct Reading_hgl&, const struct Reading_hgl&) = default;
};

namespace d_
{
// delta<Reading> (TYPE-16)
struct Reading_hgl
{
    ::std::optional<::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>> level_hgl;
    ::hglrt::set<::hgraph::Str> removed_;

    friend bool operator==(const struct Reading_hgl&, const struct Reading_hgl&) = default;
};
}  // namespace d_

}  // namespace hgl::demo_hgl::composites_hgl::m_

template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Point_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::Point_hgl::x_hgl, &::hgl::demo_hgl::composites_hgl::m_::Point_hgl::y_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::d_::Point_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::d_::Point_hgl::x_hgl, &::hgl::demo_hgl::composites_hgl::m_::d_::Point_hgl::y_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::Point_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::Point_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::d_::Point_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::d_::Point_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Point` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::composites_hgl::m_::Point_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Point", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"x", ::hgraph::Float>, ::hgraph::Field<"y", ::hgraph::Float>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Point_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::Point_hgl>
{
    static constexpr ::std::string_view name = "demo.composites::Point";
    static constexpr ::std::array<::std::string_view, 2> fields{"x", "y"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::d_::Point_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.composites::Point>";
    static constexpr ::std::array<::std::string_view, 2> fields{"x", "y"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Line_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::Line_hgl::start_hgl, &::hgl::demo_hgl::composites_hgl::m_::Line_hgl::end_hgl, &::hgl::demo_hgl::composites_hgl::m_::Line_hgl::class_hgl, &::hgl::demo_hgl::composites_hgl::m_::Line_hgl::note_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::d_::Line_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::d_::Line_hgl::start_hgl, &::hgl::demo_hgl::composites_hgl::m_::d_::Line_hgl::end_hgl, &::hgl::demo_hgl::composites_hgl::m_::d_::Line_hgl::class_hgl, &::hgl::demo_hgl::composites_hgl::m_::d_::Line_hgl::note_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::Line_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::Line_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::d_::Line_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::d_::Line_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Line` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::composites_hgl::m_::Line_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Line", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"start", ::hgraph::native_bundle<::hgl::demo_hgl::composites_hgl::m_::Point_hgl>::schema>, ::hgraph::Field<"end", ::hgraph::native_bundle<::hgl::demo_hgl::composites_hgl::m_::Point_hgl>::schema>, ::hgraph::Field<"class", ::hgraph::Int>, ::hgraph::Field<"note", ::hgraph::Optional<::hgraph::Str>>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Line_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::Line_hgl>
{
    static constexpr ::std::string_view name = "demo.composites::Line";
    static constexpr ::std::array<::std::string_view, 4> fields{"start", "end", "class", "note"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::d_::Line_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.composites::Line>";
    static constexpr ::std::array<::std::string_view, 4> fields{"start", "end", "class", "note"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Tag_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::Tag_hgl::name_hgl, &::hgl::demo_hgl::composites_hgl::m_::Tag_hgl::rank_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::d_::Tag_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::d_::Tag_hgl::name_hgl, &::hgl::demo_hgl::composites_hgl::m_::d_::Tag_hgl::rank_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::Tag_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::Tag_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::d_::Tag_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::d_::Tag_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Tag` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::composites_hgl::m_::Tag_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Tag", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"name", ::hgraph::Str>, ::hgraph::Field<"rank", ::hgraph::Int>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Tag_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::Tag_hgl>
{
    static constexpr ::std::string_view name = "demo.composites::Tag";
    static constexpr ::std::array<::std::string_view, 2> fields{"name", "rank"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::d_::Tag_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.composites::Tag>";
    static constexpr ::std::array<::std::string_view, 2> fields{"name", "rank"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Book_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::Book_hgl::owner_hgl, &::hgl::demo_hgl::composites_hgl::m_::Book_hgl::tags_hgl, &::hgl::demo_hgl::composites_hgl::m_::Book_hgl::prices_hgl, &::hgl::demo_hgl::composites_hgl::m_::Book_hgl::side_hgl, &::hgl::demo_hgl::composites_hgl::m_::Book_hgl::points_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::d_::Book_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::d_::Book_hgl::owner_hgl, &::hgl::demo_hgl::composites_hgl::m_::d_::Book_hgl::tags_hgl, &::hgl::demo_hgl::composites_hgl::m_::d_::Book_hgl::prices_hgl, &::hgl::demo_hgl::composites_hgl::m_::d_::Book_hgl::side_hgl, &::hgl::demo_hgl::composites_hgl::m_::d_::Book_hgl::points_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::Book_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::Book_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::d_::Book_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::d_::Book_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Book` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::composites_hgl::m_::Book_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Book", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"owner", ::hgraph::Str>, ::hgraph::Field<"tags", ::hgraph::Set<::hgraph::Str>>, ::hgraph::Field<"prices", ::hgraph::Map<::hgraph::Str, ::hgraph::Int>>, ::hgraph::Field<"side", ::hgraph::Optional<::hgl::demo_hgl::composites_hgl::m_::Side_hgl>>, ::hgraph::Field<"points", ::hglrt::list_value<::hgraph::native_bundle<::hgl::demo_hgl::composites_hgl::m_::Point_hgl>::schema>>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Book_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::Book_hgl>
{
    static constexpr ::std::string_view name = "demo.composites::Book";
    static constexpr ::std::array<::std::string_view, 5> fields{"owner", "tags", "prices", "side", "points"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::d_::Book_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.composites::Book>";
    static constexpr ::std::array<::std::string_view, 5> fields{"owner", "tags", "prices", "side", "points"};
    static constexpr bool delta = true;
};
template <class T_p_>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Box_hgl<T_p_>>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::Box_hgl<T_p_>::value_hgl, &::hgl::demo_hgl::composites_hgl::m_::Box_hgl<T_p_>::count_hgl};
};
template <class T_p_>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::d_::Box_hgl<T_p_>>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::d_::Box_hgl<T_p_>::value_hgl, &::hgl::demo_hgl::composites_hgl::m_::d_::Box_hgl<T_p_>::count_hgl};
};
template <class T_p_>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::Box_hgl<T_p_>>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::Box_hgl<T_p_>& value_) const { return ::hglrt::hash_of(value_); }
};
template <class T_p_>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::d_::Box_hgl<T_p_>>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::d_::Box_hgl<T_p_>& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Box` as hgraph's nominal bundle, its fields as `fields` names them.
template <class T_p_>
struct hgraph::native_bundle<::hgl::demo_hgl::composites_hgl::m_::Box_hgl<T_p_>>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Box", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<::hglrt::bundle_value<T_p_>>, ::hgraph::Field<"value", ::hglrt::bundle_value<T_p_>>, ::hgraph::Field<"count", ::hglrt::bundle_value<::hgraph::Int>>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Box_hgl<T_p_>>::members;
};
template <class T_p_>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::Box_hgl<T_p_>>
{
    using type_arguments = ::std::tuple<T_p_>;
    static ::std::string name() { return ::hglrt::applied_struct_name<T_p_>("demo.composites::Box"); }
    static constexpr ::std::array<::std::string_view, 2> fields{"value", "count"};
    static constexpr bool delta = false;
};
template <class T_p_>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::d_::Box_hgl<T_p_>>
{
    using type_arguments = ::std::tuple<T_p_>;
    static ::std::string name() { return "delta<" + ::hglrt::applied_struct_name<T_p_>("demo.composites::Box") + ">"; }
    static constexpr ::std::array<::std::string_view, 2> fields{"value", "count"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Empty_hgl>
{
    static constexpr auto members = ::std::tuple{};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::d_::Empty_hgl>
{
    static constexpr auto members = ::std::tuple{};
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::Empty_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::Empty_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::d_::Empty_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::d_::Empty_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Empty` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::composites_hgl::m_::Empty_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Empty", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Empty_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::Empty_hgl>
{
    static constexpr ::std::string_view name = "demo.composites::Empty";
    static constexpr ::std::array<::std::string_view, 0> fields{};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::d_::Empty_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.composites::Empty>";
    static constexpr ::std::array<::std::string_view, 0> fields{};
    static constexpr bool delta = true;
};
template <::hgl::demo_hgl::composites_hgl::m_::Side_hgl side_p_>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Sided_hgl<side_p_>>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::Sided_hgl<side_p_>::count_hgl};
};
template <::hgl::demo_hgl::composites_hgl::m_::Side_hgl side_p_>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::d_::Sided_hgl<side_p_>>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::d_::Sided_hgl<side_p_>::count_hgl};
};
template <::hgl::demo_hgl::composites_hgl::m_::Side_hgl side_p_>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::Sided_hgl<side_p_>>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::Sided_hgl<side_p_>& value_) const { return ::hglrt::hash_of(value_); }
};
template <::hgl::demo_hgl::composites_hgl::m_::Side_hgl side_p_>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::d_::Sided_hgl<side_p_>>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::d_::Sided_hgl<side_p_>& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Sided` as hgraph's nominal bundle, its fields as `fields` names them.
template <::hgl::demo_hgl::composites_hgl::m_::Side_hgl side_p_>
struct hgraph::native_bundle<::hgl::demo_hgl::composites_hgl::m_::Sided_hgl<side_p_>>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", ::hglrt::nominal_struct_name<"Sided", ::hglrt::value_arg<side_p_>>, false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"count", ::hglrt::bundle_value<::hgraph::Int>>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Sided_hgl<side_p_>>::members;
};
template <::hgl::demo_hgl::composites_hgl::m_::Side_hgl side_p_>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::Sided_hgl<side_p_>>
{
    static ::std::string name() { return ::hglrt::applied_struct_name<::hglrt::value_arg<side_p_>>("demo.composites::Sided"); }
    static constexpr ::std::array<::std::string_view, 1> fields{"count"};
    static constexpr bool delta = false;
};
template <::hgl::demo_hgl::composites_hgl::m_::Side_hgl side_p_>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::d_::Sided_hgl<side_p_>>
{
    static ::std::string name() { return "delta<" + ::hglrt::applied_struct_name<::hglrt::value_arg<side_p_>>("demo.composites::Sided") + ">"; }
    static constexpr ::std::array<::std::string_view, 1> fields{"count"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Outcome_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::Outcome_hgl::kept_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::d_::Outcome_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::d_::Outcome_hgl::kept_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::Outcome_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::Outcome_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::d_::Outcome_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::d_::Outcome_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Outcome` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::composites_hgl::m_::Outcome_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Outcome", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"kept", ::std::expected<::hgraph::Int, ::hgraph::Str>>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Outcome_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::Outcome_hgl>
{
    static constexpr ::std::string_view name = "demo.composites::Outcome";
    static constexpr ::std::array<::std::string_view, 1> fields{"kept"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::d_::Outcome_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.composites::Outcome>";
    static constexpr ::std::array<::std::string_view, 1> fields{"kept"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Flags_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::Flags_hgl::on_hgl, &::hgl::demo_hgl::composites_hgl::m_::Flags_hgl::first_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::d_::Flags_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::d_::Flags_hgl::on_hgl, &::hgl::demo_hgl::composites_hgl::m_::d_::Flags_hgl::first_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::Flags_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::Flags_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::d_::Flags_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::d_::Flags_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Flags` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::composites_hgl::m_::Flags_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Flags", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"on", ::hglrt::list_value<::hgraph::Bool>>, ::hgraph::Field<"first", ::hgraph::Bool>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Flags_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::Flags_hgl>
{
    static constexpr ::std::string_view name = "demo.composites::Flags";
    static constexpr ::std::array<::std::string_view, 2> fields{"on", "first"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::d_::Flags_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.composites::Flags>";
    static constexpr ::std::array<::std::string_view, 2> fields{"on", "first"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::abstract_fields<::hgl::demo_hgl::composites_hgl::m_::Base_hgl>
{
    using types = ::std::tuple<::hgraph::Int>;
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::Base_hgl::id_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::d_::Base_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::d_::Base_hgl::id_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::Base_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::Base_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::d_::Base_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::d_::Base_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct hgraph::value_schema_descriptor<::hgl::demo_hgl::composites_hgl::m_::Base_hgl>
    : ::hgraph::value_schema_descriptor<::hgraph::NominalBundle<"demo.composites", "Base", true, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"id", ::hgraph::Int>>> {
    using silent_storage = ::hgraph::NominalBundle<"demo.composites.$silent", "Base", false, ::hgraph::BundleParents<::hgl::demo_hgl::composites_hgl::m_::Base_hgl>, ::hgraph::BundleArguments<>, ::hgraph::Field<"id", ::hgraph::Int>>;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::Base_hgl>
{
    static constexpr ::std::string_view name = "demo.composites::Base";
    static constexpr ::std::array<::std::string_view, 1> fields{"id"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::d_::Base_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.composites::Base>";
    static constexpr ::std::array<::std::string_view, 1> fields{"id"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::abstract_fields<::hgl::demo_hgl::composites_hgl::m_::Shape_hgl>
{
    using types = ::std::tuple<::hgraph::Int, ::hgraph::Str>;
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::Shape_hgl::id_hgl, &::hgl::demo_hgl::composites_hgl::m_::Shape_hgl::name_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::d_::Shape_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::d_::Shape_hgl::id_hgl, &::hgl::demo_hgl::composites_hgl::m_::d_::Shape_hgl::name_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::Shape_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::Shape_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::d_::Shape_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::d_::Shape_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct hgraph::value_schema_descriptor<::hgl::demo_hgl::composites_hgl::m_::Shape_hgl>
    : ::hgraph::value_schema_descriptor<::hgraph::NominalBundle<"demo.composites", "Shape", true, ::hgraph::BundleParents<::hgl::demo_hgl::composites_hgl::m_::Base_hgl>, ::hgraph::BundleArguments<>, ::hgraph::Field<"id", ::hgraph::Int>, ::hgraph::Field<"name", ::hgraph::Str>>> {
    using silent_storage = ::hgraph::NominalBundle<"demo.composites.$silent", "Shape", false, ::hgraph::BundleParents<::hgl::demo_hgl::composites_hgl::m_::Shape_hgl>, ::hgraph::BundleArguments<>, ::hgraph::Field<"id", ::hgraph::Int>, ::hgraph::Field<"name", ::hgraph::Str>>;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::Shape_hgl>
{
    static constexpr ::std::string_view name = "demo.composites::Shape";
    static constexpr ::std::array<::std::string_view, 2> fields{"id", "name"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::d_::Shape_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.composites::Shape>";
    static constexpr ::std::array<::std::string_view, 2> fields{"id", "name"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Round_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::Round_hgl::id_hgl, &::hgl::demo_hgl::composites_hgl::m_::Round_hgl::name_hgl, &::hgl::demo_hgl::composites_hgl::m_::Round_hgl::radius_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::d_::Round_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::d_::Round_hgl::id_hgl, &::hgl::demo_hgl::composites_hgl::m_::d_::Round_hgl::name_hgl, &::hgl::demo_hgl::composites_hgl::m_::d_::Round_hgl::radius_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::Round_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::Round_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::d_::Round_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::d_::Round_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Round` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::composites_hgl::m_::Round_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Round", false, ::hgraph::BundleParents<::hgl::demo_hgl::composites_hgl::m_::Shape_hgl>, ::hgraph::BundleArguments<>, ::hgraph::Field<"id", ::hgraph::Int>, ::hgraph::Field<"name", ::hgraph::Str>, ::hgraph::Field<"radius", ::hgraph::Float>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Round_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::Round_hgl>
{
    static constexpr ::std::string_view name = "demo.composites::Round";
    static constexpr ::std::array<::std::string_view, 3> fields{"id", "name", "radius"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::d_::Round_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.composites::Round>";
    static constexpr ::std::array<::std::string_view, 3> fields{"id", "name", "radius"};
    static constexpr bool delta = true;
};
template <class T_p_>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Tagged_hgl<T_p_>>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::Tagged_hgl<T_p_>::id_hgl, &::hgl::demo_hgl::composites_hgl::m_::Tagged_hgl<T_p_>::name_hgl, &::hgl::demo_hgl::composites_hgl::m_::Tagged_hgl<T_p_>::tag_hgl};
};
template <class T_p_>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::d_::Tagged_hgl<T_p_>>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::d_::Tagged_hgl<T_p_>::id_hgl, &::hgl::demo_hgl::composites_hgl::m_::d_::Tagged_hgl<T_p_>::name_hgl, &::hgl::demo_hgl::composites_hgl::m_::d_::Tagged_hgl<T_p_>::tag_hgl};
};
template <class T_p_>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::Tagged_hgl<T_p_>>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::Tagged_hgl<T_p_>& value_) const { return ::hglrt::hash_of(value_); }
};
template <class T_p_>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::d_::Tagged_hgl<T_p_>>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::d_::Tagged_hgl<T_p_>& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Tagged` as hgraph's nominal bundle, its fields as `fields` names them.
template <class T_p_>
struct hgraph::native_bundle<::hgl::demo_hgl::composites_hgl::m_::Tagged_hgl<T_p_>>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Tagged", false, ::hgraph::BundleParents<::hgl::demo_hgl::composites_hgl::m_::Shape_hgl>, ::hgraph::BundleArguments<::hglrt::bundle_value<T_p_>>, ::hgraph::Field<"id", ::hglrt::bundle_value<::hgraph::Int>>, ::hgraph::Field<"name", ::hglrt::bundle_value<::hgraph::Str>>, ::hgraph::Field<"tag", ::hglrt::bundle_value<T_p_>>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Tagged_hgl<T_p_>>::members;
};
template <class T_p_>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::Tagged_hgl<T_p_>>
{
    using type_arguments = ::std::tuple<T_p_>;
    static ::std::string name() { return ::hglrt::applied_struct_name<T_p_>("demo.composites::Tagged"); }
    static constexpr ::std::array<::std::string_view, 3> fields{"id", "name", "tag"};
    static constexpr bool delta = false;
};
template <class T_p_>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::d_::Tagged_hgl<T_p_>>
{
    using type_arguments = ::std::tuple<T_p_>;
    static ::std::string name() { return "delta<" + ::hglrt::applied_struct_name<T_p_>("demo.composites::Tagged") + ">"; }
    static constexpr ::std::array<::std::string_view, 3> fields{"id", "name", "tag"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::abstract_fields<::hgl::demo_hgl::composites_hgl::m_::Noted_hgl>
{
    using types = ::std::tuple<::std::optional<::hgraph::Str>>;
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::Noted_hgl::note_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::d_::Noted_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::d_::Noted_hgl::note_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::Noted_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::Noted_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::d_::Noted_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::d_::Noted_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct hgraph::value_schema_descriptor<::hgl::demo_hgl::composites_hgl::m_::Noted_hgl>
    : ::hgraph::value_schema_descriptor<::hgraph::NominalBundle<"demo.composites", "Noted", true, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"note", ::hgraph::Optional<::hgraph::Str>>>> {
    using silent_storage = ::hgraph::NominalBundle<"demo.composites.$silent", "Noted", false, ::hgraph::BundleParents<::hgl::demo_hgl::composites_hgl::m_::Noted_hgl>, ::hgraph::BundleArguments<>, ::hgraph::Field<"note", ::hgraph::Optional<::hgraph::Str>>>;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::Noted_hgl>
{
    static constexpr ::std::string_view name = "demo.composites::Noted";
    static constexpr ::std::array<::std::string_view, 1> fields{"note"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::d_::Noted_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.composites::Noted>";
    static constexpr ::std::array<::std::string_view, 1> fields{"note"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Memo_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::Memo_hgl::note_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::d_::Memo_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::d_::Memo_hgl::note_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::Memo_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::Memo_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::d_::Memo_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::d_::Memo_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Memo` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::composites_hgl::m_::Memo_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Memo", false, ::hgraph::BundleParents<::hgl::demo_hgl::composites_hgl::m_::Noted_hgl>, ::hgraph::BundleArguments<>, ::hgraph::Field<"note", ::hgraph::Optional<::hgraph::Str>>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Memo_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::Memo_hgl>
{
    static constexpr ::std::string_view name = "demo.composites::Memo";
    static constexpr ::std::array<::std::string_view, 1> fields{"note"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::d_::Memo_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.composites::Memo>";
    static constexpr ::std::array<::std::string_view, 1> fields{"note"};
    static constexpr bool delta = true;
};
template <class T_p_>
struct hglrt::abstract_fields<::hgl::demo_hgl::composites_hgl::m_::Holder_hgl<T_p_>>
{
    using types = ::std::tuple<T_p_>;
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::Holder_hgl<T_p_>::value_hgl};
};
template <class T_p_>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::d_::Holder_hgl<T_p_>>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::d_::Holder_hgl<T_p_>::value_hgl};
};
template <class T_p_>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::Holder_hgl<T_p_>>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::Holder_hgl<T_p_>& value_) const { return ::hglrt::hash_of(value_); }
};
template <class T_p_>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::d_::Holder_hgl<T_p_>>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::d_::Holder_hgl<T_p_>& value_) const { return ::hglrt::hash_of(value_); }
};
template <class T_p_>
struct hgraph::value_schema_descriptor<::hgl::demo_hgl::composites_hgl::m_::Holder_hgl<T_p_>>
    : ::hgraph::value_schema_descriptor<::hgraph::NominalBundle<"demo.composites", "Holder", true, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<::hglrt::bundle_value<T_p_>>, ::hgraph::Field<"value", ::hglrt::bundle_value<T_p_>>>> {
    using silent_storage = ::hgraph::NominalBundle<"demo.composites.$silent", "Holder", false, ::hgraph::BundleParents<::hgl::demo_hgl::composites_hgl::m_::Holder_hgl<T_p_>>, ::hgraph::BundleArguments<::hglrt::bundle_value<T_p_>>, ::hgraph::Field<"value", ::hglrt::bundle_value<T_p_>>>;
};
template <class T_p_>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::Holder_hgl<T_p_>>
{
    using type_arguments = ::std::tuple<T_p_>;
    static ::std::string name() { return ::hglrt::applied_struct_name<T_p_>("demo.composites::Holder"); }
    static constexpr ::std::array<::std::string_view, 1> fields{"value"};
    static constexpr bool delta = false;
};
template <class T_p_>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::d_::Holder_hgl<T_p_>>
{
    using type_arguments = ::std::tuple<T_p_>;
    static ::std::string name() { return "delta<" + ::hglrt::applied_struct_name<T_p_>("demo.composites::Holder") + ">"; }
    static constexpr ::std::array<::std::string_view, 1> fields{"value"};
    static constexpr bool delta = true;
};
template <::hgraph::Int n_p_>
struct hglrt::abstract_fields<::hgl::demo_hgl::composites_hgl::m_::Sized_hgl<n_p_>>
{
    using types = ::std::tuple<::std::array<::hgraph::Int, n_p_>>;
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::Sized_hgl<n_p_>::value_hgl};
};
template <::hgraph::Int n_p_>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::d_::Sized_hgl<n_p_>>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::d_::Sized_hgl<n_p_>::value_hgl};
};
template <::hgraph::Int n_p_>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::Sized_hgl<n_p_>>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::Sized_hgl<n_p_>& value_) const { return ::hglrt::hash_of(value_); }
};
template <::hgraph::Int n_p_>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::d_::Sized_hgl<n_p_>>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::d_::Sized_hgl<n_p_>& value_) const { return ::hglrt::hash_of(value_); }
};
template <::hgraph::Int n_p_>
struct hgraph::value_schema_descriptor<::hgl::demo_hgl::composites_hgl::m_::Sized_hgl<n_p_>>
    : ::hgraph::value_schema_descriptor<::hgraph::NominalBundle<"demo.composites", ::hglrt::nominal_struct_name<"Sized", ::hglrt::value_arg<n_p_>>, true, ::hgraph::BundleParents<::hgl::demo_hgl::composites_hgl::m_::Holder_hgl<::std::array<::hgraph::Int, n_p_>>>, ::hgraph::BundleArguments<>, ::hgraph::Field<"value", ::hglrt::bundle_value<::std::array<::hgraph::Int, n_p_>>>>> {
    using silent_storage = ::hgraph::NominalBundle<"demo.composites.$silent", ::hglrt::nominal_struct_name<"Sized", ::hglrt::value_arg<n_p_>>, false, ::hgraph::BundleParents<::hgl::demo_hgl::composites_hgl::m_::Sized_hgl<n_p_>>, ::hgraph::BundleArguments<>, ::hgraph::Field<"value", ::hglrt::bundle_value<::std::array<::hgraph::Int, n_p_>>>>;
};
template <::hgraph::Int n_p_>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::Sized_hgl<n_p_>>
{
    static ::std::string name() { return ::hglrt::applied_struct_name<::hglrt::value_arg<n_p_>>("demo.composites::Sized"); }
    static constexpr ::std::array<::std::string_view, 1> fields{"value"};
    static constexpr bool delta = false;
};
template <::hgraph::Int n_p_>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::d_::Sized_hgl<n_p_>>
{
    static ::std::string name() { return "delta<" + ::hglrt::applied_struct_name<::hglrt::value_arg<n_p_>>("demo.composites::Sized") + ">"; }
    static constexpr ::std::array<::std::string_view, 1> fields{"value"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Pair_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::Pair_hgl::value_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::d_::Pair_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::d_::Pair_hgl::value_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::Pair_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::Pair_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::d_::Pair_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::d_::Pair_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Pair` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::composites_hgl::m_::Pair_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Pair", false, ::hgraph::BundleParents<::hgl::demo_hgl::composites_hgl::m_::Sized_hgl<2>>, ::hgraph::BundleArguments<>, ::hgraph::Field<"value", ::hglrt::list_value<::hgraph::Int, 2>>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Pair_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::Pair_hgl>
{
    static constexpr ::std::string_view name = "demo.composites::Pair";
    static constexpr ::std::array<::std::string_view, 1> fields{"value"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::d_::Pair_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.composites::Pair>";
    static constexpr ::std::array<::std::string_view, 1> fields{"value"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::std_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::std_hgl::x_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::d_::std_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::d_::std_hgl::x_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::std_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::std_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::d_::std_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::d_::std_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `std` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::composites_hgl::m_::std_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "std", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"x", ::hgraph::Int>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::std_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::std_hgl>
{
    static constexpr ::std::string_view name = "demo.composites::std";
    static constexpr ::std::array<::std::string_view, 1> fields{"x"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::d_::std_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.composites::std>";
    static constexpr ::std::array<::std::string_view, 1> fields{"x"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Stocked_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::Stocked_hgl::items_hgl, &::hgl::demo_hgl::composites_hgl::m_::Stocked_hgl::tags_hgl, &::hgl::demo_hgl::composites_hgl::m_::Stocked_hgl::book_hgl, &::hgl::demo_hgl::composites_hgl::m_::Stocked_hgl::kept_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::d_::Stocked_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::d_::Stocked_hgl::items_hgl, &::hgl::demo_hgl::composites_hgl::m_::d_::Stocked_hgl::tags_hgl, &::hgl::demo_hgl::composites_hgl::m_::d_::Stocked_hgl::book_hgl, &::hgl::demo_hgl::composites_hgl::m_::d_::Stocked_hgl::kept_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::Stocked_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::Stocked_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::d_::Stocked_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::d_::Stocked_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::composites_hgl::m_::Stocked_hgl>
{
    static constexpr bool is_concrete() noexcept { return true; }
    static const ::hgraph::ValueTypeMetaData* value_meta() { return ::hglrt::detail::named_scalar_meta<::hgl::demo_hgl::composites_hgl::m_::Stocked_hgl>(); }
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::Stocked_hgl>
{
    static constexpr ::std::string_view name = "demo.composites::Stocked";
    static constexpr ::std::array<::std::string_view, 4> fields{"items", "tags", "book", "kept"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::d_::Stocked_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.composites::Stocked>";
    static constexpr ::std::array<::std::string_view, 4> fields{"items", "tags", "book", "kept"};
    static constexpr bool delta = true;
};
template <class T_p_>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Shelf_hgl<T_p_>>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::Shelf_hgl<T_p_>::items_hgl};
};
template <class T_p_>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::d_::Shelf_hgl<T_p_>>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::d_::Shelf_hgl<T_p_>::items_hgl};
};
template <class T_p_>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::Shelf_hgl<T_p_>>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::Shelf_hgl<T_p_>& value_) const { return ::hglrt::hash_of(value_); }
};
template <class T_p_>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::d_::Shelf_hgl<T_p_>>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::d_::Shelf_hgl<T_p_>& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Shelf` as hgraph's nominal bundle, its fields as `fields` names them.
template <class T_p_>
struct hgraph::native_bundle<::hgl::demo_hgl::composites_hgl::m_::Shelf_hgl<T_p_>>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Shelf", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<::hglrt::bundle_value<T_p_>>, ::hgraph::Field<"items", ::hglrt::bundle_value<::std::optional<::hglrt::list<T_p_>>>>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Shelf_hgl<T_p_>>::members;
};
template <class T_p_>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::Shelf_hgl<T_p_>>
{
    using type_arguments = ::std::tuple<T_p_>;
    static ::std::string name() { return ::hglrt::applied_struct_name<T_p_>("demo.composites::Shelf"); }
    static constexpr ::std::array<::std::string_view, 1> fields{"items"};
    static constexpr bool delta = false;
};
template <class T_p_>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::d_::Shelf_hgl<T_p_>>
{
    using type_arguments = ::std::tuple<T_p_>;
    static ::std::string name() { return "delta<" + ::hglrt::applied_struct_name<T_p_>("demo.composites::Shelf") + ">"; }
    static constexpr ::std::array<::std::string_view, 1> fields{"items"};
    static constexpr bool delta = true;
};
template <class T_p_>
struct hglrt::abstract_fields<::hgl::demo_hgl::composites_hgl::m_::Slot_hgl<T_p_>>
{
    using types = ::std::tuple<::std::optional<T_p_>>;
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::Slot_hgl<T_p_>::held_hgl};
};
template <class T_p_>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::d_::Slot_hgl<T_p_>>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::d_::Slot_hgl<T_p_>::held_hgl};
};
template <class T_p_>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::Slot_hgl<T_p_>>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::Slot_hgl<T_p_>& value_) const { return ::hglrt::hash_of(value_); }
};
template <class T_p_>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::d_::Slot_hgl<T_p_>>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::d_::Slot_hgl<T_p_>& value_) const { return ::hglrt::hash_of(value_); }
};
template <class T_p_>
struct hgraph::value_schema_descriptor<::hgl::demo_hgl::composites_hgl::m_::Slot_hgl<T_p_>>
    : ::hgraph::value_schema_descriptor<::hgraph::NominalBundle<"demo.composites", "Slot", true, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<::hglrt::bundle_value<T_p_>>, ::hgraph::Field<"held", ::hglrt::bundle_value<::std::optional<T_p_>>>>> {
    using silent_storage = ::hgraph::NominalBundle<"demo.composites.$silent", "Slot", false, ::hgraph::BundleParents<::hgl::demo_hgl::composites_hgl::m_::Slot_hgl<T_p_>>, ::hgraph::BundleArguments<::hglrt::bundle_value<T_p_>>, ::hgraph::Field<"held", ::hglrt::bundle_value<::std::optional<T_p_>>>>;
};
template <class T_p_>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::Slot_hgl<T_p_>>
{
    using type_arguments = ::std::tuple<T_p_>;
    static ::std::string name() { return ::hglrt::applied_struct_name<T_p_>("demo.composites::Slot"); }
    static constexpr ::std::array<::std::string_view, 1> fields{"held"};
    static constexpr bool delta = false;
};
template <class T_p_>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::d_::Slot_hgl<T_p_>>
{
    using type_arguments = ::std::tuple<T_p_>;
    static ::std::string name() { return "delta<" + ::hglrt::applied_struct_name<T_p_>("demo.composites::Slot") + ">"; }
    static constexpr ::std::array<::std::string_view, 1> fields{"held"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Filled_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::Filled_hgl::held_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::d_::Filled_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::d_::Filled_hgl::held_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::Filled_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::Filled_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::d_::Filled_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::d_::Filled_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Filled` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::composites_hgl::m_::Filled_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Filled", false, ::hgraph::BundleParents<::hgl::demo_hgl::composites_hgl::m_::Slot_hgl<::hglrt::list<::hgraph::Int>>>, ::hgraph::BundleArguments<>, ::hgraph::Field<"held", ::hglrt::bundle_value<::std::optional<::hglrt::list<::hgraph::Int>>>>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Filled_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::Filled_hgl>
{
    static constexpr ::std::string_view name = "demo.composites::Filled";
    static constexpr ::std::array<::std::string_view, 1> fields{"held"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::d_::Filled_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.composites::Filled>";
    static constexpr ::std::array<::std::string_view, 1> fields{"held"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Reading_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::Reading_hgl::level_hgl};
};
template <>
struct hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::d_::Reading_hgl>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo_hgl::composites_hgl::m_::d_::Reading_hgl::level_hgl};
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::Reading_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::Reading_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
template <>
struct std::hash<::hgl::demo_hgl::composites_hgl::m_::d_::Reading_hgl>
{
    ::std::size_t operator()(const ::hgl::demo_hgl::composites_hgl::m_::d_::Reading_hgl& value_) const { return ::hglrt::hash_of(value_); }
};
// TYPE-9: `Reading` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo_hgl::composites_hgl::m_::Reading_hgl>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Reading", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"level", ::hgraph::Optional<::hgraph::Int>>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo_hgl::composites_hgl::m_::Reading_hgl>::members;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::Reading_hgl>
{
    static constexpr ::std::string_view name = "demo.composites::Reading";
    static constexpr ::std::array<::std::string_view, 1> fields{"level"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo_hgl::composites_hgl::m_::d_::Reading_hgl>
{
    static constexpr ::std::string_view name = "delta<demo.composites::Reading>";
    static constexpr ::std::array<::std::string_view, 1> fields{"level"};
    static constexpr bool delta = true;
};

namespace hgl::demo_hgl::composites_hgl::m_
{
inline const auto* const leaf_12_ = ::hgraph::value_schema_descriptor<::hgl::demo_hgl::composites_hgl::m_::Round_hgl>::value_meta();
inline const auto* const leaf_15_ = ::hgraph::value_schema_descriptor<::hgl::demo_hgl::composites_hgl::m_::Memo_hgl>::value_meta();
inline const auto* const leaf_18_ = ::hgraph::value_schema_descriptor<::hgl::demo_hgl::composites_hgl::m_::Pair_hgl>::value_meta();
inline const auto* const leaf_24_ = ::hgraph::value_schema_descriptor<::hgl::demo_hgl::composites_hgl::m_::Filled_hgl>::value_meta();

}  // namespace hgl::demo_hgl::composites_hgl::m_

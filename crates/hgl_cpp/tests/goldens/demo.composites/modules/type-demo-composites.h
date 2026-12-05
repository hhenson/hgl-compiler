// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>

// Names this file writes, which no macro of a header above takes.
#undef Base
#undef Book
#undef Box
#undef Empty
#undef Filled
#undef Flags
#undef Holder
#undef Line
#undef Memo
#undef Noted
#undef Outcome
#undef Pair
#undef Point
#undef Reading
#undef Round
#undef Shape
#undef Shelf
#undef Side
#undef Sided
#undef Sized
#undef Slot
#undef Stocked
#undef Tag
#undef Tagged
#undef book
#undef buy
#undef composites
#undef count
#undef demo
#undef end
#undef first
#undef held
#undef id
#undef items
#undef kept
#undef level
#undef lhs
#undef members
#undef name
#undef note
#undef on
#undef owner
#undef points
#undef prices
#undef radius
#undef rank
#undef rhs
#undef sell
#undef side
#undef start
#undef std
#undef tag
#undef tags
#undef value
#undef x
#undef y

namespace hgl::demo::composites::m_
{

// enum Side (TYPE-7)
enum class Side
{
    buy,
    sell,
};
constexpr ::hglrt::EnumNames<Side, 2> hgl_enum(Side) noexcept
{
    return {"demo.composites::Side", {{Side::buy, "buy"}, {Side::sell, "sell"}}, {0, 5}};
}

struct Point;
struct Line;
struct Tag;
struct Book;
template <class T_p_>
struct Box;
struct Empty;
template <::hgl::demo::composites::m_::Side side_p_>
struct Sided;
struct Outcome;
struct Flags;
class Base;
class Shape;
struct Round;
template <class T_p_>
struct Tagged;
class Noted;
struct Memo;
template <class T_p_>
class Holder;
template <::hgraph::Int n_p_>
class Sized;
struct Pair;
struct std;
struct Stocked;
template <class T_p_>
struct Shelf;
template <class T_p_>
class Slot;
struct Filled;
struct Reading;
namespace d_
{
struct Point;
struct Line;
struct Tag;
struct Book;
template <class T_p_>
struct Box;
struct Empty;
template <::hgl::demo::composites::m_::Side side_p_>
struct Sided;
struct Outcome;
struct Flags;
struct Base;
struct Shape;
struct Round;
template <class T_p_>
struct Tagged;
struct Noted;
struct Memo;
template <class T_p_>
struct Holder;
template <::hgraph::Int n_p_>
struct Sized;
struct Pair;
struct std;
struct Stocked;
template <class T_p_>
struct Shelf;
template <class T_p_>
struct Slot;
struct Filled;
struct Reading;
}  // namespace d_
}  // namespace hgl::demo::composites::m_

template <>
struct hglrt::delta_of<::hgl::demo::composites::m_::Point>
{
    using type = ::hgl::demo::composites::m_::d_::Point;
};
template <>
struct hglrt::delta_of<::hgl::demo::composites::m_::Line>
{
    using type = ::hgl::demo::composites::m_::d_::Line;
};
template <>
struct hglrt::delta_of<::hgl::demo::composites::m_::Tag>
{
    using type = ::hgl::demo::composites::m_::d_::Tag;
};
template <>
struct hglrt::delta_of<::hgl::demo::composites::m_::Book>
{
    using type = ::hgl::demo::composites::m_::d_::Book;
};
template <class T_p_>
struct hglrt::delta_of<::hgl::demo::composites::m_::Box<T_p_>>
{
    using type = ::hgl::demo::composites::m_::d_::Box<T_p_>;
};
template <>
struct hglrt::delta_of<::hgl::demo::composites::m_::Empty>
{
    using type = ::hgl::demo::composites::m_::d_::Empty;
};
template <::hgl::demo::composites::m_::Side side_p_>
struct hglrt::delta_of<::hgl::demo::composites::m_::Sided<side_p_>>
{
    using type = ::hgl::demo::composites::m_::d_::Sided<side_p_>;
};
template <>
struct hglrt::delta_of<::hgl::demo::composites::m_::Outcome>
{
    using type = ::hgl::demo::composites::m_::d_::Outcome;
};
template <>
struct hglrt::delta_of<::hgl::demo::composites::m_::Flags>
{
    using type = ::hgl::demo::composites::m_::d_::Flags;
};
template <>
struct hglrt::delta_of<::hgl::demo::composites::m_::Base>
{
    using type = ::hgl::demo::composites::m_::d_::Base;
};
template <>
struct hglrt::delta_of<::hgl::demo::composites::m_::Shape>
{
    using type = ::hgl::demo::composites::m_::d_::Shape;
};
template <>
struct hglrt::delta_of<::hgl::demo::composites::m_::Round>
{
    using type = ::hgl::demo::composites::m_::d_::Round;
};
template <>
struct hglrt::parents<::hgl::demo::composites::m_::Round>
{
    using type = ::std::tuple<::hgl::demo::composites::m_::Shape, ::hgl::demo::composites::m_::Base>;
};
template <class T_p_>
struct hglrt::delta_of<::hgl::demo::composites::m_::Tagged<T_p_>>
{
    using type = ::hgl::demo::composites::m_::d_::Tagged<T_p_>;
};
template <class T_p_>
struct hglrt::parents<::hgl::demo::composites::m_::Tagged<T_p_>>
{
    using type = ::std::tuple<::hgl::demo::composites::m_::Shape, ::hgl::demo::composites::m_::Base>;
};
template <>
struct hglrt::delta_of<::hgl::demo::composites::m_::Noted>
{
    using type = ::hgl::demo::composites::m_::d_::Noted;
};
template <>
struct hglrt::delta_of<::hgl::demo::composites::m_::Memo>
{
    using type = ::hgl::demo::composites::m_::d_::Memo;
};
template <>
struct hglrt::parents<::hgl::demo::composites::m_::Memo>
{
    using type = ::std::tuple<::hgl::demo::composites::m_::Noted>;
};
template <class T_p_>
struct hglrt::delta_of<::hgl::demo::composites::m_::Holder<T_p_>>
{
    using type = ::hgl::demo::composites::m_::d_::Holder<T_p_>;
};
template <::hgraph::Int n_p_>
struct hglrt::delta_of<::hgl::demo::composites::m_::Sized<n_p_>>
{
    using type = ::hgl::demo::composites::m_::d_::Sized<n_p_>;
};
template <>
struct hglrt::delta_of<::hgl::demo::composites::m_::Pair>
{
    using type = ::hgl::demo::composites::m_::d_::Pair;
};
template <>
struct hglrt::parents<::hgl::demo::composites::m_::Pair>
{
    using type = ::std::tuple<::hgl::demo::composites::m_::Sized<2>, ::hgl::demo::composites::m_::Holder<::std::array<::hgraph::Int, 2>>>;
};
template <>
struct hglrt::delta_of<::hgl::demo::composites::m_::std>
{
    using type = ::hgl::demo::composites::m_::d_::std;
};
template <>
struct hglrt::delta_of<::hgl::demo::composites::m_::Stocked>
{
    using type = ::hgl::demo::composites::m_::d_::Stocked;
};
template <class T_p_>
struct hglrt::delta_of<::hgl::demo::composites::m_::Shelf<T_p_>>
{
    using type = ::hgl::demo::composites::m_::d_::Shelf<T_p_>;
};
template <class T_p_>
struct hglrt::delta_of<::hgl::demo::composites::m_::Slot<T_p_>>
{
    using type = ::hgl::demo::composites::m_::d_::Slot<T_p_>;
};
template <>
struct hglrt::delta_of<::hgl::demo::composites::m_::Filled>
{
    using type = ::hgl::demo::composites::m_::d_::Filled;
};
template <>
struct hglrt::parents<::hgl::demo::composites::m_::Filled>
{
    using type = ::std::tuple<::hgl::demo::composites::m_::Slot<::hglrt::list<::hgraph::Int>>>;
};
template <>
struct hglrt::delta_of<::hgl::demo::composites::m_::Reading>
{
    using type = ::hgl::demo::composites::m_::d_::Reading;
};

namespace hgl::demo::composites::m_
{

// struct Point (TYPE-3), module demo.composites, line 17
struct Point
{
    ::hgraph::Float x;
    ::hgraph::Float y;

    friend bool operator==(const struct Point&, const struct Point&) = default;
};

namespace d_
{
// delta<Point> (TYPE-16)
struct Point
{
    ::std::optional<::hgraph::Float> x;
    ::std::optional<::hgraph::Float> y;

    friend bool operator==(const struct Point&, const struct Point&) = default;
};
}  // namespace d_

// struct Line (TYPE-3), module demo.composites, line 10
struct Line
{
    ::hgl::demo::composites::m_::Point start;
    ::hgl::demo::composites::m_::Point end;
    ::hgraph::Int class_;
    ::std::optional<::hgraph::Str> note;

    friend bool operator==(const struct Line&, const struct Line&) = default;
};

namespace d_
{
// delta<Line> (TYPE-16)
struct Line
{
    ::std::optional<::hgl::demo::composites::m_::d_::Point> start;
    ::std::optional<::hgl::demo::composites::m_::d_::Point> end;
    ::std::optional<::hgraph::Int> class_;
    ::std::optional<::hglrt::nullable_delta<::hgraph::Str, ::hgraph::Str>> note;

    friend bool operator==(const struct Line&, const struct Line&) = default;
};
}  // namespace d_

// struct Tag (TYPE-3), module demo.composites, line 22
struct Tag
{
    ::hgraph::Str name;
    ::hgraph::Int rank;

    friend bool operator==(const struct Tag&, const struct Tag&) = default;
};

namespace d_
{
// delta<Tag> (TYPE-16)
struct Tag
{
    ::std::optional<::hgraph::Str> name;
    ::std::optional<::hgraph::Int> rank;

    friend bool operator==(const struct Tag&, const struct Tag&) = default;
};
}  // namespace d_

// struct Book (TYPE-3), module demo.composites, line 27
struct Book
{
    ::hgraph::Str owner;
    ::hglrt::set<::hgraph::Str> tags;
    ::hglrt::dict<::hgraph::Str, ::hgraph::Int> prices;
    ::std::optional<::hgl::demo::composites::m_::Side> side;
    ::hglrt::list<::hgl::demo::composites::m_::Point> points;

    friend bool operator==(const struct Book&, const struct Book&) = default;
};

namespace d_
{
// delta<Book> (TYPE-16)
struct Book
{
    ::std::optional<::hgraph::Str> owner;
    ::std::optional<::hglrt::set_delta<::hgraph::Str>> tags;
    ::std::optional<::hglrt::dict_delta<::hgraph::Str, ::hgraph::Int>> prices;
    ::std::optional<::hglrt::nullable_delta<::hgl::demo::composites::m_::Side, ::hgl::demo::composites::m_::Side>> side;
    ::std::optional<::hglrt::list_delta<::hglrt::list<::hgl::demo::composites::m_::Point>>> points;

    friend bool operator==(const struct Book&, const struct Book&) = default;
};
}  // namespace d_

// struct Box (TYPE-3), module demo.composites, line 35
template <class T_p_>
struct Box
{
    T_p_ value;
    ::hgraph::Int count;

    friend bool operator==(const struct Box&, const struct Box&) = default;
};

namespace d_
{
// delta<Box> (TYPE-16)
template <class T_p_>
struct Box
{
    ::std::optional<::hglrt::delta_t<T_p_>> value;
    ::std::optional<::hgraph::Int> count;

    friend bool operator==(const struct Box&, const struct Box&) = default;
};
}  // namespace d_

// struct Empty (TYPE-3), module demo.composites, line 40
struct Empty
{
    friend bool operator==(const struct Empty&, const struct Empty&) = default;
};

namespace d_
{
// delta<Empty> (TYPE-16)
struct Empty
{
    friend bool operator==(const struct Empty&, const struct Empty&) = default;
};
}  // namespace d_

// struct Sided (TYPE-3), module demo.composites, line 43
template <::hgl::demo::composites::m_::Side side_p_>
struct Sided
{
    ::hgraph::Int count;

    friend bool operator==(const struct Sided&, const struct Sided&) = default;
};

namespace d_
{
// delta<Sided> (TYPE-16)
template <::hgl::demo::composites::m_::Side side_p_>
struct Sided
{
    ::std::optional<::hgraph::Int> count;

    friend bool operator==(const struct Sided&, const struct Sided&) = default;
};
}  // namespace d_

// struct Outcome (TYPE-3), module demo.composites, line 48
struct Outcome
{
    ::std::expected<::hgraph::Int, ::hgraph::Str> kept;

    friend bool operator==(const struct Outcome&, const struct Outcome&) = default;
};

namespace d_
{
// delta<Outcome> (TYPE-16)
struct Outcome
{
    ::std::optional<::std::expected<::hgraph::Int, ::hgraph::Str>> kept;

    friend bool operator==(const struct Outcome&, const struct Outcome&) = default;
};
}  // namespace d_

// struct Flags (TYPE-3), module demo.composites, line 52
struct Flags
{
    ::hglrt::list<::hgraph::Bool> on;
    ::hgraph::Bool first;

    friend bool operator==(const struct Flags&, const struct Flags&) = default;
};

namespace d_
{
// delta<Flags> (TYPE-16)
struct Flags
{
    ::std::optional<::hglrt::list_delta<::hglrt::list<::hgraph::Bool>>> on;
    ::std::optional<::hgraph::Bool> first;

    friend bool operator==(const struct Flags&, const struct Flags&) = default;
};
}  // namespace d_

// abstract struct Base (TYPE-3), module demo.composites, line 59
class Base
{
  public:
    struct of_ : ::hglrt::held_value
    {
        [[nodiscard]] virtual const ::hgraph::Int& id() const = 0;
        [[nodiscard]] virtual ::hgraph::Int& id_place_() = 0;
    };
    template <class S>
    struct as_ final : ::hglrt::held_as<of_, S>
    {
        using ::hglrt::held_as<of_, S>::held_as;
        [[nodiscard]] const ::hgraph::Int& id() const override { return this->held_.id; }
        [[nodiscard]] ::hgraph::Int& id_place_() override { return this->held_.id; }
        [[nodiscard]] ::std::shared_ptr<::hglrt::held_value> copy_() const override { return ::std::make_shared<as_>(this->held_); }
    };

    Base() = default;
    template <class S>
        requires ::hglrt::inherits<S, Base>
    Base(S value) : held_{::std::make_shared<as_<S>>(::std::move(value))}
    {
    }

    [[nodiscard]] const ::hgraph::Int& id() const { return held_->id(); }
    [[nodiscard]] ::hgraph::Int& id_place_() { return ::hglrt::owned(held_).id_place_(); }
    friend bool operator==(const Base& lhs, const Base& rhs) { return lhs.held_->equal_(*rhs.held_); }

    ::std::shared_ptr<const of_> held_;
};

namespace d_
{
// delta<Base> (TYPE-16)
struct Base
{
    ::std::optional<::hgraph::Int> id;

    friend bool operator==(const struct Base&, const struct Base&) = default;
};
}  // namespace d_

// abstract struct Shape (TYPE-3), module demo.composites, line 63
class Shape
{
  public:
    struct of_ : ::hglrt::held_value
    {
        [[nodiscard]] virtual const ::hgraph::Int& id() const = 0;
        [[nodiscard]] virtual ::hgraph::Int& id_place_() = 0;
        [[nodiscard]] virtual const ::hgraph::Str& name() const = 0;
        [[nodiscard]] virtual ::hgraph::Str& name_place_() = 0;
        [[nodiscard]] virtual ::hgl::demo::composites::m_::Base as_0_() const = 0;
    };
    template <class S>
    struct as_ final : ::hglrt::held_as<of_, S>
    {
        using ::hglrt::held_as<of_, S>::held_as;
        [[nodiscard]] const ::hgraph::Int& id() const override { return this->held_.id; }
        [[nodiscard]] ::hgraph::Int& id_place_() override { return this->held_.id; }
        [[nodiscard]] const ::hgraph::Str& name() const override { return this->held_.name; }
        [[nodiscard]] ::hgraph::Str& name_place_() override { return this->held_.name; }
        [[nodiscard]] ::std::shared_ptr<::hglrt::held_value> copy_() const override { return ::std::make_shared<as_>(this->held_); }
        [[nodiscard]] ::hgl::demo::composites::m_::Base as_0_() const override { return ::hgl::demo::composites::m_::Base(this->held_); }
    };

    Shape() = default;
    template <class S>
        requires ::hglrt::inherits<S, Shape>
    Shape(S value) : held_{::std::make_shared<as_<S>>(::std::move(value))}
    {
    }

    [[nodiscard]] const ::hgraph::Int& id() const { return held_->id(); }
    [[nodiscard]] ::hgraph::Int& id_place_() { return ::hglrt::owned(held_).id_place_(); }
    [[nodiscard]] const ::hgraph::Str& name() const { return held_->name(); }
    [[nodiscard]] ::hgraph::Str& name_place_() { return ::hglrt::owned(held_).name_place_(); }
    operator ::hgl::demo::composites::m_::Base() const { return held_->as_0_(); }
    friend bool operator==(const Shape& lhs, const Shape& rhs) { return lhs.held_->equal_(*rhs.held_); }

    ::std::shared_ptr<const of_> held_;
};

namespace d_
{
// delta<Shape> (TYPE-16)
struct Shape
{
    ::std::optional<::hgraph::Int> id;
    ::std::optional<::hgraph::Str> name;

    friend bool operator==(const struct Shape&, const struct Shape&) = default;
};
}  // namespace d_

// struct Round (TYPE-3), module demo.composites, line 67
struct Round
{
    ::hgraph::Int id;
    ::hgraph::Str name;
    ::hgraph::Float radius;

    friend bool operator==(const struct Round&, const struct Round&) = default;
};

namespace d_
{
// delta<Round> (TYPE-16)
struct Round
{
    ::std::optional<::hgraph::Int> id;
    ::std::optional<::hgraph::Str> name;
    ::std::optional<::hgraph::Float> radius;

    friend bool operator==(const struct Round&, const struct Round&) = default;
};
}  // namespace d_

// struct Tagged (TYPE-3), module demo.composites, line 71
template <class T_p_>
struct Tagged
{
    ::hgraph::Int id;
    ::hgraph::Str name;
    T_p_ tag;

    friend bool operator==(const struct Tagged&, const struct Tagged&) = default;
};

namespace d_
{
// delta<Tagged> (TYPE-16)
template <class T_p_>
struct Tagged
{
    ::std::optional<::hgraph::Int> id;
    ::std::optional<::hgraph::Str> name;
    ::std::optional<::hglrt::delta_t<T_p_>> tag;

    friend bool operator==(const struct Tagged&, const struct Tagged&) = default;
};
}  // namespace d_

// abstract struct Noted (TYPE-3), module demo.composites, line 76
class Noted
{
  public:
    struct of_ : ::hglrt::held_value
    {
        [[nodiscard]] virtual const ::std::optional<::hgraph::Str>& note() const = 0;
        [[nodiscard]] virtual ::std::optional<::hgraph::Str>& note_place_() = 0;
    };
    template <class S>
    struct as_ final : ::hglrt::held_as<of_, S>
    {
        using ::hglrt::held_as<of_, S>::held_as;
        [[nodiscard]] const ::std::optional<::hgraph::Str>& note() const override { return this->held_.note; }
        [[nodiscard]] ::std::optional<::hgraph::Str>& note_place_() override { return this->held_.note; }
        [[nodiscard]] ::std::shared_ptr<::hglrt::held_value> copy_() const override { return ::std::make_shared<as_>(this->held_); }
    };

    Noted() = default;
    template <class S>
        requires ::hglrt::inherits<S, Noted>
    Noted(S value) : held_{::std::make_shared<as_<S>>(::std::move(value))}
    {
    }

    [[nodiscard]] const ::std::optional<::hgraph::Str>& note() const { return held_->note(); }
    [[nodiscard]] ::std::optional<::hgraph::Str>& note_place_() { return ::hglrt::owned(held_).note_place_(); }
    friend bool operator==(const Noted& lhs, const Noted& rhs) { return lhs.held_->equal_(*rhs.held_); }

    ::std::shared_ptr<const of_> held_;
};

namespace d_
{
// delta<Noted> (TYPE-16)
struct Noted
{
    ::std::optional<::hglrt::nullable_delta<::hgraph::Str, ::hgraph::Str>> note;

    friend bool operator==(const struct Noted&, const struct Noted&) = default;
};
}  // namespace d_

// struct Memo (TYPE-3), module demo.composites, line 80
struct Memo
{
    ::std::optional<::hgraph::Str> note;

    friend bool operator==(const struct Memo&, const struct Memo&) = default;
};

namespace d_
{
// delta<Memo> (TYPE-16)
struct Memo
{
    ::std::optional<::hglrt::nullable_delta<::hgraph::Str, ::hgraph::Str>> note;

    friend bool operator==(const struct Memo&, const struct Memo&) = default;
};
}  // namespace d_

// abstract struct Holder (TYPE-3), module demo.composites, line 83
template <class T_p_>
class Holder
{
  public:
    struct of_ : ::hglrt::held_value
    {
        [[nodiscard]] virtual const T_p_& value() const = 0;
        [[nodiscard]] virtual T_p_& value_place_() = 0;
    };
    template <class S>
    struct as_ final : ::hglrt::held_as<of_, S>
    {
        using ::hglrt::held_as<of_, S>::held_as;
        [[nodiscard]] const T_p_& value() const override { return this->held_.value; }
        [[nodiscard]] T_p_& value_place_() override { return this->held_.value; }
        [[nodiscard]] ::std::shared_ptr<::hglrt::held_value> copy_() const override { return ::std::make_shared<as_>(this->held_); }
    };

    Holder() = default;
    template <class S>
        requires ::hglrt::inherits<S, Holder>
    Holder(S value) : held_{::std::make_shared<as_<S>>(::std::move(value))}
    {
    }

    [[nodiscard]] const T_p_& value() const { return held_->value(); }
    [[nodiscard]] T_p_& value_place_() { return ::hglrt::owned(held_).value_place_(); }
    friend bool operator==(const Holder& lhs, const Holder& rhs) { return lhs.held_->equal_(*rhs.held_); }

    ::std::shared_ptr<const of_> held_;
};

namespace d_
{
// delta<Holder> (TYPE-16)
template <class T_p_>
struct Holder
{
    ::std::optional<::hglrt::delta_t<T_p_>> value;

    friend bool operator==(const struct Holder&, const struct Holder&) = default;
};
}  // namespace d_

// abstract struct Sized (TYPE-3), module demo.composites, line 87
template <::hgraph::Int n_p_>
class Sized
{
  public:
    struct of_ : ::hglrt::held_value
    {
        [[nodiscard]] virtual const ::std::array<::hgraph::Int, n_p_>& value() const = 0;
        [[nodiscard]] virtual ::std::array<::hgraph::Int, n_p_>& value_place_() = 0;
        [[nodiscard]] virtual ::hgl::demo::composites::m_::Holder<::std::array<::hgraph::Int, n_p_>> as_0_() const = 0;
    };
    template <class S>
    struct as_ final : ::hglrt::held_as<of_, S>
    {
        using ::hglrt::held_as<of_, S>::held_as;
        [[nodiscard]] const ::std::array<::hgraph::Int, n_p_>& value() const override { return this->held_.value; }
        [[nodiscard]] ::std::array<::hgraph::Int, n_p_>& value_place_() override { return this->held_.value; }
        [[nodiscard]] ::std::shared_ptr<::hglrt::held_value> copy_() const override { return ::std::make_shared<as_>(this->held_); }
        [[nodiscard]] ::hgl::demo::composites::m_::Holder<::std::array<::hgraph::Int, n_p_>> as_0_() const override { return ::hgl::demo::composites::m_::Holder<::std::array<::hgraph::Int, n_p_>>(this->held_); }
    };

    Sized() = default;
    template <class S>
        requires ::hglrt::inherits<S, Sized>
    Sized(S value) : held_{::std::make_shared<as_<S>>(::std::move(value))}
    {
    }

    [[nodiscard]] const ::std::array<::hgraph::Int, n_p_>& value() const { return held_->value(); }
    [[nodiscard]] ::std::array<::hgraph::Int, n_p_>& value_place_() { return ::hglrt::owned(held_).value_place_(); }
    operator ::hgl::demo::composites::m_::Holder<::std::array<::hgraph::Int, n_p_>>() const { return held_->as_0_(); }
    friend bool operator==(const Sized& lhs, const Sized& rhs) { return lhs.held_->equal_(*rhs.held_); }

    ::std::shared_ptr<const of_> held_;
};

namespace d_
{
// delta<Sized> (TYPE-16)
template <::hgraph::Int n_p_>
struct Sized
{
    ::std::optional<::hglrt::list_delta<::std::array<::hgraph::Int, n_p_>>> value;

    friend bool operator==(const struct Sized&, const struct Sized&) = default;
};
}  // namespace d_

// struct Pair (TYPE-3), module demo.composites, line 89
struct Pair
{
    ::std::array<::hgraph::Int, 2> value;

    friend bool operator==(const struct Pair&, const struct Pair&) = default;
};

namespace d_
{
// delta<Pair> (TYPE-16)
struct Pair
{
    ::std::optional<::hglrt::list_delta<::std::array<::hgraph::Int, 2>>> value;

    friend bool operator==(const struct Pair&, const struct Pair&) = default;
};
}  // namespace d_

// struct std (TYPE-3), module demo.composites, line 95
struct std
{
    ::hgraph::Int x;

    friend bool operator==(const struct std&, const struct std&) = default;
};

namespace d_
{
// delta<std> (TYPE-16)
struct std
{
    ::std::optional<::hgraph::Int> x;

    friend bool operator==(const struct std&, const struct std&) = default;
};
}  // namespace d_

// struct Stocked (TYPE-3), module demo.composites, line 102
struct Stocked
{
    ::std::optional<::hglrt::list<::hgraph::Int>> items;
    ::std::optional<::hglrt::set<::hgraph::Str>> tags;
    ::std::optional<::hglrt::dict<::hgraph::Str, ::hgraph::Int>> book;
    ::std::optional<::hglrt::list<::hgraph::Int>> kept;

    friend bool operator==(const struct Stocked&, const struct Stocked&) = default;
};

namespace d_
{
// delta<Stocked> (TYPE-16)
struct Stocked
{
    ::std::optional<::hglrt::nullable_delta<::hglrt::list<::hgraph::Int>, ::hglrt::list_delta<::hglrt::list<::hgraph::Int>>>> items;
    ::std::optional<::hglrt::nullable_delta<::hglrt::set<::hgraph::Str>, ::hglrt::set_delta<::hgraph::Str>>> tags;
    ::std::optional<::hglrt::nullable_delta<::hglrt::dict<::hgraph::Str, ::hgraph::Int>, ::hglrt::dict_delta<::hgraph::Str, ::hgraph::Int>>> book;
    ::std::optional<::hglrt::list<::hgraph::Int>> kept;

    friend bool operator==(const struct Stocked&, const struct Stocked&) = default;
};
}  // namespace d_

// struct Shelf (TYPE-3), module demo.composites, line 109
template <class T_p_>
struct Shelf
{
    ::std::optional<::hglrt::list<T_p_>> items;

    friend bool operator==(const struct Shelf&, const struct Shelf&) = default;
};

namespace d_
{
// delta<Shelf> (TYPE-16)
template <class T_p_>
struct Shelf
{
    ::std::optional<::hglrt::nullable_delta<::hglrt::list<T_p_>, ::hglrt::list_delta<::hglrt::list<T_p_>>>> items;

    friend bool operator==(const struct Shelf&, const struct Shelf&) = default;
};
}  // namespace d_

// abstract struct Slot (TYPE-3), module demo.composites, line 113
template <class T_p_>
class Slot
{
  public:
    struct of_ : ::hglrt::held_value
    {
        [[nodiscard]] virtual const ::std::optional<T_p_>& held() const = 0;
        [[nodiscard]] virtual ::std::optional<T_p_>& held_place_() = 0;
    };
    template <class S>
    struct as_ final : ::hglrt::held_as<of_, S>
    {
        using ::hglrt::held_as<of_, S>::held_as;
        [[nodiscard]] const ::std::optional<T_p_>& held() const override { return this->held_.held; }
        [[nodiscard]] ::std::optional<T_p_>& held_place_() override { return this->held_.held; }
        [[nodiscard]] ::std::shared_ptr<::hglrt::held_value> copy_() const override { return ::std::make_shared<as_>(this->held_); }
    };

    Slot() = default;
    template <class S>
        requires ::hglrt::inherits<S, Slot>
    Slot(S value) : held_{::std::make_shared<as_<S>>(::std::move(value))}
    {
    }

    [[nodiscard]] const ::std::optional<T_p_>& held() const { return held_->held(); }
    [[nodiscard]] ::std::optional<T_p_>& held_place_() { return ::hglrt::owned(held_).held_place_(); }
    friend bool operator==(const Slot& lhs, const Slot& rhs) { return lhs.held_->equal_(*rhs.held_); }

    ::std::shared_ptr<const of_> held_;
};

namespace d_
{
// delta<Slot> (TYPE-16)
template <class T_p_>
struct Slot
{
    ::std::optional<::hglrt::nullable_delta<T_p_, ::hglrt::delta_t<T_p_>>> held;

    friend bool operator==(const struct Slot&, const struct Slot&) = default;
};
}  // namespace d_

// struct Filled (TYPE-3), module demo.composites, line 117
struct Filled
{
    ::std::optional<::hglrt::list<::hgraph::Int>> held;

    friend bool operator==(const struct Filled&, const struct Filled&) = default;
};

namespace d_
{
// delta<Filled> (TYPE-16)
struct Filled
{
    ::std::optional<::hglrt::nullable_delta<::hglrt::list<::hgraph::Int>, ::hglrt::list_delta<::hglrt::list<::hgraph::Int>>>> held;

    friend bool operator==(const struct Filled&, const struct Filled&) = default;
};
}  // namespace d_

// struct Reading (TYPE-3), module demo.composites, line 123
struct Reading
{
    ::std::optional<::hgraph::Int> level;

    friend bool operator==(const struct Reading&, const struct Reading&) = default;
};

namespace d_
{
// delta<Reading> (TYPE-16)
struct Reading
{
    ::std::optional<::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>> level;

    friend bool operator==(const struct Reading&, const struct Reading&) = default;
};
}  // namespace d_

}  // namespace hgl::demo::composites::m_

template <>
struct hglrt::fields<::hgl::demo::composites::m_::Point>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::Point::x, &::hgl::demo::composites::m_::Point::y};
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::d_::Point>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::d_::Point::x, &::hgl::demo::composites::m_::d_::Point::y};
};
template <>
struct std::hash<::hgl::demo::composites::m_::Point>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::Point& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct std::hash<::hgl::demo::composites::m_::d_::Point>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::d_::Point& value) const { return ::hglrt::hash_of(value); }
};
// TYPE-9: `Point` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo::composites::m_::Point>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Point", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"x", ::hgraph::Float>, ::hgraph::Field<"y", ::hgraph::Float>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo::composites::m_::Point>::members;
};
template <>
struct hglrt::type_named<::hgl::demo::composites::m_::Point>
{
    static constexpr ::std::string_view name = "demo.composites::Point";
    static constexpr ::std::array<::std::string_view, 2> fields{"x", "y"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo::composites::m_::d_::Point>
{
    static constexpr ::std::string_view name = "delta<demo.composites::Point>";
    static constexpr ::std::array<::std::string_view, 2> fields{"x", "y"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::Line>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::Line::start, &::hgl::demo::composites::m_::Line::end, &::hgl::demo::composites::m_::Line::class_, &::hgl::demo::composites::m_::Line::note};
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::d_::Line>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::d_::Line::start, &::hgl::demo::composites::m_::d_::Line::end, &::hgl::demo::composites::m_::d_::Line::class_, &::hgl::demo::composites::m_::d_::Line::note};
};
template <>
struct std::hash<::hgl::demo::composites::m_::Line>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::Line& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct std::hash<::hgl::demo::composites::m_::d_::Line>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::d_::Line& value) const { return ::hglrt::hash_of(value); }
};
// TYPE-9: `Line` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo::composites::m_::Line>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Line", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"start", ::hgraph::native_bundle<::hgl::demo::composites::m_::Point>::schema>, ::hgraph::Field<"end", ::hgraph::native_bundle<::hgl::demo::composites::m_::Point>::schema>, ::hgraph::Field<"class", ::hgraph::Int>, ::hgraph::Field<"note", ::hgraph::Optional<::hgraph::Str>>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo::composites::m_::Line>::members;
};
template <>
struct hglrt::type_named<::hgl::demo::composites::m_::Line>
{
    static constexpr ::std::string_view name = "demo.composites::Line";
    static constexpr ::std::array<::std::string_view, 4> fields{"start", "end", "class", "note"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo::composites::m_::d_::Line>
{
    static constexpr ::std::string_view name = "delta<demo.composites::Line>";
    static constexpr ::std::array<::std::string_view, 4> fields{"start", "end", "class", "note"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::Tag>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::Tag::name, &::hgl::demo::composites::m_::Tag::rank};
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::d_::Tag>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::d_::Tag::name, &::hgl::demo::composites::m_::d_::Tag::rank};
};
template <>
struct std::hash<::hgl::demo::composites::m_::Tag>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::Tag& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct std::hash<::hgl::demo::composites::m_::d_::Tag>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::d_::Tag& value) const { return ::hglrt::hash_of(value); }
};
// TYPE-9: `Tag` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo::composites::m_::Tag>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Tag", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"name", ::hgraph::Str>, ::hgraph::Field<"rank", ::hgraph::Int>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo::composites::m_::Tag>::members;
};
template <>
struct hglrt::type_named<::hgl::demo::composites::m_::Tag>
{
    static constexpr ::std::string_view name = "demo.composites::Tag";
    static constexpr ::std::array<::std::string_view, 2> fields{"name", "rank"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo::composites::m_::d_::Tag>
{
    static constexpr ::std::string_view name = "delta<demo.composites::Tag>";
    static constexpr ::std::array<::std::string_view, 2> fields{"name", "rank"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::Book>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::Book::owner, &::hgl::demo::composites::m_::Book::tags, &::hgl::demo::composites::m_::Book::prices, &::hgl::demo::composites::m_::Book::side, &::hgl::demo::composites::m_::Book::points};
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::d_::Book>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::d_::Book::owner, &::hgl::demo::composites::m_::d_::Book::tags, &::hgl::demo::composites::m_::d_::Book::prices, &::hgl::demo::composites::m_::d_::Book::side, &::hgl::demo::composites::m_::d_::Book::points};
};
template <>
struct std::hash<::hgl::demo::composites::m_::Book>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::Book& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct std::hash<::hgl::demo::composites::m_::d_::Book>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::d_::Book& value) const { return ::hglrt::hash_of(value); }
};
template <class T_p_>
struct hglrt::fields<::hgl::demo::composites::m_::Box<T_p_>>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::Box<T_p_>::value, &::hgl::demo::composites::m_::Box<T_p_>::count};
};
template <class T_p_>
struct hglrt::fields<::hgl::demo::composites::m_::d_::Box<T_p_>>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::d_::Box<T_p_>::value, &::hgl::demo::composites::m_::d_::Box<T_p_>::count};
};
template <class T_p_>
struct std::hash<::hgl::demo::composites::m_::Box<T_p_>>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::Box<T_p_>& value) const { return ::hglrt::hash_of(value); }
};
template <class T_p_>
struct std::hash<::hgl::demo::composites::m_::d_::Box<T_p_>>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::d_::Box<T_p_>& value) const { return ::hglrt::hash_of(value); }
};
// TYPE-9: `Box` as hgraph's nominal bundle, its fields as `fields` names them.
template <class T_p_>
struct hgraph::native_bundle<::hgl::demo::composites::m_::Box<T_p_>>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Box", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<::hglrt::bundle_value<T_p_>>, ::hgraph::Field<"value", ::hglrt::bundle_value<T_p_>>, ::hgraph::Field<"count", ::hglrt::bundle_value<::hgraph::Int>>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo::composites::m_::Box<T_p_>>::members;
};
template <class T_p_>
struct hglrt::type_named<::hgl::demo::composites::m_::Box<T_p_>>
{
    static ::std::string name() { return ::hglrt::applied_struct_name<T_p_>("demo.composites::Box"); }
    static constexpr ::std::array<::std::string_view, 2> fields{"value", "count"};
    static constexpr bool delta = false;
};
template <class T_p_>
struct hglrt::type_named<::hgl::demo::composites::m_::d_::Box<T_p_>>
{
    static ::std::string name() { return "delta<" + ::hglrt::applied_struct_name<T_p_>("demo.composites::Box") + ">"; }
    static constexpr ::std::array<::std::string_view, 2> fields{"value", "count"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::Empty>
{
    static constexpr auto members = ::std::tuple{};
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::d_::Empty>
{
    static constexpr auto members = ::std::tuple{};
};
template <>
struct std::hash<::hgl::demo::composites::m_::Empty>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::Empty& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct std::hash<::hgl::demo::composites::m_::d_::Empty>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::d_::Empty& value) const { return ::hglrt::hash_of(value); }
};
template <::hgl::demo::composites::m_::Side side_p_>
struct hglrt::fields<::hgl::demo::composites::m_::Sided<side_p_>>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::Sided<side_p_>::count};
};
template <::hgl::demo::composites::m_::Side side_p_>
struct hglrt::fields<::hgl::demo::composites::m_::d_::Sided<side_p_>>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::d_::Sided<side_p_>::count};
};
template <::hgl::demo::composites::m_::Side side_p_>
struct std::hash<::hgl::demo::composites::m_::Sided<side_p_>>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::Sided<side_p_>& value) const { return ::hglrt::hash_of(value); }
};
template <::hgl::demo::composites::m_::Side side_p_>
struct std::hash<::hgl::demo::composites::m_::d_::Sided<side_p_>>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::d_::Sided<side_p_>& value) const { return ::hglrt::hash_of(value); }
};
// TYPE-9: `Sided` as hgraph's nominal bundle, its fields as `fields` names them.
template <::hgl::demo::composites::m_::Side side_p_>
struct hgraph::native_bundle<::hgl::demo::composites::m_::Sided<side_p_>>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", ::hglrt::nominal_struct_name<"Sided", ::hglrt::value_arg<side_p_>>, false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"count", ::hglrt::bundle_value<::hgraph::Int>>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo::composites::m_::Sided<side_p_>>::members;
};
template <::hgl::demo::composites::m_::Side side_p_>
struct hglrt::type_named<::hgl::demo::composites::m_::Sided<side_p_>>
{
    static ::std::string name() { return ::hglrt::applied_struct_name<::hglrt::value_arg<side_p_>>("demo.composites::Sided"); }
    static constexpr ::std::array<::std::string_view, 1> fields{"count"};
    static constexpr bool delta = false;
};
template <::hgl::demo::composites::m_::Side side_p_>
struct hglrt::type_named<::hgl::demo::composites::m_::d_::Sided<side_p_>>
{
    static ::std::string name() { return "delta<" + ::hglrt::applied_struct_name<::hglrt::value_arg<side_p_>>("demo.composites::Sided") + ">"; }
    static constexpr ::std::array<::std::string_view, 1> fields{"count"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::Outcome>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::Outcome::kept};
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::d_::Outcome>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::d_::Outcome::kept};
};
template <>
struct std::hash<::hgl::demo::composites::m_::Outcome>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::Outcome& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct std::hash<::hgl::demo::composites::m_::d_::Outcome>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::d_::Outcome& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::Flags>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::Flags::on, &::hgl::demo::composites::m_::Flags::first};
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::d_::Flags>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::d_::Flags::on, &::hgl::demo::composites::m_::d_::Flags::first};
};
template <>
struct std::hash<::hgl::demo::composites::m_::Flags>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::Flags& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct std::hash<::hgl::demo::composites::m_::d_::Flags>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::d_::Flags& value) const { return ::hglrt::hash_of(value); }
};
// TYPE-9: `Flags` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo::composites::m_::Flags>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Flags", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"on", ::hglrt::list_value<::hgraph::Bool>>, ::hgraph::Field<"first", ::hgraph::Bool>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo::composites::m_::Flags>::members;
};
template <>
struct hglrt::type_named<::hgl::demo::composites::m_::Flags>
{
    static constexpr ::std::string_view name = "demo.composites::Flags";
    static constexpr ::std::array<::std::string_view, 2> fields{"on", "first"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo::composites::m_::d_::Flags>
{
    static constexpr ::std::string_view name = "delta<demo.composites::Flags>";
    static constexpr ::std::array<::std::string_view, 2> fields{"on", "first"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::d_::Base>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::d_::Base::id};
};
template <>
struct std::hash<::hgl::demo::composites::m_::Base>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::Base& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct std::hash<::hgl::demo::composites::m_::d_::Base>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::d_::Base& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::d_::Shape>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::d_::Shape::id, &::hgl::demo::composites::m_::d_::Shape::name};
};
template <>
struct std::hash<::hgl::demo::composites::m_::Shape>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::Shape& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct std::hash<::hgl::demo::composites::m_::d_::Shape>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::d_::Shape& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::Round>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::Round::id, &::hgl::demo::composites::m_::Round::name, &::hgl::demo::composites::m_::Round::radius};
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::d_::Round>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::d_::Round::id, &::hgl::demo::composites::m_::d_::Round::name, &::hgl::demo::composites::m_::d_::Round::radius};
};
template <>
struct std::hash<::hgl::demo::composites::m_::Round>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::Round& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct std::hash<::hgl::demo::composites::m_::d_::Round>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::d_::Round& value) const { return ::hglrt::hash_of(value); }
};
// TYPE-9: `Round` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo::composites::m_::Round>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Round", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"id", ::hgraph::Int>, ::hgraph::Field<"name", ::hgraph::Str>, ::hgraph::Field<"radius", ::hgraph::Float>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo::composites::m_::Round>::members;
};
template <>
struct hglrt::type_named<::hgl::demo::composites::m_::Round>
{
    static constexpr ::std::string_view name = "demo.composites::Round";
    static constexpr ::std::array<::std::string_view, 3> fields{"id", "name", "radius"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo::composites::m_::d_::Round>
{
    static constexpr ::std::string_view name = "delta<demo.composites::Round>";
    static constexpr ::std::array<::std::string_view, 3> fields{"id", "name", "radius"};
    static constexpr bool delta = true;
};
template <class T_p_>
struct hglrt::fields<::hgl::demo::composites::m_::Tagged<T_p_>>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::Tagged<T_p_>::id, &::hgl::demo::composites::m_::Tagged<T_p_>::name, &::hgl::demo::composites::m_::Tagged<T_p_>::tag};
};
template <class T_p_>
struct hglrt::fields<::hgl::demo::composites::m_::d_::Tagged<T_p_>>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::d_::Tagged<T_p_>::id, &::hgl::demo::composites::m_::d_::Tagged<T_p_>::name, &::hgl::demo::composites::m_::d_::Tagged<T_p_>::tag};
};
template <class T_p_>
struct std::hash<::hgl::demo::composites::m_::Tagged<T_p_>>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::Tagged<T_p_>& value) const { return ::hglrt::hash_of(value); }
};
template <class T_p_>
struct std::hash<::hgl::demo::composites::m_::d_::Tagged<T_p_>>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::d_::Tagged<T_p_>& value) const { return ::hglrt::hash_of(value); }
};
// TYPE-9: `Tagged` as hgraph's nominal bundle, its fields as `fields` names them.
template <class T_p_>
struct hgraph::native_bundle<::hgl::demo::composites::m_::Tagged<T_p_>>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Tagged", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<::hglrt::bundle_value<T_p_>>, ::hgraph::Field<"id", ::hglrt::bundle_value<::hgraph::Int>>, ::hgraph::Field<"name", ::hglrt::bundle_value<::hgraph::Str>>, ::hgraph::Field<"tag", ::hglrt::bundle_value<T_p_>>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo::composites::m_::Tagged<T_p_>>::members;
};
template <class T_p_>
struct hglrt::type_named<::hgl::demo::composites::m_::Tagged<T_p_>>
{
    static ::std::string name() { return ::hglrt::applied_struct_name<T_p_>("demo.composites::Tagged"); }
    static constexpr ::std::array<::std::string_view, 3> fields{"id", "name", "tag"};
    static constexpr bool delta = false;
};
template <class T_p_>
struct hglrt::type_named<::hgl::demo::composites::m_::d_::Tagged<T_p_>>
{
    static ::std::string name() { return "delta<" + ::hglrt::applied_struct_name<T_p_>("demo.composites::Tagged") + ">"; }
    static constexpr ::std::array<::std::string_view, 3> fields{"id", "name", "tag"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::d_::Noted>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::d_::Noted::note};
};
template <>
struct std::hash<::hgl::demo::composites::m_::Noted>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::Noted& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct std::hash<::hgl::demo::composites::m_::d_::Noted>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::d_::Noted& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::Memo>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::Memo::note};
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::d_::Memo>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::d_::Memo::note};
};
template <>
struct std::hash<::hgl::demo::composites::m_::Memo>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::Memo& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct std::hash<::hgl::demo::composites::m_::d_::Memo>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::d_::Memo& value) const { return ::hglrt::hash_of(value); }
};
// TYPE-9: `Memo` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo::composites::m_::Memo>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Memo", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"note", ::hgraph::Optional<::hgraph::Str>>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo::composites::m_::Memo>::members;
};
template <>
struct hglrt::type_named<::hgl::demo::composites::m_::Memo>
{
    static constexpr ::std::string_view name = "demo.composites::Memo";
    static constexpr ::std::array<::std::string_view, 1> fields{"note"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo::composites::m_::d_::Memo>
{
    static constexpr ::std::string_view name = "delta<demo.composites::Memo>";
    static constexpr ::std::array<::std::string_view, 1> fields{"note"};
    static constexpr bool delta = true;
};
template <class T_p_>
struct hglrt::fields<::hgl::demo::composites::m_::d_::Holder<T_p_>>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::d_::Holder<T_p_>::value};
};
template <class T_p_>
struct std::hash<::hgl::demo::composites::m_::Holder<T_p_>>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::Holder<T_p_>& value) const { return ::hglrt::hash_of(value); }
};
template <class T_p_>
struct std::hash<::hgl::demo::composites::m_::d_::Holder<T_p_>>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::d_::Holder<T_p_>& value) const { return ::hglrt::hash_of(value); }
};
template <::hgraph::Int n_p_>
struct hglrt::fields<::hgl::demo::composites::m_::d_::Sized<n_p_>>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::d_::Sized<n_p_>::value};
};
template <::hgraph::Int n_p_>
struct std::hash<::hgl::demo::composites::m_::Sized<n_p_>>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::Sized<n_p_>& value) const { return ::hglrt::hash_of(value); }
};
template <::hgraph::Int n_p_>
struct std::hash<::hgl::demo::composites::m_::d_::Sized<n_p_>>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::d_::Sized<n_p_>& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::Pair>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::Pair::value};
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::d_::Pair>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::d_::Pair::value};
};
template <>
struct std::hash<::hgl::demo::composites::m_::Pair>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::Pair& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct std::hash<::hgl::demo::composites::m_::d_::Pair>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::d_::Pair& value) const { return ::hglrt::hash_of(value); }
};
// TYPE-9: `Pair` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo::composites::m_::Pair>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Pair", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"value", ::hglrt::list_value<::hgraph::Int, 2>>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo::composites::m_::Pair>::members;
};
template <>
struct hglrt::type_named<::hgl::demo::composites::m_::Pair>
{
    static constexpr ::std::string_view name = "demo.composites::Pair";
    static constexpr ::std::array<::std::string_view, 1> fields{"value"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo::composites::m_::d_::Pair>
{
    static constexpr ::std::string_view name = "delta<demo.composites::Pair>";
    static constexpr ::std::array<::std::string_view, 1> fields{"value"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::std>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::std::x};
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::d_::std>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::d_::std::x};
};
template <>
struct std::hash<::hgl::demo::composites::m_::std>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::std& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct std::hash<::hgl::demo::composites::m_::d_::std>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::d_::std& value) const { return ::hglrt::hash_of(value); }
};
// TYPE-9: `std` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo::composites::m_::std>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "std", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"x", ::hgraph::Int>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo::composites::m_::std>::members;
};
template <>
struct hglrt::type_named<::hgl::demo::composites::m_::std>
{
    static constexpr ::std::string_view name = "demo.composites::std";
    static constexpr ::std::array<::std::string_view, 1> fields{"x"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo::composites::m_::d_::std>
{
    static constexpr ::std::string_view name = "delta<demo.composites::std>";
    static constexpr ::std::array<::std::string_view, 1> fields{"x"};
    static constexpr bool delta = true;
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::Stocked>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::Stocked::items, &::hgl::demo::composites::m_::Stocked::tags, &::hgl::demo::composites::m_::Stocked::book, &::hgl::demo::composites::m_::Stocked::kept};
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::d_::Stocked>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::d_::Stocked::items, &::hgl::demo::composites::m_::d_::Stocked::tags, &::hgl::demo::composites::m_::d_::Stocked::book, &::hgl::demo::composites::m_::d_::Stocked::kept};
};
template <>
struct std::hash<::hgl::demo::composites::m_::Stocked>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::Stocked& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct std::hash<::hgl::demo::composites::m_::d_::Stocked>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::d_::Stocked& value) const { return ::hglrt::hash_of(value); }
};
template <class T_p_>
struct hglrt::fields<::hgl::demo::composites::m_::Shelf<T_p_>>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::Shelf<T_p_>::items};
};
template <class T_p_>
struct hglrt::fields<::hgl::demo::composites::m_::d_::Shelf<T_p_>>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::d_::Shelf<T_p_>::items};
};
template <class T_p_>
struct std::hash<::hgl::demo::composites::m_::Shelf<T_p_>>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::Shelf<T_p_>& value) const { return ::hglrt::hash_of(value); }
};
template <class T_p_>
struct std::hash<::hgl::demo::composites::m_::d_::Shelf<T_p_>>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::d_::Shelf<T_p_>& value) const { return ::hglrt::hash_of(value); }
};
// TYPE-9: `Shelf` as hgraph's nominal bundle, its fields as `fields` names them.
template <class T_p_>
struct hgraph::native_bundle<::hgl::demo::composites::m_::Shelf<T_p_>>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Shelf", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<::hglrt::bundle_value<T_p_>>, ::hgraph::Field<"items", ::hglrt::bundle_value<::std::optional<::hglrt::list<T_p_>>>>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo::composites::m_::Shelf<T_p_>>::members;
};
template <class T_p_>
struct hglrt::type_named<::hgl::demo::composites::m_::Shelf<T_p_>>
{
    static ::std::string name() { return ::hglrt::applied_struct_name<T_p_>("demo.composites::Shelf"); }
    static constexpr ::std::array<::std::string_view, 1> fields{"items"};
    static constexpr bool delta = false;
};
template <class T_p_>
struct hglrt::type_named<::hgl::demo::composites::m_::d_::Shelf<T_p_>>
{
    static ::std::string name() { return "delta<" + ::hglrt::applied_struct_name<T_p_>("demo.composites::Shelf") + ">"; }
    static constexpr ::std::array<::std::string_view, 1> fields{"items"};
    static constexpr bool delta = true;
};
template <class T_p_>
struct hglrt::fields<::hgl::demo::composites::m_::d_::Slot<T_p_>>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::d_::Slot<T_p_>::held};
};
template <class T_p_>
struct std::hash<::hgl::demo::composites::m_::Slot<T_p_>>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::Slot<T_p_>& value) const { return ::hglrt::hash_of(value); }
};
template <class T_p_>
struct std::hash<::hgl::demo::composites::m_::d_::Slot<T_p_>>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::d_::Slot<T_p_>& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::Filled>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::Filled::held};
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::d_::Filled>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::d_::Filled::held};
};
template <>
struct std::hash<::hgl::demo::composites::m_::Filled>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::Filled& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct std::hash<::hgl::demo::composites::m_::d_::Filled>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::d_::Filled& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::Reading>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::Reading::level};
};
template <>
struct hglrt::fields<::hgl::demo::composites::m_::d_::Reading>
{
    static constexpr auto members = ::std::tuple{&::hgl::demo::composites::m_::d_::Reading::level};
};
template <>
struct std::hash<::hgl::demo::composites::m_::Reading>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::Reading& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct std::hash<::hgl::demo::composites::m_::d_::Reading>
{
    ::std::size_t operator()(const ::hgl::demo::composites::m_::d_::Reading& value) const { return ::hglrt::hash_of(value); }
};
// TYPE-9: `Reading` as hgraph's nominal bundle, its fields as `fields` names them.
template <>
struct hgraph::native_bundle<::hgl::demo::composites::m_::Reading>
{
    using schema = ::hgraph::NominalBundle<"demo.composites", "Reading", false, ::hgraph::BundleParents<>, ::hgraph::BundleArguments<>, ::hgraph::Field<"level", ::hgraph::Optional<::hgraph::Int>>>;
    static constexpr auto members = ::hglrt::fields<::hgl::demo::composites::m_::Reading>::members;
};
template <>
struct hglrt::type_named<::hgl::demo::composites::m_::Reading>
{
    static constexpr ::std::string_view name = "demo.composites::Reading";
    static constexpr ::std::array<::std::string_view, 1> fields{"level"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<::hgl::demo::composites::m_::d_::Reading>
{
    static constexpr ::std::string_view name = "delta<demo.composites::Reading>";
    static constexpr ::std::array<::std::string_view, 1> fields{"level"};
    static constexpr bool delta = true;
};

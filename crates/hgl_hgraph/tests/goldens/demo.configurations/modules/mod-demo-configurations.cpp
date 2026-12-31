// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-configurations.h"
#include "mod-core.h"

namespace hgl::demo_hgl::configurations_hgl::m_
{

namespace n_::from_members_hgl
{
// from_members(const members: set<i64>) -> i64 (source), module demo.configurations, line 39
struct impl_
{
    static constexpr auto name = "demo.configurations::from_members";
    // SOURCE-2: "The first evaluation begins the body".
    static constexpr bool schedule_on_start = true;
    using yielded_type_ = ::hglrt::Yielded<::hgraph::Int>;
    using body_type_ = ::hglrt::generator<yielded_type_>;

    // The body (SOURCE-1), given its configuration by value.
    static body_type_ body_([[maybe_unused]] ::hglrt::set<::hgraph::Int> members_hgl)
    {
        for ([[maybe_unused]] const ::hgraph::Int& member_hgl : members_hgl)
        {
            {
                yielded_type_ yielded_{::hgraph::TimeDelta{1000000}, member_hgl};
                co_yield ::std::move(yielded_);
            }
        }
        co_return;
    }

    // The node's state (TIME-6): the body, where it is, and the
    // timing of its yields.
    struct state_type_
    {
        ::hglrt::Source<::hgraph::Int> source_{};
        ::std::optional<body_type_> frame_{};
        ::std::optional<body_type_::iterator> at_{};
    };

    static void start(::hgraph::Scalar<"members", ::hglrt::configured<::hglrt::set<::hgraph::Int>>> members_hgl, ::hgraph::State<state_type_> state_)
    {
        state_.set(state_type_{});
        state_type_& kept_ = state_.modify();
        kept_.frame_.emplace(body_(members_hgl.value().held));
    }

    // SOURCE-3: what is due now is published, and the node asks for
    // a wake at the next target.
    static void eval([[maybe_unused]] ::hgraph::Scalar<"members", ::hglrt::configured<::hglrt::set<::hgraph::Int>>> members_hgl, ::hgraph::State<state_type_> state_, ::hgraph::DateTime now_, ::hgraph::NodeScheduler scheduler_, ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        state_type_& kept_ = state_.modify();
        ::hglrt::resume(
            kept_.source_, now_, scheduler_,
            [&kept_]() -> ::std::optional<yielded_type_> {
                if (!kept_.at_.has_value())
                {
                    kept_.at_.emplace(kept_.frame_->begin());
                }
                else
                {
                    ++*kept_.at_;
                }
                if (*kept_.at_ == ::std::default_sentinel)
                {
                    return ::std::nullopt;
                }
                return ::std::optional<yielded_type_>{**kept_.at_};
            },
            [&out_](::hgraph::Int value_) { ::hglrt::publish(out_, value_); });
    }

    // SOURCE-4: the body's frame, and the locals in it, end with the run.
    static void stop(::hgraph::State<state_type_> state_)
    {
        state_type_& kept_ = state_.modify();
        kept_.at_.reset();
        kept_.frame_.reset();
    }
};
}  // namespace n_::from_members_hgl
}  // namespace hgl::demo_hgl::configurations_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::configurations_hgl::m_::n_::from_members_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::configurations_hgl::m_::n_::from_members_hgl::impl_::state_type_>("hgl:demo.configurations::from_members.state");
    }
};

namespace hgl::demo_hgl::configurations_hgl::m_
{
namespace w_
{
// from_members(const members: set<i64>) -> i64 (source), module demo.configurations, line 39
::hgraph::Port<::hgraph::TS<::hgraph::Int>> from_members_hgl(::hgraph::Wiring& wiring_, const ::hglrt::set<::hgraph::Int>& members_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::from_members_hgl::impl_>(wiring_, ::hglrt::configured<::hglrt::set<::hgraph::Int>>{members_hgl});
}
}  // namespace w_

namespace n_::from_book_hgl
{
// from_book(const book: dict<str, i64>) -> i64 (source), module demo.configurations, line 45
struct impl_
{
    static constexpr auto name = "demo.configurations::from_book";
    // SOURCE-2: "The first evaluation begins the body".
    static constexpr bool schedule_on_start = true;
    using yielded_type_ = ::hglrt::Yielded<::hgraph::Int>;
    using body_type_ = ::hglrt::generator<yielded_type_>;

    // The body (SOURCE-1), given its configuration by value.
    static body_type_ body_([[maybe_unused]] ::hglrt::dict<::hgraph::Str, ::hgraph::Int> book_hgl)
    {
        for ([[maybe_unused]] const auto& [key_hgl, value_hgl] : book_hgl)
        {
            {
                yielded_type_ yielded_{::hgraph::TimeDelta{1000000}, value_hgl};
                co_yield ::std::move(yielded_);
            }
        }
        co_return;
    }

    // The node's state (TIME-6): the body, where it is, and the
    // timing of its yields.
    struct state_type_
    {
        ::hglrt::Source<::hgraph::Int> source_{};
        ::std::optional<body_type_> frame_{};
        ::std::optional<body_type_::iterator> at_{};
    };

    static void start(::hgraph::Scalar<"book", ::hglrt::configured<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>> book_hgl, ::hgraph::State<state_type_> state_)
    {
        state_.set(state_type_{});
        state_type_& kept_ = state_.modify();
        kept_.frame_.emplace(body_(book_hgl.value().held));
    }

    // SOURCE-3: what is due now is published, and the node asks for
    // a wake at the next target.
    static void eval([[maybe_unused]] ::hgraph::Scalar<"book", ::hglrt::configured<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>> book_hgl, ::hgraph::State<state_type_> state_, ::hgraph::DateTime now_, ::hgraph::NodeScheduler scheduler_, ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        state_type_& kept_ = state_.modify();
        ::hglrt::resume(
            kept_.source_, now_, scheduler_,
            [&kept_]() -> ::std::optional<yielded_type_> {
                if (!kept_.at_.has_value())
                {
                    kept_.at_.emplace(kept_.frame_->begin());
                }
                else
                {
                    ++*kept_.at_;
                }
                if (*kept_.at_ == ::std::default_sentinel)
                {
                    return ::std::nullopt;
                }
                return ::std::optional<yielded_type_>{**kept_.at_};
            },
            [&out_](::hgraph::Int value_) { ::hglrt::publish(out_, value_); });
    }

    // SOURCE-4: the body's frame, and the locals in it, end with the run.
    static void stop(::hgraph::State<state_type_> state_)
    {
        state_type_& kept_ = state_.modify();
        kept_.at_.reset();
        kept_.frame_.reset();
    }
};
}  // namespace n_::from_book_hgl
}  // namespace hgl::demo_hgl::configurations_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::configurations_hgl::m_::n_::from_book_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::configurations_hgl::m_::n_::from_book_hgl::impl_::state_type_>("hgl:demo.configurations::from_book.state");
    }
};

namespace hgl::demo_hgl::configurations_hgl::m_
{
namespace w_
{
// from_book(const book: dict<str, i64>) -> i64 (source), module demo.configurations, line 45
::hgraph::Port<::hgraph::TS<::hgraph::Int>> from_book_hgl(::hgraph::Wiring& wiring_, const ::hglrt::dict<::hgraph::Str, ::hgraph::Int>& book_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::from_book_hgl::impl_>(wiring_, ::hglrt::configured<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{book_hgl});
}
}  // namespace w_

namespace n_::shifted_hgl
{
// shifted(x: i64, const by: tuple<i64, i64>) -> i64 (node), module demo.configurations, line 54
struct impl_
{
    static constexpr auto name = "demo.configurations::shifted";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::std::tuple<::hgraph::Int, ::hgraph::Int>> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 55 (TIME-3)
        {
            ::hglrt::publish(out_, [&] { const ::hgraph::Int argument_00_ = ::hglrt::add__i64_i64(::hglrt::checked_whole(x_hgl), ::hglrt::tuple_position<0>(by_hgl.value())); const ::hgraph::Int& argument_01_ = ::hglrt::tuple_position<1>(by_hgl.value()); return ::hglrt::add__i64_i64(argument_00_, argument_01_); }());
            return;
        }
    }
};
}  // namespace n_::shifted_hgl
namespace w_
{
// shifted(x: i64, const by: tuple<i64, i64>) -> i64 (node), module demo.configurations, line 54
::hgraph::Port<::hgraph::TS<::hgraph::Int>> shifted_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::std::tuple<::hgraph::Int, ::hgraph::Int>& by_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::shifted_hgl::impl_>(wiring_, x_hgl, by_hgl);
}
}  // namespace w_

namespace n_::first_hgl
{
// first(probe: bool, const h: Holder) -> i64 (node), module demo.configurations, line 58
struct impl_
{
    static constexpr auto name = "demo.configurations::first";

    static void eval([[maybe_unused]] ::hgraph::In<"probe", ::hgraph::TS<::hgraph::Bool>> probe_hgl, [[maybe_unused]] ::hgraph::Scalar<"h", ::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl> h_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 59 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::item((h_hgl.value()).xs_hgl, 0), (h_hgl.value()).n_hgl));
            return;
        }
    }
};
}  // namespace n_::first_hgl
namespace w_
{
// first(probe: bool, const h: Holder) -> i64 (node), module demo.configurations, line 58
::hgraph::Port<::hgraph::TS<::hgraph::Int>> first_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, const ::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl& h_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::first_hgl::impl_>(wiring_, probe_hgl, h_hgl);
}
}  // namespace w_

namespace n_::noted_bid_hgl
{
// noted_bid(x: i64, const q: Noted) -> i64 (node), module demo.configurations, line 62
struct impl_
{
    static constexpr auto name = "demo.configurations::noted_bid";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"q", ::hgl::demo_hgl::configurations_hgl::m_::Noted_hgl> q_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 63 (TIME-3)
        {
            if ((!((q_hgl.value()).note_hgl).has_value()))
            {
                ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(x_hgl), (q_hgl.value()).bid_hgl));
                return;
            }
            ::hglrt::publish(out_, ::hglrt::neg__i64(1));
            return;
        }
    }
};
}  // namespace n_::noted_bid_hgl
namespace w_
{
// noted_bid(x: i64, const q: Noted) -> i64 (node), module demo.configurations, line 62
::hgraph::Port<::hgraph::TS<::hgraph::Int>> noted_bid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::hgl::demo_hgl::configurations_hgl::m_::Noted_hgl& q_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::noted_bid_hgl::impl_>(wiring_, x_hgl, q_hgl);
}
}  // namespace w_

namespace n_::nudged_hgl
{
// nudged(x: i64, const by: i64?) -> i64 (node), module demo.configurations, line 69
struct impl_
{
    static constexpr auto name = "demo.configurations::nudged";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::std::optional<::hgraph::Int>> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 70 (TIME-3)
        {
            if ((!by_hgl.value().has_value()))
            {
                ::hglrt::publish(out_, ::hglrt::checked_whole(x_hgl));
                return;
            }
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(x_hgl), (*by_hgl.value())));
            return;
        }
    }
};
}  // namespace n_::nudged_hgl
namespace w_
{
// nudged(x: i64, const by: i64?) -> i64 (node), module demo.configurations, line 69
::hgraph::Port<::hgraph::TS<::hgraph::Int>> nudged_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::optional<::hgraph::Int> by_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::nudged_hgl::impl_>(wiring_, x_hgl, by_hgl);
}
}  // namespace w_

namespace n_::held_or_hgl
{
// held_or(x: i64, const h: Holder?) -> i64 (node), module demo.configurations, line 79
struct impl_
{
    static constexpr auto name = "demo.configurations::held_or";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"h", ::std::optional<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl>> h_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 80 (TIME-3)
        {
            if (h_hgl.value().has_value())
            {
                ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(x_hgl), ((*h_hgl.value())).n_hgl));
                return;
            }
            ::hglrt::publish(out_, ::hglrt::checked_whole(x_hgl));
            return;
        }
    }
};
}  // namespace n_::held_or_hgl
namespace w_
{
// held_or(x: i64, const h: Holder?) -> i64 (node), module demo.configurations, line 79
::hgraph::Port<::hgraph::TS<::hgraph::Int>> held_or_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::std::optional<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl>& h_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::held_or_hgl::impl_>(wiring_, x_hgl, h_hgl);
}
}  // namespace w_

namespace n_::tagged_or_hgl
{
// tagged_or(x: i64, const t: Tagged?) -> i64 (node), module demo.configurations, line 86
struct impl_
{
    static constexpr auto name = "demo.configurations::tagged_or";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"t", ::std::optional<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl>> t_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 87 (TIME-3)
        {
            if (t_hgl.value().has_value())
            {
                ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(x_hgl), ((*t_hgl.value())).n_hgl));
                return;
            }
            ::hglrt::publish(out_, ::hglrt::checked_whole(x_hgl));
            return;
        }
    }
};
}  // namespace n_::tagged_or_hgl
namespace w_
{
// tagged_or(x: i64, const t: Tagged?) -> i64 (node), module demo.configurations, line 86
::hgraph::Port<::hgraph::TS<::hgraph::Int>> tagged_or_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::std::optional<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl>& t_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::tagged_or_hgl::impl_>(wiring_, x_hgl, t_hgl);
}
}  // namespace w_

namespace n_::tagged_value_hgl
{
// tagged_value(x: i64, const t: Tagged) -> i64 (node), module demo.configurations, line 93
struct impl_
{
    static constexpr auto name = "demo.configurations::tagged_value";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"t", ::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl> t_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 94 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(x_hgl), (t_hgl.value()).n_hgl));
            return;
        }
    }
};
}  // namespace n_::tagged_value_hgl
namespace w_
{
// tagged_value(x: i64, const t: Tagged) -> i64 (node), module demo.configurations, line 93
::hgraph::Port<::hgraph::TS<::hgraph::Int>> tagged_value_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl& t_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::tagged_value_hgl::impl_>(wiring_, x_hgl, t_hgl);
}
}  // namespace w_

namespace n_::tagged_first_hgl
{
// tagged_first(x: i64, const tagged: list<Tagged>) -> i64 (node), module demo.configurations, line 97
struct impl_
{
    static constexpr auto name = "demo.configurations::tagged_first";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"tagged", ::hglrt::list<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl>> tagged_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 98 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(x_hgl), (::hglrt::item(tagged_hgl.value(), 0)).n_hgl));
            return;
        }
    }
};
}  // namespace n_::tagged_first_hgl
namespace w_
{
// tagged_first(x: i64, const tagged: list<Tagged>) -> i64 (node), module demo.configurations, line 97
::hgraph::Port<::hgraph::TS<::hgraph::Int>> tagged_first_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::hglrt::list<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl>& tagged_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::tagged_first_hgl::impl_>(wiring_, x_hgl, tagged_hgl);
}
}  // namespace w_

namespace n_::pair_or_hgl
{
// pair_or(x: i64, const t: tuple<i64, i64>?) -> i64 (node), module demo.configurations, line 101
struct impl_
{
    static constexpr auto name = "demo.configurations::pair_or";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"t", ::std::optional<::std::tuple<::hgraph::Int, ::hgraph::Int>>> t_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 102 (TIME-3)
        {
            if ((!t_hgl.value().has_value()))
            {
                ::hglrt::publish(out_, ::hglrt::checked_whole(x_hgl));
                return;
            }
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(x_hgl), ::hglrt::tuple_position<0>((*t_hgl.value()))));
            return;
        }
    }
};
}  // namespace n_::pair_or_hgl
namespace w_
{
// pair_or(x: i64, const t: tuple<i64, i64>?) -> i64 (node), module demo.configurations, line 101
::hgraph::Port<::hgraph::TS<::hgraph::Int>> pair_or_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::std::optional<::std::tuple<::hgraph::Int, ::hgraph::Int>>& t_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::pair_or_hgl::impl_>(wiring_, x_hgl, t_hgl);
}
}  // namespace w_

namespace n_::held_first_hgl
{
// held_first(x: i64, const hs: list<Holder>) -> i64 (node), module demo.configurations, line 108
struct impl_
{
    static constexpr auto name = "demo.configurations::held_first";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"hs", ::hglrt::list<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl>> hs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 109 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(x_hgl), (::hglrt::item(hs_hgl.value(), 0)).n_hgl));
            return;
        }
    }
};
}  // namespace n_::held_first_hgl
namespace w_
{
// held_first(x: i64, const hs: list<Holder>) -> i64 (node), module demo.configurations, line 108
::hgraph::Port<::hgraph::TS<::hgraph::Int>> held_first_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::hglrt::list<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl>& hs_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::held_first_hgl::impl_>(wiring_, x_hgl, hs_hgl);
}
}  // namespace w_

namespace n_::paired_hgl
{
// paired(x: i64, const ts: list<tuple<i64, i64>>) -> i64 (node), module demo.configurations, line 112
struct impl_
{
    static constexpr auto name = "demo.configurations::paired";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"ts", ::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Int>>> ts_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 113 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(x_hgl), ::hglrt::tuple_position<1>(::hglrt::item(ts_hgl.value(), 0))));
            return;
        }
    }
};
}  // namespace n_::paired_hgl
namespace w_
{
// paired(x: i64, const ts: list<tuple<i64, i64>>) -> i64 (node), module demo.configurations, line 112
::hgraph::Port<::hgraph::TS<::hgraph::Int>> paired_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Int>>& ts_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::paired_hgl::impl_>(wiring_, x_hgl, ts_hgl);
}
}  // namespace w_

namespace n_::fixed_hgl
{
// fixed(x: i64, const fs: list<i64, 2>) -> i64 (node), module demo.configurations, line 116
struct impl_
{
    static constexpr auto name = "demo.configurations::fixed";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"fs", ::std::array<::hgraph::Int, 2>> fs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 117 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(x_hgl), ::hglrt::item(fs_hgl.value(), 1)));
            return;
        }
    }
};
}  // namespace n_::fixed_hgl
namespace w_
{
// fixed(x: i64, const fs: list<i64, 2>) -> i64 (node), module demo.configurations, line 116
::hgraph::Port<::hgraph::TS<::hgraph::Int>> fixed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::std::array<::hgraph::Int, 2>& fs_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::fixed_hgl::impl_>(wiring_, x_hgl, fs_hgl);
}
}  // namespace w_

namespace n_::failed_label_hgl
{
// failed_label(x: i64, const failure: error) -> str (node), module demo.configurations, line 121
struct impl_
{
    static constexpr auto name = "demo.configurations::failed_label";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"failure", ::hglrt::identified<::hglrt::error>> failure_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_)
    {
        // when, line 122 (TIME-3)
        {
            [[maybe_unused]] const ::std::optional<::hgraph::Str> code_hgl = (failure_hgl.value().held).code;
            if ((!code_hgl.has_value()))
            {
                ::hglrt::publish(out_, (failure_hgl.value().held).message);
                return;
            }
            ::hglrt::publish(out_, [&] { const ::hgraph::Str argument_00_ = ::hglrt::add__str_str((*code_hgl), ::hgraph::Str{":"}); const ::hgraph::Str argument_01_ = (failure_hgl.value().held).message; return ::hglrt::add__str_str(argument_00_, argument_01_); }());
            return;
        }
    }
};
}  // namespace n_::failed_label_hgl
namespace w_
{
// failed_label(x: i64, const failure: error) -> str (node), module demo.configurations, line 121
::hgraph::Port<::hgraph::TS<::hgraph::Str>> failed_label_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::hglrt::error& failure_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::failed_label_hgl::impl_>(wiring_, x_hgl, ::hglrt::identified<::hglrt::error>{failure_hgl});
}
}  // namespace w_

namespace n_::error_or_hgl
{
// error_or(x: i64, const failure: error?) -> str (node), module demo.configurations, line 129
struct impl_
{
    static constexpr auto name = "demo.configurations::error_or";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"failure", ::hglrt::identified<::std::optional<::hglrt::error>>> failure_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_)
    {
        // when, line 130 (TIME-3)
        {
            if ((!failure_hgl.value().held.has_value()))
            {
                ::hglrt::publish(out_, ::hgraph::Str{"none"});
                return;
            }
            ::hglrt::publish(out_, ((*failure_hgl.value().held)).message);
            return;
        }
    }
};
}  // namespace n_::error_or_hgl
namespace w_
{
// error_or(x: i64, const failure: error?) -> str (node), module demo.configurations, line 129
::hgraph::Port<::hgraph::TS<::hgraph::Str>> error_or_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::std::optional<::hglrt::error>& failure_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::error_or_hgl::impl_>(wiring_, x_hgl, ::hglrt::identified<::std::optional<::hglrt::error>>{failure_hgl});
}
}  // namespace w_

namespace n_::errors_first_hgl
{
// errors_first(x: i64, const failures: list<error>) -> str (node), module demo.configurations, line 136
struct impl_
{
    static constexpr auto name = "demo.configurations::errors_first";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"failures", ::hglrt::identified<::hglrt::list<::hglrt::error>>> failures_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_)
    {
        // when, line 137 (TIME-3)
        {
            ::hglrt::publish(out_, (::hglrt::item(failures_hgl.value().held, 0)).message);
            return;
        }
    }
};
}  // namespace n_::errors_first_hgl
namespace w_
{
// errors_first(x: i64, const failures: list<error>) -> str (node), module demo.configurations, line 136
::hgraph::Port<::hgraph::TS<::hgraph::Str>> errors_first_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::hglrt::list<::hglrt::error>& failures_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::errors_first_hgl::impl_>(wiring_, x_hgl, ::hglrt::identified<::hglrt::list<::hglrt::error>>{failures_hgl});
}
}  // namespace w_

namespace n_::both_hgl
{
// both(x: i64) -> i64 (graph), module demo.configurations, line 141
struct impl_
{
    // The call of `add_` on line 142, lifted (FN-6).
    struct lifted_02_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.configurations:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::In<"rhs", ::hgraph::TS<::hgraph::Int>> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(lhs_hgl), ::hglrt::checked_whole(rhs_hgl)));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::both", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::shifted_hgl(wiring_, x_hgl, ::std::tuple<::hgraph::Int, ::hgraph::Int>{1, 2});
        const auto port_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::shifted_hgl(wiring_, x_hgl, ::std::tuple<::hgraph::Int, ::hgraph::Int>{10, 20});
        return ::hglrt::shared_node<lifted_02_>(wiring_, port_00_, port_01_);
    }
};
}  // namespace n_::both_hgl
namespace w_
{
// both(x: i64) -> i64 (graph), module demo.configurations, line 141
::hgraph::Port<::hgraph::TS<::hgraph::Int>> both_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::both_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

namespace n_::holders_hgl
{
// holders(probe: bool) -> i64 (graph), module demo.configurations, line 145
struct impl_
{
    // The call of `add_` on line 146, lifted (FN-6).
    struct lifted_02_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.configurations:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::In<"rhs", ::hgraph::TS<::hgraph::Int>> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(lhs_hgl), ::hglrt::checked_whole(rhs_hgl)));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::holders", call_site_};
        return body_(wiring_, probe_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::first_hgl(wiring_, probe_hgl, ::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl{::hglrt::list<::hgraph::Int>{5}, 1});
        const auto port_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::first_hgl(wiring_, probe_hgl, ::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl{::hglrt::list<::hgraph::Int>{50}, 10});
        return ::hglrt::shared_node<lifted_02_>(wiring_, port_00_, port_01_);
    }
};
}  // namespace n_::holders_hgl
namespace w_
{
// holders(probe: bool) -> i64 (graph), module demo.configurations, line 145
::hgraph::Port<::hgraph::TS<::hgraph::Int>> holders_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::holders_hgl::impl_::compose(wiring_, probe_hgl, call_site_);
}
}  // namespace w_

namespace n_::join_text_hgl
{
// join_text(a: str, b: str) -> str (node), module demo.configurations, line 149
struct impl_
{
    static constexpr auto name = "demo.configurations::join_text";

    static void eval([[maybe_unused]] ::hgraph::In<"a", ::hgraph::TS<::hgraph::Str>> a_hgl, [[maybe_unused]] ::hgraph::In<"b", ::hgraph::TS<::hgraph::Str>> b_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_)
    {
        // when, line 150 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::add__str_str(::hglrt::add__str_str(::hglrt::checked_whole(a_hgl), ::hgraph::Str{"|"}), ::hglrt::checked_whole(b_hgl)));
            return;
        }
    }
};
}  // namespace n_::join_text_hgl
namespace w_
{
// join_text(a: str, b: str) -> str (node), module demo.configurations, line 149
::hgraph::Port<::hgraph::TS<::hgraph::Str>> join_text_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> b_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::join_text_hgl::impl_>(wiring_, a_hgl, b_hgl);
}
}  // namespace w_

namespace n_::error_codes_hgl
{
// error_codes(x: i64) -> str (graph), module demo.configurations, line 153
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::error_codes", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::failed_label_hgl(wiring_, x_hgl, ::hglrt::make_error(::hgraph::Str{"bad"}, ::hgraph::Str{"a"}));
        const auto port_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::failed_label_hgl(wiring_, x_hgl, ::hglrt::make_error(::hgraph::Str{"bad"}, ::hgraph::Str{"b"}));
        return ::hgl::demo_hgl::configurations_hgl::m_::w_::join_text_hgl(wiring_, port_00_, port_01_);
    }
};
}  // namespace n_::error_codes_hgl
namespace w_
{
// error_codes(x: i64) -> str (graph), module demo.configurations, line 153
::hgraph::Port<::hgraph::TS<::hgraph::Str>> error_codes_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::error_codes_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

namespace n_::mark_hgl
{
// mark(x: i64, const failure: error?) -> i64 (node), module demo.configurations, line 162
struct impl_
{
    static constexpr auto name = "demo.configurations::mark";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"failure", ::hglrt::identified<::std::optional<::hglrt::error>>> failure_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 163 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::checked_whole(x_hgl));
            return;
        }
    }
};
}  // namespace n_::mark_hgl
namespace w_
{
// mark(x: i64, const failure: error?) -> i64 (node), module demo.configurations, line 162
::hgraph::Port<::hgraph::TS<::hgraph::Int>> mark_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::std::optional<::hglrt::error>& failure_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::mark_hgl::impl_>(wiring_, x_hgl, ::hglrt::identified<::std::optional<::hglrt::error>>{failure_hgl});
}
}  // namespace w_

namespace n_::selected_hgl
{
// selected(second: bool, ref a: i64, ref b: i64) -> ref i64 (node), module demo.configurations, line 166
struct impl_
{
    static constexpr auto name = "demo.configurations::selected";

    // The node's `state` and `cache` (TIME-6).
    struct state_type_
    {
        // TIME-3, TIME-10: true until the first evaluation in the start cycle.
        bool ref_start_pending_{true};
        // The cycle the node started in (CTRL-2).
        ::hgraph::DateTime start_time_{};
        // TIME-3, END-4: what is kept of each input as an evaluation ends.
        ::hglrt::InputRecord input_valid_1_{};
        ::hglrt::InputRecord input_valid_2_{};
    };

    static void start([[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::DateTime start_now_)
    {
        state_.set(state_type_{});
        state_.modify().start_time_ = start_now_;
    }

    static void eval([[maybe_unused]] ::hgraph::In<"second", ::hgraph::TS<::hgraph::Bool>, ::hgraph::InputValidity::Unchecked> second_hgl, [[maybe_unused]] ::hgraph::In<"a", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> a_hgl, [[maybe_unused]] ::hgraph::In<"b", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> b_hgl, [[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::Out<::hgraph::REF<::hgraph::TS<::hgraph::Int>>> out_, [[maybe_unused]] ::hgraph::DateTime start_now_)
    {
        [[maybe_unused]] const ::hglrt::LossWatch input_loss_1_{a_hgl, state_.modify().input_valid_1_, state_.ref().start_time_};
        [[maybe_unused]] const ::hglrt::LossWatch input_loss_2_{b_hgl, state_.modify().input_valid_2_, state_.ref().start_time_};
        // TIME-4: what every handler requires.
        if (!(::hglrt::fn_valid(second_hgl))) return;
        // TIME-3, TIME-10, FN-20: an active `ref`'s initial designation wakes the start cycle.
        const bool ref_start_designated_ = state_.ref().ref_start_pending_ && start_now_ == state_.ref().start_time_ && ((::hglrt::fn_is_active(a_hgl) && ::hglrt::fn_valid(a_hgl)) || (::hglrt::fn_is_active(b_hgl) && ::hglrt::fn_valid(b_hgl)));
        // TIME-3, TIME-10, FN-20: filter hgraph's active-REF startup callback in the start cycle.
        if (state_.ref().ref_start_pending_)
        {
            state_type_& ref_start_ = state_.modify();
            ref_start_.ref_start_pending_ = false;
            if (start_now_ == ref_start_.start_time_ && !(ref_start_designated_ || (::hglrt::fn_is_active(second_hgl) && ::hglrt::ticked(second_hgl)) || (::hglrt::fn_is_active(a_hgl) && ::hglrt::ticked(a_hgl, input_loss_1_)) || (::hglrt::fn_is_active(b_hgl) && ::hglrt::ticked(b_hgl, input_loss_2_))))
            {
                return;
            }
        }
        if (!(ref_start_designated_ || (::hglrt::fn_is_active(second_hgl) && ::hglrt::ticked(second_hgl)) || (::hglrt::fn_is_active(a_hgl) && ::hglrt::ticked(a_hgl, input_loss_1_)) || (::hglrt::fn_is_active(b_hgl) && ::hglrt::ticked(b_hgl, input_loss_2_)))) return;
        // when, line 167 (TIME-3)
        {
            if (::hglrt::checked_whole(second_hgl))
            {
                out_.set(::hglrt::designation(b_hgl));
                return;
            }
            out_.set(::hglrt::designation(a_hgl));
            return;
        }
    }
};
}  // namespace n_::selected_hgl
}  // namespace hgl::demo_hgl::configurations_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::configurations_hgl::m_::n_::selected_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::configurations_hgl::m_::n_::selected_hgl::impl_::state_type_>("hgl:demo.configurations::selected.state");
    }
};

namespace hgl::demo_hgl::configurations_hgl::m_
{
namespace w_
{
// selected(second: bool, ref a: i64, ref b: i64) -> ref i64 (node), module demo.configurations, line 166
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::selected_hgl::impl_>(wiring_, second_hgl, ::hglrt::designated(wiring_, a_hgl), ::hglrt::designated(wiring_, b_hgl)).as<::hgraph::TS<::hgraph::Int>>();
}
}  // namespace w_

namespace n_::seen_hgl
{
// seen(x: i64) -> i64 (node), module demo.configurations, line 173
struct impl_
{
    static constexpr auto name = "demo.configurations::seen";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 174 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::checked_whole(x_hgl));
            return;
        }
    }
};
}  // namespace n_::seen_hgl
namespace w_
{
// seen(x: i64) -> i64 (node), module demo.configurations, line 173
::hgraph::Port<::hgraph::TS<::hgraph::Int>> seen_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::seen_hgl::impl_>(wiring_, x_hgl);
}
}  // namespace w_

namespace n_::equal_marks_hgl
{
// equal_marks(second: bool, x: i64) -> i64 (graph), module demo.configurations, line 177
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::equal_marks", call_site_};
        return body_(wiring_, second_hgl, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto argument_00_ = second_hgl;
        const auto port_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::mark_hgl(wiring_, x_hgl, ::std::nullopt);
        const auto port_02_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::mark_hgl(wiring_, x_hgl, ::std::nullopt);
        const auto port_03_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::selected_hgl(wiring_, argument_00_, port_01_, port_02_);
        return ::hgl::demo_hgl::configurations_hgl::m_::w_::seen_hgl(wiring_, port_03_);
    }
};
}  // namespace n_::equal_marks_hgl
namespace w_
{
// equal_marks(second: bool, x: i64) -> i64 (graph), module demo.configurations, line 177
::hgraph::Port<::hgraph::TS<::hgraph::Int>> equal_marks_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::equal_marks_hgl::impl_::compose(wiring_, second_hgl, x_hgl, call_site_);
}
}  // namespace w_

namespace n_::equal_errors_hgl
{
// equal_errors(second: bool, x: i64) -> i64 (graph), module demo.configurations, line 180
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::equal_errors", call_site_};
        return body_(wiring_, second_hgl, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto argument_00_ = second_hgl;
        const auto port_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::mark_hgl(wiring_, x_hgl, ::hglrt::make_error(::hgraph::Str{"a"}, ::std::nullopt));
        const auto port_02_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::mark_hgl(wiring_, x_hgl, ::hglrt::make_error(::hgraph::Str{"a"}, ::std::nullopt));
        const auto port_03_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::selected_hgl(wiring_, argument_00_, port_01_, port_02_);
        return ::hgl::demo_hgl::configurations_hgl::m_::w_::seen_hgl(wiring_, port_03_);
    }
};
}  // namespace n_::equal_errors_hgl
namespace w_
{
// equal_errors(second: bool, x: i64) -> i64 (graph), module demo.configurations, line 180
::hgraph::Port<::hgraph::TS<::hgraph::Int>> equal_errors_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::equal_errors_hgl::impl_::compose(wiring_, second_hgl, x_hgl, call_site_);
}
}  // namespace w_

namespace n_::other_errors_hgl
{
// other_errors(second: bool, x: i64) -> i64 (graph), module demo.configurations, line 183
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::other_errors", call_site_};
        return body_(wiring_, second_hgl, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto argument_00_ = second_hgl;
        const auto port_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::mark_hgl(wiring_, x_hgl, ::hglrt::make_error(::hgraph::Str{"a"}, ::std::nullopt));
        const auto port_02_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::mark_hgl(wiring_, x_hgl, ::hglrt::make_error(::hgraph::Str{"b"}, ::std::nullopt));
        const auto port_03_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::selected_hgl(wiring_, argument_00_, port_01_, port_02_);
        return ::hgl::demo_hgl::configurations_hgl::m_::w_::seen_hgl(wiring_, port_03_);
    }
};
}  // namespace n_::other_errors_hgl
namespace w_
{
// other_errors(second: bool, x: i64) -> i64 (graph), module demo.configurations, line 183
::hgraph::Port<::hgraph::TS<::hgraph::Int>> other_errors_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::other_errors_hgl::impl_::compose(wiring_, second_hgl, x_hgl, call_site_);
}
}  // namespace w_

// const not_a_number: f64 (UNIT-13), module demo.configurations, line 187
const ::hgraph::Float& not_a_number_hgl()
{
    static const ::hgraph::Float value_ = ::hglrt::module_constant([&]() -> ::hgraph::Float { return ::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(0.0, 0.0); });
    return value_;
}

namespace n_::weighed_hgl
{
// weighed(x: i64, const by: tuple<error?, f64>) -> i64 (node), module demo.configurations, line 189
struct impl_
{
    static constexpr auto name = "demo.configurations::weighed";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::hglrt::identified<::std::tuple<::std::optional<::hglrt::error>, ::hgraph::Float>>> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 190 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::checked_whole(x_hgl));
            return;
        }
    }
};
}  // namespace n_::weighed_hgl
namespace w_
{
// weighed(x: i64, const by: tuple<error?, f64>) -> i64 (node), module demo.configurations, line 189
::hgraph::Port<::hgraph::TS<::hgraph::Int>> weighed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::std::tuple<::std::optional<::hglrt::error>, ::hgraph::Float>& by_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::weighed_hgl::impl_>(wiring_, x_hgl, ::hglrt::identified<::std::tuple<::std::optional<::hglrt::error>, ::hgraph::Float>>{by_hgl});
}
}  // namespace w_

namespace n_::equal_nans_hgl
{
// equal_nans(second: bool, x: i64) -> i64 (graph), module demo.configurations, line 193
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::equal_nans", call_site_};
        return body_(wiring_, second_hgl, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto argument_00_ = second_hgl;
        const auto port_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::weighed_hgl(wiring_, x_hgl, ::std::tuple<::std::optional<::hglrt::error>, ::hgraph::Float>{::std::nullopt, ::hgl::demo_hgl::configurations_hgl::m_::not_a_number_hgl()});
        const auto port_02_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::weighed_hgl(wiring_, x_hgl, ::std::tuple<::std::optional<::hglrt::error>, ::hgraph::Float>{::std::nullopt, ::hglrt::neg__f64(::hgl::demo_hgl::configurations_hgl::m_::not_a_number_hgl())});
        const auto port_03_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::selected_hgl(wiring_, argument_00_, port_01_, port_02_);
        return ::hgl::demo_hgl::configurations_hgl::m_::w_::seen_hgl(wiring_, port_03_);
    }
};
}  // namespace n_::equal_nans_hgl
namespace w_
{
// equal_nans(second: bool, x: i64) -> i64 (graph), module demo.configurations, line 193
::hgraph::Port<::hgraph::TS<::hgraph::Int>> equal_nans_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::equal_nans_hgl::impl_::compose(wiring_, second_hgl, x_hgl, call_site_);
}
}  // namespace w_

namespace n_::other_zeros_hgl
{
// other_zeros(second: bool, x: i64) -> i64 (graph), module demo.configurations, line 196
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::other_zeros", call_site_};
        return body_(wiring_, second_hgl, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto argument_00_ = second_hgl;
        const auto port_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::weighed_hgl(wiring_, x_hgl, ::std::tuple<::std::optional<::hglrt::error>, ::hgraph::Float>{::std::nullopt, 0.0});
        const auto port_02_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::weighed_hgl(wiring_, x_hgl, ::std::tuple<::std::optional<::hglrt::error>, ::hgraph::Float>{::std::nullopt, ::hglrt::neg__f64(0.0)});
        const auto port_03_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::selected_hgl(wiring_, argument_00_, port_01_, port_02_);
        return ::hgl::demo_hgl::configurations_hgl::m_::w_::seen_hgl(wiring_, port_03_);
    }
};
}  // namespace n_::other_zeros_hgl
namespace w_
{
// other_zeros(second: bool, x: i64) -> i64 (graph), module demo.configurations, line 196
::hgraph::Port<::hgraph::TS<::hgraph::Int>> other_zeros_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::other_zeros_hgl::impl_::compose(wiring_, second_hgl, x_hgl, call_site_);
}
}  // namespace w_

namespace n_::differ_hgl
{
// differ(a: bool, b: bool) -> bool (node), module demo.configurations, line 199
struct impl_
{
    static constexpr auto name = "demo.configurations::differ";

    static void eval([[maybe_unused]] ::hgraph::In<"a", ::hgraph::TS<::hgraph::Bool>> a_hgl, [[maybe_unused]] ::hgraph::In<"b", ::hgraph::TS<::hgraph::Bool>> b_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 200 (TIME-3)
        {
            ::hglrt::publish(out_, ::hgl::core_hgl::m_::c_::i_::ne_1_1T_1T_1hgl_d121_::of_bool_hgl(::hglrt::checked_whole(a_hgl), ::hglrt::checked_whole(b_hgl)));
            return;
        }
    }
};
}  // namespace n_::differ_hgl
namespace w_
{
// differ(a: bool, b: bool) -> bool (node), module demo.configurations, line 199
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> differ_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> b_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::differ_hgl::impl_>(wiring_, a_hgl, b_hgl);
}
}  // namespace w_

namespace n_::nested_parts_hgl
{
// nested_parts(x: i64, const t: tuple<i64, list<tuple<i64, str>, 2>>) -> i64 (node), module demo.configurations, line 205
struct impl_
{
    static constexpr auto name = "demo.configurations::nested_parts";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"t", ::std::tuple<::hgraph::Int, ::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>>> t_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 206 (TIME-3)
        {
            ::hglrt::publish(out_, [&] { const ::hgraph::Int argument_00_ = ::hglrt::add__i64_i64(::hglrt::checked_whole(x_hgl), ::hglrt::tuple_position<0>(t_hgl.value())); const ::hgraph::Int& argument_01_ = ::hglrt::tuple_position<0>(::hglrt::item(::hglrt::tuple_position<1>(t_hgl.value()), 1)); return ::hglrt::add__i64_i64(argument_00_, argument_01_); }());
            return;
        }
    }
};
}  // namespace n_::nested_parts_hgl
namespace w_
{
// nested_parts(x: i64, const t: tuple<i64, list<tuple<i64, str>, 2>>) -> i64 (node), module demo.configurations, line 205
::hgraph::Port<::hgraph::TS<::hgraph::Int>> nested_parts_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::std::tuple<::hgraph::Int, ::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>>& t_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::nested_parts_hgl::impl_>(wiring_, x_hgl, t_hgl);
}
}  // namespace w_

namespace n_::nullable_part_hgl
{
// nullable_part(x: i64, const t: tuple<tuple<i64, i64>?, i64>) -> i64 (node), module demo.configurations, line 209
struct impl_
{
    static constexpr auto name = "demo.configurations::nullable_part";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"t", ::std::tuple<::std::optional<::std::tuple<::hgraph::Int, ::hgraph::Int>>, ::hgraph::Int>> t_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 210 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(x_hgl), ::hglrt::tuple_position<1>(t_hgl.value())));
            return;
        }
    }
};
}  // namespace n_::nullable_part_hgl
namespace w_
{
// nullable_part(x: i64, const t: tuple<tuple<i64, i64>?, i64>) -> i64 (node), module demo.configurations, line 209
::hgraph::Port<::hgraph::TS<::hgraph::Int>> nullable_part_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::std::tuple<::std::optional<::std::tuple<::hgraph::Int, ::hgraph::Int>>, ::hgraph::Int>& t_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::nullable_part_hgl::impl_>(wiring_, x_hgl, t_hgl);
}
}  // namespace w_

namespace n_::fixed_or_hgl
{
// fixed_or(x: i64, const fs: list<i64, 2>?) -> i64 (node), module demo.configurations, line 213
struct impl_
{
    static constexpr auto name = "demo.configurations::fixed_or";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"fs", ::std::optional<::std::array<::hgraph::Int, 2>>> fs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 214 (TIME-3)
        {
            if ((!fs_hgl.value().has_value()))
            {
                ::hglrt::publish(out_, ::hglrt::checked_whole(x_hgl));
                return;
            }
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(x_hgl), ::hglrt::item((*fs_hgl.value()), 1)));
            return;
        }
    }
};
}  // namespace n_::fixed_or_hgl
namespace w_
{
// fixed_or(x: i64, const fs: list<i64, 2>?) -> i64 (node), module demo.configurations, line 213
::hgraph::Port<::hgraph::TS<::hgraph::Int>> fixed_or_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::std::optional<::std::array<::hgraph::Int, 2>>& fs_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::fixed_or_hgl::impl_>(wiring_, x_hgl, fs_hgl);
}
}  // namespace w_

namespace n_::opaque_part_hgl
{
// opaque_part(x: i64, const t: tuple<set<i64>, i64>) -> i64 (node), module demo.configurations, line 220
struct impl_
{
    static constexpr auto name = "demo.configurations::opaque_part";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"t", ::hglrt::configured<::std::tuple<::hglrt::set<::hgraph::Int>, ::hgraph::Int>>> t_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 221 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(x_hgl), ::hglrt::tuple_position<1>(t_hgl.value().held)));
            return;
        }
    }
};
}  // namespace n_::opaque_part_hgl
namespace w_
{
// opaque_part(x: i64, const t: tuple<set<i64>, i64>) -> i64 (node), module demo.configurations, line 220
::hgraph::Port<::hgraph::TS<::hgraph::Int>> opaque_part_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::std::tuple<::hglrt::set<::hgraph::Int>, ::hgraph::Int>& t_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::opaque_part_hgl::impl_>(wiring_, x_hgl, ::hglrt::configured<::std::tuple<::hglrt::set<::hgraph::Int>, ::hgraph::Int>>{t_hgl});
}
}  // namespace w_

namespace n_::pair_weight_hgl
{
// pair_weight(x: f64, const by: tuple<f64, f64>) -> i64 (node), module demo.configurations, line 227
struct impl_
{
    static constexpr auto name = "demo.configurations::pair_weight";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::std::tuple<::hgraph::Float, ::hgraph::Float>> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 228 (TIME-3)
        {
            [[maybe_unused]] ::hgraph::Int n_hgl = 0;
            if (::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d117_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_whole(x_hgl), ::hglrt::tuple_position<0>(by_hgl.value())), 0.0))
            {
                n_hgl = ::hglrt::add__i64_i64(n_hgl, 1);
            }
            if (::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d117_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_whole(x_hgl), ::hglrt::tuple_position<1>(by_hgl.value())), 0.0))
            {
                n_hgl = ::hglrt::add__i64_i64(n_hgl, 2);
            }
            ::hglrt::publish(out_, n_hgl);
            return;
        }
    }
};
}  // namespace n_::pair_weight_hgl
namespace w_
{
// pair_weight(x: f64, const by: tuple<f64, f64>) -> i64 (node), module demo.configurations, line 227
::hgraph::Port<::hgraph::TS<::hgraph::Int>> pair_weight_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::std::tuple<::hgraph::Float, ::hgraph::Float>& by_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::pair_weight_hgl::impl_>(wiring_, x_hgl, by_hgl);
}
}  // namespace w_

namespace n_::list_weight_hgl
{
// list_weight(x: f64, const by: list<f64, 2>) -> i64 (node), module demo.configurations, line 236
struct impl_
{
    static constexpr auto name = "demo.configurations::list_weight";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::std::array<::hgraph::Float, 2>> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 237 (TIME-3)
        {
            [[maybe_unused]] ::hgraph::Int n_hgl = 0;
            if (::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d117_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_whole(x_hgl), ::hglrt::item(by_hgl.value(), 0)), 0.0))
            {
                n_hgl = ::hglrt::add__i64_i64(n_hgl, 1);
            }
            if (::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d117_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_whole(x_hgl), ::hglrt::item(by_hgl.value(), 1)), 0.0))
            {
                n_hgl = ::hglrt::add__i64_i64(n_hgl, 2);
            }
            ::hglrt::publish(out_, n_hgl);
            return;
        }
    }
};
}  // namespace n_::list_weight_hgl
namespace w_
{
// list_weight(x: f64, const by: list<f64, 2>) -> i64 (node), module demo.configurations, line 236
::hgraph::Port<::hgraph::TS<::hgraph::Int>> list_weight_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::std::array<::hgraph::Float, 2>& by_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::list_weight_hgl::impl_>(wiring_, x_hgl, by_hgl);
}
}  // namespace w_

namespace n_::nullable_weight_hgl
{
// nullable_weight(x: f64, const by: tuple<f64, f64>?) -> i64 (node), module demo.configurations, line 245
struct impl_
{
    static constexpr auto name = "demo.configurations::nullable_weight";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::std::optional<::std::tuple<::hgraph::Float, ::hgraph::Float>>> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 246 (TIME-3)
        {
            if ((!by_hgl.value().has_value()))
            {
                ::hglrt::publish(out_, ::hglrt::neg__i64(1));
                return;
            }
            [[maybe_unused]] ::hgraph::Int n_hgl = 0;
            if (::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d117_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_whole(x_hgl), ::hglrt::tuple_position<0>((*by_hgl.value()))), 0.0))
            {
                n_hgl = ::hglrt::add__i64_i64(n_hgl, 1);
            }
            if (::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d117_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_whole(x_hgl), ::hglrt::tuple_position<1>((*by_hgl.value()))), 0.0))
            {
                n_hgl = ::hglrt::add__i64_i64(n_hgl, 2);
            }
            ::hglrt::publish(out_, n_hgl);
            return;
        }
    }
};
}  // namespace n_::nullable_weight_hgl
namespace w_
{
// nullable_weight(x: f64, const by: tuple<f64, f64>?) -> i64 (node), module demo.configurations, line 245
::hgraph::Port<::hgraph::TS<::hgraph::Int>> nullable_weight_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::std::optional<::std::tuple<::hgraph::Float, ::hgraph::Float>>& by_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::nullable_weight_hgl::impl_>(wiring_, x_hgl, by_hgl);
}
}  // namespace w_

namespace n_::digits_hgl
{
// digits(a: i64, b: i64, c: i64, d: i64) -> i64 (node), module demo.configurations, line 255
struct impl_
{
    static constexpr auto name = "demo.configurations::digits";

    static void eval([[maybe_unused]] ::hgraph::In<"a", ::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::In<"b", ::hgraph::TS<::hgraph::Int>> b_hgl, [[maybe_unused]] ::hgraph::In<"c", ::hgraph::TS<::hgraph::Int>> c_hgl, [[maybe_unused]] ::hgraph::In<"d", ::hgraph::TS<::hgraph::Int>> d_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 256 (TIME-3)
        {
            ::hglrt::publish(out_, [&] { const ::hgraph::Int argument_02_ = [&] { const ::hgraph::Int argument_00_ = ::hglrt::add__i64_i64(::hglrt::checked_whole(a_hgl), ::hglrt::mul__i64_i64(10, ::hglrt::checked_whole(b_hgl))); const ::hgraph::Int argument_01_ = ::hglrt::mul__i64_i64(100, ::hglrt::checked_whole(c_hgl)); return ::hglrt::add__i64_i64(argument_00_, argument_01_); }(); const ::hgraph::Int argument_03_ = ::hglrt::mul__i64_i64(1000, ::hglrt::checked_whole(d_hgl)); return ::hglrt::add__i64_i64(argument_02_, argument_03_); }());
            return;
        }
    }
};
}  // namespace n_::digits_hgl
namespace w_
{
// digits(a: i64, b: i64, c: i64, d: i64) -> i64 (node), module demo.configurations, line 255
::hgraph::Port<::hgraph::TS<::hgraph::Int>> digits_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> c_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> d_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::digits_hgl::impl_>(wiring_, a_hgl, b_hgl, c_hgl, d_hgl);
}
}  // namespace w_

}  // namespace hgl::demo_hgl::configurations_hgl::m_

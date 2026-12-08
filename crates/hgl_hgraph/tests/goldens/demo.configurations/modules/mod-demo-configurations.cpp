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
            co_yield yielded_type_{::hgraph::TimeDelta{1000000}, member_hgl};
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
            [&out_](::hgraph::Int value_) { out_.set(value_); });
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
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::from_members_hgl::impl_>(wiring_, ::hglrt::configured<::hglrt::set<::hgraph::Int>>{members_hgl});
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
            co_yield yielded_type_{::hgraph::TimeDelta{1000000}, value_hgl};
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
            [&out_](::hgraph::Int value_) { out_.set(value_); });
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
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::from_book_hgl::impl_>(wiring_, ::hglrt::configured<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{book_hgl});
}
}  // namespace w_

namespace n_::shifted_hgl
{
// shifted(x: i64, const by: tuple<i64, i64>) -> i64 (node), module demo.configurations, line 54
struct impl_
{
    static constexpr auto name = "demo.configurations::shifted";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::hglrt::configured<::std::tuple<::hgraph::Int, ::hgraph::Int>>> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 55 (TIME-3)
        {
            out_.set([&] { const ::hgraph::Int argument_00_ = ::hglrt::add__i64_i64(::hglrt::checked_value(x_hgl), ::std::get<0>(by_hgl.value().held)); const ::hgraph::Int& argument_01_ = ::std::get<1>(by_hgl.value().held); return ::hglrt::add__i64_i64(argument_00_, argument_01_); }());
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
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::shifted_hgl::impl_>(wiring_, x_hgl, ::hglrt::configured<::std::tuple<::hgraph::Int, ::hgraph::Int>>{by_hgl});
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
            out_.set(::hglrt::add__i64_i64(::hglrt::item((h_hgl.value()).xs_hgl, 0), (h_hgl.value()).n_hgl));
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
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::first_hgl::impl_>(wiring_, probe_hgl, h_hgl);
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
                out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(x_hgl), (q_hgl.value()).bid_hgl));
                return;
            }
            out_.set(::hglrt::neg__i64(1));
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
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::noted_bid_hgl::impl_>(wiring_, x_hgl, q_hgl);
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
                out_.set(::hglrt::checked_value(x_hgl));
                return;
            }
            out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(x_hgl), (*by_hgl.value())));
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
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::nudged_hgl::impl_>(wiring_, x_hgl, by_hgl);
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
                out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(x_hgl), ((*h_hgl.value())).n_hgl));
                return;
            }
            out_.set(::hglrt::checked_value(x_hgl));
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
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::held_or_hgl::impl_>(wiring_, x_hgl, h_hgl);
}
}  // namespace w_

namespace n_::tagged_or_hgl
{
// tagged_or(x: i64, const t: Tagged?) -> i64 (node), module demo.configurations, line 86
struct impl_
{
    static constexpr auto name = "demo.configurations::tagged_or";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"t", ::hglrt::configured<::std::optional<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl>>> t_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 87 (TIME-3)
        {
            if (t_hgl.value().held.has_value())
            {
                out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(x_hgl), ((*t_hgl.value().held)).n_hgl));
                return;
            }
            out_.set(::hglrt::checked_value(x_hgl));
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
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::tagged_or_hgl::impl_>(wiring_, x_hgl, ::hglrt::configured<::std::optional<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl>>{t_hgl});
}
}  // namespace w_

namespace n_::tagged_value_hgl
{
// tagged_value(x: i64, const t: Tagged) -> i64 (node), module demo.configurations, line 93
struct impl_
{
    static constexpr auto name = "demo.configurations::tagged_value";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"t", ::hglrt::configured<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl>> t_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 94 (TIME-3)
        {
            out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(x_hgl), (t_hgl.value().held).n_hgl));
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
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::tagged_value_hgl::impl_>(wiring_, x_hgl, ::hglrt::configured<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl>{t_hgl});
}
}  // namespace w_

namespace n_::tagged_first_hgl
{
// tagged_first(x: i64, const tagged: list<Tagged>) -> i64 (node), module demo.configurations, line 97
struct impl_
{
    static constexpr auto name = "demo.configurations::tagged_first";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"tagged", ::hglrt::configured<::hglrt::list<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl>>> tagged_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 98 (TIME-3)
        {
            out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(x_hgl), (::hglrt::item(tagged_hgl.value().held, 0)).n_hgl));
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
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::tagged_first_hgl::impl_>(wiring_, x_hgl, ::hglrt::configured<::hglrt::list<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl>>{tagged_hgl});
}
}  // namespace w_

namespace n_::pair_or_hgl
{
// pair_or(x: i64, const t: tuple<i64, i64>?) -> i64 (node), module demo.configurations, line 101
struct impl_
{
    static constexpr auto name = "demo.configurations::pair_or";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"t", ::hglrt::configured<::std::optional<::std::tuple<::hgraph::Int, ::hgraph::Int>>>> t_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 102 (TIME-3)
        {
            if ((!t_hgl.value().held.has_value()))
            {
                out_.set(::hglrt::checked_value(x_hgl));
                return;
            }
            out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(x_hgl), ::std::get<0>((*t_hgl.value().held))));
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
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::pair_or_hgl::impl_>(wiring_, x_hgl, ::hglrt::configured<::std::optional<::std::tuple<::hgraph::Int, ::hgraph::Int>>>{t_hgl});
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
            out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(x_hgl), (::hglrt::item(hs_hgl.value(), 0)).n_hgl));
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
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::held_first_hgl::impl_>(wiring_, x_hgl, hs_hgl);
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
            out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(x_hgl), ::std::get<1>(::hglrt::item(ts_hgl.value(), 0))));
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
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::paired_hgl::impl_>(wiring_, x_hgl, ts_hgl);
}
}  // namespace w_

namespace n_::fixed_hgl
{
// fixed(x: i64, const fs: list<i64, 2>) -> i64 (node), module demo.configurations, line 116
struct impl_
{
    static constexpr auto name = "demo.configurations::fixed";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"fs", ::hglrt::configured<::std::array<::hgraph::Int, 2>>> fs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 117 (TIME-3)
        {
            out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(x_hgl), ::hglrt::item(fs_hgl.value().held, 1)));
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
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::fixed_hgl::impl_>(wiring_, x_hgl, ::hglrt::configured<::std::array<::hgraph::Int, 2>>{fs_hgl});
}
}  // namespace w_

namespace n_::failed_label_hgl
{
// failed_label(x: i64, const failure: error) -> str (node), module demo.configurations, line 121
struct impl_
{
    static constexpr auto name = "demo.configurations::failed_label";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"failure", ::hglrt::error> failure_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_)
    {
        // when, line 122 (TIME-3)
        {
            [[maybe_unused]] const ::std::optional<::hgraph::Str> code_hgl = (failure_hgl.value()).code;
            if ((!code_hgl.has_value()))
            {
                out_.set((failure_hgl.value()).message);
                return;
            }
            out_.set([&] { const ::hgraph::Str argument_00_ = ::hglrt::add__str_str((*code_hgl), ::hgraph::Str{":"}); const ::hgraph::Str argument_01_ = (failure_hgl.value()).message; return ::hglrt::add__str_str(argument_00_, argument_01_); }());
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
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::failed_label_hgl::impl_>(wiring_, x_hgl, failure_hgl);
}
}  // namespace w_

namespace n_::error_or_hgl
{
// error_or(x: i64, const failure: error?) -> str (node), module demo.configurations, line 129
struct impl_
{
    static constexpr auto name = "demo.configurations::error_or";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"failure", ::std::optional<::hglrt::error>> failure_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_)
    {
        // when, line 130 (TIME-3)
        {
            if ((!failure_hgl.value().has_value()))
            {
                out_.set(::hgraph::Str{"none"});
                return;
            }
            out_.set(((*failure_hgl.value())).message);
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
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::error_or_hgl::impl_>(wiring_, x_hgl, failure_hgl);
}
}  // namespace w_

namespace n_::errors_first_hgl
{
// errors_first(x: i64, const failures: list<error>) -> str (node), module demo.configurations, line 136
struct impl_
{
    static constexpr auto name = "demo.configurations::errors_first";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"failures", ::hglrt::list<::hglrt::error>> failures_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_)
    {
        // when, line 137 (TIME-3)
        {
            out_.set((::hglrt::item(failures_hgl.value(), 0)).message);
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
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::errors_first_hgl::impl_>(wiring_, x_hgl, failures_hgl);
}
}  // namespace w_

namespace n_::both_hgl
{
// both(x: i64) -> i64 (graph), module demo.configurations, line 141
struct impl_
{
    // The call of `add_` on line 142, lifted (FN-6).
    struct lifted_00_
    {
        static constexpr auto name = "demo.configurations:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::In<"rhs", ::hgraph::TS<::hgraph::Int>> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(lhs_hgl), ::hglrt::checked_value(rhs_hgl)));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl)
    {
        return [&] { const auto argument_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::shifted_hgl(wiring_, x_hgl, ::std::tuple<::hgraph::Int, ::hgraph::Int>{1, 2}); const auto argument_02_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::shifted_hgl(wiring_, x_hgl, ::std::tuple<::hgraph::Int, ::hgraph::Int>{10, 20}); return ::hgraph::wire<lifted_00_>(wiring_, argument_01_, argument_02_); }();
    }
};
}  // namespace n_::both_hgl
namespace w_
{
// both(x: i64) -> i64 (graph), module demo.configurations, line 141
::hgraph::Port<::hgraph::TS<::hgraph::Int>> both_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::both_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

namespace n_::holders_hgl
{
// holders(probe: bool) -> i64 (graph), module demo.configurations, line 145
struct impl_
{
    // The call of `add_` on line 146, lifted (FN-6).
    struct lifted_00_
    {
        static constexpr auto name = "demo.configurations:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::In<"rhs", ::hgraph::TS<::hgraph::Int>> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(lhs_hgl), ::hglrt::checked_value(rhs_hgl)));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl)
    {
        return [&] { const auto argument_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::first_hgl(wiring_, probe_hgl, ::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl{::hglrt::list<::hgraph::Int>{5}, 1}); const auto argument_02_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::first_hgl(wiring_, probe_hgl, ::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl{::hglrt::list<::hgraph::Int>{50}, 10}); return ::hgraph::wire<lifted_00_>(wiring_, argument_01_, argument_02_); }();
    }
};
}  // namespace n_::holders_hgl
namespace w_
{
// holders(probe: bool) -> i64 (graph), module demo.configurations, line 145
::hgraph::Port<::hgraph::TS<::hgraph::Int>> holders_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::holders_hgl::impl_::compose(wiring_, probe_hgl);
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
            out_.set(::hglrt::add__str_str(::hglrt::add__str_str(::hglrt::checked_value(a_hgl), ::hgraph::Str{"|"}), ::hglrt::checked_value(b_hgl)));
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
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::join_text_hgl::impl_>(wiring_, a_hgl, b_hgl);
}
}  // namespace w_

namespace n_::error_codes_hgl
{
// error_codes(x: i64) -> str (graph), module demo.configurations, line 153
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl)
    {
        return [&] { const auto argument_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::failed_label_hgl(wiring_, x_hgl, ::hglrt::make_error(::hgraph::Str{"bad"}, ::hgraph::Str{"a"})); const auto argument_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::failed_label_hgl(wiring_, x_hgl, ::hglrt::make_error(::hgraph::Str{"bad"}, ::hgraph::Str{"b"})); return ::hgl::demo_hgl::configurations_hgl::m_::w_::join_text_hgl(wiring_, argument_00_, argument_01_); }();
    }
};
}  // namespace n_::error_codes_hgl
namespace w_
{
// error_codes(x: i64) -> str (graph), module demo.configurations, line 153
::hgraph::Port<::hgraph::TS<::hgraph::Str>> error_codes_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::error_codes_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

namespace n_::above_hgl
{
// above(x: f64, const by: tuple<f64, f64>) -> bool (node), module demo.configurations, line 162
struct impl_
{
    static constexpr auto name = "demo.configurations::above";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::hglrt::configured<::std::tuple<::hgraph::Float, ::hgraph::Float>>> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 163 (TIME-3)
        {
            out_.set(::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d61_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_value(x_hgl), ::std::get<0>(by_hgl.value().held)), 0.0));
            return;
        }
    }
};
}  // namespace n_::above_hgl
namespace w_
{
// above(x: f64, const by: tuple<f64, f64>) -> bool (node), module demo.configurations, line 162
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> above_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::std::tuple<::hgraph::Float, ::hgraph::Float>& by_hgl)
{
    return [&]() {
        // Keep signed zeros in opaque configurations distinct (NUM-2).
        ::hgraph::Value scalars_{::hgraph::value_type_for_wiring(::hgraph::StaticNodeSignature<::hgl::demo_hgl::configurations_hgl::m_::n_::above_hgl::impl_>::scalar_schema(), wiring_.realization_options())};
        {
            auto configured_ = scalars_.as_bundle().begin_mutation();
            configured_["by"].set(::hglrt::configured<::std::tuple<::hgraph::Float, ::hgraph::Float>>{by_hgl});
        }
        ::hgraph::NodeBuilder builder_;
        builder_.implementation<::hgl::demo_hgl::configurations_hgl::m_::n_::above_hgl::impl_>();
        const ::std::array<::hgraph::WiringPortRef, 1> inputs_{x_hgl.erased()};
        return ::hgraph::Port<::hgraph::TS<::hgraph::Bool>>{wiring_, wiring_.add_unique_node(typeid(::hgl::demo_hgl::configurations_hgl::m_::n_::above_hgl::impl_), ::std::move(builder_), ::std::span<const ::hgraph::WiringPortRef>{inputs_}, ::std::move(scalars_))};
    }();
}
}  // namespace w_

namespace n_::differ_hgl
{
// differ(a: bool, b: bool) -> bool (node), module demo.configurations, line 166
struct impl_
{
    static constexpr auto name = "demo.configurations::differ";

    static void eval([[maybe_unused]] ::hgraph::In<"a", ::hgraph::TS<::hgraph::Bool>> a_hgl, [[maybe_unused]] ::hgraph::In<"b", ::hgraph::TS<::hgraph::Bool>> b_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 167 (TIME-3)
        {
            out_.set(::hgl::core_hgl::m_::c_::i_::ne_1_1T_1T_1hgl_d65_::of_bool_hgl(::hglrt::checked_value(a_hgl), ::hglrt::checked_value(b_hgl)));
            return;
        }
    }
};
}  // namespace n_::differ_hgl
namespace w_
{
// differ(a: bool, b: bool) -> bool (node), module demo.configurations, line 166
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> differ_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> b_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::differ_hgl::impl_>(wiring_, a_hgl, b_hgl);
}
}  // namespace w_

namespace n_::signs_hgl
{
// signs(x: f64) -> bool (graph), module demo.configurations, line 170
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
    {
        return [&] { const auto argument_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::above_hgl(wiring_, x_hgl, ::std::tuple<::hgraph::Float, ::hgraph::Float>{0.0, 1.0}); const auto argument_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::above_hgl(wiring_, x_hgl, ::std::tuple<::hgraph::Float, ::hgraph::Float>{::hglrt::neg__f64(0.0), 1.0}); return ::hgl::demo_hgl::configurations_hgl::m_::w_::differ_hgl(wiring_, argument_00_, argument_01_); }();
    }
};
}  // namespace n_::signs_hgl
namespace w_
{
// signs(x: f64) -> bool (graph), module demo.configurations, line 170
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::signs_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

namespace n_::over_hgl
{
// over(x: f64, const by: f64) -> bool (node), module demo.configurations, line 172
struct impl_
{
    static constexpr auto name = "demo.configurations::over";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::hgraph::Float> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 173 (TIME-3)
        {
            out_.set(::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d61_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_value(x_hgl), by_hgl.value()), 0.0));
            return;
        }
    }
};
}  // namespace n_::over_hgl
namespace w_
{
// over(x: f64, const by: f64) -> bool (node), module demo.configurations, line 172
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> over_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::hgraph::Float by_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::over_hgl::impl_>(wiring_, x_hgl, by_hgl);
}
}  // namespace w_

namespace n_::native_signs_hgl
{
// native_signs(x: f64) -> bool (graph), module demo.configurations, line 177
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
    {
        return [&] { const auto argument_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::over_hgl(wiring_, x_hgl, 0.0); const auto argument_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::over_hgl(wiring_, x_hgl, ::hglrt::neg__f64(0.0)); return ::hgl::demo_hgl::configurations_hgl::m_::w_::differ_hgl(wiring_, argument_00_, argument_01_); }();
    }
};
}  // namespace n_::native_signs_hgl
namespace w_
{
// native_signs(x: f64) -> bool (graph), module demo.configurations, line 177
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> native_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::native_signs_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

namespace n_::scaled_hgl
{
// scaled(x: f64, const s: Scale) -> bool (node), module demo.configurations, line 181
struct impl_
{
    static constexpr auto name = "demo.configurations::scaled";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"s", ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl> s_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 182 (TIME-3)
        {
            out_.set(::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d61_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_value(x_hgl), (s_hgl.value()).factor_hgl), 0.0));
            return;
        }
    }
};
}  // namespace n_::scaled_hgl
namespace w_
{
// scaled(x: f64, const s: Scale) -> bool (node), module demo.configurations, line 181
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> scaled_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl& s_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::scaled_hgl::impl_>(wiring_, x_hgl, s_hgl);
}
}  // namespace w_

namespace n_::bundle_signs_hgl
{
// bundle_signs(x: f64) -> bool (graph), module demo.configurations, line 185
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
    {
        return [&] { const auto argument_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::scaled_hgl(wiring_, x_hgl, ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{0.0, ::hgraph::Str{"z"}}); const auto argument_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::scaled_hgl(wiring_, x_hgl, ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{::hglrt::neg__f64(0.0), ::hgraph::Str{"z"}}); return ::hgl::demo_hgl::configurations_hgl::m_::w_::differ_hgl(wiring_, argument_00_, argument_01_); }();
    }
};
}  // namespace n_::bundle_signs_hgl
namespace w_
{
// bundle_signs(x: f64) -> bool (graph), module demo.configurations, line 185
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> bundle_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::bundle_signs_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

namespace n_::nested_scaled_hgl
{
// nested_scaled(x: f64, const s: NestedScale) -> bool (node), module demo.configurations, line 188
struct impl_
{
    static constexpr auto name = "demo.configurations::nested_scaled";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"s", ::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl> s_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 189 (TIME-3)
        {
            out_.set(::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d61_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_value(x_hgl), ::hglrt::item((s_hgl.value()).weights_hgl, 0)), 0.0));
            return;
        }
    }
};
}  // namespace n_::nested_scaled_hgl
namespace w_
{
// nested_scaled(x: f64, const s: NestedScale) -> bool (node), module demo.configurations, line 188
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> nested_scaled_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl& s_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::nested_scaled_hgl::impl_>(wiring_, x_hgl, s_hgl);
}
}  // namespace w_

namespace n_::nested_bundle_signs_hgl
{
// nested_bundle_signs(x: f64) -> bool (graph), module demo.configurations, line 192
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
    {
        return [&] { const auto argument_02_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::nested_scaled_hgl(wiring_, x_hgl, ::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl{::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{1.0, ::hgraph::Str{"z"}}, ::hglrt::list<::hgraph::Float>{0.0}}); const auto argument_03_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::nested_scaled_hgl(wiring_, x_hgl, [&]() -> ::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl { const ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl field_00_ = ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{1.0, ::hgraph::Str{"z"}}; const ::hglrt::list<::hgraph::Float> field_01_ = ::hglrt::list<::hgraph::Float>{::hglrt::neg__f64(0.0)}; return ::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl{field_00_, field_01_}; }()); return ::hgl::demo_hgl::configurations_hgl::m_::w_::differ_hgl(wiring_, argument_02_, argument_03_); }();
    }
};
}  // namespace n_::nested_bundle_signs_hgl
namespace w_
{
// nested_bundle_signs(x: f64) -> bool (graph), module demo.configurations, line 192
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> nested_bundle_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::nested_bundle_signs_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

// scaled_value(x: f64, s: Scale) -> bool (`const fn`), module demo.configurations, line 198
::hgraph::Bool scaled_value_hgl([[maybe_unused]] ::hgraph::Float x_hgl, [[maybe_unused]] const ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl& s_hgl)
{
    return ::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d61_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(x_hgl, (s_hgl).factor_hgl), 0.0);
}

namespace n_::lifted_bundle_signs_hgl
{
// lifted_bundle_signs(x: f64) -> bool (graph), module demo.configurations, line 200
struct impl_
{
    // The call of `scaled_value` on line 202, lifted (FN-6).
    struct lifted_00_
    {
        static constexpr auto name = "demo.configurations:scaled_value";
        static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"s", ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl> s_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
        {
            out_.set(::hgl::demo_hgl::configurations_hgl::m_::scaled_value_hgl(::hglrt::checked_value(x_hgl), s_hgl.value()));
            return;
        }
    };

    // The call of `scaled_value` on line 203, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto name = "demo.configurations:scaled_value";
        static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"s", ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl> s_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
        {
            out_.set(::hgl::demo_hgl::configurations_hgl::m_::scaled_value_hgl(::hglrt::checked_value(x_hgl), s_hgl.value()));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
    {
        return [&] { const auto argument_02_ = ::hgraph::wire<lifted_00_>(wiring_, x_hgl, static_cast<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>(::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{::hglrt::neg__f64(0.0), ::hgraph::Str{"z"}})); const auto argument_03_ = ::hgraph::wire<lifted_01_>(wiring_, x_hgl, static_cast<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>(::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{0.0, ::hgraph::Str{"z"}})); return ::hgl::demo_hgl::configurations_hgl::m_::w_::differ_hgl(wiring_, argument_02_, argument_03_); }();
    }
};
}  // namespace n_::lifted_bundle_signs_hgl
namespace w_
{
// lifted_bundle_signs(x: f64) -> bool (graph), module demo.configurations, line 200
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> lifted_bundle_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::lifted_bundle_signs_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

namespace n_::tagged_scaled_hgl
{
// tagged_scaled(x: f64, const s: TaggedScale) -> bool (node), module demo.configurations, line 208
struct impl_
{
    static constexpr auto name = "demo.configurations::tagged_scaled";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"s", ::hglrt::configured<::hgl::demo_hgl::configurations_hgl::m_::TaggedScale_hgl>> s_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 209 (TIME-3)
        {
            out_.set(::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d61_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_value(x_hgl), (s_hgl.value().held).factor_hgl), 0.0));
            return;
        }
    }
};
}  // namespace n_::tagged_scaled_hgl
namespace w_
{
// tagged_scaled(x: f64, const s: TaggedScale) -> bool (node), module demo.configurations, line 208
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> tagged_scaled_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::hgl::demo_hgl::configurations_hgl::m_::TaggedScale_hgl& s_hgl)
{
    return [&]() {
        // Keep signed zeros in opaque configurations distinct (NUM-2).
        ::hgraph::Value scalars_{::hgraph::value_type_for_wiring(::hgraph::StaticNodeSignature<::hgl::demo_hgl::configurations_hgl::m_::n_::tagged_scaled_hgl::impl_>::scalar_schema(), wiring_.realization_options())};
        {
            auto configured_ = scalars_.as_bundle().begin_mutation();
            configured_["s"].set(::hglrt::configured<::hgl::demo_hgl::configurations_hgl::m_::TaggedScale_hgl>{s_hgl});
        }
        ::hgraph::NodeBuilder builder_;
        builder_.implementation<::hgl::demo_hgl::configurations_hgl::m_::n_::tagged_scaled_hgl::impl_>();
        const ::std::array<::hgraph::WiringPortRef, 1> inputs_{x_hgl.erased()};
        return ::hgraph::Port<::hgraph::TS<::hgraph::Bool>>{wiring_, wiring_.add_unique_node(typeid(::hgl::demo_hgl::configurations_hgl::m_::n_::tagged_scaled_hgl::impl_), ::std::move(builder_), ::std::span<const ::hgraph::WiringPortRef>{inputs_}, ::std::move(scalars_))};
    }();
}
}  // namespace w_

namespace n_::tagged_signs_hgl
{
// tagged_signs(x: f64) -> bool (graph), module demo.configurations, line 212
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
    {
        return [&] { const auto argument_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::tagged_scaled_hgl(wiring_, x_hgl, ::hgl::demo_hgl::configurations_hgl::m_::TaggedScale_hgl{::hglrt::set<::hgraph::Int>{1}, 0.0}); const auto argument_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::tagged_scaled_hgl(wiring_, x_hgl, ::hgl::demo_hgl::configurations_hgl::m_::TaggedScale_hgl{::hglrt::set<::hgraph::Int>{1}, ::hglrt::neg__f64(0.0)}); return ::hgl::demo_hgl::configurations_hgl::m_::w_::differ_hgl(wiring_, argument_00_, argument_01_); }();
    }
};
}  // namespace n_::tagged_signs_hgl
namespace w_
{
// tagged_signs(x: f64) -> bool (graph), module demo.configurations, line 212
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> tagged_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::tagged_signs_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

// over_value(x: f64, by: f64) -> bool (`const fn`), module demo.configurations, line 218
::hgraph::Bool over_value_hgl([[maybe_unused]] ::hgraph::Float x_hgl, [[maybe_unused]] ::hgraph::Float by_hgl)
{
    return ::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d61_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(x_hgl, by_hgl), 0.0);
}

namespace n_::lifted_signs_hgl
{
// lifted_signs(x: f64) -> bool (graph), module demo.configurations, line 220
struct impl_
{
    // The call of `over_value` on line 220, lifted (FN-6).
    struct lifted_00_
    {
        static constexpr auto name = "demo.configurations:over_value";
        static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::hgraph::Float> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
        {
            out_.set(::hgl::demo_hgl::configurations_hgl::m_::over_value_hgl(::hglrt::checked_value(x_hgl), by_hgl.value()));
            return;
        }
    };

    // The call of `over_value` on line 220, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto name = "demo.configurations:over_value";
        static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::hgraph::Float> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
        {
            out_.set(::hgl::demo_hgl::configurations_hgl::m_::over_value_hgl(::hglrt::checked_value(x_hgl), by_hgl.value()));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
    {
        return [&] { const auto argument_02_ = ::hgraph::wire<lifted_00_>(wiring_, x_hgl, static_cast<::hgraph::Float>(::hglrt::neg__f64(0.0))); const auto argument_03_ = ::hgraph::wire<lifted_01_>(wiring_, x_hgl, static_cast<::hgraph::Float>(0.0)); return ::hgl::demo_hgl::configurations_hgl::m_::w_::differ_hgl(wiring_, argument_02_, argument_03_); }();
    }
};
}  // namespace n_::lifted_signs_hgl
namespace w_
{
// lifted_signs(x: f64) -> bool (graph), module demo.configurations, line 220
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> lifted_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::lifted_signs_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

namespace n_::captured_over_hgl
{
// captured_over(x: f64, const by: f64) -> bool (graph), module demo.configurations, line 223
struct impl_
{
    // The `capture` of `over` on line 223 (ERR-7): the graph hgraph's
    // `try_except_` evaluates as its child.
    struct captured_02_
    {
        static constexpr auto name = "demo.configurations:capture(over)";
        static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_00_, [[maybe_unused]] ::hgraph::Scalar<"by", ::hgraph::Float> input_01_)
        {
            return ::hgl::demo_hgl::configurations_hgl::m_::w_::over_hgl(wiring_, input_00_, input_01_.value());
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Float by_hgl)
    {
        return ::hglrt::captured_value(::hglrt::capture<captured_02_>(wiring_, x_hgl, static_cast<::hgraph::Float>(by_hgl)));
    }
};
}  // namespace n_::captured_over_hgl
namespace w_
{
// captured_over(x: f64, const by: f64) -> bool (graph), module demo.configurations, line 223
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> captured_over_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::hgraph::Float by_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::captured_over_hgl::impl_::compose(wiring_, x_hgl, by_hgl);
}
}  // namespace w_

namespace n_::captured_signs_hgl
{
// captured_signs(x: f64) -> bool (graph), module demo.configurations, line 225
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
    {
        return [&] { const auto argument_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::captured_over_hgl(wiring_, x_hgl, 0.0); const auto argument_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::captured_over_hgl(wiring_, x_hgl, ::hglrt::neg__f64(0.0)); return ::hgl::demo_hgl::configurations_hgl::m_::w_::differ_hgl(wiring_, argument_00_, argument_01_); }();
    }
};
}  // namespace n_::captured_signs_hgl
namespace w_
{
// captured_signs(x: f64) -> bool (graph), module demo.configurations, line 225
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> captured_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::captured_signs_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

// member_of(x: i64, members: set<i64>) -> bool (`const fn`), module demo.configurations, line 228
::hgraph::Bool member_of_hgl([[maybe_unused]] ::hgraph::Int x_hgl, [[maybe_unused]] const ::hglrt::set<::hgraph::Int>& members_hgl)
{
    for ([[maybe_unused]] const ::hgraph::Int& m_hgl : members_hgl)
    {
        if (::hglrt::eq__i64_i64_f64_f64(m_hgl, x_hgl, 0.0, 0.0))
        {
            return true;
        }
    }
    return false;
}

namespace n_::checked_hgl
{
// checked(x: i64) -> bool (graph), module demo.configurations, line 235
struct impl_
{
    // The call of `member_of` on line 235, lifted (FN-6).
    struct lifted_00_
    {
        static constexpr auto name = "demo.configurations:member_of";
        static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"members", ::hglrt::configured<::hglrt::set<::hgraph::Int>>> members_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
        {
            out_.set(::hgl::demo_hgl::configurations_hgl::m_::member_of_hgl(::hglrt::checked_value(x_hgl), members_hgl.value().held));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl)
    {
        return ::hgraph::wire<lifted_00_>(wiring_, x_hgl, ::hglrt::configured<::hglrt::set<::hgraph::Int>>{static_cast<::hglrt::set<::hgraph::Int>>(::hglrt::set<::hgraph::Int>{1, 2})});
    }
};
}  // namespace n_::checked_hgl
namespace w_
{
// checked(x: i64) -> bool (graph), module demo.configurations, line 235
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> checked_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::checked_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

// looked(x: str, book: dict<str, i64>) -> i64 (`const fn`), module demo.configurations, line 237
::hgraph::Int looked_hgl([[maybe_unused]] const ::hgraph::Str& x_hgl, [[maybe_unused]] const ::hglrt::dict<::hgraph::Str, ::hgraph::Int>& book_hgl)
{
    [[maybe_unused]] const ::std::optional<::hgraph::Int> found_hgl = ::hglrt::result_or_null(::hglrt::get_dict_result<::hgraph::Str, ::hgraph::Int>(book_hgl, x_hgl));
    if ((!found_hgl.has_value()))
    {
        return ::hglrt::neg__i64(1);
    }
    return (*found_hgl);
}

namespace n_::booked_hgl
{
// booked(x: str) -> i64 (graph), module demo.configurations, line 243
struct impl_
{
    // The call of `looked` on line 243, lifted (FN-6).
    struct lifted_00_
    {
        static constexpr auto name = "demo.configurations:looked";
        static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Str>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"book", ::hglrt::configured<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>> book_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            out_.set(::hgl::demo_hgl::configurations_hgl::m_::looked_hgl(::hglrt::checked_value(x_hgl), book_hgl.value().held));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> x_hgl)
    {
        return ::hgraph::wire<lifted_00_>(wiring_, x_hgl, ::hglrt::configured<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{static_cast<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>(::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"a"}, 1}}))});
    }
};
}  // namespace n_::booked_hgl
namespace w_
{
// booked(x: str) -> i64 (graph), module demo.configurations, line 243
::hgraph::Port<::hgraph::TS<::hgraph::Int>> booked_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::booked_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

namespace n_::summed_hgl
{
// summed(key: str, const members: set<i64>) -> i64 (node), module demo.configurations, line 246
struct impl_
{
    static constexpr auto name = "demo.configurations::summed";

    static void eval([[maybe_unused]] ::hgraph::In<"key", ::hgraph::TS<::hgraph::Str>> key_hgl, [[maybe_unused]] ::hgraph::Scalar<"members", ::hglrt::configured<::hglrt::set<::hgraph::Int>>> members_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 247 (TIME-3)
        {
            [[maybe_unused]] ::hgraph::Int n_hgl = 0;
            for ([[maybe_unused]] const ::hgraph::Int& m_hgl : members_hgl.value().held)
            {
                n_hgl = ::hglrt::add__i64_i64(n_hgl, m_hgl);
            }
            out_.set(n_hgl);
            return;
        }
    }
};
}  // namespace n_::summed_hgl
namespace w_
{
// summed(key: str, const members: set<i64>) -> i64 (node), module demo.configurations, line 246
::hgraph::Port<::hgraph::TS<::hgraph::Int>> summed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, const ::hglrt::set<::hgraph::Int>& members_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::summed_hgl::impl_>(wiring_, key_hgl, ::hglrt::configured<::hglrt::set<::hgraph::Int>>{members_hgl});
}
}  // namespace w_

namespace n_::fallback_hgl
{
// fallback(key: str, const values: list<i64>) -> i64 (node), module demo.configurations, line 254
struct impl_
{
    static constexpr auto name = "demo.configurations::fallback";

    static void eval([[maybe_unused]] ::hgraph::In<"key", ::hgraph::TS<::hgraph::Str>> key_hgl, [[maybe_unused]] ::hgraph::Scalar<"values", ::hglrt::list<::hgraph::Int>> values_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 255 (TIME-3)
        {
            out_.set(::hglrt::item(values_hgl.value(), 0));
            return;
        }
    }
};
}  // namespace n_::fallback_hgl
namespace w_
{
// fallback(key: str, const values: list<i64>) -> i64 (node), module demo.configurations, line 254
::hgraph::Port<::hgraph::TS<::hgraph::Int>> fallback_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, const ::hglrt::list<::hgraph::Int>& values_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::fallback_hgl::impl_>(wiring_, key_hgl, values_hgl);
}
}  // namespace w_

namespace n_::branch_hgl
{
// branch(flag: bool, key: str, const members: set<i64>) -> i64 (graph), module demo.configurations, line 258
struct impl_
{
    // The `if` on line 259 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.configurations:if on line 259";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, [[maybe_unused]] ::hgraph::Scalar<"members", ::hglrt::configured<::hglrt::set<::hgraph::Int>>> members_hgl)
            {
                return ::hgl::demo_hgl::configurations_hgl::m_::w_::summed_hgl(wiring_, key_hgl, members_hgl.value().held);
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.configurations:if on line 259";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, [[maybe_unused]] ::hgraph::Scalar<"members", ::hglrt::configured<::hglrt::set<::hgraph::Int>>> members_hgl)
            {
                return ::hgl::demo_hgl::configurations_hgl::m_::w_::fallback_hgl(wiring_, key_hgl, ::hglrt::list<::hgraph::Int>{7});
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, [[maybe_unused]] const ::hglrt::set<::hgraph::Int>& members_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_, ::hglrt::configured<::hglrt::set<::hgraph::Int>>{members_hgl})});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_, ::hglrt::configured<::hglrt::set<::hgraph::Int>>{members_hgl})});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{key_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, [[maybe_unused]] const ::hglrt::set<::hgraph::Int>& members_hgl)
    {
        return switch_00_::wire_(wiring_, flag_hgl, key_hgl, members_hgl);
    }
};
}  // namespace n_::branch_hgl
namespace w_
{
// branch(flag: bool, key: str, const members: set<i64>) -> i64 (graph), module demo.configurations, line 258
::hgraph::Port<::hgraph::TS<::hgraph::Int>> branch_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, const ::hglrt::set<::hgraph::Int>& members_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::branch_hgl::impl_::compose(wiring_, flag_hgl, key_hgl, members_hgl);
}
}  // namespace w_

}  // namespace hgl::demo_hgl::configurations_hgl::m_

namespace hgl::demo_hgl::configurations_hgl::m_::t_
{

void sources_are_given_a_set_and_a_dictionary_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_00_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::from_members_hgl(wiring_, ::hglrt::set<::hgraph::Int>{7}), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_01_ = ::hglrt::testing::Timed<::hgraph::Int>{{{::hglrt::testing::TraceKey{::hgraph::TimeDelta{1000000}}, 7}}};
        ::hglrt::testing::expect_same(left_00_, right_01_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::from_book_hgl(wiring_, ::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"a"}, 7}})), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Timed<::hgraph::Int>{{{::hglrt::testing::TraceKey{::hgraph::TimeDelta{1000000}}, 7}}};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

void nodes_are_given_any_value_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_01_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::shifted_hgl(wiring_, input_00_, ::std::tuple<::hgraph::Int, ::hgraph::Int>{10, 100}), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_02_ = ::hglrt::testing::Dense<::hgraph::Int>{111};
        ::hglrt::testing::expect_same(left_01_, right_02_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_08_ = [&]() {
        const auto trace_03_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        const ::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl argument_05_ = ::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl{::hglrt::list<::hgraph::Int>{5}, 1};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_03_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_06_ = input_04_; const ::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl argument_07_ = argument_05_; return ::hgl::demo_hgl::configurations_hgl::m_::w_::first_hgl(wiring_, argument_06_, argument_07_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_09_ = ::hglrt::testing::Dense<::hgraph::Int>{6};
        ::hglrt::testing::expect_same(left_08_, right_09_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_015_ = [&]() {
        const auto trace_010_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hgl::demo_hgl::configurations_hgl::m_::Noted_hgl argument_012_ = ::hgl::demo_hgl::configurations_hgl::m_::Noted_hgl{10, ::std::nullopt};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_011_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_010_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_013_ = input_011_; const ::hgl::demo_hgl::configurations_hgl::m_::Noted_hgl argument_014_ = argument_012_; return ::hgl::demo_hgl::configurations_hgl::m_::w_::noted_bid_hgl(wiring_, argument_013_, argument_014_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_016_ = ::hglrt::testing::Dense<::hgraph::Int>{11};
        ::hglrt::testing::expect_same(left_015_, right_016_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_018_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_017_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::nudged_hgl(wiring_, input_017_, ::std::nullopt), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_019_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        ::hglrt::testing::expect_same(left_018_, right_019_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_021_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_020_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::nudged_hgl(wiring_, input_020_, 5), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_022_ = ::hglrt::testing::Dense<::hgraph::Int>{6};
        ::hglrt::testing::expect_same(left_021_, right_022_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_028_ = [&]() {
        const auto trace_023_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl argument_025_ = ::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl{::hglrt::list<::hgraph::Int>{5}, 2};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_024_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_023_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_026_ = input_024_; const ::std::optional<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl> argument_027_ = argument_025_; return ::hgl::demo_hgl::configurations_hgl::m_::w_::held_or_hgl(wiring_, argument_026_, argument_027_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_029_ = ::hglrt::testing::Dense<::hgraph::Int>{3};
        ::hglrt::testing::expect_same(left_028_, right_029_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_031_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_030_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::held_or_hgl(wiring_, input_030_, ::std::nullopt), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_032_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        ::hglrt::testing::expect_same(left_031_, right_032_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_034_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_033_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::pair_or_hgl(wiring_, input_033_, ::std::tuple<::hgraph::Int, ::hgraph::Int>{5, 6}), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_035_ = ::hglrt::testing::Dense<::hgraph::Int>{6};
        ::hglrt::testing::expect_same(left_034_, right_035_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_037_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_036_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::pair_or_hgl(wiring_, input_036_, ::std::nullopt), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_038_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        ::hglrt::testing::expect_same(left_037_, right_038_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_044_ = [&]() {
        const auto trace_039_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hglrt::list<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl> argument_041_ = ::hglrt::list<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl>{::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl{::hglrt::list<::hgraph::Int>{}, 4}};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_040_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_039_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_042_ = input_040_; const ::hglrt::list<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl> argument_043_ = argument_041_; return ::hgl::demo_hgl::configurations_hgl::m_::w_::held_first_hgl(wiring_, argument_042_, argument_043_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_045_ = ::hglrt::testing::Dense<::hgraph::Int>{5};
        ::hglrt::testing::expect_same(left_044_, right_045_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_051_ = [&]() {
        const auto trace_046_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl argument_048_ = ::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl{::hglrt::set<::hgraph::Int>{1}, 2};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_047_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_046_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_049_ = input_047_; const ::std::optional<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl> argument_050_ = argument_048_; return ::hgl::demo_hgl::configurations_hgl::m_::w_::tagged_or_hgl(wiring_, argument_049_, argument_050_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_052_ = ::hglrt::testing::Dense<::hgraph::Int>{3};
        ::hglrt::testing::expect_same(left_051_, right_052_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_054_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_053_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::tagged_or_hgl(wiring_, input_053_, ::std::nullopt), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_055_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        ::hglrt::testing::expect_same(left_054_, right_055_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_061_ = [&]() {
        const auto trace_056_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl argument_058_ = ::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl{::hglrt::set<::hgraph::Int>{1}, 4};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_057_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_056_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_059_ = input_057_; const ::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl argument_060_ = argument_058_; return ::hgl::demo_hgl::configurations_hgl::m_::w_::tagged_value_hgl(wiring_, argument_059_, argument_060_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_062_ = ::hglrt::testing::Dense<::hgraph::Int>{5};
        ::hglrt::testing::expect_same(left_061_, right_062_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_068_ = [&]() {
        const auto trace_063_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hglrt::list<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl> argument_065_ = ::hglrt::list<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl>{::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl{::hglrt::set<::hgraph::Int>{}, 4}};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_064_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_063_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_066_ = input_064_; const ::hglrt::list<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl> argument_067_ = argument_065_; return ::hgl::demo_hgl::configurations_hgl::m_::w_::tagged_first_hgl(wiring_, argument_066_, argument_067_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_069_ = ::hglrt::testing::Dense<::hgraph::Int>{5};
        ::hglrt::testing::expect_same(left_068_, right_069_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_071_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_070_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::paired_hgl(wiring_, input_070_, ::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Int>>{::std::tuple<::hgraph::Int, ::hgraph::Int>{5, 6}}), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_072_ = ::hglrt::testing::Dense<::hgraph::Int>{7};
        ::hglrt::testing::expect_same(left_071_, right_072_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_074_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_073_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::fixed_hgl(wiring_, input_073_, ::std::array<::hgraph::Int, 2>{5, 6}), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_075_ = ::hglrt::testing::Dense<::hgraph::Int>{7};
        ::hglrt::testing::expect_same(left_074_, right_075_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_081_ = [&]() {
        const auto trace_076_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hglrt::error argument_078_ = ::hglrt::make_error(::hgraph::Str{"bad"}, ::std::nullopt);
        return ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_077_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_076_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, [&] { const auto argument_079_ = input_077_; const ::hglrt::error argument_080_ = argument_078_; return ::hgl::demo_hgl::configurations_hgl::m_::w_::failed_label_hgl(wiring_, argument_079_, argument_080_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_082_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"bad"}};
        ::hglrt::testing::expect_same(left_081_, right_082_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_088_ = [&]() {
        const auto trace_083_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hglrt::error argument_085_ = ::hglrt::make_error(::hgraph::Str{"bad"}, ::hgraph::Str{"c"});
        return ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_084_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_083_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, [&] { const auto argument_086_ = input_084_; const ::hglrt::error argument_087_ = argument_085_; return ::hgl::demo_hgl::configurations_hgl::m_::w_::failed_label_hgl(wiring_, argument_086_, argument_087_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_089_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"c:bad"}};
        ::hglrt::testing::expect_same(left_088_, right_089_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_095_ = [&]() {
        const auto trace_090_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hglrt::error argument_092_ = ::hglrt::make_error(::hgraph::Str{"bad"}, ::std::nullopt);
        return ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_091_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_090_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, [&] { const auto argument_093_ = input_091_; const ::std::optional<::hglrt::error> argument_094_ = argument_092_; return ::hgl::demo_hgl::configurations_hgl::m_::w_::error_or_hgl(wiring_, argument_093_, argument_094_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_096_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"bad"}};
        ::hglrt::testing::expect_same(left_095_, right_096_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_098_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_097_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::error_or_hgl(wiring_, input_097_, ::std::nullopt), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_099_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"none"}};
        ::hglrt::testing::expect_same(left_098_, right_099_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_0105_ = [&]() {
        const auto trace_0100_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hglrt::list<::hglrt::error> argument_0102_ = ::hglrt::list<::hglrt::error>{::hglrt::make_error(::hgraph::Str{"first"}, ::hgraph::Str{"c"})};
        return ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_0101_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_0100_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, [&] { const auto argument_0103_ = input_0101_; const ::hglrt::list<::hglrt::error> argument_0104_ = argument_0102_; return ::hgl::demo_hgl::configurations_hgl::m_::w_::errors_first_hgl(wiring_, argument_0103_, argument_0104_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_0106_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"first"}};
        ::hglrt::testing::expect_same(left_0105_, right_0106_);
    }();
}

void configurations_that_differ_are_two_nodes_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_01_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::both_hgl(wiring_, input_00_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_02_ = ::hglrt::testing::Dense<::hgraph::Int>{35};
        ::hglrt::testing::expect_same(left_01_, right_02_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Bool>{true}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::holders_hgl(wiring_, input_03_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hgraph::Int>{66};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_06_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::error_codes_hgl(wiring_, input_06_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"a:bad|b:bad"}};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_09_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::signs_hgl(wiring_, input_09_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_013_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_012_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::native_signs_hgl(wiring_, input_012_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_014_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_013_, right_014_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_016_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_015_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::bundle_signs_hgl(wiring_, input_015_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_017_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_016_, right_017_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_019_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_018_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::nested_bundle_signs_hgl(wiring_, input_018_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_020_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_019_, right_020_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_022_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_021_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::lifted_bundle_signs_hgl(wiring_, input_021_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_023_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_022_, right_023_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_025_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_024_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::tagged_signs_hgl(wiring_, input_024_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_026_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_025_, right_026_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_028_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_027_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::lifted_signs_hgl(wiring_, input_027_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_029_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_028_, right_029_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_031_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_030_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::captured_signs_hgl(wiring_, input_030_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_032_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_031_, right_032_);
    }();
}

void lifted_calls_and_branches_are_given_any_value_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_01_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 3}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::checked_hgl(wiring_, input_00_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_02_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false};
        ::hglrt::testing::expect_same(left_01_, right_02_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Str>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_str_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"a"}, ::hgraph::Str{"b"}}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::booked_hgl(wiring_, input_03_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hgraph::Int>{1, ::hglrt::neg__i64(1)};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_014_ = [&]() {
        const auto trace_06_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false};
        const auto trace_08_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"a"}, ::hgraph::Str{"b"}};
        const ::hglrt::set<::hgraph::Int> argument_010_ = ::hglrt::set<::hgraph::Int>{1, 2};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_07_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_06_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Str>> input_09_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_str_hgl(wiring_, ::hglrt::testing::replay_items(trace_08_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_011_ = input_07_; const auto argument_012_ = input_09_; const ::hglrt::set<::hgraph::Int> argument_013_ = argument_010_; return ::hgl::demo_hgl::configurations_hgl::m_::w_::branch_hgl(wiring_, argument_011_, argument_012_, argument_013_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_015_ = ::hglrt::testing::Dense<::hgraph::Int>{3, 7};
        ::hglrt::testing::expect_same(left_014_, right_015_);
    }();
}

}  // namespace hgl::demo_hgl::configurations_hgl::m_::t_

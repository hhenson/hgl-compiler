// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-references.h"
#include <hglrt/testing.h>
#include "mod-core.h"

namespace hgl::demo_hgl::references_hgl::m_
{

namespace n_::pick_hgl
{
// pick(flag: bool, ref low: i64, ref high: i64) -> ref i64 (node), module demo.references, line 9
struct impl_
{
    static constexpr auto name = "demo.references::pick";

    static void eval([[maybe_unused]] ::hgraph::In<"flag", ::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::In<"low", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> low_hgl, [[maybe_unused]] ::hgraph::In<"high", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> high_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::REF<::hgraph::TS<::hgraph::Int>>> out_)
    {
        // when, line 10 (TIME-3)
        if (::hglrt::fn_modified(flag_hgl))
        {
            if (::hglrt::checked_whole(flag_hgl))
            {
                out_.set(::hglrt::designation(high_hgl));
                return;
            }
            out_.set(::hglrt::designation(low_hgl));
            return;
        }
    }
};
}  // namespace n_::pick_hgl
namespace w_
{
// pick(flag: bool, ref low: i64, ref high: i64) -> ref i64 (node), module demo.references, line 9
::hgraph::Port<::hgraph::TS<::hgraph::Int>> pick_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> high_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::references_hgl::m_::n_::pick_hgl::impl_>(wiring_, flag_hgl, ::hglrt::designated(wiring_, low_hgl), ::hglrt::designated(wiring_, high_hgl)).as<::hgraph::TS<::hgraph::Int>>();
}
}  // namespace w_

namespace n_::follow_hgl
{
// follow(item: i64) -> i64 (node), module demo.references, line 17
struct impl_
{
    static constexpr auto name = "demo.references::follow";

    static void eval([[maybe_unused]] ::hgraph::In<"item", ::hgraph::TS<::hgraph::Int>> item_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 18 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::checked_whole(item_hgl));
            return;
        }
    }
};
}  // namespace n_::follow_hgl
namespace w_
{
// follow(item: i64) -> i64 (node), module demo.references, line 17
::hgraph::Port<::hgraph::TS<::hgraph::Int>> follow_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> item_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::references_hgl::m_::n_::follow_hgl::impl_>(wiring_, item_hgl);
}
}  // namespace w_

namespace n_::picked_hgl
{
// picked(flag: bool, low: i64, high: i64) -> i64 (graph), module demo.references, line 21
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> high_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.references::picked", call_site_};
        return body_(wiring_, flag_hgl, low_hgl, high_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> high_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::references_hgl::m_::w_::pick_hgl(wiring_, flag_hgl, low_hgl, high_hgl);
        return ::hgl::demo_hgl::references_hgl::m_::w_::follow_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::picked_hgl
namespace w_
{
// picked(flag: bool, low: i64, high: i64) -> i64 (graph), module demo.references, line 21
::hgraph::Port<::hgraph::TS<::hgraph::Int>> picked_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> high_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::references_hgl::m_::n_::picked_hgl::impl_::compose(wiring_, flag_hgl, low_hgl, high_hgl, call_site_);
}
}  // namespace w_

namespace n_::present_hgl
{
// present(probe: bool, ref target: i64) -> i64 (node), module demo.references, line 37
struct impl_
{
    static constexpr auto name = "demo.references::present";

    // The node's `state` and `cache` (TIME-6).
    struct state_type_
    {
        ::hgraph::Int wakes_hgl{};
        // TIME-3, TIME-10: true until the first evaluation in the start cycle.
        bool ref_start_pending_{true};
        // The cycle the node started in (CTRL-2).
        ::hgraph::DateTime start_time_{};
        // TIME-3, END-4: what is kept of each input as an evaluation ends.
        ::hglrt::InputRecord input_valid_1_{};
    };

    static void start([[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::DateTime start_now_)
    {
        state_.set(state_type_{});
        state_type_& kept_ = state_.modify();
        [[maybe_unused]] auto& wakes_hgl = kept_.wakes_hgl;
        kept_.start_time_ = start_now_;
        wakes_hgl = 0;
    }

    static void eval([[maybe_unused]] ::hgraph::In<"probe", ::hgraph::TS<::hgraph::Bool>, ::hgraph::InputValidity::Unchecked> probe_hgl, [[maybe_unused]] ::hgraph::In<"target", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> target_hgl, [[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_, [[maybe_unused]] ::hgraph::DateTime start_now_)
    {
        [[maybe_unused]] const ::hglrt::LossWatch input_loss_1_{target_hgl, state_.modify().input_valid_1_, state_.ref().start_time_};
        // TIME-4: what every handler requires.
        if (!(::hglrt::fn_valid(probe_hgl))) return;
        state_type_& kept_ = state_.modify();
        [[maybe_unused]] auto& wakes_hgl = kept_.wakes_hgl;
        // TIME-3, TIME-10, FN-20: an active `ref`'s initial designation wakes the start cycle.
        const bool ref_start_designated_ = kept_.ref_start_pending_ && start_now_ == kept_.start_time_ && ((::hglrt::fn_is_active(target_hgl) && ::hglrt::fn_valid(target_hgl)));
        // TIME-3, TIME-10, FN-20: filter hgraph's active-REF startup callback in the start cycle.
        if (kept_.ref_start_pending_)
        {
            kept_.ref_start_pending_ = false;
            if (start_now_ == kept_.start_time_ && !(ref_start_designated_ || (::hglrt::fn_is_active(probe_hgl) && ::hglrt::ticked(probe_hgl)) || (::hglrt::fn_is_active(target_hgl) && ::hglrt::ticked(target_hgl, input_loss_1_))))
            {
                return;
            }
        }
        // when, line 39 (TIME-3)
        if (::hglrt::fn_modified(target_hgl))
        {
            wakes_hgl = ::hglrt::add__i64_i64(wakes_hgl, 1);
        }
        // when, line 40 (TIME-3)
        if (::hglrt::fn_modified(probe_hgl))
        {
            if (::hglrt::fn_valid(target_hgl))
            {
                ::hglrt::publish(out_, wakes_hgl);
                return;
            }
            ::hglrt::publish(out_, ::hglrt::neg__i64(1));
            return;
        }
    }
};
}  // namespace n_::present_hgl
}  // namespace hgl::demo_hgl::references_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::references_hgl::m_::n_::present_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::references_hgl::m_::n_::present_hgl::impl_::state_type_>("hgl:demo.references::present.state");
    }
};

namespace hgl::demo_hgl::references_hgl::m_
{
namespace w_
{
// present(probe: bool, ref target: i64) -> i64 (node), module demo.references, line 37
::hgraph::Port<::hgraph::TS<::hgraph::Int>> present_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> target_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::references_hgl::m_::n_::present_hgl::impl_>(wiring_, probe_hgl, ::hglrt::designated(wiring_, target_hgl));
}
}  // namespace w_

namespace n_::sample_picked_hgl
{
// sample_picked(take: bool, flag: bool, low: i64, high: i64) -> i64 (graph), module demo.references, line 55
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> high_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.references::sample_picked", call_site_};
        return body_(wiring_, take_hgl, flag_hgl, low_hgl, high_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> high_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::references_hgl::m_::w_::pick_hgl(wiring_, flag_hgl, low_hgl, high_hgl);
        const auto port_01_ = ::hgl::demo_hgl::references_hgl::m_::w_::i_::sampled_hgl::of_i64_hgl(wiring_, take_hgl, port_00_);
        return ::hgl::demo_hgl::references_hgl::m_::w_::follow_hgl(wiring_, port_01_);
    }
};
}  // namespace n_::sample_picked_hgl
namespace w_
{
// sample_picked(take: bool, flag: bool, low: i64, high: i64) -> i64 (graph), module demo.references, line 55
::hgraph::Port<::hgraph::TS<::hgraph::Int>> sample_picked_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> high_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::references_hgl::m_::n_::sample_picked_hgl::impl_::compose(wiring_, take_hgl, flag_hgl, low_hgl, high_hgl, call_site_);
}
}  // namespace w_

namespace n_::choose_hgl
{
// choose(flag: i64, low: i64, high: i64) -> ref i64 (node), module demo.references, line 70
struct impl_
{
    static constexpr auto name = "demo.references::choose";

    // The node's `state` and `cache` (TIME-6).
    struct state_type_
    {
        // FN-16: the input or position the `ref` result follows, by its
        // place among those it designates, or -1 for none.
        ::hgraph::Int designates_{-1};
        // The cycle the node started in (CTRL-2).
        ::hgraph::DateTime start_time_{};
        // TIME-3, END-4: what is kept of each input as an evaluation ends.
        ::hglrt::InputRecord input_valid_0_{};
    };

    static void start([[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::DateTime start_now_)
    {
        state_.set(state_type_{});
        state_.modify().start_time_ = start_now_;
    }

    static void eval([[maybe_unused]] ::hgraph::In<"flag", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputValidity::Unchecked> flag_hgl, [[maybe_unused]] ::hgraph::In<"low", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> low_hgl, [[maybe_unused]] ::hgraph::In<"high", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> high_hgl, [[maybe_unused]] ::hgraph::In<"designated:low", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> designated_01_, [[maybe_unused]] ::hgraph::In<"designated:high", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> designated_02_, [[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::Out<::hgraph::REF<::hgraph::TS<::hgraph::Int>>> out_)
    {
        [[maybe_unused]] const ::hglrt::LossWatch input_loss_0_{flag_hgl, state_.modify().input_valid_0_, state_.ref().start_time_};
        // FN-16: the input the `ref` result follows, kept in the node's state.
        ::hgraph::Int& designates_ = state_.modify().designates_;
        // FN-16: "Readers follow a later rebinding of that endpoint without
        // waking the node for it". The refresh runs as `eval` ends, so that
        // a handler's designation of this wake is the one a reader observes,
        // and the designation the node held is not published first (TIME-10).
        [[maybe_unused]] const auto refresh_ = ::hglrt::after_eval([&]
        {
            if (out_.modified())
            {
                return;
            }
            if (designates_ == 0 && (::hglrt::ticked(designated_01_) || !designated_01_.valid()))
            {
                out_.set(::hglrt::designation(designated_01_));
            }
            if (designates_ == 1 && (::hglrt::ticked(designated_02_) || !designated_02_.valid()))
            {
                out_.set(::hglrt::designation(designated_02_));
            }
        });
        if (!(::hglrt::ticked(flag_hgl, input_loss_0_)))
        {
            return;
        }
        // TIME-7, END-4: a write that would make `out` valid again fails.
        ::hglrt::Invalidation invalidated_;
        // when, line 72 (TIME-3)
        if (::hglrt::fn_valid(flag_hgl) && ::hglrt::fn_valid(low_hgl) && ::hglrt::fn_valid(high_hgl) && ::hglrt::fn_modified(flag_hgl))
        {
            if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(flag_hgl), 1, 0.0, 0.0))
            {
                invalidated_.designate();
                designates_ = 0;
                out_.set(::hglrt::designation(designated_01_));
            }
            if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(flag_hgl), 2, 0.0, 0.0))
            {
                invalidated_.designate();
                designates_ = 1;
                out_.set(::hglrt::designation(designated_02_));
                return;
            }
            if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(flag_hgl), 0, 0.0, 0.0))
            {
                designates_ = -1;
                (invalidated_.mark(), ::hglrt::fn_invalidate(out_));
            }
        }
    }
};
}  // namespace n_::choose_hgl
}  // namespace hgl::demo_hgl::references_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::references_hgl::m_::n_::choose_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::references_hgl::m_::n_::choose_hgl::impl_::state_type_>("hgl:demo.references::choose.state");
    }
};

namespace hgl::demo_hgl::references_hgl::m_
{
namespace w_
{
// choose(flag: i64, low: i64, high: i64) -> ref i64 (node), module demo.references, line 70
::hgraph::Port<::hgraph::TS<::hgraph::Int>> choose_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> high_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::references_hgl::m_::n_::choose_hgl::impl_>(wiring_, flag_hgl, low_hgl, high_hgl, ::hglrt::designated(wiring_, low_hgl), ::hglrt::designated(wiring_, high_hgl)).as<::hgraph::TS<::hgraph::Int>>();
}
}  // namespace w_

namespace n_::chosen_hgl
{
// chosen(flag: i64, sel: bool, a: i64, b: i64, high: i64) -> i64 (graph), module demo.references, line 79
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> sel_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> high_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.references::chosen", call_site_};
        return body_(wiring_, flag_hgl, sel_hgl, a_hgl, b_hgl, high_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> sel_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> high_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::references_hgl::m_::w_::pick_hgl(wiring_, sel_hgl, a_hgl, b_hgl);
        const auto port_01_ = ::hgl::demo_hgl::references_hgl::m_::w_::choose_hgl(wiring_, flag_hgl, port_00_, high_hgl);
        return ::hgl::demo_hgl::references_hgl::m_::w_::follow_hgl(wiring_, port_01_);
    }
};
}  // namespace n_::chosen_hgl
namespace w_
{
// chosen(flag: i64, sel: bool, a: i64, b: i64, high: i64) -> i64 (graph), module demo.references, line 79
::hgraph::Port<::hgraph::TS<::hgraph::Int>> chosen_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> sel_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> high_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::references_hgl::m_::n_::chosen_hgl::impl_::compose(wiring_, flag_hgl, sel_hgl, a_hgl, b_hgl, high_hgl, call_site_);
}
}  // namespace w_

namespace n_::route_hgl
{
// route(idx: i64, items: list<i64, 2>) -> ref i64 (node), module demo.references, line 95
struct impl_
{
    static constexpr auto name = "demo.references::route";

    // The node's `state` and `cache` (TIME-6).
    struct state_type_
    {
        // FN-16: the input or position the `ref` result follows, by its
        // place among those it designates, or -1 for none.
        ::hgraph::Int designates_{-1};
        // The cycle the node started in (CTRL-2).
        ::hgraph::DateTime start_time_{};
        // TIME-3, END-4: what is kept of each input as an evaluation ends.
        ::hglrt::InputRecord input_valid_0_{};
    };

    static void start([[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::DateTime start_now_)
    {
        state_.set(state_type_{});
        state_.modify().start_time_ = start_now_;
    }

    static void eval([[maybe_unused]] ::hgraph::In<"idx", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputValidity::Unchecked> idx_hgl, [[maybe_unused]] ::hgraph::In<"items", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> items_hgl, [[maybe_unused]] ::hgraph::In<"designated:items[0]", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> designated_01_0_, [[maybe_unused]] ::hgraph::In<"designated:items[1]", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> designated_01_1_, [[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::Out<::hgraph::REF<::hgraph::TS<::hgraph::Int>>> out_)
    {
        [[maybe_unused]] const ::hglrt::LossWatch input_loss_0_{idx_hgl, state_.modify().input_valid_0_, state_.ref().start_time_};
        // FN-16: the input the `ref` result follows, kept in the node's state.
        ::hgraph::Int& designates_ = state_.modify().designates_;
        // FN-16: "Readers follow a later rebinding of that endpoint without
        // waking the node for it". The refresh runs as `eval` ends, so that
        // a handler's designation of this wake is the one a reader observes,
        // and the designation the node held is not published first (TIME-10).
        [[maybe_unused]] const auto refresh_ = ::hglrt::after_eval([&]
        {
            if (out_.modified())
            {
                return;
            }
            if (designates_ == 0 && (::hglrt::ticked(designated_01_0_) || !designated_01_0_.valid()))
            {
                out_.set(::hglrt::designation(designated_01_0_));
            }
            if (designates_ == 1 && (::hglrt::ticked(designated_01_1_) || !designated_01_1_.valid()))
            {
                out_.set(::hglrt::designation(designated_01_1_));
            }
        });
        if (!(::hglrt::ticked(idx_hgl, input_loss_0_)))
        {
            return;
        }
        // when, line 96 (TIME-3)
        if (::hglrt::fn_valid(idx_hgl) && ::hglrt::fn_valid(items_hgl) && ::hglrt::fn_modified(idx_hgl))
        {
            const ::hgraph::Int position_00_ = ::hglrt::designated_position(::hglrt::checked_whole(idx_hgl), 2);
            designates_ = 0 + position_00_;
            out_.set(::hglrt::designation_of(position_00_, designated_01_0_, designated_01_1_));
            return;
        }
    }
};
}  // namespace n_::route_hgl
}  // namespace hgl::demo_hgl::references_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::references_hgl::m_::n_::route_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::references_hgl::m_::n_::route_hgl::impl_::state_type_>("hgl:demo.references::route.state");
    }
};

namespace hgl::demo_hgl::references_hgl::m_
{
namespace w_
{
// route(idx: i64, items: list<i64, 2>) -> ref i64 (node), module demo.references, line 95
::hgraph::Port<::hgraph::TS<::hgraph::Int>> route_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> idx_hgl, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> items_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::references_hgl::m_::n_::route_hgl::impl_>(wiring_, idx_hgl, items_hgl, ::hglrt::designated(wiring_, ::hglrt::element_port(items_hgl, 0)), ::hglrt::designated(wiring_, ::hglrt::element_port(items_hgl, 1))).as<::hgraph::TS<::hgraph::Int>>();
}
}  // namespace w_

namespace n_::set_item_hgl
{
// set_item(slot: i64, reading: i64) -> list<i64, 2> (node), module demo.references, line 99
struct impl_
{
    static constexpr auto name = "demo.references::set_item";

    static void eval([[maybe_unused]] ::hgraph::In<"slot", ::hgraph::TS<::hgraph::Int>> slot_hgl, [[maybe_unused]] ::hgraph::In<"reading", ::hgraph::TS<::hgraph::Int>> reading_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> out_)
    {
        // when, line 100 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::list_delta_of<::std::array<::hgraph::Int, 2>>(::hglrt::dict_of<::hgraph::Int, ::hgraph::Int>({{::hglrt::checked_whole(slot_hgl), ::hglrt::checked_whole(reading_hgl)}}), ::hglrt::set<::hgraph::Int>{}, ::std::nullopt));
            return;
        }
    }
};
}  // namespace n_::set_item_hgl
namespace w_
{
// set_item(slot: i64, reading: i64) -> list<i64, 2> (node), module demo.references, line 99
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> set_item_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::references_hgl::m_::n_::set_item_hgl::impl_>(wiring_, slot_hgl, reading_hgl);
}
}  // namespace w_

namespace n_::pick_list_hgl
{
// pick_list(flag: bool, ref low: list<i64, 2>, ref high: list<i64, 2>) -> ref list<i64, 2> (node), module demo.references, line 103
struct impl_
{
    static constexpr auto name = "demo.references::pick_list";

    static void eval([[maybe_unused]] ::hgraph::In<"flag", ::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::In<"low", ::hgraph::REF<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> low_hgl, [[maybe_unused]] ::hgraph::In<"high", ::hgraph::REF<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> high_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::REF<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>>> out_)
    {
        // when, line 104 (TIME-3)
        if (::hglrt::fn_modified(flag_hgl))
        {
            if (::hglrt::checked_whole(flag_hgl))
            {
                out_.set(::hglrt::designation(high_hgl));
                return;
            }
            out_.set(::hglrt::designation(low_hgl));
            return;
        }
    }
};
}  // namespace n_::pick_list_hgl
namespace w_
{
// pick_list(flag: bool, ref low: list<i64, 2>, ref high: list<i64, 2>) -> ref list<i64, 2> (node), module demo.references, line 103
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> pick_list_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> low_hgl, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> high_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::references_hgl::m_::n_::pick_list_hgl::impl_>(wiring_, flag_hgl, ::hglrt::designated(wiring_, low_hgl), ::hglrt::designated(wiring_, high_hgl)).as<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>>();
}
}  // namespace w_

namespace n_::routed_hgl
{
// routed(idx: i64, flag: bool, low_slot: i64, low: i64, high_slot: i64, high: i64) -> i64 (graph), module demo.references, line 110
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> idx_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_slot_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> high_slot_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> high_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.references::routed", call_site_};
        return body_(wiring_, idx_hgl, flag_hgl, low_slot_hgl, low_hgl, high_slot_hgl, high_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> idx_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_slot_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> high_slot_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> high_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto argument_00_ = flag_hgl;
        const auto port_01_ = ::hgl::demo_hgl::references_hgl::m_::w_::set_item_hgl(wiring_, low_slot_hgl, low_hgl);
        const auto port_02_ = ::hgl::demo_hgl::references_hgl::m_::w_::set_item_hgl(wiring_, high_slot_hgl, high_hgl);
        const auto port_03_ = ::hgl::demo_hgl::references_hgl::m_::w_::pick_list_hgl(wiring_, argument_00_, port_01_, port_02_);
        const auto port_04_ = ::hgl::demo_hgl::references_hgl::m_::w_::route_hgl(wiring_, idx_hgl, port_03_);
        return ::hgl::demo_hgl::references_hgl::m_::w_::follow_hgl(wiring_, port_04_);
    }
};
}  // namespace n_::routed_hgl
namespace w_
{
// routed(idx: i64, flag: bool, low_slot: i64, low: i64, high_slot: i64, high: i64) -> i64 (graph), module demo.references, line 110
::hgraph::Port<::hgraph::TS<::hgraph::Int>> routed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> idx_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_slot_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> high_slot_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> high_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::references_hgl::m_::n_::routed_hgl::impl_::compose(wiring_, idx_hgl, flag_hgl, low_slot_hgl, low_hgl, high_slot_hgl, high_hgl, call_site_);
}
}  // namespace w_

namespace n_::write_entry_hgl
{
// write_entry(changed_key: str, price: i64?) -> dict<str, i64> (node), module demo.references, line 136
struct impl_
{
    static constexpr auto name = "demo.references::write_entry";

    static void eval([[maybe_unused]] ::hgraph::In<"changed_key", ::hgraph::TS<::hgraph::Str>> changed_key_hgl, [[maybe_unused]] ::hgraph::In<"price", ::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> price_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> out_)
    {
        // when, line 137 (TIME-3)
        {
            if ((!::hglrt::checked_whole(price_hgl).has_value()))
            {
                ::hglrt::publish(out_, ::hglrt::dict_delta<::hgraph::Str, ::hgraph::Int>{::hglrt::dict<::hgraph::Str, ::hgraph::Int>{}, ::hglrt::set<::hgraph::Str>{::hglrt::checked_whole(changed_key_hgl)}});
                return;
            }
            ::hglrt::publish(out_, ::hglrt::dict_delta<::hgraph::Str, ::hgraph::Int>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hglrt::checked_whole(changed_key_hgl), ::hglrt::nullable_payload(price_hgl)}}), ::hglrt::set<::hgraph::Str>{}});
            return;
        }
    }
};
}  // namespace n_::write_entry_hgl
namespace w_
{
// write_entry(changed_key: str, price: i64?) -> dict<str, i64> (node), module demo.references, line 136
::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> write_entry_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> changed_key_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> price_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::references_hgl::m_::n_::write_entry_hgl::impl_>(wiring_, changed_key_hgl, price_hgl);
}
}  // namespace w_

namespace n_::selected_hgl
{
// selected(key: str, changed_key: str, price: i64?) -> i64 (graph), module demo.references, line 143
struct impl_
{
    // The entry of a dictionary its key selects, on line 144: a
    // designation of it (EXPR-7, TIME-10).
    struct selected_00_
    {
        static constexpr auto name = "demo.references:entry";
        static void start(::hgraph::State<::hglrt::EntryWatch> state_) { state_.set(::hglrt::EntryWatch{}); }
        static void eval(::hgraph::In<"dictionary", ::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>, ::hgraph::InputActivity::Structural, ::hgraph::InputValidity::Unchecked> dictionary_, ::hgraph::In<"key", ::hgraph::TS<::hgraph::Str>, ::hgraph::InputValidity::Unchecked> key_, ::hgraph::State<::hglrt::EntryWatch> state_, ::hgraph::Out<::hgraph::REF<::hgraph::TS<::hgraph::Int>>> out_)
        {
            ::hglrt::select_entry(dictionary_, key_, state_.modify(), out_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> changed_key_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> price_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.references::selected", call_site_};
        return body_(wiring_, key_hgl, changed_key_hgl, price_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> changed_key_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> price_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_01_ = ::hgl::demo_hgl::references_hgl::m_::w_::write_entry_hgl(wiring_, changed_key_hgl, price_hgl);
        const auto port_02_ = ::hgraph::wire<selected_00_>(wiring_, port_01_, key_hgl).as<::hgraph::TS<::hgraph::Int>>();
        return ::hgl::demo_hgl::references_hgl::m_::w_::follow_hgl(wiring_, port_02_);
    }
};
}  // namespace n_::selected_hgl
namespace w_
{
// selected(key: str, changed_key: str, price: i64?) -> i64 (graph), module demo.references, line 143
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> changed_key_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> price_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::references_hgl::m_::n_::selected_hgl::impl_::compose(wiring_, key_hgl, changed_key_hgl, price_hgl, call_site_);
}
}  // namespace w_

namespace n_::present_item_hgl
{
// present_item(probe: bool, item: i64) -> bool (node), module demo.references, line 154
struct impl_
{
    static constexpr auto name = "demo.references::present_item";

    static void eval([[maybe_unused]] ::hgraph::In<"probe", ::hgraph::TS<::hgraph::Bool>> probe_hgl, [[maybe_unused]] ::hgraph::In<"item", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> item_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 155 (TIME-3)
        if (::hglrt::fn_modified(probe_hgl))
        {
            ::hglrt::publish(out_, ::hglrt::fn_valid(item_hgl));
            return;
        }
    }
};
}  // namespace n_::present_item_hgl
namespace w_
{
// present_item(probe: bool, item: i64) -> bool (node), module demo.references, line 154
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> present_item_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> item_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::references_hgl::m_::n_::present_item_hgl::impl_>(wiring_, probe_hgl, item_hgl);
}
}  // namespace w_

namespace n_::selected_present_hgl
{
// selected_present(probe: bool, key: str, changed_key: str, price: i64?) -> bool (graph), module demo.references, line 158
struct impl_
{
    // The entry of a dictionary its key selects, on line 159: a
    // designation of it (EXPR-7, TIME-10).
    struct selected_00_
    {
        static constexpr auto name = "demo.references:entry";
        static void start(::hgraph::State<::hglrt::EntryWatch> state_) { state_.set(::hglrt::EntryWatch{}); }
        static void eval(::hgraph::In<"dictionary", ::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>, ::hgraph::InputActivity::Structural, ::hgraph::InputValidity::Unchecked> dictionary_, ::hgraph::In<"key", ::hgraph::TS<::hgraph::Str>, ::hgraph::InputValidity::Unchecked> key_, ::hgraph::State<::hglrt::EntryWatch> state_, ::hgraph::Out<::hgraph::REF<::hgraph::TS<::hgraph::Int>>> out_)
        {
            ::hglrt::select_entry(dictionary_, key_, state_.modify(), out_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> changed_key_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> price_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.references::selected_present", call_site_};
        return body_(wiring_, probe_hgl, key_hgl, changed_key_hgl, price_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> changed_key_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> price_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_01_ = ::hgl::demo_hgl::references_hgl::m_::w_::write_entry_hgl(wiring_, changed_key_hgl, price_hgl);
        const auto port_02_ = ::hgraph::wire<selected_00_>(wiring_, port_01_, key_hgl).as<::hgraph::TS<::hgraph::Int>>();
        return ::hgl::demo_hgl::references_hgl::m_::w_::present_item_hgl(wiring_, probe_hgl, port_02_);
    }
};
}  // namespace n_::selected_present_hgl
namespace w_
{
// selected_present(probe: bool, key: str, changed_key: str, price: i64?) -> bool (graph), module demo.references, line 158
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> selected_present_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> changed_key_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> price_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::references_hgl::m_::n_::selected_present_hgl::impl_::compose(wiring_, probe_hgl, key_hgl, changed_key_hgl, price_hgl, call_site_);
}
}  // namespace w_

namespace n_::entry_a_hgl
{
// entry_a(changed_key: str, price: i64?) -> i64 (graph), module demo.references, line 171
struct impl_
{
    // The entry of a dictionary its key selects, on line 171: a
    // designation of it (EXPR-7, TIME-10).
    struct selected_00_
    {
        static constexpr auto name = "demo.references:entry";
        static void start(::hgraph::State<::hglrt::EntryWatch> state_) { state_.set(::hglrt::EntryWatch{}); }
        static void eval(::hgraph::In<"dictionary", ::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>, ::hgraph::InputActivity::Structural, ::hgraph::InputValidity::Unchecked> dictionary_, ::hgraph::In<"key", ::hgraph::TS<::hgraph::Str>, ::hgraph::InputValidity::Unchecked> key_, ::hgraph::State<::hglrt::EntryWatch> state_, ::hgraph::Out<::hgraph::REF<::hgraph::TS<::hgraph::Int>>> out_)
        {
            ::hglrt::select_entry(dictionary_, key_, state_.modify(), out_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> changed_key_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> price_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.references::entry_a", call_site_};
        return body_(wiring_, changed_key_hgl, price_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> changed_key_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> price_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_01_ = ::hgl::demo_hgl::references_hgl::m_::w_::write_entry_hgl(wiring_, changed_key_hgl, price_hgl);
        const auto port_02_ = ::hglrt::constant<::hgraph::Str>(wiring_, ::hgraph::Str{"A"});
        const auto port_03_ = ::hgraph::wire<selected_00_>(wiring_, port_01_, port_02_).as<::hgraph::TS<::hgraph::Int>>();
        return ::hgl::demo_hgl::references_hgl::m_::w_::follow_hgl(wiring_, port_03_);
    }
};
}  // namespace n_::entry_a_hgl
namespace w_
{
// entry_a(changed_key: str, price: i64?) -> i64 (graph), module demo.references, line 171
::hgraph::Port<::hgraph::TS<::hgraph::Int>> entry_a_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> changed_key_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> price_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::references_hgl::m_::n_::entry_a_hgl::impl_::compose(wiring_, changed_key_hgl, price_hgl, call_site_);
}
}  // namespace w_

namespace n_::withdrawn_hgl
{
// withdrawn(on: bool, ref low: i64) -> ref i64 (node), module demo.references, line 182
struct impl_
{
    static constexpr auto name = "demo.references::withdrawn";

    static void eval([[maybe_unused]] ::hgraph::In<"on", ::hgraph::TS<::hgraph::Bool>> on_hgl, [[maybe_unused]] ::hgraph::In<"low", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> low_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::REF<::hgraph::TS<::hgraph::Int>>> out_)
    {
        // TIME-7, END-4: a write that would make `out` valid again fails.
        ::hglrt::Invalidation invalidated_;
        // when, line 184 (TIME-3)
        if (::hglrt::fn_modified(on_hgl))
        {
            if (::hglrt::checked_whole(on_hgl))
            {
                invalidated_.designate();
                out_.set(::hglrt::designation(low_hgl));
                return;
            }
            (invalidated_.mark(), ::hglrt::fn_invalidate(out_));
        }
    }
};
}  // namespace n_::withdrawn_hgl
namespace w_
{
// withdrawn(on: bool, ref low: i64) -> ref i64 (node), module demo.references, line 182
::hgraph::Port<::hgraph::TS<::hgraph::Int>> withdrawn_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> on_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::references_hgl::m_::n_::withdrawn_hgl::impl_>(wiring_, on_hgl, ::hglrt::designated(wiring_, low_hgl)).as<::hgraph::TS<::hgraph::Int>>();
}
}  // namespace w_

namespace n_::handed_hgl
{
// handed(take: bool, ref target: i64) -> ref i64 (node), module demo.references, line 190
struct impl_
{
    static constexpr auto name = "demo.references::handed";

    static void eval([[maybe_unused]] ::hgraph::In<"take", ::hgraph::TS<::hgraph::Bool>> take_hgl, [[maybe_unused]] ::hgraph::In<"target", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> target_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::REF<::hgraph::TS<::hgraph::Int>>> out_)
    {
        // when, line 191 (TIME-3)
        if (::hglrt::fn_modified(take_hgl))
        {
            out_.set(::hglrt::designation(target_hgl));
            return;
        }
    }
};
}  // namespace n_::handed_hgl
namespace w_
{
// handed(take: bool, ref target: i64) -> ref i64 (node), module demo.references, line 190
::hgraph::Port<::hgraph::TS<::hgraph::Int>> handed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> target_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::references_hgl::m_::n_::handed_hgl::impl_>(wiring_, take_hgl, ::hglrt::designated(wiring_, target_hgl)).as<::hgraph::TS<::hgraph::Int>>();
}
}  // namespace w_

namespace n_::handed_on_hgl
{
// handed_on(take: bool, on: bool, low: i64) -> i64 (graph), module demo.references, line 194
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> on_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.references::handed_on", call_site_};
        return body_(wiring_, take_hgl, on_hgl, low_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> on_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::references_hgl::m_::w_::withdrawn_hgl(wiring_, on_hgl, low_hgl);
        const auto port_01_ = ::hgl::demo_hgl::references_hgl::m_::w_::handed_hgl(wiring_, take_hgl, port_00_);
        return ::hgl::demo_hgl::references_hgl::m_::w_::follow_hgl(wiring_, port_01_);
    }
};
}  // namespace n_::handed_on_hgl
namespace w_
{
// handed_on(take: bool, on: bool, low: i64) -> i64 (graph), module demo.references, line 194
::hgraph::Port<::hgraph::TS<::hgraph::Int>> handed_on_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> on_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::references_hgl::m_::n_::handed_on_hgl::impl_::compose(wiring_, take_hgl, on_hgl, low_hgl, call_site_);
}
}  // namespace w_

namespace n_::handed_if_valid_hgl
{
// handed_if_valid(take: bool, ref target: i64) -> ref i64 (node), module demo.references, line 204
struct impl_
{
    static constexpr auto name = "demo.references::handed_if_valid";

    static void eval([[maybe_unused]] ::hgraph::In<"take", ::hgraph::TS<::hgraph::Bool>, ::hgraph::InputValidity::Unchecked> take_hgl, [[maybe_unused]] ::hgraph::In<"target", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputActivity::Passive> target_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::REF<::hgraph::TS<::hgraph::Int>>> out_)
    {
        // when, line 205 (TIME-3)
        if (::hglrt::fn_modified(take_hgl))
        {
            out_.set(::hglrt::designation(target_hgl));
            return;
        }
    }
};
}  // namespace n_::handed_if_valid_hgl
namespace w_
{
// handed_if_valid(take: bool, ref target: i64) -> ref i64 (node), module demo.references, line 204
::hgraph::Port<::hgraph::TS<::hgraph::Int>> handed_if_valid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> target_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::references_hgl::m_::n_::handed_if_valid_hgl::impl_>(wiring_, take_hgl, ::hglrt::designated(wiring_, target_hgl)).as<::hgraph::TS<::hgraph::Int>>();
}
}  // namespace w_

namespace n_::handed_on_if_valid_hgl
{
// handed_on_if_valid(take: bool, on: bool, low: i64) -> i64 (graph), module demo.references, line 208
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> on_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.references::handed_on_if_valid", call_site_};
        return body_(wiring_, take_hgl, on_hgl, low_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> on_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::references_hgl::m_::w_::withdrawn_hgl(wiring_, on_hgl, low_hgl);
        const auto port_01_ = ::hgl::demo_hgl::references_hgl::m_::w_::handed_if_valid_hgl(wiring_, take_hgl, port_00_);
        return ::hgl::demo_hgl::references_hgl::m_::w_::follow_hgl(wiring_, port_01_);
    }
};
}  // namespace n_::handed_on_if_valid_hgl
namespace w_
{
// handed_on_if_valid(take: bool, on: bool, low: i64) -> i64 (graph), module demo.references, line 208
::hgraph::Port<::hgraph::TS<::hgraph::Int>> handed_on_if_valid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> on_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::references_hgl::m_::n_::handed_on_if_valid_hgl::impl_::compose(wiring_, take_hgl, on_hgl, low_hgl, call_site_);
}
}  // namespace w_

namespace n_::holds_one_hgl
{
// holds_one(take: bool, ref target: i64) -> bool (node), module demo.references, line 219
struct impl_
{
    static constexpr auto name = "demo.references::holds_one";

    static void eval([[maybe_unused]] ::hgraph::In<"take", ::hgraph::TS<::hgraph::Bool>> take_hgl, [[maybe_unused]] ::hgraph::In<"target", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> target_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 220 (TIME-3)
        if (::hglrt::fn_modified(take_hgl))
        {
            ::hglrt::publish(out_, ::hglrt::fn_valid(target_hgl));
            return;
        }
    }
};
}  // namespace n_::holds_one_hgl
namespace w_
{
// holds_one(take: bool, ref target: i64) -> bool (node), module demo.references, line 219
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> holds_one_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> target_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::references_hgl::m_::n_::holds_one_hgl::impl_>(wiring_, take_hgl, ::hglrt::designated(wiring_, target_hgl));
}
}  // namespace w_

namespace n_::holds_withdrawn_hgl
{
// holds_withdrawn(take: bool, on: bool, low: i64) -> bool (graph), module demo.references, line 223
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> on_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.references::holds_withdrawn", call_site_};
        return body_(wiring_, take_hgl, on_hgl, low_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> on_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::references_hgl::m_::w_::withdrawn_hgl(wiring_, on_hgl, low_hgl);
        return ::hgl::demo_hgl::references_hgl::m_::w_::holds_one_hgl(wiring_, take_hgl, port_00_);
    }
};
}  // namespace n_::holds_withdrawn_hgl
namespace w_
{
// holds_withdrawn(take: bool, on: bool, low: i64) -> bool (graph), module demo.references, line 223
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> holds_withdrawn_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> on_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::references_hgl::m_::n_::holds_withdrawn_hgl::impl_::compose(wiring_, take_hgl, on_hgl, low_hgl, call_site_);
}
}  // namespace w_

namespace n_::handed_doubled_hgl
{
// handed_doubled(take: bool, on: bool, low: i64) -> i64 (graph), module demo.references, line 235
struct impl_
{
    // The call of `mul_` on line 235, lifted (FN-6).
    struct lifted_02_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.references:mul_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hglrt::mul__i64_i64(::hglrt::checked_whole(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> on_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.references::handed_doubled", call_site_};
        return body_(wiring_, take_hgl, on_hgl, low_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> on_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::references_hgl::m_::w_::withdrawn_hgl(wiring_, on_hgl, low_hgl);
        const auto port_01_ = ::hgl::demo_hgl::references_hgl::m_::w_::handed_hgl(wiring_, take_hgl, port_00_);
        return ::hglrt::shared_node<lifted_02_>(wiring_, port_01_, static_cast<::hgraph::Int>(2));
    }
};
}  // namespace n_::handed_doubled_hgl
namespace w_
{
// handed_doubled(take: bool, on: bool, low: i64) -> i64 (graph), module demo.references, line 235
::hgraph::Port<::hgraph::TS<::hgraph::Int>> handed_doubled_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> on_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::references_hgl::m_::n_::handed_doubled_hgl::impl_::compose(wiring_, take_hgl, on_hgl, low_hgl, call_site_);
}
}  // namespace w_

namespace n_::handed_or_low_hgl
{
// handed_or_low(chooses: bool, take: bool, on: bool, low: i64) -> i64 (graph), module demo.references, line 245
struct impl_
{
    // The `if` on line 247 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_01_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.references:if on line 247";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> given_hgl)
            {
                return ::hglrt::branch_result(wiring_, given_hgl);
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.references:if on line 247";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> given_hgl)
            {
                return ::hglrt::branch_result(wiring_, low_hgl);
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> given_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 2> inputs_{low_hgl.erased(), given_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> chooses_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> on_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.references::handed_or_low", call_site_};
        return body_(wiring_, chooses_hgl, take_hgl, on_hgl, low_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> chooses_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> on_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::references_hgl::m_::w_::withdrawn_hgl(wiring_, on_hgl, low_hgl);
        [[maybe_unused]] const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> given_hgl = ::hgl::demo_hgl::references_hgl::m_::w_::handed_hgl(wiring_, take_hgl, port_00_);
        const auto port_02_ = switch_01_::wire_(wiring_, chooses_hgl, low_hgl, given_hgl);
        return ::hgl::demo_hgl::references_hgl::m_::w_::follow_hgl(wiring_, port_02_);
    }
};
}  // namespace n_::handed_or_low_hgl
namespace w_
{
// handed_or_low(chooses: bool, take: bool, on: bool, low: i64) -> i64 (graph), module demo.references, line 245
::hgraph::Port<::hgraph::TS<::hgraph::Int>> handed_or_low_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> chooses_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> on_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::references_hgl::m_::n_::handed_or_low_hgl::impl_::compose(wiring_, chooses_hgl, take_hgl, on_hgl, low_hgl, call_site_);
}
}  // namespace w_

namespace n_::i_::sampled_hgl::of_i64_hgl
{
// sampled(take: bool, ref target: i64) -> ref i64 (node), the instance `i64`, module demo.references, line 51
struct impl_
{
    static constexpr auto name = "demo.references::sampled[i64]";

    static void eval([[maybe_unused]] ::hgraph::In<"take", ::hgraph::TS<::hgraph::Bool>> take_hgl, [[maybe_unused]] ::hgraph::In<"target", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> target_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::REF<::hgraph::TS<::hgraph::Int>>> out_)
    {
        // when, line 52 (TIME-3)
        if (::hglrt::fn_modified(take_hgl))
        {
            out_.set(::hglrt::designation(target_hgl));
            return;
        }
    }
};
}  // namespace n_::i_::sampled_hgl::of_i64_hgl
namespace w_::i_::sampled_hgl
{
// sampled(take: bool, ref target: i64) -> ref i64 (node), the instance `i64`, module demo.references, line 51
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_i64_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> target_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::references_hgl::m_::n_::i_::sampled_hgl::of_i64_hgl::impl_>(wiring_, take_hgl, ::hglrt::designated(wiring_, target_hgl)).as<::hgraph::TS<::hgraph::Int>>();
}
}  // namespace w_::i_::sampled_hgl

}  // namespace hgl::demo_hgl::references_hgl::m_

namespace hgl::demo_hgl::references_hgl::m_::t_
{

void a_reader_observes_the_input_designated_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, ::std::nullopt, true, ::std::nullopt};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3, ::std::nullopt};
        const auto trace_04_ = ::hglrt::testing::Dense<::hgraph::Int>{10, ::std::nullopt, ::std::nullopt, 11};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const auto argument_06_ = input_01_;
        const auto argument_07_ = input_03_;
        const auto argument_08_ = input_05_;
        const auto port_09_ = ::hgl::demo_hgl::references_hgl::m_::w_::picked_hgl(wiring_, argument_06_, argument_07_, argument_08_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_09_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 10, 11};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
}

void an_eval_records_a_ref_result_as_a_reader_does_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, ::std::nullopt};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2};
        const auto trace_04_ = ::hglrt::testing::Dense<::hgraph::Int>{3, ::std::nullopt};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const auto argument_06_ = input_01_;
        const auto argument_07_ = input_03_;
        const auto argument_08_ = input_05_;
        const auto port_09_ = ::hgl::demo_hgl::references_hgl::m_::w_::pick_hgl(wiring_, argument_06_, argument_07_, argument_08_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_09_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::hgraph::Int>{3, ::std::nullopt};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
}

void a_ref_parameter_is_present_and_wakes_once_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, true, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 7, 8};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::references_hgl::m_::w_::present_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 1, 1};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
}

void a_relay_keeps_what_it_sampled_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_013_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, ::std::nullopt, ::std::nullopt, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, ::std::nullopt, ::std::nullopt};
        const auto trace_04_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3, ::std::nullopt};
        const auto trace_06_ = ::hglrt::testing::Dense<::hgraph::Int>{10, ::std::nullopt, 11, ::std::nullopt};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_07_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_06_, start_));
        const auto argument_08_ = input_01_;
        const auto argument_09_ = input_03_;
        const auto argument_010_ = input_05_;
        const auto argument_011_ = input_07_;
        const auto port_012_ = ::hgl::demo_hgl::references_hgl::m_::w_::sample_picked_hgl(wiring_, argument_08_, argument_09_, argument_010_, argument_011_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_012_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_014_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3, 11};
        ::hglrt::testing::expect_same(left_013_, right_014_);
    }();
}

void a_designated_input_is_followed_through_its_rebinding_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_016_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Int>{1, ::std::nullopt, ::std::nullopt, ::std::nullopt, 2, ::std::nullopt, 0, ::std::nullopt, 1};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, ::std::nullopt, true, ::std::nullopt, ::std::nullopt, ::std::nullopt, ::std::nullopt, false, ::std::nullopt};
        const auto trace_04_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, ::std::nullopt, 3, ::std::nullopt, ::std::nullopt, ::std::nullopt, 4, ::std::nullopt};
        const auto trace_06_ = ::hglrt::testing::Dense<::hgraph::Int>{10, ::std::nullopt, ::std::nullopt, 11, ::std::nullopt, ::std::nullopt, ::std::nullopt, ::std::nullopt, ::std::nullopt};
        const auto trace_08_ = ::hglrt::testing::Dense<::hgraph::Int>{100, ::std::nullopt, ::std::nullopt, ::std::nullopt, ::std::nullopt, 101, ::std::nullopt, 102, ::std::nullopt};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_07_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_06_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_09_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_08_, start_));
        const auto argument_010_ = input_01_;
        const auto argument_011_ = input_03_;
        const auto argument_012_ = input_05_;
        const auto argument_013_ = input_07_;
        const auto argument_014_ = input_09_;
        const auto port_015_ = ::hgl::demo_hgl::references_hgl::m_::w_::chosen_hgl(wiring_, argument_010_, argument_011_, argument_012_, argument_013_, argument_014_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_015_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_017_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 10, 11, 100, 101, ::std::nullopt, ::std::nullopt, 4};
        ::hglrt::testing::expect_same(left_016_, right_017_);
    }();
}

void a_designated_position_is_followed_through_its_rebinding_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_019_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Int>{1, ::std::nullopt, ::std::nullopt, 0, ::std::nullopt};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, ::std::nullopt, true, ::std::nullopt, ::std::nullopt};
        const auto trace_04_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 0, ::std::nullopt, ::std::nullopt, 0};
        const auto trace_06_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 11, ::std::nullopt, ::std::nullopt, 12};
        const auto trace_08_ = ::hglrt::testing::Dense<::hgraph::Int>{1, ::std::nullopt, 0, ::std::nullopt, ::std::nullopt};
        const auto trace_010_ = ::hglrt::testing::Dense<::hgraph::Int>{20, ::std::nullopt, 21, ::std::nullopt, ::std::nullopt};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_07_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_06_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_09_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_08_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_011_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_010_, start_));
        const auto argument_012_ = input_01_;
        const auto argument_013_ = input_03_;
        const auto argument_014_ = input_05_;
        const auto argument_015_ = input_07_;
        const auto argument_016_ = input_09_;
        const auto argument_017_ = input_011_;
        const auto port_018_ = ::hgl::demo_hgl::references_hgl::m_::w_::routed_hgl(wiring_, argument_012_, argument_013_, argument_014_, argument_015_, argument_016_, argument_017_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_018_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_020_ = ::hglrt::testing::Dense<::hgraph::Int>{10, ::std::nullopt, 20, 21, ::std::nullopt};
        ::hglrt::testing::expect_same(left_019_, right_020_);
    }();
}

void a_designated_position_outside_the_list_fails_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("value.index_out_of_range", [&] {
        static_cast<void>(::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Int>{2};
        const auto trace_02_ = ::hglrt::testing::Dense<::std::array<::hgraph::Int, 2>>{::hglrt::testing::Cell<::std::array<::hgraph::Int, 2>>{::hglrt::testing::Whole<::std::array<::hgraph::Int, 2>>{::std::array<::hgraph::Int, 2>{1, 2}}}};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1list_1i64_1_12_1_1hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::references_hgl::m_::w_::route_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    }));
    });
}

void a_selected_entry_is_followed_through_its_key_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"A"}, ::std::nullopt, ::hgraph::Str{"B"}, ::std::nullopt, ::std::nullopt, ::std::nullopt, ::hgraph::Str{"C"}, ::std::nullopt};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"A"}, ::hgraph::Str{"B"}, ::std::nullopt, ::hgraph::Str{"A"}, ::hgraph::Str{"B"}, ::hgraph::Str{"B"}, ::std::nullopt, ::hgraph::Str{"C"}};
        const auto trace_04_ = ::hglrt::testing::Dense<::std::optional<::hgraph::Int>>{::std::optional<::hgraph::Int>{7}, ::std::optional<::hgraph::Int>{20}, ::std::nullopt, ::std::optional<::hgraph::Int>{8}, ::std::optional<::hgraph::Int>{::std::nullopt}, ::std::optional<::hgraph::Int>{22}, ::std::nullopt, ::std::optional<::hgraph::Int>{30}};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Str>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_str_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Str>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_str_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1i64_1_1hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const auto argument_06_ = input_01_;
        const auto argument_07_ = input_03_;
        const auto argument_08_ = input_05_;
        const auto port_09_ = ::hgl::demo_hgl::references_hgl::m_::w_::selected_hgl(wiring_, argument_06_, argument_07_, argument_08_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_09_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::hgraph::Int>{7, ::std::nullopt, 20, ::std::nullopt, ::std::nullopt, 22, ::std::nullopt, 30};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
}

void a_selected_entry_the_dictionary_lacks_is_not_valid_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_013_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, true, true, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"A"}, ::std::nullopt, ::hgraph::Str{"C"}, ::std::nullopt};
        const auto trace_04_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"A"}, ::hgraph::Str{"A"}, ::std::nullopt, ::hgraph::Str{"C"}};
        const auto trace_06_ = ::hglrt::testing::Dense<::std::optional<::hgraph::Int>>{::std::optional<::hgraph::Int>{1}, ::std::optional<::hgraph::Int>{::std::nullopt}, ::std::nullopt, ::std::optional<::hgraph::Int>{3}};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Str>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_str_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Str>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_str_hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> input_07_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1i64_1_1hgl(wiring_, ::hglrt::testing::replay_items(trace_06_, start_));
        const auto argument_08_ = input_01_;
        const auto argument_09_ = input_03_;
        const auto argument_010_ = input_05_;
        const auto argument_011_ = input_07_;
        const auto port_012_ = ::hgl::demo_hgl::references_hgl::m_::w_::selected_present_hgl(wiring_, argument_08_, argument_09_, argument_010_, argument_011_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_012_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_014_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, false, true};
        ::hglrt::testing::expect_same(left_013_, right_014_);
    }();
}

void an_entry_at_a_value_key_is_followed_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"B"}, ::hgraph::Str{"A"}, ::hgraph::Str{"A"}};
        const auto trace_02_ = ::hglrt::testing::Dense<::std::optional<::hgraph::Int>>{::std::optional<::hgraph::Int>{1}, ::std::optional<::hgraph::Int>{2}, ::std::optional<::hgraph::Int>{3}};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Str>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_str_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1i64_1_1hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::references_hgl::m_::w_::entry_a_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 2, 3};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
}

void an_empty_reference_is_handed_on_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{::std::nullopt, true, ::std::nullopt, true, ::std::nullopt};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, ::std::nullopt, false, ::std::nullopt, ::std::nullopt};
        const auto trace_04_ = ::hglrt::testing::Dense<::hgraph::Int>{1, ::std::nullopt, ::std::nullopt, ::std::nullopt, 5};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const auto argument_06_ = input_01_;
        const auto argument_07_ = input_03_;
        const auto argument_08_ = input_05_;
        const auto port_09_ = ::hgl::demo_hgl::references_hgl::m_::w_::handed_on_hgl(wiring_, argument_06_, argument_07_, argument_08_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_09_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 1, ::std::nullopt, ::std::nullopt, ::std::nullopt};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
}

void a_header_that_asks_valid_runs_no_handler_for_an_empty_reference_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{::std::nullopt, true, ::std::nullopt, true, ::std::nullopt};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, ::std::nullopt, false, ::std::nullopt, ::std::nullopt};
        const auto trace_04_ = ::hglrt::testing::Dense<::hgraph::Int>{1, ::std::nullopt, ::std::nullopt, ::std::nullopt, 5};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const auto argument_06_ = input_01_;
        const auto argument_07_ = input_03_;
        const auto argument_08_ = input_05_;
        const auto port_09_ = ::hgl::demo_hgl::references_hgl::m_::w_::handed_on_if_valid_hgl(wiring_, argument_06_, argument_07_, argument_08_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_09_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 1, ::std::nullopt, ::std::nullopt, 5};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
}

void valid_of_a_ref_parameter_that_holds_no_reference_is_false_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{::std::nullopt, true, ::std::nullopt, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, ::std::nullopt, false, ::std::nullopt};
        const auto trace_04_ = ::hglrt::testing::Dense<::hgraph::Int>{1, ::std::nullopt, ::std::nullopt, ::std::nullopt};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const auto argument_06_ = input_01_;
        const auto argument_07_ = input_03_;
        const auto argument_08_ = input_05_;
        const auto port_09_ = ::hgl::demo_hgl::references_hgl::m_::w_::holds_withdrawn_hgl(wiring_, argument_06_, argument_07_, argument_08_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_09_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::hgraph::Bool>{::std::nullopt, true, ::std::nullopt, false};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
}

void a_lifted_call_of_an_empty_reference_is_silent_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{::std::nullopt, true, ::std::nullopt, true, ::std::nullopt};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, ::std::nullopt, false, ::std::nullopt, ::std::nullopt};
        const auto trace_04_ = ::hglrt::testing::Dense<::hgraph::Int>{1, ::std::nullopt, ::std::nullopt, ::std::nullopt, 5};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const auto argument_06_ = input_01_;
        const auto argument_07_ = input_03_;
        const auto argument_08_ = input_05_;
        const auto port_09_ = ::hgl::demo_hgl::references_hgl::m_::w_::handed_doubled_hgl(wiring_, argument_06_, argument_07_, argument_08_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_09_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 2, ::std::nullopt, ::std::nullopt, ::std::nullopt};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
}

void a_branch_given_an_empty_reference_is_silent_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_013_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, ::std::nullopt, ::std::nullopt, ::std::nullopt, ::std::nullopt};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Bool>{::std::nullopt, true, ::std::nullopt, true, ::std::nullopt};
        const auto trace_04_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, ::std::nullopt, false, ::std::nullopt, ::std::nullopt};
        const auto trace_06_ = ::hglrt::testing::Dense<::hgraph::Int>{1, ::std::nullopt, ::std::nullopt, ::std::nullopt, 5};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_07_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_06_, start_));
        const auto argument_08_ = input_01_;
        const auto argument_09_ = input_03_;
        const auto argument_010_ = input_05_;
        const auto argument_011_ = input_07_;
        const auto port_012_ = ::hgl::demo_hgl::references_hgl::m_::w_::handed_or_low_hgl(wiring_, argument_08_, argument_09_, argument_010_, argument_011_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_012_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_014_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 1, ::std::nullopt, ::std::nullopt, ::std::nullopt};
        ::hglrt::testing::expect_same(left_013_, right_014_);
    }();
}

}  // namespace hgl::demo_hgl::references_hgl::m_::t_

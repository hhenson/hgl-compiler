// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-timing.h"
#include "mod-core.h"

namespace hgl::demo_hgl::timing_hgl::m_
{

namespace n_::ticker_hgl
{
// ticker(const every: duration, const times: i64) -> i64 (node), module demo.timing, line 10
struct impl_
{
    static constexpr auto name = "demo.timing::ticker";

    // The node's `state` and `cache` (TIME-6).
    struct state_type_
    {
        ::hgraph::Int count_hgl{};
    };

    static void start([[maybe_unused]] ::hgraph::Scalar<"every", ::hgraph::TimeDelta> every_hgl, [[maybe_unused]] ::hgraph::Scalar<"times", ::hgraph::Int> times_hgl, [[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::NodeScheduler capability_03_)
    {
        state_.set(state_type_{});
        state_type_& kept_ = state_.modify();
        [[maybe_unused]] auto& count_hgl = kept_.count_hgl;
        [[maybe_unused]] const ::hglrt::Scheduler scheduler_hgl{capability_03_, ::hglrt::Hook::start};
        count_hgl = 0;
        ::hglrt::schedule_Scheduler_duration_str__bool(scheduler_hgl, every_hgl.value(), ::hgraph::Str{"tick"}, false);
    }

    static void eval([[maybe_unused]] ::hgraph::Scalar<"every", ::hgraph::TimeDelta> every_hgl, [[maybe_unused]] ::hgraph::Scalar<"times", ::hgraph::Int> times_hgl, [[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_, [[maybe_unused]] ::hgraph::NodeScheduler capability_03_)
    {
        state_type_& kept_ = state_.modify();
        [[maybe_unused]] auto& count_hgl = kept_.count_hgl;
        [[maybe_unused]] const ::hglrt::Scheduler scheduler_hgl{capability_03_, ::hglrt::Hook::evaluation};
        // TIME-9: what woke the node, read as it is entered.
        [[maybe_unused]] const bool input_woke_ = false;
        [[maybe_unused]] const bool timer_woke_ = scheduler_hgl.is_scheduled_now();
        // when, line 14 (TIME-3)
        if (timer_woke_)
        {
            count_hgl = ::hglrt::add__i64_i64(count_hgl, 1);
            if (::hgl::core_hgl::m_::c_::i_::lt_1_1T_1T_1hgl_d111_::of_i64_hgl(count_hgl, times_hgl.value()))
            {
                ::hglrt::schedule_Scheduler_duration_str__bool(scheduler_hgl, every_hgl.value(), ::hgraph::Str{"tick"}, false);
            }
            out_.set(count_hgl);
            return;
        }
    }
};
}  // namespace n_::ticker_hgl
}  // namespace hgl::demo_hgl::timing_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::timing_hgl::m_::n_::ticker_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::timing_hgl::m_::n_::ticker_hgl::impl_::state_type_>("hgl:demo.timing::ticker.state");
    }
};

namespace hgl::demo_hgl::timing_hgl::m_
{
namespace w_
{
// ticker(const every: duration, const times: i64) -> i64 (node), module demo.timing, line 10
::hgraph::Port<::hgraph::TS<::hgraph::Int>> ticker_hgl(::hgraph::Wiring& wiring_, ::hgraph::TimeDelta every_hgl, ::hgraph::Int times_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::timing_hgl::m_::n_::ticker_hgl::impl_>(wiring_, every_hgl, times_hgl);
}
}  // namespace w_

namespace n_::cause_of_wake_hgl
{
// cause_of_wake(value: i64) -> str (node), module demo.timing, line 23
struct impl_
{
    static constexpr auto name = "demo.timing::cause_of_wake";

    // The node's `state` and `cache` (TIME-6).
    struct state_type_
    {
        // The cycle the node started in (CTRL-2).
        ::hgraph::DateTime start_time_{};
        // TIME-3, END-4: what is kept of each input as an evaluation ends.
        ::hglrt::InputRecord input_valid_0_{};
    };

    static void start([[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::DateTime start_now_, [[maybe_unused]] ::hgraph::NodeScheduler capability_01_)
    {
        state_.set(state_type_{});
        state_.modify().start_time_ = start_now_;
        [[maybe_unused]] const ::hglrt::Scheduler scheduler_hgl{capability_01_, ::hglrt::Hook::start};
        ::hglrt::schedule_Scheduler_duration_str__bool(scheduler_hgl, ::hgraph::TimeDelta{2}, ::hgraph::Str{"with input"}, false);
        ::hglrt::schedule_Scheduler_duration_str__bool(scheduler_hgl, ::hgraph::TimeDelta{4}, ::hgraph::Str{"alone"}, false);
    }

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputValidity::Unchecked> value_hgl, [[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_, [[maybe_unused]] ::hgraph::NodeScheduler capability_01_)
    {
        [[maybe_unused]] const ::hglrt::LossWatch input_loss_0_{value_hgl, state_.modify().input_valid_0_, state_.ref().start_time_};
        [[maybe_unused]] const ::hglrt::Scheduler scheduler_hgl{capability_01_, ::hglrt::Hook::evaluation};
        // TIME-9: what woke the node, read as it is entered.
        [[maybe_unused]] const bool input_woke_ = (::hglrt::fn_is_active(value_hgl) && ::hglrt::ticked(value_hgl, input_loss_0_));
        [[maybe_unused]] const bool timer_woke_ = scheduler_hgl.is_scheduled_now();
        if (!(timer_woke_ || (::hglrt::fn_is_active(value_hgl) && ::hglrt::ticked(value_hgl, input_loss_0_)))) return;
        // when, line 29 (TIME-3)
        if (timer_woke_)
        {
            if (::hglrt::fn_modified(value_hgl))
            {
                out_.set(::hgraph::Str{"input and scheduler"});
                return;
            }
            out_.set(::hgraph::Str{"scheduler"});
            return;
        }
        // when, line 33 (TIME-3)
        if (input_woke_ && ::hglrt::fn_valid(value_hgl) && ::hglrt::fn_modified(value_hgl))
        {
            out_.set(::hgraph::Str{"input"});
            return;
        }
    }
};
}  // namespace n_::cause_of_wake_hgl
}  // namespace hgl::demo_hgl::timing_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::timing_hgl::m_::n_::cause_of_wake_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::timing_hgl::m_::n_::cause_of_wake_hgl::impl_::state_type_>("hgl:demo.timing::cause_of_wake.state");
    }
};

namespace hgl::demo_hgl::timing_hgl::m_
{
namespace w_
{
// cause_of_wake(value: i64) -> str (node), module demo.timing, line 23
::hgraph::Port<::hgraph::TS<::hgraph::Str>> cause_of_wake_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::timing_hgl::m_::n_::cause_of_wake_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::empty_selected_hgl
{
// empty_selected(value: i64) -> bool (node), module demo.timing, line 37
struct impl_
{
    static constexpr auto name = "demo.timing::empty_selected";

    static void start([[maybe_unused]] ::hgraph::NodeScheduler capability_01_)
    {
        [[maybe_unused]] const ::hglrt::Scheduler scheduler_hgl{capability_01_, ::hglrt::Hook::start};
        ::hglrt::schedule_Scheduler_duration_str__bool(scheduler_hgl, ::hgraph::TimeDelta{2}, ::std::nullopt, false);
    }

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> value_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_, [[maybe_unused]] ::hgraph::NodeScheduler capability_01_)
    {
        [[maybe_unused]] const ::hglrt::Scheduler scheduler_hgl{capability_01_, ::hglrt::Hook::evaluation};
        // TIME-9: what woke the node, read as it is entered.
        [[maybe_unused]] const bool input_woke_ = (::hglrt::fn_is_active(value_hgl) && ::hglrt::ticked(value_hgl));
        [[maybe_unused]] const bool timer_woke_ = scheduler_hgl.is_scheduled_now();
        // when, line 40 (TIME-3)
        if (timer_woke_)
        {
            out_.set(true);
            return;
        }
    }
};
}  // namespace n_::empty_selected_hgl
namespace w_
{
// empty_selected(value: i64) -> bool (node), module demo.timing, line 37
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> empty_selected_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::timing_hgl::m_::n_::empty_selected_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::empty_elsewhere_hgl
{
// empty_elsewhere(value: i64) -> bool (node), module demo.timing, line 44
struct impl_
{
    static constexpr auto name = "demo.timing::empty_elsewhere";

    // The node's `state` and `cache` (TIME-6).
    struct state_type_
    {
        // The cycle the node started in (CTRL-2).
        ::hgraph::DateTime start_time_{};
        // TIME-3, END-4: what is kept of each input as an evaluation ends.
        ::hglrt::InputRecord input_valid_0_{};
    };

    static void start([[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::DateTime start_now_, [[maybe_unused]] ::hgraph::NodeScheduler capability_01_)
    {
        state_.set(state_type_{});
        state_.modify().start_time_ = start_now_;
        [[maybe_unused]] const ::hglrt::Scheduler scheduler_hgl{capability_01_, ::hglrt::Hook::start};
        ::hglrt::schedule_Scheduler_duration_str__bool(scheduler_hgl, ::hgraph::TimeDelta{2}, ::hgraph::Str{"with input"}, false);
        ::hglrt::schedule_Scheduler_duration_str__bool(scheduler_hgl, ::hgraph::TimeDelta{4}, ::hgraph::Str{"alone"}, false);
    }

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputValidity::Unchecked> value_hgl, [[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_, [[maybe_unused]] ::hgraph::NodeScheduler capability_01_)
    {
        [[maybe_unused]] const ::hglrt::LossWatch input_loss_0_{value_hgl, state_.modify().input_valid_0_, state_.ref().start_time_};
        [[maybe_unused]] const ::hglrt::Scheduler scheduler_hgl{capability_01_, ::hglrt::Hook::evaluation};
        // TIME-9: what woke the node, read as it is entered.
        [[maybe_unused]] const bool input_woke_ = (::hglrt::fn_is_active(value_hgl) && ::hglrt::ticked(value_hgl, input_loss_0_));
        [[maybe_unused]] const bool timer_woke_ = scheduler_hgl.is_scheduled_now();
        if (!(timer_woke_ || (::hglrt::fn_is_active(value_hgl) && ::hglrt::ticked(value_hgl, input_loss_0_)))) return;
        // when, line 50 (TIME-3)
        if (timer_woke_)
        {
            out_.set(!(::hglrt::fn_modified(value_hgl)));
            return;
        }
    }
};
}  // namespace n_::empty_elsewhere_hgl
}  // namespace hgl::demo_hgl::timing_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::timing_hgl::m_::n_::empty_elsewhere_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::timing_hgl::m_::n_::empty_elsewhere_hgl::impl_::state_type_>("hgl:demo.timing::empty_elsewhere.state");
    }
};

namespace hgl::demo_hgl::timing_hgl::m_
{
namespace w_
{
// empty_elsewhere(value: i64) -> bool (node), module demo.timing, line 44
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> empty_elsewhere_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::timing_hgl::m_::n_::empty_elsewhere_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::scheduled_on_input_hgl
{
// scheduled_on_input(value: i64) -> bool (node), module demo.timing, line 54
struct impl_
{
    static constexpr auto name = "demo.timing::scheduled_on_input";

    static void start([[maybe_unused]] ::hgraph::NodeScheduler capability_01_)
    {
        [[maybe_unused]] const ::hglrt::Scheduler scheduler_hgl{capability_01_, ::hglrt::Hook::start};
        ::hglrt::schedule_Scheduler_duration_str__bool(scheduler_hgl, ::hgraph::TimeDelta{2}, ::std::nullopt, false);
    }

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_, [[maybe_unused]] ::hgraph::NodeScheduler capability_01_)
    {
        [[maybe_unused]] const ::hglrt::Scheduler scheduler_hgl{capability_01_, ::hglrt::Hook::evaluation};
        // TIME-9: what woke the node, read as it is entered.
        [[maybe_unused]] const bool input_woke_ = (::hglrt::fn_is_active(value_hgl) && ::hglrt::ticked(value_hgl));
        [[maybe_unused]] const bool timer_woke_ = scheduler_hgl.is_scheduled_now();
        // when, line 57 (TIME-3)
        if (input_woke_)
        {
            out_.set(timer_woke_);
            return;
        }
    }
};
}  // namespace n_::scheduled_on_input_hgl
namespace w_
{
// scheduled_on_input(value: i64) -> bool (node), module demo.timing, line 54
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> scheduled_on_input_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::timing_hgl::m_::n_::scheduled_on_input_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::pending_hgl
{
// pending() -> bool (node), module demo.timing, line 62
struct impl_
{
    static constexpr auto name = "demo.timing::pending";

    static void start([[maybe_unused]] ::hgraph::NodeScheduler capability_00_)
    {
        [[maybe_unused]] const ::hglrt::Scheduler scheduler_hgl{capability_00_, ::hglrt::Hook::start};
        ::hglrt::schedule_Scheduler_duration_str__bool(scheduler_hgl, ::hgraph::TimeDelta{1}, ::std::nullopt, false);
        ::hglrt::schedule_Scheduler_duration_str__bool(scheduler_hgl, ::hgraph::TimeDelta{3}, ::std::nullopt, false);
    }

    static void eval([[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_, [[maybe_unused]] ::hgraph::NodeScheduler capability_00_)
    {
        [[maybe_unused]] const ::hglrt::Scheduler scheduler_hgl{capability_00_, ::hglrt::Hook::evaluation};
        // TIME-9: what woke the node, read as it is entered.
        [[maybe_unused]] const bool input_woke_ = false;
        [[maybe_unused]] const bool timer_woke_ = scheduler_hgl.is_scheduled_now();
        // when, line 68 (TIME-3)
        if (timer_woke_)
        {
            out_.set((scheduler_hgl).is_scheduled());
            return;
        }
    }
};
}  // namespace n_::pending_hgl
namespace w_
{
// pending() -> bool (node), module demo.timing, line 62
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> pending_hgl(::hgraph::Wiring& wiring_)
{
    return ::hgraph::wire<::hgl::demo_hgl::timing_hgl::m_::n_::pending_hgl::impl_>(wiring_);
}
}  // namespace w_

namespace n_::cancel_next_hgl
{
// cancel_next() -> bool (node), module demo.timing, line 72
struct impl_
{
    static constexpr auto name = "demo.timing::cancel_next";

    // The node's `state` and `cache` (TIME-6).
    struct state_type_
    {
        ::hgraph::Int woken_hgl{};
    };

    static void start([[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::NodeScheduler capability_01_)
    {
        state_.set(state_type_{});
        state_type_& kept_ = state_.modify();
        [[maybe_unused]] auto& woken_hgl = kept_.woken_hgl;
        [[maybe_unused]] const ::hglrt::Scheduler scheduler_hgl{capability_01_, ::hglrt::Hook::start};
        woken_hgl = 0;
        ::hglrt::schedule_Scheduler_duration_str__bool(scheduler_hgl, ::hgraph::TimeDelta{1}, ::std::nullopt, false);
        ::hglrt::schedule_Scheduler_duration_str__bool(scheduler_hgl, ::hgraph::TimeDelta{3}, ::std::nullopt, false);
        ::hglrt::schedule_Scheduler_duration_str__bool(scheduler_hgl, ::hgraph::TimeDelta{5}, ::std::nullopt, false);
    }

    static void eval([[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_, [[maybe_unused]] ::hgraph::NodeScheduler capability_01_)
    {
        state_type_& kept_ = state_.modify();
        [[maybe_unused]] auto& woken_hgl = kept_.woken_hgl;
        [[maybe_unused]] const ::hglrt::Scheduler scheduler_hgl{capability_01_, ::hglrt::Hook::evaluation};
        // TIME-9: what woke the node, read as it is entered.
        [[maybe_unused]] const bool input_woke_ = false;
        [[maybe_unused]] const bool timer_woke_ = scheduler_hgl.is_scheduled_now();
        // when, line 80 (TIME-3)
        if (timer_woke_)
        {
            woken_hgl = ::hglrt::add__i64_i64(woken_hgl, 1);
            if (::hglrt::eq__i64_i64_f64_f64(woken_hgl, 1, 0.0, 0.0))
            {
                ::hglrt::fn_un_schedule(scheduler_hgl, ::std::nullopt);
            }
            out_.set((scheduler_hgl).is_scheduled_now());
            return;
        }
    }
};
}  // namespace n_::cancel_next_hgl
}  // namespace hgl::demo_hgl::timing_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::timing_hgl::m_::n_::cancel_next_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::timing_hgl::m_::n_::cancel_next_hgl::impl_::state_type_>("hgl:demo.timing::cancel_next.state");
    }
};

namespace hgl::demo_hgl::timing_hgl::m_
{
namespace w_
{
// cancel_next() -> bool (node), module demo.timing, line 72
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> cancel_next_hgl(::hgraph::Wiring& wiring_)
{
    return ::hgraph::wire<::hgl::demo_hgl::timing_hgl::m_::n_::cancel_next_hgl::impl_>(wiring_);
}
}  // namespace w_

namespace n_::wake_in_the_past_hgl
{
// wake_in_the_past(value: i64) -> str (node), module demo.timing, line 88
struct impl_
{
    static constexpr auto name = "demo.timing::wake_in_the_past";

    // The node's `state` and `cache` (TIME-6).
    struct state_type_
    {
        // The cycle the node started in (CTRL-2).
        ::hgraph::DateTime start_time_{};
        ::hglrt::DroppedWakes dropped_wakes_{};
        // TIME-3, END-4: what is kept of each input as an evaluation ends.
        ::hglrt::InputRecord input_valid_0_{};
    };

    static void start([[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::DateTime start_now_)
    {
        state_.set(state_type_{});
        state_.modify().start_time_ = start_now_;
    }

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputValidity::Unchecked> value_hgl, [[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_, [[maybe_unused]] ::hgraph::NodeScheduler capability_01_, [[maybe_unused]] ::hgraph::NodeView wake_node_)
    {
        [[maybe_unused]] const ::hglrt::LossWatch input_loss_0_{value_hgl, state_.modify().input_valid_0_, state_.ref().start_time_};
        [[maybe_unused]] const ::hglrt::Scheduler scheduler_hgl{capability_01_, ::hglrt::Hook::evaluation, ::hglrt::DroppedWakeLog::bind<state_type_, &state_type_::dropped_wakes_>(wake_node_)};
        // TIME-9: what woke the node, read as it is entered.
        [[maybe_unused]] const bool input_woke_ = (::hglrt::fn_is_active(value_hgl) && ::hglrt::ticked(value_hgl, input_loss_0_));
        [[maybe_unused]] const bool timer_woke_ = scheduler_hgl.is_scheduled_now();
        if (!(timer_woke_ || (::hglrt::fn_is_active(value_hgl) && ::hglrt::ticked(value_hgl, input_loss_0_)))) return;
        // when, line 90 (TIME-3)
        if (timer_woke_)
        {
            out_.set(::hgraph::Str{"woken"});
            return;
        }
        // when, line 91 (TIME-3)
        if (input_woke_ && ::hglrt::fn_valid(value_hgl) && ::hglrt::fn_modified(value_hgl))
        {
            ::hglrt::schedule_Scheduler_datetime_str__bool(scheduler_hgl, ::hgl::core_hgl::m_::never_hgl(), ::std::nullopt, false);
            out_.set(::hgraph::Str{"asked"});
            return;
        }
    }

    static void stop([[maybe_unused]] ::hgraph::NodeView wake_node_)
    {
        ::hglrt::DroppedWakeLog::bind<state_type_, &state_type_::dropped_wakes_>(wake_node_).finish();
    }
};
}  // namespace n_::wake_in_the_past_hgl
}  // namespace hgl::demo_hgl::timing_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::timing_hgl::m_::n_::wake_in_the_past_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::timing_hgl::m_::n_::wake_in_the_past_hgl::impl_::state_type_>("hgl:demo.timing::wake_in_the_past.state");
    }
};

namespace hgl::demo_hgl::timing_hgl::m_
{
namespace w_
{
// wake_in_the_past(value: i64) -> str (node), module demo.timing, line 88
::hgraph::Port<::hgraph::TS<::hgraph::Str>> wake_in_the_past_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::timing_hgl::m_::n_::wake_in_the_past_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::wake_after_hgl
{
// wake_after(delay: duration) -> bool (node), module demo.timing, line 99
struct impl_
{
    static constexpr auto name = "demo.timing::wake_after";

    static void eval([[maybe_unused]] ::hgraph::In<"delay", ::hgraph::TS<::hgraph::TimeDelta>> delay_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_, [[maybe_unused]] ::hgraph::NodeScheduler capability_01_)
    {
        [[maybe_unused]] const ::hglrt::Scheduler scheduler_hgl{capability_01_, ::hglrt::Hook::evaluation};
        // TIME-9: what woke the node, read as it is entered.
        [[maybe_unused]] const bool input_woke_ = (::hglrt::fn_is_active(delay_hgl) && ::hglrt::ticked(delay_hgl));
        [[maybe_unused]] const bool timer_woke_ = scheduler_hgl.is_scheduled_now();
        // when, line 101 (TIME-3)
        if (input_woke_ && ::hglrt::fn_modified(delay_hgl))
        {
            ::hglrt::schedule_Scheduler_duration_str__bool(scheduler_hgl, ::hglrt::checked_value(delay_hgl), ::std::nullopt, false);
            out_.set(true);
            return;
        }
    }
};
}  // namespace n_::wake_after_hgl
namespace w_
{
// wake_after(delay: duration) -> bool (node), module demo.timing, line 99
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> wake_after_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::TimeDelta>> delay_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::timing_hgl::m_::n_::wake_after_hgl::impl_>(wiring_, delay_hgl);
}
}  // namespace w_

namespace n_::alarm_or_input_hgl
{
// alarm_or_input(value: i64) -> str (node), module demo.timing, line 108
struct impl_
{
    static constexpr auto name = "demo.timing::alarm_or_input";

    // The node's `state` and `cache` (TIME-6).
    struct state_type_
    {
        // The cycle the node started in (CTRL-2).
        ::hgraph::DateTime start_time_{};
        // TIME-3, END-4: what is kept of each input as an evaluation ends.
        ::hglrt::InputRecord input_valid_0_{};
    };

    static void start([[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::DateTime start_now_, [[maybe_unused]] ::hgraph::NodeScheduler capability_01_)
    {
        state_.set(state_type_{});
        state_.modify().start_time_ = start_now_;
        [[maybe_unused]] const ::hglrt::Alarm alarm_hgl{capability_01_, ::hglrt::Hook::start};
        ::hglrt::schedule_Alarm_duration(alarm_hgl, ::hgraph::TimeDelta{2});
    }

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputValidity::Unchecked> value_hgl, [[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_, [[maybe_unused]] ::hgraph::NodeScheduler capability_01_)
    {
        [[maybe_unused]] const ::hglrt::LossWatch input_loss_0_{value_hgl, state_.modify().input_valid_0_, state_.ref().start_time_};
        [[maybe_unused]] const ::hglrt::Alarm alarm_hgl{capability_01_, ::hglrt::Hook::evaluation};
        // TIME-9: what woke the node, read as it is entered.
        [[maybe_unused]] const bool input_woke_ = (::hglrt::fn_is_active(value_hgl) && ::hglrt::ticked(value_hgl, input_loss_0_));
        [[maybe_unused]] const bool timer_woke_ = alarm_hgl.was_due() && !input_woke_;
        if (!(timer_woke_ || (::hglrt::fn_is_active(value_hgl) && ::hglrt::ticked(value_hgl, input_loss_0_)))) return;
        // when, line 111 (TIME-3)
        if (timer_woke_)
        {
            out_.set(::hgraph::Str{"alarm"});
            return;
        }
        // when, line 112 (TIME-3)
        if (input_woke_ && ::hglrt::fn_valid(value_hgl) && ::hglrt::fn_modified(value_hgl))
        {
            out_.set(::hgraph::Str{"input"});
            return;
        }
    }
};
}  // namespace n_::alarm_or_input_hgl
}  // namespace hgl::demo_hgl::timing_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::timing_hgl::m_::n_::alarm_or_input_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::timing_hgl::m_::n_::alarm_or_input_hgl::impl_::state_type_>("hgl:demo.timing::alarm_or_input.state");
    }
};

namespace hgl::demo_hgl::timing_hgl::m_
{
namespace w_
{
// alarm_or_input(value: i64) -> str (node), module demo.timing, line 108
::hgraph::Port<::hgraph::TS<::hgraph::Str>> alarm_or_input_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::timing_hgl::m_::n_::alarm_or_input_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::alarmed_hgl
{
// alarmed() -> i64 (node), module demo.timing, line 117
struct impl_
{
    static constexpr auto name = "demo.timing::alarmed";

    // The node's `state` and `cache` (TIME-6).
    struct state_type_
    {
        ::hgraph::Int count_hgl{};
    };

    static void start([[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::NodeScheduler capability_01_)
    {
        state_.set(state_type_{});
        state_type_& kept_ = state_.modify();
        [[maybe_unused]] auto& count_hgl = kept_.count_hgl;
        [[maybe_unused]] const ::hglrt::Alarm alarm_hgl{capability_01_, ::hglrt::Hook::start};
        count_hgl = 0;
        ::hglrt::schedule_Alarm_duration(alarm_hgl, ::hgraph::TimeDelta{1});
    }

    static void eval([[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_, [[maybe_unused]] ::hgraph::NodeScheduler capability_01_)
    {
        state_type_& kept_ = state_.modify();
        [[maybe_unused]] auto& count_hgl = kept_.count_hgl;
        [[maybe_unused]] const ::hglrt::Alarm alarm_hgl{capability_01_, ::hglrt::Hook::evaluation};
        // TIME-9: what woke the node, read as it is entered.
        [[maybe_unused]] const bool input_woke_ = false;
        [[maybe_unused]] const bool timer_woke_ = alarm_hgl.was_due() && !input_woke_;
        // when, line 121 (TIME-3)
        if (timer_woke_)
        {
            count_hgl = ::hglrt::add__i64_i64(count_hgl, 1);
            if (::hgl::core_hgl::m_::c_::i_::lt_1_1T_1T_1hgl_d111_::of_i64_hgl(count_hgl, 3))
            {
                ::hglrt::schedule_Alarm_duration(alarm_hgl, ::hgraph::TimeDelta{2});
            }
            out_.set(count_hgl);
            return;
        }
    }
};
}  // namespace n_::alarmed_hgl
}  // namespace hgl::demo_hgl::timing_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::timing_hgl::m_::n_::alarmed_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::timing_hgl::m_::n_::alarmed_hgl::impl_::state_type_>("hgl:demo.timing::alarmed.state");
    }
};

namespace hgl::demo_hgl::timing_hgl::m_
{
namespace w_
{
// alarmed() -> i64 (node), module demo.timing, line 117
::hgraph::Port<::hgraph::TS<::hgraph::Int>> alarmed_hgl(::hgraph::Wiring& wiring_)
{
    return ::hgraph::wire<::hgl::demo_hgl::timing_hgl::m_::n_::alarmed_hgl::impl_>(wiring_);
}
}  // namespace w_

namespace n_::alarm_asked_in_start_hgl
{
// alarm_asked_in_start(value: i64) -> str (node), module demo.timing, line 131
struct impl_
{
    static constexpr auto name = "demo.timing::alarm_asked_in_start";

    // The node's `state` and `cache` (TIME-6).
    struct state_type_
    {
        // The cycle the node started in (CTRL-2).
        ::hgraph::DateTime start_time_{};
        // TIME-3, END-4: what is kept of each input as an evaluation ends.
        ::hglrt::InputRecord input_valid_0_{};
    };

    static void start([[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::DateTime start_now_, [[maybe_unused]] ::hgraph::NodeScheduler capability_01_)
    {
        state_.set(state_type_{});
        state_.modify().start_time_ = start_now_;
        [[maybe_unused]] const ::hglrt::Alarm alarm_hgl{capability_01_, ::hglrt::Hook::start};
        ::hglrt::schedule_Alarm_duration(alarm_hgl, ::hgraph::TimeDelta{3});
    }

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputValidity::Unchecked> value_hgl, [[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_, [[maybe_unused]] ::hgraph::NodeScheduler capability_01_)
    {
        [[maybe_unused]] const ::hglrt::LossWatch input_loss_0_{value_hgl, state_.modify().input_valid_0_, state_.ref().start_time_};
        [[maybe_unused]] const ::hglrt::Alarm alarm_hgl{capability_01_, ::hglrt::Hook::evaluation};
        // TIME-9: what woke the node, read as it is entered.
        [[maybe_unused]] const bool input_woke_ = (::hglrt::fn_is_active(value_hgl) && ::hglrt::ticked(value_hgl, input_loss_0_));
        [[maybe_unused]] const bool timer_woke_ = alarm_hgl.was_due() && !input_woke_;
        if (!(timer_woke_ || (::hglrt::fn_is_active(value_hgl) && ::hglrt::ticked(value_hgl, input_loss_0_)))) return;
        // when, line 134 (TIME-3)
        if (timer_woke_)
        {
            out_.set(::hgraph::Str{"woke"});
            return;
        }
        // when, line 135 (TIME-3)
        if (input_woke_ && ::hglrt::fn_valid(value_hgl) && ::hglrt::fn_modified(value_hgl))
        {
            out_.set(::hgraph::Str{"input"});
            return;
        }
    }
};
}  // namespace n_::alarm_asked_in_start_hgl
}  // namespace hgl::demo_hgl::timing_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::timing_hgl::m_::n_::alarm_asked_in_start_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::timing_hgl::m_::n_::alarm_asked_in_start_hgl::impl_::state_type_>("hgl:demo.timing::alarm_asked_in_start.state");
    }
};

namespace hgl::demo_hgl::timing_hgl::m_
{
namespace w_
{
// alarm_asked_in_start(value: i64) -> str (node), module demo.timing, line 131
::hgraph::Port<::hgraph::TS<::hgraph::Str>> alarm_asked_in_start_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::timing_hgl::m_::n_::alarm_asked_in_start_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::alarm_asked_once_hgl
{
// alarm_asked_once(value: i64) -> str (node), module demo.timing, line 138
struct impl_
{
    static constexpr auto name = "demo.timing::alarm_asked_once";

    // The node's `state` and `cache` (TIME-6).
    struct state_type_
    {
        ::hgraph::Bool asked_hgl{};
        // The cycle the node started in (CTRL-2).
        ::hgraph::DateTime start_time_{};
        // TIME-3, END-4: what is kept of each input as an evaluation ends.
        ::hglrt::InputRecord input_valid_0_{};
    };

    static void start([[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::DateTime start_now_)
    {
        state_.set(state_type_{});
        state_type_& kept_ = state_.modify();
        [[maybe_unused]] auto& asked_hgl = kept_.asked_hgl;
        kept_.start_time_ = start_now_;
        asked_hgl = false;
    }

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputValidity::Unchecked> value_hgl, [[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_, [[maybe_unused]] ::hgraph::NodeScheduler capability_02_)
    {
        [[maybe_unused]] const ::hglrt::LossWatch input_loss_0_{value_hgl, state_.modify().input_valid_0_, state_.ref().start_time_};
        state_type_& kept_ = state_.modify();
        [[maybe_unused]] auto& asked_hgl = kept_.asked_hgl;
        [[maybe_unused]] const ::hglrt::Alarm alarm_hgl{capability_02_, ::hglrt::Hook::evaluation};
        // TIME-9: what woke the node, read as it is entered.
        [[maybe_unused]] const bool input_woke_ = (::hglrt::fn_is_active(value_hgl) && ::hglrt::ticked(value_hgl, input_loss_0_));
        [[maybe_unused]] const bool timer_woke_ = alarm_hgl.was_due() && !input_woke_;
        if (!(timer_woke_ || (::hglrt::fn_is_active(value_hgl) && ::hglrt::ticked(value_hgl, input_loss_0_)))) return;
        // when, line 141 (TIME-3)
        if (timer_woke_)
        {
            out_.set(::hgraph::Str{"woke"});
            return;
        }
        // when, line 142 (TIME-3)
        if (input_woke_ && ::hglrt::fn_valid(value_hgl) && ::hglrt::fn_modified(value_hgl))
        {
            if ((!asked_hgl))
            {
                ::hglrt::schedule_Alarm_duration(alarm_hgl, ::hgraph::TimeDelta{3});
                asked_hgl = true;
            }
            out_.set(::hgraph::Str{"input"});
            return;
        }
    }
};
}  // namespace n_::alarm_asked_once_hgl
}  // namespace hgl::demo_hgl::timing_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::timing_hgl::m_::n_::alarm_asked_once_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::timing_hgl::m_::n_::alarm_asked_once_hgl::impl_::state_type_>("hgl:demo.timing::alarm_asked_once.state");
    }
};

namespace hgl::demo_hgl::timing_hgl::m_
{
namespace w_
{
// alarm_asked_once(value: i64) -> str (node), module demo.timing, line 138
::hgraph::Port<::hgraph::TS<::hgraph::Str>> alarm_asked_once_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::timing_hgl::m_::n_::alarm_asked_once_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::alarm_asked_on_each_hgl
{
// alarm_asked_on_each(value: i64) -> str (node), module demo.timing, line 151
struct impl_
{
    static constexpr auto name = "demo.timing::alarm_asked_on_each";

    // The node's `state` and `cache` (TIME-6).
    struct state_type_
    {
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

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputValidity::Unchecked> value_hgl, [[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_, [[maybe_unused]] ::hgraph::NodeScheduler capability_01_)
    {
        [[maybe_unused]] const ::hglrt::LossWatch input_loss_0_{value_hgl, state_.modify().input_valid_0_, state_.ref().start_time_};
        [[maybe_unused]] const ::hglrt::Alarm alarm_hgl{capability_01_, ::hglrt::Hook::evaluation};
        // TIME-9: what woke the node, read as it is entered.
        [[maybe_unused]] const bool input_woke_ = (::hglrt::fn_is_active(value_hgl) && ::hglrt::ticked(value_hgl, input_loss_0_));
        [[maybe_unused]] const bool timer_woke_ = alarm_hgl.was_due() && !input_woke_;
        if (!(timer_woke_ || (::hglrt::fn_is_active(value_hgl) && ::hglrt::ticked(value_hgl, input_loss_0_)))) return;
        // when, line 153 (TIME-3)
        if (timer_woke_)
        {
            out_.set(::hgraph::Str{"woke"});
            return;
        }
        // when, line 154 (TIME-3)
        if (input_woke_ && ::hglrt::fn_valid(value_hgl) && ::hglrt::fn_modified(value_hgl))
        {
            ::hglrt::schedule_Alarm_duration(alarm_hgl, ::hgraph::TimeDelta{3});
            out_.set(::hgraph::Str{"input"});
            return;
        }
    }
};
}  // namespace n_::alarm_asked_on_each_hgl
}  // namespace hgl::demo_hgl::timing_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::timing_hgl::m_::n_::alarm_asked_on_each_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::timing_hgl::m_::n_::alarm_asked_on_each_hgl::impl_::state_type_>("hgl:demo.timing::alarm_asked_on_each.state");
    }
};

namespace hgl::demo_hgl::timing_hgl::m_
{
namespace w_
{
// alarm_asked_on_each(value: i64) -> str (node), module demo.timing, line 151
::hgraph::Port<::hgraph::TS<::hgraph::Str>> alarm_asked_on_each_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::timing_hgl::m_::n_::alarm_asked_on_each_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::alarm_beside_a_passive_input_hgl
{
// alarm_beside_a_passive_input(value: i64) -> i64 (node), module demo.timing, line 161
struct impl_
{
    static constexpr auto name = "demo.timing::alarm_beside_a_passive_input";

    // The node's `state` and `cache` (TIME-6).
    struct state_type_
    {
        ::hgraph::Int woken_hgl{};
    };

    static void start([[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::NodeScheduler capability_02_)
    {
        state_.set(state_type_{});
        state_type_& kept_ = state_.modify();
        [[maybe_unused]] auto& woken_hgl = kept_.woken_hgl;
        [[maybe_unused]] const ::hglrt::Alarm alarm_hgl{capability_02_, ::hglrt::Hook::start};
        woken_hgl = 0;
        ::hglrt::schedule_Alarm_duration(alarm_hgl, ::hgraph::TimeDelta{3});
    }

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> value_hgl, [[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_, [[maybe_unused]] ::hgraph::NodeScheduler capability_02_)
    {
        state_type_& kept_ = state_.modify();
        [[maybe_unused]] auto& woken_hgl = kept_.woken_hgl;
        [[maybe_unused]] const ::hglrt::Alarm alarm_hgl{capability_02_, ::hglrt::Hook::evaluation};
        // TIME-9: what woke the node, read as it is entered.
        [[maybe_unused]] const bool input_woke_ = (::hglrt::fn_is_active(value_hgl) && ::hglrt::ticked(value_hgl));
        [[maybe_unused]] const bool timer_woke_ = alarm_hgl.was_due() && !input_woke_;
        // when, line 165 (TIME-3)
        if (timer_woke_)
        {
            woken_hgl = ::hglrt::add__i64_i64(woken_hgl, 1);
            out_.set(woken_hgl);
            return;
        }
    }
};
}  // namespace n_::alarm_beside_a_passive_input_hgl
}  // namespace hgl::demo_hgl::timing_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::timing_hgl::m_::n_::alarm_beside_a_passive_input_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::timing_hgl::m_::n_::alarm_beside_a_passive_input_hgl::impl_::state_type_>("hgl:demo.timing::alarm_beside_a_passive_input.state");
    }
};

namespace hgl::demo_hgl::timing_hgl::m_
{
namespace w_
{
// alarm_beside_a_passive_input(value: i64) -> i64 (node), module demo.timing, line 161
::hgraph::Port<::hgraph::TS<::hgraph::Int>> alarm_beside_a_passive_input_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::timing_hgl::m_::n_::alarm_beside_a_passive_input_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::time_before_each_delay_hgl
{
// time_before_each_delay() -> datetime (source), module demo.timing, line 172
struct impl_
{
    static constexpr auto name = "demo.timing::time_before_each_delay";
    // SOURCE-2: "The first evaluation begins the body".
    static constexpr bool schedule_on_start = true;
    using yielded_type_ = ::hglrt::Yielded<::hgraph::DateTime>;
    using body_type_ = ::hglrt::generator<yielded_type_>;

    // What the body reaches beside its configuration (SOURCE-1): its
    // `state` and `cache`, kept from one `yield` to the next, and each
    // capability it reads, lent for one resumption (TIME-8).
    struct slot_type_
    {
        ::hglrt::Lent<::hglrt::Clock> clock_hgl{};
    };

    // The body (SOURCE-1), given its configuration by value.
    static body_type_ body_([[maybe_unused]] slot_type_& slot_)
    {
        {
            {
                yielded_type_ yielded_{::hgraph::TimeDelta{2}, (slot_.clock_hgl.get()).evaluation_time()};
                co_yield ::std::move(yielded_);
            }
            {
                yielded_type_ yielded_{::hgraph::TimeDelta{3}, (slot_.clock_hgl.get()).evaluation_time()};
                co_yield ::std::move(yielded_);
            }
        }
        co_return;
    }

    // The node's state (TIME-6): the body, where it is, and the
    // timing of its yields.
    struct state_type_
    {
        ::hglrt::Source<::hgraph::DateTime> source_{};
        // What the body reaches, where it does not move.
        ::std::unique_ptr<slot_type_> slot_{};
        ::std::optional<body_type_> frame_{};
        ::std::optional<body_type_::iterator> at_{};
    };

    static void start(::hgraph::State<state_type_> state_)
    {
        state_.set(state_type_{});
        state_type_& kept_ = state_.modify();
        kept_.slot_ = ::std::make_unique<slot_type_>();
        kept_.frame_.emplace(body_(*kept_.slot_));
    }

    // SOURCE-3: what is due now is published, and the node asks for
    // a wake at the next target.
    static void eval(::hgraph::State<state_type_> state_, ::hgraph::DateTime now_, ::hgraph::NodeScheduler scheduler_, ::hgraph::Out<::hgraph::TS<::hgraph::DateTime>> out_, ::hgraph::EvaluationClockView capability_00_)
    {
        state_type_& kept_ = state_.modify();
        const ::hglrt::Lending<::hglrt::Clock> lent_00_{kept_.slot_->clock_hgl, ::hglrt::Clock{capability_00_}};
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
            [&out_](::hgraph::DateTime value_) { out_.set(value_); });
    }

    // SOURCE-4: the body's frame, and the locals in it, end with the run.
    static void stop(::hgraph::State<state_type_> state_)
    {
        state_type_& kept_ = state_.modify();
        kept_.at_.reset();
        kept_.frame_.reset();
    }
};
}  // namespace n_::time_before_each_delay_hgl
}  // namespace hgl::demo_hgl::timing_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::timing_hgl::m_::n_::time_before_each_delay_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::timing_hgl::m_::n_::time_before_each_delay_hgl::impl_::state_type_>("hgl:demo.timing::time_before_each_delay.state");
    }
};

namespace hgl::demo_hgl::timing_hgl::m_
{
namespace w_
{
// time_before_each_delay() -> datetime (source), module demo.timing, line 172
::hgraph::Port<::hgraph::TS<::hgraph::DateTime>> time_before_each_delay_hgl(::hgraph::Wiring& wiring_)
{
    return ::hgraph::wire<::hgl::demo_hgl::timing_hgl::m_::n_::time_before_each_delay_hgl::impl_>(wiring_);
}
}  // namespace w_

namespace n_::absolute_yields_hgl
{
// absolute_yields(const first: datetime, const second: datetime) -> i64 (source), module demo.timing, line 181
struct impl_
{
    static constexpr auto name = "demo.timing::absolute_yields";
    // SOURCE-2: "The first evaluation begins the body".
    static constexpr bool schedule_on_start = true;
    using yielded_type_ = ::hglrt::Yielded<::hgraph::Int>;
    using body_type_ = ::hglrt::generator<yielded_type_>;

    // The body (SOURCE-1), given its configuration by value.
    static body_type_ body_([[maybe_unused]] ::hgraph::DateTime first_hgl, [[maybe_unused]] ::hgraph::DateTime second_hgl)
    {
        {
            yielded_type_ yielded_{first_hgl, 10};
            co_yield ::std::move(yielded_);
        }
        {
            yielded_type_ yielded_{second_hgl, 20};
            co_yield ::std::move(yielded_);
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

    static void start(::hgraph::Scalar<"first", ::hgraph::DateTime> first_hgl, ::hgraph::Scalar<"second", ::hgraph::DateTime> second_hgl, ::hgraph::State<state_type_> state_)
    {
        state_.set(state_type_{});
        state_type_& kept_ = state_.modify();
        kept_.frame_.emplace(body_(first_hgl.value(), second_hgl.value()));
    }

    // SOURCE-3: what is due now is published, and the node asks for
    // a wake at the next target.
    static void eval([[maybe_unused]] ::hgraph::Scalar<"first", ::hgraph::DateTime> first_hgl, [[maybe_unused]] ::hgraph::Scalar<"second", ::hgraph::DateTime> second_hgl, ::hgraph::State<state_type_> state_, ::hgraph::DateTime now_, ::hgraph::NodeScheduler scheduler_, ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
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
}  // namespace n_::absolute_yields_hgl
}  // namespace hgl::demo_hgl::timing_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::timing_hgl::m_::n_::absolute_yields_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::timing_hgl::m_::n_::absolute_yields_hgl::impl_::state_type_>("hgl:demo.timing::absolute_yields.state");
    }
};

namespace hgl::demo_hgl::timing_hgl::m_
{
namespace w_
{
// absolute_yields(const first: datetime, const second: datetime) -> i64 (source), module demo.timing, line 181
::hgraph::Port<::hgraph::TS<::hgraph::Int>> absolute_yields_hgl(::hgraph::Wiring& wiring_, ::hgraph::DateTime first_hgl, ::hgraph::DateTime second_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::timing_hgl::m_::n_::absolute_yields_hgl::impl_>(wiring_, first_hgl, second_hgl);
}
}  // namespace w_

// opening_at(at: datetime) -> datetime (`const fn`), module demo.timing, line 187
::hgraph::DateTime opening_at_hgl([[maybe_unused]] ::hgraph::DateTime at_hgl)
{
    return ::hglrt::add__datetime_duration(at_hgl, ::hgraph::TimeDelta{0});
}

// shortened(at: datetime) -> bool (`const fn`), module demo.timing, line 190
::hgraph::Bool shortened_hgl([[maybe_unused]] ::hgraph::DateTime at_hgl)
{
    return ::hgl::core_hgl::m_::c_::i_::ne_1_1T_1T_1hgl_d119_::of_datetime_hgl(at_hgl, ::hgl::core_hgl::m_::never_hgl());
}

namespace n_::finish_or_resume_hgl
{
// finish_or_resume(const finish_early: bool) -> i64 (source), module demo.timing, line 193
struct impl_
{
    static constexpr auto name = "demo.timing::finish_or_resume";
    // SOURCE-2: "The first evaluation begins the body".
    static constexpr bool schedule_on_start = true;
    using yielded_type_ = ::hglrt::Yielded<::hgraph::Int>;
    using body_type_ = ::hglrt::generator<yielded_type_>;

    // What the body reaches beside its configuration (SOURCE-1): its
    // `state` and `cache`, kept from one `yield` to the next, and each
    // capability it reads, lent for one resumption (TIME-8).
    struct slot_type_
    {
        ::hglrt::Lent<::hglrt::Clock> clock_hgl{};
    };

    // The body (SOURCE-1), given its configuration by value.
    static body_type_ body_([[maybe_unused]] slot_type_& slot_, [[maybe_unused]] ::hgraph::Bool finish_early_hgl)
    {
        {
            [[maybe_unused]] const ::hgraph::DateTime opening_hgl = (slot_.clock_hgl.get()).evaluation_time();
            {
                yielded_type_ yielded_{::hgraph::TimeDelta{2}, 10};
                co_yield ::std::move(yielded_);
            }
            if (finish_early_hgl)
            {
                co_return;
            }
            {
                yielded_type_ yielded_{::hglrt::add__datetime_duration(opening_hgl, ::hgraph::TimeDelta{4}), 20};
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
        // What the body reaches, where it does not move.
        ::std::unique_ptr<slot_type_> slot_{};
        ::std::optional<body_type_> frame_{};
        ::std::optional<body_type_::iterator> at_{};
    };

    static void start(::hgraph::Scalar<"finish_early", ::hgraph::Bool> finish_early_hgl, ::hgraph::State<state_type_> state_)
    {
        state_.set(state_type_{});
        state_type_& kept_ = state_.modify();
        kept_.slot_ = ::std::make_unique<slot_type_>();
        kept_.frame_.emplace(body_(*kept_.slot_, finish_early_hgl.value()));
    }

    // SOURCE-3: what is due now is published, and the node asks for
    // a wake at the next target.
    static void eval([[maybe_unused]] ::hgraph::Scalar<"finish_early", ::hgraph::Bool> finish_early_hgl, ::hgraph::State<state_type_> state_, ::hgraph::DateTime now_, ::hgraph::NodeScheduler scheduler_, ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_, ::hgraph::EvaluationClockView capability_01_)
    {
        state_type_& kept_ = state_.modify();
        const ::hglrt::Lending<::hglrt::Clock> lent_01_{kept_.slot_->clock_hgl, ::hglrt::Clock{capability_01_}};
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
}  // namespace n_::finish_or_resume_hgl
}  // namespace hgl::demo_hgl::timing_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::timing_hgl::m_::n_::finish_or_resume_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::timing_hgl::m_::n_::finish_or_resume_hgl::impl_::state_type_>("hgl:demo.timing::finish_or_resume.state");
    }
};

namespace hgl::demo_hgl::timing_hgl::m_
{
namespace w_
{
// finish_or_resume(const finish_early: bool) -> i64 (source), module demo.timing, line 193
::hgraph::Port<::hgraph::TS<::hgraph::Int>> finish_or_resume_hgl(::hgraph::Wiring& wiring_, ::hgraph::Bool finish_early_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::timing_hgl::m_::n_::finish_or_resume_hgl::impl_>(wiring_, finish_early_hgl);
}
}  // namespace w_

namespace n_::counter_hgl
{
// counter(const limit: i64) -> i64 (source), module demo.timing, line 204
struct impl_
{
    static constexpr auto name = "demo.timing::counter";
    // SOURCE-2: "The first evaluation begins the body".
    static constexpr bool schedule_on_start = true;
    using yielded_type_ = ::hglrt::Yielded<::hgraph::Int>;
    using body_type_ = ::hglrt::generator<yielded_type_>;

    // What the body reaches beside its configuration (SOURCE-1): its
    // `state` and `cache`, kept from one `yield` to the next, and each
    // capability it reads, lent for one resumption (TIME-8).
    struct slot_type_
    {
        ::hgraph::Int count_hgl{};
    };

    // The body (SOURCE-1), given its configuration by value.
    static body_type_ body_([[maybe_unused]] slot_type_& slot_, [[maybe_unused]] ::hgraph::Int limit_hgl)
    {
        [[maybe_unused]] auto& count_hgl = slot_.count_hgl;
        while (::hgl::core_hgl::m_::c_::i_::lt_1_1T_1T_1hgl_d111_::of_i64_hgl(count_hgl, limit_hgl))
        {
            count_hgl = ::hglrt::add__i64_i64(count_hgl, 1);
            {
                yielded_type_ yielded_{::hgraph::TimeDelta{1}, count_hgl};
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
        // What the body reaches, where it does not move.
        ::std::unique_ptr<slot_type_> slot_{};
        ::std::optional<body_type_> frame_{};
        ::std::optional<body_type_::iterator> at_{};
    };

    static void start(::hgraph::Scalar<"limit", ::hgraph::Int> limit_hgl, ::hgraph::State<state_type_> state_)
    {
        state_.set(state_type_{});
        state_type_& kept_ = state_.modify();
        kept_.slot_ = ::std::make_unique<slot_type_>();
        [[maybe_unused]] auto& count_hgl = kept_.slot_->count_hgl;
        count_hgl = 0;
        kept_.frame_.emplace(body_(*kept_.slot_, limit_hgl.value()));
    }

    // SOURCE-3: what is due now is published, and the node asks for
    // a wake at the next target.
    static void eval([[maybe_unused]] ::hgraph::Scalar<"limit", ::hgraph::Int> limit_hgl, ::hgraph::State<state_type_> state_, ::hgraph::DateTime now_, ::hgraph::NodeScheduler scheduler_, ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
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
    static void stop(::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::Scalar<"limit", ::hgraph::Int> limit_hgl, ::hgraph::LoggerView capability_01_)
    {
        state_type_& kept_ = state_.modify();
        kept_.at_.reset();
        kept_.frame_.reset();
        [[maybe_unused]] auto& count_hgl = kept_.slot_->count_hgl;
        [[maybe_unused]] const ::hglrt::Logger logger_hgl{capability_01_};
        ::hgl::core_hgl::m_::log_debug_hgl(logger_hgl, ::hgraph::Str{"counted"});
    }
};
}  // namespace n_::counter_hgl
}  // namespace hgl::demo_hgl::timing_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::timing_hgl::m_::n_::counter_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::timing_hgl::m_::n_::counter_hgl::impl_::state_type_>("hgl:demo.timing::counter.state");
    }
};

namespace hgl::demo_hgl::timing_hgl::m_
{
namespace w_
{
// counter(const limit: i64) -> i64 (source), module demo.timing, line 204
::hgraph::Port<::hgraph::TS<::hgraph::Int>> counter_hgl(::hgraph::Wiring& wiring_, ::hgraph::Int limit_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::timing_hgl::m_::n_::counter_hgl::impl_>(wiring_, limit_hgl);
}
}  // namespace w_

namespace n_::counting_from_hgl
{
// counting_from(const first: i64) -> i64 (source), module demo.timing, line 215
struct impl_
{
    static constexpr auto name = "demo.timing::counting_from";
    // SOURCE-2: "The first evaluation begins the body".
    static constexpr bool schedule_on_start = true;
    using yielded_type_ = ::hglrt::Yielded<::hgraph::Int>;
    using body_type_ = ::hglrt::generator<yielded_type_>;

    // What the body reaches beside its configuration (SOURCE-1): its
    // `state` and `cache`, kept from one `yield` to the next, and each
    // capability it reads, lent for one resumption (TIME-8).
    struct slot_type_
    {
        ::hgraph::Int next_hgl{};
    };

    // The body (SOURCE-1), given its configuration by value.
    static body_type_ body_([[maybe_unused]] slot_type_& slot_, [[maybe_unused]] ::hgraph::Int first_hgl)
    {
        [[maybe_unused]] auto& next_hgl = slot_.next_hgl;
        while (::hgl::core_hgl::m_::c_::i_::lt_1_1T_1T_1hgl_d111_::of_i64_hgl(next_hgl, ::hglrt::add__i64_i64(first_hgl, 3)))
        {
            {
                yielded_type_ yielded_{::hgraph::TimeDelta{1}, next_hgl};
                co_yield ::std::move(yielded_);
            }
            next_hgl = ::hglrt::add__i64_i64(next_hgl, 1);
        }
        co_return;
    }

    // The node's state (TIME-6): the body, where it is, and the
    // timing of its yields.
    struct state_type_
    {
        ::hglrt::Source<::hgraph::Int> source_{};
        // What the body reaches, where it does not move.
        ::std::unique_ptr<slot_type_> slot_{};
        ::std::optional<body_type_> frame_{};
        ::std::optional<body_type_::iterator> at_{};
    };

    static void start(::hgraph::Scalar<"first", ::hgraph::Int> first_hgl, ::hgraph::State<state_type_> state_)
    {
        state_.set(state_type_{});
        state_type_& kept_ = state_.modify();
        kept_.slot_ = ::std::make_unique<slot_type_>();
        [[maybe_unused]] auto& next_hgl = kept_.slot_->next_hgl;
        next_hgl = 0;
        kept_.frame_.emplace(body_(*kept_.slot_, first_hgl.value()));
        next_hgl = first_hgl.value();
    }

    // SOURCE-3: what is due now is published, and the node asks for
    // a wake at the next target.
    static void eval([[maybe_unused]] ::hgraph::Scalar<"first", ::hgraph::Int> first_hgl, ::hgraph::State<state_type_> state_, ::hgraph::DateTime now_, ::hgraph::NodeScheduler scheduler_, ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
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
}  // namespace n_::counting_from_hgl
}  // namespace hgl::demo_hgl::timing_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::timing_hgl::m_::n_::counting_from_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::timing_hgl::m_::n_::counting_from_hgl::impl_::state_type_>("hgl:demo.timing::counting_from.state");
    }
};

namespace hgl::demo_hgl::timing_hgl::m_
{
namespace w_
{
// counting_from(const first: i64) -> i64 (source), module demo.timing, line 215
::hgraph::Port<::hgraph::TS<::hgraph::Int>> counting_from_hgl(::hgraph::Wiring& wiring_, ::hgraph::Int first_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::timing_hgl::m_::n_::counting_from_hgl::impl_>(wiring_, first_hgl);
}
}  // namespace w_

namespace n_::i_::repeated_hgl::of_i64_hgl
{
// repeated(const value: i64, const times: i64) -> i64 (source), the instance `i64`, module demo.timing, line 225
struct impl_
{
    static constexpr auto name = "demo.timing::repeated[i64]";
    // SOURCE-2: "The first evaluation begins the body".
    static constexpr bool schedule_on_start = true;
    using yielded_type_ = ::hglrt::Yielded<::hgraph::Int>;
    using body_type_ = ::hglrt::generator<yielded_type_>;

    // What the body reaches beside its configuration (SOURCE-1): its
    // `state` and `cache`, kept from one `yield` to the next, and each
    // capability it reads, lent for one resumption (TIME-8).
    struct slot_type_
    {
        ::hgraph::Int done_hgl{};
    };

    // The body (SOURCE-1), given its configuration by value.
    static body_type_ body_([[maybe_unused]] slot_type_& slot_, [[maybe_unused]] ::hgraph::Int value_hgl, [[maybe_unused]] ::hgraph::Int times_hgl)
    {
        [[maybe_unused]] auto& done_hgl = slot_.done_hgl;
        while (::hgl::core_hgl::m_::c_::i_::lt_1_1T_1T_1hgl_d111_::of_i64_hgl(done_hgl, times_hgl))
        {
            done_hgl = ::hglrt::add__i64_i64(done_hgl, 1);
            {
                yielded_type_ yielded_{::hgraph::TimeDelta{1}, value_hgl};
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
        // What the body reaches, where it does not move.
        ::std::unique_ptr<slot_type_> slot_{};
        ::std::optional<body_type_> frame_{};
        ::std::optional<body_type_::iterator> at_{};
    };

    static void start(::hgraph::Scalar<"value", ::hgraph::Int> value_hgl, ::hgraph::Scalar<"times", ::hgraph::Int> times_hgl, ::hgraph::State<state_type_> state_)
    {
        state_.set(state_type_{});
        state_type_& kept_ = state_.modify();
        kept_.slot_ = ::std::make_unique<slot_type_>();
        [[maybe_unused]] auto& done_hgl = kept_.slot_->done_hgl;
        done_hgl = 0;
        kept_.frame_.emplace(body_(*kept_.slot_, value_hgl.value(), times_hgl.value()));
    }

    // SOURCE-3: what is due now is published, and the node asks for
    // a wake at the next target.
    static void eval([[maybe_unused]] ::hgraph::Scalar<"value", ::hgraph::Int> value_hgl, [[maybe_unused]] ::hgraph::Scalar<"times", ::hgraph::Int> times_hgl, ::hgraph::State<state_type_> state_, ::hgraph::DateTime now_, ::hgraph::NodeScheduler scheduler_, ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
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
}  // namespace n_::i_::repeated_hgl::of_i64_hgl
}  // namespace hgl::demo_hgl::timing_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::timing_hgl::m_::n_::i_::repeated_hgl::of_i64_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::timing_hgl::m_::n_::i_::repeated_hgl::of_i64_hgl::impl_::state_type_>("hgl:demo.timing::repeated[i64].state");
    }
};

namespace hgl::demo_hgl::timing_hgl::m_
{
namespace w_::i_::repeated_hgl
{
// repeated(const value: i64, const times: i64) -> i64 (source), the instance `i64`, module demo.timing, line 225
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_i64_hgl(::hgraph::Wiring& wiring_, ::hgraph::Int value_hgl, ::hgraph::Int times_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::timing_hgl::m_::n_::i_::repeated_hgl::of_i64_hgl::impl_>(wiring_, value_hgl, times_hgl);
}
}  // namespace w_::i_::repeated_hgl

}  // namespace hgl::demo_hgl::timing_hgl::m_

namespace hgl::demo_hgl::timing_hgl::m_::t_
{

void a_scheduler_wakes_a_node_with_no_input_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_01_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto port_00_ = ::hgl::demo_hgl::timing_hgl::m_::w_::ticker_hgl(wiring_, ::hgraph::TimeDelta{2}, 3);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_00_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_02_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, ::std::nullopt, 1, ::std::nullopt, 2, ::std::nullopt, 3};
        ::hglrt::testing::expect_same(left_01_, right_02_);
    }();
}

void a_wake_can_coincide_with_an_input_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{7, ::std::nullopt, 9}, start_));
        const auto port_01_ = ::hgl::demo_hgl::timing_hgl::m_::w_::cause_of_wake_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"input"}, ::std::nullopt, ::hgraph::Str{"input and scheduler"}, ::std::nullopt, ::hgraph::Str{"scheduler"}};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

void an_empty_selection_is_true_where_it_is_selected_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{7, ::std::nullopt, 9}, start_));
        const auto port_01_ = ::hgl::demo_hgl::timing_hgl::m_::w_::empty_selected_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Bool>{::std::nullopt, ::std::nullopt, true};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{7, ::std::nullopt, 9}, start_));
        const auto port_05_ = ::hgl::demo_hgl::timing_hgl::m_::w_::empty_elsewhere_hgl(wiring_, input_04_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_05_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Bool>{::std::nullopt, ::std::nullopt, false, ::std::nullopt, true};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

void scheduled_is_read_as_a_value_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{7, ::std::nullopt, 9}, start_));
        const auto port_01_ = ::hgl::demo_hgl::timing_hgl::m_::w_::scheduled_on_input_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, ::std::nullopt, true};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

void the_wake_delivered_is_pending_no_longer_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_01_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto port_00_ = ::hgl::demo_hgl::timing_hgl::m_::w_::pending_hgl(wiring_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_00_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_02_ = ::hglrt::testing::Dense<::hgraph::Bool>{::std::nullopt, true, ::std::nullopt, false};
        ::hglrt::testing::expect_same(left_01_, right_02_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto port_03_ = ::hgl::demo_hgl::timing_hgl::m_::w_::cancel_next_hgl(wiring_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hgraph::Bool>{::std::nullopt, true, ::std::nullopt, ::std::nullopt, ::std::nullopt, true};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void a_wake_before_now_is_dropped_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{7, ::std::nullopt, 9}, start_));
        const auto port_01_ = ::hgl::demo_hgl::timing_hgl::m_::w_::wake_in_the_past_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"asked"}, ::std::nullopt, ::hgraph::Str{"asked"}};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

void a_zero_duration_outside_start_fails_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("schedule.non_positive_duration", [&] {
        static_cast<void>(::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::TimeDelta>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_duration_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::TimeDelta>{::hgraph::TimeDelta{1}, ::hgraph::TimeDelta{0}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::timing_hgl::m_::w_::wake_after_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    }));
    });
}

void an_alarm_wakes_a_node_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3, 4}, start_));
        const auto port_01_ = ::hgl::demo_hgl::timing_hgl::m_::w_::alarm_or_input_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"input"}, ::hgraph::Str{"input"}, ::hgraph::Str{"input"}, ::hgraph::Str{"input"}};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_05_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto port_04_ = ::hgl::demo_hgl::timing_hgl::m_::w_::alarmed_hgl(wiring_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_04_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_06_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 1, ::std::nullopt, 2, ::std::nullopt, 3};
        ::hglrt::testing::expect_same(left_05_, right_06_);
    }();
}

void an_alarm_keeps_its_wake_when_an_input_ticks_first_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        const auto port_01_ = ::hgl::demo_hgl::timing_hgl::m_::w_::alarm_asked_in_start_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"input"}, ::std::nullopt, ::std::nullopt, ::hgraph::Str{"woke"}};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 1}, start_));
        const auto port_05_ = ::hgl::demo_hgl::timing_hgl::m_::w_::alarm_asked_in_start_hgl(wiring_, input_04_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_05_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Str>{::std::nullopt, ::hgraph::Str{"input"}, ::std::nullopt, ::hgraph::Str{"woke"}};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_08_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, ::std::nullopt, ::std::nullopt, ::std::nullopt, 1}, start_));
        const auto port_09_ = ::hgl::demo_hgl::timing_hgl::m_::w_::alarm_asked_in_start_hgl(wiring_, input_08_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_09_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::hgraph::Str>{::std::nullopt, ::std::nullopt, ::std::nullopt, ::hgraph::Str{"woke"}, ::hgraph::Str{"input"}};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_014_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_012_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2}, start_));
        const auto port_013_ = ::hgl::demo_hgl::timing_hgl::m_::w_::alarm_asked_once_hgl(wiring_, input_012_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_013_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_015_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"input"}, ::hgraph::Str{"input"}, ::std::nullopt, ::hgraph::Str{"woke"}};
        ::hglrt::testing::expect_same(left_014_, right_015_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_018_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_016_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        const auto port_017_ = ::hgl::demo_hgl::timing_hgl::m_::w_::alarm_asked_on_each_hgl(wiring_, input_016_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_017_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_019_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"input"}, ::std::nullopt, ::std::nullopt, ::hgraph::Str{"woke"}};
        ::hglrt::testing::expect_same(left_018_, right_019_);
    }();
}

void asking_an_alarm_again_keeps_the_earliest_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2}, start_));
        const auto port_01_ = ::hgl::demo_hgl::timing_hgl::m_::w_::alarm_asked_on_each_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"input"}, ::hgraph::Str{"input"}, ::std::nullopt, ::hgraph::Str{"woke"}};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, ::std::nullopt, ::std::nullopt, ::std::nullopt, 5}, start_));
        const auto port_05_ = ::hgl::demo_hgl::timing_hgl::m_::w_::alarm_asked_on_each_hgl(wiring_, input_04_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_05_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"input"}, ::std::nullopt, ::std::nullopt, ::hgraph::Str{"woke"}, ::hgraph::Str{"input"}, ::std::nullopt, ::std::nullopt, ::hgraph::Str{"woke"}};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

void an_alarm_beside_a_passive_input_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 7}, start_));
        const auto port_01_ = ::hgl::demo_hgl::timing_hgl::m_::w_::alarm_beside_a_passive_input_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, ::std::nullopt, ::std::nullopt, 1};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

void an_alarm_wake_that_lands_with_an_input_is_the_inputs_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, ::std::nullopt, ::std::nullopt, 4}, start_));
        const auto port_01_ = ::hgl::demo_hgl::timing_hgl::m_::w_::alarm_asked_in_start_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"input"}, ::std::nullopt, ::std::nullopt, ::hgraph::Str{"input"}};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

void a_source_reads_its_clock_when_it_runs_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_01_ = ::hglrt::testing::evaluate<::hgraph::DateTime>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto port_00_ = ::hgl::demo_hgl::timing_hgl::m_::w_::time_before_each_delay_hgl(wiring_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_datetime_hgl(wiring_, port_00_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_02_ = ::hglrt::testing::Dense<::hgraph::DateTime>{::std::nullopt, ::std::nullopt, ::hgl::core_hgl::m_::earliest_start_hgl(), ::std::nullopt, ::std::nullopt, ::hglrt::add__datetime_duration(::hgl::core_hgl::m_::earliest_start_hgl(), ::hgraph::TimeDelta{2})};
        ::hglrt::testing::expect_same(left_01_, right_02_);
    }();
}

void absolute_targets_before_at_and_after_the_start_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_05_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::DateTime argument_00_ = ::hgl::core_hgl::m_::never_hgl();
        const ::hgraph::DateTime argument_01_ = ::hgl::core_hgl::m_::earliest_start_hgl();
        const ::hgraph::DateTime argument_02_ = argument_00_;
        const ::hgraph::DateTime argument_03_ = argument_01_;
        const auto port_04_ = ::hgl::demo_hgl::timing_hgl::m_::w_::absolute_yields_hgl(wiring_, argument_02_, argument_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_04_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_06_ = ::hglrt::testing::Dense<::hgraph::Int>{20};
        ::hglrt::testing::expect_same(left_05_, right_06_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_012_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::DateTime argument_07_ = ::hgl::core_hgl::m_::earliest_start_hgl();
        const ::hgraph::DateTime argument_08_ = ::hglrt::add__datetime_duration(::hgl::core_hgl::m_::earliest_start_hgl(), ::hgraph::TimeDelta{2});
        const ::hgraph::DateTime argument_09_ = argument_07_;
        const ::hgraph::DateTime argument_010_ = argument_08_;
        const auto port_011_ = ::hgl::demo_hgl::timing_hgl::m_::w_::absolute_yields_hgl(wiring_, argument_09_, argument_010_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_011_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_013_ = ::hglrt::testing::Dense<::hgraph::Int>{10, ::std::nullopt, 20};
        ::hglrt::testing::expect_same(left_012_, right_013_);
    }();
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("yield.non_increasing_time", [&] {
        static_cast<void>(::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::DateTime argument_014_ = ::hgl::core_hgl::m_::never_hgl();
        const ::hgraph::DateTime argument_015_ = ::hgl::core_hgl::m_::never_hgl();
        const ::hgraph::DateTime argument_016_ = argument_014_;
        const ::hgraph::DateTime argument_017_ = argument_015_;
        const auto port_018_ = ::hgl::demo_hgl::timing_hgl::m_::w_::absolute_yields_hgl(wiring_, argument_016_, argument_017_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_018_, ::hgraph::Str{::hglrt::testing::run_output});
    }));
    });
}

void a_resumed_source_keeps_its_locals_until_it_returns_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_01_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto port_00_ = ::hgl::demo_hgl::timing_hgl::m_::w_::finish_or_resume_hgl(wiring_, false);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_00_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_02_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, ::std::nullopt, 10, ::std::nullopt, 20};
        ::hglrt::testing::expect_same(left_01_, right_02_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto port_03_ = ::hgl::demo_hgl::timing_hgl::m_::w_::finish_or_resume_hgl(wiring_, true);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, ::std::nullopt, 10};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void a_source_keeps_its_cache_and_state_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_01_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto port_00_ = ::hgl::demo_hgl::timing_hgl::m_::w_::counter_hgl(wiring_, 3);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_00_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_02_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 1, 2, 3};
        ::hglrt::testing::expect_same(left_01_, right_02_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto port_03_ = ::hgl::demo_hgl::timing_hgl::m_::w_::counting_from_hgl(wiring_, 10);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 10, 11, 12};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto port_06_ = ::hgl::demo_hgl::timing_hgl::m_::w_::i_::repeated_hgl::of_i64_hgl(wiring_, 5, 2);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 5, 5};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
}

void a_run_configuration_is_given_in_braces_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hgraph::DateTime opening_hgl = ::hgraph::DateTime{::std::chrono::microseconds{1767605400000000}};
    ::hglrt::testing::statement();
    [&] {
        const auto left_01_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto port_00_ = ::hgl::demo_hgl::timing_hgl::m_::w_::absolute_yields_hgl(wiring_, ::hglrt::sub__datetime_duration(opening_hgl, ::hgraph::TimeDelta{2}), opening_hgl);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_00_, ::hgraph::Str{::hglrt::testing::run_output});
    }, ::hglrt::testing::Bounds{.start = opening_hgl});
        const auto right_02_ = ::hglrt::testing::Dense<::hgraph::Int>{20};
        ::hglrt::testing::expect_same(left_01_, right_02_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = [&]() {
        const auto bounds_03_ = ::hglrt::testing::Bounds{.start = ::hgl::demo_hgl::timing_hgl::m_::opening_at_hgl(opening_hgl)};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::DateTime argument_04_ = opening_hgl;
        const ::hgraph::DateTime argument_05_ = ::hglrt::add__datetime_duration(opening_hgl, ::hgraph::TimeDelta{2});
        const auto port_06_ = ::hgl::demo_hgl::timing_hgl::m_::w_::absolute_yields_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    }, bounds_03_);
    }();
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{10, ::std::nullopt, 20};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::hgraph::DateTime>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto port_09_ = ::hgl::demo_hgl::timing_hgl::m_::w_::time_before_each_delay_hgl(wiring_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_datetime_hgl(wiring_, port_09_, ::hgraph::Str{::hglrt::testing::run_output});
    }, ::hglrt::testing::Bounds{.start = opening_hgl, .length = (::hgl::demo_hgl::timing_hgl::m_::shortened_hgl(opening_hgl) ? ::std::optional<::hgraph::TimeDelta>(::hgraph::TimeDelta{3}) : ::std::optional<::hgraph::TimeDelta>(::hgraph::TimeDelta{1000000}))});
        const auto right_011_ = ::hglrt::testing::Dense<::hgraph::DateTime>{::std::nullopt, ::std::nullopt, opening_hgl};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
}

}  // namespace hgl::demo_hgl::timing_hgl::m_::t_

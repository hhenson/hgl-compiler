// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-activity.h"
#include <hglrt/testing.h>
#include "mod-core.h"

namespace hgl::demo_hgl::activity_hgl::m_
{

namespace n_::gated_hgl
{
// gated(mode: Mode, data: i64) -> i64 (node), module demo.activity, line 13
struct impl_
{
    static constexpr auto name = "demo.activity::gated";

    static void eval([[maybe_unused]] ::hgraph::In<"mode", ::hgraph::TS<::hgl::demo_hgl::activity_hgl::m_::Mode_hgl>> mode_hgl, [[maybe_unused]] ::hgraph::In<"data", ::hgraph::TS<::hgraph::Int>> data_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 14 (TIME-3)
        if (::hglrt::fn_modified(mode_hgl))
        {
            if (::hglrt::eq__T_T<::hgl::demo_hgl::activity_hgl::m_::Mode_hgl>(::hglrt::checked_whole(mode_hgl), ::hgl::demo_hgl::activity_hgl::m_::Mode_hgl::listen_hgl))
            {
                ::hglrt::fn_activate(data_hgl);
            }
            else
            {
                ::hglrt::fn_passivate(data_hgl);
            }
        }
        // when, line 18 (TIME-3)
        if (::hglrt::fn_modified(data_hgl) && ::hglrt::fn_is_active(data_hgl))
        {
            ::hglrt::publish(out_, ::hglrt::checked_whole(data_hgl));
            return;
        }
        // when, line 19 (TIME-3)
        if (::hglrt::fn_modified(data_hgl))
        {
            ::hglrt::publish(out_, ::hglrt::neg__i64(::hglrt::checked_whole(data_hgl)));
            return;
        }
    }
};
}  // namespace n_::gated_hgl
namespace w_
{
// gated(mode: Mode, data: i64) -> i64 (node), module demo.activity, line 13
::hgraph::Port<::hgraph::TS<::hgraph::Int>> gated_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::activity_hgl::m_::Mode_hgl>> mode_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> data_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::activity_hgl::m_::n_::gated_hgl::impl_>(wiring_, mode_hgl, data_hgl);
}
}  // namespace w_

namespace n_::mode_of_hgl
{
// mode_of(value: i64) -> Mode (node), module demo.activity, line 23
struct impl_
{
    static constexpr auto name = "demo.activity::mode_of";

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgl::demo_hgl::activity_hgl::m_::Mode_hgl>> out_)
    {
        // when, line 24 (TIME-3)
        {
            if (::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d117_::of_i64_hgl(::hglrt::checked_whole(value_hgl), 0))
            {
                ::hglrt::publish(out_, ::hgl::demo_hgl::activity_hgl::m_::Mode_hgl::listen_hgl);
                return;
            }
            ::hglrt::publish(out_, ::hgl::demo_hgl::activity_hgl::m_::Mode_hgl::ignore_hgl);
            return;
        }
    }
};
}  // namespace n_::mode_of_hgl
namespace w_
{
// mode_of(value: i64) -> Mode (node), module demo.activity, line 23
::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::activity_hgl::m_::Mode_hgl>> mode_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::activity_hgl::m_::n_::mode_of_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::bindings_hgl
{
// bindings(driving: i64, sampled: i64) -> bool (node), module demo.activity, line 32
struct impl_
{
    static constexpr auto name = "demo.activity::bindings";

    static void eval([[maybe_unused]] ::hgraph::In<"driving", ::hgraph::TS<::hgraph::Int>> driving_hgl, [[maybe_unused]] ::hgraph::In<"sampled", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputActivity::Passive> sampled_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 33 (TIME-3)
        if (::hglrt::fn_modified(driving_hgl))
        {
            ::hglrt::publish(out_, (::hglrt::fn_is_active(driving_hgl) && (!::hglrt::fn_is_active(sampled_hgl))));
            return;
        }
    }
};
}  // namespace n_::bindings_hgl
namespace w_
{
// bindings(driving: i64, sampled: i64) -> bool (node), module demo.activity, line 32
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> bindings_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> driving_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> sampled_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::activity_hgl::m_::n_::bindings_hgl::impl_>(wiring_, driving_hgl, sampled_hgl);
}
}  // namespace w_

namespace n_::same_twice_hgl
{
// same_twice(value: i64) -> bool (graph), module demo.activity, line 36
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.activity::same_twice", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hgl::demo_hgl::activity_hgl::m_::w_::bindings_hgl(wiring_, value_hgl, value_hgl);
    }
};
}  // namespace n_::same_twice_hgl
namespace w_
{
// same_twice(value: i64) -> bool (graph), module demo.activity, line 36
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> same_twice_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::activity_hgl::m_::n_::same_twice_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::listening_hgl
{
// listening(data: i64) -> i64 (graph), module demo.activity, line 39
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> data_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.activity::listening", call_site_};
        return body_(wiring_, data_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> data_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hglrt::constant<::hgl::demo_hgl::activity_hgl::m_::Mode_hgl>(wiring_, ::hgl::demo_hgl::activity_hgl::m_::Mode_hgl::listen_hgl);
        return ::hgl::demo_hgl::activity_hgl::m_::w_::gated_hgl(wiring_, port_00_, data_hgl);
    }
};
}  // namespace n_::listening_hgl
namespace w_
{
// listening(data: i64) -> i64 (graph), module demo.activity, line 39
::hgraph::Port<::hgraph::TS<::hgraph::Int>> listening_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> data_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::activity_hgl::m_::n_::listening_hgl::impl_::compose(wiring_, data_hgl, call_site_);
}
}  // namespace w_

}  // namespace hgl::demo_hgl::activity_hgl::m_

namespace hgl::demo_hgl::activity_hgl::m_::t_
{

void a_passive_input_wakes_no_node_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgl::demo_hgl::activity_hgl::m_::Mode_hgl>{::hgl::demo_hgl::activity_hgl::m_::Mode_hgl::listen_hgl, ::hgl::demo_hgl::activity_hgl::m_::Mode_hgl::ignore_hgl, ::std::nullopt, ::hgl::demo_hgl::activity_hgl::m_::Mode_hgl::ignore_hgl, ::hgl::demo_hgl::activity_hgl::m_::Mode_hgl::listen_hgl, ::std::nullopt};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{1, ::std::nullopt, 2, 3, ::std::nullopt, 4};
        const ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::activity_hgl::m_::Mode_hgl>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1demo_1activity_1_1Mode_1hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::activity_hgl::m_::w_::gated_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{1, ::std::nullopt, ::std::nullopt, ::hglrt::neg__i64(3), ::std::nullopt, 4};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
}

void an_enum_is_published_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgl::demo_hgl::activity_hgl::m_::Mode_hgl>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, ::hglrt::neg__i64(1), 2}, start_));
        const auto port_01_ = ::hgl::demo_hgl::activity_hgl::m_::w_::mode_of_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1demo_1activity_1_1Mode_1hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgl::demo_hgl::activity_hgl::m_::Mode_hgl>{::hgl::demo_hgl::activity_hgl::m_::Mode_hgl::listen_hgl, ::hgl::demo_hgl::activity_hgl::m_::Mode_hgl::ignore_hgl, ::hgl::demo_hgl::activity_hgl::m_::Mode_hgl::listen_hgl};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

void activity_belongs_to_the_binding_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{7, ::std::nullopt, 7}, start_));
        const auto port_01_ = ::hgl::demo_hgl::activity_hgl::m_::w_::same_twice_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, ::std::nullopt, true};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

void an_enum_is_a_constant_connection_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2}, start_));
        const auto port_01_ = ::hgl::demo_hgl::activity_hgl::m_::w_::listening_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

}  // namespace hgl::demo_hgl::activity_hgl::m_::t_

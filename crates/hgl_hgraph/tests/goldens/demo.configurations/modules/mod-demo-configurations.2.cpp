// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-configurations.h"
#include <hgraph/types/subgraph_wiring.h>
#include "mod-core.h"

namespace hgl::demo_hgl::configurations_hgl::m_
{

namespace n_::pair_signs_hgl
{
// pair_signs(x: f64) -> i64 (graph), module demo.configurations, line 259
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::pair_signs", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::pair_weight_hgl(wiring_, x_hgl, ::std::tuple<::hgraph::Float, ::hgraph::Float>{0.0, 0.0});
        const auto port_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::pair_weight_hgl(wiring_, x_hgl, ::std::tuple<::hgraph::Float, ::hgraph::Float>{0.0, ::hglrt::neg__f64(0.0)});
        const auto port_02_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::pair_weight_hgl(wiring_, x_hgl, ::std::tuple<::hgraph::Float, ::hgraph::Float>{::hglrt::neg__f64(0.0), 0.0});
        const auto port_03_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::pair_weight_hgl(wiring_, x_hgl, ::std::tuple<::hgraph::Float, ::hgraph::Float>{::hglrt::neg__f64(0.0), ::hglrt::neg__f64(0.0)});
        return ::hgl::demo_hgl::configurations_hgl::m_::w_::digits_hgl(wiring_, port_00_, port_01_, port_02_, port_03_);
    }
};
}  // namespace n_::pair_signs_hgl
namespace w_
{
// pair_signs(x: f64) -> i64 (graph), module demo.configurations, line 259
::hgraph::Port<::hgraph::TS<::hgraph::Int>> pair_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::pair_signs_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

namespace n_::list_signs_hgl
{
// list_signs(x: f64) -> i64 (graph), module demo.configurations, line 267
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::list_signs", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::list_weight_hgl(wiring_, x_hgl, ::std::array<::hgraph::Float, 2>{0.0, 0.0});
        const auto port_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::list_weight_hgl(wiring_, x_hgl, ::std::array<::hgraph::Float, 2>{0.0, ::hglrt::neg__f64(0.0)});
        const auto port_02_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::list_weight_hgl(wiring_, x_hgl, ::std::array<::hgraph::Float, 2>{::hglrt::neg__f64(0.0), 0.0});
        const auto port_03_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::list_weight_hgl(wiring_, x_hgl, ::std::array<::hgraph::Float, 2>{::hglrt::neg__f64(0.0), ::hglrt::neg__f64(0.0)});
        return ::hgl::demo_hgl::configurations_hgl::m_::w_::digits_hgl(wiring_, port_00_, port_01_, port_02_, port_03_);
    }
};
}  // namespace n_::list_signs_hgl
namespace w_
{
// list_signs(x: f64) -> i64 (graph), module demo.configurations, line 267
::hgraph::Port<::hgraph::TS<::hgraph::Int>> list_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::list_signs_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

namespace n_::nullable_signs_hgl
{
// nullable_signs(x: f64) -> i64 (graph), module demo.configurations, line 275
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::nullable_signs", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::nullable_weight_hgl(wiring_, x_hgl, ::std::tuple<::hgraph::Float, ::hgraph::Float>{0.0, 0.0});
        const auto port_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::nullable_weight_hgl(wiring_, x_hgl, ::std::tuple<::hgraph::Float, ::hgraph::Float>{0.0, ::hglrt::neg__f64(0.0)});
        const auto port_02_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::nullable_weight_hgl(wiring_, x_hgl, ::std::tuple<::hgraph::Float, ::hgraph::Float>{::hglrt::neg__f64(0.0), 0.0});
        const auto port_03_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::nullable_weight_hgl(wiring_, x_hgl, ::std::tuple<::hgraph::Float, ::hgraph::Float>{::hglrt::neg__f64(0.0), ::hglrt::neg__f64(0.0)});
        return ::hgl::demo_hgl::configurations_hgl::m_::w_::digits_hgl(wiring_, port_00_, port_01_, port_02_, port_03_);
    }
};
}  // namespace n_::nullable_signs_hgl
namespace w_
{
// nullable_signs(x: f64) -> i64 (graph), module demo.configurations, line 275
::hgraph::Port<::hgraph::TS<::hgraph::Int>> nullable_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::nullable_signs_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

namespace n_::nested_weight_hgl
{
// nested_weight(x: f64, const by: tuple<list<tuple<f64, f64>, 1>, i64>) -> i64 (node), module demo.configurations, line 283
struct impl_
{
    static constexpr auto name = "demo.configurations::nested_weight";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::std::tuple<::std::array<::std::tuple<::hgraph::Float, ::hgraph::Float>, 1>, ::hgraph::Int>> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 284 (TIME-3)
        {
            [[maybe_unused]] ::hgraph::Int n_hgl = 0;
            if (::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d115_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_whole(x_hgl), ::hglrt::tuple_position<0>(::hglrt::item(::hglrt::tuple_position<0>(by_hgl.value()), 0))), 0.0))
            {
                n_hgl = ::hglrt::add__i64_i64(n_hgl, 1);
            }
            if (::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d115_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_whole(x_hgl), ::hglrt::tuple_position<1>(::hglrt::item(::hglrt::tuple_position<0>(by_hgl.value()), 0))), 0.0))
            {
                n_hgl = ::hglrt::add__i64_i64(n_hgl, 2);
            }
            ::hglrt::publish(out_, n_hgl);
            return;
        }
    }
};
}  // namespace n_::nested_weight_hgl
namespace w_
{
// nested_weight(x: f64, const by: tuple<list<tuple<f64, f64>, 1>, i64>) -> i64 (node), module demo.configurations, line 283
::hgraph::Port<::hgraph::TS<::hgraph::Int>> nested_weight_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::std::tuple<::std::array<::std::tuple<::hgraph::Float, ::hgraph::Float>, 1>, ::hgraph::Int>& by_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::nested_weight_hgl::impl_>(wiring_, x_hgl, by_hgl);
}
}  // namespace w_

namespace n_::nested_signs_hgl
{
// nested_signs(x: f64) -> i64 (graph), module demo.configurations, line 292
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::nested_signs", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::nested_weight_hgl(wiring_, x_hgl, ::std::tuple<::std::array<::std::tuple<::hgraph::Float, ::hgraph::Float>, 1>, ::hgraph::Int>{::std::array<::std::tuple<::hgraph::Float, ::hgraph::Float>, 1>{::std::tuple<::hgraph::Float, ::hgraph::Float>{0.0, 0.0}}, 1});
        const auto port_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::nested_weight_hgl(wiring_, x_hgl, ::std::tuple<::std::array<::std::tuple<::hgraph::Float, ::hgraph::Float>, 1>, ::hgraph::Int>{::std::array<::std::tuple<::hgraph::Float, ::hgraph::Float>, 1>{::std::tuple<::hgraph::Float, ::hgraph::Float>{0.0, ::hglrt::neg__f64(0.0)}}, 1});
        const auto port_02_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::nested_weight_hgl(wiring_, x_hgl, ::std::tuple<::std::array<::std::tuple<::hgraph::Float, ::hgraph::Float>, 1>, ::hgraph::Int>{::std::array<::std::tuple<::hgraph::Float, ::hgraph::Float>, 1>{::std::tuple<::hgraph::Float, ::hgraph::Float>{::hglrt::neg__f64(0.0), 0.0}}, 1});
        const auto port_03_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::nested_weight_hgl(wiring_, x_hgl, ::std::tuple<::std::array<::std::tuple<::hgraph::Float, ::hgraph::Float>, 1>, ::hgraph::Int>{::std::array<::std::tuple<::hgraph::Float, ::hgraph::Float>, 1>{::std::tuple<::hgraph::Float, ::hgraph::Float>{::hglrt::neg__f64(0.0), ::hglrt::neg__f64(0.0)}}, 1});
        return ::hgl::demo_hgl::configurations_hgl::m_::w_::digits_hgl(wiring_, port_00_, port_01_, port_02_, port_03_);
    }
};
}  // namespace n_::nested_signs_hgl
namespace w_
{
// nested_signs(x: f64) -> i64 (graph), module demo.configurations, line 292
::hgraph::Port<::hgraph::TS<::hgraph::Int>> nested_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::nested_signs_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

// pair_over(x: f64, by: tuple<f64, f64>) -> bool (`const fn`), module demo.configurations, line 301
::hgraph::Bool pair_over_hgl([[maybe_unused]] ::hgraph::Float x_hgl, [[maybe_unused]] const ::std::tuple<::hgraph::Float, ::hgraph::Float>& by_hgl)
{
    return ::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d115_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(x_hgl, ::hglrt::tuple_position<1>(by_hgl)), 0.0);
}

namespace n_::lifted_pair_signs_hgl
{
// lifted_pair_signs(x: f64) -> bool (graph), module demo.configurations, line 303
struct impl_
{
    // The call of `pair_over` on line 303, lifted (FN-6).
    struct lifted_00_
    {
        static constexpr auto name = "demo.configurations:pair_over";
        static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::std::tuple<::hgraph::Float, ::hgraph::Float>> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
        {
            ::hglrt::publish(out_, ::hgl::demo_hgl::configurations_hgl::m_::pair_over_hgl(::hglrt::checked_whole(x_hgl), by_hgl.value()));
            return;
        }
    };

    // The call of `pair_over` on line 303, lifted (FN-6).
    struct lifted_02_
    {
        static constexpr auto name = "demo.configurations:pair_over";
        static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::std::tuple<::hgraph::Float, ::hgraph::Float>> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
        {
            ::hglrt::publish(out_, ::hgl::demo_hgl::configurations_hgl::m_::pair_over_hgl(::hglrt::checked_whole(x_hgl), by_hgl.value()));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::lifted_pair_signs", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_01_ = ::hgraph::wire<lifted_00_>(wiring_, x_hgl, static_cast<::std::tuple<::hgraph::Float, ::hgraph::Float>>(::std::tuple<::hgraph::Float, ::hgraph::Float>{1.0, ::hglrt::neg__f64(0.0)}));
        const auto port_03_ = ::hgraph::wire<lifted_02_>(wiring_, x_hgl, static_cast<::std::tuple<::hgraph::Float, ::hgraph::Float>>(::std::tuple<::hgraph::Float, ::hgraph::Float>{1.0, 0.0}));
        return ::hgl::demo_hgl::configurations_hgl::m_::w_::differ_hgl(wiring_, port_01_, port_03_);
    }
};
}  // namespace n_::lifted_pair_signs_hgl
namespace w_
{
// lifted_pair_signs(x: f64) -> bool (graph), module demo.configurations, line 303
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> lifted_pair_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::lifted_pair_signs_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

namespace n_::scale_pair_weight_hgl
{
// scale_pair_weight(x: f64, of: tuple<Scale, f64>) -> i64 (node), module demo.configurations, line 308
struct impl_
{
    static constexpr auto name = "demo.configurations::scale_pair_weight";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::In<"of", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Float>>>> of_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        if (!((::hglrt::fn_is_active(x_hgl) && ::hglrt::ticked(x_hgl)) || (::hglrt::fn_is_active(of_hgl) && ::hglrt::ticked(of_hgl)))) return;
        // when, line 309 (TIME-3)
        if (::hglrt::fn_valid(::hglrt::child<0>(::hglrt::child<0>(of_hgl))) && ::hglrt::fn_valid(::hglrt::child<1>(of_hgl)))
        {
            [[maybe_unused]] ::hgraph::Int n_hgl = 0;
            if (::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d115_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_whole(x_hgl), ::hglrt::checked_whole(::hglrt::child<0>(::hglrt::child<0>(of_hgl)))), 0.0))
            {
                n_hgl = ::hglrt::add__i64_i64(n_hgl, 1);
            }
            if (::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d115_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_whole(x_hgl), ::hglrt::checked_whole(::hglrt::child<1>(of_hgl))), 0.0))
            {
                n_hgl = ::hglrt::add__i64_i64(n_hgl, 2);
            }
            ::hglrt::publish(out_, n_hgl);
            return;
        }
    }
};
}  // namespace n_::scale_pair_weight_hgl
namespace w_
{
// scale_pair_weight(x: f64, of: tuple<Scale, f64>) -> i64 (node), module demo.configurations, line 308
::hgraph::Port<::hgraph::TS<::hgraph::Int>> scale_pair_weight_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Float>>>> of_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::scale_pair_weight_hgl::impl_>(wiring_, x_hgl, of_hgl);
}
}  // namespace w_

namespace n_::scale_list_weight_hgl
{
// scale_list_weight(x: f64, of: list<Scale, 2>) -> i64 (node), module demo.configurations, line 317
struct impl_
{
    static constexpr auto name = "demo.configurations::scale_list_weight";

    static void start([[maybe_unused]] ::hgraph::In<"hgl.designation.input.1", ::hgraph::REF<::hgraph::TSL<::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>, 2>>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> input_observer_1_)
    {
        ::hglrt::fn_activate(input_observer_1_);
    }

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::In<"of", ::hgraph::TSL<::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>, 2>> of_hgl, [[maybe_unused]] ::hgraph::In<"hgl.designation.input.1", ::hgraph::REF<::hgraph::TSL<::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>, 2>>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> input_observer_1_, [[maybe_unused]] ::hgraph::In<"hgl.designation.count.1", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> input_count_1_, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        [[maybe_unused]] const bool input_held_1_ = ((input_count_1_.valid() ? static_cast<::hgraph::Int>(input_count_1_.value()) : ::hgraph::Int{0}) - (input_observer_1_.modified() ? 1 : 0)) > 0;
        if (!((::hglrt::fn_is_active(x_hgl) && ::hglrt::ticked(x_hgl)) || (::hglrt::fn_is_active(of_hgl) && ::hglrt::fn_modified(of_hgl, input_observer_1_, input_held_1_)))) return;
        // when, line 318 (TIME-3)
        if (::hglrt::fn_valid(::hglrt::child<0>(::hglrt::child(of_hgl, 0, ::std::source_location::current()))) && ::hglrt::fn_valid(::hglrt::child<0>(::hglrt::child(of_hgl, 1, ::std::source_location::current()))))
        {
            [[maybe_unused]] ::hgraph::Int n_hgl = 0;
            if (::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d115_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_whole(x_hgl), ::hglrt::checked_whole(::hglrt::child<0>(::hglrt::child(of_hgl, 0, ::std::source_location::current())))), 0.0))
            {
                n_hgl = ::hglrt::add__i64_i64(n_hgl, 1);
            }
            if (::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d115_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_whole(x_hgl), ::hglrt::checked_whole(::hglrt::child<0>(::hglrt::child(of_hgl, 1, ::std::source_location::current())))), 0.0))
            {
                n_hgl = ::hglrt::add__i64_i64(n_hgl, 2);
            }
            ::hglrt::publish(out_, n_hgl);
            return;
        }
    }
};
}  // namespace n_::scale_list_weight_hgl
namespace w_
{
// scale_list_weight(x: f64, of: list<Scale, 2>) -> i64 (node), module demo.configurations, line 317
::hgraph::Port<::hgraph::TS<::hgraph::Int>> scale_list_weight_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::hgraph::Port<::hgraph::TSL<::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>, 2>> of_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::scale_list_weight_hgl::impl_>(wiring_, x_hgl, of_hgl, of_hgl, ::hglrt::DesignationCount<::hgraph::TSL<::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>, 2>>::wire(wiring_, of_hgl));
}
}  // namespace w_

namespace n_::scale_pair_signs_hgl
{
// scale_pair_signs(x: f64) -> i64 (graph), module demo.configurations, line 326
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::scale_pair_signs", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hglrt::constant<::std::tuple<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, ::hgraph::Float>, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Float>>>>(wiring_, ::std::tuple<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, ::hgraph::Float>{::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{0.0, ::hgraph::Str{"z"}}, 0.0});
        const auto port_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::scale_pair_weight_hgl(wiring_, x_hgl, port_00_);
        const auto port_02_ = ::hglrt::constant<::std::tuple<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, ::hgraph::Float>, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Float>>>>(wiring_, ::std::tuple<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, ::hgraph::Float>{::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{0.0, ::hgraph::Str{"z"}}, ::hglrt::neg__f64(0.0)});
        const auto port_03_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::scale_pair_weight_hgl(wiring_, x_hgl, port_02_);
        const auto port_04_ = ::hglrt::constant<::std::tuple<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, ::hgraph::Float>, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Float>>>>(wiring_, ::std::tuple<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, ::hgraph::Float>{::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{::hglrt::neg__f64(0.0), ::hgraph::Str{"z"}}, 0.0});
        const auto port_05_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::scale_pair_weight_hgl(wiring_, x_hgl, port_04_);
        const auto port_06_ = ::hglrt::constant<::std::tuple<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, ::hgraph::Float>, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Float>>>>(wiring_, ::std::tuple<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, ::hgraph::Float>{::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{::hglrt::neg__f64(0.0), ::hgraph::Str{"z"}}, ::hglrt::neg__f64(0.0)});
        const auto port_07_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::scale_pair_weight_hgl(wiring_, x_hgl, port_06_);
        return ::hgl::demo_hgl::configurations_hgl::m_::w_::digits_hgl(wiring_, port_01_, port_03_, port_05_, port_07_);
    }
};
}  // namespace n_::scale_pair_signs_hgl
namespace w_
{
// scale_pair_signs(x: f64) -> i64 (graph), module demo.configurations, line 326
::hgraph::Port<::hgraph::TS<::hgraph::Int>> scale_pair_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::scale_pair_signs_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

namespace n_::scale_list_signs_hgl
{
// scale_list_signs(x: f64) -> i64 (graph), module demo.configurations, line 334
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::scale_list_signs", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hglrt::constant<::std::array<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, 2>, ::hgraph::TSL<::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>, 2>>(wiring_, ::std::array<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, 2>{::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{0.0, ::hgraph::Str{"z"}}, ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{0.0, ::hgraph::Str{"z"}}});
        const auto port_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::scale_list_weight_hgl(wiring_, x_hgl, port_00_);
        const auto port_02_ = ::hglrt::constant<::std::array<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, 2>, ::hgraph::TSL<::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>, 2>>(wiring_, ::std::array<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, 2>{::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{0.0, ::hgraph::Str{"z"}}, ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{::hglrt::neg__f64(0.0), ::hgraph::Str{"z"}}});
        const auto port_03_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::scale_list_weight_hgl(wiring_, x_hgl, port_02_);
        const auto port_04_ = ::hglrt::constant<::std::array<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, 2>, ::hgraph::TSL<::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>, 2>>(wiring_, ::std::array<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, 2>{::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{::hglrt::neg__f64(0.0), ::hgraph::Str{"z"}}, ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{0.0, ::hgraph::Str{"z"}}});
        const auto port_05_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::scale_list_weight_hgl(wiring_, x_hgl, port_04_);
        const auto port_06_ = ::hglrt::constant<::std::array<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, 2>, ::hgraph::TSL<::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>, 2>>(wiring_, ::std::array<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, 2>{::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{::hglrt::neg__f64(0.0), ::hgraph::Str{"z"}}, ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{::hglrt::neg__f64(0.0), ::hgraph::Str{"z"}}});
        const auto port_07_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::scale_list_weight_hgl(wiring_, x_hgl, port_06_);
        return ::hgl::demo_hgl::configurations_hgl::m_::w_::digits_hgl(wiring_, port_01_, port_03_, port_05_, port_07_);
    }
};
}  // namespace n_::scale_list_signs_hgl
namespace w_
{
// scale_list_signs(x: f64) -> i64 (graph), module demo.configurations, line 334
::hgraph::Port<::hgraph::TS<::hgraph::Int>> scale_list_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::scale_list_signs_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

namespace n_::above_hgl
{
// above(x: f64, const by: tuple<set<i64>, f64>) -> bool (node), module demo.configurations, line 345
struct impl_
{
    static constexpr auto name = "demo.configurations::above";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::hglrt::configured<::std::tuple<::hglrt::set<::hgraph::Int>, ::hgraph::Float>>> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 346 (TIME-3)
        {
            ::hglrt::publish(out_, ::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d115_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_whole(x_hgl), ::hglrt::tuple_position<1>(by_hgl.value().held)), 0.0));
            return;
        }
    }
};
}  // namespace n_::above_hgl
namespace w_
{
// above(x: f64, const by: tuple<set<i64>, f64>) -> bool (node), module demo.configurations, line 345
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> above_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::std::tuple<::hglrt::set<::hgraph::Int>, ::hgraph::Float>& by_hgl)
{
    return [&]() {
        // Preserve signed zeros and error provenance in configurations (NUM-2, ERR-4).
        ::hgraph::Value scalars_{::hgraph::value_type_for_wiring(::hgraph::StaticNodeSignature<::hgl::demo_hgl::configurations_hgl::m_::n_::above_hgl::impl_>::scalar_schema(), wiring_.realization_options())};
        {
            auto configured_ = scalars_.as_bundle().begin_mutation();
            configured_["by"].set(::hglrt::configured<::std::tuple<::hglrt::set<::hgraph::Int>, ::hgraph::Float>>{by_hgl});
        }
        ::hgraph::NodeBuilder builder_;
        builder_.implementation<::hgl::demo_hgl::configurations_hgl::m_::n_::above_hgl::impl_>();
        const ::std::array<::hgraph::WiringPortRef, 1> inputs_{x_hgl.erased()};
        return ::hgraph::Port<::hgraph::TS<::hgraph::Bool>>{wiring_, wiring_.add_unique_node(typeid(::hgl::demo_hgl::configurations_hgl::m_::n_::above_hgl::impl_), ::std::move(builder_), ::std::span<const ::hgraph::WiringPortRef>{inputs_}, ::std::move(scalars_))};
    }();
}
}  // namespace w_

namespace n_::above_part_hgl
{
// above_part(x: f64, const by: tuple<list<f64>, i64>) -> bool (node), module demo.configurations, line 349
struct impl_
{
    static constexpr auto name = "demo.configurations::above_part";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::std::tuple<::hglrt::list<::hgraph::Float>, ::hgraph::Int>> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 350 (TIME-3)
        {
            ::hglrt::publish(out_, ::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d115_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_whole(x_hgl), ::hglrt::item(::hglrt::tuple_position<0>(by_hgl.value()), 0)), 0.0));
            return;
        }
    }
};
}  // namespace n_::above_part_hgl
namespace w_
{
// above_part(x: f64, const by: tuple<list<f64>, i64>) -> bool (node), module demo.configurations, line 349
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> above_part_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::std::tuple<::hglrt::list<::hgraph::Float>, ::hgraph::Int>& by_hgl)
{
    return [&]() {
        // Preserve signed zeros and error provenance in configurations (NUM-2, ERR-4).
        ::hgraph::Value scalars_{::hgraph::value_type_for_wiring(::hgraph::StaticNodeSignature<::hgl::demo_hgl::configurations_hgl::m_::n_::above_part_hgl::impl_>::scalar_schema(), wiring_.realization_options())};
        {
            auto configured_ = scalars_.as_bundle().begin_mutation();
            configured_["by"].set(by_hgl);
        }
        ::hgraph::NodeBuilder builder_;
        builder_.implementation<::hgl::demo_hgl::configurations_hgl::m_::n_::above_part_hgl::impl_>();
        const ::std::array<::hgraph::WiringPortRef, 1> inputs_{x_hgl.erased()};
        return ::hgraph::Port<::hgraph::TS<::hgraph::Bool>>{wiring_, wiring_.add_unique_node(typeid(::hgl::demo_hgl::configurations_hgl::m_::n_::above_part_hgl::impl_), ::std::move(builder_), ::std::span<const ::hgraph::WiringPortRef>{inputs_}, ::std::move(scalars_))};
    }();
}
}  // namespace w_

namespace n_::part_signs_hgl
{
// part_signs(x: f64) -> bool (graph), module demo.configurations, line 353
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::part_signs", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::above_part_hgl(wiring_, x_hgl, ::std::tuple<::hglrt::list<::hgraph::Float>, ::hgraph::Int>{::hglrt::list<::hgraph::Float>{0.0}, 1});
        const auto port_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::above_part_hgl(wiring_, x_hgl, ::std::tuple<::hglrt::list<::hgraph::Float>, ::hgraph::Int>{::hglrt::list<::hgraph::Float>{::hglrt::neg__f64(0.0)}, 1});
        return ::hgl::demo_hgl::configurations_hgl::m_::w_::differ_hgl(wiring_, port_00_, port_01_);
    }
};
}  // namespace n_::part_signs_hgl
namespace w_
{
// part_signs(x: f64) -> bool (graph), module demo.configurations, line 353
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> part_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::part_signs_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

namespace n_::signs_hgl
{
// signs(x: f64) -> bool (graph), module demo.configurations, line 355
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::signs", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::above_hgl(wiring_, x_hgl, ::std::tuple<::hglrt::set<::hgraph::Int>, ::hgraph::Float>{::hglrt::set<::hgraph::Int>{1}, 0.0});
        const auto port_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::above_hgl(wiring_, x_hgl, ::std::tuple<::hglrt::set<::hgraph::Int>, ::hgraph::Float>{::hglrt::set<::hgraph::Int>{1}, ::hglrt::neg__f64(0.0)});
        return ::hgl::demo_hgl::configurations_hgl::m_::w_::differ_hgl(wiring_, port_00_, port_01_);
    }
};
}  // namespace n_::signs_hgl
namespace w_
{
// signs(x: f64) -> bool (graph), module demo.configurations, line 355
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::signs_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

namespace n_::over_hgl
{
// over(x: f64, const by: f64) -> bool (node), module demo.configurations, line 357
struct impl_
{
    static constexpr auto name = "demo.configurations::over";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::hgraph::Float> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 358 (TIME-3)
        {
            ::hglrt::publish(out_, ::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d115_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_whole(x_hgl), by_hgl.value()), 0.0));
            return;
        }
    }
};
}  // namespace n_::over_hgl
namespace w_
{
// over(x: f64, const by: f64) -> bool (node), module demo.configurations, line 357
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> over_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::hgraph::Float by_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::over_hgl::impl_>(wiring_, x_hgl, by_hgl);
}
}  // namespace w_

namespace n_::native_signs_hgl
{
// native_signs(x: f64) -> bool (graph), module demo.configurations, line 362
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::native_signs", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::over_hgl(wiring_, x_hgl, 0.0);
        const auto port_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::over_hgl(wiring_, x_hgl, ::hglrt::neg__f64(0.0));
        return ::hgl::demo_hgl::configurations_hgl::m_::w_::differ_hgl(wiring_, port_00_, port_01_);
    }
};
}  // namespace n_::native_signs_hgl
namespace w_
{
// native_signs(x: f64) -> bool (graph), module demo.configurations, line 362
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> native_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::native_signs_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

namespace n_::scaled_hgl
{
// scaled(x: f64, const s: Scale) -> bool (node), module demo.configurations, line 366
struct impl_
{
    static constexpr auto name = "demo.configurations::scaled";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"s", ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl> s_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 367 (TIME-3)
        {
            ::hglrt::publish(out_, ::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d115_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_whole(x_hgl), (s_hgl.value()).factor_hgl), 0.0));
            return;
        }
    }
};
}  // namespace n_::scaled_hgl
namespace w_
{
// scaled(x: f64, const s: Scale) -> bool (node), module demo.configurations, line 366
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> scaled_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl& s_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::scaled_hgl::impl_>(wiring_, x_hgl, s_hgl);
}
}  // namespace w_

namespace n_::bundle_signs_hgl
{
// bundle_signs(x: f64) -> bool (graph), module demo.configurations, line 370
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::bundle_signs", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::scaled_hgl(wiring_, x_hgl, ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{0.0, ::hgraph::Str{"z"}});
        const auto port_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::scaled_hgl(wiring_, x_hgl, ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{::hglrt::neg__f64(0.0), ::hgraph::Str{"z"}});
        return ::hgl::demo_hgl::configurations_hgl::m_::w_::differ_hgl(wiring_, port_00_, port_01_);
    }
};
}  // namespace n_::bundle_signs_hgl
namespace w_
{
// bundle_signs(x: f64) -> bool (graph), module demo.configurations, line 370
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> bundle_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::bundle_signs_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

namespace n_::nested_scaled_hgl
{
// nested_scaled(x: f64, const s: NestedScale) -> bool (node), module demo.configurations, line 373
struct impl_
{
    static constexpr auto name = "demo.configurations::nested_scaled";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"s", ::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl> s_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 374 (TIME-3)
        {
            ::hglrt::publish(out_, ::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d115_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_whole(x_hgl), ::hglrt::item((s_hgl.value()).weights_hgl, 0)), 0.0));
            return;
        }
    }
};
}  // namespace n_::nested_scaled_hgl
namespace w_
{
// nested_scaled(x: f64, const s: NestedScale) -> bool (node), module demo.configurations, line 373
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> nested_scaled_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl& s_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::nested_scaled_hgl::impl_>(wiring_, x_hgl, s_hgl);
}
}  // namespace w_

namespace n_::nested_bundle_signs_hgl
{
// nested_bundle_signs(x: f64) -> bool (graph), module demo.configurations, line 377
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::nested_bundle_signs", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::nested_scaled_hgl(wiring_, x_hgl, ::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl{::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{1.0, ::hgraph::Str{"z"}}, ::hglrt::list<::hgraph::Float>{0.0}});
        const auto port_03_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::nested_scaled_hgl(wiring_, x_hgl, [&]() -> ::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl { const ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl field_01_ = ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{1.0, ::hgraph::Str{"z"}}; const ::hglrt::list<::hgraph::Float> field_02_ = ::hglrt::list<::hgraph::Float>{::hglrt::neg__f64(0.0)}; return ::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl{field_01_, field_02_}; }());
        return ::hgl::demo_hgl::configurations_hgl::m_::w_::differ_hgl(wiring_, port_00_, port_03_);
    }
};
}  // namespace n_::nested_bundle_signs_hgl
namespace w_
{
// nested_bundle_signs(x: f64) -> bool (graph), module demo.configurations, line 377
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> nested_bundle_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::nested_bundle_signs_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

// scaled_value(x: f64, s: Scale) -> bool (`const fn`), module demo.configurations, line 383
::hgraph::Bool scaled_value_hgl([[maybe_unused]] ::hgraph::Float x_hgl, [[maybe_unused]] const ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl& s_hgl)
{
    return ::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d115_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(x_hgl, (s_hgl).factor_hgl), 0.0);
}

namespace n_::lifted_bundle_signs_hgl
{
// lifted_bundle_signs(x: f64) -> bool (graph), module demo.configurations, line 385
struct impl_
{
    // The call of `scaled_value` on line 387, lifted (FN-6).
    struct lifted_00_
    {
        static constexpr auto name = "demo.configurations:scaled_value";
        static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"s", ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl> s_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
        {
            ::hglrt::publish(out_, ::hgl::demo_hgl::configurations_hgl::m_::scaled_value_hgl(::hglrt::checked_whole(x_hgl), s_hgl.value()));
            return;
        }
    };

    // The call of `scaled_value` on line 388, lifted (FN-6).
    struct lifted_02_
    {
        static constexpr auto name = "demo.configurations:scaled_value";
        static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"s", ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl> s_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
        {
            ::hglrt::publish(out_, ::hgl::demo_hgl::configurations_hgl::m_::scaled_value_hgl(::hglrt::checked_whole(x_hgl), s_hgl.value()));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::lifted_bundle_signs", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_01_ = ::hgraph::wire<lifted_00_>(wiring_, x_hgl, static_cast<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>(::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{::hglrt::neg__f64(0.0), ::hgraph::Str{"z"}}));
        const auto port_03_ = ::hgraph::wire<lifted_02_>(wiring_, x_hgl, static_cast<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>(::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{0.0, ::hgraph::Str{"z"}}));
        return ::hgl::demo_hgl::configurations_hgl::m_::w_::differ_hgl(wiring_, port_01_, port_03_);
    }
};
}  // namespace n_::lifted_bundle_signs_hgl
namespace w_
{
// lifted_bundle_signs(x: f64) -> bool (graph), module demo.configurations, line 385
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> lifted_bundle_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::lifted_bundle_signs_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

namespace n_::tagged_scaled_hgl
{
// tagged_scaled(x: f64, const s: TaggedScale) -> bool (node), module demo.configurations, line 393
struct impl_
{
    static constexpr auto name = "demo.configurations::tagged_scaled";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"s", ::hglrt::configured<::hgl::demo_hgl::configurations_hgl::m_::TaggedScale_hgl>> s_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 394 (TIME-3)
        {
            ::hglrt::publish(out_, ::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d115_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_whole(x_hgl), (s_hgl.value().held).factor_hgl), 0.0));
            return;
        }
    }
};
}  // namespace n_::tagged_scaled_hgl
namespace w_
{
// tagged_scaled(x: f64, const s: TaggedScale) -> bool (node), module demo.configurations, line 393
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> tagged_scaled_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::hgl::demo_hgl::configurations_hgl::m_::TaggedScale_hgl& s_hgl)
{
    return [&]() {
        // Preserve signed zeros and error provenance in configurations (NUM-2, ERR-4).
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
// tagged_signs(x: f64) -> bool (graph), module demo.configurations, line 397
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::tagged_signs", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::tagged_scaled_hgl(wiring_, x_hgl, ::hgl::demo_hgl::configurations_hgl::m_::TaggedScale_hgl{::hglrt::set<::hglrt::set<::hgraph::Int>>{::hglrt::set<::hgraph::Int>{1}}, 0.0});
        const auto port_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::tagged_scaled_hgl(wiring_, x_hgl, ::hgl::demo_hgl::configurations_hgl::m_::TaggedScale_hgl{::hglrt::set<::hglrt::set<::hgraph::Int>>{::hglrt::set<::hgraph::Int>{1}}, ::hglrt::neg__f64(0.0)});
        return ::hgl::demo_hgl::configurations_hgl::m_::w_::differ_hgl(wiring_, port_00_, port_01_);
    }
};
}  // namespace n_::tagged_signs_hgl
namespace w_
{
// tagged_signs(x: f64) -> bool (graph), module demo.configurations, line 397
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> tagged_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::tagged_signs_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

// over_value(x: f64, by: f64) -> bool (`const fn`), module demo.configurations, line 403
::hgraph::Bool over_value_hgl([[maybe_unused]] ::hgraph::Float x_hgl, [[maybe_unused]] ::hgraph::Float by_hgl)
{
    return ::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d115_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(x_hgl, by_hgl), 0.0);
}

namespace n_::lifted_signs_hgl
{
// lifted_signs(x: f64) -> bool (graph), module demo.configurations, line 405
struct impl_
{
    // The call of `over_value` on line 405, lifted (FN-6).
    struct lifted_00_
    {
        static constexpr auto name = "demo.configurations:over_value";
        static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::hgraph::Float> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
        {
            ::hglrt::publish(out_, ::hgl::demo_hgl::configurations_hgl::m_::over_value_hgl(::hglrt::checked_whole(x_hgl), by_hgl.value()));
            return;
        }
    };

    // The call of `over_value` on line 405, lifted (FN-6).
    struct lifted_02_
    {
        static constexpr auto name = "demo.configurations:over_value";
        static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::hgraph::Float> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
        {
            ::hglrt::publish(out_, ::hgl::demo_hgl::configurations_hgl::m_::over_value_hgl(::hglrt::checked_whole(x_hgl), by_hgl.value()));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::lifted_signs", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_01_ = ::hgraph::wire<lifted_00_>(wiring_, x_hgl, static_cast<::hgraph::Float>(::hglrt::neg__f64(0.0)));
        const auto port_03_ = ::hgraph::wire<lifted_02_>(wiring_, x_hgl, static_cast<::hgraph::Float>(0.0));
        return ::hgl::demo_hgl::configurations_hgl::m_::w_::differ_hgl(wiring_, port_01_, port_03_);
    }
};
}  // namespace n_::lifted_signs_hgl
namespace w_
{
// lifted_signs(x: f64) -> bool (graph), module demo.configurations, line 405
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> lifted_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::lifted_signs_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

namespace n_::captured_over_hgl
{
// captured_over(x: f64, const by: f64) -> bool (graph), module demo.configurations, line 408
struct impl_
{
    // The `capture` of `over` on line 408 (ERR-7): the graph hgraph's
    // `try_except_` evaluates as its child.
    struct captured_02_
    {
        static constexpr auto name = "demo.configurations:capture(over)";
        static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_00_, [[maybe_unused]] ::hgraph::Scalar<"by", ::hgraph::Float> input_01_)
        {
            return ::hgl::demo_hgl::configurations_hgl::m_::w_::over_hgl(wiring_, input_00_, input_01_.value());
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Float by_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::captured_over", call_site_};
        return body_(wiring_, x_hgl, by_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Float by_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_03_ = ::hglrt::capture<captured_02_>(wiring_, x_hgl, static_cast<::hgraph::Float>(by_hgl));
        return ::hglrt::captured_value(port_03_);
    }
};
}  // namespace n_::captured_over_hgl
namespace w_
{
// captured_over(x: f64, const by: f64) -> bool (graph), module demo.configurations, line 408
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> captured_over_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::hgraph::Float by_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::captured_over_hgl::impl_::compose(wiring_, x_hgl, by_hgl, call_site_);
}
}  // namespace w_

namespace n_::captured_signs_hgl
{
// captured_signs(x: f64) -> bool (graph), module demo.configurations, line 410
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::captured_signs", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::captured_over_hgl(wiring_, x_hgl, 0.0);
        const auto port_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::captured_over_hgl(wiring_, x_hgl, ::hglrt::neg__f64(0.0));
        return ::hgl::demo_hgl::configurations_hgl::m_::w_::differ_hgl(wiring_, port_00_, port_01_);
    }
};
}  // namespace n_::captured_signs_hgl
namespace w_
{
// captured_signs(x: f64) -> bool (graph), module demo.configurations, line 410
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> captured_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::captured_signs_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

// member_of(x: i64, members: set<i64>) -> bool (`const fn`), module demo.configurations, line 413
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
// checked(x: i64) -> bool (graph), module demo.configurations, line 420
struct impl_
{
    // The call of `member_of` on line 420, lifted (FN-6).
    struct lifted_00_
    {
        static constexpr auto name = "demo.configurations:member_of";
        static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"members", ::hglrt::configured<::hglrt::set<::hgraph::Int>>> members_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
        {
            ::hglrt::publish(out_, ::hgl::demo_hgl::configurations_hgl::m_::member_of_hgl(::hglrt::checked_whole(x_hgl), members_hgl.value().held));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::checked", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hgraph::wire<lifted_00_>(wiring_, x_hgl, ::hglrt::configured<::hglrt::set<::hgraph::Int>>{static_cast<::hglrt::set<::hgraph::Int>>(::hglrt::set<::hgraph::Int>{1, 2})});
    }
};
}  // namespace n_::checked_hgl
namespace w_
{
// checked(x: i64) -> bool (graph), module demo.configurations, line 420
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> checked_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::checked_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

// looked(x: str, book: dict<str, i64>) -> i64 (`const fn`), module demo.configurations, line 422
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
// booked(x: str) -> i64 (graph), module demo.configurations, line 428
struct impl_
{
    // The call of `looked` on line 428, lifted (FN-6).
    struct lifted_00_
    {
        static constexpr auto name = "demo.configurations:looked";
        static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Str>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"book", ::hglrt::configured<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>> book_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hgl::demo_hgl::configurations_hgl::m_::looked_hgl(::hglrt::checked_whole(x_hgl), book_hgl.value().held));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::booked", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hgraph::wire<lifted_00_>(wiring_, x_hgl, ::hglrt::configured<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{static_cast<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>(::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"a"}, 1}}))});
    }
};
}  // namespace n_::booked_hgl
namespace w_
{
// booked(x: str) -> i64 (graph), module demo.configurations, line 428
::hgraph::Port<::hgraph::TS<::hgraph::Int>> booked_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::booked_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

namespace n_::summed_hgl
{
// summed(key: str, const members: set<i64>) -> i64 (node), module demo.configurations, line 431
struct impl_
{
    static constexpr auto name = "demo.configurations::summed";

    static void eval([[maybe_unused]] ::hgraph::In<"key", ::hgraph::TS<::hgraph::Str>> key_hgl, [[maybe_unused]] ::hgraph::Scalar<"members", ::hglrt::configured<::hglrt::set<::hgraph::Int>>> members_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 432 (TIME-3)
        {
            [[maybe_unused]] ::hgraph::Int n_hgl = 0;
            for ([[maybe_unused]] const ::hgraph::Int& m_hgl : members_hgl.value().held)
            {
                n_hgl = ::hglrt::add__i64_i64(n_hgl, m_hgl);
            }
            ::hglrt::publish(out_, n_hgl);
            return;
        }
    }
};
}  // namespace n_::summed_hgl
namespace w_
{
// summed(key: str, const members: set<i64>) -> i64 (node), module demo.configurations, line 431
::hgraph::Port<::hgraph::TS<::hgraph::Int>> summed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, const ::hglrt::set<::hgraph::Int>& members_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::summed_hgl::impl_>(wiring_, key_hgl, ::hglrt::configured<::hglrt::set<::hgraph::Int>>{members_hgl});
}
}  // namespace w_

namespace n_::fallback_hgl
{
// fallback(key: str, const values: list<i64>) -> i64 (node), module demo.configurations, line 439
struct impl_
{
    static constexpr auto name = "demo.configurations::fallback";

    static void eval([[maybe_unused]] ::hgraph::In<"key", ::hgraph::TS<::hgraph::Str>> key_hgl, [[maybe_unused]] ::hgraph::Scalar<"values", ::hglrt::list<::hgraph::Int>> values_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 440 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::item(values_hgl.value(), 0));
            return;
        }
    }
};
}  // namespace n_::fallback_hgl
namespace w_
{
// fallback(key: str, const values: list<i64>) -> i64 (node), module demo.configurations, line 439
::hgraph::Port<::hgraph::TS<::hgraph::Int>> fallback_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, const ::hglrt::list<::hgraph::Int>& values_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::fallback_hgl::impl_>(wiring_, key_hgl, values_hgl);
}
}  // namespace w_

namespace n_::branch_hgl
{
// branch(flag: bool, key: str, const members: set<i64>) -> i64 (graph), module demo.configurations, line 443
struct impl_
{
    // The `if` on line 444 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.configurations:if on line 444";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, [[maybe_unused]] ::hgraph::Scalar<"members", ::hglrt::configured<::hglrt::set<::hgraph::Int>>> members_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::summed_hgl(wiring_, key_hgl, members_hgl.value().held));
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.configurations:if on line 444";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, [[maybe_unused]] ::hgraph::Scalar<"members", ::hglrt::configured<::hglrt::set<::hgraph::Int>>> members_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::fallback_hgl(wiring_, key_hgl, ::hglrt::list<::hgraph::Int>{7}));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, [[maybe_unused]] const ::hglrt::set<::hgraph::Int>& members_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{key_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_.shapes, ::hglrt::configured<::hglrt::set<::hgraph::Int>>{members_hgl})});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_.shapes, ::hglrt::configured<::hglrt::set<::hgraph::Int>>{members_hgl})});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, [[maybe_unused]] const ::hglrt::set<::hgraph::Int>& members_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.configurations::branch", call_site_};
        return body_(wiring_, flag_hgl, key_hgl, members_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, [[maybe_unused]] const ::hglrt::set<::hgraph::Int>& members_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return switch_00_::wire_(wiring_, flag_hgl, key_hgl, members_hgl);
    }
};
}  // namespace n_::branch_hgl
namespace w_
{
// branch(flag: bool, key: str, const members: set<i64>) -> i64 (graph), module demo.configurations, line 443
::hgraph::Port<::hgraph::TS<::hgraph::Int>> branch_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, const ::hglrt::set<::hgraph::Int>& members_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::branch_hgl::impl_::compose(wiring_, flag_hgl, key_hgl, members_hgl, call_site_);
}
}  // namespace w_

}  // namespace hgl::demo_hgl::configurations_hgl::m_

namespace hgl::demo_hgl::configurations_hgl::m_::t_
{

void sources_are_given_a_set_and_a_dictionary_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_01_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto port_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::from_members_hgl(wiring_, ::hglrt::set<::hgraph::Int>{7});
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_00_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_02_ = ::hglrt::testing::Timed<::hgraph::Int>{{{::hglrt::testing::TraceKey{::hgraph::TimeDelta{1000000}}, 7}}};
        ::hglrt::testing::expect_same(left_01_, right_02_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto port_03_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::from_book_hgl(wiring_, ::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"a"}, 7}}));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Timed<::hgraph::Int>{{{::hglrt::testing::TraceKey{::hgraph::TimeDelta{1000000}}, 7}}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void nodes_are_given_any_value_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        const auto port_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::shifted_hgl(wiring_, input_00_, ::std::tuple<::hgraph::Int, ::hgraph::Int>{10, 100});
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{111};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_04_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        const ::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl argument_06_ = ::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl{::hglrt::list<::hgraph::Int>{5}, 1};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const auto argument_07_ = input_05_;
        const ::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl argument_08_ = argument_06_;
        const auto port_09_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::first_hgl(wiring_, argument_07_, argument_08_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_09_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::hgraph::Int>{6};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_018_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_012_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hgl::demo_hgl::configurations_hgl::m_::Noted_hgl argument_014_ = ::hgl::demo_hgl::configurations_hgl::m_::Noted_hgl{10, ::std::nullopt};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_013_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_012_, start_));
        const auto argument_015_ = input_013_;
        const ::hgl::demo_hgl::configurations_hgl::m_::Noted_hgl argument_016_ = argument_014_;
        const auto port_017_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::noted_bid_hgl(wiring_, argument_015_, argument_016_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_017_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_019_ = ::hglrt::testing::Dense<::hgraph::Int>{11};
        ::hglrt::testing::expect_same(left_018_, right_019_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_022_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_020_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        const auto port_021_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::nudged_hgl(wiring_, input_020_, ::std::nullopt);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_021_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_023_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        ::hglrt::testing::expect_same(left_022_, right_023_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_026_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_024_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        const auto port_025_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::nudged_hgl(wiring_, input_024_, 5);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_025_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_027_ = ::hglrt::testing::Dense<::hgraph::Int>{6};
        ::hglrt::testing::expect_same(left_026_, right_027_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_034_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_028_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl argument_030_ = ::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl{::hglrt::list<::hgraph::Int>{5}, 2};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_029_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_028_, start_));
        const auto argument_031_ = input_029_;
        const ::std::optional<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl> argument_032_ = argument_030_;
        const auto port_033_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::held_or_hgl(wiring_, argument_031_, argument_032_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_033_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_035_ = ::hglrt::testing::Dense<::hgraph::Int>{3};
        ::hglrt::testing::expect_same(left_034_, right_035_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_038_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_036_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        const auto port_037_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::held_or_hgl(wiring_, input_036_, ::std::nullopt);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_037_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_039_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        ::hglrt::testing::expect_same(left_038_, right_039_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_042_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_040_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        const auto port_041_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::pair_or_hgl(wiring_, input_040_, ::std::tuple<::hgraph::Int, ::hgraph::Int>{5, 6});
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_041_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_043_ = ::hglrt::testing::Dense<::hgraph::Int>{6};
        ::hglrt::testing::expect_same(left_042_, right_043_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_046_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_044_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        const auto port_045_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::pair_or_hgl(wiring_, input_044_, ::std::nullopt);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_045_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_047_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        ::hglrt::testing::expect_same(left_046_, right_047_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_054_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_048_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hglrt::list<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl> argument_050_ = ::hglrt::list<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl>{::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl{::hglrt::list<::hgraph::Int>{}, 4}};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_049_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_048_, start_));
        const auto argument_051_ = input_049_;
        const ::hglrt::list<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl> argument_052_ = argument_050_;
        const auto port_053_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::held_first_hgl(wiring_, argument_051_, argument_052_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_053_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_055_ = ::hglrt::testing::Dense<::hgraph::Int>{5};
        ::hglrt::testing::expect_same(left_054_, right_055_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_062_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_056_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl argument_058_ = ::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl{::hglrt::set<::hgraph::Int>{1}, 2};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_057_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_056_, start_));
        const auto argument_059_ = input_057_;
        const ::std::optional<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl> argument_060_ = argument_058_;
        const auto port_061_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::tagged_or_hgl(wiring_, argument_059_, argument_060_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_061_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_063_ = ::hglrt::testing::Dense<::hgraph::Int>{3};
        ::hglrt::testing::expect_same(left_062_, right_063_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_066_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_064_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        const auto port_065_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::tagged_or_hgl(wiring_, input_064_, ::std::nullopt);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_065_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_067_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        ::hglrt::testing::expect_same(left_066_, right_067_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_074_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_068_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl argument_070_ = ::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl{::hglrt::set<::hgraph::Int>{1}, 4};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_069_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_068_, start_));
        const auto argument_071_ = input_069_;
        const ::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl argument_072_ = argument_070_;
        const auto port_073_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::tagged_value_hgl(wiring_, argument_071_, argument_072_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_073_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_075_ = ::hglrt::testing::Dense<::hgraph::Int>{5};
        ::hglrt::testing::expect_same(left_074_, right_075_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_082_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_076_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hglrt::list<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl> argument_078_ = ::hglrt::list<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl>{::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl{::hglrt::set<::hgraph::Int>{}, 4}};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_077_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_076_, start_));
        const auto argument_079_ = input_077_;
        const ::hglrt::list<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl> argument_080_ = argument_078_;
        const auto port_081_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::tagged_first_hgl(wiring_, argument_079_, argument_080_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_081_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_083_ = ::hglrt::testing::Dense<::hgraph::Int>{5};
        ::hglrt::testing::expect_same(left_082_, right_083_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_086_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_084_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        const auto port_085_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::paired_hgl(wiring_, input_084_, ::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Int>>{::std::tuple<::hgraph::Int, ::hgraph::Int>{5, 6}});
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_085_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_087_ = ::hglrt::testing::Dense<::hgraph::Int>{7};
        ::hglrt::testing::expect_same(left_086_, right_087_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_090_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_088_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        const auto port_089_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::fixed_hgl(wiring_, input_088_, ::std::array<::hgraph::Int, 2>{5, 6});
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_089_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_091_ = ::hglrt::testing::Dense<::hgraph::Int>{7};
        ::hglrt::testing::expect_same(left_090_, right_091_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_094_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_092_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        const auto port_093_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::fixed_or_hgl(wiring_, input_092_, ::std::array<::hgraph::Int, 2>{5, 6});
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_093_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_095_ = ::hglrt::testing::Dense<::hgraph::Int>{7};
        ::hglrt::testing::expect_same(left_094_, right_095_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_098_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_096_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        const auto port_097_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::fixed_or_hgl(wiring_, input_096_, ::std::nullopt);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_097_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_099_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        ::hglrt::testing::expect_same(left_098_, right_099_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_0102_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_0100_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        const auto port_0101_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::nested_parts_hgl(wiring_, input_0100_, ::std::tuple<::hgraph::Int, ::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>>{10, ::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>{::std::tuple<::hgraph::Int, ::hgraph::Str>{2, ::hgraph::Str{"a"}}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{100, ::hgraph::Str{"b"}}}});
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_0101_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_0103_ = ::hglrt::testing::Dense<::hgraph::Int>{111};
        ::hglrt::testing::expect_same(left_0102_, right_0103_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_0106_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_0104_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        const auto port_0105_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::nullable_part_hgl(wiring_, input_0104_, ::std::tuple<::std::optional<::std::tuple<::hgraph::Int, ::hgraph::Int>>, ::hgraph::Int>{::std::tuple<::hgraph::Int, ::hgraph::Int>{5, 6}, 7});
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_0105_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_0107_ = ::hglrt::testing::Dense<::hgraph::Int>{8};
        ::hglrt::testing::expect_same(left_0106_, right_0107_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_0110_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_0108_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        const auto port_0109_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::nullable_part_hgl(wiring_, input_0108_, ::std::tuple<::std::optional<::std::tuple<::hgraph::Int, ::hgraph::Int>>, ::hgraph::Int>{::std::nullopt, 9});
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_0109_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_0111_ = ::hglrt::testing::Dense<::hgraph::Int>{10};
        ::hglrt::testing::expect_same(left_0110_, right_0111_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_0114_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_0112_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        const auto port_0113_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::opaque_part_hgl(wiring_, input_0112_, ::std::tuple<::hglrt::set<::hgraph::Int>, ::hgraph::Int>{::hglrt::set<::hgraph::Int>{2}, 4});
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_0113_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_0115_ = ::hglrt::testing::Dense<::hgraph::Int>{5};
        ::hglrt::testing::expect_same(left_0114_, right_0115_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_0122_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_0116_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hglrt::error argument_0118_ = ::hglrt::make_error(::hgraph::Str{"bad"}, ::std::nullopt);
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_0117_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_0116_, start_));
        const auto argument_0119_ = input_0117_;
        const ::hglrt::error argument_0120_ = argument_0118_;
        const auto port_0121_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::failed_label_hgl(wiring_, argument_0119_, argument_0120_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_0121_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_0123_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"bad"}};
        ::hglrt::testing::expect_same(left_0122_, right_0123_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_0130_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_0124_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hglrt::error argument_0126_ = ::hglrt::make_error(::hgraph::Str{"bad"}, ::hgraph::Str{"c"});
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_0125_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_0124_, start_));
        const auto argument_0127_ = input_0125_;
        const ::hglrt::error argument_0128_ = argument_0126_;
        const auto port_0129_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::failed_label_hgl(wiring_, argument_0127_, argument_0128_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_0129_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_0131_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"c:bad"}};
        ::hglrt::testing::expect_same(left_0130_, right_0131_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_0138_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_0132_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hglrt::error argument_0134_ = ::hglrt::make_error(::hgraph::Str{"bad"}, ::std::nullopt);
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_0133_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_0132_, start_));
        const auto argument_0135_ = input_0133_;
        const ::std::optional<::hglrt::error> argument_0136_ = argument_0134_;
        const auto port_0137_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::error_or_hgl(wiring_, argument_0135_, argument_0136_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_0137_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_0139_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"bad"}};
        ::hglrt::testing::expect_same(left_0138_, right_0139_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_0142_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_0140_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        const auto port_0141_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::error_or_hgl(wiring_, input_0140_, ::std::nullopt);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_0141_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_0143_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"none"}};
        ::hglrt::testing::expect_same(left_0142_, right_0143_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_0150_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_0144_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hglrt::list<::hglrt::error> argument_0146_ = ::hglrt::list<::hglrt::error>{::hglrt::make_error(::hgraph::Str{"first"}, ::hgraph::Str{"c"})};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_0145_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_0144_, start_));
        const auto argument_0147_ = input_0145_;
        const ::hglrt::list<::hglrt::error> argument_0148_ = argument_0146_;
        const auto port_0149_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::errors_first_hgl(wiring_, argument_0147_, argument_0148_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_0149_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_0151_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"first"}};
        ::hglrt::testing::expect_same(left_0150_, right_0151_);
    }();
}

void configurations_that_differ_are_two_nodes_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        const auto port_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::both_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{35};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Bool>{true}, start_));
        const auto port_05_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::holders_hgl(wiring_, input_04_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_05_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{66};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_08_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        const auto port_09_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::error_codes_hgl(wiring_, input_08_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_09_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"a:bad|b:bad"}};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_014_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_012_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        const auto port_013_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::signs_hgl(wiring_, input_012_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_013_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_015_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_014_, right_015_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_018_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_016_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        const auto port_017_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::part_signs_hgl(wiring_, input_016_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_017_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_019_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_018_, right_019_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_022_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_020_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        const auto port_021_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::pair_signs_hgl(wiring_, input_020_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_021_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_023_ = ::hglrt::testing::Dense<::hgraph::Int>{213};
        ::hglrt::testing::expect_same(left_022_, right_023_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_026_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_024_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        const auto port_025_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::list_signs_hgl(wiring_, input_024_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_025_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_027_ = ::hglrt::testing::Dense<::hgraph::Int>{213};
        ::hglrt::testing::expect_same(left_026_, right_027_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_030_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_028_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        const auto port_029_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::nullable_signs_hgl(wiring_, input_028_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_029_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_031_ = ::hglrt::testing::Dense<::hgraph::Int>{213};
        ::hglrt::testing::expect_same(left_030_, right_031_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_034_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_032_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        const auto port_033_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::nested_signs_hgl(wiring_, input_032_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_033_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_035_ = ::hglrt::testing::Dense<::hgraph::Int>{213};
        ::hglrt::testing::expect_same(left_034_, right_035_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_038_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_036_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        const auto port_037_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::lifted_pair_signs_hgl(wiring_, input_036_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_037_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_039_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_038_, right_039_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_042_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_040_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        const auto port_041_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::scale_pair_signs_hgl(wiring_, input_040_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_041_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_043_ = ::hglrt::testing::Dense<::hgraph::Int>{213};
        ::hglrt::testing::expect_same(left_042_, right_043_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_046_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_044_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        const auto port_045_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::scale_list_signs_hgl(wiring_, input_044_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_045_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_047_ = ::hglrt::testing::Dense<::hgraph::Int>{213};
        ::hglrt::testing::expect_same(left_046_, right_047_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_050_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_048_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        const auto port_049_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::native_signs_hgl(wiring_, input_048_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_049_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_051_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_050_, right_051_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_054_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_052_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        const auto port_053_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::bundle_signs_hgl(wiring_, input_052_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_053_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_055_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_054_, right_055_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_058_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_056_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        const auto port_057_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::nested_bundle_signs_hgl(wiring_, input_056_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_057_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_059_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_058_, right_059_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_062_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_060_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        const auto port_061_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::lifted_bundle_signs_hgl(wiring_, input_060_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_061_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_063_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_062_, right_063_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_066_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_064_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        const auto port_065_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::tagged_signs_hgl(wiring_, input_064_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_065_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_067_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_066_, right_067_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_070_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_068_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        const auto port_069_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::lifted_signs_hgl(wiring_, input_068_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_069_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_071_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_070_, right_071_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_074_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_072_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        const auto port_073_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::captured_signs_hgl(wiring_, input_072_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_073_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_075_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_074_, right_075_);
    }();
}

void equal_configurations_are_one_node_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{7, ::std::nullopt};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::equal_marks_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{7, ::std::nullopt};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_016_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_09_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true};
        const auto trace_011_ = ::hglrt::testing::Dense<::hgraph::Int>{7, ::std::nullopt};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_010_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_09_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_012_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_011_, start_));
        const auto argument_013_ = input_010_;
        const auto argument_014_ = input_012_;
        const auto port_015_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::equal_errors_hgl(wiring_, argument_013_, argument_014_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_015_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_017_ = ::hglrt::testing::Dense<::hgraph::Int>{7, ::std::nullopt};
        ::hglrt::testing::expect_same(left_016_, right_017_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_025_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_018_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true};
        const auto trace_020_ = ::hglrt::testing::Dense<::hgraph::Int>{7, ::std::nullopt};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_019_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_018_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_021_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_020_, start_));
        const auto argument_022_ = input_019_;
        const auto argument_023_ = input_021_;
        const auto port_024_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::other_errors_hgl(wiring_, argument_022_, argument_023_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_024_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_026_ = ::hglrt::testing::Dense<::hgraph::Int>{7, 7};
        ::hglrt::testing::expect_same(left_025_, right_026_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_034_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_027_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true};
        const auto trace_029_ = ::hglrt::testing::Dense<::hgraph::Int>{7, ::std::nullopt};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_028_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_027_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_030_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_029_, start_));
        const auto argument_031_ = input_028_;
        const auto argument_032_ = input_030_;
        const auto port_033_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::equal_nans_hgl(wiring_, argument_031_, argument_032_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_033_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_035_ = ::hglrt::testing::Dense<::hgraph::Int>{7, ::std::nullopt};
        ::hglrt::testing::expect_same(left_034_, right_035_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_043_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_036_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true};
        const auto trace_038_ = ::hglrt::testing::Dense<::hgraph::Int>{7, ::std::nullopt};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_037_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_036_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_039_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_038_, start_));
        const auto argument_040_ = input_037_;
        const auto argument_041_ = input_039_;
        const auto port_042_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::other_zeros_hgl(wiring_, argument_040_, argument_041_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_042_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_044_ = ::hglrt::testing::Dense<::hgraph::Int>{7, 7};
        ::hglrt::testing::expect_same(left_043_, right_044_);
    }();
}

void lifted_calls_and_branches_are_given_any_value_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 3}, start_));
        const auto port_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::checked_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Str>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_str_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"a"}, ::hgraph::Str{"b"}}, start_));
        const auto port_05_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::booked_hgl(wiring_, input_04_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_05_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{1, ::hglrt::neg__i64(1)};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_017_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_08_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false};
        const auto trace_010_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"a"}, ::hgraph::Str{"b"}};
        const ::hglrt::set<::hgraph::Int> argument_012_ = ::hglrt::set<::hgraph::Int>{1, 2};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_09_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_08_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Str>> input_011_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_str_hgl(wiring_, ::hglrt::testing::replay_items(trace_010_, start_));
        const auto argument_013_ = input_09_;
        const auto argument_014_ = input_011_;
        const ::hglrt::set<::hgraph::Int> argument_015_ = argument_012_;
        const auto port_016_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::branch_hgl(wiring_, argument_013_, argument_014_, argument_015_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_016_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_018_ = ::hglrt::testing::Dense<::hgraph::Int>{3, 7};
        ::hglrt::testing::expect_same(left_017_, right_018_);
    }();
}

}  // namespace hgl::demo_hgl::configurations_hgl::m_::t_

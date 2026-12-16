// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-configurations.h"
#include "mod-core.h"

namespace hgl::demo_hgl::configurations_hgl::m_
{

// pair_over(x: f64, by: tuple<f64, f64>) -> bool (`const fn`), module demo.configurations, line 262
::hgraph::Bool pair_over_hgl([[maybe_unused]] ::hgraph::Float x_hgl, [[maybe_unused]] const ::std::tuple<::hgraph::Float, ::hgraph::Float>& by_hgl)
{
    return ::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d61_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(x_hgl, ::std::get<1>(by_hgl)), 0.0);
}

namespace n_::lifted_pair_signs_hgl
{
// lifted_pair_signs(x: f64) -> bool (graph), module demo.configurations, line 264
struct impl_
{
    // The call of `pair_over` on line 264, lifted (FN-6).
    struct lifted_00_
    {
        static constexpr auto name = "demo.configurations:pair_over";
        static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::std::tuple<::hgraph::Float, ::hgraph::Float>> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
        {
            out_.set(::hgl::demo_hgl::configurations_hgl::m_::pair_over_hgl(::hglrt::checked_value(x_hgl), by_hgl.value()));
            return;
        }
    };

    // The call of `pair_over` on line 264, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto name = "demo.configurations:pair_over";
        static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::std::tuple<::hgraph::Float, ::hgraph::Float>> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
        {
            out_.set(::hgl::demo_hgl::configurations_hgl::m_::pair_over_hgl(::hglrt::checked_value(x_hgl), by_hgl.value()));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
    {
        return [&] { const auto argument_02_ = ::hgraph::wire<lifted_00_>(wiring_, x_hgl, static_cast<::std::tuple<::hgraph::Float, ::hgraph::Float>>(::std::tuple<::hgraph::Float, ::hgraph::Float>{1.0, ::hglrt::neg__f64(0.0)})); const auto argument_03_ = ::hgraph::wire<lifted_01_>(wiring_, x_hgl, static_cast<::std::tuple<::hgraph::Float, ::hgraph::Float>>(::std::tuple<::hgraph::Float, ::hgraph::Float>{1.0, 0.0})); return ::hgl::demo_hgl::configurations_hgl::m_::w_::differ_hgl(wiring_, argument_02_, argument_03_); }();
    }
};
}  // namespace n_::lifted_pair_signs_hgl
namespace w_
{
// lifted_pair_signs(x: f64) -> bool (graph), module demo.configurations, line 264
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> lifted_pair_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::lifted_pair_signs_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

namespace n_::scale_pair_weight_hgl
{
// scale_pair_weight(x: f64, of: tuple<Scale, f64>) -> i64 (node), module demo.configurations, line 269
struct impl_
{
    static constexpr auto name = "demo.configurations::scale_pair_weight";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::In<"of", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Float>>>> of_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 270 (TIME-3)
        if (::hglrt::fn_valid(::hglrt::child<0>(::hglrt::child<0>(of_hgl))) && ::hglrt::fn_valid(::hglrt::child<1>(of_hgl)))
        {
            [[maybe_unused]] ::hgraph::Int n_hgl = 0;
            if (::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d61_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_value(x_hgl), ::hglrt::checked_value(::hglrt::child<0>(::hglrt::child<0>(of_hgl)))), 0.0))
            {
                n_hgl = ::hglrt::add__i64_i64(n_hgl, 1);
            }
            if (::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d61_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_value(x_hgl), ::hglrt::checked_value(::hglrt::child<1>(of_hgl))), 0.0))
            {
                n_hgl = ::hglrt::add__i64_i64(n_hgl, 2);
            }
            out_.set(n_hgl);
            return;
        }
    }
};
}  // namespace n_::scale_pair_weight_hgl
namespace w_
{
// scale_pair_weight(x: f64, of: tuple<Scale, f64>) -> i64 (node), module demo.configurations, line 269
::hgraph::Port<::hgraph::TS<::hgraph::Int>> scale_pair_weight_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Float>>>> of_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::scale_pair_weight_hgl::impl_>(wiring_, x_hgl, of_hgl);
}
}  // namespace w_

namespace n_::scale_list_weight_hgl
{
// scale_list_weight(x: f64, of: list<Scale, 2>) -> i64 (node), module demo.configurations, line 278
struct impl_
{
    static constexpr auto name = "demo.configurations::scale_list_weight";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::In<"of", ::hgraph::TSL<::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>, 2>> of_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 279 (TIME-3)
        if (::hglrt::fn_valid(::hglrt::child<0>(::hglrt::child(of_hgl, 0, ::std::source_location::current()))) && ::hglrt::fn_valid(::hglrt::child<0>(::hglrt::child(of_hgl, 1, ::std::source_location::current()))))
        {
            [[maybe_unused]] ::hgraph::Int n_hgl = 0;
            if (::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d61_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_value(x_hgl), (::hglrt::checked_whole(::hglrt::child(of_hgl, 0))).factor_hgl), 0.0))
            {
                n_hgl = ::hglrt::add__i64_i64(n_hgl, 1);
            }
            if (::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d61_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_value(x_hgl), (::hglrt::checked_whole(::hglrt::child(of_hgl, 1))).factor_hgl), 0.0))
            {
                n_hgl = ::hglrt::add__i64_i64(n_hgl, 2);
            }
            out_.set(n_hgl);
            return;
        }
    }
};
}  // namespace n_::scale_list_weight_hgl
namespace w_
{
// scale_list_weight(x: f64, of: list<Scale, 2>) -> i64 (node), module demo.configurations, line 278
::hgraph::Port<::hgraph::TS<::hgraph::Int>> scale_list_weight_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::hgraph::Port<::hgraph::TSL<::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>, 2>> of_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::scale_list_weight_hgl::impl_>(wiring_, x_hgl, of_hgl);
}
}  // namespace w_

namespace n_::scale_pair_signs_hgl
{
// scale_pair_signs(x: f64) -> i64 (graph), module demo.configurations, line 287
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
    {
        return [&] { const auto argument_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::scale_pair_weight_hgl(wiring_, x_hgl, ::hglrt::constant<::std::tuple<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, ::hgraph::Float>, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Float>>>>(wiring_, ::std::tuple<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, ::hgraph::Float>{::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{0.0, ::hgraph::Str{"z"}}, 0.0})); const auto argument_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::scale_pair_weight_hgl(wiring_, x_hgl, ::hglrt::constant<::std::tuple<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, ::hgraph::Float>, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Float>>>>(wiring_, ::std::tuple<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, ::hgraph::Float>{::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{0.0, ::hgraph::Str{"z"}}, ::hglrt::neg__f64(0.0)})); const auto argument_02_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::scale_pair_weight_hgl(wiring_, x_hgl, ::hglrt::constant<::std::tuple<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, ::hgraph::Float>, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Float>>>>(wiring_, ::std::tuple<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, ::hgraph::Float>{::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{::hglrt::neg__f64(0.0), ::hgraph::Str{"z"}}, 0.0})); const auto argument_03_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::scale_pair_weight_hgl(wiring_, x_hgl, ::hglrt::constant<::std::tuple<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, ::hgraph::Float>, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Float>>>>(wiring_, ::std::tuple<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, ::hgraph::Float>{::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{::hglrt::neg__f64(0.0), ::hgraph::Str{"z"}}, ::hglrt::neg__f64(0.0)})); return ::hgl::demo_hgl::configurations_hgl::m_::w_::digits_hgl(wiring_, argument_00_, argument_01_, argument_02_, argument_03_); }();
    }
};
}  // namespace n_::scale_pair_signs_hgl
namespace w_
{
// scale_pair_signs(x: f64) -> i64 (graph), module demo.configurations, line 287
::hgraph::Port<::hgraph::TS<::hgraph::Int>> scale_pair_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::scale_pair_signs_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

namespace n_::scale_list_signs_hgl
{
// scale_list_signs(x: f64) -> i64 (graph), module demo.configurations, line 295
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
    {
        return [&] { const auto argument_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::scale_list_weight_hgl(wiring_, x_hgl, ::hglrt::constant<::std::array<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, 2>, ::hgraph::TSL<::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>, 2>>(wiring_, ::std::array<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, 2>{::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{0.0, ::hgraph::Str{"z"}}, ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{0.0, ::hgraph::Str{"z"}}})); const auto argument_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::scale_list_weight_hgl(wiring_, x_hgl, ::hglrt::constant<::std::array<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, 2>, ::hgraph::TSL<::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>, 2>>(wiring_, ::std::array<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, 2>{::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{0.0, ::hgraph::Str{"z"}}, ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{::hglrt::neg__f64(0.0), ::hgraph::Str{"z"}}})); const auto argument_02_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::scale_list_weight_hgl(wiring_, x_hgl, ::hglrt::constant<::std::array<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, 2>, ::hgraph::TSL<::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>, 2>>(wiring_, ::std::array<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, 2>{::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{::hglrt::neg__f64(0.0), ::hgraph::Str{"z"}}, ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{0.0, ::hgraph::Str{"z"}}})); const auto argument_03_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::scale_list_weight_hgl(wiring_, x_hgl, ::hglrt::constant<::std::array<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, 2>, ::hgraph::TSL<::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>, 2>>(wiring_, ::std::array<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl, 2>{::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{::hglrt::neg__f64(0.0), ::hgraph::Str{"z"}}, ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl{::hglrt::neg__f64(0.0), ::hgraph::Str{"z"}}})); return ::hgl::demo_hgl::configurations_hgl::m_::w_::digits_hgl(wiring_, argument_00_, argument_01_, argument_02_, argument_03_); }();
    }
};
}  // namespace n_::scale_list_signs_hgl
namespace w_
{
// scale_list_signs(x: f64) -> i64 (graph), module demo.configurations, line 295
::hgraph::Port<::hgraph::TS<::hgraph::Int>> scale_list_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::scale_list_signs_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

namespace n_::above_hgl
{
// above(x: f64, const by: tuple<set<i64>, f64>) -> bool (node), module demo.configurations, line 306
struct impl_
{
    static constexpr auto name = "demo.configurations::above";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::hglrt::configured<::std::tuple<::hglrt::set<::hgraph::Int>, ::hgraph::Float>>> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 307 (TIME-3)
        {
            out_.set(::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d61_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_value(x_hgl), ::std::get<1>(by_hgl.value().held)), 0.0));
            return;
        }
    }
};
}  // namespace n_::above_hgl
namespace w_
{
// above(x: f64, const by: tuple<set<i64>, f64>) -> bool (node), module demo.configurations, line 306
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> above_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::std::tuple<::hglrt::set<::hgraph::Int>, ::hgraph::Float>& by_hgl)
{
    return [&]() {
        // Keep signed zeros in opaque configurations distinct (NUM-2).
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
// above_part(x: f64, const by: tuple<list<f64>, i64>) -> bool (node), module demo.configurations, line 310
struct impl_
{
    static constexpr auto name = "demo.configurations::above_part";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::std::tuple<::hglrt::list<::hgraph::Float>, ::hgraph::Int>> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 311 (TIME-3)
        {
            out_.set(::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d61_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_value(x_hgl), ::hglrt::item(::std::get<0>(by_hgl.value()), 0)), 0.0));
            return;
        }
    }
};
}  // namespace n_::above_part_hgl
namespace w_
{
// above_part(x: f64, const by: tuple<list<f64>, i64>) -> bool (node), module demo.configurations, line 310
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> above_part_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::std::tuple<::hglrt::list<::hgraph::Float>, ::hgraph::Int>& by_hgl)
{
    return [&]() {
        // Keep signed zeros in opaque configurations distinct (NUM-2).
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
// part_signs(x: f64) -> bool (graph), module demo.configurations, line 314
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
    {
        return [&] { const auto argument_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::above_part_hgl(wiring_, x_hgl, ::std::tuple<::hglrt::list<::hgraph::Float>, ::hgraph::Int>{::hglrt::list<::hgraph::Float>{0.0}, 1}); const auto argument_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::above_part_hgl(wiring_, x_hgl, ::std::tuple<::hglrt::list<::hgraph::Float>, ::hgraph::Int>{::hglrt::list<::hgraph::Float>{::hglrt::neg__f64(0.0)}, 1}); return ::hgl::demo_hgl::configurations_hgl::m_::w_::differ_hgl(wiring_, argument_00_, argument_01_); }();
    }
};
}  // namespace n_::part_signs_hgl
namespace w_
{
// part_signs(x: f64) -> bool (graph), module demo.configurations, line 314
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> part_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::part_signs_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

namespace n_::signs_hgl
{
// signs(x: f64) -> bool (graph), module demo.configurations, line 316
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
    {
        return [&] { const auto argument_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::above_hgl(wiring_, x_hgl, ::std::tuple<::hglrt::set<::hgraph::Int>, ::hgraph::Float>{::hglrt::set<::hgraph::Int>{1}, 0.0}); const auto argument_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::above_hgl(wiring_, x_hgl, ::std::tuple<::hglrt::set<::hgraph::Int>, ::hgraph::Float>{::hglrt::set<::hgraph::Int>{1}, ::hglrt::neg__f64(0.0)}); return ::hgl::demo_hgl::configurations_hgl::m_::w_::differ_hgl(wiring_, argument_00_, argument_01_); }();
    }
};
}  // namespace n_::signs_hgl
namespace w_
{
// signs(x: f64) -> bool (graph), module demo.configurations, line 316
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::signs_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

namespace n_::over_hgl
{
// over(x: f64, const by: f64) -> bool (node), module demo.configurations, line 318
struct impl_
{
    static constexpr auto name = "demo.configurations::over";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::hgraph::Float> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 319 (TIME-3)
        {
            out_.set(::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d61_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_value(x_hgl), by_hgl.value()), 0.0));
            return;
        }
    }
};
}  // namespace n_::over_hgl
namespace w_
{
// over(x: f64, const by: f64) -> bool (node), module demo.configurations, line 318
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> over_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::hgraph::Float by_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::over_hgl::impl_>(wiring_, x_hgl, by_hgl);
}
}  // namespace w_

namespace n_::native_signs_hgl
{
// native_signs(x: f64) -> bool (graph), module demo.configurations, line 323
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
// native_signs(x: f64) -> bool (graph), module demo.configurations, line 323
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> native_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::native_signs_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

namespace n_::scaled_hgl
{
// scaled(x: f64, const s: Scale) -> bool (node), module demo.configurations, line 327
struct impl_
{
    static constexpr auto name = "demo.configurations::scaled";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"s", ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl> s_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 328 (TIME-3)
        {
            out_.set(::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d61_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_value(x_hgl), (s_hgl.value()).factor_hgl), 0.0));
            return;
        }
    }
};
}  // namespace n_::scaled_hgl
namespace w_
{
// scaled(x: f64, const s: Scale) -> bool (node), module demo.configurations, line 327
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> scaled_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl& s_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::scaled_hgl::impl_>(wiring_, x_hgl, s_hgl);
}
}  // namespace w_

namespace n_::bundle_signs_hgl
{
// bundle_signs(x: f64) -> bool (graph), module demo.configurations, line 331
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
// bundle_signs(x: f64) -> bool (graph), module demo.configurations, line 331
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> bundle_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::bundle_signs_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

namespace n_::nested_scaled_hgl
{
// nested_scaled(x: f64, const s: NestedScale) -> bool (node), module demo.configurations, line 334
struct impl_
{
    static constexpr auto name = "demo.configurations::nested_scaled";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"s", ::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl> s_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 335 (TIME-3)
        {
            out_.set(::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d61_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_value(x_hgl), ::hglrt::item((s_hgl.value()).weights_hgl, 0)), 0.0));
            return;
        }
    }
};
}  // namespace n_::nested_scaled_hgl
namespace w_
{
// nested_scaled(x: f64, const s: NestedScale) -> bool (node), module demo.configurations, line 334
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> nested_scaled_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl& s_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::nested_scaled_hgl::impl_>(wiring_, x_hgl, s_hgl);
}
}  // namespace w_

namespace n_::nested_bundle_signs_hgl
{
// nested_bundle_signs(x: f64) -> bool (graph), module demo.configurations, line 338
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
// nested_bundle_signs(x: f64) -> bool (graph), module demo.configurations, line 338
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> nested_bundle_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::nested_bundle_signs_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

// scaled_value(x: f64, s: Scale) -> bool (`const fn`), module demo.configurations, line 344
::hgraph::Bool scaled_value_hgl([[maybe_unused]] ::hgraph::Float x_hgl, [[maybe_unused]] const ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl& s_hgl)
{
    return ::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d61_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(x_hgl, (s_hgl).factor_hgl), 0.0);
}

namespace n_::lifted_bundle_signs_hgl
{
// lifted_bundle_signs(x: f64) -> bool (graph), module demo.configurations, line 346
struct impl_
{
    // The call of `scaled_value` on line 348, lifted (FN-6).
    struct lifted_00_
    {
        static constexpr auto name = "demo.configurations:scaled_value";
        static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"s", ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl> s_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
        {
            out_.set(::hgl::demo_hgl::configurations_hgl::m_::scaled_value_hgl(::hglrt::checked_value(x_hgl), s_hgl.value()));
            return;
        }
    };

    // The call of `scaled_value` on line 349, lifted (FN-6).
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
// lifted_bundle_signs(x: f64) -> bool (graph), module demo.configurations, line 346
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> lifted_bundle_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::lifted_bundle_signs_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

namespace n_::tagged_scaled_hgl
{
// tagged_scaled(x: f64, const s: TaggedScale) -> bool (node), module demo.configurations, line 354
struct impl_
{
    static constexpr auto name = "demo.configurations::tagged_scaled";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"s", ::hglrt::configured<::hgl::demo_hgl::configurations_hgl::m_::TaggedScale_hgl>> s_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 355 (TIME-3)
        {
            out_.set(::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d61_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_value(x_hgl), (s_hgl.value().held).factor_hgl), 0.0));
            return;
        }
    }
};
}  // namespace n_::tagged_scaled_hgl
namespace w_
{
// tagged_scaled(x: f64, const s: TaggedScale) -> bool (node), module demo.configurations, line 354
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
// tagged_signs(x: f64) -> bool (graph), module demo.configurations, line 358
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
    {
        return [&] { const auto argument_00_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::tagged_scaled_hgl(wiring_, x_hgl, ::hgl::demo_hgl::configurations_hgl::m_::TaggedScale_hgl{::hglrt::set<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{1}}, 0.0}); const auto argument_01_ = ::hgl::demo_hgl::configurations_hgl::m_::w_::tagged_scaled_hgl(wiring_, x_hgl, ::hgl::demo_hgl::configurations_hgl::m_::TaggedScale_hgl{::hglrt::set<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{1}}, ::hglrt::neg__f64(0.0)}); return ::hgl::demo_hgl::configurations_hgl::m_::w_::differ_hgl(wiring_, argument_00_, argument_01_); }();
    }
};
}  // namespace n_::tagged_signs_hgl
namespace w_
{
// tagged_signs(x: f64) -> bool (graph), module demo.configurations, line 358
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> tagged_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::tagged_signs_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

// over_value(x: f64, by: f64) -> bool (`const fn`), module demo.configurations, line 364
::hgraph::Bool over_value_hgl([[maybe_unused]] ::hgraph::Float x_hgl, [[maybe_unused]] ::hgraph::Float by_hgl)
{
    return ::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d61_::of_f64_hgl(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(x_hgl, by_hgl), 0.0);
}

namespace n_::lifted_signs_hgl
{
// lifted_signs(x: f64) -> bool (graph), module demo.configurations, line 366
struct impl_
{
    // The call of `over_value` on line 366, lifted (FN-6).
    struct lifted_00_
    {
        static constexpr auto name = "demo.configurations:over_value";
        static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Float>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::hgraph::Float> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
        {
            out_.set(::hgl::demo_hgl::configurations_hgl::m_::over_value_hgl(::hglrt::checked_value(x_hgl), by_hgl.value()));
            return;
        }
    };

    // The call of `over_value` on line 366, lifted (FN-6).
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
// lifted_signs(x: f64) -> bool (graph), module demo.configurations, line 366
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> lifted_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::lifted_signs_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

namespace n_::captured_over_hgl
{
// captured_over(x: f64, const by: f64) -> bool (graph), module demo.configurations, line 369
struct impl_
{
    // The `capture` of `over` on line 369 (ERR-7): the graph hgraph's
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
// captured_over(x: f64, const by: f64) -> bool (graph), module demo.configurations, line 369
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> captured_over_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::hgraph::Float by_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::captured_over_hgl::impl_::compose(wiring_, x_hgl, by_hgl);
}
}  // namespace w_

namespace n_::captured_signs_hgl
{
// captured_signs(x: f64) -> bool (graph), module demo.configurations, line 371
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
// captured_signs(x: f64) -> bool (graph), module demo.configurations, line 371
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> captured_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::captured_signs_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

// member_of(x: i64, members: set<i64>) -> bool (`const fn`), module demo.configurations, line 374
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
// checked(x: i64) -> bool (graph), module demo.configurations, line 381
struct impl_
{
    // The call of `member_of` on line 381, lifted (FN-6).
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
// checked(x: i64) -> bool (graph), module demo.configurations, line 381
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> checked_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::checked_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

// looked(x: str, book: dict<str, i64>) -> i64 (`const fn`), module demo.configurations, line 383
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
// booked(x: str) -> i64 (graph), module demo.configurations, line 389
struct impl_
{
    // The call of `looked` on line 389, lifted (FN-6).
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
// booked(x: str) -> i64 (graph), module demo.configurations, line 389
::hgraph::Port<::hgraph::TS<::hgraph::Int>> booked_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> x_hgl)
{
    return ::hgl::demo_hgl::configurations_hgl::m_::n_::booked_hgl::impl_::compose(wiring_, x_hgl);
}
}  // namespace w_

namespace n_::summed_hgl
{
// summed(key: str, const members: set<i64>) -> i64 (node), module demo.configurations, line 392
struct impl_
{
    static constexpr auto name = "demo.configurations::summed";

    static void eval([[maybe_unused]] ::hgraph::In<"key", ::hgraph::TS<::hgraph::Str>> key_hgl, [[maybe_unused]] ::hgraph::Scalar<"members", ::hglrt::configured<::hglrt::set<::hgraph::Int>>> members_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 393 (TIME-3)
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
// summed(key: str, const members: set<i64>) -> i64 (node), module demo.configurations, line 392
::hgraph::Port<::hgraph::TS<::hgraph::Int>> summed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, const ::hglrt::set<::hgraph::Int>& members_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::summed_hgl::impl_>(wiring_, key_hgl, ::hglrt::configured<::hglrt::set<::hgraph::Int>>{members_hgl});
}
}  // namespace w_

namespace n_::fallback_hgl
{
// fallback(key: str, const values: list<i64>) -> i64 (node), module demo.configurations, line 400
struct impl_
{
    static constexpr auto name = "demo.configurations::fallback";

    static void eval([[maybe_unused]] ::hgraph::In<"key", ::hgraph::TS<::hgraph::Str>> key_hgl, [[maybe_unused]] ::hgraph::Scalar<"values", ::hglrt::list<::hgraph::Int>> values_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 401 (TIME-3)
        {
            out_.set(::hglrt::item(values_hgl.value(), 0));
            return;
        }
    }
};
}  // namespace n_::fallback_hgl
namespace w_
{
// fallback(key: str, const values: list<i64>) -> i64 (node), module demo.configurations, line 400
::hgraph::Port<::hgraph::TS<::hgraph::Int>> fallback_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, const ::hglrt::list<::hgraph::Int>& values_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::fallback_hgl::impl_>(wiring_, key_hgl, values_hgl);
}
}  // namespace w_

namespace n_::branch_hgl
{
// branch(flag: bool, key: str, const members: set<i64>) -> i64 (graph), module demo.configurations, line 404
struct impl_
{
    // The `if` on line 405 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.configurations:if on line 405";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, [[maybe_unused]] ::hgraph::Scalar<"members", ::hglrt::configured<::hglrt::set<::hgraph::Int>>> members_hgl)
            {
                return ::hgl::demo_hgl::configurations_hgl::m_::w_::summed_hgl(wiring_, key_hgl, members_hgl.value().held);
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.configurations:if on line 405";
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
// branch(flag: bool, key: str, const members: set<i64>) -> i64 (graph), module demo.configurations, line 404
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
        const auto left_077_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_076_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::fixed_or_hgl(wiring_, input_076_, ::std::array<::hgraph::Int, 2>{5, 6}), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_078_ = ::hglrt::testing::Dense<::hgraph::Int>{7};
        ::hglrt::testing::expect_same(left_077_, right_078_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_080_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_079_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::fixed_or_hgl(wiring_, input_079_, ::std::nullopt), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_081_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        ::hglrt::testing::expect_same(left_080_, right_081_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_083_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_082_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::nested_parts_hgl(wiring_, input_082_, ::std::tuple<::hgraph::Int, ::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>>{10, ::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>{::std::tuple<::hgraph::Int, ::hgraph::Str>{2, ::hgraph::Str{"a"}}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{100, ::hgraph::Str{"b"}}}}), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_084_ = ::hglrt::testing::Dense<::hgraph::Int>{111};
        ::hglrt::testing::expect_same(left_083_, right_084_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_086_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_085_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::nullable_part_hgl(wiring_, input_085_, ::std::tuple<::std::optional<::std::tuple<::hgraph::Int, ::hgraph::Int>>, ::hgraph::Int>{::std::tuple<::hgraph::Int, ::hgraph::Int>{5, 6}, 7}), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_087_ = ::hglrt::testing::Dense<::hgraph::Int>{8};
        ::hglrt::testing::expect_same(left_086_, right_087_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_089_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_088_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::nullable_part_hgl(wiring_, input_088_, ::std::tuple<::std::optional<::std::tuple<::hgraph::Int, ::hgraph::Int>>, ::hgraph::Int>{::std::nullopt, 9}), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_090_ = ::hglrt::testing::Dense<::hgraph::Int>{10};
        ::hglrt::testing::expect_same(left_089_, right_090_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_092_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_091_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::opaque_part_hgl(wiring_, input_091_, ::std::tuple<::hglrt::set<::hgraph::Int>, ::hgraph::Int>{::hglrt::set<::hgraph::Int>{2}, 4}), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_093_ = ::hglrt::testing::Dense<::hgraph::Int>{5};
        ::hglrt::testing::expect_same(left_092_, right_093_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_099_ = [&]() {
        const auto trace_094_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hglrt::error argument_096_ = ::hglrt::make_error(::hgraph::Str{"bad"}, ::std::nullopt);
        return ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_095_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_094_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, [&] { const auto argument_097_ = input_095_; const ::hglrt::error argument_098_ = argument_096_; return ::hgl::demo_hgl::configurations_hgl::m_::w_::failed_label_hgl(wiring_, argument_097_, argument_098_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_0100_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"bad"}};
        ::hglrt::testing::expect_same(left_099_, right_0100_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_0106_ = [&]() {
        const auto trace_0101_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hglrt::error argument_0103_ = ::hglrt::make_error(::hgraph::Str{"bad"}, ::hgraph::Str{"c"});
        return ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_0102_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_0101_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, [&] { const auto argument_0104_ = input_0102_; const ::hglrt::error argument_0105_ = argument_0103_; return ::hgl::demo_hgl::configurations_hgl::m_::w_::failed_label_hgl(wiring_, argument_0104_, argument_0105_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_0107_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"c:bad"}};
        ::hglrt::testing::expect_same(left_0106_, right_0107_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_0113_ = [&]() {
        const auto trace_0108_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hglrt::error argument_0110_ = ::hglrt::make_error(::hgraph::Str{"bad"}, ::std::nullopt);
        return ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_0109_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_0108_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, [&] { const auto argument_0111_ = input_0109_; const ::std::optional<::hglrt::error> argument_0112_ = argument_0110_; return ::hgl::demo_hgl::configurations_hgl::m_::w_::error_or_hgl(wiring_, argument_0111_, argument_0112_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_0114_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"bad"}};
        ::hglrt::testing::expect_same(left_0113_, right_0114_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_0116_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_0115_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::error_or_hgl(wiring_, input_0115_, ::std::nullopt), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_0117_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"none"}};
        ::hglrt::testing::expect_same(left_0116_, right_0117_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_0123_ = [&]() {
        const auto trace_0118_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hglrt::list<::hglrt::error> argument_0120_ = ::hglrt::list<::hglrt::error>{::hglrt::make_error(::hgraph::Str{"first"}, ::hgraph::Str{"c"})};
        return ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_0119_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_0118_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, [&] { const auto argument_0121_ = input_0119_; const ::hglrt::list<::hglrt::error> argument_0122_ = argument_0120_; return ::hgl::demo_hgl::configurations_hgl::m_::w_::errors_first_hgl(wiring_, argument_0121_, argument_0122_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_0124_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"first"}};
        ::hglrt::testing::expect_same(left_0123_, right_0124_);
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
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::part_signs_hgl(wiring_, input_012_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_014_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_013_, right_014_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_016_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_015_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::pair_signs_hgl(wiring_, input_015_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_017_ = ::hglrt::testing::Dense<::hgraph::Int>{213};
        ::hglrt::testing::expect_same(left_016_, right_017_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_019_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_018_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::list_signs_hgl(wiring_, input_018_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_020_ = ::hglrt::testing::Dense<::hgraph::Int>{213};
        ::hglrt::testing::expect_same(left_019_, right_020_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_022_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_021_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::nullable_signs_hgl(wiring_, input_021_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_023_ = ::hglrt::testing::Dense<::hgraph::Int>{213};
        ::hglrt::testing::expect_same(left_022_, right_023_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_025_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_024_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::nested_signs_hgl(wiring_, input_024_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_026_ = ::hglrt::testing::Dense<::hgraph::Int>{213};
        ::hglrt::testing::expect_same(left_025_, right_026_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_028_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_027_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::lifted_pair_signs_hgl(wiring_, input_027_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_029_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_028_, right_029_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_031_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_030_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::scale_pair_signs_hgl(wiring_, input_030_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_032_ = ::hglrt::testing::Dense<::hgraph::Int>{213};
        ::hglrt::testing::expect_same(left_031_, right_032_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_034_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_033_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::scale_list_signs_hgl(wiring_, input_033_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_035_ = ::hglrt::testing::Dense<::hgraph::Int>{213};
        ::hglrt::testing::expect_same(left_034_, right_035_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_037_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_036_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::native_signs_hgl(wiring_, input_036_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_038_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_037_, right_038_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_040_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_039_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::bundle_signs_hgl(wiring_, input_039_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_041_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_040_, right_041_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_043_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_042_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::nested_bundle_signs_hgl(wiring_, input_042_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_044_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_043_, right_044_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_046_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_045_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::lifted_bundle_signs_hgl(wiring_, input_045_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_047_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_046_, right_047_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_049_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_048_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::tagged_signs_hgl(wiring_, input_048_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_050_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_049_, right_050_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_052_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_051_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::lifted_signs_hgl(wiring_, input_051_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_053_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_052_, right_053_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_055_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_054_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{1.0}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, ::hgl::demo_hgl::configurations_hgl::m_::w_::captured_signs_hgl(wiring_, input_054_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_056_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_055_, right_056_);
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

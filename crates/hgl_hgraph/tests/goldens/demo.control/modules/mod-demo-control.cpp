// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-control.h"
#include "mod-core.h"

namespace hgl::demo_hgl::control_hgl::m_
{

namespace n_::count_publications_hgl
{
// count_publications(value: i64) -> i64 (node), module demo.control, line 8
struct impl_
{
    static constexpr auto name = "demo.control::count_publications";

    // The node's `state` and `cache` (TIME-6).
    struct state_type_
    {
        ::hgraph::Int count_hgl{};
    };

    static void start([[maybe_unused]] ::hgraph::State<state_type_> state_)
    {
        state_.set(state_type_{});
        state_type_& kept_ = state_.modify();
        [[maybe_unused]] auto& count_hgl = kept_.count_hgl;
        count_hgl = 0;
    }

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        state_type_& kept_ = state_.modify();
        [[maybe_unused]] auto& count_hgl = kept_.count_hgl;
        // when, line 10 (TIME-3)
        {
            count_hgl = ::hglrt::add__i64_i64(count_hgl, 1);
            ::hglrt::publish(out_, count_hgl);
            return;
        }
    }
};
}  // namespace n_::count_publications_hgl
}  // namespace hgl::demo_hgl::control_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::control_hgl::m_::n_::count_publications_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::control_hgl::m_::n_::count_publications_hgl::impl_::state_type_>("hgl:demo.control::count_publications.state");
    }
};

namespace hgl::demo_hgl::control_hgl::m_
{
namespace w_
{
// count_publications(value: i64) -> i64 (node), module demo.control, line 8
::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_publications_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::control_hgl::m_::n_::count_publications_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::halved_hgl
{
// halved(divisor: f64) -> f64 (node), module demo.control, line 16
struct impl_
{
    static constexpr auto name = "demo.control::halved";

    static void eval([[maybe_unused]] ::hgraph::In<"divisor", ::hgraph::TS<::hgraph::Float>> divisor_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Float>> out_)
    {
        // when, line 17 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_whole(divisor_hgl), 2.0));
            return;
        }
    }
};
}  // namespace n_::halved_hgl
namespace w_
{
// halved(divisor: f64) -> f64 (node), module demo.control, line 16
::hgraph::Port<::hgraph::TS<::hgraph::Float>> halved_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> divisor_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::control_hgl::m_::n_::halved_hgl::impl_>(wiring_, divisor_hgl);
}
}  // namespace w_

namespace n_::overflow_on_large_hgl
{
// overflow_on_large(value: i64) (node), module demo.control, line 20
struct impl_
{
    static constexpr auto name = "demo.control::overflow_on_large";

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl)
    {
        // when, line 21 (TIME-3)
        {
            [[maybe_unused]] const ::hgraph::Int checked_hgl = ::hglrt::mul__i64_i64(::hglrt::checked_whole(value_hgl), 4611686018427387904);
        }
    }
};
}  // namespace n_::overflow_on_large_hgl
namespace w_
{
// overflow_on_large(value: i64) (node), module demo.control, line 20
void overflow_on_large_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    ::hglrt::shared_node<::hgl::demo_hgl::control_hgl::m_::n_::overflow_on_large_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::bypass_ratio_hgl
{
// bypass_ratio(bypass: bool, divisor: f64) -> f64 (graph), module demo.control, line 25
struct impl_
{
    // The `if` on line 26 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 26";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Float>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> divisor_hgl)
            {
                return ::hglrt::branch_result(wiring_, divisor_hgl);
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 26";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Float>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> divisor_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hgl::demo_hgl::control_hgl::m_::w_::halved_hgl(wiring_, divisor_hgl));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Float>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> divisor_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{divisor_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Float>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Float>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Float>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> bypass_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> divisor_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::bypass_ratio", call_site_};
        return body_(wiring_, bypass_hgl, divisor_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Float>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> bypass_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> divisor_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return switch_00_::wire_(wiring_, bypass_hgl, divisor_hgl);
    }
};
}  // namespace n_::bypass_ratio_hgl
namespace w_
{
// bypass_ratio(bypass: bool, divisor: f64) -> f64 (graph), module demo.control, line 25
::hgraph::Port<::hgraph::TS<::hgraph::Float>> bypass_ratio_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> bypass_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> divisor_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::bypass_ratio_hgl::impl_::compose(wiring_, bypass_hgl, divisor_hgl, call_site_);
}
}  // namespace w_

namespace n_::guarded_hgl
{
// guarded(open: bool, value: i64) -> i64 (graph), module demo.control, line 38
struct impl_
{
    // The `if` on line 39 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 39";
            static void compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                ::hgl::demo_hgl::control_hgl::m_::w_::overflow_on_large_hgl(wiring_, value_hgl);
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 39";
            static void compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
            }
        };

        static void wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{value_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            ::hglrt::if_sink_(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_));
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::guarded", call_site_};
        return body_(wiring_, open_hgl, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        switch_00_::wire_(wiring_, open_hgl, value_hgl);
        return value_hgl;
    }
};
}  // namespace n_::guarded_hgl
namespace w_
{
// guarded(open: bool, value: i64) -> i64 (graph), module demo.control, line 38
::hgraph::Port<::hgraph::TS<::hgraph::Int>> guarded_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::guarded_hgl::impl_::compose(wiring_, open_hgl, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::three_way_hgl
{
// three_way(a: bool, b: bool, x: i64, y: i64, z: i64) -> i64 (graph), module demo.control, line 51
struct impl_
{
    // The `if` on line 52 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_01_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 52";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> z_hgl)
            {
                return ::hglrt::branch_result(wiring_, y_hgl);
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 52";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> z_hgl)
            {
                return ::hglrt::branch_result(wiring_, z_hgl);
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> z_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 2> inputs_{y_hgl.erased(), z_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    // The `if` on line 52 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 52";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> b_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> z_hgl)
            {
                return ::hglrt::branch_result(wiring_, x_hgl);
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 52";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> b_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> z_hgl)
            {
                const auto port_02_ = switch_01_::wire_(wiring_, b_hgl, y_hgl, z_hgl);
                return ::hglrt::branch_result(wiring_, port_02_);
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> b_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> z_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 4> inputs_{b_hgl.erased(), x_hgl.erased(), y_hgl.erased(), z_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> b_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> z_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::three_way", call_site_};
        return body_(wiring_, a_hgl, b_hgl, x_hgl, y_hgl, z_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> b_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> z_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_03_ = switch_00_::wire_(wiring_, a_hgl, b_hgl, x_hgl, y_hgl, z_hgl);
        return port_03_;
    }
};
}  // namespace n_::three_way_hgl
namespace w_
{
// three_way(a: bool, b: bool, x: i64, y: i64, z: i64) -> i64 (graph), module demo.control, line 51
::hgraph::Port<::hgraph::TS<::hgraph::Int>> three_way_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> b_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> z_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::three_way_hgl::impl_::compose(wiring_, a_hgl, b_hgl, x_hgl, y_hgl, z_hgl, call_site_);
}
}  // namespace w_

namespace n_::scaled_hgl
{
// scaled(open: bool, value: i64, const factor: i64) -> i64 (graph), module demo.control, line 65
struct impl_
{
    // The call of `mul_` on line 67, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.control:mul_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hglrt::mul__i64_i64(::hglrt::checked_whole(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The call of `add_` on line 67, lifted (FN-6).
    struct lifted_03_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The `if` on line 67 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 67";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Scalar<"factor", ::hgraph::Int> factor_hgl, [[maybe_unused]] ::hgraph::Scalar<"offset", ::hgraph::Int> offset_hgl)
            {
                const auto port_02_ = ::hglrt::shared_node<lifted_01_>(wiring_, value_hgl, static_cast<::hgraph::Int>(factor_hgl.value()));
                return ::hglrt::branch_result(wiring_, ::hglrt::shared_node<lifted_03_>(wiring_, port_02_, static_cast<::hgraph::Int>(offset_hgl.value())));
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 67";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Scalar<"factor", ::hgraph::Int> factor_hgl, [[maybe_unused]] ::hgraph::Scalar<"offset", ::hgraph::Int> offset_hgl)
            {
                return ::hglrt::never<::hgraph::TS<::hgraph::Int>>(wiring_);
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Int factor_hgl, [[maybe_unused]] ::hgraph::Int offset_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{value_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_, factor_hgl, offset_hgl)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_, factor_hgl, offset_hgl)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Int factor_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::scaled", call_site_};
        return body_(wiring_, open_hgl, value_hgl, factor_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Int factor_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const ::hgraph::Int offset_hgl = ::hglrt::add__i64_i64(factor_hgl, 1);
        const auto port_04_ = switch_00_::wire_(wiring_, open_hgl, value_hgl, factor_hgl, offset_hgl);
        return port_04_;
    }
};
}  // namespace n_::scaled_hgl
namespace w_
{
// scaled(open: bool, value: i64, const factor: i64) -> i64 (graph), module demo.control, line 65
::hgraph::Port<::hgraph::TS<::hgraph::Int>> scaled_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::hgraph::Int factor_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::scaled_hgl::impl_::compose(wiring_, open_hgl, value_hgl, factor_hgl, call_site_);
}
}  // namespace w_

namespace n_::adjusted_hgl
{
// adjusted(rising: bool, price: i64) -> i64 (graph), module demo.control, line 77
struct impl_
{
    // The `if` on line 79 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 79";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> chosen_hgl)
            {
                chosen_hgl = ::hgl::demo_hgl::control_hgl::m_::w_::count_publications_hgl(wiring_, price_hgl);
                return ::hglrt::branch_result(wiring_, chosen_hgl);
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 79";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> chosen_hgl)
            {
                return ::hglrt::branch_result(wiring_, chosen_hgl);
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> chosen_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 2> inputs_{price_hgl.erased(), chosen_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> rising_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::adjusted", call_site_};
        return body_(wiring_, rising_hgl, price_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> rising_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> chosen_hgl = price_hgl;
        chosen_hgl = switch_00_::wire_(wiring_, rising_hgl, price_hgl, chosen_hgl);
        return chosen_hgl;
    }
};
}  // namespace n_::adjusted_hgl
namespace w_
{
// adjusted(rising: bool, price: i64) -> i64 (graph), module demo.control, line 77
::hgraph::Port<::hgraph::TS<::hgraph::Int>> adjusted_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> rising_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::adjusted_hgl::impl_::compose(wiring_, rising_hgl, price_hgl, call_site_);
}
}  // namespace w_

namespace n_::either_hgl
{
// either(rising: bool, price: i64) -> i64 (graph), module demo.control, line 90
struct impl_
{
    // The call of `add_` on line 92, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The call of `sub_` on line 92, lifted (FN-6).
    struct lifted_02_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.control:sub_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hglrt::sub__i64_i64(::hglrt::checked_whole(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The `if` on line 92 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 92";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl)
            {
                [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> chosen_hgl{};
                chosen_hgl = ::hglrt::shared_node<lifted_01_>(wiring_, price_hgl, static_cast<::hgraph::Int>(1));
                return ::hglrt::branch_result(wiring_, chosen_hgl);
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 92";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl)
            {
                [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> chosen_hgl{};
                chosen_hgl = ::hglrt::shared_node<lifted_02_>(wiring_, price_hgl, static_cast<::hgraph::Int>(1));
                return ::hglrt::branch_result(wiring_, chosen_hgl);
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{price_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> rising_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::either", call_site_};
        return body_(wiring_, rising_hgl, price_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> rising_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> chosen_hgl{};
        chosen_hgl = switch_00_::wire_(wiring_, rising_hgl, price_hgl);
        return chosen_hgl;
    }
};
}  // namespace n_::either_hgl
namespace w_
{
// either(rising: bool, price: i64) -> i64 (graph), module demo.control, line 90
::hgraph::Port<::hgraph::TS<::hgraph::Int>> either_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> rising_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::either_hgl::impl_::compose(wiring_, rising_hgl, price_hgl, call_site_);
}
}  // namespace w_

namespace n_::routed_hgl
{
// routed(route: i64, value: i64) -> i64 (graph), module demo.control, line 101
struct impl_
{
    // The call of `add_` on line 107, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The `switch` on line 102 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch of the `case` on line 103.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:switch on line 102";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                return ::hglrt::branch_result(wiring_, value_hgl);
            }
        };

        // The branch of the `case` on line 104.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:switch on line 102";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hgl::demo_hgl::control_hgl::m_::w_::count_publications_hgl(wiring_, value_hgl));
            }
        };

        // The branch of `default`, which a value no case has selects.
        struct branch_02_
        {
            static constexpr auto name = "demo.control:switch on line 102";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                {
                }
                return ::hglrt::branch_result(wiring_, ::hglrt::shared_node<lifted_01_>(wiring_, value_hgl, static_cast<::hgraph::Int>(100)));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{value_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Int>(1)}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Int>(2)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::switch_<::hgraph::TS<::hgraph::Int>>(wiring_, key_, shaped_.sources, ::std::move(branches_), ::hgraph::SwitchBranchGraph{{}, ::hglrt::compile_branch<branch_02_>(wiring_, shaped_)})}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> route_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::routed", call_site_};
        return body_(wiring_, route_hgl, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> route_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return switch_00_::wire_(wiring_, route_hgl, value_hgl);
    }
};
}  // namespace n_::routed_hgl
namespace w_
{
// routed(route: i64, value: i64) -> i64 (graph), module demo.control, line 101
::hgraph::Port<::hgraph::TS<::hgraph::Int>> routed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> route_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::routed_hgl::impl_::compose(wiring_, route_hgl, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::large_hgl
{
// large(value: i64) -> i64 (graph), module demo.control, line 115
struct impl_
{
    // The `if` on line 116 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 116";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hgl::demo_hgl::control_hgl::m_::w_::count_publications_hgl(wiring_, value_hgl));
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 116";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                return ::hglrt::branch_result(wiring_, value_hgl);
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{value_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    // The call of `gt_` on line 116, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.control:gt_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
        {
            ::hglrt::publish(out_, ::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d115_::of_i64_hgl(::hglrt::checked_whole(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::large", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_02_ = ::hglrt::shared_node<lifted_01_>(wiring_, value_hgl, static_cast<::hgraph::Int>(10));
        const auto port_03_ = switch_00_::wire_(wiring_, port_02_, value_hgl);
        return port_03_;
    }
};
}  // namespace n_::large_hgl
namespace w_
{
// large(value: i64) -> i64 (graph), module demo.control, line 115
::hgraph::Port<::hgraph::TS<::hgraph::Int>> large_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::large_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::chosen_by_config_hgl
{
// chosen_by_config(const wide: bool, open: bool, value: i64) -> i64 (graph), module demo.control, line 125
struct impl_
{
    // The call of `add_` on line 129, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The `if` on line 127 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 127";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                return ::hglrt::branch_result(wiring_, value_hgl);
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 127";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hglrt::shared_node<lifted_01_>(wiring_, value_hgl, static_cast<::hgraph::Int>(1)));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{value_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    // The call of `add_` on line 129, lifted (FN-6).
    struct lifted_02_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Bool wide_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::chosen_by_config", call_site_};
        return body_(wiring_, wide_hgl, open_hgl, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Bool wide_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        if (wide_hgl)
        {
            return switch_00_::wire_(wiring_, open_hgl, value_hgl);
        }
        else
        {
            return ::hglrt::shared_node<lifted_02_>(wiring_, value_hgl, static_cast<::hgraph::Int>(1));
        }
    }
};
}  // namespace n_::chosen_by_config_hgl
namespace w_
{
// chosen_by_config(const wide: bool, open: bool, value: i64) -> i64 (graph), module demo.control, line 125
::hgraph::Port<::hgraph::TS<::hgraph::Int>> chosen_by_config_hgl(::hgraph::Wiring& wiring_, ::hgraph::Bool wide_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::chosen_by_config_hgl::impl_::compose(wiring_, wide_hgl, open_hgl, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::early_hgl
{
// early(open: bool, value: i64) -> i64 (graph), module demo.control, line 141
struct impl_
{
    // The call of `add_` on line 142, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The call of `mul_` on line 143, lifted (FN-6).
    struct lifted_02_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.control:mul_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hglrt::mul__i64_i64(::hglrt::checked_whole(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The `if` on line 142 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 142";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                return ::hglrt::branch_result(wiring_, value_hgl);
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 142";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                [[maybe_unused]] const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> v_hgl = ::hglrt::shared_node<lifted_01_>(wiring_, value_hgl, static_cast<::hgraph::Int>(5));
                return ::hglrt::branch_result(wiring_, ::hglrt::shared_node<lifted_02_>(wiring_, v_hgl, static_cast<::hgraph::Int>(2)));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{value_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::early", call_site_};
        return body_(wiring_, open_hgl, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return switch_00_::wire_(wiring_, open_hgl, value_hgl);
    }
};
}  // namespace n_::early_hgl
namespace w_
{
// early(open: bool, value: i64) -> i64 (graph), module demo.control, line 141
::hgraph::Port<::hgraph::TS<::hgraph::Int>> early_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::early_hgl::impl_::compose(wiring_, open_hgl, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::early_reused_hgl
{
// early_reused(open: bool, a: i64, b: i64) -> i64 (graph), module demo.control, line 149
struct impl_
{
    // The call of `add_` on line 153, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The `if` on line 150 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 150";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl)
            {
                return ::hglrt::branch_result(wiring_, a_hgl);
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 150";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl)
            {
                [[maybe_unused]] const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> answer_hgl_l3_ = ::hglrt::shared_node<lifted_01_>(wiring_, b_hgl, static_cast<::hgraph::Int>(1));
                [[maybe_unused]] const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> answer_hgl_l4_ = answer_hgl_l3_;
                return ::hglrt::branch_result(wiring_, answer_hgl_l4_);
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 2> inputs_{a_hgl.erased(), b_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::early_reused", call_site_};
        return body_(wiring_, open_hgl, a_hgl, b_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return switch_00_::wire_(wiring_, open_hgl, a_hgl, b_hgl);
    }
};
}  // namespace n_::early_reused_hgl
namespace w_
{
// early_reused(open: bool, a: i64, b: i64) -> i64 (graph), module demo.control, line 149
::hgraph::Port<::hgraph::TS<::hgraph::Int>> early_reused_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::early_reused_hgl::impl_::compose(wiring_, open_hgl, a_hgl, b_hgl, call_site_);
}
}  // namespace w_

namespace n_::early_nested_reused_hgl
{
// early_nested_reused(open: bool, inner: bool, a: i64, b: i64, c: i64) -> i64 (graph), module demo.control, line 162
struct impl_
{
    // The call of `add_` on line 166, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The `if` on line 167 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_02_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 167";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> c_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> answer_hgl_l5_)
            {
                return ::hglrt::branch_result(wiring_, c_hgl);
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 167";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> c_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> answer_hgl_l5_)
            {
                {
                    [[maybe_unused]] const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> answer_hgl_l6_ = answer_hgl_l5_;
                    return ::hglrt::branch_result(wiring_, answer_hgl_l6_);
                }
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> c_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> answer_hgl_l5_)
        {
            const ::std::array<::hgraph::WiringPortRef, 2> inputs_{c_hgl.erased(), answer_hgl_l5_.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    // The `if` on line 163 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 163";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> c_hgl)
            {
                return ::hglrt::branch_result(wiring_, a_hgl);
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 163";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> c_hgl)
            {
                [[maybe_unused]] const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> answer_hgl_l5_ = ::hglrt::shared_node<lifted_01_>(wiring_, b_hgl, static_cast<::hgraph::Int>(1));
                return ::hglrt::branch_result(wiring_, switch_02_::wire_(wiring_, inner_hgl, c_hgl, answer_hgl_l5_));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> c_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 4> inputs_{inner_hgl.erased(), a_hgl.erased(), b_hgl.erased(), c_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> c_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::early_nested_reused", call_site_};
        return body_(wiring_, open_hgl, inner_hgl, a_hgl, b_hgl, c_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> c_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return switch_00_::wire_(wiring_, open_hgl, inner_hgl, a_hgl, b_hgl, c_hgl);
    }
};
}  // namespace n_::early_nested_reused_hgl
namespace w_
{
// early_nested_reused(open: bool, inner: bool, a: i64, b: i64, c: i64) -> i64 (graph), module demo.control, line 162
::hgraph::Port<::hgraph::TS<::hgraph::Int>> early_nested_reused_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> c_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::early_nested_reused_hgl::impl_::compose(wiring_, open_hgl, inner_hgl, a_hgl, b_hgl, c_hgl, call_site_);
}
}  // namespace w_

namespace n_::early_ordinary_var_reused_hgl
{
// early_ordinary_var_reused(open: bool, inner: bool, a: i64, b: i64) -> i64 (graph), module demo.control, line 178
struct impl_
{
    // The call of `add_` on line 187, lifted (FN-6).
    struct lifted_02_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The call of `add_` on line 189, lifted (FN-6).
    struct lifted_03_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The `if` on line 183 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_01_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 183";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, [[maybe_unused]] ::hgraph::Scalar<"answer#l4", ::hgraph::Int> configuration_04_)
            {
                [[maybe_unused]] auto answer_hgl_l4_ = configuration_04_.value();
                return ::hglrt::branch_result(wiring_, b_hgl);
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 183";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, [[maybe_unused]] ::hgraph::Scalar<"answer#l4", ::hgraph::Int> configuration_04_)
            {
                [[maybe_unused]] auto answer_hgl_l4_ = configuration_04_.value();
                {
                    answer_hgl_l4_ = ::hglrt::add__i64_i64(answer_hgl_l4_, 2);
                    [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> answer_hgl_l5_ = ::hglrt::shared_node<lifted_02_>(wiring_, b_hgl, static_cast<::hgraph::Int>(answer_hgl_l4_));
                    {
                        answer_hgl_l5_ = ::hglrt::shared_node<lifted_03_>(wiring_, answer_hgl_l5_, static_cast<::hgraph::Int>(10));
                        return ::hglrt::selected_child_result(wiring_, answer_hgl_l5_);
                    }
                }
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, [[maybe_unused]] ::hgraph::Int answer_hgl_l4_)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{b_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_, answer_hgl_l4_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, {}, false, ::hglrt::branch_boundary(::hgraph::boundary_of<branch_01_>(), shaped_), ::hglrt::deferred_composer([origins_ = ::hglrt::Calls::inputs(inputs_, false), shapes_ = shaped_.shapes, configuration_00_ = answer_hgl_l4_](::hgraph::Wiring& live_) mutable { ::hglrt::Calls calls_(origins_); return ::hglrt::compile_deferred_branch<branch_01_>("demo.control:if on line 183:branch 1", live_, shapes_, configuration_00_); }), "demo.control:if on line 183:branch 1"});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    // The `if` on line 179 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 179";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl)
            {
                return ::hglrt::branch_result(wiring_, a_hgl);
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 179";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl)
            {
                [[maybe_unused]] ::hgraph::Int answer_hgl_l4_ = 1;
                return ::hglrt::deferred_branch_result(wiring_, switch_01_::wire_(wiring_, inner_hgl, b_hgl, answer_hgl_l4_));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 3> inputs_{inner_hgl.erased(), a_hgl.erased(), b_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, {}, false, ::hglrt::branch_boundary(::hglrt::forwarding_boundary_of<branch_01_>(), shaped_), ::hglrt::deferred_composer([origins_ = ::hglrt::Calls::inputs(inputs_, false), shapes_ = shaped_.shapes](::hgraph::Wiring& live_) mutable { ::hglrt::Calls calls_(origins_); return ::hglrt::compile_deferred_branch<branch_01_>("demo.control:if on line 179:branch 1", live_, shapes_); }), "demo.control:if on line 179:branch 1"});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::early_ordinary_var_reused", call_site_};
        return body_(wiring_, open_hgl, inner_hgl, a_hgl, b_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return switch_00_::wire_(wiring_, open_hgl, inner_hgl, a_hgl, b_hgl);
    }
};
}  // namespace n_::early_ordinary_var_reused_hgl
namespace w_
{
// early_ordinary_var_reused(open: bool, inner: bool, a: i64, b: i64) -> i64 (graph), module demo.control, line 178
::hgraph::Port<::hgraph::TS<::hgraph::Int>> early_ordinary_var_reused_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::early_ordinary_var_reused_hgl::impl_::compose(wiring_, open_hgl, inner_hgl, a_hgl, b_hgl, call_site_);
}
}  // namespace w_

namespace n_::unmatched_hgl
{
// unmatched(route: str, value: i64) -> i64 (graph), module demo.control, line 213
struct impl_
{
    // The call of `add_` on line 216, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The call of `add_` on line 217, lifted (FN-6).
    struct lifted_02_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The `switch` on line 215 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch of the `case` on line 216.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:switch on line 215";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> out_hgl)
            {
                out_hgl = ::hglrt::shared_node<lifted_01_>(wiring_, value_hgl, static_cast<::hgraph::Int>(1));
                return ::hglrt::branch_result(wiring_, out_hgl);
            }
        };

        // The branch of the `case` on line 217.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:switch on line 215";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> out_hgl)
            {
                out_hgl = ::hglrt::shared_node<lifted_02_>(wiring_, value_hgl, static_cast<::hgraph::Int>(2));
                return ::hglrt::branch_result(wiring_, out_hgl);
            }
        };

        // The branch a value no case has selects: it fails (CTRL-6).
        struct branch_02_
        {
            static constexpr auto name = "demo.control:switch on line 215";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Str>>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> out_hgl)
            {
                return ::hglrt::unmatched<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>(wiring_, key_);
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> out_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 2> inputs_{value_hgl.erased(), out_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Str>(::hgraph::Str{"a"})}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Str>(::hgraph::Str{"b"})}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::switch_<::hgraph::TS<::hgraph::Int>>(wiring_, key_, shaped_.sources, ::std::move(branches_), ::hgraph::SwitchBranchGraph{{}, ::hglrt::compile_child<branch_02_>(wiring_, ::hglrt::Calls::inputs(inputs_, true)), true})}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> route_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::unmatched", call_site_};
        return body_(wiring_, route_hgl, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> route_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> out_hgl = value_hgl;
        out_hgl = switch_00_::wire_(wiring_, route_hgl, value_hgl, out_hgl);
        return out_hgl;
    }
};
}  // namespace n_::unmatched_hgl
namespace w_
{
// unmatched(route: str, value: i64) -> i64 (graph), module demo.control, line 213
::hgraph::Port<::hgraph::TS<::hgraph::Int>> unmatched_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> route_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::unmatched_hgl::impl_::compose(wiring_, route_hgl, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::gated_product_hgl
{
// gated_product(open: bool, price: i64, const factors: list<i64>) -> i64 (graph), module demo.control, line 228
struct impl_
{
    // The call of `mul_` on line 231, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.control:mul_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hglrt::mul__i64_i64(::hglrt::checked_whole(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The `if` on line 231 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 231";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> running_hgl, [[maybe_unused]] ::hgraph::Scalar<"factor", ::hgraph::Int> factor_hgl)
            {
                running_hgl = ::hglrt::shared_node<lifted_01_>(wiring_, running_hgl, static_cast<::hgraph::Int>(factor_hgl.value()));
                return ::hglrt::branch_result(wiring_, running_hgl);
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 231";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> running_hgl, [[maybe_unused]] ::hgraph::Scalar<"factor", ::hgraph::Int> factor_hgl)
            {
                return ::hglrt::branch_result(wiring_, running_hgl);
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> running_hgl, [[maybe_unused]] ::hgraph::Int factor_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{running_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_, factor_hgl)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_, factor_hgl)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] const ::hglrt::list<::hgraph::Int>& factors_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::gated_product", call_site_};
        return body_(wiring_, open_hgl, price_hgl, factors_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] const ::hglrt::list<::hgraph::Int>& factors_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> running_hgl = price_hgl;
        for (const ::hgraph::Int& factor_hgl : factors_hgl)
        {
            running_hgl = switch_00_::wire_(wiring_, open_hgl, running_hgl, factor_hgl);
        }
        return running_hgl;
    }
};
// gated_product(open: bool, price: i64, const factors: list<i64>) -> i64 (graph), module demo.control, line 228, with separate designations
struct impl_refs_
{
    // The call of `mul_` on line 231, lifted (FN-6).
    struct lifted_04_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.control:mul_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hglrt::mul__i64_i64(::hglrt::checked_whole(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The `if` on line 231 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_03_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 231";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> running_hgl, [[maybe_unused]] ::hgraph::Scalar<"factor", ::hgraph::Int> factor_hgl)
            {
                running_hgl = ::hglrt::shared_node<lifted_04_>(wiring_, running_hgl, static_cast<::hgraph::Int>(factor_hgl.value()));
                return ::hglrt::branch_result(wiring_, running_hgl);
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 231";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> running_hgl, [[maybe_unused]] ::hgraph::Scalar<"factor", ::hgraph::Int> factor_hgl)
            {
                return ::hglrt::branch_result(wiring_, running_hgl);
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> running_hgl, [[maybe_unused]] ::hgraph::Int factor_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{running_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_, factor_hgl)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_, factor_hgl)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::std::pair<::hgraph::Port<::hgraph::TS<::hgraph::Int>>, ::hgraph::Port<::hgraph::TS<::hgraph::Int>>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] const ::hglrt::list<::hgraph::Int>& factors_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> ref_01_, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::gated_product", call_site_};
        return body_(wiring_, open_hgl, price_hgl, factors_hgl, ref_01_, call_site_);
    }

    [[gnu::noinline]] static ::std::pair<::hgraph::Port<::hgraph::TS<::hgraph::Int>>, ::hgraph::Port<::hgraph::TS<::hgraph::Int>>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] const ::hglrt::list<::hgraph::Int>& factors_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> ref_01_, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> running_hgl = price_hgl;
        [[maybe_unused]] auto ref_alias_02_ = ref_01_;
        for (const ::hgraph::Int& factor_hgl : factors_hgl)
        {
            [&] { running_hgl = switch_03_::wire_(wiring_, open_hgl, running_hgl, factor_hgl); ref_alias_02_ = running_hgl; }();
        }
        return {running_hgl, ref_alias_02_};
    }
};
}  // namespace n_::gated_product_hgl
namespace w_
{
// gated_product(open: bool, price: i64, const factors: list<i64>) -> i64 (graph), module demo.control, line 228
::hgraph::Port<::hgraph::TS<::hgraph::Int>> gated_product_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, const ::hglrt::list<::hgraph::Int>& factors_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::gated_product_hgl::impl_::compose(wiring_, open_hgl, price_hgl, factors_hgl, call_site_);
}
}  // namespace w_
namespace w_
{
// gated_product(open: bool, price: i64, const factors: list<i64>) -> i64 (graph), module demo.control, line 228, with separate designations
::std::pair<::hgraph::Port<::hgraph::TS<::hgraph::Int>>, ::hgraph::Port<::hgraph::TS<::hgraph::Int>>> gated_product_hgl_refs_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, const ::hglrt::list<::hgraph::Int>& factors_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> ref_01_, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::gated_product_hgl::impl_refs_::compose(wiring_, open_hgl, price_hgl, factors_hgl, ref_01_, call_site_);
}
}  // namespace w_

namespace n_::sized_hgl
{
// sized(price: i64, const wide: bool) -> i64 (graph), module demo.control, line 243
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] ::hgraph::Bool wide_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::sized", call_site_};
        return body_(wiring_, price_hgl, wide_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] ::hgraph::Bool wide_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return [&]() -> ::hgraph::Port<::hgraph::TS<::hgraph::Int>> {
    if (wide_hgl)
    {
        return ::hgl::demo_hgl::control_hgl::m_::w_::count_publications_hgl(wiring_, price_hgl);
    }
    else
    {
        return price_hgl;
    }
}();
    }
};
// sized(price: i64, const wide: bool) -> i64 (graph), module demo.control, line 243, with separate designations
struct impl_refs_
{
    static ::std::pair<::hgraph::Port<::hgraph::TS<::hgraph::Int>>, ::hgraph::Port<::hgraph::TS<::hgraph::Int>>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] ::hgraph::Bool wide_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> ref_00_, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::sized", call_site_};
        return body_(wiring_, price_hgl, wide_hgl, ref_00_, call_site_);
    }

    [[gnu::noinline]] static ::std::pair<::hgraph::Port<::hgraph::TS<::hgraph::Int>>, ::hgraph::Port<::hgraph::TS<::hgraph::Int>>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] ::hgraph::Bool wide_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> ref_00_, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto choice_02_ = [&]() -> ::std::pair<::hgraph::Port<::hgraph::TS<::hgraph::Int>>, ::hgraph::Port<::hgraph::TS<::hgraph::Int>>> {
            if (wide_hgl)
            {
                const auto port_00_ = ::hgl::demo_hgl::control_hgl::m_::w_::count_publications_hgl(wiring_, price_hgl);
                const auto selected_01_ = port_00_;
                return {selected_01_, selected_01_};
            }
            else
            {
                return {price_hgl, ref_00_};
            }
        }();
        return {choice_02_.first, choice_02_.second};
    }
};
}  // namespace n_::sized_hgl
namespace w_
{
// sized(price: i64, const wide: bool) -> i64 (graph), module demo.control, line 243
::hgraph::Port<::hgraph::TS<::hgraph::Int>> sized_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, ::hgraph::Bool wide_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::sized_hgl::impl_::compose(wiring_, price_hgl, wide_hgl, call_site_);
}
}  // namespace w_
namespace w_
{
// sized(price: i64, const wide: bool) -> i64 (graph), module demo.control, line 243, with separate designations
::std::pair<::hgraph::Port<::hgraph::TS<::hgraph::Int>>, ::hgraph::Port<::hgraph::TS<::hgraph::Int>>> sized_hgl_refs_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, ::hgraph::Bool wide_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> ref_00_, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::sized_hgl::impl_refs_::compose(wiring_, price_hgl, wide_hgl, ref_00_, call_site_);
}
}  // namespace w_

namespace n_::gated_by_config_hgl
{
// gated_by_config(price: i64, const open: bool) -> i64 (graph), module demo.control, line 247
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] ::hgraph::Bool open_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::gated_by_config", call_site_};
        return body_(wiring_, price_hgl, open_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] ::hgraph::Bool open_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> chosen_hgl = [&]() -> ::hgraph::Port<::hgraph::TS<::hgraph::Int>> {
    if (open_hgl)
    {
        return price_hgl;
    }
    else
    {
        return ::hglrt::never<::hgraph::TS<::hgraph::Int>>(wiring_);
    }
}();
        return chosen_hgl;
    }
};
// gated_by_config(price: i64, const open: bool) -> i64 (graph), module demo.control, line 247, with separate designations
struct impl_refs_
{
    static ::std::pair<::hgraph::Port<::hgraph::TS<::hgraph::Int>>, ::hgraph::Port<::hgraph::TS<::hgraph::Int>>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] ::hgraph::Bool open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> ref_00_, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::gated_by_config", call_site_};
        return body_(wiring_, price_hgl, open_hgl, ref_00_, call_site_);
    }

    [[gnu::noinline]] static ::std::pair<::hgraph::Port<::hgraph::TS<::hgraph::Int>>, ::hgraph::Port<::hgraph::TS<::hgraph::Int>>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] ::hgraph::Bool open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> ref_00_, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto choice_01_ = [&]() -> ::std::pair<::hgraph::Port<::hgraph::TS<::hgraph::Int>>, ::hgraph::Port<::hgraph::TS<::hgraph::Int>>> {
            if (open_hgl)
            {
                return {price_hgl, ref_00_};
            }
            else
            {
                const auto never_00_ = ::hglrt::never<::hgraph::TS<::hgraph::Int>>(wiring_);
                return {never_00_, never_00_};
            }
        }();
        [[maybe_unused]] const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> chosen_hgl = choice_01_.first;
        [[maybe_unused]] const auto ref_alias_02_ = choice_01_.second;
        return {chosen_hgl, ref_alias_02_};
    }
};
}  // namespace n_::gated_by_config_hgl
namespace w_
{
// gated_by_config(price: i64, const open: bool) -> i64 (graph), module demo.control, line 247
::hgraph::Port<::hgraph::TS<::hgraph::Int>> gated_by_config_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, ::hgraph::Bool open_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::gated_by_config_hgl::impl_::compose(wiring_, price_hgl, open_hgl, call_site_);
}
}  // namespace w_
namespace w_
{
// gated_by_config(price: i64, const open: bool) -> i64 (graph), module demo.control, line 247, with separate designations
::std::pair<::hgraph::Port<::hgraph::TS<::hgraph::Int>>, ::hgraph::Port<::hgraph::TS<::hgraph::Int>>> gated_by_config_hgl_refs_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, ::hgraph::Bool open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> ref_00_, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::gated_by_config_hgl::impl_refs_::compose(wiring_, price_hgl, open_hgl, ref_00_, call_site_);
}
}  // namespace w_

namespace n_::mixed_hgl
{
// mixed(price: i64, const wide: bool) -> i64 (graph), module demo.control, line 252
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] ::hgraph::Bool wide_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::mixed", call_site_};
        return body_(wiring_, price_hgl, wide_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] ::hgraph::Bool wide_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return [&]() -> ::hgraph::Port<::hgraph::TS<::hgraph::Int>> {
    if (wide_hgl)
    {
        [[maybe_unused]] const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> counted_hgl = ::hgl::demo_hgl::control_hgl::m_::w_::count_publications_hgl(wiring_, price_hgl);
        return counted_hgl;
    }
    else
    {
        return ::hglrt::constant<::hgraph::Int>(wiring_, 5);
    }
}();
    }
};
}  // namespace n_::mixed_hgl
namespace w_
{
// mixed(price: i64, const wide: bool) -> i64 (graph), module demo.control, line 252
::hgraph::Port<::hgraph::TS<::hgraph::Int>> mixed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, ::hgraph::Bool wide_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::mixed_hgl::impl_::compose(wiring_, price_hgl, wide_hgl, call_site_);
}
}  // namespace w_

namespace n_::double_hgl
{
// double(value: i64) -> i64 (graph), module demo.control, line 270
struct impl_
{
    // The call of `mul_` on line 270, lifted (FN-6).
    struct lifted_00_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.control:mul_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hglrt::mul__i64_i64(::hglrt::checked_whole(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::double", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hglrt::shared_node<lifted_00_>(wiring_, value_hgl, static_cast<::hgraph::Int>(2));
    }
};
}  // namespace n_::double_hgl
namespace w_
{
// double(value: i64) -> i64 (graph), module demo.control, line 270
::hgraph::Port<::hgraph::TS<::hgraph::Int>> double_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::double_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::nested_graph_return_hgl
{
// nested_graph_return(flag: bool, value: i64) -> i64 (graph), module demo.control, line 272
struct impl_
{
    // The `if` on line 273 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 273";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hglrt::constant<::hgraph::Int>(wiring_, 1));
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 273";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hgl::demo_hgl::control_hgl::m_::w_::double_hgl(wiring_, value_hgl));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{value_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::nested_graph_return", call_site_};
        return body_(wiring_, flag_hgl, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        {
            return switch_00_::wire_(wiring_, flag_hgl, value_hgl);
        }
    }
};
}  // namespace n_::nested_graph_return_hgl
namespace w_
{
// nested_graph_return(flag: bool, value: i64) -> i64 (graph), module demo.control, line 272
::hgraph::Port<::hgraph::TS<::hgraph::Int>> nested_graph_return_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::nested_graph_return_hgl::impl_::compose(wiring_, flag_hgl, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::shifted_graph_return_hgl
{
// shifted_graph_return(flag: bool, value: i64) -> i64 (graph), module demo.control, line 277
struct impl_
{
    // The call of `add_` on line 279, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The `if` on line 278 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 278";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hglrt::constant<::hgraph::Int>(wiring_, 1));
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 278";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                [[maybe_unused]] const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> shifted_hgl = ::hglrt::shared_node<lifted_01_>(wiring_, value_hgl, static_cast<::hgraph::Int>(1));
                return ::hglrt::branch_result(wiring_, ::hgl::demo_hgl::control_hgl::m_::w_::double_hgl(wiring_, shifted_hgl));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{value_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::shifted_graph_return", call_site_};
        return body_(wiring_, flag_hgl, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        {
            return switch_00_::wire_(wiring_, flag_hgl, value_hgl);
        }
    }
};
}  // namespace n_::shifted_graph_return_hgl
namespace w_
{
// shifted_graph_return(flag: bool, value: i64) -> i64 (graph), module demo.control, line 277
::hgraph::Port<::hgraph::TS<::hgraph::Int>> shifted_graph_return_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::shifted_graph_return_hgl::impl_::compose(wiring_, flag_hgl, value_hgl, call_site_);
}
}  // namespace w_

}  // namespace hgl::demo_hgl::control_hgl::m_

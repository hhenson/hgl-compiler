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
            out_.set(count_hgl);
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
    return ::hgraph::wire<::hgl::demo_hgl::control_hgl::m_::n_::count_publications_hgl::impl_>(wiring_, value_hgl);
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
            out_.set(::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(::hglrt::checked_value(divisor_hgl), 2.0));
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
    return ::hgraph::wire<::hgl::demo_hgl::control_hgl::m_::n_::halved_hgl::impl_>(wiring_, divisor_hgl);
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
            [[maybe_unused]] const ::hgraph::Int checked_hgl = ::hglrt::mul__i64_i64(::hglrt::checked_value(value_hgl), 4611686018427387904);
        }
    }
};
}  // namespace n_::overflow_on_large_hgl
namespace w_
{
// overflow_on_large(value: i64) (node), module demo.control, line 20
void overflow_on_large_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    ::hgraph::wire<::hgl::demo_hgl::control_hgl::m_::n_::overflow_on_large_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::sample_on_probe_hgl
{
// sample_on_probe(watched: i64, probe: bool) -> i64 (node), module demo.control, line 24
struct impl_
{
    static constexpr auto name = "demo.control::sample_on_probe";

    static void eval([[maybe_unused]] ::hgraph::In<"watched", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputActivity::Passive> watched_hgl, [[maybe_unused]] ::hgraph::In<"probe", ::hgraph::TS<::hgraph::Bool>> probe_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 25 (TIME-3)
        if (::hglrt::fn_modified(probe_hgl))
        {
            out_.set(::hglrt::checked_value(watched_hgl));
            return;
        }
    }
};
}  // namespace n_::sample_on_probe_hgl
namespace w_
{
// sample_on_probe(watched: i64, probe: bool) -> i64 (node), module demo.control, line 24
::hgraph::Port<::hgraph::TS<::hgraph::Int>> sample_on_probe_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> watched_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::control_hgl::m_::n_::sample_on_probe_hgl::impl_>(wiring_, watched_hgl, probe_hgl);
}
}  // namespace w_

namespace n_::count_inside_branch_hgl
{
// count_inside_branch(enabled: bool, value: i64) -> i64 (graph), module demo.control, line 32
struct impl_
{
    // The `if` on line 33 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 33";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                return ::hgl::demo_hgl::control_hgl::m_::w_::count_publications_hgl(wiring_, value_hgl);
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 33";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                return ::hglrt::never<::hgraph::TS<::hgraph::Int>>(wiring_);
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{value_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
    {
        return switch_00_::wire_(wiring_, enabled_hgl, value_hgl);
    }
};
}  // namespace n_::count_inside_branch_hgl
namespace w_
{
// count_inside_branch(enabled: bool, value: i64) -> i64 (graph), module demo.control, line 32
::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_inside_branch_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::count_inside_branch_hgl::impl_::compose(wiring_, enabled_hgl, value_hgl);
}
}  // namespace w_

namespace n_::count_outside_branch_hgl
{
// count_outside_branch(enabled: bool, value: i64) -> i64 (graph), module demo.control, line 52
struct impl_
{
    // The `if` on line 54 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 54";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl)
            {
                return count_hgl;
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 54";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl)
            {
                return ::hglrt::never<::hgraph::TS<::hgraph::Int>>(wiring_);
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{count_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
    {
        [[maybe_unused]] const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl = ::hgl::demo_hgl::control_hgl::m_::w_::count_publications_hgl(wiring_, value_hgl);
        return switch_00_::wire_(wiring_, enabled_hgl, count_hgl);
    }
};
}  // namespace n_::count_outside_branch_hgl
namespace w_
{
// count_outside_branch(enabled: bool, value: i64) -> i64 (graph), module demo.control, line 52
::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_outside_branch_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::count_outside_branch_hgl::impl_::compose(wiring_, enabled_hgl, value_hgl);
}
}  // namespace w_

namespace n_::bypass_ratio_hgl
{
// bypass_ratio(bypass: bool, divisor: f64) -> f64 (graph), module demo.control, line 65
struct impl_
{
    // The `if` on line 66 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 66";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Float>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> divisor_hgl)
            {
                return divisor_hgl;
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 66";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Float>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> divisor_hgl)
            {
                return ::hgl::demo_hgl::control_hgl::m_::w_::halved_hgl(wiring_, divisor_hgl);
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Float>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> divisor_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{divisor_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Float>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Float>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> bypass_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> divisor_hgl)
    {
        return switch_00_::wire_(wiring_, bypass_hgl, divisor_hgl);
    }
};
}  // namespace n_::bypass_ratio_hgl
namespace w_
{
// bypass_ratio(bypass: bool, divisor: f64) -> f64 (graph), module demo.control, line 65
::hgraph::Port<::hgraph::TS<::hgraph::Float>> bypass_ratio_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> bypass_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> divisor_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::bypass_ratio_hgl::impl_::compose(wiring_, bypass_hgl, divisor_hgl);
}
}  // namespace w_

namespace n_::switch_input_hgl
{
// switch_input(route: str, left: i64, right: i64, fallback: i64) -> i64 (graph), module demo.control, line 78
struct impl_
{
    // The `switch` on line 80 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch of the `case` on line 81.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:switch on line 80";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> left_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> right_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> fallback_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_hgl)
            {
                selected_hgl = left_hgl;
                return selected_hgl;
            }
        };
    
        // The branch of the `case` on line 82.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:switch on line 80";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> left_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> right_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> fallback_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_hgl)
            {
                selected_hgl = right_hgl;
                return selected_hgl;
            }
        };
    
        // The branch of `default`, which a value no case has selects.
        struct branch_02_
        {
            static constexpr auto name = "demo.control:switch on line 80";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> left_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> right_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> fallback_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_hgl)
            {
                selected_hgl = fallback_hgl;
                return selected_hgl;
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> left_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> right_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> fallback_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Str>(::hgraph::Str{"left"})}, ::hgraph::compile_subgraph<branch_00_>(wiring_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Str>(::hgraph::Str{"right"})}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 4> inputs_{left_hgl.erased(), right_hgl.erased(), fallback_hgl.erased(), selected_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_), ::hgraph::SwitchBranchGraph{{}, ::hgraph::compile_subgraph<branch_02_>(wiring_)})}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> route_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> left_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> right_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> fallback_hgl)
    {
        [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_hgl = fallback_hgl;
        selected_hgl = switch_00_::wire_(wiring_, route_hgl, left_hgl, right_hgl, fallback_hgl, selected_hgl);
        return selected_hgl;
    }
};
}  // namespace n_::switch_input_hgl
namespace w_
{
// switch_input(route: str, left: i64, right: i64, fallback: i64) -> i64 (graph), module demo.control, line 78
::hgraph::Port<::hgraph::TS<::hgraph::Int>> switch_input_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> route_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> left_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> right_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> fallback_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::switch_input_hgl::impl_::compose(wiring_, route_hgl, left_hgl, right_hgl, fallback_hgl);
}
}  // namespace w_

namespace n_::sample_selection_hgl
{
// sample_selection(use_left: bool, left: i64, right: i64, probe: bool) -> i64 (graph), module demo.control, line 98
struct impl_
{
    // The `if` on line 99 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 99";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> left_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> right_hgl)
            {
                return left_hgl;
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 99";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> left_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> right_hgl)
            {
                return right_hgl;
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> left_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> right_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 2> inputs_{left_hgl.erased(), right_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> use_left_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> left_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> right_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl)
    {
        [[maybe_unused]] const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_hgl = switch_00_::wire_(wiring_, use_left_hgl, left_hgl, right_hgl);
        return ::hgl::demo_hgl::control_hgl::m_::w_::sample_on_probe_hgl(wiring_, selected_hgl, probe_hgl);
    }
};
}  // namespace n_::sample_selection_hgl
namespace w_
{
// sample_selection(use_left: bool, left: i64, right: i64, probe: bool) -> i64 (graph), module demo.control, line 98
::hgraph::Port<::hgraph::TS<::hgraph::Int>> sample_selection_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> use_left_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> left_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> right_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::sample_selection_hgl::impl_::compose(wiring_, use_left_hgl, left_hgl, right_hgl, probe_hgl);
}
}  // namespace w_

namespace n_::guarded_hgl
{
// guarded(open: bool, value: i64) -> i64 (graph), module demo.control, line 113
struct impl_
{
    // The `if` on line 114 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 114";
            static void compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                ::hgl::demo_hgl::control_hgl::m_::w_::overflow_on_large_hgl(wiring_, value_hgl);
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 114";
            static void compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
            }
        };
    
        static void wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{value_hgl.erased()};
            ::hgraph::compiled::switch_sink_(wiring_, key_.erased(), inputs_, ::std::move(branches_));
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
    {
        switch_00_::wire_(wiring_, open_hgl, value_hgl);
        return value_hgl;
    }
};
}  // namespace n_::guarded_hgl
namespace w_
{
// guarded(open: bool, value: i64) -> i64 (graph), module demo.control, line 113
::hgraph::Port<::hgraph::TS<::hgraph::Int>> guarded_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::guarded_hgl::impl_::compose(wiring_, open_hgl, value_hgl);
}
}  // namespace w_

namespace n_::three_way_hgl
{
// three_way(a: bool, b: bool, x: i64, y: i64, z: i64) -> i64 (graph), module demo.control, line 126
struct impl_
{
    // The `if` on line 127 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_01_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 127";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> z_hgl)
            {
                return y_hgl;
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 127";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> z_hgl)
            {
                return z_hgl;
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> z_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 2> inputs_{y_hgl.erased(), z_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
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
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> b_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> z_hgl)
            {
                return x_hgl;
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 127";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> b_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> z_hgl)
            {
                return switch_01_::wire_(wiring_, b_hgl, y_hgl, z_hgl);
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> b_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> z_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 4> inputs_{b_hgl.erased(), x_hgl.erased(), y_hgl.erased(), z_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> b_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> z_hgl)
    {
        return switch_00_::wire_(wiring_, a_hgl, b_hgl, x_hgl, y_hgl, z_hgl);
    }
};
}  // namespace n_::three_way_hgl
namespace w_
{
// three_way(a: bool, b: bool, x: i64, y: i64, z: i64) -> i64 (graph), module demo.control, line 126
::hgraph::Port<::hgraph::TS<::hgraph::Int>> three_way_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> b_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> z_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::three_way_hgl::impl_::compose(wiring_, a_hgl, b_hgl, x_hgl, y_hgl, z_hgl);
}
}  // namespace w_

namespace n_::scaled_hgl
{
// scaled(open: bool, value: i64, const factor: i64) -> i64 (graph), module demo.control, line 140
struct impl_
{
    // The call of `mul_` on line 142, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto name = "demo.control:mul_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            out_.set(::hglrt::mul__i64_i64(::hglrt::checked_value(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The call of `add_` on line 142, lifted (FN-6).
    struct lifted_02_
    {
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(lhs_hgl), rhs_hgl.value()));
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
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Scalar<"factor", ::hgraph::Int> factor_hgl, [[maybe_unused]] ::hgraph::Scalar<"offset", ::hgraph::Int> offset_hgl)
            {
                return ::hgraph::wire<lifted_02_>(wiring_, ::hgraph::wire<lifted_01_>(wiring_, value_hgl, static_cast<::hgraph::Int>(factor_hgl.value())), static_cast<::hgraph::Int>(offset_hgl.value()));
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 142";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Scalar<"factor", ::hgraph::Int> factor_hgl, [[maybe_unused]] ::hgraph::Scalar<"offset", ::hgraph::Int> offset_hgl)
            {
                return ::hglrt::never<::hgraph::TS<::hgraph::Int>>(wiring_);
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Int factor_hgl, [[maybe_unused]] ::hgraph::Int offset_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_, factor_hgl, offset_hgl)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_, factor_hgl, offset_hgl)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{value_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Int factor_hgl)
    {
        [[maybe_unused]] const ::hgraph::Int offset_hgl = ::hglrt::add__i64_i64(factor_hgl, 1);
        return switch_00_::wire_(wiring_, open_hgl, value_hgl, factor_hgl, offset_hgl);
    }
};
}  // namespace n_::scaled_hgl
namespace w_
{
// scaled(open: bool, value: i64, const factor: i64) -> i64 (graph), module demo.control, line 140
::hgraph::Port<::hgraph::TS<::hgraph::Int>> scaled_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::hgraph::Int factor_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::scaled_hgl::impl_::compose(wiring_, open_hgl, value_hgl, factor_hgl);
}
}  // namespace w_

namespace n_::adjusted_hgl
{
// adjusted(rising: bool, price: i64) -> i64 (graph), module demo.control, line 152
struct impl_
{
    // The `if` on line 154 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 154";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> chosen_hgl)
            {
                chosen_hgl = ::hgl::demo_hgl::control_hgl::m_::w_::count_publications_hgl(wiring_, price_hgl);
                return chosen_hgl;
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 154";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> chosen_hgl)
            {
                return chosen_hgl;
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> chosen_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 2> inputs_{price_hgl.erased(), chosen_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> rising_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl)
    {
        [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> chosen_hgl = price_hgl;
        chosen_hgl = switch_00_::wire_(wiring_, rising_hgl, price_hgl, chosen_hgl);
        return chosen_hgl;
    }
};
}  // namespace n_::adjusted_hgl
namespace w_
{
// adjusted(rising: bool, price: i64) -> i64 (graph), module demo.control, line 152
::hgraph::Port<::hgraph::TS<::hgraph::Int>> adjusted_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> rising_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::adjusted_hgl::impl_::compose(wiring_, rising_hgl, price_hgl);
}
}  // namespace w_

namespace n_::either_hgl
{
// either(rising: bool, price: i64) -> i64 (graph), module demo.control, line 165
struct impl_
{
    // The call of `add_` on line 167, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The call of `sub_` on line 167, lifted (FN-6).
    struct lifted_02_
    {
        static constexpr auto name = "demo.control:sub_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            out_.set(::hglrt::sub__i64_i64(::hglrt::checked_value(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The `if` on line 167 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 167";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl)
            {
                [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> chosen_hgl{};
                chosen_hgl = ::hgraph::wire<lifted_01_>(wiring_, price_hgl, static_cast<::hgraph::Int>(1));
                return chosen_hgl;
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 167";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl)
            {
                [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> chosen_hgl{};
                chosen_hgl = ::hgraph::wire<lifted_02_>(wiring_, price_hgl, static_cast<::hgraph::Int>(1));
                return chosen_hgl;
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{price_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> rising_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl)
    {
        [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> chosen_hgl{};
        chosen_hgl = switch_00_::wire_(wiring_, rising_hgl, price_hgl);
        return chosen_hgl;
    }
};
}  // namespace n_::either_hgl
namespace w_
{
// either(rising: bool, price: i64) -> i64 (graph), module demo.control, line 165
::hgraph::Port<::hgraph::TS<::hgraph::Int>> either_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> rising_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::either_hgl::impl_::compose(wiring_, rising_hgl, price_hgl);
}
}  // namespace w_

namespace n_::routed_hgl
{
// routed(route: i64, value: i64) -> i64 (graph), module demo.control, line 176
struct impl_
{
    // The call of `add_` on line 182, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The `switch` on line 177 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch of the `case` on line 178.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:switch on line 177";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                return value_hgl;
            }
        };
    
        // The branch of the `case` on line 179.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:switch on line 177";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                return ::hgl::demo_hgl::control_hgl::m_::w_::count_publications_hgl(wiring_, value_hgl);
            }
        };
    
        // The branch of `default`, which a value no case has selects.
        struct branch_02_
        {
            static constexpr auto name = "demo.control:switch on line 177";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                {
                }
                return ::hgraph::wire<lifted_01_>(wiring_, value_hgl, static_cast<::hgraph::Int>(100));
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Int>(1)}, ::hgraph::compile_subgraph<branch_00_>(wiring_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Int>(2)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{value_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_), ::hgraph::SwitchBranchGraph{{}, ::hgraph::compile_subgraph<branch_02_>(wiring_)})}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> route_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
    {
        return switch_00_::wire_(wiring_, route_hgl, value_hgl);
    }
};
}  // namespace n_::routed_hgl
namespace w_
{
// routed(route: i64, value: i64) -> i64 (graph), module demo.control, line 176
::hgraph::Port<::hgraph::TS<::hgraph::Int>> routed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> route_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::routed_hgl::impl_::compose(wiring_, route_hgl, value_hgl);
}
}  // namespace w_

namespace n_::large_hgl
{
// large(value: i64) -> i64 (graph), module demo.control, line 190
struct impl_
{
    // The `if` on line 191 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 191";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                return ::hgl::demo_hgl::control_hgl::m_::w_::count_publications_hgl(wiring_, value_hgl);
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 191";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                return value_hgl;
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{value_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    // The call of `gt_` on line 191, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto name = "demo.control:gt_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
        {
            out_.set(::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d61_::of_i64_hgl(::hglrt::checked_value(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
    {
        return switch_00_::wire_(wiring_, ::hgraph::wire<lifted_01_>(wiring_, value_hgl, static_cast<::hgraph::Int>(10)), value_hgl);
    }
};
}  // namespace n_::large_hgl
namespace w_
{
// large(value: i64) -> i64 (graph), module demo.control, line 190
::hgraph::Port<::hgraph::TS<::hgraph::Int>> large_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::large_hgl::impl_::compose(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::chosen_by_config_hgl
{
// chosen_by_config(const wide: bool, open: bool, value: i64) -> i64 (graph), module demo.control, line 200
struct impl_
{
    // The call of `add_` on line 204, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The `if` on line 202 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 202";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                return value_hgl;
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 202";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                return ::hgraph::wire<lifted_01_>(wiring_, value_hgl, static_cast<::hgraph::Int>(1));
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{value_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    // The call of `add_` on line 204, lifted (FN-6).
    struct lifted_02_
    {
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Bool wide_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
    {
        if (wide_hgl)
        {
            return switch_00_::wire_(wiring_, open_hgl, value_hgl);
        }
        else
        {
            return ::hgraph::wire<lifted_02_>(wiring_, value_hgl, static_cast<::hgraph::Int>(1));
        }
    }
};
}  // namespace n_::chosen_by_config_hgl
namespace w_
{
// chosen_by_config(const wide: bool, open: bool, value: i64) -> i64 (graph), module demo.control, line 200
::hgraph::Port<::hgraph::TS<::hgraph::Int>> chosen_by_config_hgl(::hgraph::Wiring& wiring_, ::hgraph::Bool wide_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::chosen_by_config_hgl::impl_::compose(wiring_, wide_hgl, open_hgl, value_hgl);
}
}  // namespace w_

namespace n_::early_hgl
{
// early(open: bool, value: i64) -> i64 (graph), module demo.control, line 216
struct impl_
{
    // The call of `add_` on line 217, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The call of `mul_` on line 218, lifted (FN-6).
    struct lifted_02_
    {
        static constexpr auto name = "demo.control:mul_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            out_.set(::hglrt::mul__i64_i64(::hglrt::checked_value(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The `if` on line 217 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 217";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                return value_hgl;
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 217";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                [[maybe_unused]] const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> v_hgl = ::hgraph::wire<lifted_01_>(wiring_, value_hgl, static_cast<::hgraph::Int>(5));
                return ::hgraph::wire<lifted_02_>(wiring_, v_hgl, static_cast<::hgraph::Int>(2));
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{value_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
    {
        return switch_00_::wire_(wiring_, open_hgl, value_hgl);
    }
};
}  // namespace n_::early_hgl
namespace w_
{
// early(open: bool, value: i64) -> i64 (graph), module demo.control, line 216
::hgraph::Port<::hgraph::TS<::hgraph::Int>> early_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::early_hgl::impl_::compose(wiring_, open_hgl, value_hgl);
}
}  // namespace w_

namespace n_::early_reused_hgl
{
// early_reused(open: bool, a: i64, b: i64) -> i64 (graph), module demo.control, line 224
struct impl_
{
    // The call of `add_` on line 228, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The `if` on line 225 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 225";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl)
            {
                return a_hgl;
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 225";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl)
            {
                [[maybe_unused]] const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> answer_hgl_l3_ = ::hgraph::wire<lifted_01_>(wiring_, b_hgl, static_cast<::hgraph::Int>(1));
                [[maybe_unused]] const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> answer_hgl_l4_ = answer_hgl_l3_;
                return answer_hgl_l4_;
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 2> inputs_{a_hgl.erased(), b_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl)
    {
        return switch_00_::wire_(wiring_, open_hgl, a_hgl, b_hgl);
    }
};
}  // namespace n_::early_reused_hgl
namespace w_
{
// early_reused(open: bool, a: i64, b: i64) -> i64 (graph), module demo.control, line 224
::hgraph::Port<::hgraph::TS<::hgraph::Int>> early_reused_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::early_reused_hgl::impl_::compose(wiring_, open_hgl, a_hgl, b_hgl);
}
}  // namespace w_

namespace n_::early_nested_reused_hgl
{
// early_nested_reused(open: bool, inner: bool, a: i64, b: i64, c: i64) -> i64 (graph), module demo.control, line 237
struct impl_
{
    // The call of `add_` on line 241, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The `if` on line 242 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_02_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 242";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> c_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> answer_hgl_l5_)
            {
                return c_hgl;
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 242";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> c_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> answer_hgl_l5_)
            {
                {
                    [[maybe_unused]] const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> answer_hgl_l6_ = answer_hgl_l5_;
                    return answer_hgl_l6_;
                }
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> c_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> answer_hgl_l5_)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 2> inputs_{c_hgl.erased(), answer_hgl_l5_.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    // The `if` on line 238 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 238";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> c_hgl)
            {
                return a_hgl;
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 238";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> c_hgl)
            {
                [[maybe_unused]] const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> answer_hgl_l5_ = ::hgraph::wire<lifted_01_>(wiring_, b_hgl, static_cast<::hgraph::Int>(1));
                return switch_02_::wire_(wiring_, inner_hgl, c_hgl, answer_hgl_l5_);
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> c_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 4> inputs_{inner_hgl.erased(), a_hgl.erased(), b_hgl.erased(), c_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> c_hgl)
    {
        return switch_00_::wire_(wiring_, open_hgl, inner_hgl, a_hgl, b_hgl, c_hgl);
    }
};
}  // namespace n_::early_nested_reused_hgl
namespace w_
{
// early_nested_reused(open: bool, inner: bool, a: i64, b: i64, c: i64) -> i64 (graph), module demo.control, line 237
::hgraph::Port<::hgraph::TS<::hgraph::Int>> early_nested_reused_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> c_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::early_nested_reused_hgl::impl_::compose(wiring_, open_hgl, inner_hgl, a_hgl, b_hgl, c_hgl);
}
}  // namespace w_

namespace n_::early_ordinary_var_reused_hgl
{
// early_ordinary_var_reused(open: bool, inner: bool, a: i64, b: i64) -> i64 (graph), module demo.control, line 253
struct impl_
{
    // The call of `add_` on line 262, lifted (FN-6).
    struct lifted_02_
    {
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The call of `add_` on line 264, lifted (FN-6).
    struct lifted_03_
    {
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The `if` on line 258 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_01_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 258";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, [[maybe_unused]] ::hgraph::Scalar<"answer#l4", ::hgraph::Int> configuration_04_)
            {
                [[maybe_unused]] auto answer_hgl_l4_ = configuration_04_.value();
                return b_hgl;
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 258";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, [[maybe_unused]] ::hgraph::Scalar<"answer#l4", ::hgraph::Int> configuration_04_)
            {
                [[maybe_unused]] auto answer_hgl_l4_ = configuration_04_.value();
                {
                    answer_hgl_l4_ = ::hglrt::add__i64_i64(answer_hgl_l4_, 2);
                    [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> answer_hgl_l5_ = ::hgraph::wire<lifted_02_>(wiring_, b_hgl, static_cast<::hgraph::Int>(answer_hgl_l4_));
                    {
                        answer_hgl_l5_ = ::hgraph::wire<lifted_03_>(wiring_, answer_hgl_l5_, static_cast<::hgraph::Int>(10));
                        return ::hglrt::selected_child_result(wiring_, answer_hgl_l5_);
                    }
                }
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, [[maybe_unused]] ::hgraph::Int answer_hgl_l4_)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_, answer_hgl_l4_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, {}, false, ::hgraph::boundary_of<branch_01_>(), [configuration_00_ = answer_hgl_l4_](::hgraph::Wiring& live_) mutable { return ::hgraph::compile_subgraph<branch_01_>(live_, configuration_00_); }, "demo.control:if on line 258:branch 1"});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{b_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    // The `if` on line 254 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 254";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl)
            {
                return a_hgl;
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 254";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl)
            {
                [[maybe_unused]] ::hgraph::Int answer_hgl_l4_ = 1;
                return switch_01_::wire_(wiring_, inner_hgl, b_hgl, answer_hgl_l4_);
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, {}, false, ::hgraph::boundary_of<branch_01_>(), [](::hgraph::Wiring& live_) mutable { return ::hgraph::compile_subgraph<branch_01_>(live_); }, "demo.control:if on line 254:branch 1"});
            const ::std::array<::hgraph::WiringPortRef, 3> inputs_{inner_hgl.erased(), a_hgl.erased(), b_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl)
    {
        return switch_00_::wire_(wiring_, open_hgl, inner_hgl, a_hgl, b_hgl);
    }
};
}  // namespace n_::early_ordinary_var_reused_hgl
namespace w_
{
// early_ordinary_var_reused(open: bool, inner: bool, a: i64, b: i64) -> i64 (graph), module demo.control, line 253
::hgraph::Port<::hgraph::TS<::hgraph::Int>> early_ordinary_var_reused_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::early_ordinary_var_reused_hgl::impl_::compose(wiring_, open_hgl, inner_hgl, a_hgl, b_hgl);
}
}  // namespace w_

namespace n_::unmatched_hgl
{
// unmatched(route: str, value: i64) -> i64 (graph), module demo.control, line 288
struct impl_
{
    // The call of `add_` on line 291, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The call of `add_` on line 292, lifted (FN-6).
    struct lifted_02_
    {
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The `switch` on line 290 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch of the `case` on line 291.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:switch on line 290";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> out_hgl)
            {
                out_hgl = ::hgraph::wire<lifted_01_>(wiring_, value_hgl, static_cast<::hgraph::Int>(1));
                return out_hgl;
            }
        };
    
        // The branch of the `case` on line 292.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:switch on line 290";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> out_hgl)
            {
                out_hgl = ::hgraph::wire<lifted_02_>(wiring_, value_hgl, static_cast<::hgraph::Int>(2));
                return out_hgl;
            }
        };
    
        // The branch a value no case has selects: it fails (CTRL-6).
        struct branch_02_
        {
            static constexpr auto name = "demo.control:switch on line 290";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> out_hgl)
            {
                return ::hglrt::unmatched<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>(wiring_, key_);
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> out_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Str>(::hgraph::Str{"a"})}, ::hgraph::compile_subgraph<branch_00_>(wiring_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Str>(::hgraph::Str{"b"})}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 2> inputs_{value_hgl.erased(), out_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_), ::hgraph::SwitchBranchGraph{{}, ::hgraph::compile_subgraph<branch_02_>(wiring_), true})}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Str>> route_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
    {
        [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> out_hgl = value_hgl;
        out_hgl = switch_00_::wire_(wiring_, route_hgl, value_hgl, out_hgl);
        return out_hgl;
    }
};
}  // namespace n_::unmatched_hgl
namespace w_
{
// unmatched(route: str, value: i64) -> i64 (graph), module demo.control, line 288
::hgraph::Port<::hgraph::TS<::hgraph::Int>> unmatched_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> route_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::unmatched_hgl::impl_::compose(wiring_, route_hgl, value_hgl);
}
}  // namespace w_

namespace n_::gated_product_hgl
{
// gated_product(open: bool, price: i64, const factors: list<i64>) -> i64 (graph), module demo.control, line 303
struct impl_
{
    // The call of `mul_` on line 306, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto name = "demo.control:mul_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            out_.set(::hglrt::mul__i64_i64(::hglrt::checked_value(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The `if` on line 306 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 306";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> running_hgl, [[maybe_unused]] ::hgraph::Scalar<"factor", ::hgraph::Int> factor_hgl)
            {
                running_hgl = ::hgraph::wire<lifted_01_>(wiring_, running_hgl, static_cast<::hgraph::Int>(factor_hgl.value()));
                return running_hgl;
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 306";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> running_hgl, [[maybe_unused]] ::hgraph::Scalar<"factor", ::hgraph::Int> factor_hgl)
            {
                return running_hgl;
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> running_hgl, [[maybe_unused]] ::hgraph::Int factor_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_, factor_hgl)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_, factor_hgl)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{running_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] const ::hglrt::list<::hgraph::Int>& factors_hgl)
    {
        [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> running_hgl = price_hgl;
        for (const ::hgraph::Int& factor_hgl : factors_hgl)
        {
            running_hgl = switch_00_::wire_(wiring_, open_hgl, running_hgl, factor_hgl);
        }
        return running_hgl;
    }
};
}  // namespace n_::gated_product_hgl
namespace w_
{
// gated_product(open: bool, price: i64, const factors: list<i64>) -> i64 (graph), module demo.control, line 303
::hgraph::Port<::hgraph::TS<::hgraph::Int>> gated_product_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, const ::hglrt::list<::hgraph::Int>& factors_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::gated_product_hgl::impl_::compose(wiring_, open_hgl, price_hgl, factors_hgl);
}
}  // namespace w_

namespace n_::sized_hgl
{
// sized(price: i64, const wide: bool) -> i64 (graph), module demo.control, line 318
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] ::hgraph::Bool wide_hgl)
    {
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
}  // namespace n_::sized_hgl
namespace w_
{
// sized(price: i64, const wide: bool) -> i64 (graph), module demo.control, line 318
::hgraph::Port<::hgraph::TS<::hgraph::Int>> sized_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, ::hgraph::Bool wide_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::sized_hgl::impl_::compose(wiring_, price_hgl, wide_hgl);
}
}  // namespace w_

namespace n_::gated_by_config_hgl
{
// gated_by_config(price: i64, const open: bool) -> i64 (graph), module demo.control, line 322
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] ::hgraph::Bool open_hgl)
    {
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
}  // namespace n_::gated_by_config_hgl
namespace w_
{
// gated_by_config(price: i64, const open: bool) -> i64 (graph), module demo.control, line 322
::hgraph::Port<::hgraph::TS<::hgraph::Int>> gated_by_config_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, ::hgraph::Bool open_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::gated_by_config_hgl::impl_::compose(wiring_, price_hgl, open_hgl);
}
}  // namespace w_

namespace n_::mixed_hgl
{
// mixed(price: i64, const wide: bool) -> i64 (graph), module demo.control, line 327
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] ::hgraph::Bool wide_hgl)
    {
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
// mixed(price: i64, const wide: bool) -> i64 (graph), module demo.control, line 327
::hgraph::Port<::hgraph::TS<::hgraph::Int>> mixed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, ::hgraph::Bool wide_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::mixed_hgl::impl_::compose(wiring_, price_hgl, wide_hgl);
}
}  // namespace w_

}  // namespace hgl::demo_hgl::control_hgl::m_

namespace hgl::demo_hgl::control_hgl::m_::t_
{

void a_conditional_child_restarts_only_after_leaving_its_branch_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, true, false, ::std::nullopt, true, ::std::nullopt};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 20, 30, 40, 50, 60};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_04_ = input_01_; const auto argument_05_ = input_03_; return ::hgl::demo_hgl::control_hgl::m_::w_::count_inside_branch_hgl(wiring_, argument_04_, argument_05_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, ::std::nullopt, ::std::nullopt, 1, 2};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

void a_branch_runs_once_with_the_values_held_when_it_starts_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{10, ::std::nullopt, ::std::nullopt, ::std::nullopt};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_04_ = input_01_; const auto argument_05_ = input_03_; return ::hgl::demo_hgl::control_hgl::m_::w_::count_inside_branch_hgl(wiring_, argument_04_, argument_05_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 1, ::std::nullopt, 1};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

void an_outer_producer_keeps_its_lifetime_across_branches_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, true, false, ::std::nullopt, true, ::std::nullopt};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 20, 30, 40, 50, 60};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_04_ = input_01_; const auto argument_05_ = input_03_; return ::hgl::demo_hgl::control_hgl::m_::w_::count_outside_branch_hgl(wiring_, argument_04_, argument_05_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, ::std::nullopt, ::std::nullopt, 5, 6};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

void an_early_return_skips_the_continuation_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, true, false};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Float>{0.0, 3.0, 0.0, 2.0};
        return ::hglrt::testing::evaluate<::hgraph::Float>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_f64_hgl(wiring_, [&] { const auto argument_04_ = input_01_; const auto argument_05_ = input_03_; return ::hgl::demo_hgl::control_hgl::m_::w_::bypass_ratio_hgl(wiring_, argument_04_, argument_05_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Float>{0.0, 1.5, 0.0, 1.0};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

void a_switch_forwards_the_selected_connection_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_012_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"left"}, ::hgraph::Str{"right"}, ::std::nullopt, ::hgraph::Str{"other"}, ::std::nullopt, ::hgraph::Str{"left"}};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3, 4, 5, 6};
        const auto trace_04_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 20, ::std::nullopt, 40, 50, 60};
        const auto trace_06_ = ::hglrt::testing::Dense<::hgraph::Int>{100, 200, 300, 400, 500, 600};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Str>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_str_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_07_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_06_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_08_ = input_01_; const auto argument_09_ = input_03_; const auto argument_010_ = input_05_; const auto argument_011_ = input_07_; return ::hgl::demo_hgl::control_hgl::m_::w_::switch_input_hgl(wiring_, argument_08_, argument_09_, argument_010_, argument_011_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_013_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 20, ::std::nullopt, 400, 500, 6};
        ::hglrt::testing::expect_same(left_012_, right_013_);
    }();
}

void a_probe_reads_a_selected_producer_that_stayed_quiet_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_012_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, ::std::nullopt, ::std::nullopt, true, ::std::nullopt};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{7, ::std::nullopt, ::std::nullopt, 9, ::std::nullopt, ::std::nullopt};
        const auto trace_04_ = ::hglrt::testing::Dense<::hgraph::Int>{20, ::std::nullopt, ::std::nullopt, ::std::nullopt, ::std::nullopt, ::std::nullopt};
        const auto trace_06_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, ::std::nullopt, true, ::std::nullopt, ::std::nullopt, true};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_07_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_06_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_08_ = input_01_; const auto argument_09_ = input_03_; const auto argument_010_ = input_05_; const auto argument_011_ = input_07_; return ::hgl::demo_hgl::control_hgl::m_::w_::sample_selection_hgl(wiring_, argument_08_, argument_09_, argument_010_, argument_011_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_013_ = ::hglrt::testing::Dense<::hgraph::Int>{7, ::std::nullopt, 20, ::std::nullopt, ::std::nullopt, 9};
        ::hglrt::testing::expect_same(left_012_, right_013_);
    }();
}

void an_outputless_branch_runs_only_while_selected_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 5, 0};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_04_ = input_01_; const auto argument_05_ = input_03_; return ::hgl::demo_hgl::control_hgl::m_::w_::guarded_hgl(wiring_, argument_04_, argument_05_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 5, 0};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("numeric.out_of_range", [&] {
        [&] {
            const auto left_014_ = [&]() {
        const auto trace_08_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true};
        const auto trace_010_ = ::hglrt::testing::Dense<::hgraph::Int>{5, 5};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_09_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_08_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_011_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_010_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_012_ = input_09_; const auto argument_013_ = input_011_; return ::hgl::demo_hgl::control_hgl::m_::w_::guarded_hgl(wiring_, argument_012_, argument_013_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
            const auto right_015_ = ::hglrt::testing::Dense<::hgraph::Int>{5, 5};
            ::hglrt::testing::expect_same(left_014_, right_015_);
        }();
    });
}

void an_else_if_chain_selects_in_order_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_015_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, true, false, ::std::nullopt};
        const auto trace_04_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3, 4};
        const auto trace_06_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 20, 30, 40};
        const auto trace_08_ = ::hglrt::testing::Dense<::hgraph::Int>{100, 200, 300, 400};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_07_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_06_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_09_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_08_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_010_ = input_01_; const auto argument_011_ = input_03_; const auto argument_012_ = input_05_; const auto argument_013_ = input_07_; const auto argument_014_ = input_09_; return ::hgl::demo_hgl::control_hgl::m_::w_::three_way_hgl(wiring_, argument_010_, argument_011_, argument_012_, argument_013_, argument_014_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_016_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 20, 300, 4};
        ::hglrt::testing::expect_same(left_015_, right_016_);
    }();
}

void a_branch_reads_ordinary_values_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_08_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, true, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3, 4};
        const ::hgraph::Int argument_04_ = 3;
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_05_ = input_01_; const auto argument_06_ = input_03_; const ::hgraph::Int argument_07_ = argument_04_; return ::hgl::demo_hgl::control_hgl::m_::w_::scaled_hgl(wiring_, argument_05_, argument_06_, argument_07_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_09_ = ::hglrt::testing::Dense<::hgraph::Int>{7, 10, ::std::nullopt, 16};
        ::hglrt::testing::expect_same(left_08_, right_09_);
    }();
}

void a_var_keeps_its_binding_where_the_branch_does_not_assign_it_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, ::std::nullopt, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 20, 30, 40, 50};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_04_ = input_01_; const auto argument_05_ = input_03_; return ::hgl::demo_hgl::control_hgl::m_::w_::adjusted_hgl(wiring_, argument_04_, argument_05_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 1, 2, 40, 1};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

void a_var_with_no_value_is_given_one_by_each_branch_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, ::std::nullopt};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 20, 30};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_04_ = input_01_; const auto argument_05_ = input_03_; return ::hgl::demo_hgl::control_hgl::m_::w_::either_hgl(wiring_, argument_04_, argument_05_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{11, 19, 29};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

void a_switch_returns_from_a_case_or_goes_on_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, ::std::nullopt, 3, 2};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{5, 6, 7, 8, 9};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_04_ = input_01_; const auto argument_05_ = input_03_; return ::hgl::demo_hgl::control_hgl::m_::w_::routed_hgl(wiring_, argument_04_, argument_05_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{5, 1, 2, 108, 1};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

void a_lifted_condition_selects_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_01_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 20, 30, 2, 40}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::control_hgl::m_::w_::large_hgl(wiring_, input_00_), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_02_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 1, 2, 2, 1};
        ::hglrt::testing::expect_same(left_01_, right_02_);
    }();
}

void a_return_under_a_wiring_time_if_has_its_continuation_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_08_ = [&]() {
        const ::hgraph::Bool argument_00_ = true;
        const auto trace_01_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, true};
        const auto trace_03_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_02_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_01_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_03_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const ::hgraph::Bool argument_05_ = argument_00_; const auto argument_06_ = input_02_; const auto argument_07_ = input_04_; return ::hgl::demo_hgl::control_hgl::m_::w_::chosen_by_config_hgl(wiring_, argument_05_, argument_06_, argument_07_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_09_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 3, 3};
        ::hglrt::testing::expect_same(left_08_, right_09_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_018_ = [&]() {
        const ::hgraph::Bool argument_010_ = false;
        const auto trace_011_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, true};
        const auto trace_013_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_012_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_011_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_014_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_013_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const ::hgraph::Bool argument_015_ = argument_010_; const auto argument_016_ = input_012_; const auto argument_017_ = input_014_; return ::hgl::demo_hgl::control_hgl::m_::w_::chosen_by_config_hgl(wiring_, argument_015_, argument_016_, argument_017_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_019_ = ::hglrt::testing::Dense<::hgraph::Int>{2, 3, 4};
        ::hglrt::testing::expect_same(left_018_, right_019_);
    }();
}

void a_let_of_a_returning_if_returns_or_goes_on_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, ::std::nullopt, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3, 4};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_04_ = input_01_; const auto argument_05_ = input_03_; return ::hgl::demo_hgl::control_hgl::m_::w_::early_hgl(wiring_, argument_04_, argument_05_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 14, 16, 4};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_017_ = [&]() {
        const auto trace_08_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, ::std::nullopt, true};
        const auto trace_010_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3, 4};
        const auto trace_012_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 20, 30, 40};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_09_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_08_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_011_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_010_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_013_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_012_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_014_ = input_09_; const auto argument_015_ = input_011_; const auto argument_016_ = input_013_; return ::hgl::demo_hgl::control_hgl::m_::w_::early_reused_hgl(wiring_, argument_014_, argument_015_, argument_016_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_018_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 21, 31, 4};
        ::hglrt::testing::expect_same(left_017_, right_018_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_034_ = [&]() {
        const auto trace_019_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, false, true};
        const auto trace_021_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, false, false};
        const auto trace_023_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3, 4};
        const auto trace_025_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 20, 30, 40};
        const auto trace_027_ = ::hglrt::testing::Dense<::hgraph::Int>{100, 200, 300, 400};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_020_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_019_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_022_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_021_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_024_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_023_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_026_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_025_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_028_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_027_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_029_ = input_020_; const auto argument_030_ = input_022_; const auto argument_031_ = input_024_; const auto argument_032_ = input_026_; const auto argument_033_ = input_028_; return ::hgl::demo_hgl::control_hgl::m_::w_::early_nested_reused_hgl(wiring_, argument_029_, argument_030_, argument_031_, argument_032_, argument_033_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_035_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 200, 31, 4};
        ::hglrt::testing::expect_same(left_034_, right_035_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_048_ = [&]() {
        const auto trace_036_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, false, true};
        const auto trace_038_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, false, false};
        const auto trace_040_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3, 4};
        const auto trace_042_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 20, 30, 40};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_037_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_036_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_039_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_038_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_041_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_040_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_043_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_042_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_044_ = input_037_; const auto argument_045_ = input_039_; const auto argument_046_ = input_041_; const auto argument_047_ = input_043_; return ::hgl::demo_hgl::control_hgl::m_::w_::early_ordinary_var_reused_hgl(wiring_, argument_044_, argument_045_, argument_046_, argument_047_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_049_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 20, 43, 4};
        ::hglrt::testing::expect_same(left_048_, right_049_);
    }();
}

void a_switch_with_no_default_runs_a_case_each_value_has_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"a"}, ::hgraph::Str{"b"}, ::std::nullopt};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Str>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_str_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_04_ = input_01_; const auto argument_05_ = input_03_; return ::hgl::demo_hgl::control_hgl::m_::w_::unmatched_hgl(wiring_, argument_04_, argument_05_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{2, 4, 5};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

void a_branch_in_an_unrolled_loop_is_configured_for_its_pass_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_08_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3};
        const ::hglrt::list<::hgraph::Int> argument_04_ = ::hglrt::list<::hgraph::Int>{2, 5};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_05_ = input_01_; const auto argument_06_ = input_03_; const ::hglrt::list<::hgraph::Int> argument_07_ = argument_04_; return ::hgl::demo_hgl::control_hgl::m_::w_::gated_product_hgl(wiring_, argument_05_, argument_06_, argument_07_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_09_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 2, 30};
        ::hglrt::testing::expect_same(left_08_, right_09_);
    }();
}

void a_wiring_time_if_composes_one_branch_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_01_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{10, 20, ::std::nullopt, 30}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::control_hgl::m_::w_::sized_hgl(wiring_, input_00_, true), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_02_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, ::std::nullopt, 3};
        ::hglrt::testing::expect_same(left_01_, right_02_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{10, 20, ::std::nullopt, 30}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::control_hgl::m_::w_::sized_hgl(wiring_, input_03_, false), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 20, ::std::nullopt, 30};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_06_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{10, 20}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::control_hgl::m_::w_::gated_by_config_hgl(wiring_, input_06_, true), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 20};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_09_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{10, 20}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::control_hgl::m_::w_::gated_by_config_hgl(wiring_, input_09_, false), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, ::std::nullopt};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_013_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_012_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{10, 20}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::control_hgl::m_::w_::mixed_hgl(wiring_, input_012_, true), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_014_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2};
        ::hglrt::testing::expect_same(left_013_, right_014_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_016_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_015_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{10, 20}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::control_hgl::m_::w_::mixed_hgl(wiring_, input_015_, false), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_017_ = ::hglrt::testing::Dense<::hgraph::Int>{5, ::std::nullopt};
        ::hglrt::testing::expect_same(left_016_, right_017_);
    }();
}

}  // namespace hgl::demo_hgl::control_hgl::m_::t_

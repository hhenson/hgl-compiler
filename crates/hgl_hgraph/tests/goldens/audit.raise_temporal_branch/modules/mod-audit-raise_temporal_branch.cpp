// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-audit-raise_temporal_branch.h"
#include "mod-core.h"

namespace hgl::audit_hgl::raise_temporal_branch_hgl::m_
{

// checked(input: i64) -> result<i64, error> (`const fn`), module audit.raise_temporal_branch, line 2
::hglrt::result<::hgraph::Int> checked_hgl([[maybe_unused]] ::hgraph::Int input_hgl)
{
    if (::hgl::core_hgl::m_::c_::i_::lt_1_1T_1T_1hgl_d57_::of_i64_hgl(input_hgl, 0))
    {
        return ::hglrt::result<::hgraph::Int>{::std::unexpect, ::hglrt::make_error(::hgraph::Str{"negative"}, ::hgraph::Str{"convert.invalid"})};
    }
    return ::hglrt::result<::hgraph::Int>{input_hgl};
}

namespace n_::observed_hgl
{
// observed(select: bool, const input: i64) -> i64 (graph), module audit.raise_temporal_branch, line 6
struct impl_
{
    // The `if` on line 7 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "audit.raise_temporal_branch:if on line 7";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Scalar<"input", ::hgraph::Int> input_hgl)
            {
                [[maybe_unused]] const ::hgraph::Int value_hgl = ::hglrt::require_result(::hgl::audit_hgl::raise_temporal_branch_hgl::m_::checked_hgl(input_hgl.value()), ::std::source_location::current());
                return ::hglrt::selected_child_result(wiring_, ::hglrt::constant<::hgraph::Int>(wiring_, value_hgl));
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "audit.raise_temporal_branch:if on line 7";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Scalar<"input", ::hgraph::Int> input_hgl)
            {
                return ::hglrt::constant<::hgraph::Int>(wiring_, 0);
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Int input_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hgraph::boundary_of<branch_00_>(), [configuration_00_ = input_hgl](::hgraph::Wiring& live_) mutable { return ::hgraph::compile_subgraph<branch_00_>(live_, configuration_00_); }, "audit.raise_temporal_branch:if on line 7:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_, input_hgl)});
            const ::std::array<::hgraph::WiringPortRef, 0> inputs_{};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, [[maybe_unused]] ::hgraph::Int input_hgl)
    {
        return switch_00_::wire_(wiring_, select_hgl, input_hgl);
    }
};
}  // namespace n_::observed_hgl
namespace w_
{
// observed(select: bool, const input: i64) -> i64 (graph), module audit.raise_temporal_branch, line 6
::hgraph::Port<::hgraph::TS<::hgraph::Int>> observed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, ::hgraph::Int input_hgl)
{
    return ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::n_::observed_hgl::impl_::compose(wiring_, select_hgl, input_hgl);
}
}  // namespace w_

namespace n_::choose_hgl
{
// choose(input: i64, select: bool, const limit: i64) -> i64 (graph), module audit.raise_temporal_branch, line 20
struct impl_
{
    // The `if` on line 21 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "audit.raise_temporal_branch:if on line 21";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, [[maybe_unused]] ::hgraph::Scalar<"limit", ::hgraph::Int> limit_hgl)
            {
                [[maybe_unused]] const ::hgraph::Int value_hgl = ::hglrt::require_result(::hgl::audit_hgl::raise_temporal_branch_hgl::m_::checked_hgl(limit_hgl.value()), ::std::source_location::current());
                if (::hgl::core_hgl::m_::c_::i_::ge_1_1T_1T_1hgl_d63_::of_i64_hgl(value_hgl, 0))
                {
                    return ::hglrt::selected_child_result(wiring_, input_hgl);
                }
                else
                {
                    return ::hglrt::selected_child_result(wiring_, input_hgl);
                }
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "audit.raise_temporal_branch:if on line 21";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, [[maybe_unused]] ::hgraph::Scalar<"limit", ::hgraph::Int> limit_hgl)
            {
                return input_hgl;
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, [[maybe_unused]] ::hgraph::Int limit_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hgraph::boundary_of<branch_00_>(), [configuration_00_ = limit_hgl](::hgraph::Wiring& live_) mutable { return ::hgraph::compile_subgraph<branch_00_>(live_, configuration_00_); }, "audit.raise_temporal_branch:if on line 21:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_, limit_hgl)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{input_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, [[maybe_unused]] ::hgraph::Int limit_hgl)
    {
        return switch_00_::wire_(wiring_, select_hgl, input_hgl, limit_hgl);
    }
};
}  // namespace n_::choose_hgl
namespace w_
{
// choose(input: i64, select: bool, const limit: i64) -> i64 (graph), module audit.raise_temporal_branch, line 20
::hgraph::Port<::hgraph::TS<::hgraph::Int>> choose_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, ::hgraph::Int limit_hgl)
{
    return ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::n_::choose_hgl::impl_::compose(wiring_, input_hgl, select_hgl, limit_hgl);
}
}  // namespace w_

namespace n_::choose_field_hgl
{
// choose_field(quote: Quote, select: bool, const limit: i64) -> i64 (graph), module audit.raise_temporal_branch, line 30
struct impl_
{
    // The `if` on line 31 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "audit.raise_temporal_branch:if on line 31";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::NativeTSB<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl>> quote_hgl, [[maybe_unused]] ::hgraph::Scalar<"limit", ::hgraph::Int> limit_hgl)
            {
                [[maybe_unused]] const ::hgraph::Int value_hgl = ::hglrt::require_result(::hgl::audit_hgl::raise_temporal_branch_hgl::m_::checked_hgl(limit_hgl.value()), ::std::source_location::current());
                return ::hglrt::selected_child_result(wiring_, ::hglrt::field_port<0>(quote_hgl));
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "audit.raise_temporal_branch:if on line 31";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::NativeTSB<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl>> quote_hgl, [[maybe_unused]] ::hgraph::Scalar<"limit", ::hgraph::Int> limit_hgl)
            {
                return ::hglrt::constant<::hgraph::Int>(wiring_, 0);
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::NativeTSB<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl>> quote_hgl, [[maybe_unused]] ::hgraph::Int limit_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hgraph::boundary_of<branch_00_>(), [configuration_00_ = limit_hgl](::hgraph::Wiring& live_) mutable { return ::hgraph::compile_subgraph<branch_00_>(live_, configuration_00_); }, "audit.raise_temporal_branch:if on line 31:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_, limit_hgl)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{quote_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::NativeTSB<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl>> quote_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, [[maybe_unused]] ::hgraph::Int limit_hgl)
    {
        return switch_00_::wire_(wiring_, select_hgl, quote_hgl, limit_hgl);
    }
};
}  // namespace n_::choose_field_hgl
namespace w_
{
// choose_field(quote: Quote, select: bool, const limit: i64) -> i64 (graph), module audit.raise_temporal_branch, line 30
::hgraph::Port<::hgraph::TS<::hgraph::Int>> choose_field_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::NativeTSB<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl>> quote_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, ::hgraph::Int limit_hgl)
{
    return ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::n_::choose_field_hgl::impl_::compose(wiring_, quote_hgl, select_hgl, limit_hgl);
}
}  // namespace w_

namespace n_::element_hgl
{
// element(values: list<i64>, select: bool, const limit: i64) -> i64 (graph), module audit.raise_temporal_branch, line 39
struct impl_
{
    // The `if` on line 40 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "audit.raise_temporal_branch:if on line 40";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl, [[maybe_unused]] ::hgraph::Scalar<"limit", ::hgraph::Int> limit_hgl)
            {
                [[maybe_unused]] const ::hgraph::Int value_hgl = ::hglrt::require_result(::hgl::audit_hgl::raise_temporal_branch_hgl::m_::checked_hgl(limit_hgl.value()), ::std::source_location::current());
                return ::hglrt::selected_child_result(wiring_, ::hglrt::element_port(values_hgl, 0));
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "audit.raise_temporal_branch:if on line 40";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl, [[maybe_unused]] ::hgraph::Scalar<"limit", ::hgraph::Int> limit_hgl)
            {
                return ::hglrt::constant<::hgraph::Int>(wiring_, 0);
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl, [[maybe_unused]] ::hgraph::Int limit_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hgraph::boundary_of<branch_00_>(), [configuration_00_ = limit_hgl](::hgraph::Wiring& live_) mutable { return ::hgraph::compile_subgraph<branch_00_>(live_, configuration_00_); }, "audit.raise_temporal_branch:if on line 40:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_, limit_hgl)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{values_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, [[maybe_unused]] ::hgraph::Int limit_hgl)
    {
        return switch_00_::wire_(wiring_, select_hgl, values_hgl, limit_hgl);
    }
};
}  // namespace n_::element_hgl
namespace w_
{
// element(values: list<i64>, select: bool, const limit: i64) -> i64 (graph), module audit.raise_temporal_branch, line 39
::hgraph::Port<::hgraph::TS<::hgraph::Int>> element_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, ::hgraph::Int limit_hgl)
{
    return ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::n_::element_hgl::impl_::compose(wiring_, values_hgl, select_hgl, limit_hgl);
}
}  // namespace w_

namespace n_::nested_hgl
{
// nested(input: i64, select: bool, inner: bool, const limit: i64) -> i64 (graph), module audit.raise_temporal_branch, line 47
struct impl_
{
    // The `if` on line 50 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_01_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "audit.raise_temporal_branch:if on line 50";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
            {
                return input_hgl;
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "audit.raise_temporal_branch:if on line 50";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
            {
                return ::hglrt::constant<::hgraph::Int>(wiring_, 0);
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{input_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    // The `if` on line 48 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "audit.raise_temporal_branch:if on line 48";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Scalar<"limit", ::hgraph::Int> limit_hgl)
            {
                [[maybe_unused]] const ::hgraph::Int value_hgl = ::hglrt::require_result(::hgl::audit_hgl::raise_temporal_branch_hgl::m_::checked_hgl(limit_hgl.value()), ::std::source_location::current());
                return ::hglrt::selected_child_result(wiring_, switch_01_::wire_(wiring_, inner_hgl, input_hgl));
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "audit.raise_temporal_branch:if on line 48";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Scalar<"limit", ::hgraph::Int> limit_hgl)
            {
                return ::hglrt::constant<::hgraph::Int>(wiring_, 0);
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Int limit_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hgraph::boundary_of<branch_00_>(), [configuration_00_ = limit_hgl](::hgraph::Wiring& live_) mutable { return ::hgraph::compile_subgraph<branch_00_>(live_, configuration_00_); }, "audit.raise_temporal_branch:if on line 48:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_, limit_hgl)});
            const ::std::array<::hgraph::WiringPortRef, 2> inputs_{input_hgl.erased(), inner_hgl.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Int limit_hgl)
    {
        return switch_00_::wire_(wiring_, select_hgl, input_hgl, inner_hgl, limit_hgl);
    }
};
}  // namespace n_::nested_hgl
namespace w_
{
// nested(input: i64, select: bool, inner: bool, const limit: i64) -> i64 (graph), module audit.raise_temporal_branch, line 47
::hgraph::Port<::hgraph::TS<::hgraph::Int>> nested_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, ::hgraph::Int limit_hgl)
{
    return ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::n_::nested_hgl::impl_::compose(wiring_, input_hgl, select_hgl, inner_hgl, limit_hgl);
}
}  // namespace w_

}  // namespace hgl::audit_hgl::raise_temporal_branch_hgl::m_

namespace hgl::audit_hgl::raise_temporal_branch_hgl::m_::t_
{

void selected_branch_raises_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_01_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Bool>{true, false}, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::w_::observed_hgl(wiring_, input_00_, 7), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_02_ = ::hglrt::testing::Dense<::hgraph::Int>{7, 0};
        ::hglrt::testing::expect_same(left_01_, right_02_);
    }();
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("convert.invalid", [&] {
        static_cast<void>([&]() {
        const auto trace_03_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        const ::hgraph::Int argument_05_ = ::hglrt::neg__i64(1);
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_03_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_06_ = input_04_; const ::hgraph::Int argument_07_ = argument_05_; return ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::w_::observed_hgl(wiring_, argument_06_, argument_07_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }());
    });
    ::hglrt::testing::statement();
    [&] {
        const auto left_013_ = [&]() {
        const auto trace_08_ = ::hglrt::testing::Dense<::hgraph::Bool>{false};
        const ::hgraph::Int argument_010_ = ::hglrt::neg__i64(1);
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_09_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_08_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_011_ = input_09_; const ::hgraph::Int argument_012_ = argument_010_; return ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::w_::observed_hgl(wiring_, argument_011_, argument_012_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_014_ = ::hglrt::testing::Dense<::hgraph::Int>{0};
        ::hglrt::testing::expect_same(left_013_, right_014_);
    }();
}

void selected_child_owns_its_result_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_08_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Int>{5};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        const ::hgraph::Int argument_04_ = 3;
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_05_ = input_01_; const auto argument_06_ = input_03_; const ::hgraph::Int argument_07_ = argument_04_; return ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::w_::choose_hgl(wiring_, argument_05_, argument_06_, argument_07_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_09_ = ::hglrt::testing::Dense<::hgraph::Int>{5};
        ::hglrt::testing::expect_same(left_08_, right_09_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_018_ = [&]() {
        const auto trace_010_ = ::hglrt::testing::Dense<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl>{::hglrt::testing::Cell<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl>{::hglrt::testing::Whole<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl>{::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl{9}}}};
        const auto trace_012_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        const ::hgraph::Int argument_014_ = 3;
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::NativeTSB<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl>> input_011_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1audit_1raise_1temporal_1branch_1_1Quote_1hgl(wiring_, ::hglrt::testing::replay_items(trace_010_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_013_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_012_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_015_ = input_011_; const auto argument_016_ = input_013_; const ::hgraph::Int argument_017_ = argument_014_; return ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::w_::choose_field_hgl(wiring_, argument_015_, argument_016_, argument_017_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_019_ = ::hglrt::testing::Dense<::hgraph::Int>{9};
        ::hglrt::testing::expect_same(left_018_, right_019_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_028_ = [&]() {
        const auto trace_020_ = ::hglrt::testing::Dense<::hglrt::list<::hgraph::Int>>{::hglrt::testing::Cell<::hglrt::list<::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{7}}}};
        const auto trace_022_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        const ::hgraph::Int argument_024_ = 3;
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> input_021_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1list_1i64_1_1hgl(wiring_, ::hglrt::testing::replay_items(trace_020_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_023_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_022_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_025_ = input_021_; const auto argument_026_ = input_023_; const ::hgraph::Int argument_027_ = argument_024_; return ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::w_::element_hgl(wiring_, argument_025_, argument_026_, argument_027_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_029_ = ::hglrt::testing::Dense<::hgraph::Int>{7};
        ::hglrt::testing::expect_same(left_028_, right_029_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_041_ = [&]() {
        const auto trace_030_ = ::hglrt::testing::Dense<::hgraph::Int>{8};
        const auto trace_032_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        const auto trace_034_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        const ::hgraph::Int argument_036_ = 3;
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_031_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_030_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_033_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_032_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_035_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_034_, start_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, [&] { const auto argument_037_ = input_031_; const auto argument_038_ = input_033_; const auto argument_039_ = input_035_; const ::hgraph::Int argument_040_ = argument_036_; return ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::w_::nested_hgl(wiring_, argument_037_, argument_038_, argument_039_, argument_040_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_042_ = ::hglrt::testing::Dense<::hgraph::Int>{8};
        ::hglrt::testing::expect_same(left_041_, right_042_);
    }();
}

}  // namespace hgl::audit_hgl::raise_temporal_branch_hgl::m_::t_

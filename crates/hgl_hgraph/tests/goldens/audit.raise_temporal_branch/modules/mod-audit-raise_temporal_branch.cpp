// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-audit-raise_temporal_branch.h"
#include "mod-core.h"

namespace hgl::audit_hgl::raise_temporal_branch_hgl::m_
{

// checked(input: i64) -> result<i64, error> (`const fn`), module audit.raise_temporal_branch, line 2
::hglrt::result<::hgraph::Int> checked_hgl([[maybe_unused]] ::hgraph::Int input_hgl)
{
    if (::hgl::core_hgl::m_::c_::i_::lt_1_1T_1T_1hgl_d111_::of_i64_hgl(input_hgl, 0))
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
                return ::hglrt::branch_result(wiring_, ::hglrt::constant<::hgraph::Int>(wiring_, 0));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Int input_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 0> inputs_{};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hglrt::branch_boundary(::hgraph::boundary_of<branch_00_>(), shaped_), ::hglrt::deferred_composer([origins_ = ::hglrt::Calls::inputs(inputs_, false), shapes_ = shaped_.shapes, configuration_00_ = input_hgl](::hgraph::Wiring& live_) mutable { ::hglrt::Calls calls_(origins_); return ::hglrt::compile_deferred_branch<branch_00_>("audit.raise_temporal_branch:if on line 7:branch 0", live_, shapes_, configuration_00_); }), "audit.raise_temporal_branch:if on line 7:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_, input_hgl)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, [[maybe_unused]] ::hgraph::Int input_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"audit.raise_temporal_branch::observed", call_site_};
        return body_(wiring_, select_hgl, input_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, [[maybe_unused]] ::hgraph::Int input_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return switch_00_::wire_(wiring_, select_hgl, input_hgl);
    }
};
}  // namespace n_::observed_hgl
namespace w_
{
// observed(select: bool, const input: i64) -> i64 (graph), module audit.raise_temporal_branch, line 6
::hgraph::Port<::hgraph::TS<::hgraph::Int>> observed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, ::hgraph::Int input_hgl, ::std::source_location call_site_)
{
    return ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::n_::observed_hgl::impl_::compose(wiring_, select_hgl, input_hgl, call_site_);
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
                if (::hgl::core_hgl::m_::c_::i_::ge_1_1T_1T_1hgl_d117_::of_i64_hgl(value_hgl, 0))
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
                return ::hglrt::branch_result(wiring_, input_hgl);
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, [[maybe_unused]] ::hgraph::Int limit_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{input_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hglrt::branch_boundary(::hgraph::boundary_of<branch_00_>(), shaped_), ::hglrt::deferred_composer([origins_ = ::hglrt::Calls::inputs(inputs_, false), shapes_ = shaped_.shapes, configuration_00_ = limit_hgl](::hgraph::Wiring& live_) mutable { ::hglrt::Calls calls_(origins_); return ::hglrt::compile_deferred_branch<branch_00_>("audit.raise_temporal_branch:if on line 21:branch 0", live_, shapes_, configuration_00_); }), "audit.raise_temporal_branch:if on line 21:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_, limit_hgl)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, [[maybe_unused]] ::hgraph::Int limit_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"audit.raise_temporal_branch::choose", call_site_};
        return body_(wiring_, input_hgl, select_hgl, limit_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, [[maybe_unused]] ::hgraph::Int limit_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return switch_00_::wire_(wiring_, select_hgl, input_hgl, limit_hgl);
    }
};
}  // namespace n_::choose_hgl
namespace w_
{
// choose(input: i64, select: bool, const limit: i64) -> i64 (graph), module audit.raise_temporal_branch, line 20
::hgraph::Port<::hgraph::TS<::hgraph::Int>> choose_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, ::hgraph::Int limit_hgl, ::std::source_location call_site_)
{
    return ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::n_::choose_hgl::impl_::compose(wiring_, input_hgl, select_hgl, limit_hgl, call_site_);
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
                return ::hglrt::branch_result(wiring_, ::hglrt::constant<::hgraph::Int>(wiring_, 0));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::NativeTSB<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl>> quote_hgl, [[maybe_unused]] ::hgraph::Int limit_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{quote_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hglrt::branch_boundary(::hgraph::boundary_of<branch_00_>(), shaped_), ::hglrt::deferred_composer([origins_ = ::hglrt::Calls::inputs(inputs_, false), shapes_ = shaped_.shapes, configuration_00_ = limit_hgl](::hgraph::Wiring& live_) mutable { ::hglrt::Calls calls_(origins_); return ::hglrt::compile_deferred_branch<branch_00_>("audit.raise_temporal_branch:if on line 31:branch 0", live_, shapes_, configuration_00_); }), "audit.raise_temporal_branch:if on line 31:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_, limit_hgl)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::NativeTSB<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl>> quote_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, [[maybe_unused]] ::hgraph::Int limit_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"audit.raise_temporal_branch::choose_field", call_site_};
        return body_(wiring_, quote_hgl, select_hgl, limit_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::NativeTSB<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl>> quote_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, [[maybe_unused]] ::hgraph::Int limit_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return switch_00_::wire_(wiring_, select_hgl, quote_hgl, limit_hgl);
    }
};
}  // namespace n_::choose_field_hgl
namespace w_
{
// choose_field(quote: Quote, select: bool, const limit: i64) -> i64 (graph), module audit.raise_temporal_branch, line 30
::hgraph::Port<::hgraph::TS<::hgraph::Int>> choose_field_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::NativeTSB<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl>> quote_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, ::hgraph::Int limit_hgl, ::std::source_location call_site_)
{
    return ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::n_::choose_field_hgl::impl_::compose(wiring_, quote_hgl, select_hgl, limit_hgl, call_site_);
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
                return ::hglrt::branch_result(wiring_, ::hglrt::constant<::hgraph::Int>(wiring_, 0));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl, [[maybe_unused]] ::hgraph::Int limit_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{values_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hglrt::branch_boundary(::hgraph::boundary_of<branch_00_>(), shaped_), ::hglrt::deferred_composer([origins_ = ::hglrt::Calls::inputs(inputs_, false), shapes_ = shaped_.shapes, configuration_00_ = limit_hgl](::hgraph::Wiring& live_) mutable { ::hglrt::Calls calls_(origins_); return ::hglrt::compile_deferred_branch<branch_00_>("audit.raise_temporal_branch:if on line 40:branch 0", live_, shapes_, configuration_00_); }), "audit.raise_temporal_branch:if on line 40:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_, limit_hgl)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, [[maybe_unused]] ::hgraph::Int limit_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"audit.raise_temporal_branch::element", call_site_};
        return body_(wiring_, values_hgl, select_hgl, limit_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, [[maybe_unused]] ::hgraph::Int limit_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return switch_00_::wire_(wiring_, select_hgl, values_hgl, limit_hgl);
    }
};
}  // namespace n_::element_hgl
namespace w_
{
// element(values: list<i64>, select: bool, const limit: i64) -> i64 (graph), module audit.raise_temporal_branch, line 39
::hgraph::Port<::hgraph::TS<::hgraph::Int>> element_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, ::hgraph::Int limit_hgl, ::std::source_location call_site_)
{
    return ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::n_::element_hgl::impl_::compose(wiring_, values_hgl, select_hgl, limit_hgl, call_site_);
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
                return ::hglrt::branch_result(wiring_, input_hgl);
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "audit.raise_temporal_branch:if on line 50";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hglrt::constant<::hgraph::Int>(wiring_, 0));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{input_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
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
                const auto port_02_ = switch_01_::wire_(wiring_, inner_hgl, input_hgl);
                return ::hglrt::selected_child_result(wiring_, port_02_);
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "audit.raise_temporal_branch:if on line 48";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Scalar<"limit", ::hgraph::Int> limit_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hglrt::constant<::hgraph::Int>(wiring_, 0));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Int limit_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 2> inputs_{input_hgl.erased(), inner_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hglrt::branch_boundary(::hgraph::boundary_of<branch_00_>(), shaped_), ::hglrt::deferred_composer([origins_ = ::hglrt::Calls::inputs(inputs_, false), shapes_ = shaped_.shapes, configuration_00_ = limit_hgl](::hgraph::Wiring& live_) mutable { ::hglrt::Calls calls_(origins_); return ::hglrt::compile_deferred_branch<branch_00_>("audit.raise_temporal_branch:if on line 48:branch 0", live_, shapes_, configuration_00_); }), "audit.raise_temporal_branch:if on line 48:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_, limit_hgl)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Int limit_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"audit.raise_temporal_branch::nested", call_site_};
        return body_(wiring_, input_hgl, select_hgl, inner_hgl, limit_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, [[maybe_unused]] ::hgraph::Int limit_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return switch_00_::wire_(wiring_, select_hgl, input_hgl, inner_hgl, limit_hgl);
    }
};
}  // namespace n_::nested_hgl
namespace w_
{
// nested(input: i64, select: bool, inner: bool, const limit: i64) -> i64 (graph), module audit.raise_temporal_branch, line 47
::hgraph::Port<::hgraph::TS<::hgraph::Int>> nested_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, ::hgraph::Int limit_hgl, ::std::source_location call_site_)
{
    return ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::n_::nested_hgl::impl_::compose(wiring_, input_hgl, select_hgl, inner_hgl, limit_hgl, call_site_);
}
}  // namespace w_

}  // namespace hgl::audit_hgl::raise_temporal_branch_hgl::m_

namespace hgl::audit_hgl::raise_temporal_branch_hgl::m_::t_
{

void selected_branch_raises_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Bool>{true, false}, start_));
        const auto port_01_ = ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::w_::observed_hgl(wiring_, input_00_, 7);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{7, 0};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("convert.invalid", [&] {
        static_cast<void>(::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_04_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        const ::hgraph::Int argument_06_ = ::hglrt::neg__i64(1);
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const auto argument_07_ = input_05_;
        const ::hgraph::Int argument_08_ = argument_06_;
        const auto port_09_ = ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::w_::observed_hgl(wiring_, argument_07_, argument_08_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_09_, ::hgraph::Str{::hglrt::testing::run_output});
    }));
    });
    ::hglrt::testing::statement();
    [&] {
        const auto left_016_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_010_ = ::hglrt::testing::Dense<::hgraph::Bool>{false};
        const ::hgraph::Int argument_012_ = ::hglrt::neg__i64(1);
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_011_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_010_, start_));
        const auto argument_013_ = input_011_;
        const ::hgraph::Int argument_014_ = argument_012_;
        const auto port_015_ = ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::w_::observed_hgl(wiring_, argument_013_, argument_014_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_015_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_017_ = ::hglrt::testing::Dense<::hgraph::Int>{0};
        ::hglrt::testing::expect_same(left_016_, right_017_);
    }();
}

void selected_child_owns_its_result_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_09_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Int>{5};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        const ::hgraph::Int argument_04_ = 3;
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_05_ = input_01_;
        const auto argument_06_ = input_03_;
        const ::hgraph::Int argument_07_ = argument_04_;
        const auto port_08_ = ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::w_::choose_hgl(wiring_, argument_05_, argument_06_, argument_07_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_08_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_010_ = ::hglrt::testing::Dense<::hgraph::Int>{5};
        ::hglrt::testing::expect_same(left_09_, right_010_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_020_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_011_ = ::hglrt::testing::Dense<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl>{::hglrt::testing::Cell<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl>{::hglrt::testing::Whole<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl>{::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl{9}}}};
        const auto trace_013_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        const ::hgraph::Int argument_015_ = 3;
        const ::hgraph::Port<::hgraph::NativeTSB<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl>> input_012_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1audit_1raise_1temporal_1branch_1_1Quote_1hgl(wiring_, ::hglrt::testing::replay_items(trace_011_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_014_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_013_, start_));
        const auto argument_016_ = input_012_;
        const auto argument_017_ = input_014_;
        const ::hgraph::Int argument_018_ = argument_015_;
        const auto port_019_ = ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::w_::choose_field_hgl(wiring_, argument_016_, argument_017_, argument_018_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_019_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_021_ = ::hglrt::testing::Dense<::hgraph::Int>{9};
        ::hglrt::testing::expect_same(left_020_, right_021_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_031_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_022_ = ::hglrt::testing::Dense<::hglrt::list<::hgraph::Int>>{::hglrt::testing::Cell<::hglrt::list<::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{7}}}};
        const auto trace_024_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        const ::hgraph::Int argument_026_ = 3;
        const ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> input_023_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1list_1i64_1_1hgl(wiring_, ::hglrt::testing::replay_items(trace_022_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_025_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_024_, start_));
        const auto argument_027_ = input_023_;
        const auto argument_028_ = input_025_;
        const ::hgraph::Int argument_029_ = argument_026_;
        const auto port_030_ = ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::w_::element_hgl(wiring_, argument_027_, argument_028_, argument_029_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_030_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_032_ = ::hglrt::testing::Dense<::hgraph::Int>{7};
        ::hglrt::testing::expect_same(left_031_, right_032_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_045_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_033_ = ::hglrt::testing::Dense<::hgraph::Int>{8};
        const auto trace_035_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        const auto trace_037_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        const ::hgraph::Int argument_039_ = 3;
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_034_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_033_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_036_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_035_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_038_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_037_, start_));
        const auto argument_040_ = input_034_;
        const auto argument_041_ = input_036_;
        const auto argument_042_ = input_038_;
        const ::hgraph::Int argument_043_ = argument_039_;
        const auto port_044_ = ::hgl::audit_hgl::raise_temporal_branch_hgl::m_::w_::nested_hgl(wiring_, argument_040_, argument_041_, argument_042_, argument_043_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_044_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_046_ = ::hglrt::testing::Dense<::hgraph::Int>{8};
        ::hglrt::testing::expect_same(left_045_, right_046_);
    }();
}

}  // namespace hgl::audit_hgl::raise_temporal_branch_hgl::m_::t_

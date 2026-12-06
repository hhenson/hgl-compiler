// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-audit-raise_temporal_branch.h"
#include "mod-core.h"

// Names this file writes, which no macro of a header above takes.
#undef audit
#undef checked
#undef core
#undef input
#undef name
#undef observed
#undef raise_temporal_branch
#undef record
#undef replay
#undef select
#undef selected_branch_raises
#undef value

namespace hgl::audit::raise_temporal_branch::m_
{

// checked(input: i64) -> result<i64, error> (`const fn`), module audit.raise_temporal_branch, line 2
::hglrt::result<::hgraph::Int> checked([[maybe_unused]] ::hgraph::Int input)
{
    if (::hgl::core::m_::c_::i_::lt_1_1T_1T_d57_::of_i64(input, 0))
    {
        return ::hglrt::result<::hgraph::Int>{::std::unexpect, ::hglrt::make_error(::hgraph::Str{"negative"}, ::hgraph::Str{"convert.invalid"})};
    }
    return ::hglrt::result<::hgraph::Int>{input};
}

namespace n_::observed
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
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Scalar<"input", ::hgraph::Int> input)
            {
                [[maybe_unused]] const ::hgraph::Int value = ::hglrt::require_result(::hgl::audit::raise_temporal_branch::m_::checked(input.value()), ::std::source_location::current());
                return ::hglrt::constant<::hgraph::Int>(wiring_, value);
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "audit.raise_temporal_branch:if on line 7";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Scalar<"input", ::hgraph::Int> input)
            {
                return ::hglrt::constant<::hgraph::Int>(wiring_, 0);
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Int input)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hgraph::boundary_of<branch_00_>(), [configuration_00_ = input](::hgraph::Wiring& live_) mutable { return ::hgraph::compile_subgraph<branch_00_>(live_, configuration_00_); }, "audit.raise_temporal_branch:if on line 7:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_, input)});
            const ::std::array<::hgraph::WiringPortRef, 0> inputs_{};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select, [[maybe_unused]] ::hgraph::Int input)
    {
        return switch_00_::wire_(wiring_, select, input);
    }
};
}  // namespace n_::observed
namespace w_
{
// observed(select: bool, const input: i64) -> i64 (graph), module audit.raise_temporal_branch, line 6
::hgraph::Port<::hgraph::TS<::hgraph::Int>> observed(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select, ::hgraph::Int input)
{
    return ::hgl::audit::raise_temporal_branch::m_::n_::observed::impl_::compose(wiring_, select, input);
}
}  // namespace w_

}  // namespace hgl::audit::raise_temporal_branch::m_

namespace hgl::audit::raise_temporal_branch::m_::t_
{

void selected_branch_raises()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_01_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_00_ = ::hgl::core::m_::w_::i_::replay::of_bool(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Bool>{true, false}, start_));
        ::hgl::core::m_::w_::i_::record::of_i64(wiring_, ::hgl::audit::raise_temporal_branch::m_::w_::observed(wiring_, input_00_, 7), ::hgraph::Str{::hglrt::testing::run_output});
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
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_04_ = ::hgl::core::m_::w_::i_::replay::of_bool(wiring_, ::hglrt::testing::replay_items(trace_03_, start_));
        ::hgl::core::m_::w_::i_::record::of_i64(wiring_, [&] { const auto argument_06_ = input_04_; const ::hgraph::Int argument_07_ = argument_05_; return ::hgl::audit::raise_temporal_branch::m_::w_::observed(wiring_, argument_06_, argument_07_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }());
    });
    ::hglrt::testing::statement();
    [&] {
        const auto left_013_ = [&]() {
        const auto trace_08_ = ::hglrt::testing::Dense<::hgraph::Bool>{false};
        const ::hgraph::Int argument_010_ = ::hglrt::neg__i64(1);
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_09_ = ::hgl::core::m_::w_::i_::replay::of_bool(wiring_, ::hglrt::testing::replay_items(trace_08_, start_));
        ::hgl::core::m_::w_::i_::record::of_i64(wiring_, [&] { const auto argument_011_ = input_09_; const ::hgraph::Int argument_012_ = argument_010_; return ::hgl::audit::raise_temporal_branch::m_::w_::observed(wiring_, argument_011_, argument_012_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_014_ = ::hglrt::testing::Dense<::hgraph::Int>{0};
        ::hglrt::testing::expect_same(left_013_, right_014_);
    }();
}

}  // namespace hgl::audit::raise_temporal_branch::m_::t_

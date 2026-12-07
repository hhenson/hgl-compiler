// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-store-child_start.h"
#include "mod-core.h"

// Names this file writes, which no macro of a header above takes.
#undef GlobalState
#undef ZeroPolicy
#undef add_configured
#undef aliases_share_the_run_store_within_one_child
#undef an_unselected_child_does_not_read_the_store
#undef apply_graph
#undef child_start
#undef choice
#undef core
#undef demo
#undef different_arms_use_the_same_run_store
#undef enabled
#undef extra
#undef fail
#undef failing_graph
#undef first
#undef global_state
#undef ignored
#undef increment_when_composed
#undef kept
#undef logger
#undef missing
#undef n
#undef name
#undef packed_graph
#undef pulse
#undef read_at_start
#undef read_now
#undef record
#undef replay
#undef second
#undef seeded
#undef seeded_callbacks
#undef seen
#undef selected
#undef selected_callbacks
#undef selected_child_can_write_without_a_result
#undef selected_failure
#undef selected_fallible_callback
#undef selected_graph_call
#undef selected_graph_call_composes_on_the_live_store
#undef selected_if
#undef selected_kept_alias
#undef selected_logger_alias
#undef selected_lowered_graphs_compose_on_the_live_store
#undef selected_read_and_write_aliases
#undef selected_sink
#undef selected_switch
#undef selected_switch_aliases
#undef selected_switch_branch_orders_its_start
#undef selected_test_scoped_graph
#undef specialized_failure_waits_for_selection
#undef step
#undef store
#undef store_aliases_keep_the_capability_type
#undef store_read_selects_wiring_on_each_activation
#undef updated
#undef value
#undef visits
#undef which
#undef wiring_from_store
#undef wrap_generic
#undef writes_before_dependent_start_on_each_selection

namespace hgl::demo::store::child_start::m_
{

namespace n_::read_now
{
// read_now(pulse: i64) -> i64 (node), module demo.store.child_start, line 3
struct impl_
{
    static constexpr auto name = "demo.store.child_start::read_now";

    static void eval([[maybe_unused]] ::hgraph::In<"pulse", ::hgraph::TS<::hgraph::Int>> pulse, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_, [[maybe_unused]] ::hgraph::GlobalStateView capability_01_)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state{capability_01_};
        // when, line 5 (TIME-3)
        {
            out_.set(::hglrt::require_result(::hglrt::get_store_result<::hgraph::Int>(global_state, ::hglrt::checked_store_key(::hgraph::Str{"visits"})), ::std::source_location::current()));
            return;
        }
    }
};
}  // namespace n_::read_now
namespace w_
{
// read_now(pulse: i64) -> i64 (node), module demo.store.child_start, line 3
::hgraph::Port<::hgraph::TS<::hgraph::Int>> read_now(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
{
    return ::hgraph::wire<::hgl::demo::store::child_start::m_::n_::read_now::impl_>(wiring_, pulse);
}
}  // namespace w_

namespace n_::read_at_start
{
// read_at_start(pulse: i64) -> i64 (node), module demo.store.child_start, line 8
struct impl_
{
    static constexpr auto name = "demo.store.child_start::read_at_start";

    // The node's `state` and `cache` (TIME-6).
    struct state_type_
    {
        ::hgraph::Int seen{};
    };

    static void start([[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::GlobalStateView capability_02_)
    {
        state_.set(state_type_{});
        state_type_& kept_ = state_.modify();
        [[maybe_unused]] auto& seen = kept_.seen;
        [[maybe_unused]] const ::hglrt::GlobalState global_state{capability_02_};
        seen = ::hglrt::neg__i64(1);
        seen = ::hglrt::require_result(::hglrt::get_store_result<::hgraph::Int>(global_state, ::hglrt::checked_store_key(::hgraph::Str{"visits"})), ::std::source_location::current());
    }

    static void eval([[maybe_unused]] ::hgraph::In<"pulse", ::hgraph::TS<::hgraph::Int>> pulse, [[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        state_type_& kept_ = state_.modify();
        [[maybe_unused]] auto& seen = kept_.seen;
        // when, line 12 (TIME-3)
        {
            out_.set(seen);
            return;
        }
    }
};
}  // namespace n_::read_at_start
}  // namespace hgl::demo::store::child_start::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo::store::child_start::m_::n_::read_at_start::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo::store::child_start::m_::n_::read_at_start::impl_::state_type_>("hgl:demo.store.child_start::read_at_start.state");
    }
};

namespace hgl::demo::store::child_start::m_
{
namespace w_
{
// read_at_start(pulse: i64) -> i64 (node), module demo.store.child_start, line 8
::hgraph::Port<::hgraph::TS<::hgraph::Int>> read_at_start(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
{
    return ::hgraph::wire<::hgl::demo::store::child_start::m_::n_::read_at_start::impl_>(wiring_, pulse);
}
}  // namespace w_

namespace n_::selected_if
{
// selected_if(enabled: bool, pulse: i64, const step: i64) -> i64 (graph), module demo.store.child_start, line 17
struct impl_
{
    // The `if` on line 20 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.store.child_start:if on line 20";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse, [[maybe_unused]] ::hgraph::Scalar<"step", ::hgraph::Int> step)
            {
                [[maybe_unused]] const ::hglrt::GlobalState global_state{wiring_.global_state()};
                [[maybe_unused]] const ::hgraph::Int visits = ::hglrt::require_result(::hglrt::get_store_result<::hgraph::Int>(global_state, ::hglrt::checked_store_key(::hgraph::Str{"visits"})), ::std::source_location::current());
                [&] { const ::hglrt::GlobalState& argument_01_ = global_state; const ::hgraph::Str argument_02_ = ::hgraph::Str{"visits"}; const ::hgraph::Int argument_03_ = ::hglrt::add__i64_i64(visits, step.value()); return ::hglrt::put_GlobalState_str_V<::hgraph::Int>(argument_01_, ::hglrt::checked_store_key(argument_02_), argument_03_); }();
                [[maybe_unused]] const ::hgraph::Int updated = ::hglrt::require_result(::hglrt::get_store_result<::hgraph::Int>(global_state, ::hglrt::checked_store_key(::hgraph::Str{"visits"})), ::std::source_location::current());
                [&] { const ::hglrt::GlobalState& argument_04_ = global_state; const ::hgraph::Str argument_05_ = ::hgraph::Str{"visits"}; const ::hgraph::Int argument_06_ = ::hglrt::mul__i64_i64(updated, 2); return ::hglrt::put_GlobalState_str_V<::hgraph::Int>(argument_04_, ::hglrt::checked_store_key(argument_05_), argument_06_); }();
                return ::hglrt::selected_child_result(wiring_, ::hgl::demo::store::child_start::m_::w_::read_at_start(wiring_, pulse));
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.store.child_start:if on line 20";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse, [[maybe_unused]] ::hgraph::Scalar<"step", ::hgraph::Int> step)
            {
                return ::hgl::demo::store::child_start::m_::w_::read_now(wiring_, pulse);
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse, [[maybe_unused]] ::hgraph::Int step)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hgraph::boundary_of<branch_00_>(), [configuration_00_ = step](::hgraph::Wiring& live_) mutable { return ::hgraph::compile_subgraph<branch_00_>(live_, configuration_00_); }, "demo.store.child_start:if on line 20:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_, step)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{pulse.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse, [[maybe_unused]] ::hgraph::Int step)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state{wiring_.global_state()};
        ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 0);
        return switch_00_::wire_(wiring_, enabled, pulse, step);
    }
};
}  // namespace n_::selected_if
namespace w_
{
// selected_if(enabled: bool, pulse: i64, const step: i64) -> i64 (graph), module demo.store.child_start, line 17
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_if(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse, ::hgraph::Int step)
{
    return ::hgl::demo::store::child_start::m_::n_::selected_if::impl_::compose(wiring_, enabled, pulse, step);
}
}  // namespace w_

namespace n_::selected_switch
{
// selected_switch(choice: i64, pulse: i64) -> i64 (graph), module demo.store.child_start, line 31
struct impl_
{
    // The `switch` on line 34 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch of the `case` on line 35.
        struct branch_00_
        {
            static constexpr auto name = "demo.store.child_start:switch on line 34";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
            {
                [[maybe_unused]] const ::hglrt::GlobalState global_state{wiring_.global_state()};
                ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 5);
                return ::hglrt::selected_child_result(wiring_, ::hgl::demo::store::child_start::m_::w_::read_at_start(wiring_, pulse));
            }
        };
    
        // The branch of `default`, which a value no case has selects.
        struct branch_01_
        {
            static constexpr auto name = "demo.store.child_start:switch on line 34";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
            {
                return ::hgl::demo::store::child_start::m_::w_::read_now(wiring_, pulse);
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Int>(1)}, {}, false, ::hgraph::boundary_of<branch_00_>(), [](::hgraph::Wiring& live_) mutable { return ::hgraph::compile_subgraph<branch_00_>(live_); }, "demo.store.child_start:switch on line 34:branch 0"});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{pulse.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_), ::hgraph::SwitchBranchGraph{{}, ::hgraph::compile_subgraph<branch_01_>(wiring_)})}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> choice, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state{wiring_.global_state()};
        ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 0);
        return switch_00_::wire_(wiring_, choice, pulse);
    }
};
}  // namespace n_::selected_switch
namespace w_
{
// selected_switch(choice: i64, pulse: i64) -> i64 (graph), module demo.store.child_start, line 31
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_switch(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> choice, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
{
    return ::hgl::demo::store::child_start::m_::n_::selected_switch::impl_::compose(wiring_, choice, pulse);
}
}  // namespace w_

namespace n_::selected_sink
{
// selected_sink(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 44
struct impl_
{
    // The `if` on line 47 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.store.child_start:if on line 47";
            static void compose([[maybe_unused]] ::hgraph::Wiring& wiring_)
            {
                [[maybe_unused]] const ::hglrt::GlobalState global_state{wiring_.global_state()};
                ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 7);
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.store.child_start:if on line 47";
            static void compose([[maybe_unused]] ::hgraph::Wiring& wiring_)
            {
            }
        };
    
        static void wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hgraph::boundary_of<branch_00_>(), [](::hgraph::Wiring& live_) mutable { return ::hgraph::compile_subgraph<branch_00_>(live_); }, "demo.store.child_start:if on line 47:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 0> inputs_{};
            ::hgraph::compiled::switch_sink_(wiring_, key_.erased(), inputs_, ::std::move(branches_));
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state{wiring_.global_state()};
        ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 0);
        switch_00_::wire_(wiring_, enabled);
        return ::hgl::demo::store::child_start::m_::w_::read_now(wiring_, pulse);
    }
};
}  // namespace n_::selected_sink
namespace w_
{
// selected_sink(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 44
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_sink(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
{
    return ::hgl::demo::store::child_start::m_::n_::selected_sink::impl_::compose(wiring_, enabled, pulse);
}
}  // namespace w_

namespace n_::selected_failure
{
// selected_failure(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 51
struct impl_
{
    // The `if` on line 53 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.store.child_start:if on line 53";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
            {
                [[maybe_unused]] const ::hglrt::GlobalState global_state{wiring_.global_state()};
                [[maybe_unused]] const ::hgraph::Int missing = ::hglrt::require_result(::hglrt::get_store_result<::hgraph::Int>(global_state, ::hglrt::checked_store_key(::hgraph::Str{"missing"})), ::std::source_location::current());
                ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), missing);
                return ::hglrt::selected_child_result(wiring_, pulse);
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.store.child_start:if on line 53";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
            {
                return pulse;
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hgraph::boundary_of<branch_00_>(), [](::hgraph::Wiring& live_) mutable { return ::hgraph::compile_subgraph<branch_00_>(live_); }, "demo.store.child_start:if on line 53:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{pulse.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state{wiring_.global_state()};
        return switch_00_::wire_(wiring_, enabled, pulse);
    }
};
}  // namespace n_::selected_failure
namespace w_
{
// selected_failure(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 51
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_failure(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
{
    return ::hgl::demo::store::child_start::m_::n_::selected_failure::impl_::compose(wiring_, enabled, pulse);
}
}  // namespace w_

namespace n_::selected_logger_alias
{
// selected_logger_alias(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 63
struct impl_
{
    // The `if` on line 67 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.store.child_start:if on line 67";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
            {
                [[maybe_unused]] const ::hglrt::GlobalState logger{wiring_.global_state()};
                ::hglrt::put_GlobalState_str_V<::hgraph::Int>(logger, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 9);
                return ::hglrt::selected_child_result(wiring_, ::hgl::demo::store::child_start::m_::w_::read_at_start(wiring_, pulse));
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.store.child_start:if on line 67";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
            {
                return ::hgl::demo::store::child_start::m_::w_::read_now(wiring_, pulse);
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hgraph::boundary_of<branch_00_>(), [](::hgraph::Wiring& live_) mutable { return ::hgraph::compile_subgraph<branch_00_>(live_); }, "demo.store.child_start:if on line 67:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{pulse.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state{wiring_.global_state()};
        ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 0);
        [[maybe_unused]] const ::hglrt::GlobalState& logger = global_state;
        return switch_00_::wire_(wiring_, enabled, pulse);
    }
};
}  // namespace n_::selected_logger_alias
namespace w_
{
// selected_logger_alias(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 63
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_logger_alias(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
{
    return ::hgl::demo::store::child_start::m_::n_::selected_logger_alias::impl_::compose(wiring_, enabled, pulse);
}
}  // namespace w_

namespace n_::selected_kept_alias
{
// selected_kept_alias(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 73
struct impl_
{
    // The `if` on line 77 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.store.child_start:if on line 77";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
            {
                [[maybe_unused]] const ::hglrt::GlobalState kept{wiring_.global_state()};
                ::hglrt::put_GlobalState_str_V<::hgraph::Int>(kept, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 9);
                return ::hglrt::selected_child_result(wiring_, ::hgl::demo::store::child_start::m_::w_::read_at_start(wiring_, pulse));
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.store.child_start:if on line 77";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
            {
                return ::hgl::demo::store::child_start::m_::w_::read_now(wiring_, pulse);
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hgraph::boundary_of<branch_00_>(), [](::hgraph::Wiring& live_) mutable { return ::hgraph::compile_subgraph<branch_00_>(live_); }, "demo.store.child_start:if on line 77:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{pulse.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state{wiring_.global_state()};
        ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 0);
        [[maybe_unused]] const ::hglrt::GlobalState& kept = global_state;
        return switch_00_::wire_(wiring_, enabled, pulse);
    }
};
}  // namespace n_::selected_kept_alias
namespace w_
{
// selected_kept_alias(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 73
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_kept_alias(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
{
    return ::hgl::demo::store::child_start::m_::n_::selected_kept_alias::impl_::compose(wiring_, enabled, pulse);
}
}  // namespace w_

namespace n_::selected_switch_aliases
{
// selected_switch_aliases(choice: i64, pulse: i64) -> i64 (graph), module demo.store.child_start, line 83
struct impl_
{
    // The `switch` on line 88 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch of the `case` on line 89.
        struct branch_00_
        {
            static constexpr auto name = "demo.store.child_start:switch on line 88";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
            {
                [[maybe_unused]] const ::hglrt::GlobalState first{wiring_.global_state()};
                [[maybe_unused]] const ::hglrt::GlobalState second{wiring_.global_state()};
                ::hglrt::put_GlobalState_str_V<::hgraph::Int>(first, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 4);
                return ::hglrt::selected_child_result(wiring_, ::hgl::demo::store::child_start::m_::w_::read_at_start(wiring_, pulse));
            }
        };
    
        // The branch of the `case` on line 92.
        struct branch_01_
        {
            static constexpr auto name = "demo.store.child_start:switch on line 88";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
            {
                [[maybe_unused]] const ::hglrt::GlobalState first{wiring_.global_state()};
                [[maybe_unused]] const ::hglrt::GlobalState second{wiring_.global_state()};
                ::hglrt::put_GlobalState_str_V<::hgraph::Int>(second, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 8);
                return ::hglrt::selected_child_result(wiring_, ::hgl::demo::store::child_start::m_::w_::read_at_start(wiring_, pulse));
            }
        };
    
        // The branch of `default`, which a value no case has selects.
        struct branch_02_
        {
            static constexpr auto name = "demo.store.child_start:switch on line 88";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
            {
                return ::hgl::demo::store::child_start::m_::w_::read_now(wiring_, pulse);
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Int>(1)}, {}, false, ::hgraph::boundary_of<branch_00_>(), [](::hgraph::Wiring& live_) mutable { return ::hgraph::compile_subgraph<branch_00_>(live_); }, "demo.store.child_start:switch on line 88:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Int>(2)}, {}, false, ::hgraph::boundary_of<branch_01_>(), [](::hgraph::Wiring& live_) mutable { return ::hgraph::compile_subgraph<branch_01_>(live_); }, "demo.store.child_start:switch on line 88:branch 1"});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{pulse.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_), ::hgraph::SwitchBranchGraph{{}, ::hgraph::compile_subgraph<branch_02_>(wiring_)})}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> choice, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state{wiring_.global_state()};
        ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 0);
        [[maybe_unused]] const ::hglrt::GlobalState& first = global_state;
        [[maybe_unused]] const ::hglrt::GlobalState& second = global_state;
        return switch_00_::wire_(wiring_, choice, pulse);
    }
};
}  // namespace n_::selected_switch_aliases
namespace w_
{
// selected_switch_aliases(choice: i64, pulse: i64) -> i64 (graph), module demo.store.child_start, line 83
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_switch_aliases(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> choice, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
{
    return ::hgl::demo::store::child_start::m_::n_::selected_switch_aliases::impl_::compose(wiring_, choice, pulse);
}
}  // namespace w_

namespace n_::selected_read_and_write_aliases
{
// selected_read_and_write_aliases(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 99
struct impl_
{
    // The `if` on line 103 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.store.child_start:if on line 103";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
            {
                [[maybe_unused]] const ::hglrt::GlobalState global_state{wiring_.global_state()};
                [[maybe_unused]] const ::hglrt::GlobalState kept{wiring_.global_state()};
                [[maybe_unused]] const ::hgraph::Int visits = ::hglrt::require_result(::hglrt::get_store_result<::hgraph::Int>(global_state, ::hglrt::checked_store_key(::hgraph::Str{"visits"})), ::std::source_location::current());
                [&] { const ::hglrt::GlobalState& argument_01_ = kept; const ::hgraph::Str argument_02_ = ::hgraph::Str{"visits"}; const ::hgraph::Int argument_03_ = ::hglrt::add__i64_i64(visits, 1); return ::hglrt::put_GlobalState_str_V<::hgraph::Int>(argument_01_, ::hglrt::checked_store_key(argument_02_), argument_03_); }();
                return ::hglrt::selected_child_result(wiring_, ::hgl::demo::store::child_start::m_::w_::read_at_start(wiring_, pulse));
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.store.child_start:if on line 103";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
            {
                return ::hgl::demo::store::child_start::m_::w_::read_now(wiring_, pulse);
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hgraph::boundary_of<branch_00_>(), [](::hgraph::Wiring& live_) mutable { return ::hgraph::compile_subgraph<branch_00_>(live_); }, "demo.store.child_start:if on line 103:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{pulse.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state{wiring_.global_state()};
        ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 0);
        [[maybe_unused]] const ::hglrt::GlobalState& kept = global_state;
        return switch_00_::wire_(wiring_, enabled, pulse);
    }
};
}  // namespace n_::selected_read_and_write_aliases
namespace w_
{
// selected_read_and_write_aliases(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 99
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_read_and_write_aliases(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
{
    return ::hgl::demo::store::child_start::m_::n_::selected_read_and_write_aliases::impl_::compose(wiring_, enabled, pulse);
}
}  // namespace w_

namespace n_::add_configured
{
// add_configured(pulse: i64, const extra: i64) -> i64 (node), module demo.store.child_start, line 143
struct impl_
{
    static constexpr auto name = "demo.store.child_start::add_configured";

    static void eval([[maybe_unused]] ::hgraph::In<"pulse", ::hgraph::TS<::hgraph::Int>> pulse, [[maybe_unused]] ::hgraph::Scalar<"extra", ::hgraph::Int> extra, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 144 (TIME-3)
        {
            out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(pulse), extra.value()));
            return;
        }
    }
};
}  // namespace n_::add_configured
namespace w_
{
// add_configured(pulse: i64, const extra: i64) -> i64 (node), module demo.store.child_start, line 143
::hgraph::Port<::hgraph::TS<::hgraph::Int>> add_configured(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse, ::hgraph::Int extra)
{
    return ::hgraph::wire<::hgl::demo::store::child_start::m_::n_::add_configured::impl_>(wiring_, pulse, extra);
}
}  // namespace w_

namespace n_::wiring_from_store
{
// wiring_from_store(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 149
struct impl_
{
    // The `if` on line 152 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.store.child_start:if on line 152";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
            {
                [[maybe_unused]] const ::hglrt::GlobalState global_state{wiring_.global_state()};
                [[maybe_unused]] const ::hgraph::Int visits = ::hglrt::require_result(::hglrt::get_store_result<::hgraph::Int>(global_state, ::hglrt::checked_store_key(::hgraph::Str{"visits"})), ::std::source_location::current());
                [&] { const ::hglrt::GlobalState& argument_01_ = global_state; const ::hgraph::Str argument_02_ = ::hgraph::Str{"visits"}; const ::hgraph::Int argument_03_ = ::hglrt::add__i64_i64(visits, 1); return ::hglrt::put_GlobalState_str_V<::hgraph::Int>(argument_01_, ::hglrt::checked_store_key(argument_02_), argument_03_); }();
                return ::hglrt::selected_child_result(wiring_, [&]() -> ::hgraph::Port<::hgraph::TS<::hgraph::Int>> {
        if (::hglrt::eq__i64_i64_f64_f64(visits, 0, 0.0, 0.0))
        {
            return ::hglrt::selected_child_result(wiring_, ::hgl::demo::store::child_start::m_::w_::add_configured(wiring_, pulse, 100));
        }
        else
        {
            return ::hglrt::selected_child_result(wiring_, ::hgl::demo::store::child_start::m_::w_::add_configured(wiring_, pulse, 200));
        }
    }());
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.store.child_start:if on line 152";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
            {
                return ::hgl::demo::store::child_start::m_::w_::read_now(wiring_, pulse);
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hgraph::boundary_of<branch_00_>(), [](::hgraph::Wiring& live_) mutable { return ::hgraph::compile_subgraph<branch_00_>(live_); }, "demo.store.child_start:if on line 152:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{pulse.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state{wiring_.global_state()};
        ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 0);
        return switch_00_::wire_(wiring_, enabled, pulse);
    }
};
}  // namespace n_::wiring_from_store
namespace w_
{
// wiring_from_store(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 149
::hgraph::Port<::hgraph::TS<::hgraph::Int>> wiring_from_store(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
{
    return ::hgl::demo::store::child_start::m_::n_::wiring_from_store::impl_::compose(wiring_, enabled, pulse);
}
}  // namespace w_

namespace n_::increment_when_composed
{
// increment_when_composed(pulse: i64) -> i64 (graph), module demo.store.child_start, line 166
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state{wiring_.global_state()};
        [[maybe_unused]] const ::hgraph::Int visits = ::hglrt::require_result(::hglrt::get_store_result<::hgraph::Int>(global_state, ::hglrt::checked_store_key(::hgraph::Str{"visits"})), ::std::source_location::current());
        [&] { const ::hglrt::GlobalState& argument_00_ = global_state; const ::hgraph::Str argument_01_ = ::hgraph::Str{"visits"}; const ::hgraph::Int argument_02_ = ::hglrt::add__i64_i64(visits, 1); return ::hglrt::put_GlobalState_str_V<::hgraph::Int>(argument_00_, ::hglrt::checked_store_key(argument_01_), argument_02_); }();
        return ::hgl::demo::store::child_start::m_::w_::add_configured(wiring_, pulse, visits);
    }
};
}  // namespace n_::increment_when_composed
namespace w_
{
// increment_when_composed(pulse: i64) -> i64 (graph), module demo.store.child_start, line 166
::hgraph::Port<::hgraph::TS<::hgraph::Int>> increment_when_composed(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
{
    return ::hgl::demo::store::child_start::m_::n_::increment_when_composed::impl_::compose(wiring_, pulse);
}
}  // namespace w_

namespace n_::selected_graph_call
{
// selected_graph_call(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 173
struct impl_
{
    // The `if` on line 176 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.store.child_start:if on line 176";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
            {
                return ::hglrt::selected_child_result(wiring_, ::hgl::demo::store::child_start::m_::w_::increment_when_composed(wiring_, pulse));
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.store.child_start:if on line 176";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
            {
                return ::hgl::demo::store::child_start::m_::w_::read_now(wiring_, pulse);
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hgraph::boundary_of<branch_00_>(), [](::hgraph::Wiring& live_) mutable { return ::hgraph::compile_subgraph<branch_00_>(live_); }, "demo.store.child_start:if on line 176:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{pulse.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state{wiring_.global_state()};
        ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 0);
        return switch_00_::wire_(wiring_, enabled, pulse);
    }
};
}  // namespace n_::selected_graph_call
namespace w_
{
// selected_graph_call(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 173
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_graph_call(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
{
    return ::hgl::demo::store::child_start::m_::n_::selected_graph_call::impl_::compose(wiring_, enabled, pulse);
}
}  // namespace w_

namespace n_::c_::touch_i64_d17_
{
// touch(value: i64) -> i64 (graph), module demo.store.child_start, line 188
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value)
    {
        return ::hgl::demo::store::child_start::m_::w_::increment_when_composed(wiring_, value);
    }
};
}  // namespace n_::c_::touch_i64_d17_
namespace w_::c_
{
// touch(value: i64) -> i64 (graph), module demo.store.child_start, line 188
::hgraph::Port<::hgraph::TS<::hgraph::Int>> touch_i64_d17_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value)
{
    return ::hgl::demo::store::child_start::m_::n_::c_::touch_i64_d17_::impl_::compose(wiring_, value);
}
}  // namespace w_::c_

namespace n_::selected_callbacks
{
// selected_callbacks(enabled: bool, pulse: i64, const which: i64) -> i64 (graph), module demo.store.child_start, line 193
struct impl_
{
    // The `if` on line 194 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.store.child_start:if on line 194";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse, [[maybe_unused]] ::hgraph::Scalar<"which", ::hgraph::Int> which)
            {
                return ::hglrt::selected_child_result(wiring_, [&]() -> ::hgraph::Port<::hgraph::TS<::hgraph::Int>> {
        if (::hglrt::eq__i64_i64_f64_f64(which.value(), 0, 0.0, 0.0))
        {
            [[maybe_unused]] const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> ignored = ::hgl::demo::store::child_start::m_::w_::i_::apply_graph::of_1function_10_1_1_11_1_10_1_1_1_1_1_1_1_(wiring_, pulse);
            return ::hglrt::selected_child_result(wiring_, ::hgl::demo::store::child_start::m_::w_::i_::apply_graph::of_1function_10_1_1_11_1_112_1_1_1_1_1_1_1_(wiring_, pulse));
        }
        else
        {
            return ::hglrt::selected_child_result(wiring_, [&]() -> ::hgraph::Port<::hgraph::TS<::hgraph::Int>> {
        if (::hglrt::eq__i64_i64_f64_f64(which.value(), 1, 0.0, 0.0))
        {
            return ::hglrt::selected_child_result(wiring_, ::hgl::demo::store::child_start::m_::w_::i_::wrap_generic::of_i64(wiring_, pulse));
        }
        else
        {
            return ::hglrt::selected_child_result(wiring_, [&]() -> ::hgraph::Port<::hgraph::TS<::hgraph::Int>> {
        if (::hglrt::eq__i64_i64_f64_f64(which.value(), 2, 0.0, 0.0))
        {
            return ::hglrt::selected_child_result(wiring_, ::hgl::demo::store::child_start::m_::w_::i_::apply_graph::of_1function_10_1_1anonymous_10_16765_1false_1_1_1_1i64_1_1_1Connection_1_1_1Some_1_1i64_1_1_1_1_1_1_1_1_1_1_1_119_1_10_1_1112_1_1_1_1i64_1_1_1_1_119_1_10_1_1114_1_1_1_1i64_1_1_1_1_114_1_10_1_1205_1_1_1_1_1_1_113_1_11_1_110_1_1_1_1_1_1_1_(wiring_, pulse));
        }
        else
        {
            return ::hglrt::selected_child_result(wiring_, ::hgl::demo::store::child_start::m_::w_::i_::packed_graph::of_1pack_1i64_1_1arguments_10_10_1_1i64_(wiring_, pulse));
        }
    }());
        }
    }());
        }
    }());
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.store.child_start:if on line 194";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse, [[maybe_unused]] ::hgraph::Scalar<"which", ::hgraph::Int> which)
            {
                return ::hgl::demo::store::child_start::m_::w_::read_now(wiring_, pulse);
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse, [[maybe_unused]] ::hgraph::Int which)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hgraph::boundary_of<branch_00_>(), [configuration_00_ = which](::hgraph::Wiring& live_) mutable { return ::hgraph::compile_subgraph<branch_00_>(live_, configuration_00_); }, "demo.store.child_start:if on line 194:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_, which)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{pulse.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse, [[maybe_unused]] ::hgraph::Int which)
    {
        return switch_00_::wire_(wiring_, enabled, pulse, which);
    }
};
}  // namespace n_::selected_callbacks
namespace w_
{
// selected_callbacks(enabled: bool, pulse: i64, const which: i64) -> i64 (graph), module demo.store.child_start, line 193
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_callbacks(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse, ::hgraph::Int which)
{
    return ::hgl::demo::store::child_start::m_::n_::selected_callbacks::impl_::compose(wiring_, enabled, pulse, which);
}
}  // namespace w_

namespace n_::seeded_callbacks
{
// seeded_callbacks(enabled: bool, pulse: i64, const which: i64) -> i64 (graph), module demo.store.child_start, line 213
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse, [[maybe_unused]] ::hgraph::Int which)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state{wiring_.global_state()};
        ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 0);
        return ::hgl::demo::store::child_start::m_::w_::selected_callbacks(wiring_, enabled, pulse, which);
    }
};
}  // namespace n_::seeded_callbacks
namespace w_
{
// seeded_callbacks(enabled: bool, pulse: i64, const which: i64) -> i64 (graph), module demo.store.child_start, line 213
::hgraph::Port<::hgraph::TS<::hgraph::Int>> seeded_callbacks(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse, ::hgraph::Int which)
{
    return ::hgl::demo::store::child_start::m_::n_::seeded_callbacks::impl_::compose(wiring_, enabled, pulse, which);
}
}  // namespace w_

namespace n_::failing_graph
{
// failing_graph(pulse: i64) -> i64 (graph), module demo.store.child_start, line 231
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
    {
        [[maybe_unused]] const ::hgraph::Int n = ::hglrt::floordiv__i64_i64<::hglrt::ZeroPolicy::fail>(1, 0);
        return ::hgl::demo::store::child_start::m_::w_::add_configured(wiring_, pulse, n);
    }
};
}  // namespace n_::failing_graph
namespace w_
{
// failing_graph(pulse: i64) -> i64 (graph), module demo.store.child_start, line 231
::hgraph::Port<::hgraph::TS<::hgraph::Int>> failing_graph(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
{
    return ::hgl::demo::store::child_start::m_::n_::failing_graph::impl_::compose(wiring_, pulse);
}
}  // namespace w_

namespace n_::selected_fallible_callback
{
// selected_fallible_callback(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 235
struct impl_
{
    // The `if` on line 236 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.store.child_start:if on line 236";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
            {
                return ::hglrt::selected_child_result(wiring_, ::hgl::demo::store::child_start::m_::w_::i_::apply_graph::of_1function_10_1_1_11_1_121_1_1_1_1_1_1_1_(wiring_, pulse));
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.store.child_start:if on line 236";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
            {
                return pulse;
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hgraph::boundary_of<branch_00_>(), [](::hgraph::Wiring& live_) mutable { return ::hgraph::compile_subgraph<branch_00_>(live_); }, "demo.store.child_start:if on line 236:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{pulse.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
    {
        return switch_00_::wire_(wiring_, enabled, pulse);
    }
};
}  // namespace n_::selected_fallible_callback
namespace w_
{
// selected_fallible_callback(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 235
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_fallible_callback(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
{
    return ::hgl::demo::store::child_start::m_::n_::selected_fallible_callback::impl_::compose(wiring_, enabled, pulse);
}
}  // namespace w_

namespace n_::t_::helpers_011_::selected
{
// selected(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 247
struct impl_
{
    // The `if` on line 248 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.store.child_start:if on line 248";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
            {
                return ::hglrt::selected_child_result(wiring_, ::hgl::demo::store::child_start::m_::w_::i_::apply_graph::of_1function_10_1_1_11_1_112_1_1_1_1_1_1_1_(wiring_, pulse));
            }
        };
    
        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.store.child_start:if on line 248";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
            {
                return ::hgl::demo::store::child_start::m_::w_::read_now(wiring_, pulse);
            }
        };
    
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hgraph::boundary_of<branch_00_>(), [](::hgraph::Wiring& live_) mutable { return ::hgraph::compile_subgraph<branch_00_>(live_); }, "demo.store.child_start:if on line 248:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{pulse.erased()};
            return ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
    {
        return switch_00_::wire_(wiring_, enabled, pulse);
    }
};
}  // namespace n_::t_::helpers_011_::selected
namespace w_::t_::helpers_011_
{
// selected(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 247
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
{
    return ::hgl::demo::store::child_start::m_::n_::t_::helpers_011_::selected::impl_::compose(wiring_, enabled, pulse);
}
}  // namespace w_::t_::helpers_011_

namespace n_::t_::helpers_011_::seeded
{
// seeded(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 250
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state{wiring_.global_state()};
        ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 0);
        return ::hgl::demo::store::child_start::m_::w_::t_::helpers_011_::selected(wiring_, enabled, pulse);
    }
};
}  // namespace n_::t_::helpers_011_::seeded
namespace w_::t_::helpers_011_
{
// seeded(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 250
::hgraph::Port<::hgraph::TS<::hgraph::Int>> seeded(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
{
    return ::hgl::demo::store::child_start::m_::n_::t_::helpers_011_::seeded::impl_::compose(wiring_, enabled, pulse);
}
}  // namespace w_::t_::helpers_011_

namespace n_::i_::apply_graph::of_1function_10_1_1_11_1_10_1_1_1_1_1_1_1_
{
// apply_graph(pulse: i64) -> i64 (graph), the instance `function_0___1__0_______`, module demo.store.child_start, line 184
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
    {
        return ::hgl::demo::store::child_start::m_::w_::read_now(wiring_, pulse);
    }
};
}  // namespace n_::i_::apply_graph::of_1function_10_1_1_11_1_10_1_1_1_1_1_1_1_
namespace w_::i_::apply_graph
{
// apply_graph(pulse: i64) -> i64 (graph), the instance `function_0___1__0_______`, module demo.store.child_start, line 184
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_1function_10_1_1_11_1_10_1_1_1_1_1_1_1_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
{
    return ::hgl::demo::store::child_start::m_::n_::i_::apply_graph::of_1function_10_1_1_11_1_10_1_1_1_1_1_1_1_::impl_::compose(wiring_, pulse);
}
}  // namespace w_::i_::apply_graph

namespace n_::i_::apply_graph::of_1function_10_1_1_11_1_112_1_1_1_1_1_1_1_
{
// apply_graph(pulse: i64) -> i64 (graph), the instance `function_0___1__12_______`, module demo.store.child_start, line 184
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
    {
        return ::hgl::demo::store::child_start::m_::w_::increment_when_composed(wiring_, pulse);
    }
};
}  // namespace n_::i_::apply_graph::of_1function_10_1_1_11_1_112_1_1_1_1_1_1_1_
namespace w_::i_::apply_graph
{
// apply_graph(pulse: i64) -> i64 (graph), the instance `function_0___1__12_______`, module demo.store.child_start, line 184
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_1function_10_1_1_11_1_112_1_1_1_1_1_1_1_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
{
    return ::hgl::demo::store::child_start::m_::n_::i_::apply_graph::of_1function_10_1_1_11_1_112_1_1_1_1_1_1_1_::impl_::compose(wiring_, pulse);
}
}  // namespace w_::i_::apply_graph

namespace {
struct anonymous_00_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state{wiring_.global_state()};
        [[maybe_unused]] const ::hgraph::Int visits = ::hglrt::require_result(::hglrt::get_store_result<::hgraph::Int>(global_state, ::hglrt::checked_store_key(::hgraph::Str{"visits"})), ::std::source_location::current());
        [&] { const ::hglrt::GlobalState& argument_00_ = global_state; const ::hgraph::Str argument_01_ = ::hgraph::Str{"visits"}; const ::hgraph::Int argument_02_ = ::hglrt::add__i64_i64(visits, 1); return ::hglrt::put_GlobalState_str_V<::hgraph::Int>(argument_00_, ::hglrt::checked_store_key(argument_01_), argument_02_); }();
        return ::hgl::demo::store::child_start::m_::w_::add_configured(wiring_, x, visits);
    }
};
}

namespace n_::i_::apply_graph::of_1function_10_1_1anonymous_10_16765_1false_1_1_1_1i64_1_1_1Connection_1_1_1Some_1_1i64_1_1_1_1_1_1_1_1_1_1_1_119_1_10_1_1112_1_1_1_1i64_1_1_1_1_119_1_10_1_1114_1_1_1_1i64_1_1_1_1_114_1_10_1_1205_1_1_1_1_1_1_113_1_11_1_110_1_1_1_1_1_1_1_
{
// apply_graph(pulse: i64) -> i64 (graph), the instance `function_0__anonymous_0_6765_false____i64___Connection___Some__i64____________19__0__112____i64_____19__0__114____i64_____14__0__205_______13__1__10_______`, module demo.store.child_start, line 184
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
    {
        return anonymous_00_::compose(wiring_, pulse);
    }
};
}  // namespace n_::i_::apply_graph::of_1function_10_1_1anonymous_10_16765_1false_1_1_1_1i64_1_1_1Connection_1_1_1Some_1_1i64_1_1_1_1_1_1_1_1_1_1_1_119_1_10_1_1112_1_1_1_1i64_1_1_1_1_119_1_10_1_1114_1_1_1_1i64_1_1_1_1_114_1_10_1_1205_1_1_1_1_1_1_113_1_11_1_110_1_1_1_1_1_1_1_
namespace w_::i_::apply_graph
{
// apply_graph(pulse: i64) -> i64 (graph), the instance `function_0__anonymous_0_6765_false____i64___Connection___Some__i64____________19__0__112____i64_____19__0__114____i64_____14__0__205_______13__1__10_______`, module demo.store.child_start, line 184
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_1function_10_1_1anonymous_10_16765_1false_1_1_1_1i64_1_1_1Connection_1_1_1Some_1_1i64_1_1_1_1_1_1_1_1_1_1_1_119_1_10_1_1112_1_1_1_1i64_1_1_1_1_119_1_10_1_1114_1_1_1_1i64_1_1_1_1_114_1_10_1_1205_1_1_1_1_1_1_113_1_11_1_110_1_1_1_1_1_1_1_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
{
    return ::hgl::demo::store::child_start::m_::n_::i_::apply_graph::of_1function_10_1_1anonymous_10_16765_1false_1_1_1_1i64_1_1_1Connection_1_1_1Some_1_1i64_1_1_1_1_1_1_1_1_1_1_1_119_1_10_1_1112_1_1_1_1i64_1_1_1_1_119_1_10_1_1114_1_1_1_1i64_1_1_1_1_114_1_10_1_1205_1_1_1_1_1_1_113_1_11_1_110_1_1_1_1_1_1_1_::impl_::compose(wiring_, pulse);
}
}  // namespace w_::i_::apply_graph

namespace n_::i_::apply_graph::of_1function_10_1_1_11_1_121_1_1_1_1_1_1_1_
{
// apply_graph(pulse: i64) -> i64 (graph), the instance `function_0___1__21_______`, module demo.store.child_start, line 184
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
    {
        return ::hgl::demo::store::child_start::m_::w_::failing_graph(wiring_, pulse);
    }
};
}  // namespace n_::i_::apply_graph::of_1function_10_1_1_11_1_121_1_1_1_1_1_1_1_
namespace w_::i_::apply_graph
{
// apply_graph(pulse: i64) -> i64 (graph), the instance `function_0___1__21_______`, module demo.store.child_start, line 184
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_1function_10_1_1_11_1_121_1_1_1_1_1_1_1_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse)
{
    return ::hgl::demo::store::child_start::m_::n_::i_::apply_graph::of_1function_10_1_1_11_1_121_1_1_1_1_1_1_1_::impl_::compose(wiring_, pulse);
}
}  // namespace w_::i_::apply_graph

namespace n_::i_::packed_graph::of_1pack_1i64_1_1arguments_10_10_1_1i64_
{
// packed_graph(pack_0_0: i64) -> i64 (graph), the instance `pack_i64__arguments_0_0__i64`, module demo.store.child_start, line 185
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pack_0_0)
    {
        return ::hgl::demo::store::child_start::m_::w_::increment_when_composed(wiring_, pack_0_0);
    }
};
}  // namespace n_::i_::packed_graph::of_1pack_1i64_1_1arguments_10_10_1_1i64_
namespace w_::i_::packed_graph
{
// packed_graph(pack_0_0: i64) -> i64 (graph), the instance `pack_i64__arguments_0_0__i64`, module demo.store.child_start, line 185
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_1pack_1i64_1_1arguments_10_10_1_1i64_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pack_0_0)
{
    return ::hgl::demo::store::child_start::m_::n_::i_::packed_graph::of_1pack_1i64_1_1arguments_10_10_1_1i64_::impl_::compose(wiring_, pack_0_0);
}
}  // namespace w_::i_::packed_graph

namespace n_::i_::wrap_generic::of_i64
{
// wrap_generic(value: i64) -> i64 (graph), the instance `i64`, module demo.store.child_start, line 189
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value)
    {
        return ::hgl::demo::store::child_start::m_::w_::c_::touch_i64_d17_(wiring_, value);
    }
};
}  // namespace n_::i_::wrap_generic::of_i64
namespace w_::i_::wrap_generic
{
// wrap_generic(value: i64) -> i64 (graph), the instance `i64`, module demo.store.child_start, line 189
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_i64(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value)
{
    return ::hgl::demo::store::child_start::m_::n_::i_::wrap_generic::of_i64::impl_::compose(wiring_, value);
}
}  // namespace w_::i_::wrap_generic

}  // namespace hgl::demo::store::child_start::m_

namespace hgl::demo::store::child_start::m_::t_
{

void writes_before_dependent_start_on_each_selection()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_08_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, true, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 0, 0};
        const ::hgraph::Int argument_04_ = 1;
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core::m_::w_::i_::replay::of_bool(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core::m_::w_::i_::replay::of_i64(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core::m_::w_::i_::record::of_i64(wiring_, [&] { const auto argument_05_ = input_01_; const auto argument_06_ = input_03_; const ::hgraph::Int argument_07_ = argument_04_; return ::hgl::demo::store::child_start::m_::w_::selected_if(wiring_, argument_05_, argument_06_, argument_07_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_09_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 2, 2, 2, 6};
        ::hglrt::testing::expect_same(left_08_, right_09_);
    }();
}

void selected_switch_branch_orders_its_start()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 1, 0};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core::m_::w_::i_::replay::of_i64(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core::m_::w_::i_::replay::of_i64(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core::m_::w_::i_::record::of_i64(wiring_, [&] { const auto argument_04_ = input_01_; const auto argument_05_ = input_03_; return ::hgl::demo::store::child_start::m_::w_::selected_switch(wiring_, argument_04_, argument_05_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 5, 5};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

void selected_child_can_write_without_a_result()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, false};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{0, ::std::nullopt, 0};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core::m_::w_::i_::replay::of_bool(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core::m_::w_::i_::replay::of_i64(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core::m_::w_::i_::record::of_i64(wiring_, [&] { const auto argument_04_ = input_01_; const auto argument_05_ = input_03_; return ::hgl::demo::store::child_start::m_::w_::selected_sink(wiring_, argument_04_, argument_05_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{0, ::std::nullopt, 7};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

void an_unselected_child_does_not_read_the_store()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, false};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core::m_::w_::i_::replay::of_bool(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core::m_::w_::i_::replay::of_i64(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core::m_::w_::i_::record::of_i64(wiring_, [&] { const auto argument_04_ = input_01_; const auto argument_05_ = input_03_; return ::hgl::demo::store::child_start::m_::w_::selected_failure(wiring_, argument_04_, argument_05_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("value.missing_key", [&] {
        static_cast<void>([&]() {
        const auto trace_08_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true};
        const auto trace_010_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_09_ = ::hgl::core::m_::w_::i_::replay::of_bool(wiring_, ::hglrt::testing::replay_items(trace_08_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_011_ = ::hgl::core::m_::w_::i_::replay::of_i64(wiring_, ::hglrt::testing::replay_items(trace_010_, start_));
        ::hgl::core::m_::w_::i_::record::of_i64(wiring_, [&] { const auto argument_012_ = input_09_; const auto argument_013_ = input_011_; return ::hgl::demo::store::child_start::m_::w_::selected_failure(wiring_, argument_012_, argument_013_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }());
    });
}

void store_aliases_keep_the_capability_type()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, false};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core::m_::w_::i_::replay::of_bool(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core::m_::w_::i_::replay::of_i64(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core::m_::w_::i_::record::of_i64(wiring_, [&] { const auto argument_04_ = input_01_; const auto argument_05_ = input_03_; return ::hgl::demo::store::child_start::m_::w_::selected_logger_alias(wiring_, argument_04_, argument_05_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 9, 9};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_014_ = [&]() {
        const auto trace_08_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, false};
        const auto trace_010_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_09_ = ::hgl::core::m_::w_::i_::replay::of_bool(wiring_, ::hglrt::testing::replay_items(trace_08_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_011_ = ::hgl::core::m_::w_::i_::replay::of_i64(wiring_, ::hglrt::testing::replay_items(trace_010_, start_));
        ::hgl::core::m_::w_::i_::record::of_i64(wiring_, [&] { const auto argument_012_ = input_09_; const auto argument_013_ = input_011_; return ::hgl::demo::store::child_start::m_::w_::selected_kept_alias(wiring_, argument_012_, argument_013_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_015_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 9, 9};
        ::hglrt::testing::expect_same(left_014_, right_015_);
    }();
}

void different_arms_use_the_same_run_store()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 1, 1, 2, 0, 1};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 0, 0, 0};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core::m_::w_::i_::replay::of_i64(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core::m_::w_::i_::replay::of_i64(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core::m_::w_::i_::record::of_i64(wiring_, [&] { const auto argument_04_ = input_01_; const auto argument_05_ = input_03_; return ::hgl::demo::store::child_start::m_::w_::selected_switch_aliases(wiring_, argument_04_, argument_05_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 4, 4, 8, 8, 4};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

void aliases_share_the_run_store_within_one_child()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, true, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 0, 0};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core::m_::w_::i_::replay::of_bool(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core::m_::w_::i_::replay::of_i64(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core::m_::w_::i_::record::of_i64(wiring_, [&] { const auto argument_04_ = input_01_; const auto argument_05_ = input_03_; return ::hgl::demo::store::child_start::m_::w_::selected_read_and_write_aliases(wiring_, argument_04_, argument_05_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 1, 1, 1, 2};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

void store_read_selects_wiring_on_each_activation()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, true, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 0, 0};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core::m_::w_::i_::replay::of_bool(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core::m_::w_::i_::replay::of_i64(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core::m_::w_::i_::record::of_i64(wiring_, [&] { const auto argument_04_ = input_01_; const auto argument_05_ = input_03_; return ::hgl::demo::store::child_start::m_::w_::wiring_from_store(wiring_, argument_04_, argument_05_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 100, 100, 1, 200};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

void selected_graph_call_composes_on_the_live_store()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, true, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 0, 0};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core::m_::w_::i_::replay::of_bool(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core::m_::w_::i_::replay::of_i64(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core::m_::w_::i_::record::of_i64(wiring_, [&] { const auto argument_04_ = input_01_; const auto argument_05_ = input_03_; return ::hgl::demo::store::child_start::m_::w_::selected_graph_call(wiring_, argument_04_, argument_05_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 1, 1};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

void selected_lowered_graphs_compose_on_the_live_store()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_08_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, true, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 0, 0};
        const ::hgraph::Int argument_04_ = 0;
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core::m_::w_::i_::replay::of_bool(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core::m_::w_::i_::replay::of_i64(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core::m_::w_::i_::record::of_i64(wiring_, [&] { const auto argument_05_ = input_01_; const auto argument_06_ = input_03_; const ::hgraph::Int argument_07_ = argument_04_; return ::hgl::demo::store::child_start::m_::w_::seeded_callbacks(wiring_, argument_05_, argument_06_, argument_07_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_09_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 1, 1};
        ::hglrt::testing::expect_same(left_08_, right_09_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_018_ = [&]() {
        const auto trace_010_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, true, false, true};
        const auto trace_012_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 0, 0};
        const ::hgraph::Int argument_014_ = 1;
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_011_ = ::hgl::core::m_::w_::i_::replay::of_bool(wiring_, ::hglrt::testing::replay_items(trace_010_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_013_ = ::hgl::core::m_::w_::i_::replay::of_i64(wiring_, ::hglrt::testing::replay_items(trace_012_, start_));
        ::hgl::core::m_::w_::i_::record::of_i64(wiring_, [&] { const auto argument_015_ = input_011_; const auto argument_016_ = input_013_; const ::hgraph::Int argument_017_ = argument_014_; return ::hgl::demo::store::child_start::m_::w_::seeded_callbacks(wiring_, argument_015_, argument_016_, argument_017_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_019_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 1, 1};
        ::hglrt::testing::expect_same(left_018_, right_019_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_028_ = [&]() {
        const auto trace_020_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, true, false, true};
        const auto trace_022_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 0, 0};
        const ::hgraph::Int argument_024_ = 2;
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_021_ = ::hgl::core::m_::w_::i_::replay::of_bool(wiring_, ::hglrt::testing::replay_items(trace_020_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_023_ = ::hgl::core::m_::w_::i_::replay::of_i64(wiring_, ::hglrt::testing::replay_items(trace_022_, start_));
        ::hgl::core::m_::w_::i_::record::of_i64(wiring_, [&] { const auto argument_025_ = input_021_; const auto argument_026_ = input_023_; const ::hgraph::Int argument_027_ = argument_024_; return ::hgl::demo::store::child_start::m_::w_::seeded_callbacks(wiring_, argument_025_, argument_026_, argument_027_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_029_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 1, 1};
        ::hglrt::testing::expect_same(left_028_, right_029_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_038_ = [&]() {
        const auto trace_030_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, true, false, true};
        const auto trace_032_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 0, 0};
        const ::hgraph::Int argument_034_ = 3;
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_031_ = ::hgl::core::m_::w_::i_::replay::of_bool(wiring_, ::hglrt::testing::replay_items(trace_030_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_033_ = ::hgl::core::m_::w_::i_::replay::of_i64(wiring_, ::hglrt::testing::replay_items(trace_032_, start_));
        ::hgl::core::m_::w_::i_::record::of_i64(wiring_, [&] { const auto argument_035_ = input_031_; const auto argument_036_ = input_033_; const ::hgraph::Int argument_037_ = argument_034_; return ::hgl::demo::store::child_start::m_::w_::seeded_callbacks(wiring_, argument_035_, argument_036_, argument_037_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_039_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 1, 1};
        ::hglrt::testing::expect_same(left_038_, right_039_);
    }();
}

void specialized_failure_waits_for_selection()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core::m_::w_::i_::replay::of_bool(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core::m_::w_::i_::replay::of_i64(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core::m_::w_::i_::record::of_i64(wiring_, [&] { const auto argument_04_ = input_01_; const auto argument_05_ = input_03_; return ::hgl::demo::store::child_start::m_::w_::selected_fallible_callback(wiring_, argument_04_, argument_05_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("numeric.division_by_zero", [&] {
        static_cast<void>([&]() {
        const auto trace_08_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true};
        const auto trace_010_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 1};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_09_ = ::hgl::core::m_::w_::i_::replay::of_bool(wiring_, ::hglrt::testing::replay_items(trace_08_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_011_ = ::hgl::core::m_::w_::i_::replay::of_i64(wiring_, ::hglrt::testing::replay_items(trace_010_, start_));
        ::hgl::core::m_::w_::i_::record::of_i64(wiring_, [&] { const auto argument_012_ = input_09_; const auto argument_013_ = input_011_; return ::hgl::demo::store::child_start::m_::w_::selected_fallible_callback(wiring_, argument_012_, argument_013_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }());
    });
}

void selected_test_scoped_graph()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = [&]() {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 0};
        return ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core::m_::w_::i_::replay::of_bool(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core::m_::w_::i_::replay::of_i64(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        ::hgl::core::m_::w_::i_::record::of_i64(wiring_, [&] { const auto argument_04_ = input_01_; const auto argument_05_ = input_03_; return ::hgl::demo::store::child_start::m_::w_::t_::helpers_011_::seeded(wiring_, argument_04_, argument_05_); }(), ::hgraph::Str{::hglrt::testing::run_output});
    });
    }();
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 1, 1};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

}  // namespace hgl::demo::store::child_start::m_::t_

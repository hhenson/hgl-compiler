// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-store-child_start.h"
#include "mod-core.h"

namespace hgl::demo_hgl::store_hgl::child_start_hgl::m_
{

namespace n_::read_now_hgl
{
// read_now(pulse: i64) -> i64 (node), module demo.store.child_start, line 3
struct impl_
{
    static constexpr auto name = "demo.store.child_start::read_now";

    static void eval([[maybe_unused]] ::hgraph::In<"pulse", ::hgraph::TS<::hgraph::Int>> pulse_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_, [[maybe_unused]] ::hgraph::GlobalStateView capability_01_)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{capability_01_};
        // when, line 5 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::require_result(::hglrt::get_store_result<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"})), ::std::source_location::current()));
            return;
        }
    }
};
}  // namespace n_::read_now_hgl
namespace w_
{
// read_now(pulse: i64) -> i64 (node), module demo.store.child_start, line 3
::hgraph::Port<::hgraph::TS<::hgraph::Int>> read_now_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::read_now_hgl::impl_>(wiring_, pulse_hgl);
}
}  // namespace w_

namespace n_::read_at_start_hgl
{
// read_at_start(pulse: i64) -> i64 (node), module demo.store.child_start, line 8
struct impl_
{
    static constexpr auto name = "demo.store.child_start::read_at_start";

    // The node's `state` and `cache` (TIME-6).
    struct state_type_
    {
        ::hgraph::Int seen_hgl{};
    };

    static void start([[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::GlobalStateView capability_02_)
    {
        state_.set(state_type_{});
        state_type_& kept_ = state_.modify();
        [[maybe_unused]] auto& seen_hgl = kept_.seen_hgl;
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{capability_02_};
        seen_hgl = ::hglrt::neg__i64(1);
        seen_hgl = ::hglrt::require_result(::hglrt::get_store_result<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"})), ::std::source_location::current());
    }

    static void eval([[maybe_unused]] ::hgraph::In<"pulse", ::hgraph::TS<::hgraph::Int>> pulse_hgl, [[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        state_type_& kept_ = state_.modify();
        [[maybe_unused]] auto& seen_hgl = kept_.seen_hgl;
        // when, line 12 (TIME-3)
        {
            ::hglrt::publish(out_, seen_hgl);
            return;
        }
    }
};
}  // namespace n_::read_at_start_hgl
}  // namespace hgl::demo_hgl::store_hgl::child_start_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::read_at_start_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::read_at_start_hgl::impl_::state_type_>("hgl:demo.store.child_start::read_at_start.state");
    }
};

namespace hgl::demo_hgl::store_hgl::child_start_hgl::m_
{
namespace w_
{
// read_at_start(pulse: i64) -> i64 (node), module demo.store.child_start, line 8
::hgraph::Port<::hgraph::TS<::hgraph::Int>> read_at_start_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::read_at_start_hgl::impl_>(wiring_, pulse_hgl);
}
}  // namespace w_

namespace n_::selected_if_hgl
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
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, [[maybe_unused]] ::hgraph::Scalar<"step", ::hgraph::Int> step_hgl)
            {
                [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{wiring_.global_state()};
                [[maybe_unused]] const ::hgraph::Int visits_hgl = ::hglrt::require_result(::hglrt::get_store_result<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"})), ::std::source_location::current());
                [&] { const ::hglrt::GlobalState& argument_01_ = global_state_hgl; const ::hgraph::Str argument_02_ = ::hgraph::Str{"visits"}; const ::hgraph::Int argument_03_ = ::hglrt::add__i64_i64(visits_hgl, step_hgl.value()); return ::hglrt::put_GlobalState_str_V<::hgraph::Int>(argument_01_, ::hglrt::checked_store_key(argument_02_), argument_03_); }();
                [[maybe_unused]] const ::hgraph::Int updated_hgl = ::hglrt::require_result(::hglrt::get_store_result<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"})), ::std::source_location::current());
                [&] { const ::hglrt::GlobalState& argument_04_ = global_state_hgl; const ::hgraph::Str argument_05_ = ::hgraph::Str{"visits"}; const ::hgraph::Int argument_06_ = ::hglrt::mul__i64_i64(updated_hgl, 2); return ::hglrt::put_GlobalState_str_V<::hgraph::Int>(argument_04_, ::hglrt::checked_store_key(argument_05_), argument_06_); }();
                return ::hglrt::selected_child_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::read_at_start_hgl(wiring_, pulse_hgl));
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.store.child_start:if on line 20";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, [[maybe_unused]] ::hgraph::Scalar<"step", ::hgraph::Int> step_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::read_now_hgl(wiring_, pulse_hgl));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, [[maybe_unused]] ::hgraph::Int step_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{pulse_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hglrt::branch_boundary(::hgraph::boundary_of<branch_00_>(), shaped_), ::hglrt::deferred_composer([origins_ = ::hglrt::Calls::inputs(inputs_, false), shapes_ = shaped_.shapes, configuration_00_ = step_hgl](::hgraph::Wiring& live_) mutable { ::hglrt::Calls calls_(origins_); return ::hglrt::compile_deferred_branch<branch_00_>("demo.store.child_start:if on line 20:branch 0", live_, shapes_, configuration_00_); }), "demo.store.child_start:if on line 20:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_, step_hgl)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, [[maybe_unused]] ::hgraph::Int step_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::selected_if", call_site_};
        return body_(wiring_, enabled_hgl, pulse_hgl, step_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, [[maybe_unused]] ::hgraph::Int step_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{wiring_.global_state()};
        ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 0);
        const auto port_07_ = switch_00_::wire_(wiring_, enabled_hgl, pulse_hgl, step_hgl);
        return port_07_;
    }
};
}  // namespace n_::selected_if_hgl
namespace w_
{
// selected_if(enabled: bool, pulse: i64, const step: i64) -> i64 (graph), module demo.store.child_start, line 17
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_if_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::hgraph::Int step_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::selected_if_hgl::impl_::compose(wiring_, enabled_hgl, pulse_hgl, step_hgl, call_site_);
}
}  // namespace w_

namespace n_::selected_switch_hgl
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
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
            {
                [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{wiring_.global_state()};
                ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 5);
                return ::hglrt::selected_child_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::read_at_start_hgl(wiring_, pulse_hgl));
            }
        };

        // The branch of `default`, which a value no case has selects.
        struct branch_01_
        {
            static constexpr auto name = "demo.store.child_start:switch on line 34";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::read_now_hgl(wiring_, pulse_hgl));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{pulse_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Int>(1)}, {}, false, ::hglrt::branch_boundary(::hgraph::boundary_of<branch_00_>(), shaped_), ::hglrt::deferred_composer([origins_ = ::hglrt::Calls::inputs(inputs_, false), shapes_ = shaped_.shapes](::hgraph::Wiring& live_) mutable { ::hglrt::Calls calls_(origins_); return ::hglrt::compile_deferred_branch<branch_00_>("demo.store.child_start:switch on line 34:branch 0", live_, shapes_); }), "demo.store.child_start:switch on line 34:branch 0"});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::switch_<::hgraph::TS<::hgraph::Int>>(wiring_, key_, shaped_.sources, ::std::move(branches_), ::hgraph::SwitchBranchGraph{{}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)})}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> choice_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::selected_switch", call_site_};
        return body_(wiring_, choice_hgl, pulse_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> choice_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{wiring_.global_state()};
        ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 0);
        return switch_00_::wire_(wiring_, choice_hgl, pulse_hgl);
    }
};
}  // namespace n_::selected_switch_hgl
namespace w_
{
// selected_switch(choice: i64, pulse: i64) -> i64 (graph), module demo.store.child_start, line 31
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_switch_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> choice_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::selected_switch_hgl::impl_::compose(wiring_, choice_hgl, pulse_hgl, call_site_);
}
}  // namespace w_

namespace n_::selected_sink_hgl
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
                [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{wiring_.global_state()};
                ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 7);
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
            const ::std::array<::hgraph::WiringPortRef, 0> inputs_{};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hglrt::branch_boundary(::hgraph::boundary_of<branch_00_>(), shaped_), ::hglrt::deferred_composer([origins_ = ::hglrt::Calls::inputs(inputs_, false), shapes_ = shaped_.shapes](::hgraph::Wiring& live_) mutable { ::hglrt::Calls calls_(origins_); return ::hglrt::compile_deferred_branch<branch_00_>("demo.store.child_start:if on line 47:branch 0", live_, shapes_); }), "demo.store.child_start:if on line 47:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            ::hglrt::if_sink_(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_));
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::selected_sink", call_site_};
        return body_(wiring_, enabled_hgl, pulse_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{wiring_.global_state()};
        ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 0);
        switch_00_::wire_(wiring_, enabled_hgl);
        return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::read_now_hgl(wiring_, pulse_hgl);
    }
};
}  // namespace n_::selected_sink_hgl
namespace w_
{
// selected_sink(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 44
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_sink_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::selected_sink_hgl::impl_::compose(wiring_, enabled_hgl, pulse_hgl, call_site_);
}
}  // namespace w_

namespace n_::selected_failure_hgl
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
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
            {
                [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{wiring_.global_state()};
                [[maybe_unused]] const ::hgraph::Int missing_hgl = ::hglrt::require_result(::hglrt::get_store_result<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"missing"})), ::std::source_location::current());
                ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), missing_hgl);
                return ::hglrt::selected_child_result(wiring_, pulse_hgl);
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.store.child_start:if on line 53";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
            {
                return ::hglrt::branch_result(wiring_, pulse_hgl);
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{pulse_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hglrt::branch_boundary(::hgraph::boundary_of<branch_00_>(), shaped_), ::hglrt::deferred_composer([origins_ = ::hglrt::Calls::inputs(inputs_, false), shapes_ = shaped_.shapes](::hgraph::Wiring& live_) mutable { ::hglrt::Calls calls_(origins_); return ::hglrt::compile_deferred_branch<branch_00_>("demo.store.child_start:if on line 53:branch 0", live_, shapes_); }), "demo.store.child_start:if on line 53:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::selected_failure", call_site_};
        return body_(wiring_, enabled_hgl, pulse_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{wiring_.global_state()};
        const auto port_01_ = switch_00_::wire_(wiring_, enabled_hgl, pulse_hgl);
        return port_01_;
    }
};
}  // namespace n_::selected_failure_hgl
namespace w_
{
// selected_failure(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 51
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_failure_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::selected_failure_hgl::impl_::compose(wiring_, enabled_hgl, pulse_hgl, call_site_);
}
}  // namespace w_

namespace n_::selected_logger_alias_hgl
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
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
            {
                [[maybe_unused]] const ::hglrt::GlobalState logger_hgl{wiring_.global_state()};
                ::hglrt::put_GlobalState_str_V<::hgraph::Int>(logger_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 9);
                return ::hglrt::selected_child_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::read_at_start_hgl(wiring_, pulse_hgl));
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.store.child_start:if on line 67";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::read_now_hgl(wiring_, pulse_hgl));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{pulse_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hglrt::branch_boundary(::hgraph::boundary_of<branch_00_>(), shaped_), ::hglrt::deferred_composer([origins_ = ::hglrt::Calls::inputs(inputs_, false), shapes_ = shaped_.shapes](::hgraph::Wiring& live_) mutable { ::hglrt::Calls calls_(origins_); return ::hglrt::compile_deferred_branch<branch_00_>("demo.store.child_start:if on line 67:branch 0", live_, shapes_); }), "demo.store.child_start:if on line 67:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::selected_logger_alias", call_site_};
        return body_(wiring_, enabled_hgl, pulse_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{wiring_.global_state()};
        ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 0);
        [[maybe_unused]] const ::hglrt::GlobalState& logger_hgl = global_state_hgl;
        const auto port_01_ = switch_00_::wire_(wiring_, enabled_hgl, pulse_hgl);
        return port_01_;
    }
};
}  // namespace n_::selected_logger_alias_hgl
namespace w_
{
// selected_logger_alias(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 63
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_logger_alias_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::selected_logger_alias_hgl::impl_::compose(wiring_, enabled_hgl, pulse_hgl, call_site_);
}
}  // namespace w_

namespace n_::selected_kept_alias_hgl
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
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
            {
                [[maybe_unused]] const ::hglrt::GlobalState kept_hgl{wiring_.global_state()};
                ::hglrt::put_GlobalState_str_V<::hgraph::Int>(kept_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 9);
                return ::hglrt::selected_child_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::read_at_start_hgl(wiring_, pulse_hgl));
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.store.child_start:if on line 77";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::read_now_hgl(wiring_, pulse_hgl));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{pulse_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hglrt::branch_boundary(::hgraph::boundary_of<branch_00_>(), shaped_), ::hglrt::deferred_composer([origins_ = ::hglrt::Calls::inputs(inputs_, false), shapes_ = shaped_.shapes](::hgraph::Wiring& live_) mutable { ::hglrt::Calls calls_(origins_); return ::hglrt::compile_deferred_branch<branch_00_>("demo.store.child_start:if on line 77:branch 0", live_, shapes_); }), "demo.store.child_start:if on line 77:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::selected_kept_alias", call_site_};
        return body_(wiring_, enabled_hgl, pulse_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{wiring_.global_state()};
        ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 0);
        [[maybe_unused]] const ::hglrt::GlobalState& kept_hgl = global_state_hgl;
        const auto port_01_ = switch_00_::wire_(wiring_, enabled_hgl, pulse_hgl);
        return port_01_;
    }
};
}  // namespace n_::selected_kept_alias_hgl
namespace w_
{
// selected_kept_alias(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 73
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_kept_alias_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::selected_kept_alias_hgl::impl_::compose(wiring_, enabled_hgl, pulse_hgl, call_site_);
}
}  // namespace w_

namespace n_::selected_switch_aliases_hgl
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
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
            {
                [[maybe_unused]] const ::hglrt::GlobalState first_hgl{wiring_.global_state()};
                [[maybe_unused]] const ::hglrt::GlobalState second_hgl{wiring_.global_state()};
                ::hglrt::put_GlobalState_str_V<::hgraph::Int>(first_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 4);
                return ::hglrt::selected_child_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::read_at_start_hgl(wiring_, pulse_hgl));
            }
        };

        // The branch of the `case` on line 92.
        struct branch_01_
        {
            static constexpr auto name = "demo.store.child_start:switch on line 88";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
            {
                [[maybe_unused]] const ::hglrt::GlobalState first_hgl{wiring_.global_state()};
                [[maybe_unused]] const ::hglrt::GlobalState second_hgl{wiring_.global_state()};
                ::hglrt::put_GlobalState_str_V<::hgraph::Int>(second_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 8);
                return ::hglrt::selected_child_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::read_at_start_hgl(wiring_, pulse_hgl));
            }
        };

        // The branch of `default`, which a value no case has selects.
        struct branch_02_
        {
            static constexpr auto name = "demo.store.child_start:switch on line 88";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::read_now_hgl(wiring_, pulse_hgl));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{pulse_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Int>(1)}, {}, false, ::hglrt::branch_boundary(::hgraph::boundary_of<branch_00_>(), shaped_), ::hglrt::deferred_composer([origins_ = ::hglrt::Calls::inputs(inputs_, false), shapes_ = shaped_.shapes](::hgraph::Wiring& live_) mutable { ::hglrt::Calls calls_(origins_); return ::hglrt::compile_deferred_branch<branch_00_>("demo.store.child_start:switch on line 88:branch 0", live_, shapes_); }), "demo.store.child_start:switch on line 88:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Int>(2)}, {}, false, ::hglrt::branch_boundary(::hgraph::boundary_of<branch_01_>(), shaped_), ::hglrt::deferred_composer([origins_ = ::hglrt::Calls::inputs(inputs_, false), shapes_ = shaped_.shapes](::hgraph::Wiring& live_) mutable { ::hglrt::Calls calls_(origins_); return ::hglrt::compile_deferred_branch<branch_01_>("demo.store.child_start:switch on line 88:branch 1", live_, shapes_); }), "demo.store.child_start:switch on line 88:branch 1"});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::switch_<::hgraph::TS<::hgraph::Int>>(wiring_, key_, shaped_.sources, ::std::move(branches_), ::hgraph::SwitchBranchGraph{{}, ::hglrt::compile_branch<branch_02_>(wiring_, shaped_)})}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> choice_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::selected_switch_aliases", call_site_};
        return body_(wiring_, choice_hgl, pulse_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> choice_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{wiring_.global_state()};
        ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 0);
        [[maybe_unused]] const ::hglrt::GlobalState& first_hgl = global_state_hgl;
        [[maybe_unused]] const ::hglrt::GlobalState& second_hgl = global_state_hgl;
        return switch_00_::wire_(wiring_, choice_hgl, pulse_hgl);
    }
};
}  // namespace n_::selected_switch_aliases_hgl
namespace w_
{
// selected_switch_aliases(choice: i64, pulse: i64) -> i64 (graph), module demo.store.child_start, line 83
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_switch_aliases_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> choice_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::selected_switch_aliases_hgl::impl_::compose(wiring_, choice_hgl, pulse_hgl, call_site_);
}
}  // namespace w_

namespace n_::selected_read_and_write_aliases_hgl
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
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
            {
                [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{wiring_.global_state()};
                [[maybe_unused]] const ::hglrt::GlobalState kept_hgl{wiring_.global_state()};
                [[maybe_unused]] const ::hgraph::Int visits_hgl = ::hglrt::require_result(::hglrt::get_store_result<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"})), ::std::source_location::current());
                [&] { const ::hglrt::GlobalState& argument_01_ = kept_hgl; const ::hgraph::Str argument_02_ = ::hgraph::Str{"visits"}; const ::hgraph::Int argument_03_ = ::hglrt::add__i64_i64(visits_hgl, 1); return ::hglrt::put_GlobalState_str_V<::hgraph::Int>(argument_01_, ::hglrt::checked_store_key(argument_02_), argument_03_); }();
                return ::hglrt::selected_child_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::read_at_start_hgl(wiring_, pulse_hgl));
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.store.child_start:if on line 103";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::read_now_hgl(wiring_, pulse_hgl));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{pulse_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hglrt::branch_boundary(::hgraph::boundary_of<branch_00_>(), shaped_), ::hglrt::deferred_composer([origins_ = ::hglrt::Calls::inputs(inputs_, false), shapes_ = shaped_.shapes](::hgraph::Wiring& live_) mutable { ::hglrt::Calls calls_(origins_); return ::hglrt::compile_deferred_branch<branch_00_>("demo.store.child_start:if on line 103:branch 0", live_, shapes_); }), "demo.store.child_start:if on line 103:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::selected_read_and_write_aliases", call_site_};
        return body_(wiring_, enabled_hgl, pulse_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{wiring_.global_state()};
        ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 0);
        [[maybe_unused]] const ::hglrt::GlobalState& kept_hgl = global_state_hgl;
        const auto port_04_ = switch_00_::wire_(wiring_, enabled_hgl, pulse_hgl);
        return port_04_;
    }
};
}  // namespace n_::selected_read_and_write_aliases_hgl
namespace w_
{
// selected_read_and_write_aliases(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 99
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_read_and_write_aliases_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::selected_read_and_write_aliases_hgl::impl_::compose(wiring_, enabled_hgl, pulse_hgl, call_site_);
}
}  // namespace w_

namespace n_::add_configured_hgl
{
// add_configured(pulse: i64, const extra: i64) -> i64 (node), module demo.store.child_start, line 143
struct impl_
{
    static constexpr auto name = "demo.store.child_start::add_configured";

    static void eval([[maybe_unused]] ::hgraph::In<"pulse", ::hgraph::TS<::hgraph::Int>> pulse_hgl, [[maybe_unused]] ::hgraph::Scalar<"extra", ::hgraph::Int> extra_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 144 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(pulse_hgl), extra_hgl.value()));
            return;
        }
    }
};
}  // namespace n_::add_configured_hgl
namespace w_
{
// add_configured(pulse: i64, const extra: i64) -> i64 (node), module demo.store.child_start, line 143
::hgraph::Port<::hgraph::TS<::hgraph::Int>> add_configured_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::hgraph::Int extra_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::add_configured_hgl::impl_>(wiring_, pulse_hgl, extra_hgl);
}
}  // namespace w_

namespace n_::wiring_from_store_hgl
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
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
            {
                [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{wiring_.global_state()};
                [[maybe_unused]] const ::hgraph::Int visits_hgl = ::hglrt::require_result(::hglrt::get_store_result<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"})), ::std::source_location::current());
                [&] { const ::hglrt::GlobalState& argument_01_ = global_state_hgl; const ::hgraph::Str argument_02_ = ::hgraph::Str{"visits"}; const ::hgraph::Int argument_03_ = ::hglrt::add__i64_i64(visits_hgl, 1); return ::hglrt::put_GlobalState_str_V<::hgraph::Int>(argument_01_, ::hglrt::checked_store_key(argument_02_), argument_03_); }();
                return ::hglrt::selected_child_result(wiring_, [&]() -> ::hgraph::Port<::hgraph::TS<::hgraph::Int>> {
        if (::hglrt::eq__i64_i64_f64_f64(visits_hgl, 0, 0.0, 0.0))
        {
            return ::hglrt::selected_child_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::add_configured_hgl(wiring_, pulse_hgl, 100));
        }
        else
        {
            return ::hglrt::selected_child_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::add_configured_hgl(wiring_, pulse_hgl, 200));
        }
    }());
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.store.child_start:if on line 152";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::read_now_hgl(wiring_, pulse_hgl));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{pulse_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hglrt::branch_boundary(::hgraph::boundary_of<branch_00_>(), shaped_), ::hglrt::deferred_composer([origins_ = ::hglrt::Calls::inputs(inputs_, false), shapes_ = shaped_.shapes](::hgraph::Wiring& live_) mutable { ::hglrt::Calls calls_(origins_); return ::hglrt::compile_deferred_branch<branch_00_>("demo.store.child_start:if on line 152:branch 0", live_, shapes_); }), "demo.store.child_start:if on line 152:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::wiring_from_store", call_site_};
        return body_(wiring_, enabled_hgl, pulse_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{wiring_.global_state()};
        ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 0);
        const auto port_04_ = switch_00_::wire_(wiring_, enabled_hgl, pulse_hgl);
        return port_04_;
    }
};
}  // namespace n_::wiring_from_store_hgl
namespace w_
{
// wiring_from_store(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 149
::hgraph::Port<::hgraph::TS<::hgraph::Int>> wiring_from_store_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::wiring_from_store_hgl::impl_::compose(wiring_, enabled_hgl, pulse_hgl, call_site_);
}
}  // namespace w_

namespace n_::increment_when_composed_hgl
{
// increment_when_composed(pulse: i64) -> i64 (graph), module demo.store.child_start, line 166
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::increment_when_composed", call_site_};
        return body_(wiring_, pulse_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{wiring_.global_state()};
        [[maybe_unused]] const ::hgraph::Int visits_hgl = ::hglrt::require_result(::hglrt::get_store_result<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"})), ::std::source_location::current());
        [&] { const ::hglrt::GlobalState& argument_00_ = global_state_hgl; const ::hgraph::Str argument_01_ = ::hgraph::Str{"visits"}; const ::hgraph::Int argument_02_ = ::hglrt::add__i64_i64(visits_hgl, 1); return ::hglrt::put_GlobalState_str_V<::hgraph::Int>(argument_00_, ::hglrt::checked_store_key(argument_01_), argument_02_); }();
        return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::add_configured_hgl(wiring_, pulse_hgl, visits_hgl);
    }
};
}  // namespace n_::increment_when_composed_hgl
namespace w_
{
// increment_when_composed(pulse: i64) -> i64 (graph), module demo.store.child_start, line 166
::hgraph::Port<::hgraph::TS<::hgraph::Int>> increment_when_composed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::increment_when_composed_hgl::impl_::compose(wiring_, pulse_hgl, call_site_);
}
}  // namespace w_

namespace n_::selected_graph_call_hgl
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
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
            {
                return ::hglrt::selected_child_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::increment_when_composed_hgl(wiring_, pulse_hgl));
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.store.child_start:if on line 176";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::read_now_hgl(wiring_, pulse_hgl));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{pulse_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hglrt::branch_boundary(::hgraph::boundary_of<branch_00_>(), shaped_), ::hglrt::deferred_composer([origins_ = ::hglrt::Calls::inputs(inputs_, false), shapes_ = shaped_.shapes](::hgraph::Wiring& live_) mutable { ::hglrt::Calls calls_(origins_); return ::hglrt::compile_deferred_branch<branch_00_>("demo.store.child_start:if on line 176:branch 0", live_, shapes_); }), "demo.store.child_start:if on line 176:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::selected_graph_call", call_site_};
        return body_(wiring_, enabled_hgl, pulse_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{wiring_.global_state()};
        ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 0);
        const auto port_01_ = switch_00_::wire_(wiring_, enabled_hgl, pulse_hgl);
        return port_01_;
    }
};
}  // namespace n_::selected_graph_call_hgl
namespace w_
{
// selected_graph_call(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 173
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_graph_call_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::selected_graph_call_hgl::impl_::compose(wiring_, enabled_hgl, pulse_hgl, call_site_);
}
}  // namespace w_

namespace n_::c_::touch_i64_hgl_d17_
{
// touch(value: i64) -> i64 (graph), module demo.store.child_start, line 188
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::touch", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::increment_when_composed_hgl(wiring_, value_hgl);
    }
};
}  // namespace n_::c_::touch_i64_hgl_d17_
namespace w_::c_
{
// touch(value: i64) -> i64 (graph), module demo.store.child_start, line 188
::hgraph::Port<::hgraph::TS<::hgraph::Int>> touch_i64_hgl_d17_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::c_::touch_i64_hgl_d17_::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_::c_

namespace n_::selected_callbacks_hgl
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
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, [[maybe_unused]] ::hgraph::Scalar<"which", ::hgraph::Int> which_hgl)
            {
                return ::hglrt::selected_child_result(wiring_, [&]() -> ::hgraph::Port<::hgraph::TS<::hgraph::Int>> {
        if (::hglrt::eq__i64_i64_f64_f64(which_hgl.value(), 0, 0.0, 0.0))
        {
            [[maybe_unused]] const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> ignored_hgl = ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::i_::apply_graph_hgl::of_1function_10_1_1_11_1_10_1_1_1_1_1_1_1_1hgl(wiring_, pulse_hgl);
            return ::hglrt::selected_child_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::i_::apply_graph_hgl::of_1function_10_1_1_11_1_112_1_1_1_1_1_1_1_1hgl(wiring_, pulse_hgl));
        }
        else
        {
            return ::hglrt::selected_child_result(wiring_, [&]() -> ::hgraph::Port<::hgraph::TS<::hgraph::Int>> {
        if (::hglrt::eq__i64_i64_f64_f64(which_hgl.value(), 1, 0.0, 0.0))
        {
            return ::hglrt::selected_child_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::i_::wrap_generic_hgl::of_i64_hgl(wiring_, pulse_hgl));
        }
        else
        {
            return ::hglrt::selected_child_result(wiring_, [&]() -> ::hgraph::Port<::hgraph::TS<::hgraph::Int>> {
        if (::hglrt::eq__i64_i64_f64_f64(which_hgl.value(), 2, 0.0, 0.0))
        {
            return ::hglrt::selected_child_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::i_::apply_graph_hgl::of_1function_10_1_1anonymous_1demo_1store_1child_1start_10_1false_1_1_1_1i64_1_1_1Connection_1_1_1Some_1_1i64_1_1_1_1_1_1_1_1_1_1_1_1134_1core_1capabilities_1_1get_1native_1impl_1const_1fn_1get_1_1_1_10_1_1_1_1_1store_1_1_1GlobalState_1_1_1const_1key_1_1_1str_1_1_1_1_1_1result_1_1_1_10_1_1_1error_1_1_10_1_1_1i64_1_1_1_1_1122_1core_1capabilities_1_1put_1native_1impl_1const_1fn_1put_1_1_1_10_1_1_1_1_1store_1_1_1GlobalState_1_1_1const_1key_1_1_1str_1_1_1value_1_1_1_10_1_1_10_1_1_1i64_1_1_1_1_194_1core_1scalar_1operators_1_1add_1_1native_1impl_1const_1fn_1add_1_1_1_1lhs_1_1_1i64_1_1_1rhs_1_1_1i64_1_1_1_1_1_1i64_10_1_1_1_1_1_1107_1demo_1store_1child_1start_1_1add_1configured_1fn_1add_1configured_1_1_1pulse_1_1_1i64_1_1_1const_1extra_1_1_1i64_1_1_1_1_1_1i64_10_1_1_1_1_1_1_1hgl(wiring_, pulse_hgl));
        }
        else
        {
            return ::hglrt::selected_child_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::i_::packed_graph_hgl::of_1pack_1i64_1_1arguments_10_10_1_1i64_1hgl(wiring_, pulse_hgl));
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
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, [[maybe_unused]] ::hgraph::Scalar<"which", ::hgraph::Int> which_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::read_now_hgl(wiring_, pulse_hgl));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, [[maybe_unused]] ::hgraph::Int which_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{pulse_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hglrt::branch_boundary(::hgraph::boundary_of<branch_00_>(), shaped_), ::hglrt::deferred_composer([origins_ = ::hglrt::Calls::inputs(inputs_, false), shapes_ = shaped_.shapes, configuration_00_ = which_hgl](::hgraph::Wiring& live_) mutable { ::hglrt::Calls calls_(origins_); return ::hglrt::compile_deferred_branch<branch_00_>("demo.store.child_start:if on line 194:branch 0", live_, shapes_, configuration_00_); }), "demo.store.child_start:if on line 194:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_, which_hgl)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, [[maybe_unused]] ::hgraph::Int which_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::selected_callbacks", call_site_};
        return body_(wiring_, enabled_hgl, pulse_hgl, which_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, [[maybe_unused]] ::hgraph::Int which_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_01_ = switch_00_::wire_(wiring_, enabled_hgl, pulse_hgl, which_hgl);
        return port_01_;
    }
};
}  // namespace n_::selected_callbacks_hgl
namespace w_
{
// selected_callbacks(enabled: bool, pulse: i64, const which: i64) -> i64 (graph), module demo.store.child_start, line 193
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_callbacks_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::hgraph::Int which_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::selected_callbacks_hgl::impl_::compose(wiring_, enabled_hgl, pulse_hgl, which_hgl, call_site_);
}
}  // namespace w_

namespace n_::seeded_callbacks_hgl
{
// seeded_callbacks(enabled: bool, pulse: i64, const which: i64) -> i64 (graph), module demo.store.child_start, line 213
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, [[maybe_unused]] ::hgraph::Int which_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::seeded_callbacks", call_site_};
        return body_(wiring_, enabled_hgl, pulse_hgl, which_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, [[maybe_unused]] ::hgraph::Int which_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{wiring_.global_state()};
        ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 0);
        return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::selected_callbacks_hgl(wiring_, enabled_hgl, pulse_hgl, which_hgl);
    }
};
}  // namespace n_::seeded_callbacks_hgl
namespace w_
{
// seeded_callbacks(enabled: bool, pulse: i64, const which: i64) -> i64 (graph), module demo.store.child_start, line 213
::hgraph::Port<::hgraph::TS<::hgraph::Int>> seeded_callbacks_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::hgraph::Int which_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::seeded_callbacks_hgl::impl_::compose(wiring_, enabled_hgl, pulse_hgl, which_hgl, call_site_);
}
}  // namespace w_

namespace n_::failing_graph_hgl
{
// failing_graph(pulse: i64) -> i64 (graph), module demo.store.child_start, line 231
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::failing_graph", call_site_};
        return body_(wiring_, pulse_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const ::hgraph::Int n_hgl = ::hglrt::floordiv__i64_i64<::hglrt::ZeroPolicy::fail>(1, 0);
        return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::add_configured_hgl(wiring_, pulse_hgl, n_hgl);
    }
};
}  // namespace n_::failing_graph_hgl
namespace w_
{
// failing_graph(pulse: i64) -> i64 (graph), module demo.store.child_start, line 231
::hgraph::Port<::hgraph::TS<::hgraph::Int>> failing_graph_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::failing_graph_hgl::impl_::compose(wiring_, pulse_hgl, call_site_);
}
}  // namespace w_

namespace n_::selected_fallible_callback_hgl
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
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
            {
                return ::hglrt::selected_child_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::i_::apply_graph_hgl::of_1function_10_1_1_11_1_121_1_1_1_1_1_1_1_1hgl(wiring_, pulse_hgl));
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.store.child_start:if on line 236";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
            {
                return ::hglrt::branch_result(wiring_, pulse_hgl);
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{pulse_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hglrt::branch_boundary(::hgraph::boundary_of<branch_00_>(), shaped_), ::hglrt::deferred_composer([origins_ = ::hglrt::Calls::inputs(inputs_, false), shapes_ = shaped_.shapes](::hgraph::Wiring& live_) mutable { ::hglrt::Calls calls_(origins_); return ::hglrt::compile_deferred_branch<branch_00_>("demo.store.child_start:if on line 236:branch 0", live_, shapes_); }), "demo.store.child_start:if on line 236:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::selected_fallible_callback", call_site_};
        return body_(wiring_, enabled_hgl, pulse_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_01_ = switch_00_::wire_(wiring_, enabled_hgl, pulse_hgl);
        return port_01_;
    }
};
}  // namespace n_::selected_fallible_callback_hgl
namespace w_
{
// selected_fallible_callback(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 235
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_fallible_callback_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::selected_fallible_callback_hgl::impl_::compose(wiring_, enabled_hgl, pulse_hgl, call_site_);
}
}  // namespace w_

namespace n_::t_::helpers_011_::selected_hgl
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
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
            {
                return ::hglrt::selected_child_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::i_::apply_graph_hgl::of_1function_10_1_1_11_1_112_1_1_1_1_1_1_1_1hgl(wiring_, pulse_hgl));
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.store.child_start:if on line 248";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::read_now_hgl(wiring_, pulse_hgl));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{pulse_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, {}, false, ::hglrt::branch_boundary(::hgraph::boundary_of<branch_00_>(), shaped_), ::hglrt::deferred_composer([origins_ = ::hglrt::Calls::inputs(inputs_, false), shapes_ = shaped_.shapes](::hgraph::Wiring& live_) mutable { ::hglrt::Calls calls_(origins_); return ::hglrt::compile_deferred_branch<branch_00_>("demo.store.child_start:if on line 248:branch 0", live_, shapes_); }), "demo.store.child_start:if on line 248:branch 0"});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Int>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::selected", call_site_};
        return body_(wiring_, enabled_hgl, pulse_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_01_ = switch_00_::wire_(wiring_, enabled_hgl, pulse_hgl);
        return port_01_;
    }
};
}  // namespace n_::t_::helpers_011_::selected_hgl
namespace w_::t_::helpers_011_
{
// selected(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 247
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::t_::helpers_011_::selected_hgl::impl_::compose(wiring_, enabled_hgl, pulse_hgl, call_site_);
}
}  // namespace w_::t_::helpers_011_

namespace n_::t_::helpers_011_::seeded_hgl
{
// seeded(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 250
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::seeded", call_site_};
        return body_(wiring_, enabled_hgl, pulse_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{wiring_.global_state()};
        ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"}), 0);
        return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::t_::helpers_011_::selected_hgl(wiring_, enabled_hgl, pulse_hgl);
    }
};
}  // namespace n_::t_::helpers_011_::seeded_hgl
namespace w_::t_::helpers_011_
{
// seeded(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 250
::hgraph::Port<::hgraph::TS<::hgraph::Int>> seeded_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::t_::helpers_011_::seeded_hgl::impl_::compose(wiring_, enabled_hgl, pulse_hgl, call_site_);
}
}  // namespace w_::t_::helpers_011_

namespace n_::i_::apply_graph_hgl::of_1function_10_1_1_11_1_10_1_1_1_1_1_1_1_1hgl
{
// apply_graph(pulse: i64) -> i64 (graph), the instance `function_0___1__0_______`, module demo.store.child_start, line 184
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::apply_graph", call_site_};
        return body_(wiring_, pulse_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::read_now_hgl(wiring_, pulse_hgl);
    }
};
}  // namespace n_::i_::apply_graph_hgl::of_1function_10_1_1_11_1_10_1_1_1_1_1_1_1_1hgl
namespace w_::i_::apply_graph_hgl
{
// apply_graph(pulse: i64) -> i64 (graph), the instance `function_0___1__0_______`, module demo.store.child_start, line 184
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_1function_10_1_1_11_1_10_1_1_1_1_1_1_1_1hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::i_::apply_graph_hgl::of_1function_10_1_1_11_1_10_1_1_1_1_1_1_1_1hgl::impl_::compose(wiring_, pulse_hgl, call_site_);
}
}  // namespace w_::i_::apply_graph_hgl

namespace n_::i_::apply_graph_hgl::of_1function_10_1_1_11_1_112_1_1_1_1_1_1_1_1hgl
{
// apply_graph(pulse: i64) -> i64 (graph), the instance `function_0___1__12_______`, module demo.store.child_start, line 184
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::apply_graph", call_site_};
        return body_(wiring_, pulse_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::increment_when_composed_hgl(wiring_, pulse_hgl);
    }
};
}  // namespace n_::i_::apply_graph_hgl::of_1function_10_1_1_11_1_112_1_1_1_1_1_1_1_1hgl
namespace w_::i_::apply_graph_hgl
{
// apply_graph(pulse: i64) -> i64 (graph), the instance `function_0___1__12_______`, module demo.store.child_start, line 184
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_1function_10_1_1_11_1_112_1_1_1_1_1_1_1_1hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::i_::apply_graph_hgl::of_1function_10_1_1_11_1_112_1_1_1_1_1_1_1_1hgl::impl_::compose(wiring_, pulse_hgl, call_site_);
}
}  // namespace w_::i_::apply_graph_hgl

namespace {
struct anonymous_00_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::fn on line 201", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{wiring_.global_state()};
        [[maybe_unused]] const ::hgraph::Int visits_hgl = ::hglrt::require_result(::hglrt::get_store_result<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"visits"})), ::std::source_location::current());
        [&] { const ::hglrt::GlobalState& argument_00_ = global_state_hgl; const ::hgraph::Str argument_01_ = ::hgraph::Str{"visits"}; const ::hgraph::Int argument_02_ = ::hglrt::add__i64_i64(visits_hgl, 1); return ::hglrt::put_GlobalState_str_V<::hgraph::Int>(argument_00_, ::hglrt::checked_store_key(argument_01_), argument_02_); }();
        return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::add_configured_hgl(wiring_, x_hgl, visits_hgl);
    }
};
}

namespace n_::i_::apply_graph_hgl::of_1function_10_1_1anonymous_1demo_1store_1child_1start_10_1false_1_1_1_1i64_1_1_1Connection_1_1_1Some_1_1i64_1_1_1_1_1_1_1_1_1_1_1_1134_1core_1capabilities_1_1get_1native_1impl_1const_1fn_1get_1_1_1_10_1_1_1_1_1store_1_1_1GlobalState_1_1_1const_1key_1_1_1str_1_1_1_1_1_1result_1_1_1_10_1_1_1error_1_1_10_1_1_1i64_1_1_1_1_1122_1core_1capabilities_1_1put_1native_1impl_1const_1fn_1put_1_1_1_10_1_1_1_1_1store_1_1_1GlobalState_1_1_1const_1key_1_1_1str_1_1_1value_1_1_1_10_1_1_10_1_1_1i64_1_1_1_1_194_1core_1scalar_1operators_1_1add_1_1native_1impl_1const_1fn_1add_1_1_1_1lhs_1_1_1i64_1_1_1rhs_1_1_1i64_1_1_1_1_1_1i64_10_1_1_1_1_1_1107_1demo_1store_1child_1start_1_1add_1configured_1fn_1add_1configured_1_1_1pulse_1_1_1i64_1_1_1const_1extra_1_1_1i64_1_1_1_1_1_1i64_10_1_1_1_1_1_1_1hgl
{
// apply_graph(pulse: i64) -> i64 (graph), the instance `function_0__anonymous_demo_store_child_start_0_false____i64___Connection___Some__i64____________134_core_capabilities__get_native_impl_const_fn_get____0_____store___GlobalState___const_key___str______result____0___error___0___i64_____122_core_capabilities__put_native_impl_const_fn_put____0_____store___GlobalState___const_key___str___value____0___0___i64_____94_core_scalar_operators__add__native_impl_const_fn_add____lhs___i64___rhs___i64______i64_0______107_demo_store_child_start__add_configured_fn_add_configured___pulse___i64___const_extra___i64______i64_0______`, module demo.store.child_start, line 184
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::apply_graph", call_site_};
        return body_(wiring_, pulse_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return anonymous_00_::compose(wiring_, pulse_hgl);
    }
};
}  // namespace n_::i_::apply_graph_hgl::of_1function_10_1_1anonymous_1demo_1store_1child_1start_10_1false_1_1_1_1i64_1_1_1Connection_1_1_1Some_1_1i64_1_1_1_1_1_1_1_1_1_1_1_1134_1core_1capabilities_1_1get_1native_1impl_1const_1fn_1get_1_1_1_10_1_1_1_1_1store_1_1_1GlobalState_1_1_1const_1key_1_1_1str_1_1_1_1_1_1result_1_1_1_10_1_1_1error_1_1_10_1_1_1i64_1_1_1_1_1122_1core_1capabilities_1_1put_1native_1impl_1const_1fn_1put_1_1_1_10_1_1_1_1_1store_1_1_1GlobalState_1_1_1const_1key_1_1_1str_1_1_1value_1_1_1_10_1_1_10_1_1_1i64_1_1_1_1_194_1core_1scalar_1operators_1_1add_1_1native_1impl_1const_1fn_1add_1_1_1_1lhs_1_1_1i64_1_1_1rhs_1_1_1i64_1_1_1_1_1_1i64_10_1_1_1_1_1_1107_1demo_1store_1child_1start_1_1add_1configured_1fn_1add_1configured_1_1_1pulse_1_1_1i64_1_1_1const_1extra_1_1_1i64_1_1_1_1_1_1i64_10_1_1_1_1_1_1_1hgl
namespace w_::i_::apply_graph_hgl
{
// apply_graph(pulse: i64) -> i64 (graph), the instance `function_0__anonymous_demo_store_child_start_0_false____i64___Connection___Some__i64____________134_core_capabilities__get_native_impl_const_fn_get____0_____store___GlobalState___const_key___str______result____0___error___0___i64_____122_core_capabilities__put_native_impl_const_fn_put____0_____store___GlobalState___const_key___str___value____0___0___i64_____94_core_scalar_operators__add__native_impl_const_fn_add____lhs___i64___rhs___i64______i64_0______107_demo_store_child_start__add_configured_fn_add_configured___pulse___i64___const_extra___i64______i64_0______`, module demo.store.child_start, line 184
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_1function_10_1_1anonymous_1demo_1store_1child_1start_10_1false_1_1_1_1i64_1_1_1Connection_1_1_1Some_1_1i64_1_1_1_1_1_1_1_1_1_1_1_1134_1core_1capabilities_1_1get_1native_1impl_1const_1fn_1get_1_1_1_10_1_1_1_1_1store_1_1_1GlobalState_1_1_1const_1key_1_1_1str_1_1_1_1_1_1result_1_1_1_10_1_1_1error_1_1_10_1_1_1i64_1_1_1_1_1122_1core_1capabilities_1_1put_1native_1impl_1const_1fn_1put_1_1_1_10_1_1_1_1_1store_1_1_1GlobalState_1_1_1const_1key_1_1_1str_1_1_1value_1_1_1_10_1_1_10_1_1_1i64_1_1_1_1_194_1core_1scalar_1operators_1_1add_1_1native_1impl_1const_1fn_1add_1_1_1_1lhs_1_1_1i64_1_1_1rhs_1_1_1i64_1_1_1_1_1_1i64_10_1_1_1_1_1_1107_1demo_1store_1child_1start_1_1add_1configured_1fn_1add_1configured_1_1_1pulse_1_1_1i64_1_1_1const_1extra_1_1_1i64_1_1_1_1_1_1i64_10_1_1_1_1_1_1_1hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::i_::apply_graph_hgl::of_1function_10_1_1anonymous_1demo_1store_1child_1start_10_1false_1_1_1_1i64_1_1_1Connection_1_1_1Some_1_1i64_1_1_1_1_1_1_1_1_1_1_1_1134_1core_1capabilities_1_1get_1native_1impl_1const_1fn_1get_1_1_1_10_1_1_1_1_1store_1_1_1GlobalState_1_1_1const_1key_1_1_1str_1_1_1_1_1_1result_1_1_1_10_1_1_1error_1_1_10_1_1_1i64_1_1_1_1_1122_1core_1capabilities_1_1put_1native_1impl_1const_1fn_1put_1_1_1_10_1_1_1_1_1store_1_1_1GlobalState_1_1_1const_1key_1_1_1str_1_1_1value_1_1_1_10_1_1_10_1_1_1i64_1_1_1_1_194_1core_1scalar_1operators_1_1add_1_1native_1impl_1const_1fn_1add_1_1_1_1lhs_1_1_1i64_1_1_1rhs_1_1_1i64_1_1_1_1_1_1i64_10_1_1_1_1_1_1107_1demo_1store_1child_1start_1_1add_1configured_1fn_1add_1configured_1_1_1pulse_1_1_1i64_1_1_1const_1extra_1_1_1i64_1_1_1_1_1_1i64_10_1_1_1_1_1_1_1hgl::impl_::compose(wiring_, pulse_hgl, call_site_);
}
}  // namespace w_::i_::apply_graph_hgl

namespace n_::i_::apply_graph_hgl::of_1function_10_1_1_11_1_121_1_1_1_1_1_1_1_1hgl
{
// apply_graph(pulse: i64) -> i64 (graph), the instance `function_0___1__21_______`, module demo.store.child_start, line 184
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::apply_graph", call_site_};
        return body_(wiring_, pulse_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::failing_graph_hgl(wiring_, pulse_hgl);
    }
};
}  // namespace n_::i_::apply_graph_hgl::of_1function_10_1_1_11_1_121_1_1_1_1_1_1_1_1hgl
namespace w_::i_::apply_graph_hgl
{
// apply_graph(pulse: i64) -> i64 (graph), the instance `function_0___1__21_______`, module demo.store.child_start, line 184
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_1function_10_1_1_11_1_121_1_1_1_1_1_1_1_1hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::i_::apply_graph_hgl::of_1function_10_1_1_11_1_121_1_1_1_1_1_1_1_1hgl::impl_::compose(wiring_, pulse_hgl, call_site_);
}
}  // namespace w_::i_::apply_graph_hgl

namespace n_::i_::packed_graph_hgl::of_1pack_1i64_1_1arguments_10_10_1_1i64_1hgl
{
// packed_graph(pack_0_0: i64) -> i64 (graph), the instance `pack_i64__arguments_0_0__i64`, module demo.store.child_start, line 185
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pack_0_0_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::packed_graph", call_site_};
        return body_(wiring_, pack_0_0_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pack_0_0_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::increment_when_composed_hgl(wiring_, pack_0_0_hgl);
    }
};
}  // namespace n_::i_::packed_graph_hgl::of_1pack_1i64_1_1arguments_10_10_1_1i64_1hgl
namespace w_::i_::packed_graph_hgl
{
// packed_graph(pack_0_0: i64) -> i64 (graph), the instance `pack_i64__arguments_0_0__i64`, module demo.store.child_start, line 185
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_1pack_1i64_1_1arguments_10_10_1_1i64_1hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pack_0_0_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::i_::packed_graph_hgl::of_1pack_1i64_1_1arguments_10_10_1_1i64_1hgl::impl_::compose(wiring_, pack_0_0_hgl, call_site_);
}
}  // namespace w_::i_::packed_graph_hgl

namespace n_::i_::wrap_generic_hgl::of_i64_hgl
{
// wrap_generic(value: i64) -> i64 (graph), the instance `i64`, module demo.store.child_start, line 189
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store.child_start::wrap_generic", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::c_::touch_i64_hgl_d17_(wiring_, value_hgl);
    }
};
}  // namespace n_::i_::wrap_generic_hgl::of_i64_hgl
namespace w_::i_::wrap_generic_hgl
{
// wrap_generic(value: i64) -> i64 (graph), the instance `i64`, module demo.store.child_start, line 189
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_i64_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::n_::i_::wrap_generic_hgl::of_i64_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_::i_::wrap_generic_hgl

}  // namespace hgl::demo_hgl::store_hgl::child_start_hgl::m_

namespace hgl::demo_hgl::store_hgl::child_start_hgl::m_::t_
{

void writes_before_dependent_start_on_each_selection_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_09_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, true, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 0, 0};
        const ::hgraph::Int argument_04_ = 1;
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_05_ = input_01_;
        const auto argument_06_ = input_03_;
        const ::hgraph::Int argument_07_ = argument_04_;
        const auto port_08_ = ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::selected_if_hgl(wiring_, argument_05_, argument_06_, argument_07_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_08_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_010_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 2, 2, 2, 6};
        ::hglrt::testing::expect_same(left_09_, right_010_);
    }();
}

void selected_switch_branch_orders_its_start_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 1, 0};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::selected_switch_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 5, 5};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
}

void selected_child_can_write_without_a_result_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, false};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{0, ::std::nullopt, 0};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::selected_sink_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{0, ::std::nullopt, 7};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
}

void an_unselected_child_does_not_read_the_store_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, false};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::selected_failure_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("value.missing_key", [&] {
        static_cast<void>(::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_09_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true};
        const auto trace_011_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_010_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_09_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_012_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_011_, start_));
        const auto argument_013_ = input_010_;
        const auto argument_014_ = input_012_;
        const auto port_015_ = ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::selected_failure_hgl(wiring_, argument_013_, argument_014_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_015_, ::hgraph::Str{::hglrt::testing::run_output});
    }));
    });
}

void store_aliases_keep_the_capability_type_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, false};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::selected_logger_alias_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 9, 9};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_016_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_09_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, false};
        const auto trace_011_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_010_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_09_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_012_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_011_, start_));
        const auto argument_013_ = input_010_;
        const auto argument_014_ = input_012_;
        const auto port_015_ = ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::selected_kept_alias_hgl(wiring_, argument_013_, argument_014_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_015_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_017_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 9, 9};
        ::hglrt::testing::expect_same(left_016_, right_017_);
    }();
}

void different_arms_use_the_same_run_store_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 1, 1, 2, 0, 1};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 0, 0, 0};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::selected_switch_aliases_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 4, 4, 8, 8, 4};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
}

void aliases_share_the_run_store_within_one_child_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, true, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 0, 0};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::selected_read_and_write_aliases_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 1, 1, 1, 2};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
}

void store_read_selects_wiring_on_each_activation_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, true, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 0, 0};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::wiring_from_store_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 100, 100, 1, 200};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
}

void selected_graph_call_composes_on_the_live_store_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, true, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 0, 0};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::selected_graph_call_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 1, 1};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
}

void selected_lowered_graphs_compose_on_the_live_store_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_09_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, true, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 0, 0};
        const ::hgraph::Int argument_04_ = 0;
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_05_ = input_01_;
        const auto argument_06_ = input_03_;
        const ::hgraph::Int argument_07_ = argument_04_;
        const auto port_08_ = ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::seeded_callbacks_hgl(wiring_, argument_05_, argument_06_, argument_07_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_08_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_010_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 1, 1};
        ::hglrt::testing::expect_same(left_09_, right_010_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_020_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_011_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, true, false, true};
        const auto trace_013_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 0, 0};
        const ::hgraph::Int argument_015_ = 1;
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_012_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_011_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_014_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_013_, start_));
        const auto argument_016_ = input_012_;
        const auto argument_017_ = input_014_;
        const ::hgraph::Int argument_018_ = argument_015_;
        const auto port_019_ = ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::seeded_callbacks_hgl(wiring_, argument_016_, argument_017_, argument_018_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_019_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_021_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 1, 1};
        ::hglrt::testing::expect_same(left_020_, right_021_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_031_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_022_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, true, false, true};
        const auto trace_024_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 0, 0};
        const ::hgraph::Int argument_026_ = 2;
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_023_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_022_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_025_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_024_, start_));
        const auto argument_027_ = input_023_;
        const auto argument_028_ = input_025_;
        const ::hgraph::Int argument_029_ = argument_026_;
        const auto port_030_ = ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::seeded_callbacks_hgl(wiring_, argument_027_, argument_028_, argument_029_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_030_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_032_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 1, 1};
        ::hglrt::testing::expect_same(left_031_, right_032_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_042_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_033_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, true, false, true};
        const auto trace_035_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 0, 0};
        const ::hgraph::Int argument_037_ = 3;
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_034_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_033_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_036_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_035_, start_));
        const auto argument_038_ = input_034_;
        const auto argument_039_ = input_036_;
        const ::hgraph::Int argument_040_ = argument_037_;
        const auto port_041_ = ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::seeded_callbacks_hgl(wiring_, argument_038_, argument_039_, argument_040_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_041_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_043_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 1, 1};
        ::hglrt::testing::expect_same(left_042_, right_043_);
    }();
}

void specialized_failure_waits_for_selection_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::selected_fallible_callback_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("numeric.division_by_zero", [&] {
        static_cast<void>(::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_09_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true};
        const auto trace_011_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 1};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_010_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_09_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_012_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_011_, start_));
        const auto argument_013_ = input_010_;
        const auto argument_014_ = input_012_;
        const auto port_015_ = ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::selected_fallible_callback_hgl(wiring_, argument_013_, argument_014_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_015_, ::hgraph::Str{::hglrt::testing::run_output});
    }));
    });
}

void selected_test_scoped_graph_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 0, 0};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::store_hgl::child_start_hgl::m_::w_::t_::helpers_011_::seeded_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 0, 1, 1};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
}

}  // namespace hgl::demo_hgl::store_hgl::child_start_hgl::m_::t_

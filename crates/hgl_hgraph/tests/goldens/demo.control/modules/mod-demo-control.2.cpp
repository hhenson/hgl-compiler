// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-control.h"
#include "mod-core.h"

namespace hgl::demo_hgl::control_hgl::m_
{

// twice(value: i64) -> i64 (`const fn`), module demo.control, line 360
::hgraph::Int twice_hgl([[maybe_unused]] ::hgraph::Int value_hgl)
{
    return ::hglrt::mul__i64_i64(value_hgl, 2);
}

namespace n_::lifted_graph_return_hgl
{
// lifted_graph_return(flag: bool, value: i64) -> i64 (graph), module demo.control, line 362
struct impl_
{
    // The call of `twice` on line 363, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto name = "demo.control:twice";
        static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            out_.set(::hgl::demo_hgl::control_hgl::m_::twice_hgl(::hglrt::checked_value(value_hgl)));
            return;
        }
    };

    // The `if` on line 363 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 363";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hglrt::constant<::hgraph::Int>(wiring_, 1));
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 363";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hgraph::wire<lifted_01_>(wiring_, value_hgl));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{value_hgl.erased()};
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::lifted_graph_return"};
        return body_(wiring_, flag_hgl, value_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
    {
        ::hglrt::check_graph_body();
        {
            return switch_00_::wire_(wiring_, flag_hgl, value_hgl);
        }
    }
};
}  // namespace n_::lifted_graph_return_hgl
namespace w_
{
// lifted_graph_return(flag: bool, value: i64) -> i64 (graph), module demo.control, line 362
::hgraph::Port<::hgraph::TS<::hgraph::Int>> lifted_graph_return_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::lifted_graph_return_hgl::impl_::compose(wiring_, flag_hgl, value_hgl);
}
}  // namespace w_

namespace n_::return_outputless_hgl
{
// return_outputless(skip: bool, input: i64) (graph), module demo.control, line 376
struct impl_
{
    // The `if` on line 377 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 377";
            static void compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
            {
                return;
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 377";
            static void compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
            {
                {
                    ::hgl::demo_hgl::control_hgl::m_::w_::overflow_on_large_hgl(wiring_, input_hgl);
                }
            }
        };

        static void wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{input_hgl.erased()};
            ::hgraph::compiled::switch_sink_(wiring_, key_.erased(), inputs_, ::std::move(branches_));
        }
    };

    static void compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> skip_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::return_outputless"};
        return body_(wiring_, skip_hgl, input_hgl);
    }

    [[gnu::noinline]] static void body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> skip_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
    {
        ::hglrt::check_graph_body();
        switch_00_::wire_(wiring_, skip_hgl, input_hgl);
    }
};
}  // namespace n_::return_outputless_hgl
namespace w_
{
// return_outputless(skip: bool, input: i64) (graph), module demo.control, line 376
void return_outputless_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> skip_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
{
    ::hgl::demo_hgl::control_hgl::m_::n_::return_outputless_hgl::impl_::compose(wiring_, skip_hgl, input_hgl);
}
}  // namespace w_

namespace n_::switched_outputless_hgl
{
// switched_outputless(mode: i64, input: i64) (graph), module demo.control, line 381
struct impl_
{
    // The `switch` on line 382 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch of the `case` on line 383.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:switch on line 382";
            static void compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> mode_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
            {
                return;
            }
        };

        // The branch of `default`, which a value no case has selects.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:switch on line 382";
            static void compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> mode_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
            {
                [[maybe_unused]] const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_hgl = mode_hgl;
                ::hgl::demo_hgl::control_hgl::m_::w_::overflow_on_large_hgl(wiring_, input_hgl);
            }
        };

        static void wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> mode_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Int>(0)}, ::hgraph::compile_subgraph<branch_00_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 2> inputs_{mode_hgl.erased(), input_hgl.erased()};
            ::hgraph::compiled::switch_sink_(wiring_, key_.erased(), inputs_, ::std::move(branches_), ::hgraph::SwitchBranchGraph{{}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
        }
    };

    static void compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> mode_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::switched_outputless"};
        return body_(wiring_, mode_hgl, input_hgl);
    }

    [[gnu::noinline]] static void body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> mode_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
    {
        ::hglrt::check_graph_body();
        switch_00_::wire_(wiring_, mode_hgl, mode_hgl, input_hgl);
    }
};
}  // namespace n_::switched_outputless_hgl
namespace w_
{
// switched_outputless(mode: i64, input: i64) (graph), module demo.control, line 381
void switched_outputless_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> mode_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
{
    ::hgl::demo_hgl::control_hgl::m_::n_::switched_outputless_hgl::impl_::compose(wiring_, mode_hgl, input_hgl);
}
}  // namespace w_

// bumped(n: i64) (`const fn`), module demo.control, line 392
void bumped_hgl([[maybe_unused]] ::hgraph::Int& n_hgl)
{
    n_hgl = ::hglrt::add__i64_i64(n_hgl, 1);
}

namespace n_::rebound_outputless_hgl
{
// rebound_outputless(skip: bool, input: i64) (graph), module demo.control, line 394
struct impl_
{
    // The call of `add_` on line 398, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The call of `sub_` on line 401, lifted (FN-6).
    struct lifted_02_
    {
        static constexpr auto name = "demo.control:sub_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            out_.set(::hglrt::sub__i64_i64(::hglrt::checked_value(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The call of `add_` on line 401, lifted (FN-6).
    struct lifted_04_
    {
        static constexpr auto name = "demo.control:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            out_.set(::hglrt::add__i64_i64(::hglrt::checked_value(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    // The `if` on line 397 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 397";
            static void compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"n", ::hgraph::Int> configuration_03_)
            {
                [[maybe_unused]] auto n_hgl = configuration_03_.value();
                return;
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 397";
            static void compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"n", ::hgraph::Int> configuration_03_)
            {
                [[maybe_unused]] auto n_hgl = configuration_03_.value();
                {
                    x_hgl = ::hgraph::wire<lifted_01_>(wiring_, x_hgl, static_cast<::hgraph::Int>(1));
                    n_hgl = ::hglrt::add__i64_i64(n_hgl, 1);
                    ::hgl::demo_hgl::control_hgl::m_::bumped_hgl(n_hgl);
                    const auto port_03_ = ::hgraph::wire<lifted_02_>(wiring_, x_hgl, static_cast<::hgraph::Int>(n_hgl));
                    const auto port_05_ = ::hgraph::wire<lifted_04_>(wiring_, port_03_, static_cast<::hgraph::Int>(1));
                    ::hgl::demo_hgl::control_hgl::m_::w_::overflow_on_large_hgl(wiring_, port_05_);
                }
            }
        };

        static void wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Int n_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_, n_hgl)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, {}, false, ::hgraph::boundary_of<branch_01_>(), ::hglrt::deferred_composer([configuration_00_ = n_hgl](::hgraph::Wiring& live_) mutable { return ::hglrt::compile_deferred_subgraph<branch_01_>("demo.control:if on line 397:branch 1", live_, configuration_00_); }), "demo.control:if on line 397:branch 1"});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{x_hgl.erased()};
            ::hgraph::compiled::switch_sink_(wiring_, key_.erased(), inputs_, ::std::move(branches_));
        }
    };

    static void compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> skip_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::rebound_outputless"};
        return body_(wiring_, skip_hgl, input_hgl);
    }

    [[gnu::noinline]] static void body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> skip_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
    {
        ::hglrt::check_graph_body();
        [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl = input_hgl;
        [[maybe_unused]] ::hgraph::Int n_hgl = 0;
        switch_00_::wire_(wiring_, skip_hgl, x_hgl, n_hgl);
    }
};
}  // namespace n_::rebound_outputless_hgl
namespace w_
{
// rebound_outputless(skip: bool, input: i64) (graph), module demo.control, line 394
void rebound_outputless_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> skip_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
{
    ::hgl::demo_hgl::control_hgl::m_::n_::rebound_outputless_hgl::impl_::compose(wiring_, skip_hgl, input_hgl);
}
}  // namespace w_

namespace n_::guarded_return_hgl
{
// guarded_return(skip: bool, input: i64) -> i64 (graph), module demo.control, line 404
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> skip_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::guarded_return"};
        return body_(wiring_, skip_hgl, input_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> skip_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
    {
        ::hglrt::check_graph_body();
        ::hgl::demo_hgl::control_hgl::m_::w_::return_outputless_hgl(wiring_, skip_hgl, input_hgl);
        return input_hgl;
    }
};
}  // namespace n_::guarded_return_hgl
namespace w_
{
// guarded_return(skip: bool, input: i64) -> i64 (graph), module demo.control, line 404
::hgraph::Port<::hgraph::TS<::hgraph::Int>> guarded_return_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> skip_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::guarded_return_hgl::impl_::compose(wiring_, skip_hgl, input_hgl);
}
}  // namespace w_

namespace n_::guarded_switch_hgl
{
// guarded_switch(mode: i64, input: i64) -> i64 (graph), module demo.control, line 409
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> mode_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::guarded_switch"};
        return body_(wiring_, mode_hgl, input_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> mode_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
    {
        ::hglrt::check_graph_body();
        ::hgl::demo_hgl::control_hgl::m_::w_::switched_outputless_hgl(wiring_, mode_hgl, input_hgl);
        return input_hgl;
    }
};
}  // namespace n_::guarded_switch_hgl
namespace w_
{
// guarded_switch(mode: i64, input: i64) -> i64 (graph), module demo.control, line 409
::hgraph::Port<::hgraph::TS<::hgraph::Int>> guarded_switch_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> mode_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::guarded_switch_hgl::impl_::compose(wiring_, mode_hgl, input_hgl);
}
}  // namespace w_

namespace n_::guarded_rebound_hgl
{
// guarded_rebound(skip: bool, input: i64) -> i64 (graph), module demo.control, line 414
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> skip_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::guarded_rebound"};
        return body_(wiring_, skip_hgl, input_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> skip_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
    {
        ::hglrt::check_graph_body();
        ::hgl::demo_hgl::control_hgl::m_::w_::rebound_outputless_hgl(wiring_, skip_hgl, input_hgl);
        return input_hgl;
    }
};
}  // namespace n_::guarded_rebound_hgl
namespace w_
{
// guarded_rebound(skip: bool, input: i64) -> i64 (graph), module demo.control, line 414
::hgraph::Port<::hgraph::TS<::hgraph::Int>> guarded_rebound_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> skip_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::guarded_rebound_hgl::impl_::compose(wiring_, skip_hgl, input_hgl);
}
}  // namespace w_

namespace n_::return_silent_hgl
{
// return_silent(skip: bool, input: i64) -> i64 (graph), module demo.control, line 436
struct impl_
{
    // The `if` on line 437 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.control:if on line 437";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hglrt::never<::hgraph::TS<::hgraph::Int>>(wiring_));
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.control:if on line 437";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
            {
                return ::hglrt::branch_result(wiring_, input_hgl);
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
        {
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hgraph::compile_subgraph<branch_00_>(wiring_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hgraph::compile_subgraph<branch_01_>(wiring_)});
            const ::std::array<::hgraph::WiringPortRef, 1> inputs_{input_hgl.erased()};
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hgraph::compiled::switch_(wiring_, key_.erased(), inputs_, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Int>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> skip_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.control::return_silent"};
        return body_(wiring_, skip_hgl, input_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> skip_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
    {
        ::hglrt::check_graph_body();
        return switch_00_::wire_(wiring_, skip_hgl, input_hgl);
    }
};
}  // namespace n_::return_silent_hgl
namespace w_
{
// return_silent(skip: bool, input: i64) -> i64 (graph), module demo.control, line 436
::hgraph::Port<::hgraph::TS<::hgraph::Int>> return_silent_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> skip_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl)
{
    return ::hgl::demo_hgl::control_hgl::m_::n_::return_silent_hgl::impl_::compose(wiring_, skip_hgl, input_hgl);
}
}  // namespace w_

}  // namespace hgl::demo_hgl::control_hgl::m_

namespace hgl::demo_hgl::control_hgl::m_::t_
{

void a_conditional_child_restarts_only_after_leaving_its_branch_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, true, false, ::std::nullopt, true, ::std::nullopt};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 20, 30, 40, 50, 60};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::control_hgl::m_::w_::count_inside_branch_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, ::std::nullopt, ::std::nullopt, 1, 2};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
}

void a_branch_runs_once_with_the_values_held_when_it_starts_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{10, ::std::nullopt, ::std::nullopt, ::std::nullopt};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::control_hgl::m_::w_::count_inside_branch_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 1, ::std::nullopt, 1};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
}

void an_outer_producer_keeps_its_lifetime_across_branches_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, true, false, ::std::nullopt, true, ::std::nullopt};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 20, 30, 40, 50, 60};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::control_hgl::m_::w_::count_outside_branch_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, ::std::nullopt, ::std::nullopt, 5, 6};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
}

void an_early_return_skips_the_continuation_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Float>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, true, false};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Float>{0.0, 3.0, 0.0, 2.0};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::control_hgl::m_::w_::bypass_ratio_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_f64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Float>{0.0, 1.5, 0.0, 1.0};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
}

void a_switch_forwards_the_selected_connection_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_013_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"left"}, ::hgraph::Str{"right"}, ::std::nullopt, ::hgraph::Str{"other"}, ::std::nullopt, ::hgraph::Str{"left"}};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3, 4, 5, 6};
        const auto trace_04_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 20, ::std::nullopt, 40, 50, 60};
        const auto trace_06_ = ::hglrt::testing::Dense<::hgraph::Int>{100, 200, 300, 400, 500, 600};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Str>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_str_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_07_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_06_, start_));
        const auto argument_08_ = input_01_;
        const auto argument_09_ = input_03_;
        const auto argument_010_ = input_05_;
        const auto argument_011_ = input_07_;
        const auto port_012_ = ::hgl::demo_hgl::control_hgl::m_::w_::switch_input_hgl(wiring_, argument_08_, argument_09_, argument_010_, argument_011_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_012_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_014_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 20, ::std::nullopt, 400, 500, 6};
        ::hglrt::testing::expect_same(left_013_, right_014_);
    }();
}

void a_probe_reads_a_selected_producer_that_stayed_quiet_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_013_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, ::std::nullopt, ::std::nullopt, true, ::std::nullopt};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{7, ::std::nullopt, ::std::nullopt, 9, ::std::nullopt, ::std::nullopt};
        const auto trace_04_ = ::hglrt::testing::Dense<::hgraph::Int>{20, ::std::nullopt, ::std::nullopt, ::std::nullopt, ::std::nullopt, ::std::nullopt};
        const auto trace_06_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, ::std::nullopt, true, ::std::nullopt, ::std::nullopt, true};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_07_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_06_, start_));
        const auto argument_08_ = input_01_;
        const auto argument_09_ = input_03_;
        const auto argument_010_ = input_05_;
        const auto argument_011_ = input_07_;
        const auto port_012_ = ::hgl::demo_hgl::control_hgl::m_::w_::sample_selection_hgl(wiring_, argument_08_, argument_09_, argument_010_, argument_011_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_012_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_014_ = ::hglrt::testing::Dense<::hgraph::Int>{7, ::std::nullopt, 20, ::std::nullopt, ::std::nullopt, 9};
        ::hglrt::testing::expect_same(left_013_, right_014_);
    }();
}

void an_outputless_branch_runs_only_while_selected_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 5, 0};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::control_hgl::m_::w_::guarded_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 5, 0};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("numeric.out_of_range", [&] {
        [&] {
            const auto left_016_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_09_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true};
        const auto trace_011_ = ::hglrt::testing::Dense<::hgraph::Int>{5, 5};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_010_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_09_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_012_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_011_, start_));
        const auto argument_013_ = input_010_;
        const auto argument_014_ = input_012_;
        const auto port_015_ = ::hgl::demo_hgl::control_hgl::m_::w_::guarded_hgl(wiring_, argument_013_, argument_014_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_015_, ::hgraph::Str{::hglrt::testing::run_output});
    });
            const auto right_017_ = ::hglrt::testing::Dense<::hgraph::Int>{5, 5};
            ::hglrt::testing::expect_same(left_016_, right_017_);
        }();
    });
}

void an_else_if_chain_selects_in_order_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_016_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, true, false, ::std::nullopt};
        const auto trace_04_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3, 4};
        const auto trace_06_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 20, 30, 40};
        const auto trace_08_ = ::hglrt::testing::Dense<::hgraph::Int>{100, 200, 300, 400};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_07_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_06_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_09_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_08_, start_));
        const auto argument_010_ = input_01_;
        const auto argument_011_ = input_03_;
        const auto argument_012_ = input_05_;
        const auto argument_013_ = input_07_;
        const auto argument_014_ = input_09_;
        const auto port_015_ = ::hgl::demo_hgl::control_hgl::m_::w_::three_way_hgl(wiring_, argument_010_, argument_011_, argument_012_, argument_013_, argument_014_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_015_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_017_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 20, 300, 4};
        ::hglrt::testing::expect_same(left_016_, right_017_);
    }();
}

void a_branch_reads_ordinary_values_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_09_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, true, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3, 4};
        const ::hgraph::Int argument_04_ = 3;
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_05_ = input_01_;
        const auto argument_06_ = input_03_;
        const ::hgraph::Int argument_07_ = argument_04_;
        const auto port_08_ = ::hgl::demo_hgl::control_hgl::m_::w_::scaled_hgl(wiring_, argument_05_, argument_06_, argument_07_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_08_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_010_ = ::hglrt::testing::Dense<::hgraph::Int>{7, 10, ::std::nullopt, 16};
        ::hglrt::testing::expect_same(left_09_, right_010_);
    }();
}

void a_var_keeps_its_binding_where_the_branch_does_not_assign_it_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, ::std::nullopt, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 20, 30, 40, 50};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::control_hgl::m_::w_::adjusted_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 1, 2, 40, 1};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
}

void a_var_with_no_value_is_given_one_by_each_branch_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, ::std::nullopt};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 20, 30};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::control_hgl::m_::w_::either_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{11, 19, 29};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
}

void a_switch_returns_from_a_case_or_goes_on_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, ::std::nullopt, 3, 2};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{5, 6, 7, 8, 9};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::control_hgl::m_::w_::routed_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{5, 1, 2, 108, 1};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
}

void a_lifted_condition_selects_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 20, 30, 2, 40}, start_));
        const auto port_01_ = ::hgl::demo_hgl::control_hgl::m_::w_::large_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 1, 2, 2, 1};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

void a_return_under_a_wiring_time_if_has_its_continuation_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_09_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Bool argument_00_ = true;
        const auto trace_01_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, true};
        const auto trace_03_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_02_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_01_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_03_, start_));
        const ::hgraph::Bool argument_05_ = argument_00_;
        const auto argument_06_ = input_02_;
        const auto argument_07_ = input_04_;
        const auto port_08_ = ::hgl::demo_hgl::control_hgl::m_::w_::chosen_by_config_hgl(wiring_, argument_05_, argument_06_, argument_07_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_08_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_010_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 3, 3};
        ::hglrt::testing::expect_same(left_09_, right_010_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_020_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Bool argument_011_ = false;
        const auto trace_012_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, true};
        const auto trace_014_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_013_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_012_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_015_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_014_, start_));
        const ::hgraph::Bool argument_016_ = argument_011_;
        const auto argument_017_ = input_013_;
        const auto argument_018_ = input_015_;
        const auto port_019_ = ::hgl::demo_hgl::control_hgl::m_::w_::chosen_by_config_hgl(wiring_, argument_016_, argument_017_, argument_018_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_019_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_021_ = ::hglrt::testing::Dense<::hgraph::Int>{2, 3, 4};
        ::hglrt::testing::expect_same(left_020_, right_021_);
    }();
}

void a_let_of_a_returning_if_returns_or_goes_on_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, ::std::nullopt, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3, 4};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::control_hgl::m_::w_::early_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 14, 16, 4};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_019_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_09_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, ::std::nullopt, true};
        const auto trace_011_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3, 4};
        const auto trace_013_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 20, 30, 40};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_010_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_09_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_012_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_011_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_014_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_013_, start_));
        const auto argument_015_ = input_010_;
        const auto argument_016_ = input_012_;
        const auto argument_017_ = input_014_;
        const auto port_018_ = ::hgl::demo_hgl::control_hgl::m_::w_::early_reused_hgl(wiring_, argument_015_, argument_016_, argument_017_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_018_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_020_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 21, 31, 4};
        ::hglrt::testing::expect_same(left_019_, right_020_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_037_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_021_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, false, true};
        const auto trace_023_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, false, false};
        const auto trace_025_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3, 4};
        const auto trace_027_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 20, 30, 40};
        const auto trace_029_ = ::hglrt::testing::Dense<::hgraph::Int>{100, 200, 300, 400};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_022_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_021_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_024_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_023_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_026_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_025_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_028_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_027_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_030_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_029_, start_));
        const auto argument_031_ = input_022_;
        const auto argument_032_ = input_024_;
        const auto argument_033_ = input_026_;
        const auto argument_034_ = input_028_;
        const auto argument_035_ = input_030_;
        const auto port_036_ = ::hgl::demo_hgl::control_hgl::m_::w_::early_nested_reused_hgl(wiring_, argument_031_, argument_032_, argument_033_, argument_034_, argument_035_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_036_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_038_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 200, 31, 4};
        ::hglrt::testing::expect_same(left_037_, right_038_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_052_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_039_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, false, true};
        const auto trace_041_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, false, false};
        const auto trace_043_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3, 4};
        const auto trace_045_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 20, 30, 40};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_040_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_039_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_042_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_041_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_044_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_043_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_046_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_045_, start_));
        const auto argument_047_ = input_040_;
        const auto argument_048_ = input_042_;
        const auto argument_049_ = input_044_;
        const auto argument_050_ = input_046_;
        const auto port_051_ = ::hgl::demo_hgl::control_hgl::m_::w_::early_ordinary_var_reused_hgl(wiring_, argument_047_, argument_048_, argument_049_, argument_050_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_051_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_053_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 20, 43, 4};
        ::hglrt::testing::expect_same(left_052_, right_053_);
    }();
}

void a_switch_with_no_default_runs_a_case_each_value_has_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"a"}, ::hgraph::Str{"b"}, ::std::nullopt};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Str>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_str_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::control_hgl::m_::w_::unmatched_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{2, 4, 5};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
}

void a_branch_in_an_unrolled_loop_is_configured_for_its_pass_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_09_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3};
        const ::hglrt::list<::hgraph::Int> argument_04_ = ::hglrt::list<::hgraph::Int>{2, 5};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_05_ = input_01_;
        const auto argument_06_ = input_03_;
        const ::hglrt::list<::hgraph::Int> argument_07_ = argument_04_;
        const auto port_08_ = ::hgl::demo_hgl::control_hgl::m_::w_::gated_product_hgl(wiring_, argument_05_, argument_06_, argument_07_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_08_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_010_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 2, 30};
        ::hglrt::testing::expect_same(left_09_, right_010_);
    }();
}

void a_wiring_time_if_composes_one_branch_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{10, 20, ::std::nullopt, 30}, start_));
        const auto port_01_ = ::hgl::demo_hgl::control_hgl::m_::w_::sized_hgl(wiring_, input_00_, true);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, ::std::nullopt, 3};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{10, 20, ::std::nullopt, 30}, start_));
        const auto port_05_ = ::hgl::demo_hgl::control_hgl::m_::w_::sized_hgl(wiring_, input_04_, false);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_05_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 20, ::std::nullopt, 30};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_08_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{10, 20}, start_));
        const auto port_09_ = ::hgl::demo_hgl::control_hgl::m_::w_::gated_by_config_hgl(wiring_, input_08_, true);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_09_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 20};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_014_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_012_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{10, 20}, start_));
        const auto port_013_ = ::hgl::demo_hgl::control_hgl::m_::w_::gated_by_config_hgl(wiring_, input_012_, false);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_013_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_015_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, ::std::nullopt};
        ::hglrt::testing::expect_same(left_014_, right_015_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_018_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_016_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{10, 20}, start_));
        const auto port_017_ = ::hgl::demo_hgl::control_hgl::m_::w_::mixed_hgl(wiring_, input_016_, true);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_017_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_019_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2};
        ::hglrt::testing::expect_same(left_018_, right_019_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_022_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_020_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{10, 20}, start_));
        const auto port_021_ = ::hgl::demo_hgl::control_hgl::m_::w_::mixed_hgl(wiring_, input_020_, false);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_021_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_023_ = ::hglrt::testing::Dense<::hgraph::Int>{5, ::std::nullopt};
        ::hglrt::testing::expect_same(left_022_, right_023_);
    }();
}

void a_returning_argument_skips_the_call_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{3, 7};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::control_hgl::m_::w_::nested_graph_return_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 14};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_016_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_09_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false};
        const auto trace_011_ = ::hglrt::testing::Dense<::hgraph::Int>{3, 7};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_010_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_09_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_012_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_011_, start_));
        const auto argument_013_ = input_010_;
        const auto argument_014_ = input_012_;
        const auto port_015_ = ::hgl::demo_hgl::control_hgl::m_::w_::shifted_graph_return_hgl(wiring_, argument_013_, argument_014_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_015_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_017_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 16};
        ::hglrt::testing::expect_same(left_016_, right_017_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_025_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_018_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false};
        const auto trace_020_ = ::hglrt::testing::Dense<::hgraph::Int>{3, 7};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_019_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_018_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_021_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_020_, start_));
        const auto argument_022_ = input_019_;
        const auto argument_023_ = input_021_;
        const auto port_024_ = ::hgl::demo_hgl::control_hgl::m_::w_::lifted_graph_return_hgl(wiring_, argument_022_, argument_023_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_024_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_026_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 14};
        ::hglrt::testing::expect_same(left_025_, right_026_);
    }();
}

void a_bare_return_skips_what_follows_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{5, 0};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::control_hgl::m_::w_::guarded_return_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{5, 0};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("numeric.out_of_range", [&] {
        [&] {
            const auto left_016_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_09_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false};
        const auto trace_011_ = ::hglrt::testing::Dense<::hgraph::Int>{5, 5};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_010_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_09_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_012_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_011_, start_));
        const auto argument_013_ = input_010_;
        const auto argument_014_ = input_012_;
        const auto port_015_ = ::hgl::demo_hgl::control_hgl::m_::w_::guarded_return_hgl(wiring_, argument_013_, argument_014_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_015_, ::hgraph::Str{::hglrt::testing::run_output});
    });
            const auto right_017_ = ::hglrt::testing::Dense<::hgraph::Int>{5, 5};
            ::hglrt::testing::expect_same(left_016_, right_017_);
        }();
    });
    ::hglrt::testing::statement();
    [&] {
        const auto left_025_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_018_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 1};
        const auto trace_020_ = ::hglrt::testing::Dense<::hgraph::Int>{5, 0};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_019_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_018_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_021_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_020_, start_));
        const auto argument_022_ = input_019_;
        const auto argument_023_ = input_021_;
        const auto port_024_ = ::hgl::demo_hgl::control_hgl::m_::w_::guarded_switch_hgl(wiring_, argument_022_, argument_023_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_024_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_026_ = ::hglrt::testing::Dense<::hgraph::Int>{5, 0};
        ::hglrt::testing::expect_same(left_025_, right_026_);
    }();
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("numeric.out_of_range", [&] {
        [&] {
            const auto left_034_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_027_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 1};
        const auto trace_029_ = ::hglrt::testing::Dense<::hgraph::Int>{5, 5};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_028_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_027_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_030_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_029_, start_));
        const auto argument_031_ = input_028_;
        const auto argument_032_ = input_030_;
        const auto port_033_ = ::hgl::demo_hgl::control_hgl::m_::w_::guarded_switch_hgl(wiring_, argument_031_, argument_032_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_033_, ::hgraph::Str{::hglrt::testing::run_output});
    });
            const auto right_035_ = ::hglrt::testing::Dense<::hgraph::Int>{5, 5};
            ::hglrt::testing::expect_same(left_034_, right_035_);
        }();
    });
    ::hglrt::testing::statement();
    [&] {
        const auto left_043_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_036_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false};
        const auto trace_038_ = ::hglrt::testing::Dense<::hgraph::Int>{5, 0};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_037_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_036_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_039_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_038_, start_));
        const auto argument_040_ = input_037_;
        const auto argument_041_ = input_039_;
        const auto port_042_ = ::hgl::demo_hgl::control_hgl::m_::w_::guarded_rebound_hgl(wiring_, argument_040_, argument_041_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_042_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_044_ = ::hglrt::testing::Dense<::hgraph::Int>{5, 0};
        ::hglrt::testing::expect_same(left_043_, right_044_);
    }();
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("numeric.out_of_range", [&] {
        [&] {
            const auto left_052_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_045_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false};
        const auto trace_047_ = ::hglrt::testing::Dense<::hgraph::Int>{5, 5};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_046_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_045_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_048_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_047_, start_));
        const auto argument_049_ = input_046_;
        const auto argument_050_ = input_048_;
        const auto port_051_ = ::hgl::demo_hgl::control_hgl::m_::w_::guarded_rebound_hgl(wiring_, argument_049_, argument_050_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_051_, ::hgraph::Str{::hglrt::testing::run_output});
    });
            const auto right_053_ = ::hglrt::testing::Dense<::hgraph::Int>{5, 5};
            ::hglrt::testing::expect_same(left_052_, right_053_);
        }();
    });
}

}  // namespace hgl::demo_hgl::control_hgl::m_::t_

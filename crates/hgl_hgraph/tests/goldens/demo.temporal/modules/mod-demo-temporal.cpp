// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-temporal.h"
#include <hglrt/testing.h>
#include "mod-core.h"

namespace hgl::demo_hgl::temporal_hgl::m_
{

namespace n_::add_one_hgl
{
// add_one(value: i64) -> i64 (graph), module demo.temporal, line 7
struct impl_
{
    // The call of `add_` on line 8, lifted (FN-6).
    struct lifted_00_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.temporal:add_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Int>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Int> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.temporal::add_one", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hglrt::shared_node<lifted_00_>(wiring_, value_hgl, static_cast<::hgraph::Int>(1));
    }
};
}  // namespace n_::add_one_hgl
namespace w_
{
// add_one(value: i64) -> i64 (graph), module demo.temporal, line 7
::hgraph::Port<::hgraph::TS<::hgraph::Int>> add_one_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::temporal_hgl::m_::n_::add_one_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::scaled_hgl
{
// scaled(value: f64) -> f64 (graph), module demo.temporal, line 12
struct impl_
{
    // The call of `mul_` on line 13, lifted (FN-6).
    struct lifted_00_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.temporal:mul_";
        static void eval([[maybe_unused]] ::hgraph::In<"lhs", ::hgraph::TS<::hgraph::Float>> lhs_hgl, [[maybe_unused]] ::hgraph::Scalar<"rhs", ::hgraph::Float> rhs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Float>> out_)
        {
            ::hglrt::publish(out_, ::hglrt::mul__f64_f64(::hglrt::checked_whole(lhs_hgl), rhs_hgl.value()));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Float>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.temporal::scaled", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Float>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Float>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hglrt::shared_node<lifted_00_>(wiring_, value_hgl, static_cast<::hgraph::Float>(2.5));
    }
};
}  // namespace n_::scaled_hgl
namespace w_
{
// scaled(value: f64) -> f64 (graph), module demo.temporal, line 12
::hgraph::Port<::hgraph::TS<::hgraph::Float>> scaled_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::temporal_hgl::m_::n_::scaled_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::count_publications_hgl
{
// count_publications(value: i64) -> i64 (node), module demo.temporal, line 17
struct impl_
{
    static constexpr auto name = "demo.temporal::count_publications";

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
        // when, line 19 (TIME-3)
        {
            count_hgl = ::hglrt::add__i64_i64(count_hgl, 1);
            ::hglrt::publish(out_, count_hgl);
            return;
        }
    }
};
}  // namespace n_::count_publications_hgl
}  // namespace hgl::demo_hgl::temporal_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::temporal_hgl::m_::n_::count_publications_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::temporal_hgl::m_::n_::count_publications_hgl::impl_::state_type_>("hgl:demo.temporal::count_publications.state");
    }
};

namespace hgl::demo_hgl::temporal_hgl::m_
{
namespace w_
{
// count_publications(value: i64) -> i64 (node), module demo.temporal, line 17
::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_publications_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::temporal_hgl::m_::n_::count_publications_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::first_of_hgl
{
// first_of(a: i64, b: i64) -> i64 (node), module demo.temporal, line 27
struct impl_
{
    static constexpr auto name = "demo.temporal::first_of";

    static void eval([[maybe_unused]] ::hgraph::In<"a", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputValidity::Unchecked> a_hgl, [[maybe_unused]] ::hgraph::In<"b", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputValidity::Unchecked> b_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 28 (TIME-3)
        if (::hglrt::fn_valid(a_hgl) && ::hglrt::fn_valid(b_hgl) && ::hglrt::fn_modified(a_hgl))
        {
            ::hglrt::publish(out_, ::hglrt::fn_delta_value(a_hgl));
            return;
        }
        // when, line 29 (TIME-3)
        if (::hglrt::fn_modified(b_hgl))
        {
            ::hglrt::publish(out_, ::hglrt::mul__i64_i64(::hglrt::checked_whole(b_hgl), 10));
            return;
        }
    }
};
}  // namespace n_::first_of_hgl
namespace w_
{
// first_of(a: i64, b: i64) -> i64 (node), module demo.temporal, line 27
::hgraph::Port<::hgraph::TS<::hgraph::Int>> first_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::temporal_hgl::m_::n_::first_of_hgl::impl_>(wiring_, a_hgl, b_hgl);
}
}  // namespace w_

namespace n_::ticks_hgl
{
// ticks(const values: list<i64>) -> i64 (source), module demo.temporal, line 33
struct impl_
{
    static constexpr auto name = "demo.temporal::ticks";
    // SOURCE-2: "The first evaluation begins the body".
    static constexpr bool schedule_on_start = true;
    using yielded_type_ = ::hglrt::Yielded<::hgraph::Int>;
    using body_type_ = ::hglrt::generator<yielded_type_>;

    // The body (SOURCE-1), given its configuration by value.
    static body_type_ body_([[maybe_unused]] ::hglrt::list<::hgraph::Int> values_hgl)
    {
        for (const ::hgraph::Int& value_hgl : values_hgl)
        {
            {
                yielded_type_ yielded_{::hgraph::TimeDelta{1}, value_hgl};
                co_yield ::std::move(yielded_);
            }
        }
        co_return;
    }

    // The node's state (TIME-6): the body, where it is, and the
    // timing of its yields.
    struct state_type_
    {
        ::hglrt::Source<::hgraph::Int> source_{};
        ::std::optional<body_type_> frame_{};
        ::std::optional<body_type_::iterator> at_{};
    };

    static void start(::hgraph::Scalar<"values", ::hglrt::list<::hgraph::Int>> values_hgl, ::hgraph::State<state_type_> state_)
    {
        state_.set(state_type_{});
        state_type_& kept_ = state_.modify();
        kept_.frame_.emplace(body_(values_hgl.value()));
    }

    // SOURCE-3: what is due now is published, and the node asks for
    // a wake at the next target.
    static void eval([[maybe_unused]] ::hgraph::Scalar<"values", ::hglrt::list<::hgraph::Int>> values_hgl, ::hgraph::State<state_type_> state_, ::hgraph::DateTime now_, ::hgraph::NodeScheduler scheduler_, ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        state_type_& kept_ = state_.modify();
        ::hglrt::resume(
            kept_.source_, now_, scheduler_,
            [&kept_]() -> ::std::optional<yielded_type_> {
                if (!kept_.at_.has_value())
                {
                    kept_.at_.emplace(kept_.frame_->begin());
                }
                else
                {
                    ++*kept_.at_;
                }
                if (*kept_.at_ == ::std::default_sentinel)
                {
                    return ::std::nullopt;
                }
                return ::std::optional<yielded_type_>{**kept_.at_};
            },
            [&out_](::hgraph::Int value_) { ::hglrt::publish(out_, value_); });
    }

    // SOURCE-4: the body's frame, and the locals in it, end with the run.
    static void stop(::hgraph::State<state_type_> state_)
    {
        state_type_& kept_ = state_.modify();
        kept_.at_.reset();
        kept_.frame_.reset();
    }
};
}  // namespace n_::ticks_hgl
}  // namespace hgl::demo_hgl::temporal_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::temporal_hgl::m_::n_::ticks_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::temporal_hgl::m_::n_::ticks_hgl::impl_::state_type_>("hgl:demo.temporal::ticks.state");
    }
};

namespace hgl::demo_hgl::temporal_hgl::m_
{
namespace w_
{
// ticks(const values: list<i64>) -> i64 (source), module demo.temporal, line 33
::hgraph::Port<::hgraph::TS<::hgraph::Int>> ticks_hgl(::hgraph::Wiring& wiring_, const ::hglrt::list<::hgraph::Int>& values_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::temporal_hgl::m_::n_::ticks_hgl::impl_>(wiring_, values_hgl);
}
}  // namespace w_

namespace n_::counted_ticks_hgl
{
// counted_ticks(const values: list<i64>) -> i64 (graph), module demo.temporal, line 40
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] const ::hglrt::list<::hgraph::Int>& values_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.temporal::counted_ticks", call_site_};
        return body_(wiring_, values_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] const ::hglrt::list<::hgraph::Int>& values_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::temporal_hgl::m_::w_::ticks_hgl(wiring_, values_hgl);
        [[maybe_unused]] const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> counted_hgl = ::hgl::demo_hgl::temporal_hgl::m_::w_::count_publications_hgl(wiring_, port_00_);
        const auto port_01_ = ::hglrt::constant<::hgraph::Int>(wiring_, 5);
        return ::hgl::demo_hgl::temporal_hgl::m_::w_::first_of_hgl(wiring_, counted_hgl, port_01_);
    }
};
}  // namespace n_::counted_ticks_hgl
namespace w_
{
// counted_ticks(const values: list<i64>) -> i64 (graph), module demo.temporal, line 40
::hgraph::Port<::hgraph::TS<::hgraph::Int>> counted_ticks_hgl(::hgraph::Wiring& wiring_, const ::hglrt::list<::hgraph::Int>& values_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::temporal_hgl::m_::n_::counted_ticks_hgl::impl_::compose(wiring_, values_hgl, call_site_);
}
}  // namespace w_

namespace n_::stamped_hgl
{
// stamped(value: i64) -> datetime (node), module demo.temporal, line 46
struct impl_
{
    static constexpr auto name = "demo.temporal::stamped";

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::DateTime>> out_, [[maybe_unused]] ::hgraph::EvaluationClockView capability_01_)
    {
        [[maybe_unused]] const ::hglrt::Clock clock_hgl{capability_01_};
        // when, line 48 (TIME-3)
        {
            ::hglrt::publish(out_, (clock_hgl).evaluation_time());
            return;
        }
    }
};
}  // namespace n_::stamped_hgl
namespace w_
{
// stamped(value: i64) -> datetime (node), module demo.temporal, line 46
::hgraph::Port<::hgraph::TS<::hgraph::DateTime>> stamped_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::temporal_hgl::m_::n_::stamped_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::noted_hgl
{
// noted(value: i64) (node), module demo.temporal, line 52
struct impl_
{
    static constexpr auto name = "demo.temporal::noted";

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::LoggerView capability_01_)
    {
        [[maybe_unused]] const ::hglrt::Logger logger_hgl{capability_01_};
        // when, line 54 (TIME-3)
        {
            ::hgl::core_hgl::m_::log_debug_hgl(logger_hgl, ::hgraph::Str{"noted"});
        }
    }
};
}  // namespace n_::noted_hgl
namespace w_
{
// noted(value: i64) (node), module demo.temporal, line 52
void noted_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    ::hglrt::shared_node<::hgl::demo_hgl::temporal_hgl::m_::n_::noted_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::name_hgl
{
// name(value: i64) -> i64 (node), module demo.temporal, line 58
struct impl_
{
    static constexpr auto name = "demo.temporal::name";

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 59 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::checked_whole(value_hgl));
            return;
        }
    }
};
}  // namespace n_::name_hgl
namespace w_
{
// name(value: i64) -> i64 (node), module demo.temporal, line 58
::hgraph::Port<::hgraph::TS<::hgraph::Int>> name_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::temporal_hgl::m_::n_::name_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::compose_hgl
{
// compose(value: i64) -> i64 (graph), module demo.temporal, line 62
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.temporal::compose", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hgl::demo_hgl::temporal_hgl::m_::w_::name_hgl(wiring_, value_hgl);
    }
};
}  // namespace n_::compose_hgl
namespace w_
{
// compose(value: i64) -> i64 (graph), module demo.temporal, line 62
::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::temporal_hgl::m_::n_::compose_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::pick_hgl
{
// pick(value: bool, const first: bool, const second: bool) -> bool (node), module demo.temporal, line 68
struct impl_
{
    static constexpr auto name = "demo.temporal::pick";

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Bool>> value_hgl, [[maybe_unused]] ::hgraph::Scalar<"first", ::hgraph::Bool> first_hgl, [[maybe_unused]] ::hgraph::Scalar<"second", ::hgraph::Bool> second_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 69 (TIME-3)
        {
            ::hglrt::publish(out_, first_hgl.value());
            return;
        }
    }
};
}  // namespace n_::pick_hgl
namespace w_
{
// pick(value: bool, const first: bool, const second: bool) -> bool (node), module demo.temporal, line 68
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> pick_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> value_hgl, ::hgraph::Bool first_hgl, ::hgraph::Bool second_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::temporal_hgl::m_::n_::pick_hgl::impl_>(wiring_, value_hgl, first_hgl, second_hgl);
}
}  // namespace w_

namespace n_::chosen_hgl
{
// chosen(value: bool) -> bool (graph), module demo.temporal, line 72
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.temporal::chosen", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] ::hglrt::list<::hgraph::Bool> flags_hgl = ::hglrt::list<::hgraph::Bool>{false};
        const auto argument_00_ = value_hgl;
        const ::hgraph::Bool argument_01_ = ::hglrt::item(flags_hgl, 0);
        const ::hgraph::Bool argument_02_ = [&]() -> ::hgraph::Bool {
            ::hglrt::item(flags_hgl, 0) = true;
            return true;
        }();
        return ::hgl::demo_hgl::temporal_hgl::m_::w_::pick_hgl(wiring_, argument_00_, argument_01_, argument_02_);
    }
};
}  // namespace n_::chosen_hgl
namespace w_
{
// chosen(value: bool) -> bool (graph), module demo.temporal, line 72
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> chosen_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::temporal_hgl::m_::n_::chosen_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::bumped_hgl
{
// bumped(value: i64) -> i64 (node), module demo.temporal, line 81
struct impl_
{
    static constexpr auto name = "demo.temporal::bumped";

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 82 (TIME-3)
        {
            [[maybe_unused]] const ::hgraph::Int next_hgl = [&]() -> ::hgraph::Int {
    [[maybe_unused]] const ::hgraph::Int one_hgl = 1;
    return ::hglrt::add__i64_i64(::hglrt::checked_whole(value_hgl), one_hgl);
}();
            ::hglrt::publish(out_, next_hgl);
            return;
        }
    }
};
}  // namespace n_::bumped_hgl
namespace w_
{
// bumped(value: i64) -> i64 (node), module demo.temporal, line 81
::hgraph::Port<::hgraph::TS<::hgraph::Int>> bumped_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::temporal_hgl::m_::n_::bumped_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::startup_pair_hgl
{
// startup_pair() -> tuple<i64, str> (graph), module demo.temporal, line 130
struct impl_
{
    static ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> compose(::hgraph::Wiring& wiring_, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.temporal::startup_pair", call_site_};
        return body_(wiring_, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> body_(::hgraph::Wiring& wiring_, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hglrt::constant<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>(wiring_, ::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}});
    }
};
}  // namespace n_::startup_pair_hgl
namespace w_
{
// startup_pair() -> tuple<i64, str> (graph), module demo.temporal, line 130
::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> startup_pair_hgl(::hgraph::Wiring& wiring_, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::temporal_hgl::m_::n_::startup_pair_hgl::impl_::compose(wiring_, call_site_);
}
}  // namespace w_

}  // namespace hgl::demo_hgl::temporal_hgl::m_

namespace hgl::demo_hgl::temporal_hgl::m_::t_
{

void adds_one_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, ::std::nullopt, 3}, start_));
        const auto port_01_ = ::hgl::demo_hgl::temporal_hgl::m_::w_::add_one_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{2, ::std::nullopt, 4};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        const auto port_05_ = ::hgl::demo_hgl::temporal_hgl::m_::w_::add_one_hgl(wiring_, input_04_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_05_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        ::hglrt::testing::expect_different(left_06_, right_07_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::hgraph::Float>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Float>> input_08_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_f64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Float>{2.0}, start_));
        const auto port_09_ = ::hgl::demo_hgl::temporal_hgl::m_::w_::scaled_hgl(wiring_, input_08_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_f64_hgl(wiring_, port_09_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::hgraph::Float>{5.0};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
}

void handlers_run_in_order_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Int>{1, ::std::nullopt, 3};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 2, 4};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::temporal_hgl::m_::w_::first_of_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 20, 3};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
}

void sources_and_constants_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_01_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto port_00_ = ::hgl::demo_hgl::temporal_hgl::m_::w_::counted_ticks_hgl(wiring_, ::hglrt::list<::hgraph::Int>{10, 20, 30});
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_00_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_02_ = ::hglrt::testing::Dense<::hgraph::Int>{50, 1, 2, 3};
        ::hglrt::testing::expect_same(left_01_, right_02_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = ::hglrt::testing::evaluate<::std::tuple<::hgraph::Int, ::hgraph::Str>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto port_03_ = ::hgl::demo_hgl::temporal_hgl::m_::w_::startup_pair_hgl(wiring_);
        struct held_04_
        {
            static void eval(::hgraph::In<"result", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::std::tuple<::hgraph::Int, ::hgraph::Str>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::std::tuple<::hgraph::Int, ::hgraph::Str>>(now_, ::std::move(whole_));
            }
        };
        const auto result_05_ = port_03_;
        ::hgraph::wire<held_04_>(wiring_, result_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1tuple_1i64_1_1str_1_1hgl(wiring_, result_05_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_07_ = ::hglrt::testing::Dense<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::hglrt::testing::Cell<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::hglrt::testing::Whole<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}}}};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

void the_clock_is_read_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::DateTime>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Timed<::hgraph::Int>{{{::hglrt::testing::TraceKey{::hgraph::TimeDelta{0}}, 7}, {::hglrt::testing::TraceKey{::hgraph::TimeDelta{2000000}}, 9}}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::temporal_hgl::m_::w_::stamped_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_datetime_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Timed<::hgraph::DateTime>{{{::hglrt::testing::TraceKey{::hgraph::TimeDelta{0}}, ::hgl::core_hgl::m_::earliest_start_hgl()}, {::hglrt::testing::TraceKey{::hgraph::TimeDelta{2000000}}, ::hglrt::add__datetime_duration(::hgl::core_hgl::m_::earliest_start_hgl(), ::hgraph::TimeDelta{2000000})}}};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

void an_outputless_target_runs_hgl()
{
    ::hglrt::testing::statement();
    static_cast<void>(::hglrt::testing::run([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2}, start_));
        ::hgl::demo_hgl::temporal_hgl::m_::w_::noted_hgl(wiring_, input_00_);
    }));
}

void a_run_is_bounded_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hgraph::DateTime opening_hgl = ::hgraph::DateTime{::std::chrono::microseconds{1767605400000000}};
    ::hglrt::testing::statement();
    [[maybe_unused]] const auto seen_hgl = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3}, start_));
        const auto port_01_ = ::hgl::demo_hgl::temporal_hgl::m_::w_::add_one_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    }, ::hglrt::testing::Bounds{.start = opening_hgl, .length = ::hgraph::TimeDelta{2}});
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = seen_hgl;
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{2, 3};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

void any_name_is_written_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{4}, start_));
        const auto port_01_ = ::hgl::demo_hgl::temporal_hgl::m_::w_::compose_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{4};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

void a_held_value_is_as_it_was_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Bool>{true}, start_));
        const auto port_01_ = ::hgl::demo_hgl::temporal_hgl::m_::w_::chosen_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Bool>{false};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2}, start_));
        const auto port_05_ = ::hgl::demo_hgl::temporal_hgl::m_::w_::bumped_hgl(wiring_, input_04_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_05_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{2, 3};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

}  // namespace hgl::demo_hgl::temporal_hgl::m_::t_

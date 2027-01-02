// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-apps.h"
#include "mod-core.h"

namespace hgl::demo_hgl::apps_hgl::m_
{

namespace n_::ticks_hgl
{
// ticks(const values: list<i64>, const every: duration = ...) -> i64 (source), module demo.apps, line 8
struct impl_
{
    static constexpr auto name = "demo.apps::ticks";
    // SOURCE-2: "The first evaluation begins the body".
    static constexpr bool schedule_on_start = true;
    using yielded_type_ = ::hglrt::Yielded<::hgraph::Int>;
    using body_type_ = ::hglrt::generator<yielded_type_>;

    // The body (SOURCE-1), given its configuration by value.
    static body_type_ body_([[maybe_unused]] ::hglrt::list<::hgraph::Int> values_hgl, [[maybe_unused]] ::hgraph::TimeDelta every_hgl)
    {
        for (const ::hgraph::Int& value_hgl : values_hgl)
        {
            {
                yielded_type_ yielded_{every_hgl, value_hgl};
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

    static void start(::hgraph::Scalar<"values", ::hglrt::list<::hgraph::Int>> values_hgl, ::hgraph::Scalar<"every", ::hgraph::TimeDelta> every_hgl, ::hgraph::State<state_type_> state_)
    {
        state_.set(state_type_{});
        state_type_& kept_ = state_.modify();
        kept_.frame_.emplace(body_(values_hgl.value(), every_hgl.value()));
    }

    // SOURCE-3: what is due now is published, and the node asks for
    // a wake at the next target.
    static void eval([[maybe_unused]] ::hgraph::Scalar<"values", ::hglrt::list<::hgraph::Int>> values_hgl, [[maybe_unused]] ::hgraph::Scalar<"every", ::hgraph::TimeDelta> every_hgl, ::hgraph::State<state_type_> state_, ::hgraph::DateTime now_, ::hgraph::NodeScheduler scheduler_, ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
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
}  // namespace hgl::demo_hgl::apps_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::apps_hgl::m_::n_::ticks_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::apps_hgl::m_::n_::ticks_hgl::impl_::state_type_>("hgl:demo.apps::ticks.state");
    }
};

namespace hgl::demo_hgl::apps_hgl::m_
{
namespace w_
{
// ticks(const values: list<i64>, const every: duration = ...) -> i64 (source), module demo.apps, line 8
::hgraph::Port<::hgraph::TS<::hgraph::Int>> ticks_hgl(::hgraph::Wiring& wiring_, const ::hglrt::list<::hgraph::Int>& values_hgl, ::hgraph::TimeDelta every_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::apps_hgl::m_::n_::ticks_hgl::impl_>(wiring_, values_hgl, every_hgl);
}
}  // namespace w_

namespace n_::limited_hgl
{
// limited(value: i64) -> i64 (node), module demo.apps, line 15
struct impl_
{
    static constexpr auto name = "demo.apps::limited";

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_, [[maybe_unused]] ::hgraph::GlobalStateView capability_01_)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{capability_01_};
        // when, line 17 (TIME-3)
        {
            if (::hgl::core_hgl::m_::c_::i_::le_1_1T_1T_1hgl_d115_::of_i64_hgl(::hglrt::checked_whole(value_hgl), ::hglrt::require_result(::hglrt::get_store_result<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"limit"})), ::std::source_location::current())))
            {
                ::hglrt::publish(out_, ::hglrt::checked_whole(value_hgl));
                return;
            }
        }
    }
};
}  // namespace n_::limited_hgl
namespace w_
{
// limited(value: i64) -> i64 (node), module demo.apps, line 15
::hgraph::Port<::hgraph::TS<::hgraph::Int>> limited_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::apps_hgl::m_::n_::limited_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::seeded_hgl
{
// seeded(const limit: i64, const values: list<i64>) -> i64 (graph), module demo.apps, line 24
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Int limit_hgl, [[maybe_unused]] const ::hglrt::list<::hgraph::Int>& values_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.apps::seeded", call_site_};
        return body_(wiring_, limit_hgl, values_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Int limit_hgl, [[maybe_unused]] const ::hglrt::list<::hgraph::Int>& values_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{::hglrt::run_store(wiring_)};
        ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"limit"}), limit_hgl);
        [[maybe_unused]] const ::hgraph::Int seen_hgl = ::hglrt::require_result(::hglrt::get_store_result<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"limit"})), ::std::source_location::current());
        const auto port_00_ = ::hgl::demo_hgl::apps_hgl::m_::w_::ticks_hgl(wiring_, values_hgl, ::hgl::core_hgl::m_::c_::mul_1_1i64_1duration_1hgl_d55_(seen_hgl, ::hgraph::TimeDelta{1000000}));
        return ::hgl::demo_hgl::apps_hgl::m_::w_::limited_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::seeded_hgl
namespace w_
{
// seeded(const limit: i64, const values: list<i64>) -> i64 (graph), module demo.apps, line 24
::hgraph::Port<::hgraph::TS<::hgraph::Int>> seeded_hgl(::hgraph::Wiring& wiring_, ::hgraph::Int limit_hgl, const ::hglrt::list<::hgraph::Int>& values_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::apps_hgl::m_::n_::seeded_hgl::impl_::compose(wiring_, limit_hgl, values_hgl, call_site_);
}
}  // namespace w_

namespace n_::bounded_hgl
{
// bounded(const values: list<i64>) -> i64 (graph), module demo.apps, line 32
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] const ::hglrt::list<::hgraph::Int>& values_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.apps::bounded", call_site_};
        return body_(wiring_, values_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] const ::hglrt::list<::hgraph::Int>& values_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::apps_hgl::m_::w_::ticks_hgl(wiring_, values_hgl, ::hgraph::TimeDelta{1000000});
        return ::hgl::demo_hgl::apps_hgl::m_::w_::limited_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::bounded_hgl
namespace w_
{
// bounded(const values: list<i64>) -> i64 (graph), module demo.apps, line 32
::hgraph::Port<::hgraph::TS<::hgraph::Int>> bounded_hgl(::hgraph::Wiring& wiring_, const ::hglrt::list<::hgraph::Int>& values_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::apps_hgl::m_::n_::bounded_hgl::impl_::compose(wiring_, values_hgl, call_site_);
}
}  // namespace w_

namespace n_::kept_hgl
{
// kept(value: i64) (node), module demo.apps, line 37
struct impl_
{
    static constexpr auto name = "demo.apps::kept";

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::GlobalStateView capability_01_)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{capability_01_};
        // when, line 39 (TIME-3)
        {
            ::hglrt::put_GlobalState_str_V<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"last"}), ::hglrt::checked_whole(value_hgl));
        }
    }
};
}  // namespace n_::kept_hgl
namespace w_
{
// kept(value: i64) (node), module demo.apps, line 37
void kept_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    ::hglrt::shared_node<::hgl::demo_hgl::apps_hgl::m_::n_::kept_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::quiet_hgl
{
// quiet(const values: list<i64>) (graph), module demo.apps, line 43
struct impl_
{
    static void compose(::hgraph::Wiring& wiring_, [[maybe_unused]] const ::hglrt::list<::hgraph::Int>& values_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.apps::quiet", call_site_};
        return body_(wiring_, values_hgl, call_site_);
    }

    [[gnu::noinline]] static void body_(::hgraph::Wiring& wiring_, [[maybe_unused]] const ::hglrt::list<::hgraph::Int>& values_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::apps_hgl::m_::w_::ticks_hgl(wiring_, values_hgl, ::hgraph::TimeDelta{1000000});
        ::hgl::demo_hgl::apps_hgl::m_::w_::kept_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::quiet_hgl
namespace w_
{
// quiet(const values: list<i64>) (graph), module demo.apps, line 43
void quiet_hgl(::hgraph::Wiring& wiring_, const ::hglrt::list<::hgraph::Int>& values_hgl, ::std::source_location call_site_)
{
    ::hgl::demo_hgl::apps_hgl::m_::n_::quiet_hgl::impl_::compose(wiring_, values_hgl, call_site_);
}
}  // namespace w_

}  // namespace hgl::demo_hgl::apps_hgl::m_

// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-window_sources.h"
#include <hglrt/testing.h>
#include "mod-core.h"

namespace hgl::demo_hgl::window_sources_hgl::m_
{

namespace n_::quotes_hgl
{
// quotes() -> rolling_window<Quote, 3> (source), module demo.window_sources, line 11
struct impl_
{
    static constexpr auto name = "demo.window_sources::quotes";
    // SOURCE-2: "The first evaluation begins the body".
    static constexpr bool schedule_on_start = true;
    using yielded_type_ = ::hglrt::Yielded<::hgl::demo_hgl::window_sources_hgl::m_::Quote_hgl>;
    using body_type_ = ::hglrt::generator<yielded_type_>;

    // The body (SOURCE-1), given its configuration by value.
    static body_type_ body_()
    {
        {
            yielded_type_ yielded_{::hgraph::TimeDelta{1000000}, ::hgl::demo_hgl::window_sources_hgl::m_::Quote_hgl{1.0, 2.0}};
            co_yield ::std::move(yielded_);
        }
        {
            yielded_type_ yielded_{::hgraph::TimeDelta{2000000}, ::hgl::demo_hgl::window_sources_hgl::m_::Quote_hgl{2.0, 3.0}};
            co_yield ::std::move(yielded_);
        }
        co_return;
    }

    // The node's state (TIME-6): the body, where it is, and the
    // timing of its yields.
    struct state_type_
    {
        ::hglrt::Source<::hgl::demo_hgl::window_sources_hgl::m_::Quote_hgl> source_{};
        ::std::optional<body_type_> frame_{};
        ::std::optional<body_type_::iterator> at_{};
    };

    static void start(::hgraph::State<state_type_> state_)
    {
        state_.set(state_type_{});
        state_type_& kept_ = state_.modify();
        kept_.frame_.emplace(body_());
    }

    // SOURCE-3: what is due now is published, and the node asks for
    // a wake at the next target.
    static void eval(::hgraph::State<state_type_> state_, ::hgraph::DateTime now_, ::hgraph::NodeScheduler scheduler_, ::hgraph::Out<::hgraph::TSW<::hgl::demo_hgl::window_sources_hgl::m_::Quote_hgl, 3, 3>> out_)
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
            [&out_](::hgl::demo_hgl::window_sources_hgl::m_::Quote_hgl value_) { ::hglrt::publish(out_, value_); });
    }

    // SOURCE-4: the body's frame, and the locals in it, end with the run.
    static void stop(::hgraph::State<state_type_> state_)
    {
        state_type_& kept_ = state_.modify();
        kept_.at_.reset();
        kept_.frame_.reset();
    }
};
}  // namespace n_::quotes_hgl
}  // namespace hgl::demo_hgl::window_sources_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::window_sources_hgl::m_::n_::quotes_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::window_sources_hgl::m_::n_::quotes_hgl::impl_::state_type_>("hgl:demo.window_sources::quotes.state");
    }
};

namespace hgl::demo_hgl::window_sources_hgl::m_
{
namespace w_
{
// quotes() -> rolling_window<Quote, 3> (source), module demo.window_sources, line 11
::hgraph::Port<::hgraph::TSW<::hgl::demo_hgl::window_sources_hgl::m_::Quote_hgl, 3, 3>> quotes_hgl(::hgraph::Wiring& wiring_)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::window_sources_hgl::m_::n_::quotes_hgl::impl_>(wiring_);
}
}  // namespace w_

}  // namespace hgl::demo_hgl::window_sources_hgl::m_

namespace hgl::demo_hgl::window_sources_hgl::m_::t_
{

void window_of_structs_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_01_ = ::hglrt::testing::evaluate<::hglrt::atomic_trace<::hgl::demo_hgl::window_sources_hgl::m_::Quote_hgl>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto port_00_ = ::hgl::demo_hgl::window_sources_hgl::m_::w_::quotes_hgl(wiring_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1rolling_1window_1demo_1window_1sources_1_1Quote_1_13_1_1hgl(wiring_, port_00_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_02_ = ::hglrt::testing::Dense<::hgl::demo_hgl::window_sources_hgl::m_::Quote_hgl>{::hglrt::testing::Cell<::hgl::demo_hgl::window_sources_hgl::m_::Quote_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::window_sources_hgl::m_::Quote_hgl>{::hgl::demo_hgl::window_sources_hgl::m_::Quote_hgl{1.0, 2.0}}}, ::hglrt::testing::Cell<::hgl::demo_hgl::window_sources_hgl::m_::Quote_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::window_sources_hgl::m_::Quote_hgl>{::hgl::demo_hgl::window_sources_hgl::m_::Quote_hgl{2.0, 3.0}}}};
        ::hglrt::testing::expect_same(left_01_, right_02_);
    }();
}

}  // namespace hgl::demo_hgl::window_sources_hgl::m_::t_

// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-generic_sources.h"
#include <hglrt/testing.h>
#include "mod-core.h"

namespace hgl::demo_hgl::generic_sources_hgl::m_
{

namespace n_::i_::win_hgl::of_1demo_1generic_1sources_1_1Quote_1hgl
{
// win(const first: Quote, const second: Quote) -> rolling_window<Quote, 3> (source), the instance `demo_generic_sources__Quote`, module demo.generic_sources, line 12
struct impl_
{
    static constexpr auto name = "demo.generic_sources::win[demo_generic_sources__Quote]";
    // SOURCE-2: "The first evaluation begins the body".
    static constexpr bool schedule_on_start = true;
    using yielded_type_ = ::hglrt::Yielded<::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl>;
    using body_type_ = ::hglrt::generator<yielded_type_>;

    // The body (SOURCE-1), given its configuration by value.
    static body_type_ body_([[maybe_unused]] ::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl first_hgl, [[maybe_unused]] ::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl second_hgl)
    {
        {
            yielded_type_ yielded_{::hgraph::TimeDelta{1000000}, first_hgl};
            co_yield ::std::move(yielded_);
        }
        {
            yielded_type_ yielded_{::hgraph::TimeDelta{2000000}, second_hgl};
            co_yield ::std::move(yielded_);
        }
        co_return;
    }

    // The node's state (TIME-6): the body, where it is, and the
    // timing of its yields.
    struct state_type_
    {
        ::hglrt::Source<::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl> source_{};
        ::std::optional<body_type_> frame_{};
        ::std::optional<body_type_::iterator> at_{};
    };

    static void start(::hgraph::Scalar<"first", ::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl> first_hgl, ::hgraph::Scalar<"second", ::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl> second_hgl, ::hgraph::State<state_type_> state_)
    {
        state_.set(state_type_{});
        state_type_& kept_ = state_.modify();
        kept_.frame_.emplace(body_(first_hgl.value(), second_hgl.value()));
    }

    // SOURCE-3: what is due now is published, and the node asks for
    // a wake at the next target.
    static void eval([[maybe_unused]] ::hgraph::Scalar<"first", ::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl> first_hgl, [[maybe_unused]] ::hgraph::Scalar<"second", ::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl> second_hgl, ::hgraph::State<state_type_> state_, ::hgraph::DateTime now_, ::hgraph::NodeScheduler scheduler_, ::hgraph::Out<::hgraph::TSW<::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl, 3, 3>> out_)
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
            [&out_](::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl value_) { ::hglrt::publish(out_, value_); });
    }

    // SOURCE-4: the body's frame, and the locals in it, end with the run.
    static void stop(::hgraph::State<state_type_> state_)
    {
        state_type_& kept_ = state_.modify();
        kept_.at_.reset();
        kept_.frame_.reset();
    }
};
}  // namespace n_::i_::win_hgl::of_1demo_1generic_1sources_1_1Quote_1hgl
}  // namespace hgl::demo_hgl::generic_sources_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::generic_sources_hgl::m_::n_::i_::win_hgl::of_1demo_1generic_1sources_1_1Quote_1hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::generic_sources_hgl::m_::n_::i_::win_hgl::of_1demo_1generic_1sources_1_1Quote_1hgl::impl_::state_type_>("hgl:demo.generic_sources::win[demo_generic_sources__Quote].state");
    }
};

namespace hgl::demo_hgl::generic_sources_hgl::m_
{
namespace w_::i_::win_hgl
{
// win(const first: Quote, const second: Quote) -> rolling_window<Quote, 3> (source), the instance `demo_generic_sources__Quote`, module demo.generic_sources, line 12
::hgraph::Port<::hgraph::TSW<::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl, 3, 3>> of_1demo_1generic_1sources_1_1Quote_1hgl(::hgraph::Wiring& wiring_, ::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl first_hgl, ::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl second_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::generic_sources_hgl::m_::n_::i_::win_hgl::of_1demo_1generic_1sources_1_1Quote_1hgl::impl_>(wiring_, first_hgl, second_hgl);
}
}  // namespace w_::i_::win_hgl

namespace n_::i_::mix_hgl::of_i64_hgl
{
// mix(const whole: i64, const change: i64) -> i64? (source), the instance `i64`, module demo.generic_sources, line 17
struct impl_
{
    static constexpr auto name = "demo.generic_sources::mix[i64]";
    // SOURCE-2: "The first evaluation begins the body".
    static constexpr bool schedule_on_start = true;
    using yielded_type_ = ::hglrt::Yielded<::std::optional<::hgraph::Int>>;
    using body_type_ = ::hglrt::generator<yielded_type_>;

    // The body (SOURCE-1), given its configuration by value.
    static body_type_ body_([[maybe_unused]] ::hgraph::Int whole_hgl, [[maybe_unused]] ::hgraph::Int change_hgl)
    {
        {
            yielded_type_ yielded_{::hgraph::TimeDelta{1000000}, whole_hgl};
            co_yield ::std::move(yielded_);
        }
        {
            yielded_type_ yielded_{::hgraph::TimeDelta{2000000}, change_hgl};
            co_yield ::std::move(yielded_);
        }
        co_return;
    }

    // The node's state (TIME-6): the body, where it is, and the
    // timing of its yields.
    struct state_type_
    {
        ::hglrt::Source<::std::optional<::hgraph::Int>> source_{};
        ::std::optional<body_type_> frame_{};
        ::std::optional<body_type_::iterator> at_{};
    };

    static void start(::hgraph::Scalar<"whole", ::hgraph::Int> whole_hgl, ::hgraph::Scalar<"change", ::hgraph::Int> change_hgl, ::hgraph::State<state_type_> state_)
    {
        state_.set(state_type_{});
        state_type_& kept_ = state_.modify();
        kept_.frame_.emplace(body_(whole_hgl.value(), change_hgl.value()));
    }

    // SOURCE-3: what is due now is published, and the node asks for
    // a wake at the next target.
    static void eval([[maybe_unused]] ::hgraph::Scalar<"whole", ::hgraph::Int> whole_hgl, [[maybe_unused]] ::hgraph::Scalar<"change", ::hgraph::Int> change_hgl, ::hgraph::State<state_type_> state_, ::hgraph::DateTime now_, ::hgraph::NodeScheduler scheduler_, ::hgraph::Out<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> out_)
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
            [&out_](::std::optional<::hgraph::Int> value_) { ::hglrt::publish(out_, value_); });
    }

    // SOURCE-4: the body's frame, and the locals in it, end with the run.
    static void stop(::hgraph::State<state_type_> state_)
    {
        state_type_& kept_ = state_.modify();
        kept_.at_.reset();
        kept_.frame_.reset();
    }
};
}  // namespace n_::i_::mix_hgl::of_i64_hgl
}  // namespace hgl::demo_hgl::generic_sources_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::generic_sources_hgl::m_::n_::i_::mix_hgl::of_i64_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::generic_sources_hgl::m_::n_::i_::mix_hgl::of_i64_hgl::impl_::state_type_>("hgl:demo.generic_sources::mix[i64].state");
    }
};

namespace hgl::demo_hgl::generic_sources_hgl::m_
{
namespace w_::i_::mix_hgl
{
// mix(const whole: i64, const change: i64) -> i64? (source), the instance `i64`, module demo.generic_sources, line 17
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> of_i64_hgl(::hgraph::Wiring& wiring_, ::hgraph::Int whole_hgl, ::hgraph::Int change_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::generic_sources_hgl::m_::n_::i_::mix_hgl::of_i64_hgl::impl_>(wiring_, whole_hgl, change_hgl);
}
}  // namespace w_::i_::mix_hgl

}  // namespace hgl::demo_hgl::generic_sources_hgl::m_

namespace hgl::demo_hgl::generic_sources_hgl::m_::t_
{

void generic_sources_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_05_ = ::hglrt::testing::evaluate<::hglrt::atomic_trace<::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl argument_00_ = ::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl{1.0, 2.0};
        const ::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl argument_01_ = ::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl{2.0, 3.0};
        const ::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl argument_02_ = argument_00_;
        const ::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl argument_03_ = argument_01_;
        const auto port_04_ = ::hgl::demo_hgl::generic_sources_hgl::m_::w_::i_::win_hgl::of_1demo_1generic_1sources_1_1Quote_1hgl(wiring_, argument_02_, argument_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1rolling_1window_1demo_1generic_1sources_1_1Quote_1_13_1_1hgl(wiring_, port_04_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_06_ = ::hglrt::testing::Dense<::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl>{::hglrt::testing::Cell<::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl>{::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl{1.0, 2.0}}}, ::hglrt::testing::Cell<::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl>{::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl{2.0, 3.0}}}};
        ::hglrt::testing::expect_same(left_05_, right_06_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::std::optional<::hgraph::Int>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto port_07_ = ::hgl::demo_hgl::generic_sources_hgl::m_::w_::i_::mix_hgl::of_i64_hgl(wiring_, 1, 2);
        struct held_08_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::std::optional<::hgraph::Int>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::std::optional<::hgraph::Int>>(now_, ::std::move(whole_));
            }
        };
        const auto result_09_ = port_07_;
        ::hgraph::wire<held_08_>(wiring_, result_09_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1i64_1_1hgl(wiring_, result_09_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::std::optional<::hgraph::Int>>{::std::optional<::hgraph::Int>{1}, ::std::optional<::hgraph::Int>{2}};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
}

}  // namespace hgl::demo_hgl::generic_sources_hgl::m_::t_

// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-store.h"

namespace hgl::demo_hgl::store_hgl::m_
{

namespace n_::quoted_hgl
{
// quoted(value: i64) -> i64 (node), module demo.store, line 14
struct impl_
{
    static constexpr auto name = "demo.store::quoted";

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_, [[maybe_unused]] ::hgraph::GlobalStateView capability_01_)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{capability_01_};
        // when, line 16 (TIME-3)
        {
            [&] { const ::hglrt::GlobalState& argument_00_ = global_state_hgl; const ::hgraph::Str argument_01_ = ::hgraph::Str{"quote"}; const ::hgl::demo_hgl::store_hgl::m_::Quote_hgl argument_02_ = ::hgl::demo_hgl::store_hgl::m_::Quote_hgl{::hglrt::checked_whole(value_hgl), ::hglrt::add__i64_i64(::hglrt::checked_whole(value_hgl), 1)}; return ::hglrt::put_GlobalState_str_V<::hgl::demo_hgl::store_hgl::m_::Quote_hgl>(argument_00_, ::hglrt::checked_store_key(argument_01_), argument_02_); }();
            ::hglrt::publish(out_, (::hglrt::require_result(::hglrt::get_store_result<::hgl::demo_hgl::store_hgl::m_::Quote_hgl>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"quote"})), ::std::source_location::current())).ask_hgl);
            return;
        }
    }
};
}  // namespace n_::quoted_hgl
namespace w_
{
// quoted(value: i64) -> i64 (node), module demo.store, line 14
::hgraph::Port<::hgraph::TS<::hgraph::Int>> quoted_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::store_hgl::m_::n_::quoted_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::paired_hgl
{
// paired(value: i64) -> i64 (node), module demo.store, line 23
struct impl_
{
    static constexpr auto name = "demo.store::paired";

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_, [[maybe_unused]] ::hgraph::GlobalStateView capability_01_)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{capability_01_};
        // when, line 25 (TIME-3)
        {
            ::hglrt::put_GlobalState_str_V<::std::tuple<::hgraph::Int, ::hgraph::Str>>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"pair"}), ::std::tuple<::hgraph::Int, ::hgraph::Str>{::hglrt::checked_whole(value_hgl), ::hgraph::Str{"x"}});
            ::hglrt::publish(out_, ::hglrt::tuple_position<0>(::hglrt::require_result(::hglrt::get_store_result<::std::tuple<::hgraph::Int, ::hgraph::Str>>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"pair"})), ::std::source_location::current())));
            return;
        }
    }
};
}  // namespace n_::paired_hgl
namespace w_
{
// paired(value: i64) -> i64 (node), module demo.store, line 23
::hgraph::Port<::hgraph::TS<::hgraph::Int>> paired_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::store_hgl::m_::n_::paired_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::booked_hgl
{
// booked(value: i64) -> i64 (node), module demo.store, line 31
struct impl_
{
    static constexpr auto name = "demo.store::booked";

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_, [[maybe_unused]] ::hgraph::GlobalStateView capability_01_)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{capability_01_};
        // when, line 33 (TIME-3)
        {
            [[maybe_unused]] const ::hglrt::dict<::hgraph::Str, ::hgraph::Int> given_hgl = ::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"a"}, ::hglrt::checked_whole(value_hgl)}});
            ::hglrt::put_GlobalState_str_V<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"book"}), given_hgl);
            [[maybe_unused]] const ::hglrt::dict<::hgraph::Str, ::hgraph::Int> book_hgl = ::hglrt::require_result(::hglrt::get_store_result<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"book"})), ::std::source_location::current());
            [[maybe_unused]] const ::std::optional<::hgraph::Int> found_hgl = ::hglrt::result_or_null(::hglrt::get_dict_result<::hgraph::Str, ::hgraph::Int>(book_hgl, ::hgraph::Str{"a"}));
            if ((!found_hgl.has_value()))
            {
                ::hglrt::publish(out_, ::hglrt::neg__i64(1));
                return;
            }
            ::hglrt::publish(out_, (*found_hgl));
            return;
        }
    }
};
}  // namespace n_::booked_hgl
namespace w_
{
// booked(value: i64) -> i64 (node), module demo.store, line 31
::hgraph::Port<::hgraph::TS<::hgraph::Int>> booked_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::store_hgl::m_::n_::booked_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::counted_members_hgl
{
// counted_members(value: i64) -> i64 (node), module demo.store, line 43
struct impl_
{
    static constexpr auto name = "demo.store::counted_members";

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_, [[maybe_unused]] ::hgraph::GlobalStateView capability_01_)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{capability_01_};
        // when, line 45 (TIME-3)
        {
            [[maybe_unused]] const ::hglrt::set<::hgraph::Int> members_hgl = ::hglrt::set<::hgraph::Int>{::hglrt::checked_whole(value_hgl), ::hglrt::add__i64_i64(::hglrt::checked_whole(value_hgl), 1)};
            ::hglrt::put_GlobalState_str_V<::hglrt::set<::hgraph::Int>>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"members"}), members_hgl);
            [[maybe_unused]] ::hgraph::Int n_hgl = 0;
            const ::hglrt::set<::hgraph::Int> items_00_ = ::hglrt::require_result(::hglrt::get_store_result<::hglrt::set<::hgraph::Int>>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"members"})), ::std::source_location::current());
            for ([[maybe_unused]] const ::hgraph::Int& member_hgl : items_00_)
            {
                n_hgl = ::hglrt::add__i64_i64(n_hgl, member_hgl);
            }
            ::hglrt::publish(out_, n_hgl);
            return;
        }
    }
};
}  // namespace n_::counted_members_hgl
namespace w_
{
// counted_members(value: i64) -> i64 (node), module demo.store, line 43
::hgraph::Port<::hgraph::TS<::hgraph::Int>> counted_members_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::store_hgl::m_::n_::counted_members_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::changed_hgl
{
// changed(value: i64) -> i64 (node), module demo.store, line 54
struct impl_
{
    static constexpr auto name = "demo.store::changed";

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_, [[maybe_unused]] ::hgraph::GlobalStateView capability_01_)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{capability_01_};
        // when, line 56 (TIME-3)
        {
            [&] { const ::hglrt::GlobalState& argument_00_ = global_state_hgl; const ::hgraph::Str argument_01_ = ::hgraph::Str{"change"}; const ::hglrt::set_delta<::hgraph::Int> argument_02_ = ::hglrt::set_delta<::hgraph::Int>{::hglrt::set<::hgraph::Int>{::hglrt::checked_whole(value_hgl)}, ::hglrt::set<::hgraph::Int>{}}; return ::hglrt::put_GlobalState_str_V<::hglrt::set_delta<::hgraph::Int>>(argument_00_, ::hglrt::checked_store_key(argument_01_), argument_02_); }();
            [[maybe_unused]] ::hgraph::Int n_hgl = 0;
            const ::hglrt::set<::hgraph::Int> items_03_ = (::hglrt::require_result(::hglrt::get_store_result<::hglrt::set_delta<::hgraph::Int>>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"change"})), ::std::source_location::current())).added;
            for ([[maybe_unused]] const ::hgraph::Int& member_hgl : items_03_)
            {
                n_hgl = ::hglrt::add__i64_i64(n_hgl, member_hgl);
            }
            ::hglrt::publish(out_, n_hgl);
            return;
        }
    }
};
}  // namespace n_::changed_hgl
namespace w_
{
// changed(value: i64) -> i64 (node), module demo.store, line 54
::hgraph::Port<::hgraph::TS<::hgraph::Int>> changed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::store_hgl::m_::n_::changed_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::bid_plus_hgl
{
// bid_plus(x: i64, const extra: i64) -> i64 (node), module demo.store, line 65
struct impl_
{
    static constexpr auto name = "demo.store::bid_plus";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Scalar<"extra", ::hgraph::Int> extra_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 66 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(x_hgl), extra_hgl.value()));
            return;
        }
    }
};
}  // namespace n_::bid_plus_hgl
namespace w_
{
// bid_plus(x: i64, const extra: i64) -> i64 (node), module demo.store, line 65
::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_plus_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::hgraph::Int extra_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::store_hgl::m_::n_::bid_plus_hgl::impl_>(wiring_, x_hgl, extra_hgl);
}
}  // namespace w_

namespace n_::seeded_hgl
{
// seeded(x: i64) -> i64 (graph), module demo.store, line 69
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store::seeded", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{::hglrt::run_store(wiring_)};
        [&] { const ::hglrt::GlobalState& argument_00_ = global_state_hgl; const ::hgraph::Str argument_01_ = ::hgraph::Str{"q"}; const ::hgl::demo_hgl::store_hgl::m_::Quote_hgl argument_02_ = ::hgl::demo_hgl::store_hgl::m_::Quote_hgl{5, 6}; return ::hglrt::put_GlobalState_str_V<::hgl::demo_hgl::store_hgl::m_::Quote_hgl>(argument_00_, ::hglrt::checked_store_key(argument_01_), argument_02_); }();
        [[maybe_unused]] const ::hgl::demo_hgl::store_hgl::m_::Quote_hgl q_hgl = ::hglrt::require_result(::hglrt::get_store_result<::hgl::demo_hgl::store_hgl::m_::Quote_hgl>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"q"})), ::std::source_location::current());
        return ::hgl::demo_hgl::store_hgl::m_::w_::bid_plus_hgl(wiring_, x_hgl, (q_hgl).bid_hgl);
    }
};
}  // namespace n_::seeded_hgl
namespace w_
{
// seeded(x: i64) -> i64 (graph), module demo.store, line 69
::hgraph::Port<::hgraph::TS<::hgraph::Int>> seeded_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::m_::n_::seeded_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

namespace n_::read_at_build_hgl
{
// read_at_build(const values: list<i64>) -> i64 (graph), module demo.store, line 78
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] const ::hglrt::list<::hgraph::Int>& values_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store::read_at_build", call_site_};
        return body_(wiring_, values_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] const ::hglrt::list<::hgraph::Int>& values_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{::hglrt::run_store(wiring_)};
        [[maybe_unused]] const ::hgraph::Int by_hgl = ::hglrt::require_result(::hglrt::get_store_result<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"by"})), ::std::source_location::current());
        const auto port_00_ = ::hgl::demo_hgl::store_hgl::m_::w_::ticks_hgl(wiring_, values_hgl);
        return ::hgl::demo_hgl::store_hgl::m_::w_::bid_plus_hgl(wiring_, port_00_, by_hgl);
    }
};
}  // namespace n_::read_at_build_hgl
namespace w_
{
// read_at_build(const values: list<i64>) -> i64 (graph), module demo.store, line 78
::hgraph::Port<::hgraph::TS<::hgraph::Int>> read_at_build_hgl(::hgraph::Wiring& wiring_, const ::hglrt::list<::hgraph::Int>& values_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::m_::n_::read_at_build_hgl::impl_::compose(wiring_, values_hgl, call_site_);
}
}  // namespace w_

namespace n_::ticks_hgl
{
// ticks(const values: list<i64>) -> i64 (source), module demo.store, line 85
struct impl_
{
    static constexpr auto name = "demo.store::ticks";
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
                yielded_type_ yielded_{::hgraph::TimeDelta{1000000}, value_hgl};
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
}  // namespace hgl::demo_hgl::store_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::store_hgl::m_::n_::ticks_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::store_hgl::m_::n_::ticks_hgl::impl_::state_type_>("hgl:demo.store::ticks.state");
    }
};

namespace hgl::demo_hgl::store_hgl::m_
{
namespace w_
{
// ticks(const values: list<i64>) -> i64 (source), module demo.store, line 85
::hgraph::Port<::hgraph::TS<::hgraph::Int>> ticks_hgl(::hgraph::Wiring& wiring_, const ::hglrt::list<::hgraph::Int>& values_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::store_hgl::m_::n_::ticks_hgl::impl_>(wiring_, values_hgl);
}
}  // namespace w_

namespace n_::based_hgl
{
// based(value: i64) -> Quote (node), module demo.store, line 91
struct impl_
{
    static constexpr auto name = "demo.store::based";

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::NativeTSB<::hgl::demo_hgl::store_hgl::m_::Quote_hgl>> out_, [[maybe_unused]] ::hgraph::GlobalStateView capability_01_)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{capability_01_};
        // when, line 93 (TIME-3)
        {
            [[maybe_unused]] const ::hgl::demo_hgl::store_hgl::m_::Quote_hgl q_hgl = ::hglrt::require_result(::hglrt::get_store_result<::hgl::demo_hgl::store_hgl::m_::Quote_hgl>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"base"})), ::std::source_location::current());
            ::hglrt::publish(out_, [&]() -> ::hgl::demo_hgl::store_hgl::m_::Quote_hgl { const ::hgraph::Int field_00_ = ::hglrt::add__i64_i64((q_hgl).bid_hgl, ::hglrt::checked_whole(value_hgl)); const ::hgraph::Int field_01_ = ::hglrt::add__i64_i64((q_hgl).ask_hgl, ::hglrt::checked_whole(value_hgl)); return ::hgl::demo_hgl::store_hgl::m_::Quote_hgl{field_00_, field_01_}; }());
            return;
        }
    }
};
}  // namespace n_::based_hgl
namespace w_
{
// based(value: i64) -> Quote (node), module demo.store, line 91
::hgraph::Port<::hgraph::NativeTSB<::hgl::demo_hgl::store_hgl::m_::Quote_hgl>> based_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::store_hgl::m_::n_::based_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::quotes_hgl
{
// quotes(const values: list<i64>) -> Quote (graph), module demo.store, line 99
struct impl_
{
    static ::hgraph::Port<::hgraph::NativeTSB<::hgl::demo_hgl::store_hgl::m_::Quote_hgl>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] const ::hglrt::list<::hgraph::Int>& values_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.store::quotes", call_site_};
        return body_(wiring_, values_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::NativeTSB<::hgl::demo_hgl::store_hgl::m_::Quote_hgl>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] const ::hglrt::list<::hgraph::Int>& values_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::store_hgl::m_::w_::ticks_hgl(wiring_, values_hgl);
        return ::hgl::demo_hgl::store_hgl::m_::w_::based_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::quotes_hgl
namespace w_
{
// quotes(const values: list<i64>) -> Quote (graph), module demo.store, line 99
::hgraph::Port<::hgraph::NativeTSB<::hgl::demo_hgl::store_hgl::m_::Quote_hgl>> quotes_hgl(::hgraph::Wiring& wiring_, const ::hglrt::list<::hgraph::Int>& values_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::store_hgl::m_::n_::quotes_hgl::impl_::compose(wiring_, values_hgl, call_site_);
}
}  // namespace w_

}  // namespace hgl::demo_hgl::store_hgl::m_

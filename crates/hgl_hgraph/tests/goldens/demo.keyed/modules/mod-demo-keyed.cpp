// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-keyed.h"
#include <hglrt/testing.h>
#include "mod-core.h"

namespace hgl::demo_hgl::keyed_hgl::m_
{

namespace n_::write_members_hgl
{
// write_members(step: i64) -> set<i64> (node), module demo.keyed, line 12
struct impl_
{
    static constexpr auto name = "demo.keyed::write_members";

    static void eval([[maybe_unused]] ::hgraph::In<"step", ::hgraph::TS<::hgraph::Int>> step_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSS<::hgraph::Int>> out_)
    {
        // TIME-7, END-4: a write that would make `out` valid again fails.
        ::hglrt::Invalidation invalidated_;
        ::hglrt::KeyedEvaluation<decltype(out_)> keyed_evaluation_{out_};
        keyed_evaluation_.run([&](auto& out_) {
            // when, line 14 (TIME-3)
            {
                if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(step_hgl), 0, 0.0, 0.0))
                {
                    ::hglrt::publish(out_, invalidated_.admit(out_, ::hglrt::set_delta<::hgraph::Int>{::hglrt::set<::hgraph::Int>{}, ::hglrt::set<::hgraph::Int>{}}));
                    return;
                }
                if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(step_hgl), 1, 0.0, 0.0))
                {
                    ::hglrt::publish(out_, invalidated_.admit(out_, ::hglrt::set<::hgraph::Int>{1}));
                    return;
                }
                if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(step_hgl), 2, 0.0, 0.0))
                {
                    ::hglrt::publish(out_, invalidated_.admit(out_, ::hglrt::set<::hgraph::Int>{1, 2}));
                    return;
                }
                if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(step_hgl), 3, 0.0, 0.0))
                {
                    ::hglrt::publish(out_, invalidated_.admit(out_, ::hglrt::set_delta<::hgraph::Int>{::hglrt::set<::hgraph::Int>{}, ::hglrt::set<::hgraph::Int>{9}}));
                    return;
                }
                if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(step_hgl), 5, 0.0, 0.0))
                {
                    ::hglrt::publish(out_, invalidated_.admit(out_, ::hglrt::set_delta<::hgraph::Int>{::hglrt::set<::hgraph::Int>{2, 3}, ::hglrt::set<::hgraph::Int>{}}));
                    ::hglrt::publish(out_, invalidated_.admit(out_, ::hglrt::set_delta<::hgraph::Int>{::hglrt::set<::hgraph::Int>{}, ::hglrt::set<::hgraph::Int>{1, 2}}));
                    return;
                }
                (invalidated_.mark(), ::hglrt::fn_invalidate(out_));
            }
        });
    }
};
}  // namespace n_::write_members_hgl
namespace w_
{
// write_members(step: i64) -> set<i64> (node), module demo.keyed, line 12
::hgraph::Port<::hgraph::TSS<::hgraph::Int>> write_members_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::keyed_hgl::m_::n_::write_members_hgl::impl_>(wiring_, step_hgl);
}
}  // namespace w_

namespace n_::members_valid_hgl
{
// members_valid(members: set<i64>) -> bool (node), module demo.keyed, line 28
struct impl_
{
    static constexpr auto name = "demo.keyed::members_valid";

    // The node's `state` and `cache` (TIME-6).
    struct state_type_
    {
        // The cycle the node started in (CTRL-2).
        ::hgraph::DateTime start_time_{};
        // TIME-3, END-4: what is kept of each input as an evaluation ends.
        ::hglrt::InputRecord input_valid_0_{};
    };

    static void start([[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::DateTime start_now_)
    {
        state_.set(state_type_{});
        state_.modify().start_time_ = start_now_;
    }

    static void eval([[maybe_unused]] ::hgraph::In<"members", ::hgraph::TSS<::hgraph::Int>, ::hgraph::InputValidity::Unchecked> members_hgl, [[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        [[maybe_unused]] const ::hglrt::LossWatch input_loss_0_{members_hgl, state_.modify().input_valid_0_, state_.ref().start_time_};
        if (!((::hglrt::fn_is_active(members_hgl) && ::hglrt::ticked(members_hgl, input_loss_0_)))) return;
        // when, line 29 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::fn_valid(members_hgl));
            return;
        }
    }
};
}  // namespace n_::members_valid_hgl
}  // namespace hgl::demo_hgl::keyed_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::keyed_hgl::m_::n_::members_valid_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::keyed_hgl::m_::n_::members_valid_hgl::impl_::state_type_>("hgl:demo.keyed::members_valid.state");
    }
};

namespace hgl::demo_hgl::keyed_hgl::m_
{
namespace w_
{
// members_valid(members: set<i64>) -> bool (node), module demo.keyed, line 28
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> members_valid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSS<::hgraph::Int>> members_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::keyed_hgl::m_::n_::members_valid_hgl::impl_>(wiring_, members_hgl);
}
}  // namespace w_

namespace n_::member_wakes_hgl
{
// member_wakes(step: i64) -> bool (graph), module demo.keyed, line 32
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.keyed::member_wakes", call_site_};
        return body_(wiring_, step_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::write_members_hgl(wiring_, step_hgl);
        return ::hgl::demo_hgl::keyed_hgl::m_::w_::members_valid_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::member_wakes_hgl
namespace w_
{
// member_wakes(step: i64) -> bool (graph), module demo.keyed, line 32
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> member_wakes_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::keyed_hgl::m_::n_::member_wakes_hgl::impl_::compose(wiring_, step_hgl, call_site_);
}
}  // namespace w_

namespace n_::read_delta_hgl
{
// read_delta(members: set<i64>) -> set<i64> (node), module demo.keyed, line 34
struct impl_
{
    static constexpr auto name = "demo.keyed::read_delta";

    static void eval([[maybe_unused]] ::hgraph::In<"members", ::hgraph::TSS<::hgraph::Int>> members_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSS<::hgraph::Int>> out_)
    {
        // when, line 35 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::fn_delta_value(members_hgl));
            return;
        }
    }
};
}  // namespace n_::read_delta_hgl
namespace w_
{
// read_delta(members: set<i64>) -> set<i64> (node), module demo.keyed, line 34
::hgraph::Port<::hgraph::TSS<::hgraph::Int>> read_delta_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSS<::hgraph::Int>> members_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::keyed_hgl::m_::n_::read_delta_hgl::impl_>(wiring_, members_hgl);
}
}  // namespace w_

namespace n_::member_changes_hgl
{
// member_changes(step: i64) -> set<i64> (graph), module demo.keyed, line 38
struct impl_
{
    static ::hgraph::Port<::hgraph::TSS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.keyed::member_changes", call_site_};
        return body_(wiring_, step_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TSS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::write_members_hgl(wiring_, step_hgl);
        return ::hgl::demo_hgl::keyed_hgl::m_::w_::read_delta_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::member_changes_hgl
namespace w_
{
// member_changes(step: i64) -> set<i64> (graph), module demo.keyed, line 38
::hgraph::Port<::hgraph::TSS<::hgraph::Int>> member_changes_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::keyed_hgl::m_::n_::member_changes_hgl::impl_::compose(wiring_, step_hgl, call_site_);
}
}  // namespace w_

// sum_members(members: set<i64>) -> i64 (`const fn`), module demo.keyed, line 40
::hgraph::Int sum_members_hgl([[maybe_unused]] const ::hglrt::set<::hgraph::Int>& members_hgl)
{
    [[maybe_unused]] ::hgraph::Int total_hgl = 0;
    for ([[maybe_unused]] const ::hgraph::Int& member_hgl : members_hgl)
    {
        total_hgl = ::hglrt::add__i64_i64(total_hgl, member_hgl);
    }
    return total_hgl;
}

namespace n_::total_of_members_hgl
{
// total_of_members(step: i64) -> i64 (graph), module demo.keyed, line 46
struct impl_
{
    // The call of `sum_members` on line 46, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.keyed:sum_members";
        static void eval([[maybe_unused]] ::hgraph::In<"members", ::hgraph::TSS<::hgraph::Int>> members_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hgl::demo_hgl::keyed_hgl::m_::sum_members_hgl(::hglrt::checked_whole(members_hgl)));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.keyed::total_of_members", call_site_};
        return body_(wiring_, step_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::write_members_hgl(wiring_, step_hgl);
        return ::hglrt::shared_node<lifted_01_>(wiring_, port_00_);
    }
};
}  // namespace n_::total_of_members_hgl
namespace w_
{
// total_of_members(step: i64) -> i64 (graph), module demo.keyed, line 46
::hgraph::Port<::hgraph::TS<::hgraph::Int>> total_of_members_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::keyed_hgl::m_::n_::total_of_members_hgl::impl_::compose(wiring_, step_hgl, call_site_);
}
}  // namespace w_

namespace n_::relay_members_hgl
{
// relay_members(members: set<i64>) -> set<i64> (node), module demo.keyed, line 64
struct impl_
{
    static constexpr auto name = "demo.keyed::relay_members";

    static void eval([[maybe_unused]] ::hgraph::In<"members", ::hgraph::TSS<::hgraph::Int>> members_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSS<::hgraph::Int>> out_)
    {
        // when, line 65 (TIME-3)
        {
            ::hglrt::pass_on(out_, members_hgl, ::std::source_location::current());
            return;
        }
    }
};
}  // namespace n_::relay_members_hgl
namespace w_
{
// relay_members(members: set<i64>) -> set<i64> (node), module demo.keyed, line 64
::hgraph::Port<::hgraph::TSS<::hgraph::Int>> relay_members_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSS<::hgraph::Int>> members_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::keyed_hgl::m_::n_::relay_members_hgl::impl_>(wiring_, members_hgl);
}
}  // namespace w_

namespace n_::relay_texts_hgl
{
// relay_texts(values: set<str>) -> set<str> (node), module demo.keyed, line 79
struct impl_
{
    static constexpr auto name = "demo.keyed::relay_texts";

    static void eval([[maybe_unused]] ::hgraph::In<"values", ::hgraph::TSS<::hgraph::Str>> values_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSS<::hgraph::Str>> out_)
    {
        // when, line 80 (TIME-3)
        {
            ::hglrt::pass_on(out_, values_hgl, ::std::source_location::current());
            return;
        }
    }
};
}  // namespace n_::relay_texts_hgl
namespace w_
{
// relay_texts(values: set<str>) -> set<str> (node), module demo.keyed, line 79
::hgraph::Port<::hgraph::TSS<::hgraph::Str>> relay_texts_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSS<::hgraph::Str>> values_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::keyed_hgl::m_::n_::relay_texts_hgl::impl_>(wiring_, values_hgl);
}
}  // namespace w_

namespace n_::write_book_hgl
{
// write_book(step: i64) -> dict<str, i64> (node), module demo.keyed, line 90
struct impl_
{
    static constexpr auto name = "demo.keyed::write_book";

    static void eval([[maybe_unused]] ::hgraph::In<"step", ::hgraph::TS<::hgraph::Int>> step_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> out_)
    {
        // TIME-7, END-4: a write that would make `out` valid again fails.
        ::hglrt::Invalidation invalidated_;
        // when, line 92 (TIME-3)
        {
            if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(step_hgl), 0, 0.0, 0.0))
            {
                ::hglrt::publish(out_, invalidated_.admit(out_, ::hglrt::dict_delta<::hgraph::Str, ::hgraph::Int>{::hglrt::dict<::hgraph::Str, ::hgraph::Int>{}, ::hglrt::set<::hgraph::Str>{}}));
                return;
            }
            if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(step_hgl), 1, 0.0, 0.0))
            {
                ::hglrt::publish(out_, invalidated_.admit(out_, ::hglrt::dict_delta<::hgraph::Str, ::hgraph::Int>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"A"}, 7}}), ::hglrt::set<::hgraph::Str>{}}));
                return;
            }
            if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(step_hgl), 2, 0.0, 0.0))
            {
                ::hglrt::publish(out_, invalidated_.admit(out_, ::hglrt::dict_delta<::hgraph::Str, ::hgraph::Int>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"A"}, 9}}), ::hglrt::set<::hgraph::Str>{}}));
                return;
            }
            if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(step_hgl), 3, 0.0, 0.0))
            {
                ::hglrt::publish(out_, invalidated_.admit(out_, ::hglrt::dict_delta<::hgraph::Str, ::hgraph::Int>{::hglrt::dict<::hgraph::Str, ::hgraph::Int>{}, ::hglrt::set<::hgraph::Str>{::hgraph::Str{"B"}}}));
                return;
            }
            if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(step_hgl), 5, 0.0, 0.0))
            {
                ::hglrt::publish(out_, invalidated_.admit(out_, ::hglrt::dict<::hgraph::Str, ::hgraph::Int>{}));
                return;
            }
            if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(step_hgl), 6, 0.0, 0.0))
            {
                ::hglrt::publish(out_, invalidated_.admit(out_, ::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"A"}, 7}})));
                return;
            }
            (invalidated_.mark(), ::hglrt::fn_invalidate(out_));
        }
    }
};
}  // namespace n_::write_book_hgl
namespace w_
{
// write_book(step: i64) -> dict<str, i64> (node), module demo.keyed, line 90
::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> write_book_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::keyed_hgl::m_::n_::write_book_hgl::impl_>(wiring_, step_hgl);
}
}  // namespace w_

namespace n_::book_valid_hgl
{
// book_valid(book: dict<str, i64>) -> bool (node), module demo.keyed, line 103
struct impl_
{
    static constexpr auto name = "demo.keyed::book_valid";

    // The node's `state` and `cache` (TIME-6).
    struct state_type_
    {
        // The cycle the node started in (CTRL-2).
        ::hgraph::DateTime start_time_{};
        // TIME-3, END-4: what is kept of each input as an evaluation ends.
        ::hglrt::InputRecord input_valid_0_{};
    };

    static void start([[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::DateTime start_now_)
    {
        state_.set(state_type_{});
        state_.modify().start_time_ = start_now_;
    }

    static void eval([[maybe_unused]] ::hgraph::In<"book", ::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> book_hgl, [[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        [[maybe_unused]] const ::hglrt::LossWatch input_loss_0_{book_hgl, state_.modify().input_valid_0_, state_.ref().start_time_};
        if (!((::hglrt::fn_is_active(book_hgl) && ::hglrt::ticked(book_hgl, input_loss_0_)))) return;
        // when, line 104 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::fn_valid(book_hgl));
            return;
        }
    }
};
}  // namespace n_::book_valid_hgl
}  // namespace hgl::demo_hgl::keyed_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::keyed_hgl::m_::n_::book_valid_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::keyed_hgl::m_::n_::book_valid_hgl::impl_::state_type_>("hgl:demo.keyed::book_valid.state");
    }
};

namespace hgl::demo_hgl::keyed_hgl::m_
{
namespace w_
{
// book_valid(book: dict<str, i64>) -> bool (node), module demo.keyed, line 103
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> book_valid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> book_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::keyed_hgl::m_::n_::book_valid_hgl::impl_>(wiring_, book_hgl);
}
}  // namespace w_

namespace n_::book_wakes_hgl
{
// book_wakes(step: i64) -> bool (graph), module demo.keyed, line 107
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.keyed::book_wakes", call_site_};
        return body_(wiring_, step_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::write_book_hgl(wiring_, step_hgl);
        return ::hgl::demo_hgl::keyed_hgl::m_::w_::book_valid_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::book_wakes_hgl
namespace w_
{
// book_wakes(step: i64) -> bool (graph), module demo.keyed, line 107
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> book_wakes_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::keyed_hgl::m_::n_::book_wakes_hgl::impl_::compose(wiring_, step_hgl, call_site_);
}
}  // namespace w_

// price_of_a(book: dict<str, i64>) -> i64 (`const fn`), module demo.keyed, line 109
::hgraph::Int price_of_a_hgl([[maybe_unused]] const ::hglrt::dict<::hgraph::Str, ::hgraph::Int>& book_hgl)
{
    [[maybe_unused]] const ::std::optional<::hgraph::Int> found_hgl = ::hglrt::result_or_null(::hglrt::get_dict_result<::hgraph::Str, ::hgraph::Int>(book_hgl, ::hgraph::Str{"A"}));
    if ((!found_hgl.has_value()))
    {
        return ::hglrt::neg__i64(1);
    }
    return (*found_hgl);
}

namespace n_::priced_hgl
{
// priced(step: i64) -> i64 (graph), module demo.keyed, line 115
struct impl_
{
    // The call of `price_of_a` on line 115, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.keyed:price_of_a";
        static void eval([[maybe_unused]] ::hgraph::In<"book", ::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> book_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hgl::demo_hgl::keyed_hgl::m_::price_of_a_hgl(::hglrt::checked_whole(book_hgl)));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.keyed::priced", call_site_};
        return body_(wiring_, step_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::write_book_hgl(wiring_, step_hgl);
        return ::hglrt::shared_node<lifted_01_>(wiring_, port_00_);
    }
};
}  // namespace n_::priced_hgl
namespace w_
{
// priced(step: i64) -> i64 (graph), module demo.keyed, line 115
::hgraph::Port<::hgraph::TS<::hgraph::Int>> priced_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::keyed_hgl::m_::n_::priced_hgl::impl_::compose(wiring_, step_hgl, call_site_);
}
}  // namespace w_

namespace n_::relay_book_hgl
{
// relay_book(book: dict<str, i64>) -> dict<str, i64> (node), module demo.keyed, line 137
struct impl_
{
    static constexpr auto name = "demo.keyed::relay_book";

    static void eval([[maybe_unused]] ::hgraph::In<"book", ::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> book_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> out_)
    {
        // when, line 138 (TIME-3)
        if (::hglrt::fn_all_valid(book_hgl))
        {
            ::hglrt::pass_on(out_, book_hgl, ::std::source_location::current());
            return;
        }
    }
};
}  // namespace n_::relay_book_hgl
namespace w_
{
// relay_book(book: dict<str, i64>) -> dict<str, i64> (node), module demo.keyed, line 137
::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> relay_book_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> book_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::keyed_hgl::m_::n_::relay_book_hgl::impl_>(wiring_, book_hgl);
}
}  // namespace w_

namespace n_::book_changes_hgl
{
// book_changes(book: dict<str, i64>) -> dict<str, i64> (node), module demo.keyed, line 141
struct impl_
{
    static constexpr auto name = "demo.keyed::book_changes";

    static void eval([[maybe_unused]] ::hgraph::In<"book", ::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> book_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> out_)
    {
        // when, line 142 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::fn_delta_value(book_hgl));
            return;
        }
    }
};
}  // namespace n_::book_changes_hgl
namespace w_
{
// book_changes(book: dict<str, i64>) -> dict<str, i64> (node), module demo.keyed, line 141
::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> book_changes_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> book_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::keyed_hgl::m_::n_::book_changes_hgl::impl_>(wiring_, book_hgl);
}
}  // namespace w_

namespace n_::relay_groups_hgl
{
// relay_groups(groups: dict<str, set<i64>>) -> dict<str, set<i64>> (node), module demo.keyed, line 155
struct impl_
{
    static constexpr auto name = "demo.keyed::relay_groups";

    static void eval([[maybe_unused]] ::hgraph::In<"groups", ::hgraph::TSD<::hgraph::Str, ::hgraph::TSS<::hgraph::Int>>> groups_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSD<::hgraph::Str, ::hgraph::TSS<::hgraph::Int>>> out_)
    {
        // when, line 156 (TIME-3)
        {
            ::hglrt::pass_on(out_, groups_hgl, ::std::source_location::current());
            return;
        }
    }
};
}  // namespace n_::relay_groups_hgl
namespace w_
{
// relay_groups(groups: dict<str, set<i64>>) -> dict<str, set<i64>> (node), module demo.keyed, line 155
::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TSS<::hgraph::Int>>> relay_groups_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TSS<::hgraph::Int>>> groups_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::keyed_hgl::m_::n_::relay_groups_hgl::impl_>(wiring_, groups_hgl);
}
}  // namespace w_

namespace n_::entry_a_hgl
{
// entry_a(book: dict<str, i64>) -> i64 (node), module demo.keyed, line 169
struct impl_
{
    static constexpr auto name = "demo.keyed::entry_a";

    static void eval([[maybe_unused]] ::hgraph::In<"book", ::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> book_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 170 (TIME-3)
        {
            if (::hglrt::keyed_entry_valid(book_hgl, ::hgraph::Str{"A"}))
            {
                ::hglrt::publish(out_, ::hglrt::checked_whole(::hglrt::keyed_child(book_hgl, ::hgraph::Str{"A"})));
                return;
            }
        }
    }
};
}  // namespace n_::entry_a_hgl
namespace w_
{
// entry_a(book: dict<str, i64>) -> i64 (node), module demo.keyed, line 169
::hgraph::Port<::hgraph::TS<::hgraph::Int>> entry_a_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> book_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::keyed_hgl::m_::n_::entry_a_hgl::impl_>(wiring_, book_hgl);
}
}  // namespace w_

namespace n_::entry_at_hgl
{
// entry_at(book: dict<str, i64>, key: str) -> i64 (node), module demo.keyed, line 173
struct impl_
{
    static constexpr auto name = "demo.keyed::entry_at";

    static void eval([[maybe_unused]] ::hgraph::In<"book", ::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> book_hgl, [[maybe_unused]] ::hgraph::In<"key", ::hgraph::TS<::hgraph::Str>> key_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 174 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::checked_whole(::hglrt::keyed_child(book_hgl, ::hglrt::checked_whole(key_hgl))));
            return;
        }
    }
};
}  // namespace n_::entry_at_hgl
namespace w_
{
// entry_at(book: dict<str, i64>, key: str) -> i64 (node), module demo.keyed, line 173
::hgraph::Port<::hgraph::TS<::hgraph::Int>> entry_at_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> book_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::keyed_hgl::m_::n_::entry_at_hgl::impl_>(wiring_, book_hgl, key_hgl);
}
}  // namespace w_

namespace n_::entry_or_code_hgl
{
// entry_or_code(book: dict<str, i64>, key: str) -> str (node), module demo.keyed, line 177
struct impl_
{
    static constexpr auto name = "demo.keyed::entry_or_code";

    static void eval([[maybe_unused]] ::hgraph::In<"book", ::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> book_hgl, [[maybe_unused]] ::hgraph::In<"key", ::hgraph::TS<::hgraph::Str>> key_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_)
    {
        // when, line 178 (TIME-3)
        {
            [[maybe_unused]] const ::hglrt::result<::hgraph::Int> read_hgl = ::hglrt::checked_whole<::hglrt::read_as::result>(::hglrt::keyed_child(book_hgl, ::hglrt::checked_whole(key_hgl)));
            if ((read_hgl).has_value())
            {
                ::hglrt::publish(out_, ::hgraph::Str{"ok"});
                return;
            }
            [[maybe_unused]] const ::std::optional<::hgraph::Str> code_hgl = ((read_hgl).error()).code;
            if ((!code_hgl.has_value()))
            {
                ::hglrt::publish(out_, ::hgraph::Str{"no code"});
                return;
            }
            ::hglrt::publish(out_, (*code_hgl));
            return;
        }
    }
};
}  // namespace n_::entry_or_code_hgl
namespace w_
{
// entry_or_code(book: dict<str, i64>, key: str) -> str (node), module demo.keyed, line 177
::hgraph::Port<::hgraph::TS<::hgraph::Str>> entry_or_code_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> book_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::keyed_hgl::m_::n_::entry_or_code_hgl::impl_>(wiring_, book_hgl, key_hgl);
}
}  // namespace w_

namespace n_::entry_delta_hgl
{
// entry_delta(book: dict<str, i64>) -> i64 (node), module demo.keyed, line 187
struct impl_
{
    static constexpr auto name = "demo.keyed::entry_delta";

    static void eval([[maybe_unused]] ::hgraph::In<"book", ::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> book_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 188 (TIME-3)
        if (::hglrt::fn_modified(book_hgl))
        {
            if (::hglrt::keyed_entry_modified(book_hgl, ::hgraph::Str{"A"}))
            {
                ::hglrt::publish(out_, ::hglrt::keyed_entry_delta(book_hgl, ::hgraph::Str{"A"}));
                return;
            }
        }
    }
};
}  // namespace n_::entry_delta_hgl
namespace w_
{
// entry_delta(book: dict<str, i64>) -> i64 (node), module demo.keyed, line 187
::hgraph::Port<::hgraph::TS<::hgraph::Int>> entry_delta_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> book_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::keyed_hgl::m_::n_::entry_delta_hgl::impl_>(wiring_, book_hgl);
}
}  // namespace w_

}  // namespace hgl::demo_hgl::keyed_hgl::m_

namespace hgl::demo_hgl::keyed_hgl::m_::t_
{

void a_set_ticks_only_where_it_changes_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{0, 0, 4, 0}, start_));
        const auto port_01_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::member_wakes_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, ::std::nullopt, false, true};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 1, 3, 2, 2}, start_));
        const auto port_05_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::member_wakes_hgl(wiring_, input_04_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_05_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, ::std::nullopt, ::std::nullopt, true, ::std::nullopt};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

void two_writes_of_a_set_are_one_change_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hglrt::set<::hgraph::Int>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 5}, start_));
        const auto port_01_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::member_changes_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSS<::hgraph::Int>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::set<::hgraph::Int>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::set<::hgraph::Int>>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1set_1i64_1_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hglrt::set<::hgraph::Int>>{::hglrt::set_delta<::hgraph::Int>{::hglrt::set<::hgraph::Int>{1}, ::hglrt::set<::hgraph::Int>{}}, ::hglrt::set_delta<::hgraph::Int>{::hglrt::set<::hgraph::Int>{3}, ::hglrt::set<::hgraph::Int>{1}}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void a_lifted_call_reads_the_set_whole_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{0, 1, 2, 5}, start_));
        const auto port_01_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::total_of_members_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 1, 3, 3};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

void a_set_relayed_whole_publishes_its_change_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hglrt::set<::hgraph::Int>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TSS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1set_1i64_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::set<::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::set<::hgraph::Int>>{::hglrt::set<::hgraph::Int>{1, 2}}, ::hglrt::testing::Whole<::hglrt::set<::hgraph::Int>>{::hglrt::set<::hgraph::Int>{2, 3}}, ::hglrt::testing::Whole<::hglrt::set<::hgraph::Int>>{::hglrt::set<::hgraph::Int>{2, 3}}, ::hglrt::testing::Whole<::hglrt::set<::hgraph::Int>>{::hglrt::set<::hgraph::Int>{}}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::relay_members_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSS<::hgraph::Int>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::set<::hgraph::Int>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::set<::hgraph::Int>>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1set_1i64_1_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hglrt::set<::hgraph::Int>>{::hglrt::set_delta<::hgraph::Int>{::hglrt::set<::hgraph::Int>{1, 2}, ::hglrt::set<::hgraph::Int>{}}, ::hglrt::set_delta<::hgraph::Int>{::hglrt::set<::hgraph::Int>{3}, ::hglrt::set<::hgraph::Int>{1}}, ::std::nullopt, ::hglrt::set_delta<::hgraph::Int>{::hglrt::set<::hgraph::Int>{}, ::hglrt::set<::hgraph::Int>{2, 3}}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::hglrt::set<::hgraph::Int>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TSS<::hgraph::Int>> input_06_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1set_1i64_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::set<::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::set<::hgraph::Int>>{::hglrt::set<::hgraph::Int>{1, 2}}, ::hglrt::set_delta<::hgraph::Int>{::hglrt::set<::hgraph::Int>{3}, ::hglrt::set<::hgraph::Int>{}}, ::hglrt::testing::Whole<::hglrt::set<::hgraph::Int>>{::hglrt::set<::hgraph::Int>{3}}}, start_));
        const auto port_07_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::relay_members_hgl(wiring_, input_06_);
        struct held_08_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSS<::hgraph::Int>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::set<::hgraph::Int>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::set<::hgraph::Int>>(now_, ::std::move(whole_));
            }
        };
        const auto result_09_ = port_07_;
        ::hgraph::wire<held_08_>(wiring_, result_09_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1set_1i64_1_1hgl(wiring_, result_09_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::hglrt::set<::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::set<::hgraph::Int>>{::hglrt::set<::hgraph::Int>{1, 2}}, ::hglrt::testing::Whole<::hglrt::set<::hgraph::Int>>{::hglrt::set<::hgraph::Int>{1, 2, 3}}, ::hglrt::testing::Whole<::hglrt::set<::hgraph::Int>>{::hglrt::set<::hgraph::Int>{3}}};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
}

void a_set_of_texts_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hglrt::set<::hgraph::Str>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TSS<::hgraph::Str>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1set_1str_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::set<::hgraph::Str>>{::hglrt::testing::Whole<::hglrt::set<::hgraph::Str>>{::hglrt::set<::hgraph::Str>{::hgraph::Str{"a"}, ::hgraph::Str{"b"}}}, ::hglrt::testing::Whole<::hglrt::set<::hgraph::Str>>{::hglrt::set<::hgraph::Str>{::hgraph::Str{"b"}}}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::relay_texts_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSS<::hgraph::Str>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::set<::hgraph::Str>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::set<::hgraph::Str>>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1set_1str_1_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hglrt::set<::hgraph::Str>>{::hglrt::testing::Whole<::hglrt::set<::hgraph::Str>>{::hglrt::set<::hgraph::Str>{::hgraph::Str{"a"}, ::hgraph::Str{"b"}}}, ::hglrt::testing::Whole<::hglrt::set<::hgraph::Str>>{::hglrt::set<::hgraph::Str>{::hgraph::Str{"b"}}}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void a_dictionary_ticks_only_where_it_changes_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{0, 0, 4, 0}, start_));
        const auto port_01_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::book_wakes_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, ::std::nullopt, false, true};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 3, 2}, start_));
        const auto port_05_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::book_wakes_hgl(wiring_, input_04_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_05_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, ::std::nullopt, true};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_08_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{5, 5, 6, 6}, start_));
        const auto port_09_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::book_wakes_hgl(wiring_, input_08_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_09_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, ::std::nullopt, true, true};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
}

void ignored_removals_establish_only_missing_dictionary_validity_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{3, 3}, start_));
        const auto port_01_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::write_book_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::dict<::hgraph::Str, ::hgraph::Int>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1dict_1str_1_1i64_1_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::dict<::hgraph::Str, ::hgraph::Int>{}}, ::std::nullopt};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_06_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{3, 1, 3, 4, 3, 3}, start_));
        const auto port_07_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::write_book_hgl(wiring_, input_06_);
        struct held_08_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::dict<::hgraph::Str, ::hgraph::Int>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>(now_, ::std::move(whole_));
            }
        };
        const auto result_09_ = port_07_;
        ::hgraph::wire<held_08_>(wiring_, result_09_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1dict_1str_1_1i64_1_1hgl(wiring_, result_09_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::dict<::hgraph::Str, ::hgraph::Int>{}}, ::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"A"}, 7}})}, ::std::nullopt, ::std::nullopt, ::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::dict<::hgraph::Str, ::hgraph::Int>{}}, ::std::nullopt};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_014_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_012_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{3, 3, 1, 3, 4, 3, 3}, start_));
        const auto port_013_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::book_wakes_hgl(wiring_, input_012_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_013_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_015_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, ::std::nullopt, true, ::std::nullopt, false, true, ::std::nullopt};
        ::hglrt::testing::expect_same(left_014_, right_015_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_020_ = ::hglrt::testing::evaluate<::hglrt::set<::hgraph::Int>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_016_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{3, 3, 1, 3, 4, 3, 3}, start_));
        const auto port_017_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::write_members_hgl(wiring_, input_016_);
        struct held_018_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSS<::hgraph::Int>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::set<::hgraph::Int>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::set<::hgraph::Int>>(now_, ::std::move(whole_));
            }
        };
        const auto result_019_ = port_017_;
        ::hgraph::wire<held_018_>(wiring_, result_019_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1set_1i64_1_1hgl(wiring_, result_019_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_021_ = ::hglrt::testing::Dense<::hglrt::set<::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::set<::hgraph::Int>>{::hglrt::set<::hgraph::Int>{}}, ::std::nullopt, ::hglrt::testing::Whole<::hglrt::set<::hgraph::Int>>{::hglrt::set<::hgraph::Int>{1}}, ::std::nullopt, ::std::nullopt, ::hglrt::testing::Whole<::hglrt::set<::hgraph::Int>>{::hglrt::set<::hgraph::Int>{}}, ::std::nullopt};
        ::hglrt::testing::expect_same(left_020_, right_021_);
    }();
}

void a_lifted_call_reads_the_dictionary_whole_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{0, 1, 4, 6}, start_));
        const auto port_01_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::priced_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{::hglrt::neg__i64(1), 7, ::std::nullopt, 7};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

void a_dictionary_relayed_whole_publishes_each_entry_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1dict_1str_1_1i64_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"bid"}, 10}, {::hgraph::Str{"ask"}, 12}})}, ::std::nullopt, ::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"bid"}, 11}})}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::relay_book_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::dict<::hgraph::Str, ::hgraph::Int>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1dict_1str_1_1i64_1_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"bid"}, 10}, {::hgraph::Str{"ask"}, 12}})}, ::std::nullopt, ::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"bid"}, 11}})}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> input_06_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1dict_1str_1_1i64_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"bid"}, 10}})}, ::hglrt::dict_delta<::hgraph::Str, ::hgraph::Int>{::hglrt::dict<::hgraph::Str, ::hgraph::Int>{}, ::hglrt::set<::hgraph::Str>{::hgraph::Str{"bid"}}}, ::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"ask"}, 3}})}}, start_));
        const auto port_07_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::book_changes_hgl(wiring_, input_06_);
        struct held_08_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::dict<::hgraph::Str, ::hgraph::Int>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>(now_, ::std::move(whole_));
            }
        };
        const auto result_09_ = port_07_;
        ::hgraph::wire<held_08_>(wiring_, result_09_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1dict_1str_1_1i64_1_1hgl(wiring_, result_09_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::dict_delta<::hgraph::Str, ::hgraph::Int>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"bid"}, 10}}), ::hglrt::set<::hgraph::Str>{}}, ::hglrt::dict_delta<::hgraph::Str, ::hgraph::Int>{::hglrt::dict<::hgraph::Str, ::hgraph::Int>{}, ::hglrt::set<::hgraph::Str>{::hgraph::Str{"bid"}}}, ::hglrt::dict_delta<::hgraph::Str, ::hgraph::Int>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"ask"}, 3}}), ::hglrt::set<::hgraph::Str>{}}};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
}

void a_dictionary_of_sets_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hglrt::dict<::hgraph::Str, ::hglrt::set<::hgraph::Int>>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TSS<::hgraph::Int>>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1dict_1str_1_1set_1i64_1_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::dict<::hgraph::Str, ::hglrt::set<::hgraph::Int>>>{::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::hglrt::set<::hgraph::Int>>>{::hglrt::dict_of<::hgraph::Str, ::hglrt::set<::hgraph::Int>>({{::hgraph::Str{"a"}, ::hglrt::set<::hgraph::Int>{1, 2}}})}, ::hglrt::dict_delta<::hgraph::Str, ::hglrt::set<::hgraph::Int>>{::hglrt::dict_of<::hgraph::Str, ::hglrt::set_delta<::hgraph::Int>>({{::hgraph::Str{"a"}, ::hglrt::set_delta<::hgraph::Int>{::hglrt::set<::hgraph::Int>{}, ::hglrt::set<::hgraph::Int>{1}}}}), ::hglrt::set<::hgraph::Str>{}}, ::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::hglrt::set<::hgraph::Int>>>{::hglrt::dict_of<::hgraph::Str, ::hglrt::set<::hgraph::Int>>({{::hgraph::Str{"b"}, ::hglrt::set<::hgraph::Int>{3}}})}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::relay_groups_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSD<::hgraph::Str, ::hgraph::TSS<::hgraph::Int>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::dict<::hgraph::Str, ::hglrt::set<::hgraph::Int>>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::dict<::hgraph::Str, ::hglrt::set<::hgraph::Int>>>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1dict_1str_1_1set_1i64_1_1_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hglrt::dict<::hgraph::Str, ::hglrt::set<::hgraph::Int>>>{::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::hglrt::set<::hgraph::Int>>>{::hglrt::dict_of<::hgraph::Str, ::hglrt::set<::hgraph::Int>>({{::hgraph::Str{"a"}, ::hglrt::set<::hgraph::Int>{1, 2}}})}, ::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::hglrt::set<::hgraph::Int>>>{::hglrt::dict_of<::hgraph::Str, ::hglrt::set<::hgraph::Int>>({{::hgraph::Str{"a"}, ::hglrt::set<::hgraph::Int>{2}}})}, ::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::hglrt::set<::hgraph::Int>>>{::hglrt::dict_of<::hgraph::Str, ::hglrt::set<::hgraph::Int>>({{::hgraph::Str{"b"}, ::hglrt::set<::hgraph::Int>{3}}})}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void an_entry_of_a_dictionary_is_read_checked_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1dict_1str_1_1i64_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"A"}, 1}})}, ::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"B"}, 2}})}, ::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"A"}, 3}, {::hgraph::Str{"B"}, 2}})}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::entry_a_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{1, ::std::nullopt, 3};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_011_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_04_ = ::hglrt::testing::Dense<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"A"}, 1}, {::hgraph::Str{"B"}, 2}})}, ::std::nullopt};
        const auto trace_06_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"B"}, ::hgraph::Str{"A"}};
        const ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1dict_1str_1_1i64_1_1hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Str>> input_07_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_str_hgl(wiring_, ::hglrt::testing::replay_items(trace_06_, start_));
        const auto argument_08_ = input_05_;
        const auto argument_09_ = input_07_;
        const auto port_010_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::entry_at_hgl(wiring_, argument_08_, argument_09_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_010_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_012_ = ::hglrt::testing::Dense<::hgraph::Int>{2, 1};
        ::hglrt::testing::expect_same(left_011_, right_012_);
    }();
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("value.unset_read", [&] {
        static_cast<void>(::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_013_ = ::hglrt::testing::Dense<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"A"}, 1}})}};
        const auto trace_015_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"C"}};
        const ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> input_014_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1dict_1str_1_1i64_1_1hgl(wiring_, ::hglrt::testing::replay_items(trace_013_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Str>> input_016_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_str_hgl(wiring_, ::hglrt::testing::replay_items(trace_015_, start_));
        const auto argument_017_ = input_014_;
        const auto argument_018_ = input_016_;
        const auto port_019_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::entry_at_hgl(wiring_, argument_017_, argument_018_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_019_, ::hgraph::Str{::hglrt::testing::run_output});
    }));
    });
    ::hglrt::testing::statement();
    [&] {
        const auto left_027_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_020_ = ::hglrt::testing::Dense<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"A"}, 1}})}, ::std::nullopt};
        const auto trace_022_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"A"}, ::hgraph::Str{"C"}};
        const ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> input_021_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1dict_1str_1_1i64_1_1hgl(wiring_, ::hglrt::testing::replay_items(trace_020_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Str>> input_023_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_str_hgl(wiring_, ::hglrt::testing::replay_items(trace_022_, start_));
        const auto argument_024_ = input_021_;
        const auto argument_025_ = input_023_;
        const auto port_026_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::entry_or_code_hgl(wiring_, argument_024_, argument_025_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_026_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_028_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"ok"}, ::hgraph::Str{"value.unset_read"}};
        ::hglrt::testing::expect_same(left_027_, right_028_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_031_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> input_029_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1dict_1str_1_1i64_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"A"}, 1}})}, ::hglrt::dict_delta<::hgraph::Str, ::hgraph::Int>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"B"}, 3}}), ::hglrt::set<::hgraph::Str>{}}, ::hglrt::dict_delta<::hgraph::Str, ::hgraph::Int>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"A"}, 4}}), ::hglrt::set<::hgraph::Str>{}}}, start_));
        const auto port_030_ = ::hgl::demo_hgl::keyed_hgl::m_::w_::entry_delta_hgl(wiring_, input_029_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_030_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_032_ = ::hglrt::testing::Dense<::hgraph::Int>{1, ::std::nullopt, 4};
        ::hglrt::testing::expect_same(left_031_, right_032_);
    }();
}

}  // namespace hgl::demo_hgl::keyed_hgl::m_::t_

// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-windows.h"
#include "mod-core.h"

namespace hgl::demo_hgl::windows_hgl::m_
{

// total(readings: list<i64>) -> i64 (`const fn`), module demo.windows, line 10
::hgraph::Int total_hgl([[maybe_unused]] const ::hglrt::list<::hgraph::Int>& readings_hgl)
{
    [[maybe_unused]] ::hgraph::Int sum_hgl = 0;
    for (const ::hgraph::Int& reading_hgl : readings_hgl)
    {
        sum_hgl = ::hglrt::add__i64_i64(sum_hgl, reading_hgl);
    }
    return sum_hgl;
}

// value_or_code(outcome: result<i64, error>) -> str (`const fn`), module demo.windows, line 17
::hgraph::Str value_or_code_hgl([[maybe_unused]] const ::hglrt::result<::hgraph::Int>& outcome_hgl)
{
    if ((outcome_hgl).has_value())
    {
        return ::hglrt::convert_i64<::hgraph::Str>((*outcome_hgl));
    }
    [[maybe_unused]] const ::std::optional<::hgraph::Str> code_hgl = ((outcome_hgl).error()).code;
    if ((!code_hgl.has_value()))
    {
        return ::hgraph::Str{"no code"};
    }
    return (*code_hgl);
}

// read_or_code(outcome: result<list<i64>, error>) -> str (`const fn`), module demo.windows, line 25
::hgraph::Str read_or_code_hgl([[maybe_unused]] const ::hglrt::result<::hglrt::list<::hgraph::Int>>& outcome_hgl)
{
    if ((outcome_hgl).has_value())
    {
        return ::hglrt::convert_i64<::hgraph::Str>(::hgl::demo_hgl::windows_hgl::m_::total_hgl((*outcome_hgl)));
    }
    [[maybe_unused]] const ::std::optional<::hgraph::Str> code_hgl = ((outcome_hgl).error()).code;
    if ((!code_hgl.has_value()))
    {
        return ::hgraph::Str{"no code"};
    }
    return (*code_hgl);
}

namespace n_::collect_hgl
{
// collect(reading: i64) -> rolling_window<i64, 3, 2> (node), module demo.windows, line 33
struct impl_
{
    static constexpr auto name = "demo.windows::collect";

    static void eval([[maybe_unused]] ::hgraph::In<"reading", ::hgraph::TS<::hgraph::Int>> reading_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSW<::hgraph::Int, 3, 2>> out_)
    {
        // The cycle's one arrival at the window (TYPE-11, END-5): each write holds
        // its value in place of the one before, and the last arrives when the
        // handlers have run.
        ::hglrt::WindowArrival<decltype(out_)> arrival_{out_};
        arrival_.run([&] {
            // when, line 34 (TIME-3)
            {
                arrival_.hold(::hglrt::checked_value(reading_hgl));
                return;
            }
        });
    }
};
}  // namespace n_::collect_hgl
namespace w_
{
// collect(reading: i64) -> rolling_window<i64, 3, 2> (node), module demo.windows, line 33
::hgraph::Port<::hgraph::TSW<::hgraph::Int, 3, 2>> collect_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::windows_hgl::m_::n_::collect_hgl::impl_>(wiring_, reading_hgl);
}
}  // namespace w_

namespace n_::collect_recent_hgl
{
// collect_recent(reading: i64) -> rolling_window<i64, 3us, 1us> (node), module demo.windows, line 38
struct impl_
{
    static constexpr auto name = "demo.windows::collect_recent";

    static void eval([[maybe_unused]] ::hgraph::In<"reading", ::hgraph::TS<::hgraph::Int>> reading_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSWDuration<::hgraph::Int, 3, 1>> out_)
    {
        // The cycle's one arrival at the window (TYPE-11, END-5): each write holds
        // its value in place of the one before, and the last arrives when the
        // handlers have run.
        ::hglrt::WindowArrival<decltype(out_)> arrival_{out_};
        arrival_.run([&] {
            // when, line 39 (TIME-3)
            {
                arrival_.hold(::hglrt::checked_value(reading_hgl));
                return;
            }
        });
    }
};
}  // namespace n_::collect_recent_hgl
namespace w_
{
// collect_recent(reading: i64) -> rolling_window<i64, 3us, 1us> (node), module demo.windows, line 38
::hgraph::Port<::hgraph::TSWDuration<::hgraph::Int, 3, 1>> collect_recent_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::windows_hgl::m_::n_::collect_recent_hgl::impl_>(wiring_, reading_hgl);
}
}  // namespace w_

namespace n_::collect_any_hgl
{
// collect_any(reading: i64) -> rolling_window<i64, 3us, 0s> (node), module demo.windows, line 43
struct impl_
{
    static constexpr auto name = "demo.windows::collect_any";

    static void eval([[maybe_unused]] ::hgraph::In<"reading", ::hgraph::TS<::hgraph::Int>> reading_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSWDuration<::hgraph::Int, 3, 0>> out_)
    {
        // The cycle's one arrival at the window (TYPE-11, END-5): each write holds
        // its value in place of the one before, and the last arrives when the
        // handlers have run.
        ::hglrt::WindowArrival<decltype(out_)> arrival_{out_};
        arrival_.run([&] {
            // when, line 44 (TIME-3)
            {
                arrival_.hold(::hglrt::checked_value(reading_hgl));
                return;
            }
        });
    }
};
}  // namespace n_::collect_any_hgl
namespace w_
{
// collect_any(reading: i64) -> rolling_window<i64, 3us, 0s> (node), module demo.windows, line 43
::hgraph::Port<::hgraph::TSWDuration<::hgraph::Int, 3, 0>> collect_any_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::windows_hgl::m_::n_::collect_any_hgl::impl_>(wiring_, reading_hgl);
}
}  // namespace w_

namespace n_::validity_hgl
{
// validity(probe: bool, readings: rolling_window<i64, 3, 2>) -> bool (node), module demo.windows, line 47
struct impl_
{
    static constexpr auto name = "demo.windows::validity";

    static void eval([[maybe_unused]] ::hgraph::In<"probe", ::hgraph::TS<::hgraph::Bool>, ::hgraph::InputValidity::Unchecked> probe_hgl, [[maybe_unused]] ::hgraph::In<"readings", ::hgraph::TSW<::hgraph::Int, 3, 2>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> readings_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 48 (TIME-3)
        if (::hglrt::fn_modified(probe_hgl))
        {
            out_.set(::hglrt::fn_valid(readings_hgl));
            return;
        }
    }
};
}  // namespace n_::validity_hgl
namespace w_
{
// validity(probe: bool, readings: rolling_window<i64, 3, 2>) -> bool (node), module demo.windows, line 47
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> validity_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TSW<::hgraph::Int, 3, 2>> readings_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::windows_hgl::m_::n_::validity_hgl::impl_>(wiring_, probe_hgl, readings_hgl);
}
}  // namespace w_

namespace n_::readiness_hgl
{
// readiness(probe: bool, readings: rolling_window<i64, 3, 2>) -> bool (node), module demo.windows, line 51
struct impl_
{
    static constexpr auto name = "demo.windows::readiness";

    static void eval([[maybe_unused]] ::hgraph::In<"probe", ::hgraph::TS<::hgraph::Bool>, ::hgraph::InputValidity::Unchecked> probe_hgl, [[maybe_unused]] ::hgraph::In<"readings", ::hgraph::TSW<::hgraph::Int, 3, 2>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> readings_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 52 (TIME-3)
        if (::hglrt::fn_modified(probe_hgl))
        {
            out_.set(::hglrt::fn_all_valid(readings_hgl));
            return;
        }
    }
};
}  // namespace n_::readiness_hgl
namespace w_
{
// readiness(probe: bool, readings: rolling_window<i64, 3, 2>) -> bool (node), module demo.windows, line 51
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> readiness_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TSW<::hgraph::Int, 3, 2>> readings_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::windows_hgl::m_::n_::readiness_hgl::impl_>(wiring_, probe_hgl, readings_hgl);
}
}  // namespace w_

namespace n_::observe_validity_hgl
{
// observe_validity(probe: bool, reading: i64) -> bool (graph), module demo.windows, line 55
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.windows::observe_validity"};
        return body_(wiring_, probe_hgl, reading_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        ::hglrt::check_graph_body();
        const auto port_00_ = ::hgl::demo_hgl::windows_hgl::m_::w_::collect_hgl(wiring_, reading_hgl);
        return ::hgl::demo_hgl::windows_hgl::m_::w_::validity_hgl(wiring_, probe_hgl, port_00_);
    }
};
}  // namespace n_::observe_validity_hgl
namespace w_
{
// observe_validity(probe: bool, reading: i64) -> bool (graph), module demo.windows, line 55
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> observe_validity_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgl::demo_hgl::windows_hgl::m_::n_::observe_validity_hgl::impl_::compose(wiring_, probe_hgl, reading_hgl);
}
}  // namespace w_

namespace n_::observe_readiness_hgl
{
// observe_readiness(probe: bool, reading: i64) -> bool (graph), module demo.windows, line 57
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.windows::observe_readiness"};
        return body_(wiring_, probe_hgl, reading_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        ::hglrt::check_graph_body();
        const auto port_00_ = ::hgl::demo_hgl::windows_hgl::m_::w_::collect_hgl(wiring_, reading_hgl);
        return ::hgl::demo_hgl::windows_hgl::m_::w_::readiness_hgl(wiring_, probe_hgl, port_00_);
    }
};
}  // namespace n_::observe_readiness_hgl
namespace w_
{
// observe_readiness(probe: bool, reading: i64) -> bool (graph), module demo.windows, line 57
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> observe_readiness_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgl::demo_hgl::windows_hgl::m_::n_::observe_readiness_hgl::impl_::compose(wiring_, probe_hgl, reading_hgl);
}
}  // namespace w_

namespace n_::total_when_ready_hgl
{
// total_when_ready(readings: rolling_window<i64, 3, 2>) -> i64 (node), module demo.windows, line 66
struct impl_
{
    static constexpr auto name = "demo.windows::total_when_ready";

    static void eval([[maybe_unused]] ::hgraph::In<"readings", ::hgraph::TSW<::hgraph::Int, 3, 2>> readings_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 67 (TIME-3)
        if (::hglrt::fn_all_valid(readings_hgl))
        {
            out_.set(::hgl::demo_hgl::windows_hgl::m_::total_hgl(::hglrt::window_value(readings_hgl)));
            return;
        }
    }
};
}  // namespace n_::total_when_ready_hgl
namespace w_
{
// total_when_ready(readings: rolling_window<i64, 3, 2>) -> i64 (node), module demo.windows, line 66
::hgraph::Port<::hgraph::TS<::hgraph::Int>> total_when_ready_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSW<::hgraph::Int, 3, 2>> readings_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::windows_hgl::m_::n_::total_when_ready_hgl::impl_>(wiring_, readings_hgl);
}
}  // namespace w_

namespace n_::total_when_valid_hgl
{
// total_when_valid(readings: rolling_window<i64, 3, 2>) -> i64 (node), module demo.windows, line 70
struct impl_
{
    static constexpr auto name = "demo.windows::total_when_valid";

    static void eval([[maybe_unused]] ::hgraph::In<"readings", ::hgraph::TSW<::hgraph::Int, 3, 2>> readings_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 71 (TIME-3)
        {
            out_.set(::hgl::demo_hgl::windows_hgl::m_::total_hgl(::hglrt::window_value(readings_hgl)));
            return;
        }
    }
};
}  // namespace n_::total_when_valid_hgl
namespace w_
{
// total_when_valid(readings: rolling_window<i64, 3, 2>) -> i64 (node), module demo.windows, line 70
::hgraph::Port<::hgraph::TS<::hgraph::Int>> total_when_valid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSW<::hgraph::Int, 3, 2>> readings_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::windows_hgl::m_::n_::total_when_valid_hgl::impl_>(wiring_, readings_hgl);
}
}  // namespace w_

namespace n_::ready_total_hgl
{
// ready_total(reading: i64) -> i64 (graph), module demo.windows, line 74
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.windows::ready_total"};
        return body_(wiring_, reading_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        ::hglrt::check_graph_body();
        const auto port_00_ = ::hgl::demo_hgl::windows_hgl::m_::w_::collect_hgl(wiring_, reading_hgl);
        return ::hgl::demo_hgl::windows_hgl::m_::w_::total_when_ready_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::ready_total_hgl
namespace w_
{
// ready_total(reading: i64) -> i64 (graph), module demo.windows, line 74
::hgraph::Port<::hgraph::TS<::hgraph::Int>> ready_total_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgl::demo_hgl::windows_hgl::m_::n_::ready_total_hgl::impl_::compose(wiring_, reading_hgl);
}
}  // namespace w_

namespace n_::early_total_hgl
{
// early_total(reading: i64) -> i64 (graph), module demo.windows, line 76
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.windows::early_total"};
        return body_(wiring_, reading_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        ::hglrt::check_graph_body();
        const auto port_00_ = ::hgl::demo_hgl::windows_hgl::m_::w_::collect_hgl(wiring_, reading_hgl);
        return ::hgl::demo_hgl::windows_hgl::m_::w_::total_when_valid_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::early_total_hgl
namespace w_
{
// early_total(reading: i64) -> i64 (graph), module demo.windows, line 76
::hgraph::Port<::hgraph::TS<::hgraph::Int>> early_total_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgl::demo_hgl::windows_hgl::m_::n_::early_total_hgl::impl_::compose(wiring_, reading_hgl);
}
}  // namespace w_

namespace n_::checked_total_hgl
{
// checked_total(readings: rolling_window<i64, 3, 2>) -> str (node), module demo.windows, line 87
struct impl_
{
    static constexpr auto name = "demo.windows::checked_total";

    static void eval([[maybe_unused]] ::hgraph::In<"readings", ::hgraph::TSW<::hgraph::Int, 3, 2>> readings_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_)
    {
        // when, line 88 (TIME-3)
        {
            [[maybe_unused]] const ::hglrt::result<::hglrt::list<::hgraph::Int>> held_hgl = ::hglrt::window_value_checked(readings_hgl);
            out_.set(::hgl::demo_hgl::windows_hgl::m_::read_or_code_hgl(held_hgl));
            return;
        }
    }
};
}  // namespace n_::checked_total_hgl
namespace w_
{
// checked_total(readings: rolling_window<i64, 3, 2>) -> str (node), module demo.windows, line 87
::hgraph::Port<::hgraph::TS<::hgraph::Str>> checked_total_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSW<::hgraph::Int, 3, 2>> readings_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::windows_hgl::m_::n_::checked_total_hgl::impl_>(wiring_, readings_hgl);
}
}  // namespace w_

namespace n_::observe_checked_hgl
{
// observe_checked(reading: i64) -> str (graph), module demo.windows, line 94
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.windows::observe_checked"};
        return body_(wiring_, reading_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        ::hglrt::check_graph_body();
        const auto port_00_ = ::hgl::demo_hgl::windows_hgl::m_::w_::collect_hgl(wiring_, reading_hgl);
        return ::hgl::demo_hgl::windows_hgl::m_::w_::checked_total_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::observe_checked_hgl
namespace w_
{
// observe_checked(reading: i64) -> str (graph), module demo.windows, line 94
::hgraph::Port<::hgraph::TS<::hgraph::Str>> observe_checked_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgl::demo_hgl::windows_hgl::m_::n_::observe_checked_hgl::impl_::compose(wiring_, reading_hgl);
}
}  // namespace w_

namespace n_::lifted_total_hgl
{
// lifted_total(reading: i64) -> i64 (graph), module demo.windows, line 102
struct impl_
{
    // The call of `total` on line 102, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto name = "demo.windows:total";
        static void eval([[maybe_unused]] ::hgraph::In<"readings", ::hgraph::TSW<::hgraph::Int, 3, 2>> readings_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            if (!::hglrt::fn_admitted(readings_hgl))
            {
                return;
            }
            out_.set(::hgl::demo_hgl::windows_hgl::m_::total_hgl(::hglrt::window_value(readings_hgl)));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.windows::lifted_total"};
        return body_(wiring_, reading_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        ::hglrt::check_graph_body();
        const auto port_00_ = ::hgl::demo_hgl::windows_hgl::m_::w_::collect_hgl(wiring_, reading_hgl);
        return ::hgraph::wire<lifted_01_>(wiring_, port_00_);
    }
};
}  // namespace n_::lifted_total_hgl
namespace w_
{
// lifted_total(reading: i64) -> i64 (graph), module demo.windows, line 102
::hgraph::Port<::hgraph::TS<::hgraph::Int>> lifted_total_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgl::demo_hgl::windows_hgl::m_::n_::lifted_total_hgl::impl_::compose(wiring_, reading_hgl);
}
}  // namespace w_

namespace n_::arrival_hgl
{
// arrival(readings: rolling_window<i64, 3, 2>) -> i64 (node), module demo.windows, line 109
struct impl_
{
    static constexpr auto name = "demo.windows::arrival";

    static void eval([[maybe_unused]] ::hgraph::In<"readings", ::hgraph::TSW<::hgraph::Int, 3, 2>> readings_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 110 (TIME-3)
        if (::hglrt::fn_modified(readings_hgl))
        {
            out_.set(::hglrt::fn_delta_value(readings_hgl));
            return;
        }
    }
};
}  // namespace n_::arrival_hgl
namespace w_
{
// arrival(readings: rolling_window<i64, 3, 2>) -> i64 (node), module demo.windows, line 109
::hgraph::Port<::hgraph::TS<::hgraph::Int>> arrival_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSW<::hgraph::Int, 3, 2>> readings_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::windows_hgl::m_::n_::arrival_hgl::impl_>(wiring_, readings_hgl);
}
}  // namespace w_

namespace n_::departure_hgl
{
// departure(readings: rolling_window<i64, 3, 2>) -> str (node), module demo.windows, line 113
struct impl_
{
    static constexpr auto name = "demo.windows::departure";

    static void eval([[maybe_unused]] ::hgraph::In<"readings", ::hgraph::TSW<::hgraph::Int, 3, 2>> readings_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_)
    {
        // when, line 114 (TIME-3)
        if (::hglrt::fn_modified(readings_hgl))
        {
            out_.set(::hgl::demo_hgl::windows_hgl::m_::value_or_code_hgl(::hglrt::fn_removed_value_checked(readings_hgl)));
            return;
        }
    }
};
}  // namespace n_::departure_hgl
namespace w_
{
// departure(readings: rolling_window<i64, 3, 2>) -> str (node), module demo.windows, line 113
::hgraph::Port<::hgraph::TS<::hgraph::Str>> departure_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSW<::hgraph::Int, 3, 2>> readings_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::windows_hgl::m_::n_::departure_hgl::impl_>(wiring_, readings_hgl);
}
}  // namespace w_

namespace n_::observe_arrival_hgl
{
// observe_arrival(reading: i64) -> i64 (graph), module demo.windows, line 117
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.windows::observe_arrival"};
        return body_(wiring_, reading_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        ::hglrt::check_graph_body();
        const auto port_00_ = ::hgl::demo_hgl::windows_hgl::m_::w_::collect_hgl(wiring_, reading_hgl);
        return ::hgl::demo_hgl::windows_hgl::m_::w_::arrival_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::observe_arrival_hgl
namespace w_
{
// observe_arrival(reading: i64) -> i64 (graph), module demo.windows, line 117
::hgraph::Port<::hgraph::TS<::hgraph::Int>> observe_arrival_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgl::demo_hgl::windows_hgl::m_::n_::observe_arrival_hgl::impl_::compose(wiring_, reading_hgl);
}
}  // namespace w_

namespace n_::observe_departure_hgl
{
// observe_departure(reading: i64) -> str (graph), module demo.windows, line 119
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.windows::observe_departure"};
        return body_(wiring_, reading_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        ::hglrt::check_graph_body();
        const auto port_00_ = ::hgl::demo_hgl::windows_hgl::m_::w_::collect_hgl(wiring_, reading_hgl);
        return ::hgl::demo_hgl::windows_hgl::m_::w_::departure_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::observe_departure_hgl
namespace w_
{
// observe_departure(reading: i64) -> str (graph), module demo.windows, line 119
::hgraph::Port<::hgraph::TS<::hgraph::Str>> observe_departure_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgl::demo_hgl::windows_hgl::m_::n_::observe_departure_hgl::impl_::compose(wiring_, reading_hgl);
}
}  // namespace w_

namespace n_::recent_readiness_hgl
{
// recent_readiness(readings: rolling_window<i64, 3us, 1us>) -> bool (node), module demo.windows, line 129
struct impl_
{
    static constexpr auto name = "demo.windows::recent_readiness";

    static void eval([[maybe_unused]] ::hgraph::In<"readings", ::hgraph::TSWDuration<::hgraph::Int, 3, 1>> readings_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 130 (TIME-3)
        if (::hglrt::fn_modified(readings_hgl))
        {
            out_.set(::hglrt::fn_all_valid(readings_hgl));
            return;
        }
    }
};
}  // namespace n_::recent_readiness_hgl
namespace w_
{
// recent_readiness(readings: rolling_window<i64, 3us, 1us>) -> bool (node), module demo.windows, line 129
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> recent_readiness_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSWDuration<::hgraph::Int, 3, 1>> readings_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::windows_hgl::m_::n_::recent_readiness_hgl::impl_>(wiring_, readings_hgl);
}
}  // namespace w_

namespace n_::recent_arrival_hgl
{
// recent_arrival(readings: rolling_window<i64, 3us, 1us>) -> str (node), module demo.windows, line 133
struct impl_
{
    static constexpr auto name = "demo.windows::recent_arrival";

    static void eval([[maybe_unused]] ::hgraph::In<"readings", ::hgraph::TSWDuration<::hgraph::Int, 3, 1>> readings_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_)
    {
        // when, line 134 (TIME-3)
        if (::hglrt::fn_modified(readings_hgl))
        {
            out_.set(::hgl::demo_hgl::windows_hgl::m_::value_or_code_hgl(::hglrt::fn_delta_value_checked(readings_hgl)));
            return;
        }
    }
};
}  // namespace n_::recent_arrival_hgl
namespace w_
{
// recent_arrival(readings: rolling_window<i64, 3us, 1us>) -> str (node), module demo.windows, line 133
::hgraph::Port<::hgraph::TS<::hgraph::Str>> recent_arrival_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSWDuration<::hgraph::Int, 3, 1>> readings_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::windows_hgl::m_::n_::recent_arrival_hgl::impl_>(wiring_, readings_hgl);
}
}  // namespace w_

namespace n_::recent_departure_hgl
{
// recent_departure(readings: rolling_window<i64, 3us, 1us>) -> str (node), module demo.windows, line 137
struct impl_
{
    static constexpr auto name = "demo.windows::recent_departure";

    static void eval([[maybe_unused]] ::hgraph::In<"readings", ::hgraph::TSWDuration<::hgraph::Int, 3, 1>> readings_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_)
    {
        // when, line 138 (TIME-3)
        if (::hglrt::fn_modified(readings_hgl))
        {
            out_.set(::hgl::demo_hgl::windows_hgl::m_::value_or_code_hgl(::hglrt::fn_removed_value_checked(readings_hgl)));
            return;
        }
    }
};
}  // namespace n_::recent_departure_hgl
namespace w_
{
// recent_departure(readings: rolling_window<i64, 3us, 1us>) -> str (node), module demo.windows, line 137
::hgraph::Port<::hgraph::TS<::hgraph::Str>> recent_departure_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSWDuration<::hgraph::Int, 3, 1>> readings_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::windows_hgl::m_::n_::recent_departure_hgl::impl_>(wiring_, readings_hgl);
}
}  // namespace w_

namespace n_::observe_recent_readiness_hgl
{
// observe_recent_readiness(reading: i64) -> bool (graph), module demo.windows, line 141
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.windows::observe_recent_readiness"};
        return body_(wiring_, reading_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        ::hglrt::check_graph_body();
        const auto port_00_ = ::hgl::demo_hgl::windows_hgl::m_::w_::collect_recent_hgl(wiring_, reading_hgl);
        return ::hgl::demo_hgl::windows_hgl::m_::w_::recent_readiness_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::observe_recent_readiness_hgl
namespace w_
{
// observe_recent_readiness(reading: i64) -> bool (graph), module demo.windows, line 141
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> observe_recent_readiness_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgl::demo_hgl::windows_hgl::m_::n_::observe_recent_readiness_hgl::impl_::compose(wiring_, reading_hgl);
}
}  // namespace w_

namespace n_::observe_recent_arrival_hgl
{
// observe_recent_arrival(reading: i64) -> str (graph), module demo.windows, line 143
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.windows::observe_recent_arrival"};
        return body_(wiring_, reading_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        ::hglrt::check_graph_body();
        const auto port_00_ = ::hgl::demo_hgl::windows_hgl::m_::w_::collect_recent_hgl(wiring_, reading_hgl);
        return ::hgl::demo_hgl::windows_hgl::m_::w_::recent_arrival_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::observe_recent_arrival_hgl
namespace w_
{
// observe_recent_arrival(reading: i64) -> str (graph), module demo.windows, line 143
::hgraph::Port<::hgraph::TS<::hgraph::Str>> observe_recent_arrival_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgl::demo_hgl::windows_hgl::m_::n_::observe_recent_arrival_hgl::impl_::compose(wiring_, reading_hgl);
}
}  // namespace w_

namespace n_::observe_recent_departure_hgl
{
// observe_recent_departure(reading: i64) -> str (graph), module demo.windows, line 145
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.windows::observe_recent_departure"};
        return body_(wiring_, reading_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        ::hglrt::check_graph_body();
        const auto port_00_ = ::hgl::demo_hgl::windows_hgl::m_::w_::collect_recent_hgl(wiring_, reading_hgl);
        return ::hgl::demo_hgl::windows_hgl::m_::w_::recent_departure_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::observe_recent_departure_hgl
namespace w_
{
// observe_recent_departure(reading: i64) -> str (graph), module demo.windows, line 145
::hgraph::Port<::hgraph::TS<::hgraph::Str>> observe_recent_departure_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgl::demo_hgl::windows_hgl::m_::n_::observe_recent_departure_hgl::impl_::compose(wiring_, reading_hgl);
}
}  // namespace w_

namespace n_::collect_spanned_hgl
{
// collect_spanned(reading: i64) -> rolling_window<i64, 4us, 2us> (node), module demo.windows, line 163
struct impl_
{
    static constexpr auto name = "demo.windows::collect_spanned";

    static void eval([[maybe_unused]] ::hgraph::In<"reading", ::hgraph::TS<::hgraph::Int>> reading_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSWDuration<::hgraph::Int, 4, 2>> out_)
    {
        // The cycle's one arrival at the window (TYPE-11, END-5): each write holds
        // its value in place of the one before, and the last arrives when the
        // handlers have run.
        ::hglrt::WindowArrival<decltype(out_)> arrival_{out_};
        arrival_.run([&] {
            // when, line 164 (TIME-3)
            {
                arrival_.hold(::hglrt::checked_value(reading_hgl));
                return;
            }
        });
    }
};
}  // namespace n_::collect_spanned_hgl
namespace w_
{
// collect_spanned(reading: i64) -> rolling_window<i64, 4us, 2us> (node), module demo.windows, line 163
::hgraph::Port<::hgraph::TSWDuration<::hgraph::Int, 4, 2>> collect_spanned_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::windows_hgl::m_::n_::collect_spanned_hgl::impl_>(wiring_, reading_hgl);
}
}  // namespace w_

namespace n_::spanned_readiness_hgl
{
// spanned_readiness(probe: bool, readings: rolling_window<i64, 4us, 2us>) -> bool (node), module demo.windows, line 167
struct impl_
{
    static constexpr auto name = "demo.windows::spanned_readiness";

    static void eval([[maybe_unused]] ::hgraph::In<"probe", ::hgraph::TS<::hgraph::Bool>, ::hgraph::InputValidity::Unchecked> probe_hgl, [[maybe_unused]] ::hgraph::In<"readings", ::hgraph::TSWDuration<::hgraph::Int, 4, 2>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> readings_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 168 (TIME-3)
        if (::hglrt::fn_modified(probe_hgl))
        {
            out_.set(::hglrt::fn_all_valid(readings_hgl));
            return;
        }
    }
};
}  // namespace n_::spanned_readiness_hgl
namespace w_
{
// spanned_readiness(probe: bool, readings: rolling_window<i64, 4us, 2us>) -> bool (node), module demo.windows, line 167
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> spanned_readiness_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TSWDuration<::hgraph::Int, 4, 2>> readings_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::windows_hgl::m_::n_::spanned_readiness_hgl::impl_>(wiring_, probe_hgl, readings_hgl);
}
}  // namespace w_

namespace n_::recent_validity_hgl
{
// recent_validity(readings: rolling_window<i64, 3us, 1us>) -> bool (node), module demo.windows, line 171
struct impl_
{
    static constexpr auto name = "demo.windows::recent_validity";

    static void eval([[maybe_unused]] ::hgraph::In<"readings", ::hgraph::TSWDuration<::hgraph::Int, 3, 1>> readings_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 172 (TIME-3)
        if (::hglrt::fn_modified(readings_hgl))
        {
            out_.set(::hglrt::fn_valid(readings_hgl));
            return;
        }
    }
};
}  // namespace n_::recent_validity_hgl
namespace w_
{
// recent_validity(readings: rolling_window<i64, 3us, 1us>) -> bool (node), module demo.windows, line 171
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> recent_validity_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSWDuration<::hgraph::Int, 3, 1>> readings_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::windows_hgl::m_::n_::recent_validity_hgl::impl_>(wiring_, readings_hgl);
}
}  // namespace w_

namespace n_::observe_spanned_hgl
{
// observe_spanned(probe: bool, reading: i64) -> bool (graph), module demo.windows, line 175
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.windows::observe_spanned"};
        return body_(wiring_, probe_hgl, reading_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        ::hglrt::check_graph_body();
        const auto port_00_ = ::hgl::demo_hgl::windows_hgl::m_::w_::collect_spanned_hgl(wiring_, reading_hgl);
        return ::hgl::demo_hgl::windows_hgl::m_::w_::spanned_readiness_hgl(wiring_, probe_hgl, port_00_);
    }
};
}  // namespace n_::observe_spanned_hgl
namespace w_
{
// observe_spanned(probe: bool, reading: i64) -> bool (graph), module demo.windows, line 175
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> observe_spanned_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgl::demo_hgl::windows_hgl::m_::n_::observe_spanned_hgl::impl_::compose(wiring_, probe_hgl, reading_hgl);
}
}  // namespace w_

namespace n_::observe_recent_validity_hgl
{
// observe_recent_validity(reading: i64) -> bool (graph), module demo.windows, line 177
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.windows::observe_recent_validity"};
        return body_(wiring_, reading_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        ::hglrt::check_graph_body();
        const auto port_00_ = ::hgl::demo_hgl::windows_hgl::m_::w_::collect_recent_hgl(wiring_, reading_hgl);
        return ::hgl::demo_hgl::windows_hgl::m_::w_::recent_validity_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::observe_recent_validity_hgl
namespace w_
{
// observe_recent_validity(reading: i64) -> bool (graph), module demo.windows, line 177
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> observe_recent_validity_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgl::demo_hgl::windows_hgl::m_::n_::observe_recent_validity_hgl::impl_::compose(wiring_, reading_hgl);
}
}  // namespace w_

namespace n_::total_at_tick_hgl
{
// total_at_tick(readings: rolling_window<i64, 3us, 0s>) -> i64 (node), module demo.windows, line 189
struct impl_
{
    static constexpr auto name = "demo.windows::total_at_tick";

    static void eval([[maybe_unused]] ::hgraph::In<"readings", ::hgraph::TSWDuration<::hgraph::Int, 3, 0>> readings_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 190 (TIME-3)
        if (::hglrt::fn_modified(readings_hgl))
        {
            if (::hglrt::fn_all_valid(readings_hgl))
            {
                out_.set(::hgl::demo_hgl::windows_hgl::m_::total_hgl(::hglrt::window_value(readings_hgl)));
                return;
            }
            out_.set(::hglrt::neg__i64(1));
            return;
        }
    }
};
}  // namespace n_::total_at_tick_hgl
namespace w_
{
// total_at_tick(readings: rolling_window<i64, 3us, 0s>) -> i64 (node), module demo.windows, line 189
::hgraph::Port<::hgraph::TS<::hgraph::Int>> total_at_tick_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSWDuration<::hgraph::Int, 3, 0>> readings_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::windows_hgl::m_::n_::total_at_tick_hgl::impl_>(wiring_, readings_hgl);
}
}  // namespace w_

namespace n_::observe_total_hgl
{
// observe_total(reading: i64) -> i64 (graph), module demo.windows, line 196
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.windows::observe_total"};
        return body_(wiring_, reading_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        ::hglrt::check_graph_body();
        const auto port_00_ = ::hgl::demo_hgl::windows_hgl::m_::w_::collect_any_hgl(wiring_, reading_hgl);
        return ::hgl::demo_hgl::windows_hgl::m_::w_::total_at_tick_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::observe_total_hgl
namespace w_
{
// observe_total(reading: i64) -> i64 (graph), module demo.windows, line 196
::hgraph::Port<::hgraph::TS<::hgraph::Int>> observe_total_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgl::demo_hgl::windows_hgl::m_::n_::observe_total_hgl::impl_::compose(wiring_, reading_hgl);
}
}  // namespace w_

namespace n_::written_twice_hgl
{
// written_twice(reading: i64) -> rolling_window<i64, 2> (node), module demo.windows, line 210
struct impl_
{
    static constexpr auto name = "demo.windows::written_twice";

    static void eval([[maybe_unused]] ::hgraph::In<"reading", ::hgraph::TS<::hgraph::Int>> reading_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSW<::hgraph::Int, 2, 2>> out_)
    {
        // The cycle's one arrival at the window (TYPE-11, END-5): each write holds
        // its value in place of the one before, and the last arrives when the
        // handlers have run.
        ::hglrt::WindowArrival<decltype(out_)> arrival_{out_};
        arrival_.run([&] {
            // when, line 212 (TIME-3)
            {
                arrival_.hold(::hglrt::checked_value(reading_hgl));
                arrival_.hold(::hglrt::add__i64_i64(::hglrt::checked_value(reading_hgl), 10));
            }
        });
    }
};
}  // namespace n_::written_twice_hgl
namespace w_
{
// written_twice(reading: i64) -> rolling_window<i64, 2> (node), module demo.windows, line 210
::hgraph::Port<::hgraph::TSW<::hgraph::Int, 2, 2>> written_twice_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::windows_hgl::m_::n_::written_twice_hgl::impl_>(wiring_, reading_hgl);
}
}  // namespace w_

namespace n_::written_by_two_hgl
{
// written_by_two(reading: i64) -> rolling_window<i64, 2> (node), module demo.windows, line 219
struct impl_
{
    static constexpr auto name = "demo.windows::written_by_two";

    static void eval([[maybe_unused]] ::hgraph::In<"reading", ::hgraph::TS<::hgraph::Int>> reading_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSW<::hgraph::Int, 2, 2>> out_)
    {
        // The cycle's one arrival at the window (TYPE-11, END-5): each write holds
        // its value in place of the one before, and the last arrives when the
        // handlers have run.
        ::hglrt::WindowArrival<decltype(out_)> arrival_{out_};
        arrival_.run([&] {
            // when, line 221 (TIME-3)
            {
                arrival_.hold(::hglrt::checked_value(reading_hgl));
            }
            // when, line 222 (TIME-3)
            if (::hglrt::fn_modified(reading_hgl))
            {
                arrival_.hold(::hglrt::add__i64_i64(::hglrt::checked_value(reading_hgl), 10));
                return;
            }
        });
    }
};
}  // namespace n_::written_by_two_hgl
namespace w_
{
// written_by_two(reading: i64) -> rolling_window<i64, 2> (node), module demo.windows, line 219
::hgraph::Port<::hgraph::TSW<::hgraph::Int, 2, 2>> written_by_two_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::windows_hgl::m_::n_::written_by_two_hgl::impl_>(wiring_, reading_hgl);
}
}  // namespace w_

namespace n_::pair_held_hgl
{
// pair_held(readings: rolling_window<i64, 2>) -> list<i64> (node), module demo.windows, line 225
struct impl_
{
    static constexpr auto name = "demo.windows::pair_held";

    static void eval([[maybe_unused]] ::hgraph::In<"readings", ::hgraph::TSW<::hgraph::Int, 2, 2>> readings_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> out_)
    {
        // when, line 226 (TIME-3)
        if (::hglrt::fn_all_valid(readings_hgl))
        {
            ::hglrt::publish(out_, ::hglrt::window_value(readings_hgl));
            return;
        }
    }
};
}  // namespace n_::pair_held_hgl
namespace w_
{
// pair_held(readings: rolling_window<i64, 2>) -> list<i64> (node), module demo.windows, line 225
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> pair_held_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSW<::hgraph::Int, 2, 2>> readings_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::windows_hgl::m_::n_::pair_held_hgl::impl_>(wiring_, readings_hgl);
}
}  // namespace w_

namespace n_::pair_arrival_hgl
{
// pair_arrival(readings: rolling_window<i64, 2>) -> i64 (node), module demo.windows, line 229
struct impl_
{
    static constexpr auto name = "demo.windows::pair_arrival";

    static void eval([[maybe_unused]] ::hgraph::In<"readings", ::hgraph::TSW<::hgraph::Int, 2, 2>> readings_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 230 (TIME-3)
        if (::hglrt::fn_modified(readings_hgl))
        {
            out_.set(::hglrt::fn_delta_value(readings_hgl));
            return;
        }
    }
};
}  // namespace n_::pair_arrival_hgl
namespace w_
{
// pair_arrival(readings: rolling_window<i64, 2>) -> i64 (node), module demo.windows, line 229
::hgraph::Port<::hgraph::TS<::hgraph::Int>> pair_arrival_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSW<::hgraph::Int, 2, 2>> readings_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::windows_hgl::m_::n_::pair_arrival_hgl::impl_>(wiring_, readings_hgl);
}
}  // namespace w_

namespace n_::pair_departure_hgl
{
// pair_departure(readings: rolling_window<i64, 2>) -> str (node), module demo.windows, line 233
struct impl_
{
    static constexpr auto name = "demo.windows::pair_departure";

    static void eval([[maybe_unused]] ::hgraph::In<"readings", ::hgraph::TSW<::hgraph::Int, 2, 2>> readings_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_)
    {
        // when, line 234 (TIME-3)
        if (::hglrt::fn_modified(readings_hgl))
        {
            out_.set(::hgl::demo_hgl::windows_hgl::m_::value_or_code_hgl(::hglrt::fn_removed_value_checked(readings_hgl)));
            return;
        }
    }
};
}  // namespace n_::pair_departure_hgl
namespace w_
{
// pair_departure(readings: rolling_window<i64, 2>) -> str (node), module demo.windows, line 233
::hgraph::Port<::hgraph::TS<::hgraph::Str>> pair_departure_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSW<::hgraph::Int, 2, 2>> readings_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::windows_hgl::m_::n_::pair_departure_hgl::impl_>(wiring_, readings_hgl);
}
}  // namespace w_

namespace n_::held_twice_hgl
{
// held_twice(reading: i64) -> list<i64> (graph), module demo.windows, line 237
struct impl_
{
    static ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.windows::held_twice"};
        return body_(wiring_, reading_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        ::hglrt::check_graph_body();
        const auto port_00_ = ::hgl::demo_hgl::windows_hgl::m_::w_::written_twice_hgl(wiring_, reading_hgl);
        return ::hgl::demo_hgl::windows_hgl::m_::w_::pair_held_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::held_twice_hgl
namespace w_
{
// held_twice(reading: i64) -> list<i64> (graph), module demo.windows, line 237
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> held_twice_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgl::demo_hgl::windows_hgl::m_::n_::held_twice_hgl::impl_::compose(wiring_, reading_hgl);
}
}  // namespace w_

namespace n_::arrived_twice_hgl
{
// arrived_twice(reading: i64) -> i64 (graph), module demo.windows, line 239
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.windows::arrived_twice"};
        return body_(wiring_, reading_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        ::hglrt::check_graph_body();
        const auto port_00_ = ::hgl::demo_hgl::windows_hgl::m_::w_::written_twice_hgl(wiring_, reading_hgl);
        return ::hgl::demo_hgl::windows_hgl::m_::w_::pair_arrival_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::arrived_twice_hgl
namespace w_
{
// arrived_twice(reading: i64) -> i64 (graph), module demo.windows, line 239
::hgraph::Port<::hgraph::TS<::hgraph::Int>> arrived_twice_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgl::demo_hgl::windows_hgl::m_::n_::arrived_twice_hgl::impl_::compose(wiring_, reading_hgl);
}
}  // namespace w_

namespace n_::departed_twice_hgl
{
// departed_twice(reading: i64) -> str (graph), module demo.windows, line 241
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.windows::departed_twice"};
        return body_(wiring_, reading_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        ::hglrt::check_graph_body();
        const auto port_00_ = ::hgl::demo_hgl::windows_hgl::m_::w_::written_twice_hgl(wiring_, reading_hgl);
        return ::hgl::demo_hgl::windows_hgl::m_::w_::pair_departure_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::departed_twice_hgl
namespace w_
{
// departed_twice(reading: i64) -> str (graph), module demo.windows, line 241
::hgraph::Port<::hgraph::TS<::hgraph::Str>> departed_twice_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgl::demo_hgl::windows_hgl::m_::n_::departed_twice_hgl::impl_::compose(wiring_, reading_hgl);
}
}  // namespace w_

namespace n_::held_by_two_hgl
{
// held_by_two(reading: i64) -> list<i64> (graph), module demo.windows, line 243
struct impl_
{
    static ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.windows::held_by_two"};
        return body_(wiring_, reading_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        ::hglrt::check_graph_body();
        const auto port_00_ = ::hgl::demo_hgl::windows_hgl::m_::w_::written_by_two_hgl(wiring_, reading_hgl);
        return ::hgl::demo_hgl::windows_hgl::m_::w_::pair_held_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::held_by_two_hgl
namespace w_
{
// held_by_two(reading: i64) -> list<i64> (graph), module demo.windows, line 243
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> held_by_two_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgl::demo_hgl::windows_hgl::m_::n_::held_by_two_hgl::impl_::compose(wiring_, reading_hgl);
}
}  // namespace w_

namespace n_::departed_by_two_hgl
{
// departed_by_two(reading: i64) -> str (graph), module demo.windows, line 245
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.windows::departed_by_two"};
        return body_(wiring_, reading_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
    {
        ::hglrt::check_graph_body();
        const auto port_00_ = ::hgl::demo_hgl::windows_hgl::m_::w_::written_by_two_hgl(wiring_, reading_hgl);
        return ::hgl::demo_hgl::windows_hgl::m_::w_::pair_departure_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::departed_by_two_hgl
namespace w_
{
// departed_by_two(reading: i64) -> str (graph), module demo.windows, line 245
::hgraph::Port<::hgraph::TS<::hgraph::Str>> departed_by_two_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hgl::demo_hgl::windows_hgl::m_::n_::departed_by_two_hgl::impl_::compose(wiring_, reading_hgl);
}
}  // namespace w_

}  // namespace hgl::demo_hgl::windows_hgl::m_

namespace hgl::demo_hgl::windows_hgl::m_::t_
{

void valid_before_all_valid_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, true, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 1, 2};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::windows_hgl::m_::w_::observe_validity_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, true};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_016_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_09_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, true, true};
        const auto trace_011_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 1, 2};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_010_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_09_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_012_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_011_, start_));
        const auto argument_013_ = input_010_;
        const auto argument_014_ = input_012_;
        const auto port_015_ = ::hgl::demo_hgl::windows_hgl::m_::w_::observe_readiness_hgl(wiring_, argument_013_, argument_014_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_015_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_017_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, false, true};
        ::hglrt::testing::expect_same(left_016_, right_017_);
    }();
}

void a_read_before_all_valid_fails_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3, 4}, start_));
        const auto port_01_ = ::hgl::demo_hgl::windows_hgl::m_::w_::ready_total_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 3, 6, 9};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("value.unset_read", [&] {
        static_cast<void>(::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2}, start_));
        const auto port_05_ = ::hgl::demo_hgl::windows_hgl::m_::w_::early_total_hgl(wiring_, input_04_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_05_, ::hgraph::Str{::hglrt::testing::run_output});
    }));
    });
}

void a_read_into_a_result_gives_an_error_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3}, start_));
        const auto port_01_ = ::hgl::demo_hgl::windows_hgl::m_::w_::observe_checked_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"value.unset_read"}, ::hgraph::Str{"3"}, ::hgraph::Str{"6"}};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

void a_lifted_helper_waits_for_all_valid_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3, 4}, start_));
        const auto port_01_ = ::hgl::demo_hgl::windows_hgl::m_::w_::lifted_total_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 3, 6, 9};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

void a_full_window_of_ticks_pushes_out_its_oldest_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3, 4}, start_));
        const auto port_01_ = ::hgl::demo_hgl::windows_hgl::m_::w_::observe_arrival_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3, 4};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3, 4}, start_));
        const auto port_05_ = ::hgl::demo_hgl::windows_hgl::m_::w_::observe_departure_hgl(wiring_, input_04_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_05_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"value.unset_read"}, ::hgraph::Str{"value.unset_read"}, ::hgraph::Str{"value.unset_read"}, ::hgraph::Str{"1"}};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

void a_value_leaves_a_window_of_a_duration_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2}, start_));
        const auto port_01_ = ::hgl::demo_hgl::windows_hgl::m_::w_::observe_recent_readiness_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, ::std::nullopt, ::std::nullopt, false, false};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2, ::std::nullopt, ::std::nullopt, ::std::nullopt, 3}, start_));
        const auto port_05_ = ::hgl::demo_hgl::windows_hgl::m_::w_::observe_recent_arrival_hgl(wiring_, input_04_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_05_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"1"}, ::hgraph::Str{"2"}, ::std::nullopt, ::std::nullopt, ::hgraph::Str{"value.unset_read"}, ::hgraph::Str{"3"}, ::std::nullopt, ::std::nullopt, ::std::nullopt, ::hgraph::Str{"value.unset_read"}};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_08_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2, ::std::nullopt, ::std::nullopt, ::std::nullopt, 3}, start_));
        const auto port_09_ = ::hgl::demo_hgl::windows_hgl::m_::w_::observe_recent_departure_hgl(wiring_, input_08_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_09_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"value.unset_read"}, ::hgraph::Str{"value.unset_read"}, ::std::nullopt, ::std::nullopt, ::hgraph::Str{"1"}, ::hgraph::Str{"2"}, ::std::nullopt, ::std::nullopt, ::std::nullopt, ::hgraph::Str{"3"}};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_014_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_012_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2, ::std::nullopt, ::std::nullopt, ::std::nullopt, 3}, start_));
        const auto port_013_ = ::hgl::demo_hgl::windows_hgl::m_::w_::observe_recent_departure_hgl(wiring_, input_012_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_013_, ::hgraph::Str{::hglrt::testing::run_output});
    }, ::hglrt::testing::Bounds{.length = ::hgraph::TimeDelta{6}});
        const auto right_015_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"value.unset_read"}, ::hgraph::Str{"value.unset_read"}, ::std::nullopt, ::std::nullopt, ::hgraph::Str{"1"}, ::hgraph::Str{"2"}};
        ::hglrt::testing::expect_same(left_014_, right_015_);
    }();
}

void a_window_of_a_duration_falls_back_and_stays_valid_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, true, true, true, true, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3, ::std::nullopt, ::std::nullopt, ::std::nullopt};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::windows_hgl::m_::w_::observe_spanned_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, false, true, true, true, false};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_011_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_09_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        const auto port_010_ = ::hgl::demo_hgl::windows_hgl::m_::w_::observe_recent_validity_hgl(wiring_, input_09_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_010_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_012_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, ::std::nullopt, ::std::nullopt, ::std::nullopt, true};
        ::hglrt::testing::expect_same(left_011_, right_012_);
    }();
}

void a_window_is_recorded_and_replayed_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2}, start_));
        const auto port_01_ = ::hgl::demo_hgl::windows_hgl::m_::w_::collect_any_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1rolling_1window_1i64_1_13us_1_10us_1_1hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2}, start_));
        const auto port_05_ = ::hgl::demo_hgl::windows_hgl::m_::w_::observe_total_hgl(wiring_, input_04_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_05_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 3, ::std::nullopt, ::std::nullopt, 2, ::hglrt::neg__i64(1)};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TSWDuration<::hgraph::Int, 3, 0>> input_08_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1rolling_1window_1i64_1_13us_1_10us_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2}, start_));
        const auto port_09_ = ::hgl::demo_hgl::windows_hgl::m_::w_::total_at_tick_hgl(wiring_, input_08_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_09_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 3, ::std::nullopt, ::std::nullopt, 2, ::hglrt::neg__i64(1)};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
}

void the_last_write_of_a_cycle_arrives_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hglrt::list<::hgraph::Int>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3}, start_));
        const auto port_01_ = ::hgl::demo_hgl::windows_hgl::m_::w_::held_twice_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::list<::hgraph::Int>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::list<::hgraph::Int>>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1list_1i64_1_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hglrt::list<::hgraph::Int>>{::std::nullopt, ::hglrt::testing::Cell<::hglrt::list<::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{11, 12}}}, ::hglrt::testing::Cell<::hglrt::list<::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{12, 13}}}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_08_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_06_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3}, start_));
        const auto port_07_ = ::hgl::demo_hgl::windows_hgl::m_::w_::arrived_twice_hgl(wiring_, input_06_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_07_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_09_ = ::hglrt::testing::Dense<::hgraph::Int>{11, 12, 13};
        ::hglrt::testing::expect_same(left_08_, right_09_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_012_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_010_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3}, start_));
        const auto port_011_ = ::hgl::demo_hgl::windows_hgl::m_::w_::departed_twice_hgl(wiring_, input_010_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_011_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_013_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"value.unset_read"}, ::hgraph::Str{"value.unset_read"}, ::hgraph::Str{"11"}};
        ::hglrt::testing::expect_same(left_012_, right_013_);
    }();
}

void two_handlers_write_one_arrival_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hglrt::list<::hgraph::Int>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3}, start_));
        const auto port_01_ = ::hgl::demo_hgl::windows_hgl::m_::w_::held_by_two_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::list<::hgraph::Int>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::list<::hgraph::Int>>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1list_1i64_1_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hglrt::list<::hgraph::Int>>{::std::nullopt, ::hglrt::testing::Cell<::hglrt::list<::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{11, 12}}}, ::hglrt::testing::Cell<::hglrt::list<::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{12, 13}}}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_08_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_06_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2, 3}, start_));
        const auto port_07_ = ::hgl::demo_hgl::windows_hgl::m_::w_::departed_by_two_hgl(wiring_, input_06_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_07_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_09_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"value.unset_read"}, ::hgraph::Str{"value.unset_read"}, ::hgraph::Str{"11"}};
        ::hglrt::testing::expect_same(left_08_, right_09_);
    }();
}

}  // namespace hgl::demo_hgl::windows_hgl::m_::t_

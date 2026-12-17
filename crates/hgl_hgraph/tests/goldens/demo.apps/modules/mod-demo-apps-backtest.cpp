// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-apps-backtest.h"
#include "mod-core.h"
#include "mod-demo-apps.h"

namespace hgl::demo_hgl::apps_hgl::backtest_hgl::m_
{

// const limit: i64 (UNIT-13), module demo.apps.backtest, line 5
const ::hgraph::Int& limit_hgl()
{
    static const ::hgraph::Int value_ = 2;
    return value_;
}

}  // namespace hgl::demo_hgl::apps_hgl::backtest_hgl::m_

namespace hgl::demo_hgl::apps_hgl::backtest_hgl::m_
{

// The run statement of application demo.apps.backtest, line 12: `eval` (UNIT-14, RUN-1, RUN-3).
::hglrt::application::Output application_()
{
    ::hglrt::application::Store store_;
    [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{store_.view()};
    [&] { const ::hglrt::GlobalState& argument_00_ = global_state_hgl; const ::hgraph::Str argument_01_ = ::hgraph::Str{"limit"}; const ::hgraph::Int& argument_02_ = ::hgl::demo_hgl::apps_hgl::backtest_hgl::m_::limit_hgl(); return ::hglrt::put_GlobalState_str_V<::hgraph::Int>(argument_00_, ::hglrt::checked_store_key(argument_01_), argument_02_); }();
    const ::hglrt::testing::Bounds bounds_ = ::hglrt::testing::Bounds{};
    return ::hglrt::application::run<::hgraph::Int>(store_, [&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto port_03_ = ::hgl::demo_hgl::apps_hgl::m_::w_::bounded_hgl(wiring_, ::hglrt::list<::hgraph::Int>{1, 2, 3});
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_03_, ::hgraph::Str{::hglrt::testing::run_output});
    }, bounds_, ::hglrt::testing::Mode::simulation);
}

}  // namespace hgl::demo_hgl::apps_hgl::backtest_hgl::m_

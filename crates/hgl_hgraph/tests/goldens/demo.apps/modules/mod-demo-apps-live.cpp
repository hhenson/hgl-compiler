// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-apps-live.h"
#include "mod-demo-apps.h"

namespace hgl::demo_hgl::apps_hgl::live_hgl::m_
{

// The run statement of application demo.apps.live, line 7: `run` (UNIT-14, RUN-1, RUN-3).
::hglrt::application::Output application_()
{
    ::hglrt::application::Store store_;
    [[maybe_unused]] const ::hglrt::RunConfig run_config_hgl = ::hglrt::RunConfig{::hglrt::RunConfig::Fields{.length = ::hgraph::TimeDelta{200000}}};
    const ::hglrt::testing::Bounds bounds_ = ::hglrt::testing::Bounds{.start = run_config_hgl.start(), .end = run_config_hgl.end(), .length = run_config_hgl.length()};
    return ::hglrt::application::run(store_, [&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        ::hgl::demo_hgl::apps_hgl::m_::w_::quiet_hgl(wiring_, ::hglrt::list<::hgraph::Int>{1, 2});
    }, bounds_, ::hglrt::testing::Mode::real_time);
}

}  // namespace hgl::demo_hgl::apps_hgl::live_hgl::m_

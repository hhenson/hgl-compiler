// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-store-unbuilt.h"
#include "mod-core.h"
#include "mod-demo-store.h"

namespace hgl::demo_hgl::store_hgl::unbuilt_hgl::m_
{

// The run statement of application demo.store.unbuilt, line 6: `eval` (UNIT-14, RUN-1, RUN-3).
::hglrt::application::Output application_()
{
    ::hglrt::application::Store store_;
    const ::hglrt::testing::Bounds bounds_ = ::hglrt::testing::Bounds{};
    return ::hglrt::application::run<::hgraph::Int>(store_, [&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto port_00_ = ::hgl::demo_hgl::store_hgl::m_::w_::read_at_build_hgl(wiring_, ::hglrt::list<::hgraph::Int>{1, 2});
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_00_, ::hgraph::Str{::hglrt::testing::run_output});
    }, bounds_, ::hglrt::testing::Mode::simulation);
}

}  // namespace hgl::demo_hgl::store_hgl::unbuilt_hgl::m_

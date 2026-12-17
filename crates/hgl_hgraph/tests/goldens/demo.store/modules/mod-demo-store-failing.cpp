// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-store-failing.h"
#include "mod-core.h"
#include "mod-demo-store.h"

namespace hgl::demo_hgl::store_hgl::failing_hgl::m_
{

// bad() -> i64 (`const fn`), module demo.store.failing, line 5
::hgraph::Int bad_hgl()
{
    [[maybe_unused]] const ::hglrt::list<::hgraph::Int> l_hgl = ::hglrt::list<::hgraph::Int>{1};
    return ::hglrt::item(l_hgl, 3);
}

}  // namespace hgl::demo_hgl::store_hgl::failing_hgl::m_

namespace hgl::demo_hgl::store_hgl::failing_hgl::m_
{

// The run statement of application demo.store.failing, line 14: `eval` (UNIT-14, RUN-1, RUN-3).
::hglrt::application::Output application_()
{
    ::hglrt::application::Store store_;
    [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{store_.view()};
    [&] { const ::hglrt::GlobalState& argument_00_ = global_state_hgl; const ::hgraph::Str argument_01_ = ::hgraph::Str{"base"}; const ::hgl::demo_hgl::store_hgl::m_::Quote_hgl argument_02_ = ::hgl::demo_hgl::store_hgl::m_::Quote_hgl{::hgl::demo_hgl::store_hgl::failing_hgl::m_::bad_hgl(), 1}; return ::hglrt::put_GlobalState_str_V<::hgl::demo_hgl::store_hgl::m_::Quote_hgl>(argument_00_, ::hglrt::checked_store_key(argument_01_), argument_02_); }();
    const ::hglrt::testing::Bounds bounds_ = ::hglrt::testing::Bounds{};
    return ::hglrt::application::run<::hgl::demo_hgl::store_hgl::m_::Quote_hgl>(store_, [&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto port_03_ = ::hgl::demo_hgl::store_hgl::m_::w_::quotes_hgl(wiring_, ::hglrt::list<::hgraph::Int>{1, 2});
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1demo_1store_1_1Quote_1hgl(wiring_, port_03_, ::hgraph::Str{::hglrt::testing::run_output});
    }, bounds_, ::hglrt::testing::Mode::simulation);
}

}  // namespace hgl::demo_hgl::store_hgl::failing_hgl::m_

// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-apps.h"
#include "mod-core.h"

namespace hgl::demo_hgl::apps_hgl::m_::t_
{

void the_store_is_set_where_the_graph_is_built_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_00_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, ::hgl::demo_hgl::apps_hgl::m_::w_::seeded_hgl(wiring_, 2, ::hglrt::list<::hgraph::Int>{1, 2, 3}), ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_01_ = ::hglrt::testing::Timed<::hgraph::Int>{{{::hglrt::testing::TraceKey{::hgraph::TimeDelta{2000000}}, 1}, {::hglrt::testing::TraceKey{::hgraph::TimeDelta{4000000}}, 2}}};
        ::hglrt::testing::expect_same(left_00_, right_01_);
    }();
}

}  // namespace hgl::demo_hgl::apps_hgl::m_::t_

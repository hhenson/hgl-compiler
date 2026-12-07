// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include <hglrt/host.h>

// Names this file writes, which no macro of a header above takes.
#undef aliases_share_the_run_store_within_one_child
#undef an_unselected_child_does_not_read_the_store
#undef child_start
#undef demo
#undef different_arms_use_the_same_run_store
#undef selected_child_can_write_without_a_result
#undef selected_graph_call_composes_on_the_live_store
#undef selected_lowered_graphs_compose_on_the_live_store
#undef selected_switch_branch_orders_its_start
#undef selected_test_scoped_graph
#undef specialized_failure_waits_for_selection
#undef store
#undef store_aliases_keep_the_capability_type
#undef store_read_selects_wiring_on_each_activation
#undef writes_before_dependent_start_on_each_selection

namespace hgl::demo::store::child_start::m_::t_
{
void writes_before_dependent_start_on_each_selection();
void selected_switch_branch_orders_its_start();
void selected_child_can_write_without_a_result();
void an_unselected_child_does_not_read_the_store();
void store_aliases_keep_the_capability_type();
void different_arms_use_the_same_run_store();
void aliases_share_the_run_store_within_one_child();
void store_read_selects_wiring_on_each_activation();
void selected_graph_call_composes_on_the_live_store();
void selected_lowered_graphs_compose_on_the_live_store();
void specialized_failure_waits_for_selection();
void selected_test_scoped_graph();
}  // namespace hgl::demo::store::child_start::m_::t_

namespace
{
// Each test, by its identity, `module.path::name` (TST-15).
const ::hglrt::testing::Registration test_0{"demo.store.child_start::writes_before_dependent_start_on_each_selection", &::hgl::demo::store::child_start::m_::t_::writes_before_dependent_start_on_each_selection};
const ::hglrt::testing::Registration test_1{"demo.store.child_start::selected_switch_branch_orders_its_start", &::hgl::demo::store::child_start::m_::t_::selected_switch_branch_orders_its_start};
const ::hglrt::testing::Registration test_2{"demo.store.child_start::selected_child_can_write_without_a_result", &::hgl::demo::store::child_start::m_::t_::selected_child_can_write_without_a_result};
const ::hglrt::testing::Registration test_3{"demo.store.child_start::an_unselected_child_does_not_read_the_store", &::hgl::demo::store::child_start::m_::t_::an_unselected_child_does_not_read_the_store};
const ::hglrt::testing::Registration test_4{"demo.store.child_start::store_aliases_keep_the_capability_type", &::hgl::demo::store::child_start::m_::t_::store_aliases_keep_the_capability_type};
const ::hglrt::testing::Registration test_5{"demo.store.child_start::different_arms_use_the_same_run_store", &::hgl::demo::store::child_start::m_::t_::different_arms_use_the_same_run_store};
const ::hglrt::testing::Registration test_6{"demo.store.child_start::aliases_share_the_run_store_within_one_child", &::hgl::demo::store::child_start::m_::t_::aliases_share_the_run_store_within_one_child};
const ::hglrt::testing::Registration test_7{"demo.store.child_start::store_read_selects_wiring_on_each_activation", &::hgl::demo::store::child_start::m_::t_::store_read_selects_wiring_on_each_activation};
const ::hglrt::testing::Registration test_8{"demo.store.child_start::selected_graph_call_composes_on_the_live_store", &::hgl::demo::store::child_start::m_::t_::selected_graph_call_composes_on_the_live_store};
const ::hglrt::testing::Registration test_9{"demo.store.child_start::selected_lowered_graphs_compose_on_the_live_store", &::hgl::demo::store::child_start::m_::t_::selected_lowered_graphs_compose_on_the_live_store};
const ::hglrt::testing::Registration test_10{"demo.store.child_start::specialized_failure_waits_for_selection", &::hgl::demo::store::child_start::m_::t_::specialized_failure_waits_for_selection};
const ::hglrt::testing::Registration test_11{"demo.store.child_start::selected_test_scoped_graph", &::hgl::demo::store::child_start::m_::t_::selected_test_scoped_graph};
}  // namespace

int main(int argc, char **argv)
{
    return ::hglrt::testing::main(argc, argv);
}

// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include <hglrt/host.h>

namespace hgl::demo_hgl::store_hgl::child_start_hgl::m_::t_
{
void writes_once_before_the_run_hgl();
void a_switch_arm_writes_before_the_run_hgl();
void an_arm_can_write_without_a_result_hgl();
void an_unselected_arm_reads_the_store_hgl();
void store_aliases_keep_the_capability_type_hgl();
void different_arms_use_the_same_run_store_hgl();
void aliases_share_the_run_store_within_one_child_hgl();
void a_store_read_chooses_the_wiring_once_hgl();
void a_graph_called_in_an_arm_uses_the_run_store_hgl();
void lowered_graphs_in_an_arm_use_the_run_store_hgl();
void a_specialized_failure_does_not_wait_for_selection_hgl();
void selected_test_scoped_graph_hgl();
}  // namespace hgl::demo_hgl::store_hgl::child_start_hgl::m_::t_

namespace
{
// Each test, by its identity, `module.path::name` (TST-15).
const ::hglrt::testing::Registration test_0_{"demo.store.child_start::writes_once_before_the_run", &::hgl::demo_hgl::store_hgl::child_start_hgl::m_::t_::writes_once_before_the_run_hgl};
const ::hglrt::testing::Registration test_1_{"demo.store.child_start::a_switch_arm_writes_before_the_run", &::hgl::demo_hgl::store_hgl::child_start_hgl::m_::t_::a_switch_arm_writes_before_the_run_hgl};
const ::hglrt::testing::Registration test_2_{"demo.store.child_start::an_arm_can_write_without_a_result", &::hgl::demo_hgl::store_hgl::child_start_hgl::m_::t_::an_arm_can_write_without_a_result_hgl};
const ::hglrt::testing::Registration test_3_{"demo.store.child_start::an_unselected_arm_reads_the_store", &::hgl::demo_hgl::store_hgl::child_start_hgl::m_::t_::an_unselected_arm_reads_the_store_hgl};
const ::hglrt::testing::Registration test_4_{"demo.store.child_start::store_aliases_keep_the_capability_type", &::hgl::demo_hgl::store_hgl::child_start_hgl::m_::t_::store_aliases_keep_the_capability_type_hgl};
const ::hglrt::testing::Registration test_5_{"demo.store.child_start::different_arms_use_the_same_run_store", &::hgl::demo_hgl::store_hgl::child_start_hgl::m_::t_::different_arms_use_the_same_run_store_hgl};
const ::hglrt::testing::Registration test_6_{"demo.store.child_start::aliases_share_the_run_store_within_one_child", &::hgl::demo_hgl::store_hgl::child_start_hgl::m_::t_::aliases_share_the_run_store_within_one_child_hgl};
const ::hglrt::testing::Registration test_7_{"demo.store.child_start::a_store_read_chooses_the_wiring_once", &::hgl::demo_hgl::store_hgl::child_start_hgl::m_::t_::a_store_read_chooses_the_wiring_once_hgl};
const ::hglrt::testing::Registration test_8_{"demo.store.child_start::a_graph_called_in_an_arm_uses_the_run_store", &::hgl::demo_hgl::store_hgl::child_start_hgl::m_::t_::a_graph_called_in_an_arm_uses_the_run_store_hgl};
const ::hglrt::testing::Registration test_9_{"demo.store.child_start::lowered_graphs_in_an_arm_use_the_run_store", &::hgl::demo_hgl::store_hgl::child_start_hgl::m_::t_::lowered_graphs_in_an_arm_use_the_run_store_hgl};
const ::hglrt::testing::Registration test_10_{"demo.store.child_start::a_specialized_failure_does_not_wait_for_selection", &::hgl::demo_hgl::store_hgl::child_start_hgl::m_::t_::a_specialized_failure_does_not_wait_for_selection_hgl};
const ::hglrt::testing::Registration test_11_{"demo.store.child_start::selected_test_scoped_graph", &::hgl::demo_hgl::store_hgl::child_start_hgl::m_::t_::selected_test_scoped_graph_hgl};
}  // namespace

int main(int argc, char **argv)
{
    return ::hglrt::testing::main(argc, argv);
}

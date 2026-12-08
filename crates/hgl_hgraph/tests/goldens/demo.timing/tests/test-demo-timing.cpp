// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include <hglrt/host.h>

namespace hgl::demo_hgl::timing_hgl::m_::t_
{
void a_scheduler_wakes_a_node_with_no_input_hgl();
void a_wake_can_coincide_with_an_input_hgl();
void an_empty_selection_is_true_where_it_is_selected_hgl();
void scheduled_is_read_as_a_value_hgl();
void the_wake_delivered_is_pending_no_longer_hgl();
void a_wake_before_now_is_dropped_hgl();
void a_zero_duration_outside_start_fails_hgl();
void an_alarm_wakes_a_node_hgl();
void an_alarm_keeps_its_wake_when_an_input_ticks_first_hgl();
void asking_an_alarm_again_keeps_the_earliest_hgl();
void an_alarm_beside_a_passive_input_hgl();
void an_alarm_wake_that_lands_with_an_input_is_the_inputs_hgl();
void a_source_reads_its_clock_when_it_runs_hgl();
void absolute_targets_before_at_and_after_the_start_hgl();
void a_resumed_source_keeps_its_locals_until_it_returns_hgl();
void a_source_keeps_its_cache_and_state_hgl();
void a_run_configuration_is_given_in_braces_hgl();
}  // namespace hgl::demo_hgl::timing_hgl::m_::t_

namespace
{
// Each test, by its identity, `module.path::name` (TST-15).
const ::hglrt::testing::Registration test_0_{"demo.timing::a_scheduler_wakes_a_node_with_no_input", &::hgl::demo_hgl::timing_hgl::m_::t_::a_scheduler_wakes_a_node_with_no_input_hgl};
const ::hglrt::testing::Registration test_1_{"demo.timing::a_wake_can_coincide_with_an_input", &::hgl::demo_hgl::timing_hgl::m_::t_::a_wake_can_coincide_with_an_input_hgl};
const ::hglrt::testing::Registration test_2_{"demo.timing::an_empty_selection_is_true_where_it_is_selected", &::hgl::demo_hgl::timing_hgl::m_::t_::an_empty_selection_is_true_where_it_is_selected_hgl};
const ::hglrt::testing::Registration test_3_{"demo.timing::scheduled_is_read_as_a_value", &::hgl::demo_hgl::timing_hgl::m_::t_::scheduled_is_read_as_a_value_hgl};
const ::hglrt::testing::Registration test_4_{"demo.timing::the_wake_delivered_is_pending_no_longer", &::hgl::demo_hgl::timing_hgl::m_::t_::the_wake_delivered_is_pending_no_longer_hgl};
const ::hglrt::testing::Registration test_5_{"demo.timing::a_wake_before_now_is_dropped", &::hgl::demo_hgl::timing_hgl::m_::t_::a_wake_before_now_is_dropped_hgl};
const ::hglrt::testing::Registration test_6_{"demo.timing::a_zero_duration_outside_start_fails", &::hgl::demo_hgl::timing_hgl::m_::t_::a_zero_duration_outside_start_fails_hgl};
const ::hglrt::testing::Registration test_7_{"demo.timing::an_alarm_wakes_a_node", &::hgl::demo_hgl::timing_hgl::m_::t_::an_alarm_wakes_a_node_hgl};
const ::hglrt::testing::Registration test_8_{"demo.timing::an_alarm_keeps_its_wake_when_an_input_ticks_first", &::hgl::demo_hgl::timing_hgl::m_::t_::an_alarm_keeps_its_wake_when_an_input_ticks_first_hgl};
const ::hglrt::testing::Registration test_9_{"demo.timing::asking_an_alarm_again_keeps_the_earliest", &::hgl::demo_hgl::timing_hgl::m_::t_::asking_an_alarm_again_keeps_the_earliest_hgl};
const ::hglrt::testing::Registration test_10_{"demo.timing::an_alarm_beside_a_passive_input", &::hgl::demo_hgl::timing_hgl::m_::t_::an_alarm_beside_a_passive_input_hgl};
const ::hglrt::testing::Registration test_11_{"demo.timing::an_alarm_wake_that_lands_with_an_input_is_the_inputs", &::hgl::demo_hgl::timing_hgl::m_::t_::an_alarm_wake_that_lands_with_an_input_is_the_inputs_hgl};
const ::hglrt::testing::Registration test_12_{"demo.timing::a_source_reads_its_clock_when_it_runs", &::hgl::demo_hgl::timing_hgl::m_::t_::a_source_reads_its_clock_when_it_runs_hgl};
const ::hglrt::testing::Registration test_13_{"demo.timing::absolute_targets_before_at_and_after_the_start", &::hgl::demo_hgl::timing_hgl::m_::t_::absolute_targets_before_at_and_after_the_start_hgl};
const ::hglrt::testing::Registration test_14_{"demo.timing::a_resumed_source_keeps_its_locals_until_it_returns", &::hgl::demo_hgl::timing_hgl::m_::t_::a_resumed_source_keeps_its_locals_until_it_returns_hgl};
const ::hglrt::testing::Registration test_15_{"demo.timing::a_source_keeps_its_cache_and_state", &::hgl::demo_hgl::timing_hgl::m_::t_::a_source_keeps_its_cache_and_state_hgl};
const ::hglrt::testing::Registration test_16_{"demo.timing::a_run_configuration_is_given_in_braces", &::hgl::demo_hgl::timing_hgl::m_::t_::a_run_configuration_is_given_in_braces_hgl};
}  // namespace

int main(int argc, char **argv)
{
    return ::hglrt::testing::main(argc, argv);
}

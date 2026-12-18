// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include <hglrt/host.h>

namespace hgl::demo_hgl::control_hgl::m_::t_
{
void a_conditional_child_restarts_only_after_leaving_its_branch_hgl();
void a_branch_runs_once_with_the_values_held_when_it_starts_hgl();
void an_outer_producer_keeps_its_lifetime_across_branches_hgl();
void an_early_return_skips_the_continuation_hgl();
void a_switch_forwards_the_selected_connection_hgl();
void a_probe_reads_a_selected_producer_that_stayed_quiet_hgl();
void an_outputless_branch_runs_only_while_selected_hgl();
void an_else_if_chain_selects_in_order_hgl();
void a_branch_reads_ordinary_values_hgl();
void a_var_keeps_its_binding_where_the_branch_does_not_assign_it_hgl();
void a_var_with_no_value_is_given_one_by_each_branch_hgl();
void a_switch_returns_from_a_case_or_goes_on_hgl();
void a_lifted_condition_selects_hgl();
void a_return_under_a_wiring_time_if_has_its_continuation_hgl();
void a_let_of_a_returning_if_returns_or_goes_on_hgl();
void a_switch_with_no_default_runs_a_case_each_value_has_hgl();
void a_branch_in_an_unrolled_loop_is_configured_for_its_pass_hgl();
void a_wiring_time_if_composes_one_branch_hgl();
void a_returning_argument_skips_the_call_hgl();
void a_bare_return_skips_what_follows_hgl();
}  // namespace hgl::demo_hgl::control_hgl::m_::t_

namespace
{
// Each test, by its identity, `module.path::name` (TST-15).
const ::hglrt::testing::Registration test_0_{"demo.control::a_conditional_child_restarts_only_after_leaving_its_branch", &::hgl::demo_hgl::control_hgl::m_::t_::a_conditional_child_restarts_only_after_leaving_its_branch_hgl};
const ::hglrt::testing::Registration test_1_{"demo.control::a_branch_runs_once_with_the_values_held_when_it_starts", &::hgl::demo_hgl::control_hgl::m_::t_::a_branch_runs_once_with_the_values_held_when_it_starts_hgl};
const ::hglrt::testing::Registration test_2_{"demo.control::an_outer_producer_keeps_its_lifetime_across_branches", &::hgl::demo_hgl::control_hgl::m_::t_::an_outer_producer_keeps_its_lifetime_across_branches_hgl};
const ::hglrt::testing::Registration test_3_{"demo.control::an_early_return_skips_the_continuation", &::hgl::demo_hgl::control_hgl::m_::t_::an_early_return_skips_the_continuation_hgl};
const ::hglrt::testing::Registration test_4_{"demo.control::a_switch_forwards_the_selected_connection", &::hgl::demo_hgl::control_hgl::m_::t_::a_switch_forwards_the_selected_connection_hgl};
const ::hglrt::testing::Registration test_5_{"demo.control::a_probe_reads_a_selected_producer_that_stayed_quiet", &::hgl::demo_hgl::control_hgl::m_::t_::a_probe_reads_a_selected_producer_that_stayed_quiet_hgl};
const ::hglrt::testing::Registration test_6_{"demo.control::an_outputless_branch_runs_only_while_selected", &::hgl::demo_hgl::control_hgl::m_::t_::an_outputless_branch_runs_only_while_selected_hgl};
const ::hglrt::testing::Registration test_7_{"demo.control::an_else_if_chain_selects_in_order", &::hgl::demo_hgl::control_hgl::m_::t_::an_else_if_chain_selects_in_order_hgl};
const ::hglrt::testing::Registration test_8_{"demo.control::a_branch_reads_ordinary_values", &::hgl::demo_hgl::control_hgl::m_::t_::a_branch_reads_ordinary_values_hgl};
const ::hglrt::testing::Registration test_9_{"demo.control::a_var_keeps_its_binding_where_the_branch_does_not_assign_it", &::hgl::demo_hgl::control_hgl::m_::t_::a_var_keeps_its_binding_where_the_branch_does_not_assign_it_hgl};
const ::hglrt::testing::Registration test_10_{"demo.control::a_var_with_no_value_is_given_one_by_each_branch", &::hgl::demo_hgl::control_hgl::m_::t_::a_var_with_no_value_is_given_one_by_each_branch_hgl};
const ::hglrt::testing::Registration test_11_{"demo.control::a_switch_returns_from_a_case_or_goes_on", &::hgl::demo_hgl::control_hgl::m_::t_::a_switch_returns_from_a_case_or_goes_on_hgl};
const ::hglrt::testing::Registration test_12_{"demo.control::a_lifted_condition_selects", &::hgl::demo_hgl::control_hgl::m_::t_::a_lifted_condition_selects_hgl};
const ::hglrt::testing::Registration test_13_{"demo.control::a_return_under_a_wiring_time_if_has_its_continuation", &::hgl::demo_hgl::control_hgl::m_::t_::a_return_under_a_wiring_time_if_has_its_continuation_hgl};
const ::hglrt::testing::Registration test_14_{"demo.control::a_let_of_a_returning_if_returns_or_goes_on", &::hgl::demo_hgl::control_hgl::m_::t_::a_let_of_a_returning_if_returns_or_goes_on_hgl};
const ::hglrt::testing::Registration test_15_{"demo.control::a_switch_with_no_default_runs_a_case_each_value_has", &::hgl::demo_hgl::control_hgl::m_::t_::a_switch_with_no_default_runs_a_case_each_value_has_hgl};
const ::hglrt::testing::Registration test_16_{"demo.control::a_branch_in_an_unrolled_loop_is_configured_for_its_pass", &::hgl::demo_hgl::control_hgl::m_::t_::a_branch_in_an_unrolled_loop_is_configured_for_its_pass_hgl};
const ::hglrt::testing::Registration test_17_{"demo.control::a_wiring_time_if_composes_one_branch", &::hgl::demo_hgl::control_hgl::m_::t_::a_wiring_time_if_composes_one_branch_hgl};
const ::hglrt::testing::Registration test_18_{"demo.control::a_returning_argument_skips_the_call", &::hgl::demo_hgl::control_hgl::m_::t_::a_returning_argument_skips_the_call_hgl};
const ::hglrt::testing::Registration test_19_{"demo.control::a_bare_return_skips_what_follows", &::hgl::demo_hgl::control_hgl::m_::t_::a_bare_return_skips_what_follows_hgl};
}  // namespace

int main(int argc, char **argv)
{
    return ::hglrt::testing::main(argc, argv);
}

// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include <hglrt/host.h>

namespace hgl::demo_hgl::windows_hgl::m_::t_
{
void valid_before_all_valid_hgl();
void a_read_before_all_valid_fails_hgl();
void a_read_into_a_result_gives_an_error_hgl();
void a_lifted_helper_waits_for_all_valid_hgl();
void a_full_window_of_ticks_pushes_out_its_oldest_hgl();
void a_value_leaves_a_window_of_a_duration_hgl();
void a_window_of_a_duration_falls_back_and_stays_valid_hgl();
void a_window_is_recorded_and_replayed_hgl();
void the_last_write_of_a_cycle_arrives_hgl();
void two_handlers_write_one_arrival_hgl();
}  // namespace hgl::demo_hgl::windows_hgl::m_::t_

namespace
{
// Each test, by its identity, `module.path::name` (TST-15).
const ::hglrt::testing::Registration test_0_{"demo.windows::valid_before_all_valid", &::hgl::demo_hgl::windows_hgl::m_::t_::valid_before_all_valid_hgl};
const ::hglrt::testing::Registration test_1_{"demo.windows::a_read_before_all_valid_fails", &::hgl::demo_hgl::windows_hgl::m_::t_::a_read_before_all_valid_fails_hgl};
const ::hglrt::testing::Registration test_2_{"demo.windows::a_read_into_a_result_gives_an_error", &::hgl::demo_hgl::windows_hgl::m_::t_::a_read_into_a_result_gives_an_error_hgl};
const ::hglrt::testing::Registration test_3_{"demo.windows::a_lifted_helper_waits_for_all_valid", &::hgl::demo_hgl::windows_hgl::m_::t_::a_lifted_helper_waits_for_all_valid_hgl};
const ::hglrt::testing::Registration test_4_{"demo.windows::a_full_window_of_ticks_pushes_out_its_oldest", &::hgl::demo_hgl::windows_hgl::m_::t_::a_full_window_of_ticks_pushes_out_its_oldest_hgl};
const ::hglrt::testing::Registration test_5_{"demo.windows::a_value_leaves_a_window_of_a_duration", &::hgl::demo_hgl::windows_hgl::m_::t_::a_value_leaves_a_window_of_a_duration_hgl};
const ::hglrt::testing::Registration test_6_{"demo.windows::a_window_of_a_duration_falls_back_and_stays_valid", &::hgl::demo_hgl::windows_hgl::m_::t_::a_window_of_a_duration_falls_back_and_stays_valid_hgl};
const ::hglrt::testing::Registration test_7_{"demo.windows::a_window_is_recorded_and_replayed", &::hgl::demo_hgl::windows_hgl::m_::t_::a_window_is_recorded_and_replayed_hgl};
const ::hglrt::testing::Registration test_8_{"demo.windows::the_last_write_of_a_cycle_arrives", &::hgl::demo_hgl::windows_hgl::m_::t_::the_last_write_of_a_cycle_arrives_hgl};
const ::hglrt::testing::Registration test_9_{"demo.windows::two_handlers_write_one_arrival", &::hgl::demo_hgl::windows_hgl::m_::t_::two_handlers_write_one_arrival_hgl};
}  // namespace

int main(int argc, char **argv)
{
    return ::hglrt::testing::main(argc, argv);
}

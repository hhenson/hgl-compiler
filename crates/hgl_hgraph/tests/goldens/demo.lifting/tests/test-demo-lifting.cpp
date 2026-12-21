// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include <hglrt/host.h>

namespace hgl::demo_hgl::lifting_hgl::m_::t_
{
void a_default_binds_until_its_input_publishes_hgl();
void an_evals_configuration_is_evaluated_once_hgl();
void a_sink_fails_and_a_capture_of_it_publishes_the_error_hgl();
void a_failure_and_a_returned_error_are_told_apart_hgl();
void a_capture_keeps_the_child_live_hgl();
void an_earlier_write_stands_hgl();
void results_and_errors_are_traces_hgl();
void direct_error_properties_hgl();
void a_connection_of_i64_is_one_of_i64_nullable_hgl();
void a_raised_error_keeps_its_provenance_hgl();
void tag_tests_of_a_connection_hgl();
}  // namespace hgl::demo_hgl::lifting_hgl::m_::t_

namespace
{
// Each test, by its identity, `module.path::name` (TST-15).
const ::hglrt::testing::Registration test_0_{"demo.lifting::a_default_binds_until_its_input_publishes", &::hgl::demo_hgl::lifting_hgl::m_::t_::a_default_binds_until_its_input_publishes_hgl};
const ::hglrt::testing::Registration test_1_{"demo.lifting::an_evals_configuration_is_evaluated_once", &::hgl::demo_hgl::lifting_hgl::m_::t_::an_evals_configuration_is_evaluated_once_hgl};
const ::hglrt::testing::Registration test_2_{"demo.lifting::a_sink_fails_and_a_capture_of_it_publishes_the_error", &::hgl::demo_hgl::lifting_hgl::m_::t_::a_sink_fails_and_a_capture_of_it_publishes_the_error_hgl};
const ::hglrt::testing::Registration test_3_{"demo.lifting::a_failure_and_a_returned_error_are_told_apart", &::hgl::demo_hgl::lifting_hgl::m_::t_::a_failure_and_a_returned_error_are_told_apart_hgl};
const ::hglrt::testing::Registration test_4_{"demo.lifting::a_capture_keeps_the_child_live", &::hgl::demo_hgl::lifting_hgl::m_::t_::a_capture_keeps_the_child_live_hgl};
const ::hglrt::testing::Registration test_5_{"demo.lifting::an_earlier_write_stands", &::hgl::demo_hgl::lifting_hgl::m_::t_::an_earlier_write_stands_hgl};
const ::hglrt::testing::Registration test_6_{"demo.lifting::results_and_errors_are_traces", &::hgl::demo_hgl::lifting_hgl::m_::t_::results_and_errors_are_traces_hgl};
const ::hglrt::testing::Registration test_7_{"demo.lifting::direct_error_properties", &::hgl::demo_hgl::lifting_hgl::m_::t_::direct_error_properties_hgl};
const ::hglrt::testing::Registration test_8_{"demo.lifting::a_connection_of_i64_is_one_of_i64_nullable", &::hgl::demo_hgl::lifting_hgl::m_::t_::a_connection_of_i64_is_one_of_i64_nullable_hgl};
const ::hglrt::testing::Registration test_9_{"demo.lifting::a_raised_error_keeps_its_provenance", &::hgl::demo_hgl::lifting_hgl::m_::t_::a_raised_error_keeps_its_provenance_hgl};
const ::hglrt::testing::Registration test_10_{"demo.lifting::tag_tests_of_a_connection", &::hgl::demo_hgl::lifting_hgl::m_::t_::tag_tests_of_a_connection_hgl};
}  // namespace

int main(int argc, char **argv)
{
    return ::hglrt::testing::main(argc, argv);
}

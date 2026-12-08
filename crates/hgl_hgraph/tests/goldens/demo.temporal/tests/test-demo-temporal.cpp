// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include <hglrt/host.h>

namespace hgl::demo_hgl::temporal_hgl::m_::t_
{
void adds_one_hgl();
void handlers_run_in_order_hgl();
void sources_and_constants_hgl();
void the_clock_is_read_hgl();
void an_outputless_target_runs_hgl();
void a_run_is_bounded_hgl();
void any_name_is_written_hgl();
void a_held_value_is_as_it_was_hgl();
}  // namespace hgl::demo_hgl::temporal_hgl::m_::t_

namespace
{
// Each test, by its identity, `module.path::name` (TST-15).
const ::hglrt::testing::Registration test_0_{"demo.temporal::adds_one", &::hgl::demo_hgl::temporal_hgl::m_::t_::adds_one_hgl};
const ::hglrt::testing::Registration test_1_{"demo.temporal::handlers_run_in_order", &::hgl::demo_hgl::temporal_hgl::m_::t_::handlers_run_in_order_hgl};
const ::hglrt::testing::Registration test_2_{"demo.temporal::sources_and_constants", &::hgl::demo_hgl::temporal_hgl::m_::t_::sources_and_constants_hgl};
const ::hglrt::testing::Registration test_3_{"demo.temporal::the_clock_is_read", &::hgl::demo_hgl::temporal_hgl::m_::t_::the_clock_is_read_hgl};
const ::hglrt::testing::Registration test_4_{"demo.temporal::an_outputless_target_runs", &::hgl::demo_hgl::temporal_hgl::m_::t_::an_outputless_target_runs_hgl};
const ::hglrt::testing::Registration test_5_{"demo.temporal::a_run_is_bounded", &::hgl::demo_hgl::temporal_hgl::m_::t_::a_run_is_bounded_hgl};
const ::hglrt::testing::Registration test_6_{"demo.temporal::any_name_is_written", &::hgl::demo_hgl::temporal_hgl::m_::t_::any_name_is_written_hgl};
const ::hglrt::testing::Registration test_7_{"demo.temporal::a_held_value_is_as_it_was", &::hgl::demo_hgl::temporal_hgl::m_::t_::a_held_value_is_as_it_was_hgl};
}  // namespace

int main(int argc, char **argv)
{
    return ::hglrt::testing::main(argc, argv);
}

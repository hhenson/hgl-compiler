// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include <hglrt/host.h>

namespace hgl::demo_hgl::structs_hgl::m_::t_
{
void changing_a_sibling_field_does_not_publish_a_bid_hgl();
void an_atomic_quote_wakes_its_bid_projection_hgl();
void a_struct_delta_keeps_the_final_write_to_each_field_hgl();
void a_struct_is_valid_once_one_field_is_hgl();
void a_struct_is_all_valid_once_every_field_is_hgl();
void a_whole_struct_is_a_trace_cell_hgl();
void a_tuple_is_valid_once_one_position_is_and_all_valid_once_both_are_hgl();
void a_struct_with_an_optional_field_is_all_valid_and_read_whole_hgl();
void a_whole_tuple_is_a_trace_cell_hgl();
void a_nested_struct_field_is_written_and_read_by_its_parts_hgl();
void a_nested_struct_delta_is_recorded_hgl();
void a_struct_delta_reads_the_field_that_changed_hgl();
void publication_establishes_validity_hgl();
void a_published_null_has_a_delta_hgl();
void a_narrowed_read_hgl();
void last_modified_follows_the_last_publication_hgl();
void an_atomic_input_is_read_whole_hgl();
void a_tuple_position_is_read_and_projected_hgl();
void a_struct_that_holds_one_with_an_optional_field_is_read_whole_hgl();
void an_atomic_struct_is_a_trace_cell_hgl();
void an_atomic_struct_is_replayed_whole_hgl();
void an_atomic_struct_is_given_whole_to_a_lifted_helper_hgl();
void an_atomic_struct_with_an_optional_field_is_one_endpoint_hgl();
void an_atomic_eval_kept_in_a_let_is_compared_hgl();
void a_whole_tuple_of_composites_is_a_trace_cell_hgl();
}  // namespace hgl::demo_hgl::structs_hgl::m_::t_

namespace
{
// Each test, by its identity, `module.path::name` (TST-15).
const ::hglrt::testing::Registration test_0_{"demo.structs::changing_a_sibling_field_does_not_publish_a_bid", &::hgl::demo_hgl::structs_hgl::m_::t_::changing_a_sibling_field_does_not_publish_a_bid_hgl};
const ::hglrt::testing::Registration test_1_{"demo.structs::an_atomic_quote_wakes_its_bid_projection", &::hgl::demo_hgl::structs_hgl::m_::t_::an_atomic_quote_wakes_its_bid_projection_hgl};
const ::hglrt::testing::Registration test_2_{"demo.structs::a_struct_delta_keeps_the_final_write_to_each_field", &::hgl::demo_hgl::structs_hgl::m_::t_::a_struct_delta_keeps_the_final_write_to_each_field_hgl};
const ::hglrt::testing::Registration test_3_{"demo.structs::a_struct_is_valid_once_one_field_is", &::hgl::demo_hgl::structs_hgl::m_::t_::a_struct_is_valid_once_one_field_is_hgl};
const ::hglrt::testing::Registration test_4_{"demo.structs::a_struct_is_all_valid_once_every_field_is", &::hgl::demo_hgl::structs_hgl::m_::t_::a_struct_is_all_valid_once_every_field_is_hgl};
const ::hglrt::testing::Registration test_5_{"demo.structs::a_whole_struct_is_a_trace_cell", &::hgl::demo_hgl::structs_hgl::m_::t_::a_whole_struct_is_a_trace_cell_hgl};
const ::hglrt::testing::Registration test_6_{"demo.structs::a_tuple_is_valid_once_one_position_is_and_all_valid_once_both_are", &::hgl::demo_hgl::structs_hgl::m_::t_::a_tuple_is_valid_once_one_position_is_and_all_valid_once_both_are_hgl};
const ::hglrt::testing::Registration test_7_{"demo.structs::a_struct_with_an_optional_field_is_all_valid_and_read_whole", &::hgl::demo_hgl::structs_hgl::m_::t_::a_struct_with_an_optional_field_is_all_valid_and_read_whole_hgl};
const ::hglrt::testing::Registration test_8_{"demo.structs::a_whole_tuple_is_a_trace_cell", &::hgl::demo_hgl::structs_hgl::m_::t_::a_whole_tuple_is_a_trace_cell_hgl};
const ::hglrt::testing::Registration test_9_{"demo.structs::a_nested_struct_field_is_written_and_read_by_its_parts", &::hgl::demo_hgl::structs_hgl::m_::t_::a_nested_struct_field_is_written_and_read_by_its_parts_hgl};
const ::hglrt::testing::Registration test_10_{"demo.structs::a_nested_struct_delta_is_recorded", &::hgl::demo_hgl::structs_hgl::m_::t_::a_nested_struct_delta_is_recorded_hgl};
const ::hglrt::testing::Registration test_11_{"demo.structs::a_struct_delta_reads_the_field_that_changed", &::hgl::demo_hgl::structs_hgl::m_::t_::a_struct_delta_reads_the_field_that_changed_hgl};
const ::hglrt::testing::Registration test_12_{"demo.structs::publication_establishes_validity", &::hgl::demo_hgl::structs_hgl::m_::t_::publication_establishes_validity_hgl};
const ::hglrt::testing::Registration test_13_{"demo.structs::a_published_null_has_a_delta", &::hgl::demo_hgl::structs_hgl::m_::t_::a_published_null_has_a_delta_hgl};
const ::hglrt::testing::Registration test_14_{"demo.structs::a_narrowed_read", &::hgl::demo_hgl::structs_hgl::m_::t_::a_narrowed_read_hgl};
const ::hglrt::testing::Registration test_15_{"demo.structs::last_modified_follows_the_last_publication", &::hgl::demo_hgl::structs_hgl::m_::t_::last_modified_follows_the_last_publication_hgl};
const ::hglrt::testing::Registration test_16_{"demo.structs::an_atomic_input_is_read_whole", &::hgl::demo_hgl::structs_hgl::m_::t_::an_atomic_input_is_read_whole_hgl};
const ::hglrt::testing::Registration test_17_{"demo.structs::a_tuple_position_is_read_and_projected", &::hgl::demo_hgl::structs_hgl::m_::t_::a_tuple_position_is_read_and_projected_hgl};
const ::hglrt::testing::Registration test_18_{"demo.structs::a_struct_that_holds_one_with_an_optional_field_is_read_whole", &::hgl::demo_hgl::structs_hgl::m_::t_::a_struct_that_holds_one_with_an_optional_field_is_read_whole_hgl};
const ::hglrt::testing::Registration test_19_{"demo.structs::an_atomic_struct_is_a_trace_cell", &::hgl::demo_hgl::structs_hgl::m_::t_::an_atomic_struct_is_a_trace_cell_hgl};
const ::hglrt::testing::Registration test_20_{"demo.structs::an_atomic_struct_is_replayed_whole", &::hgl::demo_hgl::structs_hgl::m_::t_::an_atomic_struct_is_replayed_whole_hgl};
const ::hglrt::testing::Registration test_21_{"demo.structs::an_atomic_struct_is_given_whole_to_a_lifted_helper", &::hgl::demo_hgl::structs_hgl::m_::t_::an_atomic_struct_is_given_whole_to_a_lifted_helper_hgl};
const ::hglrt::testing::Registration test_22_{"demo.structs::an_atomic_struct_with_an_optional_field_is_one_endpoint", &::hgl::demo_hgl::structs_hgl::m_::t_::an_atomic_struct_with_an_optional_field_is_one_endpoint_hgl};
const ::hglrt::testing::Registration test_23_{"demo.structs::an_atomic_eval_kept_in_a_let_is_compared", &::hgl::demo_hgl::structs_hgl::m_::t_::an_atomic_eval_kept_in_a_let_is_compared_hgl};
const ::hglrt::testing::Registration test_24_{"demo.structs::a_whole_tuple_of_composites_is_a_trace_cell", &::hgl::demo_hgl::structs_hgl::m_::t_::a_whole_tuple_of_composites_is_a_trace_cell_hgl};
}  // namespace

int main(int argc, char **argv)
{
    return ::hglrt::testing::main(argc, argv);
}

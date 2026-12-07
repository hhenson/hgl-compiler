// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include <hglrt/host.h>

namespace hgl::demo_hgl::nested_hgl::m_::t_
{
void a_list_of_tuples_is_relayed_whole_hgl();
void a_list_of_tuples_is_published_by_a_delta_hgl();
void a_list_of_tuples_replays_its_deltas_hgl();
void a_fixed_list_of_tuples_is_relayed_whole_hgl();
void a_fixed_list_of_tuples_is_published_by_a_delta_hgl();
void a_tuple_of_a_list_is_relayed_whole_hgl();
void a_tuple_of_a_list_is_published_by_a_delta_hgl();
void a_tuple_of_a_list_replays_its_cells_hgl();
void a_dictionary_of_tuples_is_relayed_whole_hgl();
void a_dictionary_of_tuples_is_published_by_a_delta_hgl();
void a_dictionary_of_tuples_replays_its_deltas_hgl();
void a_struct_with_a_list_field_is_relayed_whole_hgl();
void a_struct_with_a_list_field_is_published_by_a_delta_hgl();
void a_struct_with_a_list_field_replays_its_cells_hgl();
void a_child_of_a_list_of_tuples_is_wired_hgl();
void a_key_child_of_a_dictionary_of_tuples_is_wired_hgl();
void a_struct_with_a_list_field_is_a_configuration_hgl();
void a_struct_with_a_list_field_is_stored_hgl();
}  // namespace hgl::demo_hgl::nested_hgl::m_::t_

namespace
{
// Each test, by its identity, `module.path::name` (TST-15).
const ::hglrt::testing::Registration test_0_{"demo.nested::a_list_of_tuples_is_relayed_whole", &::hgl::demo_hgl::nested_hgl::m_::t_::a_list_of_tuples_is_relayed_whole_hgl};
const ::hglrt::testing::Registration test_1_{"demo.nested::a_list_of_tuples_is_published_by_a_delta", &::hgl::demo_hgl::nested_hgl::m_::t_::a_list_of_tuples_is_published_by_a_delta_hgl};
const ::hglrt::testing::Registration test_2_{"demo.nested::a_list_of_tuples_replays_its_deltas", &::hgl::demo_hgl::nested_hgl::m_::t_::a_list_of_tuples_replays_its_deltas_hgl};
const ::hglrt::testing::Registration test_3_{"demo.nested::a_fixed_list_of_tuples_is_relayed_whole", &::hgl::demo_hgl::nested_hgl::m_::t_::a_fixed_list_of_tuples_is_relayed_whole_hgl};
const ::hglrt::testing::Registration test_4_{"demo.nested::a_fixed_list_of_tuples_is_published_by_a_delta", &::hgl::demo_hgl::nested_hgl::m_::t_::a_fixed_list_of_tuples_is_published_by_a_delta_hgl};
const ::hglrt::testing::Registration test_5_{"demo.nested::a_tuple_of_a_list_is_relayed_whole", &::hgl::demo_hgl::nested_hgl::m_::t_::a_tuple_of_a_list_is_relayed_whole_hgl};
const ::hglrt::testing::Registration test_6_{"demo.nested::a_tuple_of_a_list_is_published_by_a_delta", &::hgl::demo_hgl::nested_hgl::m_::t_::a_tuple_of_a_list_is_published_by_a_delta_hgl};
const ::hglrt::testing::Registration test_7_{"demo.nested::a_tuple_of_a_list_replays_its_cells", &::hgl::demo_hgl::nested_hgl::m_::t_::a_tuple_of_a_list_replays_its_cells_hgl};
const ::hglrt::testing::Registration test_8_{"demo.nested::a_dictionary_of_tuples_is_relayed_whole", &::hgl::demo_hgl::nested_hgl::m_::t_::a_dictionary_of_tuples_is_relayed_whole_hgl};
const ::hglrt::testing::Registration test_9_{"demo.nested::a_dictionary_of_tuples_is_published_by_a_delta", &::hgl::demo_hgl::nested_hgl::m_::t_::a_dictionary_of_tuples_is_published_by_a_delta_hgl};
const ::hglrt::testing::Registration test_10_{"demo.nested::a_dictionary_of_tuples_replays_its_deltas", &::hgl::demo_hgl::nested_hgl::m_::t_::a_dictionary_of_tuples_replays_its_deltas_hgl};
const ::hglrt::testing::Registration test_11_{"demo.nested::a_struct_with_a_list_field_is_relayed_whole", &::hgl::demo_hgl::nested_hgl::m_::t_::a_struct_with_a_list_field_is_relayed_whole_hgl};
const ::hglrt::testing::Registration test_12_{"demo.nested::a_struct_with_a_list_field_is_published_by_a_delta", &::hgl::demo_hgl::nested_hgl::m_::t_::a_struct_with_a_list_field_is_published_by_a_delta_hgl};
const ::hglrt::testing::Registration test_13_{"demo.nested::a_struct_with_a_list_field_replays_its_cells", &::hgl::demo_hgl::nested_hgl::m_::t_::a_struct_with_a_list_field_replays_its_cells_hgl};
const ::hglrt::testing::Registration test_14_{"demo.nested::a_child_of_a_list_of_tuples_is_wired", &::hgl::demo_hgl::nested_hgl::m_::t_::a_child_of_a_list_of_tuples_is_wired_hgl};
const ::hglrt::testing::Registration test_15_{"demo.nested::a_key_child_of_a_dictionary_of_tuples_is_wired", &::hgl::demo_hgl::nested_hgl::m_::t_::a_key_child_of_a_dictionary_of_tuples_is_wired_hgl};
const ::hglrt::testing::Registration test_16_{"demo.nested::a_struct_with_a_list_field_is_a_configuration", &::hgl::demo_hgl::nested_hgl::m_::t_::a_struct_with_a_list_field_is_a_configuration_hgl};
const ::hglrt::testing::Registration test_17_{"demo.nested::a_struct_with_a_list_field_is_stored", &::hgl::demo_hgl::nested_hgl::m_::t_::a_struct_with_a_list_field_is_stored_hgl};
}  // namespace

int main(int argc, char **argv)
{
    return ::hglrt::testing::main(argc, argv);
}

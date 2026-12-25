// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include <hglrt/host.h>

namespace hgl::demo_hgl::composites_hgl::m_::t_
{
void structs_are_values_hgl();
void fields_default_and_nest_hgl();
void a_struct_holding_nan_is_not_equal_to_itself_hgl();
void generic_and_abstract_structs_hgl();
void arguments_are_evaluated_in_the_order_written_hgl();
void sets_have_no_order_hgl();
void dictionaries_read_add_and_loop_hgl();
void a_missing_key_fails_hgl();
void a_failing_value_adds_no_key_hgl();
void a_dictionarys_place_comes_after_its_key_hgl();
void an_entry_is_read_after_the_right_operand_hgl();
void deltas_are_values_hgl();
void enums_zones_and_nullables_hgl();
void bits_are_held_as_they_were_read_hgl();
void a_var_place_is_taken_where_the_call_is_made_hgl();
void a_nullable_delta_is_no_nullable_hgl();
void an_empty_default_of_an_optional_collection_is_the_collection_hgl();
}  // namespace hgl::demo_hgl::composites_hgl::m_::t_

namespace
{
// Each test, by its identity, `module.path::name` (TST-15).
const ::hglrt::testing::Registration test_0_{"demo.composites::structs_are_values", &::hgl::demo_hgl::composites_hgl::m_::t_::structs_are_values_hgl};
const ::hglrt::testing::Registration test_1_{"demo.composites::fields_default_and_nest", &::hgl::demo_hgl::composites_hgl::m_::t_::fields_default_and_nest_hgl};
const ::hglrt::testing::Registration test_2_{"demo.composites::a_struct_holding_nan_is_not_equal_to_itself", &::hgl::demo_hgl::composites_hgl::m_::t_::a_struct_holding_nan_is_not_equal_to_itself_hgl};
const ::hglrt::testing::Registration test_3_{"demo.composites::generic_and_abstract_structs", &::hgl::demo_hgl::composites_hgl::m_::t_::generic_and_abstract_structs_hgl};
const ::hglrt::testing::Registration test_4_{"demo.composites::arguments_are_evaluated_in_the_order_written", &::hgl::demo_hgl::composites_hgl::m_::t_::arguments_are_evaluated_in_the_order_written_hgl};
const ::hglrt::testing::Registration test_5_{"demo.composites::sets_have_no_order", &::hgl::demo_hgl::composites_hgl::m_::t_::sets_have_no_order_hgl};
const ::hglrt::testing::Registration test_6_{"demo.composites::dictionaries_read_add_and_loop", &::hgl::demo_hgl::composites_hgl::m_::t_::dictionaries_read_add_and_loop_hgl};
const ::hglrt::testing::Registration test_7_{"demo.composites::a_missing_key_fails", &::hgl::demo_hgl::composites_hgl::m_::t_::a_missing_key_fails_hgl};
const ::hglrt::testing::Registration test_8_{"demo.composites::a_failing_value_adds_no_key", &::hgl::demo_hgl::composites_hgl::m_::t_::a_failing_value_adds_no_key_hgl};
const ::hglrt::testing::Registration test_9_{"demo.composites::a_dictionarys_place_comes_after_its_key", &::hgl::demo_hgl::composites_hgl::m_::t_::a_dictionarys_place_comes_after_its_key_hgl};
const ::hglrt::testing::Registration test_10_{"demo.composites::an_entry_is_read_after_the_right_operand", &::hgl::demo_hgl::composites_hgl::m_::t_::an_entry_is_read_after_the_right_operand_hgl};
const ::hglrt::testing::Registration test_11_{"demo.composites::deltas_are_values", &::hgl::demo_hgl::composites_hgl::m_::t_::deltas_are_values_hgl};
const ::hglrt::testing::Registration test_12_{"demo.composites::enums_zones_and_nullables", &::hgl::demo_hgl::composites_hgl::m_::t_::enums_zones_and_nullables_hgl};
const ::hglrt::testing::Registration test_13_{"demo.composites::bits_are_held_as_they_were_read", &::hgl::demo_hgl::composites_hgl::m_::t_::bits_are_held_as_they_were_read_hgl};
const ::hglrt::testing::Registration test_14_{"demo.composites::a_var_place_is_taken_where_the_call_is_made", &::hgl::demo_hgl::composites_hgl::m_::t_::a_var_place_is_taken_where_the_call_is_made_hgl};
const ::hglrt::testing::Registration test_15_{"demo.composites::a_nullable_delta_is_no_nullable", &::hgl::demo_hgl::composites_hgl::m_::t_::a_nullable_delta_is_no_nullable_hgl};
const ::hglrt::testing::Registration test_16_{"demo.composites::an_empty_default_of_an_optional_collection_is_the_collection", &::hgl::demo_hgl::composites_hgl::m_::t_::an_empty_default_of_an_optional_collection_is_the_collection_hgl};
}  // namespace

int main(int argc, char **argv)
{
    return ::hglrt::testing::main(argc, argv);
}

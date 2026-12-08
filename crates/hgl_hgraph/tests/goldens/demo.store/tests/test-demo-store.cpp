// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include <hglrt/host.h>

namespace hgl::demo_hgl::store_hgl::m_::t_
{
void a_struct_is_got_back_in_a_node_hgl();
void a_tuple_a_dictionary_a_set_and_a_delta_are_got_back_hgl();
void a_struct_is_got_back_where_a_graph_is_built_hgl();
}  // namespace hgl::demo_hgl::store_hgl::m_::t_

namespace
{
// Each test, by its identity, `module.path::name` (TST-15).
const ::hglrt::testing::Registration test_0_{"demo.store::a_struct_is_got_back_in_a_node", &::hgl::demo_hgl::store_hgl::m_::t_::a_struct_is_got_back_in_a_node_hgl};
const ::hglrt::testing::Registration test_1_{"demo.store::a_tuple_a_dictionary_a_set_and_a_delta_are_got_back", &::hgl::demo_hgl::store_hgl::m_::t_::a_tuple_a_dictionary_a_set_and_a_delta_are_got_back_hgl};
const ::hglrt::testing::Registration test_2_{"demo.store::a_struct_is_got_back_where_a_graph_is_built", &::hgl::demo_hgl::store_hgl::m_::t_::a_struct_is_got_back_where_a_graph_is_built_hgl};
}  // namespace

int main(int argc, char **argv)
{
    return ::hglrt::testing::main(argc, argv);
}

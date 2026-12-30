// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include <hglrt/host.h>

namespace hgl::demo_hgl::configurations_hgl::m_::t_
{
void sources_are_given_a_set_and_a_dictionary_hgl();
void nodes_are_given_any_value_hgl();
void configurations_that_differ_are_two_nodes_hgl();
void equal_configurations_are_one_node_hgl();
void lifted_calls_and_branches_are_given_any_value_hgl();
}  // namespace hgl::demo_hgl::configurations_hgl::m_::t_

namespace
{
// Each test, by its identity, `module.path::name` (TST-15).
const ::hglrt::testing::Registration test_0_{"demo.configurations::sources_are_given_a_set_and_a_dictionary", &::hgl::demo_hgl::configurations_hgl::m_::t_::sources_are_given_a_set_and_a_dictionary_hgl};
const ::hglrt::testing::Registration test_1_{"demo.configurations::nodes_are_given_any_value", &::hgl::demo_hgl::configurations_hgl::m_::t_::nodes_are_given_any_value_hgl};
const ::hglrt::testing::Registration test_2_{"demo.configurations::configurations_that_differ_are_two_nodes", &::hgl::demo_hgl::configurations_hgl::m_::t_::configurations_that_differ_are_two_nodes_hgl};
const ::hglrt::testing::Registration test_3_{"demo.configurations::equal_configurations_are_one_node", &::hgl::demo_hgl::configurations_hgl::m_::t_::equal_configurations_are_one_node_hgl};
const ::hglrt::testing::Registration test_4_{"demo.configurations::lifted_calls_and_branches_are_given_any_value", &::hgl::demo_hgl::configurations_hgl::m_::t_::lifted_calls_and_branches_are_given_any_value_hgl};
}  // namespace

int main(int argc, char **argv)
{
    return ::hglrt::testing::main(argc, argv);
}

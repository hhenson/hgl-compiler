// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include <hglrt/host.h>

namespace hgl::demo_hgl::activity_hgl::m_::t_
{
void a_passive_input_wakes_no_node_hgl();
void an_enum_is_published_hgl();
void activity_belongs_to_the_binding_hgl();
void an_enum_is_a_constant_connection_hgl();
}  // namespace hgl::demo_hgl::activity_hgl::m_::t_

namespace
{
// Each test, by its identity, `module.path::name` (TST-15).
const ::hglrt::testing::Registration test_0_{"demo.activity::a_passive_input_wakes_no_node", &::hgl::demo_hgl::activity_hgl::m_::t_::a_passive_input_wakes_no_node_hgl};
const ::hglrt::testing::Registration test_1_{"demo.activity::an_enum_is_published", &::hgl::demo_hgl::activity_hgl::m_::t_::an_enum_is_published_hgl};
const ::hglrt::testing::Registration test_2_{"demo.activity::activity_belongs_to_the_binding", &::hgl::demo_hgl::activity_hgl::m_::t_::activity_belongs_to_the_binding_hgl};
const ::hglrt::testing::Registration test_3_{"demo.activity::an_enum_is_a_constant_connection", &::hgl::demo_hgl::activity_hgl::m_::t_::an_enum_is_a_constant_connection_hgl};
}  // namespace

int main(int argc, char **argv)
{
    return ::hglrt::testing::main(argc, argv);
}

// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include <hglrt/host.h>

namespace hgl::demo_hgl::lists_hgl::m_::t_
{
void published_whole_and_by_delta_hgl();
void fixed_list_children_hgl();
void children_named_in_a_hook_hgl();
void tuple_positions_hgl();
void a_list_input_replays_its_cells_hgl();
void a_growing_list_child_is_wired_hgl();
void a_list_of_lists_is_replayed_hgl();
}  // namespace hgl::demo_hgl::lists_hgl::m_::t_

namespace
{
// Each test, by its identity, `module.path::name` (TST-15).
const ::hglrt::testing::Registration test_0_{"demo.lists::published_whole_and_by_delta", &::hgl::demo_hgl::lists_hgl::m_::t_::published_whole_and_by_delta_hgl};
const ::hglrt::testing::Registration test_1_{"demo.lists::fixed_list_children", &::hgl::demo_hgl::lists_hgl::m_::t_::fixed_list_children_hgl};
const ::hglrt::testing::Registration test_2_{"demo.lists::children_named_in_a_hook", &::hgl::demo_hgl::lists_hgl::m_::t_::children_named_in_a_hook_hgl};
const ::hglrt::testing::Registration test_3_{"demo.lists::tuple_positions", &::hgl::demo_hgl::lists_hgl::m_::t_::tuple_positions_hgl};
const ::hglrt::testing::Registration test_4_{"demo.lists::a_list_input_replays_its_cells", &::hgl::demo_hgl::lists_hgl::m_::t_::a_list_input_replays_its_cells_hgl};
const ::hglrt::testing::Registration test_5_{"demo.lists::a_growing_list_child_is_wired", &::hgl::demo_hgl::lists_hgl::m_::t_::a_growing_list_child_is_wired_hgl};
const ::hglrt::testing::Registration test_6_{"demo.lists::a_list_of_lists_is_replayed", &::hgl::demo_hgl::lists_hgl::m_::t_::a_list_of_lists_is_replayed_hgl};
}  // namespace

int main(int argc, char **argv)
{
    return ::hglrt::testing::main(argc, argv);
}

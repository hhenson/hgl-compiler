// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include <hglrt/host.h>

namespace hgl::demo_hgl::window_sources_hgl::m_::t_
{
void window_of_structs_hgl();
}  // namespace hgl::demo_hgl::window_sources_hgl::m_::t_

namespace
{
// Each test, by its identity, `module.path::name` (TST-15).
const ::hglrt::testing::Registration test_0_{"demo.window_sources::window_of_structs", &::hgl::demo_hgl::window_sources_hgl::m_::t_::window_of_structs_hgl};
}  // namespace

int main(int argc, char **argv)
{
    return ::hglrt::testing::main(argc, argv);
}

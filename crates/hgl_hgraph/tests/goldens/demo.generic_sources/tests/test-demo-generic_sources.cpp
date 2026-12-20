// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include <hglrt/host.h>

namespace hgl::demo_hgl::generic_sources_hgl::m_::t_
{
void generic_sources_hgl();
}  // namespace hgl::demo_hgl::generic_sources_hgl::m_::t_

namespace
{
// Each test, by its identity, `module.path::name` (TST-15).
const ::hglrt::testing::Registration test_0_{"demo.generic_sources::generic_sources", &::hgl::demo_hgl::generic_sources_hgl::m_::t_::generic_sources_hgl};
}  // namespace

int main(int argc, char **argv)
{
    return ::hglrt::testing::main(argc, argv);
}

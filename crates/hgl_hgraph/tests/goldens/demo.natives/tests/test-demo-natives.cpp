// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include <hglrt/host.h>

namespace hgl::demo_hgl::natives_hgl::m_::t_
{
void natives_are_called_hgl();
}  // namespace hgl::demo_hgl::natives_hgl::m_::t_

namespace
{
// Each test, by its identity, `module.path::name` (TST-15).
const ::hglrt::testing::Registration test_0_{"demo.natives::natives_are_called", &::hgl::demo_hgl::natives_hgl::m_::t_::natives_are_called_hgl};
}  // namespace

int main(int argc, char **argv)
{
    return ::hglrt::testing::main(argc, argv);
}

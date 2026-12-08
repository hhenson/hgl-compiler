// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include <hglrt/host.h>

namespace hgl::demo_hgl::calc_hgl::m_::t_
{
void sums_hgl();
void overflows_hgl();
}  // namespace hgl::demo_hgl::calc_hgl::m_::t_

namespace
{
// Each test, by its identity, `module.path::name` (TST-15).
const ::hglrt::testing::Registration test_0_{"demo.calc::sums", &::hgl::demo_hgl::calc_hgl::m_::t_::sums_hgl};
const ::hglrt::testing::Registration test_1_{"demo.calc::overflows", &::hgl::demo_hgl::calc_hgl::m_::t_::overflows_hgl};
}  // namespace

int main(int argc, char **argv)
{
    return ::hglrt::testing::main(argc, argv);
}

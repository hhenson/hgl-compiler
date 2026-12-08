// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include <hglrt/host.h>

namespace hgl::audit_hgl::raise_temporal_branch_hgl::m_::t_
{
void selected_branch_raises_hgl();
void selected_child_owns_its_result_hgl();
}  // namespace hgl::audit_hgl::raise_temporal_branch_hgl::m_::t_

namespace
{
// Each test, by its identity, `module.path::name` (TST-15).
const ::hglrt::testing::Registration test_0_{"audit.raise_temporal_branch::selected_branch_raises", &::hgl::audit_hgl::raise_temporal_branch_hgl::m_::t_::selected_branch_raises_hgl};
const ::hglrt::testing::Registration test_1_{"audit.raise_temporal_branch::selected_child_owns_its_result", &::hgl::audit_hgl::raise_temporal_branch_hgl::m_::t_::selected_child_owns_its_result_hgl};
}  // namespace

int main(int argc, char **argv)
{
    return ::hglrt::testing::main(argc, argv);
}

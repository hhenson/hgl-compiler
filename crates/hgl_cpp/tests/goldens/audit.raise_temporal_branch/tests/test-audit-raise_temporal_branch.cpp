// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include <hglrt/host.h>

// Names this file writes, which no macro of a header above takes.
#undef audit
#undef raise_temporal_branch
#undef selected_branch_raises
#undef selected_child_owns_its_result

namespace hgl::audit::raise_temporal_branch::m_::t_
{
void selected_branch_raises();
void selected_child_owns_its_result();
}  // namespace hgl::audit::raise_temporal_branch::m_::t_

namespace
{
// Each test, by its identity, `module.path::name` (TST-15).
const ::hglrt::testing::Registration test_0{"audit.raise_temporal_branch::selected_branch_raises", &::hgl::audit::raise_temporal_branch::m_::t_::selected_branch_raises};
const ::hglrt::testing::Registration test_1{"audit.raise_temporal_branch::selected_child_owns_its_result", &::hgl::audit::raise_temporal_branch::m_::t_::selected_child_owns_its_result};
}  // namespace

int main(int argc, char **argv)
{
    return ::hglrt::testing::main(argc, argv);
}

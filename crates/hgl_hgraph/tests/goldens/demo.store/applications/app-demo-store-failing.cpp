// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include <hglrt/application_host.h>

namespace hgl::demo_hgl::store_hgl::failing_hgl::m_
{
::hglrt::application::Output application_();
}  // namespace hgl::demo_hgl::store_hgl::failing_hgl::m_

// The run statement of `demo.store.failing` is `eval`: a simulation (RUN-3).
int main(int argc, char **argv)
{
    ::hglrt::application::main(argc, argv, false, &::hgl::demo_hgl::store_hgl::failing_hgl::m_::application_);
}

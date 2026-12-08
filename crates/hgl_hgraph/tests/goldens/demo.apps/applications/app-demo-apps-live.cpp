// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include <hglrt/application_host.h>

namespace hgl::demo_hgl::apps_hgl::live_hgl::m_
{
::hglrt::application::Output application_();
}  // namespace hgl::demo_hgl::apps_hgl::live_hgl::m_

// The run statement of `demo.apps.live` is `run`: in real time (RUN-3).
int main(int argc, char **argv)
{
    ::hglrt::application::main(argc, argv, true, &::hgl::demo_hgl::apps_hgl::live_hgl::m_::application_);
}

// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>

namespace hgl::demo_hgl::activity_hgl::m_
{

// enum Mode (TYPE-7)
enum class Mode_hgl
{
    listen_hgl,
    ignore_hgl,
};
constexpr ::hglrt::EnumNames<Mode_hgl, 2> hgl_enum(Mode_hgl) noexcept
{
    return {"demo.activity::Mode", {{Mode_hgl::listen_hgl, "listen"}, {Mode_hgl::ignore_hgl, "ignore"}}};
}

}  // namespace hgl::demo_hgl::activity_hgl::m_

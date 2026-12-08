// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>

namespace hgl::demo_hgl::values_hgl::m_
{

// enum Side (TYPE-7)
enum class Side_hgl
{
    buy_hgl,
    sell_hgl,
    hold_hgl,
};
constexpr ::hglrt::EnumNames<Side_hgl, 3> hgl_enum(Side_hgl) noexcept
{
    return {"demo.values::Side", {{Side_hgl::buy_hgl, "buy"}, {Side_hgl::sell_hgl, "sell"}, {Side_hgl::hold_hgl, "hold"}}};
}

// enum Level (TYPE-7)
enum class Level_hgl
{
    low_hgl,
    high_hgl,
};
constexpr ::hglrt::EnumNames<Level_hgl, 2> hgl_enum(Level_hgl) noexcept
{
    return {"demo.values::Level", {{Level_hgl::low_hgl, "low"}, {Level_hgl::high_hgl, "high"}}};
}

}  // namespace hgl::demo_hgl::values_hgl::m_

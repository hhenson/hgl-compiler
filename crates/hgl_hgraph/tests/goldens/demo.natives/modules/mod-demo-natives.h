// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>

namespace hgl::demo_hgl::natives_hgl::m_
{

// ratio(a: f64, b: f64) -> f64 (`const fn`), module demo.natives, line 8
::hgraph::Float ratio_hgl(::hgraph::Float a_hgl, ::hgraph::Float b_hgl);

// text(value: i64) -> str (`const fn`), module demo.natives, line 10
::hgraph::Str text_hgl(::hgraph::Int value_hgl);

// whole(value: f64) -> i64 (`const fn`), module demo.natives, line 12
::hgraph::Int whole_hgl(::hgraph::Float value_hgl);

// same(a: str, b: str) -> bool (`const fn`), module demo.natives, line 14
::hgraph::Bool same_hgl(const ::hgraph::Str& a_hgl, const ::hgraph::Str& b_hgl);

}  // namespace hgl::demo_hgl::natives_hgl::m_

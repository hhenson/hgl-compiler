// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-natives.h"
#include <hglrt/testing.h>
#include "mod-core.h"

namespace hgl::demo_hgl::natives_hgl::m_
{

// ratio(a: f64, b: f64) -> f64 (`const fn`), module demo.natives, line 8
::hgraph::Float ratio_hgl([[maybe_unused]] ::hgraph::Float a_hgl, [[maybe_unused]] ::hgraph::Float b_hgl)
{
    return ::hglrt::div__f64_f64<::hglrt::ZeroPolicy::nan>(a_hgl, b_hgl);
}

// text(value: i64) -> str (`const fn`), module demo.natives, line 10
::hgraph::Str text_hgl([[maybe_unused]] ::hgraph::Int value_hgl)
{
    return ::hglrt::convert_i64<::hgraph::Str>(value_hgl);
}

// whole(value: f64) -> i64 (`const fn`), module demo.natives, line 12
::hgraph::Int whole_hgl([[maybe_unused]] ::hgraph::Float value_hgl)
{
    return ::hglrt::convert_f64_Rounding_i64_<::hglrt::InvalidPolicy::fail>(value_hgl, ::hglrt::Rounding::half_even, ::std::nullopt);
}

// same(a: str, b: str) -> bool (`const fn`), module demo.natives, line 14
::hgraph::Bool same_hgl([[maybe_unused]] const ::hgraph::Str& a_hgl, [[maybe_unused]] const ::hgraph::Str& b_hgl)
{
    return ::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_str_hgl(a_hgl, b_hgl);
}

}  // namespace hgl::demo_hgl::natives_hgl::m_

namespace hgl::demo_hgl::natives_hgl::m_::t_
{

void natives_are_called_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__f64_f64_f64_f64(::hgl::demo_hgl::natives_hgl::m_::ratio_hgl(1.0, 2.0), 0.5, 0.0, 0.0));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_str_hgl(::hgl::demo_hgl::natives_hgl::m_::text_hgl(42), ::hgraph::Str{"42"}));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::natives_hgl::m_::whole_hgl(2.5), 2, 0.0, 0.0));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::demo_hgl::natives_hgl::m_::same_hgl(::hgraph::Str{"a"}, ::hgraph::Str{"a"}));
}

}  // namespace hgl::demo_hgl::natives_hgl::m_::t_

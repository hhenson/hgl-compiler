// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-calc.h"
#include <hglrt/testing.h>

namespace hgl::demo_hgl::calc_hgl::m_
{

// total(a: i64, b: i64) -> i64 (`const fn`), module demo.calc, line 4
::hgraph::Int total_hgl([[maybe_unused]] ::hgraph::Int a_hgl, [[maybe_unused]] ::hgraph::Int b_hgl)
{
    return ::hglrt::add__i64_i64(a_hgl, b_hgl);
}

// twice(value: i64) -> i64 (`const fn`), module demo.calc, line 6
::hgraph::Int twice_hgl([[maybe_unused]] ::hgraph::Int value_hgl)
{
    [[maybe_unused]] const ::hgraph::Int doubled_hgl = ::hgl::demo_hgl::calc_hgl::m_::total_hgl(value_hgl, value_hgl);
    return doubled_hgl;
}

}  // namespace hgl::demo_hgl::calc_hgl::m_

namespace hgl::demo_hgl::calc_hgl::m_::t_
{

void sums_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::calc_hgl::m_::total_hgl(2, 3), 5, 0.0, 0.0));
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hgraph::Int large_hgl = ::hgl::demo_hgl::calc_hgl::m_::twice_hgl(21);
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(large_hgl, 42, 0.0, 0.0));
}

void overflows_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::calc_hgl::m_::total_hgl(9223372036854775807, 1), 0, 0.0, 0.0));
}

}  // namespace hgl::demo_hgl::calc_hgl::m_::t_

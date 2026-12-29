// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>

namespace hgl::demo_hgl::apps_hgl::m_
{

namespace w_
{
// ticks(const values: list<i64>, const every: duration = ...) -> i64 (source), module demo.apps, line 8
::hgraph::Port<::hgraph::TS<::hgraph::Int>> ticks_hgl(::hgraph::Wiring& wiring_, const ::hglrt::list<::hgraph::Int>& values_hgl, ::hgraph::TimeDelta every_hgl);
}  // namespace w_

namespace w_
{
// limited(value: i64) -> i64 (node), module demo.apps, line 15
::hgraph::Port<::hgraph::TS<::hgraph::Int>> limited_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// seeded(const limit: i64, const values: list<i64>) -> i64 (graph), module demo.apps, line 24
::hgraph::Port<::hgraph::TS<::hgraph::Int>> seeded_hgl(::hgraph::Wiring& wiring_, ::hgraph::Int limit_hgl, const ::hglrt::list<::hgraph::Int>& values_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// bounded(const values: list<i64>) -> i64 (graph), module demo.apps, line 32
::hgraph::Port<::hgraph::TS<::hgraph::Int>> bounded_hgl(::hgraph::Wiring& wiring_, const ::hglrt::list<::hgraph::Int>& values_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// kept(value: i64) (node), module demo.apps, line 37
void kept_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// quiet(const values: list<i64>) (graph), module demo.apps, line 43
void quiet_hgl(::hgraph::Wiring& wiring_, const ::hglrt::list<::hgraph::Int>& values_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

}  // namespace hgl::demo_hgl::apps_hgl::m_

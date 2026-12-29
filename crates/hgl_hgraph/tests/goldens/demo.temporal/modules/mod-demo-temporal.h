// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>

namespace hgl::demo_hgl::temporal_hgl::m_
{

namespace w_
{
// add_one(value: i64) -> i64 (graph), module demo.temporal, line 7
::hgraph::Port<::hgraph::TS<::hgraph::Int>> add_one_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// scaled(value: f64) -> f64 (graph), module demo.temporal, line 12
::hgraph::Port<::hgraph::TS<::hgraph::Float>> scaled_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// count_publications(value: i64) -> i64 (node), module demo.temporal, line 17
::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_publications_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// first_of(a: i64, b: i64) -> i64 (node), module demo.temporal, line 27
::hgraph::Port<::hgraph::TS<::hgraph::Int>> first_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl);
}  // namespace w_

namespace w_
{
// ticks(const values: list<i64>) -> i64 (source), module demo.temporal, line 33
::hgraph::Port<::hgraph::TS<::hgraph::Int>> ticks_hgl(::hgraph::Wiring& wiring_, const ::hglrt::list<::hgraph::Int>& values_hgl);
}  // namespace w_

namespace w_
{
// counted_ticks(const values: list<i64>) -> i64 (graph), module demo.temporal, line 40
::hgraph::Port<::hgraph::TS<::hgraph::Int>> counted_ticks_hgl(::hgraph::Wiring& wiring_, const ::hglrt::list<::hgraph::Int>& values_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// stamped(value: i64) -> datetime (node), module demo.temporal, line 46
::hgraph::Port<::hgraph::TS<::hgraph::DateTime>> stamped_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// noted(value: i64) (node), module demo.temporal, line 52
void noted_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// name(value: i64) -> i64 (node), module demo.temporal, line 58
::hgraph::Port<::hgraph::TS<::hgraph::Int>> name_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// compose(value: i64) -> i64 (graph), module demo.temporal, line 62
::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// pick(value: bool, const first: bool, const second: bool) -> bool (node), module demo.temporal, line 68
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> pick_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> value_hgl, ::hgraph::Bool first_hgl, ::hgraph::Bool second_hgl);
}  // namespace w_

namespace w_
{
// chosen(value: bool) -> bool (graph), module demo.temporal, line 72
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> chosen_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// bumped(value: i64) -> i64 (node), module demo.temporal, line 81
::hgraph::Port<::hgraph::TS<::hgraph::Int>> bumped_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// startup_pair() -> tuple<i64, str> (graph), module demo.temporal, line 130
::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> startup_pair_hgl(::hgraph::Wiring& wiring_, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

}  // namespace hgl::demo_hgl::temporal_hgl::m_

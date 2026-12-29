// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>
#include "type-demo-store.h"

namespace hgl::demo_hgl::store_hgl::m_
{

namespace w_
{
// quoted(value: i64) -> i64 (node), module demo.store, line 14
::hgraph::Port<::hgraph::TS<::hgraph::Int>> quoted_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// paired(value: i64) -> i64 (node), module demo.store, line 23
::hgraph::Port<::hgraph::TS<::hgraph::Int>> paired_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// booked(value: i64) -> i64 (node), module demo.store, line 31
::hgraph::Port<::hgraph::TS<::hgraph::Int>> booked_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// counted_members(value: i64) -> i64 (node), module demo.store, line 43
::hgraph::Port<::hgraph::TS<::hgraph::Int>> counted_members_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// changed(value: i64) -> i64 (node), module demo.store, line 54
::hgraph::Port<::hgraph::TS<::hgraph::Int>> changed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// bid_plus(x: i64, const extra: i64) -> i64 (node), module demo.store, line 65
::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_plus_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::hgraph::Int extra_hgl);
}  // namespace w_

namespace w_
{
// seeded(x: i64) -> i64 (graph), module demo.store, line 69
::hgraph::Port<::hgraph::TS<::hgraph::Int>> seeded_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// read_at_build(const values: list<i64>) -> i64 (graph), module demo.store, line 78
::hgraph::Port<::hgraph::TS<::hgraph::Int>> read_at_build_hgl(::hgraph::Wiring& wiring_, const ::hglrt::list<::hgraph::Int>& values_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// ticks(const values: list<i64>) -> i64 (source), module demo.store, line 85
::hgraph::Port<::hgraph::TS<::hgraph::Int>> ticks_hgl(::hgraph::Wiring& wiring_, const ::hglrt::list<::hgraph::Int>& values_hgl);
}  // namespace w_

namespace w_
{
// based(value: i64) -> Quote (node), module demo.store, line 91
::hgraph::Port<::hgraph::NativeTSB<::hgl::demo_hgl::store_hgl::m_::Quote_hgl>> based_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// quotes(const values: list<i64>) -> Quote (graph), module demo.store, line 99
::hgraph::Port<::hgraph::NativeTSB<::hgl::demo_hgl::store_hgl::m_::Quote_hgl>> quotes_hgl(::hgraph::Wiring& wiring_, const ::hglrt::list<::hgraph::Int>& values_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

}  // namespace hgl::demo_hgl::store_hgl::m_

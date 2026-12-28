// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>
#include "type-demo-activity.h"

namespace hgl::demo_hgl::activity_hgl::m_
{

namespace w_
{
// gated(mode: Mode, data: i64) -> i64 (node), module demo.activity, line 13
::hgraph::Port<::hgraph::TS<::hgraph::Int>> gated_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::activity_hgl::m_::Mode_hgl>> mode_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> data_hgl);
}  // namespace w_

namespace w_
{
// mode_of(value: i64) -> Mode (node), module demo.activity, line 23
::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::activity_hgl::m_::Mode_hgl>> mode_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// bindings(driving: i64, sampled: i64) -> bool (node), module demo.activity, line 32
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> bindings_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> driving_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> sampled_hgl);
}  // namespace w_

namespace w_
{
// same_twice(value: i64) -> bool (graph), module demo.activity, line 36
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> same_twice_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// listening(data: i64) -> i64 (graph), module demo.activity, line 39
::hgraph::Port<::hgraph::TS<::hgraph::Int>> listening_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> data_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

}  // namespace hgl::demo_hgl::activity_hgl::m_

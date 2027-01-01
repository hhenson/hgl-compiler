// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>
#include "type-audit-raise_temporal_branch.h"

namespace hgl::audit_hgl::raise_temporal_branch_hgl::m_
{

// checked(input: i64) -> result<i64, error> (`const fn`), module audit.raise_temporal_branch, line 2
::hglrt::result<::hgraph::Int> checked_hgl(::hgraph::Int input_hgl);

namespace w_
{
// observed(select: bool, const input: i64) -> i64 (graph), module audit.raise_temporal_branch, line 6
::hgraph::Port<::hgraph::TS<::hgraph::Int>> observed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, ::hgraph::Int input_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// choose(input: i64, select: bool, const limit: i64) -> i64 (graph), module audit.raise_temporal_branch, line 21
::hgraph::Port<::hgraph::TS<::hgraph::Int>> choose_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, ::hgraph::Int limit_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// choose_field(quote: Quote, select: bool, const limit: i64) -> i64 (graph), module audit.raise_temporal_branch, line 31
::hgraph::Port<::hgraph::TS<::hgraph::Int>> choose_field_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::NativeTSB<::hgl::audit_hgl::raise_temporal_branch_hgl::m_::Quote_hgl>> quote_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, ::hgraph::Int limit_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// element(values: list<i64>, select: bool, const limit: i64) -> i64 (graph), module audit.raise_temporal_branch, line 40
::hgraph::Port<::hgraph::TS<::hgraph::Int>> element_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, ::hgraph::Int limit_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// nested(input: i64, select: bool, inner: bool, const limit: i64) -> i64 (graph), module audit.raise_temporal_branch, line 48
::hgraph::Port<::hgraph::TS<::hgraph::Int>> nested_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, ::hgraph::Int limit_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

}  // namespace hgl::audit_hgl::raise_temporal_branch_hgl::m_

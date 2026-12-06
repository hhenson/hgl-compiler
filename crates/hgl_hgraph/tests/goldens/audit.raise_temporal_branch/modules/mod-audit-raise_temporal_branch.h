// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>
#include "type-audit-raise_temporal_branch.h"

// Names this file writes, which no macro of a header above takes.
#undef Quote
#undef audit
#undef checked
#undef choose
#undef choose_field
#undef element
#undef inner
#undef input
#undef limit
#undef nested
#undef observed
#undef quote
#undef raise_temporal_branch
#undef select
#undef values

namespace hgl::audit::raise_temporal_branch::m_
{

// checked(input: i64) -> result<i64, error> (`const fn`), module audit.raise_temporal_branch, line 2
::hglrt::result<::hgraph::Int> checked(::hgraph::Int input);

namespace w_
{
// observed(select: bool, const input: i64) -> i64 (graph), module audit.raise_temporal_branch, line 6
::hgraph::Port<::hgraph::TS<::hgraph::Int>> observed(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select, ::hgraph::Int input);
}  // namespace w_

namespace w_
{
// choose(input: i64, select: bool, const limit: i64) -> i64 (graph), module audit.raise_temporal_branch, line 20
::hgraph::Port<::hgraph::TS<::hgraph::Int>> choose(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select, ::hgraph::Int limit);
}  // namespace w_

namespace w_
{
// choose_field(quote: Quote, select: bool, const limit: i64) -> i64 (graph), module audit.raise_temporal_branch, line 30
::hgraph::Port<::hgraph::TS<::hgraph::Int>> choose_field(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::NativeTSB<::hgl::audit::raise_temporal_branch::m_::Quote>> quote, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select, ::hgraph::Int limit);
}  // namespace w_

namespace w_
{
// element(values: list<i64>, select: bool, const limit: i64) -> i64 (graph), module audit.raise_temporal_branch, line 39
::hgraph::Port<::hgraph::TS<::hgraph::Int>> element(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select, ::hgraph::Int limit);
}  // namespace w_

namespace w_
{
// nested(input: i64, select: bool, inner: bool, const limit: i64) -> i64 (graph), module audit.raise_temporal_branch, line 47
::hgraph::Port<::hgraph::TS<::hgraph::Int>> nested(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner, ::hgraph::Int limit);
}  // namespace w_

}  // namespace hgl::audit::raise_temporal_branch::m_

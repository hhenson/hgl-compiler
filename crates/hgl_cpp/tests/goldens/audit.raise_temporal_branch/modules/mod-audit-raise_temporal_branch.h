// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>

// Names this file writes, which no macro of a header above takes.
#undef audit
#undef checked
#undef input
#undef observed
#undef raise_temporal_branch
#undef select

namespace hgl::audit::raise_temporal_branch::m_
{

// checked(input: i64) -> result<i64, error> (`const fn`), module audit.raise_temporal_branch, line 2
::hglrt::result<::hgraph::Int> checked(::hgraph::Int input);

namespace w_
{
// observed(select: bool, const input: i64) -> i64 (graph), module audit.raise_temporal_branch, line 6
::hgraph::Port<::hgraph::TS<::hgraph::Int>> observed(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> select, ::hgraph::Int input);
}  // namespace w_

}  // namespace hgl::audit::raise_temporal_branch::m_

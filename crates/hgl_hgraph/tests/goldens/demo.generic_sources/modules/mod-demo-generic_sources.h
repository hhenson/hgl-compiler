// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>
#include "type-demo-generic_sources.h"

namespace hgl::demo_hgl::generic_sources_hgl::m_
{

namespace w_::i_::win_hgl
{
// win(const first: Quote, const second: Quote) -> rolling_window<Quote, 3> (source), the instance `demo_generic_sources__Quote`, module demo.generic_sources, line 12
::hgraph::Port<::hgraph::TSW<::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl, 3, 3>> of_1demo_1generic_1sources_1_1Quote_1hgl(::hgraph::Wiring& wiring_, ::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl first_hgl, ::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl second_hgl);
}  // namespace w_::i_::win_hgl

namespace w_::i_::mix_hgl
{
// mix(const whole: i64, const change: i64) -> i64? (source), the instance `i64`, module demo.generic_sources, line 17
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> of_i64_hgl(::hgraph::Wiring& wiring_, ::hgraph::Int whole_hgl, ::hgraph::Int change_hgl);
}  // namespace w_::i_::mix_hgl

}  // namespace hgl::demo_hgl::generic_sources_hgl::m_

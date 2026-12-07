// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>

// Names this file writes, which no macro of a header above takes.
#undef add_configured
#undef apply_graph
#undef child_start
#undef choice
#undef demo
#undef enabled
#undef extra
#undef failing_graph
#undef increment_when_composed
#undef packed_graph
#undef pulse
#undef read_at_start
#undef read_now
#undef seeded
#undef seeded_callbacks
#undef selected
#undef selected_callbacks
#undef selected_failure
#undef selected_fallible_callback
#undef selected_graph_call
#undef selected_if
#undef selected_kept_alias
#undef selected_logger_alias
#undef selected_read_and_write_aliases
#undef selected_sink
#undef selected_switch
#undef selected_switch_aliases
#undef step
#undef store
#undef value
#undef which
#undef wiring_from_store
#undef wrap_generic

namespace hgl::demo::store::child_start::m_
{

namespace w_
{
// read_now(pulse: i64) -> i64 (node), module demo.store.child_start, line 3
::hgraph::Port<::hgraph::TS<::hgraph::Int>> read_now(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse);
}  // namespace w_

namespace w_
{
// read_at_start(pulse: i64) -> i64 (node), module demo.store.child_start, line 8
::hgraph::Port<::hgraph::TS<::hgraph::Int>> read_at_start(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse);
}  // namespace w_

namespace w_
{
// selected_if(enabled: bool, pulse: i64, const step: i64) -> i64 (graph), module demo.store.child_start, line 17
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_if(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse, ::hgraph::Int step);
}  // namespace w_

namespace w_
{
// selected_switch(choice: i64, pulse: i64) -> i64 (graph), module demo.store.child_start, line 31
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_switch(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> choice, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse);
}  // namespace w_

namespace w_
{
// selected_sink(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 44
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_sink(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse);
}  // namespace w_

namespace w_
{
// selected_failure(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 51
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_failure(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse);
}  // namespace w_

namespace w_
{
// selected_logger_alias(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 63
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_logger_alias(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse);
}  // namespace w_

namespace w_
{
// selected_kept_alias(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 73
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_kept_alias(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse);
}  // namespace w_

namespace w_
{
// selected_switch_aliases(choice: i64, pulse: i64) -> i64 (graph), module demo.store.child_start, line 83
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_switch_aliases(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> choice, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse);
}  // namespace w_

namespace w_
{
// selected_read_and_write_aliases(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 99
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_read_and_write_aliases(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse);
}  // namespace w_

namespace w_
{
// add_configured(pulse: i64, const extra: i64) -> i64 (node), module demo.store.child_start, line 143
::hgraph::Port<::hgraph::TS<::hgraph::Int>> add_configured(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse, ::hgraph::Int extra);
}  // namespace w_

namespace w_
{
// wiring_from_store(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 149
::hgraph::Port<::hgraph::TS<::hgraph::Int>> wiring_from_store(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse);
}  // namespace w_

namespace w_
{
// increment_when_composed(pulse: i64) -> i64 (graph), module demo.store.child_start, line 166
::hgraph::Port<::hgraph::TS<::hgraph::Int>> increment_when_composed(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse);
}  // namespace w_

namespace w_
{
// selected_graph_call(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 173
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_graph_call(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse);
}  // namespace w_

namespace w_::c_
{
// touch(value: i64) -> i64 (graph), module demo.store.child_start, line 188
::hgraph::Port<::hgraph::TS<::hgraph::Int>> touch_i64_d17_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value);
}  // namespace w_::c_

namespace w_
{
// selected_callbacks(enabled: bool, pulse: i64, const which: i64) -> i64 (graph), module demo.store.child_start, line 193
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_callbacks(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse, ::hgraph::Int which);
}  // namespace w_

namespace w_
{
// seeded_callbacks(enabled: bool, pulse: i64, const which: i64) -> i64 (graph), module demo.store.child_start, line 213
::hgraph::Port<::hgraph::TS<::hgraph::Int>> seeded_callbacks(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse, ::hgraph::Int which);
}  // namespace w_

namespace w_
{
// failing_graph(pulse: i64) -> i64 (graph), module demo.store.child_start, line 231
::hgraph::Port<::hgraph::TS<::hgraph::Int>> failing_graph(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse);
}  // namespace w_

namespace w_
{
// selected_fallible_callback(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 235
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_fallible_callback(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse);
}  // namespace w_

namespace w_::t_::helpers_011_
{
// selected(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 247
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse);
}  // namespace w_::t_::helpers_011_

namespace w_::t_::helpers_011_
{
// seeded(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 250
::hgraph::Port<::hgraph::TS<::hgraph::Int>> seeded(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse);
}  // namespace w_::t_::helpers_011_

namespace w_::i_::apply_graph
{
// apply_graph(pulse: i64) -> i64 (graph), the instance `function_0___1__0_______`, module demo.store.child_start, line 184
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_1function_10_1_1_11_1_10_1_1_1_1_1_1_1_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse);
}  // namespace w_::i_::apply_graph

namespace w_::i_::apply_graph
{
// apply_graph(pulse: i64) -> i64 (graph), the instance `function_0___1__12_______`, module demo.store.child_start, line 184
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_1function_10_1_1_11_1_112_1_1_1_1_1_1_1_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse);
}  // namespace w_::i_::apply_graph

namespace w_::i_::apply_graph
{
// apply_graph(pulse: i64) -> i64 (graph), the instance `function_0__anonymous_0_6765_false____i64___Connection___Some__i64____________19__0__112____i64_____19__0__114____i64_____14__0__205_______13__1__10_______`, module demo.store.child_start, line 184
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_1function_10_1_1anonymous_10_16765_1false_1_1_1_1i64_1_1_1Connection_1_1_1Some_1_1i64_1_1_1_1_1_1_1_1_1_1_1_119_1_10_1_1112_1_1_1_1i64_1_1_1_1_119_1_10_1_1114_1_1_1_1i64_1_1_1_1_114_1_10_1_1205_1_1_1_1_1_1_113_1_11_1_110_1_1_1_1_1_1_1_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse);
}  // namespace w_::i_::apply_graph

namespace w_::i_::apply_graph
{
// apply_graph(pulse: i64) -> i64 (graph), the instance `function_0___1__21_______`, module demo.store.child_start, line 184
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_1function_10_1_1_11_1_121_1_1_1_1_1_1_1_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse);
}  // namespace w_::i_::apply_graph

namespace w_::i_::packed_graph
{
// packed_graph(pack_0_0: i64) -> i64 (graph), the instance `pack_i64__arguments_0_0__i64`, module demo.store.child_start, line 185
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_1pack_1i64_1_1arguments_10_10_1_1i64_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pack_0_0);
}  // namespace w_::i_::packed_graph

namespace w_::i_::wrap_generic
{
// wrap_generic(value: i64) -> i64 (graph), the instance `i64`, module demo.store.child_start, line 189
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_i64(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value);
}  // namespace w_::i_::wrap_generic

}  // namespace hgl::demo::store::child_start::m_

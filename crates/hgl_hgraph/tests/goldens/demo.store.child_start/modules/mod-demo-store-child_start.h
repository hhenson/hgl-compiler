// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>

namespace hgl::demo_hgl::store_hgl::child_start_hgl::m_
{

namespace w_
{
// read_now(pulse: i64) -> i64 (node), module demo.store.child_start, line 3
::hgraph::Port<::hgraph::TS<::hgraph::Int>> read_now_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl);
}  // namespace w_

namespace w_
{
// read_at_start(pulse: i64) -> i64 (node), module demo.store.child_start, line 8
::hgraph::Port<::hgraph::TS<::hgraph::Int>> read_at_start_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl);
}  // namespace w_

namespace w_
{
// selected_if(enabled: bool, pulse: i64, const step: i64) -> i64 (graph), module demo.store.child_start, line 17
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_if_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::hgraph::Int step_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// selected_switch(choice: i64, pulse: i64) -> i64 (graph), module demo.store.child_start, line 31
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_switch_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> choice_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// selected_sink(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 44
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_sink_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// selected_failure(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 51
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_failure_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// selected_logger_alias(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 63
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_logger_alias_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// selected_kept_alias(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 73
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_kept_alias_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// selected_switch_aliases(choice: i64, pulse: i64) -> i64 (graph), module demo.store.child_start, line 83
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_switch_aliases_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> choice_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// selected_read_and_write_aliases(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 99
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_read_and_write_aliases_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// add_configured(pulse: i64, const extra: i64) -> i64 (node), module demo.store.child_start, line 143
::hgraph::Port<::hgraph::TS<::hgraph::Int>> add_configured_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::hgraph::Int extra_hgl);
}  // namespace w_

namespace w_
{
// wiring_from_store(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 149
::hgraph::Port<::hgraph::TS<::hgraph::Int>> wiring_from_store_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// increment_when_composed(pulse: i64) -> i64 (graph), module demo.store.child_start, line 166
::hgraph::Port<::hgraph::TS<::hgraph::Int>> increment_when_composed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// selected_graph_call(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 173
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_graph_call_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_::c_
{
// touch(value: i64) -> i64 (graph), module demo.store.child_start, line 188
::hgraph::Port<::hgraph::TS<::hgraph::Int>> touch_i64_hgl_d17_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_::c_

namespace w_
{
// selected_callbacks(enabled: bool, pulse: i64, const which: i64) -> i64 (graph), module demo.store.child_start, line 193
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_callbacks_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::hgraph::Int which_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// seeded_callbacks(enabled: bool, pulse: i64, const which: i64) -> i64 (graph), module demo.store.child_start, line 213
::hgraph::Port<::hgraph::TS<::hgraph::Int>> seeded_callbacks_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::hgraph::Int which_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// failing_graph(pulse: i64) -> i64 (graph), module demo.store.child_start, line 231
::hgraph::Port<::hgraph::TS<::hgraph::Int>> failing_graph_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// selected_fallible_callback(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 235
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_fallible_callback_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_::t_::helpers_011_
{
// selected(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 247
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_::t_::helpers_011_

namespace w_::t_::helpers_011_
{
// seeded(enabled: bool, pulse: i64) -> i64 (graph), module demo.store.child_start, line 250
::hgraph::Port<::hgraph::TS<::hgraph::Int>> seeded_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> enabled_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_::t_::helpers_011_

namespace w_::i_::apply_graph_hgl
{
// apply_graph(pulse: i64) -> i64 (graph), the instance `function_0___1__0_______`, module demo.store.child_start, line 184
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_1function_10_1_1_11_1_10_1_1_1_1_1_1_1_1hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_::i_::apply_graph_hgl

namespace w_::i_::apply_graph_hgl
{
// apply_graph(pulse: i64) -> i64 (graph), the instance `function_0___1__12_______`, module demo.store.child_start, line 184
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_1function_10_1_1_11_1_112_1_1_1_1_1_1_1_1hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_::i_::apply_graph_hgl

namespace w_::i_::apply_graph_hgl
{
// apply_graph(pulse: i64) -> i64 (graph), the instance `function_0__anonymous_demo_store_child_start_6765_false____i64___Connection___Some__i64____________19__0__228____i64_____19__0__230____i64_____14__0__462_______13__1__10_______`, module demo.store.child_start, line 184
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_1function_10_1_1anonymous_1demo_1store_1child_1start_16765_1false_1_1_1_1i64_1_1_1Connection_1_1_1Some_1_1i64_1_1_1_1_1_1_1_1_1_1_1_119_1_10_1_1228_1_1_1_1i64_1_1_1_1_119_1_10_1_1230_1_1_1_1i64_1_1_1_1_114_1_10_1_1462_1_1_1_1_1_1_113_1_11_1_110_1_1_1_1_1_1_1_1hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_::i_::apply_graph_hgl

namespace w_::i_::apply_graph_hgl
{
// apply_graph(pulse: i64) -> i64 (graph), the instance `function_0___1__21_______`, module demo.store.child_start, line 184
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_1function_10_1_1_11_1_121_1_1_1_1_1_1_1_1hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pulse_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_::i_::apply_graph_hgl

namespace w_::i_::packed_graph_hgl
{
// packed_graph(pack_0_0: i64) -> i64 (graph), the instance `pack_i64__arguments_0_0__i64`, module demo.store.child_start, line 185
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_1pack_1i64_1_1arguments_10_10_1_1i64_1hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> pack_0_0_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_::i_::packed_graph_hgl

namespace w_::i_::wrap_generic_hgl
{
// wrap_generic(value: i64) -> i64 (graph), the instance `i64`, module demo.store.child_start, line 189
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_i64_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_::i_::wrap_generic_hgl

}  // namespace hgl::demo_hgl::store_hgl::child_start_hgl::m_

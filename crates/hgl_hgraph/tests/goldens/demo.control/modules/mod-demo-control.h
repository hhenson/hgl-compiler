// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>

namespace hgl::demo_hgl::control_hgl::m_
{

namespace w_
{
// count_publications(value: i64) -> i64 (node), module demo.control, line 8
::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_publications_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// halved(divisor: f64) -> f64 (node), module demo.control, line 16
::hgraph::Port<::hgraph::TS<::hgraph::Float>> halved_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> divisor_hgl);
}  // namespace w_

namespace w_
{
// overflow_on_large(value: i64) (node), module demo.control, line 20
void overflow_on_large_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// bypass_ratio(bypass: bool, divisor: f64) -> f64 (graph), module demo.control, line 25
::hgraph::Port<::hgraph::TS<::hgraph::Float>> bypass_ratio_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> bypass_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> divisor_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// guarded(open: bool, value: i64) -> i64 (graph), module demo.control, line 38
::hgraph::Port<::hgraph::TS<::hgraph::Int>> guarded_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// three_way(a: bool, b: bool, x: i64, y: i64, z: i64) -> i64 (graph), module demo.control, line 51
::hgraph::Port<::hgraph::TS<::hgraph::Int>> three_way_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> b_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> z_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// scaled(open: bool, value: i64, const factor: i64) -> i64 (graph), module demo.control, line 65
::hgraph::Port<::hgraph::TS<::hgraph::Int>> scaled_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::hgraph::Int factor_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// adjusted(rising: bool, price: i64) -> i64 (graph), module demo.control, line 77
::hgraph::Port<::hgraph::TS<::hgraph::Int>> adjusted_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> rising_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// either(rising: bool, price: i64) -> i64 (graph), module demo.control, line 90
::hgraph::Port<::hgraph::TS<::hgraph::Int>> either_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> rising_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// routed(route: i64, value: i64) -> i64 (graph), module demo.control, line 101
::hgraph::Port<::hgraph::TS<::hgraph::Int>> routed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> route_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// large(value: i64) -> i64 (graph), module demo.control, line 115
::hgraph::Port<::hgraph::TS<::hgraph::Int>> large_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// chosen_by_config(const wide: bool, open: bool, value: i64) -> i64 (graph), module demo.control, line 125
::hgraph::Port<::hgraph::TS<::hgraph::Int>> chosen_by_config_hgl(::hgraph::Wiring& wiring_, ::hgraph::Bool wide_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// early(open: bool, value: i64) -> i64 (graph), module demo.control, line 141
::hgraph::Port<::hgraph::TS<::hgraph::Int>> early_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// early_reused(open: bool, a: i64, b: i64) -> i64 (graph), module demo.control, line 149
::hgraph::Port<::hgraph::TS<::hgraph::Int>> early_reused_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// early_nested_reused(open: bool, inner: bool, a: i64, b: i64, c: i64) -> i64 (graph), module demo.control, line 162
::hgraph::Port<::hgraph::TS<::hgraph::Int>> early_nested_reused_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> c_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// early_ordinary_var_reused(open: bool, inner: bool, a: i64, b: i64) -> i64 (graph), module demo.control, line 178
::hgraph::Port<::hgraph::TS<::hgraph::Int>> early_ordinary_var_reused_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> inner_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// unmatched(route: str, value: i64) -> i64 (graph), module demo.control, line 213
::hgraph::Port<::hgraph::TS<::hgraph::Int>> unmatched_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> route_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// gated_product(open: bool, price: i64, const factors: list<i64>) -> i64 (graph), module demo.control, line 228
::hgraph::Port<::hgraph::TS<::hgraph::Int>> gated_product_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, const ::hglrt::list<::hgraph::Int>& factors_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_
namespace w_
{
// gated_product(open: bool, price: i64, const factors: list<i64>) -> i64 (graph), module demo.control, line 228, with separate designations
::std::pair<::hgraph::Port<::hgraph::TS<::hgraph::Int>>, ::hgraph::Port<::hgraph::TS<::hgraph::Int>>> gated_product_hgl_refs_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, const ::hglrt::list<::hgraph::Int>& factors_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> ref_01_, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// sized(price: i64, const wide: bool) -> i64 (graph), module demo.control, line 243
::hgraph::Port<::hgraph::TS<::hgraph::Int>> sized_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, ::hgraph::Bool wide_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_
namespace w_
{
// sized(price: i64, const wide: bool) -> i64 (graph), module demo.control, line 243, with separate designations
::std::pair<::hgraph::Port<::hgraph::TS<::hgraph::Int>>, ::hgraph::Port<::hgraph::TS<::hgraph::Int>>> sized_hgl_refs_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, ::hgraph::Bool wide_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> ref_00_, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// gated_by_config(price: i64, const open: bool) -> i64 (graph), module demo.control, line 247
::hgraph::Port<::hgraph::TS<::hgraph::Int>> gated_by_config_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, ::hgraph::Bool open_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_
namespace w_
{
// gated_by_config(price: i64, const open: bool) -> i64 (graph), module demo.control, line 247, with separate designations
::std::pair<::hgraph::Port<::hgraph::TS<::hgraph::Int>>, ::hgraph::Port<::hgraph::TS<::hgraph::Int>>> gated_by_config_hgl_refs_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, ::hgraph::Bool open_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> ref_00_, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// mixed(price: i64, const wide: bool) -> i64 (graph), module demo.control, line 252
::hgraph::Port<::hgraph::TS<::hgraph::Int>> mixed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl, ::hgraph::Bool wide_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// double(value: i64) -> i64 (graph), module demo.control, line 270
::hgraph::Port<::hgraph::TS<::hgraph::Int>> double_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// nested_graph_return(flag: bool, value: i64) -> i64 (graph), module demo.control, line 272
::hgraph::Port<::hgraph::TS<::hgraph::Int>> nested_graph_return_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// shifted_graph_return(flag: bool, value: i64) -> i64 (graph), module demo.control, line 277
::hgraph::Port<::hgraph::TS<::hgraph::Int>> shifted_graph_return_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

// twice(value: i64) -> i64 (`const fn`), module demo.control, line 285
::hgraph::Int twice_hgl(::hgraph::Int value_hgl);

namespace w_
{
// lifted_graph_return(flag: bool, value: i64) -> i64 (graph), module demo.control, line 287
::hgraph::Port<::hgraph::TS<::hgraph::Int>> lifted_graph_return_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// return_outputless(skip: bool, input: i64) (graph), module demo.control, line 301
void return_outputless_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> skip_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// switched_outputless(mode: i64, input: i64) (graph), module demo.control, line 306
void switched_outputless_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> mode_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

// bumped(n: i64) (`const fn`), module demo.control, line 317
void bumped_hgl(::hgraph::Int& n_hgl);

namespace w_
{
// rebound_outputless(skip: bool, input: i64) (graph), module demo.control, line 319
void rebound_outputless_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> skip_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// guarded_return(skip: bool, input: i64) -> i64 (graph), module demo.control, line 329
::hgraph::Port<::hgraph::TS<::hgraph::Int>> guarded_return_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> skip_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// guarded_switch(mode: i64, input: i64) -> i64 (graph), module demo.control, line 334
::hgraph::Port<::hgraph::TS<::hgraph::Int>> guarded_switch_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> mode_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// guarded_rebound(skip: bool, input: i64) -> i64 (graph), module demo.control, line 339
::hgraph::Port<::hgraph::TS<::hgraph::Int>> guarded_rebound_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> skip_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// return_silent(skip: bool, input: i64) -> i64 (graph), module demo.control, line 361
::hgraph::Port<::hgraph::TS<::hgraph::Int>> return_silent_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> skip_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

}  // namespace hgl::demo_hgl::control_hgl::m_

// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>
#include "type-demo-configurations.h"

namespace hgl::demo_hgl::configurations_hgl::m_
{

namespace w_
{
// from_members(const members: set<i64>) -> i64 (source), module demo.configurations, line 39
::hgraph::Port<::hgraph::TS<::hgraph::Int>> from_members_hgl(::hgraph::Wiring& wiring_, const ::hglrt::set<::hgraph::Int>& members_hgl);
}  // namespace w_

namespace w_
{
// from_book(const book: dict<str, i64>) -> i64 (source), module demo.configurations, line 45
::hgraph::Port<::hgraph::TS<::hgraph::Int>> from_book_hgl(::hgraph::Wiring& wiring_, const ::hglrt::dict<::hgraph::Str, ::hgraph::Int>& book_hgl);
}  // namespace w_

namespace w_
{
// shifted(x: i64, const by: tuple<i64, i64>) -> i64 (node), module demo.configurations, line 54
::hgraph::Port<::hgraph::TS<::hgraph::Int>> shifted_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::std::tuple<::hgraph::Int, ::hgraph::Int>& by_hgl);
}  // namespace w_

namespace w_
{
// first(probe: bool, const h: Holder) -> i64 (node), module demo.configurations, line 58
::hgraph::Port<::hgraph::TS<::hgraph::Int>> first_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, const ::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl& h_hgl);
}  // namespace w_

namespace w_
{
// noted_bid(x: i64, const q: Noted) -> i64 (node), module demo.configurations, line 62
::hgraph::Port<::hgraph::TS<::hgraph::Int>> noted_bid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::hgl::demo_hgl::configurations_hgl::m_::Noted_hgl& q_hgl);
}  // namespace w_

namespace w_
{
// nudged(x: i64, const by: i64?) -> i64 (node), module demo.configurations, line 69
::hgraph::Port<::hgraph::TS<::hgraph::Int>> nudged_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::optional<::hgraph::Int> by_hgl);
}  // namespace w_

namespace w_
{
// held_or(x: i64, const h: Holder?) -> i64 (node), module demo.configurations, line 79
::hgraph::Port<::hgraph::TS<::hgraph::Int>> held_or_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::std::optional<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl>& h_hgl);
}  // namespace w_

namespace w_
{
// tagged_or(x: i64, const t: Tagged?) -> i64 (node), module demo.configurations, line 86
::hgraph::Port<::hgraph::TS<::hgraph::Int>> tagged_or_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::std::optional<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl>& t_hgl);
}  // namespace w_

namespace w_
{
// tagged_value(x: i64, const t: Tagged) -> i64 (node), module demo.configurations, line 93
::hgraph::Port<::hgraph::TS<::hgraph::Int>> tagged_value_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl& t_hgl);
}  // namespace w_

namespace w_
{
// tagged_first(x: i64, const tagged: list<Tagged>) -> i64 (node), module demo.configurations, line 97
::hgraph::Port<::hgraph::TS<::hgraph::Int>> tagged_first_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::hglrt::list<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl>& tagged_hgl);
}  // namespace w_

namespace w_
{
// pair_or(x: i64, const t: tuple<i64, i64>?) -> i64 (node), module demo.configurations, line 101
::hgraph::Port<::hgraph::TS<::hgraph::Int>> pair_or_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::std::optional<::std::tuple<::hgraph::Int, ::hgraph::Int>>& t_hgl);
}  // namespace w_

namespace w_
{
// held_first(x: i64, const hs: list<Holder>) -> i64 (node), module demo.configurations, line 108
::hgraph::Port<::hgraph::TS<::hgraph::Int>> held_first_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::hglrt::list<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl>& hs_hgl);
}  // namespace w_

namespace w_
{
// paired(x: i64, const ts: list<tuple<i64, i64>>) -> i64 (node), module demo.configurations, line 112
::hgraph::Port<::hgraph::TS<::hgraph::Int>> paired_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Int>>& ts_hgl);
}  // namespace w_

namespace w_
{
// fixed(x: i64, const fs: list<i64, 2>) -> i64 (node), module demo.configurations, line 116
::hgraph::Port<::hgraph::TS<::hgraph::Int>> fixed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::std::array<::hgraph::Int, 2>& fs_hgl);
}  // namespace w_

namespace w_
{
// failed_label(x: i64, const failure: error) -> str (node), module demo.configurations, line 121
::hgraph::Port<::hgraph::TS<::hgraph::Str>> failed_label_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::hglrt::error& failure_hgl);
}  // namespace w_

namespace w_
{
// error_or(x: i64, const failure: error?) -> str (node), module demo.configurations, line 129
::hgraph::Port<::hgraph::TS<::hgraph::Str>> error_or_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::std::optional<::hglrt::error>& failure_hgl);
}  // namespace w_

namespace w_
{
// errors_first(x: i64, const failures: list<error>) -> str (node), module demo.configurations, line 136
::hgraph::Port<::hgraph::TS<::hgraph::Str>> errors_first_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::hglrt::list<::hglrt::error>& failures_hgl);
}  // namespace w_

namespace w_
{
// both(x: i64) -> i64 (graph), module demo.configurations, line 141
::hgraph::Port<::hgraph::TS<::hgraph::Int>> both_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// holders(probe: bool) -> i64 (graph), module demo.configurations, line 145
::hgraph::Port<::hgraph::TS<::hgraph::Int>> holders_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// join_text(a: str, b: str) -> str (node), module demo.configurations, line 149
::hgraph::Port<::hgraph::TS<::hgraph::Str>> join_text_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> b_hgl);
}  // namespace w_

namespace w_
{
// error_codes(x: i64) -> str (graph), module demo.configurations, line 153
::hgraph::Port<::hgraph::TS<::hgraph::Str>> error_codes_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// mark(x: i64, const failure: error?) -> i64 (node), module demo.configurations, line 162
::hgraph::Port<::hgraph::TS<::hgraph::Int>> mark_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::std::optional<::hglrt::error>& failure_hgl);
}  // namespace w_

namespace w_
{
// selected(second: bool, ref a: i64, ref b: i64) -> ref i64 (node), module demo.configurations, line 166
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl);
}  // namespace w_

namespace w_
{
// seen(x: i64) -> i64 (node), module demo.configurations, line 173
::hgraph::Port<::hgraph::TS<::hgraph::Int>> seen_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl);
}  // namespace w_

namespace w_
{
// equal_marks(second: bool, x: i64) -> i64 (graph), module demo.configurations, line 177
::hgraph::Port<::hgraph::TS<::hgraph::Int>> equal_marks_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// equal_errors(second: bool, x: i64) -> i64 (graph), module demo.configurations, line 180
::hgraph::Port<::hgraph::TS<::hgraph::Int>> equal_errors_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// other_errors(second: bool, x: i64) -> i64 (graph), module demo.configurations, line 183
::hgraph::Port<::hgraph::TS<::hgraph::Int>> other_errors_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

// const not_a_number: f64 (UNIT-13), module demo.configurations, line 187
const ::hgraph::Float& not_a_number_hgl();

namespace w_
{
// weighed(x: i64, const by: tuple<error?, f64>) -> i64 (node), module demo.configurations, line 189
::hgraph::Port<::hgraph::TS<::hgraph::Int>> weighed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::std::tuple<::std::optional<::hglrt::error>, ::hgraph::Float>& by_hgl);
}  // namespace w_

namespace w_
{
// equal_nans(second: bool, x: i64) -> i64 (graph), module demo.configurations, line 193
::hgraph::Port<::hgraph::TS<::hgraph::Int>> equal_nans_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// other_zeros(second: bool, x: i64) -> i64 (graph), module demo.configurations, line 196
::hgraph::Port<::hgraph::TS<::hgraph::Int>> other_zeros_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// differ(a: bool, b: bool) -> bool (node), module demo.configurations, line 199
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> differ_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> b_hgl);
}  // namespace w_

namespace w_
{
// nested_parts(x: i64, const t: tuple<i64, list<tuple<i64, str>, 2>>) -> i64 (node), module demo.configurations, line 205
::hgraph::Port<::hgraph::TS<::hgraph::Int>> nested_parts_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::std::tuple<::hgraph::Int, ::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>>& t_hgl);
}  // namespace w_

namespace w_
{
// nullable_part(x: i64, const t: tuple<tuple<i64, i64>?, i64>) -> i64 (node), module demo.configurations, line 209
::hgraph::Port<::hgraph::TS<::hgraph::Int>> nullable_part_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::std::tuple<::std::optional<::std::tuple<::hgraph::Int, ::hgraph::Int>>, ::hgraph::Int>& t_hgl);
}  // namespace w_

namespace w_
{
// fixed_or(x: i64, const fs: list<i64, 2>?) -> i64 (node), module demo.configurations, line 213
::hgraph::Port<::hgraph::TS<::hgraph::Int>> fixed_or_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::std::optional<::std::array<::hgraph::Int, 2>>& fs_hgl);
}  // namespace w_

namespace w_
{
// opaque_part(x: i64, const t: tuple<set<i64>, i64>) -> i64 (node), module demo.configurations, line 220
::hgraph::Port<::hgraph::TS<::hgraph::Int>> opaque_part_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, const ::std::tuple<::hglrt::set<::hgraph::Int>, ::hgraph::Int>& t_hgl);
}  // namespace w_

namespace w_
{
// pair_weight(x: f64, const by: tuple<f64, f64>) -> i64 (node), module demo.configurations, line 227
::hgraph::Port<::hgraph::TS<::hgraph::Int>> pair_weight_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::std::tuple<::hgraph::Float, ::hgraph::Float>& by_hgl);
}  // namespace w_

namespace w_
{
// list_weight(x: f64, const by: list<f64, 2>) -> i64 (node), module demo.configurations, line 236
::hgraph::Port<::hgraph::TS<::hgraph::Int>> list_weight_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::std::array<::hgraph::Float, 2>& by_hgl);
}  // namespace w_

namespace w_
{
// nullable_weight(x: f64, const by: tuple<f64, f64>?) -> i64 (node), module demo.configurations, line 245
::hgraph::Port<::hgraph::TS<::hgraph::Int>> nullable_weight_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::std::optional<::std::tuple<::hgraph::Float, ::hgraph::Float>>& by_hgl);
}  // namespace w_

namespace w_
{
// digits(a: i64, b: i64, c: i64, d: i64) -> i64 (node), module demo.configurations, line 255
::hgraph::Port<::hgraph::TS<::hgraph::Int>> digits_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> c_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> d_hgl);
}  // namespace w_

namespace w_
{
// pair_signs(x: f64) -> i64 (graph), module demo.configurations, line 259
::hgraph::Port<::hgraph::TS<::hgraph::Int>> pair_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// list_signs(x: f64) -> i64 (graph), module demo.configurations, line 267
::hgraph::Port<::hgraph::TS<::hgraph::Int>> list_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// nullable_signs(x: f64) -> i64 (graph), module demo.configurations, line 275
::hgraph::Port<::hgraph::TS<::hgraph::Int>> nullable_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// nested_weight(x: f64, const by: tuple<list<tuple<f64, f64>, 1>, i64>) -> i64 (node), module demo.configurations, line 283
::hgraph::Port<::hgraph::TS<::hgraph::Int>> nested_weight_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::std::tuple<::std::array<::std::tuple<::hgraph::Float, ::hgraph::Float>, 1>, ::hgraph::Int>& by_hgl);
}  // namespace w_

namespace w_
{
// nested_signs(x: f64) -> i64 (graph), module demo.configurations, line 292
::hgraph::Port<::hgraph::TS<::hgraph::Int>> nested_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

// pair_over(x: f64, by: tuple<f64, f64>) -> bool (`const fn`), module demo.configurations, line 301
::hgraph::Bool pair_over_hgl(::hgraph::Float x_hgl, const ::std::tuple<::hgraph::Float, ::hgraph::Float>& by_hgl);

namespace w_
{
// lifted_pair_signs(x: f64) -> bool (graph), module demo.configurations, line 303
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> lifted_pair_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// scale_pair_weight(x: f64, of: tuple<Scale, f64>) -> i64 (node), module demo.configurations, line 308
::hgraph::Port<::hgraph::TS<::hgraph::Int>> scale_pair_weight_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Float>>>> of_hgl);
}  // namespace w_

namespace w_
{
// scale_list_weight(x: f64, of: list<Scale, 2>) -> i64 (node), module demo.configurations, line 317
::hgraph::Port<::hgraph::TS<::hgraph::Int>> scale_list_weight_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::hgraph::Port<::hgraph::TSL<::hgraph::NativeTSB<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>, 2>> of_hgl);
}  // namespace w_

namespace w_
{
// scale_pair_signs(x: f64) -> i64 (graph), module demo.configurations, line 326
::hgraph::Port<::hgraph::TS<::hgraph::Int>> scale_pair_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// scale_list_signs(x: f64) -> i64 (graph), module demo.configurations, line 334
::hgraph::Port<::hgraph::TS<::hgraph::Int>> scale_list_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// above(x: f64, const by: tuple<set<i64>, f64>) -> bool (node), module demo.configurations, line 345
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> above_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::std::tuple<::hglrt::set<::hgraph::Int>, ::hgraph::Float>& by_hgl);
}  // namespace w_

namespace w_
{
// above_part(x: f64, const by: tuple<list<f64>, i64>) -> bool (node), module demo.configurations, line 349
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> above_part_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::std::tuple<::hglrt::list<::hgraph::Float>, ::hgraph::Int>& by_hgl);
}  // namespace w_

namespace w_
{
// part_signs(x: f64) -> bool (graph), module demo.configurations, line 353
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> part_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// signs(x: f64) -> bool (graph), module demo.configurations, line 355
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// over(x: f64, const by: f64) -> bool (node), module demo.configurations, line 357
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> over_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::hgraph::Float by_hgl);
}  // namespace w_

namespace w_
{
// native_signs(x: f64) -> bool (graph), module demo.configurations, line 362
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> native_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// scaled(x: f64, const s: Scale) -> bool (node), module demo.configurations, line 366
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> scaled_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl& s_hgl);
}  // namespace w_

namespace w_
{
// bundle_signs(x: f64) -> bool (graph), module demo.configurations, line 370
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> bundle_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// nested_scaled(x: f64, const s: NestedScale) -> bool (node), module demo.configurations, line 373
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> nested_scaled_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl& s_hgl);
}  // namespace w_

namespace w_
{
// nested_bundle_signs(x: f64) -> bool (graph), module demo.configurations, line 377
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> nested_bundle_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

// scaled_value(x: f64, s: Scale) -> bool (`const fn`), module demo.configurations, line 383
::hgraph::Bool scaled_value_hgl(::hgraph::Float x_hgl, const ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl& s_hgl);

namespace w_
{
// lifted_bundle_signs(x: f64) -> bool (graph), module demo.configurations, line 385
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> lifted_bundle_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// tagged_scaled(x: f64, const s: TaggedScale) -> bool (node), module demo.configurations, line 393
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> tagged_scaled_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, const ::hgl::demo_hgl::configurations_hgl::m_::TaggedScale_hgl& s_hgl);
}  // namespace w_

namespace w_
{
// tagged_signs(x: f64) -> bool (graph), module demo.configurations, line 397
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> tagged_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

// over_value(x: f64, by: f64) -> bool (`const fn`), module demo.configurations, line 403
::hgraph::Bool over_value_hgl(::hgraph::Float x_hgl, ::hgraph::Float by_hgl);

namespace w_
{
// lifted_signs(x: f64) -> bool (graph), module demo.configurations, line 405
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> lifted_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// captured_over(x: f64, const by: f64) -> bool (graph), module demo.configurations, line 408
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> captured_over_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::hgraph::Float by_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// captured_signs(x: f64) -> bool (graph), module demo.configurations, line 410
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> captured_signs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

// member_of(x: i64, members: set<i64>) -> bool (`const fn`), module demo.configurations, line 413
::hgraph::Bool member_of_hgl(::hgraph::Int x_hgl, const ::hglrt::set<::hgraph::Int>& members_hgl);

namespace w_
{
// checked(x: i64) -> bool (graph), module demo.configurations, line 420
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> checked_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

// looked(x: str, book: dict<str, i64>) -> i64 (`const fn`), module demo.configurations, line 422
::hgraph::Int looked_hgl(const ::hgraph::Str& x_hgl, const ::hglrt::dict<::hgraph::Str, ::hgraph::Int>& book_hgl);

namespace w_
{
// booked(x: str) -> i64 (graph), module demo.configurations, line 428
::hgraph::Port<::hgraph::TS<::hgraph::Int>> booked_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// summed(key: str, const members: set<i64>) -> i64 (node), module demo.configurations, line 431
::hgraph::Port<::hgraph::TS<::hgraph::Int>> summed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, const ::hglrt::set<::hgraph::Int>& members_hgl);
}  // namespace w_

namespace w_
{
// fallback(key: str, const values: list<i64>) -> i64 (node), module demo.configurations, line 439
::hgraph::Port<::hgraph::TS<::hgraph::Int>> fallback_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, const ::hglrt::list<::hgraph::Int>& values_hgl);
}  // namespace w_

namespace w_
{
// branch(flag: bool, key: str, const members: set<i64>) -> i64 (graph), module demo.configurations, line 443
::hgraph::Port<::hgraph::TS<::hgraph::Int>> branch_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, const ::hglrt::set<::hgraph::Int>& members_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

}  // namespace hgl::demo_hgl::configurations_hgl::m_

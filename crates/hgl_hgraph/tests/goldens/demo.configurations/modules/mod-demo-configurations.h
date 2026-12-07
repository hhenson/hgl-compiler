// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>
#include "type-demo-configurations.h"

// Names this file writes, which no macro of a header above takes.
#undef Holder
#undef NestedScale
#undef Noted
#undef Scale
#undef Tagged
#undef TaggedScale
#undef a
#undef above
#undef b
#undef book
#undef booked
#undef both
#undef branch
#undef bundle_signs
#undef by
#undef captured_over
#undef captured_signs
#undef checked
#undef configurations
#undef demo
#undef differ
#undef error
#undef error_codes
#undef error_or
#undef errors_first
#undef failed_label
#undef failure
#undef failures
#undef fallback
#undef first
#undef fixed
#undef flag
#undef from_book
#undef from_members
#undef fs
#undef h
#undef held_first
#undef held_or
#undef holders
#undef hs
#undef join_text
#undef key
#undef lifted_bundle_signs
#undef lifted_signs
#undef looked
#undef member_of
#undef members
#undef native_signs
#undef nested_bundle_signs
#undef nested_scaled
#undef noted_bid
#undef nudged
#undef over
#undef over_value
#undef pair_or
#undef paired
#undef probe
#undef q
#undef s
#undef scaled
#undef scaled_value
#undef shifted
#undef signs
#undef summed
#undef t
#undef tagged
#undef tagged_first
#undef tagged_or
#undef tagged_scaled
#undef tagged_signs
#undef tagged_value
#undef ts
#undef values
#undef x

namespace hgl::demo::configurations::m_
{

namespace w_
{
// from_members(const members: set<i64>) -> i64 (source), module demo.configurations, line 39
::hgraph::Port<::hgraph::TS<::hgraph::Int>> from_members(::hgraph::Wiring& wiring_, const ::hglrt::set<::hgraph::Int>& members);
}  // namespace w_

namespace w_
{
// from_book(const book: dict<str, i64>) -> i64 (source), module demo.configurations, line 45
::hgraph::Port<::hgraph::TS<::hgraph::Int>> from_book(::hgraph::Wiring& wiring_, const ::hglrt::dict<::hgraph::Str, ::hgraph::Int>& book);
}  // namespace w_

namespace w_
{
// shifted(x: i64, const by: tuple<i64, i64>) -> i64 (node), module demo.configurations, line 54
::hgraph::Port<::hgraph::TS<::hgraph::Int>> shifted(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x, const ::std::tuple<::hgraph::Int, ::hgraph::Int>& by);
}  // namespace w_

namespace w_
{
// first(probe: bool, const h: Holder) -> i64 (node), module demo.configurations, line 58
::hgraph::Port<::hgraph::TS<::hgraph::Int>> first(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe, const ::hgl::demo::configurations::m_::Holder& h);
}  // namespace w_

namespace w_
{
// noted_bid(x: i64, const q: Noted) -> i64 (node), module demo.configurations, line 62
::hgraph::Port<::hgraph::TS<::hgraph::Int>> noted_bid(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x, const ::hgl::demo::configurations::m_::Noted& q);
}  // namespace w_

namespace w_
{
// nudged(x: i64, const by: i64?) -> i64 (node), module demo.configurations, line 69
::hgraph::Port<::hgraph::TS<::hgraph::Int>> nudged(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x, ::std::optional<::hgraph::Int> by);
}  // namespace w_

namespace w_
{
// held_or(x: i64, const h: Holder?) -> i64 (node), module demo.configurations, line 79
::hgraph::Port<::hgraph::TS<::hgraph::Int>> held_or(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x, const ::std::optional<::hgl::demo::configurations::m_::Holder>& h);
}  // namespace w_

namespace w_
{
// tagged_or(x: i64, const t: Tagged?) -> i64 (node), module demo.configurations, line 86
::hgraph::Port<::hgraph::TS<::hgraph::Int>> tagged_or(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x, const ::std::optional<::hgl::demo::configurations::m_::Tagged>& t);
}  // namespace w_

namespace w_
{
// tagged_value(x: i64, const t: Tagged) -> i64 (node), module demo.configurations, line 93
::hgraph::Port<::hgraph::TS<::hgraph::Int>> tagged_value(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x, const ::hgl::demo::configurations::m_::Tagged& t);
}  // namespace w_

namespace w_
{
// tagged_first(x: i64, const tagged: list<Tagged>) -> i64 (node), module demo.configurations, line 97
::hgraph::Port<::hgraph::TS<::hgraph::Int>> tagged_first(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x, const ::hglrt::list<::hgl::demo::configurations::m_::Tagged>& tagged);
}  // namespace w_

namespace w_
{
// pair_or(x: i64, const t: tuple<i64, i64>?) -> i64 (node), module demo.configurations, line 101
::hgraph::Port<::hgraph::TS<::hgraph::Int>> pair_or(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x, const ::std::optional<::std::tuple<::hgraph::Int, ::hgraph::Int>>& t);
}  // namespace w_

namespace w_
{
// held_first(x: i64, const hs: list<Holder>) -> i64 (node), module demo.configurations, line 108
::hgraph::Port<::hgraph::TS<::hgraph::Int>> held_first(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x, const ::hglrt::list<::hgl::demo::configurations::m_::Holder>& hs);
}  // namespace w_

namespace w_
{
// paired(x: i64, const ts: list<tuple<i64, i64>>) -> i64 (node), module demo.configurations, line 112
::hgraph::Port<::hgraph::TS<::hgraph::Int>> paired(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x, const ::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Int>>& ts);
}  // namespace w_

namespace w_
{
// fixed(x: i64, const fs: list<i64, 2>) -> i64 (node), module demo.configurations, line 116
::hgraph::Port<::hgraph::TS<::hgraph::Int>> fixed(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x, const ::std::array<::hgraph::Int, 2>& fs);
}  // namespace w_

namespace w_
{
// failed_label(x: i64, const failure: error) -> str (node), module demo.configurations, line 121
::hgraph::Port<::hgraph::TS<::hgraph::Str>> failed_label(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x, const ::hglrt::error& failure);
}  // namespace w_

namespace w_
{
// error_or(x: i64, const failure: error?) -> str (node), module demo.configurations, line 129
::hgraph::Port<::hgraph::TS<::hgraph::Str>> error_or(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x, const ::std::optional<::hglrt::error>& failure);
}  // namespace w_

namespace w_
{
// errors_first(x: i64, const failures: list<error>) -> str (node), module demo.configurations, line 136
::hgraph::Port<::hgraph::TS<::hgraph::Str>> errors_first(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x, const ::hglrt::list<::hglrt::error>& failures);
}  // namespace w_

namespace w_
{
// both(x: i64) -> i64 (graph), module demo.configurations, line 141
::hgraph::Port<::hgraph::TS<::hgraph::Int>> both(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x);
}  // namespace w_

namespace w_
{
// holders(probe: bool) -> i64 (graph), module demo.configurations, line 145
::hgraph::Port<::hgraph::TS<::hgraph::Int>> holders(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe);
}  // namespace w_

namespace w_
{
// join_text(a: str, b: str) -> str (node), module demo.configurations, line 149
::hgraph::Port<::hgraph::TS<::hgraph::Str>> join_text(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> a, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> b);
}  // namespace w_

namespace w_
{
// error_codes(x: i64) -> str (graph), module demo.configurations, line 153
::hgraph::Port<::hgraph::TS<::hgraph::Str>> error_codes(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x);
}  // namespace w_

namespace w_
{
// above(x: f64, const by: tuple<f64, f64>) -> bool (node), module demo.configurations, line 162
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> above(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x, const ::std::tuple<::hgraph::Float, ::hgraph::Float>& by);
}  // namespace w_

namespace w_
{
// differ(a: bool, b: bool) -> bool (node), module demo.configurations, line 166
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> differ(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> a, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> b);
}  // namespace w_

namespace w_
{
// signs(x: f64) -> bool (graph), module demo.configurations, line 170
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> signs(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x);
}  // namespace w_

namespace w_
{
// over(x: f64, const by: f64) -> bool (node), module demo.configurations, line 172
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> over(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x, ::hgraph::Float by);
}  // namespace w_

namespace w_
{
// native_signs(x: f64) -> bool (graph), module demo.configurations, line 177
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> native_signs(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x);
}  // namespace w_

namespace w_
{
// scaled(x: f64, const s: Scale) -> bool (node), module demo.configurations, line 181
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> scaled(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x, const ::hgl::demo::configurations::m_::Scale& s);
}  // namespace w_

namespace w_
{
// bundle_signs(x: f64) -> bool (graph), module demo.configurations, line 185
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> bundle_signs(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x);
}  // namespace w_

namespace w_
{
// nested_scaled(x: f64, const s: NestedScale) -> bool (node), module demo.configurations, line 188
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> nested_scaled(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x, const ::hgl::demo::configurations::m_::NestedScale& s);
}  // namespace w_

namespace w_
{
// nested_bundle_signs(x: f64) -> bool (graph), module demo.configurations, line 192
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> nested_bundle_signs(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x);
}  // namespace w_

// scaled_value(x: f64, s: Scale) -> bool (`const fn`), module demo.configurations, line 198
::hgraph::Bool scaled_value(::hgraph::Float x, const ::hgl::demo::configurations::m_::Scale& s);

namespace w_
{
// lifted_bundle_signs(x: f64) -> bool (graph), module demo.configurations, line 200
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> lifted_bundle_signs(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x);
}  // namespace w_

namespace w_
{
// tagged_scaled(x: f64, const s: TaggedScale) -> bool (node), module demo.configurations, line 208
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> tagged_scaled(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x, const ::hgl::demo::configurations::m_::TaggedScale& s);
}  // namespace w_

namespace w_
{
// tagged_signs(x: f64) -> bool (graph), module demo.configurations, line 212
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> tagged_signs(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x);
}  // namespace w_

// over_value(x: f64, by: f64) -> bool (`const fn`), module demo.configurations, line 218
::hgraph::Bool over_value(::hgraph::Float x, ::hgraph::Float by);

namespace w_
{
// lifted_signs(x: f64) -> bool (graph), module demo.configurations, line 220
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> lifted_signs(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x);
}  // namespace w_

namespace w_
{
// captured_over(x: f64, const by: f64) -> bool (graph), module demo.configurations, line 223
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> captured_over(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x, ::hgraph::Float by);
}  // namespace w_

namespace w_
{
// captured_signs(x: f64) -> bool (graph), module demo.configurations, line 225
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> captured_signs(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Float>> x);
}  // namespace w_

// member_of(x: i64, members: set<i64>) -> bool (`const fn`), module demo.configurations, line 228
::hgraph::Bool member_of(::hgraph::Int x, const ::hglrt::set<::hgraph::Int>& members);

namespace w_
{
// checked(x: i64) -> bool (graph), module demo.configurations, line 235
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> checked(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x);
}  // namespace w_

// looked(x: str, book: dict<str, i64>) -> i64 (`const fn`), module demo.configurations, line 237
::hgraph::Int looked(const ::hgraph::Str& x, const ::hglrt::dict<::hgraph::Str, ::hgraph::Int>& book);

namespace w_
{
// booked(x: str) -> i64 (graph), module demo.configurations, line 243
::hgraph::Port<::hgraph::TS<::hgraph::Int>> booked(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> x);
}  // namespace w_

namespace w_
{
// summed(key: str, const members: set<i64>) -> i64 (node), module demo.configurations, line 246
::hgraph::Port<::hgraph::TS<::hgraph::Int>> summed(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key, const ::hglrt::set<::hgraph::Int>& members);
}  // namespace w_

namespace w_
{
// fallback(key: str, const values: list<i64>) -> i64 (node), module demo.configurations, line 254
::hgraph::Port<::hgraph::TS<::hgraph::Int>> fallback(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key, const ::hglrt::list<::hgraph::Int>& values);
}  // namespace w_

namespace w_
{
// branch(flag: bool, key: str, const members: set<i64>) -> i64 (graph), module demo.configurations, line 258
::hgraph::Port<::hgraph::TS<::hgraph::Int>> branch(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key, const ::hglrt::set<::hgraph::Int>& members);
}  // namespace w_

}  // namespace hgl::demo::configurations::m_

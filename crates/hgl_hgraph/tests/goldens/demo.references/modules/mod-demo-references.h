// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>

namespace hgl::demo_hgl::references_hgl::m_
{

namespace w_
{
// pick(flag: bool, ref low: i64, ref high: i64) -> ref i64 (node), module demo.references, line 9
::hgraph::Port<::hgraph::TS<::hgraph::Int>> pick_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> high_hgl);
}  // namespace w_

namespace w_
{
// follow(item: i64) -> i64 (node), module demo.references, line 17
::hgraph::Port<::hgraph::TS<::hgraph::Int>> follow_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> item_hgl);
}  // namespace w_

namespace w_
{
// picked(flag: bool, low: i64, high: i64) -> i64 (graph), module demo.references, line 21
::hgraph::Port<::hgraph::TS<::hgraph::Int>> picked_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> high_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// present(probe: bool, ref target: i64) -> i64 (node), module demo.references, line 37
::hgraph::Port<::hgraph::TS<::hgraph::Int>> present_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> target_hgl);
}  // namespace w_

namespace w_
{
// sample_picked(take: bool, flag: bool, low: i64, high: i64) -> i64 (graph), module demo.references, line 55
::hgraph::Port<::hgraph::TS<::hgraph::Int>> sample_picked_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> high_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// choose(flag: i64, low: i64, high: i64) -> ref i64 (node), module demo.references, line 70
::hgraph::Port<::hgraph::TS<::hgraph::Int>> choose_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> high_hgl);
}  // namespace w_

namespace w_
{
// chosen(flag: i64, sel: bool, a: i64, b: i64, high: i64) -> i64 (graph), module demo.references, line 79
::hgraph::Port<::hgraph::TS<::hgraph::Int>> chosen_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> sel_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> high_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// route(idx: i64, items: list<i64, 2>) -> ref i64 (node), module demo.references, line 95
::hgraph::Port<::hgraph::TS<::hgraph::Int>> route_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> idx_hgl, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> items_hgl);
}  // namespace w_

namespace w_
{
// set_item(slot: i64, reading: i64) -> list<i64, 2> (node), module demo.references, line 99
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> set_item_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// pick_list(flag: bool, ref low: list<i64, 2>, ref high: list<i64, 2>) -> ref list<i64, 2> (node), module demo.references, line 103
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> pick_list_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> low_hgl, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> high_hgl);
}  // namespace w_

namespace w_
{
// routed(idx: i64, flag: bool, low_slot: i64, low: i64, high_slot: i64, high: i64) -> i64 (graph), module demo.references, line 110
::hgraph::Port<::hgraph::TS<::hgraph::Int>> routed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> idx_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_slot_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> high_slot_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> high_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// write_entry(changed_key: str, price: i64?) -> dict<str, i64> (node), module demo.references, line 136
::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> write_entry_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> changed_key_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> price_hgl);
}  // namespace w_

namespace w_
{
// selected(key: str, changed_key: str, price: i64?) -> i64 (graph), module demo.references, line 143
::hgraph::Port<::hgraph::TS<::hgraph::Int>> selected_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> changed_key_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> price_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// present_item(probe: bool, item: i64) -> bool (node), module demo.references, line 154
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> present_item_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> item_hgl);
}  // namespace w_

namespace w_
{
// selected_present(probe: bool, key: str, changed_key: str, price: i64?) -> bool (graph), module demo.references, line 158
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> selected_present_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> changed_key_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> price_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// entry_a(changed_key: str, price: i64?) -> i64 (graph), module demo.references, line 171
::hgraph::Port<::hgraph::TS<::hgraph::Int>> entry_a_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> changed_key_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> price_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// withdrawn(on: bool, ref low: i64) -> ref i64 (node), module demo.references, line 182
::hgraph::Port<::hgraph::TS<::hgraph::Int>> withdrawn_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> on_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl);
}  // namespace w_

namespace w_
{
// handed(take: bool, ref target: i64) -> ref i64 (node), module demo.references, line 190
::hgraph::Port<::hgraph::TS<::hgraph::Int>> handed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> target_hgl);
}  // namespace w_

namespace w_
{
// handed_on(take: bool, on: bool, low: i64) -> i64 (graph), module demo.references, line 194
::hgraph::Port<::hgraph::TS<::hgraph::Int>> handed_on_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> on_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// handed_if_valid(take: bool, ref target: i64) -> ref i64 (node), module demo.references, line 204
::hgraph::Port<::hgraph::TS<::hgraph::Int>> handed_if_valid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> target_hgl);
}  // namespace w_

namespace w_
{
// handed_on_if_valid(take: bool, on: bool, low: i64) -> i64 (graph), module demo.references, line 208
::hgraph::Port<::hgraph::TS<::hgraph::Int>> handed_on_if_valid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> on_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// holds_one(take: bool, ref target: i64) -> bool (node), module demo.references, line 219
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> holds_one_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> target_hgl);
}  // namespace w_

namespace w_
{
// holds_withdrawn(take: bool, on: bool, low: i64) -> bool (graph), module demo.references, line 223
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> holds_withdrawn_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> on_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// handed_doubled(take: bool, on: bool, low: i64) -> i64 (graph), module demo.references, line 235
::hgraph::Port<::hgraph::TS<::hgraph::Int>> handed_doubled_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> on_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// handed_or_low(chooses: bool, take: bool, on: bool, low: i64) -> i64 (graph), module demo.references, line 245
::hgraph::Port<::hgraph::TS<::hgraph::Int>> handed_or_low_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> chooses_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> on_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_::i_::sampled_hgl
{
// sampled(take: bool, ref target: i64) -> ref i64 (node), the instance `i64`, module demo.references, line 51
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_i64_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> take_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> target_hgl);
}  // namespace w_::i_::sampled_hgl

}  // namespace hgl::demo_hgl::references_hgl::m_

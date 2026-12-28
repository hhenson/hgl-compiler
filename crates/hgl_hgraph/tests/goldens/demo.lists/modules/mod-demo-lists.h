// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>

namespace hgl::demo_hgl::lists_hgl::m_
{

namespace w_
{
// readings(count: i64) -> list<i64> (node), module demo.lists, line 10
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> readings_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl);
}  // namespace w_

// sum(values: list<i64>) -> i64 (`const fn`), module demo.lists, line 24
::hgraph::Int sum_hgl(const ::hglrt::list<::hgraph::Int>& values_hgl);

// doubled_prices(prices: dict<str, f64>) -> list<f64> (`const fn`), module demo.lists, line 31
::hglrt::list<::hgraph::Float> doubled_prices_hgl(const ::hglrt::dict<::hgraph::Str, ::hgraph::Float>& prices_hgl);

// fixed_values() -> list<i64, 2> (`const fn`), module demo.lists, line 35
::std::array<::hgraph::Int, 2> fixed_values_hgl();

// replaced_while_read() -> i64 (`const fn`), module demo.lists, line 38
::hgraph::Int replaced_while_read_hgl();

// price_keys(prices: dict<str, f64>) -> list<str> (`const fn`), module demo.lists, line 47
::hglrt::list<::hgraph::Str> price_keys_hgl(const ::hglrt::dict<::hgraph::Str, ::hgraph::Float>& prices_hgl);

namespace w_
{
// total(count: i64) -> i64 (graph), module demo.lists, line 51
::hgraph::Port<::hgraph::TS<::hgraph::Int>> total_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// changes(values: list<i64>) -> list<i64> (node), module demo.lists, line 54
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> changes_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl);
}  // namespace w_

namespace w_
{
// changes_of(count: i64) -> list<i64> (graph), module demo.lists, line 58
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> changes_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// set_slot(slot: i64, reading: i64) -> list<i64, 2> (node), module demo.lists, line 61
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> set_slot_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// probe_pair(probe: bool, pair: list<i64, 2>, slot: i64) -> list<bool, 3> (node), module demo.lists, line 66
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Bool>, 3>> probe_pair_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> pair_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl);
}  // namespace w_

namespace w_
{
// observe(probe: bool, slot: i64, reading: i64, at: i64) -> list<bool, 3> (graph), module demo.lists, line 72
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Bool>, 3>> observe_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> at_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// read_slot(pair: list<i64, 2>, slot: i64) -> i64 (node), module demo.lists, line 76
::hgraph::Port<::hgraph::TS<::hgraph::Int>> read_slot_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> pair_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl);
}  // namespace w_

namespace w_
{
// slot_of(slot: i64, reading: i64, at: i64) -> i64 (graph), module demo.lists, line 80
::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> at_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

// span(low: i64, high: i64) -> i64 (`const fn`), module demo.lists, line 82
::hgraph::Int span_hgl(::hgraph::Int low_hgl, ::hgraph::Int high_hgl);

namespace w_
{
// span_of(slot: i64, reading: i64) -> i64 (graph), module demo.lists, line 85
::hgraph::Port<::hgraph::TS<::hgraph::Int>> span_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// set_part(first: bool, value: i64) -> tuple<i64, i64> (node), module demo.lists, line 91
::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> set_part_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> first_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// part_validity(probe: bool, parts: tuple<i64, i64>) -> list<bool, 2> (node), module demo.lists, line 100
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Bool>, 2>> part_validity_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> parts_hgl);
}  // namespace w_

namespace w_
{
// observe_parts(probe: bool, first: bool, value: i64) -> list<bool, 2> (graph), module demo.lists, line 104
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Bool>, 2>> observe_parts_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> first_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// first_of(pair: list<i64, 2>) -> i64 (node), module demo.lists, line 108
::hgraph::Port<::hgraph::TS<::hgraph::Int>> first_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> pair_hgl);
}  // namespace w_

namespace w_
{
// first_slot(slot: i64, reading: i64) -> i64 (graph), module demo.lists, line 112
::hgraph::Port<::hgraph::TS<::hgraph::Int>> first_slot_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// second_delta(pair: list<i64, 2>) -> bool (node), module demo.lists, line 115
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_delta_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> pair_hgl);
}  // namespace w_

namespace w_
{
// second_changed(slot: i64, reading: i64) -> bool (graph), module demo.lists, line 122
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_changed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// whole_or_part(head: bool, value: i64) -> tuple<i64, i64> (node), module demo.lists, line 126
::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> whole_or_part_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> head_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// part_sum(parts: tuple<i64, i64>) -> i64 (node), module demo.lists, line 134
::hgraph::Port<::hgraph::TS<::hgraph::Int>> part_sum_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> parts_hgl);
}  // namespace w_

namespace w_
{
// sum_of_parts(head: bool, value: i64) -> i64 (graph), module demo.lists, line 141
::hgraph::Port<::hgraph::TS<::hgraph::Int>> sum_of_parts_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> head_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// nested(count: i64) -> list<list<i64>> (node), module demo.lists, line 144
::hgraph::Port<::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> nested_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl);
}  // namespace w_

namespace w_
{
// nested_valid(values: list<list<i64>>) -> list<bool, 3> (node), module demo.lists, line 151
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Bool>, 3>> nested_valid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> values_hgl);
}  // namespace w_

namespace w_
{
// nested_of(count: i64) -> list<bool, 3> (graph), module demo.lists, line 155
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Bool>, 3>> nested_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// ordered_child(values: list<list<i64>>) -> bool (node), module demo.lists, line 159
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> ordered_child_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> values_hgl);
}  // namespace w_

namespace w_
{
// ordered_of(count: i64) -> bool (graph), module demo.lists, line 169
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> ordered_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// ordered_row(values: list<list<i64>>) -> bool (node), module demo.lists, line 172
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> ordered_row_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> values_hgl);
}  // namespace w_

namespace w_
{
// ordered_row_of(count: i64) -> bool (graph), module demo.lists, line 182
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> ordered_row_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// shifted_pair(trigger: i64, const first: i64) -> list<i64, 2> (node), module demo.lists, line 186
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> shifted_pair_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> trigger_hgl, ::hgraph::Int first_hgl);
}  // namespace w_

namespace w_
{
// ordered_port(trigger: i64) -> i64 (graph), module demo.lists, line 190
::hgraph::Port<::hgraph::TS<::hgraph::Int>> ordered_port_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> trigger_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// ordered_connection(trigger: i64) -> i64 (graph), module demo.lists, line 200
::hgraph::Port<::hgraph::TS<::hgraph::Int>> ordered_connection_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> trigger_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// relay(values: list<i64>) -> list<i64> (node), module demo.lists, line 209
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> relay_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl);
}  // namespace w_

namespace w_
{
// first_reading(values: list<i64>) -> i64 (graph), module demo.lists, line 268
::hgraph::Port<::hgraph::TS<::hgraph::Int>> first_reading_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// third_relayed(values: list<i64>) -> i64 (graph), module demo.lists, line 270
::hgraph::Port<::hgraph::TS<::hgraph::Int>> third_relayed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// relay_rows(rows: list<list<i64>>) -> list<list<i64>> (node), module demo.lists, line 279
::hgraph::Port<::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> relay_rows_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> rows_hgl);
}  // namespace w_

// total_rows(rows: list<list<i64>>) -> i64 (`const fn`), module demo.lists, line 283
::hgraph::Int total_rows_hgl(const ::hglrt::list<::hglrt::list<::hgraph::Int>>& rows_hgl);

namespace w_
{
// rows_total(rows: list<list<i64>>) -> i64 (graph), module demo.lists, line 291
::hgraph::Port<::hgraph::TS<::hgraph::Int>> rows_total_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> rows_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

}  // namespace hgl::demo_hgl::lists_hgl::m_

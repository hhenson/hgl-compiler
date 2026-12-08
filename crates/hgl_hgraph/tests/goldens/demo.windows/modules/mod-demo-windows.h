// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>

namespace hgl::demo_hgl::windows_hgl::m_
{

// total(readings: list<i64>) -> i64 (`const fn`), module demo.windows, line 10
::hgraph::Int total_hgl(const ::hglrt::list<::hgraph::Int>& readings_hgl);

// value_or_code(outcome: result<i64, error>) -> str (`const fn`), module demo.windows, line 17
::hgraph::Str value_or_code_hgl(const ::hglrt::result<::hgraph::Int>& outcome_hgl);

// read_or_code(outcome: result<list<i64>, error>) -> str (`const fn`), module demo.windows, line 25
::hgraph::Str read_or_code_hgl(const ::hglrt::result<::hglrt::list<::hgraph::Int>>& outcome_hgl);

namespace w_
{
// collect(reading: i64) -> rolling_window<i64, 3, 2> (node), module demo.windows, line 33
::hgraph::Port<::hgraph::TSW<::hgraph::Int, 3, 2>> collect_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// collect_recent(reading: i64) -> rolling_window<i64, 3us, 1us> (node), module demo.windows, line 38
::hgraph::Port<::hgraph::TSWDuration<::hgraph::Int, 3, 1>> collect_recent_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// collect_any(reading: i64) -> rolling_window<i64, 3us, 0us> (node), module demo.windows, line 43
::hgraph::Port<::hgraph::TSWDuration<::hgraph::Int, 3, 0>> collect_any_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// validity(probe: bool, readings: rolling_window<i64, 3, 2>) -> bool (node), module demo.windows, line 47
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> validity_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TSW<::hgraph::Int, 3, 2>> readings_hgl);
}  // namespace w_

namespace w_
{
// readiness(probe: bool, readings: rolling_window<i64, 3, 2>) -> bool (node), module demo.windows, line 51
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> readiness_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TSW<::hgraph::Int, 3, 2>> readings_hgl);
}  // namespace w_

namespace w_
{
// observe_validity(probe: bool, reading: i64) -> bool (graph), module demo.windows, line 55
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> observe_validity_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// observe_readiness(probe: bool, reading: i64) -> bool (graph), module demo.windows, line 57
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> observe_readiness_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// total_when_ready(readings: rolling_window<i64, 3, 2>) -> i64 (node), module demo.windows, line 66
::hgraph::Port<::hgraph::TS<::hgraph::Int>> total_when_ready_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSW<::hgraph::Int, 3, 2>> readings_hgl);
}  // namespace w_

namespace w_
{
// total_when_valid(readings: rolling_window<i64, 3, 2>) -> i64 (node), module demo.windows, line 70
::hgraph::Port<::hgraph::TS<::hgraph::Int>> total_when_valid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSW<::hgraph::Int, 3, 2>> readings_hgl);
}  // namespace w_

namespace w_
{
// ready_total(reading: i64) -> i64 (graph), module demo.windows, line 74
::hgraph::Port<::hgraph::TS<::hgraph::Int>> ready_total_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// early_total(reading: i64) -> i64 (graph), module demo.windows, line 76
::hgraph::Port<::hgraph::TS<::hgraph::Int>> early_total_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// checked_total(readings: rolling_window<i64, 3, 2>) -> str (node), module demo.windows, line 87
::hgraph::Port<::hgraph::TS<::hgraph::Str>> checked_total_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSW<::hgraph::Int, 3, 2>> readings_hgl);
}  // namespace w_

namespace w_
{
// observe_checked(reading: i64) -> str (graph), module demo.windows, line 94
::hgraph::Port<::hgraph::TS<::hgraph::Str>> observe_checked_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// lifted_total(reading: i64) -> i64 (graph), module demo.windows, line 102
::hgraph::Port<::hgraph::TS<::hgraph::Int>> lifted_total_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// arrival(readings: rolling_window<i64, 3, 2>) -> i64 (node), module demo.windows, line 109
::hgraph::Port<::hgraph::TS<::hgraph::Int>> arrival_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSW<::hgraph::Int, 3, 2>> readings_hgl);
}  // namespace w_

namespace w_
{
// departure(readings: rolling_window<i64, 3, 2>) -> str (node), module demo.windows, line 113
::hgraph::Port<::hgraph::TS<::hgraph::Str>> departure_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSW<::hgraph::Int, 3, 2>> readings_hgl);
}  // namespace w_

namespace w_
{
// observe_arrival(reading: i64) -> i64 (graph), module demo.windows, line 117
::hgraph::Port<::hgraph::TS<::hgraph::Int>> observe_arrival_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// observe_departure(reading: i64) -> str (graph), module demo.windows, line 119
::hgraph::Port<::hgraph::TS<::hgraph::Str>> observe_departure_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// recent_readiness(readings: rolling_window<i64, 3us, 1us>) -> bool (node), module demo.windows, line 129
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> recent_readiness_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSWDuration<::hgraph::Int, 3, 1>> readings_hgl);
}  // namespace w_

namespace w_
{
// recent_arrival(readings: rolling_window<i64, 3us, 1us>) -> str (node), module demo.windows, line 133
::hgraph::Port<::hgraph::TS<::hgraph::Str>> recent_arrival_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSWDuration<::hgraph::Int, 3, 1>> readings_hgl);
}  // namespace w_

namespace w_
{
// recent_departure(readings: rolling_window<i64, 3us, 1us>) -> str (node), module demo.windows, line 137
::hgraph::Port<::hgraph::TS<::hgraph::Str>> recent_departure_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSWDuration<::hgraph::Int, 3, 1>> readings_hgl);
}  // namespace w_

namespace w_
{
// observe_recent_readiness(reading: i64) -> bool (graph), module demo.windows, line 141
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> observe_recent_readiness_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// observe_recent_arrival(reading: i64) -> str (graph), module demo.windows, line 143
::hgraph::Port<::hgraph::TS<::hgraph::Str>> observe_recent_arrival_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// observe_recent_departure(reading: i64) -> str (graph), module demo.windows, line 145
::hgraph::Port<::hgraph::TS<::hgraph::Str>> observe_recent_departure_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// collect_spanned(reading: i64) -> rolling_window<i64, 4us, 2us> (node), module demo.windows, line 163
::hgraph::Port<::hgraph::TSWDuration<::hgraph::Int, 4, 2>> collect_spanned_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// spanned_readiness(probe: bool, readings: rolling_window<i64, 4us, 2us>) -> bool (node), module demo.windows, line 167
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> spanned_readiness_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TSWDuration<::hgraph::Int, 4, 2>> readings_hgl);
}  // namespace w_

namespace w_
{
// recent_validity(readings: rolling_window<i64, 3us, 1us>) -> bool (node), module demo.windows, line 171
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> recent_validity_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSWDuration<::hgraph::Int, 3, 1>> readings_hgl);
}  // namespace w_

namespace w_
{
// observe_spanned(probe: bool, reading: i64) -> bool (graph), module demo.windows, line 175
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> observe_spanned_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// observe_recent_validity(reading: i64) -> bool (graph), module demo.windows, line 177
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> observe_recent_validity_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// total_at_tick(readings: rolling_window<i64, 3us, 0us>) -> i64 (node), module demo.windows, line 189
::hgraph::Port<::hgraph::TS<::hgraph::Int>> total_at_tick_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSWDuration<::hgraph::Int, 3, 0>> readings_hgl);
}  // namespace w_

namespace w_
{
// observe_total(reading: i64) -> i64 (graph), module demo.windows, line 196
::hgraph::Port<::hgraph::TS<::hgraph::Int>> observe_total_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// written_twice(reading: i64) -> rolling_window<i64, 2> (node), module demo.windows, line 210
::hgraph::Port<::hgraph::TSW<::hgraph::Int, 2, 2>> written_twice_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// written_by_two(reading: i64) -> rolling_window<i64, 2> (node), module demo.windows, line 219
::hgraph::Port<::hgraph::TSW<::hgraph::Int, 2, 2>> written_by_two_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// pair_held(readings: rolling_window<i64, 2>) -> list<i64> (node), module demo.windows, line 225
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> pair_held_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSW<::hgraph::Int, 2, 2>> readings_hgl);
}  // namespace w_

namespace w_
{
// pair_arrival(readings: rolling_window<i64, 2>) -> i64 (node), module demo.windows, line 229
::hgraph::Port<::hgraph::TS<::hgraph::Int>> pair_arrival_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSW<::hgraph::Int, 2, 2>> readings_hgl);
}  // namespace w_

namespace w_
{
// pair_departure(readings: rolling_window<i64, 2>) -> str (node), module demo.windows, line 233
::hgraph::Port<::hgraph::TS<::hgraph::Str>> pair_departure_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSW<::hgraph::Int, 2, 2>> readings_hgl);
}  // namespace w_

namespace w_
{
// held_twice(reading: i64) -> list<i64> (graph), module demo.windows, line 237
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> held_twice_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// arrived_twice(reading: i64) -> i64 (graph), module demo.windows, line 239
::hgraph::Port<::hgraph::TS<::hgraph::Int>> arrived_twice_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// departed_twice(reading: i64) -> str (graph), module demo.windows, line 241
::hgraph::Port<::hgraph::TS<::hgraph::Str>> departed_twice_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// held_by_two(reading: i64) -> list<i64> (graph), module demo.windows, line 243
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> held_by_two_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

namespace w_
{
// departed_by_two(reading: i64) -> str (graph), module demo.windows, line 245
::hgraph::Port<::hgraph::TS<::hgraph::Str>> departed_by_two_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl);
}  // namespace w_

}  // namespace hgl::demo_hgl::windows_hgl::m_

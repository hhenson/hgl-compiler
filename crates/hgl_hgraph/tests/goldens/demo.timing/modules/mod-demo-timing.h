// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>

namespace hgl::demo_hgl::timing_hgl::m_
{

namespace w_
{
// ticker(const every: duration, const times: i64) -> i64 (node), module demo.timing, line 10
::hgraph::Port<::hgraph::TS<::hgraph::Int>> ticker_hgl(::hgraph::Wiring& wiring_, ::hgraph::TimeDelta every_hgl, ::hgraph::Int times_hgl);
}  // namespace w_

namespace w_
{
// cause_of_wake(value: i64) -> str (node), module demo.timing, line 23
::hgraph::Port<::hgraph::TS<::hgraph::Str>> cause_of_wake_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// empty_selected(value: i64) -> bool (node), module demo.timing, line 37
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> empty_selected_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// empty_elsewhere(value: i64) -> bool (node), module demo.timing, line 44
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> empty_elsewhere_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// scheduled_on_input(value: i64) -> bool (node), module demo.timing, line 54
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> scheduled_on_input_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// pending() -> bool (node), module demo.timing, line 62
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> pending_hgl(::hgraph::Wiring& wiring_);
}  // namespace w_

namespace w_
{
// cancel_next() -> bool (node), module demo.timing, line 72
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> cancel_next_hgl(::hgraph::Wiring& wiring_);
}  // namespace w_

namespace w_
{
// wake_in_the_past(value: i64) -> str (node), module demo.timing, line 88
::hgraph::Port<::hgraph::TS<::hgraph::Str>> wake_in_the_past_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// wake_after(delay: duration) -> bool (node), module demo.timing, line 99
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> wake_after_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::TimeDelta>> delay_hgl);
}  // namespace w_

namespace w_
{
// alarm_or_input(value: i64) -> str (node), module demo.timing, line 108
::hgraph::Port<::hgraph::TS<::hgraph::Str>> alarm_or_input_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// alarmed() -> i64 (node), module demo.timing, line 117
::hgraph::Port<::hgraph::TS<::hgraph::Int>> alarmed_hgl(::hgraph::Wiring& wiring_);
}  // namespace w_

namespace w_
{
// alarm_asked_in_start(value: i64) -> str (node), module demo.timing, line 131
::hgraph::Port<::hgraph::TS<::hgraph::Str>> alarm_asked_in_start_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// alarm_asked_once(value: i64) -> str (node), module demo.timing, line 138
::hgraph::Port<::hgraph::TS<::hgraph::Str>> alarm_asked_once_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// alarm_asked_on_each(value: i64) -> str (node), module demo.timing, line 151
::hgraph::Port<::hgraph::TS<::hgraph::Str>> alarm_asked_on_each_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// alarm_beside_a_passive_input(value: i64) -> i64 (node), module demo.timing, line 161
::hgraph::Port<::hgraph::TS<::hgraph::Int>> alarm_beside_a_passive_input_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// time_before_each_delay() -> datetime (source), module demo.timing, line 172
::hgraph::Port<::hgraph::TS<::hgraph::DateTime>> time_before_each_delay_hgl(::hgraph::Wiring& wiring_);
}  // namespace w_

namespace w_
{
// absolute_yields(const first: datetime, const second: datetime) -> i64 (source), module demo.timing, line 181
::hgraph::Port<::hgraph::TS<::hgraph::Int>> absolute_yields_hgl(::hgraph::Wiring& wiring_, ::hgraph::DateTime first_hgl, ::hgraph::DateTime second_hgl);
}  // namespace w_

// opening_at(at: datetime) -> datetime (`const fn`), module demo.timing, line 187
::hgraph::DateTime opening_at_hgl(::hgraph::DateTime at_hgl);

// shortened(at: datetime) -> bool (`const fn`), module demo.timing, line 190
::hgraph::Bool shortened_hgl(::hgraph::DateTime at_hgl);

namespace w_
{
// finish_or_resume(const finish_early: bool) -> i64 (source), module demo.timing, line 193
::hgraph::Port<::hgraph::TS<::hgraph::Int>> finish_or_resume_hgl(::hgraph::Wiring& wiring_, ::hgraph::Bool finish_early_hgl);
}  // namespace w_

namespace w_
{
// counter(const limit: i64) -> i64 (source), module demo.timing, line 204
::hgraph::Port<::hgraph::TS<::hgraph::Int>> counter_hgl(::hgraph::Wiring& wiring_, ::hgraph::Int limit_hgl);
}  // namespace w_

namespace w_
{
// counting_from(const first: i64) -> i64 (source), module demo.timing, line 215
::hgraph::Port<::hgraph::TS<::hgraph::Int>> counting_from_hgl(::hgraph::Wiring& wiring_, ::hgraph::Int first_hgl);
}  // namespace w_

namespace w_::i_::repeated_hgl
{
// repeated(const value: i64, const times: i64) -> i64 (source), the instance `i64`, module demo.timing, line 225
::hgraph::Port<::hgraph::TS<::hgraph::Int>> of_i64_hgl(::hgraph::Wiring& wiring_, ::hgraph::Int value_hgl, ::hgraph::Int times_hgl);
}  // namespace w_::i_::repeated_hgl

}  // namespace hgl::demo_hgl::timing_hgl::m_

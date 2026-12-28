// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>

namespace hgl::demo_hgl::lifting_hgl::m_
{

// scaled(value: i64, factor: i64 = ..., offset: i64 = ...) -> i64 (`const fn`), module demo.lifting, line 8
::hgraph::Int scaled_hgl(::hgraph::Int value_hgl, ::hgraph::Int factor_hgl, ::hgraph::Int offset_hgl);

// multiplied(value: i64, const factor: i64) -> i64 (`const fn`), module demo.lifting, line 12
::hgraph::Int multiplied_hgl(::hgraph::Int value_hgl, ::hgraph::Int factor_hgl);

namespace w_
{
// scaled_by(value: i64, factor: i64) -> i64 (graph), module demo.lifting, line 16
::hgraph::Port<::hgraph::TS<::hgraph::Int>> scaled_by_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> factor_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

// check(value: i64) (`const fn`), module demo.lifting, line 22
void check_hgl(::hgraph::Int value_hgl);

namespace w_
{
// checked(value: i64) (graph), module demo.lifting, line 26
void checked_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// describe(failure: error, sample: i64) -> str (node), module demo.lifting, line 31
::hgraph::Port<::hgraph::TS<::hgraph::Str>> describe_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hglrt::error>> failure_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> sample_hgl);
}  // namespace w_

namespace w_
{
// checked_errors(value: i64) -> str (graph), module demo.lifting, line 43
::hgraph::Port<::hgraph::TS<::hgraph::Str>> checked_errors_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

// attempt(value: i64) -> result<i64, error> (`const fn`), module demo.lifting, line 50
::hglrt::result<::hgraph::Int> attempt_hgl(::hgraph::Int value_hgl);

namespace w_
{
// raised(value: i64) -> i64 (node), module demo.lifting, line 55
::hgraph::Port<::hgraph::TS<::hgraph::Int>> raised_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// returned(value: i64) -> result<i64, error> (node), module demo.lifting, line 59
::hgraph::Port<::hgraph::TS<::hglrt::result<::hgraph::Int>>> returned_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_
namespace w_
{
// returned(value: i64) -> result<i64, error> (node), module demo.lifting, line 59
::hgraph::Port<::hgraph::TS<::hgraph::Int>> returned_hgl_result_value_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_
namespace w_
{
// returned(value: i64) -> result<i64, error> (node), module demo.lifting, line 59
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> returned_hgl_result_nullable_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// outcome(taken: result<i64, error>) -> str (node), module demo.lifting, line 63
::hgraph::Port<::hgraph::TS<::hgraph::Str>> outcome_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hglrt::result<::hgraph::Int>>> taken_hgl);
}  // namespace w_

namespace w_
{
// outcomes(value: i64) -> str (graph), module demo.lifting, line 70
::hgraph::Port<::hgraph::TS<::hgraph::Str>> outcomes_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// shifted(value: i64, const by: i64) -> i64 (node), module demo.lifting, line 75
::hgraph::Port<::hgraph::TS<::hgraph::Int>> shifted_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::hgraph::Int by_hgl);
}  // namespace w_

namespace w_
{
// shifted_values(value: i64) -> i64 (graph), module demo.lifting, line 79
::hgraph::Port<::hgraph::TS<::hgraph::Int>> shifted_values_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// guarded(value: i64) -> i64 (graph), module demo.lifting, line 84
::hgraph::Port<::hgraph::TS<::hgraph::Int>> guarded_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// guarded_values(value: i64) -> i64 (graph), module demo.lifting, line 88
::hgraph::Port<::hgraph::TS<::hgraph::Int>> guarded_values_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// write_then_fail(value: i64) -> i64 (node), module demo.lifting, line 94
::hgraph::Port<::hgraph::TS<::hgraph::Int>> write_then_fail_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// written_values(value: i64) -> i64 (graph), module demo.lifting, line 103
::hgraph::Port<::hgraph::TS<::hgraph::Int>> written_values_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// raise_again(first: error, repeat: bool) -> error (node), module demo.lifting, line 110
::hgraph::Port<::hgraph::TS<::hglrt::error>> raise_again_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hglrt::error>> first_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> repeat_hgl);
}  // namespace w_

namespace w_
{
// handled(value: i64, repeat: bool) -> error (graph), module demo.lifting, line 118
::hgraph::Port<::hgraph::TS<::hglrt::error>> handled_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> repeat_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// kept_time(first: error, repeated: error) -> datetime (node), module demo.lifting, line 123
::hgraph::Port<::hgraph::TS<::hgraph::DateTime>> kept_time_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hglrt::error>> first_hgl, ::hgraph::Port<::hgraph::TS<::hglrt::error>> repeated_hgl);
}  // namespace w_

namespace w_
{
// provenance(value: i64, repeat: bool) -> datetime (graph), module demo.lifting, line 133
::hgraph::Port<::hgraph::TS<::hgraph::DateTime>> provenance_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> repeat_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// errors_of(value: i64) -> error (graph), module demo.lifting, line 179
::hgraph::Port<::hgraph::TS<::hglrt::error>> errors_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// message_of(value: i64) -> str (graph), module demo.lifting, line 193
::hgraph::Port<::hgraph::TS<::hgraph::Str>> message_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// code_of(value: i64) -> str? (graph), module demo.lifting, line 197
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Str>>> code_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// phase_of(value: i64) -> str (graph), module demo.lifting, line 201
::hgraph::Port<::hgraph::TS<::hgraph::Str>> phase_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// node_of(value: i64) -> str (graph), module demo.lifting, line 205
::hgraph::Port<::hgraph::TS<::hgraph::Str>> node_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// timed_of(value: i64) -> datetime (graph), module demo.lifting, line 209
::hgraph::Port<::hgraph::TS<::hgraph::DateTime>> timed_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// constructed(value: i64) -> error (node), module demo.lifting, line 213
::hgraph::Port<::hgraph::TS<::hglrt::error>> constructed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// phase_of_constructed(value: i64) -> str (graph), module demo.lifting, line 217
::hgraph::Port<::hgraph::TS<::hgraph::Str>> phase_of_constructed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

// or_zero(a: i64, b: i64?) -> i64 (`const fn`), module demo.lifting, line 233
::hgraph::Int or_zero_hgl(::hgraph::Int a_hgl, ::std::optional<::hgraph::Int> b_hgl);

namespace w_
{
// or_zero_of(a: i64, b: i64) -> i64 (graph), module demo.lifting, line 239
::hgraph::Port<::hgraph::TS<::hgraph::Int>> or_zero_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// shown(x: i64?) -> str (node), module demo.lifting, line 241
::hgraph::Port<::hgraph::TS<::hgraph::Str>> shown_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> x_hgl);
}  // namespace w_

namespace w_
{
// relayed(x: i64) -> i64 (node), module demo.lifting, line 249
::hgraph::Port<::hgraph::TS<::hgraph::Int>> relayed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl);
}  // namespace w_

namespace w_
{
// shown_of(x: i64) -> str (graph), module demo.lifting, line 253
::hgraph::Port<::hgraph::TS<::hgraph::Str>> shown_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// shown_five(flag: bool) -> str (graph), module demo.lifting, line 255
::hgraph::Port<::hgraph::TS<::hgraph::Str>> shown_five_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// widened_result(x: i64) -> i64? (graph), module demo.lifting, line 257
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> widened_result_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// widened_node_result(x: i64) -> i64? (graph), module demo.lifting, line 259
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> widened_node_result_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// produced(command: i64) -> i64 (node), module demo.lifting, line 264
::hgraph::Port<::hgraph::TS<::hgraph::Int>> produced_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> command_hgl);
}  // namespace w_

namespace w_
{
// validity(x: i64?) -> bool (node), module demo.lifting, line 272
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> validity_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> x_hgl);
}  // namespace w_

namespace w_
{
// widened_validity(command: i64) -> bool (graph), module demo.lifting, line 276
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> widened_validity_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> command_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// branch_widened(flag: bool, x: i64, y: i64) -> i64? (graph), module demo.lifting, line 278
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> branch_widened_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// captured_shown(x: i64) -> str (graph), module demo.lifting, line 283
::hgraph::Port<::hgraph::TS<::hgraph::Str>> captured_shown_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// pick(flag: bool, ref low: i64?) -> ref i64? (node), module demo.lifting, line 291
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> pick_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> low_hgl);
}  // namespace w_

namespace w_
{
// picked(flag: bool, low: i64) -> i64? (graph), module demo.lifting, line 295
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> picked_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// picked_validity(flag: bool, command: i64) -> bool (graph), module demo.lifting, line 297
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> picked_validity_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> command_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// captured_pick(flag: bool, low: i64) -> str (graph), module demo.lifting, line 299
::hgraph::Port<::hgraph::TS<::hgraph::Str>> captured_pick_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// failed(value: result<i64, error>) -> bool (graph), module demo.lifting, line 323
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> failed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hglrt::result<::hgraph::Int>>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// passed(value: result<i64, error>) -> bool (graph), module demo.lifting, line 325
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> passed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hglrt::result<::hgraph::Int>>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// passed_text(value: result<i64?, str>) -> bool (graph), module demo.lifting, line 327
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> passed_text_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::std::expected<::std::optional<::hgraph::Int>, ::hgraph::Str>>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// failed_text(value: result<str, str>) -> bool (graph), module demo.lifting, line 331
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> failed_text_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::std::expected<::hgraph::Str, ::hgraph::Str>>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_::i_::tagged_hgl
{
// tagged(value: result<str, str>) -> bool (graph), the instance `str`, module demo.lifting, line 329
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> of_str_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::std::expected<::hgraph::Str, ::hgraph::Str>>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_::i_::tagged_hgl

}  // namespace hgl::demo_hgl::lifting_hgl::m_

// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>
#include "type-demo-structs.h"

namespace hgl::demo_hgl::structs_hgl::m_
{

namespace w_
{
// update_quote(is_bid: bool, price: i64) -> MarketQuote (node), module demo.structs, line 14
::hgraph::Port<::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> update_quote_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> is_bid_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl);
}  // namespace w_

namespace w_
{
// bid_ticks(is_bid: bool, price: i64) -> i64 (graph), module demo.structs, line 21
::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_ticks_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> is_bid_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl);
}  // namespace w_

namespace w_
{
// whole_quote(bid: i64, ask: i64) -> atomic<MarketQuote> (node), module demo.structs, line 30
::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> whole_quote_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> ask_hgl);
}  // namespace w_

namespace w_
{
// atomic_bid_ticks(bid: i64, ask: i64) -> i64 (graph), module demo.structs, line 34
::hgraph::Port<::hgraph::TS<::hgraph::Int>> atomic_bid_ticks_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> ask_hgl);
}  // namespace w_

namespace w_
{
// write_quote_fields(bid: i64, ask: i64) -> MarketQuote (node), module demo.structs, line 43
::hgraph::Port<::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> write_quote_fields_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> ask_hgl);
}  // namespace w_

namespace w_
{
// quote_valid(probe: bool, quote: MarketQuote) -> bool (node), module demo.structs, line 63
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> quote_valid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> quote_hgl);
}  // namespace w_

namespace w_
{
// quote_all_valid(probe: bool, quote: MarketQuote) -> bool (node), module demo.structs, line 67
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> quote_all_valid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> quote_hgl);
}  // namespace w_

namespace w_
{
// observe_quote_valid(probe: bool, is_bid: bool, price: i64) -> bool (graph), module demo.structs, line 71
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> observe_quote_valid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> is_bid_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl);
}  // namespace w_

namespace w_
{
// observe_quote_all_valid(probe: bool, is_bid: bool, price: i64) -> bool (graph), module demo.structs, line 74
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> observe_quote_all_valid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> is_bid_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl);
}  // namespace w_

namespace w_
{
// relay_quote(quote: MarketQuote) -> MarketQuote (node), module demo.structs, line 93
::hgraph::Port<::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> relay_quote_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> quote_hgl);
}  // namespace w_

namespace w_
{
// set_one_part(first: bool, value: i64) -> tuple<i64, i64> (node), module demo.structs, line 111
::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> set_one_part_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> first_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// part_validity(probe: bool, parts: tuple<i64, i64>) -> tuple<bool, bool> (node), module demo.structs, line 120
::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Bool>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>>> part_validity_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> parts_hgl);
}  // namespace w_

namespace w_
{
// observe_part_validity(probe: bool, first: bool, value: i64) -> tuple<bool, bool> (graph), module demo.structs, line 124
::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Bool>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>>> observe_part_validity_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> first_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl);
}  // namespace w_

namespace w_
{
// write_bid(bid: i64) -> NotedQuote (node), module demo.structs, line 140
::hgraph::Port<::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl, ::hgraph::Field<"bid", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"note", ::hgraph::TS<::hgraph::Optional<::hgraph::Str>>>>> write_bid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl);
}  // namespace w_

// note_is_null(quote: NotedQuote) -> bool (`const fn`), module demo.structs, line 144
::hgraph::Bool note_is_null_hgl(const ::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl& quote_hgl);

namespace w_
{
// read_noted_quote(probe: bool, quote: NotedQuote) -> tuple<bool, bool, bool> (node), module demo.structs, line 146
::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Bool>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>, ::hgraph::Field<"2", ::hgraph::TS<::hgraph::Bool>>>> read_noted_quote_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl, ::hgraph::Field<"bid", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"note", ::hgraph::TS<::hgraph::Optional<::hgraph::Str>>>>> quote_hgl);
}  // namespace w_

namespace w_
{
// observe_noted_quote(probe: bool, bid: i64) -> tuple<bool, bool, bool> (graph), module demo.structs, line 152
::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Bool>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>, ::hgraph::Field<"2", ::hgraph::TS<::hgraph::Bool>>>> observe_noted_quote_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl);
}  // namespace w_

namespace w_
{
// relay_pair(pair: tuple<i64, str>) -> tuple<i64, str> (node), module demo.structs, line 162
::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> relay_pair_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> pair_hgl);
}  // namespace w_

namespace w_
{
// make_outer(size: i64) -> Outer (node), module demo.structs, line 180
::hgraph::Port<::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::Outer_hgl>> make_outer_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> size_hgl);
}  // namespace w_

namespace w_
{
// read_outer(outer: Outer) -> i64 (node), module demo.structs, line 189
::hgraph::Port<::hgraph::TS<::hgraph::Int>> read_outer_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::Outer_hgl>> outer_hgl);
}  // namespace w_

namespace w_
{
// outer_ticks(size: i64) -> i64 (graph), module demo.structs, line 197
::hgraph::Port<::hgraph::TS<::hgraph::Int>> outer_ticks_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> size_hgl);
}  // namespace w_

namespace w_
{
// outer_deltas(size: i64) -> Outer (node), module demo.structs, line 203
::hgraph::Port<::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::Outer_hgl>> outer_deltas_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> size_hgl);
}  // namespace w_

namespace w_
{
// bid_delta(quote: NotedQuote) -> i64? (node), module demo.structs, line 217
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> bid_delta_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl, ::hgraph::Field<"bid", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"note", ::hgraph::TS<::hgraph::Optional<::hgraph::Str>>>>> quote_hgl);
}  // namespace w_

namespace w_
{
// publish_nullable(command: i64) -> i64? (node), module demo.structs, line 231
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> publish_nullable_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> command_hgl);
}  // namespace w_

namespace w_
{
// read_validity(probe: bool, watched: i64?) -> bool (node), module demo.structs, line 238
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> read_validity_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> watched_hgl);
}  // namespace w_

namespace w_
{
// observe_validity(command: i64, probe: bool) -> bool (graph), module demo.structs, line 242
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> observe_validity_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> command_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl);
}  // namespace w_

namespace w_
{
// nullable_delta_payload(input: i64?) -> i64? (node), module demo.structs, line 251
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> nullable_delta_payload_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> input_hgl);
}  // namespace w_

namespace w_
{
// doubled(reading: i64?) -> i64 (node), module demo.structs, line 262
::hgraph::Port<::hgraph::TS<::hgraph::Int>> doubled_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> reading_hgl);
}  // namespace w_

namespace w_
{
// action(code: i64) -> i64? (node), module demo.structs, line 273
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> action_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> code_hgl);
}  // namespace w_

namespace w_
{
// sample_timestamp(sample: bool, watched: i64?) -> datetime? (node), module demo.structs, line 282
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::DateTime>>> sample_timestamp_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> sample_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> watched_hgl);
}  // namespace w_

namespace w_
{
// scalar_timestamp(code: i64, sample: bool) -> datetime? (graph), module demo.structs, line 286
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::DateTime>>> scalar_timestamp_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> code_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> sample_hgl);
}  // namespace w_

namespace w_
{
// whole_plain(bid: i64) -> atomic<PlainQuote> (node), module demo.structs, line 304
::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::PlainQuote_hgl>> whole_plain_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl);
}  // namespace w_

namespace w_
{
// spread(quote: atomic<PlainQuote>) -> i64 (node), module demo.structs, line 308
::hgraph::Port<::hgraph::TS<::hgraph::Int>> spread_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::PlainQuote_hgl>> quote_hgl);
}  // namespace w_

namespace w_
{
// spread_of(bid: i64) -> i64 (graph), module demo.structs, line 312
::hgraph::Port<::hgraph::TS<::hgraph::Int>> spread_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl);
}  // namespace w_

namespace w_
{
// pair_sum(pair: tuple<i64, i64>) -> i64 (node), module demo.structs, line 318
::hgraph::Port<::hgraph::TS<::hgraph::Int>> pair_sum_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> pair_hgl);
}  // namespace w_

namespace w_
{
// first_of(pair: tuple<i64, str>) -> i64 (graph), module demo.structs, line 322
::hgraph::Port<::hgraph::TS<::hgraph::Int>> first_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> pair_hgl);
}  // namespace w_

namespace w_
{
// wrap(bid: i64) -> Wrapped (node), module demo.structs, line 335
::hgraph::Port<::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl, ::hgraph::Field<"noted", ::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl, ::hgraph::Field<"bid", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"note", ::hgraph::TS<::hgraph::Optional<::hgraph::Str>>>>>, ::hgraph::Field<"count", ::hgraph::TS<::hgraph::Int>>>> wrap_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl);
}  // namespace w_

namespace w_
{
// wrapped_sum(wrapped: Wrapped) -> i64 (node), module demo.structs, line 339
::hgraph::Port<::hgraph::TS<::hgraph::Int>> wrapped_sum_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl, ::hgraph::Field<"noted", ::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl, ::hgraph::Field<"bid", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"note", ::hgraph::TS<::hgraph::Optional<::hgraph::Str>>>>>, ::hgraph::Field<"count", ::hgraph::TS<::hgraph::Int>>>> wrapped_hgl);
}  // namespace w_

namespace w_
{
// wrapped_of(bid: i64) -> i64 (graph), module demo.structs, line 346
::hgraph::Port<::hgraph::TS<::hgraph::Int>> wrapped_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl);
}  // namespace w_

namespace w_
{
// atomic_bid(quote: atomic<MarketQuote>) -> i64 (node), module demo.structs, line 362
::hgraph::Port<::hgraph::TS<::hgraph::Int>> atomic_bid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> quote_hgl);
}  // namespace w_

// quote_amount(quote: MarketQuote) -> i64 (`const fn`), module demo.structs, line 378
::hgraph::Int quote_amount_hgl(::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl quote_hgl);

namespace w_
{
// observed_bid(quote: atomic<MarketQuote>) -> i64 (graph), module demo.structs, line 380
::hgraph::Port<::hgraph::TS<::hgraph::Int>> observed_bid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> quote_hgl);
}  // namespace w_

namespace w_
{
// whole_noted(bid: i64) -> atomic<NotedQuote> (node), module demo.structs, line 392
::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>> whole_noted_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl);
}  // namespace w_

namespace w_
{
// note_or_none(quote: atomic<NotedQuote>) -> str (node), module demo.structs, line 399
::hgraph::Port<::hgraph::TS<::hgraph::Str>> note_or_none_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>> quote_hgl);
}  // namespace w_

namespace w_
{
// noted_note(bid: i64) -> str? (graph), module demo.structs, line 407
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Str>>> noted_note_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl);
}  // namespace w_

namespace w_
{
// whole_wrapped(bid: i64) -> atomic<Wrapped> (node), module demo.structs, line 409
::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>> whole_wrapped_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl);
}  // namespace w_

namespace w_
{
// wrapped_note(wrapped: atomic<Wrapped>) -> bool (node), module demo.structs, line 413
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> wrapped_note_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>> wrapped_hgl);
}  // namespace w_

namespace w_
{
// held_count(holding: Holding) -> i64 (node), module demo.structs, line 424
::hgraph::Port<::hgraph::TS<::hgraph::Int>> held_count_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::Holding_hgl, ::hgraph::Field<"quote", ::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>>, ::hgraph::Field<"count", ::hgraph::TS<::hgraph::Int>>>> holding_hgl);
}  // namespace w_

namespace w_
{
// quoted_total(pair: tuple<MarketQuote, i64>) -> i64 (node), module demo.structs, line 449
::hgraph::Port<::hgraph::TS<::hgraph::Int>> quoted_total_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> pair_hgl);
}  // namespace w_

namespace w_
{
// nested_total(pair: tuple<tuple<i64, i64>, i64>) -> i64 (node), module demo.structs, line 453
::hgraph::Port<::hgraph::TS<::hgraph::Int>> nested_total_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> pair_hgl);
}  // namespace w_

}  // namespace hgl::demo_hgl::structs_hgl::m_

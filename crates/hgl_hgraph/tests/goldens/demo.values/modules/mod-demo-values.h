// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>
#include "type-demo-values.h"

namespace hgl::demo_hgl::values_hgl::m_
{

// const limit: i64 (UNIT-13), module demo.values, line 9
const ::hgraph::Int& limit_hgl();

// const step: duration (UNIT-13), module demo.values, line 10
const ::hgraph::TimeDelta& step_hgl();

// sign(value: i64) -> i64 (`const fn`), module demo.values, line 13
::hgraph::Int sign_hgl(::hgraph::Int value_hgl);

// larger(a: i64, b: i64) -> i64 (`const fn`), module demo.values, line 22
::hgraph::Int larger_hgl(::hgraph::Int a_hgl, ::hgraph::Int b_hgl);

// opposite(side: Side) -> Side (`const fn`), module demo.values, line 25
::hgl::demo_hgl::values_hgl::m_::Side_hgl opposite_hgl(::hgl::demo_hgl::values_hgl::m_::Side_hgl side_hgl);

// triangle(count: i64) -> i64 (`const fn`), module demo.values, line 37
::hgraph::Int triangle_hgl(::hgraph::Int count_hgl);

// evens(values: list<i64>) -> list<i64> (`const fn`), module demo.values, line 48
::hglrt::list<::hgraph::Int> evens_hgl(const ::hglrt::list<::hgraph::Int>& values_hgl);

// bumped(values: list<i64>, at: i64) -> list<i64> (`const fn`), module demo.values, line 59
::hglrt::list<::hgraph::Int> bumped_hgl(const ::hglrt::list<::hgraph::Int>& values_hgl, ::hgraph::Int at_hgl);

// scaled(value: i64, factor: i64 = ..., offset: i64? = ...) -> i64 (`const fn`), module demo.values, line 66
::hgraph::Int scaled_hgl(::hgraph::Int value_hgl, ::hgraph::Int factor_hgl, ::std::optional<::hgraph::Int> offset_hgl);

// swapped(pair: tuple<i64, str>) -> tuple<str, i64> (`const fn`), module demo.values, line 77
::std::tuple<::hgraph::Str, ::hgraph::Int> swapped_hgl(const ::std::tuple<::hgraph::Int, ::hgraph::Str>& pair_hgl);

// checked(value: i64) -> result<i64, error> (`const fn`), module demo.values, line 80
::hglrt::result<::hgraph::Int> checked_hgl(::hgraph::Int value_hgl);

// doubled(value: i64) -> result<i64, error> (`const fn`), module demo.values, line 87
::hglrt::result<::hgraph::Int> doubled_hgl(::hgraph::Int value_hgl);

// pick(a: i64, b: i64) -> i64 (`const fn`), module demo.values, line 95
::hgraph::Int pick_hgl(::hgraph::Int a_hgl, ::hgraph::Int b_hgl);

// in_order() -> i64 (`const fn`), module demo.values, line 97
::hgraph::Int in_order_hgl();

// placed() -> list<i64> (`const fn`), module demo.values, line 105
::hglrt::list<::hgraph::Int> placed_hgl();

// read_first() -> i64 (`const fn`), module demo.values, line 115
::hgraph::Int read_first_hgl();

// list_first() -> i64 (`const fn`), module demo.values, line 123
::hgraph::Int list_first_hgl();

// replaced_first() -> list<i64> (`const fn`), module demo.values, line 133
::hglrt::list<::hgraph::Int> replaced_first_hgl();

// placed_at(divisor: i64) -> list<list<i64>> (`const fn`), module demo.values, line 144
::hglrt::list<::hglrt::list<::hgraph::Int>> placed_at_hgl(::hgraph::Int divisor_hgl);

// bumped_at(divisor: i64) -> list<list<i64>> (`const fn`), module demo.values, line 150
::hglrt::list<::hglrt::list<::hgraph::Int>> bumped_at_hgl(::hgraph::Int divisor_hgl);

// value_fails(divisor: i64) -> list<i64> (`const fn`), module demo.values, line 156
::hglrt::list<::hgraph::Int> value_fails_hgl(::hgraph::Int divisor_hgl);

// argument_fails(divisor: i64) -> list<i64> (`const fn`), module demo.values, line 162
::hglrt::list<::hgraph::Int> argument_fails_hgl(::hgraph::Int divisor_hgl);

// read_last() -> tuple<i64, list<i64>> (`const fn`), module demo.values, line 170
::std::tuple<::hgraph::Int, ::hglrt::list<::hgraph::Int>> read_last_hgl();

// operand_fails(divisor: i64) -> list<i64> (`const fn`), module demo.values, line 184
::hglrt::list<::hgraph::Int> operand_fails_hgl(::hgraph::Int divisor_hgl);

// indices_in_order() -> list<list<i64>> (`const fn`), module demo.values, line 192
::hglrt::list<::hglrt::list<::hgraph::Int>> indices_in_order_hgl();

// present(a: i64?) -> bool (`const fn`), module demo.values, line 204
::hgraph::Bool present_hgl(::std::optional<::hgraph::Int> a_hgl);

// null_is_null() -> bool (`const fn`), module demo.values, line 211
::hgraph::Bool null_is_null_hgl();

// index_first() -> list<i64> (`const fn`), module demo.values, line 214
::hglrt::list<::hgraph::Int> index_first_hgl();

// index_once() -> tuple<list<i64>, i64> (`const fn`), module demo.values, line 225
::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Int> index_once_hgl();

// held_text() -> str (`const fn`), module demo.values, line 237
::hgraph::Str held_text_hgl();

// tuple_first() -> tuple<i64, i64> (`const fn`), module demo.values, line 248
::std::tuple<::hgraph::Int, ::hgraph::Int> tuple_first_hgl();

// text_first() -> tuple<str, i64> (`const fn`), module demo.values, line 256
::std::tuple<::hgraph::Str, ::hgraph::Int> text_first_hgl();

// from_a_made_row(one: i64) -> i64 (`const fn`), module demo.values, line 266
::hgraph::Int from_a_made_row_hgl(::hgraph::Int one_hgl);

// made_rows() -> list<list<i64>> (`const fn`), module demo.values, line 269
::hglrt::list<::hglrt::list<::hgraph::Int>> made_rows_hgl();

// first_row_total() -> i64 (`const fn`), module demo.values, line 271
::hgraph::Int first_row_total_hgl();

// grown(by: i64) -> list<i64> (`const fn`), module demo.values, line 280
::hglrt::list<::hgraph::Int> grown_hgl(::hgraph::Int by_hgl);

// made_error() -> str (`const fn`), module demo.values, line 282
::hgraph::Str made_error_hgl();

// code_first() -> str (`const fn`), module demo.values, line 292
::hgraph::Str code_first_hgl();

// same_level(level: Level) -> Level (`const fn`), module demo.values, line 302
::hgl::demo_hgl::values_hgl::m_::Level_hgl same_level_hgl(::hgl::demo_hgl::values_hgl::m_::Level_hgl level_hgl);

// flipped(flags: list<bool>) -> list<bool> (`const fn`), module demo.values, line 308
::hglrt::list<::hgraph::Bool> flipped_hgl(const ::hglrt::list<::hgraph::Bool>& flags_hgl);

// first_flag(flags: list<bool>) -> bool (`const fn`), module demo.values, line 314
::hgraph::Bool first_flag_hgl(const ::hglrt::list<::hgraph::Bool>& flags_hgl);

// pick_flag(a: bool, b: bool) -> bool (`const fn`), module demo.values, line 316
::hgraph::Bool pick_flag_hgl(::hgraph::Bool a_hgl, ::hgraph::Bool b_hgl);

// first_bit_as_it_was() -> bool (`const fn`), module demo.values, line 318
::hgraph::Bool first_bit_as_it_was_hgl();

// bit_kept() -> bool (`const fn`), module demo.values, line 326
::hgraph::Bool bit_kept_hgl();

// set_bits(flags: list<bool>) -> i64 (`const fn`), module demo.values, line 333
::hgraph::Int set_bits_hgl(const ::hglrt::list<::hgraph::Bool>& flags_hgl);

// bump(count: i64, by: i64) (`const fn`), module demo.values, line 344
void bump_hgl(::hgraph::Int& count_hgl, ::hgraph::Int by_hgl);

namespace i_::first_hgl
{
// first<T>(values: list<T>) -> T (`const fn`), the instance `i64`, module demo.values, line 74
::hgraph::Int of_i64_hgl(const ::hglrt::list<::hgraph::Int>& values_hgl);
}  // namespace i_::first_hgl

namespace i_::first_hgl
{
// first<T>(values: list<T>) -> T (`const fn`), the instance `str`, module demo.values, line 74
::hgraph::Str of_str_hgl(const ::hglrt::list<::hgraph::Str>& values_hgl);
}  // namespace i_::first_hgl

namespace i_::first_hgl
{
// first<T>(values: list<T>) -> T (`const fn`), the instance `bool`, module demo.values, line 74
::hgraph::Bool of_bool_hgl(const ::hglrt::list<::hgraph::Bool>& values_hgl);
}  // namespace i_::first_hgl

}  // namespace hgl::demo_hgl::values_hgl::m_

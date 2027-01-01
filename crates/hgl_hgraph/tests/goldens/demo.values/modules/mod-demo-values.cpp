// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-values.h"
#include <hglrt/testing.h>
#include "mod-core.h"

namespace hgl::demo_hgl::values_hgl::m_
{

// const limit: i64 (UNIT-13), module demo.values, line 9
const ::hgraph::Int& limit_hgl()
{
    static const ::hgraph::Int value_ = 10;
    return value_;
}

// const step: duration (UNIT-13), module demo.values, line 10
const ::hgraph::TimeDelta& step_hgl()
{
    static const ::hgraph::TimeDelta value_ = ::hgraph::TimeDelta{5000000};
    return value_;
}

// sign(value: i64) -> i64 (`const fn`), module demo.values, line 13
::hgraph::Int sign_hgl([[maybe_unused]] ::hgraph::Int value_hgl)
{
    if (::hgl::core_hgl::m_::c_::i_::lt_1_1T_1T_1hgl_d113_::of_i64_hgl(value_hgl, 0))
    {
        return ::hglrt::neg__i64(1);
    }
    else if (::hglrt::eq__i64_i64_f64_f64(value_hgl, 0, 0.0, 0.0))
    {
        return 0;
    }
    return 1;
}

// larger(a: i64, b: i64) -> i64 (`const fn`), module demo.values, line 22
::hgraph::Int larger_hgl([[maybe_unused]] ::hgraph::Int a_hgl, [[maybe_unused]] ::hgraph::Int b_hgl)
{
    return (::hgl::core_hgl::m_::c_::i_::lt_1_1T_1T_1hgl_d113_::of_i64_hgl(a_hgl, b_hgl) ? ::hgraph::Int(b_hgl) : ::hgraph::Int(a_hgl));
}

// opposite(side: Side) -> Side (`const fn`), module demo.values, line 25
::hgl::demo_hgl::values_hgl::m_::Side_hgl opposite_hgl([[maybe_unused]] ::hgl::demo_hgl::values_hgl::m_::Side_hgl side_hgl)
{
    {
        const ::hgl::demo_hgl::values_hgl::m_::Side_hgl selected_00_ = side_hgl;
        if (selected_00_ == ::hgl::demo_hgl::values_hgl::m_::Side_hgl::buy_hgl)
        {
            return ::hgl::demo_hgl::values_hgl::m_::Side_hgl::sell_hgl;
        }
        else if (selected_00_ == ::hgl::demo_hgl::values_hgl::m_::Side_hgl::sell_hgl)
        {
            return ::hgl::demo_hgl::values_hgl::m_::Side_hgl::buy_hgl;
        }
        else
        {
            return side_hgl;
        }
    }
}

// triangle(count: i64) -> i64 (`const fn`), module demo.values, line 37
::hgraph::Int triangle_hgl([[maybe_unused]] ::hgraph::Int count_hgl)
{
    [[maybe_unused]] ::hgraph::Int total_hgl = 0;
    [[maybe_unused]] ::hgraph::Int at_hgl = 1;
    while (::hgl::core_hgl::m_::c_::i_::le_1_1T_1T_1hgl_d115_::of_i64_hgl(at_hgl, count_hgl))
    {
        total_hgl = ::hglrt::add__i64_i64(total_hgl, at_hgl);
        at_hgl = ::hglrt::add__i64_i64(at_hgl, 1);
    }
    return total_hgl;
}

// evens(values: list<i64>) -> list<i64> (`const fn`), module demo.values, line 48
::hglrt::list<::hgraph::Int> evens_hgl([[maybe_unused]] const ::hglrt::list<::hgraph::Int>& values_hgl)
{
    [[maybe_unused]] ::hglrt::list<::hgraph::Int> kept_hgl = ::hglrt::list<::hgraph::Int>{};
    for (const ::hgraph::Int& value_hgl : values_hgl)
    {
        if (::hglrt::eq__i64_i64_f64_f64(::hglrt::mod__i64_i64<::hglrt::ZeroPolicy::fail>(value_hgl, 2), 0, 0.0, 0.0))
        {
            ::hglrt::fn_append<::hgraph::Int>(kept_hgl, value_hgl);
        }
    }
    return kept_hgl;
}

// bumped(values: list<i64>, at: i64) -> list<i64> (`const fn`), module demo.values, line 59
::hglrt::list<::hgraph::Int> bumped_hgl([[maybe_unused]] const ::hglrt::list<::hgraph::Int>& values_hgl, [[maybe_unused]] ::hgraph::Int at_hgl)
{
    [[maybe_unused]] ::hglrt::list<::hgraph::Int> changed_hgl = values_hgl;
    const ::hgraph::Int index_00_ = at_hgl;
    ::hglrt::item(changed_hgl, index_00_) = ::hglrt::add__i64_i64(::hglrt::item(changed_hgl, index_00_), 1);
    return changed_hgl;
}

// scaled(value: i64, factor: i64 = ..., offset: i64? = ...) -> i64 (`const fn`), module demo.values, line 66
::hgraph::Int scaled_hgl([[maybe_unused]] ::hgraph::Int value_hgl, [[maybe_unused]] ::hgraph::Int factor_hgl, [[maybe_unused]] ::std::optional<::hgraph::Int> offset_hgl)
{
    if ((!offset_hgl.has_value()))
    {
        return ::hglrt::mul__i64_i64(value_hgl, factor_hgl);
    }
    return ::hglrt::add__i64_i64(::hglrt::mul__i64_i64(value_hgl, factor_hgl), (*offset_hgl));
}

// swapped(pair: tuple<i64, str>) -> tuple<str, i64> (`const fn`), module demo.values, line 77
::std::tuple<::hgraph::Str, ::hgraph::Int> swapped_hgl([[maybe_unused]] const ::std::tuple<::hgraph::Int, ::hgraph::Str>& pair_hgl)
{
    return ::std::tuple<::hgraph::Str, ::hgraph::Int>{::hglrt::tuple_position<1>(pair_hgl), ::hglrt::tuple_position<0>(pair_hgl)};
}

// checked(value: i64) -> result<i64, error> (`const fn`), module demo.values, line 80
::hglrt::result<::hgraph::Int> checked_hgl([[maybe_unused]] ::hgraph::Int value_hgl)
{
    if (::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d117_::of_i64_hgl(value_hgl, ::hgl::demo_hgl::values_hgl::m_::limit_hgl()))
    {
        return ::hglrt::result<::hgraph::Int>{::std::unexpect, ::hglrt::make_error(::hgraph::Str{"too large"}, ::hgraph::Str{"demo.too_large"})};
    }
    return ::hglrt::result<::hgraph::Int>{value_hgl};
}

// doubled(value: i64) -> result<i64, error> (`const fn`), module demo.values, line 87
::hglrt::result<::hgraph::Int> doubled_hgl([[maybe_unused]] ::hgraph::Int value_hgl)
{
    try
    {
        [[maybe_unused]] const ::hgraph::Int checked_value_hgl = ::hglrt::propagate(::hgl::demo_hgl::values_hgl::m_::checked_hgl(value_hgl));
        return ::hglrt::result<::hgraph::Int>{::hglrt::mul__i64_i64(checked_value_hgl, 2)};
    }
    catch (const ::hglrt::return_error<::hglrt::error>& failure_)
    {
        return ::std::unexpected(failure_.value);
    }
}

// pick(a: i64, b: i64) -> i64 (`const fn`), module demo.values, line 95
::hgraph::Int pick_hgl([[maybe_unused]] ::hgraph::Int a_hgl, [[maybe_unused]] ::hgraph::Int b_hgl)
{
    return a_hgl;
}

// in_order() -> i64 (`const fn`), module demo.values, line 97
::hgraph::Int in_order_hgl()
{
    [[maybe_unused]] ::hgraph::Int x_hgl = 1;
    return [&] { const ::hgraph::Int argument_00_ = x_hgl; const ::hgraph::Int argument_01_ = [&]() -> ::hgraph::Int {
    x_hgl = 2;
    return 0;
}(); return ::hgl::demo_hgl::values_hgl::m_::pick_hgl(argument_00_, argument_01_); }();
}

// placed() -> list<i64> (`const fn`), module demo.values, line 105
::hglrt::list<::hgraph::Int> placed_hgl()
{
    [[maybe_unused]] ::hglrt::list<::hgraph::Int> items_hgl = ::hglrt::list<::hgraph::Int>{10, 20};
    [[maybe_unused]] ::hgraph::Int at_hgl = 0;
    const ::hgraph::Int index_00_ = at_hgl;
    ::hglrt::item(items_hgl, index_00_) = [&] { const ::hgraph::Int argument_02_ = [&]() -> ::hgraph::Int {
    at_hgl = 1;
    return 5;
}(); const ::hgraph::Int& argument_01_ = ::hglrt::item(items_hgl, index_00_); return ::hglrt::add__i64_i64(argument_01_, argument_02_); }();
    return items_hgl;
}

// read_first() -> i64 (`const fn`), module demo.values, line 115
::hgraph::Int read_first_hgl()
{
    [[maybe_unused]] ::hglrt::list<::hgraph::Int> values_hgl = ::hglrt::list<::hgraph::Int>{1, 2};
    return [&]() -> ::hgraph::Int { const auto list_00_ = values_hgl; const auto index_01_ = [&]() -> ::hgraph::Int {
    values_hgl = ::hglrt::list<::hgraph::Int>{5, 6};
    return 0;
}(); return ::hglrt::item(list_00_, index_01_); }();
}

// list_first() -> i64 (`const fn`), module demo.values, line 123
::hgraph::Int list_first_hgl()
{
    [[maybe_unused]] ::hgraph::Int at_hgl = 0;
    [[maybe_unused]] const ::hgraph::Int picked_hgl = [&]() -> ::hgraph::Int { const auto list_00_ = [&]() -> ::hglrt::list<::hgraph::Int> {
    at_hgl = 1;
    return ::hglrt::list<::hgraph::Int>{10, 20};
}(); const auto index_01_ = at_hgl; return ::hglrt::item(list_00_, index_01_); }();
    return picked_hgl;
}

// replaced_first() -> list<i64> (`const fn`), module demo.values, line 133
::hglrt::list<::hgraph::Int> replaced_first_hgl()
{
    [[maybe_unused]] ::hglrt::list<::hgraph::Int> items_hgl = ::hglrt::list<::hgraph::Int>{10};
    ::hglrt::item(items_hgl, 2) = [&]() -> ::hgraph::Int {
    items_hgl = ::hglrt::list<::hgraph::Int>{10, 20, 30};
    return 5;
}();
    return items_hgl;
}

// placed_at(divisor: i64) -> list<list<i64>> (`const fn`), module demo.values, line 144
::hglrt::list<::hglrt::list<::hgraph::Int>> placed_at_hgl([[maybe_unused]] ::hgraph::Int divisor_hgl)
{
    [[maybe_unused]] ::hglrt::list<::hglrt::list<::hgraph::Int>> rows_hgl = ::hglrt::list<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{10}};
    const ::hgraph::Int index_00_ = ::hglrt::floordiv__i64_i64<::hglrt::ZeroPolicy::fail>(1, divisor_hgl);
    ::hglrt::item(::hglrt::item(rows_hgl, 2), index_00_) = 0;
    return rows_hgl;
}

// bumped_at(divisor: i64) -> list<list<i64>> (`const fn`), module demo.values, line 150
::hglrt::list<::hglrt::list<::hgraph::Int>> bumped_at_hgl([[maybe_unused]] ::hgraph::Int divisor_hgl)
{
    [[maybe_unused]] ::hglrt::list<::hglrt::list<::hgraph::Int>> rows_hgl = ::hglrt::list<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{10}};
    [&] { const ::hgraph::Int index_00_ = 2; const ::hgraph::Int index_01_ = ::hglrt::floordiv__i64_i64<::hglrt::ZeroPolicy::fail>(1, divisor_hgl); const ::hgraph::Int argument_03_ = 1; auto& argument_02_ = ::hglrt::item(::hglrt::item(rows_hgl, index_00_), index_01_); return ::hgl::demo_hgl::values_hgl::m_::bump_hgl(argument_02_, argument_03_); }();
    return rows_hgl;
}

// value_fails(divisor: i64) -> list<i64> (`const fn`), module demo.values, line 156
::hglrt::list<::hgraph::Int> value_fails_hgl([[maybe_unused]] ::hgraph::Int divisor_hgl)
{
    [[maybe_unused]] ::hglrt::list<::hgraph::Int> items_hgl = ::hglrt::list<::hgraph::Int>{10};
    ::hglrt::item(items_hgl, 9) = ::hglrt::floordiv__i64_i64<::hglrt::ZeroPolicy::fail>(1, divisor_hgl);
    return items_hgl;
}

// argument_fails(divisor: i64) -> list<i64> (`const fn`), module demo.values, line 162
::hglrt::list<::hgraph::Int> argument_fails_hgl([[maybe_unused]] ::hgraph::Int divisor_hgl)
{
    [[maybe_unused]] ::hglrt::list<::hgraph::Int> items_hgl = ::hglrt::list<::hgraph::Int>{10};
    [&] { const ::hgraph::Int argument_01_ = ::hglrt::floordiv__i64_i64<::hglrt::ZeroPolicy::fail>(1, divisor_hgl); auto& argument_00_ = ::hglrt::item(items_hgl, 4); return ::hgl::demo_hgl::values_hgl::m_::bump_hgl(argument_00_, argument_01_); }();
    return items_hgl;
}

// read_last() -> tuple<i64, list<i64>> (`const fn`), module demo.values, line 170
::std::tuple<::hgraph::Int, ::hglrt::list<::hgraph::Int>> read_last_hgl()
{
    [[maybe_unused]] ::hgraph::Int count_hgl = 1;
    count_hgl = [&] { const ::hgraph::Int argument_01_ = [&]() -> ::hgraph::Int {
    count_hgl = 10;
    return 2;
}(); const ::hgraph::Int& argument_00_ = count_hgl; return ::hglrt::add__i64_i64(argument_00_, argument_01_); }();
    [[maybe_unused]] ::hglrt::list<::hgraph::Int> items_hgl = ::hglrt::list<::hgraph::Int>{10};
    ::hglrt::item(items_hgl, 1) = [&] { const ::hgraph::Int argument_03_ = [&]() -> ::hgraph::Int {
    items_hgl = ::hglrt::list<::hgraph::Int>{10, 20};
    return 5;
}(); const ::hgraph::Int& argument_02_ = ::hglrt::item(items_hgl, 1); return ::hglrt::add__i64_i64(argument_02_, argument_03_); }();
    return ::std::tuple<::hgraph::Int, ::hglrt::list<::hgraph::Int>>{count_hgl, items_hgl};
}

// operand_fails(divisor: i64) -> list<i64> (`const fn`), module demo.values, line 184
::hglrt::list<::hgraph::Int> operand_fails_hgl([[maybe_unused]] ::hgraph::Int divisor_hgl)
{
    [[maybe_unused]] ::hglrt::list<::hgraph::Int> items_hgl = ::hglrt::list<::hgraph::Int>{10};
    ::hglrt::item(items_hgl, 9) = [&] { const ::hgraph::Int argument_01_ = ::hglrt::floordiv__i64_i64<::hglrt::ZeroPolicy::fail>(10, divisor_hgl); const ::hgraph::Int& argument_00_ = ::hglrt::item(items_hgl, 9); return ::hglrt::add__i64_i64(argument_00_, argument_01_); }();
    return items_hgl;
}

// indices_in_order() -> list<list<i64>> (`const fn`), module demo.values, line 192
::hglrt::list<::hglrt::list<::hgraph::Int>> indices_in_order_hgl()
{
    [[maybe_unused]] ::hglrt::list<::hglrt::list<::hgraph::Int>> rows_hgl = ::hglrt::list<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{1, 2}, ::hglrt::list<::hgraph::Int>{3, 4}};
    [[maybe_unused]] ::hgraph::Int i_hgl = 0;
    const ::hgraph::Int index_00_ = i_hgl;
    const ::hgraph::Int index_01_ = [&]() -> ::hgraph::Int {
        i_hgl = 1;
        return 0;
    }();
    ::hglrt::item(::hglrt::item(rows_hgl, index_00_), index_01_) = 5;
    return rows_hgl;
}

// present(a: i64?) -> bool (`const fn`), module demo.values, line 204
::hgraph::Bool present_hgl([[maybe_unused]] ::std::optional<::hgraph::Int> a_hgl)
{
    if ((!a_hgl.has_value()))
    {
        return false;
    }
    return a_hgl.has_value();
}

// null_is_null() -> bool (`const fn`), module demo.values, line 211
::hgraph::Bool null_is_null_hgl()
{
    return true;
}

// index_first() -> list<i64> (`const fn`), module demo.values, line 214
::hglrt::list<::hgraph::Int> index_first_hgl()
{
    [[maybe_unused]] ::hglrt::list<::hgraph::Int> items_hgl = ::hglrt::list<::hgraph::Int>{10, 20};
    [[maybe_unused]] ::hgraph::Int at_hgl = 0;
    const ::hgraph::Int index_00_ = [&]() -> ::hgraph::Int {
        at_hgl = 1;
        return at_hgl;
    }();
    ::hglrt::item(items_hgl, index_00_) = at_hgl;
    return items_hgl;
}

// index_once() -> tuple<list<i64>, i64> (`const fn`), module demo.values, line 225
::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Int> index_once_hgl()
{
    [[maybe_unused]] ::hglrt::list<::hgraph::Int> items_hgl = ::hglrt::list<::hgraph::Int>{10, 20, 30};
    [[maybe_unused]] ::hgraph::Int at_hgl = 0;
    const ::hgraph::Int index_00_ = [&]() -> ::hgraph::Int {
        at_hgl = ::hglrt::add__i64_i64(at_hgl, 1);
        return at_hgl;
    }();
    ::hglrt::item(items_hgl, index_00_) = [&] { const ::hgraph::Int argument_02_ = 5; const ::hgraph::Int& argument_01_ = ::hglrt::item(items_hgl, index_00_); return ::hglrt::add__i64_i64(argument_01_, argument_02_); }();
    return ::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Int>{items_hgl, at_hgl};
}

// held_text() -> str (`const fn`), module demo.values, line 237
::hgraph::Str held_text_hgl()
{
    [[maybe_unused]] const ::hglrt::list<::hglrt::list<::hgraph::Str>> rows_hgl = ::hglrt::list<::hglrt::list<::hgraph::Str>>{::hglrt::list<::hgraph::Str>{::hgraph::Str{"text"}}};
    [[maybe_unused]] const ::hgraph::Str held_hgl = [&]() -> ::hgraph::Str { const auto list_02_ = [&]() -> ::hglrt::list<::hgraph::Str> { const auto list_00_ = rows_hgl; const auto index_01_ = [&]() -> ::hgraph::Int {
    [[maybe_unused]] const ::hgraph::Int zero_hgl = 0;
    return zero_hgl;
}(); return ::hglrt::item(list_00_, index_01_); }(); const auto index_03_ = 0; return ::hglrt::item(list_02_, index_03_); }();
    return held_hgl;
}

// tuple_first() -> tuple<i64, i64> (`const fn`), module demo.values, line 248
::std::tuple<::hgraph::Int, ::hgraph::Int> tuple_first_hgl()
{
    [[maybe_unused]] ::hgraph::Int x_hgl = 1;
    return [&]() -> ::std::tuple<::hgraph::Int, ::hgraph::Int> { const ::hgraph::Int entry_00_ = x_hgl; const ::hgraph::Int entry_01_ = [&]() -> ::hgraph::Int {
    x_hgl = 2;
    return 0;
}(); return ::std::tuple<::hgraph::Int, ::hgraph::Int>{entry_00_, entry_01_}; }();
}

// text_first() -> tuple<str, i64> (`const fn`), module demo.values, line 256
::std::tuple<::hgraph::Str, ::hgraph::Int> text_first_hgl()
{
    [[maybe_unused]] ::hglrt::list<::hgraph::Str> words_hgl = ::hglrt::list<::hgraph::Str>{::hgraph::Str{"before"}};
    return [&]() -> ::std::tuple<::hgraph::Str, ::hgraph::Int> { const ::hgraph::Str entry_00_ = ::hglrt::item(words_hgl, 0); const ::hgraph::Int entry_01_ = [&]() -> ::hgraph::Int {
    words_hgl = ::hglrt::list<::hgraph::Str>{::hgraph::Str{"after"}, ::hgraph::Str{"more"}};
    return 0;
}(); return ::std::tuple<::hgraph::Str, ::hgraph::Int>{entry_00_, entry_01_}; }();
}

// from_a_made_row(one: i64) -> i64 (`const fn`), module demo.values, line 266
::hgraph::Int from_a_made_row_hgl([[maybe_unused]] ::hgraph::Int one_hgl)
{
    return [&]() -> ::hgraph::Int { const auto list_00_ = ::hglrt::item(::hglrt::list<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{7}}, 0); const auto index_01_ = ::hglrt::floordiv__i64_i64<::hglrt::ZeroPolicy::fail>(0, one_hgl); return ::hglrt::item(list_00_, index_01_); }();
}

// made_rows() -> list<list<i64>> (`const fn`), module demo.values, line 269
::hglrt::list<::hglrt::list<::hgraph::Int>> made_rows_hgl()
{
    return ::hglrt::list<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{1, 2}, ::hglrt::list<::hgraph::Int>{3}};
}

// first_row_total() -> i64 (`const fn`), module demo.values, line 271
::hgraph::Int first_row_total_hgl()
{
    [[maybe_unused]] ::hgraph::Int total_hgl = 0;
    const ::hglrt::list<::hgraph::Int> items_00_ = ::hglrt::item(::hgl::demo_hgl::values_hgl::m_::made_rows_hgl(), 0);
    for (const ::hgraph::Int& entry_hgl : items_00_)
    {
        total_hgl = ::hglrt::add__i64_i64(total_hgl, entry_hgl);
    }
    return total_hgl;
}

// grown(by: i64) -> list<i64> (`const fn`), module demo.values, line 280
::hglrt::list<::hgraph::Int> grown_hgl([[maybe_unused]] ::hgraph::Int by_hgl)
{
    return ::hglrt::list<::hgraph::Int>{::hglrt::add__i64_i64(by_hgl, 9223372036854775807)};
}

// made_error() -> str (`const fn`), module demo.values, line 282
::hgraph::Str made_error_hgl()
{
    [[maybe_unused]] ::hgraph::Str message_hgl = ::hgraph::Str{"before"};
    [[maybe_unused]] const ::hglrt::error made_hgl = [&] { const auto message_00_ = message_hgl; const auto code_01_ = [&]() -> ::hgraph::Str {
    message_hgl = ::hgraph::Str{"after"};
    return ::hgraph::Str{"code"};
}(); return ::hglrt::make_error(message_00_, code_01_); }();
    return (made_hgl).message;
}

// code_first() -> str (`const fn`), module demo.values, line 292
::hgraph::Str code_first_hgl()
{
    [[maybe_unused]] ::hgraph::Str text_hgl = ::hgraph::Str{"before"};
    [[maybe_unused]] const ::hglrt::error made_hgl = [&] { const auto code_01_ = [&]() -> ::hgraph::Str {
    text_hgl = ::hgraph::Str{"after"};
    return ::hgraph::Str{"code"};
}(); const auto message_00_ = text_hgl; return ::hglrt::make_error(message_00_, code_01_); }();
    return (made_hgl).message;
}

// same_level(level: Level) -> Level (`const fn`), module demo.values, line 302
::hgl::demo_hgl::values_hgl::m_::Level_hgl same_level_hgl([[maybe_unused]] ::hgl::demo_hgl::values_hgl::m_::Level_hgl level_hgl)
{
    return level_hgl;
}

// flipped(flags: list<bool>) -> list<bool> (`const fn`), module demo.values, line 308
::hglrt::list<::hgraph::Bool> flipped_hgl([[maybe_unused]] const ::hglrt::list<::hgraph::Bool>& flags_hgl)
{
    [[maybe_unused]] ::hglrt::list<::hgraph::Bool> changed_hgl = flags_hgl;
    ::hglrt::item(changed_hgl, 0) = (!::hglrt::item(changed_hgl, 0));
    return changed_hgl;
}

// first_flag(flags: list<bool>) -> bool (`const fn`), module demo.values, line 314
::hgraph::Bool first_flag_hgl([[maybe_unused]] const ::hglrt::list<::hgraph::Bool>& flags_hgl)
{
    return ::hglrt::item(flags_hgl, 0);
}

// pick_flag(a: bool, b: bool) -> bool (`const fn`), module demo.values, line 316
::hgraph::Bool pick_flag_hgl([[maybe_unused]] ::hgraph::Bool a_hgl, [[maybe_unused]] ::hgraph::Bool b_hgl)
{
    return a_hgl;
}

// first_bit_as_it_was() -> bool (`const fn`), module demo.values, line 318
::hgraph::Bool first_bit_as_it_was_hgl()
{
    [[maybe_unused]] ::hglrt::list<::hgraph::Bool> flags_hgl = ::hglrt::list<::hgraph::Bool>{false};
    return [&] { const ::hgraph::Bool argument_00_ = ::hglrt::item(flags_hgl, 0); const ::hgraph::Bool argument_01_ = [&]() -> ::hgraph::Bool {
    ::hglrt::item(flags_hgl, 0) = true;
    return false;
}(); return ::hgl::demo_hgl::values_hgl::m_::pick_flag_hgl(argument_00_, argument_01_); }();
}

// bit_kept() -> bool (`const fn`), module demo.values, line 326
::hgraph::Bool bit_kept_hgl()
{
    [[maybe_unused]] ::hglrt::list<::hgraph::Bool> flags_hgl = ::hglrt::list<::hgraph::Bool>{false};
    [[maybe_unused]] const ::hgraph::Bool kept_hgl = ::hglrt::item(flags_hgl, 0);
    ::hglrt::item(flags_hgl, 0) = true;
    return kept_hgl;
}

// set_bits(flags: list<bool>) -> i64 (`const fn`), module demo.values, line 333
::hgraph::Int set_bits_hgl([[maybe_unused]] const ::hglrt::list<::hgraph::Bool>& flags_hgl)
{
    [[maybe_unused]] ::hgraph::Int count_hgl = 0;
    for (const ::hgraph::Bool& flag_hgl : flags_hgl)
    {
        if (flag_hgl)
        {
            count_hgl = ::hglrt::add__i64_i64(count_hgl, 1);
        }
    }
    return count_hgl;
}

// bump(count: i64, by: i64) (`const fn`), module demo.values, line 344
void bump_hgl([[maybe_unused]] ::hgraph::Int& count_hgl, [[maybe_unused]] ::hgraph::Int by_hgl)
{
    count_hgl = ::hglrt::add__i64_i64(count_hgl, by_hgl);
}

namespace i_::first_hgl
{
// first<T>(values: list<T>) -> T (`const fn`), the instance `i64`, module demo.values, line 74
::hgraph::Int of_i64_hgl([[maybe_unused]] const ::hglrt::list<::hgraph::Int>& values_hgl)
{
    return ::hglrt::item(values_hgl, 0);
}
}  // namespace i_::first_hgl

namespace i_::first_hgl
{
// first<T>(values: list<T>) -> T (`const fn`), the instance `str`, module demo.values, line 74
::hgraph::Str of_str_hgl([[maybe_unused]] const ::hglrt::list<::hgraph::Str>& values_hgl)
{
    return ::hglrt::item(values_hgl, 0);
}
}  // namespace i_::first_hgl

namespace i_::first_hgl
{
// first<T>(values: list<T>) -> T (`const fn`), the instance `bool`, module demo.values, line 74
::hgraph::Bool of_bool_hgl([[maybe_unused]] const ::hglrt::list<::hgraph::Bool>& values_hgl)
{
    return ::hglrt::item(values_hgl, 0);
}
}  // namespace i_::first_hgl

}  // namespace hgl::demo_hgl::values_hgl::m_

namespace hgl::demo_hgl::values_hgl::m_::t_
{

void conditions_choose_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::check((([&] { const ::hgraph::Int argument_00_ = ::hgl::demo_hgl::values_hgl::m_::sign_hgl(::hglrt::neg__i64(5)); const ::hgraph::Int argument_01_ = ::hglrt::neg__i64(1); const ::hgraph::Float argument_02_ = 0.0; const ::hgraph::Float argument_03_ = 0.0; return ::hglrt::eq__i64_i64_f64_f64(argument_00_, argument_01_, argument_02_, argument_03_); }() && ::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::values_hgl::m_::sign_hgl(0), 0, 0.0, 0.0)) && ::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::values_hgl::m_::sign_hgl(7), 1, 0.0, 0.0)));
    ::hglrt::testing::statement();
    ::hglrt::testing::check((::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::values_hgl::m_::larger_hgl(2, 9), 9, 0.0, 0.0) && ::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::values_hgl::m_::larger_hgl(9, 2), 9, 0.0, 0.0)));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64([&] { const ::hgraph::Int argument_04_ = ::hglrt::item(::hglrt::list<::hgraph::Int>{7}, 0); const ::hgraph::Int argument_05_ = ::hgl::demo_hgl::values_hgl::m_::sign_hgl(1); return ::hgl::demo_hgl::values_hgl::m_::larger_hgl(argument_04_, argument_05_); }(), 7, 0.0, 0.0));
}

void a_switch_compares_by_value_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__T_T<::hgl::demo_hgl::values_hgl::m_::Side_hgl>(::hgl::demo_hgl::values_hgl::m_::opposite_hgl(::hgl::demo_hgl::values_hgl::m_::Side_hgl::buy_hgl), ::hgl::demo_hgl::values_hgl::m_::Side_hgl::sell_hgl));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__T_T<::hgl::demo_hgl::values_hgl::m_::Side_hgl>(::hgl::demo_hgl::values_hgl::m_::opposite_hgl(::hgl::demo_hgl::values_hgl::m_::Side_hgl::hold_hgl), ::hgl::demo_hgl::values_hgl::m_::Side_hgl::hold_hgl));
}

void loops_run_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::values_hgl::m_::triangle_hgl(4), 10, 0.0, 0.0));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1list_1i64_1_1hgl(::hgl::demo_hgl::values_hgl::m_::evens_hgl(::hglrt::list<::hgraph::Int>{1, 2, 3, 4}), ::hglrt::list<::hgraph::Int>{2, 4}));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1list_1i64_1_1hgl(::hgl::demo_hgl::values_hgl::m_::bumped_hgl(::hglrt::list<::hgraph::Int>{1, 2, 3}, 1), ::hglrt::list<::hgraph::Int>{1, 3, 3}));
}

void defaults_and_nulls_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::values_hgl::m_::scaled_hgl(3, 2, ::std::nullopt), 6, 0.0, 0.0));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::values_hgl::m_::scaled_hgl(3, 3, ::std::nullopt), 9, 0.0, 0.0));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::values_hgl::m_::scaled_hgl(3, 2, 1), 7, 0.0, 0.0));
}

void generics_by_instance_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::values_hgl::m_::i_::first_hgl::of_i64_hgl(::hglrt::list<::hgraph::Int>{4, 5}), 4, 0.0, 0.0));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_str_hgl(::hgl::demo_hgl::values_hgl::m_::i_::first_hgl::of_str_hgl(::hglrt::list<::hgraph::Str>{::hgraph::Str{"a"}, ::hgraph::Str{"b"}}), ::hgraph::Str{"a"}));
}

void tuples_and_constants_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1tuple_1str_1_1i64_1_1hgl(::hgl::demo_hgl::values_hgl::m_::swapped_hgl(::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"one"}}), ::std::tuple<::hgraph::Str, ::hgraph::Int>{::hgraph::Str{"one"}, 1}));
    ::hglrt::testing::statement();
    ::hglrt::testing::check((::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::values_hgl::m_::limit_hgl(), 10, 0.0, 0.0) && ::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_duration_hgl(::hgl::demo_hgl::values_hgl::m_::step_hgl(), ::hgraph::TimeDelta{5000000})));
}

void null_tests_of_any_value_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::check((::hgl::demo_hgl::values_hgl::m_::present_hgl(3) && (!::hgl::demo_hgl::values_hgl::m_::present_hgl(::std::nullopt))));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::demo_hgl::values_hgl::m_::null_is_null_hgl());
}

void bits_are_values_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1list_1bool_1_1hgl(::hgl::demo_hgl::values_hgl::m_::flipped_hgl(::hglrt::list<::hgraph::Bool>{true, false}), ::hglrt::list<::hgraph::Bool>{false, false}));
    ::hglrt::testing::statement();
    ::hglrt::testing::check((::hgl::demo_hgl::values_hgl::m_::first_flag_hgl(::hglrt::list<::hgraph::Bool>{true, false}) && ::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_bool_hgl(::hgl::demo_hgl::values_hgl::m_::i_::first_hgl::of_bool_hgl(::hglrt::list<::hgraph::Bool>{false, true}), false)));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(((!::hgl::demo_hgl::values_hgl::m_::first_bit_as_it_was_hgl()) && (!::hgl::demo_hgl::values_hgl::m_::bit_kept_hgl())));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::values_hgl::m_::set_bits_hgl(::hglrt::list<::hgraph::Bool>{true, false, true}), 2, 0.0, 0.0));
}

void results_propagate_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::check((::hgl::demo_hgl::values_hgl::m_::doubled_hgl(3)).has_value());
    ::hglrt::testing::statement();
    ::hglrt::testing::check((!(::hgl::demo_hgl::values_hgl::m_::doubled_hgl(11)).has_value()));
}

void evaluation_follows_the_order_written_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::values_hgl::m_::in_order_hgl(), 1, 0.0, 0.0));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1list_1i64_1_1hgl(::hgl::demo_hgl::values_hgl::m_::placed_hgl(), ::hglrt::list<::hgraph::Int>{15, 20}));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::values_hgl::m_::read_first_hgl(), 1, 0.0, 0.0));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::values_hgl::m_::list_first_hgl(), 20, 0.0, 0.0));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1list_1i64_1_1hgl(::hgl::demo_hgl::values_hgl::m_::index_first_hgl(), ::hglrt::list<::hgraph::Int>{10, 1}));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1list_1list_1i64_1_1_1hgl(::hgl::demo_hgl::values_hgl::m_::indices_in_order_hgl(), ::hglrt::list<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{5, 2}, ::hglrt::list<::hgraph::Int>{3, 4}}));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1tuple_1list_1i64_1_1_1i64_1_1hgl(::hgl::demo_hgl::values_hgl::m_::index_once_hgl(), ::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Int>{::hglrt::list<::hgraph::Int>{10, 25, 30}, 1}));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_str_hgl(::hgl::demo_hgl::values_hgl::m_::held_text_hgl(), ::hgraph::Str{"text"}));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1tuple_1i64_1_1i64_1_1hgl(::hgl::demo_hgl::values_hgl::m_::tuple_first_hgl(), ::std::tuple<::hgraph::Int, ::hgraph::Int>{1, 0}));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1tuple_1str_1_1i64_1_1hgl(::hgl::demo_hgl::values_hgl::m_::text_first_hgl(), ::std::tuple<::hgraph::Str, ::hgraph::Int>{::hgraph::Str{"before"}, 0}));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::values_hgl::m_::from_a_made_row_hgl(1), 7, 0.0, 0.0));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::values_hgl::m_::first_row_total_hgl(), 3, 0.0, 0.0));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_str_hgl(::hgl::demo_hgl::values_hgl::m_::made_error_hgl(), ::hgraph::Str{"before"}));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_str_hgl(::hgl::demo_hgl::values_hgl::m_::code_first_hgl(), ::hgraph::Str{"after"}));
}

void a_type_declared_after_its_use_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__T_T<::hgl::demo_hgl::values_hgl::m_::Level_hgl>(::hgl::demo_hgl::values_hgl::m_::same_level_hgl(::hgl::demo_hgl::values_hgl::m_::Level_hgl::high_hgl), ::hgl::demo_hgl::values_hgl::m_::Level_hgl::high_hgl));
}

void a_var_parameter_is_its_place_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] ::hgraph::Int count_hgl = 1;
    ::hglrt::testing::statement();
    ::hgl::demo_hgl::values_hgl::m_::bump_hgl(count_hgl, 2);
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(count_hgl, 3, 0.0, 0.0));
}

void an_overflow_fails_with_its_code_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("numeric.out_of_range", [&] {
        [[maybe_unused]] const ::hgraph::Int big_hgl = ::hglrt::add__i64_i64(::hgl::demo_hgl::values_hgl::m_::triangle_hgl(10), 9223372036854775807);
    });
}

void a_place_is_looked_up_after_its_value_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1list_1i64_1_1hgl(::hgl::demo_hgl::values_hgl::m_::replaced_first_hgl(), ::hglrt::list<::hgraph::Int>{10, 20, 5}));
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("numeric.division_by_zero", [&] {
        [[maybe_unused]] const ::hglrt::list<::hgraph::Int> assigned_hgl_l0_ = ::hgl::demo_hgl::values_hgl::m_::value_fails_hgl(0);
    });
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("value.index_out_of_range", [&] {
        [[maybe_unused]] const ::hglrt::list<::hgraph::Int> assigned_hgl_l1_ = ::hgl::demo_hgl::values_hgl::m_::value_fails_hgl(1);
    });
}

void a_place_is_looked_up_after_its_indices_and_arguments_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("numeric.division_by_zero", [&] {
        [[maybe_unused]] const ::hglrt::list<::hglrt::list<::hgraph::Int>> assigned_hgl = ::hgl::demo_hgl::values_hgl::m_::placed_at_hgl(0);
    });
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("numeric.division_by_zero", [&] {
        [[maybe_unused]] const ::hglrt::list<::hglrt::list<::hgraph::Int>> given_hgl_l1_ = ::hgl::demo_hgl::values_hgl::m_::bumped_at_hgl(0);
    });
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("numeric.division_by_zero", [&] {
        [[maybe_unused]] const ::hglrt::list<::hgraph::Int> given_hgl_l2_ = ::hgl::demo_hgl::values_hgl::m_::argument_fails_hgl(0);
    });
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("value.index_out_of_range", [&] {
        [[maybe_unused]] const ::hglrt::list<::hgraph::Int> given_hgl_l3_ = ::hgl::demo_hgl::values_hgl::m_::argument_fails_hgl(1);
    });
}

void a_compound_assignment_reads_its_place_last_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1tuple_1i64_1_1list_1i64_1_1_1hgl(::hgl::demo_hgl::values_hgl::m_::read_last_hgl(), ::std::tuple<::hgraph::Int, ::hglrt::list<::hgraph::Int>>{12, ::hglrt::list<::hgraph::Int>{10, 25}}));
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("numeric.division_by_zero", [&] {
        [[maybe_unused]] const ::hglrt::list<::hgraph::Int> updated_hgl_l0_ = ::hgl::demo_hgl::values_hgl::m_::operand_fails_hgl(0);
    });
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("value.index_out_of_range", [&] {
        [[maybe_unused]] const ::hglrt::list<::hgraph::Int> updated_hgl_l1_ = ::hgl::demo_hgl::values_hgl::m_::operand_fails_hgl(1);
    });
}

void a_list_fails_before_its_index_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hgraph::Int zero_hgl = 0;
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("numeric.out_of_range", [&] {
        [[maybe_unused]] const ::hgraph::Int element_hgl = [&]() -> ::hgraph::Int { const auto list_00_ = ::hgl::demo_hgl::values_hgl::m_::grown_hgl(1); const auto index_01_ = ::hglrt::floordiv__i64_i64<::hglrt::ZeroPolicy::fail>(1, zero_hgl); return ::hglrt::item(list_00_, index_01_); }();
    });
}

}  // namespace hgl::demo_hgl::values_hgl::m_::t_

// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-composites.h"
#include <hglrt/testing.h>
#include "mod-core.h"

namespace hgl::demo_hgl::composites_hgl::m_
{

// held(holder: Holder<list<i64, 2>>) -> list<i64, 2> (`const fn`), module demo.composites, line 91
::std::array<::hgraph::Int, 2> held_hgl([[maybe_unused]] const ::hgl::demo_hgl::composites_hgl::m_::Holder_hgl<::std::array<::hgraph::Int, 2>>& holder_hgl)
{
    return (holder_hgl).value_hgl();
}

// look(book: dict<str, delta<i64?>>, key: str) -> delta<i64?>? (`const fn`), module demo.composites, line 127
::std::optional<::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>> look_hgl([[maybe_unused]] const ::hglrt::dict<::hgraph::Str, ::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>>& book_hgl, [[maybe_unused]] const ::hgraph::Str& key_hgl)
{
    return ::hglrt::result_or_null(::hglrt::get_dict_result<::hgraph::Str, ::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>>(book_hgl, key_hgl));
}

// published_null() -> delta<Reading> (`const fn`), module demo.composites, line 129
::hgl::demo_hgl::composites_hgl::m_::d_::Reading_hgl published_null_hgl()
{
    return ::hgl::demo_hgl::composites_hgl::m_::d_::Reading_hgl{::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>{}, {}};
}

// unchanged() -> delta<Reading> (`const fn`), module demo.composites, line 131
::hgl::demo_hgl::composites_hgl::m_::d_::Reading_hgl unchanged_hgl()
{
    return ::hgl::demo_hgl::composites_hgl::m_::d_::Reading_hgl{::std::nullopt, {}};
}

namespace c_
{
// add_(lhs: Point, rhs: Point) -> Point (candidate `impl const fn`), module demo.composites, line 134
::hgl::demo_hgl::composites_hgl::m_::Point_hgl add_1_1Point_1Point_1hgl_d29_([[maybe_unused]] ::hgl::demo_hgl::composites_hgl::m_::Point_hgl lhs_hgl, [[maybe_unused]] ::hgl::demo_hgl::composites_hgl::m_::Point_hgl rhs_hgl)
{
    return [&]() -> ::hgl::demo_hgl::composites_hgl::m_::Point_hgl { const ::hgraph::Float field_00_ = ::hglrt::add__f64_f64((lhs_hgl).x_hgl, (rhs_hgl).x_hgl); const ::hgraph::Float field_01_ = ::hglrt::add__f64_f64((lhs_hgl).y_hgl, (rhs_hgl).y_hgl); return ::hgl::demo_hgl::composites_hgl::m_::Point_hgl{field_00_, field_01_}; }();
}
}  // namespace c_

// origin() -> Point (`const fn`), module demo.composites, line 136
::hgl::demo_hgl::composites_hgl::m_::Point_hgl origin_hgl()
{
    return ::hgl::demo_hgl::composites_hgl::m_::Point_hgl{0.0, 0.0};
}

// moved(point: Point, by: f64) -> Point (`const fn`), module demo.composites, line 139
::hgl::demo_hgl::composites_hgl::m_::Point_hgl moved_hgl([[maybe_unused]] ::hgl::demo_hgl::composites_hgl::m_::Point_hgl point_hgl, [[maybe_unused]] ::hgraph::Float by_hgl)
{
    [[maybe_unused]] ::hgl::demo_hgl::composites_hgl::m_::Point_hgl next_hgl = point_hgl;
    next_hgl.x_hgl = ::hglrt::add__f64_f64(next_hgl.x_hgl, by_hgl);
    next_hgl.y_hgl = ::hglrt::add__f64_f64((next_hgl).y_hgl, by_hgl);
    return next_hgl;
}

// stretched(line: Line, by: f64) -> Line (`const fn`), module demo.composites, line 146
::hgl::demo_hgl::composites_hgl::m_::Line_hgl stretched_hgl([[maybe_unused]] const ::hgl::demo_hgl::composites_hgl::m_::Line_hgl& line_hgl, [[maybe_unused]] ::hgraph::Float by_hgl)
{
    [[maybe_unused]] ::hgl::demo_hgl::composites_hgl::m_::Line_hgl next_hgl = line_hgl;
    next_hgl.end_hgl.x_hgl = ::hglrt::add__f64_f64(next_hgl.end_hgl.x_hgl, by_hgl);
    next_hgl.class_hgl = 4;
    return next_hgl;
}

// points() -> list<Point> (`const fn`), module demo.composites, line 153
::hglrt::list<::hgl::demo_hgl::composites_hgl::m_::Point_hgl> points_hgl()
{
    return ::hglrt::list<::hgl::demo_hgl::composites_hgl::m_::Point_hgl>{::hgl::demo_hgl::composites_hgl::m_::Point_hgl{1.0, 2.0}, ::hgl::demo_hgl::composites_hgl::m_::Point_hgl{3.0, 0.0}};
}

// first_x() -> f64 (`const fn`), module demo.composites, line 156
::hgraph::Float first_x_hgl()
{
    return (::hglrt::item(::hgl::demo_hgl::composites_hgl::m_::points_hgl(), 0)).x_hgl;
}

// named(shape: Shape) -> str (`const fn`), module demo.composites, line 158
::hgraph::Str named_hgl([[maybe_unused]] const ::hgl::demo_hgl::composites_hgl::m_::Shape_hgl& shape_hgl)
{
    return (shape_hgl).name_hgl();
}

// same(lhs: Shape, rhs: Shape) -> bool (`const fn`), module demo.composites, line 160
::hgraph::Bool same_hgl([[maybe_unused]] const ::hgl::demo_hgl::composites_hgl::m_::Shape_hgl& lhs_hgl, [[maybe_unused]] const ::hgl::demo_hgl::composites_hgl::m_::Shape_hgl& rhs_hgl)
{
    return ::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1demo_1composites_1_1Shape_1hgl(lhs_hgl, rhs_hgl);
}

// as_base(shape: Shape) -> Base (`const fn`), module demo.composites, line 162
::hgl::demo_hgl::composites_hgl::m_::Base_hgl as_base_hgl([[maybe_unused]] const ::hgl::demo_hgl::composites_hgl::m_::Shape_hgl& shape_hgl)
{
    return shape_hgl;
}

// base_id(base: Base) -> i64 (`const fn`), module demo.composites, line 164
::hgraph::Int base_id_hgl([[maybe_unused]] const ::hgl::demo_hgl::composites_hgl::m_::Base_hgl& base_hgl)
{
    return (base_hgl).id_hgl();
}

// written_order() -> Point (`const fn`), module demo.composites, line 168
::hgl::demo_hgl::composites_hgl::m_::Point_hgl written_order_hgl()
{
    [[maybe_unused]] ::hgraph::Float at_hgl = 1.0;
    return [&]() -> ::hgl::demo_hgl::composites_hgl::m_::Point_hgl { const ::hgraph::Float field_00_ = [&]() -> ::hgraph::Float {
    at_hgl = 2.0;
    return at_hgl;
}(); const ::hgraph::Float field_01_ = at_hgl; return ::hgl::demo_hgl::composites_hgl::m_::Point_hgl{field_01_, field_00_}; }();
}

// read_before() -> Point (`const fn`), module demo.composites, line 176
::hgl::demo_hgl::composites_hgl::m_::Point_hgl read_before_hgl()
{
    [[maybe_unused]] ::hgraph::Float at_hgl = 1.0;
    return [&]() -> ::hgl::demo_hgl::composites_hgl::m_::Point_hgl { const ::hgraph::Float field_00_ = at_hgl; const ::hgraph::Float field_01_ = [&]() -> ::hgraph::Float {
    at_hgl = 5.0;
    return at_hgl;
}(); return ::hgl::demo_hgl::composites_hgl::m_::Point_hgl{field_00_, field_01_}; }();
}

// counted(words: list<str>) -> dict<str, i64> (`const fn`), module demo.composites, line 186
::hglrt::dict<::hgraph::Str, ::hgraph::Int> counted_hgl([[maybe_unused]] const ::hglrt::list<::hgraph::Str>& words_hgl)
{
    [[maybe_unused]] ::hglrt::dict<::hgraph::Str, ::hgraph::Int> counts_hgl = ::hglrt::dict<::hgraph::Str, ::hgraph::Int>{};
    for (const ::hgraph::Str& word_hgl : words_hgl)
    {
        if ((!(::hglrt::result_or_null(::hglrt::get_dict_result<::hgraph::Str, ::hgraph::Int>(counts_hgl, word_hgl))).has_value()))
        {
            ::hglrt::entry(counts_hgl, word_hgl) = 1;
        }
        else
        {
            const ::hgraph::Str key_00_ = word_hgl;
            ::hglrt::entry_at(counts_hgl, key_00_) = ::hglrt::add__i64_i64(::hglrt::entry_at(counts_hgl, key_00_), 1);
        }
    }
    return counts_hgl;
}

// bumped(book: dict<str, i64>, key: str) -> dict<str, i64> (`const fn`), module demo.composites, line 198
::hglrt::dict<::hgraph::Str, ::hgraph::Int> bumped_hgl([[maybe_unused]] const ::hglrt::dict<::hgraph::Str, ::hgraph::Int>& book_hgl, [[maybe_unused]] const ::hgraph::Str& key_hgl)
{
    [[maybe_unused]] ::hglrt::dict<::hgraph::Str, ::hgraph::Int> changed_hgl = book_hgl;
    const ::hgraph::Str key_00_ = key_hgl;
    ::hglrt::entry_at(changed_hgl, key_00_) = ::hglrt::add__i64_i64(::hglrt::entry_at(changed_hgl, key_00_), 1);
    return changed_hgl;
}

// total(book: dict<str, i64>) -> i64 (`const fn`), module demo.composites, line 205
::hgraph::Int total_hgl([[maybe_unused]] const ::hglrt::dict<::hgraph::Str, ::hgraph::Int>& book_hgl)
{
    [[maybe_unused]] ::hgraph::Int sum_hgl = 0;
    for ([[maybe_unused]] const auto& [key_hgl, value_hgl] : book_hgl)
    {
        sum_hgl = ::hglrt::add__i64_i64(sum_hgl, value_hgl);
    }
    return sum_hgl;
}

// size(members: set<i64>) -> i64 (`const fn`), module demo.composites, line 213
::hgraph::Int size_hgl([[maybe_unused]] const ::hglrt::set<::hgraph::Int>& members_hgl)
{
    [[maybe_unused]] ::hgraph::Int count_hgl = 0;
    for ([[maybe_unused]] const ::hgraph::Int& member_hgl : members_hgl)
    {
        count_hgl = ::hglrt::add__i64_i64(count_hgl, 1);
    }
    return count_hgl;
}

// holds(members: set<str>, wanted: str) -> bool (`const fn`), module demo.composites, line 221
::hgraph::Bool holds_hgl([[maybe_unused]] const ::hglrt::set<::hgraph::Str>& members_hgl, [[maybe_unused]] const ::hgraph::Str& wanted_hgl)
{
    for ([[maybe_unused]] const ::hgraph::Str& member_hgl : members_hgl)
    {
        if (::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_str_hgl(member_hgl, wanted_hgl))
        {
            return true;
        }
    }
    return false;
}

// tags() -> set<str> (`const fn`), module demo.composites, line 231
::hglrt::set<::hgraph::Str> tags_hgl()
{
    return ::hglrt::set<::hgraph::Str>{::hgraph::Str{"a"}, ::hgraph::Str{"b"}};
}

// tag_count() -> i64 (`const fn`), module demo.composites, line 233
::hgraph::Int tag_count_hgl()
{
    [[maybe_unused]] ::hgraph::Int count_hgl = 0;
    const ::hglrt::set<::hgraph::Str> items_00_ = ::hgl::demo_hgl::composites_hgl::m_::tags_hgl();
    for ([[maybe_unused]] const ::hgraph::Str& tag_hgl : items_00_)
    {
        count_hgl = ::hglrt::add__i64_i64(count_hgl, 1);
    }
    return count_hgl;
}

// doubled_all(book: dict<str, i64>) -> dict<str, i64> (`const fn`), module demo.composites, line 243
::hglrt::dict<::hgraph::Str, ::hgraph::Int> doubled_all_hgl([[maybe_unused]] const ::hglrt::dict<::hgraph::Str, ::hgraph::Int>& book_hgl)
{
    [[maybe_unused]] ::hglrt::dict<::hgraph::Str, ::hgraph::Int> changed_hgl = book_hgl;
    const ::hglrt::dict<::hgraph::Str, ::hgraph::Int> items_00_ = changed_hgl;
    for ([[maybe_unused]] const auto& [key_hgl, value_hgl] : items_00_)
    {
        const ::hgraph::Str key_01_ = key_hgl;
        ::hglrt::entry(changed_hgl, key_01_) = ::hglrt::mul__i64_i64(value_hgl, 2);
        ::hglrt::entry(changed_hgl, ::hgraph::Str{"extra"}) = 0;
    }
    return changed_hgl;
}

// price_of(book: Book, key: str) -> i64 (`const fn`), module demo.composites, line 253
::hgraph::Int price_of_hgl([[maybe_unused]] const ::hgl::demo_hgl::composites_hgl::m_::Book_hgl& book_hgl, [[maybe_unused]] const ::hgraph::Str& key_hgl)
{
    return ::hglrt::entry_at((book_hgl).prices_hgl, key_hgl);
}

// first_price(books: list<Book>) -> i64 (`const fn`), module demo.composites, line 255
::hgraph::Int first_price_hgl([[maybe_unused]] const ::hglrt::list<::hgl::demo_hgl::composites_hgl::m_::Book_hgl>& books_hgl)
{
    return ::hglrt::entry_at((::hglrt::item(books_hgl, 0)).prices_hgl, ::hgraph::Str{"a"});
}

// moved_in(book: dict<str, Point>) -> dict<str, Point> (`const fn`), module demo.composites, line 258
::hglrt::dict<::hgraph::Str, ::hgl::demo_hgl::composites_hgl::m_::Point_hgl> moved_in_hgl([[maybe_unused]] const ::hglrt::dict<::hgraph::Str, ::hgl::demo_hgl::composites_hgl::m_::Point_hgl>& book_hgl)
{
    [[maybe_unused]] ::hglrt::dict<::hgraph::Str, ::hgl::demo_hgl::composites_hgl::m_::Point_hgl> changed_hgl = book_hgl;
    ::hglrt::entry_at(changed_hgl, ::hgraph::Str{"a"}).x_hgl = 9.0;
    return changed_hgl;
}

// arrived(change: delta<set<str>>) -> set<str> (`const fn`), module demo.composites, line 265
::hglrt::set<::hgraph::Str> arrived_hgl([[maybe_unused]] const ::hglrt::set_delta<::hgraph::Str>& change_hgl)
{
    return (change_hgl).added;
}

// joined(name: str) -> delta<set<str>> (`const fn`), module demo.composites, line 267
::hglrt::set_delta<::hgraph::Str> joined_hgl([[maybe_unused]] const ::hgraph::Str& name_hgl)
{
    return ::hglrt::set_delta<::hgraph::Str>{::hglrt::set<::hgraph::Str>{name_hgl}, ::hglrt::set<::hgraph::Str>{}};
}

// cleared() -> delta<f64?> (`const fn`), module demo.composites, line 269
::hglrt::nullable_delta<::hgraph::Float, ::hgraph::Float> cleared_hgl()
{
    return ::hglrt::nullable_delta<::hgraph::Float, ::hgraph::Float>{};
}

// seven() -> delta<i64?> (`const fn`), module demo.composites, line 271
::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int> seven_hgl()
{
    return ::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>{7};
}

// booked() -> delta<dict<str, i64>> (`const fn`), module demo.composites, line 273
::hglrt::dict_delta<::hgraph::Str, ::hgraph::Int> booked_hgl()
{
    return ::hglrt::dict_delta<::hgraph::Str, ::hgraph::Int>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"a"}, 1}}), ::hglrt::set<::hgraph::Str>{::hgraph::Str{"b"}}};
}

// listed() -> delta<list<i64>> (`const fn`), module demo.composites, line 275
::hglrt::list_delta<::hglrt::list<::hgraph::Int>> listed_hgl()
{
    return ::hglrt::list_delta_of<::hglrt::list<::hgraph::Int>>(::hglrt::dict_of<::hgraph::Int, ::hgraph::Int>({{0, 4}}), ::hglrt::set<::hgraph::Int>{1}, ::std::nullopt);
}

// nudged() -> delta<Point> (`const fn`), module demo.composites, line 277
::hgl::demo_hgl::composites_hgl::m_::d_::Point_hgl nudged_hgl()
{
    return ::hgl::demo_hgl::composites_hgl::m_::d_::Point_hgl{1.0, ::std::nullopt, {}};
}

// listed_in_order() -> delta<list<i64>> (`const fn`), module demo.composites, line 281
::hglrt::list_delta<::hglrt::list<::hgraph::Int>> listed_in_order_hgl()
{
    [[maybe_unused]] ::hgraph::Int at_hgl = 0;
    return [&]() -> ::hglrt::list_delta<::hglrt::list<::hgraph::Int>> { const ::hglrt::set<::hgraph::Int> field_00_ = ::hglrt::set<::hgraph::Int>{at_hgl}; const ::hglrt::dict<::hgraph::Int, ::hgraph::Int> field_01_ = ::hglrt::dict_of<::hgraph::Int, ::hgraph::Int>({{[&]() -> ::hgraph::Int {
    at_hgl = 2;
    return at_hgl;
}(), 9}}); const ::std::optional<::hgraph::Int> field_02_ = ::std::nullopt; return ::hglrt::list_delta_of<::hglrt::list<::hgraph::Int>>(field_01_, field_00_, field_02_); }();
}

// pair_change() -> delta<tuple<f64, i64>> (`const fn`), module demo.composites, line 289
::hglrt::tuple_delta<::std::tuple<::hgraph::Float, ::hgraph::Int>, ::hgraph::Float, ::hgraph::Int> pair_change_hgl()
{
    return ::hglrt::tuple_delta_of<::hglrt::tuple_delta<::std::tuple<::hgraph::Float, ::hgraph::Int>, ::hgraph::Float, ::hgraph::Int>>(::std::tuple<::std::optional<::hgraph::Float>, ::std::optional<::hgraph::Int>>{1.0, ::std::nullopt}, ::hglrt::set<::hgraph::Int>{});
}

// side_of(number: i64) -> Side (`const fn`), module demo.composites, line 292
::hgl::demo_hgl::composites_hgl::m_::Side_hgl side_of_hgl([[maybe_unused]] ::hgraph::Int number_hgl)
{
    return ::hglrt::enum_member<::hgl::demo_hgl::composites_hgl::m_::Side_hgl, ::hgraph::Int>(number_hgl, {{0, ::hgl::demo_hgl::composites_hgl::m_::Side_hgl::buy_hgl}, {5, ::hgl::demo_hgl::composites_hgl::m_::Side_hgl::sell_hgl}});
}

// side_named(name: str) -> Side (`const fn`), module demo.composites, line 294
::hgl::demo_hgl::composites_hgl::m_::Side_hgl side_named_hgl([[maybe_unused]] const ::hgraph::Str& name_hgl)
{
    return ::hglrt::enum_member<::hgl::demo_hgl::composites_hgl::m_::Side_hgl, ::hgraph::Str>(name_hgl, {{"buy", ::hgl::demo_hgl::composites_hgl::m_::Side_hgl::buy_hgl}, {"sell", ::hgl::demo_hgl::composites_hgl::m_::Side_hgl::sell_hgl}});
}

// london() -> timezone (`const fn`), module demo.composites, line 297
::hgraph::ZoneId london_hgl()
{
    return ::hglrt::zone_literal("Europe/London");
}

// opening() -> zoned_time (`const fn`), module demo.composites, line 299
::hgraph::ZonedTime opening_hgl()
{
    return ::hglrt::zoned_time_literal(::hgraph::time_of_day(9, 30, 0, 0), "Europe/London");
}

// is_one(value: i64?) -> bool (`const fn`), module demo.composites, line 302
::hgraph::Bool is_one_hgl([[maybe_unused]] ::std::optional<::hgraph::Int> value_hgl)
{
    return (value_hgl == 1);
}

// bump(count: i64, by: i64) (`const fn`), module demo.composites, line 306
void bump_hgl([[maybe_unused]] ::hgraph::Int& count_hgl, [[maybe_unused]] ::hgraph::Int by_hgl)
{
    count_hgl = by_hgl;
}

// bump_after_growth() -> list<i64> (`const fn`), module demo.composites, line 310
::hglrt::list<::hgraph::Int> bump_after_growth_hgl()
{
    [[maybe_unused]] ::hglrt::list<::hgraph::Int> items_hgl = ::hglrt::list<::hgraph::Int>{10};
    [&] { const ::hgraph::Int index_00_ = 0; const ::hgraph::Int argument_02_ = [&]() -> ::hgraph::Int {
    items_hgl = ::hglrt::list<::hgraph::Int>{20, 30};
    return 1;
}(); auto& argument_01_ = ::hglrt::item(items_hgl, index_00_); return ::hgl::demo_hgl::composites_hgl::m_::bump_hgl(argument_01_, argument_02_); }();
    return items_hgl;
}

// as_shapes(rounds: list<Round>) -> list<Shape> (`const fn`), module demo.composites, line 320
::hglrt::list<::hgl::demo_hgl::composites_hgl::m_::Shape_hgl> as_shapes_hgl([[maybe_unused]] const ::hglrt::list<::hgl::demo_hgl::composites_hgl::m_::Round_hgl>& rounds_hgl)
{
    return ::hglrt::parent_list<::hgl::demo_hgl::composites_hgl::m_::Shape_hgl>(rounds_hgl);
}

// failing() -> i64 (`const fn`), module demo.composites, line 421
::hgraph::Int failing_hgl()
{
    return ::hglrt::item(::hglrt::list<::hgraph::Int>{1}, 5);
}

}  // namespace hgl::demo_hgl::composites_hgl::m_

namespace hgl::demo_hgl::composites_hgl::m_::t_
{

void structs_are_values_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hgl::demo_hgl::composites_hgl::m_::Point_hgl point_hgl = ::hgl::demo_hgl::composites_hgl::m_::Point_hgl{1.0, 2.0};
    ::hglrt::testing::statement();
    ::hglrt::testing::check((::hglrt::eq__f64_f64_f64_f64((point_hgl).x_hgl, 1.0, 0.0, 0.0) && ::hglrt::eq__f64_f64_f64_f64((point_hgl).y_hgl, 2.0, 0.0, 0.0)));
    ::hglrt::testing::statement();
    ::hglrt::testing::check([&] { const ::hgl::demo_hgl::composites_hgl::m_::Point_hgl argument_00_ = ::hgl::demo_hgl::composites_hgl::m_::origin_hgl(); const ::hgl::demo_hgl::composites_hgl::m_::Point_hgl argument_01_ = ::hgl::demo_hgl::composites_hgl::m_::Point_hgl{0.0, 0.0}; return ::hglrt::eq__T_T<::hgl::demo_hgl::composites_hgl::m_::Point_hgl>(argument_00_, argument_01_); }());
    ::hglrt::testing::statement();
    ::hglrt::testing::check([&] { const ::hgl::demo_hgl::composites_hgl::m_::Point_hgl argument_02_ = ::hgl::demo_hgl::composites_hgl::m_::moved_hgl(point_hgl, 1.5); const ::hgl::demo_hgl::composites_hgl::m_::Point_hgl argument_03_ = ::hgl::demo_hgl::composites_hgl::m_::Point_hgl{2.5, 3.5}; return ::hglrt::eq__T_T<::hgl::demo_hgl::composites_hgl::m_::Point_hgl>(argument_02_, argument_03_); }());
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__T_T<::hgl::demo_hgl::composites_hgl::m_::Point_hgl>(point_hgl, ::hgl::demo_hgl::composites_hgl::m_::Point_hgl{1.0, 2.0}));
    ::hglrt::testing::statement();
    ::hglrt::testing::check([&] { const ::hgl::demo_hgl::composites_hgl::m_::Point_hgl argument_04_ = ::hgl::demo_hgl::composites_hgl::m_::c_::add_1_1Point_1Point_1hgl_d29_(point_hgl, ::hgl::demo_hgl::composites_hgl::m_::Point_hgl{3.0, 0.0}); const ::hgl::demo_hgl::composites_hgl::m_::Point_hgl argument_05_ = ::hgl::demo_hgl::composites_hgl::m_::Point_hgl{4.0, 2.0}; return ::hglrt::eq__T_T<::hgl::demo_hgl::composites_hgl::m_::Point_hgl>(argument_04_, argument_05_); }());
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__f64_f64_f64_f64(::hgl::demo_hgl::composites_hgl::m_::first_x_hgl(), 1.0, 0.0, 0.0));
    ::hglrt::testing::statement();
    ::hglrt::testing::check([&] { const ::hgl::demo_hgl::composites_hgl::m_::Empty_hgl argument_06_ = ::hgl::demo_hgl::composites_hgl::m_::Empty_hgl{}; const ::hgl::demo_hgl::composites_hgl::m_::Empty_hgl argument_07_ = ::hgl::demo_hgl::composites_hgl::m_::Empty_hgl{}; return ::hglrt::eq__T_T<::hgl::demo_hgl::composites_hgl::m_::Empty_hgl>(argument_06_, argument_07_); }());
    ::hglrt::testing::statement();
    ::hglrt::testing::check([&] { const ::hgl::demo_hgl::composites_hgl::m_::Outcome_hgl argument_08_ = ::hgl::demo_hgl::composites_hgl::m_::Outcome_hgl{::std::expected<::hgraph::Int, ::hgraph::Str>{1}}; const ::hgl::demo_hgl::composites_hgl::m_::Outcome_hgl argument_09_ = ::hgl::demo_hgl::composites_hgl::m_::Outcome_hgl{::std::expected<::hgraph::Int, ::hgraph::Str>{1}}; return ::hglrt::eq__T_T<::hgl::demo_hgl::composites_hgl::m_::Outcome_hgl>(argument_08_, argument_09_); }());
    ::hglrt::testing::statement();
    ::hglrt::testing::check([&] { const ::hgl::demo_hgl::composites_hgl::m_::Outcome_hgl argument_010_ = ::hgl::demo_hgl::composites_hgl::m_::Outcome_hgl{::std::expected<::hgraph::Int, ::hgraph::Str>{::std::unexpect, ::hgraph::Str{"no"}}}; const ::hgl::demo_hgl::composites_hgl::m_::Outcome_hgl argument_011_ = ::hgl::demo_hgl::composites_hgl::m_::Outcome_hgl{::std::expected<::hgraph::Int, ::hgraph::Str>{1}}; return ::hgl::core_hgl::m_::c_::i_::ne_1_1T_1T_1hgl_d121_::of_1demo_1composites_1_1Outcome_1hgl(argument_010_, argument_011_); }());
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64((::hgl::demo_hgl::composites_hgl::m_::Sided_hgl<::hgl::demo_hgl::composites_hgl::m_::Side_hgl::sell_hgl>{2}).count_hgl, 2, 0.0, 0.0));
}

void fields_default_and_nest_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hgl::demo_hgl::composites_hgl::m_::Line_hgl line_hgl = [&]() -> ::hgl::demo_hgl::composites_hgl::m_::Line_hgl { const ::hgl::demo_hgl::composites_hgl::m_::Point_hgl field_00_ = ::hgl::demo_hgl::composites_hgl::m_::origin_hgl(); const ::hgl::demo_hgl::composites_hgl::m_::Point_hgl field_01_ = ::hgl::demo_hgl::composites_hgl::m_::Point_hgl{1.0, 0.0}; const ::hgraph::Int field_02_ = 3; const ::std::optional<::hgraph::Str> field_03_ = ::std::nullopt; return ::hgl::demo_hgl::composites_hgl::m_::Line_hgl{field_00_, field_01_, field_02_, field_03_}; }();
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__T_T<::hgl::demo_hgl::composites_hgl::m_::Point_hgl>((line_hgl).end_hgl, ::hgl::demo_hgl::composites_hgl::m_::Point_hgl{1.0, 0.0}));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64((line_hgl).class_hgl, 3, 0.0, 0.0));
    ::hglrt::testing::statement();
    ::hglrt::testing::check((!((line_hgl).note_hgl).has_value()));
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hgl::demo_hgl::composites_hgl::m_::Line_hgl longer_hgl = ::hgl::demo_hgl::composites_hgl::m_::stretched_hgl(line_hgl, 2.0);
    ::hglrt::testing::statement();
    ::hglrt::testing::check((::hglrt::eq__f64_f64_f64_f64(((longer_hgl).end_hgl).x_hgl, 3.0, 0.0, 0.0) && ::hglrt::eq__i64_i64_f64_f64((longer_hgl).class_hgl, 4, 0.0, 0.0)));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__f64_f64_f64_f64(((line_hgl).end_hgl).x_hgl, 1.0, 0.0, 0.0));
    ::hglrt::testing::statement();
    ::hglrt::testing::check((([&]() -> ::hgl::demo_hgl::composites_hgl::m_::Line_hgl { const ::hgl::demo_hgl::composites_hgl::m_::Point_hgl field_04_ = ::hgl::demo_hgl::composites_hgl::m_::origin_hgl(); const ::hgraph::Str field_05_ = ::hgraph::Str{"n"}; const ::hgl::demo_hgl::composites_hgl::m_::Point_hgl field_06_ = ::hgl::demo_hgl::composites_hgl::m_::Point_hgl{1.0, 0.0}; const ::hgraph::Int field_07_ = 3; return ::hgl::demo_hgl::composites_hgl::m_::Line_hgl{field_04_, field_06_, field_07_, field_05_}; }()).note_hgl).has_value());
}

void a_struct_holding_nan_is_not_equal_to_itself_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hgl::demo_hgl::composites_hgl::m_::Point_hgl odd_hgl = ::hgl::demo_hgl::composites_hgl::m_::Point_hgl{::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(0.0, 0.0), 0.0};
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::ne_1_1T_1T_1hgl_d121_::of_1demo_1composites_1_1Point_1hgl(odd_hgl, odd_hgl));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::ne_1_1T_1T_1hgl_d121_::of_1list_1demo_1composites_1_1Point_1_1hgl(::hglrt::list<::hgl::demo_hgl::composites_hgl::m_::Point_hgl>{odd_hgl}, ::hglrt::list<::hgl::demo_hgl::composites_hgl::m_::Point_hgl>{odd_hgl}));
}

void generic_and_abstract_structs_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::check([&] { const ::hgl::demo_hgl::composites_hgl::m_::Box_hgl<::hgraph::Int> argument_00_ = ::hgl::demo_hgl::composites_hgl::m_::Box_hgl<::hgraph::Int>{3, 0}; const ::hgl::demo_hgl::composites_hgl::m_::Box_hgl<::hgraph::Int> argument_01_ = ::hgl::demo_hgl::composites_hgl::m_::Box_hgl<::hgraph::Int>{3, 0}; return ::hglrt::eq__T_T<::hgl::demo_hgl::composites_hgl::m_::Box_hgl<::hgraph::Int>>(argument_00_, argument_01_); }());
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64((::hgl::demo_hgl::composites_hgl::m_::Box_hgl<::hgraph::Str>{::hgraph::Str{"a"}, 0}).count_hgl, 0, 0.0, 0.0));
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hgl::demo_hgl::composites_hgl::m_::Round_hgl round_hgl = ::hgl::demo_hgl::composites_hgl::m_::Round_hgl{1, ::hgraph::Str{"shape"}, 2.0};
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_str_hgl(::hgl::demo_hgl::composites_hgl::m_::named_hgl(round_hgl), ::hgraph::Str{"shape"}));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::demo_hgl::composites_hgl::m_::same_hgl(round_hgl, ::hgl::demo_hgl::composites_hgl::m_::Round_hgl{1, ::hgraph::Str{"shape"}, 2.0}));
    ::hglrt::testing::statement();
    ::hglrt::testing::check((!::hgl::demo_hgl::composites_hgl::m_::same_hgl(round_hgl, ::hgl::demo_hgl::composites_hgl::m_::Round_hgl{2, ::hgraph::Str{"shape"}, 2.0})));
    ::hglrt::testing::statement();
    ::hglrt::testing::check((![&] { const ::hgl::demo_hgl::composites_hgl::m_::Tagged_hgl<::hgraph::Int> argument_02_ = ::hgl::demo_hgl::composites_hgl::m_::Tagged_hgl<::hgraph::Int>{1, ::hgraph::Str{"shape"}, 1}; const ::hgl::demo_hgl::composites_hgl::m_::Tagged_hgl<::hgraph::Float> argument_03_ = ::hgl::demo_hgl::composites_hgl::m_::Tagged_hgl<::hgraph::Float>{1, ::hgraph::Str{"shape"}, 1.0}; return ::hgl::demo_hgl::composites_hgl::m_::same_hgl(argument_02_, argument_03_); }()));
    ::hglrt::testing::statement();
    ::hglrt::testing::check((!::hgl::demo_hgl::composites_hgl::m_::same_hgl(round_hgl, ::hgl::demo_hgl::composites_hgl::m_::Tagged_hgl<::hgraph::Float>{1, ::hgraph::Str{"shape"}, 2.0})));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::composites_hgl::m_::base_id_hgl(::hgl::demo_hgl::composites_hgl::m_::as_base_hgl(round_hgl)), 1, 0.0, 0.0));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::composites_hgl::m_::base_id_hgl(round_hgl), 1, 0.0, 0.0));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_str_hgl((::hglrt::item(::hgl::demo_hgl::composites_hgl::m_::as_shapes_hgl(::hglrt::list<::hgl::demo_hgl::composites_hgl::m_::Round_hgl>{round_hgl}), 0)).name_hgl(), ::hgraph::Str{"shape"}));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1L_1R_1hgl_d112_::of_1list_1i64_1_12_1_1list_1i64_1_1hgl(::hgl::demo_hgl::composites_hgl::m_::held_hgl(::hgl::demo_hgl::composites_hgl::m_::Pair_hgl{::std::array<::hgraph::Int, 2>{1, 2}}), ::hglrt::list<::hgraph::Int>{1, 2}));
}

void arguments_are_evaluated_in_the_order_written_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::check([&] { const ::hgl::demo_hgl::composites_hgl::m_::Point_hgl argument_00_ = ::hgl::demo_hgl::composites_hgl::m_::written_order_hgl(); const ::hgl::demo_hgl::composites_hgl::m_::Point_hgl argument_01_ = ::hgl::demo_hgl::composites_hgl::m_::Point_hgl{2.0, 2.0}; return ::hglrt::eq__T_T<::hgl::demo_hgl::composites_hgl::m_::Point_hgl>(argument_00_, argument_01_); }());
    ::hglrt::testing::statement();
    ::hglrt::testing::check([&] { const ::hgl::demo_hgl::composites_hgl::m_::Point_hgl argument_02_ = ::hgl::demo_hgl::composites_hgl::m_::read_before_hgl(); const ::hgl::demo_hgl::composites_hgl::m_::Point_hgl argument_03_ = ::hgl::demo_hgl::composites_hgl::m_::Point_hgl{1.0, 5.0}; return ::hglrt::eq__T_T<::hgl::demo_hgl::composites_hgl::m_::Point_hgl>(argument_02_, argument_03_); }());
}

void sets_have_no_order_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hglrt::set<::hgraph::Int> made_hgl = ::hglrt::set<::hgraph::Int>{3, 1, 2};
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1set_1i64_1_1hgl(made_hgl, ::hglrt::set<::hgraph::Int>{1, 2, 3}));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::ne_1_1T_1T_1hgl_d121_::of_1set_1i64_1_1hgl(made_hgl, ::hglrt::set<::hgraph::Int>{1, 2}));
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hglrt::set<::hgraph::Str> empty_hgl = ::hglrt::set<::hgraph::Str>{};
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1set_1str_1_1hgl(empty_hgl, ::hglrt::set<::hgraph::Str>{}));
    ::hglrt::testing::statement();
    [[maybe_unused]] ::hgraph::Int one_hgl = 1;
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::composites_hgl::m_::size_hgl(::hglrt::set<::hgraph::Int>{1, 2, one_hgl}), 2, 0.0, 0.0));
    ::hglrt::testing::statement();
    [[maybe_unused]] ::hgraph::Int zero_hgl = 0;
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hglrt::set<::hgl::demo_hgl::composites_hgl::m_::Tag_hgl> tags_hgl = ::hglrt::set<::hgl::demo_hgl::composites_hgl::m_::Tag_hgl>{::hgl::demo_hgl::composites_hgl::m_::Tag_hgl{::hgraph::Str{"a"}, 0}, ::hgl::demo_hgl::composites_hgl::m_::Tag_hgl{::hgraph::Str{"a"}, zero_hgl}};
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1set_1demo_1composites_1_1Tag_1_1hgl(tags_hgl, ::hglrt::set<::hgl::demo_hgl::composites_hgl::m_::Tag_hgl>{::hgl::demo_hgl::composites_hgl::m_::Tag_hgl{::hgraph::Str{"a"}, 0}}));
    ::hglrt::testing::statement();
    ::hglrt::testing::check((::hgl::demo_hgl::composites_hgl::m_::holds_hgl(::hglrt::set<::hgraph::Str>{::hgraph::Str{"a"}, ::hgraph::Str{"b"}}, ::hgraph::Str{"b"}) && (!::hgl::demo_hgl::composites_hgl::m_::holds_hgl(::hglrt::set<::hgraph::Str>{::hgraph::Str{"a"}}, ::hgraph::Str{"b"}))));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::composites_hgl::m_::tag_count_hgl(), 2, 0.0, 0.0));
}

void dictionaries_read_add_and_loop_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hglrt::dict<::hgraph::Str, ::hgraph::Int> book_hgl = ::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"a"}, 1}, {::hgraph::Str{"b"}, 2}});
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(::hglrt::entry_at(book_hgl, ::hgraph::Str{"a"}), 1, 0.0, 0.0));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1dict_1str_1_1i64_1_1hgl(book_hgl, ::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"b"}, 2}, {::hgraph::Str{"a"}, 1}})));
    ::hglrt::testing::statement();
    ::hglrt::testing::check((!(::hglrt::result_or_null(::hglrt::get_dict_result<::hgraph::Str, ::hgraph::Int>(book_hgl, ::hgraph::Str{"c"}))).has_value()));
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::std::optional<::hgraph::Int> found_hgl = ::hglrt::result_or_null(::hglrt::get_dict_result<::hgraph::Str, ::hgraph::Int>(book_hgl, ::hgraph::Str{"b"}));
    ::hglrt::testing::statement();
    ::hglrt::testing::check((found_hgl == 2));
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hglrt::dict<::hgraph::Str, ::std::optional<::hgraph::Int>> maybes_hgl = ::hglrt::dict_of<::hgraph::Str, ::std::optional<::hgraph::Int>>({{::hgraph::Str{"a"}, ::std::nullopt}, {::hgraph::Str{"b"}, 2}});
    ::hglrt::testing::statement();
    ::hglrt::testing::check(((!(::hglrt::entry_at(maybes_hgl, ::hgraph::Str{"a"})).has_value()) && (::hglrt::entry_at(maybes_hgl, ::hgraph::Str{"b"}) == 2)));
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("value.missing_key", [&] {
        [[maybe_unused]] const ::std::optional<::hgraph::Int> absent_hgl = ::hglrt::entry_at(maybes_hgl, ::hgraph::Str{"c"});
    });
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::composites_hgl::m_::total_hgl(book_hgl), 3, 0.0, 0.0));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1dict_1str_1_1i64_1_1hgl(::hgl::demo_hgl::composites_hgl::m_::counted_hgl(::hglrt::list<::hgraph::Str>{::hgraph::Str{"x"}, ::hgraph::Str{"y"}, ::hgraph::Str{"x"}}), ::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"x"}, 2}, {::hgraph::Str{"y"}, 1}})));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1dict_1str_1_1i64_1_1hgl(::hgl::demo_hgl::composites_hgl::m_::bumped_hgl(book_hgl, ::hgraph::Str{"b"}), ::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"a"}, 1}, {::hgraph::Str{"b"}, 3}})));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1dict_1str_1_1i64_1_1hgl(::hgl::demo_hgl::composites_hgl::m_::doubled_all_hgl(::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"a"}, 1}})), ::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"a"}, 2}, {::hgraph::Str{"extra"}, 0}})));
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hgl::demo_hgl::composites_hgl::m_::Book_hgl shelf_hgl = ::hgl::demo_hgl::composites_hgl::m_::Book_hgl{::hgraph::Str{"o"}, ::hglrt::set<::hgraph::Str>{}, ::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"a"}, 5}}), ::std::nullopt, ::hglrt::list<::hgl::demo_hgl::composites_hgl::m_::Point_hgl>{}};
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::composites_hgl::m_::price_of_hgl(shelf_hgl, ::hgraph::Str{"a"}), 5, 0.0, 0.0));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(::hgl::demo_hgl::composites_hgl::m_::first_price_hgl(::hglrt::list<::hgl::demo_hgl::composites_hgl::m_::Book_hgl>{shelf_hgl}), 5, 0.0, 0.0));
    ::hglrt::testing::statement();
    ::hglrt::testing::check([&] { const ::hglrt::dict<::hgraph::Str, ::hgl::demo_hgl::composites_hgl::m_::Point_hgl> argument_00_ = ::hgl::demo_hgl::composites_hgl::m_::moved_in_hgl(::hglrt::dict_of<::hgraph::Str, ::hgl::demo_hgl::composites_hgl::m_::Point_hgl>({{::hgraph::Str{"a"}, ::hgl::demo_hgl::composites_hgl::m_::Point_hgl{1.0, 0.0}}})); const ::hglrt::dict<::hgraph::Str, ::hgl::demo_hgl::composites_hgl::m_::Point_hgl> argument_01_ = ::hglrt::dict_of<::hgraph::Str, ::hgl::demo_hgl::composites_hgl::m_::Point_hgl>({{::hgraph::Str{"a"}, ::hgl::demo_hgl::composites_hgl::m_::Point_hgl{9.0, 0.0}}}); return ::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1dict_1str_1_1demo_1composites_1_1Point_1_1hgl(argument_00_, argument_01_); }());
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hglrt::dict<::hgraph::Str, ::hgraph::Float> odd_hgl = ::hglrt::dict_of<::hgraph::Str, ::hgraph::Float>({{::hgraph::Str{"n"}, ::hglrt::div__f64_f64<::hglrt::ZeroPolicy::ieee>(0.0, 0.0)}});
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::ne_1_1T_1T_1hgl_d121_::of_1dict_1str_1_1f64_1_1hgl(odd_hgl, odd_hgl));
}

void a_missing_key_fails_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hglrt::dict<::hgraph::Str, ::hgraph::Int> book_hgl = ::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"a"}, 1}});
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("value.missing_key", [&] {
        [[maybe_unused]] const ::hgraph::Int none_hgl = ::hglrt::entry_at(book_hgl, ::hgraph::Str{"b"});
    });
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("value.missing_key", [&] {
        [[maybe_unused]] const ::hglrt::dict<::hgraph::Str, ::hgraph::Int> more_hgl = ::hgl::demo_hgl::composites_hgl::m_::bumped_hgl(book_hgl, ::hgraph::Str{"b"});
    });
}

void a_failing_value_adds_no_key_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] ::hglrt::dict<::hgraph::Str, ::hgraph::Int> book_hgl = ::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"a"}, 1}});
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("value.index_out_of_range", [&] {
        ::hglrt::entry(book_hgl, ::hgraph::Str{"b"}) = ::hgl::demo_hgl::composites_hgl::m_::failing_hgl();
    });
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1dict_1str_1_1i64_1_1hgl(book_hgl, ::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"a"}, 1}})));
    ::hglrt::testing::statement();
    [[maybe_unused]] ::hglrt::list<::hglrt::dict<::hgraph::Str, ::hgraph::Int>> rows_hgl = ::hglrt::list<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"a"}, 1}})};
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("value.index_out_of_range", [&] {
        ::hglrt::entry(::hglrt::item(rows_hgl, 0), ::hgraph::Str{"b"}) = [&]() -> ::hgraph::Int {
    [[maybe_unused]] const ::hgraph::Int none_hgl = 0;
    return ::hgl::demo_hgl::composites_hgl::m_::failing_hgl();
}();
    });
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1list_1dict_1str_1_1i64_1_1_1hgl(rows_hgl, ::hglrt::list<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"a"}, 1}})}));
}

void a_dictionarys_place_comes_after_its_key_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] ::hglrt::list<::hglrt::dict<::hgraph::Str, ::hgraph::Int>> rows_hgl = ::hglrt::list<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"a"}, 1}})};
    ::hglrt::testing::statement();
    [[maybe_unused]] ::hgraph::Int seen_hgl = 0;
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("value.index_out_of_range", [&] {
        const ::hgraph::Str key_00_ = [&]() -> ::hgraph::Str {
            seen_hgl = 1;
            return ::hgraph::Str{"b"};
        }();
        ::hglrt::entry(::hglrt::item(rows_hgl, 5), key_00_) = 1;
    });
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(seen_hgl, 1, 0.0, 0.0));
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hglrt::dict<::hgraph::Str, ::hgraph::Str> names_hgl = ::hglrt::dict_of<::hgraph::Str, ::hgraph::Str>({{::hgraph::Str{"a"}, ::hgraph::Str{"b"}}});
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("value.missing_key", [&] {
        const ::hgraph::Str key_01_ = ::hglrt::entry_at(names_hgl, ::hgraph::Str{"missing"});
        ::hglrt::entry(::hglrt::item(rows_hgl, 5), key_01_) = 1;
    });
    ::hglrt::testing::statement();
    const ::hgraph::Str key_02_ = ::hglrt::entry_at(names_hgl, ::hgraph::Str{"a"});
    ::hglrt::entry(::hglrt::item(rows_hgl, 0), key_02_) = 2;
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1list_1dict_1str_1_1i64_1_1_1hgl(rows_hgl, ::hglrt::list<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>{::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"a"}, 1}, {::hgraph::Str{"b"}, 2}})}));
    ::hglrt::testing::statement();
    [[maybe_unused]] ::hglrt::dict<::hgraph::Str, ::hglrt::list<::hgraph::Int>> shelves_hgl = ::hglrt::dict<::hgraph::Str, ::hglrt::list<::hgraph::Int>>{};
    ::hglrt::testing::statement();
    ::hglrt::item(::hglrt::entry_at(shelves_hgl, ::hgraph::Str{"q"}), 0) = [&]() -> ::hgraph::Int {
    ::hglrt::entry(shelves_hgl, ::hgraph::Str{"q"}) = ::hglrt::list<::hgraph::Int>{1, 2};
    return 5;
}();
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1dict_1str_1_1list_1i64_1_1_1hgl(shelves_hgl, ::hglrt::dict_of<::hgraph::Str, ::hglrt::list<::hgraph::Int>>({{::hgraph::Str{"q"}, ::hglrt::list<::hgraph::Int>{5, 2}}})));
}

void an_entry_is_read_after_the_right_operand_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] ::hglrt::dict<::hgraph::Str, ::hgraph::Int> book_hgl = ::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"a"}, 1}});
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hgraph::Int zero_hgl = 0;
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("numeric.division_by_zero", [&] {
        ::hglrt::entry_at(book_hgl, ::hgraph::Str{"b"}) = [&] { const ::hgraph::Int argument_01_ = ::hglrt::floordiv__i64_i64<::hglrt::ZeroPolicy::fail>(10, zero_hgl); const ::hgraph::Int& argument_00_ = ::hglrt::entry_at(book_hgl, ::hgraph::Str{"b"}); return ::hglrt::add__i64_i64(argument_00_, argument_01_); }();
    });
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("value.missing_key", [&] {
        ::hglrt::entry_at(book_hgl, ::hgraph::Str{"b"}) = [&] { const ::hgraph::Int argument_03_ = ::hglrt::floordiv__i64_i64<::hglrt::ZeroPolicy::fail>(10, 1); const ::hgraph::Int& argument_02_ = ::hglrt::entry_at(book_hgl, ::hgraph::Str{"b"}); return ::hglrt::add__i64_i64(argument_02_, argument_03_); }();
    });
    ::hglrt::testing::statement();
    ::hglrt::entry_at(book_hgl, ::hgraph::Str{"b"}) = [&] { const ::hgraph::Int argument_05_ = [&]() -> ::hgraph::Int {
    ::hglrt::entry(book_hgl, ::hgraph::Str{"b"}) = 3;
    return 4;
}(); const ::hgraph::Int& argument_04_ = ::hglrt::entry_at(book_hgl, ::hgraph::Str{"b"}); return ::hglrt::add__i64_i64(argument_04_, argument_05_); }();
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1dict_1str_1_1i64_1_1hgl(book_hgl, ::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"a"}, 1}, {::hgraph::Str{"b"}, 7}})));
}

void deltas_are_values_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1set_1str_1_1hgl(::hgl::demo_hgl::composites_hgl::m_::arrived_hgl(::hgl::demo_hgl::composites_hgl::m_::joined_hgl(::hgraph::Str{"a"})), ::hglrt::set<::hgraph::Str>{::hgraph::Str{"a"}}));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1set_1str_1_1hgl((::hgl::demo_hgl::composites_hgl::m_::joined_hgl(::hgraph::Str{"a"})).removed, ::hglrt::set<::hgraph::Str>{}));
    ::hglrt::testing::statement();
    ::hglrt::testing::check((!((::hgl::demo_hgl::composites_hgl::m_::cleared_hgl()).value).has_value()));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(((::hgl::demo_hgl::composites_hgl::m_::seven_hgl()).value == 7));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1dict_1str_1_1i64_1_1hgl((::hgl::demo_hgl::composites_hgl::m_::booked_hgl()).updated, ::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{::hgraph::Str{"a"}, 1}})));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1set_1str_1_1hgl((::hgl::demo_hgl::composites_hgl::m_::booked_hgl()).removed, ::hglrt::set<::hgraph::Str>{::hgraph::Str{"b"}}));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1dict_1i64_1_1i64_1_1hgl(::hglrt::updated_of(::hgl::demo_hgl::composites_hgl::m_::listed_hgl()), ::hglrt::dict_of<::hgraph::Int, ::hgraph::Int>({{0, 4}})));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1set_1i64_1_1hgl(::hglrt::removed_of(::hgl::demo_hgl::composites_hgl::m_::listed_hgl()), ::hglrt::set<::hgraph::Int>{1}));
    ::hglrt::testing::statement();
    ::hglrt::testing::check((!((::hgl::demo_hgl::composites_hgl::m_::listed_hgl()).size_modified).has_value()));
    ::hglrt::testing::statement();
    ::hglrt::testing::check((::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1set_1i64_1_1hgl(::hglrt::removed_of(::hgl::demo_hgl::composites_hgl::m_::listed_in_order_hgl()), ::hglrt::set<::hgraph::Int>{0}) && ::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1dict_1i64_1_1i64_1_1hgl(::hglrt::updated_of(::hgl::demo_hgl::composites_hgl::m_::listed_in_order_hgl()), ::hglrt::dict_of<::hgraph::Int, ::hgraph::Int>({{2, 9}}))));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(((::hgl::demo_hgl::composites_hgl::m_::nudged_hgl()).x_hgl == 1.0));
    ::hglrt::testing::statement();
    ::hglrt::testing::check((!((::hgl::demo_hgl::composites_hgl::m_::nudged_hgl()).y_hgl).has_value()));
    ::hglrt::testing::statement();
    ::hglrt::testing::check([&] { const ::hglrt::tuple_delta<::std::tuple<::hgraph::Float, ::hgraph::Int>, ::hgraph::Float, ::hgraph::Int> argument_00_ = ::hgl::demo_hgl::composites_hgl::m_::pair_change_hgl(); const ::hglrt::tuple_delta<::std::tuple<::hgraph::Float, ::hgraph::Int>, ::hgraph::Float, ::hgraph::Int> argument_01_ = ::hglrt::tuple_delta_of<::hglrt::tuple_delta<::std::tuple<::hgraph::Float, ::hgraph::Int>, ::hgraph::Float, ::hgraph::Int>>(::std::tuple<::std::optional<::hgraph::Float>, ::std::optional<::hgraph::Int>>{1.0, ::std::nullopt}, ::hglrt::set<::hgraph::Int>{}); return ::hglrt::eq__T_T<::hglrt::tuple_delta<::std::tuple<::hgraph::Float, ::hgraph::Int>, ::hgraph::Float, ::hgraph::Int>>(argument_00_, argument_01_); }());
}

void enums_zones_and_nullables_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__T_T<::hgl::demo_hgl::composites_hgl::m_::Side_hgl>(::hgl::demo_hgl::composites_hgl::m_::side_of_hgl(5), ::hgl::demo_hgl::composites_hgl::m_::Side_hgl::sell_hgl));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__T_T<::hgl::demo_hgl::composites_hgl::m_::Side_hgl>(::hgl::demo_hgl::composites_hgl::m_::side_named_hgl(::hgraph::Str{"buy"}), ::hgl::demo_hgl::composites_hgl::m_::Side_hgl::buy_hgl));
    ::hglrt::testing::statement();
    ::hglrt::testing::check([&] { const ::hgraph::ZoneId argument_00_ = ::hgl::demo_hgl::composites_hgl::m_::london_hgl(); const ::hgraph::ZoneId argument_01_ = ::hglrt::zone_literal("Europe/London"); return ::hglrt::eq__T_T<::hgraph::ZoneId>(argument_00_, argument_01_); }());
    ::hglrt::testing::statement();
    ::hglrt::testing::check([&] { const ::hgraph::ZonedTime argument_02_ = ::hgl::demo_hgl::composites_hgl::m_::opening_hgl(); const ::hgraph::ZonedTime argument_03_ = ::hglrt::zoned_time_literal(::hgraph::time_of_day(9, 30, 0, 0), "Europe/London"); return ::hglrt::eq__T_T<::hgraph::ZonedTime>(argument_02_, argument_03_); }());
    ::hglrt::testing::statement();
    ::hglrt::testing::check([&] { const ::hgraph::ZonedTime argument_04_ = ::hgl::demo_hgl::composites_hgl::m_::opening_hgl(); const ::hgraph::ZonedTime argument_05_ = ::hglrt::zoned_time_literal(::hgraph::time_of_day(9, 30, 0, 0), "UTC"); return ::hgl::core_hgl::m_::c_::i_::ne_1_1T_1T_1hgl_d121_::of_zoned_time_hgl(argument_04_, argument_05_); }());
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::demo_hgl::composites_hgl::m_::is_one_hgl(1));
    ::hglrt::testing::statement();
    [[maybe_unused]] ::hgl::demo_hgl::composites_hgl::m_::Noted_hgl noted_hgl = ::hgl::demo_hgl::composites_hgl::m_::Memo_hgl{::hgraph::Str{"a"}};
    ::hglrt::testing::statement();
    ::hglrt::testing::check([&] { const ::hgraph::Str left_06_ = [&]() -> ::hgraph::Str {
    noted_hgl = ::hgl::demo_hgl::composites_hgl::m_::Memo_hgl{::hgraph::Str{"b"}};
    return ::hgraph::Str{"b"};
}(); const ::std::optional<::hgraph::Str> right_07_ = (noted_hgl).note_hgl(); return left_06_ == right_07_; }());
    ::hglrt::testing::statement();
    ::hglrt::testing::check((!::hgl::demo_hgl::composites_hgl::m_::is_one_hgl(2)));
    ::hglrt::testing::statement();
    ::hglrt::testing::check((!::hgl::demo_hgl::composites_hgl::m_::is_one_hgl(::std::nullopt)));
}

void bits_are_held_as_they_were_read_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] ::hglrt::list<::hgraph::Bool> on_hgl = ::hglrt::list<::hgraph::Bool>{true, false};
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hgl::demo_hgl::composites_hgl::m_::Flags_hgl made_hgl = [&]() -> ::hgl::demo_hgl::composites_hgl::m_::Flags_hgl { const ::hgraph::Bool field_00_ = ::hglrt::item(on_hgl, 1); const ::hglrt::list<::hgraph::Bool> field_01_ = [&]() -> ::hglrt::list<::hgraph::Bool> {
    ::hglrt::item(on_hgl, 1) = true;
    return on_hgl;
}(); return ::hgl::demo_hgl::composites_hgl::m_::Flags_hgl{field_01_, field_00_}; }();
    ::hglrt::testing::statement();
    ::hglrt::testing::check(((!(made_hgl).first_hgl) && ::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1list_1bool_1_1hgl((made_hgl).on_hgl, ::hglrt::list<::hgraph::Bool>{true, true})));
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hglrt::set<::hgraph::Bool> members_hgl = ::hglrt::set<::hgraph::Bool>{true, false, ::hglrt::item(on_hgl, 0)};
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1set_1bool_1_1hgl(members_hgl, ::hglrt::set<::hgraph::Bool>{false, true}));
}

void a_var_place_is_taken_where_the_call_is_made_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hgl::core_hgl::m_::c_::i_::eq_1_1T_1T_1hgl_d111_::of_1list_1i64_1_1hgl(::hgl::demo_hgl::composites_hgl::m_::bump_after_growth_hgl(), ::hglrt::list<::hgraph::Int>{1, 30}));
    ::hglrt::testing::statement();
    [[maybe_unused]] ::hglrt::list<::hglrt::list<::hgraph::Int>> rows_hgl = ::hglrt::list<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{1}};
    ::hglrt::testing::statement();
    [[maybe_unused]] ::hgraph::Int seen_hgl = 0;
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("value.index_out_of_range", [&] {
        [&] { const ::hgraph::Int index_00_ = 5; const ::hgraph::Int index_01_ = [&]() -> ::hgraph::Int {
    seen_hgl = 1;
    return 0;
}(); const ::hgraph::Int argument_03_ = 1; auto& argument_02_ = ::hglrt::item(::hglrt::item(rows_hgl, index_00_), index_01_); return ::hgl::demo_hgl::composites_hgl::m_::bump_hgl(argument_02_, argument_03_); }();
    });
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(seen_hgl, 1, 0.0, 0.0));
}

void a_nullable_delta_is_no_nullable_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hglrt::dict<::hgraph::Str, ::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>> book_hgl = ::hglrt::dict_of<::hgraph::Str, ::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>>({{::hgraph::Str{"a"}, ::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>{}}});
    ::hglrt::testing::statement();
    ::hglrt::testing::check((::hglrt::result_or_null(::hglrt::get_dict_result<::hgraph::Str, ::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>>(book_hgl, ::hgraph::Str{"a"}))).has_value());
    ::hglrt::testing::statement();
    ::hglrt::testing::check([&] { const ::std::optional<::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>> left_00_ = ::hgl::demo_hgl::composites_hgl::m_::look_hgl(book_hgl, ::hgraph::Str{"a"}); const ::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int> right_01_ = ::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>{}; return left_00_ == right_01_; }());
    ::hglrt::testing::statement();
    ::hglrt::testing::check((!(::hgl::demo_hgl::composites_hgl::m_::look_hgl(book_hgl, ::hgraph::Str{"missing"})).has_value()));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(((::hgl::demo_hgl::composites_hgl::m_::published_null_hgl()).level_hgl).has_value());
    ::hglrt::testing::statement();
    ::hglrt::testing::check((!((::hgl::demo_hgl::composites_hgl::m_::unchanged_hgl()).level_hgl).has_value()));
    ::hglrt::testing::statement();
    ::hglrt::testing::check([&] { const ::std::optional<::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>> left_02_ = (::hgl::demo_hgl::composites_hgl::m_::published_null_hgl()).level_hgl; const ::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int> right_03_ = ::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>{}; return left_02_ == right_03_; }());
    ::hglrt::testing::statement();
    ::hglrt::testing::check([&] { const ::std::optional<::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>> left_04_ = (::hgl::demo_hgl::composites_hgl::m_::unchanged_hgl()).level_hgl; const ::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int> right_05_ = ::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>{}; return left_04_ != right_05_; }());
    ::hglrt::testing::statement();
    ::hglrt::testing::check([&] { const ::std::optional<::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>> left_06_ = (::hgl::demo_hgl::composites_hgl::m_::d_::Reading_hgl{::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>{2}, {}}).level_hgl; const ::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int> right_07_ = ::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>{2}; return left_06_ == right_07_; }());
    ::hglrt::testing::statement();
    [[maybe_unused]] ::hgraph::Int reads_hgl = 0;
    ::hglrt::testing::statement();
    ::hglrt::testing::check([&] { const ::std::optional<::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>> left_08_ = [&]() -> ::std::optional<::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>> {
    reads_hgl = ::hglrt::add__i64_i64(reads_hgl, 1);
    return (::hgl::demo_hgl::composites_hgl::m_::published_null_hgl()).level_hgl;
}(); const ::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int> right_09_ = ::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>{}; return left_08_ == right_09_; }());
    ::hglrt::testing::statement();
    ::hglrt::testing::check([&] { const ::std::optional<::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>> left_010_ = (::hgl::demo_hgl::composites_hgl::m_::unchanged_hgl()).level_hgl; const ::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int> right_011_ = [&]() -> ::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int> {
    reads_hgl = ::hglrt::add__i64_i64(reads_hgl, 1);
    return ::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>{};
}(); return left_010_ != right_011_; }());
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(reads_hgl, 2, 0.0, 0.0));
}

void an_empty_default_of_an_optional_collection_is_the_collection_hgl()
{
    ::hglrt::testing::statement();
    ::hglrt::testing::check(((((::hgl::demo_hgl::composites_hgl::m_::Stocked_hgl{::hglrt::list<::hgraph::Int>{}, ::hglrt::set<::hgraph::Str>{}, ::hglrt::dict<::hgraph::Str, ::hgraph::Int>{}, ::hglrt::list<::hgraph::Int>{}}).items_hgl).has_value() && ((::hgl::demo_hgl::composites_hgl::m_::Stocked_hgl{::hglrt::list<::hgraph::Int>{}, ::hglrt::set<::hgraph::Str>{}, ::hglrt::dict<::hgraph::Str, ::hgraph::Int>{}, ::hglrt::list<::hgraph::Int>{}}).tags_hgl).has_value()) && ((::hgl::demo_hgl::composites_hgl::m_::Stocked_hgl{::hglrt::list<::hgraph::Int>{}, ::hglrt::set<::hgraph::Str>{}, ::hglrt::dict<::hgraph::Str, ::hgraph::Int>{}, ::hglrt::list<::hgraph::Int>{}}).book_hgl).has_value()));
    ::hglrt::testing::statement();
    ::hglrt::testing::check(((::hgl::demo_hgl::composites_hgl::m_::Stocked_hgl{::hglrt::list<::hgraph::Int>{}, ::hglrt::set<::hgraph::Str>{}, ::hglrt::dict<::hgraph::Str, ::hgraph::Int>{}, ::hglrt::list<::hgraph::Int>{}}).kept_hgl).has_value());
    ::hglrt::testing::statement();
    ::hglrt::testing::check(((::hgl::demo_hgl::composites_hgl::m_::Shelf_hgl<::hgraph::Int>{::hglrt::list<::hgraph::Int>{}}).items_hgl).has_value());
    ::hglrt::testing::statement();
    ::hglrt::testing::check(((::hgl::demo_hgl::composites_hgl::m_::Filled_hgl{::hglrt::list<::hgraph::Int>{}}).held_hgl).has_value());
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64((::hgl::demo_hgl::composites_hgl::m_::std_hgl{2}).x_hgl, 2, 0.0, 0.0));
}

}  // namespace hgl::demo_hgl::composites_hgl::m_::t_

// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>
#include "type-demo-composites.h"

namespace hgl::demo_hgl::composites_hgl::m_
{

// held(holder: Holder<list<i64, 2>>) -> list<i64, 2> (`const fn`), module demo.composites, line 91
::std::array<::hgraph::Int, 2> held_hgl(const ::hgl::demo_hgl::composites_hgl::m_::Holder_hgl<::std::array<::hgraph::Int, 2>>& holder_hgl);

// look(book: dict<str, delta<i64?>>, key: str) -> delta<i64?>? (`const fn`), module demo.composites, line 127
::std::optional<::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>> look_hgl(const ::hglrt::dict<::hgraph::Str, ::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>>& book_hgl, const ::hgraph::Str& key_hgl);

// published_null() -> delta<Reading> (`const fn`), module demo.composites, line 129
::hgl::demo_hgl::composites_hgl::m_::d_::Reading_hgl published_null_hgl();

// unchanged() -> delta<Reading> (`const fn`), module demo.composites, line 131
::hgl::demo_hgl::composites_hgl::m_::d_::Reading_hgl unchanged_hgl();

namespace c_
{
// add_(lhs: Point, rhs: Point) -> Point (candidate `impl const fn`), module demo.composites, line 134
::hgl::demo_hgl::composites_hgl::m_::Point_hgl add_1_1Point_1Point_1hgl_d29_(::hgl::demo_hgl::composites_hgl::m_::Point_hgl lhs_hgl, ::hgl::demo_hgl::composites_hgl::m_::Point_hgl rhs_hgl);
}  // namespace c_

// origin() -> Point (`const fn`), module demo.composites, line 136
::hgl::demo_hgl::composites_hgl::m_::Point_hgl origin_hgl();

// moved(point: Point, by: f64) -> Point (`const fn`), module demo.composites, line 139
::hgl::demo_hgl::composites_hgl::m_::Point_hgl moved_hgl(::hgl::demo_hgl::composites_hgl::m_::Point_hgl point_hgl, ::hgraph::Float by_hgl);

// stretched(line: Line, by: f64) -> Line (`const fn`), module demo.composites, line 146
::hgl::demo_hgl::composites_hgl::m_::Line_hgl stretched_hgl(const ::hgl::demo_hgl::composites_hgl::m_::Line_hgl& line_hgl, ::hgraph::Float by_hgl);

// points() -> list<Point> (`const fn`), module demo.composites, line 153
::hglrt::list<::hgl::demo_hgl::composites_hgl::m_::Point_hgl> points_hgl();

// first_x() -> f64 (`const fn`), module demo.composites, line 156
::hgraph::Float first_x_hgl();

// named(shape: Shape) -> str (`const fn`), module demo.composites, line 158
::hgraph::Str named_hgl(const ::hgl::demo_hgl::composites_hgl::m_::Shape_hgl& shape_hgl);

// same(lhs: Shape, rhs: Shape) -> bool (`const fn`), module demo.composites, line 160
::hgraph::Bool same_hgl(const ::hgl::demo_hgl::composites_hgl::m_::Shape_hgl& lhs_hgl, const ::hgl::demo_hgl::composites_hgl::m_::Shape_hgl& rhs_hgl);

// as_base(shape: Shape) -> Base (`const fn`), module demo.composites, line 162
::hgl::demo_hgl::composites_hgl::m_::Base_hgl as_base_hgl(const ::hgl::demo_hgl::composites_hgl::m_::Shape_hgl& shape_hgl);

// base_id(base: Base) -> i64 (`const fn`), module demo.composites, line 164
::hgraph::Int base_id_hgl(const ::hgl::demo_hgl::composites_hgl::m_::Base_hgl& base_hgl);

// written_order() -> Point (`const fn`), module demo.composites, line 168
::hgl::demo_hgl::composites_hgl::m_::Point_hgl written_order_hgl();

// read_before() -> Point (`const fn`), module demo.composites, line 176
::hgl::demo_hgl::composites_hgl::m_::Point_hgl read_before_hgl();

// counted(words: list<str>) -> dict<str, i64> (`const fn`), module demo.composites, line 186
::hglrt::dict<::hgraph::Str, ::hgraph::Int> counted_hgl(const ::hglrt::list<::hgraph::Str>& words_hgl);

// bumped(book: dict<str, i64>, key: str) -> dict<str, i64> (`const fn`), module demo.composites, line 198
::hglrt::dict<::hgraph::Str, ::hgraph::Int> bumped_hgl(const ::hglrt::dict<::hgraph::Str, ::hgraph::Int>& book_hgl, const ::hgraph::Str& key_hgl);

// total(book: dict<str, i64>) -> i64 (`const fn`), module demo.composites, line 205
::hgraph::Int total_hgl(const ::hglrt::dict<::hgraph::Str, ::hgraph::Int>& book_hgl);

// size(members: set<i64>) -> i64 (`const fn`), module demo.composites, line 213
::hgraph::Int size_hgl(const ::hglrt::set<::hgraph::Int>& members_hgl);

// holds(members: set<str>, wanted: str) -> bool (`const fn`), module demo.composites, line 221
::hgraph::Bool holds_hgl(const ::hglrt::set<::hgraph::Str>& members_hgl, const ::hgraph::Str& wanted_hgl);

// tags() -> set<str> (`const fn`), module demo.composites, line 231
::hglrt::set<::hgraph::Str> tags_hgl();

// tag_count() -> i64 (`const fn`), module demo.composites, line 233
::hgraph::Int tag_count_hgl();

// doubled_all(book: dict<str, i64>) -> dict<str, i64> (`const fn`), module demo.composites, line 243
::hglrt::dict<::hgraph::Str, ::hgraph::Int> doubled_all_hgl(const ::hglrt::dict<::hgraph::Str, ::hgraph::Int>& book_hgl);

// price_of(book: Book, key: str) -> i64 (`const fn`), module demo.composites, line 253
::hgraph::Int price_of_hgl(const ::hgl::demo_hgl::composites_hgl::m_::Book_hgl& book_hgl, const ::hgraph::Str& key_hgl);

// first_price(books: list<Book>) -> i64 (`const fn`), module demo.composites, line 255
::hgraph::Int first_price_hgl(const ::hglrt::list<::hgl::demo_hgl::composites_hgl::m_::Book_hgl>& books_hgl);

// moved_in(book: dict<str, Point>) -> dict<str, Point> (`const fn`), module demo.composites, line 258
::hglrt::dict<::hgraph::Str, ::hgl::demo_hgl::composites_hgl::m_::Point_hgl> moved_in_hgl(const ::hglrt::dict<::hgraph::Str, ::hgl::demo_hgl::composites_hgl::m_::Point_hgl>& book_hgl);

// arrived(change: delta<set<str>>) -> set<str> (`const fn`), module demo.composites, line 265
::hglrt::set<::hgraph::Str> arrived_hgl(const ::hglrt::set_delta<::hgraph::Str>& change_hgl);

// joined(name: str) -> delta<set<str>> (`const fn`), module demo.composites, line 267
::hglrt::set_delta<::hgraph::Str> joined_hgl(const ::hgraph::Str& name_hgl);

// cleared() -> delta<f64?> (`const fn`), module demo.composites, line 269
::hglrt::nullable_delta<::hgraph::Float, ::hgraph::Float> cleared_hgl();

// seven() -> delta<i64?> (`const fn`), module demo.composites, line 271
::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int> seven_hgl();

// booked() -> delta<dict<str, i64>> (`const fn`), module demo.composites, line 273
::hglrt::dict_delta<::hgraph::Str, ::hgraph::Int> booked_hgl();

// listed() -> delta<list<i64>> (`const fn`), module demo.composites, line 275
::hglrt::list_delta<::hglrt::list<::hgraph::Int>> listed_hgl();

// nudged() -> delta<Point> (`const fn`), module demo.composites, line 277
::hgl::demo_hgl::composites_hgl::m_::d_::Point_hgl nudged_hgl();

// listed_in_order() -> delta<list<i64>> (`const fn`), module demo.composites, line 281
::hglrt::list_delta<::hglrt::list<::hgraph::Int>> listed_in_order_hgl();

// pair_change() -> delta<tuple<f64, i64>> (`const fn`), module demo.composites, line 289
::hglrt::tuple_delta<::std::tuple<::hgraph::Float, ::hgraph::Int>, ::hgraph::Float, ::hgraph::Int> pair_change_hgl();

// side_of(number: i64) -> Side (`const fn`), module demo.composites, line 292
::hgl::demo_hgl::composites_hgl::m_::Side_hgl side_of_hgl(::hgraph::Int number_hgl);

// side_named(name: str) -> Side (`const fn`), module demo.composites, line 294
::hgl::demo_hgl::composites_hgl::m_::Side_hgl side_named_hgl(const ::hgraph::Str& name_hgl);

// london() -> timezone (`const fn`), module demo.composites, line 297
::hgraph::ZoneId london_hgl();

// opening() -> zoned_time (`const fn`), module demo.composites, line 299
::hgraph::ZonedTime opening_hgl();

// is_one(value: i64?) -> bool (`const fn`), module demo.composites, line 302
::hgraph::Bool is_one_hgl(::std::optional<::hgraph::Int> value_hgl);

// bump(count: i64, by: i64) (`const fn`), module demo.composites, line 306
void bump_hgl(::hgraph::Int& count_hgl, ::hgraph::Int by_hgl);

// bump_after_growth() -> list<i64> (`const fn`), module demo.composites, line 310
::hglrt::list<::hgraph::Int> bump_after_growth_hgl();

// as_shapes(rounds: list<Round>) -> list<Shape> (`const fn`), module demo.composites, line 320
::hglrt::list<::hgl::demo_hgl::composites_hgl::m_::Shape_hgl> as_shapes_hgl(const ::hglrt::list<::hgl::demo_hgl::composites_hgl::m_::Round_hgl>& rounds_hgl);

// failing() -> i64 (`const fn`), module demo.composites, line 421
::hgraph::Int failing_hgl();

}  // namespace hgl::demo_hgl::composites_hgl::m_

// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>
#include "type-demo-composites.h"

// Names this file writes, which no macro of a header above takes.
#undef Base
#undef Book
#undef Holder
#undef Line
#undef Point
#undef Reading
#undef Round
#undef Shape
#undef Side
#undef arrived
#undef as_base
#undef as_shapes
#undef base
#undef base_id
#undef book
#undef booked
#undef books
#undef bump
#undef bump_after_growth
#undef bumped
#undef by
#undef change
#undef cleared
#undef composites
#undef count
#undef counted
#undef demo
#undef doubled_all
#undef failing
#undef first_price
#undef first_x
#undef held
#undef holder
#undef holds
#undef is_one
#undef joined
#undef key
#undef lhs
#undef line
#undef listed
#undef listed_in_order
#undef london
#undef look
#undef members
#undef moved
#undef moved_in
#undef name
#undef named
#undef nudged
#undef number
#undef opening
#undef origin
#undef pair_change
#undef point
#undef points
#undef price_of
#undef published_null
#undef read_before
#undef rhs
#undef rounds
#undef same
#undef seven
#undef shape
#undef side_named
#undef side_of
#undef size
#undef std
#undef stretched
#undef tag_count
#undef tags
#undef total
#undef unchanged
#undef value
#undef wanted
#undef words
#undef written_order

namespace hgl::demo::composites::m_
{

// held(holder: Holder<list<i64, 2>>) -> list<i64, 2> (`const fn`), module demo.composites, line 91
::std::array<::hgraph::Int, 2> held(const ::hgl::demo::composites::m_::Holder<::std::array<::hgraph::Int, 2>>& holder);

// look(book: dict<str, delta<i64?>>, key: str) -> delta<i64?>? (`const fn`), module demo.composites, line 127
::std::optional<::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>> look(const ::hglrt::dict<::hgraph::Str, ::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int>>& book, const ::hgraph::Str& key);

// published_null() -> delta<Reading> (`const fn`), module demo.composites, line 129
::hgl::demo::composites::m_::d_::Reading published_null();

// unchanged() -> delta<Reading> (`const fn`), module demo.composites, line 131
::hgl::demo::composites::m_::d_::Reading unchanged();

namespace c_
{
// add_(lhs: Point, rhs: Point) -> Point (candidate `impl const fn`), module demo.composites, line 134
::hgl::demo::composites::m_::Point add_1_1Point_1Point_d29_(::hgl::demo::composites::m_::Point lhs, ::hgl::demo::composites::m_::Point rhs);
}  // namespace c_

// origin() -> Point (`const fn`), module demo.composites, line 136
::hgl::demo::composites::m_::Point origin();

// moved(point: Point, by: f64) -> Point (`const fn`), module demo.composites, line 139
::hgl::demo::composites::m_::Point moved(::hgl::demo::composites::m_::Point point, ::hgraph::Float by);

// stretched(line: Line, by: f64) -> Line (`const fn`), module demo.composites, line 146
::hgl::demo::composites::m_::Line stretched(const ::hgl::demo::composites::m_::Line& line, ::hgraph::Float by);

// points() -> list<Point> (`const fn`), module demo.composites, line 153
::hglrt::list<::hgl::demo::composites::m_::Point> points();

// first_x() -> f64 (`const fn`), module demo.composites, line 156
::hgraph::Float first_x();

// named(shape: Shape) -> str (`const fn`), module demo.composites, line 158
::hgraph::Str named(const ::hgl::demo::composites::m_::Shape& shape);

// same(lhs: Shape, rhs: Shape) -> bool (`const fn`), module demo.composites, line 160
::hgraph::Bool same(const ::hgl::demo::composites::m_::Shape& lhs, const ::hgl::demo::composites::m_::Shape& rhs);

// as_base(shape: Shape) -> Base (`const fn`), module demo.composites, line 162
::hgl::demo::composites::m_::Base as_base(const ::hgl::demo::composites::m_::Shape& shape);

// base_id(base: Base) -> i64 (`const fn`), module demo.composites, line 164
::hgraph::Int base_id(const ::hgl::demo::composites::m_::Base& base);

// written_order() -> Point (`const fn`), module demo.composites, line 168
::hgl::demo::composites::m_::Point written_order();

// read_before() -> Point (`const fn`), module demo.composites, line 176
::hgl::demo::composites::m_::Point read_before();

// counted(words: list<str>) -> dict<str, i64> (`const fn`), module demo.composites, line 186
::hglrt::dict<::hgraph::Str, ::hgraph::Int> counted(const ::hglrt::list<::hgraph::Str>& words);

// bumped(book: dict<str, i64>, key: str) -> dict<str, i64> (`const fn`), module demo.composites, line 198
::hglrt::dict<::hgraph::Str, ::hgraph::Int> bumped(const ::hglrt::dict<::hgraph::Str, ::hgraph::Int>& book, const ::hgraph::Str& key);

// total(book: dict<str, i64>) -> i64 (`const fn`), module demo.composites, line 205
::hgraph::Int total(const ::hglrt::dict<::hgraph::Str, ::hgraph::Int>& book);

// size(members: set<i64>) -> i64 (`const fn`), module demo.composites, line 213
::hgraph::Int size(const ::hglrt::set<::hgraph::Int>& members);

// holds(members: set<str>, wanted: str) -> bool (`const fn`), module demo.composites, line 221
::hgraph::Bool holds(const ::hglrt::set<::hgraph::Str>& members, const ::hgraph::Str& wanted);

// tags() -> set<str> (`const fn`), module demo.composites, line 231
::hglrt::set<::hgraph::Str> tags();

// tag_count() -> i64 (`const fn`), module demo.composites, line 233
::hgraph::Int tag_count();

// doubled_all(book: dict<str, i64>) -> dict<str, i64> (`const fn`), module demo.composites, line 243
::hglrt::dict<::hgraph::Str, ::hgraph::Int> doubled_all(const ::hglrt::dict<::hgraph::Str, ::hgraph::Int>& book);

// price_of(book: Book, key: str) -> i64 (`const fn`), module demo.composites, line 253
::hgraph::Int price_of(const ::hgl::demo::composites::m_::Book& book, const ::hgraph::Str& key);

// first_price(books: list<Book>) -> i64 (`const fn`), module demo.composites, line 255
::hgraph::Int first_price(const ::hglrt::list<::hgl::demo::composites::m_::Book>& books);

// moved_in(book: dict<str, Point>) -> dict<str, Point> (`const fn`), module demo.composites, line 258
::hglrt::dict<::hgraph::Str, ::hgl::demo::composites::m_::Point> moved_in(const ::hglrt::dict<::hgraph::Str, ::hgl::demo::composites::m_::Point>& book);

// arrived(change: delta<set<str>>) -> set<str> (`const fn`), module demo.composites, line 265
::hglrt::set<::hgraph::Str> arrived(const ::hglrt::set_delta<::hgraph::Str>& change);

// joined(name: str) -> delta<set<str>> (`const fn`), module demo.composites, line 267
::hglrt::set_delta<::hgraph::Str> joined(const ::hgraph::Str& name);

// cleared() -> delta<f64?> (`const fn`), module demo.composites, line 269
::hglrt::nullable_delta<::hgraph::Float, ::hgraph::Float> cleared();

// seven() -> delta<i64?> (`const fn`), module demo.composites, line 271
::hglrt::nullable_delta<::hgraph::Int, ::hgraph::Int> seven();

// booked() -> delta<dict<str, i64>> (`const fn`), module demo.composites, line 273
::hglrt::dict_delta<::hgraph::Str, ::hgraph::Int> booked();

// listed() -> delta<list<i64>> (`const fn`), module demo.composites, line 275
::hglrt::list_delta<::hglrt::list<::hgraph::Int>> listed();

// nudged() -> delta<Point> (`const fn`), module demo.composites, line 277
::hgl::demo::composites::m_::d_::Point nudged();

// listed_in_order() -> delta<list<i64>> (`const fn`), module demo.composites, line 281
::hglrt::list_delta<::hglrt::list<::hgraph::Int>> listed_in_order();

// pair_change() -> tuple<f64?, i64?> (`const fn`), module demo.composites, line 289
::std::tuple<::std::optional<::hgraph::Float>, ::std::optional<::hgraph::Int>> pair_change();

// side_of(number: i64) -> Side (`const fn`), module demo.composites, line 292
::hgl::demo::composites::m_::Side side_of(::hgraph::Int number);

// side_named(name: str) -> Side (`const fn`), module demo.composites, line 294
::hgl::demo::composites::m_::Side side_named(const ::hgraph::Str& name);

// london() -> timezone (`const fn`), module demo.composites, line 297
::hgraph::ZoneId london();

// opening() -> zoned_time (`const fn`), module demo.composites, line 299
::hgraph::ZonedTime opening();

// is_one(value: i64?) -> bool (`const fn`), module demo.composites, line 302
::hgraph::Bool is_one(::std::optional<::hgraph::Int> value);

// bump(count: i64, by: i64) (`const fn`), module demo.composites, line 306
void bump(::hgraph::Int& count, ::hgraph::Int by);

// bump_after_growth() -> list<i64> (`const fn`), module demo.composites, line 310
::hglrt::list<::hgraph::Int> bump_after_growth();

// as_shapes(rounds: list<Round>) -> list<Shape> (`const fn`), module demo.composites, line 320
::hglrt::list<::hgl::demo::composites::m_::Shape> as_shapes(const ::hglrt::list<::hgl::demo::composites::m_::Round>& rounds);

// failing() -> i64 (`const fn`), module demo.composites, line 421
::hgraph::Int failing();

}  // namespace hgl::demo::composites::m_

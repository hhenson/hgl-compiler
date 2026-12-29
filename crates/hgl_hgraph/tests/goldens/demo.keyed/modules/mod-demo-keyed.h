// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#pragma once

#include <hglrt/hglrt.h>

namespace hgl::demo_hgl::keyed_hgl::m_
{

namespace w_
{
// write_members(step: i64) -> set<i64> (node), module demo.keyed, line 12
::hgraph::Port<::hgraph::TSS<::hgraph::Int>> write_members_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl);
}  // namespace w_

namespace w_
{
// members_valid(members: set<i64>) -> bool (node), module demo.keyed, line 28
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> members_valid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSS<::hgraph::Int>> members_hgl);
}  // namespace w_

namespace w_
{
// member_wakes(step: i64) -> bool (graph), module demo.keyed, line 32
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> member_wakes_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// read_delta(members: set<i64>) -> set<i64> (node), module demo.keyed, line 34
::hgraph::Port<::hgraph::TSS<::hgraph::Int>> read_delta_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSS<::hgraph::Int>> members_hgl);
}  // namespace w_

namespace w_
{
// member_changes(step: i64) -> set<i64> (graph), module demo.keyed, line 38
::hgraph::Port<::hgraph::TSS<::hgraph::Int>> member_changes_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

// sum_members(members: set<i64>) -> i64 (`const fn`), module demo.keyed, line 40
::hgraph::Int sum_members_hgl(const ::hglrt::set<::hgraph::Int>& members_hgl);

namespace w_
{
// total_of_members(step: i64) -> i64 (graph), module demo.keyed, line 46
::hgraph::Port<::hgraph::TS<::hgraph::Int>> total_of_members_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// relay_members(members: set<i64>) -> set<i64> (node), module demo.keyed, line 64
::hgraph::Port<::hgraph::TSS<::hgraph::Int>> relay_members_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSS<::hgraph::Int>> members_hgl);
}  // namespace w_

namespace w_
{
// relay_texts(values: set<str>) -> set<str> (node), module demo.keyed, line 79
::hgraph::Port<::hgraph::TSS<::hgraph::Str>> relay_texts_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSS<::hgraph::Str>> values_hgl);
}  // namespace w_

namespace w_
{
// write_book(step: i64) -> dict<str, i64> (node), module demo.keyed, line 90
::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> write_book_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl);
}  // namespace w_

namespace w_
{
// book_valid(book: dict<str, i64>) -> bool (node), module demo.keyed, line 103
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> book_valid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> book_hgl);
}  // namespace w_

namespace w_
{
// book_wakes(step: i64) -> bool (graph), module demo.keyed, line 107
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> book_wakes_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

// price_of_a(book: dict<str, i64>) -> i64 (`const fn`), module demo.keyed, line 109
::hgraph::Int price_of_a_hgl(const ::hglrt::dict<::hgraph::Str, ::hgraph::Int>& book_hgl);

namespace w_
{
// priced(step: i64) -> i64 (graph), module demo.keyed, line 115
::hgraph::Port<::hgraph::TS<::hgraph::Int>> priced_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl, ::std::source_location call_site_ = ::std::source_location::current());
}  // namespace w_

namespace w_
{
// relay_book(book: dict<str, i64>) -> dict<str, i64> (node), module demo.keyed, line 137
::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> relay_book_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> book_hgl);
}  // namespace w_

namespace w_
{
// book_changes(book: dict<str, i64>) -> dict<str, i64> (node), module demo.keyed, line 141
::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> book_changes_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> book_hgl);
}  // namespace w_

namespace w_
{
// relay_groups(groups: dict<str, set<i64>>) -> dict<str, set<i64>> (node), module demo.keyed, line 155
::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TSS<::hgraph::Int>>> relay_groups_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TSS<::hgraph::Int>>> groups_hgl);
}  // namespace w_

namespace w_
{
// entry_a(book: dict<str, i64>) -> i64 (node), module demo.keyed, line 169
::hgraph::Port<::hgraph::TS<::hgraph::Int>> entry_a_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> book_hgl);
}  // namespace w_

namespace w_
{
// entry_at(book: dict<str, i64>, key: str) -> i64 (node), module demo.keyed, line 173
::hgraph::Port<::hgraph::TS<::hgraph::Int>> entry_at_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> book_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl);
}  // namespace w_

namespace w_
{
// entry_or_code(book: dict<str, i64>, key: str) -> str (node), module demo.keyed, line 177
::hgraph::Port<::hgraph::TS<::hgraph::Str>> entry_or_code_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> book_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Str>> key_hgl);
}  // namespace w_

namespace w_
{
// entry_delta(book: dict<str, i64>) -> i64 (node), module demo.keyed, line 187
::hgraph::Port<::hgraph::TS<::hgraph::Int>> entry_delta_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>> book_hgl);
}  // namespace w_

}  // namespace hgl::demo_hgl::keyed_hgl::m_

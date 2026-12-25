// The natives behind core's operator `slice` (hgl_core#835), which `x[a:b:c]` calls (EXPR-35, GEN-19f): a slice of a
// `str` and of a `bytes`, and the positions that one of a list takes.
//
// Each is a private native of core's, named as the emitter names one (`names::native_function`): `fn_`, then its HGL
// name. Core's candidates give it all that `slice` takes, `closed` whole. The ends come last, as parameters that may be
// null do (UNIT-8):
//
// | Native | Of | Then | Gives |
// | --- | --- | --- | --- |
// | `slice_str` | `text: str` | `step: i64, closed: ClosedEnds, begin: i64?, end: i64?` | `str` |
// | `slice_bytes` | `data: bytes` | The same | `bytes` |
// | `slice_walk<T>` | `values: list<T>` | The same | `tuple<i64, i64>`, the first position and the count |
//
// One rule is behind the three, `detail::walk_of`. The row is walked from `begin` by `step` positions at a time until
// `end` is reached or passed, or the row is left:
//
// | What | Rule |
// | --- | --- |
// | `begin` or `end` below zero | Counted from the row's end |
// | `begin` null | The first position, or the last for a `step` below zero |
// | `end` null | Beyond the row's other end |
// | `begin` before the row on the way | The walk begins at the first element it meets, `xs[10::-2]` at the last |
// | `end` outside | It adds nothing |
// | `step` 0 | `numeric.out_of_range`, of an empty row too |
//
// Any `i64` is an end, and any but 0 a step: nothing here overflows.
#pragma once

#include <hglrt/failure.h>
#include <hglrt/values.h>

#include <array>
#include <cstddef>
#include <optional>
#include <source_location>
#include <tuple>
#include <vector>

namespace hglrt {

/// The members of core's enum `ClosedEnds`, in its order: which of the elements at `begin` and at `end` a slice takes,
/// where its walk comes to them. An element is left out for the position that was written, so where the walk begins
/// elsewhere, as `begin` is outside the row or null, its first element is taken.
enum class ClosedEnds { begin, end, both, neither };

/// The names of core's `ClosedEnds` (values.h, `EnumNames`).
constexpr EnumNames<ClosedEnds, 4> hgl_enum(ClosedEnds) noexcept {
    return {"core::ClosedEnds",
            {{ClosedEnds::begin, "begin"},
             {ClosedEnds::end, "end"},
             {ClosedEnds::both, "both"},
             {ClosedEnds::neither, "neither"}}};
}

namespace detail {

/// The positions a slice takes, in the order of its walk: `first`, `first + step` and on, `count` of them. Each is in
/// the row, so `first + k * step` is in range for every `k` below `count`. Of an empty slice both are 0.
struct slice_positions {
    i64 first = 0;
    i64 count = 0;
};

/// The walk of a slice of a row of `size` elements (EXPR-35, conditions 2 to 4).
[[nodiscard]] slice_positions walk_of(std::size_t size, i64 step, ClosedEnds closed, std::optional<i64> begin,
                                      std::optional<i64> end, std::source_location where);

} // namespace detail

/// `slice_str`: the characters taken, a position counting Unicode scalar values. The text is walked from its start.
[[nodiscard]] str fn_slice_str(const str& text, i64 step, ClosedEnds closed, std::optional<i64> begin,
                               std::optional<i64> end, std::source_location where = std::source_location::current());

/// `slice_bytes`: the octets taken. With a step of 1 it shares the blocks of `data` and copies none, but for an end of
/// it that is at most an eighth of its block (`bytes::slice`). With any other it is a copy of the octets taken.
[[nodiscard]] bytes fn_slice_bytes(const bytes& data, i64 step, ClosedEnds closed, std::optional<i64> begin,
                                   std::optional<i64> end,
                                   std::source_location where = std::source_location::current());

/// `slice_walk<T>`: the first position taken of a list, and how many are, `(0, 0)` where none is. The slice is
/// `[for k in 0..<count: values[first + k * step]]`, which never leaves the row.
template <class T>
[[nodiscard]] std::tuple<i64, i64> fn_slice_walk(const std::vector<T>& values, i64 step, ClosedEnds closed,
                                                 std::optional<i64> begin, std::optional<i64> end,
                                                 std::source_location where = std::source_location::current()) {
    const detail::slice_positions taken = detail::walk_of(values.size(), step, closed, begin, end, where);
    return {taken.first, taken.count};
}

/// `slice_walk` of a fixed-size list, `list<T, N>` (TYPE-10).
template <class T, std::size_t N>
[[nodiscard]] std::tuple<i64, i64> fn_slice_walk(const std::array<T, N>&, i64 step, ClosedEnds closed,
                                                 std::optional<i64> begin, std::optional<i64> end,
                                                 std::source_location where = std::source_location::current()) {
    const detail::slice_positions taken = detail::walk_of(N, step, closed, begin, end, where);
    return {taken.first, taken.count};
}

} // namespace hglrt

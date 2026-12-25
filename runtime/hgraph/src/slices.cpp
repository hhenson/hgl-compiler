// The natives behind core's operator `slice` (slices.h).
#include <hglrt/collection_operations.h>
#include <hglrt/slices.h>

#include <algorithm>
#include <cstdint>
#include <string>
#include <string_view>
#include <utility>

namespace hglrt {

namespace {

/// `step` without its sign. The smallest `i64` has one too, which no `i64` holds.
std::uint64_t stride_of(i64 step) noexcept {
    const auto bits = static_cast<std::uint64_t>(step);
    return step < 0 ? 0 - bits : bits;
}

/// Whether a character starts at `byte`. A `str` is valid UTF-8, so every other byte continues one.
bool starts_character(char byte) noexcept { return (static_cast<unsigned char>(byte) & 0xc0) != 0x80; }

/// The byte where the character that is `count` after the one at `at` starts, or the end of `text`.
std::size_t forward(std::string_view text, std::size_t at, std::uint64_t count) noexcept {
    for (; count > 0 && at < text.size(); --count) {
        do {
            ++at;
        } while (at < text.size() && !starts_character(text[at]));
    }
    return at;
}

/// The byte where the character that is `count` before the one at `at` starts, or the start of `text`.
std::size_t backward(std::string_view text, std::size_t at, std::uint64_t count) noexcept {
    for (; count > 0 && at > 0; --count) {
        do {
            --at;
        } while (at > 0 && !starts_character(text[at]));
    }
    return at;
}

} // namespace

detail::slice_positions detail::walk_of(std::size_t size, std::optional<i64> begin, std::optional<i64> end, i64 step,
                                        ClosedEnds closed, std::source_location where) {
    if (step == 0) {
        fail(codes::out_of_range, "the step of a slice is 0", where);
    }
    const i64 length = checked_length(size, where);
    if (length == 0) {
        return {};
    }
    const bool up = step > 0;
    const bool takes_begin = closed == ClosedEnds::begin || closed == ClosedEnds::both;
    const bool takes_end = closed == ClosedEnds::end || closed == ClosedEnds::both;
    // A sum of two numbers of opposite signs is in range.
    const auto from_start = [length](i64 position) { return position < 0 ? position + length : position; };

    // Where the walk begins, and whether it leaves that element out: the one at the position written alone.
    i64 first = up ? 0 : length - 1;
    bool leaves_out = false;
    if (begin) {
        const i64 written = from_start(*begin);
        const bool before = up ? written < 0 : written > length - 1;
        if (!before) {
            first = written;
            leaves_out = !takes_begin;
        }
    }
    // The last position the walk may take. An end outside the row on the way back takes nothing, and one beyond the
    // way on is as none.
    i64 last = up ? length - 1 : 0;
    if (end) {
        const i64 written = from_start(*end);
        if (up ? written < 0 : written > length - 1) {
            return {};
        }
        if (up ? written <= last : written >= last) {
            last = takes_end ? written : written + (up ? -1 : 1);
        }
    }
    if (up ? first > last : first < last) {
        return {};
    }
    // Both are in the row or one beyond it, so what is between them is in range, and so is each position counted.
    const auto between = static_cast<std::uint64_t>(up ? last - first : first - last);
    auto count = static_cast<i64>(between / stride_of(step)) + 1;
    if (leaves_out) {
        --count;
        if (count == 0) {
            return {};
        }
        first += step;
    }
    return {first, count};
}

str fn_slice_str(const str& text, std::optional<i64> begin, std::optional<i64> end, i64 step, ClosedEnds closed,
                 std::source_location where) {
    const std::string_view octets{text};
    const auto size = static_cast<std::size_t>(len_str(octets, where));
    const detail::slice_positions taken = detail::walk_of(size, begin, end, step, closed, where);
    if (taken.count == 0) {
        return str{};
    }
    const auto count = static_cast<std::uint64_t>(taken.count);
    // Where each character is one byte, a position is where it is.
    const bool single = size == octets.size();
    std::size_t at = single ? static_cast<std::size_t>(taken.first)
                            : forward(octets, 0, static_cast<std::uint64_t>(taken.first));
    if (step == 1 || count == 1) {
        const std::size_t after = single ? at + count : forward(octets, at, count);
        return str{octets.substr(at, after - at)};
    }
    str out;
    out.reserve(count);
    const std::uint64_t stride = stride_of(step);
    for (std::uint64_t left = count; left > 0; --left) {
        if (single) {
            out.push_back(octets[at]);
        } else {
            out.append(octets.substr(at, forward(octets, at, 1) - at));
        }
        if (left == 1) {
            break;
        }
        if (single) {
            at = step > 0 ? at + stride : at - stride;
        } else {
            at = step > 0 ? forward(octets, at, stride) : backward(octets, at, stride);
        }
    }
    return out;
}

bytes fn_slice_bytes(const bytes& data, std::optional<i64> begin, std::optional<i64> end, i64 step, ClosedEnds closed,
                     std::source_location where) {
    const detail::slice_positions taken = detail::walk_of(data.size(), begin, end, step, closed, where);
    const auto first = static_cast<std::size_t>(taken.first);
    const auto count = static_cast<std::size_t>(taken.count);
    if (step == 1 || count <= 1) {
        return data.slice(first, first + count);
    }
    // The blocks are read once, in order, whichever way the walk goes: `position` is of the next octet taken, counted
    // from the start of the block.
    const std::uint64_t stride = stride_of(step);
    std::string out(count, '\0');
    std::size_t read = 0;
    std::uint64_t position = step > 0 ? first : first - (count - 1) * stride;
    data.each_block([&](std::string_view block) {
        for (; read < count && position < block.size(); ++read, position += stride) {
            out[step > 0 ? read : count - 1 - read] = block[position];
        }
        position -= std::min<std::uint64_t>(position, block.size());
    });
    return bytes{std::move(out)};
}

} // namespace hglrt

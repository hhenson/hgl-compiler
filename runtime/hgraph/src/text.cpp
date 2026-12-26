// Core's native scalar operators of text (text.h).
#include <hglrt/checked.h>
#include <hglrt/failure.h>
#include <hglrt/text.h>

#include <algorithm>
#include <cstddef>
#include <format>
#include <iterator>
#include <stdexcept>
#include <string_view>

namespace hglrt {

namespace {

/// Whether `octet` begins a character of UTF-8, which every `str` is (TYPE-1).
bool begins_character(char octet) {
    return (static_cast<unsigned char>(octet) & 0xc0) != 0x80;
}

/// Fails the read of an element at `key` of a value that has `size` of them, each a `what`.
[[noreturn]] void no_element(i64 key, std::string_view type, std::size_t size, std::string_view what,
                             std::source_location where) {
    fail(
        codes::index_out_of_range,
        std::format("the index {} is outside a `{}` of {} {}{}", key, type, size, what, size == 1 ? "" : "s"),
        where);
}

} // namespace

str add__str_str(const str& lhs, const str& rhs) {
    str out;
    out.reserve(lhs.size() + rhs.size());
    out += lhs;
    out += rhs;
    return out;
}

bytes add__bytes_bytes(const bytes& lhs, const bytes& rhs) {
    return lhs + rhs;
}

bytes fn_contiguous(const bytes& data) { return data.in_one_block(); }

str mul__str_i64(const str& lhs, i64 rhs, std::source_location where) {
    if (rhs < 0) {
        fail(codes::out_of_range, "text is repeated a count below zero", where);
    }
    if (lhs.empty() || rhs == 0) {
        return str{};
    }
    const auto count = static_cast<std::size_t>(rhs);
    if (count > str{}.max_size() / lhs.size()) {
        throw std::length_error("hglrt: text repeated beyond what a string holds");
    }
    str out;
    out.reserve(lhs.size() * count);
    for (std::size_t copy = 0; copy < count; ++copy) {
        out += lhs;
    }
    return out;
}

str getitem__str_i64(const str& container, i64 key, std::source_location where) {
    const auto end = container.end();
    auto at = end;
    if (key >= 0) {
        i64 before = key;
        at = std::find_if(container.begin(), end,
                          [&](char octet) { return begins_character(octet) && before-- == 0; });
    } else {
        // Counted up to zero, so that even the lowest i64 is safe.
        i64 after = key + 1;
        const auto found = std::find_if(container.rbegin(), container.rend(),
                                        [&](char octet) { return begins_character(octet) && after++ == 0; });
        if (found != container.rend()) {
            at = std::prev(found.base());
        }
    }
    if (at == end) {
        const auto size = std::count_if(container.begin(), end, begins_character);
        no_element(key, "str", static_cast<std::size_t>(size), "character", where);
    }
    return str(at, std::find_if(std::next(at), end, begins_character));
}

i64 getitem__bytes_i64(const bytes& container, i64 key, std::source_location where) {
    if (const auto position = detail::position_in(key, container.size())) {
        return container.octet(*position);
    }
    no_element(key, "bytes", container.size(), "octet", where);
}

} // namespace hglrt

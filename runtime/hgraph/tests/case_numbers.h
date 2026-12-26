// Full-token number parsing for the hgraph runtime's shared operand tables.
#pragma once

#include <charconv>
#include <stdexcept>
#include <string>
#include <string_view>
#include <system_error>

namespace hglrt_test {

/// The number written by the whole of `text` in the given base.
template <class Number>
Number number_in(std::string_view text, int base = 10) {
    Number value{};
    const char* const end = text.data() + text.size();
    const auto [stopped, problem] = std::from_chars(text.data(), end, value, base);
    if (problem != std::errc{} || stopped != end) {
        throw std::invalid_argument("no number: " + std::string{text});
    }
    return value;
}

} // namespace hglrt_test

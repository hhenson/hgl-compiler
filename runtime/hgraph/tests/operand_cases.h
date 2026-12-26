// Test tables shared with hgl_value_rules. Each family supplies its operations
// and the spelling of their values and failures.
#pragma once

#include <doctest/doctest.h>

#include <algorithm>
#include <initializer_list>
#include <sstream>
#include <string>
#include <string_view>

namespace hglrt::testing {

// The right argument is empty for a unary operation.
template <class Evaluate>
void check_operand_cases(const char* cases, std::initializer_list<std::string_view> unary, Evaluate apply) {
    std::istringstream lines{cases};
    int rows = 0;
    for (std::string line; std::getline(lines, line);) {
        if (line.empty() || line.starts_with('#')) {
            continue;
        }
        CAPTURE(line);
        std::istringstream row{line};
        std::string op, left, right, expected, extra;
        REQUIRE(static_cast<bool>(row >> op >> left));
        if (std::find(unary.begin(), unary.end(), op) == unary.end()) {
            REQUIRE(static_cast<bool>(row >> right));
        }
        REQUIRE(static_cast<bool>(row >> expected));
        REQUIRE_FALSE(static_cast<bool>(row >> extra));
        CHECK(apply(op, left, right) == expected);
        ++rows;
    }
    CHECK(rows > 500);
}

} // namespace hglrt::testing

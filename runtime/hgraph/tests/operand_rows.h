// Whitespace-delimited operand tables for the hgraph runtime tests.
#pragma once

#include <doctest/doctest.h>

#include <cstddef>
#include <istream>
#include <sstream>
#include <string>
#include <utility>
#include <vector>

namespace hglrt::testing {

/// Visits each data row with its original line in the test's failure context.
/// The caller checks the fields and the number of rows for its own table.
template <class CheckRow>
std::size_t for_operand_rows(std::istream& lines, CheckRow check) {
    std::size_t rows = 0;
    for (std::string line; std::getline(lines, line);) {
        std::istringstream fields{line};
        std::vector<std::string> words;
        for (std::string word; fields >> word;) {
            words.push_back(std::move(word));
        }
        if (words.empty() || words.front().starts_with('#')) {
            continue;
        }
        CAPTURE(line);
        check(words);
        ++rows;
    }
    return rows;
}

} // namespace hglrt::testing

// What the traces tests share. They are two files, as one compile of them all takes
// 2.0 GB under the sanitizers.
#pragma once

#include "core_nodes.h"

#include <hglrt/collections.h>
#include <hglrt/testing.h>

#include <doctest/doctest.h>

#include <chrono>
#include <string>

namespace hglrt_traces_test {

using namespace std::chrono_literals;

/// What `difference` says of two traces, or `(the same)`.
template <class Left, class Right>
std::string said(const Left& left, const Right& right) {
    return hglrt::testing::difference(left, right).value_or("(the same)");
}

} // namespace hglrt_traces_test

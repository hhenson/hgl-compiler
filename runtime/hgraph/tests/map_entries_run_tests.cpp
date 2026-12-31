// MAP-10, SET-1, TIME-7, TIME-9, END-4: what readers see as mapped children clear and stop.
#include "map_entries_nodes.h"

#include <hglrt/key_forwards.h>
#include <hglrt/keyed.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <vector>

namespace {

using namespace hglrt_map_entries_test;
using hglrt::testing::Dense;
using hglrt_test::replayed;

TEST_CASE("a child that clears its value keeps its key until it stops (MAP-10, SET-1, TIME-7, TIME-9, END-4)") {
    seen.clear();
    wakes.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        auto children = hgraph::wire<Clears>(wiring, replayed(wiring, Dense<i64>{0, 1, 2, 3, 4}));
        auto entries = hglrt::published_map_entries(wiring, children.as<Slots>());
        hgraph::wire<Observe>(wiring, entries, hglrt::wire_keys_dict_K__V_(wiring, entries));
        hgraph::wire<ObserveWhole>(wiring, entries);
    });
    CHECK(seen == std::vector<Seen>{
                      {true, {1, 2}, {7, 9}},
                      {true, {1, 2}, {9}},
                      {false, {1, 2}, {}},
                      {true, {1, 2}, {8}},
                      {true, {1}, {8}},
                  });
    // A clear beside a value is a tick. The last one wakes without a tick,
    // and the exit of a child without a value wakes no reader of the whole.
    CHECK(wakes == std::vector<bool>{true, true, false, true});
}

// MAP-6, MAP-10, TIME-7: inspect the published row independently of
// the selector and the downstream positional map, even on a silent cycle.
using Row = hgraph::TSL<hgraph::TS<i64>>;
using Rows = hgraph::TSD<i64, Row>;

struct ResizeRow {
    static constexpr auto name = "test::resize_row";

    static void eval(hgraph::In<"size", hgraph::TS<i64>> size, hgraph::Out<Rows> out) {
        out[1].resize(static_cast<std::size_t>(size.value()));
    }
};

struct ReadRow {
    static constexpr auto name = "test::read_row";
    static inline std::vector<std::size_t> sizes;

    static void eval(hgraph::In<"rows", Rows, hgraph::InputValidity::Unchecked> rows,
                     hgraph::In<"step", hgraph::TS<i64>>) {
        REQUIRE(rows.contains(1));
        CHECK_FALSE(hglrt::fn_valid(rows[1]));
        sizes.push_back(rows[1].size());
    }
};

TEST_CASE("a keyed copy keeps vacant positions as a row resizes (MAP-6, MAP-10, TIME-7)") {
    ReadRow::sizes.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        const auto step = replayed(wiring, Dense<i64>{2, 1, 2});
        const auto children = hgraph::wire<ResizeRow>(wiring, step);
        const auto entries = hglrt::published_map_entries(wiring, children.as<Rows>());
        hgraph::wire<ReadRow>(wiring, entries, step);
    });
    CHECK(ReadRow::sizes == std::vector<std::size_t>{2, 1, 2});
}

} // namespace

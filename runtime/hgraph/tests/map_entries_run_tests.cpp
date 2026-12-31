// MAP-10, SET-1, TIME-7, TIME-9, END-4: what readers see as mapped children clear and stop.
#include "map_entries_nodes.h"

#include <hglrt/key_forwards.h>
#include <hglrt/keyed.h>

#include <doctest/doctest.h>
#include <hgraph/types/graph_wiring.h>

#include <optional>
#include <tuple>
#include <vector>

namespace {

using namespace hglrt_map_entries_test;
using hglrt::testing::Dense;
using hglrt_test::replayed;

// MAP-7, TIME-5. Stand in for a child whose split has not gathered
// the first publication. Only the private book and key receive ticks.
struct ClosingReader {
    static constexpr auto name = "test::closing_reader";
    using Input = hgraph::In<"price", hgraph::TS<i64>, hgraph::InputValidity::Unchecked>;
    using Reader = hglrt::detail::StopReader<0, "book", "prior">;
    using stop_readers = std::tuple<Reader>;
    static inline std::vector<i64> observations;

    static void eval(Input) { observations.push_back(-1); }
    static void stop(Input) { observations.push_back(-2); }
    static void map_stop(Input input, hglrt::detail::StopKey key, Reader::Collection book, Reader::Binding prior) {
        const auto price = hglrt::stop_sample<false>(input, key, book, prior);
        observations.push_back(price.valid() ? price.value() : -3);
    }
};

TEST_CASE("a passive dictionary supplies the first split value in stop (MAP-7, TIME-5)") {
    ClosingReader::observations.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        hglrt::Calls calls;
        const auto split = replayed(wiring, Dense<i64>{std::nullopt});
        const auto key = replayed(wiring, Dense<i64>{1});
        const auto book = hgraph::wire<Clears>(wiring, replayed(wiring, Dense<i64>{0}));
        hglrt::Calls::map_entry(split.erased(), book.erased(), key.erased(), false);
        // FN-3. Share within each position, never across positions.
        for (int i = 0; i < 2; ++i) {
            hglrt::Calls position{hglrt::Calls::Position{}};
            hglrt::shared_node<ClosingReader>(wiring, split);
            hglrt::shared_node<ClosingReader>(wiring, split);
        }
    });
    CHECK(ClosingReader::observations == std::vector<i64>{7, 7});
}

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

// MAP-7, TIME-5: only the passive list sees the second cycle.
struct ArrivingPosition {
    static constexpr auto name = "test::arriving_position";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Row> out) {
        if (step.value() == 0) {
            out.resize(0);
        } else {
            out.resize(1);
            out[0].set(step.value());
        }
    }
};

TEST_CASE("a passive list supplies the first split value in stop (MAP-7, TIME-5)") {
    ClosingReader::observations.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        hglrt::Calls calls;
        const auto split = replayed(wiring, Dense<i64>{std::nullopt});
        const auto key = replayed(wiring, Dense<i64>{0});
        const auto list = hgraph::wire<ArrivingPosition>(wiring, replayed(wiring, Dense<i64>{0, 42}));
        hglrt::Calls::map_entry(split.erased(), list.erased(), key.erased(), false);
        hglrt::shared_node<ClosingReader>(wiring, split);
    });
    CHECK(ClosingReader::observations == std::vector<i64>{42});
}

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

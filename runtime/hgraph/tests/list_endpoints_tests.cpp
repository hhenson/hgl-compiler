// Unit tests of the temporal forms of a list and of a tuple
// (list_endpoints.h), on nodes written by hand as the compiler writes them,
// with hgraph's front end for generated code alone, each run in an hgraph
// graph in simulation. Each node keeps what it saw in a list of the test's,
// which the test then reads.
#include "core_nodes.h"

#include <hglrt/list_endpoints.h>
#include <hglrt/structs.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <array>
#include <chrono>
#include <cmath>
#include <optional>
#include <stdexcept>
#include <string>
#include <tuple>
#include <type_traits>
#include <utility>
#include <vector>

namespace {

using hglrt::datetime;
using hglrt::f64;
using hglrt::i64;
using hglrt::list;
using hglrt::list_delta;
using hglrt::testing::Dense;
using namespace std::chrono_literals;

using Growing = hgraph::TSL<hgraph::TS<i64>>;
using Pair = hgraph::TSL<hgraph::TS<i64>, 2>;

using hglrt_test::start;

using hglrt_test::replayed;

/// The code of the HGL failure `call` raises, as `assert raises` reads it
/// (`""` for one with none), or nothing where it raises none.
template <class Call>
std::optional<std::string> code_raised(Call&& call) {
    try {
        call();
    } catch (...) {
        return hglrt::testing::detail::escaping_code(std::current_exception()).value_or("");
    }
    return std::nullopt;
}

// ---- A growing list: TIME-7, TIME-9, TYPE-16 ------------------------------

/// What a reader saw of a growing list at a wake.
struct ListSeen {
    datetime at;
    bool valid;
    bool all_valid;
    std::optional<list_delta<list<i64>>> delta;

    friend bool operator==(const ListSeen&, const ListSeen&) = default;
};

std::vector<ListSeen> list_seen;

/// core's `write_readings` of collection_ticks.hgl and its neighbours: 0
/// writes a delta that names no change, 1 publishes `[1, 2]` whole, 2
/// updates position 3, 3 removes position 2, 4 shrinks by one, 5 publishes
/// `[]` whole, 6 sets the size to 1, and any other step invalidates the list.
struct WriteReadings {
    static constexpr auto name = "test::write_readings";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Growing> out_) {
        switch (step.value()) {
        case 0:
            hglrt::publish(out_, list_delta<list<i64>>{});
            break;
        case 1:
            hglrt::publish(out_, list<i64>{1, 2});
            break;
        case 2:
            hglrt::publish(out_, list_delta<list<i64>>{.updated = {{3, 5}}});
            break;
        case 3:
            hglrt::publish(out_, list_delta<list<i64>>{.removed = {2}});
            break;
        case 4:
            hglrt::publish(out_, list_delta<list<i64>>{.size_modified = -1});
            break;
        case 5:
            hglrt::publish(out_, list<i64>{});
            break;
        case 6:
            hglrt::publish(out_, list_delta<list<i64>>{.size_modified = 1});
            break;
        default:
            hglrt::fn_invalidate(out_);
        }
    }
};

/// `fn readings_valid(readings: list<i64>) -> bool { when valid([]) { ... } }`.
struct ReadingsSeen {
    static constexpr auto name = "test::readings_seen";

    static void eval(hgraph::In<"readings", Growing, hgraph::InputValidity::Unchecked> readings,
                     hgraph::DateTime now) {
        list_seen.push_back(ListSeen{
            now, hglrt::fn_valid(readings), hglrt::fn_all_valid(readings),
            hglrt::fn_modified(readings) ? std::optional{hglrt::fn_delta_value(readings)} : std::nullopt});
    }
};

std::vector<ListSeen> seen_of_steps(const Dense<i64>& steps) {
    list_seen.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<ReadingsSeen>(wiring, hgraph::wire<WriteReadings>(wiring, replayed(wiring, steps)));
    });
    return list_seen;
}

TEST_CASE("a growing list's empty publications tick only where they make it valid (TIME-7)") {
    const list_delta<list<i64>> none{};
    // TIME-7: "Where a `list<V>` ... is not valid, never published or
    // invalidated, it makes the value valid and empty, and ticks. Where it is
    // valid the delta changes nothing, and is no tick"; and the reader still
    // sees the list as it is at its next wake, by the invalidation.
    CHECK(seen_of_steps(Dense<i64>{0, 0, 9, 0}) == std::vector<ListSeen>{
                                                       {start, true, true, none},
                                                       {start + 2us, false, false, std::nullopt},
                                                       {start + 3us, true, true, none},
                                                   });
    // "an empty list ... given to a valid empty one, the value is unchanged,
    // and it is no tick ... Each ... position of a list that it gives is
    // published, the same value again included".
    const list_delta<list<i64>> both{.updated = {{0, 1}, {1, 2}}, .size_modified = 2};
    CHECK(seen_of_steps(Dense<i64>{5, 5, 1, 1, 5, 5}) ==
          std::vector<ListSeen>{
              {start, true, true, none},
              {start + 2us, true, true, both},
              {start + 3us, true, true, list_delta<list<i64>>{.updated = {{0, 1}, {1, 2}}}},
              {start + 4us, true, true, list_delta<list<i64>>{.removed = {0, 1}, .size_modified = 0}},
          });
}

/// `[1, 2, 3]` published whole, then each position removed, then position 0
/// updated alone (TYPE-16).
struct EmptiedPositions {
    static constexpr auto name = "test::emptied_positions";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Growing> out_) {
        switch (step.value()) {
        case 0:
            hglrt::publish(out_, list<i64>{1, 2, 3});
            break;
        case 1:
            hglrt::publish(out_, list_delta<list<i64>>{.removed = {0, 1, 2}});
            break;
        default:
            hglrt::publish(out_, list_delta<list<i64>>{.updated = {{0, 7}}});
        }
    }
};

TEST_CASE("a growing list whose every position lost its value keeps its size (TYPE-16)") {
    list_seen.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<ReadingsSeen>(
            wiring, hgraph::wire<EmptiedPositions>(wiring, replayed(wiring, Dense<i64>{0, 1, 2})));
    });
    // TYPE-16: "`removed`, the positions that lost their value ... and
    // `size_modified`, set only when the size moves": the positions stay,
    // not valid, and an update of one moves no size. END-4 has an
    // invalidation empty the list; a removal does not.
    CHECK(list_seen == std::vector<ListSeen>{
                           {start, true, true,
                            list_delta<list<i64>>{.updated = {{0, 1}, {1, 2}, {2, 3}}, .size_modified = 3}},
                           {start + 1us, false, false, std::nullopt},
                           {start + 2us, true, false, list_delta<list<i64>>{.updated = {{0, 7}}}},
                       });
}

TEST_CASE("a growing list's delta extends, leaves gaps, shrinks and ignores a gap's removal (TYPE-16)") {
    CHECK(seen_of_steps(Dense<i64>{1, 2, 3, 4, 6}) ==
          std::vector<ListSeen>{
              {start, true, true, list_delta<list<i64>>{.updated = {{0, 1}, {1, 2}}, .size_modified = 2}},
              // "`updated: [3: 5]` on `[1, 2]` gives four positions, the
              // third not valid".
              {start + 1us, true, false, list_delta<list<i64>>{.updated = {{3, 5}}, .size_modified = 4}},
              // The removal of the gap names no change: no tick.
              // "`size_modified: -1` drops its last position", named in
              // `removed`.
              {start + 3us, true, false, list_delta<list<i64>>{.removed = {3}, .size_modified = 3}},
              {start + 4us, true, true, list_delta<list<i64>>{.removed = {1, 2}, .size_modified = 1}},
          });
}

using Groups = hgraph::TSL<hgraph::TSS<i64>>;
using GroupsDelta = list_delta<list<hglrt::set<i64>>>;
std::vector<std::pair<list<hglrt::set<i64>>, GroupsDelta>> groups_seen;

/// `[{1}, {5}]` published whole; then, in one evaluation, the list emptied by
/// a delta (step 1) or whole, and position 0 given again with 9.
struct RegivenPosition {
    static constexpr auto name = "test::regiven_position";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Groups> out_) {
        if (step.value() == 0) {
            hglrt::publish(out_, list<hglrt::set<i64>>{{1}, {5}});
            return;
        }
        if (step.value() == 1) {
            hglrt::publish(out_, GroupsDelta{.size_modified = 0});
        } else {
            hglrt::publish(out_, list<hglrt::set<i64>>{});
        }
        hglrt::publish(out_, GroupsDelta{.updated = {{0, {.added = {9}}}}, .size_modified = 1});
    }
};

struct GroupsSeen {
    static constexpr auto name = "test::groups_seen";

    static void eval(hgraph::In<"groups", Groups> groups) {
        groups_seen.emplace_back(hglrt::checked_whole(groups), hglrt::fn_delta_value(groups));
    }
};

TEST_CASE("a list position dropped and given again in one evaluation is a new one (TIME-7, TYPE-16)") {
    for (const i64 step : {i64{1}, i64{2}}) {
        groups_seen.clear();
        (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
            hgraph::wire<GroupsSeen>(
                wiring, hgraph::wire<RegivenPosition>(wiring, replayed(wiring, Dense<i64>{0, step})));
        });
        REQUIRE(groups_seen.size() == 2);
        CHECK(groups_seen[1].first == list<hglrt::set<i64>>{{9}});
        CHECK(groups_seen[1].second == GroupsDelta{.updated = {{0, {.added = {9}, .removed = {1}}}},
                                                   .removed = {1},
                                                   .size_modified = 1});
    }
}

using Racks = hgraph::TSL<hgraph::TSL<Growing, 1>>;
using RacksDelta = hglrt::endpoint_read<Racks>::delta_type;
std::vector<std::pair<bool, std::size_t>> rows_seen;

/// One position, a fixed list of one growing list: given two values, losing
/// both, and then dropped and given again with one, in one evaluation.
struct RegivenVacant {
    static constexpr auto name = "test::regiven_vacant";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Racks> out_) {
        const auto inner = [](list_delta<list<i64>> delta) {
            return RacksDelta{.updated = {{0, {.updated = {{0, std::move(delta)}}}}}};
        };
        if (step.value() == 0) {
            hglrt::publish(out_, inner({.updated = {{0, 1}, {1, 2}}}));
        } else if (step.value() == 1) {
            hglrt::publish(out_, inner({.removed = {0, 1}}));
        } else {
            hglrt::publish(out_, RacksDelta{.size_modified = 0});
            hglrt::publish(out_, inner({.updated = {{0, 9}}}));
        }
    }
};

struct RacksSeen {
    static constexpr auto name = "test::rows_seen";

    static void eval(hgraph::In<"rows", Racks, hgraph::InputValidity::Unchecked> rows) {
        const auto inner = rows[0][0];
        rows_seen.emplace_back(inner.valid(), inner.size());
    }
};

TEST_CASE("a position given again keeps no size of a list that lost every value (TIME-7, TYPE-16)") {
    rows_seen.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<RacksSeen>(
            wiring, hgraph::wire<RegivenVacant>(wiring, replayed(wiring, Dense<i64>{0, 1, 2})));
    });
    REQUIRE(rows_seen.size() == 3);
    // The fixed list between is not valid here, and hgraph's `invalidate` of it does nothing.
    CHECK(rows_seen[1] == std::pair{false, std::size_t{2}});
    CHECK(rows_seen[2] == std::pair{true, std::size_t{1}});
}

/// `[{}]`, then dropped and grown over by a delta that gives position 1 alone.
struct RegivenNothing {
    static constexpr auto name = "test::regiven_nothing";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Groups> out_) {
        if (step.value() == 0) {
            hglrt::publish(out_, list<hglrt::set<i64>>{{}});
            return;
        }
        hglrt::publish(out_, list<hglrt::set<i64>>{});
        hglrt::publish(out_, GroupsDelta{.updated = {{1, {.added = {5}}}}});
    }
};

std::vector<std::pair<bool, GroupsDelta>> nothing_seen;

struct NothingSeen {
    static constexpr auto name = "test::nothing_seen";

    static void eval(hgraph::In<"groups", Groups> groups) {
        nothing_seen.emplace_back(groups[0].valid(), hglrt::fn_delta_value(groups));
    }
};

TEST_CASE("a position grown over and given nothing is not valid (TIME-7, TYPE-16)") {
    nothing_seen.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<NothingSeen>(
            wiring, hgraph::wire<RegivenNothing>(wiring, replayed(wiring, Dense<i64>{0, 1})));
    });
    REQUIRE(nothing_seen.size() == 2);
    CHECK(nothing_seen[0].first);
    CHECK_FALSE(nothing_seen[1].first);
    CHECK(nothing_seen[1].second ==
          GroupsDelta{.updated = {{1, {.added = {5}}}}, .removed = {0}, .size_modified = 2});
}

using Row = hgraph::UnNamedTSB<hgraph::Field<"_0", hgraph::TS<i64>>, hgraph::Field<"_1", Growing>>;
template <auto N>
using Rows = hgraph::TSL<Row, N>;
std::vector<std::array<bool, 3>> tuples_seen;

/// Position 0 given a list of one value, which loses it, and then 7.
template <auto N>
struct TupleRows {
    static constexpr auto name = "test::tuple_rows";
    using Delta = typename hglrt::endpoint_read<Rows<N>>::delta_type;

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Rows<N>> out_) {
        if (step.value() == 0) {
            hglrt::publish(out_, Delta{.updated = {{0, {std::nullopt, list_delta<list<i64>>{.updated = {{0, 1}}}}}}});
        } else if (step.value() == 1) {
            hglrt::publish(out_, Delta{.updated = {{0, {std::nullopt, list_delta<list<i64>>{.removed = {0}}}}}});
        } else {
            hglrt::publish(out_, Delta{.updated = {{0, {i64{7}, std::nullopt}}}});
        }
    }
};

template <auto N>
struct TupleRowsSeen {
    static constexpr auto name = "test::tuple_rows_seen";

    static void eval(hgraph::In<"rows", Rows<N>, hgraph::InputValidity::Unchecked> rows) {
        tuples_seen.push_back({hglrt::fn_valid(rows), hglrt::fn_valid(rows[0]), hglrt::fn_all_valid(rows)});
    }
};

template <auto N>
std::vector<std::array<bool, 3>> tuple_rows_run() {
    tuples_seen.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<TupleRowsSeen<N>>(
            wiring, hgraph::wire<TupleRows<N>>(wiring, replayed(wiring, Dense<i64>{0, 1, 2})));
    });
    return tuples_seen;
}

TEST_CASE("a list is valid where a position is by its own form (TIME-9, END-7)") {
    using Seen = std::vector<std::array<bool, 3>>;
    CHECK(tuple_rows_run<hgraph::unbounded_tsl_size>() ==
          Seen{{true, true, true}, {false, false, false}, {true, true, true}});
    CHECK(tuple_rows_run<2>() == Seen{{true, true, false}, {false, false, false}, {true, true, false}});
}

std::vector<std::optional<list<i64>>> totals_read;
std::vector<std::optional<std::vector<double>>> f64_read;

/// What a lifted `sum_readings(readings)` is given (FN-12): the list read
/// whole, or the failure of the read.
struct ReadWhole {
    static constexpr auto name = "test::read_whole";

    static void eval(hgraph::In<"readings", Growing> readings) {
        const hglrt::result<list<i64>> read = hglrt::checked_whole_result(readings);
        totals_read.push_back(read.has_value() ? std::optional{*read} : std::nullopt);
        CHECK(code_raised([&] { (void)hglrt::checked_whole(readings); }) ==
              (read.has_value() ? std::nullopt : std::optional<std::string>{"value.unset_read"}));
    }
};

struct Floats {
    static constexpr auto name = "test::floats";
    static void eval(hgraph::In<"step", hgraph::TS<i64>> step,
                     hgraph::Out<hgraph::TSL<hgraph::TS<f64>>> out_) {
        if (step.value() == 0) {
            hglrt::publish(out_, list<f64>{1.0, 2.0});
        } else {
            hglrt::publish(out_, list_delta<list<f64>>{.updated = {{3, 5.0}}});
        }
    }
};

struct ReadFloats {
    static constexpr auto name = "test::read_floats";
    static void eval(hgraph::In<"values", hgraph::TSL<hgraph::TS<f64>>> values) {
        const list<f64> read = hglrt::checked_whole(values);
        f64_read.push_back(std::vector<double>(read.begin(), read.end()));
    }
};

TEST_CASE("a growing list read whole fails at a gap of an i64, and gives NaN at one of an f64 (TIME-1)") {
    totals_read.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<ReadWhole>(
            wiring, hgraph::wire<WriteReadings>(wiring, replayed(wiring, Dense<i64>{1, 2, 4, 4})));
    });
    CHECK(totals_read == std::vector<std::optional<list<i64>>>{list<i64>{1, 2}, std::nullopt, std::nullopt,
                                                               list<i64>{1, 2}});

    f64_read.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<ReadFloats>(wiring, hgraph::wire<Floats>(wiring, replayed(wiring, Dense<i64>{0, 1})));
    });
    REQUIRE(f64_read.size() == 2);
    CHECK(*f64_read[0] == std::vector<double>{1.0, 2.0});
    REQUIRE(f64_read[1]->size() == 4);
    CHECK(std::isnan((*f64_read[1])[2]));
    CHECK((*f64_read[1])[3] == 5.0);
}

/// TYPE-16: an `updated` entry at or past the size written with it fails
/// publication with the code of an index outside a list (EXPR-3).
struct Refused {
    static constexpr auto name = "test::refused";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Growing> out_) {
        if (step.value() == 0) {
            hglrt::publish(out_, list<i64>{1, 2, 3});
        } else {
            hglrt::publish(out_, list_delta<list<i64>>{.updated = {{step.value(), 9}}, .size_modified = 2});
        }
    }
};

struct FixedRefused {
    static constexpr auto name = "test::fixed_refused";

    static void eval(hgraph::In<"slot", hgraph::TS<i64>> slot, hgraph::Out<Pair> out_) {
        hglrt::publish(out_, list_delta<std::array<i64, 2>>{.updated = {{slot.value(), 3}}});
    }
};

/// TYPE-16: a fixed list keeps its size. A size change alone has no code.
struct FixedResize {
    static constexpr auto name = "test::fixed_resize";

    static void eval(hgraph::In<"size", hgraph::TS<i64>> size, hgraph::Out<Pair> out_) {
        hglrt::publish(out_, list_delta<std::array<i64, 2>>{.size_modified = size.value()});
    }
};

/// A reader of a connection of the schema `S`, so that what publishes it
/// is evaluated.
template <class S>
struct Sink {
    static constexpr auto name = "test::sink";
    static void eval(hgraph::In<"input", S, hgraph::InputValidity::Unchecked>) {}
};

TEST_CASE("a delta a list cannot take fails its publication (TYPE-16, EXPR-3)") {
    CHECK(code_raised([] {
              (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
                  hgraph::wire<Sink<Growing>>(
                      wiring, hgraph::wire<Refused>(wiring, replayed(wiring, Dense<i64>{0, 1})));
              });
          }) == std::nullopt);
    for (const i64 outside : {i64{2}, i64{3}}) {
        CHECK(code_raised([&] {
                  (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
                      const auto indices = replayed(wiring, Dense<i64>{0, outside});
                      hgraph::wire<Sink<Growing>>(wiring, hgraph::wire<Refused>(wiring, indices));
                  });
              }) == "value.index_out_of_range");
    }
    // TYPE-16: -1 is outside a delta's absolute positions even though the
    // same subscript would select the last element (EXPR-7).
    for (const i64 outside : {i64{-1}, i64{2}}) {
        CHECK(code_raised([&] {
                  (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
                      const auto indices = replayed(wiring, Dense<i64>{0, outside});
                      hgraph::wire<Sink<Pair>>(wiring, hgraph::wire<FixedRefused>(wiring, indices));
                  });
              }) == "value.index_out_of_range");
    }
    try {
        (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
            hgraph::wire<Sink<Pair>>(
                wiring, hgraph::wire<FixedResize>(wiring, replayed(wiring, Dense<i64>{2, 1})));
        });
        FAIL_CHECK("a fixed list's size change should fail publication");
    } catch (const std::exception& failure) {
        const auto error = hglrt::carried_error(failure);
        REQUIRE(error.has_value());
        CHECK_FALSE(error->code.has_value());
        CHECK(error->message == "a list of 2 keeps its size, which the delta moves");
    }
}

// ---- A fixed list and a tuple: TIME-9, END-7, END-8 -----------------------

/// What a reader saw of a fixed list at a wake.
struct PairSeen {
    bool valid;
    bool all_valid;
    std::optional<list_delta<std::array<i64, 2>>> delta;
    std::optional<std::array<i64, 2>> whole;
    std::optional<i64> second;

    friend bool operator==(const PairSeen&, const PairSeen&) = default;
};

std::vector<PairSeen> pair_seen;

/// `fn set_one_position(slot: i64, reading: i64) -> list<i64, 2> { when {
/// return delta<list<i64, 2>>(updated: [slot: reading]) } }`.
struct SetOnePosition {
    static constexpr auto name = "test::set_one_position";

    static void eval(hgraph::In<"slot", hgraph::TS<i64>> slot, hgraph::In<"reading", hgraph::TS<i64>> reading,
                     hgraph::Out<Pair> out_) {
        hglrt::publish(out_, list_delta<std::array<i64, 2>>{
                                 .updated = {{hglrt::checked_value(slot), hglrt::checked_value(reading)}}});
    }
};

/// A probe of the pair at each wake: `valid`, `all_valid`, `delta_value`,
/// the whole value and `pair[1]` in the form that takes a `result`.
struct PairProbe {
    static constexpr auto name = "test::pair_probe";

    static void eval(hgraph::In<"probe", hgraph::TS<i64>, hgraph::InputValidity::Unchecked>,
                     hgraph::In<"pair", Pair, hgraph::InputValidity::Unchecked> pair) {
        const hglrt::result<std::array<i64, 2>> whole = hglrt::checked_whole_result(pair);
        const hglrt::result<i64> second = hglrt::checked_whole_result(hglrt::child(pair, 1));
        pair_seen.push_back(
            PairSeen{hglrt::fn_valid(pair), hglrt::fn_all_valid(pair),
                     hglrt::fn_modified(pair) ? std::optional{hglrt::fn_delta_value(pair)} : std::nullopt,
                     whole.has_value() ? std::optional{*whole} : std::nullopt,
                     second.has_value() ? std::optional{*second} : std::nullopt});
        CHECK(second.has_value() == hglrt::fn_valid(hglrt::child(pair, 1)));
    }
};

TEST_CASE("a fixed list is valid once a position is, all valid once both are (TIME-9, END-7)") {
    pair_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto pair = hgraph::wire<SetOnePosition>(
            wiring, replayed(wiring, Dense<i64>{std::nullopt, 0, std::nullopt, 1}),
            replayed(wiring, Dense<i64>{std::nullopt, 3, std::nullopt, 8}));
        hgraph::wire<PairProbe>(wiring, replayed(wiring, Dense<i64>{1, 1, 1, 1}), pair);
    });
    using D = list_delta<std::array<i64, 2>>;
    CHECK(pair_seen == std::vector<PairSeen>{
                           {false, false, std::nullopt, std::nullopt, std::nullopt},
                           {true, false, D{.updated = {{0, 3}}}, std::nullopt, std::nullopt},
                           {true, false, std::nullopt, std::nullopt, std::nullopt},
                           {true, true, D{.updated = {{1, 8}}}, std::array<i64, 2>{3, 8}, 8},
                       });
}

struct OutOfBounds {
    static constexpr auto name = "test::out_of_bounds";
    static void eval(hgraph::In<"pair", Pair> pair, hgraph::In<"values", Growing> values) {
        CHECK(hglrt::checked_whole(hglrt::child(pair, -2)) == 3);
        CHECK(hglrt::checked_whole(hglrt::child(values, -1)) == 2);
        CHECK(code_raised([&] { (void)hglrt::child(pair, 2); }) == "value.index_out_of_range");
        CHECK(code_raised([&] { (void)hglrt::child(values, -3); }) == "value.index_out_of_range");
        CHECK(!hglrt::fn_valid(hglrt::child(values, 7)));
        CHECK(code_raised([&] { (void)hglrt::checked_whole(hglrt::child(values, 7)); }) ==
              "value.unset_read");
    }
};

TEST_CASE(
    "a child read counts from the end, and one past a growing list's end is not valid (EXPR-3, EXPR-7)") {
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto pair = hgraph::wire<SetOnePosition>(wiring, replayed(wiring, Dense<i64>{0}),
                                                       replayed(wiring, Dense<i64>{3}));
        const auto values = hgraph::wire<WriteReadings>(wiring, replayed(wiring, Dense<i64>{1}));
        hgraph::wire<OutOfBounds>(wiring, pair, values);
    });
}

// ---- A fixed list of size zero (TYPE-10) ----------------------------------

// The emitter writes an integer literal. Native bundle fields take the
// std::size_t extent of their std::array member.
using Empty = hgraph::TSL<hgraph::TS<i64>, 0>;
using EmptyField = hgraph::TSL<hgraph::TS<i64>, std::size_t{0}>;

TEST_CASE("fixed zero and growing lists have distinct temporal and value schemas (TYPE-9, TYPE-10)") {
    const auto* fixed = hgraph::schema_descriptor<Empty>::ts_meta();
    const auto* growing = hgraph::schema_descriptor<Growing>::ts_meta();
    REQUIRE(fixed == hgraph::schema_descriptor<EmptyField>::ts_meta());
    REQUIRE(fixed != growing);
    CHECK_FALSE(fixed->is_unbounded_tsl());
    CHECK(fixed->fixed_size() == 0);
    CHECK(growing->is_unbounded_tsl());

    using FixedValue = hglrt::list_value<i64, 0>;
    using GrowingValue = hglrt::list_value<i64>;
    static_assert(!std::is_same_v<FixedValue, GrowingValue>);
    CHECK(fixed->value_schema != growing->value_schema);
    CHECK(fixed->value_schema == hgraph::scalar_descriptor<FixedValue>::value_meta());
    CHECK(growing->value_schema == hgraph::scalar_descriptor<GrowingValue>::value_meta());
}

/// What a reader saw of a zero-size fixed list at a wake.
struct EmptySeen {
    datetime at;
    bool valid;
    bool all_valid;
    std::optional<std::array<i64, 0>> whole;
    std::optional<list_delta<std::array<i64, 0>>> delta;

    friend bool operator==(const EmptySeen&, const EmptySeen&) = default;
};

std::vector<EmptySeen> empty_seen;

/// 0 publishes the empty list whole, 1 a delta that names no change, and
/// any other step invalidates it (TIME-7, TYPE-16).
template <class S>
struct WriteEmpty {
    static constexpr auto name = "test::write_empty";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<S> out_) {
        switch (step.value()) {
        case 0:
            hglrt::publish(out_, std::array<i64, 0>{});
            break;
        case 1:
            hglrt::publish(out_, list_delta<std::array<i64, 0>>{});
            break;
        default:
            hglrt::fn_invalidate(out_);
        }
    }
};

/// Observe every wake, including invalidation (TIME-9, END-4).
template <class S>
struct ReadEmpty {
    static constexpr auto name = "test::read_empty";

    static void eval(hgraph::In<"values", S, hgraph::InputValidity::Unchecked> values,
                     hgraph::DateTime now) {
        empty_seen.push_back(EmptySeen{
            now, hglrt::fn_valid(values), hglrt::fn_all_valid(values),
            hglrt::whole<S>::read(values),
            hglrt::fn_modified(values) ? std::optional{hglrt::fn_delta_value(values)} : std::nullopt});
    }
};

TEST_CASE_TEMPLATE("a fixed-zero list ticks only on becoming valid (TYPE-10, TIME-7)", S, Empty, EmptyField) {
    const list_delta<std::array<i64, 0>> none{};
    empty_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto steps = replayed(wiring, Dense<i64>{0, 0, 9, 1, 1, 9, 0});
        hgraph::wire<ReadEmpty<S>>(wiring, hgraph::wire<WriteEmpty<S>>(wiring, steps));
    });
    CHECK(empty_seen == std::vector<EmptySeen>{
                           {start, true, true, std::array<i64, 0>{}, none},
                           {start + 2us, false, false, std::nullopt, std::nullopt},
                           {start + 3us, true, true, std::array<i64, 0>{}, none},
                           {start + 5us, false, false, std::nullopt, std::nullopt},
                           {start + 6us, true, true, std::array<i64, 0>{}, none},
                       });
}

/// A zero-size fixed list has no position to read, and is not valid before
/// it publishes (EXPR-3, TIME-1).
struct EmptyBounds {
    static constexpr auto name = "test::empty_bounds";

    static void eval(hgraph::In<"values", Empty, hgraph::InputValidity::Unchecked> values) {
        CHECK(code_raised([&] { (void)hglrt::child(values, 0); }) == "value.index_out_of_range");
        CHECK(code_raised([&] { (void)hglrt::child(values, -1); }) == "value.index_out_of_range");
        CHECK(!hglrt::whole<Empty>::read(values).has_value());
        CHECK(code_raised([&] { (void)hglrt::checked_whole(values); }) == "value.unset_read");
    }
};

TEST_CASE("a zero-size fixed list has no position and is unset before publication (EXPR-3, TIME-1)") {
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<EmptyBounds>(wiring, hglrt::never<Empty>(wiring));
    });
}

std::vector<i64> spans;

/// `fn span_of_pair(slot: i64, reading: i64) -> i64 { let pair =
/// set_one_position(slot, reading); return span(pair[0], pair[1]) }`, its
/// lifted `span` a node of two inputs each a child of the pair.
struct Span {
    static constexpr auto name = "test::span";
    static void eval(hgraph::In<"low", hgraph::TS<i64>> low, hgraph::In<"high", hgraph::TS<i64>> high) {
        spans.push_back(hglrt::checked_value(high) - hglrt::checked_value(low));
    }
};

TEST_CASE("a child of a fixed list is wired as a connection of its own (TIME-9, FN-11, EXPR-7)") {
    // ERR-1: an unbound port is an internal fault, even at a valid index.
    CHECK_THROWS_AS((void)hglrt::element_port(hgraph::Port<Pair>{}, 0), std::logic_error);
    spans.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const hgraph::Port<Pair> pair =
            hgraph::wire<SetOnePosition>(wiring, replayed(wiring, Dense<i64>{0, 1, std::nullopt, 0}),
                                         replayed(wiring, Dense<i64>{3, 8, std::nullopt, 4}));
        hgraph::wire<Span>(wiring, hglrt::element_port(pair, -2), hglrt::element_port(pair, -1));
    });
    CHECK(spans == std::vector<i64>{5, 4});
    CHECK(code_raised([] {
              (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
                  const hgraph::Port<Pair> pair = hgraph::wire<SetOnePosition>(
                      wiring, replayed(wiring, Dense<i64>{0}), replayed(wiring, Dense<i64>{3}));
                  (void)hglrt::element_port(pair, 2);
              });
          }) == "value.index_out_of_range");
}

/// `fn write_pair(...)`: the pair `[4, 8]`, then `[5, 12]`, the values of
/// the issue's case, published whole in each cycle (TIME-7).
struct WritePair {
    static constexpr auto name = "test::write_pair";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Pair> out_) {
        switch (step.value()) {
        case 0:
            hglrt::publish(out_, std::array<i64, 2>{4, 8});
            break;
        default:
            hglrt::publish(out_, std::array<i64, 2>{5, 12});
            break;
        }
    }
};

/// The recorded result of `item(values: list<i64, 2>, index: i64) =>
/// values[index]` of the issue's case, with the values `values` and the
/// live index `index` named by their replays.
hglrt::testing::Recording<i64> record_element(const Dense<i64>& values_step,
                                              const Dense<i64>& index) {
    return hglrt::testing::evaluate<i64>([&](hgraph::Wiring& wiring, datetime) {
        const hgraph::Port<Pair> values =
            hgraph::wire<WritePair>(wiring, replayed(wiring, values_step));
        hgraph::wire<hglrt_test::Record>(wiring, hglrt::element_port(values, replayed(wiring, index)),
                                         hglrt::str{hglrt::testing::run_output});
    });
}

TEST_CASE("a child of a fixed list follows a live index (EXPR-7, TIME-10)") {
    // The index names position 0, then position 1: the reader sees 4,
    // then 12, as the issue's `[4, 12]` case has it.
    CHECK(hglrt::testing::same(record_element(Dense<i64>{0, 1}, Dense<i64>{0, 1}),
                               Dense<i64>{4, 12}));
    CHECK(hglrt::testing::same(record_element(Dense<i64>{0, 1}, Dense<i64>{-1, -2}),
                               Dense<i64>{8, 5}));
}

TEST_CASE("a live index outside a fixed list fails the read (EXPR-3, EXPR-7)") {
    // The read fails in the cycle in which the index goes out of range.
    for (const Dense<i64>& index : {Dense<i64>{0, -3}, Dense<i64>{0, 2}}) {
        CHECK(code_raised([&] {
                  (void)hglrt::testing::evaluate<i64>([&](hgraph::Wiring& wiring, datetime) {
                      const hgraph::Port<Pair> values =
                          hgraph::wire<WritePair>(wiring, replayed(wiring, Dense<i64>{0, 1}));
                      hgraph::wire<hglrt_test::Record>(
                          wiring, hglrt::element_port(values, replayed(wiring, index)),
                          hglrt::str{hglrt::testing::run_output});
                  });
              }) == "value.index_out_of_range");
    }
}

/// `fn maybe_index(...)`: the index 0 at steps 0 and 2, and not valid at
/// step 1, which publishes nothing.
struct MaybeIndex {
    static constexpr auto name = "test::maybe_index";
    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<hgraph::TS<i64>> out_) {
        switch (step.value()) {
        case 0:
            out_.set(i64{0});
            break;
        case 2:
            out_.set(i64{0});
            break;
        default:
            hglrt::fn_invalidate(out_);
            break;
        }
    }
};

TEST_CASE("a child of a fixed list at a live index is not valid where the index is not (TIME-10, TIME-1)") {
    // The index not valid in the middle cycle: the result is not valid
    // there, and names position 0 again where the index comes back.
    const hglrt::testing::Recording<i64> recorded =
        hglrt::testing::evaluate<i64>([](hgraph::Wiring& wiring, datetime) {
            const hgraph::Port<Pair> values =
                hgraph::wire<WritePair>(wiring, replayed(wiring, Dense<i64>{0, 2}));
            const auto index = hgraph::wire<MaybeIndex>(wiring, replayed(wiring, Dense<i64>{0, 1, 2}));
            hgraph::wire<hglrt_test::Record>(wiring, hglrt::element_port(values, index),
                                             hglrt::str{hglrt::testing::run_output});
        });
    CHECK(hglrt::testing::same(recorded, Dense<i64>{4, std::nullopt, 5}));
}

/// What a reader of a growing list's position saw: each publication of it.
std::vector<std::pair<datetime, i64>> positions_seen;

struct PositionReader {
    static constexpr auto name = "test::position_reader";
    static void eval(hgraph::In<"position", hgraph::TS<i64>, hgraph::InputValidity::Unchecked> position,
                     hgraph::DateTime now) {
        if (hglrt::fn_modified(position)) {
            positions_seen.emplace_back(now, hglrt::checked_value(position));
        }
    }
};

TEST_CASE("a position of a growing list is wired before the list holds it (TIME-1, TIME-9)") {
    positions_seen.clear();
    // [], [1, 2], [1], [1, 2], then position 3 updated: the reader of
    // position 1 sees its publications, and nothing while the list does not
    // reach it.
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const hgraph::Port<Growing> values =
            hgraph::wire<WriteReadings>(wiring, replayed(wiring, Dense<i64>{5, 1, 4, 1, 2}));
        hgraph::wire<PositionReader>(wiring, hglrt::element_port(values, 1));
    });
    CHECK(positions_seen == std::vector<std::pair<datetime, i64>>{{start + 1us, 2}, {start + 3us, 2}});
    CHECK(code_raised([] {
              (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
                  const hgraph::Port<Growing> values =
                      hgraph::wire<WriteReadings>(wiring, replayed(wiring, Dense<i64>{1}));
                  (void)hglrt::element_port(values, -1);
              });
          }) == "value.index_out_of_range");
}

struct Yields {
    static constexpr auto name = "test::yields";
    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Growing> out_) {
        if (step.value() == 0) {
            hglrt::publish(out_, list<i64>{4});
        } else {
            hglrt::publish(out_, list_delta<list<i64>>{.updated = {{1, 5}}});
        }
    }
};

std::vector<list<bool>> flags_read;

/// A growing `list<bool>`, a `std::vector<bool>`, whose element is a bit:
/// published whole and by delta, and read whole, on every standard library
/// (an element of one is a proxy on libc++).
struct Flags {
    static constexpr auto name = "test::flags";
    static void eval(hgraph::In<"step", hgraph::TS<i64>> step,
                     hgraph::Out<hgraph::TSL<hgraph::TS<bool>>> out_) {
        if (step.value() == 0) {
            const list<bool> whole{true, false};
            hglrt::publish(out_, whole);
        } else {
            hglrt::publish(out_, list_delta<list<bool>>{.updated = {{1, true}, {2, false}}});
        }
    }
};

struct ReadFlags {
    static constexpr auto name = "test::read_flags";
    static void eval(hgraph::In<"flags", hgraph::TSL<hgraph::TS<bool>>> flags) {
        flags_read.push_back(hglrt::checked_whole(flags));
    }
};

TEST_CASE("a growing list of bool is published and read whole (TIME-7, TIME-1)") {
    flags_read.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<ReadFlags>(wiring, hgraph::wire<Flags>(wiring, replayed(wiring, Dense<i64>{0, 1})));
    });
    CHECK(flags_read == std::vector<list<bool>>{list<bool>{true, false}, list<bool>{true, true, false}});
}

TEST_CASE("a trace of a list of lists replays a whole cell from what each position held (TST-9)") {
    using Rows = list<list<i64>>;
    using Inner = list_delta<list<i64>>;
    using Cell = hglrt::testing::Cell<Rows>;
    const auto items = hglrt::testing::replay_items(
        Dense<Rows>{Cell{hglrt::testing::Whole<Rows>{Rows{{1}, {2, 3}}}},
                    Cell{list_delta<Rows>{.updated = {{1, Inner{.updated = {{2, 9}}}}}}},
                    Cell{hglrt::testing::Whole<Rows>{Rows{{4}}}}},
        start);
    REQUIRE(items.size() == 3);
    CHECK(std::get<1>(items[0]) ==
          list_delta<Rows>{.updated = {{0, Inner{.updated = {{0, 1}}, .size_modified = 1}},
                                       {1, Inner{.updated = {{0, 2}, {1, 3}}, .size_modified = 2}}},
                           .size_modified = 2});
    // The third cell is published from what each position then held: the
    // first row keeps its size, and the second, which grew to three, goes.
    CHECK(std::get<1>(items[2]) ==
          list_delta<Rows>{.updated = {{0, Inner{.updated = {{0, 4}}}}}, .removed = {1}, .size_modified = 1});
}

TEST_CASE("a source's yield publishes a whole list or a delta of one (SOURCE-1, TIME-7)") {
    totals_read.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<ReadWhole>(wiring, hgraph::wire<Yields>(wiring, replayed(wiring, Dense<i64>{0, 1})));
    });
    CHECK(totals_read == std::vector<std::optional<list<i64>>>{list<i64>{4}, list<i64>{4, 5}});
}

using PairDeltas = hglrt::testing::Recorded<list_delta<std::array<i64, 2>>>;

/// core's `record` at `list<i64, 2>`: each delta, put in the store at stop.
struct RecordPair {
    static constexpr auto name = "test::record_pair";

    static void start(hgraph::State<PairDeltas> state) { state.set(PairDeltas{}); }

    static void eval(hgraph::In<"input", Pair> input, hgraph::State<PairDeltas> state,
                     hgraph::EvaluationClockView clock) {
        if (hglrt::fn_modified(input)) {
            hglrt::fn_append(state.modify(),
                             std::tuple{clock.evaluation_time(), hglrt::fn_delta_value(input)});
        }
    }

    static void stop(hgraph::State<PairDeltas> state, hgraph::GlobalStateView global_state) {
        hglrt::put_GlobalState_str_V(hglrt::GlobalState{global_state}, hglrt::str{hglrt::testing::run_output},
                                     state.ref());
    }
};

/// The node an eval's entry wires for a result whose delta is no T (the
/// compiler's `tests`): at each publication, the value the result holds
/// read whole, or none where that read fails.
struct HoldPair {
    static constexpr auto name = "test::hold_pair";

    static void eval(hgraph::In<"result", Pair> result, hgraph::DateTime now) {
        if (!hglrt::fn_modified(result)) {
            return;
        }
        std::optional<std::array<i64, 2>> whole;
        try {
            whole.emplace(hglrt::checked_whole(result));
        } catch (const hglrt::Failure&) {
        }
        hglrt::testing::hold<std::array<i64, 2>>(now, std::move(whole));
    }
};

TEST_CASE("an eval keeps the value a list result holds for a cell written whole (TST-5)") {
    const auto recorded = hglrt::testing::evaluate<std::array<i64, 2>>([](hgraph::Wiring& wiring, datetime) {
        const hgraph::Port<Pair> pair = hgraph::wire<SetOnePosition>(
            wiring, replayed(wiring, Dense<i64>{0, 1}), replayed(wiring, Dense<i64>{3, 8}));
        hgraph::wire<RecordPair>(wiring, pair);
        hgraph::wire<HoldPair>(wiring, pair);
    });
    using D = list_delta<std::array<i64, 2>>;
    CHECK(recorded.entries ==
          PairDeltas{{start, D{.updated = {{0, 3}}}}, {start + 1us, D{.updated = {{1, 8}}}}});
    REQUIRE(recorded.held.has_value());
    CHECK(*recorded.held == hglrt::testing::Held<std::array<i64, 2>>{
                                {start, std::nullopt}, {start + 1us, std::array<i64, 2>{3, 8}}});
    // A cell written whole is compared with the value held (TST-5).
    using Cell = hglrt::testing::Cell<std::array<i64, 2>>;
    CHECK(hglrt::testing::same(
        recorded, Dense<std::array<i64, 2>>{Cell{D{.updated = {{0, 3}}}},
                                            Cell{hglrt::testing::Whole<std::array<i64, 2>>{{3, 8}}}}));
}

// ---- A list of tuples: TYPE-9, each part through its own form -----------

using Named = std::tuple<i64, hglrt::str>;
using NamedTS = hgraph::UnNamedTSB<hgraph::Field<"0", hgraph::TS<i64>>, hgraph::Field<"1", hgraph::TS<hglrt::str>>>;
using Names = hgraph::TSL<NamedTS>;

std::vector<std::optional<list<Named>>> names_read;
std::vector<list_delta<list<Named>>> names_changed;

/// `fn names(step: i64) -> list<tuple<i64, str>>`: a list published whole,
/// then a delta that adds a tuple, then one that renames the first.
struct NamesWritten {
    static constexpr auto name = "test::names_written";
    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Names> out_) {
        if (step.value() == 0) {
            hglrt::publish(out_, list<Named>{Named{1, "a"}});
        } else if (step.value() == 1) {
            hglrt::publish(out_, list_delta<list<Named>>{.updated = {{1, {2, hglrt::str{"b"}}}}});
        } else {
            hglrt::publish(out_, list_delta<list<Named>>{.updated = {{0, {std::nullopt, hglrt::str{"c"}}}}});
        }
    }
};

struct NamesRead {
    static constexpr auto name = "test::names_read";
    static void eval(hgraph::In<"names", Names> names) {
        const hglrt::result<list<Named>> read = hglrt::checked_whole_result(names);
        names_read.push_back(read.has_value() ? std::optional{*read} : std::nullopt);
        names_changed.push_back(hglrt::fn_delta_value(names));
    }
};

TEST_CASE("a list of tuples is published, read and read as its delta through the tuple's form (TYPE-9)") {
    names_read.clear();
    names_changed.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<NamesRead>(wiring, hgraph::wire<NamesWritten>(wiring, replayed(wiring, Dense<i64>{0, 1, 2})));
    });
    CHECK(names_read == std::vector<std::optional<list<Named>>>{list<Named>{Named{1, "a"}},
                                                                list<Named>{Named{1, "a"}, Named{2, "b"}},
                                                                list<Named>{Named{1, "c"}, Named{2, "b"}}});
    using D = list_delta<list<Named>>;
    CHECK(names_changed == std::vector<D>{D{.updated = {{0, {1, hglrt::str{"a"}}}}, .size_modified = 1},
                                          D{.updated = {{1, {2, hglrt::str{"b"}}}}, .size_modified = 2},
                                          D{.updated = {{0, {std::nullopt, hglrt::str{"c"}}}}}});
}

/// TST-9: a cell written whole publishes its change from what the cells
/// before it left, each part followed by its own publisher: a list of tuples
/// gives each position published and the tail it drops; a tuple's list does
/// as a list does, and moves its size only where it moves (TYPE-16).
TEST_CASE("a whole cell publishes each part as its change from what it held (TST-9, TYPE-16)") {
    using hglrt::testing::detail::Publisher;
    // A cell of `value` written whole, published by `publisher`.
    const auto whole = [](auto& publisher, const auto& value) {
        using V = std::remove_cvref_t<decltype(value)>;
        return publisher(hglrt::testing::Cell<V>{hglrt::testing::Whole<V>{value}});
    };
    Publisher<list<Named>> names;
    static_cast<void>(whole(names, list<Named>{Named{1, "a"}, Named{2, "b"}}));
    CHECK(whole(names, list<Named>{Named{1, "a"}}) ==
          list_delta<list<Named>>{.updated = {{0, {1, hglrt::str{"a"}}}}, .removed = {1}, .size_modified = 1});
    using Tagged = std::tuple<list<i64>, bool>;
    Publisher<Tagged> tagged;
    static_cast<void>(whole(tagged, Tagged{list<i64>{1, 2}, true}));
    const auto shrunk = whole(tagged, Tagged{list<i64>{3}, false});
    CHECK(std::get<0>(shrunk) == list_delta<list<i64>>{.updated = {{0, 3}}, .removed = {1}, .size_modified = 1});
    CHECK(std::get<1>(shrunk) == std::optional<bool>{false});
    // A list given its own size moves none; a delta followed moves it.
    CHECK(std::get<0>(whole(tagged, Tagged{list<i64>{4}, false})) == list_delta<list<i64>>{.updated = {{0, 4}}});
    static_cast<void>(tagged(hglrt::testing::Cell<Tagged>{
        std::in_place_index<0>, hglrt::delta_t<Tagged>{list_delta<list<i64>>{.updated = {{1, 5}}}, std::nullopt}}));
    CHECK(std::get<0>(whole(tagged, Tagged{list<i64>{}, false})) ==
          list_delta<list<i64>>{.removed = {0, 1}, .size_modified = 0});
}

// ---- Sampled rebind on branch entry (CTRL-2, TYPE-16, END-3) ---------------

/// `fn choose_list(open: i64, values: list<i64>) -> ref list<i64>`: designates
/// `values` when `open` is nonzero so the reader samples held state.
template <class S>
struct ChooseList {
    static constexpr auto name = "test::choose_list";

    static void eval(hgraph::In<"open", hgraph::TS<i64>> open,
                     hgraph::In<"values", S, hgraph::InputActivity::Passive,
                                hgraph::InputValidity::Unchecked>
                         values,
                     hgraph::Out<hgraph::REF<S>> out) {
        if (open.value() != 0) {
            out.set(values.base().reference());
        } else {
            out.set(hgraph::TimeSeriesReference::empty());
        }
    }
};

/// 0 publishes `[10, 20]`, 1 updates position 1 to 21, 2 writes a sparse
/// length-4 list, 3 clears position 1 without shrinking, 4 shrinks to `[10]`,
/// and 5 publishes `[]` whole.
struct SampledSource {
    static constexpr auto name = "test::sampled_source";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Growing> out_) {
        switch (step.value()) {
        case 0:
            hglrt::publish(out_, list<i64>{10, 20});
            break;
        case 1:
            hglrt::publish(out_, list_delta<list<i64>>{.updated = {{1, 21}}});
            break;
        case 2:
            hglrt::publish(out_, list_delta<list<i64>>{.updated = {{1, 8}}, .size_modified = 4});
            break;
        case 3:
            hglrt::publish(out_, list_delta<list<i64>>{.removed = {1}});
            break;
        case 4:
            hglrt::publish(out_, list<i64>{10});
            break;
        default:
            hglrt::publish(out_, list<i64>{});
            break;
        }
    }
};

/// 0 publishes `[10, 20]`, 1 removes position 1, and 2 updates `[10, 21]`.
struct SampledFixedSource {
    static constexpr auto name = "test::sampled_fixed_source";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Pair> out_) {
        switch (step.value()) {
        case 0:
            hglrt::publish(out_, std::array<i64, 2>{10, 20});
            break;
        case 1:
            hglrt::publish(out_, list_delta<std::array<i64, 2>>{.removed = {1}});
            break;
        default:
            hglrt::publish(out_, std::array<i64, 2>{10, 21});
            break;
        }
    }
};

std::vector<std::optional<list_delta<std::array<i64, 2>>>> fixed_seen;

struct RecordFixed {
    static constexpr auto name = "test::record_fixed";

    static void eval(hgraph::In<"values", Pair, hgraph::InputValidity::Unchecked> values,
                     hgraph::Out<hgraph::TS<i64>> out) {
        const std::optional<list_delta<std::array<i64, 2>>> delta =
            hglrt::fn_modified(values) ? std::optional{hglrt::fn_delta_value(values)} : std::nullopt;
        fixed_seen.push_back(delta);
        out.set(delta.has_value() ? static_cast<i64>(delta->removed.size()) : i64{-1});
    }
};

/// `RecordFixed` as the generated code writes a node that reads the delta of a
/// fixed list: the same port is given again as a passive `REF`, which reports
/// that the list was taken whole (TIME-10, TYPE-16e.1).
struct RecordObservedFixed {
    static constexpr auto name = "test::record_observed_fixed";

    static void eval(hgraph::In<"values", Pair, hgraph::InputValidity::Unchecked> values,
                     hgraph::Out<hgraph::TS<i64>> out,
                     hgraph::In<"hgl.designation.input.0", hgraph::REF<Pair>, hgraph::InputActivity::Passive,
                                hgraph::InputValidity::Unchecked>
                         observer,
                     hgraph::In<"hgl.designation.count.0", hgraph::TS<hgraph::Int>, hgraph::InputActivity::Passive,
                                hgraph::InputValidity::Unchecked>
                         count) {
        const bool held = (count.valid() ? static_cast<hgraph::Int>(count.value()) : 0) - (observer.modified() ? 1 : 0) > 0;
        const std::optional<list_delta<std::array<i64, 2>>> delta =
            hglrt::fn_modified(values) ? std::optional{hglrt::fn_delta_value(values, observer, held)}
                                       : std::nullopt;
        fixed_seen.push_back(delta);
        out.set(delta.has_value() ? static_cast<i64>(delta->removed.size()) : i64{-1});
    }
};

struct FixedBranch {
    static constexpr auto name = "test::fixed_branch";

    static hgraph::Port<hgraph::TS<i64>> compose(hgraph::Wiring& wiring, hgraph::Port<Pair> values) {
        return hgraph::wire<RecordFixed>(wiring, values);
    }
};

struct EmptyFixedBranch {
    static constexpr auto name = "test::empty_fixed_branch";

    static hgraph::Port<hgraph::TS<i64>> compose(hgraph::Wiring& wiring, hgraph::Port<Pair>) {
        return hglrt::never<hgraph::TS<i64>>(wiring);
    }
};

TEST_CASE("a sampled growing list carries held size and drops prior removals (CTRL-2, TYPE-16, END-3)") {
    using D = list_delta<list<i64>>;
    const auto run_case = [](const Dense<i64>& open, const Dense<i64>& steps) {
        list_seen.clear();
        (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
            const auto values = hgraph::wire<SampledSource>(wiring, replayed(wiring, steps));
            const auto chosen = hgraph::wire<ChooseList<Growing>>(wiring, replayed(wiring, open), values);
            hgraph::wire<ReadingsSeen>(wiring, chosen.as<Growing>());
        });
        return list_seen;
    };

    // Held size after a non-resizing update, then null on the next same-length update.
    CHECK(run_case(Dense<i64>{0, std::nullopt, 1, std::nullopt}, Dense<i64>{0, 1, std::nullopt, 1}) ==
          std::vector<ListSeen>{
              {start + 2us, true, true, D{.updated = {{0, 10}, {1, 21}}, .size_modified = 2}},
              {start + 3us, true, true, D{.updated = {{1, 21}}}},
          });
    // Sparse list retains trailing vacancies on entry and re-entry.
    CHECK(run_case(Dense<i64>{0, 1, 0, 1}, Dense<i64>{2, std::nullopt, std::nullopt, std::nullopt}) ==
          std::vector<ListSeen>{
              {start + 1us, true, false, D{.updated = {{1, 8}}, .size_modified = 4}},
              {start + 2us, false, false, std::nullopt},
              {start + 3us, true, false, D{.updated = {{1, 8}}, .size_modified = 4}},
          });
    // Empty sample leaves size_modified null, while a later shrink to zero reports 0.
    CHECK(run_case(Dense<i64>{0, 1, std::nullopt, std::nullopt}, Dense<i64>{0, 5, 4, 5}) ==
          std::vector<ListSeen>{
              {start + 1us, true, true, D{}},
              {start + 2us, true, true, D{.updated = {{0, 10}}, .size_modified = 1}},
              {start + 3us, true, true, D{.removed = {0}, .size_modified = 0}},
          });
    // Coincident removal is omitted on entry and reported once joined.
    CHECK(run_case(Dense<i64>{0, 1, std::nullopt}, Dense<i64>{0, 3, 4}) ==
          std::vector<ListSeen>{
              {start + 1us, true, false, D{.updated = {{0, 10}}, .size_modified = 2}},
              {start + 2us, true, true, D{.updated = {{0, 10}}, .removed = {1}, .size_modified = 1}},
          });
}

TEST_CASE("a sampled fixed list omits prior removals until a later loss (CTRL-2, TYPE-16, END-3)") {
    using D = list_delta<std::array<i64, 2>>;
    fixed_seen.clear();
    // `compiled::switch_` matches branch entry (CTRL-2).
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto values =
            hgraph::wire<SampledFixedSource>(wiring, replayed(wiring, Dense<i64>{0, 1, 2, 1}));
        const auto open = replayed(wiring, Dense<i64>{0, 1, std::nullopt, std::nullopt});
        std::vector<hgraph::SwitchBranchGraph> branches;
        branches.push_back(
            hgraph::SwitchBranchGraph{hgraph::Value{i64{1}}, hgraph::compile_subgraph<FixedBranch>(wiring)});
        branches.push_back(hgraph::SwitchBranchGraph{hgraph::Value{i64{0}},
                                                     hgraph::compile_subgraph<EmptyFixedBranch>(wiring)});
        const std::array<hgraph::WiringPortRef, 1> inputs{values.erased()};
        const auto out =
            hgraph::Port<void>{wiring, hgraph::compiled::switch_(wiring, open.erased(), inputs,
                                                                 std::move(branches))}
                .as<hgraph::TS<i64>>();
        hgraph::wire<Sink<hgraph::TS<i64>>>(wiring, out);
    });
    CHECK(fixed_seen == std::vector<std::optional<D>>{
                            D{.updated = {{0, 10}}},
                            D{.updated = {{0, 10}, {1, 21}}},
                            D{.removed = {1}},
                        });
}

/// `fn select_pair(go: bool, ref a: list<i64, 2>, ref b: list<i64, 2>) -> ref list<i64, 2>`:
/// designates `b` where `go` is nonzero and `a` otherwise, and designates
/// again at each tick of `go`, as the generated `pick` does.
struct SelectPair {
    static constexpr auto name = "test::select_pair";

    static void eval(hgraph::In<"go", hgraph::TS<i64>> go,
                     hgraph::In<"a", Pair, hgraph::InputActivity::Passive, hgraph::InputValidity::Unchecked> a,
                     hgraph::In<"b", Pair, hgraph::InputActivity::Passive, hgraph::InputValidity::Unchecked> b,
                     hgraph::Out<hgraph::REF<Pair>> out) {
        out.set(go.value() != 0 ? b.base().reference() : a.base().reference());
    }
};

TEST_CASE("a fixed list taken whole holds no removal it never had, and a kept one reports its loss "
          "(TIME-10, TYPE-16, END-3)") {
    using D = list_delta<std::array<i64, 2>>;
    using Seen = std::vector<std::optional<D>>;
    // `go` selects between two sources; each source's steps are SampledFixedSource's.
    const auto run_case = [](const Dense<i64>& go, const Dense<i64>& a_steps, const Dense<i64>& b_steps) {
        fixed_seen.clear();
        (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
            const auto a = hgraph::wire<SampledFixedSource>(wiring, replayed(wiring, a_steps));
            const auto b = hgraph::wire<SampledFixedSource>(wiring, replayed(wiring, b_steps));
            const auto chosen = hgraph::wire<SelectPair>(wiring, replayed(wiring, go), a, b);
            hgraph::wire<Sink<hgraph::TS<i64>>>(
                wiring, hgraph::wire<RecordObservedFixed>(
                           wiring, chosen.as<Pair>(), chosen.as<Pair>(),
                           hglrt::DesignationCount<Pair>::wire(wiring, chosen.as<Pair>())));
        });
        return fixed_seen;
    };

    // First selection, as the book loses its ask: the bid alone (the removal is not the reader's).
    CHECK(run_case(Dense<i64>{std::nullopt, 1}, Dense<i64>{0}, Dense<i64>{0, 1}) ==
          Seen{D{.updated = {{0, 10}}}});
    // Selecting it again from a list that held both: the sample is again the held bid.
    CHECK(run_case(Dense<i64>{0, 1}, Dense<i64>{0}, Dense<i64>{0, 1}) ==
          Seen{D{.updated = {{0, 10}, {1, 20}}}, D{.updated = {{0, 10}}}});
    // Keeping the list throughout: the removal is the reader's own loss.
    CHECK(run_case(Dense<i64>{1, 1}, Dense<i64>{0}, Dense<i64>{0, 1}) ==
          Seen{D{.updated = {{0, 10}, {1, 20}}}, D{.removed = {1}}});
    // After a refill the next loss reaches the reader.
    CHECK(run_case(Dense<i64>{std::nullopt, 1, std::nullopt, 1}, Dense<i64>{0}, Dense<i64>{0, 1, 2, 1}) ==
          Seen{D{.updated = {{0, 10}}}, D{.updated = {{0, 10}, {1, 21}}}, D{.removed = {1}}});
}

} // namespace

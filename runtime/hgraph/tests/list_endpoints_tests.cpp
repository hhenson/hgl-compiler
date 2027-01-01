// Unit tests of the temporal form of a growing list (list_endpoints.h), on nodes
// written by hand as the compiler writes them, with hgraph's front end for generated
// code alone, each run in an hgraph graph in simulation. Each node keeps what it saw
// in a list of the test's, which the test then reads.
#include "list_nodes.h"
#include "../src/map_entries.h"

#include <hgraph/types/subgraph_wiring.h>

#include <hglrt/capture.h>

#include <hgraph/runtime/lifecycle_observer.h>

#include <array>
#include <cmath>
#include <exception>
#include <optional>
#include <set>
#include <stdexcept>
#include <type_traits>
#include <utility>
#include <vector>

using namespace hglrt_list_test;

namespace {

using hglrt::f64;
using hglrt::testing::Dense;

using hglrt_test::start;

using hglrt_test::replayed;

// ---- A growing list: TIME-7, TIME-9, TYPE-16 ------------------------------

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

struct RemoveInvalidRow {
    static constexpr auto name = "test::remove_invalid_row";
    using Rows = list<list<i64>>;
    using RowDelta = list_delta<list<i64>>;

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<hgraph::TSL<Growing>> out) {
        switch (step.value()) {
        case 0:
            hglrt::publish(out, Rows{{10, 20}});
            break;
        case 1:
            hglrt::publish(out, list_delta<Rows>{.updated = {{0, RowDelta{.removed = {0, 1}}}}});
            break;
        case 2:
            REQUIRE_FALSE(hglrt::fn_valid(out[0]));
            hglrt::publish(out, list_delta<Rows>{.removed = {0}});
            CHECK(out[0].size() == 2);
            break;
        default:
            hglrt::publish(out, list_delta<Rows>{.updated = {{0, RowDelta{.updated = {{0, 99}}}}}});
            CHECK(out[0].size() == 2);
        }
    }
};

TEST_CASE("removing an invalid list position preserves the inner list's size (TYPE-16h.6)") {
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<Sink<hgraph::TSL<Growing>>>(
            wiring, hgraph::wire<RemoveInvalidRow>(wiring, replayed(wiring, Dense<i64>{0, 1, 2, 3})));
    });
}

using GrowingRows = hgraph::TSL<Growing>;
using FixedRows = hgraph::TSL<Growing, 2>;
using TupleRows = hgraph::TSL<hgraph::UnNamedTSB<hgraph::Field<"0", Growing>>>;

template <class S>
struct ObserveChanges {
    static constexpr auto name = "test::observe_list_changes";
    inline static std::vector<typename hglrt::endpoint_read<S>::delta_type> changes;

    static void eval(hgraph::In<"rows", S> rows) {
        changes.push_back(hglrt::fn_delta_value(rows));
    }
};

template <class S, class Writer>
const auto& changes_of(const Dense<i64>& steps) {
    ObserveChanges<S>::changes.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<ObserveChanges<S>>(wiring, hgraph::wire<Writer>(wiring, replayed(wiring, steps)));
    });
    return ObserveChanges<S>::changes;
}

template <class S>
struct LoseRow {
    static constexpr auto name = "test::lose_row";
    using Delta = typename hglrt::endpoint_read<S>::delta_type;

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<S> out) {
        switch (step.value()) {
        case 0:
            hglrt::publish(out, Delta{.updated = {{0, {.updated = {{0, 1}, {1, 2}}}},
                                                  {1, {.updated = {{0, 5}}}}}});
            break;
        case 1:
            hglrt::publish(out, Delta{.updated = {{0, {.removed = {0, 1}}}}});
            break;
        case 2:
            hglrt::publish(out, Delta{.updated = {{0, {.updated = {{0, 3}}}}}, .removed = {1}});
            break;
        case 5:
            // A merged batch empties a row, removes it, then writes elsewhere.
            hglrt::publish(out, Delta{.updated = {{0, {.size_modified = 0}}}});
            hglrt::publish(out, Delta{.removed = {0}});
            hglrt::publish(out, Delta{.updated = {{1, {.updated = {{0, 6}}}}}});
            break;
        case 6:
            CHECK_FALSE(hglrt::fn_valid(out[0]));
            break;
        case 7:
            hglrt::invalidate_part(out, {1});
            hglrt::publish(out, Delta{.size_modified = 1});
            break;
        case 8:
            hglrt::invalidate_part(out, {1, 0});
            hglrt::publish(out, Delta{.size_modified = 1});
            break;
        default:
            REQUIRE_FALSE(hglrt::fn_valid(out[0]));
            if (step.value() == 3) {
                hglrt::publish(out, Delta{.updated = {{0, {.updated = {{0, 7}}}}}});
            } else {
                hglrt::publish(out, Delta{.removed = {0}});
                CHECK(out[0].size() == 2);
            }
            hglrt::publish(out, Delta{.size_modified = 0});
            hglrt::publish(out, Delta{.updated = {{1, {.updated = {{0, 6}}}}}});
        }
    }
};

TEST_CASE("losing the last inner value removes the row once (TIME-7, END-5, #2813)") {
    const auto check = []<class S>() {
        using Delta = typename hglrt::endpoint_read<S>::delta_type;
        const auto& changes = changes_of<S, LoseRow<S>>(Dense<i64>{0, 1, 2});
        REQUIRE(changes.size() == 3);
        CHECK(changes[1] == Delta{.removed = {0}});
        CHECK(changes[2].removed == std::set<i64>{1});
        CHECK(changes[2].updated.contains(0));
    };
    check.operator()<FixedRows>();
    check.operator()<GrowingRows>();
}

TEST_CASE("regrowth over a temporary write or ignored removal loses no row (TIME-7, END-5, #2816)") {
    for (const i64 step : {i64{3}, i64{4}}) {
        const auto& changes = changes_of<GrowingRows, LoseRow<GrowingRows>>(Dense<i64>{0, 1, step});
        REQUIRE(changes.size() == 3);
        CHECK(changes.back().removed.empty());
        CHECK_FALSE(changes.back().updated.contains(0));
        CHECK(changes.back().updated.contains(1));
    }
}

TEST_CASE("a later sibling write leaves the empty row removed for the reader and next cycle (END-5, CSVC-11)") {
    const auto& changes = changes_of<GrowingRows, LoseRow<GrowingRows>>(Dense<i64>{0, 5, 6});
    REQUIRE(changes.size() == 2);
    CHECK(changes.back() == LoseRow<GrowingRows>::Delta{.updated = {{1, {.updated = {{0, 6}}}}}, .removed = {0}});
}

TEST_CASE("shrinking after invalidating a row or its last value reports the loss once (END-11, END-5)") {
    using Delta = LoseRow<GrowingRows>::Delta;
    for (const i64 step : {i64{7}, i64{8}}) {
        const auto& changes = changes_of<GrowingRows, LoseRow<GrowingRows>>(Dense<i64>{0, step});
        REQUIRE(changes.size() == 2);
        CHECK(changes.back() == Delta{.removed = {1}, .size_modified = 1});
    }
}

struct ShrinkTupleRows {
    static constexpr auto name = "test::shrink_tuple_rows";
    using Delta = hglrt::endpoint_read<TupleRows>::delta_type;
    using Inner = list_delta<list<i64>>;

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<TupleRows> out) {
        if (step.value() == 0) {
            const Inner full{.updated = {{0, 1}}};
            const Inner empty{.removed = {0}};
            hglrt::publish(out, Delta{.updated = {{0, {{full}}}, {1, {{full}}}}});
            hglrt::publish(out, Delta{.updated = {{0, {{empty}}}}});
        } else if (step.value() == 1) {
            REQUIRE_FALSE(hglrt::fn_valid(out[0]));
            hglrt::publish(out, Delta{.removed = {0}});
        } else {
            hglrt::publish(out, Delta{.size_modified = 0});
        }
    }
};

TEST_CASE("a shrink names each row it drops, an already vacant tuple too (TYPE-16e.6)") {
    const auto& changes = changes_of<TupleRows, ShrinkTupleRows>(Dense<i64>{0, 1, 2});
    REQUIRE(changes.size() == 2);
    CHECK(changes.front().removed.empty());
    CHECK(changes.back() == ShrinkTupleRows::Delta{.removed = {0, 1}, .size_modified = 0});
}

/// Gives position 1 of a growing list of scalars a value and takes it in one
/// evaluation: as the list grows by it, and where it is there with no value.
struct TransientPosition {
    static constexpr auto name = "test::transient_position";
    using Delta = list_delta<list<i64>>;

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Growing> out) {
        switch (step.value()) {
        case 0:
            hglrt::publish(out, list<i64>{1});
            break;
        case 1:
            hglrt::publish(out, Delta{.updated = {{0, 2}, {1, 3}}});
            hglrt::invalidate_part(out, {1});
            break;
        case 2:
            hglrt::publish(out, Delta{.updated = {{1, 4}}});
            hglrt::publish(out, Delta{.removed = {1}});
            break;
        case 3:
            hglrt::publish(out, Delta{.updated = {{1, 5}}});
            break;
        default:
            hglrt::publish(out, Delta{.updated = {{1, 6}}});
            hglrt::publish(out, Delta{.removed = {1}});
        }
    }
};

std::vector<std::optional<list_delta<list<i64>>>> transient_seen;

struct TransientSeen {
    static constexpr auto name = "test::transient_seen";

    static void eval(hgraph::In<"step", hgraph::TS<i64>>,
                     hgraph::In<"values", Growing, hgraph::InputActivity::Passive> values) {
        transient_seen.push_back(hglrt::fn_modified(values) ? std::optional{hglrt::fn_delta_value(values)}
                                                            : std::nullopt);
    }
};

TEST_CASE("a scalar position that held nothing before the cycle loses nothing (TIME-7, TYPE-16e.1)") {
    using Delta = TransientPosition::Delta;
    transient_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto steps = replayed(wiring, Dense<i64>{0, 1, 2, 3, 4});
        hgraph::wire<TransientSeen>(wiring, steps, hgraph::wire<TransientPosition>(wiring, steps));
    });
    CHECK(transient_seen == std::vector<std::optional<Delta>>{
                                Delta{.updated = {{0, 1}}, .size_modified = 1},
                                Delta{.updated = {{0, 2}}, .size_modified = 2},
                                // Nothing changed: no tick.
                                std::nullopt,
                                Delta{.updated = {{1, 5}}},
                                Delta{.removed = {1}},
                            });
}

using SingleRow = hgraph::TSL<Growing, 1>;

struct RestoreRemovedRow {
    static constexpr auto name = "test::restore_removed_row";
    using Delta = hglrt::endpoint_read<SingleRow>::delta_type;

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<SingleRow> out) {
        if (step.value() >= 2) {
            hglrt::publish(out, Delta{.removed = {0}});
            CHECK_FALSE(hglrt::fn_valid(hglrt::child(out, 0)));
            CHECK_FALSE(hglrt::fn_all_valid(out));
            CHECK_FALSE(hglrt::checked_whole<hglrt::read_as::result>(out).has_value());
        }
        if (step.value() == 4) {
            const std::array<list<i64>, 1> replacement{list<i64>{7}};
            if (!hglrt::fn_valid(out)) {
                hglrt::publish(out, replacement);
            }
            CHECK(hglrt::checked_whole(out) == replacement);
            return;
        }
        if (step.value() != 3) {
            hglrt::publish(out, Delta{.updated = {{0, {}}}});
            CHECK(hglrt::fn_last_modified(out) == start);
            CHECK(hglrt::fn_last_modified(out[0]) == start);
        }
    }
};

TEST_CASE("the writer sees its removal before deciding to replace the empty row (TIME-7, END-5)") {
    using Delta = RestoreRemovedRow::Delta;
    const auto& changes = changes_of<SingleRow, RestoreRemovedRow>(Dense<i64>{0, 4});
    REQUIRE(changes.size() == 2);
    CHECK(changes.back() == Delta{.updated = {{0, {.updated = {{0, 7}}, .size_modified = 1}}}});
}

TEST_CASE("restoring a removed empty row preserves both times and wakes neither reader (END-5, #2586)") {
    list_seen.clear();
    ObserveChanges<SingleRow>::changes.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto rows = hgraph::wire<RestoreRemovedRow>(wiring, replayed(wiring, Dense<i64>{0, 1, 2, 3}));
        hgraph::wire<ObserveChanges<SingleRow>>(wiring, rows);
        hgraph::wire<ReadingsSeen>(wiring, hglrt::element_port(rows, 0));
    });
    CHECK(ObserveChanges<SingleRow>::changes.size() == 1);
    CHECK(list_seen == std::vector<ListSeen>{{start, true, true, list_delta<list<i64>>{}},
                                             {start + 3us, false, false, std::nullopt}});
}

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
std::vector<std::optional<std::vector<double>>> f64_read;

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

/// TYPE-16e.3, TYPE-16f.3,7, END-3: slot 1 is outside the resulting size.
struct FixedContradiction {
    static constexpr auto name = "test::fixed_contradiction";

    static void eval(hgraph::In<"size", hgraph::TS<i64>> size, hgraph::Out<Pair> out_) {
        hglrt::publish(out_, list_delta<std::array<i64, 2>>{.updated = {{1, 9}}, .size_modified = size.value()});
    }
};

/// TYPE-16e, ERR-18: a fixed list keeps its size even with no positions named.
struct FixedResize {
    static constexpr auto name = "test::fixed_resize";

    static void eval(hgraph::In<"size", hgraph::TS<i64>> size, hgraph::Out<Pair> out_) {
        hglrt::publish(out_, list_delta<std::array<i64, 2>>{.size_modified = size.value()});
    }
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
    for (const i64 written : {i64{1}, i64{-1}, i64{-3}}) {
        CHECK(code_raised([&] {
                  (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
                      const auto size = replayed(wiring, Dense<i64>{written});
                      hgraph::wire<Sink<Pair>>(wiring, hgraph::wire<FixedContradiction>(wiring, size));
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
        CHECK(error->code == "value.size_mismatch");
        CHECK(error->message == "a list of 2 keeps its size, which the delta moves");
    }
}

TEST_CASE("which list writes give an invalid list a value (TIME-7, END-3)") {
    using Given = hglrt::gives_value<Growing>;
    using GivenPair = hglrt::gives_value<Pair>;
    using Delta = list_delta<list<i64>>;
    using PairDelta = list_delta<std::array<i64, 2>>;
    const hglrt::not_held none;
    CHECK(Given::of(none, list<i64>{}));
    CHECK(Given::of(none, list<i64>{1}));
    // One that leaves no position makes the list valid and empty; one that
    // leaves positions and gives none a value does not.
    CHECK(Given::of(none, Delta{}));
    CHECK(Given::of(none, Delta{.updated = {{0, 1}}}));
    CHECK_FALSE(Given::of(none, Delta{.size_modified = 2}));
    CHECK(GivenPair::of(none, std::array<i64, 2>{1, 2}));
    CHECK_FALSE(GivenPair::of(none, PairDelta{}));
    CHECK(GivenPair::of(none, PairDelta{.updated = {{1, 5}}}));
    // A position outside the list is the publication's failure (TYPE-16f).
    CHECK_FALSE(GivenPair::of(none, PairDelta{.updated = {{0, 1}, {2, 5}}}));
    // TYPE-16e: a list that an earlier write left with positions.
    struct Sized {
        std::size_t count;
        [[nodiscard]] std::size_t size() const { return count; }
        hglrt::not_held operator[](std::size_t) const { return {}; }
    };
    const Sized two{2};
    CHECK_FALSE(Given::of(two, Delta{}));
    CHECK_FALSE(Given::of(two, Delta{.size_modified = -1}));
    CHECK(Given::of(two, Delta{.size_modified = -2}));
    CHECK(Given::of(two, Delta{.size_modified = 0}));
    CHECK(Given::of(two, Delta{.updated = {{1, 5}}}));
}

/// `invalidate(out[i])`: 0 publishes `[1, 2, 3]`, 1 invalidates the last
/// position, counted from the end, 2 the two others, 3 invalidates the last and
/// then tries what would give it a value, 4 one past the end, and any other one
/// before the first.
struct ClearPosition {
    static constexpr auto name = "test::clear_position";

    static void eval(hgraph::In<"at", hgraph::TS<i64>> at, hgraph::Out<Growing> out) {
        using Change = list_delta<list<i64>>;
        switch (at.value()) {
        case 0:
            hglrt::publish(out, list<i64>{1, 2, 3});
            break;
        case 1:
            hglrt::invalidate_part(out, {-1});
            break;
        case 2:
            hglrt::invalidate_part(out, {0});
            hglrt::invalidate_part(out, {1});
            break;
        case 3: {
            hglrt::Invalidation invalidated;
            invalidated.part(out, {-1});
            const auto refused = hglrt::codes::write_after_invalidate;
            // END-4: it is position 2 that lost its value, wherever the end is later.
            CHECK(code_raised([&] { (void)invalidated.admit(out, Change{.updated = {{2, 5}}}); }) == refused);
            CHECK(code_raised([&] { (void)invalidated.admit(out, list<i64>{1, 2, 3}); }) == refused);
            CHECK(code_raised([&] { (void)invalidated.admit(out, Change{.updated = {{3, 5}}}); }) == std::nullopt);
            CHECK(code_raised([&] { (void)invalidated.admit(out, list<i64>{1, 2}); }) == std::nullopt);
            break;
        }
        case 4:
            hglrt::invalidate_part(out, {7});
            break;
        default:
            hglrt::invalidate_part(out, {-9});
        }
    }
};

TEST_CASE("END-11: a list's position invalidated alone is a removal, and the size stays (TYPE-16)") {
    using Change = list_delta<list<i64>>;
    list_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<ReadingsSeen>(
            wiring, hgraph::wire<ClearPosition>(wiring, replayed(wiring, Dense<i64>{0, 1, 2, 0, 3, 4})));
    });
    // TYPE-16: one past the end is an endpoint that is not valid, so its
    // invalidation is silent (END-4).
    REQUIRE(list_seen.size() == 5);
    CHECK(list_seen[1] == ListSeen{start + 1us, true, false, Change{.removed = {2}}});
    CHECK(list_seen[2] == ListSeen{start + 2us, false, false, std::nullopt});
    CHECK(list_seen[3] == ListSeen{start + 3us, true, true, Change{.updated = {{0, 1}, {1, 2}, {2, 3}}}});
    CHECK(list_seen[4] == ListSeen{start + 4us, true, false, Change{.removed = {2}}});
    // EXPR-3: an index before the first position fails.
    CHECK(code_raised([] {
              (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
                  hgraph::wire<ReadingsSeen>(
                      wiring, hgraph::wire<ClearPosition>(wiring, replayed(wiring, Dense<i64>{0, 5})));
              });
          }) == "value.index_out_of_range");
}

using Rows = hgraph::TSL<hgraph::TSL<hgraph::TS<i64>, 2>>;

/// `invalidate(out[0][j])` of a `list<list<i64, 2>>` that holds no list yet, and
/// what then gives that place a value.
struct ClearVacant {
    static constexpr auto name = "test::clear_vacant";

    static void eval(hgraph::In<"at", hgraph::TS<i64>> at, hgraph::Out<Rows> out) {
        using Row = std::array<i64, 2>;
        hglrt::Invalidation invalidated;
        invalidated.part(out, {0, at.value()});
        const auto refused = hglrt::codes::write_after_invalidate;
        CHECK(code_raised([&] { (void)invalidated.admit(out, list<Row>{Row{1, 2}}); }) == refused);
        const auto one = [&](i64 position) {
            return hglrt::delta_t<list<Row>>{.updated = {{0, hglrt::delta_t<Row>{.updated = {{position, 5}}}}}};
        };
        CHECK(code_raised([&] { (void)invalidated.admit(out, one(1)); }) == refused);
        CHECK(code_raised([&] { (void)invalidated.admit(out, one(0)); }) == std::nullopt);
    }
};

TEST_CASE("END-11: a place below a position that is not there is the one its index names (EXPR-3, EXPR-7)") {
    const auto cleared = [](i64 at) {
        return code_raised([&] {
            (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
                hgraph::wire<Sink<Rows>>(wiring, hgraph::wire<ClearVacant>(wiring, replayed(wiring, Dense<i64>{at})));
            });
        });
    };
    CHECK(cleared(1) == std::nullopt);
    CHECK(cleared(-1) == std::nullopt);
    CHECK(cleared(2) == "value.index_out_of_range");
    CHECK(cleared(-3) == "value.index_out_of_range");
}

using Book = hgraph::TSD<i64, hgraph::TS<i64>>;
using Books = hgraph::TSL<Book>;
using BooksDelta = hglrt::endpoint_read<Books>::delta_type;
std::vector<std::pair<list<hglrt::dict<i64, i64>>, BooksDelta>> books_seen;
std::vector<std::pair<bool, BooksDelta>> empty_books_seen;

/// `[[1: 10], [2: 20]]` published whole; then, in one evaluation, emptied and
/// position 0 given again with `[3: 9]`.
struct RegivenBookPosition {
    static constexpr auto name = "test::regiven_book_position";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Books> out_) {
        if (step.value() == 0) {
            hglrt::publish(out_, list<hglrt::dict<i64, i64>>{{{1, 10}}, {{2, 20}}});
            return;
        }
        hglrt::publish(out_, list<hglrt::dict<i64, i64>>{});
        hglrt::publish(out_, BooksDelta{.updated = {{0, {.updated = {{3, 9}}}}}, .size_modified = 1});
    }
};

struct BooksSeen {
    static constexpr auto name = "test::books_seen";

    static void eval(hgraph::In<"books", Books> books) {
        books_seen.emplace_back(hglrt::checked_whole(books), hglrt::fn_delta_value(books));
    }
};

/// `[[]]`, then dropped and grown over by a delta that gives position 1 alone.
struct RegivenEmptyBook {
    static constexpr auto name = "test::regiven_empty_book";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Books> out_) {
        if (step.value() == 0) {
            hglrt::publish(out_, list<hglrt::dict<i64, i64>>{{}});
            return;
        }
        hglrt::publish(out_, list<hglrt::dict<i64, i64>>{});
        hglrt::publish(out_, BooksDelta{.updated = {{1, {.updated = {{5, 50}}}}}});
    }
};

struct EmptyBooksSeen {
    static constexpr auto name = "test::empty_books_seen";

    static void eval(hgraph::In<"books", Books> books) {
        empty_books_seen.emplace_back(books[0].valid(), hglrt::fn_delta_value(books));
    }
};

TEST_CASE(
    "a dropped dictionary position regrown in one evaluation is cleared cleanly (TIME-7, TYPE-16, END-10)") {
    books_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<BooksSeen>(
            wiring, hgraph::wire<RegivenBookPosition>(wiring, replayed(wiring, Dense<i64>{0, 1})));
    });
    REQUIRE(books_seen.size() == 2);
    CHECK(books_seen[1].first == list<hglrt::dict<i64, i64>>{{{3, 9}}});
    CHECK(books_seen[1].second == BooksDelta{.updated = {{0, {.updated = {{3, 9}}, .removed = {1}}}},
                                             .removed = {1},
                                             .size_modified = 1});

    empty_books_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<EmptyBooksSeen>(
            wiring, hgraph::wire<RegivenEmptyBook>(wiring, replayed(wiring, Dense<i64>{0, 1})));
    });
    REQUIRE(empty_books_seen.size() == 2);
    CHECK(empty_books_seen[0].first);
    CHECK_FALSE(empty_books_seen[1].first);
    CHECK(empty_books_seen[1].second ==
          BooksDelta{.updated = {{1, {.updated = {{5, 50}}}}}, .removed = {0}, .size_modified = 2});
}

struct WriteDroppingBooks {
    static constexpr auto name = "test::write_dropping_books";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Books> out_) {
        if (step.value() == 0) {
            hglrt::publish(out_, list<hglrt::dict<i64, i64>>{{{1, 10}}});
            return;
        }
        hglrt::publish(out_, list<hglrt::dict<i64, i64>>{});
    }
};

template <class B>
struct SaveBook {
    static constexpr auto name = "test::save_first_book";

    static void eval(hgraph::In<"once", hgraph::TS<i64>>,
                     hgraph::In<"books", hgraph::TSL<B>, hgraph::InputActivity::Passive> books,
                     hgraph::Out<hgraph::REF<B>> out_) {
        out_.set(books.base().indexed_child_at(0).reference());
    }
};

using SaveFirstBook = SaveBook<Book>;

struct DroppedBookState {
    bool valid;
    bool empty;
    friend bool operator==(const DroppedBookState&, const DroppedBookState&) = default;
};

std::vector<DroppedBookState> dropped_book_seen;
std::vector<bool> dropped_keys_seen;

struct WatchDroppedBook {
    static constexpr auto name = "test::watch_dropped_book";

    static void eval(hgraph::In<"book", Book, hgraph::InputValidity::Unchecked> book) {
        dropped_book_seen.push_back({book.valid(), book.empty()});
    }
};

struct WatchDroppedKeys {
    static constexpr auto name = "test::watch_dropped_keys";

    static void eval(hgraph::In<"keys", hgraph::TSS<i64>, hgraph::InputValidity::Unchecked> keys) {
        dropped_keys_seen.push_back(keys.valid());
    }
};

TEST_CASE("a dropped dictionary position clears its entries and key set (TIME-10, END-10, SET-1, MAP-1)") {
    dropped_book_seen.clear();
    dropped_keys_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto books = hgraph::wire<WriteDroppingBooks>(wiring, replayed(wiring, Dense<i64>{0, 1}));
        const auto saved =
            hgraph::wire<SaveFirstBook>(wiring, replayed(wiring, Dense<i64>{1}), books).as<Book>();
        hgraph::wire<WatchDroppedBook>(wiring, saved);
        hgraph::wire<WatchDroppedKeys>(wiring, hglrt::wire_keys_dict_K__V_(wiring, saved));
    });
    CHECK(dropped_book_seen == std::vector<DroppedBookState>{{true, false}, {false, true}});
    CHECK(dropped_keys_seen == std::vector<bool>{true, false});
}

using ListBook = hgraph::TSD<i64, Growing>;
using ListBooks = hgraph::TSL<ListBook>;

/// What gives the book's entry `inner`: the list itself, or a list of tuples
/// whose first tuple holds it.
template <class Rows>
typename hglrt::endpoint_read<Rows>::delta_type entry_change(const list_delta<list<i64>>& inner) {
    if constexpr (std::is_same_v<Rows, Growing>) {
        return inner;
    } else {
        return {.updated = {{0, {{inner}}}}};
    }
}

template <class Rows>
struct DropSilentBook {
    static constexpr auto name = "test::drop_silent_book";
    using Books = hgraph::TSL<hgraph::TSD<i64, Rows>>;

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Books> out) {
        using Delta = typename hglrt::endpoint_read<Books>::delta_type;
        if (step.value() == 0) {
            const auto full = entry_change<Rows>({.updated = {{0, 7}}});
            hglrt::publish(out, Delta{.updated = {{0, {.updated = {{1, full}}}}}});
        } else if (step.value() == 1) {
            const auto emptied = entry_change<Rows>({.removed = {0}});
            hglrt::publish(out, Delta{.updated = {{0, {.updated = {{1, emptied}}}}}});
            // The mapped dictionary loses its last value but keeps the key.
            hglrt::keyed_detail::withdraw_value(out[0].base());
        } else {
            hglrt::publish(out, Delta{.size_modified = 0});
        }
    }
};

template <class V>
struct SaveEntry {
    static constexpr auto name = "test::save_entry";
    using Rows = hgraph::TSL<hgraph::TSD<i64, V>>;

    static void eval(hgraph::In<"once", hgraph::TS<i64>>,
                     hgraph::In<"books", Rows, hgraph::InputActivity::Passive> books,
                     hgraph::Out<hgraph::REF<V>> out) {
        const hgraph::Value key{i64{1}};
        const auto book = books.base().indexed_child_at(0);
        out.set(book.as_dict().at(key.view()).reference());
    }
};

struct WatchSilentBook {
    static constexpr auto name = "test::watch_silent_book";
    static inline std::vector<bool> seen;

    static void eval(hgraph::In<"book", ListBook, hgraph::InputValidity::Unchecked> book) {
        seen.push_back(book.valid());
    }
};

template <class Rows>
struct ReadVacantList {
    static constexpr auto name = "test::read_vacant_list";
    static inline std::vector<std::size_t> sizes;

    static void eval(hgraph::In<"step", hgraph::TS<i64>>,
                     hgraph::In<"xs", Rows, hgraph::InputValidity::Unchecked> xs) {
        sizes.push_back(xs.size());
    }
};

/// The sizes a saved entry of a silent book shows as the book empties and is
/// dropped. `watch` wires what else reads the books.
template <class Rows, class Watch>
const std::vector<std::size_t>& sizes_as_book_drops(Watch watch) {
    ReadVacantList<Rows>::sizes.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        const auto steps = replayed(wiring, Dense<i64>{0, 1, 2});
        const auto books = hgraph::wire<DropSilentBook<Rows>>(wiring, steps);
        const auto once = replayed(wiring, Dense<i64>{1});
        const auto saved = hgraph::wire<SaveEntry<Rows>>(wiring, once, books).template as<Rows>();
        watch(wiring, once, books);
        hgraph::wire<ReadVacantList<Rows>>(wiring, steps, saved);
    });
    return ReadVacantList<Rows>::sizes;
}

TEST_CASE("a saved list loses its vacant extent without waking its silent book "
          "(TIME-7, END-5, TIME-10, END-10, TYPE-16, EXPR-7)") {
    WatchSilentBook::seen.clear();
    const auto& sizes =
        sizes_as_book_drops<Growing>([](hgraph::Wiring& wiring, const auto& once, const auto& books) {
            const auto book = hgraph::wire<SaveBook<ListBook>>(wiring, once, books).template as<ListBook>();
            hgraph::wire<WatchSilentBook>(wiring, book);
        });
    CHECK(sizes == std::vector<std::size_t>{1, 1, 0});
    CHECK(WatchSilentBook::seen == std::vector<bool>{true, false});
}

TEST_CASE("a saved list of tuples with no value loses its extent with its silent book "
          "(TIME-7, END-7, TIME-10, END-10, TYPE-16, #4388)") {
    const auto& sizes = sizes_as_book_drops<TupleRows>([](const auto&...) {});
    CHECK(sizes == std::vector<std::size_t>{1, 1, 0});
}

using Warming = hgraph::TSW<i64, 3, 2>;
using WindowBooks = hgraph::TSL<hgraph::TSD<i64, Warming>>;

struct DropWarmBook {
    static constexpr auto name = "test::drop_warm_book";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<WindowBooks> out) {
        if (step.value() == 0) {
            out.resize(1);
            auto book = out[0];
            book[1].push(i64{7});
        } else if (step.value() == 1) {
            // Bare SDK invalidation retains the sample beneath this silent key.
            auto book = out[0];
            auto child = book[1];
            static_cast<void>(child.base().begin_mutation(out.evaluation_time()).invalidate());
            hglrt::keyed_detail::withdraw_value(book.base());
            CHECK_FALSE(book.valid());
        } else {
            using Delta = hglrt::endpoint_read<WindowBooks>::delta_type;
            hglrt::publish(out, Delta{.size_modified = 0});
        }
    }
};

struct ReadWarmWindow {
    static constexpr auto name = "test::read_warm_window";
    static inline std::vector<std::size_t> sizes;

    static void eval(hgraph::In<"step", hgraph::TS<i64>>,
                     hgraph::In<"window", Warming, hgraph::InputValidity::Unchecked> window) {
        sizes.push_back(window.base().data_view().as_window().size());
    }
};

TEST_CASE("a silent key loses retained warmup samples on removal (TIME-10, END-10, TYPE-11)") {
    ReadWarmWindow::sizes.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto steps = replayed(wiring, Dense<i64>{0, 1, 2});
        const auto books = hgraph::wire<DropWarmBook>(wiring, steps);
        const auto saved =
            hgraph::wire<SaveEntry<Warming>>(wiring, replayed(wiring, Dense<i64>{1}), books).as<Warming>();
        hgraph::wire<ReadWarmWindow>(wiring, steps, saved);
    });
    CHECK(ReadWarmWindow::sizes == std::vector<std::size_t>{1, 1, 0});
}

using EmptyRow = hgraph::TSL<hgraph::TS<i64>, 0>;
using EmptyRows = hgraph::TSL<EmptyRow>;
using EmptyRowsDelta = hglrt::endpoint_read<EmptyRows>::delta_type;

/// Drop the only position and restore its empty value in one evaluation.
/// The final size alone cannot tell the reader that the list ticked (TIME-7).
template <class S>
struct RestoreOnlyRow {
    static constexpr auto name = "test::restore_only_row";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<S> out) {
        using RowsValue = hglrt::schema_value_t<S>;
        if (step.value() == 1) {
            hglrt::publish(out, RowsValue{});
        }
        hglrt::publish(out, RowsValue(1));
    }
};

using EmptyTuples = hgraph::TSL<hgraph::UnNamedTSB<>>;

TEST_CASE_TEMPLATE("restoring the only empty row ticks the list alone (TIME-7, END-5)", S,
                   EmptyRows, GrowingRows, EmptyTuples, Groups, Books, ListBooks) {
    const auto& changes = changes_of<S, RestoreOnlyRow<S>>(Dense<i64>{0, 1});
    REQUIRE(changes.size() == 2);
    CHECK(changes.front().updated.contains(0));
    CHECK(changes.back().updated.empty());
    CHECK(changes.back().removed.empty());
    CHECK_FALSE(changes.back().size_modified.has_value());
}

/// Two empty tuples, both removed in one evaluation that gives the first back.
struct RestoreOneOfTwo {
    static constexpr auto name = "test::restore_one_of_two";
    using Value = hglrt::schema_value_t<EmptyTuples>;
    using Delta = typename hglrt::endpoint_read<EmptyTuples>::delta_type;

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<EmptyTuples> out) {
        if (step.value() == 0) {
            hglrt::publish(out, Value(2));
            return;
        }
        hglrt::publish(out, Delta{.removed = {0, 1}});
        CHECK_FALSE(hglrt::fn_valid(out[0]));
        CHECK_FALSE(hglrt::fn_valid(out[1]));
        Delta restored;
        restored.updated.try_emplace(0);
        hglrt::publish(out, restored);
        CHECK(hglrt::fn_valid(out[0]));
    }
};

TEST_CASE("a removed position with no part is settled when its writer ends (TIME-7, END-5, #4170)") {
    const auto& changes = changes_of<EmptyTuples, RestoreOneOfTwo>(Dense<i64>{0, 1});
    REQUIRE(changes.size() == 2);
    CHECK(changes.back() == RestoreOneOfTwo::Delta{.removed = {1}});
}

std::vector<std::pair<datetime, EmptyRowsDelta>> empty_rows_deltas;
std::vector<std::pair<datetime, bool>> empty_row0_direct;
std::vector<std::pair<datetime, bool>> empty_row0_saved;
std::vector<std::pair<datetime, bool>> empty_row1_saved;
std::vector<bool> inner_row_seen;
std::optional<hgraph::TSOutputView> nested_empty_row;

void drop_empty_rows_in_another_executor();

struct NestedEvaluation {
    static constexpr auto name = "test::nested_evaluation_between_writes";

    static void eval(hgraph::Out<EmptyRows> out_) {
        hglrt::publish(out_, list<std::array<i64, 0>>{{}});
        nested_empty_row.emplace(out_.base().indexed_child_at(0));
        hglrt::publish(out_, list<std::array<i64, 0>>{});
        CHECK(nested_empty_row->valid());
    }
};

// Both writers have pending tails on the same observer list. The nested
// writer clears its own tail, and the outer one can still restore (END-5).
void evaluate_nested(const hgraph::NodeView& writer, datetime now) {
    hgraph::NodeBuilder node;
    node.implementation<NestedEvaluation>();
    hgraph::GraphBuilder builder;
    builder.add_node(node);
    auto child = builder.make_nested_graph(writer.pointer());
    const auto graph = child.view();
    graph.start(now);
    graph.schedule_node(0, now);
    REQUIRE(graph.evaluate(now));
    REQUIRE(nested_empty_row.has_value());
    CHECK_FALSE(nested_empty_row->valid());
    nested_empty_row.reset();
    graph.stop();
}

/// `[[], []]`, then in one evaluation `[]` followed by `[[]]` (restoring
/// position 0 quietly while dropping position 1).
struct RestoreEmptyRow {
    static constexpr auto name = "test::restore_empty_row";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<EmptyRows> out_,
                     hgraph::NodeView writer) {
        if (step.value() == 0) {
            hglrt::publish(out_, list<std::array<i64, 0>>{{}, {}});
            return;
        }
        hglrt::publish(out_, list<std::array<i64, 0>>{});
        if (step.value() == 1) {
            evaluate_nested(writer, step.evaluation_time());
            drop_empty_rows_in_another_executor();
            hglrt::publish(out_, list<std::array<i64, 0>>{{}});
        }
    }
};

/// `[[], []]`, then in one evaluation `[]` followed by a delta updating only
/// position 1 (leaving position 0 as a gap while keeping position 1 quiet).
struct GapEmptyRow {
    static constexpr auto name = "test::gap_empty_row";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<EmptyRows> out_) {
        if (step.value() == 0) {
            hglrt::publish(out_, list<std::array<i64, 0>>{{}, {}});
            return;
        }
        hglrt::publish(out_, list<std::array<i64, 0>>{});
        hglrt::publish(out_, EmptyRowsDelta{.updated = {{1, {}}}});
    }
};

/// A reference to the position `Index` of a list of `C`, which stays on that child.
template <class C, std::size_t Index>
struct SaveRow {
    static constexpr auto name = Index == 0 ? "test::save_row_0" : "test::save_row_1";

    static void eval(hgraph::In<"once", hgraph::TS<i64>>,
                     hgraph::In<"rows", hgraph::TSL<C>, hgraph::InputActivity::Passive> rows,
                     hgraph::Out<hgraph::REF<C>> out_) {
        out_.set(rows.base().indexed_child_at(Index).reference());
    }
};

/// `SaveRow` of the position `Index` of `rows`, saved in the first cycle.
template <std::size_t Index, class C>
hgraph::Port<C> saved_row(hgraph::Wiring& wiring, const hgraph::Port<hgraph::TSL<C>>& rows) {
    return hgraph::wire<SaveRow<C, Index>>(wiring, replayed(wiring, Dense<i64>{1}), rows).template as<C>();
}

/// Wires the readers `Saved0` and `Saved1` to saved references to the first two
/// positions of `rows`.
template <class Saved0, class Saved1, class C>
void watch_saved_rows(hgraph::Wiring& wiring, const hgraph::Port<hgraph::TSL<C>>& rows) {
    const auto saved0 = saved_row<0>(wiring, rows);
    const auto saved1 = saved_row<1>(wiring, rows);
    hgraph::wire<Saved0>(wiring, saved0);
    hgraph::wire<Saved1>(wiring, saved1);
}

struct WatchEmptyRowsDelta {
    static constexpr auto name = "test::watch_empty_rows_delta";

    static void eval(hgraph::In<"rows", EmptyRows> rows) {
        empty_rows_deltas.emplace_back(rows.evaluation_time(), hglrt::fn_delta_value(rows));
    }
};

struct WatchEmptyRow0Direct {
    static constexpr auto name = "test::watch_empty_row_0_direct";

    static void eval(hgraph::In<"row", EmptyRow, hgraph::InputValidity::Unchecked> row) {
        empty_row0_direct.emplace_back(row.evaluation_time(), row.valid());
    }
};

struct WatchEmptyRow0Saved {
    static constexpr auto name = "test::watch_empty_row_0_saved";

    static void eval(hgraph::In<"row", EmptyRow, hgraph::InputValidity::Unchecked> row) {
        empty_row0_saved.emplace_back(row.evaluation_time(), row.valid());
    }
};

struct WatchEmptyRow1Saved {
    static constexpr auto name = "test::watch_empty_row_1_saved";

    static void eval(hgraph::In<"row", EmptyRow, hgraph::InputValidity::Unchecked> row) {
        empty_row1_saved.emplace_back(row.evaluation_time(), row.valid());
    }
};

struct WatchInnerEmptyRow {
    static constexpr auto name = "test::watch_inner_empty_row";

    static void eval(hgraph::In<"row", EmptyRow, hgraph::InputValidity::Unchecked> row) {
        inner_row_seen.push_back(row.valid());
    }
};

// This executor drops both positions while the outer writer is between its
// shrink and restore. Its saved reader must see the final drop (END-10).
void drop_empty_rows_in_another_executor() {
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto rows = hgraph::wire<RestoreEmptyRow>(wiring, replayed(wiring, Dense<i64>{0, 2}));
        const auto saved = saved_row<0>(wiring, rows);
        hgraph::wire<WatchInnerEmptyRow>(wiring, saved);
    });
}

struct FailingEmptyRow {
    static constexpr auto name = "test::fail_after_dropping_an_empty_row";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<EmptyRows> out_) {
        if (step.value() == 1) {
            hglrt::publish(out_, list<std::array<i64, 0>>{});
            hglrt::fail(hglrt::codes::division_by_zero, "after shrinking");
        }
        hglrt::publish(out_, list<std::array<i64, 0>>{{}});
    }
};

struct CapturedEmptyRow {
    inline static const std::string name{"test::capture_empty_row"};

    static hgraph::Port<EmptyRows> compose(hgraph::Wiring& wiring, hgraph::Port<hgraph::TS<i64>> step) {
        return hgraph::wire<FailingEmptyRow>(wiring, step);
    }
};

// Register before the writer's observer. The SDK calls after-node observers
// on unwind, but an earlier observer can interrupt dispatch (ERR-8).
struct InterruptExit final : hgraph::LifecycleObserver {
    bool interrupt_graph = false;
    int node_interruptions = 0;

    void on_after_node_evaluation(const hgraph::NodeView&) override {
        if (std::uncaught_exceptions() != 0) {
            ++node_interruptions;
            throw std::runtime_error("interrupt after-node observers");
        }
    }

    void on_after_graph_evaluation(const hgraph::GraphView&) override {
        if (interrupt_graph && std::uncaught_exceptions() != 0) {
            throw std::runtime_error("interrupt after-graph observers");
        }
    }
};

TEST_CASE("capture clears a failed writer's empty tail before a later evaluation (ERR-8, END-10)") {
    empty_rows_deltas.clear();
    empty_row0_saved.clear();
    hgraph::Wiring wiring;
    const auto captured = hglrt::capture<CapturedEmptyRow>(wiring, replayed(wiring, Dense<i64>{0, 1, 2}));
    const auto rows = hglrt::captured_value(captured);
    const auto saved = saved_row<0>(wiring, rows);
    hgraph::wire<WatchEmptyRow0Saved>(wiring, saved);
    hgraph::wire<WatchEmptyRowsDelta>(wiring, rows);
    InterruptExit interrupt;
    auto executor = hgraph::GraphExecutorBuilder{}
                        .graph_builder(std::move(wiring).finish())
                        .start_time(start)
                        .end_time(start + 3us)
                        .add_lifecycle_observer(&interrupt)
                        .make_executor();
    executor.view().run();
    CHECK(interrupt.node_interruptions == 1);
    REQUIRE(empty_row0_saved.size() >= 2);
    CHECK(empty_row0_saved[1] == std::pair{start + 1us, false});
    REQUIRE_FALSE(empty_rows_deltas.empty());
    CHECK(empty_rows_deltas.back() ==
          std::pair{start + 2us, EmptyRowsDelta{.updated = {{0, {}}}, .size_modified = 1}});
}

TEST_CASE("an uncaught writer failure releases empty-tail state before executor reuse (ERR-8, END-10)") {
    {
        hgraph::Wiring wiring;
        hgraph::wire<WatchEmptyRowsDelta>(
            wiring, hgraph::wire<FailingEmptyRow>(wiring, replayed(wiring, Dense<i64>{0, 1})));
        InterruptExit interrupt;
        interrupt.interrupt_graph = true;
        auto executor = hgraph::GraphExecutorBuilder{}
                            .graph_builder(std::move(wiring).finish())
                            .start_time(start)
                            .end_time(start + 2us)
                            .cleanup_on_error(false)
                            .add_lifecycle_observer(&interrupt)
                            .make_executor();
        const auto view = executor.view();
        CHECK(code_raised([&] { view.run(); }) == "numeric.division_by_zero");
        CHECK(interrupt.node_interruptions == 1);
        auto& observers = view.lifecycle_observers();
        observers.remove(&interrupt);
        CHECK(observers.empty());
    }
    inner_row_seen.clear();
    drop_empty_rows_in_another_executor();
    CHECK(inner_row_seen == std::vector<bool>{true, false});
}

/// `[[], []]` of empty dictionaries, then in one evaluation `[]` then `[[]]`.
struct RestoreEmptyBook {
    static constexpr auto name = "test::restore_empty_book";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Books> out_) {
        if (step.value() == 0) {
            hglrt::publish(out_, list<hglrt::dict<i64, i64>>{{}, {}});
            return;
        }
        hglrt::publish(out_, list<hglrt::dict<i64, i64>>{});
        hglrt::publish(out_, list<hglrt::dict<i64, i64>>{{}});
    }
};

TEST_CASE("a restored empty child stays valid and quiet, while a gap clears it (TIME-7, END-5)") {
    empty_rows_deltas.clear();
    empty_row0_direct.clear();
    empty_row0_saved.clear();
    empty_row1_saved.clear();
    inner_row_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto rows = hgraph::wire<RestoreEmptyRow>(wiring, replayed(wiring, Dense<i64>{0, 1}));
        hgraph::wire<WatchEmptyRowsDelta>(wiring, rows);
        hgraph::wire<WatchEmptyRow0Direct>(wiring, hglrt::element_port(rows, 0));
        watch_saved_rows<WatchEmptyRow0Saved, WatchEmptyRow1Saved>(wiring, rows);
    });
    REQUIRE(empty_rows_deltas.size() == 2);
    // Step 1: only position 1 and the size changed; no false updated[0].
    CHECK(empty_rows_deltas[1].second == EmptyRowsDelta{.removed = {1}, .size_modified = 1});
    // Direct and saved readers of child 0 do NOT wake at step 1 (start + 1us).
    CHECK(empty_row0_direct == std::vector<std::pair<datetime, bool>>{{start, true}});
    CHECK(empty_row0_saved == std::vector<std::pair<datetime, bool>>{{start, true}});
    CHECK(empty_row1_saved == std::vector<std::pair<datetime, bool>>{{start, true}, {start + 1us, false}});
    CHECK(inner_row_seen == std::vector<bool>{true, false});

    // Same-evaluation shrink then regrow with a gap at position 0 clears position 0
    // while leaving position 1 valid and quiet.
    empty_rows_deltas.clear();
    empty_row0_saved.clear();
    empty_row1_saved.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto rows = hgraph::wire<GapEmptyRow>(wiring, replayed(wiring, Dense<i64>{0, 1}));
        hgraph::wire<WatchEmptyRowsDelta>(wiring, rows);
        watch_saved_rows<WatchEmptyRow0Saved, WatchEmptyRow1Saved>(wiring, rows);
    });
    REQUIRE(empty_rows_deltas.size() == 2);
    CHECK(empty_rows_deltas[1].second == EmptyRowsDelta{.removed = {0}});
    CHECK(empty_row0_saved == std::vector<std::pair<datetime, bool>>{{start, true}, {start + 1us, false}});
    CHECK(empty_row1_saved == std::vector<std::pair<datetime, bool>>{{start, true}});

    // Same quiet restore for an empty dictionary position.
    books_seen.clear();
    dropped_book_seen.clear();
    dropped_keys_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto books = hgraph::wire<RestoreEmptyBook>(wiring, replayed(wiring, Dense<i64>{0, 1}));
        const auto saved0 =
            hgraph::wire<SaveFirstBook>(wiring, replayed(wiring, Dense<i64>{1}), books).as<Book>();
        hgraph::wire<BooksSeen>(wiring, books);
        hgraph::wire<WatchDroppedBook>(wiring, saved0);
        hgraph::wire<WatchDroppedKeys>(wiring, hglrt::wire_keys_dict_K__V_(wiring, saved0));
    });
    REQUIRE(books_seen.size() == 2);
    CHECK(books_seen[1].first == list<hglrt::dict<i64, i64>>{{}});
    CHECK(books_seen[1].second == BooksDelta{.removed = {1}, .size_modified = 1});
    CHECK(dropped_book_seen == std::vector<DroppedBookState>{{true, true}});
    CHECK(dropped_keys_seen == std::vector<bool>{true});
}

struct RestoreNonemptyRow {
    static constexpr auto name = "test::restore_nonempty_row";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<GrowingRows> out) {
        if (step.value() == 0) {
            hglrt::publish(out, list<list<i64>>{{7}, {9}});
            return;
        }
        hglrt::publish(out, list<list<i64>>{});
        hglrt::publish(out, list<list<i64>>{{7}});
        CHECK(hglrt::checked_whole(out) == list<list<i64>>{{7}});
        CHECK(hglrt::fn_last_modified(out[0]) == start + 1us);
    }
};

TEST_CASE("a regrown row given an equal scalar ticks once and loses nothing (TIME-7, END-5)") {
    using Delta = hglrt::endpoint_read<GrowingRows>::delta_type;
    auto& changes = ObserveChanges<GrowingRows>::changes;
    changes.clear();
    list_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto rows = hgraph::wire<RestoreNonemptyRow>(wiring, replayed(wiring, Dense<i64>{0, 1}));
        hgraph::wire<ObserveChanges<GrowingRows>>(wiring, rows);
        hgraph::wire<ReadingsSeen>(wiring, hglrt::element_port(rows, 0));
    });
    REQUIRE(changes.size() == 2);
    // END-5: a write of a scalar ticks, also with an equal value. The row lost
    // no value and kept its size, so its delta names that write alone.
    const list_delta<list<i64>> repeated{.updated = {{0, 7}}};
    CHECK(changes.back() == Delta{.updated = {{0, repeated}}, .removed = {1}, .size_modified = 1});
    REQUIRE(list_seen.size() == 2);
    CHECK(list_seen.front().at == start);
    CHECK(list_seen.back() == ListSeen{start + 1us, true, true, repeated});
}

using Group = hgraph::TSS<i64>;
std::vector<std::pair<datetime, bool>> group0_direct;
std::vector<std::pair<datetime, bool>> group0_saved;
std::vector<std::pair<datetime, bool>> group1_saved;

/// `[{7}, {9}]`, then in one evaluation `[]` and a write that gives position 0
/// `{7}` again: whole (step 1) or by a delta (step 2). Step 3 gives position 1
/// alone, step 4 gives none, and step 5 assigns `out[0]`.
struct RestoreGroup {
    static constexpr auto name = "test::restore_group";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Groups> out) {
        if (step.value() == 0) {
            hglrt::publish(out, list<hglrt::set<i64>>{{7}, {9}});
            return;
        }
        hglrt::publish(out, list<hglrt::set<i64>>{});
        switch (step.value()) {
        case 1: hglrt::publish(out, list<hglrt::set<i64>>{{7}}); break;
        case 2: hglrt::publish(out, GroupsDelta{.updated = {{0, {.added = {7}}}}}); break;
        case 3: hglrt::publish(out, GroupsDelta{.updated = {{1, {.added = {9}}}}}); return;
        case 4: return;
        default: hglrt::publish(hglrt::out_position(out, 0), hglrt::set<i64>{8}); return;
        }
        CHECK(hglrt::checked_whole(out) == list<hglrt::set<i64>>{{7}});
        CHECK(hglrt::fn_last_modified(out[0]) == start);
    }
};

template <auto* Seen>
struct WatchGroup {
    static constexpr auto name = Seen == &group0_direct  ? "test::watch_group_0_direct"
                                 : Seen == &group0_saved ? "test::watch_group_0_saved"
                                                         : "test::watch_group_1_saved";

    static void eval(hgraph::In<"group", Group, hgraph::InputValidity::Unchecked> group,
                     datetime now) {
        Seen->emplace_back(now, group.valid());
    }
};

/// Runs `RestoreGroup` with 0 and then `step`, and gives the changes of the list.
const auto& restored_groups(i64 step) {
    auto& changes = ObserveChanges<Groups>::changes;
    changes.clear();
    group0_direct.clear();
    group0_saved.clear();
    group1_saved.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        const auto groups = hgraph::wire<RestoreGroup>(wiring, replayed(wiring, Dense<i64>{0, step}));
        hgraph::wire<ObserveChanges<Groups>>(wiring, groups);
        hgraph::wire<WatchGroup<&group0_direct>>(wiring, hglrt::element_port(groups, 0));
        watch_saved_rows<WatchGroup<&group0_saved>, WatchGroup<&group1_saved>>(wiring, groups);
    });
    return changes;
}

using GroupWakes = std::vector<std::pair<datetime, bool>>;

TEST_CASE("a set dropped and given back with the same members is quiet (TIME-7, END-5)") {
    for (const i64 step : {i64{1}, i64{2}}) {
        CAPTURE(step);
        const auto& changes = restored_groups(step);
        REQUIRE(changes.size() == 2);
        CHECK(changes.back() == GroupsDelta{.removed = {1}, .size_modified = 1});
        CHECK(group0_direct == GroupWakes{{start, true}});
        CHECK(group0_saved == GroupWakes{{start, true}});
        // The dropped one is cleared once the writer has ended (END-10).
        CHECK(group1_saved == GroupWakes{{start, true}, {start + 1us, false}});
    }
}

TEST_CASE("a dropped set left as a gap or not given again loses its members (TIME-7, TYPE-16, END-10)") {
    const auto& gap = restored_groups(3);
    REQUIRE(gap.size() == 2);
    CHECK(gap.back() == GroupsDelta{.removed = {0}});
    CHECK(group0_saved == GroupWakes{{start, true}, {start + 1us, false}});
    CHECK(group1_saved == GroupWakes{{start, true}});

    const auto& dropped = restored_groups(4);
    REQUIRE(dropped.size() == 2);
    CHECK(dropped.back() == GroupsDelta{.removed = {0, 1}, .size_modified = 0});
    CHECK(group0_saved == GroupWakes{{start, true}, {start + 1us, false}});
    CHECK(group1_saved == GroupWakes{{start, true}, {start + 1us, false}});

    // An assignment to the position has nothing of the old members either.
    const auto& assigned = restored_groups(5);
    REQUIRE(assigned.size() == 2);
    CHECK(assigned.back() == GroupsDelta{.updated = {{0, {.added = {8}, .removed = {7}}}},
                                         .removed = {1},
                                         .size_modified = 1});
}

} // namespace

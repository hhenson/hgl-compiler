// TYPE-11, END-3 and MAP-10 at the boundary between a compiled map's
// lifecycle slots and the dictionary of its published entries.
#include "core_nodes.h"

#include <hglrt/keyed.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <chrono>
#include <cstddef>
#include <optional>
#include <vector>

namespace {

using hglrt::i64;
using hglrt::list;
using hglrt::testing::Dense;
using hglrt_test::replayed;
using hglrt_test::SelectCollection;

using Window = hgraph::TSW<i64, 3, 1>;
using Slots = hgraph::TSD<i64, Window>;

// MAP-10. The lifecycle key remains while the child loses validity.
// Bare SDK invalidation retains the child's samples across the gap.
template <class W>
struct Republish {
    static constexpr auto name = "test::republish";

    static void eval(hgraph::In<"tick", hgraph::TS<i64>> tick, hgraph::Out<hgraph::TSD<i64, W>> out) {
        auto child = out[1];
        if (tick.value() == 0) {
            static_cast<void>(child.base().begin_mutation(out.evaluation_time()).invalidate());
        } else {
            child.push(tick.value());
        }
    }
};

std::vector<list<i64>> snapshots;

struct Observe {
    static constexpr auto name = "test::observe_republished_window";

    static void eval(hgraph::In<"entries", Slots, hgraph::InputValidity::Unchecked> entries) {
        // SET-1, TIME-9: the only child is live and has no value.
        REQUIRE(entries.contains(1));
        if (!entries[1].valid()) {
            CHECK_FALSE(entries.valid());
            snapshots.emplace_back();
            return;
        }
        const auto change = hglrt::fn_delta_value(entries);
        const auto held = hglrt::checked_whole(entries[1]);
        REQUIRE_FALSE(held.empty());
        CHECK(change.updated == hglrt::dict<i64, i64>{{1, held.back()}});
        snapshots.push_back(held);
    }
};

TEST_CASE("a republished window retains its history and reports its new arrival (MAP-10, END-3)") {
    snapshots.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        auto slots = hgraph::wire<Republish<Window>>(wiring, replayed(wiring, Dense<i64>{1, 2, 0, 3, 4}));
        hgraph::wire<Observe>(wiring, hglrt::published_map_entries(wiring, slots.as<Slots>()));
    });
    CHECK(snapshots == std::vector<list<i64>>{{1}, {1, 2}, {}, {1, 2, 3}, {2, 3, 4}});
}

/// What a reader is given of a window in one cycle.
struct WindowTick {
    hglrt::datetime at;
    std::optional<i64> arrival;
    std::optional<i64> removed;
    list<i64> held;
    std::vector<hglrt::datetime> times;

    friend bool operator==(const WindowTick&, const WindowTick&) = default;
};

template <class W>
WindowTick window_tick(const W& window, hglrt::datetime now) {
    WindowTick tick{now, std::nullopt, std::nullopt, {}, {}};
    if (const auto arrival = hglrt::fn_delta_value_checked(window); arrival.has_value()) {
        tick.arrival = *arrival;
    }
    if (const hglrt::result<i64> removed = hglrt::fn_removed_value_checked(window); removed.has_value()) {
        tick.removed = *removed;
    }
    // The values held, whether or not they reach the window's minimum.
    tick.held = hglrt::detail::held(window);
    const hgraph::TSWDataView data = hglrt::detail::viewed(window).data_view();
    for (std::size_t i = 0; i < data.size(); ++i) {
        tick.times.push_back(data.time_at(i));
    }
    return tick;
}

std::vector<WindowTick> source_ticks;
std::vector<WindowTick> copy_ticks;

template <class W>
struct ObserveFull {
    static constexpr auto name = "test::observe_full";

    static void eval(hgraph::In<"entries", hgraph::TSD<i64, W>> entries, hgraph::DateTime now) {
        copy_ticks.push_back(window_tick(entries[1], now));
    }
};

template <class W>
WindowTick last_republished(const Dense<i64>& ticks) {
    using Entries = hgraph::TSD<i64, W>;
    copy_ticks.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, hglrt::datetime) {
        auto slots = hgraph::wire<Republish<W>>(wiring, replayed(wiring, ticks)).template as<Entries>();
        hgraph::wire<ObserveFull<W>>(wiring, hglrt::published_map_entries(wiring, slots));
    });
    REQUIRE_FALSE(copy_ticks.empty());
    return copy_ticks.back();
}

TEST_CASE("a republished full window reports what its arrival displaces (END-9, MAP-10)") {
    using namespace std::chrono_literals;
    using hglrt_test::start;
    const Dense<i64> ticks{10, 20, 0, 30};
    const auto one = last_republished<hgraph::TSW<i64, 1, 1>>(ticks);
    CHECK(one == WindowTick{start + 3us, 30, 20, {30}, {start + 3us}});
    const auto two = last_republished<hgraph::TSW<i64, 2, 1>>(ticks);
    CHECK(two == WindowTick{start + 3us, 30, 10, {20, 30}, {start + 1us, start + 3us}});
    const auto room = last_republished<hgraph::TSW<i64, 3, 1>>(ticks);
    CHECK(room == WindowTick{start + 3us, 30, std::nullopt, {10, 20, 30}, {start, start + 1us, start + 3us}});
}

template <class W>
struct Collect {
    static constexpr auto name = "test::collect_window";

    static void eval(hgraph::In<"tick", hgraph::TS<i64>> tick, hgraph::Out<W> out) { out.push(tick.value()); }
};

/// `Collect`, where a negative reading clears the window and then arrives.
template <class W>
struct ClearAndCollect {
    static constexpr auto name = "test::clear_and_collect_window";

    static void eval(hgraph::In<"tick", hgraph::TS<i64>> tick, hgraph::Out<W> out) {
        const hgraph::Value reading{tick.value() < 0 ? -tick.value() : tick.value()};
        auto mutation = out.base().as_window().begin_mutation(out.evaluation_time());
        if (tick.value() < 0) {
            mutation.clear();
        }
        mutation.push(reading.view());
    }
};

// CTRL-2. Only the endpoint as a whole changes its binding. Its new source
// may hold a coincident arrival or departure, or a gap at the old position.
template <class S>
struct SelectSource {
    static constexpr auto name = "test::select_source";

    static void eval(hgraph::In<"pick", hgraph::TS<i64>> pick,
                     hgraph::In<"left", S, hgraph::InputActivity::Passive> left,
                     hgraph::In<"right", S, hgraph::InputActivity::Passive,
                                hgraph::InputValidity::Unchecked> right,
                     hgraph::Out<hgraph::REF<S>> out) {
        out.set(pick.value() == 1 ? left.base().reference() : right.base().reference());
    }
};

/// The cycle in which the copy that `ObserveBoth` reads first follows its source.
hglrt::datetime copied_from;

/// A continuing entry whose storage is new from `copied_from` on.
template <class W>
struct Materialize {
    static constexpr auto name = "test::materialize_window";

    static void eval(hgraph::In<"source", W> source, hgraph::DateTime now, hgraph::Out<W> out) {
        if (now == copied_from) {
            hglrt::keyed_detail::publish_map_entry(out.base(), source.base());
        } else if (now > copied_from) {
            hglrt::keyed_detail::forward_map_entry(out.base(), source.base());
        }
    }
};

template <class W>
struct ObserveBoth {
    static constexpr auto name = "test::observe_both_windows";

    static void eval(hgraph::In<"source", W> source, hgraph::In<"copy", W> copy, hgraph::DateTime now) {
        if (now < copied_from) {
            return;
        }
        source_ticks.push_back(window_tick(source, now));
        copy_ticks.push_back(window_tick(copy, now));
        CHECK(hglrt::fn_modified(source) == hglrt::fn_modified(copy));
        CHECK(hglrt::fn_all_valid(source) == hglrt::fn_all_valid(copy));
    }
};

using Left = std::vector<std::optional<i64>>;

/// What left the copy in each cycle.
Left left_copy() {
    Left left;
    for (const auto& tick : copy_ticks) {
        left.push_back(tick.removed);
    }
    return left;
}

/// Record the window that `Writer` makes of `ticks` beside what `copy` makes of
/// it, from the cycle `from` on.
template <class W, class Writer, class Copy>
void observe_copy(const Dense<i64>& ticks, hglrt::datetime from, Copy copy) {
    source_ticks.clear();
    copy_ticks.clear();
    copied_from = from;
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, hglrt::datetime) {
        auto source = hgraph::wire<Writer>(wiring, replayed(wiring, ticks)).template as<W>();
        hgraph::wire<ObserveBoth<W>>(wiring, source, copy(wiring, source));
    });
    REQUIRE_FALSE(copy_ticks.empty());
    CHECK(copy_ticks.front().at == from);
}

/// Observe a copy of the window that starts in fresh storage at `from`.
template <class W, class Writer>
void materialize(const Dense<i64>& ticks, hglrt::datetime from) {
    observe_copy<W, Writer>(ticks, from, [](hgraph::Wiring& wiring, hgraph::Port<W> source) {
        return hgraph::wire<Materialize<W>>(wiring, source).template as<W>();
    });
}

/// Observe a copy that follows another window first, and that of `ticks` from
/// the fourth cycle on.
template <class W>
void switch_to(const Dense<i64>& ticks) {
    using namespace std::chrono_literals;
    observe_copy<W, Collect<W>>(
        ticks, hglrt_test::start + 3us, [](hgraph::Wiring& wiring, hgraph::Port<W> source) {
            const Dense<i64> before{std::nullopt, std::nullopt, 1};
            const Dense<i64> picks{std::nullopt, std::nullopt, 1, 2};
            auto other = hgraph::wire<Collect<W>>(wiring, replayed(wiring, before)).template as<W>();
            auto choice = hgraph::wire<SelectSource<W>>(wiring, replayed(wiring, picks), other, source);
            return hglrt::keyed_map_child_result<true>(wiring, choice.template as<W>());
        });
}

/// Copy the window of `ticks` from the cycle `from` on, check that the copy is
/// its source to the end, and give what left the copy in each cycle.
template <class W>
Left departures(const Dense<i64>& ticks, hglrt::datetime from) {
    materialize<W, Collect<W>>(ticks, from);
    CHECK(copy_ticks == source_ticks);
    return left_copy();
}

TEST_CASE("the first copy of a followed window keeps the cycle's departure (END-9, TYPE-11, MAP-10)") {
    using namespace std::chrono_literals;
    using hglrt_test::start;
    using One = hgraph::TSW<i64, 1, 1>;
    using Two = hgraph::TSW<i64, 2, 1>;
    using Timed = hgraph::TSWDuration<i64, 2, 0>;
    const Dense<i64> four{10, 20, 30, 40};
    SUBCASE("a count window's displacement") {
        CHECK(departures<One>(four, start + 2us) == Left{20, 30});
        CHECK(departures<Two>(four, start + 2us) == Left{10, 20});
    }
    SUBCASE("a count window with room") {
        CHECK(departures<Window>(four, start + 2us) == Left{std::nullopt, 10});
    }
    SUBCASE("an expiry with an arrival") {
        CHECK(departures<Timed>(Dense<i64>{10, 20, std::nullopt, 30}, start + 3us) == Left{10, 20, 30});
    }
    SUBCASE("a duration window with no expiry yet") {
        CHECK(departures<Timed>(Dense<i64>{10, 20, 30}, start + 2us) == Left{std::nullopt, 10, 20, 30});
    }
    SUBCASE("an expiry alone") {
        CHECK(departures<Timed>(Dense<i64>{10}, start + 3us) == Left{10});
        CHECK(departures<Timed>(Dense<i64>{10, 20}, start + 3us) == Left{10, 20});
        CHECK(departures<Timed>(Dense<i64>{10, 20, 21, std::nullopt, 40}, start + 3us) == Left{10, 20, 21, 40});
    }
}

TEST_CASE("a switch to a window hides what left it in that cycle (CTRL-2, TYPE-11, END-9)") {
    using Two = hgraph::TSW<i64, 2, 1>;
    using Timed = hgraph::TSWDuration<i64, 2, 0>;
    list<i64> held;
    Left later;
    SUBCASE("a displacement") {
        switch_to<Two>(Dense<i64>{10, 20, std::nullopt, 30, 40});
        held = {20, 30};
        later = {std::nullopt, 20};
    }
    SUBCASE("an expiry alone") {
        switch_to<Timed>(Dense<i64>{10, 20});
        held = {20};
        later = {std::nullopt, 20};
    }
    SUBCASE("an expiry with an arrival") {
        switch_to<Timed>(Dense<i64>{10, 20, std::nullopt, 30});
        held = {20, 30};
        later = {std::nullopt, 20, 30};
    }
    // A reader that follows the source has the departure.
    CHECK(source_ticks.front().removed == 10);
    CHECK_FALSE(copy_ticks.front().arrival.has_value());
    CHECK(copy_ticks.front().held == held);
    CHECK(left_copy() == later);
}

TEST_CASE("a window cleared as it is first copied brings nothing back (END-4, END-9, MAP-10)") {
    using namespace std::chrono_literals;
    using hglrt_test::start;
    SUBCASE("a full count window") {
        using Two = hgraph::TSW<i64, 2, 1>;
        materialize<Two, ClearAndCollect<Two>>(Dense<i64>{10, 20, std::nullopt, -30}, start + 3us);
    }
    SUBCASE("a duration window due to expire its oldest sample") {
        using Timed = hgraph::TSWDuration<i64, 2, 0>;
        materialize<Timed, ClearAndCollect<Timed>>(Dense<i64>{10, 20, std::nullopt, -30}, start + 3us);
    }
    CHECK(copy_ticks.front() == WindowTick{start + 3us, 30, std::nullopt, {30}, {start + 3us}});
}

using Fixed = hgraph::TSL<Window, 2>;

struct FixedWindows {
    static constexpr auto name = "test::fixed_windows";

    static void eval(hgraph::In<"tick", hgraph::TS<i64>> tick, hgraph::Out<Fixed> out) {
        if (tick.value() == 0) {
            hglrt::window_invalidate(out[0]);
            hglrt::window_invalidate(out[1]);
            static_cast<void>(out.base().begin_mutation(out.evaluation_time()).invalidate());
        } else {
            out[0].push(tick.value());
            out[1].push(-tick.value());
        }
    }
};

struct ObserveFixed {
    static constexpr auto name = "test::observe_fixed_windows";

    static void eval(hgraph::In<"values", Fixed> values) {
        snapshots.push_back(hglrt::checked_whole(values[0]));
        snapshots.push_back(hglrt::checked_whole(values[1]));
    }
};

TEST_CASE("a forwarded fixed result discards its windows on withdrawal (END-4, END-9, MAP-10)") {
    snapshots.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        auto values = hgraph::wire<FixedWindows>(wiring, replayed(wiring, Dense<i64>{1, 2, 0, 3}));
        auto copy = hgraph::wire<hglrt::keyed_detail::MapChildForward<Fixed>>(wiring, values.as<Fixed>());
        hgraph::wire<ObserveFixed>(wiring, copy.as<Fixed>());
    });
    CHECK(snapshots == std::vector<list<i64>>{{1}, {-1}, {1, 2}, {-1, -2}, {3}, {-3}});
}

using Rows = hgraph::TSD<i64, Fixed>;

struct RowTicks {
    static constexpr auto name = "test::row_ticks";

    static void eval(hgraph::In<"tick", hgraph::TS<i64>> tick, hgraph::Out<Rows> out) {
        if (tick.value() < 0) {
            static_cast<void>(out.erase(1));
        } else if (tick.value() == 0) {
            hglrt::window_invalidate(out[1][0]);
        } else {
            out[1][0].push(tick.value());
            out[1][1].push(i64{9});
        }
    }
};

struct ObserveRows {
    static constexpr auto name = "test::observe_rows";

    static void eval(hgraph::In<"rows", Rows> rows) {
        if (!rows.contains(1)) {
            CHECK(rows.structure_modified());
            snapshots.emplace_back();
            return;
        }
        const auto row = rows[1];
        REQUIRE(row[1].valid());
        if (row[0].valid()) {
            snapshots.push_back(hglrt::checked_whole(row[0]));
            REQUIRE_FALSE(snapshots.back().empty());
            CHECK(hglrt::fn_delta_value(row[0]) == snapshots.back().back());
        } else {
            CHECK_FALSE(row[1].modified());
            snapshots.emplace_back();
        }
    }
};

TEST_CASE("a forwarded dictionary distinguishes position withdrawal from key removal (END-4, MAP-10)") {
    snapshots.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        auto rows = hgraph::wire<RowTicks>(wiring, replayed(wiring, Dense<i64>{1, 2, 0, 3, -1, 4}));
        auto copy = hgraph::wire<hglrt::keyed_detail::MapChildForward<Rows>>(wiring, rows.as<Rows>());
        hgraph::wire<ObserveRows>(wiring, copy.as<Rows>());
    });
    CHECK(snapshots == std::vector<list<i64>>{{1}, {1, 2}, {}, {3}, {}, {4}});
}

using Growing = hgraph::TSL<Window>;

struct Positions {
    static constexpr auto name = "test::positions";

    static void eval(hgraph::In<"tick", hgraph::TS<i64>> tick, hgraph::Out<Growing> out) {
        if (!out.valid()) {
            out.resize(1);
        }
        if (tick.value() == 0) {
            out.resize(2);
            hglrt::window_invalidate(out[0]);
            out[1].push(i64{9});
        } else {
            out[0].push(tick.value());
        }
    }
};

struct ObservePositions {
    static constexpr auto name = "test::observe_positions";

    static void eval(hgraph::In<"values", Growing> values) {
        if (values.size() == 2) {
            REQUIRE(values[1].valid());
        } else {
            REQUIRE(values.size() == 1);
        }
        if (!values[0].valid()) {
            snapshots.emplace_back();
            return;
        }
        snapshots.push_back(hglrt::checked_whole(values[0]));
        CHECK(hglrt::has_delta(values[0]) == (snapshots.size() == 3));
    }
};

std::vector<list<i64>> switch_positions(const Dense<i64>& ticks) {
    snapshots.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, hglrt::datetime) {
        auto left = hgraph::wire<Positions>(wiring, replayed(wiring, Dense<i64>{10}));
        auto right = hgraph::wire<Positions>(wiring, replayed(wiring, ticks));
        auto choice = hgraph::wire<SelectSource<Growing>>(
            wiring, replayed(wiring, Dense<i64>{1, 2}), left.as<Growing>(), right.as<Growing>());
        auto copy = hglrt::keyed_map_child_result<true>(wiring, choice.as<Growing>());
        hgraph::wire<ObservePositions>(wiring, copy);
    });
    return snapshots;
}

TEST_CASE("a forwarded growing list samples every window on rebind (TYPE-11, CTRL-2, END-3)") {
    CHECK(switch_positions(Dense<i64>{20, 40, 50}) == std::vector<list<i64>>{{10}, {20, 40}, {20, 40, 50}});
    CHECK(switch_positions(Dense<i64>{20, 0, 50}) == std::vector<list<i64>>{{10}, {}, {50}});
}

using TimedRows = hgraph::TSD<i64, hgraph::TSL<hgraph::TSWDuration<i64, 2, 0>, 2>>;

struct TimedRowTicks {
    static constexpr auto name = "test::timed_row_ticks";

    static void eval(hgraph::In<"tick", hgraph::TS<i64>> tick, hgraph::Out<TimedRows> out) {
        if (tick.value() == 0) {
            // Keep the first key with no valid row. The second row
            // remains live with a gap where its old window was.
            static_cast<void>(out[1]);
            out[2][1].push(i64{9});
        } else {
            out[1][0].push(tick.value());
            out[2][0].push(tick.value());
        }
    }
};

std::vector<hglrt::datetime> row_ticks;

struct ObserveTimedRows {
    static constexpr auto name = "test::observe_timed_rows";

    static void eval(hgraph::In<"rows", TimedRows> rows, hgraph::DateTime now) {
        row_ticks.push_back(now);
        REQUIRE(rows.contains(1));
        REQUIRE(rows.contains(2));
        if (now == hglrt_test::start) {
            CHECK(rows[1][0].valid());
            CHECK(rows[2][0].valid());
        } else {
            CHECK_FALSE(rows[1].valid());
            CHECK_FALSE(rows[2][0].valid());
            CHECK(rows[1][0].empty());
            CHECK(rows[2][0].empty());
            CHECK(rows[2][1].valid());
        }
    }
};

TEST_CASE("a sampled gap drops the old duration window and its expiry (CTRL-2, END-4, END-9, MAP-10)") {
    using namespace std::chrono_literals;
    using hglrt_test::start;
    row_ticks.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        auto left = hgraph::wire<TimedRowTicks>(wiring, replayed(wiring, Dense<i64>{10}));
        auto right = hgraph::wire<TimedRowTicks>(wiring, replayed(wiring, Dense<i64>{std::nullopt, 0}));
        auto choice = hgraph::wire<SelectSource<TimedRows>>(
            wiring, replayed(wiring, Dense<i64>{1, 2}), left.as<TimedRows>(), right.as<TimedRows>());
        auto copy = hglrt::keyed_map_child_result<true>(wiring, choice.as<TimedRows>());
        hgraph::wire<ObserveTimedRows>(wiring, copy);
    });
    CHECK(row_ticks == std::vector<hglrt::datetime>{start, start + 1us, start + 4us});
}

using WindowRow = hgraph::TSB<"WindowRow", hgraph::Field<"prices", Window>>;
using WindowRows = hgraph::TSL<WindowRow>;

struct BundleRows {
    static constexpr auto name = "test::bundle_rows";

    static void eval(hgraph::In<"tick", hgraph::TS<i64>> tick, hgraph::Out<WindowRows> out) {
        if (!out.valid()) {
            out.resize(2);
        }
        const auto first = out[0];
        if (tick.value() == 0) {
            static_cast<void>(first.base().begin_mutation(out.evaluation_time()).invalidate());
        } else {
            first.field<"prices">().push(tick.value());
        }
        out[1].field<"prices">().push(tick.value());
    }
};

std::vector<std::vector<std::size_t>> removed_rows;

struct ObserveBundleRows {
    static constexpr auto name = "test::observe_bundle_rows";

    static void eval(hgraph::In<"rows", WindowRows> rows) {
        REQUIRE(rows.size() == 2);
        CHECK(rows[1].valid());
        removed_rows.emplace_back();
        for (const auto index : rows.removed_positions()) {
            removed_rows.back().push_back(index);
        }
        if (removed_rows.size() == 2) {
            CHECK_FALSE(rows[0].valid());
            CHECK(rows[0].field<"prices">().empty());
        }
    }
};

TEST_CASE("discarding a bundle's window preserves its list removal (TYPE-16c, CTRL-2, END-4, MAP-10)") {
    for (bool rebind : {false, true}) {
        CAPTURE(rebind);
        removed_rows.clear();
        (void)hglrt::testing::run([rebind](hgraph::Wiring& wiring, hglrt::datetime) {
            auto rows = hgraph::wire<BundleRows>(wiring, replayed(wiring, Dense<i64>{2, 0}));
            if (rebind) {
                auto left = hgraph::wire<BundleRows>(wiring, replayed(wiring, Dense<i64>{1}));
                auto choice = hgraph::wire<SelectSource<WindowRows>>(
                    wiring, replayed(wiring, Dense<i64>{1, 2}), left.as<WindowRows>(), rows.as<WindowRows>());
                auto copy = hglrt::keyed_map_child_result<true>(wiring, choice.as<WindowRows>());
                hgraph::wire<ObserveBundleRows>(wiring, copy);
            } else {
                auto copy = hgraph::wire<hglrt::keyed_detail::MapChildForward<WindowRows>>(
                    wiring, rows.as<WindowRows>());
                hgraph::wire<ObserveBundleRows>(wiring, copy.as<WindowRows>());
            }
        });
        CHECK(removed_rows == std::vector<std::vector<std::size_t>>{{}, {0}});
    }
}

using Mixed = hgraph::TSB<"Mixed", hgraph::Field<"outside", Window>, hgraph::Field<"own", Window>,
                          hgraph::Field<"positions", hgraph::TSL<Window>>>;
using MixedSlots = hgraph::TSD<i64, Mixed>;

// TYPE-11. The child passes on a sample of an existing window and
// publishes two arrivals of its own in the very same entry.
struct Mix {
    static constexpr auto name = "test::mixed_window_child";

    static void eval(hgraph::In<"tick", hgraph::TS<i64>> tick,
                     hgraph::In<"outside", Window, hgraph::InputValidity::Unchecked> outside,
                     hgraph::Out<MixedSlots> out) {
        const bool joining = !out.contains(1);
        auto child = out[1];
        if (joining && outside.valid()) {
            hgraph::reconcile_current_state(child.field<"outside">().base(), outside.base(),
                                            {.scope = hgraph::TSCurrentReconcileScope::Sample});
        } else if (outside.modified()) {
            hgraph::forward_delta(child.field<"outside">().base(), outside.base());
        }
        child.field<"own">().push(tick.value());
        auto positions = child.field<"positions">();
        if (joining) {
            positions.resize(2);
        }
        positions[1].push(tick.value() + 1);
    }
};

struct MixedTick {
    list<i64> held;
    std::optional<i64> outside;
    i64 own;

    friend bool operator==(const MixedTick&, const MixedTick&) = default;
};

std::vector<MixedTick> observed;

struct ObserveMixed {
    static constexpr auto name = "test::observe_mixed_windows";

    static void eval(hgraph::In<"entries", MixedSlots> entries) {
        REQUIRE(entries.contains(1));
        const auto child = entries[1];
        const auto outside = child.field<"outside">();
        const auto own = hglrt::fn_delta_value(child.field<"own">());
        const auto positions = child.field<"positions">();
        REQUIRE(positions.size() == 2);
        CHECK_FALSE(positions[0].valid());
        CHECK(hglrt::fn_delta_value(positions[1]) == own + 1);
        std::optional<i64> arrival;
        if (hglrt::has_delta(outside)) {
            arrival = hglrt::fn_delta_value(outside);
        }
        observed.push_back({outside.valid() ? hglrt::checked_whole(outside) : list<i64>{}, arrival, own});
    }
};

std::vector<MixedTick> mixed(const Dense<i64>& ticks, const Dense<i64>& values) {
    observed.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, hglrt::datetime) {
        auto outside = hgraph::wire<Collect<Window>>(wiring, replayed(wiring, values));
        auto slots = hgraph::wire<Mix>(wiring, replayed(wiring, ticks), outside.as<Window>());
        hgraph::wire<ObserveMixed>(wiring, hglrt::published_map_entries(wiring, slots.as<MixedSlots>()));
    });
    return observed;
}

TEST_CASE("a map distinguishes samples from arrivals in one child result (TYPE-11, END-3)") {
    const Dense<i64> late{std::nullopt, std::nullopt, std::nullopt, 40, 50};
    CHECK(mixed(late, Dense<i64>{1, 2, 3, std::nullopt, 4}) ==
          std::vector<MixedTick>{{{1, 2, 3}, std::nullopt, 40}, {{2, 3, 4}, 4, 50}});
    CHECK(mixed(late, Dense<i64>{1, 2, 3, 4, 5}) ==
          std::vector<MixedTick>{{{2, 3, 4}, std::nullopt, 40}, {{3, 4, 5}, 5, 50}});
    CHECK(mixed(Dense<i64>{10, 20, 30}, Dense<i64>{std::nullopt, 2, 3}) ==
          std::vector<MixedTick>{{{}, std::nullopt, 10}, {{2}, 2, 20}, {{2, 3}, 3, 30}});
}

} // namespace

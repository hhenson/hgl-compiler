// TYPE-11, END-3 and MAP-10 at the boundary between a compiled map's
// lifecycle slots and the dictionary of its published entries.
#include "core_nodes.h"

#include <hglrt/keyed.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <optional>
#include <vector>

namespace {

using hglrt::i64;
using hglrt::list;
using hglrt::testing::Dense;
using hglrt_test::replayed;

using Window = hgraph::TSW<i64, 3, 1>;
using Slots = hgraph::TSD<i64, Window>;

// MAP-10. The lifecycle key remains while the child loses validity.
// Bare SDK invalidation retains the child's samples across the gap.
struct Republish {
    static constexpr auto name = "test::republish";

    static void eval(hgraph::In<"tick", hgraph::TS<i64>> tick, hgraph::Out<Slots> out) {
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

    static void eval(hgraph::In<"entries", Slots> entries) {
        const auto change = hglrt::fn_delta_value(entries);
        if (!entries.contains(1)) {
            CHECK(change.removed == hglrt::set<i64>{1});
            snapshots.emplace_back();
            return;
        }
        const auto held = hglrt::window_value(entries[1]);
        REQUIRE_FALSE(held.empty());
        CHECK(change.updated == hglrt::dict<i64, i64>{{1, held.back()}});
        snapshots.push_back(held);
    }
};

TEST_CASE("a republished window retains its history and reports its new arrival (MAP-10, END-3)") {
    snapshots.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        auto slots = hgraph::wire<Republish>(wiring, replayed(wiring, Dense<i64>{1, 2, 0, 3, 4}));
        hgraph::wire<Observe>(wiring, hglrt::published_map_entries(wiring, slots.as<Slots>()));
    });
    CHECK(snapshots == std::vector<list<i64>>{{1}, {1, 2}, {}, {1, 2, 3}, {2, 3, 4}});
}

using Mixed = hgraph::TSB<"Mixed", hgraph::Field<"outside", Window>, hgraph::Field<"own", Window>,
                          hgraph::Field<"positions", hgraph::TSL<Window>>>;
using MixedSlots = hgraph::TSD<i64, Mixed>;

struct Collect {
    static constexpr auto name = "test::outside_window";

    static void eval(hgraph::In<"tick", hgraph::TS<i64>> tick, hgraph::Out<Window> out) {
        out.push(tick.value());
    }
};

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
        observed.push_back({outside.valid() ? hglrt::window_value(outside) : list<i64>{}, arrival, own});
    }
};

std::vector<MixedTick> mixed(const Dense<i64>& ticks, const Dense<i64>& values) {
    observed.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, hglrt::datetime) {
        auto outside = hgraph::wire<Collect>(wiring, replayed(wiring, values));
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

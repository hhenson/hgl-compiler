// MAP-7, MAP-10, SET-1, TIME-7, TIME-9: the dictionary of a map's entries
// while some of its children have no value.
#include "core_nodes.h"

#include <hglrt/key_forwards.h>
#include <hglrt/keyed.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <optional>
#include <vector>

namespace {

using hglrt::i64;
using hglrt::testing::Dense;
using hglrt_test::replayed;

using Slots = hgraph::TSD<i64, hgraph::TS<i64>>;

/// The lifecycle slots of a compiled map with the children 1 and 2.
struct Children {
    static constexpr auto name = "test::children";

    static void eval(hgraph::In<"tick", hgraph::TS<i64>> tick, hgraph::Out<Slots> out) {
        switch (tick.value()) {
        case 0: // Both start and publish nothing.
            static_cast<void>(out[1]);
            static_cast<void>(out[2]);
            break;
        case 1: // The first publishes.
            out[1].set(i64{4});
            break;
        case 2: // The first stops.
            static_cast<void>(out.erase(1));
            break;
        default: // The second stops, having published nothing.
            static_cast<void>(out.erase(2));
        }
    }
};

struct Seen {
    bool valid;
    std::vector<i64> keys;
    std::vector<i64> values;
    bool operator==(const Seen&) const = default;
};
std::vector<Seen> seen;
std::vector<bool> wakes;

struct Observe {
    static constexpr auto name = "test::observe_entries";

    static void eval(hgraph::In<"entries", Slots, hgraph::InputValidity::Unchecked> entries,
                     [[maybe_unused]] hgraph::In<"keys", hgraph::TSS<i64>, hgraph::InputValidity::Unchecked> keys) {
        Seen now{.valid = entries.valid(), .keys = {}, .values = {}};
        for (const i64 key : {1, 2}) {
            if (entries.contains(key)) {
                now.keys.push_back(key);
                if (entries[key].valid()) {
                    now.values.push_back(entries[key].value());
                }
            }
        }
        seen.push_back(now);
    }
};

struct ObserveWhole {
    static constexpr auto name = "test::observe_whole";

    static void eval(hgraph::In<"entries", Slots, hgraph::InputValidity::Unchecked> entries) {
        wakes.push_back(entries.modified());
    }
};

TEST_CASE("a map's key is there while its child is, and its value once the child has one (MAP-10, SET-1, TIME-9)") {
    seen.clear();
    wakes.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        auto children = hgraph::wire<Children>(wiring, replayed(wiring, Dense<i64>{0, 1, 2, 3}));
        auto entries = hglrt::published_map_entries(wiring, children.as<Slots>());
        hgraph::wire<Observe>(wiring, entries, hglrt::wire_keys_dict_K__V_(wiring, entries));
        hgraph::wire<ObserveWhole>(wiring, entries);
    });
    CHECK(seen == std::vector<Seen>{
                      {false, {1, 2}, {}},
                      {true, {1, 2}, {4}},
                      {false, {2}, {}},
                      {true, {}, {}},
                  });
    // TIME-3, TIME-9: no wake for the start. The last value to leave wakes
    // the reader without a tick, and the empty dictionary is a value.
    CHECK(wakes == std::vector<bool>{true, false, true});
}

/// Two children that publish, then clear in turn. The first publishes again,
/// and the second stops with no value to lose.
struct Clears {
    static constexpr auto name = "test::clearing_children";

    static void eval(hgraph::In<"tick", hgraph::TS<i64>> tick, hgraph::Out<Slots> out) {
        switch (tick.value()) {
        case 0:
            out[1].set(i64{7});
            out[2].set(i64{9});
            break;
        case 1:
            hglrt::fn_invalidate(out[1]);
            break;
        case 2:
            hglrt::fn_invalidate(out[2]);
            break;
        case 3:
            out[1].set(i64{8});
            break;
        default:
            static_cast<void>(out.erase(2));
        }
    }
};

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

using Both = hgraph::TSL<Slots, 2>;
i64 key_ticks_seen = 0;

struct ObserveKeyTicks {
    static constexpr auto name = "test::observe_key_ticks";

    static void eval(hgraph::In<"ticks", hgraph::SIGNAL, hgraph::InputValidity::Unchecked>) { ++key_ticks_seen; }
};

TEST_CASE("a copy of a list that loses its value keeps the keys in it with no key tick (SET-1, END-5)") {
    key_ticks_seen = 0;
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        auto children = hgraph::wire<Clears>(wiring, replayed(wiring, Dense<i64>{0, 1, 2, 3, 4}));
        auto entries = hglrt::published_map_entries(wiring, children.as<Slots>());
        const hgraph::Port<Both> both{
            wiring, hgraph::WiringPortRef::structural_source(hgraph::schema_descriptor<Both>::ts_meta(),
                                                             {entries.erased(), entries.erased()})};
        auto copy = hglrt::keyed_detail::parts_result(wiring, both);
        hgraph::wire<ObserveKeyTicks>(wiring, hglrt::key_ticks::KeyTicks<Both>::of(wiring, copy));
    });
    // The keys come with the first values, and one goes as its child stops.
    CHECK(key_ticks_seen == 2);
}

} // namespace

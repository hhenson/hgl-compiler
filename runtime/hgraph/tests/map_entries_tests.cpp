// MAP-7, MAP-10, SET-1, TIME-7, TIME-9: the dictionary of a map's entries
// while some of its children have no value.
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

// The mapped children and readers shared by the map entry unit and integration tests.
#pragma once

#include "core_nodes.h"

#include <hglrt/keyed.h>

#include <hgraph/types/generated.h>

#include <vector>

namespace hglrt_map_entries_test {

using hglrt::i64;
using Slots = hgraph::TSD<i64, hgraph::TS<i64>>;

struct Seen {
    bool valid;
    std::vector<i64> keys;
    std::vector<i64> values;
    bool operator==(const Seen&) const = default;
};
inline std::vector<Seen> seen;
inline std::vector<bool> wakes;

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

} // namespace hglrt_map_entries_test

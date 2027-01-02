// EXPR-9, EXPR-15, EXPR-17, SET-1, TIME-3, TIME-9: the growing list and the
// dictionary made of connections, and a fixed list with an element replaced.
#include "core_nodes.h"
#include "../src/list_growth.h"
#include "../src/map_entries.h"

#include <hglrt/made.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>
#include <hgraph/types/time_series/output_mutation.h>

#include <algorithm>
#include <optional>
#include <string>
#include <vector>

namespace {

using hglrt::i64;
using hglrt::testing::Dense;
using hglrt_test::replayed;

using Item = hgraph::TS<i64>;
using Grown = hgraph::TSL<Item>;
using Entries = hgraph::TSD<i64, Item>;

/// A connection that gives each value that is not below zero, and loses its
/// value at one that is.
struct Clearing {
    static constexpr auto name = "test::clearing";

    static void eval(hgraph::In<"value", Item> value, hgraph::Out<Item> out) {
        if (value.value() < 0) {
            hglrt::fn_invalidate(out);
        } else {
            out.set(value.value());
        }
    }
};

/// What a reader of a collection sees in a cycle: whether it is valid and
/// has ticked, how many children it has, and the values they hold.
struct Seen {
    bool valid;
    bool modified;
    std::size_t size;
    std::vector<i64> values;
    bool operator==(const Seen&) const = default;
};
std::vector<Seen> seen;

struct ObserveList {
    static constexpr auto name = "test::observe_list";

    static void eval(hgraph::In<"items", Grown, hgraph::InputValidity::Unchecked> items) {
        Seen now{.valid = items.valid(), .modified = items.modified(), .size = items.size(), .values = {}};
        for (std::size_t at = 0; at < items.size(); ++at) {
            if (items[at].valid()) {
                now.values.push_back(items[at].value());
            }
        }
        seen.push_back(now);
    }
};

// MAP-6, MAP-10, TYPE-16: one change per cycle after the initial sample.
constexpr std::size_t width = 2000;
struct Sweep {
    static constexpr auto name = "test::sweep";
    static void eval(hgraph::In<"step", Item> step, hgraph::Out<Grown> out) {
        if (step.value() == 0) {
            out.resize(width);
            for (std::size_t i = 0; i < width; ++i) {
                out[i].set(i64{1});
            }
        } else {
            // Exclude the initial sample and count the next width edits.
            if (step.value() == 1) {
                hglrt::detail::copy_visits() = {};
            }
            out[static_cast<std::size_t>(step.value() - 1)].set(i64{7});
        }
    }
};

std::vector<std::size_t> edits;
struct ObserveSweep {
    static constexpr auto name = "test::observe_sweep";
    static void eval(hgraph::In<"items", Grown> items) {
        for (const auto& [index, item] : items.modified_items()) {
            static_cast<void>(item);
            if (items[index].value() == 7) {
                edits.push_back(index);
            }
        }
    }
};

TEST_CASE("a positional map copies a sparse sweep in order (MAP-6, MAP-10, TYPE-16)") {
    edits.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        Dense<i64> steps;
        for (std::size_t i = 0; i <= width; ++i) {
            steps.emplace_back(static_cast<i64>(i));
        }
        const auto children = hgraph::wire<Sweep>(wiring, replayed(wiring, steps)).as<Grown>();
        hgraph::wire<ObserveSweep>(wiring, hglrt::published_map_positions(wiring, children));
    });
    // Each pass must inspect one position per edit, even though a full
    // scan would produce exactly the same output delta (MAP-6, MAP-10).
    const auto visits = hglrt::detail::copy_visits();
    CHECK(visits.withdrawals == width);
    CHECK(visits.vacancies == width);
    REQUIRE(edits.size() == width);
    for (std::size_t i = 0; i < width; ++i) {
        CHECK(edits[i] == i);
    }
}

using Rows = hgraph::TSL<Grown>;
constexpr std::size_t row_count = 500;

// TIME-7, END-5: after the first sample each cycle writes one row, and then each
// row but the last loses its value, one in a cycle.
struct SweepRows {
    static constexpr auto name = "test::sweep_rows";
    static void eval(hgraph::In<"step", Item> step, hgraph::Out<Rows> out) {
        const auto at = static_cast<std::size_t>(step.value());
        if (at == 0) {
            out.resize(row_count);
            for (std::size_t i = 0; i < row_count; ++i) {
                auto row = out[i];
                row.resize(1);
                row[0].set(i64{1});
            }
            return;
        }
        if (at == 1) {
            hglrt::detail::copy_visits() = {};
        }
        if (at <= row_count) {
            auto row = out[at - 1];
            row[0].set(i64{7});
        } else {
            const auto row = out[at - row_count - 1];
            hglrt::fn_invalidate(row[0]);
        }
    }
};

std::vector<std::size_t> valued_rows;
struct ObserveRows {
    static constexpr auto name = "test::observe_rows";
    static void eval(hgraph::In<"items", Rows> items, hgraph::In<"step", Item> step) {
        // Look at the last cycle alone, so that the reader adds no work.
        if (step.value() == static_cast<i64>(2 * row_count - 1)) {
            for (std::size_t i = 0; i < items.size(); ++i) {
                if (items[i].valid()) {
                    valued_rows.push_back(i);
                }
            }
        }
    }
};

TEST_CASE("a positional map copies list rows by what changed (MAP-6, TIME-7, END-5)") {
    valued_rows.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        Dense<i64> steps;
        for (std::size_t i = 0; i < 2 * row_count; ++i) {
            steps.emplace_back(static_cast<i64>(i));
        }
        const auto step = replayed(wiring, steps);
        const auto children = hgraph::wire<SweepRows>(wiring, step).as<Rows>();
        hgraph::wire<ObserveRows>(wiring, hglrt::published_map_positions(wiring, children), step);
    });
    // Every probe counts: at most the row and its one item for each edit and
    // each loss. A scan of the rows would be `row_count` times as many.
    const auto visits = hglrt::detail::copy_visits();
    CHECK(visits.withdrawals >= 2 * row_count - 1);
    CHECK(visits.withdrawals <= 4 * row_count);
    CHECK(visits.vacancies <= 4 * row_count);
    CHECK(valued_rows == std::vector<std::size_t>{row_count - 1});
}

struct ObserveEntries {
    static constexpr auto name = "test::observe_entries";

    static void eval(hgraph::In<"entries", Entries, hgraph::InputValidity::Unchecked> entries,
                     [[maybe_unused]] hgraph::In<"tick", Item> tick) {
        Seen now{.valid = entries.valid(), .modified = entries.modified(), .size = entries.size(), .values = {}};
        for (const i64 key : {1, 2}) {
            if (entries.contains(key) && entries[key].valid()) {
                now.values.push_back(entries[key].value());
            }
        }
        seen.push_back(now);
    }
};

/// Two connections: one that gives a value, then none, and then loses it, and
/// one that gives its first a cycle later.
hgraph::Port<Item> first(hgraph::Wiring& wiring) {
    return hgraph::wire<Clearing>(wiring, replayed(wiring, Dense<i64>{std::nullopt, 1, std::nullopt, -1}))
        .template as<Item>();
}
hgraph::Port<Item> second(hgraph::Wiring& wiring) {
    return hgraph::wire<Clearing>(wiring, replayed(wiring, Dense<i64>{std::nullopt, std::nullopt, 2, std::nullopt, -1}))
        .template as<Item>();
}

/// What a node sees of the growing list that `build` makes of `first` and
/// `second`: each position has its own validity and ticks.
template <class Build>
void check_follows_each_position(Build build) {
    seen.clear();
    (void)hglrt::testing::run([&build](hgraph::Wiring& wiring, hglrt::datetime) {
        hgraph::wire<ObserveList>(wiring, build(wiring));
    });
    CHECK(seen == std::vector<Seen>{
                      {true, true, 2, {1}},
                      {true, true, 2, {1, 2}},
                      {true, true, 2, {2}},
                      {false, false, 2, {}},
                  });
}

TEST_CASE("a growing list made of connections has each once one is valid, and follows it (EXPR-17, TIME-9)") {
    check_follows_each_position([](hgraph::Wiring& wiring) {
        return hglrt::made_list<Item>(wiring, {first(wiring).erased(), second(wiring).erased()});
    });
}

TEST_CASE("a fixed list taken as an unsized one has its positions, each with its own validity (TYPE-10, TIME-9)") {
    check_follows_each_position([](hgraph::Wiring& wiring) {
        using Fixed = hgraph::TSL<Item, 2>;
        const auto fixed =
            hglrt::detail::structural<Fixed>(wiring, {first(wiring).erased(), second(wiring).erased()});
        return hglrt::unsized_list<Grown, Fixed>(wiring, fixed);
    });
}

TEST_CASE("a growing list made of no connection is the empty list, from the start (EXPR-17, FN-3)") {
    seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        hgraph::wire<ObserveList>(wiring, hglrt::made_list<Item>(wiring, {}));
    });
    CHECK(seen == std::vector<Seen>{{true, true, 0, {}}});
}

TEST_CASE("a dictionary made of connections has its keys from the start, and a value while a child has (EXPR-9, SET-1)") {
    seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        const auto made = hglrt::made_dictionary<i64, Item>(
            wiring, {i64{1}, i64{2}}, {first(wiring).erased(), second(wiring).erased()});
        hgraph::wire<ObserveEntries>(wiring, made, replayed(wiring, Dense<i64>{0, 1, 2, 3, 4}));
    });
    CHECK(seen == std::vector<Seen>{
                      {false, false, 2, {}},
                      {true, true, 2, {1}},
                      {true, true, 2, {1, 2}},
                      {true, true, 2, {2}},
                      {false, false, 2, {}},
                  });
}

TEST_CASE("two keys of one value hold the connection written last (EXPR-9)") {
    seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        const auto one = replayed(wiring, Dense<i64>{5});
        const auto other = replayed(wiring, Dense<i64>{6});
        const auto made = hglrt::made_dictionary<i64, Item>(
            wiring, {i64{1}, i64{2}, i64{1}}, {one.erased(), one.erased(), other.erased()});
        hgraph::wire<ObserveEntries>(wiring, made, replayed(wiring, Dense<i64>{0}));
    });
    CHECK(seen == std::vector<Seen>{{true, true, 2, {6, 5}}});
}

TEST_CASE("an element replaced is counted from the end below zero, and must be in the list (EXPR-3, EXPR-15)") {
    const auto replaced = [](i64 index) {
        seen.clear();
        (void)hglrt::testing::run([index](hgraph::Wiring& wiring, hglrt::datetime) {
            const auto one = replayed(wiring, Dense<i64>{5}).template as<Item>();
            const auto other = replayed(wiring, Dense<i64>{6}).template as<Item>();
            const auto whole =
                hglrt::detail::structural<hgraph::TSL<Item, 2>>(wiring, {one.erased(), one.erased()});
            const auto next = hglrt::replaced_element(whole, index, other);
            hgraph::wire<ObserveList>(wiring, hglrt::made_list<Item>(wiring, {
                                                  hglrt::element_port(next, 0).erased(),
                                                  hglrt::element_port(next, 1).erased(),
                                              }));
        });
        return seen.empty() ? std::vector<i64>{} : seen.front().values;
    };
    CHECK(replaced(1) == std::vector<i64>{5, 6});
    CHECK(replaced(-2) == std::vector<i64>{6, 5});
    CHECK(hglrt_test::code_raised([&] { (void)replaced(2); }) == "value.index_out_of_range");
}

/// A dictionary whose keys come and go with no value, as a map's result can
/// give them (SET-1): `1` has a value from the first cycle, `3` comes with none
/// in the second and goes in the third.
using Row = hgraph::TSD<i64, Item>;
struct SilentKeys {
    static constexpr auto name = "test::silent_keys";

    static void eval(hgraph::In<"tick", Item> tick, hgraph::Out<Row> out) {
        const hgraph::Value three{i64{3}};
        const hgraph::TSOutputView& row = out.base();
        switch (tick.value()) {
        case 0: hgraph::upsert(out, i64{1}, i64{5}); break;
        case 1: hglrt::keyed_detail::hold_key(row, three.view()); break;
        default: hglrt::keyed_detail::drop_key(row, three.view()); break;
        }
    }
};
std::vector<std::vector<i64>> keys_seen;
struct ObserveKeys {
    static constexpr auto name = "test::observe_keys";

    static void eval(hgraph::In<"keys", hgraph::TSS<i64>> keys) {
        std::vector<i64> now;
        for (const i64 key : keys.values()) {
            now.push_back(key);
        }
        std::ranges::sort(now);
        keys_seen.push_back(now);
    }
};
const std::vector<std::vector<i64>> silent_keys{{1}, {1, 3}, {1}};

TEST_CASE("a key that comes or goes with no value is in what is made of its dictionary (SET-1, EXPR-9)") {
    const auto row = [](hgraph::Wiring& wiring) {
        return hgraph::wire<SilentKeys>(wiring, replayed(wiring, Dense<i64>{0, 1, 2})).template as<Row>();
    };
    keys_seen.clear();
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, hglrt::datetime) {
        const auto made = hglrt::made_list<Row>(wiring, {row(wiring).erased()});
        hgraph::wire<ObserveKeys>(wiring, hglrt::wire_keys_dict_K__V_(wiring, hglrt::element_port(made, 0)));
    });
    CHECK(keys_seen == silent_keys);
}

TEST_CASE("a default that is null leaves its field out, and any other is its constant (TYPE-5, UNIT-8)") {
    const auto read = [](std::optional<i64> held) {
        seen.clear();
        (void)hglrt::testing::run([held](hgraph::Wiring& wiring, hglrt::datetime) {
            const auto part = hglrt::left_out<Item, std::optional<i64>>(
                wiring, held, [&](const std::optional<i64>& value) { return hglrt::constant<i64>(wiring, *value); });
            const auto made = hglrt::made_dictionary<i64, Item>(wiring, {i64{1}}, {part.erased()});
            hgraph::wire<ObserveEntries>(wiring, made, replayed(wiring, Dense<i64>{0}));
        });
        return seen;
    };
    CHECK(read(std::nullopt) == std::vector<Seen>{{false, false, 1, {}}});
    CHECK(read(7) == std::vector<Seen>{{true, true, 1, {7}}});
}

} // namespace

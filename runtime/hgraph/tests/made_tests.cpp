// EXPR-9, EXPR-15, EXPR-17, SET-1, TIME-3, TIME-9: the growing list and the
// dictionary made of connections, and a fixed list with an element replaced.
#include "core_nodes.h"

#include <hglrt/made.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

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

TEST_CASE("a growing list made of connections has each once one is valid, and follows it (EXPR-17, TIME-9)") {
    seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        hgraph::wire<ObserveList>(
            wiring, hglrt::made_list<Item>(wiring, {first(wiring).erased(), second(wiring).erased()}));
    });
    CHECK(seen == std::vector<Seen>{
                      {true, true, 2, {1}},
                      {true, true, 2, {1, 2}},
                      {true, true, 2, {2}},
                      {false, false, 2, {}},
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

} // namespace

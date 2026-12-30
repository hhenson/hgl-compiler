// Unit tests of the branches a graph's `if` and `switch` over a connection
// wire beside their own (control.h), each a child graph of hgraph's
// `compiled::switch_`, as the compiler writes them.
#include "core_nodes.h"

#include <hglrt/boundary.h>
#include <hglrt/formatting.h>

#include <hgraph/types/subgraph_wiring.h>

#include <doctest/doctest.h>

#include <array>
#include <chrono>
#include <exception>
#include <functional>
#include <optional>
#include <string>
#include <thread>
#include <utility>
#include <vector>

/// Fails as generated code that wires a child on an HGL source line does.
void fails_while_building_child();

namespace {

using hglrt::i64;
using hglrt::testing::Dense;
using hglrt::testing::Recorded;
using hgraph::Port;
using hgraph::TS;
using namespace std::chrono_literals;

using hglrt_test::start;

/// The branch of `if selected { counted(value) }` while it is selected.
struct Counting {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>> value) {
        return hgraph::wire<hglrt_test::Counted>(wiring, value);
    }
};

/// The branch of no `else` (CTRL-3).
struct Silent {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, [[maybe_unused]] Port<TS<i64>> value) {
        return hglrt::never<TS<i64>>(wiring);
    }
};

/// The branch of no `default`, given the selector first.
struct Failing {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<hgraph::Optional<i64>>> key,
                                 [[maybe_unused]] Port<TS<i64>> value) {
        return hglrt::unmatched<i64, TS<i64>>(wiring, key);
    }
};

/// `switch key { case 1: counted(value) ... }` over the replays of `keys`
/// and `values`, with `other` the branch of the key 2 and `fallback` the
/// `switch`'s default, recorded under the run's key.
template <class Other>
hglrt::testing::Entry switched(Dense<i64> keys, Dense<i64> values,
                               std::optional<hgraph::SwitchBranchGraph> (*fallback)(hgraph::Wiring&)) {
    return [keys, values, fallback](hgraph::Wiring& wiring, hglrt::datetime from) {
        auto key = hgraph::wire<hglrt_test::Replay>(wiring, hglrt::testing::replay_items(keys, from));
        auto value = hgraph::wire<hglrt_test::Replay>(wiring, hglrt::testing::replay_items(values, from));
        std::vector<hgraph::SwitchBranchGraph> branches;
        branches.push_back(
            hgraph::SwitchBranchGraph{hgraph::Value{i64{1}}, hgraph::compile_subgraph<Counting>(wiring)});
        branches.push_back(
            hgraph::SwitchBranchGraph{hgraph::Value{i64{2}}, hgraph::compile_subgraph<Other>(wiring)});
        const std::array<hgraph::WiringPortRef, 1> inputs{value.erased()};
        auto result = Port<TS<i64>>{
            wiring, hglrt::switch_<TS<i64>>(wiring, key, inputs, std::move(branches), fallback(wiring))};
        hgraph::wire<hglrt_test::Record>(wiring, result, hglrt::str{hglrt::testing::run_output});
    };
}

/// A branch that gives the connection wired outside it.
struct Given {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>> value) {
        return hglrt::branch_result(wiring, value);
    }
};

/// `switch key { case 1: value case 2: Other }` over the replays of `keys` and
/// `values`, as the compiler gives its result to a reader outside.
template <class Other>
Port<TS<i64>> sampled(hgraph::Wiring& wiring, Port<TS<i64>> key, Port<TS<i64>> value) {
    std::vector<hgraph::SwitchBranchGraph> branches;
    branches.push_back(hgraph::SwitchBranchGraph{hgraph::Value{i64{1}}, hgraph::compile_subgraph<Given>(wiring)});
    branches.push_back(hgraph::SwitchBranchGraph{hgraph::Value{i64{2}}, hgraph::compile_subgraph<Other>(wiring)});
    const std::array<hgraph::WiringPortRef, 1> inputs{value.erased()};
    const Port<TS<i64>> selection{
        wiring, hgraph::compiled::switch_(wiring, key.erased(), inputs, std::move(branches), std::nullopt)};
    return hglrt::selected_result(wiring, key, selection);
}

template <class Other>
hglrt::testing::Entry sampled_entry(Dense<i64> keys, Dense<i64> values) {
    return [keys, values](hgraph::Wiring& wiring, hglrt::datetime from) {
        auto key = hgraph::wire<hglrt_test::Replay>(wiring, hglrt::testing::replay_items(keys, from));
        auto value = hgraph::wire<hglrt_test::Replay>(wiring, hglrt::testing::replay_items(values, from));
        hgraph::wire<hglrt_test::Record>(wiring, sampled<Other>(wiring, key, value),
                                         hglrt::str{hglrt::testing::run_output});
    };
}

std::optional<hgraph::SwitchBranchGraph> no_default(hgraph::Wiring&) {
    return std::nullopt;
}

std::optional<hgraph::SwitchBranchGraph> failing_default(hgraph::Wiring& wiring) {
    return hgraph::SwitchBranchGraph{{}, hgraph::compile_subgraph<Failing>(wiring), true};
}

/// A branch that returns its boundary input through a node of its own.
struct Forwarding {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>> value) {
        return hglrt::selected_child_result(wiring, value);
    }
};

std::optional<hgraph::SwitchBranchGraph> forwarding_default(hgraph::Wiring& wiring) {
    return hgraph::SwitchBranchGraph{{}, hgraph::compile_subgraph<Forwarding>(wiring)};
}

struct StopTracker {
    bool started = false;
    bool stopped = false;
};

StopTracker* active_tracker = nullptr;

struct TrackedLifecycle {
    static constexpr auto name = "test::tracked_lifecycle";
    static void start(hgraph::DateTime) {
        if (active_tracker != nullptr) {
            active_tracker->started = true;
        }
    }
    static void eval(hgraph::DateTime) {}
    static void stop(hgraph::DateTime) {
        if (active_tracker != nullptr) {
            active_tracker->stopped = true;
        }
    }
};

struct FailingBuildChild {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, [[maybe_unused]] Port<TS<i64>> value) {
        fails_while_building_child();
        return hglrt::never<TS<i64>>(wiring);
    }
};

struct FailingEvalChild {
    static constexpr auto name = "test::failing_eval_child";
    static void eval(hgraph::In<"value", TS<i64>> value, [[maybe_unused]] hgraph::Out<TS<i64>> out) {
        (void)hglrt::floordiv__i64_i64(value.value(), 0);
    }
};

struct EvalFailBranch {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>> value) {
        return hgraph::wire<FailingEvalChild>(wiring, value);
    }
};

using SavedBook = hgraph::TSD<i64, TS<i64>>;
using SavedBooks = hgraph::TSL<SavedBook>;

/// A list of one book, which holds `key`.
struct OneBook {
    static constexpr auto name = "test::one_book";

    static void eval(hgraph::In<"key", TS<i64>> key, hgraph::Out<SavedBooks> out) {
        out.resize(1);
        out[0].set(key.value(), i64{10});
    }
};

/// The books that `pick` names.
struct PickBooks {
    static constexpr auto name = "test::pick_books";

    static void eval(hgraph::In<"pick", TS<i64>> pick,
                     hgraph::In<"left", SavedBooks, hgraph::InputActivity::Passive> left,
                     hgraph::In<"right", SavedBooks, hgraph::InputActivity::Passive> right,
                     hgraph::Out<hgraph::REF<SavedBooks>> out) {
        out.set(pick.value() == 1 ? left.base().reference() : right.base().reference());
    }
};

/// A saved reference to the entry 1 of the first book.
struct SaveEntry {
    static constexpr auto name = "test::save_entry";

    static void eval(hgraph::In<"once", TS<i64>>,
                     hgraph::In<"books", SavedBooks, hgraph::InputActivity::Passive> books,
                     hgraph::Out<hgraph::REF<TS<i64>>> out) {
        const hgraph::Value key{i64{1}};
        const auto book = books.base().indexed_child_at(0);
        out.set(book.as_dict().at(key.view()).reference());
    }
};

std::vector<bool> saved_entry_seen;

struct ReadSaved {
    static constexpr auto name = "test::read_saved";

    static void eval(hgraph::In<"price", TS<i64>, hgraph::InputValidity::Unchecked> price) {
        saved_entry_seen.push_back(price.valid());
    }
};

TEST_CASE("a child's own result clears what a moved source no longer has, at any depth (END-10, TIME-10, CTRL-2)") {
    saved_entry_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime from) {
        const auto replayed = [&](const Dense<i64>& values) {
            return hgraph::wire<hglrt_test::Replay>(wiring, hglrt::testing::replay_items(values, from));
        };
        const auto left = hgraph::wire<OneBook>(wiring, replayed({1})).as<SavedBooks>();
        const auto right = hgraph::wire<OneBook>(wiring, replayed({2})).as<SavedBooks>();
        const auto picked = hgraph::wire<PickBooks>(wiring, replayed({1, 2}), left, right).as<SavedBooks>();
        const auto own = hglrt::selected_child_result(wiring, picked);
        hgraph::wire<ReadSaved>(wiring, hgraph::wire<SaveEntry>(wiring, replayed({1}), own).as<TS<i64>>());
    });
    CHECK(saved_entry_seen == std::vector<bool>{true, false});
}

} // namespace

TEST_CASE("the branch of no `else` never ticks, and a branch selected again starts fresh (CTRL-2, CTRL-3)") {
    const auto recording = hglrt::testing::evaluate<i64>(
        switched<Silent>(Dense<i64>{1, 2, std::nullopt, 1}, Dense<i64>{10, 20, 30, 40}, &no_default));
    CHECK(recording.entries == Recorded<i64>{{start, 1}, {start + 3us, 1}});
}

TEST_CASE("a new branch samples the held value of the connection the old one gave (CTRL-2, CTRL-13)") {
    // The repeated 2 gives nothing, and the 8 and its selection are one tick.
    const auto recording = hglrt::testing::evaluate<i64>(sampled_entry<Given>(
        Dense<i64>{1, 2, 2, 1}, Dense<i64>{7, std::nullopt, std::nullopt, 8}));
    CHECK(recording.entries == Recorded<i64>{{start, 7}, {start + 1us, 7}, {start + 3us, 8}});
}

TEST_CASE("a result that holds no value gives no sample (CTRL-3, CTRL-13)") {
    const auto recording = hglrt::testing::evaluate<i64>(
        sampled_entry<Silent>(Dense<i64>{1, 2, 1}, Dense<i64>{std::nullopt, 7}));
    CHECK(recording.entries == Recorded<i64>{{start + 2us, 7}});
}

TEST_CASE("a branch may pass a connection through a node of its own (CTRL-2)") {
    const auto recording = hglrt::testing::evaluate<i64>(switched<Silent>(
        Dense<i64>{3, 1, 3}, Dense<i64>{10, 20, 30}, &forwarding_default));
    CHECK(recording.entries ==
          Recorded<i64>{{start, 10}, {start + 1us, 1}, {start + 2us, 30}});
}

TEST_CASE(
    "a selector no case has fails with switch.unmatched once its branch is selected (CTRL-6)") {
    // The selector 3 has no case: the run fails in its cycle with the
    // catalogued code, and what was published before stands.
    try {
        (void)hglrt::testing::evaluate<i64>(
            switched<Counting>(Dense<i64>{1, 3}, Dense<i64>{10, 20}, &failing_default));
        FAIL("the run did not fail");
    } catch (const std::exception& failure) {
        const std::optional<hglrt::error> carried = hglrt::carried_error(failure);
        REQUIRE(carried.has_value());
        CHECK(carried->code == hglrt::codes::switch_unmatched);
        CHECK(carried->message == "no case of the `switch` has the value 3");
    }
    // A selector each case has never selects it.
    const auto recording = hglrt::testing::evaluate<i64>(
        switched<Counting>(Dense<i64>{1, 2, 1}, Dense<i64>{10, 20, 30}, &failing_default));
    CHECK(recording.entries == Recorded<i64>{{start, 1}, {start + 1us, 1}, {start + 2us, 1}});
}

using Prices = hgraph::TSL<TS<i64>, 2>;

/// The second position of a list, or -1 while it has no value.
struct SecondPrice {
    static constexpr auto name = "test::second_price";

    static void eval(hgraph::In<"prices", Prices, hgraph::InputValidity::Unchecked> prices,
                     hgraph::Out<TS<i64>> out) {
        out.set(prices[1].valid() ? prices[1].value() : i64{-1});
    }
};

/// Whether each `signal` ticks, the second weighed by 2 (TYPE-12).
struct Ticks {
    static constexpr auto name = "test::ticks";

    static void eval(hgraph::In<"first", hgraph::SIGNAL, hgraph::InputValidity::Unchecked> first,
                     hgraph::In<"second", hgraph::SIGNAL, hgraph::InputValidity::Unchecked> second,
                     hgraph::Out<TS<i64>> out) {
        out.set(i64{hglrt::fn_modified(first) ? 1 : 0} + i64{hglrt::fn_modified(second) ? 2 : 0});
    }
};

/// The branch `second_price(prices)`.
struct ReadsPrices {
    static constexpr auto name = "test::reads_prices";

    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<Prices> prices,
                                 [[maybe_unused]] Port<TS<i64>> one) {
        return hglrt::selected_child_result(wiring, hgraph::wire<SecondPrice>(wiring, prices));
    }
};

/// The branch `prices[1]`, which has no source where the position has none.
struct GivesPosition {
    static constexpr auto name = "test::gives_position";

    static Port<TS<i64>> compose([[maybe_unused]] hgraph::Wiring& wiring, Port<Prices> prices,
                                 [[maybe_unused]] Port<TS<i64>> one) {
        return hglrt::element_port(prices, 1);
    }
};

struct ReadsTicks {
    static constexpr auto name = "test::reads_ticks";

    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<hgraph::SIGNAL> prices,
                                 Port<hgraph::SIGNAL> one) {
        return hglrt::selected_child_result(wiring, hgraph::wire<Ticks>(wiring, prices, one));
    }
};

struct SilentTicks {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<hgraph::SIGNAL>, Port<hgraph::SIGNAL>) {
        return hglrt::never<TS<i64>>(wiring);
    }
};

struct SilentPrices {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<Prices>, Port<TS<i64>>) {
        return hglrt::never<TS<i64>>(wiring);
    }
};

/// `if key == 1 { Branch }`, given `[bid, ask]`, with no source for an `ask`
/// left out, and `one`.
template <class Branch, class Otherwise, class First, class Second>
hglrt::testing::Entry split(Dense<i64> keys, Dense<i64> bids, std::optional<Dense<i64>> asks, Dense<i64> ones) {
    return [=](hgraph::Wiring& wiring, hglrt::datetime from) {
        const auto replayed = [&](const Dense<i64>& values) {
            return hgraph::wire<hglrt_test::Replay>(wiring, hglrt::testing::replay_items(values, from));
        };
        const auto key = replayed(keys);
        const auto ask = asks ? replayed(*asks).erased()
                              : hgraph::WiringPortRef::null_source(hgraph::schema_descriptor<TS<i64>>::ts_meta());
        const Port<Prices> prices{
            wiring, hgraph::WiringPortRef::structural_source(hgraph::schema_descriptor<Prices>::ts_meta(),
                                                             {replayed(bids).erased(), ask})};
        const std::array<hgraph::WiringPortRef, 2> given{Port<First>{wiring, prices.erased()}.erased(),
                                                         Port<Second>{wiring, replayed(ones).erased()}.erased()};
        const auto shaped = hglrt::branch_inputs(given);
        CHECK(shaped.shapes.size() == 2);
        std::vector<hgraph::SwitchBranchGraph> branches;
        branches.push_back({hgraph::Value{i64{1}}, hglrt::compile_branch<Branch>(wiring, shaped.shapes)});
        branches.push_back({hgraph::Value{i64{2}}, hglrt::compile_branch<Otherwise>(wiring, shaped.shapes)});
        const Port<TS<i64>> result{
            wiring, hglrt::switch_<TS<i64>>(wiring, key, shaped.sources, std::move(branches))};
        hgraph::wire<hglrt_test::Record>(wiring, result, hglrt::str{hglrt::testing::run_output});
    };
}

TEST_CASE("a branch has an input at each position of a list made of separate connections (CTRL-2, EXPR-9)") {
    const auto recording = hglrt::testing::evaluate<i64>(split<ReadsPrices, SilentPrices, Prices, TS<i64>>(
        Dense<i64>{2, 1, std::nullopt, 2, 1}, Dense<i64>{1, std::nullopt, 2},
        Dense<i64>{7, std::nullopt, std::nullopt, 8}, Dense<i64>{5}));
    CHECK(recording.entries == Recorded<i64>{{start + 1us, 7}, {start + 2us, 7}, {start + 4us, 8}});
}

TEST_CASE("a branch gives a position it has a source for, and never ticks for one with none (CTRL-13, EXPR-9)") {
    const auto given = hglrt::testing::evaluate<i64>(split<GivesPosition, SilentPrices, Prices, TS<i64>>(
        Dense<i64>{1}, Dense<i64>{1}, Dense<i64>{7, 8}, Dense<i64>{5}));
    CHECK(given.entries == Recorded<i64>{{start, 7}, {start + 1us, 8}});
    const auto none = hglrt::testing::evaluate<i64>(split<GivesPosition, SilentPrices, Prices, TS<i64>>(
        Dense<i64>{1}, Dense<i64>{1}, std::nullopt, Dense<i64>{5}));
    CHECK(none.entries.empty());
}

TEST_CASE("a split list given to a `signal` keeps its positions beside another signal (TYPE-12, CTRL-2)") {
    const auto recording =
        hglrt::testing::evaluate<i64>(split<ReadsTicks, SilentTicks, hgraph::SIGNAL, hgraph::SIGNAL>(
            Dense<i64>{2, 1}, Dense<i64>{7, std::nullopt, std::nullopt, std::nullopt, 9},
            Dense<i64>{std::nullopt, std::nullopt, 8},
            Dense<i64>{std::nullopt, std::nullopt, std::nullopt, 5, 5}));
    CHECK(recording.entries ==
          Recorded<i64>{{start + 1us, 1}, {start + 2us, 1}, {start + 3us, 2}, {start + 4us, 3}});
}

TEST_CASE("connections with one output each keep the ordinary inputs of a branch (CTRL-7)") {
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        const std::array<hgraph::WiringPortRef, 1> given{hglrt_test::replayed(wiring, {1}).erased()};
        const auto shaped = hglrt::branch_inputs(given);
        CHECK(shaped.shapes.empty());
        CHECK(shaped.sources.size() == 1);
    });
}

/// `if key == 1 { counted(value) } else { Other }`, in a graph of its own. No
/// test selects `Other`'s branch unless it says so.
template <class Other>
struct WithOther {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>> key, Port<TS<i64>> value) {
        std::vector<hgraph::SwitchBranchGraph> branches;
        branches.push_back({hgraph::Value{i64{1}}, hgraph::compile_subgraph<Counting>(wiring)});
        const std::array inputs{value.erased()};
        return Port<TS<i64>>{wiring, hgraph::compiled::switch_(
            wiring, key.erased(), inputs, std::move(branches),
            hgraph::SwitchBranchGraph{{}, hgraph::compile_subgraph<Other>(wiring)})};
    }
};

/// Checks that `entry`, whose child fails as it is wired, fails before its first
/// cycle, with no node started, in the run's construction.
void check_fails_in_wiring(const hglrt::testing::Entry& entry) {
    StopTracker tracker;
    active_tracker = &tracker;
    try {
        (void)hglrt::testing::run([&](hgraph::Wiring& wiring, hglrt::datetime from) {
            hgraph::wire<TrackedLifecycle>(wiring);
            entry(wiring, from);
        });
        active_tracker = nullptr;
        FAIL("the run did not fail");
    } catch (const std::exception& failure) {
        active_tracker = nullptr;
        CHECK_FALSE(tracker.started);
        CHECK_FALSE(tracker.stopped);
        const auto context = hglrt::construction_context(failure);
        REQUIRE(context.has_value());
        CHECK(context->node == "graph");
        CHECK(context->phase == "construction");
        CHECK(context->evaluation_time == start);
        CHECK(hglrt::describe(failure) ==
              "numeric.division_by_zero: division by zero (in graph, construction, at "
              "1970-01-01T00:00:00.000001), raised at audit/child_construction.hgl:4");
    }
}

TEST_CASE("a failure in a branch that is never selected fails the run before its first cycle (FN-3, RUN-4)") {
    check_fails_in_wiring([](hgraph::Wiring& wiring, hglrt::datetime) {
        hglrt::keep(wiring, WithOther<FailingBuildChild>::compose(wiring, hglrt_test::replayed(wiring, {1, 1}),
                                                                  hglrt_test::replayed(wiring, {7, 8})));
    });
}

TEST_CASE("no capture sees a failure in wiring (RUN-4, ERR-8)") {
    check_fails_in_wiring([](hgraph::Wiring& wiring, hglrt::datetime) {
        hglrt::keep(wiring, hglrt::capture<WithOther<FailingBuildChild>>(
                                wiring, hglrt_test::replayed(wiring, {1, 1}), hglrt_test::replayed(wiring, {7, 8})));
    });
}

TEST_CASE("a failure during a child's evaluation reports evaluate (RUN-4, CRUN-6)") {
    try {
        (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
            hglrt::keep(wiring, WithOther<EvalFailBranch>::compose(wiring, hglrt_test::replayed(wiring, {1, 3}),
                                                                   hglrt_test::replayed(wiring, {7, 8})));
        });
        FAIL("the run did not fail");
    } catch (const std::exception& failure) {
        const std::optional<hglrt::error> carried = hglrt::carried_error(failure);
        REQUIRE(carried.has_value());
        CHECK(carried->code == "numeric.division_by_zero");
        REQUIRE(carried->context.has_value());
        CHECK(carried->context->phase == "evaluate");
        CHECK(carried->context->evaluation_time == start + 1us);
        CHECK_FALSE(hglrt::construction_context(failure).has_value());
    }
}

/// A branch that reads the run's store and writes it as it is wired (FN-9).
struct StoreBranch {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, [[maybe_unused]] Port<TS<i64>> value) {
        const hglrt::GlobalState store = hglrt::run_store(wiring);
        const i64 seen = hglrt::get_GlobalState_str<i64>(store, "visits");
        hglrt::put_GlobalState_str_V<i64>(store, "visits", seen + 1);
        return hglrt::never<TS<i64>>(wiring);
    }
};

TEST_CASE("a child's wiring reads and writes the run's store, once and at any depth (FN-3, FN-9)") {
    const auto ran = hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        hglrt::put_GlobalState_str_V<i64>(hglrt::run_store(wiring), "visits", 4);
        // A capture wires its call in children of its own.
        hglrt::keep(wiring, hglrt::capture<WithOther<StoreBranch>>(
                                wiring, hglrt_test::replayed(wiring, {1, 3, 1, 3}),
                                hglrt_test::replayed(wiring, {7, 8, 9, 10})));
        CHECK(hglrt::get_GlobalState_str<i64>(hglrt::run_store(wiring), "visits") == 5);
    });
    CHECK(ran.get<i64>("visits") == 5);
}

namespace {

/// `visits += 1` on the run's store.
i64 count_visit(hgraph::Wiring& wiring) {
    const hglrt::GlobalState store = hglrt::run_store(wiring);
    const i64 seen = hglrt::get_GlobalState_str<i64>(store, "visits");
    hglrt::put_GlobalState_str_V<i64>(store, "visits", seen + 1);
    return seen;
}

/// The visits that `wired` leaves, which starts at none.
i64 visits_after(const std::function<void(hgraph::Wiring&)>& wired) {
    return hglrt::testing::run([&](hgraph::Wiring& wiring, hglrt::datetime) {
               hglrt::put_GlobalState_str_V<i64>(hglrt::run_store(wiring), "visits", 0);
               wired(wiring);
           })
        .get<i64>("visits");
}

} // namespace

namespace {

/// `order = order * 10 + digit` on the run's store, and `visits += 1`.
void mark(hgraph::Wiring& wiring, i64 digit) {
    const hglrt::GlobalState store = hglrt::run_store(wiring);
    hglrt::put_GlobalState_str_V<i64>(store, "visits", hglrt::get_GlobalState_str<i64>(store, "visits") * 10 + digit);
}

int provided_calls = 0;
i64 provided_count(i64 by) {
    return provided_calls += static_cast<int>(by);
}
/// A provider's function that makes calls of the runtime itself.
i64 provided_with_calls(const hglrt::GlobalState& store) {
    (void)hglrt::format_wall_time();
    hglrt::put_GlobalState_str_V<i64>(store, "visits", hglrt::get_GlobalState_str<i64>(store, "visits") + 1);
    return hglrt::provided<&provided_count>(1);
}
void provided_fails(i64) {
    hglrt::fail_uncoded("in a provider");
}
void provided_place(i64& place) {
    place += 1;
}

} // namespace

TEST_CASE("the copies of what follows a selection make its calls once, and each sees the same (FN-3, CTRL-5)") {
    provided_calls = 0;
    CHECK(visits_after([](hgraph::Wiring& wiring) {
              hglrt::SharedContinuation shared{1};
              for (int copy = 0; copy < 3; ++copy) {
                  const hglrt::Continuation tail{1};
                  CHECK(hglrt::has_GlobalState_str(hglrt::run_store(wiring), "visits"));
                  CHECK(count_visit(wiring) == 0);
                  CHECK(hglrt::provided<&provided_count>(2) == 2);
                  // A place is written each time.
                  i64 place = 0;
                  hglrt::provided<&provided_place>(place);
                  CHECK(place == 1);
                  // An inner one has copies in each copy of the outer.
                  hglrt::SharedContinuation inner{2};
                  for (int nested = 0; nested < 2; ++nested) {
                      const hglrt::Continuation within{2};
                      CHECK(count_visit(wiring) == 1);
                  }
              }
          }) == 2);
    CHECK(provided_calls == 2);
    // Outside one, each call is made.
    CHECK(hglrt::provided<&provided_count>(1) == 3);
    CHECK(hglrt::provided<&provided_count>(1) == 4);
}

TEST_CASE("a module constant first read in one copy of what follows takes no call of the next (UNIT-13, CTRL-5)") {
    provided_calls = 0;
    (void)visits_after([](hgraph::Wiring& wiring) {
        const auto inner = []() -> const i64& {
            static const i64 value = hglrt::module_constant([] { return hglrt::provided<&provided_count>(1); });
            return value;
        };
        const auto constant = [&]() -> const i64& {
            static const i64 value =
                hglrt::module_constant([&] { return inner() + hglrt::provided<&provided_count>(1); });
            return value;
        };
        const hglrt::SharedContinuation shared{1};
        for (int copy = 0; copy < 3; ++copy) {
            const hglrt::Continuation tail{1};
            CHECK(constant() == 3);
            CHECK(hglrt::provided<&provided_count>(5) == 7);
            CHECK(count_visit(wiring) == 0);
        }
    });
    CHECK(provided_calls == 7);
}

TEST_CASE("the calls that a provider's function makes are part of its own (FN-3, NATIVE-7)") {
    provided_calls = 0;
    CHECK(visits_after([](hgraph::Wiring& wiring) {
              const hglrt::GlobalState store = hglrt::run_store(wiring);
              const hglrt::SharedContinuation shared{1};
              for (int copy = 0; copy < 3; ++copy) {
                  const hglrt::Continuation tail{1};
                  CHECK(hglrt::provided<&provided_with_calls>(store) == 1);
                  // What comes after it is kept as before.
                  CHECK(count_visit(wiring) == 1);
              }
          }) == 2);
    CHECK(provided_calls == 1);
    // One that fails leaves wiring as it was.
    (void)visits_after([](hgraph::Wiring& wiring) {
        const hglrt::SharedContinuation shared{1};
        for (int copy = 0; copy < 2; ++copy) {
            const hglrt::Continuation tail{1};
            if (copy == 0) {
                CHECK_THROWS_WITH(hglrt::provided<&provided_fails>(1), doctest::Contains("in a provider"));
            }
            CHECK(count_visit(wiring) == 0);
        }
    });
}

TEST_CASE("each branch's own calls come before those of what follows, at any depth (FN-3)") {
    // `if { 1 if { 2 } else { 3 return } 4 } else { 5 }  6`, the first of each going on.
    CHECK(visits_after([](hgraph::Wiring& wiring) {
              const auto inner = [&] {
                  hglrt::SharedContinuation continued{2};
                  const auto goes_on = [&] {
                      mark(wiring, 2);
                      const hglrt::Continuation tail{2};
                      mark(wiring, 4);
                      const hglrt::Continuation outer{1};
                      mark(wiring, 6);
                      return 0;
                  };
                  const auto returns = [&] {
                      mark(wiring, 3);
                      return 0;
                  };
                  continued.rehearse(goes_on);
                  continued.rehearse(returns);
                  continued.branch(0, goes_on);
                  continued.branch(1, returns);
              };
              hglrt::SharedContinuation continued{1};
              const auto first = [&] {
                  mark(wiring, 1);
                  inner();
                  return 0;
              };
              const auto second = [&] {
                  mark(wiring, 5);
                  const hglrt::Continuation tail{1};
                  mark(wiring, 6);
                  return 0;
              };
              continued.rehearse(first);
              continued.rehearse(second);
              continued.branch(0, first);
              continued.branch(1, second);
          }) == 123456);
}

TEST_CASE("what follows a selection reads the wall clock once (FMT-9, FN-3)") {
    (void)visits_after([](hgraph::Wiring&) {
        const hglrt::SharedContinuation shared{1};
        std::vector<hglrt::datetime> read;
        for (int copy = 0; copy < 2; ++copy) {
            const hglrt::Continuation tail{1};
            read.push_back(hglrt::format_wall_time());
            std::this_thread::sleep_for(1ms);
        }
        CHECK(read[0] == read[1]);
    });
}

TEST_CASE("a graph that calls itself in a branch is wired in no more than quadratic time (CTRL-5)") {
    constexpr int depth = 20;
    int wired = 0;
    // `mark; if { deeper(level - 1) }  mark  else { return }`, or with the call in the
    // branch that returns.
    std::function<int(hgraph::Wiring&, int, bool)> deeper = [&](hgraph::Wiring& wiring, int level, bool returns) {
        ++wired;
        count_visit(wiring);
        if (level == 0) {
            return 0;
        }
        hglrt::SharedContinuation continued{1};
        const auto goes_on = [&] {
            const int given = returns ? 0 : deeper(wiring, level - 1, returns);
            const hglrt::Continuation tail{1};
            count_visit(wiring);
            return given;
        };
        const auto last = [&] {
            count_visit(wiring);
            return returns ? deeper(wiring, level - 1, returns) : 0;
        };
        continued.rehearse(goes_on);
        continued.rehearse(last);
        continued.branch(0, goes_on);
        return continued.branch(1, last);
    };
    CHECK(visits_after([&](hgraph::Wiring& wiring) { deeper(wiring, depth, true); }) == 3 * depth + 1);
    CHECK(wired == depth + 1);
    wired = 0;
    CHECK(visits_after([&](hgraph::Wiring& wiring) { deeper(wiring, depth, false); }) == 3 * depth + 1);
    CHECK(wired <= (depth + 1) * (depth + 2) / 2);
}

TEST_CASE("a failure of a rehearsal is let out, and ends it (RUN-4)") {
    CHECK_THROWS_WITH((void)visits_after([](hgraph::Wiring&) {
                          hglrt::SharedContinuation continued{1};
                          continued.rehearse([]() -> int { hglrt::fail_uncoded("in a branch"); });
                      }),
                      doctest::Contains("in a branch"));
    CHECK_FALSE(hglrt::detail::wiring_continues);
}

TEST_CASE("a branch's call that is wired too late fails and is not misordered (FN-3)") {
    CHECK_THROWS_WITH((void)visits_after([](hgraph::Wiring& wiring) {
                          const hglrt::SharedContinuation shared{1};
                          {
                              const hglrt::Continuation tail{1};
                              count_visit(wiring);
                          }
                          count_visit(wiring);
                      }),
                      doctest::Contains("after what follows its `if` or `switch`"));
}

void fails_while_building_child() {
#line 4 "audit/child_construction.hgl"
    hglrt::fail("numeric.division_by_zero", "division by zero");
}

namespace {

/// Branch that calls a sink (`Record`) and returns a value, simulating an
/// unread `if` branch that holds a sink (FN-3).
struct KeptBranch {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>> value) {
        hgraph::wire<hglrt_test::Record>(wiring, value, hglrt::str{hglrt::testing::run_output});
        return value;
    }
};

} // namespace

TEST_CASE("hglrt::keep keeps an unread switch alive with a passive input (FN-3)") {
    const auto entry = [](hgraph::Wiring& wiring, hglrt::datetime from) {
        auto key = hgraph::wire<hglrt_test::Replay>(wiring, hglrt::testing::replay_items(Dense<i64>{1, 1}, from));
        auto value = hgraph::wire<hglrt_test::Replay>(wiring, hglrt::testing::replay_items(Dense<i64>{10, 20}, from));
        std::vector<hgraph::SwitchBranchGraph> branches;
        branches.push_back(
            hgraph::SwitchBranchGraph{hgraph::Value{i64{1}}, hgraph::compile_subgraph<KeptBranch>(wiring)});
        const std::array<hgraph::WiringPortRef, 1> inputs{value.erased()};
        const auto selected = Port<TS<i64>>{
            wiring, hgraph::compiled::switch_(wiring, key.erased(), inputs, std::move(branches), std::nullopt)};
        static_cast<void>(hglrt::keep(wiring, selected));
    };
    const auto seen = hglrt::testing::evaluate<i64>(entry);
    CHECK(seen.entries == Recorded<i64>{{start, 10}, {start + 1us, 20}});
}

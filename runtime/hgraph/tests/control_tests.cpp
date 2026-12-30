// Unit tests of the branches a graph's `if` and `switch` over a connection
// wire beside their own (control.h), each a child graph of hgraph's
// `compiled::switch_`, as the compiler writes them.
#include "core_nodes.h"

#include <hglrt/boundary.h>

#include <hgraph/types/subgraph_wiring.h>

#include <doctest/doctest.h>

#include <array>
#include <chrono>
#include <exception>
#include <optional>
#include <stdexcept>
#include <string>
#include <utility>
#include <vector>

/// Fails during deferred child composition as generated code on an HGL line does.
void fails_while_building_child();

/// Raises a retained error that already carries an original context.
void raises_retained_in_child(const hglrt::error& retained);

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

/// A deferred branch that returns its boundary input through an owned node.
struct Forwarding {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>> value) {
        return hglrt::selected_child_result(wiring, value);
    }
};

std::optional<hgraph::SwitchBranchGraph> deferred_forwarding(hgraph::Wiring&) {
    hgraph::SwitchBranchGraph branch;
    branch.boundary = hgraph::boundary_of<Forwarding>();
    branch.compose = [](hgraph::Wiring& live) { return hgraph::compile_subgraph<Forwarding>(live); };
    branch.checkpoint_signature = "hgl.control_tests.forwarding";
    return branch;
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

struct RetainedBuildChild {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, [[maybe_unused]] Port<TS<i64>> value,
                                 hgraph::Scalar<"retained", hglrt::error> retained) {
        raises_retained_in_child(retained.value());
        return hglrt::never<TS<i64>>(wiring);
    }
};

struct StdExceptionBuildChild {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, [[maybe_unused]] Port<TS<i64>> value) {
        throw std::length_error("too much text");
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

std::optional<hgraph::SwitchBranchGraph> deferred_build_branch(std::string_view identity,
                                                               auto make_graph) {
    hgraph::SwitchBranchGraph branch;
    branch.boundary = hgraph::boundary_of<FailingBuildChild>();
    branch.compose = hglrt::deferred_composer(
        [identity, make_graph](hgraph::Wiring& live) { return make_graph(identity, live); });
    branch.checkpoint_signature = std::string{identity};
    return branch;
}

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

TEST_CASE("a deferred child's boundary pass-through gets an owned terminal (FN-9)") {
    const auto recording = hglrt::testing::evaluate<i64>(switched<Silent>(
        Dense<i64>{3, 1, 3}, Dense<i64>{10, 20, 30}, &deferred_forwarding));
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
/// left out, and `one`. The branch is composed before the run, or `deferred`
/// until it is selected.
template <class Branch, class Otherwise, class First, class Second>
hglrt::testing::Entry split(Dense<i64> keys, Dense<i64> bids, std::optional<Dense<i64>> asks, Dense<i64> ones,
                            bool deferred) {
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
        if (deferred) {
            hgraph::SwitchBranchGraph branch;
            branch.key = hgraph::Value{i64{1}};
            branch.boundary = hglrt::branch_boundary(hgraph::boundary_of<Branch>(), shaped);
            branch.compose = hglrt::deferred_composer(
                [origins = hglrt::Calls::inputs(given), shapes = shaped.shapes](hgraph::Wiring& live) mutable {
                    hglrt::Calls scope(origins);
                    return hglrt::compile_deferred_branch<Branch>("split branch", live, shapes);
                });
            branch.checkpoint_signature = "hgl.control_tests.split";
            branches.push_back(std::move(branch));
        } else {
            branches.push_back({hgraph::Value{i64{1}}, hglrt::compile_branch<Branch>(wiring, shaped)});
        }
        branches.push_back({hgraph::Value{i64{2}}, hglrt::compile_branch<Otherwise>(wiring, shaped)});
        const Port<TS<i64>> result{
            wiring, hglrt::switch_<TS<i64>>(wiring, key, shaped.sources, std::move(branches))};
        hgraph::wire<hglrt_test::Record>(wiring, result, hglrt::str{hglrt::testing::run_output});
    };
}

TEST_CASE("a branch has an input at each position of a list made of separate connections (CTRL-2, EXPR-9)") {
    for (const bool deferred : {false, true}) {
        CAPTURE(deferred);
        const auto recording = hglrt::testing::evaluate<i64>(split<ReadsPrices, SilentPrices, Prices, TS<i64>>(
            Dense<i64>{2, 1, std::nullopt, 2, 1}, Dense<i64>{1, std::nullopt, 2},
            Dense<i64>{7, std::nullopt, std::nullopt, 8}, Dense<i64>{5}, deferred));
        CHECK(recording.entries == Recorded<i64>{{start + 1us, 7}, {start + 2us, 7}, {start + 4us, 8}});
    }
}

TEST_CASE("a branch gives a position it has a source for, and never ticks for one with none (CTRL-13, EXPR-9)") {
    const auto given = hglrt::testing::evaluate<i64>(split<GivesPosition, SilentPrices, Prices, TS<i64>>(
        Dense<i64>{1}, Dense<i64>{1}, Dense<i64>{7, 8}, Dense<i64>{5}, false));
    CHECK(given.entries == Recorded<i64>{{start, 7}, {start + 1us, 8}});
    const auto none = hglrt::testing::evaluate<i64>(split<GivesPosition, SilentPrices, Prices, TS<i64>>(
        Dense<i64>{1}, Dense<i64>{1}, std::nullopt, Dense<i64>{5}, false));
    CHECK(none.entries.empty());
}

TEST_CASE("a split list given to a `signal` keeps its positions beside another signal (TYPE-12, CTRL-2)") {
    for (const bool deferred : {false, true}) {
        CAPTURE(deferred);
        const auto recording =
            hglrt::testing::evaluate<i64>(split<ReadsTicks, SilentTicks, hgraph::SIGNAL, hgraph::SIGNAL>(
                Dense<i64>{2, 1}, Dense<i64>{7, std::nullopt, std::nullopt, std::nullopt, 9},
                Dense<i64>{std::nullopt, std::nullopt, 8},
                Dense<i64>{std::nullopt, std::nullopt, std::nullopt, 5, 5}, deferred));
        CHECK(recording.entries ==
              Recorded<i64>{{start + 1us, 1}, {start + 2us, 1}, {start + 3us, 2}, {start + 4us, 3}});
    }
}

TEST_CASE("connections with one output each keep the ordinary inputs of a branch (CTRL-7)") {
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        const std::array<hgraph::WiringPortRef, 1> given{hglrt_test::replayed(wiring, {1}).erased()};
        const auto shaped = hglrt::branch_inputs(given);
        CHECK(shaped.shapes.empty());
        CHECK(shaped.sources.size() == 1);
    });
}

struct CapturedBuild {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>> key, Port<TS<i64>> value) {
        auto fallback = deferred_build_branch("captured branch", [](std::string_view id, hgraph::Wiring& live) {
            return hglrt::compile_deferred_subgraph<FailingBuildChild>(id, live);
        });
        std::vector<hgraph::SwitchBranchGraph> branches;
        branches.push_back({hgraph::Value{i64{1}}, hgraph::compile_subgraph<Counting>(wiring)});
        const std::array inputs{value.erased()};
        return Port<TS<i64>>{wiring, hgraph::compiled::switch_(
            wiring, key.erased(), inputs, std::move(branches), std::move(fallback))};
    }
};

TEST_CASE("a deferred construction failure escapes capture with its site (ERR-8, ERR-17)") {
    try {
        (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
            auto boundary = hglrt::capture<CapturedBuild>(
                wiring, hglrt_test::replayed(wiring, {1, 3}), hglrt_test::replayed(wiring, {7, 8}));
            hglrt::keep(wiring, boundary);
        });
        FAIL("construction failure was captured");
    } catch (const std::exception& failure) {
        const auto context = hglrt::construction_context(failure);
        REQUIRE(context.has_value());
        CHECK(context->node == "captured branch");
        CHECK(context->evaluation_time == start + 1us);
        CHECK(hglrt::describe(failure).find("raised at audit/child_construction.hgl:4") != std::string::npos);
    }
}

TEST_CASE("a deferred child construction failure preserves identity, phase, time and teardown (RUN-4, CRUN-6)") {
    constexpr std::string_view identity = "audit.construction:if on line 6:branch 0";
    StopTracker tracker;
    active_tracker = &tracker;
    const auto entry = [identity](hgraph::Wiring& wiring, hglrt::datetime from) {
        hgraph::wire<TrackedLifecycle>(wiring);
        auto key = hgraph::wire<hglrt_test::Replay>(
            wiring, hglrt::testing::replay_items(Dense<i64>{1, 3}, from));
        auto value = hgraph::wire<hglrt_test::Replay>(
            wiring, hglrt::testing::replay_items(Dense<i64>{7, 8}, from));
        std::vector<hgraph::SwitchBranchGraph> branches;
        branches.push_back(
            hgraph::SwitchBranchGraph{hgraph::Value{i64{1}}, hgraph::compile_subgraph<Counting>(wiring)});
        const std::array<hgraph::WiringPortRef, 1> inputs{value.erased()};
        auto fallback = deferred_build_branch(identity, [](std::string_view id, hgraph::Wiring& live) {
            return hglrt::compile_deferred_subgraph<FailingBuildChild>(id, live);
        });
        auto result = Port<TS<i64>>{
            wiring, hgraph::compiled::switch_(wiring, key.erased(), inputs, std::move(branches),
                                              std::move(fallback))};
        hgraph::wire<hglrt_test::Record>(wiring, result, hglrt::str{hglrt::testing::run_output});
    };
    try {
        (void)hglrt::testing::evaluate<i64>(entry);
        active_tracker = nullptr;
        FAIL("the run did not fail");
    } catch (const std::exception& failure) {
        active_tracker = nullptr;
        CHECK(tracker.started);
        CHECK(tracker.stopped);
        const std::optional<hglrt::error> carried = hglrt::carried_error(failure);
        REQUIRE(carried.has_value());
        CHECK(carried->code == "numeric.division_by_zero");
        REQUIRE(carried->context.has_value());
        CHECK(carried->context->node == identity);
        CHECK(carried->context->phase == "construction");
        CHECK(carried->context->evaluation_time == start + 1us);
        const std::optional<hgraph::ErrorContext> construction =
            hglrt::construction_context(failure);
        REQUIRE(construction.has_value());
        CHECK(*construction == *carried->context);
        CHECK(hglrt::describe(failure) ==
              "numeric.division_by_zero: division by zero (in audit.construction:if on line 6:branch 0, "
              "construction, at 1970-01-01T00:00:00.000002), raised at audit/child_construction.hgl:4");
    }
}

TEST_CASE("a deferred child raising a retained error keeps both original and construction contexts (RUN-4, CRUN-6, ERR-8)") {
    constexpr std::string_view identity = "audit.retained:if on line 8:branch 0";
    hglrt::error retained = hglrt::make_error("division by zero", "numeric.division_by_zero");
    retained.context = hgraph::ErrorContext{"audit.retained::origin@1", "evaluate", start};
    const auto entry = [identity, retained](hgraph::Wiring& wiring, hglrt::datetime from) {
        auto key = hgraph::wire<hglrt_test::Replay>(
            wiring, hglrt::testing::replay_items(Dense<i64>{1, 3}, from));
        auto value = hgraph::wire<hglrt_test::Replay>(
            wiring, hglrt::testing::replay_items(Dense<i64>{7, 8}, from));
        std::vector<hgraph::SwitchBranchGraph> branches;
        branches.push_back(
            hgraph::SwitchBranchGraph{hgraph::Value{i64{1}}, hgraph::compile_subgraph<Counting>(wiring)});
        const std::array<hgraph::WiringPortRef, 1> inputs{value.erased()};
        auto fallback = deferred_build_branch(
            identity, [retained](std::string_view id, hgraph::Wiring& live) {
                return hglrt::compile_deferred_subgraph<RetainedBuildChild>(id, live, retained);
            });
        auto result = Port<TS<i64>>{
            wiring, hgraph::compiled::switch_(wiring, key.erased(), inputs, std::move(branches),
                                              std::move(fallback))};
        hgraph::wire<hglrt_test::Record>(wiring, result, hglrt::str{hglrt::testing::run_output});
    };
    try {
        (void)hglrt::testing::evaluate<i64>(entry);
        FAIL("the run did not fail");
    } catch (const std::exception& failure) {
        const std::optional<hglrt::error> carried = hglrt::carried_error(failure);
        REQUIRE(carried.has_value());
        CHECK(carried->code == "numeric.division_by_zero");
        REQUIRE(carried->context.has_value());
        CHECK(carried->context->node == "audit.retained::origin@1");
        CHECK(carried->context->phase == "evaluate");
        CHECK(carried->context->evaluation_time == start);
        const std::optional<hgraph::ErrorContext> construction =
            hglrt::construction_context(failure);
        REQUIRE(construction.has_value());
        CHECK(construction->node == identity);
        CHECK(construction->phase == "construction");
        CHECK(construction->evaluation_time == start + 1us);
        CHECK(hglrt::describe(failure) ==
              "numeric.division_by_zero: division by zero "
              "(in audit.retained::origin@1, evaluate, at 1970-01-01T00:00:00.000001) "
              "(while building audit.retained:if on line 8:branch 0, construction, at "
              "1970-01-01T00:00:00.000002), raised at audit/child_construction.hgl:9");
    }
}

TEST_CASE("a deferred child ordinary exception keeps its message and construction context (RUN-4, CRUN-6)") {
    constexpr std::string_view identity = "audit.ordinary:if on line 5:branch 0";
    const auto entry = [identity](hgraph::Wiring& wiring, hglrt::datetime from) {
        auto key = hgraph::wire<hglrt_test::Replay>(
            wiring, hglrt::testing::replay_items(Dense<i64>{1, 3}, from));
        auto value = hgraph::wire<hglrt_test::Replay>(
            wiring, hglrt::testing::replay_items(Dense<i64>{7, 8}, from));
        std::vector<hgraph::SwitchBranchGraph> branches;
        branches.push_back(
            hgraph::SwitchBranchGraph{hgraph::Value{i64{1}}, hgraph::compile_subgraph<Counting>(wiring)});
        const std::array<hgraph::WiringPortRef, 1> inputs{value.erased()};
        auto fallback = deferred_build_branch(identity, [](std::string_view id, hgraph::Wiring& live) {
            return hglrt::compile_deferred_subgraph<StdExceptionBuildChild>(id, live);
        });
        auto result = Port<TS<i64>>{
            wiring, hgraph::compiled::switch_(wiring, key.erased(), inputs, std::move(branches),
                                              std::move(fallback))};
        hgraph::wire<hglrt_test::Record>(wiring, result, hglrt::str{hglrt::testing::run_output});
    };
    try {
        (void)hglrt::testing::evaluate<i64>(entry);
        FAIL("the run did not fail");
    } catch (const std::exception& failure) {
        CHECK(std::string{failure.what()} == "too much text");
        const std::optional<hglrt::error> carried = hglrt::carried_error(failure);
        REQUIRE(carried.has_value());
        CHECK_FALSE(carried->code.has_value());
        CHECK(carried->message == "too much text");
        REQUIRE(carried->context.has_value());
        CHECK(carried->context->node == identity);
        CHECK(carried->context->phase == "construction");
        CHECK(carried->context->evaluation_time == start + 1us);
        CHECK(hglrt::describe(failure) ==
              "too much text (in audit.ordinary:if on line 5:branch 0, construction, at "
              "1970-01-01T00:00:00.000002)");
        auto has_length_error = [](this auto&& self, const std::exception& ex) -> bool {
            if (const auto* cause = dynamic_cast<const std::length_error*>(&ex);
                cause != nullptr && std::string{cause->what()} == "too much text") {
                return true;
            }
            const auto* nested = dynamic_cast<const std::nested_exception*>(&ex);
            if (nested == nullptr || nested->nested_ptr() == nullptr) {
                return false;
            }
            try {
                nested->rethrow_nested();
            } catch (const std::exception& inner) {
                return self(inner);
            } catch (...) {
                return false;
            }
            return false;
        };
        CHECK(has_length_error(failure));
    }
}

TEST_CASE("a failure during a deferred child's evaluation still reports evaluate (RUN-4, CRUN-6)") {
    constexpr std::string_view identity = "audit.eval_in_child:if on line 6:branch 0";
    const auto entry = [identity](hgraph::Wiring& wiring, hglrt::datetime from) {
        auto key = hgraph::wire<hglrt_test::Replay>(
            wiring, hglrt::testing::replay_items(Dense<i64>{1, 3}, from));
        auto value = hgraph::wire<hglrt_test::Replay>(
            wiring, hglrt::testing::replay_items(Dense<i64>{7, 8}, from));
        std::vector<hgraph::SwitchBranchGraph> branches;
        branches.push_back(
            hgraph::SwitchBranchGraph{hgraph::Value{i64{1}}, hgraph::compile_subgraph<Counting>(wiring)});
        const std::array<hgraph::WiringPortRef, 1> inputs{value.erased()};
        auto fallback = deferred_build_branch(identity, [](std::string_view id, hgraph::Wiring& live) {
            return hglrt::compile_deferred_subgraph<EvalFailBranch>(id, live);
        });
        auto result = Port<TS<i64>>{
            wiring, hgraph::compiled::switch_(wiring, key.erased(), inputs, std::move(branches),
                                              std::move(fallback))};
        hgraph::wire<hglrt_test::Record>(wiring, result, hglrt::str{hglrt::testing::run_output});
    };
    try {
        (void)hglrt::testing::evaluate<i64>(entry);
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

void fails_while_building_child() {
#line 4 "audit/child_construction.hgl"
    hglrt::fail("numeric.division_by_zero", "division by zero");
}

void raises_retained_in_child(const hglrt::error& retained) {
#line 9 "audit/child_construction.hgl"
    hglrt::raise(retained);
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

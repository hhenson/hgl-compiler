// Unit tests of assertions, eval and run bounds (testing.h).
#include "core_nodes.h"

#include <hglrt/boundary.h>
#include <hglrt/keyed.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <array>
#include <chrono>
#include <exception>
#include <limits>
#include <optional>
#include <stdexcept>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace {

using hglrt::datetime;
using hglrt::i64;
using hglrt::testing::Dense;
using hglrt::testing::Mode;
using hglrt::testing::Timed;
using hglrt_test::code_raised;
using hglrt_test::start;
using namespace std::chrono_literals;

std::vector<std::pair<std::string_view, datetime>> phases;

struct Lifecycle {
    static constexpr auto name = "test::lifecycle";
    static constexpr bool schedule_on_start = true;

    static void start(hgraph::DateTime now) { phases.emplace_back("start", now); }
    static void eval(hgraph::DateTime now) { phases.emplace_back("evaluate", now); }
    static void stop(hgraph::DateTime now) { phases.emplace_back("stop", now); }
};

int cycles_run = 0;

/// Runs a cycle at each smallest step for ever, and in the third asks the run
/// to stop.
struct AsksToStop {
    static constexpr auto name = "test::asks_to_stop";
    static constexpr bool schedule_on_start = true;

    static void eval(hgraph::NodeScheduler scheduler) {
        scheduler.schedule(1us);
        if (++cycles_run == 3) {
            hglrt::testing::stop_run();
        }
    }
};

/// `fn per_unit(units: i64) -> i64 { when { return 100 // units } stop { ... } }`:
/// its `stop` fails where `Fails`, with the code of its evaluation's failure.
template <bool Fails>
struct PerUnit {
    static constexpr auto name = "test::per_unit";

    static void eval(hgraph::In<"value", hgraph::TS<i64>> value, hgraph::Out<hgraph::TS<i64>> out) {
        if (value.value() == 0) {
            hglrt::fail("numeric.division_by_zero", "a division by zero");
        }
        out.set(100 / value.value());
    }
    static void stop() {
        if constexpr (Fails) {
            hglrt::fail("numeric.division_by_zero", "a division by zero in stop");
        }
    }
};

/// `fn passed(value: i64) -> i64 { when { return value } stop { ... } }`:
/// its `stop` alone fails, with a code of its own.
struct Unstoppable {
    static constexpr auto name = "test::unstoppable";

    static void eval(hgraph::In<"value", hgraph::TS<i64>> value, hgraph::Out<hgraph::TS<i64>> out) {
        out.set(value.value());
    }
    static void stop() { hglrt::fail("value.index_out_of_range", "an index in stop"); }
};

using Entries = hgraph::TSD<i64, hgraph::TS<i64>>;

/// Holds the keys 1 to `count`, and none where it is 0.
struct Keys {
    static constexpr auto name = "test::keys";

    static void eval(hgraph::In<"count", hgraph::TS<i64>> count, hgraph::Out<Entries> out) {
        for (i64 key = 1; key <= 2; ++key) {
            if (key <= count.value()) {
                out[key].set(key);
            } else {
                static_cast<void>(out.erase(key));
            }
        }
    }
};

/// Reads what a map gives: hgraph leaves out a node that none reads.
struct Reader {
    static constexpr auto name = "test::reader";

    static void eval(hgraph::In<"entries", Entries>) {}
};

/// `map(per_unit, xs)`: the child of a key holds one node whose `stop` fails.
struct OneInChild {
    static hgraph::Port<hgraph::TS<i64>> compose(hgraph::Wiring& wiring, hgraph::Port<hgraph::TS<i64>> value) {
        return hgraph::wire<PerUnit<true>>(wiring, value);
    }
};

/// The child of a key holds two, which stop from the last to the first.
struct TwoInChild {
    static hgraph::Port<hgraph::TS<i64>> compose(hgraph::Wiring& wiring, hgraph::Port<hgraph::TS<i64>> value) {
        return hgraph::wire<PerUnit<true>>(wiring, hgraph::wire<Unstoppable>(wiring, value));
    }
};

/// A map of `Child` over `keys` keys, which all leave in the next cycle.
template <class Child>
hglrt::testing::Entry keys_leave(i64 keys) {
    return [keys](hgraph::Wiring& wiring, datetime) {
        const auto entries = hgraph::wire<Keys>(wiring, hglrt_test::replayed(wiring, Dense<i64>{keys, 0}));
        const std::array<hgraph::WiringPortRef, 1> inputs{hglrt::map_split(wiring, entries.erased())};
        constexpr std::array<std::size_t, 1> split{0};
        const hgraph::Port<Entries> mapped{
            wiring, hgraph::compiled::map_(
                        wiring, inputs, split,
                        hgraph::compile_subgraph<Child>(wiring),
                        hgraph::MapKeyArg::None, std::nullopt)};
        hgraph::wire<Reader>(wiring, mapped);
    };
}

} // namespace

/// Fails as generated graph-building code on an HGL source line does.
void fails_while_wiring();

TEST_CASE("assert raises takes a failure of its code alone (TST-10, TST-11)") {
    hglrt::testing::raises("numeric.out_of_range",
                           [] { (void)hglrt::add__i64_i64(std::numeric_limits<i64>::max(), 1); });
    // Normal completion fails the test.
    try {
        hglrt::testing::raises("numeric.out_of_range", [] {});
        FAIL("the assertion passed");
    } catch (const hglrt::testing::AssertionFailed& failure) {
        CHECK(std::string{failure.what()} ==
              "the block raised nothing, and `numeric.out_of_range` was expected");
    }
    // A different code fails it, and says what was raised.
    try {
        hglrt::testing::raises("value.unset_read", [] { hglrt::fail("convert.invalid", "not a number"); });
        FAIL("the assertion passed");
    } catch (const hglrt::testing::AssertionFailed& failure) {
        CHECK(std::string{failure.what()} ==
              "the block raised convert.invalid: not a number, and `value.unset_read` was expected");
    }
    // A failure with no code satisfies no coded expectation.
    CHECK_THROWS_AS(hglrt::testing::raises("value.unset_read", [] { hglrt::fail_uncoded("uncoded"); }),
                    hglrt::testing::AssertionFailed);
    // "A failed nested assertion cannot satisfy an enclosing raises", nor can
    // one an inner `raises` refused.
    CHECK_THROWS_AS(hglrt::testing::raises("convert.invalid", [] { hglrt::testing::check(false); }),
                    hglrt::testing::AssertionFailed);
    CHECK_THROWS_AS(hglrt::testing::raises("convert.invalid",
                                           [] {
                                               hglrt::testing::raises("value.unset_read", [] {
                                                   hglrt::fail("convert.invalid", "inner");
                                               });
                                           }),
                    hglrt::testing::AssertionFailed);
}

TEST_CASE("assert raises displays zero bytes without changing the comparison (TST-10, ERR-16)") {
    constexpr std::string_view code{"a\0b", 3};
    hglrt::testing::raises(code, [code] { hglrt::fail(code, "bad"); });
    CHECK_THROWS_WITH_AS(hglrt::testing::raises(code, [] {}),
                         "the block raised nothing, and `a\\u{0}b` was expected",
                         hglrt::testing::AssertionFailed);
    CHECK_THROWS_WITH_AS(hglrt::testing::raises("a", [code] { hglrt::fail(code, "bad"); }),
                         "the block raised a\\u{0}b: bad, and `a` was expected",
                         hglrt::testing::AssertionFailed);
}

TEST_CASE("a run's bounds (CRUN-2, CRUN-3)") {
    const auto [unstated, none] = hglrt::testing::resolved({});
    CHECK(unstated == start);
    CHECK_FALSE(none.has_value());
    CHECK(hglrt::testing::resolved({.length = 3us}).second == start + 3us);
    CHECK(hglrt::testing::resolved({.start = start + 1s, .length = 3us}).second == start + 1s + 3us);
    CHECK(code_raised([] { (void)hglrt::testing::resolved({.end = start + 1s, .length = 1s}); }) ==
          "run.end_and_length");
    // CRUN-3 reserves the epoch itself for `never`.
    CHECK(code_raised([] { (void)hglrt::testing::resolved({.start = datetime{}}); }) == "run.bounds");
    bool wired = false;
    CHECK(code_raised([&] {
        (void)hglrt::testing::run([&](hgraph::Wiring&, datetime) { wired = true; }, {.start = datetime{}});
    }) == "run.bounds");
    CHECK_FALSE(wired);
}

TEST_CASE("a run with no cycles builds, starts and stops its graph (CRUN-1, CRUN-2)") {
    const hglrt::testing::Entry entry = [](hgraph::Wiring& wiring, datetime now) {
        phases.emplace_back("wire", now);
        hgraph::wire<Lifecycle>(wiring);
    };
    for (const auto mode : {Mode::simulation, Mode::real_time}) {
        for (const auto end : {start, start - 1us}) {
            phases.clear();
            (void)hglrt::testing::run(entry, {.start = start, .end = end}, mode);
            CHECK(phases == std::vector<std::pair<std::string_view, datetime>>{
                                {"wire", start}, {"start", start}, {"stop", start}});
        }
    }
    // CRUN-2, CRUN-3: even a length whose sum predates year 1 runs no cycles.
    for (const auto mode : {Mode::simulation, Mode::real_time}) {
        for (const auto length : {hglrt::duration{-std::chrono::days{1'000'000}}, hglrt::duration::min()}) {
            phases.clear();
            (void)hglrt::testing::run(entry, {.start = start, .length = length}, mode);
            CHECK(phases == std::vector<std::pair<std::string_view, datetime>>{
                                {"wire", start}, {"start", start}, {"stop", start}});
        }
    }
    phases.clear();
    (void)hglrt::testing::run(entry, {.length = 1us});
    CHECK(phases == std::vector<std::pair<std::string_view, datetime>>{
                        {"wire", start}, {"start", start}, {"evaluate", start}, {"stop", start}});
}

TEST_CASE("a test's provider ends the run under way after the cycle that asks (CRUN-2)") {
    for (const auto mode : {Mode::simulation, Mode::real_time}) {
        // It asks nothing of a run that starts later.
        hglrt::testing::stop_run();
        cycles_run = 0;
        (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) { hgraph::wire<AsksToStop>(wiring); }, {},
                                  mode);
        CHECK(cycles_run == 3);
    }
}

TEST_CASE("a run's end is no later than the latest end, and no cycle is at or after forever (CRUN-3)") {
    using hglrt::testing::evaluate;
    using hglrt::testing::resolved;
    using hglrt_test::Counted;
    using hglrt_test::entry_of;
    namespace c = std::chrono;
    // "`forever`, `2262-04-11T00:00:00Z` ... the latest end, `latest_end`,
    // one smallest step before `forever`".
    const datetime forever{c::sys_days{c::year{2262} / 4 / 11}};
    const datetime latest = hglrt::testing::latest_end();
    CHECK(latest == forever - 1us);
    CHECK(resolved({.end = latest}).second == latest);
    CHECK(resolved({.start = latest - 1s, .length = 1s}).second == latest);
    CHECK(hglrt::testing::same(evaluate<i64>(entry_of<Counted>(Dense<i64>{7}), {.end = latest}),
                               Dense<i64>{1}));

    // Explicit and length-derived ends past the upper bound use the same code,
    // including lengths whose addition would overflow.
    const i64 most = std::numeric_limits<i64>::max();
    for (const hglrt::testing::Bounds& past :
         {hglrt::testing::Bounds{.end = latest + 1us}, hglrt::testing::Bounds{.end = forever + c::years{100}},
          hglrt::testing::Bounds{.start = latest, .length = 1us},
          hglrt::testing::Bounds{.start = forever + c::years{1}, .length = 1s},
          hglrt::testing::Bounds{.start = datetime{c::sys_days{c::year{2300} / 1 / 1}}, .length = 1s},
          hglrt::testing::Bounds{.length = c::days{1'000'000}},
          hglrt::testing::Bounds{.length = hglrt::duration{most}},
          hglrt::testing::Bounds{.start = latest, .length = hglrt::duration{most}}}) {
        CHECK(code_raised([&] { (void)resolved(past); }) == "run.bounds");
        CHECK(code_raised([&] { (void)evaluate<i64>(entry_of<Counted>(Dense<i64>{7}), past); }) ==
              "run.bounds");
    }

    // A run with no end ends at the latest end: a start at it or after it,
    // after forever and after hgraph's own last time among them, runs no
    // cycle, and a publication timed after forever is not made.
    for (const datetime late : {latest, forever + c::years{1}, datetime{c::sys_days{c::year{2300} / 1 / 1}},
                                datetime{c::sys_days{c::year{9999} / 12 / 31}}}) {
        const auto ran = evaluate<i64>(entry_of<Counted>(Dense<i64>{7}), {.start = late});
        CHECK(ran.start == late);
        CHECK(ran.entries.empty());
    }
    const auto ran =
        evaluate<i64>(entry_of<Counted>(Timed<i64>{{{0s, 7}, {latest - 1us, 7}, {forever + 1s, 7}}}));
    CHECK(hglrt::testing::same(ran, Timed<i64>{{{0s, 1}, {latest - 1us, 2}}}));
}

TEST_CASE("an eval runs its entry in simulation and reads its recording (CEVAL-1, CEVAL-4)") {
    using hglrt_test::Counted;
    using hglrt_test::entry_of;
    // core's conformance case replay_preserves_equal_ticks.
    const auto counted =
        hglrt::testing::evaluate<i64>(entry_of<Counted>(Dense<i64>{7, std::nullopt, 7, 7, std::nullopt}));
    CHECK(hglrt::testing::same(counted, Dense<i64>{1, std::nullopt, 2, 3}));
    // RUN-4 and CEVAL-5: each run has fresh state and a fresh recording.
    CHECK(hglrt::testing::same(hglrt::testing::evaluate<i64>(entry_of<Counted>(Dense<i64>{})), Dense<i64>{}));
    CHECK(
        hglrt::testing::same(hglrt::testing::evaluate<i64>(entry_of<Counted>(Dense<i64>{7, std::nullopt, 7})),
                             Dense<i64>{1, std::nullopt, 2}));
    // CRUN-2: `end` is exclusive.
    const auto bounded =
        hglrt::testing::evaluate<i64>(entry_of<Counted>(Dense<i64>{7, 7, 7, 7}), {.length = 2us});
    CHECK(hglrt::testing::same(bounded, Dense<i64>{1, 2}));
    // A run whose end is its start runs no cycle, and records nothing.
    const auto empty = hglrt::testing::evaluate<i64>(entry_of<Counted>(Dense<i64>{7}), {.length = 0us});
    CHECK(empty.entries.empty());
}

TEST_CASE("a failure of a run escapes the eval, with its code (CEVAL-6, ERR-8)") {
    using hglrt_test::Doubled;
    using hglrt_test::entry_of;
    const i64 large = std::numeric_limits<i64>::max() / 2 + 1;
    hglrt::testing::raises("numeric.out_of_range", [&] {
        (void)hglrt::testing::evaluate<i64>(entry_of<Doubled>(Dense<i64>{1, large}));
    });
    try {
        (void)hglrt::testing::evaluate<i64>(entry_of<Doubled>(Dense<i64>{1, large}));
        FAIL("the run did not fail");
    } catch (const std::exception& failure) {
        const std::optional<hglrt::error> carried = hglrt::carried_error(failure);
        REQUIRE(carried.has_value());
        REQUIRE(carried->context.has_value());
        CHECK(carried->context->phase == "evaluate");
        CHECK(carried->context->node.starts_with("test::doubled"));
        CHECK(carried->context->evaluation_time == start + 1us);
    }
    // A run that records nothing under "run.output" fails the eval.
    const hglrt::testing::Entry unrecorded = [](hgraph::Wiring& wiring, datetime) {
        (void)hglrt::constant(wiring, i64{1});
    };
    CHECK(code_raised([&] { (void)hglrt::testing::evaluate<i64>(unrecorded); }) == "(no code)");
}

TEST_CASE("assert raises refuses its failure where a stop then fails (TST-10)") {
    using hglrt::testing::evaluate;
    using hglrt::testing::raises;
    using hglrt_test::entry_of;
    const auto failing = [] { (void)evaluate<i64>(entry_of<PerUnit<true>>(Dense<i64>{0})); };
    try {
        raises("numeric.division_by_zero", failing);
        FAIL("the assertion passed");
    } catch (const hglrt::testing::AssertionFailed& failure) {
        const std::string said = failure.what();
        CHECK(said.starts_with("the block raised numeric.division_by_zero: a division by zero (in "));
        CHECK(said.contains(", and the `stop` of test::per_unit"));
        CHECK(said.ends_with(" then failed"));
    }
    // An enclosing `raises` does not take the refusal for its failure (TST-11).
    CHECK_THROWS_AS(raises("numeric.division_by_zero", [&] { raises("numeric.division_by_zero", failing); }),
                    hglrt::testing::AssertionFailed);
    // A cleanup that succeeds leaves the failure as it is, after one that failed too.
    raises("numeric.division_by_zero",
           [] { (void)evaluate<i64>(entry_of<PerUnit<false>>(Dense<i64>{0})); });
}

TEST_CASE("assert raises refuses the failure of a stop where another stop then fails (TST-10)") {
    using hglrt::testing::raises;
    // One that fails by itself is the run's failure.
    raises("numeric.division_by_zero", [] {
        (void)hglrt::testing::evaluate<i64>(hglrt_test::entry_of<PerUnit<true>>(Dense<i64>{1}));
    });
    // The nodes stop from the last to the first.
    const hglrt::testing::Entry both = [](hgraph::Wiring& wiring, datetime) {
        auto value = hglrt_test::replayed(wiring, Dense<i64>{1});
        auto result = hgraph::wire<PerUnit<true>>(wiring, hgraph::wire<Unstoppable>(wiring, value));
        hgraph::wire<hglrt_test::Record>(wiring, result, hglrt::str{hglrt::testing::run_output});
    };
    try {
        raises("numeric.division_by_zero", [&] { (void)hglrt::testing::run(both); });
        FAIL("the assertion passed");
    } catch (const hglrt::testing::AssertionFailed& failure) {
        const std::string said = failure.what();
        INFO(said);
        CHECK(said.starts_with("the block raised numeric.division_by_zero: a division by zero in stop"));
        CHECK(said.contains(", and the `stop` of test::unstoppable"));
    }
}

TEST_CASE("assert raises refuses two failures of stops as keys leave a map (TST-10, MAP-7)") {
    using hglrt::testing::raises;
    // The one failure of a child that a cycle stops is the run's failure.
    raises("numeric.division_by_zero", [] { (void)hglrt::testing::run(keys_leave<OneInChild>(1)); });
    const auto refused = [](const hglrt::testing::Entry& entry, std::string_view node) {
        try {
            raises("numeric.division_by_zero", [&] { (void)hglrt::testing::run(entry); });
            FAIL("the assertion passed");
        } catch (const hglrt::testing::AssertionFailed& failure) {
            const std::string said = failure.what();
            INFO(said);
            CHECK(said.contains(node));
        }
    };
    // Two nodes of one child, then one node in each of two children.
    refused(keys_leave<TwoInChild>(1), ", and the `stop` of test::unstoppable");
    refused(keys_leave<OneInChild>(2), ", and the `stop` of test::per_unit");
}

TEST_CASE("a construction failure keeps its code, phase and HGL raise site (RUN-4, CRUN-6)") {
    const hglrt::testing::Entry entry = [](hgraph::Wiring&, datetime) { fails_while_wiring(); };
    try {
        (void)hglrt::testing::run(entry);
        FAIL("the run did not fail");
    } catch (const std::exception& failure) {
        const std::optional<hglrt::error> carried = hglrt::carried_error(failure);
        REQUIRE(carried.has_value());
        CHECK(carried->code == "value.missing_key");
        REQUIRE(carried->context.has_value());
        CHECK(carried->context->node == "graph");
        CHECK(carried->context->phase == "construction");
        CHECK(carried->context->evaluation_time == start);
        CHECK(hglrt::describe(failure) ==
              "value.missing_key: no seed (in graph, construction, at 1970-01-01T00:00:00.000001), "
              "raised at audit/construction.hgl:6");
    }
}

TEST_CASE("an ordinary construction failure keeps its message, cause and phase (RUN-4, CRUN-6)") {
    const hglrt::testing::Entry entry = [](hgraph::Wiring&, datetime) {
        throw std::length_error("too much text");
    };
    try {
        (void)hglrt::testing::run(entry);
        FAIL("the run did not fail");
    } catch (const std::exception& failure) {
        CHECK(std::string{failure.what()} == "too much text");
        const std::optional<hglrt::error> carried = hglrt::carried_error(failure);
        REQUIRE(carried.has_value());
        CHECK_FALSE(carried->code.has_value());
        CHECK(carried->message == "too much text");
        REQUIRE(carried->context.has_value());
        CHECK(carried->context->node == "graph");
        CHECK(carried->context->phase == "construction");
        CHECK(carried->context->evaluation_time == start);
        CHECK(hglrt::describe(failure) ==
              "too much text (in graph, construction, at 1970-01-01T00:00:00.000001)");
        const auto* nested = dynamic_cast<const std::nested_exception*>(&failure);
        REQUIRE(nested != nullptr);
        bool original_cause = false;
        try {
            nested->rethrow_nested();
        } catch (const std::length_error& cause) {
            original_cause = std::string{cause.what()} == "too much text";
        }
        CHECK(original_cause);
    }
}

TEST_CASE("root construction raising a retained error keeps both contexts (RUN-4, CRUN-6, ERR-8)") {
    hglrt::error retained = hglrt::make_error("first", "convert.invalid");
    retained.context = hgraph::ErrorContext{"m::origin@1", "evaluate", start + 2us};
    const hglrt::testing::Entry entry = [retained](hgraph::Wiring&, datetime) {
        hglrt::raise(retained);
    };
    try {
        (void)hglrt::testing::run(entry);
        FAIL("the run did not fail");
    } catch (const std::exception& failure) {
        const std::optional<hglrt::error> carried = hglrt::carried_error(failure);
        REQUIRE(carried.has_value());
        CHECK(carried->code == "convert.invalid");
        REQUIRE(carried->context.has_value());
        CHECK(carried->context->node == "m::origin@1");
        CHECK(carried->context->phase == "evaluate");
        CHECK(carried->context->evaluation_time == start + 2us);
        const std::optional<hgraph::ErrorContext> construction =
            hglrt::construction_context(failure);
        REQUIRE(construction.has_value());
        CHECK(construction->node == "graph");
        CHECK(construction->phase == "construction");
        CHECK(construction->evaluation_time == start);
        CHECK(hglrt::describe(failure) ==
              "convert.invalid: first (in m::origin@1, evaluate, at 1970-01-01T00:00:00.000003) "
              "(while building graph, construction, at 1970-01-01T00:00:00.000001)");
    }
}

TEST_CASE("a run in real time starts at the host clock's present (CRUN-2, RUN-3)") {
    const datetime before = std::chrono::floor<hglrt::duration>(hgraph::engine_clock::now());
    const auto [present, none] = hglrt::testing::resolved({}, Mode::real_time);
    CHECK(present >= before);
    CHECK_FALSE(none.has_value());
    CHECK(hglrt::testing::resolved({.length = 1s}, Mode::real_time).second.has_value());
    // A start given is kept.
    CHECK(hglrt::testing::resolved({.start = start + 1s}, Mode::real_time).first == start + 1s);
}

void fails_while_wiring() {
#line 6 "audit/construction.hgl"
    hglrt::fail("value.missing_key", "no seed");
}

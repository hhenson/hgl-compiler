// Unit tests of a capture and of the temporal values of errors and results
// (capture.h), on nodes and child graphs written by hand as the compiler
// writes them, each run in an hgraph graph in simulation. Each observing node
// keeps what it saw in a list of the test's, which the test then reads.
#include "core_nodes.h"

#include <hgraph/types/subgraph_wiring.h>

#include <hglrt/capabilities.h>
#include <hglrt/capture.h>
#include <hglrt/endpoints.h>
#include <hglrt/key_sets.h>
#include <hglrt/keyed.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <algorithm>
#include <array>
#include <chrono>
#include <exception>
#include <map>
#include <optional>
#include <source_location>
#include <stdexcept>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace {

using hglrt::datetime;
using hglrt::i64;
using hglrt::testing::Dense;
using namespace std::chrono_literals;

using hglrt_test::start;

using hglrt_test::replayed;

TEST_CASE("child lookup follows input aliases and appends the local path (FN-3, TIME-10)") {
    using Port = hgraph::WiringPortRef;
    const auto* schema = hgraph::schema_descriptor<hgraph::TS<i64>>::ts_meta();
    hglrt::detail::Connections child;
    const hglrt::detail::Endpoint whole{1, 0, {1}, {}};
    const hglrt::detail::Endpoint first{1, 0, {1, 0}, {}};
    const hglrt::detail::Endpoint pair{0, 0, {}, {whole, first}};
    const hglrt::detail::Endpoint swapped{0, 0, {}, {first, whole}};
    CHECK(hglrt::detail::Binding(pair).hash != hglrt::detail::Binding(swapped).hash);
    child.inputs = {whole, first, first};
    // Visit out of order, including a repeat and a different projection.
    CHECK(child.resolve(Port::boundary_source(2, {}, schema)) == first);
    CHECK(child.resolve(Port::boundary_source(0, {0}, schema)) == first);
    CHECK(child.resolve(Port::boundary_source(1, {}, schema)) == first);
    CHECK_FALSE(child.resolve(Port::boundary_source(0, {1}, schema)) == first);
    CHECK(child.resolve(Port::boundary_source(0, {}, schema)) == whole);
}

struct ReferenceAdapters {
    using S = hgraph::TS<i64>;
    using Argument = hglrt::detail::CaptureArgument<hgraph::Port<hgraph::REF<S>>>;
    static constexpr auto name = "test::reference_adapters";

    static hgraph::Port<S> compose(hgraph::Wiring& wiring, Argument::Type a, Argument::Type b,
                                   Argument::Type c) {
        const auto left = Argument::inside(wiring, a);
        CHECK(left.node() == Argument::inside(wiring, b).node());
        CHECK(left.node() != Argument::inside(wiring, c).node());
        const auto split = hglrt::split_reference<S>(wiring, a);
        CHECK(split.node() == hglrt::split_reference<S>(wiring, b).node());
        CHECK(split.node() != hglrt::split_reference<S>(wiring, c).node());
        return split;
    }
};

TEST_CASE("FN-3, FN-16: capture and map adapters share by the original designation") {
    hgraph::Wiring wiring;
    hglrt::Calls root;
    const auto x = replayed(wiring, Dense<i64>{7});
    const auto y = replayed(wiring, Dense<i64>{7, 8});
    using Argument = ReferenceAdapters::Argument;
    const auto a = Argument::outside(wiring, x);
    const auto b = Argument::outside(wiring, x);
    const auto c = Argument::outside(wiring, y);
    const std::array inputs{a.erased(), b.erased(), c.erased()};
    (void)hglrt::compile_child<ReferenceAdapters>(wiring, hglrt::Calls::inputs(inputs));
}

/// `fn attempt(value: i64) -> i64 { state count: i64 = 0; when { count += 1;
/// if value < 0 { fail }; return count } }`: counts its evaluations, and
/// fails on a negative input after it counted it.
struct Attempt {
    inline static std::vector<datetime> stops;
    static void stop(hgraph::DateTime now) { stops.push_back(now); }

    static constexpr auto name = "test::attempt";

    static void start(hgraph::State<i64> state) { state.set(i64{0}); }

    static void eval(hgraph::In<"value", hgraph::TS<i64>> value, hgraph::State<i64> state,
                     hgraph::Out<hgraph::TS<i64>> out) {
        i64& count = state.modify();
        count = hglrt::add__i64_i64(count, 1);
        if (value.value() < 0) {
            hglrt::fail(hglrt::codes::out_of_range, "negative input");
        }
        out.set(count);
    }
};

/// The graph the compiler writes for `capture(attempt, value)`; `final`, and
/// named by a string, as a child written by hand may be.
struct CapturedAttempt final {
    inline static const std::string name{"test::capture(attempt)"};

    static hgraph::Port<hgraph::TS<i64>> compose(hgraph::Wiring& wiring,
                                                 hgraph::Port<hgraph::TS<i64>> value) {
        return hgraph::wire<Attempt>(wiring, value);
    }
};

TEST_CASE("ERR-8: the next input starts a fresh part when only .value is read") {
    Attempt::stops.clear();
    const auto result = hglrt::testing::evaluate<i64>([](hgraph::Wiring& wiring, datetime) {
        const auto input = replayed(wiring, Dense<i64>{5, -3, 7});
        const auto boundary = hglrt::capture<CapturedAttempt>(wiring, input);
        hgraph::wire<hglrt_test::Record>(wiring, hglrt::captured_value(boundary),
                                         hglrt::str{hglrt::testing::run_output});
    });
    CHECK(result.entries == hglrt::testing::Recorded<i64>{{start, 1}, {start + 2us, 1}});
    CHECK(Attempt::stops == std::vector<datetime>{start + 1us, start + 2us});
}

/// What an observer saw of a capture in one evaluation.
struct Seen {
    datetime at;
    std::optional<i64> value;
    bool error_valid;
    std::optional<std::string> error_code;

    friend bool operator==(const Seen&, const Seen&) = default;
};

std::vector<Seen> seen;

/// `fn observe(value: i64, failure: error) { when valid([]) { ... } }`: what
/// it is given, whichever woke it.
struct Observe {
    static constexpr auto name = "test::observe";

    static void
    eval(hgraph::In<"value", hgraph::TS<i64>, hgraph::InputValidity::Unchecked> value,
         hgraph::In<"failure", hgraph::TS<hglrt::error>, hgraph::InputValidity::Unchecked> failure,
         hgraph::DateTime now) {
        std::optional<std::string> code;
        if (hglrt::fn_modified(failure)) {
            code = hglrt::checked_whole(failure).code.value_or("(no code)");
        }
        seen.push_back(Seen{now, hglrt::fn_modified(value) ? std::optional<i64>{value.value()} : std::nullopt,
                            hglrt::fn_valid(failure), code});
    }
};

TEST_CASE("a capture gives the call's value and ticks its error with each failure (ERR-7, ERR-8)") {
    const auto check_restart = [](const Dense<i64>& input, const std::vector<datetime>& stops,
                                  const std::vector<Seen>& publications) {
        seen.clear();
        Attempt::stops.clear();
        (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
            const auto boundary = hglrt::capture<CapturedAttempt>(wiring, replayed(wiring, input));
            hgraph::wire<Observe>(wiring, hglrt::captured_value(boundary), hglrt::captured_error(boundary));
        });
        CHECK(Attempt::stops == stops);
        CHECK(seen == publications);
    };

    // ERR-8: the successor starts on the next publication with a fresh
    // count and the last error held.
    SUBCASE("an input gap after failure") {
        check_restart(
            {5, -3, std::nullopt, 7}, {start + 1us, start + 3us},
            {
                {start, 1, false, std::nullopt},
                {start + 1us, std::nullopt, true, "numeric.out_of_range"},
                {start + 3us, 1, true, std::nullopt},
            });
    }

    SUBCASE("consecutive input ticks after failure") {
        check_restart(
            {5, -3, -3, -3, 7}, {start + 1us, start + 2us, start + 3us, start + 4us},
            {
                {start, 1, false, std::nullopt},
                {start + 1us, std::nullopt, true, "numeric.out_of_range"},
                {start + 2us, std::nullopt, true, "numeric.out_of_range"},
                {start + 3us, std::nullopt, true, "numeric.out_of_range"},
                {start + 4us, 1, true, std::nullopt},
            });
    }
}

TEST_CASE("restart false ends only this capture on its first failure (ERR-8)") {
    seen.clear();
    Attempt::stops.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto boundary = hglrt::capture_with_restart<CapturedAttempt>(
            wiring, false, replayed(wiring, Dense<i64>{5, -3, 7, -4}));
        hgraph::wire<Observe>(wiring, hglrt::captured_value(boundary), hglrt::captured_error(boundary));
    });
    CHECK(Attempt::stops == std::vector<datetime>{start + 1us});
    CHECK(seen == std::vector<Seen>{{start, 1, false, std::nullopt},
                                    {start + 1us, std::nullopt, true, "numeric.out_of_range"}});
}

std::vector<hglrt::error> errors;

/// Keeps each error it is given.
struct KeepErrors {
    static constexpr auto name = "test::keep_errors";

    static void eval(hgraph::In<"failure", hgraph::TS<hglrt::error>> failure) {
        errors.push_back(hglrt::checked_whole(failure));
    }
};

// FN-3, ERR-8: a failure stops the whole child, so count evaluations
// without failing and inspect the counts only after the run.
struct CountSink {
    static constexpr auto name = "test::count_sink";
    inline static std::array<int, 2> visits{};

    static void eval(hgraph::In<"value", hgraph::TS<i64>>, hgraph::Scalar<"tag", i64> tag) {
        ++visits.at(static_cast<std::size_t>(tag.value()));
    }
};

struct CapturedSinks {
    static void compose(hgraph::Wiring& wiring, hgraph::Port<hgraph::TS<i64>> a,
                        hgraph::Port<hgraph::TS<i64>> b) {
        hglrt::shared_node<CountSink>(wiring, a, i64{0});
        hglrt::shared_node<CountSink>(wiring, b, i64{0});
        hglrt::shared_node<CountSink>(wiring, b, i64{1});
    }
};

TEST_CASE("aliased capture inputs share a sink only for equal configurations (FN-3)") {
    CountSink::visits = {};
    errors.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto input = replayed(wiring, Dense<i64>{7, -1, 8, 9});
        const auto boundary = hglrt::capture<CapturedSinks>(wiring, input, input);
        hgraph::wire<KeepErrors>(wiring, hglrt::captured_error(boundary));
    });
    CHECK(errors.empty());
    CHECK(CountSink::visits[0] == 4);
    CHECK(CountSink::visits[1] == 4);
}

/// A sink with two distinct raise sites for equal errors (ERR-4, ERR-17).
struct Check {
    static constexpr auto name = "test::check";

    static void eval(hgraph::In<"value", hgraph::TS<i64>> value) {
        if (value.value() == 0) {
            hglrt::fail(hglrt::codes::division_by_zero, "zero");
        }
        if (value.value() == -1) {
            hglrt::fail(hglrt::codes::division_by_zero, "zero");
        }
    }
};

/// The graph the compiler writes for `capture(check, value)`, which gives
/// nothing.
struct CapturedCheck {
    static constexpr auto name = "test::capture(check)";

    static void compose(hgraph::Wiring& wiring, hgraph::Port<hgraph::TS<i64>> value) {
        hgraph::wire<Check>(wiring, value);
    }
};

TEST_CASE("a capture of a call with no result is its error alone, with where it failed (ERR-4, ERR-7)") {
    errors.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const hgraph::Port<hgraph::TS<hglrt::error>> boundary =
            hglrt::capture<CapturedCheck>(wiring, replayed(wiring, Dense<i64>{1, 0, 2, -1}));
        hgraph::wire<KeepErrors>(wiring, hglrt::captured_error(boundary));
    });
    REQUIRE(errors.size() == 2);
    CHECK(errors[0].code == "numeric.division_by_zero");
    CHECK(errors[0].message == "zero");
    CHECK(errors[0] == errors[1]);
    REQUIRE(errors[0].place.where.line() != 0);
    REQUIRE(errors[1].place.where.line() != 0);
    CHECK(errors[0].place.where.line() != errors[1].place.where.line());
    // ERR-17.7: a later raise keeps the tick's place.
    try {
        hglrt::raise(errors[0]);
    } catch (const hglrt::Failure& failure) {
        CHECK(failure.where().line() == errors[0].place.where.line());
    }
    // ERR-4: "On first graph failure, attach original node identity, phase,
    // and evaluation time".
    REQUIRE(errors[0].context.has_value());
    CHECK(errors[0].context->node.find("test::check") != std::string::npos);
    CHECK(errors[0].context->phase == "evaluate");
    CHECK(errors[0].context->evaluation_time == start + 1us);
    REQUIRE(errors[1].context.has_value());
    CHECK(errors[1].context->evaluation_time == start + 3us);
    CHECK(errors[1].context->node == errors[0].context->node);
}

struct PreparedCheck {
    static constexpr auto name = "test::prepared_check";
    static void start() {
        hglrt::prepare_store_key([]() -> hglrt::str {
            hglrt::fail(hglrt::codes::unset_read, "no key yet");
        }, std::source_location::current());
    }
    static void eval(hgraph::DateTime) {}
};

struct CheckAfterPreparation {
    static void compose(hgraph::Wiring& wiring, hgraph::Port<hgraph::TS<i64>> value) {
        hgraph::wire<PreparedCheck>(wiring);
        CapturedCheck::compose(wiring, value);
    }
};

TEST_CASE("a handled key read leaves the next evaluation failure capturable (CAP-6, ERR-4, ERR-8)") {
    errors.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto input = replayed(wiring, Dense<i64>{0, 0});
        hgraph::wire<KeepErrors>(wiring, hglrt::capture<CheckAfterPreparation>(wiring, input));
    });
    REQUIRE(errors.size() == 2);
    for (const auto& failure : errors) {
        CHECK(failure.code == "numeric.division_by_zero");
        REQUIRE(failure.context.has_value());
        CHECK(failure.context->phase == "evaluate");
    }
    CHECK(errors.front().context->node == errors.back().context->node);
}

struct KeepPair {
    static constexpr auto name = "test::keep_pair";
    static void eval(hgraph::In<"left", hgraph::TS<hglrt::error>> left,
                     hgraph::In<"right", hgraph::TS<hglrt::error>> right) {
        errors.push_back(hglrt::checked_whole(left));
        errors.push_back(hglrt::checked_whole(right));
    }
};

TEST_CASE("sibling failures keep their own origins across restart (ERR-4, ERR-8)") {
    errors.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto input = replayed(wiring, Dense<i64>{0, 0});
        const auto left = hglrt::capture<CapturedCheck>(wiring, input);
        const auto right = hglrt::capture<CapturedCheck>(wiring, input);
        const auto* left_host = hglrt::detail::capture_host(left.node());
        const auto* right_host = hglrt::detail::capture_host(right.node());
        CHECK(left_host != right_host);
        // Both hosts must finish before either public result is read.
        wiring.add_rank_dependency(left.node(), right_host);
        wiring.add_rank_dependency(right.node(), left_host);
        hgraph::wire<KeepPair>(wiring, left, right);
    });
    REQUIRE(errors.size() == 4);
    for (const auto& failure : errors) {
        CHECK(failure.code == "numeric.division_by_zero");
        REQUIRE(failure.context.has_value());
    }
    CHECK(errors[0].context->node != errors[1].context->node);
    CHECK(errors[0].context->node == errors[2].context->node);
    CHECK(errors[1].context->node == errors[3].context->node);
}

struct TwoChecks {
    static void compose(hgraph::Wiring& wiring, hgraph::Port<hgraph::TS<i64>> a,
                        hgraph::Port<hgraph::TS<i64>> b) {
        hgraph::wire<Check>(wiring, a);
        hgraph::wire<Check>(wiring, b);
    }
};

TEST_CASE("identically named nodes keep separate origins across attempts (ERR-4)") {
    errors.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto boundary = hglrt::capture<TwoChecks>(wiring, replayed(wiring, Dense<i64>{0, 1, 0}),
                                                        replayed(wiring, Dense<i64>{1, 0, 1}));
        hgraph::wire<KeepErrors>(wiring, hglrt::captured_error(boundary));
    });
    REQUIRE(errors.size() == 3);
    for (const auto& failure : errors) {
        REQUIRE(failure.context.has_value());
    }
    CHECK(errors[0].context->node != errors[1].context->node);
    CHECK(errors[0].context->node == errors[2].context->node);
}

/// `fn fail_at_start(value: i64) -> i64 { start { fail } when { return value } }`.
struct FailAtStart {
    static constexpr auto name = "test::fail_at_start";

    static void start() { hglrt::fail(hglrt::codes::division_by_zero, "at start"); }

    static void eval(hgraph::In<"value", hgraph::TS<i64>> value, hgraph::Out<hgraph::TS<i64>> out) {
        out.set(value.value());
    }
};

struct CapturedStart {
    static constexpr auto name = "test::capture(fail_at_start)";

    static hgraph::Port<hgraph::TS<i64>> compose(hgraph::Wiring& wiring,
                                                 hgraph::Port<hgraph::TS<i64>> value) {
        return hgraph::wire<FailAtStart>(wiring, value);
    }
};

TEST_CASE("a failure of a start escapes a capture (ERR-8)") {
    bool silent = false;
    SUBCASE("with a first input") { silent = false; }
    SUBCASE("without any input ticks") { silent = true; }
    std::optional<hglrt::error> escaped;
    try {
        (void)hglrt::testing::run([silent](hgraph::Wiring& wiring, datetime) {
            const auto value = silent ? hglrt::never<hgraph::TS<i64>>(wiring) : replayed(wiring, Dense<i64>{1});
            const auto boundary = hglrt::capture<CapturedStart>(wiring, value);
            hgraph::wire<KeepErrors>(wiring, hglrt::captured_error(boundary));
        });
    } catch (const std::exception& failure) {
        escaped = hglrt::carried_error(failure);
    }
    REQUIRE(escaped.has_value());
    CHECK(escaped->code == "numeric.division_by_zero");
}

TEST_CASE("a capture runs hooks without an evaluation cycle (CRUN-1, ERR-8)") {
    Attempt::stops.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hglrt::keep(wiring, hglrt::capture<CapturedAttempt>(wiring, replayed(wiring, Dense<i64>{5})));
    }, {.length = 0us});
    CHECK(Attempt::stops == std::vector<datetime>{start});

    std::optional<hglrt::error> escaped;
    try {
        (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
            hglrt::keep(wiring, hglrt::capture<CapturedStart>(wiring, replayed(wiring, Dense<i64>{5})));
        }, {.length = 0us});
    } catch (const std::exception& failure) {
        escaped = hglrt::carried_error(failure);
    }
    REQUIRE(escaped.has_value());
    CHECK(escaped->code == "numeric.division_by_zero");
}

// An upstream evaluation must not preempt the captured start hook.
TEST_CASE("a captured start fails before its argument evaluates (CRUN-1, TIME-5)") {
    try {
        (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
            auto argument = hgraph::wire<Attempt>(wiring, replayed(wiring, Dense<i64>{-1}));
            hglrt::keep(wiring, hglrt::capture<CapturedStart>(wiring, argument));
        });
        FAIL("the start hook did not fail");
    } catch (const std::exception& failure) {
        const auto escaped = hglrt::carried_error(failure);
        REQUIRE(escaped.has_value());
        CHECK(escaped->code == "numeric.division_by_zero");
    }
}

void fail_hook();

struct BadStop {
    static constexpr auto name = "test::bad_stop";
    static void eval(hgraph::DateTime) {}
    static void stop() { fail_hook(); }
};

struct CapturedStop {
    static hgraph::Port<hgraph::TS<i64>> compose(hgraph::Wiring& wiring, hgraph::Port<hgraph::TS<i64>> value) {
        const auto result = hgraph::wire<Attempt>(wiring, value);
        hgraph::wire<BadStop>(wiring);
        return result;
    }
};

struct Competitor {
    static constexpr auto name = "test::competitor";
    inline static bool ran = false;
    static void eval(hgraph::In<"value", hgraph::TS<i64>>, hgraph::Out<hgraph::TS<i64>>) {
        ran = true;
        hglrt::fail(hglrt::codes::out_of_range, "late sibling ran");
    }
};

// TIME-2.2: force an observable evaluation between host and result.
// The stop failure inside the host must prevent this node from running.
void compete(hgraph::Wiring& wiring, const hgraph::Port<hgraph::TS<i64>>& input,
             const hgraph::WiringInstance* result) {
    Competitor::ran = false;
    const auto other = hgraph::wire<Competitor>(wiring, input);
    wiring.add_rank_dependency(other.node(), hglrt::detail::capture_host(result));
    wiring.add_rank_dependency(result, other.node());
    hglrt::keep(wiring, other);
}

/// Wires `Graph` under a capture. `errors` keeps what the capture takes.
template <class Graph>
void keep_captured(hgraph::Wiring& wiring, const Dense<i64>& values, bool competing = false) {
    errors.clear();
    const auto input = replayed(wiring, values);
    const auto boundary = hglrt::capture<Graph>(wiring, input);
    if (competing) {
        compete(wiring, input, boundary.node());
    }
    hgraph::wire<KeepErrors>(wiring, hglrt::captured_error(boundary));
}

template <class Graph>
void run_captured(const Dense<i64>& values, bool competing = false) {
    (void)hglrt::testing::run(
        [&](hgraph::Wiring& wiring, datetime) { keep_captured<Graph>(wiring, values, competing); });
}

/// Under an SDK executor driven directly, and not by the library's host.
template <class Graph>
void run_standalone(const Dense<i64>& values, bool competing = false) {
    hgraph::Wiring wiring;
    keep_captured<Graph>(wiring, values, competing);
    hgraph::GraphExecutorBuilder builder;
    builder.graph_builder(std::move(wiring).finish())
        .start_time(start)
        .end_time(start + std::chrono::microseconds{values.size()});
    auto executor = builder.make_executor();
    executor.view().run();
}

/// `run` has to let an exception out, which goes to `check`.
template <class Run, class Check>
void require_escape(Run run, Check check) {
    try {
        run();
    } catch (const std::exception& failure) {
        check(failure);
        return;
    }
    FAIL("the exception did not escape");
}

template <class Graph, class Check>
void check_escape(const Dense<i64>& values, Check check, bool competing = false) {
    require_escape([&] { run_captured<Graph>(values, competing); }, check);
}

template <class Graph>
void check_hook_escape(const Dense<i64>& values, bool competing = false) {
    check_escape<Graph>(values, [](const std::exception& failure) {
        const auto escaped = hglrt::carried_error(failure);
        REQUIRE(escaped.has_value());
        CHECK(escaped->code == "numeric.division_by_zero");
        const auto site = hglrt::raised_at(failure);
        REQUIRE(site.has_value());
        CHECK(site->line() == 17);
        CHECK(hglrt::describe(failure).find("raised at audit/hooks.hgl:17") != std::string::npos);
    }, competing);
}

TEST_CASE("a failed stop ends the run and the rest of the part still stops (ERR-8, ERR-17)") {
    Attempt::stops.clear();
    check_hook_escape<CapturedStop>({-1, 2});
    CHECK(errors.empty());
    CHECK(Attempt::stops == std::vector<datetime>{start});
}

TEST_CASE("a failed stop also escapes a standalone SDK executor (ERR-8, ERR-17)") {
    Attempt::stops.clear();
    require_escape([] { run_standalone<CapturedStop>({-1, 2}, true); }, [](const std::exception& failure) {
        const auto escaped = hglrt::carried_error(failure);
        REQUIRE(escaped.has_value());
        CHECK(escaped->code == "numeric.division_by_zero");
    });
    CHECK_FALSE(Competitor::ran);
    CHECK(errors.empty());
    CHECK(Attempt::stops == std::vector<datetime>{start});
}

TEST_CASE("the initial host stops the failed part at its own rank (TIME-2, ERR-17)") {
    check_hook_escape<CapturedStop>({-1}, true);
    CHECK_FALSE(Competitor::ran);
    CHECK(errors.empty());
}

/// The nodes of one cycle in the order they ran. A part is 0, and any other node
/// the number of steps that it is after the input.
std::map<datetime, std::vector<i64>> ran;

struct Step {
    static constexpr auto name = "test::step";
    static void eval(hgraph::In<"value", hgraph::TS<i64>> value, hgraph::Scalar<"steps", i64> steps,
                     hgraph::DateTime now, hgraph::Out<hgraph::TS<i64>> out) {
        ran[now].push_back(steps.value());
        out.set(value.value());
    }
};

struct LastStep {
    static constexpr auto name = "test::last_step";
    static void eval(hgraph::In<"value", hgraph::TS<i64>>, hgraph::Scalar<"steps", i64> steps,
                     hgraph::DateTime now) {
        ran[now].push_back(steps.value());
    }
};

struct RanPart {
    static constexpr auto name = "test::ran_part";
    static void eval(hgraph::In<"value", hgraph::TS<i64>> value, hgraph::DateTime now,
                     hgraph::Out<hgraph::TS<i64>> out) {
        ran[now].push_back(0);
        if (value.value() < 0) {
            hglrt::fail(hglrt::codes::out_of_range, "negative input");
        }
        out.set(value.value());
    }
};

struct DropValue {
    static constexpr auto name = "test::drop_value";
    static void eval(hgraph::In<"value", hgraph::TS<i64>>) {}
};

/// A part with several arguments, one of them by its designation.
struct RankedPart {
    using S = hgraph::TS<i64>;
    static hgraph::Port<S> compose(hgraph::Wiring& wiring, hgraph::Port<S> value, hgraph::Port<S> other,
                                   hgraph::Port<hgraph::REF<S>> designated) {
        hgraph::wire<CountSink>(wiring, other, i64{0});
        hgraph::wire<CountSink>(wiring, designated.as<S>(), i64{1});
        return hgraph::wire<RanPart>(wiring, value);
    }
};

/// Three steps after `value`, and a part that depends on the one numbered `After`.
template <int After>
struct RankedCapture {
    using S = hgraph::TS<i64>;
    static constexpr auto name = "test::ranked_capture";
    static hgraph::Port<S> compose(hgraph::Wiring& wiring, hgraph::Port<S> value) {
        const auto one = hgraph::wire<Step>(wiring, value, i64{1});
        const auto two = hgraph::wire<Step>(wiring, one, i64{2});
        hgraph::wire<LastStep>(wiring, two, i64{3});
        const auto given = After == 0 ? value : one;
        return hglrt::captured_value(hglrt::capture<RankedPart>(wiring, given, given, given));
    }
};

/// Each cycle ran a part before the step two after its argument, and after its
/// argument. The order of two nodes of one rank is undefined.
void check_ranks(std::size_t cycles, i64 after) {
    REQUIRE(ran.size() == cycles);
    for (const auto& [now, nodes] : ran) {
        CAPTURE(now);
        REQUIRE(nodes.size() == 4);
        const auto place = [&](i64 node) { return std::ranges::find(nodes, node) - nodes.begin(); };
        CHECK(place(0) < place(after + 2));
        if (after != 0) {
            CHECK(place(after) < place(0));
        }
    }
}

template <int After>
void check_part_ranks() {
    // The third, the fourth and the last cycle start a part anew.
    const Dense<i64> values{1, -1, -2, 3, -4, 5};
    SUBCASE("in the graph of a run") {
        ran.clear();
        (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
            hgraph::wire<DropValue>(wiring, RankedCapture<After>::compose(wiring, replayed(wiring, values)));
        });
        check_ranks(values.size(), After);
    }
    SUBCASE("in a child graph, whose input has no producer there") {
        ran.clear();
        (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
            hgraph::wire<DropValue>(wiring, hgraph::nested_<RankedCapture<After>>(wiring, replayed(wiring, values)));
        });
        check_ranks(values.size(), After);
    }
}

TEST_CASE("a part of an input runs one rank after it, a fresh one too (TIME-2, ERR-8)") {
    check_part_ranks<0>();
}

TEST_CASE("a part runs at the rank after its argument, a fresh one too (TIME-2, ERR-8)") {
    check_part_ranks<1>();
}

template <class Inner>
struct NestedCapture {
    static hgraph::Port<hgraph::TS<i64>> compose(hgraph::Wiring& wiring, hgraph::Port<hgraph::TS<i64>> value) {
        const auto boundary = hglrt::capture<Inner>(wiring, value);
        return hglrt::captured_value(boundary);
    }
};

TEST_CASE("the stop of a failed part escapes every enclosing capture (ERR-8)") {
    Attempt::stops.clear();
    check_hook_escape<NestedCapture<CapturedStop>>({-1});
    CHECK(errors.empty());
    CHECK(Attempt::stops == std::vector<datetime>{start});
}

void fail_cleanup();

struct Cleanup {
    static constexpr auto name = "test::cleanup";
    inline static bool stopped = false;
    static void eval(hgraph::In<"value", hgraph::TS<i64>> value, hgraph::Out<hgraph::TS<i64>> out) {
        out.set(value.value());
    }
    static void stop(hgraph::DateTime now) {
        if (now != hglrt_test::start) {
            stopped = true;
            fail_cleanup();
        }
    }
};

struct RestartHook {
    static constexpr auto name = "test::restart_hook";
    static void start(hgraph::DateTime now) {
        if (now != hglrt_test::start) {
            fail_hook();
        }
    }
    static void eval(hgraph::In<"value", hgraph::TS<i64>>) {}
};

template <bool cleanup>
struct Restart {
    static hgraph::Port<hgraph::TS<i64>> compose(hgraph::Wiring& wiring, hgraph::Port<hgraph::TS<i64>> value) {
        if constexpr (cleanup) {
            // ERR-17.6: ensure the cleanup node has started when the next
            // start fails, before the enclosing boundary sees the error.
            hgraph::wire<RestartHook>(wiring, hgraph::wire<Cleanup>(wiring, value));
        } else {
            hgraph::wire<RestartHook>(wiring, value);
        }
        return hgraph::wire<Attempt>(wiring, value);
    }
};
using CapturedRestart = Restart<false>;

TEST_CASE("a restart failure keeps its raise site across captures (ERR-8, ERR-17)") {
    SUBCASE("direct restart") {
        check_hook_escape<CapturedRestart>({-1, 2});
        // ERR-8.2: the first evaluation reports its failure before the
        // next input triggers the failing start. Only that first error ticks.
        REQUIRE(errors.size() == 1);
        CHECK(errors.front().code == "numeric.out_of_range");
        REQUIRE(errors.front().context.has_value());
        CHECK(errors.front().context->phase == "evaluate");
        CHECK(errors.front().context->evaluation_time == start);
    }
    SUBCASE("an equal cleanup failure at another site leaves the first site intact") {
        Cleanup::stopped = false;
        check_hook_escape<NestedCapture<Restart<true>>>({-1, 2});
        CHECK(Cleanup::stopped);
        CHECK(errors.empty());
    }
    SUBCASE("inside an enclosing capture") {
        check_hook_escape<NestedCapture<CapturedRestart>>({-1, 2});
        // The inner boundary consumed the evaluation failure.
        CHECK(errors.empty());
    }
}

void fail_first();
void fail_second();

/// -1 fails as HGL does, -2 and -3 as only the host can. -4 and -5 catch an
/// HGL failure themselves before they fail as the host and as HGL do, with the
/// text of the one they caught. -6 throws the host's from the handler, and -7
/// after the handler, while it still holds what it caught.
struct HostThrow {
    static constexpr auto name = "test::host_throw";
    static void eval(hgraph::In<"value", hgraph::TS<i64>> value, hgraph::Out<hgraph::TS<i64>> out) {
        const i64 given = value.value();
        std::exception_ptr kept;
        if (given == -7) {
            try {
                fail_first();
            } catch (const hglrt::Failure&) {
                kept = std::current_exception();
            }
        }
        if (given == -4 || given == -5) {
            try {
                fail_first();
            } catch (const hglrt::Failure&) {
            }
        }
        if (given == -6) {
            try {
                hglrt::fail("test.code", "the same text");
            } catch (const hglrt::Failure& caught) {
                throw std::length_error(caught.what());
            }
        }
        if (given == -1 || given == -5) {
            fail_second();
        }
        if (given == -2 || given == -4 || given == -7) {
            throw std::length_error("the same text");
        }
        if (given == -3) {
            throw 3;
        }
        out.set(given);
    }
};

struct CapturedHostThrow {
    static hgraph::Port<hgraph::TS<i64>> compose(hgraph::Wiring& wiring, hgraph::Port<hgraph::TS<i64>> value) {
        return hgraph::wire<HostThrow>(wiring, value);
    }
};

/// hgraph's root graph names the node and nests what was thrown.
void check_host_exception(const std::exception& failure) {
    CHECK_FALSE(hglrt::carried_error(failure).has_value());
    CHECK(hglrt::describe(failure).find("the same text") != std::string::npos);
    CHECK_THROWS_AS(std::rethrow_if_nested(failure), std::length_error);
}

template <class Graph>
void check_host_escape(const Dense<i64>& values) {
    check_escape<Graph>(values, check_host_exception);
}

TEST_CASE("an exception of the host escapes every capture as no HGL failure (ERR-1, ERR-8)") {
    SUBCASE("in the first part") {
        check_host_escape<CapturedHostThrow>({-2, 4});
        CHECK(errors.empty());
    }
    SUBCASE("one that is no std::exception") {
        check_escape<CapturedHostThrow>({-3, 4}, [](const std::exception& failure) {
            CHECK_FALSE(hglrt::carried_error(failure).has_value());
            CHECK(hglrt::describe(failure).find("unknown error") != std::string::npos);
        });
        CHECK(errors.empty());
    }
    SUBCASE("inside an enclosing capture") {
        check_host_escape<NestedCapture<CapturedHostThrow>>({-2, 4});
        CHECK(errors.empty());
    }
    SUBCASE("after an HGL failure that the same evaluation caught") {
        check_host_escape<CapturedHostThrow>({-4, 4});
        CHECK(errors.empty());
    }
    SUBCASE("while an HGL failure with its text is still held") {
        check_host_escape<CapturedHostThrow>({-7, 4});
        CHECK(errors.empty());
    }
    SUBCASE("in the place of a coded HGL failure") {
        check_host_escape<CapturedHostThrow>({-6, 4});
        CHECK(errors.empty());
    }
    SUBCASE("in a later part, after HGL failures that the capture takes") {
        check_host_escape<CapturedHostThrow>({-1, -5, 4, -2, 5});
        // An HGL failure with no code is still captured, at its own place.
        REQUIRE(errors.size() == 2);
        for (const auto& failure : errors) {
            CHECK_FALSE(failure.code.has_value());
            CHECK(failure.message == "the same text");
            CHECK(failure.place.where.line() == 43);
        }
    }
}

TEST_CASE("an exception of the host also escapes a standalone SDK executor (ERR-1, ERR-8)") {
    require_escape([] { run_standalone<CapturedHostThrow>({-1, -2, 4}); }, check_host_exception);
    // The HGL failure before it was captured.
    CHECK(errors.size() == 1);
}

TEST_CASE("an uncaptured failure is reported at its own place, not that of an equal one caught before (ERR-17)") {
    try {
        (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
            hglrt::keep(wiring, hgraph::wire<HostThrow>(wiring, replayed(wiring, Dense<i64>{-5})));
        });
        FAIL("the failure did not escape");
    } catch (const std::exception& failure) {
        const auto site = hglrt::raised_at(failure);
        REQUIRE(site.has_value());
        CHECK(site->line() == 43);
        const auto carried = hglrt::carried_error(failure);
        REQUIRE(carried.has_value());
        CHECK_FALSE(carried->code.has_value());
    }
}

/// Raises hgraph's own exception, as native code may. A negative input raises
/// again an error that first failed in a `start`.
struct CountedFailure {
    static constexpr auto name = "test::counted_failure";
    static void eval(hgraph::In<"value", hgraph::TS<i64>> value, hgraph::Out<hgraph::TS<i64>>) {
        hgraph::CanonicalError failure{.code = std::nullopt, .message = "counted", .context = std::nullopt};
        if (value.value() < 0) {
            failure.context = hgraph::ErrorContext{"test::earlier", "start", start};
        }
        hglrt::count_failure(failure);
        throw hgraph::ExecutionFailure{failure};
    }
};

struct CapturedCounted {
    static hgraph::Port<hgraph::TS<i64>> compose(hgraph::Wiring& wiring, hgraph::Port<hgraph::TS<i64>> value) {
        return hgraph::wire<CountedFailure>(wiring, value);
    }
};

/// Raises a failure as hgraph's own exception.
[[noreturn]] void fail_counted(std::string message) {
    const hgraph::CanonicalError failure{
        .code = std::nullopt, .message = std::move(message), .context = std::nullopt};
    hglrt::count_failure(failure);
    throw hgraph::ExecutionFailure{failure};
}

/// Handles a counted failure and then throws the host's exception.
struct HostThrowAfterCount {
    static constexpr auto name = "test::host_throw_after_count";
    static void eval(hgraph::In<"value", hgraph::TS<i64>>, hgraph::Out<hgraph::TS<i64>>) {
        try {
            fail_counted("the same text");
        } catch (const hgraph::ExecutionFailure&) {
        }
        throw std::length_error("the same text");
    }
};

struct CapturedHostThrowAfterCount {
    static hgraph::Port<hgraph::TS<i64>> compose(hgraph::Wiring& wiring, hgraph::Port<hgraph::TS<i64>> value) {
        return hgraph::wire<HostThrowAfterCount>(wiring, value);
    }
};

TEST_CASE("an exception of the host escapes a capture after a counted failure was handled (ERR-1, ERR-8)") {
    check_host_escape<CapturedHostThrowAfterCount>({1, 2});
    CHECK(errors.empty());
}

TEST_CASE("a capture takes a failure raised as hgraph's own exception (ERR-4, ERR-8)") {
    run_captured<CapturedCounted>({1, -1});
    REQUIRE(errors.size() == 2);
    for (const auto& failure : errors) {
        CHECK_FALSE(failure.code.has_value());
        CHECK(failure.message == "counted");
        REQUIRE(failure.context.has_value());
    }
    CHECK(errors[0].context->phase == "evaluate");
    CHECK(errors[1].context->phase == "start");
}

/// Handles a failure of hgraph's own while it handles one of HGL's that first
/// failed in a `start`, and then lets that one go on.
struct RethrowAfterCount {
    static constexpr auto name = "test::rethrow_after_count";
    static void eval(hgraph::In<"value", hgraph::TS<i64>>, hgraph::Out<hgraph::TS<i64>>) {
        auto retained = hglrt::make_error("the same text");
        retained.context = hgraph::ErrorContext{"test::earlier", "start", start};
        try {
            hglrt::raise(retained);
        } catch (const hglrt::Failure&) {
            try {
                fail_counted("inner");
            } catch (const hgraph::ExecutionFailure&) {
            }
            throw;
        }
    }
};

struct CapturedRethrow {
    static hgraph::Port<hgraph::TS<i64>> compose(hgraph::Wiring& wiring, hgraph::Port<hgraph::TS<i64>> value) {
        return hgraph::wire<RethrowAfterCount>(wiring, value);
    }
};

TEST_CASE("a failure that goes on after its handler handled another keeps its record (ERR-4, ERR-8, ERR-17)") {
    run_captured<CapturedRethrow>({1});
    REQUIRE(errors.size() == 1);
    CHECK(errors.front().message == "the same text");
    CHECK(errors.front().place.where.line() != 0);
    REQUIRE(errors.front().context.has_value());
    CHECK(errors.front().context->phase == "start");
}

void fail_retained();

/// Handles the failure of each of `raises`, and holds them all from then on.
struct HoldFailures {
    static constexpr auto name = "test::hold_failures";
    inline static std::vector<void (*)()> raises;
    inline static std::vector<std::exception_ptr> held;
    static void eval(hgraph::In<"value", hgraph::TS<i64>> value, hgraph::Out<hgraph::TS<i64>> out) {
        if (held.empty()) {
            for (const auto raise : raises) {
                try {
                    raise();
                } catch (const hglrt::Failure&) {
                    held.push_back(std::current_exception());
                }
            }
        }
        out.set(value.value());
    }
};

/// Throws the held failure at the input's index. -1 raises an equal one of its
/// own, and -2 one of hgraph's. 10 and more first handles another of hgraph's,
/// and then throws the one at the index less 10. -3 holds one with the context
/// that hgraph is about to give, and then raises an equal one with none. -4
/// holds an equal one of hgraph's, and then throws the first one held.
struct ThrowHeld {
    static constexpr auto name = "test::throw_held";
    static void eval(hgraph::In<"value", hgraph::TS<i64>> value, hgraph::NodeView node, hgraph::DateTime now,
                     hgraph::Out<hgraph::TS<i64>>) {
        const i64 given = value.value();
        if (given == -3) {
            auto same = hglrt::make_error("the same text");
            same.context = hgraph::ErrorContext{
                std::string{name} + "@" + std::to_string(node.instance_identity()), "evaluate", now};
            try {
                hglrt::raise(same);
            } catch (const hglrt::Failure&) {
                HoldFailures::held.push_back(std::current_exception());
            }
        }
        if (given == -1 || given == -3) {
            fail_second();
        }
        if (given == -2) {
            fail_counted("the same text");
        }
        if (given == -4) {
            try {
                fail_counted("the same text");
            } catch (const hgraph::ExecutionFailure&) {
                HoldFailures::held.push_back(std::current_exception());
            }
        }
        if (given >= 10) {
            try {
                fail_counted("inner");
            } catch (const hgraph::ExecutionFailure&) {
            }
        }
        std::rethrow_exception(HoldFailures::held.at(given < 0 ? 0uz : static_cast<std::size_t>(given % 10)));
    }
};

struct CapturedHeld {
    static hgraph::Port<hgraph::TS<i64>> compose(hgraph::Wiring& wiring, hgraph::Port<hgraph::TS<i64>> value) {
        return hgraph::wire<ThrowHeld>(wiring, hgraph::wire<HoldFailures>(wiring, value));
    }
};

/// Runs `run` while the failures of `raises` are held.
template <class Run>
void while_held(std::vector<void (*)()> raises, Run run) {
    HoldFailures::raises = std::move(raises);
    HoldFailures::held.clear();
    run();
    HoldFailures::held.clear();
}

TEST_CASE("a failure held past its evaluation is captured with its own origin (ERR-4, ERR-8, ERR-17)") {
    const auto interrupting = hglrt::failures_interrupting_evaluation();
    // From the next node, in a later cycle, after an equal one, and again.
    while_held({fail_retained}, [] { run_captured<CapturedHeld>({0, 0, -1, 0}); });
    REQUIRE(errors.size() == 4);
    for (const auto at : {0uz, 1uz, 3uz}) {
        CHECK(errors[at].place.where.line() == 47);
        REQUIRE(errors[at].context.has_value());
        CHECK(errors[at].context->node == "test::earlier");
        CHECK(errors[at].context->phase == "start");
    }
    CHECK(errors[2].place.where.line() == 43);
    REQUIRE(errors[2].context.has_value());
    CHECK(errors[2].context->phase == "evaluate");
    // Four captures took two raises.
    CHECK(hglrt::failures_interrupting_evaluation() == interrupting);
}

/// The error says that its place is not known, also where it is raised again.
void check_unknown_place(const hglrt::error& captured) {
    const std::string_view said = ", raised at a place that is not known";
    require_escape([&] { hglrt::raise(captured); }, [&](const std::exception& failure) {
        CHECK(hglrt::describe(failure).ends_with(said));
    });
}

TEST_CASE("a capture gives no failure the place of another that is held (ERR-17)") {
    SUBCASE("equal ones are told apart by the context they had") {
        while_held({fail_first, fail_retained}, [] { run_captured<CapturedHeld>({0, 1}); });
        REQUIRE(errors.size() == 2);
        CHECK(errors[0].place.where.line() == 41);
        CHECK(errors[1].place.where.line() == 47);
    }
    SUBCASE("one keeps its place where another of hgraph's was handled before it") {
        while_held({fail_first}, [] { run_captured<CapturedHeld>({10}); });
        REQUIRE(errors.size() == 1);
        CHECK(errors[0].place.where.line() == 41);
    }
    SUBCASE("without one, the place is said not to be known") {
        while_held({fail_first, fail_second}, [] { run_captured<CapturedHeld>({0, 0}); });
        REQUIRE(errors.size() == 2);
        for (const auto& failure : errors) {
            check_unknown_place(failure);
        }
    }
    SUBCASE("nor where a new one is thrown while an equal one is held") {
        while_held({fail_first}, [] { run_captured<CapturedHeld>({0, 0, -1}); });
        REQUIRE(errors.size() == 3);
        CHECK(errors[0].place.where.line() == 41);
        CHECK(errors[1].place.where.line() == 41);
        check_unknown_place(errors[2]);
    }
    SUBCASE("nor where the held one has the context that the new one gets") {
        while_held({}, [] { run_captured<CapturedHeld>({-3}); });
        REQUIRE(errors.size() == 1);
        REQUIRE(errors[0].context.has_value());
        CHECK(errors[0].context->phase == "evaluate");
        check_unknown_place(errors[0]);
    }
    SUBCASE("nor where the one thrown is hgraph's") {
        while_held({fail_first}, [] { run_captured<CapturedHeld>({-2}); });
        REQUIRE(errors.size() == 1);
        check_unknown_place(errors[0]);
    }
    SUBCASE("nor where hgraph's is held too") {
        while_held({fail_first}, [] { run_captured<CapturedHeld>({0, -4}); });
        REQUIRE(errors.size() == 2);
        CHECK(errors[0].place.where.line() == 41);
        check_unknown_place(errors[1]);
    }
}

TEST_CASE("a capture leaves the count of interrupting failures as it was (ERR-8)") {
    // Whichever of the equal ones it was that left the part, and whether the
    // others are held, were captured before or are hgraph's own.
    const std::vector<Dense<i64>> runs{
        {0, 0}, {0, 0, -1}, {-1, 0}, {-2}, {0, -2}, {0, -2, 0}, {-3}, {0, -4}, {0, -4, 1}, {10}};
    for (const auto& inputs : runs) {
        for (const auto& raises : std::vector<std::vector<void (*)()>>{{fail_first}, {fail_first, fail_second}}) {
            const auto interrupting = hglrt::failures_interrupting_evaluation();
            while_held(raises, [&] { run_captured<CapturedHeld>(inputs); });
            CHECK(errors.size() == inputs.size());
            CHECK(hglrt::failures_interrupting_evaluation() == interrupting);
        }
    }
}

TEST_CASE("a failure held past its evaluation is reported at its own place with no capture (ERR-17)") {
    while_held({fail_retained}, [] {
        require_escape(
            [] {
                (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
                    hglrt::keep(wiring, CapturedHeld::compose(wiring, replayed(wiring, Dense<i64>{0})));
                });
            },
            [](const std::exception& failure) {
                const auto site = hglrt::raised_at(failure);
                REQUIRE(site.has_value());
                CHECK(site->line() == 47);
            });
    });
}

TEST_CASE("a failure that two held ones account for is reported with no line (ERR-17)") {
    while_held({fail_first, fail_second}, [] {
        require_escape(
            [] {
                (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
                    hglrt::keep(wiring, CapturedHeld::compose(wiring, replayed(wiring, Dense<i64>{0})));
                });
            },
            [](const std::exception& failure) {
                CHECK(hglrt::describe(failure).ends_with(", raised at a place that is not known"));
            });
    });
}

/// Throws the host's exception from the `start` of a second part, or from the
/// `stop` of the first.
template <bool stopping>
struct HostHook {
    static constexpr auto name = "test::host_hook";
    static void start(hgraph::DateTime now) {
        if (!stopping && now != hglrt_test::start) {
            throw std::length_error("too much text");
        }
    }
    static void eval(hgraph::In<"value", hgraph::TS<i64>>) {}
    static void stop() {
        if (stopping) {
            throw std::length_error("too much text");
        }
    }
};

template <bool stopping>
struct CapturedHostHook {
    static hgraph::Port<hgraph::TS<i64>> compose(hgraph::Wiring& wiring, hgraph::Port<hgraph::TS<i64>> value) {
        hgraph::wire<HostHook<stopping>>(wiring, value);
        return hgraph::wire<Attempt>(wiring, value);
    }
};

template <class Graph>
void check_host_hook_escape(std::string_view phase) {
    check_escape<Graph>({-1, 2}, [phase](const std::exception& failure) {
        CHECK(hglrt::describe(failure).find("too much text") != std::string::npos);
        const auto escaped = hglrt::carried_error(failure);
        REQUIRE(escaped.has_value());
        CHECK_FALSE(escaped->code.has_value());
        REQUIRE(escaped->context.has_value());
        CHECK(escaped->context->phase == phase);
    });
}

TEST_CASE("an exception of the host in a child's start or stop escapes a capture (ERR-8, RUN-4)") {
    SUBCASE("start") {
        check_host_hook_escape<CapturedHostHook<false>>("start");
        // The failure that ended the first part.
        REQUIRE(errors.size() == 1);
        CHECK(errors.front().code == "numeric.out_of_range");
    }
    SUBCASE("stop") {
        check_host_hook_escape<CapturedHostHook<true>>("stop");
        CHECK(errors.empty());
    }
    SUBCASE("start, inside an enclosing capture") {
        check_host_hook_escape<NestedCapture<CapturedHostHook<false>>>("start");
        CHECK(errors.empty());
    }
}

using Book = hglrt::dict<hglrt::str, i64>;
using BookDelta = hglrt::dict_delta<hglrt::str, i64>;
using BookSchema = hgraph::TSD<hglrt::str, hgraph::TS<i64>>;
using KeysSchema = hgraph::TSS<hglrt::str>;

/// 1 publishes `["a": 1]`, 2 updates `"a"`'s value alone, 3 adds `"b"`.
struct WriteRows {
    static constexpr auto name = "test::write_rows";

    static void eval(hgraph::In<"command", hgraph::TS<i64>> command, hgraph::Out<BookSchema> out) {
        switch (command.value()) {
        case 1:
            hglrt::publish(out, Book{{"a", 1}});
            break;
        case 2:
            hglrt::publish(out, BookDelta{{{"a", 2}}, {}});
            break;
        case 3:
            hglrt::publish(out, BookDelta{{{"b", 3}}, {}});
            break;
        default:
            break;
        }
    }
};

/// The graph the compiler writes for `capture(keys, rows)`: its output is
/// the key set of the dictionary it is given (SET-1).
struct CapturedKeys {
    static constexpr auto name = "test::capture(keys)";

    static hgraph::Port<KeysSchema> compose(hgraph::Wiring& wiring, hgraph::Port<BookSchema> rows) {
        return hglrt::wire_keys_dict_K__V_(wiring, rows);
    }
};

std::vector<std::tuple<datetime, hglrt::set<hglrt::str>>> keys_seen;

/// Keeps the key set it is given, with when.
struct KeepKeys {
    static constexpr auto name = "test::keep_keys";

    static void eval(hgraph::In<"keys", KeysSchema> keys, hgraph::DateTime now) {
        keys_seen.emplace_back(now, hglrt::checked_whole(keys));
    }
};

TEST_CASE("a capture of a dictionary's key set starts and publishes as the key set does (ERR-7, ERR-8, SET-1)") {
    keys_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto rows = hgraph::wire<WriteRows>(wiring, replayed(wiring, Dense<i64>{1, 2, 3}));
        const auto boundary = hglrt::capture<CapturedKeys>(wiring, rows);
        hgraph::wire<KeepKeys>(wiring, hglrt::captured_value(boundary));
    });
    // SET-1: "An update to an entry's value alone is silent."
    CHECK(keys_seen == std::vector<std::tuple<datetime, hglrt::set<hglrt::str>>>{
                           {start, {"a"}},
                           {start + 2us, {"a", "b"}},
                       });
}

using Pair = hgraph::TSL<hgraph::TS<i64>, 2>;
using PairDesignation = hgraph::REF<Pair>;

/// `[bid, ask]` as the compiler writes it: a source for each position, and
/// for one of null, no source.
hgraph::Port<Pair> assembled(hgraph::Wiring& wiring, std::vector<hgraph::WiringPortRef> children) {
    return hgraph::Port<Pair>{
        wiring, hgraph::WiringPortRef::structural_source(hgraph::schema_descriptor<Pair>::ts_meta(),
                                                         std::move(children))};
}

/// Publishes each valid position by its weight, 1 and 100.
struct Weigh {
    static constexpr auto name = "test::weigh";

    static void eval(hgraph::In<"pair", Pair> pair, hgraph::Out<hgraph::TS<i64>> out) {
        i64 total = 0;
        if (pair[0].valid()) {
            total += pair[0].value();
        }
        if (pair[1].valid()) {
            total += 100 * pair[1].value();
        }
        out.set(total);
    }
};

struct CapturedPair {
    static constexpr auto name = "test::capture(weigh)";

    static hgraph::Port<hgraph::TS<i64>> compose(hgraph::Wiring& wiring, hgraph::Port<Pair> pair) {
        return hgraph::wire<Weigh>(wiring, pair);
    }
};

/// A child that takes a configuration first, then the pair's designation.
struct CapturedDesignation {
    static constexpr auto name = "test::capture(weigh designated)";

    static hgraph::Port<hgraph::TS<i64>> compose(hgraph::Wiring& wiring,
                                                 [[maybe_unused]] hgraph::Scalar<"by", i64> by,
                                                 hgraph::Port<PairDesignation> pair) {
        return hgraph::wire<Weigh>(wiring, pair.as<Pair>());
    }
};

/// A child that returns the pair's second position as it is given it.
struct CapturedSecond {
    static constexpr auto name = "test::capture(second)";

    static hgraph::Port<hgraph::TS<i64>> compose([[maybe_unused]] hgraph::Wiring& wiring,
                                                 hgraph::Port<Pair> pair) {
        return hglrt::element_port(pair, 1);
    }
};

/// A child with no name of its own, and a configuration.
struct UnnamedChild final {
    static hgraph::Port<hgraph::TS<i64>> compose(hgraph::Wiring& wiring, hgraph::Port<Pair> pair,
                                                 [[maybe_unused]] hgraph::Scalar<"by", i64> by) {
        return hgraph::wire<Weigh>(wiring, pair);
    }
};

std::vector<i64> weights;

struct KeepWeights {
    static constexpr auto name = "test::keep_weights";

    static void eval(hgraph::In<"weight", hgraph::TS<i64>> weight) { weights.push_back(weight.value()); }
};

/// `fn mark(x: i64) -> i64 { when modified(x) { return x } }`.
struct MarkElement {
    static constexpr auto name = "test::mark_element";

    static void eval(hgraph::In<"x", hgraph::TS<i64>> x, hgraph::Out<hgraph::TS<i64>> out) {
        if (hglrt::fn_modified(x)) {
            out.set(static_cast<i64>(x.value()));
        }
    }
};

/// `fn pick(second: i64, ref a: i64, ref b: i64) -> ref i64`: designates `b`
/// where `second` is 1, and `a` otherwise. The same one again is no tick.
struct PickElement {
    using Given = hgraph::REF<hgraph::TS<i64>>;
    static constexpr auto name = "test::pick_element";

    static void eval(hgraph::In<"second", hgraph::TS<i64>> second,
                     hgraph::In<"a", Given, hgraph::InputActivity::Passive, hgraph::InputValidity::Unchecked> a,
                     hgraph::In<"b", Given, hgraph::InputActivity::Passive, hgraph::InputValidity::Unchecked> b,
                     hgraph::Out<Given> out) {
        const hgraph::TimeSeriesReference chosen =
            second.value() == 1 ? hglrt::designation(b) : hglrt::designation(a);
        if (out.valid() && out.value().template checked_as<hgraph::TimeSeriesReference>() == chosen) {
            return;
        }
        out.set(chosen);
    }
};

using ElementTrace = std::vector<std::pair<datetime, i64>>;
ElementTrace element_trace;

/// The reader that switches: each value it is given, with its cycle.
struct KeepElement {
    static constexpr auto name = "test::keep_element";

    static void eval(hgraph::In<"x", hgraph::TS<i64>> x, hgraph::DateTime now) {
        if (hglrt::fn_modified(x)) {
            element_trace.emplace_back(now, x.value());
        }
    }
};

/// `live_element_alias` of `demo.shared_calls` by hand: a reader of
/// `pick(second, mark(a[i]), mark(b[i]))`. `Shared` reads an element as the
/// compiler writes it. The other is the control, the wiring before #4372: the
/// SDK alone wires the selecting node, and tells `a` and `b` apart by their
/// slots. The two differ in nothing else.
template <bool Shared>
struct CapturedElements {
    static void compose(hgraph::Wiring& wiring, hgraph::Port<hgraph::TS<i64>> second, hgraph::Port<Pair> a,
                        hgraph::Port<Pair> b, hgraph::Port<hgraph::TS<i64>> i) {
        const auto read = [&](const hgraph::Port<Pair>& list) {
            if constexpr (Shared) {
                return hglrt::element_port(list, i);
            } else {
                return hgraph::wire<hglrt::FixedElement<hgraph::TS<i64>, 2>>(wiring, list, i, hglrt::Caller{})
                    .template as<hgraph::TS<i64>>();
            }
        };
        const auto left = hglrt::shared_node<MarkElement>(wiring, read(a));
        const auto right = hglrt::shared_node<MarkElement>(wiring, read(b));
        const auto picked = hglrt::shared_node<PickElement>(wiring, second, hglrt::designated(wiring, left),
                                                            hglrt::designated(wiring, right));
        hgraph::wire<KeepElement>(wiring, picked.template as<hgraph::TS<i64>>());
    }
};

/// What the reader saw where one list is given as both `a` and `b`.
template <bool Shared>
ElementTrace aliased_elements() {
    element_trace.clear();
    errors.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto pair = assembled(wiring, {replayed(wiring, Dense<i64>{7, std::nullopt, 8}).erased(),
                                             replayed(wiring, Dense<i64>{7, std::nullopt, 9}).erased()});
        const auto second = replayed(wiring, Dense<i64>{0, 1});
        const auto index = replayed(wiring, Dense<i64>{0});
        const auto boundary = hglrt::capture<CapturedElements<Shared>>(wiring, second, pair, pair, index);
        hgraph::wire<KeepErrors>(wiring, hglrt::captured_error(boundary));
    });
    CHECK(errors.empty());
    return element_trace;
}

TEST_CASE("a reader that switches between equal reads at a live index keeps the held value "
          "(EXPR-7, FN-3, TIME-10)") {
    // The control gives the held 7 again in the second cycle, as the reader switches.
    CHECK(aliased_elements<false>() == ElementTrace{{start, 7}, {start + 1us, 7}, {start + 2us, 8}});
    CHECK(aliased_elements<true>() == ElementTrace{{start, 7}, {start + 2us, 8}});
}

TEST_CASE("a capture reads each position of a list assembled in the graph (ERR-7, EXPR-9)") {
    weights.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto pair = assembled(wiring, {replayed(wiring, Dense<i64>{1, 2}).erased(),
                                             replayed(wiring, Dense<i64>{3, std::nullopt, 4}).erased()});
        hgraph::wire<KeepWeights>(wiring, hglrt::captured_value(hglrt::capture<CapturedPair>(wiring, pair)));
    });
    CHECK(weights == std::vector<i64>{301, 302, 402});
}

TEST_CASE("a position with no source is never valid inside a capture (ERR-7, TIME-9)") {
    weights.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto pair = assembled(
            wiring, {replayed(wiring, Dense<i64>{1, 2}).erased(),
                     hgraph::WiringPortRef::null_source(hgraph::schema_descriptor<hgraph::TS<i64>>::ts_meta())});
        hgraph::wire<KeepWeights>(wiring, hglrt::captured_value(hglrt::capture<CapturedPair>(wiring, pair)));
    });
    CHECK(weights == std::vector<i64>{1, 2});
}

TEST_CASE("a list assembled in the graph crosses a capture as one designation (ERR-7, FN-16)") {
    weights.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto pair = assembled(wiring, {replayed(wiring, Dense<i64>{1, 2}).erased(),
                                             replayed(wiring, Dense<i64>{3, 4}).erased()});
        hgraph::wire<KeepWeights>(
            wiring, hglrt::captured_value(hglrt::capture<CapturedDesignation>(wiring, i64{7}, pair)));
    });
    CHECK(weights == std::vector<i64>{301, 402});
}

TEST_CASE("a capture returns one position of a list assembled in the graph (ERR-7, TIME-9)") {
    weights.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto pair = assembled(wiring, {replayed(wiring, Dense<i64>{1, 2}).erased(),
                                             replayed(wiring, Dense<i64>{3, 4}).erased()});
        hgraph::wire<KeepWeights>(wiring, hglrt::captured_value(hglrt::capture<CapturedSecond>(wiring, pair)));
    });
    CHECK(weights == std::vector<i64>{3, 4});
}

TEST_CASE("a position with no source that a capture returns never ticks (ERR-7, TIME-9)") {
    weights.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto pair = assembled(
            wiring, {replayed(wiring, Dense<i64>{1, 2}).erased(),
                     hgraph::WiringPortRef::null_source(hgraph::schema_descriptor<hgraph::TS<i64>>::ts_meta())});
        hgraph::wire<KeepWeights>(wiring, hglrt::captured_value(hglrt::capture<CapturedSecond>(wiring, pair)));
        hgraph::wire<KeepWeights>(wiring, hglrt::captured_value(hglrt::capture<CapturedPair>(wiring, pair)));
    });
    CHECK(weights == std::vector<i64>{1, 2});
}

TEST_CASE("a capture takes an unnamed child and a configuration as hgraph's own calls do (ERR-7)") {
    weights.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto pair = assembled(wiring, {replayed(wiring, Dense<i64>{1, 2}).erased(),
                                             replayed(wiring, Dense<i64>{3, 4}).erased()});
        const hgraph::Scalar<"by", i64> by{7};
        hgraph::wire<KeepWeights>(wiring, hglrt::captured_value(hglrt::capture<UnnamedChild>(wiring, pair, by)));
    });
    CHECK(weights == std::vector<i64>{301, 402});
}

std::vector<hglrt::result<i64>> outcomes;

/// `fn outcome(value: i64) -> result<i64, error> { when { ... } }`: an error
/// returned as data, which is no failure.
struct Outcome {
    static constexpr auto name = "test::outcome";

    static void eval(hgraph::In<"value", hgraph::TS<i64>> value,
                     hgraph::Out<hgraph::TS<hglrt::result<i64>>> out) {
        if (value.value() < 0) {
            out.set(hglrt::result<i64>{std::unexpect, hglrt::make_error("negative", "numeric.out_of_range")});
            return;
        }
        out.set(hglrt::result<i64>{value.value()});
    }
};

/// Keeps each result it is given.
struct KeepOutcomes {
    static constexpr auto name = "test::keep_outcomes";

    static void eval(hgraph::In<"outcome", hgraph::TS<hglrt::result<i64>>> outcome) {
        outcomes.push_back(hglrt::checked_whole(outcome));
    }
};

TEST_CASE("a result publishes whole, an equal one and an error among them (ERR-2)") {
    outcomes.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<KeepOutcomes>(wiring,
                                   hgraph::wire<Outcome>(wiring, replayed(wiring, Dense<i64>{1, -1, -1})));
    });
    REQUIRE(outcomes.size() == 3);
    CHECK(outcomes[0] == hglrt::result<i64>{1});
    CHECK_FALSE(outcomes[1].has_value());
    CHECK(outcomes[1] == outcomes[2]);
    CHECK(hgraph::scalar_descriptor<hglrt::result<i64>>::value_meta() != nullptr);
    CHECK(hglrt::type_name<hglrt::result<hglrt::result<i64>>>() == "result<result<i64, error>, error>");
}

TEST_CASE("an error and a result are named, written and hashed as their equality has them (ERR-2, ERR-4)") {
    const hglrt::error plain = hglrt::make_error("m");
    const hglrt::error coded = hglrt::make_error("m", "value.unset_read");
    hglrt::error placed = coded;
    placed.context = hgraph::ErrorContext{"test::node@1", "evaluate", start};
    // ERR-4: the SDK boundary and the HGL value coexist in one registry.
    const auto* canonical = hgraph::scalar_descriptor<hgraph::CanonicalError>::value_meta();
    const auto* located = hgraph::scalar_descriptor<hglrt::error>::value_meta();
    REQUIRE(canonical != nullptr);
    REQUIRE(located != nullptr);
    CHECK(canonical != located);
    CHECK(hglrt::type_name<hglrt::error>() == "error");
    CHECK(hglrt::testing::text_of(plain) == R"(error(message: "m"))");
    CHECK(hglrt::testing::text_of(coded) == R"(error(message: "m", code: "value.unset_read"))");
    CHECK(hglrt::testing::text_of(hglrt::result<i64>{2}) == "ok(2)");
    CHECK(hglrt::testing::text_of(hglrt::result<i64>{std::unexpect, plain}) == R"(err(error(message: "m")))");
    // ERR-4: "Equality excludes provenance", and so does the hash.
    CHECK(placed == coded);
    // FN-3: a replay keeps the original context even inside an atomic list.
    const auto same_recording = [&](const hglrt::error& other) {
        using Items = hglrt::list<std::tuple<hglrt::datetime, hglrt::error>>;
        return hglrt::detail::identical(Items{{start, placed}}, Items{{start, other}});
    };
    CHECK(same_recording(placed));
    CHECK_FALSE(same_recording(coded));
    auto changed = placed;
    changed.context->node = "test::node@2";
    CHECK_FALSE(same_recording(changed));
    changed = placed;
    changed.context->phase = "stop";
    CHECK_FALSE(same_recording(changed));
    changed = placed;
    changed.context->evaluation_time = start + 1us;
    CHECK_FALSE(same_recording(changed));
    CHECK(hglrt::hash_of(placed) == hglrt::hash_of(coded));
    CHECK(hglrt::hash_of(hglrt::result<i64>{std::unexpect, placed}) ==
          hglrt::hash_of(hglrt::result<i64>{std::unexpect, coded}));
    CHECK(hglrt::hash_of(hglrt::list<hglrt::result<i64>>{hglrt::result<i64>{2}}) ==
          hglrt::hash_of(hglrt::list<hglrt::result<i64>>{hglrt::result<i64>{2}}));
}

void fail_first() {
#line 41 "audit/same.hgl"
    hglrt::fail_uncoded("the same text");
}

void fail_second() {
#line 43 "audit/same.hgl"
    hglrt::fail_uncoded("the same text");
}

void fail_retained() {
    auto retained = hglrt::make_error("the same text");
    retained.context = hgraph::ErrorContext{"test::earlier", "start", start};
#line 47 "audit/same.hgl"
    hglrt::raise(retained);
}

void fail_cleanup() {
#line 29 "audit/hooks.hgl"
    hglrt::fail(hglrt::codes::division_by_zero, "hook failed");
}

void fail_hook() {
#line 17 "audit/hooks.hgl"
    hglrt::fail(hglrt::codes::division_by_zero, "hook failed");
}

} // namespace

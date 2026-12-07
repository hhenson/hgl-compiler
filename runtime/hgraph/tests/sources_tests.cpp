// Unit tests of constants and of a source's timing (sources.h).
#include "core_nodes.h"

#include <doctest/doctest.h>

#include <chrono>
#include <cmath>
#include <limits>
#include <optional>
#include <string>
#include <tuple>
#include <vector>

namespace {

using hglrt::datetime;
using hglrt::i64;
using hglrt::Yielded;
using namespace std::chrono_literals;

/// A scheduler that keeps the wakes asked of it.
struct Wakes {
    mutable std::vector<datetime> asked;
    void schedule(datetime when) const { asked.push_back(when); }
};

/// A source's body: the yields it gives, one at each step.
struct Body {
    std::vector<Yielded<i64>> yields;
    std::size_t next = 0;

    std::optional<Yielded<i64>> operator()() {
        if (next >= yields.size()) {
            return std::nullopt;
        }
        return yields[next++];
    }
};

using hglrt_test::start;

/// The code of the HGL failure `call` raises, or none.
template <class Call>
std::optional<std::string> code_raised(Call&& call) {
    try {
        call();
    } catch (const hglrt::Failure& failure) {
        return failure.error().code.value_or("(no code)");
    }
    return std::nullopt;
}

/// A node with an `i64` input whose result is the constant 5, wired as
/// `fn five(value: i64) -> i64 => add(value, 5)` would wire its `5`.
struct Added {
    static constexpr auto name = "test::added";

    static void eval(hgraph::In<"lhs", hgraph::TS<i64>> lhs, hgraph::In<"rhs", hgraph::TS<i64>> rhs,
                     hgraph::Out<hgraph::TS<i64>> out) {
        out.set(hglrt::add__i64_i64(lhs.value(), rhs.value()));
    }
};

/// `1.0 / value`, as `1.0 / x` of a connection `x` is: a zero divisor gives
/// the infinity of its sign (NUM-3).
struct Reciprocal {
    static constexpr auto name = "test::reciprocal";

    static void eval(hgraph::In<"value", hgraph::TS<hglrt::f64>> value,
                     hgraph::Out<hgraph::TS<hglrt::f64>> out) {
        out.set(hglrt::div__f64_f64(1.0, value.value()));
    }
};

/// `x + by[0] + by[1]`, configured with a tuple, which hgraph has no scalar
/// of its own for: the node's `const` parameter is held whole as
/// `hglrt::configured` (values.h, FN-1).
struct Shifted {
    static constexpr auto name = "test::shifted";

    static void eval(hgraph::In<"x", hgraph::TS<i64>> x,
                     hgraph::Scalar<"by", hglrt::configured<std::tuple<i64, i64>>> by,
                     hgraph::Out<hgraph::TS<i64>> out) {
        const std::tuple<i64, i64>& held = by.value().held;
        out.set(hglrt::add__i64_i64(hglrt::add__i64_i64(x.value(), std::get<0>(held)), std::get<1>(held)));
    }
};

/// Configured directly with `hglrt::error` (`hgraph::CanonicalError`, FN-1,
/// ERR-4, hgraph#1880).
struct ErrorLabel {
    static constexpr auto name = "test::error_label";

    static void eval(hgraph::In<"x", hgraph::TS<i64>>, hgraph::Scalar<"failure", hglrt::error> failure,
                     hgraph::Out<hgraph::TS<hglrt::str>> out) {
        const hglrt::error& err = failure.value();
        hglrt::str text = err.code.has_value() ? *err.code + ":" + err.message : err.message;
        if (err.context.has_value()) {
            text += "@" + err.context->node;
        }
        out.set(std::move(text));
    }
};

struct Joined {
    static constexpr auto name = "test::joined";

    static void eval(hgraph::In<"a", hgraph::TS<hglrt::str>> a, hgraph::In<"b", hgraph::TS<hglrt::str>> b,
                     hgraph::Out<hgraph::TS<hglrt::str>> out) {
        out.set(a.value() + "|" + b.value());
    }
};

/// The one value the run `ran` recorded under `key`.
template <class T>
T recorded_once(const hglrt::testing::Run& ran, std::string_view key) {
    const auto entries = ran.get<hglrt::testing::Recorded<T>>(key);
    REQUIRE(entries.size() == 1);
    return std::get<1>(entries[0]);
}

} // namespace

TEST_CASE("a source publishes a current target and suspends at one to come (SOURCE-2, SOURCE-3)") {
    hglrt::Source<i64> source;
    Wakes wakes;
    Body body{{{start, 1}, {start + 5us, 2}, {2us, 3}}};
    std::vector<i64> published;
    const auto publish = [&](i64 value) { published.push_back(value); };

    // "The first evaluation begins the body": a current target publishes
    // now, and a future one keeps its payload and asks for a wake.
    hglrt::resume(source, start, wakes, body, publish);
    CHECK(published == std::vector<i64>{1});
    CHECK(wakes.asked == std::vector<datetime>{start + 5us});

    // An evaluation at another time is not the wake.
    hglrt::resume(source, start + 1us, wakes, body, publish);
    CHECK(published == std::vector<i64>{1});

    // "On wake it publishes and resumes after yield": a duration is from the
    // evaluation it is given in.
    hglrt::resume(source, start + 5us, wakes, body, publish);
    CHECK(published == std::vector<i64>{1, 2});
    CHECK(wakes.asked == std::vector<datetime>{start + 5us, start + 7us});

    // The body completes after the last publication (SOURCE-4).
    hglrt::resume(source, start + 7us, wakes, body, publish);
    CHECK(published == std::vector<i64>{1, 2, 3});
    CHECK(wakes.asked.size() == 2);
}

TEST_CASE("a past target is skipped and still orders the next (SOURCE-3)") {
    hglrt::Source<i64> source;
    Wakes wakes;
    std::vector<i64> published;
    const auto publish = [&](i64 value) { published.push_back(value); };

    Body later{{{start - 1us, 1}, {start, 2}}};
    hglrt::resume(source, start, wakes, later, publish);
    CHECK(published == std::vector<i64>{2});

    hglrt::Source<i64> again;
    Body earlier{{{start - 1us, 1}, {start - 2us, 2}}};
    CHECK(code_raised([&] { hglrt::resume(again, start, wakes, earlier, publish); }) ==
          "yield.non_increasing_time");
}

TEST_CASE("a target that does not increase, and a negative duration, fail (SOURCE-2, SOURCE-3)") {
    Wakes wakes;
    std::vector<i64> published;
    const auto publish = [&](i64 value) { published.push_back(value); };

    hglrt::Source<i64> repeated;
    Body same_time{{{start, 1}, {start, 2}}};
    CHECK(code_raised([&] { hglrt::resume(repeated, start, wakes, same_time, publish); }) ==
          "yield.non_increasing_time");
    // The publication made before the failure stands (ERR-8).
    CHECK(published == std::vector<i64>{1});

    hglrt::Source<i64> negative;
    Body backwards{{{-1us, 1}}};
    CHECK(code_raised([&] { hglrt::resume(negative, start, wakes, backwards, publish); }) ==
          "yield.negative_duration");
}

TEST_CASE("a constant publishes once, as its run starts (FN-3)") {
    const hglrt::testing::Entry entry = [](hgraph::Wiring& wiring, datetime) {
        auto value = hgraph::wire<hglrt_test::Replay>(
            wiring, hglrt::testing::Recorded<i64>{{start, 1}, {start + 2us, 2}});
        auto added = hgraph::wire<Added>(wiring, value, hglrt::constant(wiring, i64{5}));
        hgraph::wire<hglrt_test::Record>(wiring, added, hglrt::str{hglrt::testing::run_output});
    };
    const hglrt::testing::Recording<i64> recording = hglrt::testing::evaluate<i64>(entry);
    CHECK(recording.entries == hglrt::testing::Recorded<i64>{{start, 6}, {start + 2us, 7}});

    // The constant alone is valid from the first cycle and ticks there only.
    const hglrt::testing::Entry alone = [](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<hglrt_test::Record>(wiring, hglrt::constant(wiring, i64{9}),
                                         hglrt::str{hglrt::testing::run_output});
    };
    CHECK(hglrt::testing::evaluate<i64>(alone).entries == hglrt::testing::Recorded<i64>{{start, 9}});
}

TEST_CASE("constants equal under `==` but of different values publish each its own (FN-3, NUM-2, NUM-3)") {
    using hglrt::f64;
    using hglrt::list;
    // `0.0 == -0.0`, and NUM-2 keeps the sign of a zero: `1.0 / x` of each
    // is the infinity of its sign, whichever is wired first.
    for (const bool plus_first : {true, false}) {
        const auto ran = hglrt::testing::run([plus_first](hgraph::Wiring& wiring, datetime) {
            std::optional<hgraph::Port<hgraph::TS<f64>>> plus;
            std::optional<hgraph::Port<hgraph::TS<f64>>> minus;
            if (plus_first) {
                plus = hglrt::constant(wiring, 0.0);
                minus = hglrt::constant(wiring, -0.0);
            } else {
                minus = hglrt::constant(wiring, -0.0);
                plus = hglrt::constant(wiring, 0.0);
            }
            const auto again = hglrt::constant(wiring, 0.0);
            CHECK(plus->erased().peered_node() != minus->erased().peered_node());
            CHECK(plus->erased().peered_node() == again.erased().peered_node());
            hgraph::wire<hglrt_test::RecordOf<f64>>(wiring, hgraph::wire<Reciprocal>(wiring, *plus),
                                                    hglrt::str{"plus"});
            hgraph::wire<hglrt_test::RecordOf<f64>>(wiring, hgraph::wire<Reciprocal>(wiring, *minus),
                                                    hglrt::str{"minus"});
        });
        CHECK(recorded_once<f64>(ran, "plus") == std::numeric_limits<f64>::infinity());
        CHECK(recorded_once<f64>(ran, "minus") == -std::numeric_limits<f64>::infinity());
    }

    // So too where the zero is inside a value: a list's element and a
    // tuple's position.
    using Pair = std::tuple<i64, f64>;
    const auto ran = hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<hglrt_test::RecordOf<list<f64>>>(wiring, hglrt::constant(wiring, list<f64>{0.0}),
                                                      hglrt::str{"plus"});
        hgraph::wire<hglrt_test::RecordOf<list<f64>>>(wiring, hglrt::constant(wiring, list<f64>{-0.0}),
                                                      hglrt::str{"minus"});
        hgraph::wire<hglrt_test::RecordOf<list<Pair>>>(wiring, hglrt::constant(wiring, list<Pair>{{1, 0.0}}),
                                                       hglrt::str{"pair plus"});
        hgraph::wire<hglrt_test::RecordOf<list<Pair>>>(wiring, hglrt::constant(wiring, list<Pair>{{1, -0.0}}),
                                                       hglrt::str{"pair minus"});
    });
    CHECK_FALSE(std::signbit(recorded_once<list<f64>>(ran, "plus").at(0)));
    CHECK(std::signbit(recorded_once<list<f64>>(ran, "minus").at(0)));
    CHECK_FALSE(std::signbit(std::get<1>(recorded_once<list<Pair>>(ran, "pair plus").at(0))));
    CHECK(std::signbit(std::get<1>(recorded_once<list<Pair>>(ran, "pair minus").at(0))));
}

TEST_CASE("a configuration hgraph has no scalar of its own for is held whole (FN-1)") {
    using Pair = std::tuple<i64, i64>;
    // Two nodes of one input whose configurations differ are two; two whose
    // configurations are equal are one, as hgraph interns any node.
    const hglrt::testing::Entry entry = [](hgraph::Wiring& wiring, datetime) {
        auto value = hgraph::wire<hglrt_test::Replay>(wiring, hglrt::testing::Recorded<i64>{{start, 1}});
        auto small = hgraph::wire<Shifted>(wiring, value, hglrt::configured<Pair>{{1, 2}});
        auto large = hgraph::wire<Shifted>(wiring, value, hglrt::configured<Pair>{{10, 20}});
        auto again = hgraph::wire<Shifted>(wiring, value, hglrt::configured<Pair>{{1, 2}});
        auto both = hgraph::wire<Added>(wiring, hgraph::wire<Added>(wiring, small, large), again);
        hgraph::wire<hglrt_test::Record>(wiring, both, hglrt::str{hglrt::testing::run_output});
    };
    CHECK(hglrt::testing::evaluate<i64>(entry).entries == hglrt::testing::Recorded<i64>{{start, 39}});
    CHECK(hglrt::configured<Pair>{{1, 2}} == hglrt::configured<Pair>{{1, 2}});
    CHECK(std::hash<hglrt::configured<Pair>>{}(hglrt::configured<Pair>{{1, 2}}) ==
          hglrt::hash_of(Pair{1, 2}));
}

TEST_CASE("an error configuration is held directly as hgraph::Scalar (FN-1, ERR-4)") {
    const hglrt::error first = hglrt::make_error("bad", "a");
    const hglrt::error second = hglrt::make_error("bad", "b");
    hglrt::error placed = first;
    placed.context = hgraph::ErrorContext{"m::f@1", "evaluate", start};
    const hglrt::testing::Entry entry = [&](hgraph::Wiring& wiring, datetime) {
        auto value = hgraph::wire<hglrt_test::Replay>(wiring, hglrt::testing::Recorded<i64>{{start, 1}});
        auto a = hgraph::wire<ErrorLabel>(wiring, value, first);
        auto b = hgraph::wire<ErrorLabel>(wiring, value, second);
        auto exact = hgraph::wire<ErrorLabel>(wiring, value, first);
        auto with_context = hgraph::wire<ErrorLabel>(wiring, value, placed);
        CHECK(a.erased().peered_node() == exact.erased().peered_node());
        CHECK(a.erased().peered_node() != b.erased().peered_node());
        CHECK(a.erased().peered_node() != with_context.erased().peered_node());
        auto combined = hgraph::wire<Joined>(wiring, hgraph::wire<Joined>(wiring, a, b), with_context);
        hgraph::wire<hglrt_test::RecordOf<hglrt::str>>(wiring, combined,
                                                       hglrt::str{hglrt::testing::run_output});
    };
    CHECK(hglrt::testing::evaluate<hglrt::str>(entry).entries ==
          hglrt::testing::Recorded<hglrt::str>{{start, "a:bad|b:bad|a:bad@m::f@1"}});
}

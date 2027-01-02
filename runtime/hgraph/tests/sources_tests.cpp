// Unit tests of constants and of a source's timing (sources.h).
#include "core_nodes.h"

#include <doctest/doctest.h>

#include <array>
#include <chrono>
#include <cmath>
#include <expected>
#include <functional>
#include <limits>
#include <optional>
#include <source_location>
#include <string>
#include <tuple>
#include <utility>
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

/// `x + by[0] + by[1]`, configured with a tuple held whole as
/// `hglrt::configured` (values.h, FN-1), as a configuration with an opaque
/// part is.
struct Shifted {
    static constexpr auto name = "test::shifted";

    static void eval(hgraph::In<"x", hgraph::TS<i64>> x,
                     hgraph::Scalar<"by", hglrt::configured<std::tuple<i64, i64>>> by,
                     hgraph::Out<hgraph::TS<i64>> out) {
        const std::tuple<i64, i64>& held = by.value().held;
        out.set(hglrt::add__i64_i64(hglrt::add__i64_i64(x.value(), std::get<0>(held)), std::get<1>(held)));
    }
};

/// Whether each `f64` of a configuration has its sign bit set: what a node
/// configured with a native pair, a native array, or a nullable or a nesting
/// of them reads (NUM-2, hgraph#2000).
template <class T>
void signs_of(const T& value, hglrt::str& text) {
    if constexpr (std::is_same_v<T, hglrt::f64>) {
        text += std::signbit(value) ? '-' : '+';
    } else if constexpr (hglrt::detail::is_optional<T>::value) {
        if (value.has_value()) {
            signs_of(*value, text);
        } else {
            text += '_';
        }
    } else if constexpr (hglrt::detail::is_fixed_list<T>::value) {
        for (const auto& part : value) {
            signs_of(part, text);
        }
    } else if constexpr (hglrt::detail::is_tuple<T>::value) {
        std::apply([&](const auto&... part) { (signs_of(part, text), ...); }, value);
    }
}

template <class T>
struct Signs {
    static constexpr auto name = "test::signs";

    static void eval(hgraph::In<"x", hgraph::TS<i64>>, hgraph::Scalar<"of", T> of,
                     hgraph::Out<hgraph::TS<hglrt::str>> out) {
        hglrt::str text;
        signs_of(of.value(), text);
        out.set(std::move(text));
    }
};

/// What a node configured with `value` reads, wired after nodes configured
/// with each of `before`, any of which hgraph would share it with were the
/// two configurations one.
template <class T>
hglrt::str signs_after(std::vector<T> before, const T& value) {
    const auto ran = hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        auto x = hglrt::constant<i64>(wiring, i64{0});
        for (const T& earlier : before) {
            static_cast<void>(hgraph::wire<Signs<T>>(wiring, x, earlier));
        }
        hgraph::wire<hglrt_test::RecordOf<hglrt::str>>(wiring, hgraph::wire<Signs<T>>(wiring, x, value),
                                                       hglrt::str{"signs"});
    });
    const auto entries = ran.template get<hglrt::testing::Recorded<hglrt::str>>("signs");
    REQUIRE(entries.size() == 1);
    return std::get<1>(entries[0]);
}

/// The configuration distinguishes provenance (FN-1, ERR-4).
struct ErrorLabel {
    static constexpr auto name = "test::error_label";

    static void eval(hgraph::In<"x", hgraph::TS<i64>>, hgraph::Scalar<"failure", hglrt::identified<hglrt::error>> failure,
                     hgraph::Out<hgraph::TS<hglrt::str>> out) {
        const hglrt::error& err = failure.value().held;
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

TEST_CASE("hgraph tells the four zero-sign combinations of a native pair and array apart (NUM-2, FN-1)") {
    using pair = std::tuple<hglrt::f64, hglrt::f64>;
    using fixed = std::array<hglrt::f64, 2>;
    const std::array<fixed, 4> zeros{fixed{0.0, 0.0}, fixed{0.0, -0.0}, fixed{-0.0, 0.0}, fixed{-0.0, -0.0}};
    const std::array<const char*, 4> signs{"++", "+-", "-+", "--"};
    for (std::size_t mine = 0; mine < zeros.size(); ++mine) {
        std::vector<fixed> arrays;
        std::vector<pair> pairs;
        std::vector<std::optional<pair>> nullables{std::nullopt};
        std::vector<std::tuple<i64, std::array<pair, 1>>> nested;
        for (std::size_t other = 0; other < zeros.size(); ++other) {
            if (other != mine) {
                const pair value{zeros[other][0], zeros[other][1]};
                arrays.push_back(zeros[other]);
                pairs.push_back(value);
                nullables.emplace_back(value);
                nested.push_back({1, {value}});
            }
        }
        const pair value{zeros[mine][0], zeros[mine][1]};
        CAPTURE(mine);
        CHECK(signs_after<fixed>(arrays, zeros[mine]) == signs[mine]);
        CHECK(signs_after<pair>(pairs, value) == signs[mine]);
        CHECK(signs_after<std::optional<pair>>(nullables, value) == signs[mine]);
        CHECK(signs_after<std::tuple<i64, std::array<pair, 1>>>(nested, {1, {value}}) == signs[mine]);
    }
    CHECK(signs_after<std::optional<pair>>({pair{0.0, 0.0}}, std::nullopt) == "_");
}

TEST_CASE("native and opaque constants share by value and keep zero signs (NUM-2, FN-3)") {
    using pair = std::tuple<hglrt::f64, hglrt::f64>;
    using fixed = std::array<hglrt::f64, 2>;
    static_assert(hglrt::detail::native_constant<pair>);
    static_assert(hglrt::detail::native_constant<fixed>);
    static_assert(hglrt::detail::native_constant<std::tuple<i64, std::optional<pair>>>);
    static_assert(std::is_same_v<hglrt::Constant<pair>::Storage, pair>);
    static_assert(std::is_same_v<hglrt::Constant<fixed, hgraph::TSL<hgraph::TS<hglrt::f64>, 2>>::Storage, fixed>);
    // Opaque parts and empty values stay held whole.
    static_assert(!hglrt::detail::native_constant<std::tuple<>>);
    static_assert(!hglrt::detail::native_constant<std::array<i64, 0>>);
    static_assert(!hglrt::detail::native_constant<std::tuple<hglrt::list<hglrt::f64>>>);
    static_assert(!hglrt::detail::native_constant<std::tuple<std::optional<hglrt::f64>>>);
    static_assert(!hglrt::detail::native_constant<hglrt::list<hglrt::f64>>);

    const std::array<pair, 4> pairs{pair{0.0, 0.0}, pair{0.0, -0.0}, pair{-0.0, 0.0}, pair{-0.0, -0.0}};
    const auto ran = hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        for (std::size_t mine = 0; mine < pairs.size(); ++mine) {
            const auto first = hglrt::constant<pair>(wiring, pairs[mine]);
            const auto again = hglrt::constant<pair>(wiring, pairs[mine]);
            CHECK(first.erased().peered_node() == again.erased().peered_node());
            const fixed values{std::get<0>(pairs[mine]), std::get<1>(pairs[mine])};
            const auto list = hglrt::constant<fixed>(wiring, values);
            CHECK(list.erased().peered_node() == hglrt::constant<fixed>(wiring, values).erased().peered_node());
            for (std::size_t other = 0; other < mine; ++other) {
                CHECK(first.erased().peered_node() != hglrt::constant<pair>(wiring, pairs[other]).erased().peered_node());
                const fixed earlier{std::get<0>(pairs[other]), std::get<1>(pairs[other])};
                CHECK(list.erased().peered_node() != hglrt::constant<fixed>(wiring, earlier).erased().peered_node());
            }
        }
        // FN-3 compares list elements even when the SDK holds the list whole.
        using opaque = hglrt::list<hglrt::f64>;
        const auto positive = hglrt::constant<opaque>(wiring, opaque{0.0});
        const auto repeated = hglrt::constant<opaque>(wiring, opaque{0.0});
        const auto negative = hglrt::constant<opaque>(wiring, opaque{-0.0});
        CHECK(positive.erased().peered_node() == repeated.erased().peered_node());
        CHECK(positive.erased().peered_node() != negative.erased().peered_node());
    });
}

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

namespace hglrt_sources_bundle {
struct Report {
    std::optional<hglrt::error> failure;
    hglrt::f64 weight;
    friend bool operator==(const Report&, const Report&) = default;
};
} // namespace hglrt_sources_bundle

template <>
struct hglrt::fields<hglrt_sources_bundle::Report> {
    static constexpr auto members =
        std::tuple{&hglrt_sources_bundle::Report::failure, &hglrt_sources_bundle::Report::weight};
};

namespace {
/// Gives `x`, configured with a nullable error.
struct Marked {
    static constexpr auto name = "test::marked";

    static void eval(hgraph::In<"x", hgraph::TS<i64>> x,
                     hgraph::Scalar<"failure", hglrt::identified<std::optional<hglrt::error>>>,
                     hgraph::Out<hgraph::TS<i64>> out) {
        out.set(x.value());
    }
};

/// Whether `make` of an error is one configuration with itself, and another
/// with that of an equal error of another context or place.
template <class Make>
void tells_provenance(Make make) {
    hglrt::error plain = hglrt::make_error("bad", "a");
    hglrt::error placed = plain;
    placed.context = hgraph::ErrorContext{"m::f@1", "evaluate", start};
    hglrt::error elsewhere = placed;
    elsewhere.context->node = "m::g@1";
    hglrt::error raised = plain;
    raised.place.where = std::source_location::current();
    hglrt::error guarded = raised;
    guarded.place.expectation = std::source_location::current();
    using Held = hglrt::identified<decltype(make(plain))>;
    const std::array<hglrt::error, 5> errors{plain, placed, elsewhere, raised, guarded};
    for (std::size_t a = 0; a < errors.size(); ++a) {
        for (std::size_t b = 0; b < errors.size(); ++b) {
            const Held one{make(errors.at(a))};
            const Held other{make(errors.at(b))};
            CHECK((one.held == other.held));
            CHECK(std::hash<Held>{}(one) == std::hash<Held>{}(other));
            CHECK((one == other) == (a == b));
            CHECK((hglrt::detail::Binding(one) == hglrt::detail::Binding(other)) == (a == b));
        }
    }
}
} // namespace

TEST_CASE("an error's provenance is part of a configuration at any depth (FN-3, ERR-4)") {
    using hglrt::error;
    tells_provenance([](const error& of) { return std::optional<error>{of}; });
    tells_provenance([](const error& of) { return hglrt::list<error>{of}; });
    tells_provenance([](const error& of) { return std::array<error, 1>{of}; });
    tells_provenance([](const error& of) { return std::tuple<i64, hglrt::list<std::optional<error>>>{1, {of}}; });
    tells_provenance([](const error& of) { return hglrt::set<error>{of}; });
    tells_provenance([](const error& of) { return hglrt::dict<i64, error>{{1, of}}; });
    tells_provenance([](const error& of) { return hglrt::dict<error, i64>{{of, 1}}; });
    tells_provenance([](const error& of) { return hglrt::result<i64>{std::unexpected{of}}; });
    tells_provenance([](const error& of) { return hglrt_sources_bundle::Report{of, 1.0}; });

    using Weighed = hglrt::identified<hglrt_sources_bundle::Report>;
    CHECK(Weighed{{std::nullopt, 0.0}} == Weighed{{std::nullopt, 0.0}});
    CHECK_FALSE(Weighed{{std::nullopt, 0.0}} == Weighed{{std::nullopt, -0.0}});

    // Any two NaNs match, in a key too, where `find` finds none.
    const auto nans_match = [](auto make) {
        const hglrt::f64 nan = std::numeric_limits<hglrt::f64>::quiet_NaN();
        using Held = hglrt::identified<decltype(make(nan))>;
        const Held one{make(nan)};
        const Held other{make(-nan)};
        CHECK((one == other));
        CHECK(std::hash<Held>{}(one) == std::hash<Held>{}(other));
        CHECK_FALSE((one == Held{make(1.0)}));
    };
    using Part = std::tuple<std::optional<error>, hglrt::f64>;
    nans_match([](hglrt::f64 of) { return Part{std::nullopt, of}; });
    nans_match([](hglrt::f64 of) { return hglrt::list<Part>{Part{std::nullopt, of}}; });
    nans_match([](hglrt::f64 of) { return hglrt::set<Part>{Part{std::nullopt, of}}; });
    nans_match([](hglrt::f64 of) { return hglrt::dict<Part, i64>{{Part{std::nullopt, of}, 1}}; });
    nans_match([](hglrt::f64 of) { return hglrt_sources_bundle::Report{std::nullopt, of}; });
}

TEST_CASE("the caller site alone does not distinguish equal calls (FN-3, ERR-17)") {
    const hglrt::detail::Binding first{hglrt::Caller{std::source_location::current()}};
    const hglrt::detail::Binding second{hglrt::Caller{std::source_location::current()}};
    CHECK(first == second);
    CHECK(first.hash == second.hash);
}

TEST_CASE("calls share a node where their errors have one provenance (FN-3, ERR-4)") {
    using Held = hglrt::identified<std::optional<hglrt::error>>;
    hglrt::error placed = hglrt::make_error("bad");
    placed.context = hgraph::ErrorContext{"m::f@1", "evaluate", start};
    hglrt::error elsewhere = placed;
    elsewhere.context->node = "m::g@1";
    const hglrt::testing::Entry entry = [&](hgraph::Wiring& wiring, datetime) {
        auto value = hgraph::wire<hglrt_test::Replay>(wiring, hglrt::testing::Recorded<i64>{{start, 1}});
        const auto node = [&](std::optional<hglrt::error> failure) {
            return hgraph::wire<Marked>(wiring, value, Held{std::move(failure)}).erased().peered_node();
        };
        CHECK(node(std::nullopt) == node(std::nullopt));
        CHECK(node(placed) == node(placed));
        CHECK(node(placed) != node(elsewhere));
        CHECK(node(placed) != node(std::nullopt));
        hgraph::wire<hglrt_test::Record>(wiring, value, hglrt::str{hglrt::testing::run_output});
    };
    CHECK(hglrt::testing::evaluate<i64>(entry).entries == hglrt::testing::Recorded<i64>{{start, 1}});
}

TEST_CASE("constants share a node only when error provenance also matches (FN-3, ERR-4)") {
    using Pair = std::tuple<hglrt::error, i64>;
    using Schema = hgraph::UnNamedTSB<hgraph::Field<"0", hgraph::TS<hglrt::error>>,
                                      hgraph::Field<"1", hgraph::TS<i64>>>;
    hglrt::error placed = hglrt::make_error("bad");
    placed.context = hgraph::ErrorContext{"m::f@1", "evaluate", start};
    placed.place.where = std::source_location::current();
    auto other_context = placed;
    other_context.context->node = "m::g@1";
    auto other_place = placed;
    other_place.place.where = std::source_location::current();
    CHECK(placed == other_context);
    CHECK(placed == other_place);

    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        const auto node = [&](const hglrt::error& failure, i64 tag) {
            return hglrt::constant<Pair, Schema>(wiring, Pair{failure, tag}).erased().peered_node();
        };
        const auto first = node(placed, 1);
        CHECK(first == node(placed, 1));
        CHECK(first != node(placed, 2));
        CHECK(first != node(other_context, 1));
        CHECK(first != node(other_place, 1));
    });
}

TEST_CASE("error configurations retain provenance (FN-1, ERR-4)") {
    const hglrt::error first = hglrt::make_error("bad", "a");
    const hglrt::error second = hglrt::make_error("bad", "b");
    hglrt::error placed = first;
    placed.context = hgraph::ErrorContext{"m::f@1", "evaluate", start};
    const hglrt::testing::Entry entry = [&](hgraph::Wiring& wiring, datetime) {
        auto value = hgraph::wire<hglrt_test::Replay>(wiring, hglrt::testing::Recorded<i64>{{start, 1}});
        auto a = hgraph::wire<ErrorLabel>(wiring, value, hglrt::identified<hglrt::error>{first});
        auto b = hgraph::wire<ErrorLabel>(wiring, value, hglrt::identified<hglrt::error>{second});
        auto exact = hgraph::wire<ErrorLabel>(wiring, value, hglrt::identified<hglrt::error>{first});
        auto with_context = hgraph::wire<ErrorLabel>(wiring, value, hglrt::identified<hglrt::error>{placed});
        CHECK(a.erased().peered_node() == exact.erased().peered_node());
        CHECK(a.erased().peered_node() != b.erased().peered_node());
        CHECK(a.erased().peered_node() != with_context.erased().peered_node());
        auto raised = placed;
        raised.place.where = std::source_location::current();
        CHECK(raised == placed);
        auto elsewhere = hgraph::wire<ErrorLabel>(wiring, value, hglrt::identified<hglrt::error>{raised});
        CHECK(elsewhere.erased().peered_node() != with_context.erased().peered_node());
        auto combined = hgraph::wire<Joined>(wiring, hgraph::wire<Joined>(wiring, a, b), with_context);
        hgraph::wire<hglrt_test::RecordOf<hglrt::str>>(wiring, combined,
                                                       hglrt::str{hglrt::testing::run_output});
    };
    CHECK(hglrt::testing::evaluate<hglrt::str>(entry).entries ==
          hglrt::testing::Recorded<hglrt::str>{{start, "a:bad|b:bad|a:bad@m::f@1"}});
}

namespace hglrt_sources_bundle {
struct Scale {
    hglrt::f64 factor;
    hglrt::i64 tag;
    friend bool operator==(const Scale&, const Scale&) = default;
};

struct NestedScale {
    Scale inner;
    hglrt::list<hglrt::f64> weights;
    std::array<hglrt::f64, 2> fixed;
    std::optional<hglrt::f64> bias;
    friend bool operator==(const NestedScale&, const NestedScale&) = default;
};
} // namespace hglrt_sources_bundle

template <>
struct hglrt::fields<hglrt_sources_bundle::Scale> {
    static constexpr auto members =
        std::tuple{&hglrt_sources_bundle::Scale::factor, &hglrt_sources_bundle::Scale::tag};
};

template <>
struct hgraph::native_bundle<hglrt_sources_bundle::Scale> {
    using schema =
        hgraph::NominalBundle<"test.sources", "Scale", false, hgraph::BundleParents<>, hgraph::BundleArguments<>,
                              hgraph::Field<"factor", hgraph::Float>, hgraph::Field<"tag", hgraph::Int>>;
    static constexpr auto members = hglrt::fields<hglrt_sources_bundle::Scale>::members;
};

template <>
struct hglrt::fields<hglrt_sources_bundle::NestedScale> {
    static constexpr auto members = std::tuple{
        &hglrt_sources_bundle::NestedScale::inner, &hglrt_sources_bundle::NestedScale::weights,
        &hglrt_sources_bundle::NestedScale::fixed, &hglrt_sources_bundle::NestedScale::bias};
};

template <>
struct hgraph::native_bundle<hglrt_sources_bundle::NestedScale> {
    using schema = hgraph::NominalBundle<
        "test.sources", "NestedScale", false, hgraph::BundleParents<>, hgraph::BundleArguments<>,
        hgraph::Field<"inner", hgraph::native_bundle<hglrt_sources_bundle::Scale>::schema>,
        hgraph::Field<"weights", hglrt::list_value<hgraph::Float>>,
        hgraph::Field<"fixed", hglrt::list_value<hgraph::Float, 2>>,
        hgraph::Field<"bias", hgraph::Optional<hgraph::Float>>>;
    static constexpr auto members = hglrt::fields<hglrt_sources_bundle::NestedScale>::members;
};

namespace {

struct ScaleReciprocal {
    static constexpr auto name = "test::scale_reciprocal";

    static void eval(hgraph::In<"x", hgraph::TS<hglrt::f64>> x,
                     hgraph::Scalar<"scale", hglrt_sources_bundle::Scale> scale,
                     hgraph::Out<hgraph::TS<hglrt::f64>> out) {
        out.set(hglrt::div__f64_f64(x.value(), scale.value().factor));
    }
};

struct NestedScaleRead {
    static constexpr auto name = "test::nested_scale_read";

    static void eval(hgraph::In<"x", hgraph::TS<hglrt::f64>>,
                     hgraph::Scalar<"cfg", hglrt_sources_bundle::NestedScale> cfg,
                     hgraph::Out<hgraph::TS<hglrt::str>> out) {
        const auto& v = cfg.value();
        auto sign = [](hglrt::f64 n) -> char { return std::signbit(n) ? '-' : '+'; };
        hglrt::str text;
        text.push_back(sign(v.inner.factor));
        text.push_back(sign(v.weights.at(0)));
        text.push_back(sign(v.fixed[0]));
        text.push_back(v.bias.has_value() ? sign(*v.bias) : 'n');
        out.set(std::move(text));
    }
};

} // namespace

TEST_CASE("a bundled struct configuration uses native_bundle and preserves float zero signs (FN-1, NUM-2)") {
    using hglrt::f64;
    using hglrt_sources_bundle::NestedScale;
    using hglrt_sources_bundle::Scale;

    // Plain bundled struct: +0.0 and -0.0 stay distinct under ordinary wire,
    // while equal values intern, in either wiring order.
    for (const bool plus_first : {true, false}) {
        const auto ran = hglrt::testing::run([plus_first](hgraph::Wiring& wiring, datetime) {
            auto value = hglrt::constant(wiring, 1.0);
            std::optional<hgraph::Port<hgraph::TS<f64>>> plus;
            std::optional<hgraph::Port<hgraph::TS<f64>>> minus;
            if (plus_first) {
                plus = hgraph::wire<ScaleReciprocal>(wiring, value, Scale{0.0, 1});
                minus = hgraph::wire<ScaleReciprocal>(wiring, value, Scale{-0.0, 1});
            } else {
                minus = hgraph::wire<ScaleReciprocal>(wiring, value, Scale{-0.0, 1});
                plus = hgraph::wire<ScaleReciprocal>(wiring, value, Scale{0.0, 1});
            }
            const auto again_plus = hgraph::wire<ScaleReciprocal>(wiring, value, Scale{0.0, 1});
            const auto again_minus = hgraph::wire<ScaleReciprocal>(wiring, value, Scale{-0.0, 1});
            const auto other_tag = hgraph::wire<ScaleReciprocal>(wiring, value, Scale{0.0, 2});
            CHECK(plus->erased().peered_node() != minus->erased().peered_node());
            CHECK(plus->erased().peered_node() == again_plus.erased().peered_node());
            CHECK(minus->erased().peered_node() == again_minus.erased().peered_node());
            CHECK(plus->erased().peered_node() != other_tag.erased().peered_node());
            hgraph::wire<hglrt_test::RecordOf<f64>>(wiring, *plus, hglrt::str{"plus"});
            hgraph::wire<hglrt_test::RecordOf<f64>>(wiring, *minus, hglrt::str{"minus"});
        });
        CHECK(recorded_once<f64>(ran, "plus") == std::numeric_limits<f64>::infinity());
        CHECK(recorded_once<f64>(ran, "minus") == -std::numeric_limits<f64>::infinity());
    }

    // Nested bundle, growing list, fixed list and optional float fields inside
    // a bundled struct all preserve zero signs under ordinary wire.
    const NestedScale base{Scale{0.0, 1}, {0.0}, {0.0, 1.0}, 0.0};
    const NestedScale neg_inner{Scale{-0.0, 1}, {0.0}, {0.0, 1.0}, 0.0};
    const NestedScale neg_list{Scale{0.0, 1}, {-0.0}, {0.0, 1.0}, 0.0};
    const NestedScale neg_fixed{Scale{0.0, 1}, {0.0}, {-0.0, 1.0}, 0.0};
    const NestedScale neg_bias{Scale{0.0, 1}, {0.0}, {0.0, 1.0}, -0.0};
    const NestedScale null_bias{Scale{0.0, 1}, {0.0}, {0.0, 1.0}, std::nullopt};
    const auto ran = hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
        auto value = hglrt::constant(wiring, 1.0);
        auto p_base = hgraph::wire<NestedScaleRead>(wiring, value, base);
        auto p_again = hgraph::wire<NestedScaleRead>(wiring, value, base);
        auto p_inner = hgraph::wire<NestedScaleRead>(wiring, value, neg_inner);
        auto p_list = hgraph::wire<NestedScaleRead>(wiring, value, neg_list);
        auto p_fixed = hgraph::wire<NestedScaleRead>(wiring, value, neg_fixed);
        auto p_bias = hgraph::wire<NestedScaleRead>(wiring, value, neg_bias);
        auto p_null = hgraph::wire<NestedScaleRead>(wiring, value, null_bias);
        CHECK(p_base.erased().peered_node() == p_again.erased().peered_node());
        CHECK(p_base.erased().peered_node() != p_inner.erased().peered_node());
        CHECK(p_base.erased().peered_node() != p_list.erased().peered_node());
        CHECK(p_base.erased().peered_node() != p_fixed.erased().peered_node());
        CHECK(p_base.erased().peered_node() != p_bias.erased().peered_node());
        CHECK(p_base.erased().peered_node() != p_null.erased().peered_node());
        hgraph::wire<hglrt_test::RecordOf<hglrt::str>>(wiring, p_base, hglrt::str{"base"});
        hgraph::wire<hglrt_test::RecordOf<hglrt::str>>(wiring, p_inner, hglrt::str{"inner"});
        hgraph::wire<hglrt_test::RecordOf<hglrt::str>>(wiring, p_list, hglrt::str{"list"});
        hgraph::wire<hglrt_test::RecordOf<hglrt::str>>(wiring, p_fixed, hglrt::str{"fixed"});
        hgraph::wire<hglrt_test::RecordOf<hglrt::str>>(wiring, p_bias, hglrt::str{"bias"});
        hgraph::wire<hglrt_test::RecordOf<hglrt::str>>(wiring, p_null, hglrt::str{"null"});
    });
    CHECK(recorded_once<hglrt::str>(ran, "base") == "++++");
    CHECK(recorded_once<hglrt::str>(ran, "inner") == "-+++");
    CHECK(recorded_once<hglrt::str>(ran, "list") == "+-++");
    CHECK(recorded_once<hglrt::str>(ran, "fixed") == "++-+");
    CHECK(recorded_once<hglrt::str>(ran, "bias") == "+++-");
    CHECK(recorded_once<hglrt::str>(ran, "null") == "+++n");
}

TEST_CASE("a constant with a bundled part is interned and keeps its zero signs (NUM-2, FN-3, hgraph#2000)") {
    using hglrt::f64;
    using hglrt_sources_bundle::NestedScale;
    using hglrt_sources_bundle::Scale;
    // The schemas the compiler emits for `tuple<Scale, f64>` and `list<Scale, 2>`.
    using pair = std::tuple<Scale, f64>;
    using pair_schema = hgraph::UnNamedTSB<hgraph::Field<"0", hgraph::NativeTSB<Scale>>,
                                           hgraph::Field<"1", hgraph::TS<f64>>>;
    using fixed = std::array<Scale, 2>;
    using fixed_schema = hgraph::TSL<hgraph::NativeTSB<Scale>, 2>;

    const auto ran = hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto pair_node = [&](f64 first, f64 second) {
            return hglrt::constant<pair, pair_schema>(wiring, pair{Scale{first, 1}, second}).erased().peered_node();
        };
        const auto fixed_node = [&](f64 first, f64 second) {
            return hglrt::constant<fixed, fixed_schema>(wiring, fixed{Scale{first, 1}, Scale{second, 1}})
                .erased()
                .peered_node();
        };
        const std::array<std::array<f64, 2>, 4> zeros{{{0.0, 0.0}, {0.0, -0.0}, {-0.0, 0.0}, {-0.0, -0.0}}};
        for (std::size_t mine = 0; mine < zeros.size(); ++mine) {
            CAPTURE(mine);
            const auto [first, second] = zeros[mine];
            CHECK(pair_node(first, second) == pair_node(first, second));
            CHECK(fixed_node(first, second) == fixed_node(first, second));
            for (std::size_t other = 0; other < mine; ++other) {
                CAPTURE(other);
                CHECK(pair_node(first, second) != pair_node(zeros[other][0], zeros[other][1]));
                CHECK(fixed_node(first, second) != fixed_node(zeros[other][0], zeros[other][1]));
            }
        }
    });

    static_assert(hglrt::detail::native_constant<pair>);
    static_assert(hglrt::detail::native_constant<fixed>);
    static_assert(hglrt::detail::native_constant<std::tuple<std::array<std::tuple<NestedScale, i64>, 1>, i64>>);
    static_assert(hglrt::detail::native_constant<std::tuple<i64, std::optional<pair>>>);
    static_assert(std::is_same_v<hglrt::Constant<pair, pair_schema>::Storage, pair>);
    static_assert(std::is_same_v<hglrt::Constant<fixed, fixed_schema>::Storage, fixed>);
    // A nullable of a bundled struct is an atomic, which hides the float's sign.
    static_assert(!hglrt::detail::native_constant<std::tuple<std::optional<Scale>, f64>>);
    static_assert(!hglrt::detail::native_constant<std::tuple<hglrt::list<Scale>, f64>>);
    static_assert(!hglrt::detail::native_constant<std::array<std::optional<Scale>, 2>>);
}

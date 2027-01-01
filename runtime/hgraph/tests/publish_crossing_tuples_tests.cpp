// What crosses in positions: a tuple (publish_crossing.h).
#include "publish_crossing.h"

using namespace hglrt_crossing_test;

TEST_CASE("a tuple's positions cross apart, and one that loses its value does (SVC-52, SVC-53, CSVC-46)") {
    check<Tuple<TS<i64>, TS<i64>>>();
    check<Tuple<TS<i64>, Count>>();
    check<Tuple<Duration, Set>>();
    check<Tuple<TS<i64>, Tuple<Count, TS<i64>>>>();
}

namespace {

/// A tuple whose window can lose its value while the tuple keeps one, so that
/// the client stays and the window alone is empty on the far side.
template <class W>
using Beside = Tuple<W, TS<i64>>;

/// Each number arrives in the window, a negative one after a clear. At 0 the
/// window loses its value and keeps its samples, as hgraph's own invalidation
/// has it. The part beside it always ticks.
template <class W>
struct Returning {
    static constexpr auto name = "test::returning_window";

    static void eval(hgraph::In<"number", TS<i64>> number, hgraph::Out<Beside<W>> out) {
        const auto& view = view_of(out);
        const auto now = view.evaluation_time();
        const i64 next = number.value();
        const auto window = view.indexed_child_at(0);
        if (next == 0) {
            static_cast<void>(window.begin_mutation(now).invalidate());
        } else {
            const hgraph::Value reading{next < 0 ? -next : next};
            auto mutation = window.as_window().begin_mutation(now);
            if (next < 0) {
                mutation.clear();
            }
            mutation.push(reading.view());
        }
        const hgraph::Value beside{i64{next}};
        static_cast<void>(view.indexed_child_at(1).begin_mutation(now).copy_value_from(beside.view()));
    }
};

/// Writes what arrived in the client's window, what left it and what it holds,
/// each with its age, in each cycle where the window has a value.
template <class W>
struct Departures {
    static constexpr auto name = "test::crossing_departures";

    static void eval(hgraph::In<"events", services::detail::DictionarySchema<Beside<W>>> events,
                     hgraph::Scalar<"side", hgraph::Str> side, hgraph::DateTime now) {
        const auto number = [](const auto& read) { return read.has_value() ? std::to_string(*read) : "none"; };
        const auto& view = hglrt::detail::viewed(events);
        for (const auto& [id, entry] : view.items()) {
            const auto window = hglrt::child<0>(entry);
            if (hglrt::fn_valid(window)) {
                said(now, side.value() + "in " + number(hglrt::fn_delta_value_checked(window)) + ", out " +
                              number(hglrt::fn_removed_value_checked(window)) + ", " +
                              unmarked(held(view_of(entry).indexed_child_at(0))));
            }
        }
    }
};

using Lines = std::map<i64, std::string>;

/// `lines` as one text, which a failed check can show.
std::string shown(const Lines& lines) {
    std::string out;
    for (const auto& [step, line] : lines) {
        out += std::to_string(step) + ": " + line + "\n";
    }
    return out;
}

/// Checks that the far window tells one step later what the near one does, and
/// gives what that is from the fourth step on. With `switched`, the client
/// follows a window that has lost its value until then, and that of `ticks` after.
template <class W>
Lines crossed(const Dense<i64>& ticks, bool switched = false) {
    using S = Beside<W>;
    const auto run = ran([&](Wiring& wiring) {
        const auto near = services::open_publish<S>(wiring, direct, false);
        const auto far = services::open_publish<S>(wiring, fed_back, true);
        hgraph::wire<Departures<W>>(wiring, near, hgraph::Str{"near "});
        hgraph::wire<Departures<W>>(wiring, far, hgraph::Str{"far "});
        auto argument = hgraph::wire<Returning<W>>(wiring, replayed(wiring, ticks)).template as<S>();
        if (switched) {
            const Dense<i64> before{1, std::nullopt, 0};
            const Dense<i64> picks{1, std::nullopt, std::nullopt, 2};
            const auto other = hgraph::wire<Returning<W>>(wiring, replayed(wiring, before)).template as<S>();
            argument = hgraph::wire<Either<S>>(wiring, replayed(wiring, picks), argument, other).template as<S>();
        }
        services::Publish<S>{direct}(wiring, argument);
        services::Publish<S>{fed_back}(wiring, argument);
        services::close(wiring, direct);
        services::close(wiring, fed_back);
    });
    auto near = lines_of(run.lines, "near ", 0);
    CHECK(shown(lines_of(run.lines, "far ", 1)) == shown(near));
    near.erase(near.begin(), near.lower_bound(3));
    return near;
}

} // namespace

TEST_CASE("a window that crosses to an empty one brings what left it in that cycle (END-9, SVC-53)") {
    using One = hgraph::TSW<i64, 1, 1>;
    using Two = hgraph::TSW<i64, 2, 1>;
    using Three = hgraph::TSW<i64, 3, 1>;
    using Timed = hgraph::TSWDuration<i64, 2, 0>;
    const Dense<i64> returns{10, 20, 0, 30, 40};
    SUBCASE("a count window's displacement") {
        CHECK(shown(crossed<One>(returns)) == "3: in 30, out 20, full( 30@0)\n4: in 40, out 30, full( 40@0)\n");
        CHECK(shown(crossed<Two>(returns)) ==
              "3: in 30, out 10, full( 20@2 30@0)\n4: in 40, out 20, full( 30@1 40@0)\n");
    }
    SUBCASE("a count window with room") {
        CHECK(shown(crossed<Three>(returns)) ==
              "3: in 30, out none, full( 10@3 20@2 30@0)\n4: in 40, out 10, full( 20@3 30@1 40@0)\n");
    }
    SUBCASE("an expiry with an arrival, and the next one a step later") {
        const Lines lines = crossed<Timed>(Dense<i64>{10, 20, 0, 30});
        CAPTURE(shown(lines));
        REQUIRE(lines.size() == 3);
        CHECK(lines.at(3) == "in 30, out 10, full( 20@2 30@0)");
        CHECK(lines.at(4).starts_with("in none, out 20, "));
        CHECK(lines.at(6).starts_with("in none, out 30, "));
    }
}

TEST_CASE("a window that crosses to an empty one brings back no cleared or sampled value (CTRL-2, TYPE-11, END-4)") {
    using Two = hgraph::TSW<i64, 2, 1>;
    using Timed = hgraph::TSWDuration<i64, 2, 0>;
    SUBCASE("a clear") {
        const Dense<i64> clears{10, 20, 0, -30};
        CHECK(crossed<Two>(clears).at(3) == "in 30, out none, full( 30@0)");
        CHECK(crossed<Timed>(clears).at(3) == "in 30, out none, full( 30@0)");
    }
    SUBCASE("a sample") {
        const Dense<i64> ticks{10, 20, std::nullopt, 30};
        CHECK(crossed<Two>(ticks, true).at(3) == "in none, out none, full( 20@2 30@0)");
        CHECK(crossed<Timed>(ticks, true).at(3) == "in none, out none, full( 20@2 30@0)");
    }
}

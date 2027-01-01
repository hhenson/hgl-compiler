// Unit tests of the layouts of a round of a dispatch (rounds.h, GEN-39g), wired
// as the compiler writes the calls. The selector is an `i64` in place of an
// instrument, and its part is the number below it.
#include "core_nodes.h"

#include <hglrt/rounds.h>

#include <doctest/doctest.h>

#include <any>
#include <array>
#include <limits>
#include <optional>
#include <source_location>
#include <string>
#include <string_view>
#include <tuple>
#include <utility>
#include <vector>

namespace hglrt_rounds_test {

using hglrt::f64;
using hglrt::i64;
using hglrt::detail::Layouts;
using hglrt_test::code_raised;
using hglrt_test::replayed;
using hgraph::Port;
using hgraph::TS;

struct Choice {
    static constexpr auto name = "test::round_choice";
    static void eval(hgraph::In<"what", TS<i64>> what, hgraph::Out<TS<i64>> out) { out.set(what.value() > 0 ? 1 : 0); }
};

struct Part {
    static constexpr auto name = "test::round_part";
    static void eval(hgraph::In<"what", TS<i64>> what, hgraph::Out<TS<i64>> out) { out.set(what.value() - 1); }
};

/// The worth of the part less the strike that the candidate is given.
struct Less {
    static constexpr auto name = "test::round_less";
    static void eval(hgraph::In<"of", TS<i64>> of, hgraph::Scalar<"strike", i64> strike, hgraph::Out<TS<i64>> out) {
        out.set(of.value() - strike.value());
    }
};

struct Seen {
    static constexpr auto name = "test::round_seen";
    static inline std::vector<i64> values;
    static void eval(hgraph::In<"value", TS<i64>> value) { values.push_back(value.value()); }
};

/// How often the candidate's graph was composed.
int composed = 0;

/// `depth` is given on unchanged where it is below zero, and is one less on the
/// part otherwise. At zero the candidate calls nothing.
Port<TS<i64>> worth(hgraph::Wiring& wiring, hglrt::Round round, Port<TS<i64>> what, Port<TS<i64>> spot, i64 depth);

struct Block {
    static constexpr auto name = "test::round_block";
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>>, Port<TS<i64>> spot, hgraph::Scalar<"depth", i64>) {
        return hglrt::selected_child_result(wiring, spot);
    }
};

struct Candidate {
    static constexpr auto name = "test::round_candidate";
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>> what, Port<TS<i64>> spot,
                                 hgraph::Scalar<"depth", i64> depth) {
        ++composed;
        if (depth.value() == 0) {
            return hglrt::selected_child_result(wiring, spot);
        }
        // The same boundary slot at different depths belongs to different layouts.
        const auto part = hglrt::shared_node<Part>(wiring, what);
        CHECK(part.erased().peered_node() == hglrt::shared_node<Part>(wiring, what).erased().peered_node());
        const auto inner = worth(wiring, hglrt::Round::on(), part, spot,
                                 depth.value() < 0 ? depth.value() : depth.value() - 1);
        return hglrt::selected_child_result(wiring, hgraph::wire<Less>(wiring, inner, i64{2}));
    }
};

Port<TS<i64>> worth(hgraph::Wiring& wiring, hglrt::Round round, Port<TS<i64>> what, Port<TS<i64>> spot, i64 depth) {
    const auto where = std::source_location::current();
    const auto key = hgraph::wire<Choice>(wiring, what);
    const std::array<hgraph::WiringPortRef, 2> inputs{what.erased(), spot.erased()};
    std::vector<hgraph::SwitchBranchGraph> branches;
    branches.push_back(round.branch<Block>(0, "block", where, depth));
    branches.push_back(round.branch<Candidate>(1, "candidate", where, depth));
    round.lay_out(wiring);
    const Port<TS<i64>> selected = Port<void>{wiring, hglrt::switch_<TS<i64>>(wiring, key, inputs, std::move(branches))}
                                       .as<TS<i64>>();
    return hglrt::selected_result(wiring, key, selected);
}

TEST_CASE("GEN-39g.3, 6: a part starts the graph that it stands in, which is wired once") {
    Seen::values.clear();
    composed = 0;
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        const auto what = replayed(wiring, {3, 3, 1, 0});
        const auto spot = replayed(wiring, {10, 20, 30, 40});
        hgraph::wire<Seen>(wiring, worth(wiring, hglrt::Round::into(2), what, spot, -1));
    });
    // Three parts deep, and the graphs inside go on or stop as the value changes.
    CHECK(Seen::values.front() == 4);
    CHECK(Seen::values.back() == 40);
    CHECK(composed == 1);
}

TEST_CASE("GEN-39g.6, CTRL-1: a value changed on the way adds a layout until an `if` ends them") {
    Seen::values.clear();
    composed = 0;
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        const auto what = replayed(wiring, {5});
        const auto spot = replayed(wiring, {10});
        hgraph::wire<Seen>(wiring, worth(wiring, hglrt::Round::into(6), what, spot, 2));
    });
    CHECK(Seen::values.back() == 6);
    // At the depths 2, 1 and 0.
    CHECK(composed == 3);
}

TEST_CASE("GEN-39g.6: two calls into a round share no layout") {
    composed = 0;
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        const auto what = replayed(wiring, {1});
        const auto spot = replayed(wiring, {10});
        hgraph::wire<Seen>(wiring, worth(wiring, hglrt::Round::into(2), what, spot, -1));
        hgraph::wire<Seen>(wiring, worth(wiring, hglrt::Round::into(2), what, spot, -1));
    });
    CHECK(composed == 2);
}

TEST_CASE("GEN-39g.6, GEN-42: the call past the bound fails as the graph is built") {
    composed = 0;
    std::optional<std::string> code;
    (void)hglrt::testing::run([&](hgraph::Wiring& wiring, hglrt::datetime) {
        const auto what = replayed(wiring, {1});
        const auto spot = replayed(wiring, {10});
        code = code_raised([&] { (void)worth(wiring, hglrt::Round::into(256), what, spot, 1'000'000); });
    });
    CHECK(code == "graph.instance_limit");
    // Two layouts at each depth: the bound counts them all.
    CHECK(composed == 128);
}

TEST_CASE("GEN-39g.6, NUM-2: a layout is told by values that a graph cannot tell apart") {
    const auto where = std::source_location::current();
    const auto unmade = [](hgraph::Wiring&) -> hgraph::CompiledSubGraph { return {}; };
    Layouts table{8};
    const auto refer = [&](std::string_view arm, f64 value) {
        return table.refer(arm, std::any{std::tuple<f64>{value}}, &hglrt::detail::same_values<f64>, unmade, where);
    };
    const f64 nan = std::numeric_limits<f64>::quiet_NaN();
    CHECK(refer("a", 0.0) == 0);
    CHECK(refer("a", -0.0) == 1);
    CHECK(refer("a", nan) == 2);
    CHECK(refer("a", nan) == 2);
    CHECK(refer("b", 0.0) == 3);
    CHECK(refer("a", 0.0) == 0);
    CHECK(table.size() == 4);
}

TEST_CASE("GEN-39g.6, TYPE-8: a layout is told by what an `any` holds, its type and the sign of a zero") {
    using Held = hglrt::configured<hglrt::any>;
    const auto where = std::source_location::current();
    const auto unmade = [](hgraph::Wiring&) -> hgraph::CompiledSubGraph { return {}; };
    Layouts table{8};
    const auto refer = [&](hglrt::any value) {
        return table.refer("a", std::any{std::tuple<Held>{Held{std::move(value)}}}, &hglrt::detail::same_values<Held>,
                           unmade, where);
    };
    CHECK(refer(i64{1}) == 0);
    CHECK(refer(i64{1}) == 0);
    CHECK(refer(f64{1.0}) == 1);
    CHECK(refer(0.0) == 2);
    CHECK(refer(-0.0) == 3);
    CHECK(refer(0.0) == 2);
    CHECK(table.size() == 4);
}

using Prices = hgraph::TSL<TS<i64>, 2>;

/// How often a `signal` ticked.
struct TickSeen {
    static constexpr auto name = "test::round_tick_seen";
    static inline int ticks = 0;
    static void eval(hgraph::In<"tick", hgraph::SIGNAL, hgraph::InputValidity::Unchecked> tick) {
        ticks += hglrt::fn_modified(tick) ? 1 : 0;
    }
};

TEST_CASE("TYPE-12, GEN-39g.6: a `signal` over separate connections has one source with their ticks") {
    TickSeen::ticks = 0;
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        const auto bid = replayed(wiring, {1, 2});
        const auto ask = replayed(wiring, {3, 4, 5});
        const Port<Prices> prices{
            wiring, hgraph::WiringPortRef::structural_source(hgraph::schema_descriptor<Prices>::ts_meta(),
                                                             {bid.erased(), ask.erased()})};
        const Port<hgraph::SIGNAL> split{wiring, prices.erased()};
        const auto source = hglrt::signal_source(wiring, split);
        CHECK_FALSE(source.erased().is_structural_source());
        hgraph::wire<TickSeen>(wiring, source);
        // One with a single source is given as it is.
        const Port<hgraph::SIGNAL> single{wiring, bid.erased()};
        CHECK(hglrt::signal_source(wiring, single).erased().peered_node() == bid.erased().peered_node());
    });
    CHECK(TickSeen::ticks == 3);
}

} // namespace hglrt_rounds_test

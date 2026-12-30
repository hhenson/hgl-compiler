// Unit tests of the temporal form of a fixed list, one of size zero among them, and of
// the child that an index names in a list (list_endpoints.h), read, wired or at a live
// index, in simulation.
#include "list_nodes.h"

#include <array>
#include <optional>
#include <stdexcept>
#include <type_traits>
#include <utility>
#include <vector>

using namespace hglrt_list_test;

namespace {

using hglrt::testing::Dense;

using hglrt_test::start;

using hglrt_test::replayed;

// ---- A fixed list and a tuple: TIME-9, END-7, END-8 -----------------------

/// What a reader saw of a fixed list at a wake.
struct PairSeen {
    bool valid;
    bool all_valid;
    std::optional<list_delta<std::array<i64, 2>>> delta;
    std::optional<std::array<i64, 2>> whole;
    std::optional<i64> second;

    friend bool operator==(const PairSeen&, const PairSeen&) = default;
};

std::vector<PairSeen> pair_seen;

/// A probe of the pair at each wake: `valid`, `all_valid`, `delta_value`,
/// the whole value and `pair[1]` in the form that takes a `result`.
struct PairProbe {
    static constexpr auto name = "test::pair_probe";

    static void eval(hgraph::In<"probe", hgraph::TS<i64>, hgraph::InputValidity::Unchecked>,
                     hgraph::In<"pair", Pair, hgraph::InputValidity::Unchecked> pair) {
        const hglrt::result<std::array<i64, 2>> whole = hglrt::checked_whole<hglrt::read_as::result>(pair);
        const hglrt::result<i64> second = hglrt::checked_whole<hglrt::read_as::result>(hglrt::child(pair, 1));
        pair_seen.push_back(
            PairSeen{hglrt::fn_valid(pair), hglrt::fn_all_valid(pair),
                     hglrt::fn_modified(pair) ? std::optional{hglrt::fn_delta_value(pair)} : std::nullopt,
                     whole.has_value() ? std::optional{*whole} : std::nullopt,
                     second.has_value() ? std::optional{*second} : std::nullopt});
        CHECK(second.has_value() == hglrt::fn_valid(hglrt::child(pair, 1)));
    }
};

TEST_CASE("a fixed list is valid once a position is, all valid once both are (TIME-9, END-7)") {
    pair_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto pair = hgraph::wire<SetOnePosition>(
            wiring, replayed(wiring, Dense<i64>{std::nullopt, 0, std::nullopt, 1}),
            replayed(wiring, Dense<i64>{std::nullopt, 3, std::nullopt, 8}));
        hgraph::wire<PairProbe>(wiring, replayed(wiring, Dense<i64>{1, 1, 1, 1}), pair);
    });
    using D = list_delta<std::array<i64, 2>>;
    CHECK(pair_seen == std::vector<PairSeen>{
                           {false, false, std::nullopt, std::nullopt, std::nullopt},
                           {true, false, D{.updated = {{0, 3}}}, std::nullopt, std::nullopt},
                           {true, false, std::nullopt, std::nullopt, std::nullopt},
                           {true, true, D{.updated = {{1, 8}}}, std::array<i64, 2>{3, 8}, 8},
                       });
}

struct OutOfBounds {
    static constexpr auto name = "test::out_of_bounds";
    static void eval(hgraph::In<"pair", Pair> pair, hgraph::In<"values", Growing> values) {
        CHECK(hglrt::checked_whole(hglrt::child(pair, -2)) == 3);
        CHECK(hglrt::checked_whole(hglrt::child(values, -1)) == 2);
        CHECK(code_raised([&] { (void)hglrt::child(pair, 2); }) == "value.index_out_of_range");
        CHECK(code_raised([&] { (void)hglrt::child(values, -3); }) == "value.index_out_of_range");
        CHECK(!hglrt::fn_valid(hglrt::child(values, 7)));
        CHECK(code_raised([&] { (void)hglrt::checked_whole(hglrt::child(values, 7)); }) ==
              "value.unset_read");
    }
};

TEST_CASE(
    "a child read counts from the end, and one past a growing list's end is not valid (EXPR-3, EXPR-7)") {
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto pair = hgraph::wire<SetOnePosition>(wiring, replayed(wiring, Dense<i64>{0}),
                                                       replayed(wiring, Dense<i64>{3}));
        const auto values = hgraph::wire<WriteReadings>(wiring, replayed(wiring, Dense<i64>{1}));
        hgraph::wire<OutOfBounds>(wiring, pair, values);
    });
}

// ---- A fixed list of size zero (TYPE-10) ----------------------------------

// The emitter writes an integer literal. Native bundle fields take the
// std::size_t extent of their std::array member.
using Empty = hgraph::TSL<hgraph::TS<i64>, 0>;
using EmptyField = hgraph::TSL<hgraph::TS<i64>, std::size_t{0}>;

TEST_CASE("fixed zero and growing lists have distinct temporal and value schemas (TYPE-9, TYPE-10)") {
    const auto* fixed = hgraph::schema_descriptor<Empty>::ts_meta();
    const auto* growing = hgraph::schema_descriptor<Growing>::ts_meta();
    REQUIRE(fixed == hgraph::schema_descriptor<EmptyField>::ts_meta());
    REQUIRE(fixed != growing);
    CHECK_FALSE(fixed->is_unbounded_tsl());
    CHECK(fixed->fixed_size() == 0);
    CHECK(growing->is_unbounded_tsl());

    using FixedValue = hglrt::list_value<i64, 0>;
    using GrowingValue = hglrt::list_value<i64>;
    static_assert(!std::is_same_v<FixedValue, GrowingValue>);
    CHECK(fixed->value_schema != growing->value_schema);
    CHECK(fixed->value_schema == hgraph::scalar_descriptor<FixedValue>::value_meta());
    CHECK(growing->value_schema == hgraph::scalar_descriptor<GrowingValue>::value_meta());
}

/// What a reader saw of a zero-size fixed list at a wake.
struct EmptySeen {
    datetime at;
    bool valid;
    bool all_valid;
    std::optional<std::array<i64, 0>> whole;
    std::optional<list_delta<std::array<i64, 0>>> delta;

    friend bool operator==(const EmptySeen&, const EmptySeen&) = default;
};

std::vector<EmptySeen> empty_seen;

/// 0 publishes the empty list whole, 1 a delta that names no change, and
/// any other step invalidates it (TIME-7, TYPE-16).
template <class S>
struct WriteEmpty {
    static constexpr auto name = "test::write_empty";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<S> out_) {
        switch (step.value()) {
        case 0:
            hglrt::publish(out_, std::array<i64, 0>{});
            break;
        case 1:
            hglrt::publish(out_, list_delta<std::array<i64, 0>>{});
            break;
        default:
            hglrt::fn_invalidate(out_);
        }
    }
};

/// Observe every wake, including invalidation (TIME-9, END-4).
template <class S>
struct ReadEmpty {
    static constexpr auto name = "test::read_empty";

    static void eval(hgraph::In<"values", S, hgraph::InputValidity::Unchecked> values,
                     hgraph::DateTime now) {
        empty_seen.push_back(EmptySeen{
            now, hglrt::fn_valid(values), hglrt::fn_all_valid(values),
            hglrt::whole<S>::read(values),
            hglrt::fn_modified(values) ? std::optional{hglrt::fn_delta_value(values)} : std::nullopt});
    }
};

TEST_CASE_TEMPLATE("a fixed-zero list ticks only on becoming valid (TYPE-10, TIME-7)", S, Empty, EmptyField) {
    const list_delta<std::array<i64, 0>> none{};
    empty_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto steps = replayed(wiring, Dense<i64>{0, 0, 9, 1, 1, 9, 0});
        hgraph::wire<ReadEmpty<S>>(wiring, hgraph::wire<WriteEmpty<S>>(wiring, steps));
    });
    CHECK(empty_seen == std::vector<EmptySeen>{
                           {start, true, true, std::array<i64, 0>{}, none},
                           {start + 2us, false, false, std::nullopt, std::nullopt},
                           {start + 3us, true, true, std::array<i64, 0>{}, none},
                           {start + 5us, false, false, std::nullopt, std::nullopt},
                           {start + 6us, true, true, std::array<i64, 0>{}, none},
                       });
}

/// A zero-size fixed list has no position to read, and is not valid before
/// it publishes (EXPR-3, TIME-1).
struct EmptyBounds {
    static constexpr auto name = "test::empty_bounds";

    static void eval(hgraph::In<"values", Empty, hgraph::InputValidity::Unchecked> values) {
        CHECK(code_raised([&] { (void)hglrt::child(values, 0); }) == "value.index_out_of_range");
        CHECK(code_raised([&] { (void)hglrt::child(values, -1); }) == "value.index_out_of_range");
        CHECK(!hglrt::whole<Empty>::read(values).has_value());
        CHECK(code_raised([&] { (void)hglrt::checked_whole(values); }) == "value.unset_read");
    }
};

TEST_CASE("a zero-size fixed list has no position and is unset before publication (EXPR-3, TIME-1)") {
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<EmptyBounds>(wiring, hglrt::never<Empty>(wiring));
    });
}

std::vector<i64> spans;

/// `fn span_of_pair(slot: i64, reading: i64) -> i64 { let pair =
/// set_one_position(slot, reading); return span(pair[0], pair[1]) }`, its
/// lifted `span` a node of two inputs each a child of the pair.
struct Span {
    static constexpr auto name = "test::span";
    static void eval(hgraph::In<"low", hgraph::TS<i64>> low, hgraph::In<"high", hgraph::TS<i64>> high) {
        spans.push_back(hglrt::checked_whole(high) - hglrt::checked_whole(low));
    }
};

TEST_CASE("a child of a fixed list is wired as a connection of its own (TIME-9, FN-11, EXPR-7)") {
    // ERR-1: an unbound port is an internal fault, even at a valid index.
    CHECK_THROWS_AS((void)hglrt::element_port(hgraph::Port<Pair>{}, 0), std::logic_error);
    spans.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const hgraph::Port<Pair> pair =
            hgraph::wire<SetOnePosition>(wiring, replayed(wiring, Dense<i64>{0, 1, std::nullopt, 0}),
                                         replayed(wiring, Dense<i64>{3, 8, std::nullopt, 4}));
        hgraph::wire<Span>(wiring, hglrt::element_port(pair, -2), hglrt::element_port(pair, -1));
    });
    CHECK(spans == std::vector<i64>{5, 4});
    CHECK(code_raised([] {
              (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
                  const hgraph::Port<Pair> pair = hgraph::wire<SetOnePosition>(
                      wiring, replayed(wiring, Dense<i64>{0}), replayed(wiring, Dense<i64>{3}));
                  (void)hglrt::element_port(pair, 2);
              });
          }) == "value.index_out_of_range");
}

/// `fn write_pair(...)`: the pair `[4, 8]`, then `[5, 12]`, the values of
/// the issue's case, published whole in each cycle (TIME-7).
struct WritePair {
    static constexpr auto name = "test::write_pair";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Pair> out_) {
        switch (step.value()) {
        case 0:
            hglrt::publish(out_, std::array<i64, 2>{4, 8});
            break;
        default:
            hglrt::publish(out_, std::array<i64, 2>{5, 12});
            break;
        }
    }
};

/// The recorded result of `item(values: list<i64, 2>, index: i64) =>
/// values[index]` of the issue's case, with the values `values` and the
/// live index `index` named by their replays.
hglrt::testing::Recording<i64> record_element(const Dense<i64>& values_step,
                                              const Dense<i64>& index) {
    return hglrt::testing::evaluate<i64>([&](hgraph::Wiring& wiring, datetime) {
        const hgraph::Port<Pair> values =
            hgraph::wire<WritePair>(wiring, replayed(wiring, values_step));
        hgraph::wire<hglrt_test::Record>(wiring, hglrt::element_port(values, replayed(wiring, index)),
                                         hglrt::str{hglrt::testing::run_output});
    });
}

TEST_CASE("a child of a fixed list follows a live index (EXPR-7, TIME-10)") {
    // The index names position 0, then position 1: the reader sees 4,
    // then 12, as the issue's `[4, 12]` case has it.
    CHECK(hglrt::testing::same(record_element(Dense<i64>{0, 1}, Dense<i64>{0, 1}),
                               Dense<i64>{4, 12}));
    CHECK(hglrt::testing::same(record_element(Dense<i64>{0, 1}, Dense<i64>{-1, -2}),
                               Dense<i64>{8, 5}));
}

TEST_CASE("a live index outside a fixed list fails the read (EXPR-3, EXPR-7)") {
    // The read fails in the cycle in which the index goes out of range.
    for (const Dense<i64>& index : {Dense<i64>{0, -3}, Dense<i64>{0, 2}}) {
        CHECK(code_raised([&] {
                  (void)hglrt::testing::evaluate<i64>([&](hgraph::Wiring& wiring, datetime) {
                      const hgraph::Port<Pair> values =
                          hgraph::wire<WritePair>(wiring, replayed(wiring, Dense<i64>{0, 1}));
                      hgraph::wire<hglrt_test::Record>(
                          wiring, hglrt::element_port(values, replayed(wiring, index)),
                          hglrt::str{hglrt::testing::run_output});
                  });
              }) == "value.index_out_of_range");
    }
}

/// `fn maybe_index(...)`: the index 0 at steps 0 and 2, and not valid at
/// step 1, which publishes nothing.
struct MaybeIndex {
    static constexpr auto name = "test::maybe_index";
    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<hgraph::TS<i64>> out_) {
        switch (step.value()) {
        case 0:
            out_.set(i64{0});
            break;
        case 2:
            out_.set(i64{0});
            break;
        default:
            hglrt::fn_invalidate(out_);
            break;
        }
    }
};

TEST_CASE("a child of a fixed list at a live index is not valid where the index is not (TIME-10, TIME-1)") {
    // The index not valid in the middle cycle: the result is not valid
    // there, and names position 0 again where the index comes back.
    const hglrt::testing::Recording<i64> recorded =
        hglrt::testing::evaluate<i64>([](hgraph::Wiring& wiring, datetime) {
            const hgraph::Port<Pair> values =
                hgraph::wire<WritePair>(wiring, replayed(wiring, Dense<i64>{0, 2}));
            const auto index = hgraph::wire<MaybeIndex>(wiring, replayed(wiring, Dense<i64>{0, 1, 2}));
            hgraph::wire<hglrt_test::Record>(wiring, hglrt::element_port(values, index),
                                             hglrt::str{hglrt::testing::run_output});
        });
    CHECK(hglrt::testing::same(recorded, Dense<i64>{4, std::nullopt, 5}));
}

enum class Designation { empty, child };
using Designations = std::vector<std::pair<datetime, Designation>>;
using Wakes = std::vector<std::pair<datetime, std::optional<i64>>>;

/// TIME-10: the startup visit alone proves nothing. Even an empty
/// designation must be present and modified for the follower.
struct ElementFollower {
    static constexpr auto name = "test::element_follower";
    static inline Designations designations;

    static void eval(hgraph::In<"item", hgraph::REF<hgraph::TS<i64>>, hgraph::InputValidity::Unchecked> item,
                     hgraph::DateTime now) {
        CHECK(hglrt::fn_valid(item));
        CHECK(hglrt::fn_modified(item));
        if (hglrt::fn_valid(item)) {
            designations.emplace_back(now, item.value().is_empty() ? Designation::empty : Designation::child);
        }
    }
};

/// Record every ordinary wake, including loss of the selected child (TIME-10, TIME-1).
struct ElementReader {
    static constexpr auto name = "test::element_reader";
    static inline Wakes wakes;

    static void eval(hgraph::In<"item", hgraph::TS<i64>, hgraph::InputValidity::Unchecked> item,
                     hgraph::DateTime now) {
        CHECK(hglrt::fn_modified(item) == hglrt::fn_valid(item));
        wakes.emplace_back(now, hglrt::fn_valid(item) ? std::optional{item.value()} : std::nullopt);
    }
};

TEST_CASE("a fixed list at a live index has its first designation at graph start (TIME-10)") {
    ElementFollower::designations.clear();
    ElementReader::wakes.clear();
    const auto observe = [](const Dense<i64>& pairs, const Dense<i64>& indices) {
        (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
            const auto values = hgraph::wire<WritePair>(wiring, replayed(wiring, pairs));
            const auto index = hgraph::wire<MaybeIndex>(wiring, replayed(wiring, indices));
            const auto item = hglrt::element_port(values, index);
            hgraph::wire<ElementFollower>(wiring, item);
            hgraph::wire<ElementReader>(wiring, item);
        });
    };

    SUBCASE("both inputs start silent and the list arrives first") {
        observe({std::nullopt, 0}, {std::nullopt, std::nullopt, 0});
        CHECK(ElementFollower::designations ==
              Designations{{start, Designation::empty}, {start + 2us, Designation::child}});
        CHECK(ElementReader::wakes == Wakes{{start + 2us, 4}});
    }
    SUBCASE("both inputs start ready and the index is lost before the next list publication") {
        observe({0, std::nullopt, 1}, {0, 1});
        CHECK(ElementFollower::designations ==
              Designations{{start, Designation::child}, {start + 1us, Designation::empty}});
        CHECK(ElementReader::wakes == Wakes{{start, 4}, {start + 1us, std::nullopt}});
    }
}

/// What a reader of a growing list's position saw: each publication of it.
std::vector<std::pair<datetime, i64>> positions_seen;

struct PositionReader {
    static constexpr auto name = "test::position_reader";
    static void eval(hgraph::In<"position", hgraph::TS<i64>, hgraph::InputValidity::Unchecked> position,
                     hgraph::DateTime now) {
        if (hglrt::fn_modified(position)) {
            positions_seen.emplace_back(now, hglrt::checked_whole(position));
        }
    }
};

TEST_CASE("a position of a growing list is wired before the list holds it (TIME-1, TIME-9)") {
    positions_seen.clear();
    // [], [1, 2], [1], [1, 2], then position 3 updated: the reader of
    // position 1 sees its publications, and nothing while the list does not
    // reach it.
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const hgraph::Port<Growing> values =
            hgraph::wire<WriteReadings>(wiring, replayed(wiring, Dense<i64>{5, 1, 4, 1, 2}));
        hgraph::wire<PositionReader>(wiring, hglrt::element_port(values, 1));
    });
    CHECK(positions_seen == std::vector<std::pair<datetime, i64>>{{start + 1us, 2}, {start + 3us, 2}});
    CHECK(code_raised([] {
              (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
                  const hgraph::Port<Growing> values =
                      hgraph::wire<WriteReadings>(wiring, replayed(wiring, Dense<i64>{1}));
                  (void)hglrt::element_port(values, -1);
              });
          }) == "value.index_out_of_range");
}

} // namespace

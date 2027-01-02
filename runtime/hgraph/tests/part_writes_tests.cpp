// Unit tests of what one evaluation makes of several writes to a struct, a tuple, a
// list, a window in one or a dictionary's entry (part_writes.h, `PartsEvaluation`):
// how many writes hgraph's output is given (TIME-7, END-4, END-5, ERR-8).
// The programs of `demo.cancelled_parts.hgl` say what a reader sees of them.
#include "core_nodes.h"

#include <hglrt/keyed.h>
#include <hglrt/part_writes.h>
#include <hglrt/testing.h>
#include <hglrt/value_text.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <chrono>
#include <cstddef>
#include <optional>
#include <ostream>
#include <set>
#include <source_location>
#include <stdexcept>
#include <tuple>
#include <type_traits>
#include <vector>

namespace {

using hglrt::i64;

using PairSchema = hgraph::UnNamedTSB<hgraph::Field<"0", hgraph::TS<i64>>, hgraph::Field<"1", hgraph::TS<i64>>>;
using PairDelta = hglrt::endpoint_read<PairSchema>::delta_type;

static_assert(hglrt::detail::staged_parts<PairSchema>);
static_assert(hglrt::detail::staged_parts<hglrt::null_or<PairSchema>>);
static_assert(hglrt::detail::staged_parts<hgraph::TSL<PairSchema, 2>>);
static_assert(hglrt::detail::parts_within<hgraph::TSD<i64, hgraph::TSD<i64, PairSchema>>>);
static_assert(!hglrt::detail::parts_within<hgraph::TSD<i64, hgraph::TS<i64>>>);
static_assert(hglrt::detail::staged_parts<hgraph::TSL<hgraph::TSL<hgraph::TS<i64>>, 2>>);
static_assert(hglrt::detail::parts_within<hgraph::TSD<i64, hgraph::TSW<i64, 3, 1>>>);

/// The data of an output that has none: the tests below ask for validity alone.
struct NoData {
    [[nodiscard]] hgraph::TSDataView borrowed_ref() const { return {}; }
};

struct Tally {
    bool present{};
    int writes{};
    int clears{};
};

/// A scalar output that counts what it is given.
struct CountedLeaf {
    using schema = hgraph::TS<i64>;
    Tally* tally;

    [[nodiscard]] bool valid() const { return tally->present; }
    void set(const auto&) const {
        ++tally->writes;
        tally->present = true;
    }
    [[nodiscard]] int evaluation_time() const { return 0; }
    [[nodiscard]] const CountedLeaf& begin_mutation(int) const { return *this; }
    void invalidate() const {
        ++tally->clears;
        tally->present = false;
    }
    [[nodiscard]] NoData data_view() const { return {}; }
};

/// A tuple of two of them, which also counts a clear of the whole.
struct CountedPair {
    using schema = PairSchema;
    Tally* first;
    Tally* second;
    int* clears;

    template <std::size_t I>
    auto own_child() const {
        return CountedLeaf{I == 0 ? first : second};
    }
    [[nodiscard]] bool valid() const { return first->present || second->present; }
    [[nodiscard]] int evaluation_time() const { return 0; }
    [[nodiscard]] const CountedPair& begin_mutation(int) const { return *this; }
    void invalidate() const {
        ++*clears;
        first->present = false;
        second->present = false;
    }
    [[nodiscard]] NoData data_view() const { return {}; }
};

PairDelta sets_first(i64 value) {
    PairDelta delta;
    std::get<0>(delta.updated) = value;
    return delta;
}

PairDelta removes_first() {
    PairDelta delta;
    delta.removed.insert(0);
    return delta;
}

struct Counted {
    Tally first{};
    Tally second{};
    int clears{};
    CountedPair output{&first, &second, &clears};

    template <class F>
    void run(F&& handlers) {
        hglrt::PartsEvaluation<CountedPair>{output}.run(handlers);
    }
};

TEST_CASE("a part written and cleared gives a fresh output nothing (TIME-7, END-4)") {
    Counted of;
    of.run([&](auto& out) {
        hglrt::publish(out, sets_first(9));
        CHECK(hglrt::fn_valid(out));
        CHECK(hglrt::fn_valid(hglrt::child<0>(out)));
        hglrt::publish(out, removes_first());
        CHECK_FALSE(hglrt::fn_valid(out));
    });
    of.run([&](auto& out) {
        hglrt::publish(out, std::tuple<i64, i64>{1, 2});
        hglrt::fn_invalidate(out);
        CHECK_FALSE(hglrt::fn_valid(out));
    });
    CHECK(of.first.writes + of.second.writes == 0);
    CHECK(of.first.clears + of.second.clears + of.clears == 0);
}

TEST_CASE("each part is given one write or one clear, after the handlers (TIME-7, END-5)") {
    Counted of;
    of.run([&](auto& out) {
        hglrt::publish(out, std::tuple<i64, i64>{1, 2});
        hglrt::publish(out, removes_first());
        hglrt::publish(hglrt::child<0>(out), i64{3});
        CHECK(of.first.writes == 0);
    });
    CHECK(of.first.writes == 1);
    CHECK(of.second.writes == 1);
    // A part that is lost beside one that stays.
    of.run([&](auto& out) {
        hglrt::publish(out, sets_first(4));
        hglrt::publish(out, removes_first());
        CHECK_FALSE(hglrt::fn_valid(hglrt::child<0>(out)));
        CHECK(hglrt::fn_valid(out));
    });
    CHECK(of.first.writes == 1);
    CHECK(of.first.clears == 1);
    CHECK(of.clears == 0);
    // The last value goes: the whole is cleared, once.
    of.run([&](auto& out) { hglrt::invalidate_part(out, {1}); });
    CHECK(of.clears == 1);
    CHECK(of.second.clears == 0);
    of.run([&](auto& out) { hglrt::fn_invalidate(out); });
    CHECK(of.clears == 1);
}

TEST_CASE("the writes before a failure are given once, and it is passed on (ERR-8)") {
    struct Failed {};
    Counted of;
    const auto fails = [&](auto& out) {
        hglrt::publish(out, sets_first(6));
        hglrt::publish(out, sets_first(7));
        throw Failed{};
    };
    CHECK_THROWS_AS(of.run(fails), Failed);
    CHECK(of.first.writes == 1);
    CHECK(of.second.writes == 0);
}

TEST_CASE("a lent call that fails or returns gives no invalidated part a held write (TIME-7, END-11, FN-15)") {
    struct Failed {};
    Counted of;
    of.first.present = true;
    of.second.present = true;
    hglrt::Invalidation invalidated;
    SUBCASE("one part, and the call fails") {
        const auto fails = [&](auto& out) {
            invalidated.part(out, {0});
            invalidated.lend(out, [&] {
                hglrt::publish(out, std::tuple<i64, i64>{8, 9});
                throw Failed{};
            });
        };
        CHECK_THROWS_AS(of.run(fails), Failed);
        CHECK(of.first.writes == 0);
        CHECK(of.first.clears == 1);
        // The other part was not invalidated, so its write stays (ERR-8).
        CHECK(of.second.writes == 1);
        CHECK(of.second.present);
    }
    SUBCASE("the whole, and the call fails") {
        const auto fails = [&](auto& out) {
            invalidated.mark();
            hglrt::fn_invalidate(out);
            invalidated.lend(out, [&] {
                hglrt::publish(out, std::tuple<i64, i64>{8, 9});
                throw Failed{};
            });
        };
        CHECK_THROWS_AS(of.run(fails), Failed);
        CHECK(of.first.writes + of.second.writes == 0);
        CHECK_FALSE(of.output.valid());
    }
    SUBCASE("both parts, and the call returns") {
        const auto restores = [&](auto& out) {
            invalidated.part(out, {0});
            invalidated.part(out, {1});
            invalidated.lend(out, [&] { hglrt::publish(out, std::tuple<i64, i64>{8, 9}); });
        };
        CHECK(hglrt_test::code_raised([&] { of.run(restores); }) == hglrt::codes::write_after_invalidate);
        CHECK(of.first.writes + of.second.writes == 0);
        CHECK_FALSE(of.output.valid());
    }
}

/// The schema of an output of two scalars, by position, for the test below.
struct Halves {};

/// An output of two scalars that can be cleared alone, and fails where it is cleared whole.
struct StuckPair {
    using schema = Halves;
    Tally* first;
    Tally* second;

    [[nodiscard]] bool valid() const { return first->present || second->present; }
    [[nodiscard]] int evaluation_time() const { return 0; }
    [[nodiscard]] const StuckPair& begin_mutation(int) const { return *this; }
    void invalidate() const { throw std::logic_error("the clearing failed"); }
};

} // namespace

/// How the parts of a `Halves` are reached.
template <>
struct hglrt::detail::parts<Halves> {
    static constexpr bool by_position = true;

    template <class F>
    static void at(const StuckPair& view, i64 index, std::source_location, F act) {
        act(index, hglrt::Child<CountedLeaf>{CountedLeaf{index == 0 ? view.first : view.second}});
    }
    static void emptied(const StuckPair&) {}
};

namespace {

TEST_CASE("a part marked alone is cleared also where the whole cannot be (TIME-7, END-11, FN-15, ERR-8)") {
    struct Failed {};
    Tally first{.present = true};
    Tally second{.present = true};
    const StuckPair out{&first, &second};
    hglrt::Invalidation invalidated;
    invalidated.part(out, {0});
    invalidated.mark();
    CHECK(first.clears == 1);
    SUBCASE("the call fails") {
        const auto fails = [&] {
            CountedLeaf{&first}.set(8);
            throw Failed{};
        };
        CHECK_THROWS_AS(invalidated.lend(out, fails), Failed);
    }
    SUBCASE("the call returns") {
        CHECK_THROWS_AS(invalidated.lend(out, [&] { CountedLeaf{&first}.set(8); }), std::logic_error);
    }
    CHECK(first.clears == 2);
    CHECK_FALSE(first.present);
    CHECK(second.clears == 0);
}

// ---- A list that grows, and a window in one ---------------------------------

using Grown = hgraph::TSL<hgraph::TS<i64>>;
using GrownDelta = hglrt::list_delta<hglrt::list<i64>>;
using Prices = hgraph::TSL<hgraph::TSWDuration<i64, 2, 0>>;
using PricesDelta = hglrt::endpoint_read<Prices>::delta_type;

/// What a reader that is woken by everything saw of the list `S`.
template <class S>
struct Woken {
    hglrt::datetime at;
    bool valid;
    std::optional<typename hglrt::endpoint_read<S>::delta_type> delta;

    friend bool operator==(const Woken&, const Woken&) = default;
    /// What doctest prints of one where a check fails.
    friend std::ostream& operator<<(std::ostream& out, const Woken& woken) {
        return out << "at " << hglrt::text_of(woken.at) << (woken.valid ? ", valid, " : ", not valid, ")
                   << hglrt::text_of(woken.delta);
    }
};

template <class S>
struct WatchList {
    static constexpr auto name = "test::watch_list";
    static inline std::vector<Woken<S>> seen;

    static void eval(hgraph::In<"list", S, hgraph::InputValidity::Unchecked> list, hgraph::DateTime now) {
        // hgraph can wake a reader for a length alone, which HGL's readers pass over.
        if (!hglrt::fn_modified(list) && !hglrt::fn_valid(list)) {
            return;
        }
        seen.push_back({now, hglrt::fn_valid(list),
                        hglrt::fn_modified(list) ? std::optional{hglrt::fn_delta_value(list)} : std::nullopt});
    }
};

/// The size of the output after each evaluation, and the time of its last publication.
struct Left {
    std::size_t size;
    std::optional<hglrt::datetime> at;

    friend bool operator==(const Left&, const Left&) = default;
};
std::vector<Left> lists_left;

struct WriteGrown {
    static constexpr auto name = "test::write_grown";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Grown> out) {
        struct Failed {};
        const auto write = [&](auto& out_) {
            const auto shrink = [&](i64 by) { hglrt::publish(out_, GrownDelta{.size_modified = -by}); };
            switch (step.value()) {
            case 0:
                hglrt::publish(out_, GrownDelta{.updated = {{2, 30}}});
                hglrt::publish(out_, GrownDelta{.removed = {2}});
                CHECK(out_.size() == 3);
                CHECK_FALSE(hglrt::fn_valid(out_));
                // ERR-8: the length is given also where the evaluation fails.
                throw Failed{};
            case 1:
                hglrt::publish(out_, hglrt::list<i64>{1});
                hglrt::publish(out_, hglrt::list<i64>{10, 20});
                CHECK(hglrt::checked_whole(out_) == hglrt::list<i64>{10, 20});
                break;
            case 2:
                hglrt::publish(hglrt::out_position(out_, 3), i64{40});
                CHECK(hglrt::fn_valid(hglrt::child(out_, 3)));
                shrink(2);
                CHECK_FALSE(hglrt::fn_valid(hglrt::child(out_, 3)));
                break;
            case 3:
                shrink(1);
                hglrt::publish(hglrt::out_position(out_, 1), i64{20});
                break;
            case 4:
                shrink(1);
                hglrt::publish(out_, GrownDelta{.size_modified = 2});
                CHECK_FALSE(hglrt::fn_valid(hglrt::child(out_, 1)));
                CHECK(hglrt::fn_valid(out_));
                break;
            case 5:
                hglrt::publish(out_, GrownDelta{.updated = {{4, 1}}});
                hglrt::fn_invalidate(out_);
                CHECK(out_.size() == 0);
                break;
            default:
                // ERR-8: a delta that fails changes nothing, its length among it.
                hglrt::publish(out_, GrownDelta{.updated = {{0, 7}}});
                try {
                    hglrt::publish(out_, GrownDelta{.updated = {{5, 1}}, .size_modified = 2});
                    FAIL("expected a failed write");
                } catch (const hglrt::Failure& failure) {
                    CHECK(failure.error().code == "value.index_out_of_range");
                }
                CHECK(out_.size() == 1);
            }
        };
        try {
            hglrt::PartsEvaluation<decltype(out)>{out}.run(write);
        } catch (const Failed&) {
        }
        lists_left.push_back({out.size(), hglrt::fn_last_modified(out)});
    }
};

TEST_CASE("a list that grows is given its length and each position once (TIME-7, TYPE-16e.6, END-5, END-6)") {
    using hglrt_test::start;
    using namespace std::chrono_literals;
    WatchList<Grown>::seen.clear();
    lists_left.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        hgraph::wire<WatchList<Grown>>(
            wiring, hgraph::wire<WriteGrown>(
                        wiring, hglrt_test::replayed(wiring, hglrt::testing::Dense<i64>{0, 1, 2, 3, 4, 5, 6})));
    });
    CHECK(lists_left == std::vector<Left>{{3, std::nullopt},
                                          {2, start + 1us},
                                          {2, start + 1us},
                                          {2, start + 3us},
                                          {2, start + 4us},
                                          {0, std::nullopt},
                                          {1, start + 6us}});
    const auto& seen = WatchList<Grown>::seen;
    REQUIRE(seen.size() >= 4);
    // TYPE-16e.6: the shrink from three positions names the one it drops, which held no value.
    CHECK(seen[0] == Woken<Grown>{start + 1us, true,
                                  GrownDelta{.updated = {{0, 10}, {1, 20}}, .removed = {2}, .size_modified = 2}});
    CHECK(seen[1] == Woken<Grown>{start + 3us, true, GrownDelta{.updated = {{1, 20}}}});
    CHECK(seen[2] == Woken<Grown>{start + 4us, true, GrownDelta{.removed = {1}}});
    CHECK(seen.back() == Woken<Grown>{start + 6us, true, GrownDelta{.updated = {{0, 7}}, .size_modified = 1}});
}

/// A second arrival at a window in one cycle fails inside hgraph, so each evaluation
/// here that gives its window two or three shows that one is pushed.
struct WritePrices {
    static constexpr auto name = "test::write_prices";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Prices> out) {
        struct Failed {};
        const auto write = [&](auto& out_) {
            const i64 at = step.value();
            if (at == 2) {
                hglrt::publish(hglrt::out_position(out_, 0), i64{99});
                hglrt::publish(out_, PricesDelta{.size_modified = -1});
            }
            hglrt::publish(hglrt::out_position(out_, 0), i64{98});
            hglrt::publish(out_, PricesDelta{.updated = {{0, at}}});
            const auto held = hglrt::checked_whole(hglrt::child(out_, 0));
            CHECK(held == (at == 1 ? hglrt::list<i64>{0, 1} : hglrt::list<i64>{at}));
            if (at == 2) {
                throw Failed{};
            }
        };
        try {
            hglrt::PartsEvaluation<decltype(out)>{out}.run(write);
        } catch (const Failed&) {
        }
        after.push_back(hglrt::detail::held(out[0]));
    }
    static inline std::vector<hglrt::list<i64>> after;
};

TEST_CASE("a window in a list takes one arrival, and starts again where it was dropped (TYPE-11, TYPE-16, END-9)") {
    using hglrt_test::start;
    using namespace std::chrono_literals;
    WatchList<Prices>::seen.clear();
    WritePrices::after.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        hgraph::wire<WatchList<Prices>>(
            wiring, hgraph::wire<WritePrices>(
                        wiring, hglrt_test::replayed(wiring, hglrt::testing::Dense<i64>{0, 1, 2})));
    });
    CHECK(WritePrices::after == std::vector<hglrt::list<i64>>{{0}, {0, 1}, {2}});
    // 0 and 1 would leave at 3us and 4us, and 2 leaves at 5us.
    CHECK(WatchList<Prices>::seen ==
          std::vector<Woken<Prices>>{{start, true, PricesDelta{.updated = {{0, 0}}, .size_modified = 1}},
                                     {start + 1us, true, PricesDelta{.updated = {{0, 1}}}},
                                     {start + 2us, true, PricesDelta{.updated = {{0, 2}}}},
                                     {start + 5us, true, PricesDelta{}}});
}

using GrowingShelf = hgraph::TSL<Prices>;
using FixedShelf = hgraph::TSL<Prices, 2>;

/// A tuple of one list of two rows, each a list that grows and holds one window.
template <class Rows>
using Shelf = hgraph::UnNamedTSB<hgraph::Field<"0", Rows>>;

/// Gives row 1 a value at the steps 0 and 1, and row 0 one at the step 1. The step 2
/// takes the only window of row 0 away. Each write goes to the window itself, as that
/// of a row with a writer of its own does, so the list has no record of it.
template <class Rows>
struct WriteShelf {
    static constexpr auto name = "test::write_shelf";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Shelf<Rows>> out) {
        auto rows = out.template field<"0">();
        if (step.value() == 0) {
            if constexpr (std::is_same_v<Rows, GrowingShelf>) {
                rows.resize(2);
            }
            rows[0].resize(1);
            rows[1].resize(1);
            rows[1][0].push(i64{10});
        } else if (step.value() == 1) {
            rows[0][0].push(i64{1});
            rows[1][0].push(i64{11});
        } else {
            static_cast<void>(rows[0][0].base().begin_mutation(out.evaluation_time()).invalidate());
        }
    }
};

/// What the delta of the shelf says in the cycle in which 10 leaves row 1: none where
/// it has no update of the list, and else the rows that the list lost.
template <class Rows>
struct WatchShelf {
    static constexpr auto name = "test::watch_shelf";
    static inline std::vector<std::optional<std::set<i64>>> seen;

    static void eval(hgraph::In<"shelf", Shelf<Rows>> shelf, hgraph::DateTime now) {
        using namespace std::chrono_literals;
        if (now != hglrt_test::start + 3us) {
            return;
        }
        const auto rows = hglrt::child<0>(shelf);
        const auto& view = hglrt::detail::viewed(rows);
        CHECK(hglrt::fn_valid(rows));
        CHECK(hglrt::detail::held(view[1][0]) == hglrt::list<i64>{11});
        // What makes the case: hgraph names row 1 alone, and the library has no record.
        for (const std::size_t index : view.removed_positions()) {
            CHECK(index != 0);
        }
        for (const auto& [index, row] : view.modified_items()) {
            static_cast<void>(row);
            CHECK(index == 1);
        }
        CHECK(hglrt::detail::position_values(view.base().data_view(), now) == nullptr);

        const auto change = hglrt::fn_delta_value(shelf);
        CHECK(change.removed.empty());
        const auto& update = std::get<0>(change.updated);
        seen.push_back(update ? std::optional{update->removed} : std::nullopt);
        if (update) {
            CHECK(update->updated.empty());
        }
    }
};

TEST_CASE_TEMPLATE("a row that loses its last window beside a departure is in the delta (TIME-7, END-5, TYPE-16)",
                   Rows, GrowingShelf, FixedShelf) {
    using Steps = hglrt::testing::Dense<i64>;
    using Seen = std::vector<std::optional<std::set<i64>>>;
    const auto seen_of = [](const Steps& steps) {
        WatchShelf<Rows>::seen.clear();
        (void)hglrt::testing::run([&](hgraph::Wiring& wiring, hglrt::datetime) {
            hgraph::wire<WatchShelf<Rows>>(
                wiring, hgraph::wire<WriteShelf<Rows>>(wiring, hglrt_test::replayed(wiring, steps)));
        });
        return WatchShelf<Rows>::seen;
    };
    // The control: a departure alone is no update of the list.
    CHECK(seen_of(Steps{0, 1}) == Seen{std::nullopt});
    CHECK(seen_of(Steps{0, 1, std::nullopt, 2}) == Seen{std::set<i64>{0}});
}

} // namespace

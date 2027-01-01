// Unit tests of what one evaluation makes of several writes to a struct, a tuple, a
// fixed list or a dictionary's entry that is one (part_writes.h, `PartsEvaluation`):
// how many writes hgraph's output is given (TIME-7, END-4, END-5, ERR-8).
// The programs of `demo.cancelled_parts.hgl` say what a reader sees of them.
#include "core_nodes.h"

#include <hglrt/keyed.h>
#include <hglrt/part_writes.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <cstddef>
#include <tuple>

namespace {

using hglrt::i64;

using PairSchema = hgraph::UnNamedTSB<hgraph::Field<"0", hgraph::TS<i64>>, hgraph::Field<"1", hgraph::TS<i64>>>;
using PairDelta = hglrt::endpoint_read<PairSchema>::delta_type;

static_assert(hglrt::detail::staged_parts<PairSchema>);
static_assert(hglrt::detail::staged_parts<hglrt::null_or<PairSchema>>);
static_assert(hglrt::detail::staged_parts<hgraph::TSL<PairSchema, 2>>);
static_assert(hglrt::detail::parts_within<hgraph::TSD<i64, hgraph::TSD<i64, PairSchema>>>);
static_assert(!hglrt::detail::parts_within<hgraph::TSD<i64, hgraph::TS<i64>>>);
// #2026, A4: a growing list at any depth is written directly.
static_assert(!hglrt::detail::can_stage<hgraph::TSL<hgraph::TS<i64>>>);
static_assert(!hglrt::detail::can_stage<hgraph::TSL<hgraph::TSL<hgraph::TS<i64>>, 2>>);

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

} // namespace

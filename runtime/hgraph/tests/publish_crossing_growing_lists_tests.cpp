// What crosses in positions: a list that grows (publish_crossing.h).
#include "publish_crossing.h"

#include "../src/crossing.h"

using namespace hglrt_crossing_test;

namespace {

using NumberRow = Grown<TS<i64>>;
using NumberRows = Grown<NumberRow>;
using services::detail::Crossing;

/// What crosses of a list of `size` positions that changes at `index` alone, by `part`.
Crossing at_index(std::size_t size, std::size_t index, Crossing part) {
    Crossing crossing{.kind = Crossing::Kind::indexed};
    crossing.parts.emplace_back(index, std::move(part));
    crossing.size = size;
    return crossing;
}

/// Delivers `[number]` as the row `Row` of two, and at -1 as the other row.
template <std::size_t Row>
struct DeliverRow {
    static constexpr auto name = "test::deliver_row";

    static void eval(hgraph::In<"step", TS<i64>> step, hgraph::Out<NumberRows> out) {
        const i64 number = step.value();
        const std::size_t row = number == -1 ? 1 - Row : Row;
        const Crossing value{.kind = Crossing::Kind::value, .value = hgraph::Value{number}};
        services::detail::deliver(out.base(), at_index(2, row, at_index(1, 0, value)));
    }
};

std::vector<std::set<i64>> rows_lost;

struct LostRows {
    static constexpr auto name = "test::lost_rows";

    static void eval(hgraph::In<"rows", NumberRows, hgraph::InputValidity::Unchecked> rows) {
        if (hglrt::fn_modified(rows)) {
            const auto change = hglrt::fn_delta_value(rows);
            rows_lost.emplace_back(change.removed.begin(), change.removed.end());
        }
    }
};

/// What a reader loses, in each cycle, of rows that `steps` deliver, the row 0 first.
/// In the second cycle it moves to rows of which the row `Next` alone has a value.
template <std::size_t Next>
std::vector<std::set<i64>> lost_on_leaving(const Dense<i64>& steps) {
    rows_lost.clear();
    // Not `ran`: only a run through the library's entry keeps what a first write notes.
    (void)hglrt::testing::run([&](Wiring& wiring, hglrt::datetime) {
        const auto left = hgraph::wire<DeliverRow<0>>(wiring, replayed(wiring, steps));
        const auto next = hgraph::wire<DeliverRow<Next>>(wiring, replayed(wiring, Dense<i64>{7}));
        const auto either = hgraph::wire<Either<NumberRows>>(wiring, replayed(wiring, Dense<i64>{0, 1}), left, next);
        hgraph::wire<LostRows>(wiring, either.template as<NumberRows>());
    });
    return rows_lost;
}

} // namespace

TEST_CASE("a row whose first value crosses as the reader leaves was never held (CTRL-13.2, CTRL-13.6)") {
    using Lost = std::vector<std::set<i64>>;
    CHECK(lost_on_leaving<0>(Dense<i64>{5, -1}) == Lost{std::set<i64>{}, std::set<i64>{}});
    // The control: a held row that is delivered again in that cycle.
    CHECK(lost_on_leaving<1>(Dense<i64>{5, 6}) == Lost{std::set<i64>{}, std::set<i64>{0}});
}

TEST_CASE("a growing list's positions cross apart, and so does its size (SVC-52, SVC-53, CSVC-46)") {
    check<Grown<TS<i64>>>();
    check<Grown<Count>>();
    check<Grown<Set>>();
}

// What a trace replays of a value written whole after random deltas (TST-9,
// traces.h): the delta its writer gives leaves an endpoint holding that value,
// whatever a delta removed before, a list that kept its size included (TYPE-16h.6).
#include "arrivals_merging.h"

#include <hglrt/keyed.h>

using namespace hglrt_arrivals_test;

namespace {

/// A random whole value.
template <class T>
T whole_value(Random& random) {
    if constexpr (std::is_same_v<T, i64>) {
        return random.below(100);
    } else if constexpr (hglrt::detail::is_tuple<T>::value) {
        T made{};
        std::apply([&](auto&... part) { ((part = whole_value<std::remove_cvref_t<decltype(part)>>(random)), ...); },
                   made);
        return made;
    } else if constexpr (std::is_same_v<T, Pair>) {
        return {random.below(100), random.below(100)};
    } else if constexpr (requires(T value) { value.push_back(whole_value<typename T::value_type>(random)); }) {
        T made;
        for (i64 size = random.below(4); size > 0; --size) {
            made.push_back(whole_value<typename T::value_type>(random));
        }
        return made;
    } else {
        T made{};
        for (auto& part : made) {
            part = whole_value<typename T::value_type>(random);
        }
        return made;
    }
}

/// The value as `held` writes an endpoint that holds it.
template <class T>
std::string held_text(const T& value) {
    if constexpr (std::is_same_v<T, i64>) {
        return std::to_string(value);
    } else if constexpr (hglrt::detail::is_tuple<T>::value) {
        std::string all;
        std::apply([&](const auto&... part) { ((all += (all.empty() ? "" : " ") + held_text(part)), ...); }, value);
        return "(" + all + ")";
    } else if constexpr (std::is_same_v<T, Pair>) {
        return "(" + std::to_string(value.a) + " " + std::to_string(value.b) + ")";
    } else {
        std::string all;
        for (const auto& part : value) {
            all += (all.empty() ? "" : " ") + held_text(part);
        }
        return "[" + all + "]";
    }
}

/// What one trace's writer gives an output, a cell a cycle, and what the output
/// must hold after each cell written whole.
template <class Schema>
class Replay {
  public:
    using D = Change<Schema>;
    using T = hglrt::schema_value_t<Schema>;

    Replay() { sides<Schema> = {}; }

    void change(const D& change) {
        cells_ += "\n  " + text(change);
        give(publish_(Cell{change}));
    }
    void whole(const T& value) {
        give(publish_(Cell{hglrt::testing::Whole<T>{value}}));
        cells_ += "\ngiven whole as\n  " + text(sides<Schema>[0].given.back().front());
        ends_.push_back({sides<Schema>[0].given.size() - 1, held_text(value), std::exchange(cells_, {})});
    }
    void check() {
        run_sides<Schema>();
        const auto& held = sides<Schema>[0].held;
        REQUIRE(held.size() == sides<Schema>[0].given.size());
        std::string before = "nothing";
        for (const auto& [cycle, value, cells] : ends_) {
            CAPTURE(before);
            CAPTURE(cells);
            REQUIRE(held[cycle] == value);
            before = value;
        }
    }

  private:
    using Cell = hglrt::testing::Cell<T>;
    struct End {
        std::size_t cycle;
        std::string value;
        std::string cells;
    };

    void give(D change) {
        sides<Schema>[0].given.push_back({std::move(change)});
        sides<Schema>[1].given.emplace_back();
    }

    hglrt::testing::detail::Publisher<T> publish_{};
    std::vector<End> ends_{};
    std::string cells_{};
};

/// Up to four random deltas and then a whole value, over and over.
template <class Schema>
void replays_whole(int batches = 1500) {
    Random random{std::mt19937{20'261'225}};
    Replay<Schema> replay;
    for (int batch = 0; batch < batches; ++batch) {
        for (i64 count = random.below(5); count > 0; --count) {
            replay.change(random.make<Change<Schema>>());
        }
        replay.whole(whole_value<hglrt::schema_value_t<Schema>>(random));
    }
    replay.check();
}

template <class... C>
using Tuple = hgraph::UnNamedTSB<C...>;

using RowsD = Change<Rows>;
using Listed = Tuple<Field<"_0", Rows>, Field<"_1", Int>>;

/// Of a list in a container: the list loses its one value and keeps its size, then
/// the part that holds it is removed, which has nothing more to lose.
template <class Schema, class Holder>
void replays_after_an_ignored_removal(const hglrt::schema_value_t<Schema>& start, Holder holder,
                                      const hglrt::schema_value_t<Schema>& end) {
    Replay<Schema> replay;
    replay.whole(start);
    replay.change(holder(false));
    replay.change(holder(true));
    replay.whole(end);
    replay.check();
}

} // namespace

TEST_SUITE("replay_writer") {

TEST_CASE("TST-9, TYPE-16h: a removal of a part with no value leaves the size that a whole cell then moves") {
    const RowsD emptied{.removed = {0}};
    const auto held = [](list<i64> rows, i64 n) { return std::tuple<list<i64>, i64>(std::move(rows), n); };
    SUBCASE("a tuple's position") {
        replays_after_an_ignored_removal<Listed>(
            held(list<i64>{9}, 1),
            [&](bool removal) {
                Change<Listed> change;
                if (removal) {
                    change.removed = {0};
                } else {
                    std::get<0>(change.updated) = emptied;
                }
                return change;
            },
            held(list<i64>{}, 2));
    }
    SUBCASE("a list's position that is a list") {
        using Lists = Growing<Rows>;
        replays_after_an_ignored_removal<Lists>(
            {{9}, {1}},
            [&](bool removal) {
                return removal ? Change<Lists>{.removed = {0}} : Change<Lists>{.updated = {{0, emptied}}};
            },
            {{}, {1}});
    }
    SUBCASE("a list's position that is a tuple") {
        using Rowed = Growing<Listed>;
        replays_after_an_ignored_removal<Rowed>(
            {held(list<i64>{9}, 1), held(list<i64>{1}, 1)},
            [&](bool removal) {
                Change<Listed> lost;
                std::get<0>(lost.updated) = emptied;
                lost.removed = {1};
                return removal ? Change<Rowed>{.removed = {0}} : Change<Rowed>{.updated = {{0, lost}}};
            },
            {held(list<i64>{}, 2), held(list<i64>{1}, 1)});
    }
    SUBCASE("a fixed list's position that is a tuple") {
        using Fixed = TSL<Listed, 2>;
        replays_after_an_ignored_removal<Fixed>(
            {{held(list<i64>{9}, 1), held(list<i64>{1}, 1)}},
            [&](bool removal) {
                Change<Listed> lost;
                std::get<0>(lost.updated) = emptied;
                lost.removed = {1};
                return removal ? Change<Fixed>{.removed = {0}} : Change<Fixed>{.updated = {{0, lost}}};
            },
            {{held(list<i64>{}, 2), held(list<i64>{1}, 1)}});
    }
}

TEST_CASE("TST-9, TYPE-16h: a cell written whole replays as its value, whatever the deltas before it removed") {
    SUBCASE("a list") { replays_whole<Rows>(); }
    SUBCASE("a tuple with a list") { replays_whole<Listed>(); }
    SUBCASE("a tuple of a tuple with a list") { replays_whole<Tuple<Field<"_0", Listed>, Field<"_1", Int>>>(); }
    SUBCASE("a tuple with a fixed list of lists") {
        replays_whole<Tuple<Field<"_0", TSL<Rows, 3>>, Field<"_1", Int>>>();
    }
    SUBCASE("a tuple with a list of structs") {
        replays_whole<Tuple<Field<"_0", Growing<PairTS>>, Field<"_1", Int>>>();
    }
    SUBCASE("a fixed list of lists") { replays_whole<TSL<Rows, 3>>(); }
    SUBCASE("a list of lists") { replays_whole<Growing<Rows>>(); }
    SUBCASE("a list of tuples with a list") { replays_whole<Growing<Listed>>(); }
}

} // TEST_SUITE

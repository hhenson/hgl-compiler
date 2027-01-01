// Unit tests of the traces of windows (traces.h), alone and in a dictionary, a list, a
// tuple or a struct: the arrivals each keeps, what an empty collection written whole
// removes, and how a mismatch names a window.
#include "traces_said.h"

#include <array>
#include <string_view>
#include <optional>
#include <stdexcept>
#include <tuple>
#include <type_traits>

using namespace hglrt_traces_test;

namespace {

using hglrt::i64;
using hglrt::list;
using hglrt::list_delta;
using hglrt::testing::Dense;
using hglrt::testing::Recorded;
using hglrt::testing::Recording;
using hglrt::testing::Timed;
using hglrt::testing::Whole;

using hglrt_test::start;

using Maybe = std::optional<i64>;
using Values = list<i64>;
using ValuesDelta = hglrt::delta_t<Values>;

} // namespace

TEST_CASE("a window dictionary records arrivals independently of held samples (TST-16, CEVAL-4)") {
    using Windows = hglrt::dict<i64, Values>;
    using Change = hglrt::dict_delta<i64, Values, i64>;
    const Change arrival{{{1, 7}}, {}};
    const Recorded<Change> entries{{start, arrival}, {start + 3us, Change{}}};
    const Recording<Windows, Change> recorded{start, entries};
    CHECK(hglrt::testing::publications(recorded) == entries);
    CHECK(hglrt::testing::replay_items(recorded, start) == entries);
    CHECK(hglrt::testing::same(recorded, Timed<Windows, Change>{{{0us, arrival}, {3us, Change{}}}}));
}

TEST_CASE("a mismatch names a window position as a window, and what was held only where it was "
          "(TST-4, TYPE-11, TYPE-16)") {
    // hgl-compiler#2143: `delta<list<rolling_window<i64, 3, 2>>>(updated:
    // [0: 7], size_modified: 1)` against an empty trace. The window has not
    // reached its minimum, so the result holds no whole value; the
    // window's bounds are not held, so the mismatch leaves them out.
    using Grown = list<Values>;
    using GrownChange = hglrt::list_delta<Grown, i64>;
    const GrownChange arrival{.updated = {{0, 7}}, .size_modified = 1};
    const Recording<Grown, GrownChange> short_of_minimum{
        start, {{start, arrival}}, hglrt::testing::Held<Grown>{{start, std::nullopt}}};
    CHECK(said(short_of_minimum, Dense<Grown, GrownChange>{}) ==
          "the traces differ at 0s from the start: the eval has delta<list<rolling_window<i64, "
          "...>>>(updated: {0: 7}, size_modified: 1), and the trace written out has nothing");
    // Once it holds one, the mismatch names it, as a list of lists.
    const Recording<Grown, GrownChange> held{
        start, {{start, arrival}}, hglrt::testing::Held<Grown>{{start, Grown{Values{7}}}}};
    CHECK(said(held, Dense<Grown, GrownChange>{}) ==
          "the traces differ at 0s from the start: the eval has delta<list<rolling_window<i64, "
          "...>>>(updated: {0: 7}, size_modified: 1), holding [[7]], and the trace written "
          "out has nothing");
    // A list of lists: its updated position is a delta of the inner list.
    using Nested = hglrt::delta_t<Grown>;
    static_assert(!std::is_same_v<Nested, GrownChange>);
    const Nested inner{.updated = {{0, ValuesDelta{.updated = {{0, 7}}, .size_modified = 1}}},
                       .size_modified = 1};
    const Recording<Grown> nested{start, {{start, inner}},
                                  hglrt::testing::Held<Grown>{{start, Grown{Values{7}}}}};
    CHECK(said(nested, Dense<Grown>{}) ==
          "the traces differ at 0s from the start: the eval has delta<list<list<i64>>>(updated: {0: "
          "delta<list<i64>>(updated: {0: 7}, size_modified: 1)}, "
          "size_modified: 1), holding [[7]], and the trace written out has nothing");
    // With only a removal, the name alone tells the two apart.
    const Recording<Grown, GrownChange> window_shrunk{
        start, {{start, GrownChange{.removed = {1}, .size_modified = 1}}}};
    CHECK(said(window_shrunk, Dense<Grown, GrownChange>{}) ==
          "the traces differ at 0s from the start: the eval has delta<list<rolling_window<i64, "
          "...>>>(removed: {1,}, size_modified: 1), and the trace written out has nothing");
    const Recording<Grown> list_shrunk{start, {{start, Nested{.removed = {1}, .size_modified = 1}}}};
    CHECK(said(list_shrunk, Dense<Grown>{}) ==
          "the traces differ at 0s from the start: the eval has delta<list<list<i64>>>(removed: "
          "{1,}, size_modified: 1), and the trace written out has nothing");
    // A delta written out is named the same way.
    CHECK(said(Dense<Grown, GrownChange>{arrival}, Dense<Grown, GrownChange>{GrownChange{.removed = {0}}}) ==
          "the traces differ at 0s from the start: the left one has delta<list<rolling_window<i64, "
          "...>>>(updated: {0: 7}, size_modified: 1), and the right one has "
          "delta<list<rolling_window<i64, ...>>>(removed: {0,})");
    // A dictionary's window value, a list of them within one, and a window
    // of nullables, whose arrival is the nullable's own delta.
    using Windows = hglrt::dict<i64, Values>;
    using WindowsChange = hglrt::dict_delta<i64, Values, i64>;
    CHECK(said(Recording<Windows, WindowsChange>{start, {{start, WindowsChange{{{1, 7}}, {2}}}}},
               Timed<Windows, WindowsChange>{}) ==
          "the traces differ at 0s from the start: the eval has delta<dict<i64, rolling_window<i64, "
          "...>>>(updated: {1: 7}, removed: {2,}), and the trace written out has nothing");
    using Rows = hglrt::dict<i64, Grown>;
    using RowsChange = hglrt::dict_delta<i64, Grown, GrownChange>;
    CHECK(said(Recording<Rows, RowsChange>{start, {{start, RowsChange{{{1, arrival}}, {}}}}},
               Timed<Rows, RowsChange>{}) ==
          "the traces differ at 0s from the start: the eval has delta<dict<i64, list<rolling_window<i64, "
          "...>>>>(updated: {1: delta<list<rolling_window<i64, ...>>>(updated: {0: 7}, "
          "size_modified: 1)}), and the trace written out has nothing");
    using MaybeGrown = list<list<Maybe>>;
    using MaybeGrownChange = hglrt::list_delta<MaybeGrown, hglrt::nullable_delta<i64, i64>>;
    const MaybeGrownChange nulled{.updated = {{0, hglrt::nullable_delta<i64, i64>{}}}};
    CHECK(said(Recording<MaybeGrown, MaybeGrownChange>{start, {{start, nulled}}},
               Dense<MaybeGrown, MaybeGrownChange>{}) ==
          "the traces differ at 0s from the start: the eval has delta<list<rolling_window<i64?, "
          "...>>>(updated: {0: delta<i64?>()}), and the trace written out has nothing");
    // Two keys and nothing removed, in the order of their text; and no change.
    CHECK(said(Recording<Windows, WindowsChange>{start, {{start, WindowsChange{{{2, 8}, {1, 7}}, {}}}}},
               Timed<Windows, WindowsChange>{}) ==
          "the traces differ at 0s from the start: the eval has delta<dict<i64, rolling_window<i64, "
          "...>>>(updated: {1: 7, 2: 8}), and the trace written out has nothing");
    CHECK(said(Recording<Windows, WindowsChange>{start, {{start, WindowsChange{}}}},
               Timed<Windows, WindowsChange>{}) ==
          "the traces differ at 0s from the start: the eval has delta<dict<i64, rolling_window<i64, "
          "...>>>(), and the trace written out has nothing");
    // The value's own name keeps the held list (values.h, `member_name`).
    CHECK(hglrt::type_name<GrownChange>() == "delta<list<list<i64>>>");
}

// A struct with a window field, as the compiler writes one:
// `struct Beside { xs: list<rolling_window<i64, 3, 1>>, tag: i64 }` of
// module `demo.traces` (crates/hgl_hgraph/tests/fixtures/
// demo.struct_window_trace.hgl), its delta, and `fields` and `type_named`
// of each.
namespace demo_traces {

struct Beside {
    hglrt::list<hglrt::list<i64>> xs;
    i64 tag;

    friend bool operator==(const Beside&, const Beside&) = default;
};

namespace d_ {

/// `delta<Beside>`: each position of `xs` records its arrival.
struct Beside {
    std::optional<hglrt::list_delta<hglrt::list<hglrt::list<i64>>, i64>> xs{};
    std::optional<i64> tag{};
    hglrt::set<hglrt::str> removed_{};

    friend bool operator==(const Beside&, const Beside&) = default;
};

} // namespace d_

} // namespace demo_traces

template <>
struct hglrt::delta_of<demo_traces::Beside> {
    using type = demo_traces::d_::Beside;
};
template <>
struct hglrt::fields<demo_traces::Beside> {
    static constexpr auto members = std::tuple{&demo_traces::Beside::xs, &demo_traces::Beside::tag};
};
template <>
struct hglrt::fields<demo_traces::d_::Beside> {
    static constexpr auto members = std::tuple{&demo_traces::d_::Beside::xs, &demo_traces::d_::Beside::tag};
};
template <>
struct hglrt::type_named<demo_traces::Beside> {
    static constexpr std::string_view name = "demo.traces::Beside";
    static constexpr std::array<std::string_view, 2> fields{"xs", "tag"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::type_named<demo_traces::d_::Beside> {
    static constexpr std::string_view name = "delta<demo.traces::Beside>";
    static constexpr std::array<std::string_view, 2> fields{"xs", "tag"};
    static constexpr bool delta = true;
};

TEST_CASE("a mismatch names a struct's window field as a window, and what the struct held "
          "(TST-4, TYPE-11, TYPE-16)") {
    // r16 on hgl-compiler#2187: `echo` of demo.struct_window_trace compared
    // with `[]`, and with its second cell left out.
    using demo_traces::Beside;
    using BesideDelta = hglrt::delta_t<Beside>;
    using Rows = hglrt::list_delta<list<Values>, i64>;
    const BesideDelta arrived{.xs = Rows{.updated = {{0, 7}}, .size_modified = 1}, .tag = 1};
    const BesideDelta emptied{.xs = Rows{.removed = {0}, .size_modified = 0}, .tag = 3};
    const Recording<Beside> recorded{start,
                                     {{start, arrived}, {start + 1us, emptied}},
                                     hglrt::testing::Held<Beside>{{start, Beside{{Values{7}}, 1}},
                                                                  {start + 1us, Beside{{}, 3}}}};
    CHECK(said(recorded, Dense<Beside>{}) ==
          "the traces differ at 0s from the start: the eval has delta<demo.traces::Beside>(xs: "
          "delta<list<rolling_window<i64, ...>>>(updated: {0: 7}, size_modified: 1), tag: 1), "
          "holding demo.traces::Beside(xs: [[7]], tag: 1), and the trace written out has nothing");
    CHECK(said(recorded, Dense<Beside>{arrived}) ==
          "the traces differ at 1us from the start: the eval has delta<demo.traces::Beside>(xs: "
          "delta<list<rolling_window<i64, ...>>>(removed: {0,}, size_modified: 0), tag: 3), "
          "holding demo.traces::Beside(xs: [], tag: 3), and the trace written out has nothing");
    // A field left unchanged is left out; a delta written out is named the
    // same way.
    const BesideDelta dropped{.xs = Rows{.removed = {0}}};
    CHECK(said(Dense<Beside>{dropped}, Dense<Beside>{BesideDelta{.tag = 2}}) ==
          "the traces differ at 0s from the start: the left one has delta<demo.traces::Beside>(xs: "
          "delta<list<rolling_window<i64, ...>>>(removed: {0,})), and the right one has "
          "delta<demo.traces::Beside>(tag: 2)");
    // A delta held as a value publishes itself (TYPE-16b), and keeps its
    // name: r15 on hgl-compiler#2187.
    using B = hglrt::delta_t<list<Beside>>;
    using R = list<B>;
    static_assert(std::is_same_v<hglrt::delta_t<B>, B>);
    CHECK(said(Dense<R>{hglrt::delta_t<R>{}}, Dense<R>{}) ==
          "the traces differ at 0s from the start: the left one has "
          "delta<list<delta<list<demo.traces::Beside>>>>(), and the right one has "
          "nothing");
    // The value text itself keeps the held list.
    CHECK(hglrt::text_of(arrived) == "delta<demo.traces::Beside>(xs: delta<list<list<i64>>>(updated: {0: 7}, "
                                     "size_modified: 1), tag: 1)");
}

TEST_CASE("a list or a tuple of windows keeps each arrival through its trace (TST-5, TST-16, TYPE-11)") {
    // A window holds its samples as a list, and its delta is the arrival:
    // the held type's own delta would be a change of a list.
    using Row = std::array<Values, 2>;
    using RowChange = hglrt::list_delta<Row, i64>;
    static_assert(!std::is_same_v<RowChange, hglrt::delta_t<Row>>);
    const RowChange first{.updated = {{0, 7}}};
    const RowChange second{.updated = {{0, 8}}};
    const Recorded<RowChange> entries{{start, first}, {start + 1us, second}};
    const Recording<Row, RowChange> recorded{start, entries};
    const Dense<Row, RowChange> dense{first, second};
    const Timed<Row, RowChange> timed{{{0us, first}, {1us, second}}};
    CHECK(hglrt::testing::same(recorded, dense));
    CHECK(hglrt::testing::same(recorded, timed));
    CHECK_FALSE(hglrt::testing::same(recorded, Dense<Row, RowChange>{first}));
    // Replayed, and given to a `const fn`, each cell is the arrival written.
    CHECK(hglrt::testing::replay_items(dense, start) == entries);
    CHECK(hglrt::testing::replay_items(timed, start) == entries);
    CHECK(hglrt::testing::publications(dense) == entries);
    CHECK(hglrt::testing::publications(timed) == entries);
    using Grown = list<Values>;
    using GrownChange = hglrt::list_delta<Grown, i64>;
    const GrownChange grown{.updated = {{0, 7}}, .size_modified = 1};
    CHECK(hglrt::testing::replay_items(Dense<Grown, GrownChange>{grown}, start) ==
          Recorded<GrownChange>{{start, grown}});
    // A tuple's window position is its arrival, null where none arrived.
    using Paired = std::tuple<Values, i64>;
    using PairedChange = hglrt::tuple_delta<Paired, i64, i64>;
    static_assert(!std::is_same_v<PairedChange, hglrt::delta_t<Paired>>);
    const Timed<Paired, PairedChange> pairs{{{0us, PairedChange{{7, 1}}}, {2us, PairedChange{{8, std::nullopt}}}}};
    CHECK(hglrt::testing::replay_items(pairs, start) ==
          Recorded<PairedChange>{{start, PairedChange{{7, 1}}}, {start + 2us, PairedChange{{8, std::nullopt}}}});
    // A window given whole names no arrival: the analyser refuses its
    // samples written whole, so the generated code that gives one is at
    // fault.
    CHECK_THROWS_AS((void)hglrt::testing::replay_items(Dense<Paired, PairedChange>{Whole<Paired>{{{7}, 1}}}, start),
                    std::logic_error);
}

TEST_CASE("an empty collection of windows written whole replaces what was held (TST-5, TST-9, TIME-7)") {
    // `[]` first publishes and changes nothing; after an arrival at a new
    // position it removes the position and gives the new size.
    using Grown = list<Values>;
    using GrownChange = hglrt::list_delta<Grown, i64>;
    const GrownChange arrived{.updated = {{0, 7}}, .size_modified = 1};
    CHECK(hglrt::testing::replay_items(
              Dense<Grown, GrownChange>{Whole<Grown>{{}}, arrived, Whole<Grown>{{}}, Whole<Grown>{{}}}, start) ==
          Recorded<GrownChange>{{start, GrownChange{}},
                                {start + 1us, arrived},
                                {start + 2us, GrownChange{.removed = {0}, .size_modified = 0}},
                                {start + 3us, GrownChange{}}});
    CHECK(hglrt::testing::replay_items(Timed<Grown, GrownChange>{{{0us, arrived}, {2us, Whole<Grown>{{}}}}}, start) ==
          Recorded<GrownChange>{{start, arrived}, {start + 2us, GrownChange{.removed = {0}, .size_modified = 0}}});
    CHECK(hglrt::testing::publications(Dense<Grown, GrownChange>{arrived, Whole<Grown>{{}}}) ==
          Recorded<GrownChange>{{start, arrived}, {start + 1us, GrownChange{.removed = {0}, .size_modified = 0}}});
    // A delta's shrink is followed: a later whole `[]` removes nothing more.
    CHECK(std::get<1>(hglrt::testing::replay_items(
              Dense<Grown, GrownChange>{arrived, GrownChange{.removed = {0}, .size_modified = 0}, Whole<Grown>{{}}},
              start)[2]) == GrownChange{});
    // A fixed list of no position.
    using None = std::array<Values, 0>;
    using NoneChange = hglrt::list_delta<None, i64>;
    CHECK(hglrt::testing::replay_items(Dense<None, NoneChange>{Whole<None>{{}}}, start) ==
          Recorded<NoneChange>{{start, NoneChange{}}});
    // A tuple whose list of windows is written `[]` beside a value.
    using Beside = std::tuple<Grown, i64>;
    using BesideChange = hglrt::tuple_delta<Beside, GrownChange, i64>;
    static_assert(!std::is_same_v<BesideChange, hglrt::delta_t<Beside>>);
    CHECK(hglrt::testing::replay_items(
              Dense<Beside, BesideChange>{BesideChange{{arrived, std::nullopt}}, Whole<Beside>{Beside{Grown{}, 3}}}, start) ==
          Recorded<BesideChange>{{start, BesideChange{{arrived, std::nullopt}}},
                                 {start + 1us, BesideChange{{GrownChange{.removed = {0}, .size_modified = 0}, 3}}}});
    // A dictionary of windows written `{:}` removes each key it held.
    using Windows = hglrt::dict<i64, Values>;
    using Change = hglrt::dict_delta<i64, Values, i64>;
    const Change keyed{{{1, 7}}, {}};
    CHECK(hglrt::testing::replay_items(Dense<Windows, Change>{Whole<Windows>{{}}, keyed, Whole<Windows>{{}}}, start) ==
          Recorded<Change>{{start, Change{}}, {start + 1us, keyed}, {start + 2us, Change{{}, {1}}}});
}

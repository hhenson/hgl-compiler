// Unit tests of dense and timed traces (traces.h), including traces of
// nullables, tuples and lists of scalars:
// their cells written whole and as deltas, their comparison with an eval's
// recording, where two first differ, what one written out replays and gives
// a `const fn`, and the text of a value; and enums, core's and a program's,
// as values the test host names, prints, records and compares.
#include "traces_said.h"

#include <array>
#include <chrono>
#include <limits>
#include <optional>
#include <source_location>
#include <stdexcept>
#include <string>
#include <tuple>
#include <type_traits>

using namespace hglrt_traces_test;

namespace {

using hglrt::datetime;
using hglrt::i64;
using hglrt::list;
using hglrt::list_delta;
using hglrt::testing::Dense;
using hglrt::testing::Recorded;
using hglrt::testing::Recording;
using hglrt::testing::Timed;
using hglrt::testing::Whole;
using hglrt_test::code_raised;

using hglrt_test::start;

using Maybe = std::optional<i64>;
using Pair = std::tuple<i64, i64>;
using PairDelta = hglrt::delta_t<Pair>;
using Values = list<i64>;
using ValuesDelta = hglrt::delta_t<Values>;
using Flags = std::array<bool, 2>;
using FlagsDelta = hglrt::delta_t<Flags>;

} // namespace

// An enum of a program, `enum Side { buy, sell }` of module `demo.trade`, as
// the compiler writes it: the enumeration, and the names of it and of each
// member, which `hgl_enum` gives (values.h, `EnumNames`).
namespace demo_trade {

enum class Side { buy, sell };

constexpr hglrt::EnumNames<Side, 2> hgl_enum(Side) noexcept {
    return {"demo.trade::Side", {{Side::buy, "buy"}, {Side::sell, "sell"}}};
}

} // namespace demo_trade

TEST_CASE("a dense trace's cells are publications a smallest step apart (TST-4, TST-6)") {
    const Recording<i64> recorded{start, {{start, 7}, {start + 2us, 9}}};
    CHECK(hglrt::testing::same(recorded, Dense<i64>{7, std::nullopt, 9}));
    // "Trailing placeholders have no effect".
    CHECK(hglrt::testing::same(recorded, Dense<i64>{7, std::nullopt, 9, std::nullopt}));
    CHECK_FALSE(hglrt::testing::same(recorded, Dense<i64>{7, 9}));
    CHECK_FALSE(hglrt::testing::same(recorded, Dense<i64>{7, std::nullopt, 8}));
    CHECK_FALSE(hglrt::testing::same(recorded, Dense<i64>{7}));
    CHECK(hglrt::testing::same(Recording<i64>{start, {}}, Dense<i64>{}));
    CHECK(hglrt::testing::same(Recording<i64>{start, {}}, Dense<i64>{std::nullopt}));
    // Equal by the language's equality: a NaN is equal to nothing.
    const hglrt::f64 not_a_number = std::numeric_limits<hglrt::f64>::quiet_NaN();
    CHECK_FALSE(hglrt::testing::same(Recording<hglrt::f64>{start, {{start, not_a_number}}},
                                     Dense<hglrt::f64>{not_a_number}));
    // A published null is a cell, `_` is none.
    using Maybe = std::optional<i64>;
    const Recording<Maybe> nulls{start, {{start, hglrt::delta_t<Maybe>{}}, {start + 1us, 3}}};
    CHECK(hglrt::testing::same(nulls, Dense<Maybe>{Maybe{}, Maybe{3}}));
    CHECK_FALSE(hglrt::testing::same(nulls, Dense<Maybe>{std::nullopt, Maybe{3}}));
}

TEST_CASE("a timed trace's keys are durations from the start or instants (TST-7)") {
    const Recording<i64> recorded{start, {{start, 7}, {start + 2s, 9}}};
    CHECK(hglrt::testing::same(recorded, Timed<i64>{{{0s, 7}, {2s, 9}}}));
    CHECK(hglrt::testing::same(recorded, Timed<i64>{{{start, 7}, {start + 2s, 9}}}));
    CHECK(hglrt::testing::same(Timed<i64>{{{0s, 7}, {2s, 9}}}, recorded));
    CHECK_FALSE(hglrt::testing::same(recorded, Timed<i64>{{{0s, 7}, {3s, 9}}}));
    CHECK(hglrt::testing::same(Timed<i64>{{{0us, 7}, {2us, 9}}}, Dense<i64>{7, std::nullopt, 9}));
    // TST-7: keys strictly increase; one known only as the program runs
    // fails with no code.
    CHECK(code_raised([&] { (void)hglrt::testing::same(recorded, Timed<i64>{{{2s, 7}, {2s, 9}}}); }) ==
          "(no code)");
}

TEST_CASE("a trace replayed to an input is its publications' instants (CEVAL-2)") {
    CHECK(hglrt::testing::replay_items(Dense<i64>{7, std::nullopt, 7}, start) ==
          Recorded<i64>{{start, 7}, {start + 2us, 7}});
    CHECK(hglrt::testing::replay_items(Dense<i64>{std::nullopt, std::nullopt}, start).empty());
    CHECK(hglrt::testing::replay_items(Timed<i64>{{{0s, 1}, {start + 1s, 2}}}, start) ==
          Recorded<i64>{{start, 1}, {start + 1s, 2}});
    // TST-7, ERR-19: fail construction at the resolved start.
    CHECK(code_raised([&] { (void)hglrt::testing::replay_items(Timed<i64>{{{start - 1us, 1}}}, start); }) ==
          "trace.before_start");
}

TEST_CASE("a delta is T for a scalar, and a value of its own for a nullable and a list (TYPE-16)") {
    using MaybeDelta = hglrt::nullable_delta<i64>;
    static_assert(std::is_same_v<hglrt::delta_t<i64>, i64>);
    static_assert(std::is_same_v<hglrt::delta_t<Maybe>, MaybeDelta>);
    static_assert(std::is_same_v<hglrt::delta_t<MaybeDelta>, MaybeDelta>);
    static_assert(std::is_same_v<PairDelta::updated_type, std::tuple<Maybe, Maybe>>);
    static_assert(
        std::is_same_v<hglrt::delta_t<std::tuple<Maybe, i64>>::updated_type, std::tuple<std::optional<MaybeDelta>, Maybe>>);
    static_assert(std::is_same_v<ValuesDelta, list_delta<Values>>);
    static_assert(!std::is_same_v<FlagsDelta, hglrt::delta_t<list<bool>>>);
    static_assert(hglrt::testing::publishes_whole<Maybe>);
    static_assert(!hglrt::testing::publishes_whole<Pair>);
    CHECK(hglrt::type_name<ValuesDelta>() == "delta<list<i64>>");
    CHECK(hglrt::type_name<FlagsDelta>() == "delta<list<bool, 2>>");
    CHECK(hglrt::type_name<PairDelta>() == "delta<tuple<i64, i64>>");
    // Two list deltas are equal where they name the same changes, and hash
    // alike then.
    const ValuesDelta one{.updated = {{0, 1}, {1, 2}}, .removed = {3}, .size_modified = 2};
    const ValuesDelta again{.updated = {{1, 2}, {0, 1}}, .removed = {3}, .size_modified = 2};
    CHECK(one == again);
    CHECK(hglrt::hash_of(one) == hglrt::hash_of(again));
    CHECK_FALSE(one == ValuesDelta{.updated = {{0, 1}, {1, 2}}, .removed = {3}});
    // NUM-5 holds inside a value: a delta that holds a NaN is not equal to
    // itself.
    const list_delta<list<double>> odd{.updated = {{0, std::numeric_limits<double>::quiet_NaN()}}};
    CHECK_FALSE(hglrt::eq__T_T(odd, odd));
}

TEST_CASE("a trace of a nullable has published nulls apart from no publication (TST-5, TST-16)") {
    // core's case a_null_publication_has_a_tuple_in_the_recording:
    // `[_, null, 7, _, null]`.
    // Each publication's delta, a published null's among them.
    using MaybeDelta = hglrt::nullable_delta<i64>;
    const Recording<Maybe> recorded{
        start, {{start + 1us, MaybeDelta{}}, {start + 2us, 7}, {start + 4us, MaybeDelta{}}}};
    const Dense<Maybe> written{std::nullopt, Maybe{}, Maybe{7}, std::nullopt, Maybe{}};
    CHECK(hglrt::testing::same(recorded, written));
    CHECK(hglrt::testing::same(written, Timed<Maybe>{{{1us, Maybe{}}, {2us, 7}, {4us, Maybe{}}}}));
    CHECK_FALSE(hglrt::testing::same(recorded, Dense<Maybe>{std::nullopt, std::nullopt, Maybe{7}}));
    CHECK(said(recorded, Dense<Maybe>{std::nullopt, Maybe{}, Maybe{7}, std::nullopt, Maybe{8}}) ==
          "the traces differ at 4us from the start: the eval has null, and the trace written out has 8");
    // What a `const fn` is given, and a replay: a tuple for each publication.
    CHECK(hglrt::testing::publications(recorded) == recorded.entries);
    CHECK(hglrt::testing::replay_items(written, start) == recorded.entries);
    CHECK(hglrt::testing::publications(written) == recorded.entries);
}

TEST_CASE("EXPR-8: value and trace text keep the singleton tuple comma") {
    using Single = std::tuple<i64>;
    using Delta = hglrt::delta_t<Single>;
    const Single value{7};
    const Delta delta{{i64{7}}};
    CHECK(hglrt::text_of(value) == "(7,)");
    CHECK(hglrt::text_of(delta) == "delta<tuple<i64>>(updated: (7,))");
    // A window position uses the trace's own tuple formatter.
    using WindowTuple = std::tuple<Values>;
    using WindowDelta = hglrt::tuple_delta<WindowTuple, i64>;
    CHECK(hglrt::testing::detail::arrival_text<WindowTuple, WindowDelta>(WindowDelta{{i64{7}}}) ==
          "delta<tuple<rolling_window<i64, ...>>>(updated: (7,))");
}

TEST_CASE("a tuple's cells are its delta or a whole value (TST-5, TYPE-16)") {
    // core's set_one_part: position 0 on the second cycle, 1 on the fourth.
    const Recording<Pair> recorded{
        start,
        {{start + 1us, PairDelta{{3, std::nullopt}}}, {start + 3us, PairDelta{{std::nullopt, 8}}}},
        hglrt::testing::Held<Pair>{{start + 1us, std::nullopt}, {start + 3us, Pair{3, 8}}}};
    // Deltas are compared with the deltas published.
    CHECK(hglrt::testing::same(recorded, Dense<Pair>{std::nullopt, PairDelta{{3, std::nullopt}}, std::nullopt,
                                                     PairDelta{{std::nullopt, 8}}}));
    // A whole value with the value the result held: none at the second
    // cycle, where a part was not valid, and (3, 8) at the fourth.
    CHECK(hglrt::testing::same(
        recorded, Dense<Pair>{std::nullopt, PairDelta{{3, std::nullopt}}, std::nullopt, Whole<Pair>{{3, 8}}}));
    CHECK_FALSE(hglrt::testing::same(
        recorded, Dense<Pair>{std::nullopt, Whole<Pair>{{3, 0}}, std::nullopt, Whole<Pair>{{3, 8}}}));
    CHECK(said(recorded,
               Dense<Pair>{std::nullopt, PairDelta{{3, std::nullopt}}, std::nullopt, Whole<Pair>{{3, 9}}}) ==
          "the traces differ at 3us from the start: the eval has delta<tuple<i64, i64>>(updated: (null, 8)), "
          "holding (3, 8), and the trace written out has (3, 9)");
    // A whole cell meets a recording that kept no value its result held: the
    // generated entry lacks what it needs, which is no HGL failure.
    const Recording<Pair> bare{start, recorded.entries};
    CHECK_THROWS_AS((void)hglrt::testing::same(bare, Dense<Pair>{std::nullopt, Whole<Pair>{{3, 0}}}),
                    std::logic_error);
    // Two cells written out are the same where both are whole or both
    // deltas, and equal.
    CHECK(hglrt::testing::same(Dense<Pair>{Whole<Pair>{{1, 2}}}, Timed<Pair>{{{0us, Whole<Pair>{{1, 2}}}}}));
    CHECK_FALSE(hglrt::testing::same(Dense<Pair>{Whole<Pair>{{1, 2}}}, Dense<Pair>{PairDelta{{1, 2}}}));
    // A whole cell replays as each of its positions.
    CHECK(hglrt::testing::replay_items(Dense<Pair>{Whole<Pair>{{1, 2}}, PairDelta{{std::nullopt, 3}}}, start) ==
          Recorded<PairDelta>{{start, PairDelta{{1, 2}}}, {start + 1us, PairDelta{{std::nullopt, 3}}}});
    // A nullable position written null in a whole value publishes a null.
    using Mixed = std::tuple<Maybe, i64>;
    CHECK(std::get<1>(hglrt::testing::replay_items(Dense<Mixed>{Whole<Mixed>{{Maybe{}, 4}}}, start)[0]) ==
          hglrt::delta_t<Mixed>{{hglrt::delta_t<Maybe>{}, 4}});
}

TEST_CASE("a list's cells are its delta or a whole value, which replaces what it held (TST-5, TST-9)") {
    const ValuesDelta grown{.updated = {{0, 1}, {1, 2}}, .size_modified = 2};
    const ValuesDelta changed{.updated = {{1, 5}}};
    const ValuesDelta shrunk{.removed = {1}, .size_modified = 1};
    const Recording<Values> recorded{start,
                                     {{start, grown}, {start + 1us, changed}, {start + 2us, shrunk}},
                                     hglrt::testing::Held<Values>{{start, Values{1, 2}},
                                                                  {start + 1us, Values{1, 5}},
                                                                  {start + 2us, Values{1}}}};
    CHECK(hglrt::testing::same(recorded,
                               Dense<Values>{Whole<Values>{{1, 2}}, changed, Whole<Values>{Values{1}}}));
    CHECK(hglrt::testing::same(recorded, Dense<Values>{grown, Whole<Values>{{1, 5}}, shrunk}));
    CHECK(said(recorded, Dense<Values>{grown, changed, Whole<Values>{{1, 2}}}) ==
          "the traces differ at 2us from the start: the eval has delta<list<i64>>(removed: {1,}, "
          "size_modified: 1), holding [1], and the trace written out has [1, 2]");
    // TST-4, TST-16, TYPE-16: a delta result publishes itself.
    const Recording<ValuesDelta> changes{start, recorded.entries};
    CHECK(hglrt::testing::same(recorded, changes));
    CHECK(hglrt::testing::same(changes, recorded));
    // TST-4, TST-16: a different origin can give the same recorded instants.
    const Recording<ValuesDelta> earlier{start - 1us, recorded.entries};
    CHECK(hglrt::testing::same(earlier, recorded));
    CHECK(hglrt::testing::same(recorded, earlier));
    const Recording<ValuesDelta> different{
        start, {{start, grown}, {start + 1us, grown}, {start + 2us, shrunk}}};
    CHECK_FALSE(hglrt::testing::same(recorded, different));
    // CTRL-10, TST-4: a choice retains the selected recording's data
    // and the harness reports its first mismatch.
    using Choice = hglrt::testing::TraceChoice<Recording<Values>, Recording<ValuesDelta>>;
    CHECK(hglrt::testing::same(Choice{recorded}, Choice{changes}));
    CHECK(hglrt::testing::same(Choice{changes}, Dense<ValuesDelta>{grown, changed, shrunk}));
    CHECK(hglrt::testing::same(Choice{recorded}, Dense<ValuesDelta>{grown, changed, shrunk}));
    CHECK(said(Choice{different}, recorded) == said(different, recorded));
    CHECK(said(Choice{different}, recorded).starts_with("the traces differ at 1us from the start:"));
    // Replayed, a whole list sets each position, removes the tail the input
    // held past it, and gives the new size where it moves; a delta's size
    // is followed too.
    const Recorded<ValuesDelta> items = hglrt::testing::replay_items(
        Dense<Values>{Whole<Values>{{1, 2, 3}}, Whole<Values>{{4}}, ValuesDelta{.updated = {{2, 9}}},
                      Whole<Values>{{}}, Whole<Values>{{}}},
        start);
    REQUIRE(items.size() == 5);
    CHECK(std::get<1>(items[0]) == ValuesDelta{.updated = {{0, 1}, {1, 2}, {2, 3}}, .size_modified = 3});
    CHECK(std::get<1>(items[1]) == ValuesDelta{.updated = {{0, 4}}, .removed = {1, 2}, .size_modified = 1});
    CHECK(std::get<1>(items[2]) == ValuesDelta{.updated = {{2, 9}}});
    CHECK(std::get<1>(items[3]) == ValuesDelta{.removed = {0, 1, 2}, .size_modified = 0});
    CHECK(std::get<1>(items[4]) == ValuesDelta{});
    // A negative size taken from the size, never below none.
    CHECK(hglrt::detail::list_size_after(3, ValuesDelta{.size_modified = -1}) == 2);
    CHECK(hglrt::detail::list_size_after(3, ValuesDelta{.size_modified = -5}) == 0);
    CHECK(hglrt::detail::list_size_after(2, ValuesDelta{.updated = {{4, 1}}}) == 5);
    CHECK(hglrt::detail::list_size_after(2, ValuesDelta{.updated = {{-1, 1}}}) == 2);
    CHECK(hglrt::detail::list_size_after(
              2, ValuesDelta{.size_modified = std::numeric_limits<i64>::min()}) == 0);
}

TEST_CASE("a fixed list's whole cells name each position (TST-5, TYPE-16)") {
    // core's a_window_is_valid_before_its_minimum_and_all_valid_at_it:
    // `[[false, false], [true, false], [true, false], [true, true]]`.
    const auto both = [](bool first, bool second) {
        return FlagsDelta{.updated = {{0, first}, {1, second}}};
    };
    const Recording<Flags> recorded{start,
                                    {{start, both(false, false)},
                                     {start + 1us, both(true, false)},
                                     {start + 2us, both(true, false)},
                                     {start + 3us, both(true, true)}},
                                    hglrt::testing::Held<Flags>{{start, Flags{false, false}},
                                                                {start + 1us, Flags{true, false}},
                                                                {start + 2us, Flags{true, false}},
                                                                {start + 3us, Flags{true, true}}}};
    const Dense<Flags> written{Whole<Flags>{{false, false}}, Whole<Flags>{{true, false}},
                               Whole<Flags>{{true, false}}, Whole<Flags>{{true, true}}};
    CHECK(hglrt::testing::same(recorded, written));
    CHECK(hglrt::testing::replay_items(written, start) == recorded.entries);
    CHECK(said(recorded, Dense<Flags>{Whole<Flags>{{false, false}}}) ==
          "the traces differ at 1us from the start: the eval has delta<list<bool, 2>>(updated: {0: true, 1: "
          "false}), holding [true, false], and the trace written out has nothing");
}

TEST_CASE("where two traces first differ, and what each has there (TST-4)") {
    const Recording<i64> recorded{start, {{start, 7}, {start + 2us, 9}}};
    CHECK(said(recorded, Dense<i64>{7, std::nullopt, 9}) == "(the same)");
    CHECK(said(recorded, Dense<i64>{7, std::nullopt, 8}) ==
          "the traces differ at 2us from the start: the eval has 9, and the trace written out has 8");
    CHECK(said(recorded, Dense<i64>{7, 9}) ==
          "the traces differ at 1us from the start: the eval has nothing, and the trace written out has 9");
    CHECK(said(recorded, Dense<i64>{7}) ==
          "the traces differ at 2us from the start: the eval has 9, and the trace written out has nothing");
    CHECK(said(Dense<i64>{7}, Dense<i64>{8}) ==
          "the traces differ at 0s from the start: the left one has 7, and the right one has 8");
    CHECK(said(Timed<i64>{{{start + 1s, 1}}}, Timed<i64>{{{start + 2s, 1}}}) ==
          "the traces differ at @1970-01-01T00:00:01.000001Z: the left one has 1, and the right one has "
          "nothing");
    // As an assertion.
    CHECK_NOTHROW(hglrt::testing::expect_same(recorded, Dense<i64>{7, std::nullopt, 9}));
    try {
        hglrt::testing::expect_same(recorded, Dense<i64>{7, std::nullopt, 8});
        FAIL("the assertion passed");
    } catch (const hglrt::testing::AssertionFailed& failure) {
        CHECK(std::string{failure.what()} ==
              "the traces differ at 2us from the start: the eval has 9, and the trace written out has 8");
    }
    CHECK_NOTHROW(hglrt::testing::expect_different(recorded, Dense<i64>{7}));
    CHECK_THROWS_WITH_AS(hglrt::testing::expect_different(recorded, Dense<i64>{7, std::nullopt, 9}),
                         "the two traces are the same", hglrt::testing::AssertionFailed);
}

TEST_CASE("a tolerance holds each pair of numbers, at any depth (TST-4, NUM-4, NUM-5)") {
    using hglrt::f64;
    using hglrt::testing::difference;
    using hglrt::testing::same;
    using hglrt::testing::tolerance;
    const Recording<f64> recorded{start, {{start, 1.0}, {start + 2us, 200.0}}};
    CHECK(same(recorded, Dense<f64>{1.25, std::nullopt, 200.25}, tolerance(0.25, 0.0)));
    CHECK(same(recorded, Timed<f64>{{{0s, 1.25}, {2us, 200.25}}}, tolerance(0.25, 0.0)));
    CHECK_FALSE(same(recorded, Dense<f64>{1.25, std::nullopt, 201.0}, tolerance(0.25, 0.0)));
    CHECK(same(recorded, Dense<f64>{1.0, std::nullopt, 220.0}, tolerance(0.0, 0.1)));
    // Times, presence and lengths are exact.
    CHECK_FALSE(same(recorded, Dense<f64>{1.0, 200.0}, tolerance(1e9, 0.0)));
    CHECK_FALSE(same(recorded, Dense<f64>{1.0}, tolerance(1e9, 0.0)));
    // An i64 is a number too.
    CHECK(same(Recording<i64>{start, {{start, 7}}}, Dense<i64>{8}, tolerance(1.0, 0.0)));
    const f64 not_a_number = std::numeric_limits<f64>::quiet_NaN();
    CHECK_FALSE(same(Recording<f64>{start, {{start, not_a_number}}}, Dense<f64>{not_a_number},
                     tolerance(1.0, 1.0)));

    // The two numbers, in the order of the operands, and the tolerance.
    CHECK(difference(recorded, Dense<f64>{1.5}, tolerance(0.25, 0.0)).value_or("") ==
          "the traces differ at 0s from the start: the eval has 1.0, and the trace written out has 1.5: "
          "1.0 and 1.5 are not within abs: 0.25, rel: 0.0");
    CHECK(difference(Dense<f64>{1.5}, recorded, tolerance(0.25, 0.0)).value_or("") ==
          "the traces differ at 0s from the start: the trace written out has 1.5, and the eval has 1.0: "
          "1.5 and 1.0 are not within abs: 0.25, rel: 0.0");

    // A delta's positions and its size are exact, its values are not.
    const Recording<Values> lists{start, {{start, ValuesDelta{.updated = {{0, 5}}, .size_modified = 1}}}};
    CHECK(same(lists, Dense<Values>{ValuesDelta{.updated = {{0, 6}}, .size_modified = 1}}, tolerance(1.0, 0.0)));
    CHECK_FALSE(
        same(lists, Dense<Values>{ValuesDelta{.updated = {{0, 5}}, .size_modified = 2}}, tolerance(1.0, 0.0)));
    CHECK_FALSE(
        same(lists, Dense<Values>{ValuesDelta{.updated = {{1, 5}}, .size_modified = 1}}, tolerance(1.0, 0.0)));

    // So are keys and members. The entry of the first key is named.
    using Book = hglrt::dict<i64, f64>;
    using BookDelta = hglrt::delta_t<Book>;
    const Recording<Book> books{start, {{start, BookDelta{.updated = {{1, 1.0}, {2, 2.0}}, .removed = {3}}}}};
    CHECK(same(books, Dense<Book>{BookDelta{.updated = {{2, 2.5}, {1, 1.5}}, .removed = {3}}},
               tolerance(0.5, 0.0)));
    CHECK_FALSE(same(books, Dense<Book>{BookDelta{.updated = {{1, 1.0}, {3, 2.0}}, .removed = {3}}},
                     tolerance(5.0, 0.0)));
    CHECK_FALSE(same(books, Dense<Book>{BookDelta{.updated = {{1, 1.0}, {2, 2.0}}, .removed = {4}}},
                     tolerance(5.0, 0.0)));
    CHECK(difference(books, Dense<Book>{BookDelta{.updated = {{1, 9.0}, {2, 8.0}}, .removed = {3}}},
                     tolerance(0.5, 0.0))
              .value_or("")
              .ends_with(": 1.0 and 9.0 are not within abs: 0.5, rel: 0.0"));

    // In a box as well, of one type (TYPE-8).
    using hglrt::any;
    hglrt::detail::Tolerance half{0.5, 0.0, std::source_location::current()};
    CHECK(hglrt::detail::close_to(any{1.0}, any{1.5}, half));
    CHECK_FALSE(hglrt::detail::close_to(any{1.0}, any{i64{1}}, half));
    CHECK(half.said().empty());
    CHECK_FALSE(hglrt::detail::close_to(any{1.0}, any{2.0}, half));
    CHECK(half.said() == ": 1.0 and 2.0 are not within abs: 0.5, rel: 0.0");
}

TEST_CASE("a bad tolerance fails for empty traces too (TST-4, NUM-4)") {
    using hglrt::f64;
    const Recording<f64> none{start, {}};
    const auto compared = [&](f64 abs, f64 rel) {
        return code_raised([&] {
            hglrt::testing::expect_same(none, Dense<f64>{}, hglrt::testing::tolerance(abs, rel));
        });
    };
    CHECK(compared(-1.0, 0.0) == "numeric.invalid_tolerance");
    CHECK(compared(0.0, std::numeric_limits<f64>::infinity()) == "numeric.invalid_tolerance");
    CHECK(code_raised([&] {
              hglrt::testing::expect_different(
                  none, none, hglrt::testing::tolerance(std::numeric_limits<f64>::quiet_NaN(), 0.0));
          }) == "numeric.invalid_tolerance");
    CHECK_NOTHROW(hglrt::testing::expect_same(none, Dense<f64>{}, hglrt::testing::tolerance(0.0, 0.0)));
}

TEST_CASE("a mismatch of a nullable composite names a null it held (TST-4, TYPE-16)") {
    // A held null is a whole value of a `list<i64>?`, told from none held.
    using MaybeValues = std::optional<Values>;
    using MaybeValuesDelta = hglrt::delta_t<MaybeValues>;
    static_assert(!hglrt::testing::publishes_whole<MaybeValues>);
    const Recorded<MaybeValuesDelta> nulled{{start, MaybeValuesDelta{}}};
    const Recording<MaybeValues> held_null{start, nulled,
                                           hglrt::testing::Held<MaybeValues>{{start, MaybeValues{}}}};
    CHECK(said(held_null, Dense<MaybeValues>{}) ==
          "the traces differ at 0s from the start: the eval has delta<list<i64>?>(), holding null, and the "
          "trace written out has nothing");
    const Recording<MaybeValues> held_none{start, nulled,
                                           hglrt::testing::Held<MaybeValues>{{start, std::nullopt}}};
    CHECK(said(held_none, Dense<MaybeValues>{}) ==
          "the traces differ at 0s from the start: the eval has delta<list<i64>?>(), and the trace written "
          "out has nothing");
}

TEST_CASE("what a `const fn` is given for a trace written out (TST-16)") {
    // A dense position and a duration key are after the earliest start, and
    // an instant is itself.
    CHECK(hglrt::testing::publications(Dense<i64>{7, std::nullopt, 9}) ==
          Recorded<i64>{{start, 7}, {start + 2us, 9}});
    const datetime opening = std::chrono::sys_days{std::chrono::year{2026} / 1 / 5} + 9h + 30min;
    CHECK(hglrt::testing::publications(Timed<i64>{{{opening, 1}, {opening + 1us, 2}}}) ==
          Recorded<i64>{{opening, 1}, {opening + 1us, 2}});
    CHECK(hglrt::testing::publications(Timed<i64>{{{0s, 1}, {1s, 2}}}) ==
          Recorded<i64>{{start, 1}, {start + 1s, 2}});
    // A whole cell is the delta it publishes.
    CHECK(hglrt::testing::publications(Dense<Values>{Whole<Values>{{4}}}) ==
          Recorded<ValuesDelta>{{start, ValuesDelta{.updated = {{0, 4}}, .size_modified = 1}}});
}

TEST_CASE("the text of a value, as the language writes it") {
    using hglrt::testing::text_of;
    using namespace std::chrono;
    CHECK(text_of(i64{-3}) == "-3");
    CHECK(text_of(0.1 + 0.2) == "0.30000000000000004");
    CHECK(text_of(1e21) == "1e21");
    CHECK(text_of(true) == "true");
    CHECK(text_of(hglrt::str{"a \"b\"\\\n\x01é"}) == "\"a \\\"b\\\"\\\\\\n\\u{1}é\"");
    CHECK(text_of(hglrt::bytes{"h\xff"}) == "bytes(104, 255)");
    CHECK(text_of(Maybe{}) == "null");
    CHECK(text_of(Maybe{7}) == "7");
    CHECK(text_of(Pair{1, 2}) == "(1, 2)");
    CHECK(text_of(Values{1, 2}) == "[1, 2]");
    CHECK(text_of(Values{}) == "[]");
    CHECK(text_of(Flags{true, false}) == "[true, false]");
    CHECK(text_of(ValuesDelta{.updated = {{0, 4}}, .removed = {1}, .size_modified = 1}) ==
          "delta<list<i64>>(updated: {0: 4}, removed: {1,}, size_modified: 1)");
    CHECK(text_of(ValuesDelta{}) == "delta<list<i64>>()");
    // Positions are in the order of their numbers, and not of their texts.
    CHECK(text_of(ValuesDelta{.updated = {{10, 1}, {2, 3}}, .removed = {11, 3}}) ==
          "delta<list<i64>>(updated: {2: 3, 10: 1}, removed: {3, 11})");
    CHECK(text_of(PairDelta{{std::nullopt, 8}, {0}}) ==
          "delta<tuple<i64, i64>>(updated: (null, 8), removed: {0,})");
    CHECK(text_of(hglrt::CmpResult::greater) == "CmpResult.greater");
    CHECK(text_of(hglrt::date{year{2026} / 9 / 3}) == "@2026-09-03");
    CHECK(text_of(hgraph::time_of_day(9, 30)) == "@09:30");
    CHECK(text_of(hgraph::time_of_day(9, 30, 5, 250'000)) == "@09:30:05.25");
    CHECK(text_of(datetime{sys_days{year{2026} / 9 / 3} + 9h + 30min}) == "@2026-09-03T09:30Z");
    CHECK(text_of(datetime{sys_days{year{1969} / 12 / 31} + 23h + 59min + 59s + 1us}) ==
          "@1969-12-31T23:59:59.000001Z");
    CHECK(text_of(hglrt::civil_datetime{year{2026} / 9 / 3, 9, 30}) == "@2026-09-03T09:30");
    CHECK(text_of(hglrt::duration{0}) == "0s");
    CHECK(text_of(hglrt::duration{-5min}) == "-5m");
    CHECK(text_of(hglrt::duration{48h}) == "2d");
    CHECK(text_of(hglrt::duration{7us}) == "7us");
    // FMT-5 writes every unit a duration needs, with one leading sign.
    CHECK(text_of(hglrt::duration{90s}) == "1m30s");
    CHECK(text_of(hglrt::duration{1500ms}) == "1s500ms");
    CHECK(text_of(hglrt::duration{90min}) == "1h30m");
    CHECK(text_of(hglrt::duration{-(90min + 5s)}) == "-1h30m5s");
    CHECK(text_of(hglrt::duration{-1500ms}) == "-1s500ms");
    CHECK(text_of(hglrt::duration{1ms + 2us}) == "1ms2us");
    CHECK(text_of(hglrt::duration{26h + 3s}) == "1d2h3s");
    const auto zones = hgraph::make_time_zone_provider();
    const hglrt::zoned_datetime london =
        hgraph::at_zone(sys_days{year{2026} / 9 / 3} + 8h + 30min, hgraph::ZoneId{"Europe/London"}, *zones);
    CHECK(text_of(london).starts_with("@2026-09-03T09:30"));
    CHECK(text_of(london).ends_with("[Europe/London]"));
}

TEST_CASE("an enum's value is its member, named as the language writes it (TYPE-7, TST-4, TST-5)") {
    using demo_trade::Side;
    using hglrt::CmpResult;
    using hglrt::testing::text_of;
    // TYPE-7: "`Type.member` names one".
    CHECK(text_of(CmpResult::less) == "CmpResult.less");
    CHECK(text_of(CmpResult::unordered) == "CmpResult.unordered");
    CHECK(text_of(hglrt::ZeroPolicy::nan) == "ZeroPolicy.nan");
    CHECK(text_of(hglrt::Rounding::half_even) == "Rounding.half_even");
    CHECK(text_of(hglrt::ByteOrder::little) == "ByteOrder.little");
    CHECK(text_of(hglrt::ClosedEnds::neither) == "ClosedEnds.neither");
    CHECK(text_of(hglrt::InvalidPolicy::fail) == "InvalidPolicy.fail");
    CHECK(text_of(hglrt::LogLevel::warning) == "LogLevel.warning");
    CHECK(text_of(Side::sell) == "Side.sell");
    CHECK(text_of(list<Side>{Side::buy, Side::sell}) == "[Side.buy, Side.sell]");
    CHECK(text_of(std::optional<CmpResult>{}) == "null");
    // Its HGL name is qualified with its module's path, and a list of it is
    // registered with hgraph under its own.
    CHECK(hglrt::type_name<CmpResult>() == "core::CmpResult");
    CHECK(hglrt::type_name<list<Side>>() == "list<demo.trade::Side>");
    CHECK(hglrt::type_name<Recorded<CmpResult>>() == "list<tuple<datetime, core::CmpResult>>");
    CHECK(hgraph::scalar_descriptor<list<hglrt::ZeroPolicy>>::value_meta() != nullptr);
    CHECK(hgraph::scalar_descriptor<list<hglrt::Rounding>>::value_meta() != nullptr);
    CHECK(hgraph::scalar_descriptor<list<hglrt::ByteOrder>>::value_meta() != nullptr);
    CHECK(hgraph::scalar_descriptor<list<hglrt::ClosedEnds>>::value_meta() != nullptr);
    CHECK(hgraph::scalar_descriptor<Recorded<hglrt::InvalidPolicy>>::value_meta() != nullptr);
    CHECK(hgraph::scalar_descriptor<list<hglrt::LogLevel>>::value_meta() != nullptr);
    CHECK(hgraph::scalar_descriptor<Recorded<Side>>::value_meta() != nullptr);
    // A trace of one says where it differs by its members' names.
    CHECK(said(Dense<CmpResult>{CmpResult::less}, Dense<CmpResult>{CmpResult::greater}) ==
          "the traces differ at 0s from the start: the left one has CmpResult.less, and the right one has "
          "CmpResult.greater");
}

TEST_CASE("an eval whose result is an enum records it and compares it (CEVAL-1, CEVAL-4, OPS-3)") {
    using demo_trade::Side;
    using hglrt::CmpResult;
    // What a lifted `<=>` of two connections gives, wired as a constant.
    const auto compared = hglrt::testing::evaluate<CmpResult>([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<hglrt_test::RecordOf<CmpResult>>(wiring, hglrt::constant(wiring, CmpResult::less),
                                                      hglrt::str{hglrt::testing::run_output});
    });
    CHECK(hglrt::testing::same(compared, Dense<CmpResult>{CmpResult::less}));
    CHECK(
        said(compared, Dense<CmpResult>{CmpResult::unordered}) ==
        "the traces differ at 0s from the start: the eval has CmpResult.less, and the trace written out has "
        "CmpResult.unordered");
    // A program's enum, and a list of one, as connections.
    const auto ran = hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<hglrt_test::RecordOf<list<Side>>>(
            wiring, hglrt::constant(wiring, list<Side>{Side::sell}), hglrt::str{"sides"});
        hgraph::wire<hglrt_test::RecordOf<Side>>(wiring, hglrt::constant(wiring, Side::buy),
                                                 hglrt::str{"side"});
    });
    CHECK(ran.get<Recorded<list<Side>>>("sides") == Recorded<list<Side>>{{start, list<Side>{Side::sell}}});
    CHECK(ran.get<Recorded<Side>>("side") == Recorded<Side>{{start, Side::buy}});
}

// TYPE-14, TYPE-16: nullable replay widens the present deltas and keeps
// the original publication instants, including the gap between them.
TEST_CASE("a recording replays at a nullable input") {
    using Nullable = hglrt::nullable_delta<i64>;
    const Recording<i64> recorded{start, {{start, 7}, {start + 2us, 9}}};
    CHECK(hglrt::testing::replay_items_as<Nullable>(recorded, start) ==
          Recorded<Nullable>{{start, Nullable{7}}, {start + 2us, Nullable{9}}});
}

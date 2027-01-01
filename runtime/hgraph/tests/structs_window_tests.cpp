// Unit tests of the traces of a struct with a window field (structs.h, traces.h): the
// arrivals that each cell written whole or as a delta leaves the window with, the struct
// nested in another, a list, a tuple or a dictionary among them. Also the delta of what
// holds a list that loses its last window value as a sample leaves another window.
#include "structs_quote.h"

#include <chrono>
#include <optional>
#include <stdexcept>
#include <tuple>
#include <type_traits>

namespace hglrt_structs_test {

/// `struct WindowBox { price: rolling_window<i64, 3> }`.
struct WindowBox {
    hglrt::list<i64> price;

    friend bool operator==(const WindowBox&, const WindowBox&) = default;
};

namespace d_ {

/// `delta<WindowBox>`: a window field's HGL delta is its arrival `i64`.
struct WindowBox {
    std::optional<i64> price{};
    hglrt::set<hglrt::str> removed_{};

    friend bool operator==(const WindowBox&, const WindowBox&) = default;
};

} // namespace d_

/// `struct WindowAndList { items: list<i64>, price: rolling_window<i64, 3> }`.
struct WindowAndList {
    hglrt::list<i64> items;
    hglrt::list<i64> price;

    friend bool operator==(const WindowAndList&, const WindowAndList&) = default;
};

namespace d_ {

/// `delta<WindowAndList>`: position changes for `items`, arrival for `price`.
struct WindowAndList {
    std::optional<hglrt::list_delta<hglrt::list<i64>>> items{};
    std::optional<i64> price{};
    hglrt::set<hglrt::str> removed_{};

    friend bool operator==(const WindowAndList&, const WindowAndList&) = default;
};

} // namespace d_

/// `struct NestedWindow { inner: WindowAndList }`.
struct NestedWindow {
    WindowAndList inner;

    friend bool operator==(const NestedWindow&, const NestedWindow&) = default;
};

namespace d_ {

/// `delta<NestedWindow>`.
struct NestedWindow {
    std::optional<d_::WindowAndList> inner{};
    hglrt::set<hglrt::str> removed_{};

    friend bool operator==(const NestedWindow&, const NestedWindow&) = default;
};

} // namespace d_

/// `struct WindowDictAndList { windows: dict<i64, rolling_window<i64, 3>>, items: list<i64> }`.
struct WindowDictAndList {
    hglrt::dict<i64, hglrt::list<i64>> windows;
    hglrt::list<i64> items;

    friend bool operator==(const WindowDictAndList&, const WindowDictAndList&) = default;
};

namespace d_ {

/// `delta<WindowDictAndList>`.
struct WindowDictAndList {
    std::optional<hglrt::dict_delta<i64, hglrt::list<i64>, i64>> windows{};
    std::optional<hglrt::list_delta<hglrt::list<i64>>> items{};
    hglrt::set<hglrt::str> removed_{};

    friend bool operator==(const WindowDictAndList&, const WindowDictAndList&) = default;
};

} // namespace d_

/// `struct WindowRows { xs: list<rolling_window<i64, 3, 1>>, tag: i64 }`
/// (#2139): a list of windows, each held as its samples.
struct WindowRows {
    hglrt::list<hglrt::list<i64>> xs;
    i64 tag;

    friend bool operator==(const WindowRows&, const WindowRows&) = default;
};

namespace d_ {

/// `delta<WindowRows>`: each position of `xs` records its arrival.
struct WindowRows {
    std::optional<hglrt::list_delta<hglrt::list<hglrt::list<i64>>, i64>> xs{};
    std::optional<i64> tag{};
    hglrt::set<hglrt::str> removed_{};

    friend bool operator==(const WindowRows&, const WindowRows&) = default;
};

} // namespace d_

/// `struct WindowPair { pair: tuple<list<rolling_window<i64, 3>>, i64> }`.
struct WindowPair {
    std::tuple<hglrt::list<hglrt::list<i64>>, i64> pair;

    friend bool operator==(const WindowPair&, const WindowPair&) = default;
};

namespace d_ {

/// `delta<WindowPair>`.
struct WindowPair {
    std::optional<hglrt::tuple_delta<std::tuple<hglrt::list<hglrt::list<i64>>, i64>,
                                     hglrt::list_delta<hglrt::list<hglrt::list<i64>>, i64>, i64>>
        pair{};
    hglrt::set<hglrt::str> removed_{};

    friend bool operator==(const WindowPair&, const WindowPair&) = default;
};

} // namespace d_

/// `struct RowsAndPrice { rows: list<rolling_window<i64, 2us, 0us>>,
/// price: rolling_window<i64, 2us, 0us> }` (#5898).
struct RowsAndPrice {
    hglrt::list<hglrt::list<i64>> rows;
    hglrt::list<i64> price;

    friend bool operator==(const RowsAndPrice&, const RowsAndPrice&) = default;
};

namespace d_ {

/// `delta<RowsAndPrice>`.
struct RowsAndPrice {
    std::optional<hglrt::list_delta<hglrt::list<hglrt::list<i64>>, i64>> rows{};
    std::optional<i64> price{};
    hglrt::set<hglrt::str> removed_{};

    friend bool operator==(const RowsAndPrice&, const RowsAndPrice&) = default;
};

} // namespace d_

/// `struct AnyWindow { samples: rolling_window<any, 3> }`: a window of
/// `any`, whose arrival, an `any`, could box the held samples.
struct AnyWindow {
    hglrt::list<hglrt::any> samples;
};

namespace d_ {

/// `delta<AnyWindow>`.
struct AnyWindow {
    std::optional<hglrt::any> samples{};
    hglrt::set<hglrt::str> removed_{};
};

} // namespace d_

/// `struct Chain { value: i64, tail: Chain? }` (TYPE-6): a struct that holds
/// itself through a nullable field, its payload a `recursive`.
struct Chain {
    i64 value;
    hglrt::recursive<Chain> tail;

    friend bool operator==(const Chain&, const Chain&) = default;
};

} // namespace hglrt_structs_test

template <>
struct hglrt::delta_of<t::WindowRows> {
    using type = t::d_::WindowRows;
};
template <>
struct hglrt::fields<t::WindowRows> {
    static constexpr auto members = std::tuple{&t::WindowRows::xs, &t::WindowRows::tag};
};
template <>
struct hglrt::fields<t::d_::WindowRows> {
    static constexpr auto members = std::tuple{&t::d_::WindowRows::xs, &t::d_::WindowRows::tag};
};
template <>
struct hglrt::type_named<t::d_::WindowRows> {
    static constexpr std::string_view name = "delta<test::WindowRows>";
    static constexpr std::array<std::string_view, 2> fields{"xs", "tag"};
    static constexpr bool delta = true;
};
template <>
struct hgraph::native_bundle<t::WindowRows> {
    using schema = NominalBundle<"test.structs", "WindowRows", false, BundleParents<>, BundleArguments<>,
                                 Field<"xs", hglrt::list_value<hglrt::list_value<Int, 3>>>, Field<"tag", Int>>;
    static constexpr auto members = ::hglrt::fields<t::WindowRows>::members;
};
template <>
struct hglrt::delta_of<t::WindowPair> {
    using type = t::d_::WindowPair;
};
template <>
struct hglrt::fields<t::WindowPair> {
    static constexpr auto members = std::tuple{&t::WindowPair::pair};
};
template <>
struct hglrt::fields<t::d_::WindowPair> {
    static constexpr auto members = std::tuple{&t::d_::WindowPair::pair};
};
template <>
struct hglrt::type_named<t::d_::WindowPair> {
    static constexpr std::string_view name = "delta<test::WindowPair>";
    static constexpr std::array<std::string_view, 1> fields{"pair"};
    static constexpr bool delta = true;
};
template <>
struct hgraph::native_bundle<t::WindowPair> {
    using schema = NominalBundle<"test.structs", "WindowPair", false, BundleParents<>, BundleArguments<>,
                                 Field<"pair", hglrt::tuple_value<hglrt::list_value<hglrt::list_value<Int, 3>>, Int>>>;
    static constexpr auto members = ::hglrt::fields<t::WindowPair>::members;
};
template <>
struct hglrt::delta_of<t::RowsAndPrice> {
    using type = t::d_::RowsAndPrice;
};
template <>
struct hglrt::fields<t::RowsAndPrice> {
    static constexpr auto members = std::tuple{&t::RowsAndPrice::rows, &t::RowsAndPrice::price};
};
template <>
struct hglrt::fields<t::d_::RowsAndPrice> {
    static constexpr auto members = std::tuple{&t::d_::RowsAndPrice::rows, &t::d_::RowsAndPrice::price};
};
template <>
struct hglrt::type_named<t::d_::RowsAndPrice> {
    static constexpr std::string_view name = "delta<test::RowsAndPrice>";
    static constexpr std::array<std::string_view, 2> fields{"rows", "price"};
    static constexpr bool delta = true;
};
template <>
struct hgraph::native_bundle<t::RowsAndPrice> {
    using schema =
        NominalBundle<"test.structs", "RowsAndPrice", false, BundleParents<>, BundleArguments<>,
                      Field<"rows", hglrt::list_value<hglrt::list_value<Int>>>, Field<"price", hglrt::list_value<Int>>>;
    static constexpr auto members = ::hglrt::fields<t::RowsAndPrice>::members;
};
template <>
struct hglrt::delta_of<t::AnyWindow> {
    using type = t::d_::AnyWindow;
};
template <>
struct hglrt::fields<t::AnyWindow> {
    static constexpr auto members = std::tuple{&t::AnyWindow::samples};
};
template <>
struct hglrt::fields<t::d_::AnyWindow> {
    static constexpr auto members = std::tuple{&t::d_::AnyWindow::samples};
};
template <>
struct hglrt::type_named<t::d_::AnyWindow> {
    static constexpr std::string_view name = "delta<test::AnyWindow>";
    static constexpr std::array<std::string_view, 1> fields{"samples"};
    static constexpr bool delta = true;
};
// Only what the trace's writer reads: the emitter declines a window of
// `any` (TYPE-11), so no bundle schema is written for one.
template <>
struct hgraph::native_bundle<t::AnyWindow> {
    static constexpr auto members = ::hglrt::fields<t::AnyWindow>::members;
};
template <>
struct hglrt::fields<t::Chain> {
    static constexpr auto members = std::tuple{&t::Chain::value, &t::Chain::tail};
};
template <>
struct hglrt::delta_of<t::WindowBox> {
    using type = t::d_::WindowBox;
};
template <>
struct hglrt::fields<t::WindowBox> {
    static constexpr auto members = std::tuple{&t::WindowBox::price};
};
template <>
struct hglrt::fields<t::d_::WindowBox> {
    static constexpr auto members = std::tuple{&t::d_::WindowBox::price};
};
template <>
struct hglrt::type_named<t::d_::WindowBox> {
    static constexpr std::string_view name = "delta<test::WindowBox>";
    static constexpr std::array<std::string_view, 1> fields{"price"};
    static constexpr bool delta = true;
};
template <>
struct hgraph::native_bundle<t::WindowBox> {
    using schema = NominalBundle<"test.structs", "WindowBox", false, BundleParents<>, BundleArguments<>,
                                 Field<"price", hglrt::list_value<Int>>>;
    static constexpr auto members = ::hglrt::fields<t::WindowBox>::members;
};
template <>
struct hglrt::delta_of<t::WindowAndList> {
    using type = t::d_::WindowAndList;
};
template <>
struct hglrt::fields<t::WindowAndList> {
    static constexpr auto members = std::tuple{&t::WindowAndList::items, &t::WindowAndList::price};
};
template <>
struct hglrt::fields<t::d_::WindowAndList> {
    static constexpr auto members = std::tuple{&t::d_::WindowAndList::items, &t::d_::WindowAndList::price};
};
template <>
struct hglrt::type_named<t::d_::WindowAndList> {
    static constexpr std::string_view name = "delta<test::WindowAndList>";
    static constexpr std::array<std::string_view, 2> fields{"items", "price"};
    static constexpr bool delta = true;
};
template <>
struct hgraph::native_bundle<t::WindowAndList> {
    using schema =
        NominalBundle<"test.structs", "WindowAndList", false, BundleParents<>, BundleArguments<>,
                      Field<"items", hglrt::list_value<Int>>, Field<"price", hglrt::list_value<Int>>>;
    static constexpr auto members = ::hglrt::fields<t::WindowAndList>::members;
};
template <>
struct hglrt::delta_of<t::NestedWindow> {
    using type = t::d_::NestedWindow;
};
template <>
struct hglrt::fields<t::NestedWindow> {
    static constexpr auto members = std::tuple{&t::NestedWindow::inner};
};
template <>
struct hglrt::fields<t::d_::NestedWindow> {
    static constexpr auto members = std::tuple{&t::d_::NestedWindow::inner};
};
template <>
struct hglrt::type_named<t::d_::NestedWindow> {
    static constexpr std::string_view name = "delta<test::NestedWindow>";
    static constexpr std::array<std::string_view, 1> fields{"inner"};
    static constexpr bool delta = true;
};
template <>
struct hgraph::native_bundle<t::NestedWindow> {
    using schema = NominalBundle<"test.structs", "NestedWindow", false, BundleParents<>, BundleArguments<>,
                                 Field<"inner", native_bundle<t::WindowAndList>::schema>>;
    static constexpr auto members = ::hglrt::fields<t::NestedWindow>::members;
};
template <>
struct hglrt::delta_of<t::WindowDictAndList> {
    using type = t::d_::WindowDictAndList;
};
template <>
struct hglrt::fields<t::WindowDictAndList> {
    static constexpr auto members = std::tuple{&t::WindowDictAndList::windows, &t::WindowDictAndList::items};
};
template <>
struct hglrt::fields<t::d_::WindowDictAndList> {
    static constexpr auto members =
        std::tuple{&t::d_::WindowDictAndList::windows, &t::d_::WindowDictAndList::items};
};
template <>
struct hglrt::type_named<t::d_::WindowDictAndList> {
    static constexpr std::string_view name = "delta<test::WindowDictAndList>";
    static constexpr std::array<std::string_view, 2> fields{"windows", "items"};
    static constexpr bool delta = true;
};
template <>
struct hgraph::native_bundle<t::WindowDictAndList> {
    using schema = NominalBundle<"test.structs", "WindowDictAndList", false, BundleParents<>,
                                 BundleArguments<>, Field<"windows", Map<Int, hglrt::list_value<Int>>>,
                                 Field<"items", hglrt::list_value<Int>>>;
    static constexpr auto members = ::hglrt::fields<t::WindowDictAndList>::members;
};

namespace {

using hglrt::i64;
using hglrt::testing::Dense;
using namespace std::chrono_literals;

using hglrt_test::start;

TEST_CASE("a struct with a window field replays arrivals and preserves sibling list deltas (TST-5, TST-9, "
          "TYPE-11, TYPE-16)") {
    using hglrt::testing::Cell;
    using hglrt::testing::Recorded;
    using hglrt::testing::Timed;
    using hglrt::testing::Whole;
    using ListDelta = hglrt::list_delta<hglrt::list<i64>>;
    using DictWinDelta = hglrt::dict_delta<i64, hglrt::list<i64>, i64>;

    const Dense<t::WindowBox> dense_box{Cell<t::WindowBox>{t::d_::WindowBox{1}},
                                        Cell<t::WindowBox>{t::d_::WindowBox{2}}};
    const Recorded<t::d_::WindowBox> expected_box{{start, t::d_::WindowBox{1}},
                                                  {start + 1us, t::d_::WindowBox{2}}};
    CHECK(hglrt::testing::replay_items(dense_box, start) == expected_box);
    CHECK(hglrt::testing::publications(dense_box) == expected_box);

    const Timed<t::WindowBox> timed_box{
        {{0s, Cell<t::WindowBox>{t::d_::WindowBox{1}}}, {2us, Cell<t::WindowBox>{t::d_::WindowBox{2}}}}};
    CHECK(hglrt::testing::replay_items(timed_box, start) ==
          Recorded<t::d_::WindowBox>{{start, t::d_::WindowBox{1}}, {start + 2us, t::d_::WindowBox{2}}});

    const t::d_::WindowAndList step0{ListDelta{.updated = {{0, 10}}, .size_modified = 1}, 1};
    const t::d_::WindowAndList step1{ListDelta{.updated = {{1, 20}}, .size_modified = 2}, 2};
    const t::d_::WindowAndList step2{ListDelta{.removed = {1}, .size_modified = 1}, std::nullopt};
    const t::d_::WindowAndList step3{std::nullopt, 3};
    const Dense<t::WindowAndList> dense_both{Cell<t::WindowAndList>{step0}, Cell<t::WindowAndList>{step1},
                                             Cell<t::WindowAndList>{step2}, Cell<t::WindowAndList>{step3}};
    const Recorded<t::d_::WindowAndList> expected_both{
        {start, step0}, {start + 1us, step1}, {start + 2us, step2}, {start + 3us, step3}};
    CHECK(hglrt::testing::replay_items(dense_both, start) == expected_both);
    CHECK(hglrt::testing::publications(dense_both) == expected_both);

    const Timed<t::WindowAndList> timed_both{
        {{0s, Cell<t::WindowAndList>{step0}}, {2us, Cell<t::WindowAndList>{step3}}}};
    CHECK(hglrt::testing::replay_items(timed_both, start) ==
          Recorded<t::d_::WindowAndList>{{start, step0}, {start + 2us, step3}});

    const Dense<t::NestedWindow> nested{Cell<t::NestedWindow>{t::d_::NestedWindow{step0}},
                                        Cell<t::NestedWindow>{t::d_::NestedWindow{step2}}};
    CHECK(hglrt::testing::replay_items(nested, start) ==
          Recorded<t::d_::NestedWindow>{{start, t::d_::NestedWindow{step0}},
                                        {start + 1us, t::d_::NestedWindow{step2}}});

    const t::d_::WindowDictAndList dict_step{DictWinDelta{{{1, 7}}, {}},
                                             ListDelta{.updated = {{0, 10}}, .size_modified = 1}};
    const Dense<t::WindowDictAndList> dict_and_list{Cell<t::WindowDictAndList>{dict_step}};
    CHECK(hglrt::testing::replay_items(dict_and_list, start) ==
          Recorded<t::d_::WindowDictAndList>{{start, dict_step}});

    // A whole cell cannot derive a single arrival from a window's held
    // samples: the analyser refuses them written whole (EXPR-5), so the
    // generated code that gives one is at fault.
    CHECK_THROWS_AS((void)hglrt::testing::replay_items(
                        Dense<t::WindowBox>{Cell<t::WindowBox>{Whole<t::WindowBox>{t::WindowBox{{1, 2}}}}}, start),
                    std::logic_error);
    CHECK_THROWS_AS((void)hglrt::testing::replay_items(
                        Dense<t::WindowAndList>{
                            Cell<t::WindowAndList>{Whole<t::WindowAndList>{t::WindowAndList{{10}, {1, 2}}}}},
                        start),
                    std::logic_error);
}

TEST_CASE("a whole struct cell keeps each window field's state from earlier cells (#2139, TST-5, TST-9, TST-16, "
          "TIME-7, TYPE-11, TYPE-16)") {
    using hglrt::testing::Cell;
    using hglrt::testing::Recorded;
    using hglrt::testing::Timed;
    using hglrt::testing::Whole;
    using Rows = hglrt::list_delta<hglrt::list<hglrt::list<i64>>, i64>;
    using Keyed = hglrt::dict_delta<i64, hglrt::list<i64>, i64>;
    using D = t::d_::WindowRows;

    // An arrival at a new position, then the struct whole with `xs: []`:
    // the position is removed, the size is 0 and the tag is 3.
    const D arrived{Rows{.updated = {{0, 7}}, .size_modified = 1}, 1};
    const D emptied{Rows{.removed = {0}, .size_modified = 0}, 3};
    const Dense<t::WindowRows> dense{Cell<t::WindowRows>{arrived},
                                     Cell<t::WindowRows>{Whole<t::WindowRows>{t::WindowRows{{}, 3}}}};
    const Recorded<D> expected{{start, arrived}, {start + 1us, emptied}};
    CHECK(hglrt::testing::replay_items(dense, start) == expected);
    CHECK(hglrt::testing::publications(dense) == expected);
    const Timed<t::WindowRows> timed{
        {{0s, Cell<t::WindowRows>{arrived}}, {2us, Cell<t::WindowRows>{Whole<t::WindowRows>{t::WindowRows{{}, 3}}}}}};
    CHECK(hglrt::testing::replay_items(timed, start) == Recorded<D>{{start, arrived}, {start + 2us, emptied}});
    CHECK(hglrt::testing::publications(timed) == Recorded<D>{{start, arrived}, {start + 2us, emptied}});
    // A first whole `[]` changes no position; a delta's shrink is followed.
    CHECK(hglrt::testing::replay_items(
              Dense<t::WindowRows>{Cell<t::WindowRows>{Whole<t::WindowRows>{t::WindowRows{{}, 1}}}}, start) ==
          Recorded<D>{{start, D{Rows{}, 1}}});
    const D shrunk{Rows{.removed = {0}, .size_modified = 0}, std::nullopt};
    CHECK(std::get<1>(hglrt::testing::replay_items(
              Dense<t::WindowRows>{Cell<t::WindowRows>{arrived}, Cell<t::WindowRows>{shrunk},
                                   Cell<t::WindowRows>{Whole<t::WindowRows>{t::WindowRows{{}, 4}}}},
              start)[2]) == D{Rows{}, 4});

    // A tuple field: its list of windows `[]` beside a value.
    using P = t::d_::WindowPair;
    using PairDelta = hglrt::tuple_delta<std::tuple<hglrt::list<hglrt::list<i64>>, i64>, Rows, i64>;
    const P pair_arrived{PairDelta{{Rows{.updated = {{0, 7}}, .size_modified = 1}, std::nullopt}}};
    CHECK(hglrt::testing::replay_items(
              Dense<t::WindowPair>{Cell<t::WindowPair>{pair_arrived},
                                   Cell<t::WindowPair>{Whole<t::WindowPair>{t::WindowPair{std::tuple{hglrt::list<hglrt::list<i64>>{}, i64{3}}}}}},
              start) == Recorded<P>{{start, pair_arrived},
                                    {start + 1us, P{PairDelta{{Rows{.removed = {0}, .size_modified = 0}, 3}}}}});

    // A dictionary field of windows written `{:}` removes each key held.
    using W = t::d_::WindowDictAndList;
    const W keyed{Keyed{{{1, 7}}, {}}, std::nullopt};
    CHECK(hglrt::testing::replay_items(
              Dense<t::WindowDictAndList>{
                  Cell<t::WindowDictAndList>{keyed},
                  Cell<t::WindowDictAndList>{Whole<t::WindowDictAndList>{t::WindowDictAndList{{}, {10}}}}},
              start) ==
          Recorded<W>{{start, keyed},
                      {start + 1us, W{Keyed{{}, {1}}, hglrt::list_delta<hglrt::list<i64>>{
                                                          .updated = {{0, 10}}, .size_modified = 1}}}});

    // Each nested struct keeps its own state: a list's position, a tuple's
    // position and a dictionary's entry (keyed.h).
    using Listed = hglrt::list<t::WindowRows>;
    using ListedDelta = hglrt::delta_t<Listed>;
    CHECK(hglrt::testing::replay_items(
              Dense<Listed>{Cell<Listed>{ListedDelta{.updated = {{0, arrived}}, .size_modified = 1}},
                            Cell<Listed>{Whole<Listed>{Listed{t::WindowRows{{}, 3}}}}},
              start) == Recorded<ListedDelta>{{start, ListedDelta{.updated = {{0, arrived}}, .size_modified = 1}},
                                              {start + 1us, ListedDelta{.updated = {{0, emptied}}}}});
    using Paired = std::tuple<t::WindowRows, i64>;
    using PairedDelta = hglrt::delta_t<Paired>;
    CHECK(hglrt::testing::replay_items(Dense<Paired>{Cell<Paired>{PairedDelta{{arrived, std::nullopt}}},
                                                     Cell<Paired>{Whole<Paired>{Paired{t::WindowRows{{}, 3}, 5}}}},
                                       start) ==
          Recorded<PairedDelta>{{start, PairedDelta{{arrived, std::nullopt}}}, {start + 1us, PairedDelta{{emptied, 5}}}});
    using ByKey = hglrt::dict<i64, t::WindowRows>;
    using ByKeyDelta = hglrt::delta_t<ByKey>;
    ByKey by_key;
    by_key.insert_or_assign(1, t::WindowRows{{}, 3});
    ByKeyDelta first_key;
    first_key.updated.insert_or_assign(1, arrived);
    ByKeyDelta emptied_key;
    emptied_key.updated.insert_or_assign(1, emptied);
    CHECK(hglrt::testing::replay_items(Dense<ByKey>{Cell<ByKey>{first_key}, Cell<ByKey>{Whole<ByKey>{by_key}}},
                                       start) == Recorded<ByKeyDelta>{{start, first_key}, {start + 1us, emptied_key}});

    // A window of `any` given whole, empty or not, names no arrival
    // either, though an `any` could box its samples (TYPE-11).
    using AnyCell = Cell<t::AnyWindow>;
    for (const auto& samples : {hglrt::list<hglrt::any>{}, hglrt::list<hglrt::any>{hglrt::any{i64{7}}}}) {
        const Dense<t::AnyWindow> whole_any{AnyCell{Whole<t::AnyWindow>{t::AnyWindow{samples}}}};
        CHECK_THROWS_AS((void)hglrt::testing::replay_items(whole_any, start), std::logic_error);
        CHECK_THROWS_AS((void)hglrt::testing::publications(whole_any), std::logic_error);
    }
    // An atomic list is its own delta and publishes whole, at a position
    // of a list too (TYPE-9, TYPE-16): `list<atomic<list<i64>>>`.
    using Atoms = hglrt::list<hglrt::list<i64>>;
    using AtomsDelta = hglrt::list_delta<Atoms, hglrt::list<i64>>;
    const Dense<Atoms, AtomsDelta> atoms{Whole<Atoms>{Atoms{{4, 5}}}, Whole<Atoms>{Atoms{{}}}};
    const Recorded<AtomsDelta> atoms_published{
        {start, AtomsDelta{.updated = {{0, {4, 5}}}, .size_modified = 1}},
        {start + 1us, AtomsDelta{.updated = {{0, {}}}}}};
    CHECK(hglrt::testing::replay_items(atoms, start) == atoms_published);
    CHECK(hglrt::testing::publications(atoms) == atoms_published);
    // A whole struct whose window list holds samples has no arrival.
    CHECK_THROWS_AS((void)hglrt::testing::replay_items(
                        Dense<t::WindowRows>{Cell<t::WindowRows>{Whole<t::WindowRows>{t::WindowRows{{{1}}, 3}}}},
                        start),
                    std::logic_error);
}

TEST_CASE("a recursive nullable written whole beside a window collection is no window (TYPE-6, TYPE-16, "
          "TST-16)") {
    using hglrt::testing::Cell;
    using hglrt::testing::Recorded;
    using hglrt::testing::Whole;
    // `tuple<Chain?, list<rolling_window<i64, 3>>>`: the nullable's delta is
    // `nullable_delta<Chain, Chain>`, which `recursive<Chain>` is not
    // constructible into, and which is no window's arrival.
    using Rows = hglrt::list_delta<hglrt::list<hglrt::list<i64>>, i64>;
    using Held = std::tuple<hglrt::recursive<t::Chain>, hglrt::list<hglrt::list<i64>>>;
    using Change = hglrt::tuple_delta<Held, hglrt::nullable_delta<t::Chain, t::Chain>, Rows>;
    static_assert(!std::is_same_v<Change, hglrt::delta_t<Held>>);
    const t::Chain two{1, t::Chain{2, std::nullopt}};
    CHECK(hglrt::testing::replay_items(
              Dense<Held, Change>{Whole<Held>{Held{two, {}}}, Whole<Held>{Held{std::nullopt, {}}}}, start) ==
          Recorded<Change>{{start, Change{{hglrt::nullable_delta<t::Chain, t::Chain>{two}, Rows{}}}},
                           {start + 1us, Change{{hglrt::nullable_delta<t::Chain, t::Chain>{}, Rows{}}}}});
}

// ---- A list that loses its last window value beside a departure (#5898) ------

/// `rolling_window<i64, 2us, 0us>`: a sample leaves in the third cycle after its own.
using Timed = hgraph::TSWDuration<i64, 2, 0>;
using TimedRows = hgraph::TSL<Timed>;

/// A tuple, a struct and a dictionary, each with a list of windows that can lose its
/// only value, `row`, and a window beside it that a sample leaves, `stays`. `lost` is
/// the delta of the cycle that has both.
struct InTuple {
    using Schema = hgraph::UnNamedTSB<hgraph::Field<"0", TimedRows>, hgraph::Field<"1", Timed>>;
    using Delta = hglrt::endpoint_read<Schema>::delta_type;

    static auto row(auto& inner) { return hglrt::child<0>(inner); }
    static void stays(auto& inner, auto act) { act(hglrt::child<1>(inner)); }
    static void grow(auto&) {}
    static Delta lost() {
        Delta change;
        change.removed.insert(0);
        return change;
    }
};

struct InStruct {
    using Schema =
        hgraph::NominalTSB<t::RowsAndPrice, hgraph::Field<"rows", TimedRows>, hgraph::Field<"price", Timed>>;
    using Delta = hglrt::endpoint_read<Schema>::delta_type;

    static auto row(auto& inner) { return hglrt::child<0>(inner); }
    static void stays(auto& inner, auto act) { act(hglrt::child<1>(inner)); }
    static void grow(auto&) {}
    static Delta lost() {
        Delta change;
        change.removed_.emplace("rows");
        return change;
    }
};

struct InDictionary {
    using Schema = hgraph::TSD<i64, TimedRows>;
    using Delta = hglrt::endpoint_read<Schema>::delta_type;

    static auto row(auto& inner) { return inner[1]; }
    static void stays(auto& inner, auto act) {
        auto list = inner[2];
        act(list[0]);
    }
    static void grow(auto& inner) { inner[2].resize(1); }
    static Delta lost() {
        Delta change;
        change.removed.insert(1);
        return change;
    }
};

/// What holds the form, and reads its delta as that of a part.
template <class Form>
using Around = hgraph::UnNamedTSB<hgraph::Field<"0", typename Form::Schema>>;

/// Writes `stays` in the cycles of 1 and 2 and the only window of `row` in that of 2.
/// 0 invalidates that window alone, and nothing else is written then.
template <class Form>
struct WriteBeside {
    static constexpr auto name = "test::write_beside";

    static void eval(hgraph::In<"tick", hgraph::TS<i64>> tick, hgraph::Out<Around<Form>> out) {
        auto inner = hglrt::child<0>(out);
        if (tick.value() == 0) {
            auto row = Form::row(inner);
            hglrt::window_invalidate(row[0]);
            return;
        }
        if (tick.value() == 1) {
            Form::grow(inner);
        } else {
            auto row = Form::row(inner);
            row.resize(1);
            row[0].push(tick.value());
        }
        Form::stays(inner, [&](const auto& window) { window.push(tick.value()); });
    }
};

/// The delta in the cycle in which the first sample leaves `stays` and the second stays.
template <class Form>
struct ReadBeside {
    static constexpr auto name = "test::read_beside";
    static inline std::optional<typename hglrt::endpoint_read<Around<Form>>::delta_type> seen;

    static void eval(hgraph::In<"whole", Around<Form>> whole, hgraph::DateTime now) {
        if (now != start + 3us) {
            return;
        }
        const auto inner = hglrt::child<0>(whole);
        Form::stays(inner, [](const auto& window) {
            CHECK(hglrt::fn_modified(window));
            CHECK_FALSE(hglrt::has_delta(window));
        });
        seen = hglrt::fn_delta_value(whole);
    }
};

template <class Form>
void loses_beside_a_departure() {
    using Read = ReadBeside<Form>;
    const auto run = [](const Dense<i64>& ticks) {
        Read::seen.reset();
        (void)hglrt::testing::run([&](hgraph::Wiring& wiring, hglrt::datetime) {
            const auto tick = hglrt_test::replayed(wiring, ticks);
            hgraph::wire<Read>(wiring, hgraph::wire<WriteBeside<Form>>(wiring, tick));
        });
        REQUIRE(Read::seen.has_value());
        CHECK(Read::seen->removed.empty());
        return std::get<0>(Read::seen->updated);
    };
    // The departure alone names no change.
    CHECK_FALSE(run(Dense<i64>{1, 2}).has_value());
    const auto change = run(Dense<i64>{1, 2, std::nullopt, 0});
    REQUIRE(change.has_value());
    CHECK(*change == Form::lost());
}

TEST_CASE("a list that loses its last window value is removed beside a window departure (TIME-7, END-5, "
          "TYPE-16, #5898)") {
    SUBCASE("in a tuple") { loses_beside_a_departure<InTuple>(); }
    SUBCASE("in a struct") { loses_beside_a_departure<InStruct>(); }
    SUBCASE("in a dictionary") { loses_beside_a_departure<InDictionary>(); }
}

} // namespace

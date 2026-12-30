// Unit tests of the lists that a trace, a source, an eval's recording and a branch as
// it is entered give (list_endpoints.h), and of a list of tuples, in simulation.
#include "list_nodes.h"

#include <array>
#include <optional>
#include <tuple>
#include <type_traits>
#include <utility>
#include <vector>

using namespace hglrt_list_test;

namespace {

using hglrt::testing::Dense;

using hglrt_test::start;

using hglrt_test::replayed;

struct Yields {
    static constexpr auto name = "test::yields";
    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Growing> out_) {
        if (step.value() == 0) {
            hglrt::publish(out_, list<i64>{4});
        } else {
            hglrt::publish(out_, list_delta<list<i64>>{.updated = {{1, 5}}});
        }
    }
};

std::vector<list<bool>> flags_read;

/// A growing `list<bool>`, a `std::vector<bool>`, whose element is a bit:
/// published whole and by delta, and read whole, on every standard library
/// (an element of one is a proxy on libc++).
struct Flags {
    static constexpr auto name = "test::flags";
    static void eval(hgraph::In<"step", hgraph::TS<i64>> step,
                     hgraph::Out<hgraph::TSL<hgraph::TS<bool>>> out_) {
        if (step.value() == 0) {
            const list<bool> whole{true, false};
            hglrt::publish(out_, whole);
        } else {
            hglrt::publish(out_, list_delta<list<bool>>{.updated = {{1, true}, {2, false}}});
        }
    }
};

struct ReadFlags {
    static constexpr auto name = "test::read_flags";
    static void eval(hgraph::In<"flags", hgraph::TSL<hgraph::TS<bool>>> flags) {
        flags_read.push_back(hglrt::checked_whole(flags));
    }
};

TEST_CASE("a growing list of bool is published and read whole (TIME-7, TIME-1)") {
    flags_read.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<ReadFlags>(wiring, hgraph::wire<Flags>(wiring, replayed(wiring, Dense<i64>{0, 1})));
    });
    CHECK(flags_read == std::vector<list<bool>>{list<bool>{true, false}, list<bool>{true, true, false}});
}

TEST_CASE("a trace of a list of lists replays a whole cell from what each position held (TST-9)") {
    using Rows = list<list<i64>>;
    using Inner = list_delta<list<i64>>;
    using Cell = hglrt::testing::Cell<Rows>;
    const auto items = hglrt::testing::replay_items(
        Dense<Rows>{Cell{hglrt::testing::Whole<Rows>{Rows{{1}, {2, 3}}}},
                    Cell{list_delta<Rows>{.updated = {{1, Inner{.updated = {{2, 9}}}}}}},
                    Cell{hglrt::testing::Whole<Rows>{Rows{{4}}}}},
        start);
    REQUIRE(items.size() == 3);
    CHECK(std::get<1>(items[0]) ==
          list_delta<Rows>{.updated = {{0, Inner{.updated = {{0, 1}}, .size_modified = 1}},
                                       {1, Inner{.updated = {{0, 2}, {1, 3}}, .size_modified = 2}}},
                           .size_modified = 2});
    // The third cell is published from what each position then held: the
    // first row keeps its size, and the second, which grew to three, goes.
    CHECK(std::get<1>(items[2]) ==
          list_delta<Rows>{.updated = {{0, Inner{.updated = {{0, 4}}}}}, .removed = {1}, .size_modified = 1});
}

TEST_CASE("a trace keeps the size of an invalid list position named in removed (TYPE-16h.6, TST-9)") {
    const auto check = []<class Rows> {
        using Inner = list_delta<list<i64>>;
        using Delta = list_delta<Rows>;
        using Cell = hglrt::testing::Cell<Rows>;
        using hglrt::testing::Whole;
        const auto items = hglrt::testing::replay_items(
            Dense<Rows>{Cell{Whole<Rows>{Rows{list<i64>{10, 20}}}},
                        Cell{Delta{.updated = {{0, Inner{.removed = {0, 1}}}}}},
                        Cell{Delta{.removed = {0}}},
                        Cell{Whole<Rows>{Rows{list<i64>{30, 40}}}}},
            start);
        REQUIRE(items.size() == 4);
        CHECK(std::get<1>(items.back()) == Delta{.updated = {{0, Inner{.updated = {{0, 30}, {1, 40}}}}}});
    };
    check.operator()<list<list<i64>>>();
    check.operator()<std::array<list<i64>, 1>>();
}

TEST_CASE("a source's yield publishes a whole list or a delta of one (SOURCE-1, TIME-7)") {
    totals_read.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<ReadWhole>(wiring, hgraph::wire<Yields>(wiring, replayed(wiring, Dense<i64>{0, 1})));
    });
    CHECK(totals_read == std::vector<std::optional<list<i64>>>{list<i64>{4}, list<i64>{4, 5}});
}

using PairDeltas = hglrt::testing::Recorded<list_delta<std::array<i64, 2>>>;

/// core's `record` at `list<i64, 2>`: each delta, put in the store at stop.
struct RecordPair {
    static constexpr auto name = "test::record_pair";

    static void start(hgraph::State<PairDeltas> state) { state.set(PairDeltas{}); }

    static void eval(hgraph::In<"input", Pair> input, hgraph::State<PairDeltas> state,
                     hgraph::EvaluationClockView clock) {
        if (hglrt::fn_modified(input)) {
            hglrt::fn_append(state.modify(),
                             std::tuple{clock.evaluation_time(), hglrt::fn_delta_value(input)});
        }
    }

    static void stop(hgraph::State<PairDeltas> state, hgraph::GlobalStateView global_state) {
        hglrt::put_GlobalState_str_V(hglrt::GlobalState{global_state}, hglrt::str{hglrt::testing::run_output},
                                     state.ref());
    }
};

/// The node an eval's entry wires for a result whose delta is no T (the
/// compiler's `tests`): at each publication, the value the result holds
/// read whole, or none where that read fails.
struct HoldPair {
    static constexpr auto name = "test::hold_pair";

    static void eval(hgraph::In<"result", Pair> result, hgraph::DateTime now) {
        if (!hglrt::fn_modified(result)) {
            return;
        }
        std::optional<std::array<i64, 2>> whole;
        try {
            whole.emplace(hglrt::checked_whole(result));
        } catch (const hglrt::Failure&) {
        }
        hglrt::testing::hold<std::array<i64, 2>>(now, std::move(whole));
    }
};

TEST_CASE("an eval keeps the value a list result holds for a cell written whole (TST-5)") {
    const auto recorded = hglrt::testing::evaluate<std::array<i64, 2>>([](hgraph::Wiring& wiring, datetime) {
        const hgraph::Port<Pair> pair = hgraph::wire<SetOnePosition>(
            wiring, replayed(wiring, Dense<i64>{0, 1}), replayed(wiring, Dense<i64>{3, 8}));
        hgraph::wire<RecordPair>(wiring, pair);
        hgraph::wire<HoldPair>(wiring, pair);
    });
    using D = list_delta<std::array<i64, 2>>;
    CHECK(recorded.entries ==
          PairDeltas{{start, D{.updated = {{0, 3}}}}, {start + 1us, D{.updated = {{1, 8}}}}});
    REQUIRE(recorded.held.has_value());
    CHECK(*recorded.held == hglrt::testing::Held<std::array<i64, 2>>{
                                {start, std::nullopt}, {start + 1us, std::array<i64, 2>{3, 8}}});
    // A cell written whole is compared with the value held (TST-5).
    using Cell = hglrt::testing::Cell<std::array<i64, 2>>;
    CHECK(hglrt::testing::same(
        recorded, Dense<std::array<i64, 2>>{Cell{D{.updated = {{0, 3}}}},
                                            Cell{hglrt::testing::Whole<std::array<i64, 2>>{{3, 8}}}}));
}

// ---- A list of tuples: TYPE-9, each part through its own form -----------

using Named = std::tuple<i64, hglrt::str>;
using NamedTS = hgraph::UnNamedTSB<hgraph::Field<"0", hgraph::TS<i64>>, hgraph::Field<"1", hgraph::TS<hglrt::str>>>;
using Names = hgraph::TSL<NamedTS>;

std::vector<std::optional<list<Named>>> names_read;
std::vector<list_delta<list<Named>>> names_changed;

/// `fn names(step: i64) -> list<tuple<i64, str>>`: a list published whole,
/// then a delta that adds a tuple, then one that renames the first.
struct NamesWritten {
    static constexpr auto name = "test::names_written";
    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Names> out_) {
        if (step.value() == 0) {
            hglrt::publish(out_, list<Named>{Named{1, "a"}});
        } else if (step.value() == 1) {
            hglrt::publish(out_, list_delta<list<Named>>{.updated = {{1, {{2, hglrt::str{"b"}}}}}});
        } else {
            hglrt::publish(out_, list_delta<list<Named>>{.updated = {{0, {{std::nullopt, hglrt::str{"c"}}}}}});
        }
    }
};

struct NamesRead {
    static constexpr auto name = "test::names_read";
    static void eval(hgraph::In<"names", Names> names) {
        const hglrt::result<list<Named>> read = hglrt::checked_whole<hglrt::read_as::result>(names);
        names_read.push_back(read.has_value() ? std::optional{*read} : std::nullopt);
        names_changed.push_back(hglrt::fn_delta_value(names));
    }
};

TEST_CASE("a list of tuples is published, read and read as its delta through the tuple's form (TYPE-9)") {
    names_read.clear();
    names_changed.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<NamesRead>(wiring, hgraph::wire<NamesWritten>(wiring, replayed(wiring, Dense<i64>{0, 1, 2})));
    });
    CHECK(names_read == std::vector<std::optional<list<Named>>>{list<Named>{Named{1, "a"}},
                                                                list<Named>{Named{1, "a"}, Named{2, "b"}},
                                                                list<Named>{Named{1, "c"}, Named{2, "b"}}});
    using D = list_delta<list<Named>>;
    CHECK(names_changed == std::vector<D>{D{.updated = {{0, {{1, hglrt::str{"a"}}}}}, .size_modified = 1},
                                          D{.updated = {{1, {{2, hglrt::str{"b"}}}}}, .size_modified = 2},
                                          D{.updated = {{0, {{std::nullopt, hglrt::str{"c"}}}}}}});
}

/// TST-9: a cell written whole publishes its change from what the cells
/// before it left, each part followed by its own publisher: a list of tuples
/// gives each position published and the tail it drops; a tuple's list does
/// as a list does, and moves its size only where it moves (TYPE-16).
TEST_CASE("a whole cell publishes each part as its change from what it held (TST-9, TYPE-16)") {
    using hglrt::testing::detail::Publisher;
    // A cell of `value` written whole, published by `publisher`.
    const auto whole = [](auto& publisher, const auto& value) {
        using V = std::remove_cvref_t<decltype(value)>;
        return publisher(hglrt::testing::Cell<V>{hglrt::testing::Whole<V>{value}});
    };
    Publisher<list<Named>> names;
    static_cast<void>(whole(names, list<Named>{Named{1, "a"}, Named{2, "b"}}));
    CHECK(whole(names, list<Named>{Named{1, "a"}}) ==
          list_delta<list<Named>>{.updated = {{0, {{1, hglrt::str{"a"}}}}}, .removed = {1}, .size_modified = 1});
    using Tagged = std::tuple<list<i64>, bool>;
    Publisher<Tagged> tagged;
    static_cast<void>(whole(tagged, Tagged{list<i64>{1, 2}, true}));
    const auto shrunk = whole(tagged, Tagged{list<i64>{3}, false});
    CHECK(std::get<0>(shrunk.updated) == list_delta<list<i64>>{.updated = {{0, 3}}, .removed = {1}, .size_modified = 1});
    CHECK(std::get<1>(shrunk.updated) == std::optional<bool>{false});
    // A list given its own size moves none; a delta followed moves it.
    CHECK(std::get<0>(whole(tagged, Tagged{list<i64>{4}, false}).updated) == list_delta<list<i64>>{.updated = {{0, 4}}});
    static_cast<void>(tagged(hglrt::testing::Cell<Tagged>{
        std::in_place_index<0>, hglrt::delta_t<Tagged>{{list_delta<list<i64>>{.updated = {{1, 5}}}, std::nullopt}}}));
    CHECK(std::get<0>(whole(tagged, Tagged{list<i64>{}, false}).updated) ==
          list_delta<list<i64>>{.removed = {0, 1}, .size_modified = 0});
}

// ---- Sampled rebind on branch entry (CTRL-2, TYPE-16, END-3) ---------------

/// `fn choose_list(open: i64, values: list<i64>) -> ref list<i64>`: designates
/// `values` when `open` is nonzero so the reader samples held state.
template <class S>
struct ChooseList {
    static constexpr auto name = "test::choose_list";

    static void eval(hgraph::In<"open", hgraph::TS<i64>> open,
                     hgraph::In<"values", S, hgraph::InputActivity::Passive,
                                hgraph::InputValidity::Unchecked>
                         values,
                     hgraph::Out<hgraph::REF<S>> out) {
        if (open.value() != 0) {
            out.set(values.base().reference());
        } else {
            out.set(hgraph::TimeSeriesReference::empty());
        }
    }
};

/// 0 publishes `[10, 20]`, 1 updates position 1 to 21, 2 writes a sparse
/// length-4 list, 3 clears position 1 without shrinking, 4 shrinks to `[10]`,
/// and 5 publishes `[]` whole.
struct SampledSource {
    static constexpr auto name = "test::sampled_source";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Growing> out_) {
        switch (step.value()) {
        case 0:
            hglrt::publish(out_, list<i64>{10, 20});
            break;
        case 1:
            hglrt::publish(out_, list_delta<list<i64>>{.updated = {{1, 21}}});
            break;
        case 2:
            hglrt::publish(out_, list_delta<list<i64>>{.updated = {{1, 8}}, .size_modified = 4});
            break;
        case 3:
            hglrt::publish(out_, list_delta<list<i64>>{.removed = {1}});
            break;
        case 4:
            hglrt::publish(out_, list<i64>{10});
            break;
        default:
            hglrt::publish(out_, list<i64>{});
            break;
        }
    }
};

/// 0 publishes `[10, 20]`, 1 removes position 1, and 2 updates `[10, 21]`.
struct SampledFixedSource {
    static constexpr auto name = "test::sampled_fixed_source";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<Pair> out_) {
        switch (step.value()) {
        case 0:
            hglrt::publish(out_, std::array<i64, 2>{10, 20});
            break;
        case 1:
            hglrt::publish(out_, list_delta<std::array<i64, 2>>{.removed = {1}});
            break;
        default:
            hglrt::publish(out_, std::array<i64, 2>{10, 21});
            break;
        }
    }
};

std::vector<std::optional<list_delta<std::array<i64, 2>>>> fixed_seen;

struct RecordFixed {
    static constexpr auto name = "test::record_fixed";

    static void eval(hgraph::In<"values", Pair, hgraph::InputValidity::Unchecked> values,
                     hgraph::Out<hgraph::TS<i64>> out) {
        const std::optional<list_delta<std::array<i64, 2>>> delta =
            hglrt::fn_modified(values) ? std::optional{hglrt::fn_delta_value(values)} : std::nullopt;
        fixed_seen.push_back(delta);
        out.set(delta.has_value() ? static_cast<i64>(delta->removed.size()) : i64{-1});
    }
};

/// `RecordFixed` as the generated code writes a node that reads the delta of a
/// fixed list: the same port is given again as a passive `REF`, which reports
/// that the list was taken whole (TIME-10, TYPE-16e.1).
struct RecordObservedFixed {
    static constexpr auto name = "test::record_observed_fixed";

    static void eval(hgraph::In<"values", Pair, hgraph::InputValidity::Unchecked> values,
                     hgraph::Out<hgraph::TS<i64>> out,
                     hgraph::In<"hgl.designation.input.0", hgraph::REF<Pair>, hgraph::InputActivity::Passive,
                                hgraph::InputValidity::Unchecked>
                         observer,
                     hgraph::In<"hgl.designation.count.0", hgraph::TS<hgraph::Int>, hgraph::InputActivity::Passive,
                                hgraph::InputValidity::Unchecked>
                         count) {
        const bool held = (count.valid() ? static_cast<hgraph::Int>(count.value()) : 0) - (observer.modified() ? 1 : 0) > 0;
        const std::optional<list_delta<std::array<i64, 2>>> delta =
            hglrt::fn_modified(values) ? std::optional{hglrt::fn_delta_value(values, observer, held)}
                                       : std::nullopt;
        fixed_seen.push_back(delta);
        out.set(delta.has_value() ? static_cast<i64>(delta->removed.size()) : i64{-1});
    }
};

struct FixedBranch {
    static constexpr auto name = "test::fixed_branch";

    static hgraph::Port<hgraph::TS<i64>> compose(hgraph::Wiring& wiring, hgraph::Port<Pair> values) {
        return hgraph::wire<RecordFixed>(wiring, values);
    }
};

struct EmptyFixedBranch {
    static constexpr auto name = "test::empty_fixed_branch";

    static hgraph::Port<hgraph::TS<i64>> compose(hgraph::Wiring& wiring, hgraph::Port<Pair>) {
        return hglrt::never<hgraph::TS<i64>>(wiring);
    }
};

TEST_CASE("a sampled growing list carries held size and drops prior removals (CTRL-2, TYPE-16, END-3)") {
    using D = list_delta<list<i64>>;
    const auto run_case = [](const Dense<i64>& open, const Dense<i64>& steps) {
        list_seen.clear();
        (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
            const auto values = hgraph::wire<SampledSource>(wiring, replayed(wiring, steps));
            const auto chosen = hgraph::wire<ChooseList<Growing>>(wiring, replayed(wiring, open), values);
            hgraph::wire<ReadingsSeen>(wiring, chosen.as<Growing>());
        });
        return list_seen;
    };

    // Held size after a non-resizing update, then null on the next same-length update.
    CHECK(run_case(Dense<i64>{0, std::nullopt, 1, std::nullopt}, Dense<i64>{0, 1, std::nullopt, 1}) ==
          std::vector<ListSeen>{
              {start + 2us, true, true, D{.updated = {{0, 10}, {1, 21}}, .size_modified = 2}},
              {start + 3us, true, true, D{.updated = {{1, 21}}}},
          });
    // Sparse list retains trailing vacancies on entry and re-entry.
    CHECK(run_case(Dense<i64>{0, 1, 0, 1}, Dense<i64>{2, std::nullopt, std::nullopt, std::nullopt}) ==
          std::vector<ListSeen>{
              {start + 1us, true, false, D{.updated = {{1, 8}}, .size_modified = 4}},
              {start + 2us, false, false, std::nullopt},
              {start + 3us, true, false, D{.updated = {{1, 8}}, .size_modified = 4}},
          });
    // Empty sample leaves size_modified null, while a later shrink to zero reports 0.
    CHECK(run_case(Dense<i64>{0, 1, std::nullopt, std::nullopt}, Dense<i64>{0, 5, 4, 5}) ==
          std::vector<ListSeen>{
              {start + 1us, true, true, D{}},
              {start + 2us, true, true, D{.updated = {{0, 10}}, .size_modified = 1}},
              {start + 3us, true, true, D{.removed = {0}, .size_modified = 0}},
          });
    // Coincident removal is omitted on entry and reported once joined.
    CHECK(run_case(Dense<i64>{0, 1, std::nullopt}, Dense<i64>{0, 3, 4}) ==
          std::vector<ListSeen>{
              {start + 1us, true, false, D{.updated = {{0, 10}}, .size_modified = 2}},
              {start + 2us, true, true, D{.updated = {{0, 10}}, .removed = {1}, .size_modified = 1}},
          });
}

TEST_CASE("a sampled fixed list omits prior removals until a later loss (CTRL-2, TYPE-16, END-3)") {
    using D = list_delta<std::array<i64, 2>>;
    fixed_seen.clear();
    // `compiled::switch_` matches branch entry (CTRL-2).
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto values =
            hgraph::wire<SampledFixedSource>(wiring, replayed(wiring, Dense<i64>{0, 1, 2, 1}));
        const auto open = replayed(wiring, Dense<i64>{0, 1, std::nullopt, std::nullopt});
        std::vector<hgraph::SwitchBranchGraph> branches;
        branches.push_back(
            hgraph::SwitchBranchGraph{hgraph::Value{i64{1}}, hgraph::compile_subgraph<FixedBranch>(wiring)});
        branches.push_back(hgraph::SwitchBranchGraph{hgraph::Value{i64{0}},
                                                     hgraph::compile_subgraph<EmptyFixedBranch>(wiring)});
        const std::array<hgraph::WiringPortRef, 1> inputs{values.erased()};
        const auto out =
            hgraph::Port<void>{wiring, hgraph::compiled::switch_(wiring, open.erased(), inputs,
                                                                 std::move(branches))}
                .as<hgraph::TS<i64>>();
        hgraph::wire<Sink<hgraph::TS<i64>>>(wiring, out);
    });
    CHECK(fixed_seen == std::vector<std::optional<D>>{
                            D{.updated = {{0, 10}}},
                            D{.updated = {{0, 10}, {1, 21}}},
                            D{.removed = {1}},
                        });
}

/// `fn select_pair(go: bool, ref a: S, ref b: S) -> ref S`, for a list `S`:
/// designates `b` where `go` is nonzero and `a` otherwise, and designates
/// again at each tick of `go`, as the generated `pick` does.
template <class S>
struct SelectList {
    static constexpr auto name = "test::select_list";

    static void eval(hgraph::In<"go", hgraph::TS<i64>> go,
                     hgraph::In<"a", S, hgraph::InputActivity::Passive, hgraph::InputValidity::Unchecked> a,
                     hgraph::In<"b", S, hgraph::InputActivity::Passive, hgraph::InputValidity::Unchecked> b,
                     hgraph::Out<hgraph::REF<S>> out) {
        out.set(go.value() != 0 ? b.base().reference() : a.base().reference());
    }
};

TEST_CASE("a fixed list taken whole holds no removal it never had, and a kept one reports its loss "
          "(TIME-10, TYPE-16, END-3)") {
    using D = list_delta<std::array<i64, 2>>;
    using Seen = std::vector<std::optional<D>>;
    // `go` selects between two sources; each source's steps are SampledFixedSource's.
    const auto run_case = [](const Dense<i64>& go, const Dense<i64>& a_steps, const Dense<i64>& b_steps) {
        fixed_seen.clear();
        (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
            const auto a = hgraph::wire<SampledFixedSource>(wiring, replayed(wiring, a_steps));
            const auto b = hgraph::wire<SampledFixedSource>(wiring, replayed(wiring, b_steps));
            const auto chosen = hgraph::wire<SelectList<Pair>>(wiring, replayed(wiring, go), a, b);
            hgraph::wire<Sink<hgraph::TS<i64>>>(
                wiring, hgraph::wire<RecordObservedFixed>(
                           wiring, chosen.as<Pair>(), chosen.as<Pair>(),
                           hglrt::DesignationCount<Pair>::wire(wiring, chosen.as<Pair>())));
        });
        return fixed_seen;
    };

    // First selection, as the book loses its ask: the bid alone (the removal is not the reader's).
    CHECK(run_case(Dense<i64>{std::nullopt, 1}, Dense<i64>{0}, Dense<i64>{0, 1}) ==
          Seen{D{.updated = {{0, 10}}}});
    // From a list that held both, the reader loses the ask it held there (CTRL-13.2),
    // in the cycle in which the new list loses its own and in a later one.
    CHECK(run_case(Dense<i64>{0, 1}, Dense<i64>{0}, Dense<i64>{0, 1}) ==
          Seen{D{.updated = {{0, 10}, {1, 20}}}, D{.updated = {{0, 10}}, .removed = {1}}});
    CHECK(run_case(Dense<i64>{0, std::nullopt, 1}, Dense<i64>{0}, Dense<i64>{0, 1}) ==
          Seen{D{.updated = {{0, 10}, {1, 20}}}, D{.updated = {{0, 10}}, .removed = {1}}});
    // From a list that lost its ask before, nothing is lost. The two sources differ in
    // their steps: hgraph makes one node of two alike, and there is then no switch.
    CHECK(run_case(Dense<i64>{0, std::nullopt, std::nullopt, 1}, Dense<i64>{0, 1},
                   Dense<i64>{0, std::nullopt, 1}) ==
          Seen{D{.updated = {{0, 10}, {1, 20}}}, D{.removed = {1}}, D{.updated = {{0, 10}}}});
    // Keeping the list throughout: the removal is the reader's own loss.
    CHECK(run_case(Dense<i64>{1, 1}, Dense<i64>{0}, Dense<i64>{0, 1}) ==
          Seen{D{.updated = {{0, 10}, {1, 20}}}, D{.removed = {1}}});
    // After a refill the next loss reaches the reader.
    CHECK(run_case(Dense<i64>{std::nullopt, 1, std::nullopt, 1}, Dense<i64>{0}, Dense<i64>{0, 1, 2, 1}) ==
          Seen{D{.updated = {{0, 10}}}, D{.updated = {{0, 10}, {1, 21}}}, D{.removed = {1}}});
}

/// A list of two positions of which only the first has a value: 0 publishes it with
/// 1 there, 1 with 2 there, and 2 gives the second position its first value.
template <class S>
struct SparseSource {
    static constexpr auto name = "test::sparse_source";
    using L = hglrt::schema_value_t<S>;

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<S> out_) {
        if (step.value() == 2) {
            hglrt::publish(out_, list_delta<L>{.updated = {{1, 9}}});
            return;
        }
        list_delta<L> first{.updated = {{0, step.value() + 1}}};
        if constexpr (std::is_same_v<S, Growing>) {
            first.size_modified = 2;
        }
        hglrt::publish(out_, first);
    }
};

template <class S>
std::vector<list_delta<hglrt::schema_value_t<S>>> sparse_seen;

template <class S>
struct RecordSparse {
    static constexpr auto name = "test::record_sparse";

    static void eval(hgraph::In<"values", S, hgraph::InputValidity::Unchecked> values) {
        if (hglrt::fn_modified(values)) {
            sparse_seen<S>.push_back(hglrt::fn_delta_value(values));
        }
    }
};

TEST_CASE_TEMPLATE("a position first given a value as the reader leaves was never held (CTRL-13.2, CTRL-13.6)", S,
                   Growing, Pair) {
    using D = list_delta<hglrt::schema_value_t<S>>;
    sparse_seen<S>.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto a = hgraph::wire<SparseSource<S>>(wiring, replayed(wiring, Dense<i64>{0, 2}));
        const auto b = hgraph::wire<SparseSource<S>>(wiring, replayed(wiring, Dense<i64>{1}));
        const auto chosen = hgraph::wire<SelectList<S>>(wiring, replayed(wiring, Dense<i64>{0, 1}), a, b);
        hgraph::wire<RecordSparse<S>>(wiring, chosen.template as<S>());
    });
    D first{.updated = {{0, 1}}};
    if constexpr (std::is_same_v<S, Growing>) {
        first.size_modified = 2;
    }
    CHECK(sparse_seen<S> == std::vector<D>{first, D{.updated = {{0, 2}}}});
}

} // namespace

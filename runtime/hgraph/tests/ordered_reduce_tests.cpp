// Unit tests of ordered growing-list reductions (ordered_reduce.h; RED-2,
// RED-5, FN-14, END-7, TYPE-15): a fold step runs only while both its
// accumulator and active member satisfy HGL `valid`, stops and resets state
// when either is lost, and forwards the accumulator (including its invalid
// state) when inactive.
#include "core_nodes.h"

#include <hglrt/endpoints.h>
#include <hglrt/list_endpoints.h>
#include <hglrt/nullables.h>
#include <hglrt/ordered_reduce.h>
#include <hglrt/scalar.h>
#include <hglrt/structs.h>

#include <doctest/doctest.h>
#include <hgraph/runtime/evaluation_clock.h>
#include <hgraph/runtime/node_scheduler.h>
#include <hgraph/types/generated.h>

#include <algorithm>
#include <array>
#include <chrono>
#include <cstddef>
#include <exception>
#include <initializer_list>
#include <optional>
#include <string>
#include <tuple>
#include <utility>
#include <vector>

namespace {

using hglrt::datetime;
using hglrt::i64;
using hglrt::list;
using hglrt::list_delta;
using hglrt::testing::Dense;
using hglrt::testing::Recorded;
using hgraph::Port;
using hgraph::TS;
using hgraph::TSL;
using namespace std::chrono_literals;

using Growing = TSL<TS<i64>>;
using Nullable = TS<hgraph::Optional<i64>>;
using GrowingNullable = TSL<Nullable>;
using PairBundle = hgraph::UnNamedTSB<hgraph::Field<"0", TS<i64>>, hgraph::Field<"1", TS<i64>>>;

using hglrt_test::replayed;
using hglrt_test::start;

/// The code of the HGL failure `call` raises, or nothing when it succeeds.
template <class Call>
std::optional<std::string> code_raised(Call&& call) {
    try {
        call();
    } catch (...) {
        return hglrt::testing::detail::escaping_code(std::current_exception()).value_or("");
    }
    return std::nullopt;
}

/// One growing-list publication: either a whole list or a delta.
struct ListStep {
    std::optional<list<i64>> whole{};
    list_delta<list<i64>> delta{};
};

std::vector<ListStep> active_list_steps;

/// Replays `active_list_steps[step]` on each tick of `step`.
struct ReplayList {
    static constexpr auto name = "test::replay_list";

    static void eval(hgraph::In<"step", TS<i64>> step, hgraph::Out<Growing> out) {
        const auto index = static_cast<std::size_t>(step.value());
        const ListStep& item = active_list_steps.at(index);
        if (item.whole.has_value()) {
            hglrt::publish(out, *item.whole);
        } else {
            hglrt::publish(out, item.delta);
        }
    }
};

/// `fn fold_seed(command: i64) -> i64`: invalidates `out` when `command < 0`.
struct FoldSeed {
    static constexpr auto name = "test::fold_seed";

    static void eval(hgraph::In<"command", TS<i64>> command, hgraph::Out<TS<i64>> out) {
        if (command.value() < 0) {
            hglrt::fn_invalidate(out);
        } else {
            out.set(command.value());
        }
    }
};

/// `fn read_fold(probe: i64, value: i64) -> i64`: passively reads `value` on
/// each `probe` tick, recording `-1` when `value` is not valid.
struct ReadFold {
    static constexpr auto name = "test::read_fold";

    static void eval(hgraph::In<"probe", TS<i64>> probe,
                     hgraph::In<"value", TS<i64>, hgraph::InputActivity::Passive,
                                hgraph::InputValidity::Unchecked>
                         value,
                     hgraph::Out<TS<i64>> out) {
        if (probe.modified()) {
            out.set(hglrt::fn_valid(value) ? value.value() : i64{-1});
        }
    }
};

/// `latest` callback (ignores `acc`): returns `member` directly so a live step
/// during an invalid-accumulator gap leaks member ticks under the old guard.
struct Latest {
    static Port<TS<i64>> compose(hgraph::Wiring&, Port<TS<i64>>, Port<TS<i64>> member) {
        return member;
    }
};

/// Lifecycle event log used by the stateful and scheduled regression checks.
struct FoldEvent {
    std::string kind;
    i64 at_us;
};

std::vector<FoldEvent> fold_events;

/// `fn fold_digit(acc: i64, member: i64) -> i64`: counts visits per live step,
/// invalidating its output when `member < 0`.
struct FoldDigitNode {
    static constexpr auto name = "test::fold_digit";

    static void start(hgraph::State<i64> visits) { visits.set(i64{0}); }

    static void eval(hgraph::In<"acc", TS<i64>> acc, hgraph::In<"member", TS<i64>> member,
                     hgraph::State<i64> visits, hgraph::DateTime now, hgraph::Out<TS<i64>> out) {
        i64& count = visits.modify();
        count = hglrt::add__i64_i64(count, 1);
        fold_events.push_back(FoldEvent{"eval", static_cast<i64>((now - hglrt_test::start) / 1us)});
        if (member.value() < 0) {
            hglrt::fn_invalidate(out);
        } else {
            const i64 shifted = hglrt::mul__i64_i64(acc.value(), 10);
            out.set(hglrt::add__i64_i64(hglrt::add__i64_i64(shifted, member.value()), count));
        }
    }

    static void stop(hgraph::DateTime now) {
        fold_events.push_back(FoldEvent{"stop", static_cast<i64>((now - hglrt_test::start) / 1us)});
    }
};

struct FoldDigit {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>> acc, Port<TS<i64>> member) {
        return hgraph::wire<FoldDigitNode>(wiring, acc, member);
    }
};

/// `timed_fold_step`: schedules a single `2us` wake from start and emits `90`
/// on that wake; otherwise emits `acc + member`.
struct TimedFoldStepNode {
    static constexpr auto name = "test::timed_fold_step";

    static void start(hgraph::DateTime now, hgraph::NodeScheduler scheduler) {
        fold_events.push_back(FoldEvent{"start", static_cast<i64>((now - hglrt_test::start) / 1us)});
        scheduler.schedule(now + 2us, "wake");
    }

    static void eval(hgraph::In<"acc", TS<i64>> acc, hgraph::In<"member", TS<i64>> member,
                     hgraph::DateTime now, hgraph::NodeScheduler scheduler, hgraph::Out<TS<i64>> out) {
        const bool woke = scheduler.is_scheduled_now();
        fold_events.push_back(
            FoldEvent{woke ? "wake" : "eval", static_cast<i64>((now - hglrt_test::start) / 1us)});
        if (woke) {
            out.set(i64{90});
        } else {
            out.set(hglrt::add__i64_i64(acc.value(), member.value()));
        }
    }

    static void stop(hgraph::DateTime now) {
        fold_events.push_back(FoldEvent{"stop", static_cast<i64>((now - hglrt_test::start) / 1us)});
    }
};

struct TimedFoldStep {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>> acc, Port<TS<i64>> member) {
        return hgraph::wire<TimedFoldStepNode>(wiring, acc, member);
    }
};

/// `fold_quotient`: wired only to captured `divisor` (ignores `acc` and
/// `member`) so a live step during an invalid-accumulator gap evaluates `12 // 0`.
struct FoldQuotientNode {
    static constexpr auto name = "test::fold_quotient";

    static void eval(hgraph::In<"divisor", TS<i64>> divisor, hgraph::Out<TS<i64>> out) {
        out.set(hglrt::floordiv__i64_i64(i64{12}, divisor.value()));
    }
};

struct FoldQuotient {
    using captures_type = hglrt::captures<Port<TS<i64>>>;

    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>>, Port<TS<i64>>,
                                 hgraph::Scalar<"captures", captures_type> captures) {
        return hgraph::wire<FoldQuotientNode>(wiring, std::get<0>(captures.value()));
    }
};

/// Replays a list of `i64` seeds, withdrawing when the cell holds `-1`.
Port<TS<i64>> seed_from(hgraph::Wiring& wiring, const Dense<i64>& commands) {
    return hgraph::wire<FoldSeed>(wiring, replayed(wiring, commands));
}

/// Replays `steps` one microsecond apart from `start`.
Port<Growing> list_from(hgraph::Wiring& wiring, std::vector<ListStep> steps) {
    Dense<i64> indices;
    indices.reserve(steps.size());
    for (std::size_t i = 0; i < steps.size(); ++i) {
        indices.push_back(static_cast<i64>(i));
    }
    active_list_steps = std::move(steps);
    return hgraph::wire<ReplayList>(wiring, replayed(wiring, indices));
}

/// Records the passive probe over `result` under `run_output`.
void record_probed(hgraph::Wiring& wiring, const Dense<i64>& probes, Port<TS<i64>> result) {
    auto sampled = hgraph::wire<ReadFold>(wiring, replayed(wiring, probes), result);
    hgraph::wire<hglrt_test::Record>(wiring, sampled, hglrt::str{hglrt::testing::run_output});
}

/// Helper to build a whole-list step.
ListStep whole(std::initializer_list<i64> values) {
    return ListStep{.whole = list<i64>(values)};
}

/// Helper to build a delta step updating or removing positions.
ListStep changed(list_delta<list<i64>> delta) {
    return ListStep{.whole = std::nullopt, .delta = std::move(delta)};
}

/// Helper to build a quiet step (empty delta).
ListStep quiet() {
    return ListStep{.whole = std::nullopt, .delta = list_delta<list<i64>>{}};
}

/// Drives a `PairBundle` so it can be valid with all children invalid (END-7).
struct BundleDriver {
    static constexpr auto name = "test::bundle_driver";

    static void eval(hgraph::In<"step", TS<i64>> step, hgraph::Out<PairBundle> out) {
        auto first = hglrt::child<0>(out);
        auto second = hglrt::child<1>(out);
        switch (step.value()) {
        case 0:
            first.set(i64{10});
            break;
        case 1:
            // Clear the only valid field; hgraph's bundle stays allocated/valid
            // while HGL `valid` (END-7) is false.
            hglrt::fn_invalidate(first);
            break;
        case 2:
            second.set(i64{20});
            break;
        default:
            break;
        }
    }
};

i64 bundle_combiner_calls = 0;

struct BundleCombinerNode {
    static constexpr auto name = "test::bundle_combiner";

    static void eval(hgraph::In<"acc", PairBundle> acc, hgraph::In<"member", TS<i64>> member,
                     hgraph::Out<PairBundle> out) {
        bundle_combiner_calls += 1;
        auto a0 = hglrt::child<0>(acc);
        auto a1 = hglrt::child<1>(acc);
        if (hglrt::fn_valid(a0)) {
            hglrt::child<0>(out).set(hglrt::endpoint_read<TS<i64>>::delta(a0) + member.value());
        } else if (hglrt::fn_valid(a1)) {
            hglrt::child<1>(out).set(hglrt::endpoint_read<TS<i64>>::delta(a1) + member.value());
        }
    }
};

struct BundleCombiner {
    static Port<PairBundle> compose(hgraph::Wiring& wiring, Port<PairBundle> acc, Port<TS<i64>> member) {
        return hgraph::wire<BundleCombinerNode>(wiring, acc, member);
    }
};

/// Records HGL `valid` and payload of a `PairBundle` on each `probe` tick.
struct ReadBundleProbe {
    static constexpr auto name = "test::read_bundle_probe";

    static void eval(hgraph::In<"probe", TS<i64>> probe,
                     hgraph::In<"value", PairBundle, hgraph::InputActivity::Passive,
                                hgraph::InputValidity::Unchecked>
                         value,
                     hgraph::Out<TS<i64>> out) {
        if (!probe.modified()) {
            return;
        }
        if (!hglrt::fn_valid(value)) {
            out.set(i64{-1});
            return;
        }
        auto f0 = hglrt::child<0>(value);
        auto f1 = hglrt::child<1>(value);
        out.set(hglrt::fn_valid(f0) ? hglrt::endpoint_read<TS<i64>>::delta(f0)
                                    : hglrt::endpoint_read<TS<i64>>::delta(f1));
    }
};

/// Drives a nullable `i64?` source: `-2` invalidates, `-1` publishes `null`,
/// anything else publishes that integer.
struct NullableDriver {
    static constexpr auto name = "test::nullable_driver";

    static void eval(hgraph::In<"step", TS<i64>> step, hgraph::Out<Nullable> out) {
        if (step.value() == -2) {
            hglrt::fn_invalidate(out);
        } else if (step.value() == -1) {
            hglrt::publish_nullable(out, std::optional<i64>{});
        } else {
            hglrt::publish_nullable(out, std::optional<i64>{step.value()});
        }
    }
};

/// Drives a growing `list<i64?>` with one element: `-2` removes position 0,
/// `-1` publishes `null` at position 0, anything else publishes that integer.
struct NullableListDriver {
    static constexpr auto name = "test::nullable_list_driver";

    static void eval(hgraph::In<"step", TS<i64>> step, hgraph::Out<GrowingNullable> out) {
        if (step.value() == -2) {
            hglrt::publish(out, list_delta<list<std::optional<i64>>>{.removed = {0}});
        } else if (step.value() == -1) {
            hglrt::publish(out, list<std::optional<i64>>{std::nullopt});
        } else {
            hglrt::publish(out, list<std::optional<i64>>{step.value()});
        }
    }
};

/// Returns `100` when both `acc` and `member` are present `null`, `200 + member`
/// when `acc` is `null` and `member` holds a value, else `acc + member`.
struct NullableCombinerNode {
    static constexpr auto name = "test::nullable_combiner";

    static void eval(hgraph::In<"acc", Nullable> acc, hgraph::In<"member", Nullable> member,
                     hgraph::Out<Nullable> out) {
        const auto a = hglrt::nullable_value(acc);
        const auto m = hglrt::nullable_value(member);
        if (!a.has_value() && !m.has_value()) {
            hglrt::publish_nullable(out, std::optional<i64>{100});
        } else if (!a.has_value()) {
            hglrt::publish_nullable(out, std::optional<i64>{200 + *m});
        } else if (!m.has_value()) {
            hglrt::publish_nullable(out, std::optional<i64>{*a + 1000});
        } else {
            hglrt::publish_nullable(out, std::optional<i64>{*a + *m});
        }
    }
};

struct NullableCombiner {
    static Port<Nullable> compose(hgraph::Wiring& wiring, Port<Nullable> acc, Port<Nullable> member) {
        return hgraph::wire<NullableCombinerNode>(wiring, acc, member);
    }
};

/// Records a nullable endpoint passively: `-1` when invalid, `-2` when null,
/// else the held integer.
struct ReadNullableProbe {
    static constexpr auto name = "test::read_nullable_probe";

    static void eval(hgraph::In<"probe", TS<i64>> probe,
                     hgraph::In<"value", Nullable, hgraph::InputActivity::Passive,
                                hgraph::InputValidity::Unchecked>
                         value,
                     hgraph::Out<TS<i64>> out) {
        if (!probe.modified()) {
            return;
        }
        if (!hglrt::fn_valid(value)) {
            out.set(i64{-1});
            return;
        }
        const auto held = hglrt::nullable_value(value);
        out.set(held.has_value() ? *held : i64{-2});
    }
};

/// A node can distinguish a published null from an invalid input (RED-2).
struct AppendOptional {
    static void eval(hgraph::In<"acc", TS<i64>> acc, hgraph::In<"digit", Nullable> digit,
                     hgraph::Out<TS<i64>> out) {
        out.set(acc.value() * 10 + hglrt::nullable_value(digit).value_or(5));
    }
};

struct FoldOptional {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>> acc, Port<Nullable> member) {
        return hgraph::wire<AppendOptional>(wiring, acc, member);
    }
};

std::vector<std::tuple<i64, bool>> selection_ticks;

/// Records every Boolean publication, including repeated values.
struct RecordBoolGlobal {
    static constexpr auto name = "test::record_bool_global";

    static void eval(hgraph::In<"input", TS<hgraph::Bool>> input, hgraph::DateTime now) {
        if (input.valid() && input.modified()) {
            selection_ticks.emplace_back(static_cast<i64>((now - start) / 1us), input.value());
        }
    }
};

} // namespace

TEST_CASE("RED-2, RED-5: latest stops on seed withdrawal with active or quiet member and re-enters") {
    // Active member during withdrawal (#2058 reproducer).
    const auto active = [](hgraph::Wiring& wiring, datetime) {
        auto items = list_from(wiring, {whole({2}), whole({3}), whole({7}), whole({9}), quiet()});
        auto seed = seed_from(wiring, Dense<i64>{-1, 1, -1, std::nullopt, 1});
        auto folded = hglrt::ordered_list_reduce<Latest>(wiring, items, seed);
        record_probed(wiring, Dense<i64>{0, 1, 2, 3, 4}, folded);
    };
    CHECK(hglrt::testing::evaluate<i64>(active).entries ==
          Recorded<i64>{{start + 0us, -1},
                        {start + 1us, 3},
                        {start + 2us, -1},
                        {start + 3us, -1},
                        {start + 4us, 9}});

    const auto active_raw = [](hgraph::Wiring& wiring, datetime) {
        auto items = list_from(wiring, {whole({2}), whole({3}), whole({7}), whole({9}), quiet()});
        auto seed = seed_from(wiring, Dense<i64>{-1, 1, -1, std::nullopt, 1});
        auto folded = hglrt::ordered_list_reduce<Latest>(wiring, items, seed);
        hgraph::wire<hglrt_test::Record>(wiring, folded, hglrt::str{hglrt::testing::run_output});
    };
    CHECK(hglrt::testing::evaluate<i64>(active_raw).entries ==
          Recorded<i64>{{start + 1us, 3}, {start + 4us, 9}});

    // Quiet member at withdrawal (2us) still stops the step and invalidates.
    const auto quiet_member = [](hgraph::Wiring& wiring, datetime) {
        auto items = list_from(wiring, {whole({2}), whole({3}), quiet(), whole({9}), quiet()});
        auto seed = seed_from(wiring, Dense<i64>{-1, 1, -1, std::nullopt, 1});
        auto folded = hglrt::ordered_list_reduce<Latest>(wiring, items, seed);
        record_probed(wiring, Dense<i64>{0, 1, 2, 3, 4}, folded);
    };
    CHECK(hglrt::testing::evaluate<i64>(quiet_member).entries ==
          Recorded<i64>{{start + 0us, -1},
                        {start + 1us, 3},
                        {start + 2us, -1},
                        {start + 3us, -1},
                        {start + 4us, 9}});

    // Held value through gap: member stays 3 while seed withdraws and returns.
    const auto held = [](hgraph::Wiring& wiring, datetime) {
        auto items = list_from(wiring, {whole({3}), quiet(), quiet(), quiet()});
        auto seed = seed_from(wiring, Dense<i64>{-1, 1, -1, 1});
        auto folded = hglrt::ordered_list_reduce<Latest>(wiring, items, seed);
        record_probed(wiring, Dense<i64>{0, 1, 2, 3}, folded);
    };
    CHECK(hglrt::testing::evaluate<i64>(held).entries ==
          Recorded<i64>{{start + 0us, -1}, {start + 1us, 3}, {start + 2us, -1}, {start + 3us, 3}});
}

TEST_CASE("RED-2, RED-5: losing the seed stops and restarts every stateful ordered step") {
    fold_events.clear();
    const auto entry = [](hgraph::Wiring& wiring, datetime) {
        auto items = list_from(wiring, {whole({2, 3}), quiet(), quiet(), quiet()});
        auto seed = seed_from(wiring, Dense<i64>{1, 1, -1, 1});
        auto folded = hglrt::ordered_list_reduce<FoldDigit>(wiring, items, seed);
        record_probed(wiring, Dense<i64>{0, 1, 2, 3}, folded);
    };
    // 0us: 134, 1us: 145, 2us: invalid (-1), 3us: both steps restart -> 134.
    CHECK(hglrt::testing::evaluate<i64>(entry).entries ==
          Recorded<i64>{{start + 0us, 134},
                        {start + 1us, 145},
                        {start + 2us, -1},
                        {start + 3us, 134}});
    // Both steps stopped at 2us when the seed disappeared.
    const auto stops_at_2 =
        std::count_if(fold_events.begin(), fold_events.end(),
                      [](const FoldEvent& e) { return e.kind == "stop" && e.at_us == 2; });
    CHECK(stops_at_2 == 2);
}

TEST_CASE("RED-2, RED-5: intermediate self-invalidation restarts only the suffix") {
    fold_events.clear();
    const auto entry = [](hgraph::Wiring& wiring, datetime) {
        auto items = list_from(
            wiring,
            {whole({2, 3}), changed({.updated = {{0, -1}}}), changed({.updated = {{0, 2}}})});
        auto seed = seed_from(wiring, Dense<i64>{1, std::nullopt, std::nullopt});
        auto folded = hglrt::ordered_list_reduce<FoldDigit>(wiring, items, seed);
        record_probed(wiring, Dense<i64>{0, 1, 2}, folded);
    };
    // 0us: step0=13, step1=134. 1us: step0 visit 2 invalidates -> step1 stops.
    // 2us: step0 visit 3 emits 15 -> fresh step1 visit 1 emits 154 (not 155).
    CHECK(hglrt::testing::evaluate<i64>(entry).entries ==
          Recorded<i64>{{start + 0us, 134}, {start + 1us, -1}, {start + 2us, 154}});
    const auto stops_at_1 =
        std::count_if(fold_events.begin(), fold_events.end(),
                      [](const FoldEvent& e) { return e.kind == "stop" && e.at_us == 1; });
    CHECK(stops_at_1 == 1);
}

TEST_CASE("RED-2, RED-5: a vacant position forwards a valid accumulator and keeps later steps live") {
    fold_events.clear();
    const auto entry = [](hgraph::Wiring& wiring, datetime) {
        auto items = list_from(
            wiring,
            {whole({2, 3, 4}), changed({.removed = {1}}), changed({.updated = {{1, 3}}})});
        auto seed = seed_from(wiring, Dense<i64>{1, std::nullopt, std::nullopt});
        auto folded = hglrt::ordered_list_reduce<FoldDigit>(wiring, items, seed);
        record_probed(wiring, Dense<i64>{0, 1, 2}, folded);
    };
    // 0us: 1345, 1us: step1 stops & forwards 13 so step2 runs visit 2 -> 136,
    // 2us: step1 restarts (visit 1 -> 134) and step2 runs visit 3 -> 1347.
    CHECK(hglrt::testing::evaluate<i64>(entry).entries ==
          Recorded<i64>{{start + 0us, 1345}, {start + 1us, 136}, {start + 2us, 1347}});
    const auto stops_at_1 =
        std::count_if(fold_events.begin(), fold_events.end(),
                      [](const FoldEvent& e) { return e.kind == "stop" && e.at_us == 1; });
    CHECK(stops_at_1 == 1);
}

TEST_CASE("RED-2, RED-5: a restarted ordered step runs only its new scheduled wake") {
    fold_events.clear();
    const auto entry = [](hgraph::Wiring& wiring, datetime) {
        auto items = list_from(wiring, {whole({2}), quiet(), quiet(), quiet()});
        auto seed = seed_from(wiring, Dense<i64>{1, -1, std::nullopt, 1});
        auto folded = hglrt::ordered_list_reduce<TimedFoldStep>(wiring, items, seed);
        hgraph::wire<hglrt_test::Record>(wiring, folded, hglrt::str{hglrt::testing::run_output});
    };
    CHECK(hglrt::testing::evaluate<i64>(entry).entries ==
          Recorded<i64>{{start + 0us, 3}, {start + 3us, 3}, {start + 5us, 90}});
    CHECK(std::none_of(fold_events.begin(), fold_events.end(),
                       [](const FoldEvent& e) { return e.at_us == 2; }));
    CHECK(std::count_if(fold_events.begin(), fold_events.end(),
                        [](const FoldEvent& e) { return e.kind == "wake" && e.at_us == 5; }) == 1);
    CHECK(std::count_if(fold_events.begin(), fold_events.end(),
                        [](const FoldEvent& e) { return e.kind == "start"; }) == 2);
    CHECK(std::count_if(fold_events.begin(), fold_events.end(),
                        [](const FoldEvent& e) { return e.kind == "stop" && e.at_us == 1; }) == 1);
}

TEST_CASE("RED-2, RED-5, FN-14: a captured divisor evaluates only while the step is live") {
    const auto live_fail = [](hgraph::Wiring& wiring, datetime) {
        auto items = list_from(wiring, {whole({2}), quiet()});
        auto seed = seed_from(wiring, Dense<i64>{1, std::nullopt});
        auto divisor = replayed(wiring, Dense<i64>{2, 0});
        auto folded = hglrt::ordered_list_reduce<FoldQuotient>(wiring, items, seed,
                                                               FoldQuotient::captures_type{divisor});
        hgraph::wire<hglrt_test::Record>(wiring, folded, hglrt::str{hglrt::testing::run_output});
    };
    CHECK(code_raised([&] { (void)hglrt::testing::evaluate<i64>(live_fail); }) ==
          std::optional<std::string>{"numeric.division_by_zero"});

    const auto gap_safe = [](hgraph::Wiring& wiring, datetime) {
        auto items = list_from(wiring, {whole({2}), quiet(), quiet(), quiet()});
        auto seed = seed_from(wiring, Dense<i64>{1, -1, std::nullopt, 1});
        auto divisor = replayed(wiring, Dense<i64>{2, std::nullopt, 0, 4});
        auto folded = hglrt::ordered_list_reduce<FoldQuotient>(wiring, items, seed,
                                                               FoldQuotient::captures_type{divisor});
        hgraph::wire<hglrt_test::Record>(wiring, folded, hglrt::str{hglrt::testing::run_output});
    };
    CHECK(hglrt::testing::evaluate<i64>(gap_safe).entries ==
          Recorded<i64>{{start + 0us, 6}, {start + 3us, 3}});
}

/// `fn(acc: i64, m: i64) => acc + m * scale + offset`, over two captures.
struct FoldScaledNode {
    static constexpr auto name = "test::fold_scaled";

    static void eval(hgraph::In<"acc", TS<i64>> acc, hgraph::In<"member", TS<i64>> member,
                     hgraph::In<"scale", TS<i64>> scale, hgraph::In<"offset", TS<i64>> offset,
                     hgraph::Out<TS<i64>> out) {
        out.set(acc.value() + member.value() * scale.value() + offset.value());
    }
};

struct FoldScaled {
    using captures_type = hglrt::captures<Port<TS<i64>>, Port<TS<i64>>>;

    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>> acc, Port<TS<i64>> member,
                                 hgraph::Scalar<"captures", captures_type> captures) {
        return hgraph::wire<FoldScaledNode>(wiring, acc, member, std::get<0>(captures.value()),
                                            std::get<1>(captures.value()));
    }
};

// FN-3, FN-14, RED-5: slots 0 and 3 denote one connection in this
// branch. Both registrations (step and present) must preserve that alias.
struct AliasedFold {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>> acc, Port<TS<i64>> member,
                                 hgraph::Scalar<"captures", FoldScaled::captures_type> captures) {
        const auto read = [&](auto scale) {
            return hglrt::shared_node<FoldScaledNode>(wiring, acc, member, scale, scale);
        };
        const auto left = read(std::get<0>(captures.value()));
        const auto right = read(std::get<1>(captures.value()));
        CHECK(left.erased().peered_node() == right.erased().peered_node());
        CHECK(left.erased().peered_node() != read(member).erased().peered_node());
        return left;
    }
};

struct AliasedBranch {
    static constexpr auto name = "test::aliased_branch";

    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>> scale, Port<Growing> items,
                                 Port<TS<i64>> seed, Port<TS<i64>> offset) {
        return hglrt::ordered_list_reduce<AliasedFold>(wiring, items, seed,
                                                       FoldScaled::captures_type{scale, offset});
    }
};

TEST_CASE("RED-5, FN-3: ordered steps inherit the enclosing branch's aliases") {
    hgraph::Wiring wiring;
    const auto items = list_from(wiring, {whole({1, 2})});
    const auto seed = seed_from(wiring, Dense<i64>{5});
    const auto scale = replayed(wiring, Dense<i64>{10});
    const std::array inputs{scale.erased(), items.erased(), seed.erased(), scale.erased()};
    (void)hglrt::compile_child<AliasedBranch>(wiring, hglrt::Calls::inputs(inputs));
}

/// A branch whose own inputs, at indices 0 and 3, its fold captures.
struct FoldBranch {
    static constexpr auto name = "test::fold_branch";

    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>> scale, Port<Growing> items,
                                 Port<TS<i64>> seed, Port<TS<i64>> offset) {
        return hglrt::ordered_list_reduce<FoldScaled>(wiring, items, seed,
                                                      FoldScaled::captures_type{scale, offset});
    }
};

TEST_CASE("RED-5, FN-14, CTRL-2: a fold in a branch captures the branch's own inputs") {
    const auto entry = [](hgraph::Wiring& wiring, datetime) {
        const auto items = list_from(wiring, {whole({1, 2}), quiet(), quiet()});
        const auto seed = seed_from(wiring, Dense<i64>{5});
        const auto scale = replayed(wiring, Dense<i64>{10, 20});
        const auto offset = replayed(wiring, Dense<i64>{100, std::nullopt, 200});
        const std::array inputs{scale.erased(), items.erased(), seed.erased(), offset.erased()};
        std::vector<hgraph::SwitchBranchGraph> branches;
        branches.push_back({hgraph::Value{i64{1}}, hgraph::compile_subgraph<FoldBranch>(wiring)});
        const Port<TS<i64>> folded{
            wiring, hgraph::compiled::switch_(wiring, replayed(wiring, Dense<i64>{1}).erased(), inputs,
                                              std::move(branches))};
        hgraph::wire<hglrt_test::Record>(wiring, folded, hglrt::str{hglrt::testing::run_output});
    };
    // 5 + 1 * scale + offset, then + 2 * scale + offset.
    CHECK(hglrt::testing::evaluate<i64>(entry).entries ==
          Recorded<i64>{{start + 0us, 235}, {start + 1us, 265}, {start + 2us, 465}});
}

/// `fn(acc: i64, m: i64) => m` where `whole` is present, else -1.
struct FoldPresentNode {
    static constexpr auto name = "test::fold_present";

    static void eval(hgraph::In<"member", TS<i64>> member,
                     hgraph::In<"whole", hgraph::REF<PairBundle>, hgraph::InputValidity::Unchecked> whole,
                     hgraph::Out<TS<i64>> out) {
        out.set(hglrt::fn_valid(whole) ? member.value() : i64{-1});
    }
};

struct FoldPresent {
    using captures_type = hglrt::captures<Port<hgraph::REF<PairBundle>>>;

    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>>, Port<TS<i64>> member,
                                 hgraph::Scalar<"captures", captures_type> captures) {
        return hgraph::wire<FoldPresentNode>(wiring, member, std::get<0>(captures.value()));
    }
};

TEST_CASE("RED-5, FN-14, EXPR-15, TIME-10: a fold captures the designation of separate connections") {
    const auto entry = [](hgraph::Wiring& wiring, datetime) {
        const auto items = list_from(wiring, {whole({1}), whole({2}), whole({3})});
        const auto seed = seed_from(wiring, Dense<i64>{5});
        // The parts tick after the step starts: the designation is there before.
        const Port<PairBundle> pair{
            wiring, hgraph::WiringPortRef::structural_source(
                        hgraph::schema_descriptor<PairBundle>::ts_meta(),
                        {replayed(wiring, Dense<i64>{std::nullopt, 7}).erased(),
                         replayed(wiring, Dense<i64>{std::nullopt, std::nullopt, 9}).erased()})};
        const auto folded = hglrt::ordered_list_reduce<FoldPresent>(
            wiring, items, seed, FoldPresent::captures_type{pair.as<hgraph::REF<PairBundle>>()});
        hgraph::wire<hglrt_test::Record>(wiring, folded, hglrt::str{hglrt::testing::run_output});
    };
    CHECK(hglrt::testing::evaluate<i64>(entry).entries ==
          Recorded<i64>{{start + 0us, 1}, {start + 1us, 2}, {start + 2us, 3}});
}

TEST_CASE("RED-2, END-7: a bundle accumulator with no valid fields stops the fold step") {
    bundle_combiner_calls = 0;
    const auto entry = [](hgraph::Wiring& wiring, datetime) {
        auto items = list_from(wiring, {whole({5}), quiet(), quiet()});
        auto seed = hgraph::wire<BundleDriver>(wiring, replayed(wiring, Dense<i64>{0, 1, 2}));
        auto folded = hglrt::ordered_list_reduce<BundleCombiner>(wiring, items, seed);
        auto sampled = hgraph::wire<ReadBundleProbe>(wiring, replayed(wiring, Dense<i64>{0, 1, 2}), folded);
        hgraph::wire<hglrt_test::Record>(wiring, sampled, hglrt::str{hglrt::testing::run_output});
    };
    // 0us: (10, _) + 5 -> 15; 1us: all fields invalid -> stop (-1); 2us: (_, 20) + 5 -> 25.
    CHECK(hglrt::testing::evaluate<i64>(entry).entries ==
          Recorded<i64>{{start + 0us, 15}, {start + 1us, -1}, {start + 2us, 25}});
    CHECK(bundle_combiner_calls == 2);
}

TEST_CASE("RED-2, TYPE-15: a published null satisfies HGL valid while invalidation stops the step") {
    const auto entry = [](hgraph::Wiring& wiring, datetime) {
        auto items = hgraph::wire<NullableListDriver>(wiring, replayed(wiring, Dense<i64>{-1, 3, -2, -1}));
        auto seed = hgraph::wire<NullableDriver>(
            wiring, replayed(wiring, Dense<i64>{-1, std::nullopt, std::nullopt, -2}));
        auto folded = hglrt::ordered_list_reduce<NullableCombiner>(wiring, items, seed);
        auto sampled =
            hgraph::wire<ReadNullableProbe>(wiring, replayed(wiring, Dense<i64>{0, 1, 2, 3}), folded);
        hgraph::wire<hglrt_test::Record>(wiring, sampled, hglrt::str{hglrt::testing::run_output});
    };
    // 0us: null + null -> 100; 1us: null + 3 -> 203; 2us: member removed -> forwards null (-2);
    // 3us: seed invalidated -> fold invalid (-1).
    CHECK(hglrt::testing::evaluate<i64>(entry).entries ==
          Recorded<i64>{{start + 0us, 100},
                        {start + 1us, 203},
                        {start + 2us, -2},
                        {start + 3us, -1}});
}

TEST_CASE("RED-2, RED-5: growth, withdrawal and return publish every nullable position") {
    const auto entry = [](hgraph::Wiring& wiring, datetime) {
        auto items = list_from(wiring, {changed({.updated = {{1, 3}}}), changed({.updated = {{0, 2}}}),
                                        changed({.removed = {1}}), changed({.removed = {0}}),
                                        changed({.updated = {{1, 4}}}), whole({8}), whole({})});
        auto seed = seed_from(wiring, Dense<i64>{1});
        auto folded = hglrt::nullable_list_reduce<FoldOptional, Nullable, false>(wiring, items, seed);
        record_probed(wiring, Dense<i64>{0, 1, 2, 3, 4, 5, 6}, folded);
    };
    CHECK(hglrt::testing::evaluate<i64>(entry).entries ==
          Recorded<i64>{{start, 153}, {start + 1us, 123}, {start + 2us, 125}, {start + 3us, 155},
                        {start + 4us, 154}, {start + 5us, 18}, {start + 6us, 1}});
}

TEST_CASE("RED-2, RED-3: only the empty tree follows zero and the first gap is a null seed") {
    const auto entry = [](hgraph::Wiring& wiring, datetime) {
        auto items = list_from(wiring, {whole({}), changed({.updated = {{1, 3}}}), changed({.updated = {{0, 2}}}),
                                        changed({.removed = {1}}), changed({.updated = {{1, 4}}}),
                                        whole({7}), whole({})});
        auto zero = hgraph::wire<NullableDriver>(wiring, replayed(wiring, Dense<i64>{9, 8}));
        auto tree = hglrt::nullable_list_reduce<NullableCombiner, Nullable, true>(wiring, items, zero);
        auto sampled = hgraph::wire<ReadNullableProbe>(wiring, replayed(wiring, Dense<i64>{0, 1, 2, 3, 4, 5, 6}), tree);
        hgraph::wire<hglrt_test::Record>(wiring, sampled, hglrt::str{hglrt::testing::run_output});
    };
    CHECK(hglrt::testing::evaluate<i64>(entry).entries ==
          Recorded<i64>{{start, 9}, {start + 1us, 203}, {start + 2us, 5}, {start + 3us, 1002},
                        {start + 4us, 6}, {start + 5us, 7}, {start + 6us, 8}});
}

TEST_CASE("RED-2, RED-6, RED-8: a null tree identity leaves an empty reduction invalid") {
    const auto entry = [](hgraph::Wiring& wiring, datetime) {
        auto items = list_from(wiring, {whole({})});
        auto zero = hgraph::wire<NullableDriver>(wiring, replayed(wiring, Dense<i64>{-1, 9, -1, 8}));
        auto tree = hglrt::nullable_list_reduce<NullableCombiner, Nullable, true>(wiring, items, zero);
        auto sampled = hgraph::wire<ReadNullableProbe>(wiring, replayed(wiring, Dense<i64>{0, 1, 2, 3}), tree);
        hgraph::wire<hglrt_test::Record>(wiring, sampled, hglrt::str{hglrt::testing::run_output});
    };
    // The probe distinguishes an invalid result (-1) from a published null (-2).
    CHECK(hglrt::testing::evaluate<i64>(entry).entries ==
          Recorded<i64>{{start, -1}, {start + 1us, 9}, {start + 2us, -1}, {start + 3us, 8}});
}

/// TIME-10: both lists publish once. Only the designation changes after that.
static Port<Growing> switched_lists(hgraph::Wiring& wiring, ListStep left, ListStep right) {
    active_list_steps = {std::move(left), std::move(right)};
    auto first = hgraph::wire<ReplayList>(wiring, replayed(wiring, Dense<i64>{0}));
    auto second = hgraph::wire<ReplayList>(wiring, replayed(wiring, Dense<i64>{1}));
    auto choice = hgraph::wire<hglrt_test::SelectCollection<Growing>>(
        wiring, replayed(wiring, Dense<i64>{1, 2, 1}), first, second);
    return choice.as<Growing>();
}

TEST_CASE("RED-2, RED-5, TIME-10: a shorter sampled list replaces a retained digit with a gap") {
    const auto entry = [](hgraph::Wiring& wiring, datetime) {
        auto items = switched_lists(wiring, whole({2, 3, 4}), changed({.updated = {{1, 9}}}));
        auto seed = seed_from(wiring, Dense<i64>{1});
        auto folded = hglrt::nullable_list_reduce<FoldOptional, Nullable, false>(wiring, items, seed);
        record_probed(wiring, Dense<i64>{0, 1, 2}, folded);
    };
    CHECK(hglrt::testing::evaluate<i64>(entry).entries ==
          Recorded<i64>{{start, 1234}, {start + 1us, 159}, {start + 2us, 1234}});
}

TEST_CASE("RED-2, RED-3, TIME-10: a sampled tree replaces a retained tail with a gap") {
    const auto entry = [](hgraph::Wiring& wiring, datetime) {
        auto items = switched_lists(wiring, whole({2, 3}), changed({.updated = {{0, 2}}, .size_modified = 2}));
        auto zero = hgraph::wire<NullableDriver>(wiring, replayed(wiring, Dense<i64>{9}));
        auto tree = hglrt::nullable_list_reduce<NullableCombiner, Nullable, true>(wiring, items, zero);
        auto sampled = hgraph::wire<ReadNullableProbe>(wiring, replayed(wiring, Dense<i64>{0, 1, 2}), tree);
        hgraph::wire<hglrt_test::Record>(wiring, sampled, hglrt::str{hglrt::testing::run_output});
    };
    CHECK(hglrt::testing::evaluate<i64>(entry).entries ==
          Recorded<i64>{{start, 5}, {start + 1us, 1002}, {start + 2us, 5}});
}

TEST_CASE("RED-3, TIME-10: switching between two leading gaps publishes the new head") {
    selection_ticks.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        auto items = switched_lists(wiring, changed({.updated = {{1, 3}}}), changed({.updated = {{1, 9}}}));
        auto zero = hgraph::wire<NullableDriver>(wiring, replayed(wiring, Dense<i64>{9}));
        using Head = hglrt::ordered_reduce_detail::TreeHead<TS<i64>, Nullable>;
        auto head = hgraph::wire<Head>(wiring, items, zero);
        auto gap = hgraph::wire<hglrt::CompareNull<Nullable, true>>(wiring, head);
        hgraph::wire<RecordBoolGlobal>(wiring, gap);
    });
    CHECK(selection_ticks == std::vector<std::tuple<i64, bool>>{{0, true}, {1, true}, {2, true}});
}

/// Writes position zero: `-1` a gap beside a held position one, `-2` a value
/// and its loss in one evaluation, anything else that value.
struct FirstPositionDriver {
    static constexpr auto name = "test::first_position_driver";

    static void eval(hgraph::In<"step", TS<i64>> step, hgraph::Out<Growing> out) {
        if (step.value() == -1) {
            hglrt::publish(out, list_delta<list<i64>>{.updated = {{1, 3}}});
            return;
        }
        auto first = out[0];
        first.set(step.value() == -2 ? i64{5} : step.value());
        if (step.value() == -2) {
            hglrt::fn_invalidate(first);
        }
    }
};

TEST_CASE("RED-2, RED-3, END-3: a first position given and lost in one cycle is a gap published again") {
    selection_ticks.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        auto items = hgraph::wire<FirstPositionDriver>(
            wiring, replayed(wiring, Dense<i64>{-1, -2, std::nullopt, 4, -2}));
        auto zero = hgraph::wire<NullableDriver>(wiring, replayed(wiring, Dense<i64>{9}));
        using Head = hglrt::ordered_reduce_detail::TreeHead<TS<i64>, Nullable>;
        auto head = hgraph::wire<Head>(wiring, items, zero);
        auto gap = hgraph::wire<hglrt::CompareNull<Nullable, true>>(wiring, head);
        hgraph::wire<RecordBoolGlobal>(wiring, gap);
    });
    // 1us: the head was null, and the loss is told although no value was held. 4us: 4 is lost.
    CHECK(selection_ticks ==
          std::vector<std::tuple<i64, bool>>{{0, true}, {1, true}, {3, false}, {4, true}});
}

TEST_CASE("RED-3, TIME-10, CTRL-13: a first position lost as the fold moves to its list is a gap") {
    selection_ticks.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        active_list_steps = {whole({2, 3}), whole({4, 6}), changed({.removed = {0}})};
        auto left = hgraph::wire<ReplayList>(wiring, replayed(wiring, Dense<i64>{0}));
        auto right = hgraph::wire<ReplayList>(wiring, replayed(wiring, Dense<i64>{1, 2}));
        auto items = hgraph::wire<hglrt_test::SelectCollection<Growing>>(
            wiring, replayed(wiring, Dense<i64>{1, 2, 1}), left, right);
        auto zero = hgraph::wire<NullableDriver>(wiring, replayed(wiring, Dense<i64>{9}));
        using Head = hglrt::ordered_reduce_detail::TreeHead<TS<i64>, Nullable>;
        auto head = hgraph::wire<Head>(wiring, items.as<Growing>(), zero);
        auto gap = hgraph::wire<hglrt::CompareNull<Nullable, true>>(wiring, head);
        hgraph::wire<RecordBoolGlobal>(wiring, gap);
    });
    CHECK(selection_ticks == std::vector<std::tuple<i64, bool>>{{0, false}, {1, true}, {2, false}});
}

TEST_CASE("RED-2: MemberPresent emits only when selection changes") {
    selection_ticks.clear();
    const auto acc_flips = [](hgraph::Wiring& wiring, datetime) {
        auto acc = seed_from(wiring, Dense<i64>{-1, -1, 1, 2, -1, -1, 1});
        auto member = replayed(wiring, Dense<i64>{2, 3, 4, 5, 6, 7, 8});
        auto present = hgraph::wire<hglrt::ordered_reduce_detail::MemberPresent<TS<i64>, TS<i64>>>(
            wiring, acc, member);
        hgraph::wire<RecordBoolGlobal>(wiring, present);
    };
    (void)hglrt::testing::run(acc_flips);
    CHECK(selection_ticks ==
          std::vector<std::tuple<i64, bool>>{{0, false}, {2, true}, {4, false}, {6, true}});

    selection_ticks.clear();
    const auto member_flips = [](hgraph::Wiring& wiring, datetime) {
        auto acc = seed_from(wiring, Dense<i64>{1, 2, 3, 4});
        auto member = seed_from(wiring, Dense<i64>{-1, 5, 6, -1});
        auto present = hgraph::wire<hglrt::ordered_reduce_detail::MemberPresent<TS<i64>, TS<i64>>>(
            wiring, acc, member);
        hgraph::wire<RecordBoolGlobal>(wiring, present);
    };
    (void)hglrt::testing::run(member_flips);
    CHECK(selection_ticks == std::vector<std::tuple<i64, bool>>{{0, false}, {1, true}, {3, false}});
}

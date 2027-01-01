// Unit tests of core's operations on an endpoint (endpoints.h), on nodes
// written by hand as the compiler writes them, with hgraph's front end for
// generated code alone, each run in an hgraph graph in simulation. Each node
// keeps what it saw in a list of the test's, which the test then reads.
#include "core_nodes.h"

#include <hglrt/endpoints.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <chrono>
#include <optional>
#include <stdexcept>
#include <string>
#include <type_traits>
#include <utility>
#include <vector>

namespace {

using hglrt::datetime;
using hglrt::i64;
using hglrt::testing::Dense;
using namespace std::chrono_literals;

using hglrt_test::start;

using hglrt_test::replayed;

/// What a node saw of an endpoint in one evaluation: the evaluation's time,
/// and `valid`, `modified`, `delta_value` where it has a delta, and
/// `last_modified` of the endpoint.
template <class Delta>
struct Seen {
    datetime at;
    bool valid;
    bool modified;
    std::optional<Delta> delta;
    std::optional<datetime> last_modified;

    friend bool operator==(const Seen&, const Seen&) = default;
};

/// The code of the HGL failure `call` raises, or none.
template <class Call>
std::optional<std::string> code_raised(Call&& call) {
    try {
        call();
    } catch (const hglrt::Failure& failure) {
        return failure.error().code.value_or("(no code)");
    }
    return std::nullopt;
}

/// What `endpoint` shows at `at`. Its delta is read in both forms (ERR-14):
/// where the place takes a `result`, `ok` of the delta or an `err` coded
/// `value.unset_read`, and elsewhere the delta, or a failure of that code.
template <class E>
auto seen_of(datetime at, const E& endpoint) {
    using Delta = hglrt::endpoint_delta_t<E>;
    const hglrt::result<Delta> checked = hglrt::fn_delta_value_checked(endpoint);
    std::optional<Delta> delta;
    if (checked.has_value()) {
        delta = *checked;
        CHECK(hglrt::fn_delta_value(endpoint) == *checked);
    } else {
        CHECK(checked.error().code == "value.unset_read");
        CHECK(code_raised([&] { (void)hglrt::fn_delta_value(endpoint); }) == "value.unset_read");
    }
    return Seen<Delta>{at, hglrt::fn_valid(endpoint), hglrt::fn_modified(endpoint), delta,
                       hglrt::fn_last_modified(endpoint)};
}

std::vector<Seen<i64>> watched_seen;

/// `fn watch(probe: i64, watched: i64) { when valid([]) { ... } }`: reads
/// its input `watched` in each evaluation, whichever input woke it.
struct Watch {
    static constexpr auto name = "test::watch";

    static void eval(hgraph::In<"probe", hgraph::TS<i64>, hgraph::InputValidity::Unchecked>,
                     hgraph::In<"watched", hgraph::TS<i64>, hgraph::InputValidity::Unchecked> watched,
                     hgraph::DateTime now) {
        watched_seen.push_back(seen_of(now, watched));
    }
};

TEST_CASE("a scalar's publication, silence and equal publication (END-1, END-2, END-3, END-6)") {
    watched_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<Watch>(wiring, replayed(wiring, Dense<i64>{1, 1, 1, 1, 1}),
                            replayed(wiring, Dense<i64>{std::nullopt, 0, std::nullopt, 0, std::nullopt}));
    });
    // END-1: "A scalar publication makes the endpoint valid and retains its
    // payload, including false, zero". END-2: an equal publication is
    // modified; "An idle cycle leaves the endpoint unmodified". END-6:
    // "Silence preserves that time and an equal publication supplies its
    // own time".
    CHECK(watched_seen == std::vector<Seen<i64>>{
                              {start, false, false, std::nullopt, std::nullopt},
                              {start + 1us, true, true, 0, start + 1us},
                              {start + 2us, true, false, std::nullopt, start + 1us},
                              {start + 3us, true, true, 0, start + 3us},
                              {start + 4us, true, false, std::nullopt, start + 3us},
                          });
}

/// `delta<i64?>`: what an `i64?` endpoint published, a null among them.
using NullableDelta = hglrt::delta_t<std::optional<i64>>;

std::vector<Seen<NullableDelta>> nullable_seen;
std::vector<NullableDelta> nullable_published;

/// `fn publish_nullable(command: i64) -> i64? { when { if command == 0 {
/// return null }; return command } }`, which reads its own result's delta
/// after it publishes (`delta_value(out)`).
struct PublishNullable {
    static constexpr auto name = "test::publish_nullable";

    static void eval(hgraph::In<"command", hgraph::TS<i64>> command,
                     hgraph::Out<hgraph::TS<hgraph::Optional<i64>>> out) {
        if (command.value() == 0) {
            hglrt::publish(out, std::nullopt);
        } else {
            hglrt::publish(out, command.value());
        }
        // TIME-1, TYPE-15, ERR-14: a published null is a successful read.
        const auto read = hglrt::checked_whole<hglrt::read_as::result>(out);
        REQUIRE(read.has_value());
        CHECK(*read == hglrt::checked_whole(out));
        CHECK(read->has_value() == (command.value() != 0));
        nullable_published.push_back(hglrt::fn_delta_value(out));
    }
};

/// `fn read_nullable(watched: i64?) { when { ... } }`.
struct ReadNullable {
    static constexpr auto name = "test::read_nullable";

    static void eval(hgraph::In<"watched", hgraph::TS<hgraph::Optional<i64>>> watched, hgraph::DateTime now) {
        nullable_seen.push_back(seen_of(now, watched));
    }
};

TEST_CASE("a nullable scalar's published null is its delta, and no absent one (END-3)") {
    nullable_seen.clear();
    nullable_published.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<ReadNullable>(
            wiring, hgraph::wire<PublishNullable>(wiring, replayed(wiring, Dense<i64>{0, 7, 0})));
    });
    const NullableDelta null{};
    CHECK(nullable_published == std::vector<NullableDelta>{null, 7, null});
    // "a published null is `delta<i64?>()` for an `i64?` endpoint, and is no
    // absent delta"; END-6: "A publication with a null payload has a
    // timestamp".
    CHECK(nullable_seen == std::vector<Seen<NullableDelta>>{
                               {start, true, true, null, start},
                               {start + 1us, true, true, 7, start + 1us},
                               {start + 2us, true, true, null, start + 2us},
                           });
}

/// TYPE-16b, TYPE-15: a delta<i64?> carrying null is a present value of
/// delta<i64?>?. Only a null of the outer optional clears that payload.
struct PublishOptionalDelta {
    static constexpr auto name = "test::publish_optional_delta";
    static inline int evaluations = 0;

    static void eval(hgraph::In<"command", hgraph::TS<i64>> command,
                     hgraph::Out<hgraph::TS<hgraph::Optional<NullableDelta>>> out) {
        if (command.value() == 0) {
            hglrt::publish(out, NullableDelta{});
            const auto held = hglrt::checked_whole(out);
            REQUIRE(held.has_value());
            CHECK_FALSE(held->value.has_value());
        } else {
            hglrt::publish(out, std::nullopt);
            CHECK_FALSE(hglrt::checked_whole(out).has_value());
        }
        ++evaluations;
    }
};

/// A reader, without which the graph has no use for the writer.
struct ReadOptionalDelta {
    static constexpr auto name = "test::read_optional_delta";
    static inline int wakes = 0;

    static void eval(hgraph::In<"value", hgraph::TS<hgraph::Optional<NullableDelta>>>) { ++wakes; }
};

TEST_CASE("a nullable delta can be the payload of a nullable endpoint (TYPE-16b, TYPE-15)") {
    PublishOptionalDelta::evaluations = 0;
    ReadOptionalDelta::wakes = 0;
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<ReadOptionalDelta>(
            wiring, hgraph::wire<PublishOptionalDelta>(wiring, replayed(wiring, Dense<i64>{0, 1})));
    });
    CHECK(PublishOptionalDelta::evaluations == 2);
    CHECK(ReadOptionalDelta::wakes == 2);
}

/// What `produce` saw of its own result after both its actions, where it
/// took two.
struct Produced {
    datetime at;
    bool valid;
    bool modified;

    friend bool operator==(const Produced&, const Produced&) = default;
};

std::vector<Produced> produced;
std::vector<Seen<i64>> invalidated_seen;

/// `fn produce(command: i64) -> i64 { inject out; when { ... } }`: 0
/// invalidates its result, 2 publishes 2 and then invalidates it, 3
/// invalidates it and then writes 3, which fails, any other value publishes it.
struct Produce {
    static constexpr auto name = "test::produce";

    static void eval(hgraph::In<"command", hgraph::TS<i64>> command, hgraph::Out<hgraph::TS<i64>> out,
                     hgraph::DateTime now) {
        const i64 value = command.value();
        if (value == 0) {
            hglrt::fn_invalidate(out);
            return;
        }
        if (value == 2) {
            out.set(value);
            hglrt::fn_invalidate(out);
        } else if (value == 3) {
            hglrt::Invalidation invalidated;
            invalidated.mark();
            hglrt::fn_invalidate(out);
            CHECK(code_raised([&] { out.set(invalidated.admit(out, value)); }) ==
                  hglrt::codes::write_after_invalidate);
        } else {
            out.set(value);
            return;
        }
        produced.push_back(Produced{now, hglrt::fn_valid(out), hglrt::fn_modified(out)});
    }
};

/// `fn watch(input: i64) { when valid([]) { ... } }`.
struct WatchAlone {
    static constexpr auto name = "test::watch_alone";

    static void eval(hgraph::In<"input", hgraph::TS<i64>, hgraph::InputValidity::Unchecked> input,
                     hgraph::DateTime now) {
        invalidated_seen.push_back(seen_of(now, input));
    }
};

TEST_CASE("invalidation clears an endpoint and wakes its reader once (END-4, END-6)") {
    produced.clear();
    invalidated_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<WatchAlone>(
            wiring, hgraph::wire<Produce>(wiring, replayed(wiring, Dense<i64>{7, 0, 0, 7, 2, 3})));
    });
    // END-4: a write and then an invalidate leaves the endpoint not valid,
    // and a write after an invalidate fails before it publishes (TIME-7).
    CHECK(produced == std::vector<Produced>{{start + 4us, false, false}, {start + 5us, false, false}});
    // "The transition to invalid notifies active subscribers ... An explicit
    // `modified(input)` guard is false on that transition ... Repeated
    // invalidation while invalid is silent"; END-6: `last_modified` "returns
    // null while the endpoint is invalid".
    CHECK(invalidated_seen == std::vector<Seen<i64>>{
                                  {start, true, true, 7, start},
                                  {start + 1us, false, false, std::nullopt, std::nullopt},
                                  {start + 3us, true, true, 7, start + 3us},
                                  {start + 4us, false, false, std::nullopt, std::nullopt},
                              });
}

/// One output endpoint of an `i64`, with what `lend` asks of it and no graph:
/// whether it holds a value.
struct OutputDouble {
    using schema = hgraph::TS<i64>;

    struct Mutation {
        bool* valid;
        bool invalidate() const { return std::exchange(*valid, false); }
    };

    bool* held;

    [[nodiscard]] bool valid() const { return *held; }
    [[nodiscard]] datetime evaluation_time() const { return start; }
    [[nodiscard]] Mutation begin_mutation(datetime) const { return Mutation{held}; }
    void set(i64) const { *held = true; }
};

/// Lends `out`, a result or the evaluation that holds its writes, to a call before and
/// after `invalidate(out)`. `write` gives it a value.
template <class E, class W>
void check_lend(E& out, W write) {
    hglrt::Invalidation invalidated;
    // Before an invalidate a call may write it.
    CHECK_FALSE(code_raised([&] { invalidated.lend(out, [&] { write(out, 7); }); }).has_value());
    CHECK(hglrt::fn_valid(out));
    invalidated.mark();
    hglrt::fn_invalidate(out);
    // One that leaves it as it is gives what it gives.
    CHECK(invalidated.lend(out, [&] { return hglrt::fn_valid(out); }) == false);
    // One that wrote it fails, and the result stays not valid.
    CHECK(code_raised([&] { invalidated.lend(out, [&] { write(out, 8); }); }) == hglrt::codes::write_after_invalidate);
    CHECK_FALSE(hglrt::fn_valid(out));
}

TEST_CASE("a call that takes an invalidated result fails where it wrote it (TIME-7, END-4, END-5, FN-15)") {
    bool held = true;
    const OutputDouble out{&held};
    SUBCASE("written directly") {
        check_lend(out, [](const auto& to, i64 value) { to.set(value); });
        CHECK_FALSE(held);
    }
    SUBCASE("held by the evaluation") {
        hglrt::WholeEvaluation<OutputDouble> staged{out};
        check_lend(staged, [](auto& to, i64 value) { hglrt::publish(to, value); });
        // The evaluation has not ended, so the result is as it was.
        CHECK(held);
    }
}

TEST_CASE("a lent call that writes an invalidated result and fails leaves it not valid (TIME-7, FN-15, ERR-8)") {
    bool held = false;
    const OutputDouble out{&held};
    hglrt::Invalidation invalidated;
    const auto write_and_fail = [&] {
        out.set(8);
        throw std::runtime_error("the native failed");
    };
    // Before an invalidate the write stays, as any before a failure does.
    CHECK_THROWS_AS(invalidated.lend(out, write_and_fail), std::runtime_error);
    CHECK(held);
    invalidated.mark();
    hglrt::fn_invalidate(out);
    // After it the call's own failure is passed on, and its write is not kept.
    CHECK_THROWS_AS(invalidated.lend(out, write_and_fail), std::runtime_error);
    CHECK_FALSE(held);
}

/// A valid output that fails where it is invalidated, and counts how often it was asked.
struct StuckOutput {
    using schema = hgraph::TS<i64>;

    struct Mutation {
        int* asked;
        bool invalidate() const {
            ++*asked;
            throw std::logic_error("the clearing failed");
        }
    };

    int* asked;

    [[nodiscard]] bool valid() const { return true; }
    [[nodiscard]] datetime evaluation_time() const { return start; }
    [[nodiscard]] Mutation begin_mutation(datetime) const { return Mutation{asked}; }
};

TEST_CASE("a failure to clear a lent result does not replace the call's own (FN-15, ERR-8)") {
    int asked = 0;
    const StuckOutput out{&asked};
    hglrt::Invalidation invalidated;
    invalidated.mark();
    SUBCASE("the call fails") {
        CHECK_THROWS_AS(invalidated.lend(out, [] { throw std::runtime_error("the native failed"); }),
                        std::runtime_error);
    }
    SUBCASE("the call returns") {
        CHECK_THROWS_AS(invalidated.lend(out, [] {}), std::logic_error);
    }
    // Either way the result is cleared in one place alone.
    CHECK(asked == 1);
}

TEST_CASE("any designation counts as a value of an invalidated ref result (TIME-7, FN-16)") {
    hglrt::Invalidation invalidated;
    CHECK_FALSE(code_raised([&] { invalidated.designate(); }).has_value());
    invalidated.mark();
    CHECK(code_raised([&] { invalidated.designate(); }) == hglrt::codes::write_after_invalidate);
}

/// What `toggle` saw in one evaluation: its time, whether `data` was active
/// as it began, whether it was modified, and whether it was active as it
/// ended.
struct Toggled {
    datetime at;
    bool active_before;
    bool modified;
    bool active_after;

    friend bool operator==(const Toggled&, const Toggled&) = default;
};

std::vector<Toggled> toggled;

/// `fn toggle(probe: i64, data: i64) { when valid([]) { ... } }`: a probe
/// of 1 passivates `data`, one of 2 activates it.
struct Toggle {
    static constexpr auto name = "test::toggle";

    static void eval(hgraph::In<"probe", hgraph::TS<i64>, hgraph::InputValidity::Unchecked> probe,
                     hgraph::In<"data", hgraph::TS<i64>, hgraph::InputValidity::Unchecked> data,
                     hgraph::DateTime now) {
        const bool before = hglrt::fn_is_active(data);
        if (hglrt::fn_modified(probe) && probe.value() == 1) {
            hglrt::fn_passivate(data);
        }
        if (hglrt::fn_modified(probe) && probe.value() == 2) {
            hglrt::fn_activate(data);
        }
        toggled.push_back(Toggled{now, before, hglrt::fn_modified(data), hglrt::fn_is_active(data)});
    }
};

TEST_CASE("a passive input wakes no node and is read as an active one (END-5, TIME-3)") {
    toggled.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<Toggle>(wiring, replayed(wiring, Dense<i64>{std::nullopt, 1, std::nullopt, 2}),
                             replayed(wiring, Dense<i64>{5, 6, 7, 8, 9}));
    });
    // TIME-3: "Passivating an input removes it as a wake source. If a probe
    // wakes the node in a cycle when passive `data` publishes, `when
    // modified(data)` matches."
    CHECK(toggled == std::vector<Toggled>{
                         {start, true, true, true},
                         {start + 1us, true, true, false},
                         {start + 3us, false, true, true},
                         {start + 4us, true, true, true},
                     });
}

template <class E>
concept takes_all_valid = requires(const E& endpoint) { hglrt::fn_all_valid(endpoint); };
template <class E>
concept takes_delta_value = requires(const E& endpoint) { hglrt::fn_delta_value(endpoint); };
template <class E>
concept takes_activate = requires(E& endpoint) { hglrt::fn_activate(endpoint); };
template <class E>
concept takes_invalidate = requires(const E& endpoint) { hglrt::fn_invalidate(endpoint); };

using Input = hgraph::In<"x", hgraph::TS<i64>>;
using Output = hgraph::Out<hgraph::TS<i64>>;

// TIME-9: "`all_valid` takes only a collection or a window", and a scalar
// has no `endpoint_read::all_valid`.
static_assert(!takes_all_valid<Input>);
static_assert(takes_delta_value<Input> && takes_delta_value<Output>);
// Activity is a direct input's, and invalidation an output's.
static_assert(takes_activate<Input> && !takes_activate<Output>);
static_assert(takes_invalidate<Output> && !takes_invalidate<Input>);
// The result form is the library's `result` of the delta (ERR-14).
static_assert(std::is_same_v<decltype(hglrt::fn_delta_value_checked(std::declval<const Input&>())),
                             hglrt::result<i64>>);

/// The schema of a form whose endpoint may tick with no delta, as a window
/// of a duration does where a value only leaves it.
struct Fading {};

/// A view of a `Fading` endpoint, valid and modified, which holds `held`
/// and has a delta where `arrived`.
struct FadingView {
    using schema = Fading;
    i64 held;
    bool arrived;

    [[nodiscard]] bool valid() const { return true; }
    [[nodiscard]] bool modified() const { return true; }
};

/// The schema of a form whose `gives_value` inspects the held size, as a
/// growing list's does: a write of `0` gives a value only when empty or not
/// held yet.
struct Sized {};

/// A view of a `Sized` endpoint holding `count` positions.
struct SizedView {
    using schema = Sized;
    std::size_t count;
};

} // namespace

/// How a `Fading` endpoint is read: its delta is what it holds, where one
/// arrived (`has_delta`).
template <>
struct hglrt::endpoint_read<Fading> {
    using delta_type = i64;

    static i64 delta(const FadingView& view) { return view.held; }
    static bool has_delta(const FadingView& view) { return view.arrived; }
};

template <>
struct hglrt::gives_value<Sized> {
    template <class E>
    static bool of(const E& endpoint, i64 value) {
        std::size_t size = 0;
        if constexpr (!std::is_same_v<E, hglrt::not_held>) {
            size = endpoint.count;
        }
        return value != 0 || size == 0;
    }
};

namespace {

TEST_CASE("a form says where its endpoint ticks with no delta, which both reads see (ERR-14)") {
    CHECK(hglrt::fn_delta_value_checked(FadingView{5, true}) == hglrt::result<i64>{5});
    CHECK(hglrt::fn_delta_value(FadingView{5, true}) == 5);
    const hglrt::result<i64> none = hglrt::fn_delta_value_checked(FadingView{5, false});
    REQUIRE_FALSE(none.has_value());
    CHECK(none.error().code == "value.unset_read");
    CHECK(code_raised([] { (void)hglrt::fn_delta_value(FadingView{5, false}); }) == "value.unset_read");
}

TEST_CASE("Invalidation::admit checks a present or absent Child without resizing (TIME-7, END-11)") {
    hglrt::Invalidation clean;
    CHECK(clean.admit<2>(hglrt::Child<SizedView>{}, i64{7}) == 7);

    hglrt::Invalidation invalidated;
    invalidated.mark();
    // An absent Child below an unextended growing list is checked as `not_held`.
    CHECK(code_raised([&] { (void)invalidated.admit<2>(hglrt::Child<SizedView>{}, i64{0}); }) ==
          hglrt::codes::write_after_invalidate);
    // A present Child unwraps to its live view so `gives_value` sees its size.
    CHECK(invalidated.admit<2>(hglrt::Child<SizedView>{SizedView{2}}, i64{0}) == 0);
    CHECK(code_raised([&] { (void)invalidated.admit<2>(hglrt::Child<SizedView>{SizedView{2}}, i64{5}); }) ==
          hglrt::codes::write_after_invalidate);
    CHECK(code_raised([&] { (void)invalidated.admit<2>(hglrt::Child<SizedView>{SizedView{0}}, i64{0}); }) ==
          hglrt::codes::write_after_invalidate);
}

} // namespace

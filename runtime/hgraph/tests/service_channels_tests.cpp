// Unit tests of the channels an HGL adaptor serves (service_channels.h), on graphs
// written by hand as the compiler is to write them, in simulation. The times are
// those of core's `spec/services.md`, each a count of smallest steps after the
// start, with the number of cycles the run had.
// This file has what arrives and how each form takes it.
#include "service_channel_nodes.h"

#include <functional>
#include <memory>
#include <source_location>
#include <string>
#include <string_view>
#include <type_traits>
#include <vector>

using namespace hglrt_service_channels_test;

namespace {

namespace channels = hglrt::channels;

// ---- What the adaptors do -----------------------------------------------------------

/// The sum of the last of each, where either ticks.
struct Sum {
    static constexpr auto name = "test::sum";
    static void eval(hgraph::In<"one", Integer> one,
                     hgraph::In<"other", Integer, hgraph::InputValidity::Unchecked> other,
                     hgraph::Out<Integer> out) {
        out.set(one.value() + (other.valid() ? other.value() : 0));
    }
};

// ---- Arrivals ----------------------------------------------------------------------------

TEST_CASE("construction rejects a cycle through what is sent on a channel (SVC-39, RUN-4)") {
    const auto selected = [](bool cycle) {
        return run<Integer, Integer>(
            [](Wiring& wiring, const auto& ports) {
                services::serve_channel<Integer, Integer>(wiring, wire, ports.sent);
            },
            [=](Wiring& wiring, const auto& ports) {
                const auto input = cycle ? ports.sent : replayed(wiring, Dense<i64>{3});
                say(wiring, "heard", services::Channel<Form::plain, Integer, Integer>{wire}(wiring, input));
                services::check_cycles();
            });
    };
    CHECK(selected(false) == Ran{{"1: heard 3"}, 2});
    CHECK_THROWS_WITH(selected(true), doctest::Contains("connections"));
}

TEST_CASE("what an adaptor assigns arrives one smallest step later (SVC-25, CSVC-12)") {
    CHECK(run<Integer, Integer>(
              [](Wiring& wiring, const auto& ports) {
                  say(wiring, "sent", ports.sent);
                  services::serve_channel<Integer, Integer>(wiring, wire, hgraph::wire<TimesTen>(wiring, ports.sent));
              },
              [](Wiring& wiring, const auto&) {
                  say(wiring, "heard",
                      services::Channel<Form::plain, Integer, Integer>{wire}(
                          wiring, replayed(wiring, Dense<i64>{1, _, 2, 2})));
              }) == Ran{{"0: sent 1", "1: heard 10", "2: sent 2", "3: heard 20", "3: sent 2", "4: heard 20"}, 5});
}

TEST_CASE("an adaptor sends what it works out from what a call in a child gives (SVC-25)") {
    CHECK(run<Integer, Integer>(
              [](Wiring& wiring, const auto& ports) {
                  say(wiring, "sent", ports.sent);
                  services::serve_channel<Integer, Integer>(wiring, wire, replayed(wiring, Dense<i64>{5, _, 6}));
              },
              [](Wiring& wiring, const auto&) {
                  // `heard` is given before the channel's own argument is made of it.
                  const auto on = replayed(wiring, Dense<i64>{1});
                  const auto heard = selected<TakesOnly, Integer>(wiring, on, on);
                  services::send_beside<Integer, Integer>(wiring, wire,
                                                          hgraph::wire<Sum>(wiring, on, heard));
              }) == Ran{{"0: sent 1", "1: sent 6", "3: sent 7"}, 4});
}

/// The one subscription joins once. Its first nonempty change dates delivery.
struct Joined {
    static constexpr auto name = "test::joined";

    static void eval(hgraph::In<"keys", hgraph::TSS<i64>> keys, hgraph::Out<Integer> out) {
        out.set(static_cast<i64>(hglrt::fn_delta_value(keys).added.size()));
    }
};

TEST_CASE("a send beside the child counts for subscription timing (SVC-23, SVC-40 item 6)") {
    const auto observed = [](bool send_keys) {
        return run<Integer, Integer>(
            [](Wiring& wiring, const auto&) {
                services::serve_channel<Integer, Integer>(wiring, wire, hglrt::never<Integer>(wiring));
            },
            [=](Wiring& wiring, const auto&) {
                constexpr std::string_view name = "test::quotes";
                const auto keys = services::open_wired_subscribe<i64, Integer>(wiring, name, false);
                services::begin_adaptor({name});
                const auto joined = hgraph::wire<Joined>(wiring, keys);
                say(wiring, "joined", joined);
                const auto on = replayed(wiring, Dense<i64>{1});
                services::send_beside<Integer, Integer>(wiring, wire, send_keys ? joined : on);
                // Neither the selector nor the explicit boundary takes keys.
                const auto heard = selected<TakesOnly, Integer>(wiring, on, on);
                services::serve_subscribe<i64, Integer>(wiring, name, hgraph::wire<Books>(wiring, heard));
                services::end_adaptor(wiring);
                services::subscribe<i64, Integer>(wiring, name, on);
                services::check_cycles();
                services::close(wiring, name);
            });
    };
    CHECK(observed(false).lines == std::vector<std::string>{"0: joined 1"});
    CHECK(observed(true).lines == std::vector<std::string>{"0: joined 0", "1: joined 1"});
}

/// The forms of SVC-16's table over 1, 2 and 3, assigned at 0, 1 and 2 with the
/// call selected first at 4.
template <Form F, i64 most = 0>
Ran gathered(const Dense<i64>& assigned, const Dense<i64>& on) {
    using Result = typename services::detail::Received<F, Integer>::schema;
    return run<void, Integer>(stub(assigned), [&](Wiring& wiring, const auto&) {
        const auto selector = replayed(wiring, on);
        say(wiring, "heard", selected<CallsWith<F, void, Integer, most>, Result>(wiring, selector, selector));
    });
}

TEST_CASE("arrivals gather while the call is not live, and each form takes them (SVC-16, CSVC-3, CSVC-19)") {
    const Dense<i64> assigned{1, 2, 3};
    const Dense<i64> on{0, _, _, _, 1};
    CHECK(gathered<Form::plain>(assigned, on) == Ran{{"4: heard 1", "5: heard 2", "6: heard 3"}, 6});
    CHECK(gathered<Form::burst>(assigned, on) == Ran{{"4: heard [1, 2, 3]"}, 4});
    CHECK(gathered<Form::burst, 2>(assigned, on) == Ran{{"4: heard [1, 2]", "5: heard [3]"}, 5});
    CHECK(gathered<Form::conflate>(assigned, on) == Ran{{"4: heard 3"}, 4});
}

TEST_CASE("one made in the cycle the call is selected is taken behind the others (CSVC-11, CSVC-12)") {
    const Dense<i64> assigned{1, 2, 3};
    const Dense<i64> on{0, _, 1};
    CHECK(gathered<Form::plain>(assigned, on) == Ran{{"2: heard 1", "3: heard 2", "4: heard 3"}, 5});
    CHECK(gathered<Form::burst>(assigned, on) == Ran{{"2: heard [1, 2]", "3: heard [3]"}, 4});
    CHECK(gathered<Form::conflate>(assigned, on) == Ran{{"2: heard 2", "3: heard 3"}, 4});
}

TEST_CASE("a cycle due for a take runs where the call is live no longer, and takes nothing (CSVC-19)") {
    CHECK(gathered<Form::plain>({1, 2, 3}, {1, 0, _, _, _, 1}) ==
          Ran{{"5: heard 1", "6: heard 2", "7: heard 3"}, 6});
}

TEST_CASE("an instance that no call names holds nothing (CSVC-39)") {
    CHECK(run<void, Integer>(stub({1, 2}), [](Wiring&, const auto&) {}, false) == Ran{{}, 2});
}

/// How many of 1 to 5, assigned from 0 to 4, an instance holds after a run whose
/// calls receive as `forms` say and are never live.
template <class R = Integer>
std::size_t left_of_five(const std::function<void(Wiring&)>& serves, const std::vector<Form>& forms) {
    std::shared_ptr<services::detail::ChannelBook<void, R>> book;
    CHECK(run<void, R>([&](Wiring& wiring, const auto&) { serves(wiring); },
                       [&](Wiring& wiring, const auto&) {
                           for (const Form form : forms) {
                               hglrt::channels::receives(wire, form);
                           }
                           const auto never = replayed(wiring, Dense<i64>{0});
                           selected<CallsWith<Form::plain, void, R>, R>(wiring, never, never);
                           book = services::detail::channel_of<void, R>(
                                      services::detail::found_channel<void, R>(wire))
                                      .book;
                       }) == Ran{{}, 5});
    return book->held();
}

using Members = hgraph::TSS<i64>;
using Row = hgraph::TSL<Integer, hgraph::unbounded_tsl_size>;
using RowBook = hgraph::TSD<i64, Row>;
using Both = hgraph::UnNamedTSB<hgraph::Field<"_0", Integer>, hgraph::Field<"_1", Row>>;
template <class R>
using ChangeOf = typename hglrt::endpoint_read<R>::delta_type;

/// The `n`-th change of a result of the form R. Each names what an earlier one
/// named, and those of a set and of a list remove as well.
template <class R>
ChangeOf<R> nth(i64 n) {
    ChangeOf<R> change{};
    if constexpr (std::is_same_v<R, Members>) {
        change.added.insert(n % 2);
        change.removed.insert((n + 1) % 2);
    } else if constexpr (std::is_same_v<R, Row>) {
        // The list has two positions and one in turn.
        change.updated.emplace(0, n);
        if (n % 2 == 1) {
            change.updated.emplace(1, n);
        } else {
            change.size_modified = 1;
        }
    } else if constexpr (std::is_same_v<R, RowBook>) {
        change.updated.emplace(1, nth<Row>(n));
    } else {
        channels::detail::part_of<0>(change) = n;
        channels::detail::part_of<1>(change) = nth<Row>(n);
    }
    return change;
}
template <class R>
struct WritesNth {
    static constexpr auto name = "test::writes_nth";
    static void eval(hgraph::In<"value", Integer> value, hgraph::Out<R> out) {
        hglrt::publish(out, nth<R>(value.value()));
    }
};

TEST_CASE("under `conflate` alone an instance holds the arrivals of the earlier cycles as one (CSVC-11)") {
    const Dense<i64> five{1, 2, 3, 4, 5};
    const auto integers = [&](Wiring& wiring) {
        services::serve_channel<void, Integer>(wiring, wire, replayed(wiring, five));
    };
    // The one that the last cycle could take, and the one made in it.
    CHECK(left_of_five(integers, {Form::conflate}) == 2);
    CHECK(left_of_five(integers, {Form::conflate, Form::conflate}) == 2);
    // Another form takes each (CSVC-12).
    CHECK(left_of_five(integers, {Form::plain}) == 5);
    CHECK(left_of_five(integers, {Form::burst}) == 5);
    CHECK(left_of_five(integers, {Form::conflate, Form::burst}) == 5);
    CHECK(left_of_five(integers, {Form::burst, Form::conflate}) == 5);
    CHECK(left_of_five(integers, {Form::plain, Form::burst, Form::conflate}) == 5);
    // A dictionary's delta leaves what it does not name, so the deltas merge.
    const auto dictionaries = [&](Wiring& wiring) {
        services::serve_channel<void, Book>(wiring, wire, hgraph::wire<Books>(wiring, replayed(wiring, five)));
    };
    CHECK(left_of_five<Book>(dictionaries, {Form::conflate}) == 2);
    CHECK(left_of_five<Book>(dictionaries, {Form::plain}) == 5);
    CHECK(left_of_five<Book>(dictionaries, {Form::conflate, Form::burst}) == 5);
}

/// What an instance of the result R holds of five changes under `conflate`.
template <class R>
std::size_t left_of_changes() {
    return left_of_five<R>(
        [](Wiring& wiring) {
            services::serve_channel<void, R>(
                wiring, wire, hgraph::wire<WritesNth<R>>(wiring, replayed(wiring, Dense<i64>{1, 2, 3, 4, 5})));
        },
        {Form::conflate});
}

TEST_CASE("under `conflate` the deltas of a structured result merge as they arrive (CSVC-11, #2696)") {
    CHECK(left_of_changes<Members>() == 2);
    CHECK(left_of_changes<Row>() == 2);
    CHECK(left_of_changes<RowBook>() == 2);
    CHECK(left_of_changes<Both>() == 2);
}

/// `gathered` of a call that says its form before the run, as the compiler has it.
Ran newest(const Dense<i64>& assigned, const Dense<i64>& on) {
    return run<void, Integer>(stub(assigned), [&](Wiring& wiring, const auto&) {
        hglrt::channels::receives(wire, Form::conflate);
        const auto selector = replayed(wiring, on);
        say(wiring, "heard",
            selected<CallsWith<Form::conflate, void, Integer>, Integer>(wiring, selector, selector));
    });
}

TEST_CASE("what `conflate` takes is the same where the others are not held (CSVC-11, CSVC-19)") {
    CHECK(newest({1, 2, 3}, {0, _, _, _, 1}) == Ran{{"4: heard 3"}, 4});
    // The one made in the cycle of the take waits beside the one taken.
    CHECK(newest({1, 2, 3}, {0, _, 1}) == Ran{{"2: heard 2", "3: heard 3"}, 4});
    CHECK(newest({1, 2, 3, 4, 5}, {0, _, _, 1, 0, 1}) == Ran{{"3: heard 3", "5: heard 5"}, 6});
}

// ---- Deltas ------------------------------------------------------------------------------

TEST_CASE("an arrival is the delta of its tick, and its removals cross (SVC-16, CSVC-20)") {
    CHECK(books<Form::plain>({11, -22}, {1}) == Ran{{"1: heard { 1: 1 }", "2: heard { 2: 2 -1 }"}, 3});
    CHECK(books<Form::burst>({11, -22}, {0, _, 1}) == Ran{{"2: heard [{ 1: 1 }, { 2: 2 -1 }]"}, 3});
}

TEST_CASE("under `conflate` deltas merge into the net change (SVC-16, CSVC-11, END-5)") {
    CHECK(books<Form::conflate>({11, 22, 13}, {0, _, _, 1}) == Ran{{"3: heard { 1: 3 2: 2 }"}, 4});
    // The key that comes and goes is named by neither.
    CHECK(books<Form::conflate>({11, -22}, {0, _, 1}) == Ran{{"2: heard { 2: 2 }"}, 3});
}

TEST_CASE("deltas that merge as they arrive come to the same net change (CSVC-11, CSVC-12, END-5)") {
    CHECK(books<Form::conflate>({11, 22, 13}, {0, _, _, _, 1}, true) == Ran{{"4: heard { 1: 3 2: 2 }"}, 4});
    // A key that is removed and set again.
    CHECK(books<Form::conflate>({11, -22, 13}, {0, _, _, _, 1}, true) == Ran{{"4: heard { 1: 3 2: 2 }"}, 4});
    // The one made in the cycle of the take waits beside those taken.
    CHECK(books<Form::conflate>({11, -22, 13}, {0, _, 1}, true) == Ran{{"2: heard { 2: 2 }", "3: heard { 1: 3 }"}, 4});
}

} // namespace

// Unit tests of the channels an HGL adaptor serves (service_channels.h), on graphs
// written by hand as the compiler is to write them, in simulation. The times are
// those of core's `spec/services.md`, each a count of smallest steps after the
// start, with the number of cycles the run had.
#include "service_nodes.h"

#include <hglrt/channel_calls.h>
#include <hglrt/service_channels.h>
#include <hglrt/sources.h>

#include <doctest/doctest.h>

#include <array>
#include <functional>
#include <map>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace {

namespace services = hglrt::services;
using namespace std::chrono_literals;
using hglrt::channel_status;
using hglrt::i64;
using hglrt::testing::Dense;
using hglrt_test::Ran;
using hglrt_test::ran;
using hglrt_test::replayed;
using hglrt_test::said;
namespace channels = hglrt::channels;
using hgraph::Port;
using hgraph::TS;
using hgraph::Wiring;
using services::Form;

/// A trace's cell with no tick, as HGL writes it.
constexpr auto _ = std::nullopt;
constexpr std::string_view wire = "test::wire";

using Integer = TS<i64>;
using Book = hgraph::TSD<i64, Integer>;
using Integers = hgraph::TSL<Integer>;
using Status = TS<hglrt::result<channel_status>>;
using BookDelta = hglrt::dict_delta<i64, i64, i64>;

// ---- What the nodes write --------------------------------------------------------

std::string text(i64 value) { return std::to_string(value); }
std::string text(const BookDelta& delta) {
    std::string written = "{";
    // In the order of the keys, as a dictionary's equality reads none.
    for (const auto& [key, value] : std::map<i64, i64>(delta.updated.begin(), delta.updated.end())) {
        written += " " + text(key) + ": " + text(value);
    }
    for (const i64 key : delta.removed) {
        written += " -" + text(key);
    }
    return written + " }";
}
template <class T>
std::string text(const hglrt::list<T>& values) {
    std::string written = "[";
    for (const auto& value : values) {
        written += (written.size() == 1 ? "" : ", ") + text(value);
    }
    return written + "]";
}

/// Writes each tick of a connection, as its delta.
template <class Schema>
struct Say {
    static constexpr auto name = "test::say";

    static void eval(hgraph::Scalar<"who", hglrt::str> who, hgraph::In<"value", Schema> value, hgraph::DateTime now) {
        said(now, who.value() + " " + text(hglrt::fn_delta_value(value)));
    }
};
template <class Schema>
void say(Wiring& wiring, const char* who, const Port<Schema>& value) {
    hgraph::wire<Say<Schema>>(wiring, hglrt::str{who}, value);
}

/// Writes what is sent, whole.
struct SayList {
    static constexpr auto name = "test::say_list";
    static void eval(hgraph::In<"value", Integers> value, hgraph::DateTime now) {
        std::string written = "sent [";
        for (std::size_t index = 0; index < value.size(); ++index) {
            written += " " + std::to_string(value[index].value());
        }
        said(now, written + " ]");
    }
};

struct SayStatus {
    static constexpr auto name = "test::say_status";
    static void eval(hgraph::In<"status", TS<channel_status>> status, hgraph::DateTime now) {
        static constexpr std::array names{"not_connected", "connecting", "connected", "failed"};
        said(now, std::string{"status "} + names.at(static_cast<std::size_t>(status.value())));
    }
};
struct SayError {
    static constexpr auto name = "test::say_error";
    static void eval(hgraph::In<"error", TS<hglrt::error>> error, hgraph::DateTime now) {
        said(now, "error " + error.value().message);
    }
};

// ---- What the adaptors do -----------------------------------------------------------

struct TimesTen {
    static constexpr auto name = "test::times_ten";
    static void eval(hgraph::In<"value", Integer> value, hgraph::Out<Integer> out) { out.set(value.value() * 10); }
};

/// A dictionary: `n` sets the key `n / 10` to `n % 10`, and `-n` publishes it
/// whole as that one entry.
struct Books {
    static constexpr auto name = "test::books";
    static void eval(hgraph::In<"value", Integer> value, hgraph::Out<Book> out) {
        const i64 given = value.value();
        if (given < 0) {
            hglrt::keyed_publish(out, hglrt::dict<i64, i64>{{-given / 10, -given % 10}});
        } else {
            hglrt::keyed_publish(out, BookDelta{{{given / 10, given % 10}}, {}});
        }
    }
};

/// A list: the first `n` of 1, 2, 3 whole; `-1` publishes the first alone in a
/// list of two, which is then not readable whole.
struct Lists {
    static constexpr auto name = "test::lists";
    static void eval(hgraph::In<"value", Integer> value, hgraph::Out<Integers> out) {
        if (value.value() < 0) {
            hglrt::endpoint_read<Integers>::delta_type partial;
            partial.size_modified = 2;
            partial.updated.emplace(0, 1);
            hglrt::publish_as_form(out, partial, std::source_location::current());
            return;
        }
        hglrt::list<i64> whole;
        for (i64 entry = 1; entry <= value.value(); ++entry) {
            whole.push_back(entry);
        }
        hglrt::publish_as_form(out, whole, std::source_location::current());
    }
};

/// 0 is `ok(.connecting)`, 1 `ok(.connected)`, 2 an `err`, and 3 `ok(.failed)`.
struct Links {
    static constexpr auto name = "test::links";
    static void eval(hgraph::In<"value", Integer> value, hgraph::Out<Status> out) {
        switch (value.value()) {
        case 0: out.set(hglrt::result<channel_status>{channel_status::connecting}); break;
        case 1: out.set(hglrt::result<channel_status>{channel_status::connected}); break;
        case 2: out.set(hglrt::result<channel_status>{std::unexpected(hglrt::make_error("cut"))}); break;
        default: out.set(hglrt::result<channel_status>{channel_status::failed});
        }
    }
};

/// The sum of the last of each, where either ticks.
struct Sum {
    static constexpr auto name = "test::sum";
    static void eval(hgraph::In<"one", Integer> one,
                     hgraph::In<"other", Integer, hgraph::InputValidity::Unchecked> other,
                     hgraph::Out<Integer> out) {
        out.set(one.value() + (other.valid() ? other.value() : 0));
    }
};

// ---- A child ------------------------------------------------------------------------

template <class Schema>
struct Nowhere {
    static Port<Schema> compose(Wiring& wiring, Port<Integer>) { return hglrt::never<Schema>(wiring); }
};

/// `Child` of `argument` while `on` is 1, composed as it is selected, as the
/// compiler composes a branch.
template <class Child, class Schema>
Port<Schema> selected(Wiring& wiring, const Port<Integer>& on, const Port<Integer>& argument) {
    std::vector<hgraph::SwitchBranchGraph> branches;
    hgraph::SwitchBranchGraph branch;
    branch.key = hgraph::Value{i64{1}};
    branch.boundary = hgraph::boundary_of<Child>();
    branch.compose = services::deferred_composer(
        [](Wiring& live) { return hglrt::compile_deferred_subgraph<Child>("test::child", live); }, {wire});
    branch.checkpoint_signature = "test.services.channel";
    branches.push_back(std::move(branch));
    branches.push_back({hgraph::Value{i64{0}}, hgraph::compile_subgraph<Nowhere<Schema>>(wiring)});
    const std::array<hgraph::WiringPortRef, 1> inputs{argument.erased()};
    return services::holding(wiring,
                             Port<Schema>{wiring, hgraph::compiled::switch_(wiring, on.erased(), inputs,
                                                                            std::move(branches))},
                             {wire});
}

/// The call of the channel `wire` with the child's input.
template <Form F, class S, class R, i64 most = 0>
struct CallsWith {
    static auto compose(Wiring& wiring, Port<Integer> argument) {
        const services::Channel<F, S, R> call{wire,
                                              most == 0 ? std::nullopt : std::optional<i64>{most}};
        if constexpr (std::is_same_v<S, void>) {
            return call(wiring);
        } else {
            return call(wiring, argument);
        }
    }
};

/// A call whose argument is sent beside the child.
struct TakesOnly {
    static Port<Integer> compose(Wiring& wiring, Port<Integer>) {
        return services::Channel<Form::plain, Integer, Integer, false>{wire}(wiring);
    }
};

// ---- A run of one channel ------------------------------------------------------------

/// Runs the channel `wire`, which `serves` serves given its ports, and `calls`
/// calls.
template <class S, class R>
Ran run(const std::function<void(Wiring&, const services::ChannelPorts<S>&)>& serves,
        const std::function<void(Wiring&, const services::ChannelPorts<S>&)>& calls, bool called = true) {
    return ran([&](Wiring& wiring) {
        const auto ports = services::open_channel<S, R>(wiring, wire, called);
        serves(wiring, ports);
        calls(wiring, ports);
        services::close(wiring, wire);
    });
}

/// Has the values of `assigned` serve a channel of integers with no parameter.
auto stub(const Dense<i64>& assigned) {
    return [=](Wiring& wiring, const services::ChannelPorts<void>&) {
        services::serve_channel<void, Integer>(wiring, wire, replayed(wiring, assigned));
    };
}

// ---- Arrivals ----------------------------------------------------------------------------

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

TEST_CASE("under `conflate` alone an instance holds the last arrival of the earlier cycles (CSVC-11)") {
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
    // A dictionary's delta leaves what it does not name, so none replaces another.
    CHECK(left_of_five<Book>(
              [&](Wiring& wiring) {
                  services::serve_channel<void, Book>(wiring, wire,
                                                      hgraph::wire<Books>(wiring, replayed(wiring, five)));
              },
              {Form::conflate}) == 5);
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

template <Form F>
Ran books(const Dense<i64>& assigned, const Dense<i64>& on) {
    using Result = typename services::detail::Received<F, Book>::schema;
    return run<void, Book>(
        [&](Wiring& wiring, const auto&) {
            services::serve_channel<void, Book>(wiring, wire,
                                                hgraph::wire<Books>(wiring, replayed(wiring, assigned)));
        },
        [&](Wiring& wiring, const auto&) {
            const auto selector = replayed(wiring, on);
            say(wiring, "heard", selected<CallsWith<F, void, Book>, Result>(wiring, selector, selector));
        });
}

TEST_CASE("an arrival is the delta of its tick, and its removals cross (SVC-16, CSVC-20)") {
    CHECK(books<Form::plain>({11, -22}, {1}) == Ran{{"1: heard { 1: 1 }", "2: heard { 2: 2 -1 }"}, 3});
    CHECK(books<Form::burst>({11, -22}, {0, _, 1}) == Ran{{"2: heard [{ 1: 1 }, { 2: 2 -1 }]"}, 3});
}

TEST_CASE("under `conflate` deltas merge into the net change (SVC-16, CSVC-11, END-5)") {
    CHECK(books<Form::conflate>({11, 22, 13}, {0, _, _, 1}) == Ran{{"3: heard { 1: 3 2: 2 }"}, 4});
    // The key that comes and goes is named by neither.
    CHECK(books<Form::conflate>({11, -22}, {0, _, 1}) == Ran{{"2: heard { 2: 2 }"}, 3});
}

// ---- Sending -----------------------------------------------------------------------------

/// What reaches an adaptor of an argument, in a child selected as `on` says.
template <class S, class Child>
Ran sends(const Dense<i64>& argument, const Dense<i64>& on) {
    return run<S, Integer>(
        [](Wiring& wiring, const auto& ports) {
            say(wiring, "sent", ports.sent);
            services::serve_channel<S, Integer>(wiring, wire, hglrt::never<Integer>(wiring));
        },
        [&](Wiring& wiring, const auto&) {
            say(wiring, "heard",
                selected<Child, Integer>(wiring, replayed(wiring, on), replayed(wiring, argument)));
        });
}

TEST_CASE("a call in a child sends as it starts, and while it is live (SVC-40, CSVC-20)") {
    using Child = CallsWith<Form::plain, Integer, Integer>;
    CHECK(sends<Integer, Child>({7}, {1, _, 0, _, 1}) == Ran{{"0: sent 7", "4: sent 7"}, 3});
    CHECK(sends<Integer, Child>({1, 2, 3, 4, 5}, {1, _, 0, _, 1}) ==
          Ran{{"0: sent 1", "1: sent 2", "4: sent 5"}, 5});
}

TEST_CASE("an argument made outside the child is sent beside it (SVC-25, SVC-40, CSVC-20)") {
    CHECK(run<Integer, Integer>(
              [](Wiring& wiring, const auto& ports) {
                  say(wiring, "sent", ports.sent);
                  services::serve_channel<Integer, Integer>(wiring, wire,
                                                            hgraph::wire<TimesTen>(wiring, ports.sent));
              },
              [](Wiring& wiring, const auto&) {
                  const auto argument = replayed(wiring, Dense<i64>{1, 2, 3, 4, 5});
                  services::send_beside<Integer, Integer>(wiring, wire, argument);
                  say(wiring, "heard",
                      selected<TakesOnly, Integer>(wiring, replayed(wiring, Dense<i64>{1, _, 0, _, 1}), argument));
              }) == Ran{{"0: sent 1", "1: heard 10", "1: sent 2", "4: heard 20", "4: sent 5", "5: heard 50"}, 6});
}

TEST_CASE("only a value that is whole is sent, and a publication that is no tick is not (SVC-18, SVC-36, CSVC-33)") {
    // The call gives nothing back of what it sends (SVC-18).
    CHECK(run<Integers, void>(
              [](Wiring& wiring, const auto& ports) { hgraph::wire<SayList>(wiring, ports.sent); },
              [](Wiring& wiring, const auto&) {
                  services::Channel<Form::plain, Integers, void>{wire}(
                      wiring, hgraph::wire<Lists>(wiring, replayed(wiring, Dense<i64>{0, 0, -1, 0, 2})));
              }) == Ran{{"0: sent [ ]", "4: sent [ 1 2 ]"}, 5});
}

TEST_CASE("the call the compiler writes finds that an adaptor of HGL serves its channel (SVC-12, SVC-28, SVC-32, SVC-47)") {
    CHECK(run<Integer, Integer>(
              [](Wiring& wiring, const auto& ports) {
                  services::serve_channel<Integer, Integer>(wiring, wire, ports.sent);
              },
              [](Wiring& wiring, const auto& ports) {
                  channels::receives(wire, Form::burst, 2);
                  const auto sent = replayed(wiring, Dense<i64>{1, 2});
                  // Its `reset` starts nothing again.
                  say(wiring, "heard",
                      channels::Call<Form::burst, Integer, Integer, true, true>{}(wiring, sent, sent, wire, ports.wake));
              }) == Ran{{"1: heard [1]", "2: heard [2]"}, 3});
    CHECK_THROWS_WITH((run<void, Integer>(stub({1}),
                                          [](Wiring&, const auto&) { channels::receives(wire, Form::burst, 0); })),
                      doctest::Contains("`max_burst` is more than zero, and this is 0"));
}

// ---- Several sites, of which one is composed (SVC-13, item 2) --------------------------------

/// A child that composes the site `place` of `wire`, a burst.
template <std::size_t place>
struct SiteOf {
    static auto compose(Wiring& wiring, Port<Integer>) {
        return channels::Call<Form::burst, Integer, void, false, false>{place}(wiring, wire,
                                                                               hglrt::never<Integer>(wiring));
    }
};

/// `Child`, composed before the run or as it is selected, which may hold each of
/// `held`.
template <class Child, class Schema = typename services::detail::Received<Form::burst, Integer>::schema>
auto holding_sites(Wiring& wiring, const Dense<i64>& on, bool later,
                   std::initializer_list<services::Held> held) {
    const auto key = replayed(wiring, on);
    std::vector<hgraph::SwitchBranchGraph> branches;
    hgraph::SwitchBranchGraph branch;
    if (later) {
        branch.key = hgraph::Value{i64{1}};
        branch.boundary = hgraph::boundary_of<Child>();
        branch.compose = services::deferred_composer(
            [](Wiring& live) { return hglrt::compile_deferred_subgraph<Child>("test::child", live); }, held);
        branch.checkpoint_signature = "test.services.site";
    } else {
        branch = {hgraph::Value{i64{1}}, hgraph::compile_subgraph<Child>(wiring)};
    }
    branches.push_back(std::move(branch));
    branches.push_back({hgraph::Value{i64{0}}, hgraph::compile_subgraph<Nowhere<Schema>>(wiring)});
    const std::array<hgraph::WiringPortRef, 1> inputs{key.erased()};
    const Port<Schema> child{wiring,
                             hgraph::compiled::switch_(wiring, key.erased(), inputs, std::move(branches))};
    return services::holding(wiring, child, held);
}

template <std::size_t place>
Ran bounded(bool later, std::initializer_list<services::Held> held) {
    return run<void, Integer>(stub({1, 2, 3}), [&](Wiring& wiring, const auto&) {
        const channels::CallSites sites{{wire, Form::burst, 2}, {wire, Form::burst, 1}};
        say(wiring, "heard", holding_sites<SiteOf<place>>(wiring, {0, _, _, _, 1}, later, held));
    });
}

TEST_CASE("the bound is that of the site composed, whichever is written first (SVC-16, #2729)") {
    CHECK(bounded<0>(false, {{wire, 0}, {wire, 1}}) == Ran{{"4: heard [1, 2]", "5: heard [3]"}, 5});
    CHECK(bounded<1>(false, {{wire, 0}, {wire, 1}}) ==
          Ran{{"4: heard [1]", "5: heard [2]", "6: heard [3]"}, 6});
}

TEST_CASE("a child composed later may hold one site of an instance, and not two (SVC-40)") {
    CHECK(bounded<1>(true, {{wire, 1}}) == Ran{{"4: heard [1]", "5: heard [2]", "6: heard [3]"}, 6});
    CHECK_THROWS_WITH(bounded<1>(true, {{wire, 0}, {wire, 1}}),
                      doctest::Contains("which of them it composes is not known before"));
}

/// How many arrivals each of `test::a` and `test::b` holds after a run.
using Left = std::array<std::size_t, 2>;

/// What they hold where each is assigned `arrivals` values, one a cycle, and
/// the graph is what `calls` composes. `named` is whether a call written in an
/// adaptor of the run names them.
Left left_of_two(i64 arrivals, const std::function<void(Wiring&)>& calls, bool named = true) {
    constexpr std::array<std::string_view, 2> names{"test::a", "test::b"};
    std::array<std::shared_ptr<services::detail::ChannelBook<void, Integer>>, 2> books;
    Dense<i64> assigned;
    for (i64 value = 1; value <= arrivals; ++value) {
        assigned.push_back(value);
    }
    ran([&](Wiring& wiring) {
        for (std::size_t at = 0; at < names.size(); ++at) {
            services::open_channel<void, Integer>(wiring, names.at(at), named);
            services::serve_channel<void, Integer>(wiring, names.at(at), replayed(wiring, assigned));
            books.at(at) = services::detail::channel_of<void, Integer>(
                               services::detail::found_channel<void, Integer>(names.at(at)))
                               .book;
        }
        calls(wiring);
        for (const std::string_view name : names) {
            services::close(wiring, name);
        }
    });
    return {books[0]->held(), books[1]->held()};
}

/// A child that composes the site `place`, which is of `test::a` or of `test::b`.
template <Form F, std::size_t place, bool of_b>
struct SiteOfTwo {
    static Port<Integer> compose(Wiring& wiring, Port<Integer>) {
        channels::Call<F, Integer, void, false, false>{place}(wiring, of_b ? "test::b" : "test::a",
                                                              hglrt::never<Integer>(wiring));
        return hglrt::never<Integer>(wiring);
    }
};

/// Such a child, which is never selected, so that its call takes nothing and
/// its instance holds what its form keeps.
template <Form F, std::size_t place, bool of_b>
void in_child(Wiring& wiring, bool later = false) {
    holding_sites<SiteOfTwo<F, place, of_b>, Integer>(wiring, {0}, later,
                                                      {{of_b ? "test::b" : "test::a", place}});
}

/// Each way that an ordinary value, or the program, leaves a call out.
template <Form F>
void leaves_out(i64 arrivals) {
    CAPTURE(arrivals);
    // What an instance holds whose call is there and takes nothing.
    const std::size_t all = F == Form::conflate ? 2 : static_cast<std::size_t>(arrivals);
    const auto of_if = [] { return channels::CallSites{{"test::a", F}, {"test::b", F}}; };
    const auto of_switch = [] {
        return channels::CallSites{{"test::a", F}, {"test::b", F}, {"test::a", F}};
    };
    const auto left = [&](const std::function<void(Wiring&)>& calls) { return left_of_two(arrivals, calls); };
    // `if left { a } else { b }`
    CHECK(left([&](Wiring& wiring) { of_if(), in_child<F, 0, false>(wiring); }) == Left{all, 0});
    CHECK(left([&](Wiring& wiring) { of_if(), in_child<F, 1, true>(wiring); }) == Left{0, all});
    // The same call in the root graph, which takes each arrival.
    CHECK(left([&](Wiring& wiring) {
              of_if();
              SiteOfTwo<F, 0, false>::compose(wiring, hglrt::never<Integer>(wiring));
          }) == Left{0, 0});
    // `if on { a }`, with `on` false
    CHECK(left([](Wiring&) {
              channels::receives("test::a", F);
              channels::receives("test::b", F);
          }) == Left{0, 0});
    // A `switch` of three calls: each one, and a `default` with none
    CHECK(left([&](Wiring& wiring) { of_switch(), in_child<F, 1, true>(wiring); }) == Left{0, all});
    CHECK(left([&](Wiring& wiring) { of_switch(), in_child<F, 2, false>(wiring); }) == Left{all, 0});
    CHECK(left([&](Wiring&) { of_switch(); }) == Left{0, 0});
    // No adaptor of the run has a call.
    CHECK(left_of_two(arrivals, [](Wiring&) {}, false) == Left{0, 0});
    // A child composed later may hold it, until another site is the call.
    CHECK(left([&](Wiring& wiring) { of_if(), in_child<F, 1, true>(wiring, true); }) == Left{0, all});
    CHECK(left([&](Wiring& wiring) {
              of_if();
              in_child<F, 1, true>(wiring, true);
              in_child<F, 0, false>(wiring);
          }) == Left{all, 0});
}

TEST_CASE("an instance that no composed call uses holds nothing (CSVC-39, SVC-13, SVC-16, CTRL-15, #2749)") {
    // Twice as many arrivals: what is held of a call left out does not grow.
    const auto grows_none = [](auto leaves) {
        leaves(5);
        leaves(10);
    };
    SUBCASE("a plain call") { grows_none(leaves_out<Form::plain>); }
    SUBCASE("a `burst`") { grows_none(leaves_out<Form::burst>); }
    SUBCASE("a `conflate`") { grows_none(leaves_out<Form::conflate>); }
}

TEST_CASE("an instance receives as its composed site alone says (SVC-16, CSVC-11, #2749)") {
    CHECK(left_of_two(5, [](Wiring& wiring) {
              const channels::CallSites both{{"test::a", Form::plain}, {"test::a", Form::conflate}};
              in_child<Form::plain, 0, false>(wiring, true);
              in_child<Form::conflate, 1, false>(wiring);
          }) == Left{2, 0});
}

TEST_CASE("each `max_burst` is judged, whichever site is composed (SVC-16, item 2)") {
    CHECK_THROWS_WITH((run<void, Integer>(stub({1}),
                                          [](Wiring&, const auto&) {
                                              const channels::CallSites sites{{wire, Form::plain},
                                                                              {wire, Form::burst, 0}};
                                          })),
                      doctest::Contains("`max_burst` is more than zero, and this is 0"));
}

// ---- The status --------------------------------------------------------------------------

Ran statuses(const Dense<i64>& settings) {
    return run<void, void>(
        [&](Wiring& wiring, const auto&) {
            services::set_status<void, void>(wiring, wire,
                                             hgraph::wire<Links>(wiring, replayed(wiring, settings)));
        },
        [](Wiring& wiring, const auto& ports) {
            services::Channel<Form::plain, void, void>{wire}(wiring);
            hgraph::wire<SayStatus>(wiring, ports.status);
            hgraph::wire<SayError>(wiring, ports.error);
        });
}

TEST_CASE("a status is `connected` at first, and each setting is delivered a step later (SVC-34, CSVC-38)") {
    CHECK(statuses({_}) == Ran{{"0: status connected"}, 1});
    CHECK(statuses({2, 0, 1, 1}) == Ran{{"0: status connected", "1: error cut", "1: status failed",
                                         "2: status connecting", "3: status connected", "4: status connected"},
                                        5});
}

TEST_CASE("an `ok` of `failed` is an execution failure (SVC-49, ERR-1)") {
    CHECK_THROWS_WITH(statuses({_, 3}), doctest::Contains("carries no error"));
}

// ---- What fails the construction ------------------------------------------------------------

TEST_CASE("a second call of a channel fails the construction of the graph (SVC-13, RUN-4)") {
    const auto calls = [](int count, bool in_child) {
        return run<void, Integer>(stub({1}), [=](Wiring& wiring, const auto&) {
            for (int call = 0; call < count; ++call) {
                const auto on = replayed(wiring, Dense<i64>{1});
                using Child = CallsWith<Form::plain, void, Integer>;
                say(wiring, "heard",
                    in_child ? selected<Child, Integer>(wiring, on, on) : Child::compose(wiring, on));
            }
        });
    };
    for (const bool in_child : {false, true}) {
        CHECK(calls(1, in_child) == Ran{{"1: heard 1"}, 2});
        CHECK_THROWS_WITH(calls(2, in_child), doctest::Contains("a second call of the channel test::wire"));
    }
}

TEST_CASE("a `max_burst` of zero or less fails the construction of the graph (SVC-16, RUN-4)") {
    const auto calls = [] {
        return run<void, Integer>(stub({1}), [](Wiring& wiring, const auto&) {
            services::Channel<Form::burst, void, Integer>{wire, 0}(wiring);
        });
    };
    CHECK_THROWS_WITH(calls(), doctest::Contains("max_burst"));
}

} // namespace

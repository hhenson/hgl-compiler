// Unit tests of a call of a channel that an HGL adaptor serves (service_channels.h):
// what it sends, from a child too, its status, and the bound it may not have, in
// simulation.
#include "service_channel_nodes.h"

#include <array>
#include <string>

using namespace hglrt_service_channels_test;

namespace {

using hglrt::channel_status;
namespace channels = hglrt::channels;
using Integers = hgraph::TSL<Integer>;
using Status = TS<hglrt::result<channel_status>>;

// ---- What the nodes write --------------------------------------------------------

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

/// A list: the first `n` of 1, 2, 3 whole; `-1` publishes the first alone in a
/// list of two, which is then not readable whole.
struct Lists {
    static constexpr auto name = "test::lists";
    static void eval(hgraph::In<"value", Integer> value, hgraph::Out<Integers> out) {
        if (value.value() < 0) {
            hglrt::endpoint_read<Integers>::delta_type partial;
            partial.size_modified = 2;
            partial.updated.emplace(0, 1);
            hglrt::publish(out, partial, std::source_location::current());
            return;
        }
        hglrt::list<i64> whole;
        for (i64 entry = 1; entry <= value.value(); ++entry) {
            whole.push_back(entry);
        }
        hglrt::publish(out, whole, std::source_location::current());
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

TEST_CASE("a burst limit in an empty loop is checked without opening a channel (SVC-16)") {
    CHECK_NOTHROW(channels::check_burst("", 1));
    CHECK_THROWS_WITH(channels::check_burst("", 0), doctest::Contains("`max_burst` is more than zero"));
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

TEST_CASE("a `max_burst` of zero or less fails the construction of the graph (SVC-16, RUN-4)") {
    const auto calls = [] {
        return run<void, Integer>(stub({1}), [](Wiring& wiring, const auto&) {
            services::Channel<Form::burst, void, Integer>{wire, 0}(wiring);
        });
    };
    CHECK_THROWS_WITH(calls(), doctest::Contains("max_burst"));
}

} // namespace

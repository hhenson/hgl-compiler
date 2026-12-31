// Unit tests of the services an HGL adaptor serves (services.h), on graphs
// written by hand as the compiler is to write them, in simulation. The times
// are those of core's `spec/services.md`, each a count of smallest steps after
// the start, with the number of cycles the run had.
// This file has the `request`; services_streams_tests.cpp has the rest.
#include "service_children.h"

#include <hgraph/types/subgraph_wiring.h>

#include <map>
#include <memory>
#include <stdexcept>
#include <string>
#include <string_view>
#include <vector>

using namespace hglrt_services_test;

namespace {

using hglrt::datetime;
using hglrt_test::Outcomes;
using hglrt_test::Ran;
using hglrt_test::ran;
using hglrt_test::Requests;
using services::detail::withdrawal_comparisons;

TEST_CASE("SVC-24, CSVC-14, CSVC-15: replies withdraw only the previous batch of feedback requests") {
    services::detail::RequestBook book(std::make_shared<services::detail::Ids>(),
                                       {.request = true, .response = true});
    const datetime now{1h};
    std::vector<hglrt::requestor_id> clients;
    for (int i = 0; i < 500; ++i) {
        clients.push_back(book.join());
        book.send(clients.back(), {}, 1s, now);
    }
    book.close(now);
    const auto first = book.entries(now + 1us);
    REQUIRE(first.added.size() == clients.size());
    for (const auto client : clients) {
        book.send(client, {}, 1s, now + 1us);
    }
    for (const auto& entry : first.added) {
        book.reply(entry.key, std::make_shared<i64>(1), now + 1us);
    }
    const auto before = withdrawal_comparisons();
    book.close(now + 1us);
    CHECK(withdrawal_comparisons() - before == 0);
    const auto second = book.entries(now + 2us);
    REQUIRE(second.removed.size() == clients.size());
    REQUIRE(second.added.size() == clients.size());
    for (std::size_t i = 0; i < clients.size(); ++i) {
        CHECK(second.removed[i] == first.added[i].key);
        CHECK(second.added[i].key != first.added[i].key);
    }
}

TEST_CASE("CSVC-36: a client leaving in its send cycle cancels the addition") {
    for (const bool feedback : {false, true}) {
        services::detail::RequestBook book(std::make_shared<services::detail::Ids>(), {.request = feedback});
        const datetime now{1h};
        const auto client = book.join();
        book.send(client, {}, 1s, now);
        const auto before = withdrawal_comparisons();
        book.leave(client, now);
        CHECK(withdrawal_comparisons() - before == (feedback ? 0u : 1u));
        book.close(now);
        const auto change = book.entries(now + 1us);
        CHECK(change.added.empty());
        CHECK(change.removed.empty());
    }
}

// ---- The adaptors ----------------------------------------------------------------

/// How many steps after it reads a request of each value an adaptor replies:
/// none where it is not here, and -1 for never.
std::map<i64, i64> delays;

/// The replies an adaptor owes, by time.
std::multimap<datetime, std::pair<hglrt::request_key, i64>> owed;

void owe(const hgraph::In<"requests", Requests>& requests, datetime now) {
    for (const auto& [key, request] : hglrt::fn_delta_value(requests).updated) {
        const auto delay = delays.find(request);
        const i64 steps = delay == delays.end() ? 0 : delay->second;
        if (steps >= 0) {
            owed.emplace(now + steps * 1us, std::pair{key, request});
        }
    }
}

/// Publishes the replies due, each twice its request.
void publish_due(datetime now, const hgraph::Out<Outcomes>& out) {
    hglrt::dict_delta<hglrt::request_key, hglrt::result<i64>, hglrt::result<i64>> delta;
    while (!owed.empty() && owed.begin()->first <= now) {
        const auto& [key, request] = owed.begin()->second;
        delta.updated.insert_or_assign(key, hglrt::result<i64>{request * 2});
        owed.erase(owed.begin());
    }
    if (!delta.updated.empty()) {
        hglrt::publish(out, delta);
    }
}

/// An adaptor whose output depends on its `requests`: the first row of
/// SVC-24's table.
struct Desk {
    static constexpr auto name = "test::desk";

    static void eval(hgraph::In<"requests", Requests> requests, hgraph::NodeScheduler scheduler,
                     hgraph::DateTime now, hgraph::Out<Outcomes> out) {
        if (requests.modified()) {
            owe(requests, now);
        }
        publish_due(now, out);
        if (!owed.empty()) {
            scheduler.schedule(owed.begin()->first, "owed");
        }
    }
};

/// The two ends of an adaptor whose replies come back from outside, so that its
/// output does not depend on its `requests`: the second and third rows.
services::detail::Wake arrivals;

struct Outward {
    static constexpr auto name = "test::outward";

    static void eval(hgraph::In<"requests", Requests> requests, hgraph::DateTime now) {
        owe(requests, now);
        if (!owed.empty()) {
            arrivals.at(owed.begin()->first);
        }
    }
};

struct Inward {
    static constexpr auto name = "test::inward";

    static void start(hgraph::NodeView node) { arrivals = services::detail::Wake{node}; }
    static void eval(hgraph::DateTime now, hgraph::Out<Outcomes> out) {
        publish_due(now, out);
        if (!owed.empty()) {
            arrivals.at(owed.begin()->first);
        }
    }
};

// ---- The children ----------------------------------------------------------------

/// A dictionary of `argument` under the key 1 while `on` is 1.
struct OneKey {
    static constexpr auto name = "test::one_key";

    static void eval(hgraph::In<"on", TS<i64>> on,
                     hgraph::In<"argument", TS<i64>, hgraph::InputValidity::Unchecked> argument,
                     hgraph::Out<Entries> out) {
        const bool held = out.valid() && out.contains(1);
        if (on.value() == 0) {
            if (held) {
                hglrt::publish(out, EntriesDelta{{}, {1}});
            }
        } else if (argument.valid() && (!held || argument.modified())) {
            hglrt::publish(out, EntriesDelta{{{1, argument.value()}}, {}});
        }
    }
};

/// A map of `Child` over `entries`.
template <class Child>
hgraph::WiringPortRef mapped(Wiring& wiring, const Port<Entries>& entries) {
    return hgraph::compiled::map_(wiring, entries.erased(), {}, hgraph::compile_subgraph<Child>(wiring));
}

/// A `switch` in the child of a `map`, and a `map` in a branch of a `switch`.
struct SwitchInMap {
    static Port<TS<i64>> compose(Wiring& wiring, Port<TS<i64>> argument) {
        return Port<TS<i64>>{wiring, switched<Calls>(wiring, hglrt::constant<i64>(wiring, 1), argument)};
    }
};
struct MapInSwitch {
    static Port<TS<i64>> compose(Wiring& wiring, Port<TS<i64>> argument) {
        const auto entries = hgraph::wire<OneKey>(wiring, hglrt::constant<i64>(wiring, 1), argument);
        child_node<Entries>(wiring, mapped<Calls>(wiring, entries));
        return hglrt::never<TS<i64>>(wiring);
    }
};

/// A captured child whose failing node is evaluated before its call delivers.
struct Guarded {
    static Port<TS<i64>> compose(Wiring& wiring, Port<TS<i64>> argument, Port<TS<i64>> by) {
        const auto checked = hgraph::wire<Unless9>(wiring, by);
        const auto response = call(wiring, argument);
        wiring.add_rank_dependency(response.node(), checked.node());
        return checked;
    }
};

// ---- A run of one `request` ----------------------------------------------------

/// The rows of SVC-24's table.
enum class Row { first, second, third };

/// Runs an instance of `doubled` in `row`, with the clients `clients` composes.
Ran run_request(Row row, const Clients& clients, duration length = 1s) {
    owed.clear();
    arrivals = {};
    return ran(
        [&](Wiring& wiring) {
            const auto requests = services::open_request<i64, i64>(
                wiring, doubled, {.request = row != Row::third, .response = row == Row::first});
            hgraph::wire<hglrt_test::ReadRequests>(wiring, requests);
            if (row == Row::first) {
                services::serve_request<i64, i64>(wiring, doubled, hgraph::wire<Desk>(wiring, requests));
            } else {
                hgraph::wire<Outward>(wiring, requests);
                services::serve_request<i64, i64>(wiring, doubled, hgraph::wire<Inward>(wiring));
            }
            for (const WiringInstance* child : clients(wiring)) {
                services::holds(wiring, child, {doubled});
            }
            services::close(wiring, doubled);
        },
        length);
}

/// One client in the root graph.
Clients in_root(const Dense<i64>& argument) {
    return [=](Wiring& wiring) {
        call(wiring, replayed(wiring, argument));
        return Children{};
    };
}

/// One client in the child of a key that a map has while `on` is 1.
template <class Child = Calls>
Clients in_map(const Dense<i64>& argument, const Dense<i64>& on) {
    return [=](Wiring& wiring) {
        const auto entries = hgraph::wire<OneKey>(wiring, replayed(wiring, on), replayed(wiring, argument));
        return Children{child_node<Entries>(wiring, mapped<Child>(wiring, entries))};
    };
}

/// One client in a capture, which fails while `by` is 9.
Clients in_capture(const Dense<i64>& argument, const Dense<i64>& by) {
    return [=](Wiring& wiring) {
        const auto boundary = hglrt::capture<Guarded>(wiring, replayed(wiring, argument), replayed(wiring, by));
        hgraph::wire<Reads<TS<i64>>>(wiring, hglrt::captured_value(boundary));
        return Children{boundary.node()};
    };
}

// ---- Ids -------------------------------------------------------------------------

TEST_CASE("the ids compare, hash and convert to text (CSVC-14, CSVC-23)") {
    const auto check = []<class Id>(Id one, Id same, Id other, const std::string& name) {
        CHECK(one == same);
        CHECK(one != other);
        CHECK(std::hash<Id>{}(one) == std::hash<Id>{}(same));
        CHECK(hglrt::text_of(one) == hglrt::text_of(same));
        CHECK(hglrt::text_of(one) != hglrt::text_of(other));
        CHECK(hglrt::type_name<Id>() == name);
        // CSVC-6: "uses an id as a dictionary's key and as a set's element".
        CHECK(hglrt::set<Id>{one, same, other}.size() == 2);
    };
    check(hglrt::requestor_id{1}, hglrt::requestor_id{1}, hglrt::requestor_id{2}, "requestor_id");
    check(hglrt::request_id{1}, hglrt::request_id{1}, hglrt::request_id{2}, "request_id");
    // `convert<str>` of each, as the compiler calls it.
    CHECK(hglrt::convert_requestor_id<hglrt::str>(hglrt::requestor_id{1}) !=
          hglrt::convert_requestor_id<hglrt::str>(hglrt::requestor_id{2}));
    CHECK(hglrt::convert_request_id<hglrt::str>(hglrt::request_id{7}) ==
          hglrt::convert_request_id<hglrt::str>(hglrt::request_id{7}));
}

// ---- Through both feedbacks: the first row of SVC-24's table -----------------------

TEST_CASE("a request and its response each cross a feedback (CSVC-5, CSVC-7, CSVC-15, CSVC-24, CSVC-35)") {
    // Core's "Fed-back keys and requests".
    delays.clear();
    CHECK(run_request(Row::first, in_root({1, _, 5})) ==
          Ran{{"0: requests {}", "1: requests {1}", "2: got 1 -> 2", "2: requests {}", "3: requests {5}",
               "4: got 5 -> 10", "4: requests {}"},
              5});
}

TEST_CASE("construction picks the feedbacks from the chosen request output (SVC-23, SVC-24)") {
    delays = {{1, 3}};
    const auto selected = [](bool depends) {
        owed.clear();
        arrivals = {};
        return ran([=](Wiring& wiring) {
            const auto requests = services::open_wired_request<i64, i64>(wiring, doubled, {});
            services::begin_adaptor({doubled});
            hgraph::wire<hglrt_test::ReadRequests>(wiring, requests);
            if (depends) {
                services::serve_request<i64, i64>(wiring, doubled, hgraph::wire<Desk>(wiring, requests));
            } else {
                hgraph::wire<Outward>(wiring, requests);
                services::serve_request<i64, i64>(wiring, doubled, hgraph::wire<Inward>(wiring));
            }
            services::end_adaptor(wiring);
            call(wiring, replayed(wiring, Dense<i64>{1}));
            services::check_cycles();
            services::close(wiring, doubled);
        });
    };
    CHECK(selected(true) == run_request(Row::first, in_root({1})));
    CHECK(selected(false) == run_request(Row::third, in_root({1})));
}

TEST_CASE("a time-out counts from the request, and its entry leaves as its cycle begins (CSVC-16, CSVC-25)") {
    // Core's "A time-out".
    delays = {{1, -1}};
    timeout = 1000us;
    CHECK(run_request(Row::first, in_root({1})) ==
          Ran{{"0: requests {}", "1: requests {1}", "1000: requests {}", "1001: got 1 -> request.timeout"}, 4});
    // An entry due in the cycle a feedback would add it in never joins.
    timeout = 1us;
    CHECK(run_request(Row::first, in_root({1})) == Ran{{"0: requests {}", "2: got 1 -> request.timeout"}, 3});
}

TEST_CASE("a client is removed as its request would reach the adaptor (CSVC-25, CSVC-36)") {
    // Core's last table of CSVC-36, where T is 2.
    delays = {{1, -1}};
    timeout = 1us;
    CHECK(run_request(Row::first, in_map({_, _, 1}, {_, _, 1, 0})) == Ran{{"0: requests {}"}, 3});
    timeout = 2us;
    CHECK(run_request(Row::first, in_map({_, _, 1}, {_, _, 1, 0})) ==
          Ran{{"0: requests {}", "3: requests {1}", "4: requests {}"}, 4});
}

TEST_CASE("removal wins over a reply, taken or not (CSVC-26, CSVC-36)") {
    delays.clear();
    timeout = 1000us;
    // In the cycle of the reply.
    CHECK(run_request(Row::first, in_switch({1}, {1, 0})) ==
          Ran{{"0: requests {}", "1: requests {1}", "2: requests {}"}, 3});
    // In the cycle of its delivery. The child built again is another client.
    CHECK(run_request(Row::first, in_switch({1}, {1, _, 0, _, 1})) ==
          Ran{{"0: requests {}", "1: requests {1}", "2: requests {}", "5: requests {1}", "6: got 1 -> 2",
               "6: requests {}"},
              6});
}

TEST_CASE("a reply wins over a time-out in its cycle, and removal over both (CSVC-26)") {
    timeout = 5us;
    const Dense<i64> removed{1, _, _, _, _, 0};
    delays = {{1, 4}};
    CHECK(run_request(Row::first, in_map({1}, {1})) ==
          Ran{{"0: requests {}", "1: requests {1}", "5: requests {}", "6: got 1 -> 2"}, 4});
    CHECK(run_request(Row::first, in_map({1}, removed)) ==
          Ran{{"0: requests {}", "1: requests {1}", "5: requests {}"}, 3});
    delays = {{1, 5}};
    CHECK(run_request(Row::third, in_map({1}, {1})) ==
          Ran{{"0: requests {1}", "5: got 1 -> 2", "5: requests {}"}, 2});
    CHECK(run_request(Row::third, in_map({1}, removed)) == Ran{{"0: requests {1}", "5: requests {}"}, 2});
}

TEST_CASE("a reply after the time-out is dropped (CSVC-6, CSVC-14)") {
    delays = {{1, 5}};
    timeout = 4us;
    CHECK(run_request(Row::third, in_map({1}, {1})) ==
          Ran{{"0: requests {1}", "4: got 1 -> request.timeout", "4: requests {}"}, 3});
}

TEST_CASE("responses that wait are delivered one in a cycle, in the order sent (CSVC-17, CSVC-27)") {
    // Core's "Responses that wait", where T is 8: three replies at T, one at
    // T + 1, and a time-out at T + 2.
    delays = {{10, -1}, {11, 6}, {12, 5}, {13, 4}, {14, 4}};
    timeout = 10us;
    CHECK(run_request(Row::first, in_root({10, 11, 12, 13, 14})) ==
          Ran{{"0: requests {}", "1: requests {10}", "2: requests {10, 11}", "3: requests {10, 11, 12}",
               "4: requests {10, 11, 12, 13}", "5: requests {10, 11, 12, 13, 14}", "9: got 11 -> 22",
               "9: requests {10, 14}", "10: got 12 -> 24", "10: requests {}", "11: got 10 -> request.timeout",
               "12: got 13 -> 26", "13: got 14 -> 28"},
              12});
}

// ---- The other rows ------------------------------------------------------------------

TEST_CASE("two replies in one cycle, in each row and each kind of child (SVC-24, CSVC-7)") {
    timeout = 1000us;
    delays = {{1, 3}, {5, 2}};
    const Ran third{{"0: requests {1}", "1: requests {1, 5}", "3: got 1 -> 2", "4: got 5 -> 10", "4: requests {}"},
                    4};
    CHECK(run_request(Row::third, in_root({1, 5})) == third);
    CHECK(run_request(Row::third, in_switch({1, 5}, {1})) == third);
    CHECK(run_request(Row::third, in_map({1, 5}, {1})) == third);
    CHECK(run_request(Row::third, in_switch<MapInSwitch>({1, 5}, {1})) == third);
    CHECK(run_request(Row::third, in_map<SwitchInMap>({1, 5}, {1})) == third);
    CHECK(run_request(Row::second, in_root({1, 5})) ==
          Ran{{"0: requests {}", "1: requests {1}", "2: requests {1, 5}", "4: got 1 -> 2", "5: got 5 -> 10",
               "5: requests {}"},
              5});
}

TEST_CASE("a removed client's requests are cancelled and its responses dropped (CSVC-36)") {
    // Core's first table of CSVC-36, where T is 5: 1 is outstanding, the
    // response to 3 waits, and the child is built again at T + 2. The reply to
    // 1 comes at T + 1.
    timeout = 1000us;
    delays = {{1, 6}, {2, 3}, {3, 2}};
    const Dense<i64> on{1, _, _, _, _, 0, _, 1};
    const Ran third{{"0: requests {1}", "1: requests {1, 2}", "2: requests {1, 2, 3}", "4: got 2 -> 4",
                     "5: requests {}", "7: requests {3}", "9: got 3 -> 6", "10: requests {}"},
                    9};
    CHECK(run_request(Row::third, in_switch({1, 2, 3}, on)) == third);
    CHECK(run_request(Row::third, in_map({1, 2, 3}, on)) == third);
    CHECK(run_request(Row::third, in_switch<MapInSwitch>({1, 2, 3}, on)) == third);
    CHECK(run_request(Row::third, in_map<SwitchInMap>({1, 2, 3}, on)) == third);
    // Through the feedbacks an entry leaves at T + 1, for which alone that
    // cycle runs: 2 is replied to at T - 1, and 1 never.
    delays = {{1, -1}, {2, 2}};
    CHECK(run_request(Row::first, in_map({1, 2}, {1, _, _, _, _, 0})) ==
          Ran{{"0: requests {}", "1: requests {1}", "2: requests {1, 2}", "5: requests {1}", "6: requests {}"}, 6});
}

TEST_CASE("a captured failure cancels the client and drops pending replies (ERR-8, CSVC-36)") {
    timeout = 1000us;
    delays = {{1, 3}};
    // Failure in the cycle of the reply removes the request immediately.
    CHECK(run_request(Row::third, in_capture({1}, {1, _, _, 9})) ==
          Ran{{"0: requests {1}", "3: requests {}"}, 2});
    // A new client can send when both inputs tick after the first failure.
    CHECK(run_request(Row::third, in_capture({_, 1}, {9, 1})) ==
          Ran{{"0: requests {}", "1: requests {1}", "4: got 1 -> 2", "5: requests {}"}, 4});
    // CTRL-2: only the guard ticks. The new client samples the held argument.
    CHECK(run_request(Row::third, in_capture({1}, {9, 1})) ==
          Ran{{"0: requests {}", "1: requests {1}", "4: got 1 -> 2", "5: requests {}"}, 4});
    delays = {{1, -1}};
    timeout = 3us;
    CHECK(run_request(Row::third, in_capture({1}, {1, _, _, 9})) ==
          Ran{{"0: requests {1}", "3: requests {}"}, 2});
}

// ---- Clients ---------------------------------------------------------------------------

/// The keys of the requests that the adaptors of a run read.
std::vector<hglrt::request_key> keys_read;

struct ReadKeys {
    static constexpr auto name = "test::read_keys";

    static void eval(hgraph::In<"requests", Requests> requests) {
        for (const auto& [key, request] : hglrt::fn_delta_value(requests).updated) {
            keys_read.push_back(key);
        }
    }
};

TEST_CASE("two equal calls are two clients, with a request and a response each (CSVC-14, SVC-6)") {
    delays.clear();
    timeout = 1000us;
    const Clients two = [](Wiring& wiring) {
        const auto argument = replayed(wiring, Dense<i64>{4});
        call(wiring, argument);
        call(wiring, argument);
        return Children{};
    };
    CHECK(run_request(Row::first, two) ==
          Ran{{"0: requests {}", "1: requests {4, 4}", "2: got 4 -> 8", "2: got 4 -> 8", "2: requests {}"}, 3});
}

TEST_CASE("no id is given twice in a run, whatever the instance (CSVC-14)") {
    keys_read.clear();
    ran([](Wiring& wiring) {
        const auto argument = replayed(wiring, Dense<i64>{1, 1});
        for (const std::string_view name : {"one", "two"}) {
            hgraph::wire<ReadKeys>(wiring, services::open_request<i64, i64>(wiring, name, {}));
            services::serve_request<i64, i64>(wiring, name, hglrt::never<Outcomes>(wiring));
            services::request<ResponseTS, i64, i64>(wiring, name, argument, 5us);
            services::close(wiring, name);
        }
    });
    REQUIRE(keys_read.size() == 4);
    hglrt::set<hglrt::requestor_id> clients;
    hglrt::set<hglrt::request_id> requests;
    for (const auto& [client, request] : keys_read) {
        clients.insert(client);
        requests.insert(request);
    }
    CHECK(clients.size() == 2);
    CHECK(requests.size() == 4);
}

TEST_CASE("a run that ends with a request outstanding gives it no response (CRUN-2, CSVC-7)") {
    delays = {{1, 6}};
    timeout = 5us;
    CHECK(run_request(Row::third, in_switch({1}, {1}), 5us) == Ran{{"0: requests {1}"}, 1});
    // A time-out past the last instant is never due.
    timeout = duration::max();
    CHECK(run_request(Row::third, in_root({1})) ==
          Ran{{"0: requests {1}", "6: got 1 -> 2", "7: requests {}"}, 3});
}

// ---- As the compiler writes them ------------------------------------------------------

TEST_CASE("each call as the compiler writes it (SVC-4 to SVC-6, SVC-37)") {
    delays.clear();
    owed.clear();
    const Ran found = ran([](Wiring& wiring) {
        services::open_feed<TS<i64>>("test::limit");
        const auto keys = services::open_subscribe<i64, TS<i64>>(wiring, scaled, true);
        const auto requests =
            services::open_request<i64, i64>(wiring, doubled, {.request = true, .response = true});
        services::serve_feed<TS<i64>>(wiring, "test::limit", hglrt::constant<i64>(wiring, 100));
        services::serve_subscribe<i64, TS<i64>>(wiring, scaled, hgraph::wire<Scale>(wiring, keys));
        services::serve_request<i64, i64>(wiring, doubled, hgraph::wire<Desk>(wiring, requests));
        const auto argument = replayed(wiring, Dense<i64>{3});
        hgraph::wire<Read>(wiring, services::Feed<TS<i64>>{"test::limit"}(wiring));
        hgraph::wire<Read>(wiring, services::Subscribe<i64, TS<i64>, Selected>{scaled}(wiring, argument));
        hgraph::wire<hglrt_test::Got>(
            wiring, services::Request<ResponseTS, i64, i64>{doubled}(wiring, 1000us, argument));
        for (const std::string_view name : {std::string_view{"test::limit"}, scaled, doubled}) {
            services::close(wiring, name);
        }
    });
    CHECK(found == Ran{{"0: read 100", "1: read 30", "2: got 3 -> 6"}, 3});
}

using Window = hgraph::TSW<i64, 3, 1>;

// ---- Composing ------------------------------------------------------------------------

TEST_CASE("a `timeout` of zero or less fails the construction of the graph (SVC-7, RUN-4)") {
    for (const duration refused : {0us, -1us}) {
        timeout = refused;
        CHECK_THROWS_AS(run_request(Row::first, in_root({1})), hglrt::Failure);
    }
    timeout = 1000us;
}

TEST_CASE("a use the compiler never emits is refused (SVC-3)") {
    // A child that holds a client is not named.
    CHECK_THROWS_AS(run_request(Row::first,
                                [](Wiring& wiring) {
                                    (void)in_switch({1}, {1})(wiring);
                                    return Children{};
                                }),
                    std::logic_error);
    // An instance is not open, or there is no run.
    CHECK_THROWS_AS(ran([](Wiring& wiring) { call(wiring, replayed(wiring, Dense<i64>{1})); }), std::logic_error);
    CHECK_THROWS_AS(services::open_feed<Window>(recent), std::logic_error);
    // One is served by nothing, opened twice, or called with other types.
    CHECK_THROWS_AS(ran([](Wiring& wiring) {
                        services::open_feed<Window>(recent);
                        services::close(wiring, recent);
                    }),
                    std::logic_error);
    CHECK_THROWS_AS(ran([](Wiring&) {
                        services::open_feed<Window>(recent);
                        services::open_feed<Window>(recent);
                    }),
                    std::logic_error);
    CHECK_THROWS_AS(ran([](Wiring& wiring) {
                        services::open_feed<Window>(recent);
                        services::feed<TS<i64>>(wiring, recent);
                    }),
                    std::logic_error);
}

} // namespace

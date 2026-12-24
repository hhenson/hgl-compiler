// Unit tests of the services an HGL adaptor serves (services.h), on graphs
// written by hand as the compiler is to write them, in simulation. The times
// are those of core's `spec/services.md`, each a count of smallest steps after
// the start, with the number of cycles the run had.
#include "service_nodes.h"

#include <hglrt/references.h>
#include <hglrt/sources.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <algorithm>
#include <array>
#include <map>
#include <optional>
#include <set>
#include <stdexcept>
#include <string>
#include <string_view>
#include <vector>

namespace {

namespace services = hglrt::services;
using namespace std::chrono_literals;
using hglrt::datetime;
using hglrt::duration;
using hglrt::i64;
using hglrt::testing::Dense;
using hglrt_test::Outcomes;
using hglrt_test::Ran;
using hglrt_test::ran;
using hglrt_test::replayed;
using hglrt_test::Requests;
using hglrt_test::ResponseTS;
using hglrt_test::said;
using hgraph::Port;
using hgraph::TS;
using hgraph::Wiring;
using hgraph::WiringInstance;

/// A trace's cell with no tick, as HGL writes it.
constexpr auto _ = std::nullopt;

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
        hglrt::keyed_publish(out, delta);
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

constexpr std::string_view doubled = "test::doubled";
constexpr std::string_view recent = "test::recent";
constexpr std::string_view scaled = "test::scaled";
duration timeout = 1000us;

/// A call of `doubled`, whose responses are written.
Port<ResponseTS> call(Wiring& wiring, const Port<TS<i64>>& argument) {
    const auto response = services::request<ResponseTS, i64, i64>(wiring, doubled, argument, timeout);
    hgraph::wire<hglrt_test::Got>(wiring, response);
    return response;
}

/// A child with a client, and one with none. A child that gives no result is
/// given one that never ticks.
struct Calls {
    static Port<TS<i64>> compose(Wiring& wiring, Port<TS<i64>> argument) {
        call(wiring, argument);
        return hglrt::never<TS<i64>>(wiring);
    }
};
struct Idle {
    static Port<TS<i64>> compose(Wiring& wiring, Port<TS<i64>>) { return hglrt::never<TS<i64>>(wiring); }
};

template <class S>
struct Reads {
    static constexpr auto name = "test::reads";
    static void eval(hgraph::In<"value", S>) {}
};

/// Gives the result of a child a reader; the child's node.
template <class S>
const WiringInstance* child_node(Wiring& wiring, hgraph::WiringPortRef result) {
    const Port<S> port{wiring, std::move(result)};
    hgraph::wire<Reads<S>>(wiring, port);
    return port.node();
}

/// `Child` with `argument` while `on` is 1, and `Idle` while it is 0; `Child`
/// is composed as the run selects it where `deferred`.
template <class Child, class Other = Idle>
hgraph::WiringPortRef switched(Wiring& wiring, const Port<TS<i64>>& on, const Port<TS<i64>>& argument,
                               bool deferred = false) {
    std::vector<hgraph::SwitchBranchGraph> branches;
    if (deferred) {
        hgraph::SwitchBranchGraph branch;
        branch.key = hgraph::Value{i64{1}};
        branch.boundary = hgraph::boundary_of<Child>();
        branch.compose = services::deferred_composer(
            [](Wiring& live) { return hglrt::compile_deferred_subgraph<Child>("test::child", live); },
            {doubled, recent, scaled});
        branch.checkpoint_signature = "test.services.child";
        branches.push_back(std::move(branch));
    } else {
        branches.push_back({hgraph::Value{i64{1}}, hgraph::compile_subgraph<Child>(wiring)});
    }
    branches.push_back({hgraph::Value{i64{0}}, hgraph::compile_subgraph<Other>(wiring)});
    const std::array<hgraph::WiringPortRef, 1> inputs{argument.erased()};
    return hgraph::compiled::switch_(wiring, on.erased(), inputs, std::move(branches));
}

using Entries = hgraph::TSD<i64, TS<i64>>;
using EntriesDelta = hglrt::dict_delta<i64, i64, i64>;

/// A dictionary of `argument` under the key 1 while `on` is 1.
struct OneKey {
    static constexpr auto name = "test::one_key";

    static void eval(hgraph::In<"on", TS<i64>> on,
                     hgraph::In<"argument", TS<i64>, hgraph::InputValidity::Unchecked> argument,
                     hgraph::Out<Entries> out) {
        const bool held = out.valid() && out.contains(1);
        if (on.value() == 0) {
            if (held) {
                hglrt::keyed_publish(out, EntriesDelta{{}, {1}});
            }
        } else if (argument.valid() && (!held || argument.modified())) {
            hglrt::keyed_publish(out, EntriesDelta{{{1, argument.value()}}, {}});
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

/// Fails where `by` is 9.
struct Unless9 {
    static constexpr auto name = "test::unless_9";

    static void eval(hgraph::In<"by", TS<i64>> by, hgraph::Out<TS<i64>> out) {
        if (by.value() == 9) {
            throw std::runtime_error("nine");
        }
        out.set(by.value());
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

/// The outermost children that hold a client.
using Children = std::vector<const WiringInstance*>;
using Clients = std::function<Children(Wiring&)>;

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

/// One client in a branch that is selected while `on` is 1.
template <class Child = Calls>
Clients in_switch(const Dense<i64>& argument, const Dense<i64>& on, bool deferred = false) {
    return [=](Wiring& wiring) {
        return Children{child_node<TS<i64>>(
            wiring, switched<Child>(wiring, replayed(wiring, on), replayed(wiring, argument), deferred))};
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
    CHECK(run_request(Row::third, in_switch({1, 5}, {1}, true)) == third);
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
    CHECK(run_request(Row::third, in_switch({1, 2, 3}, on, true)) == third);
    CHECK(run_request(Row::third, in_map({1, 2, 3}, on)) == third);
    CHECK(run_request(Row::third, in_switch<MapInSwitch>({1, 2, 3}, on)) == third);
    CHECK(run_request(Row::third, in_map<SwitchInMap>({1, 2, 3}, on)) == third);
    // Through the feedbacks an entry leaves at T + 1, for which alone that
    // cycle runs: 2 is replied to at T - 1, and 1 never.
    delays = {{1, -1}, {2, 2}};
    CHECK(run_request(Row::first, in_map({1, 2}, {1, _, _, _, _, 0})) ==
          Ran{{"0: requests {}", "1: requests {1}", "2: requests {1, 2}", "5: requests {1}", "6: requests {}"}, 6});
}

TEST_CASE("a capture that ends its child's pass loses no reply and no client (ERR-7, CSVC-27)") {
    timeout = 1000us;
    delays = {{1, 3}};
    // The pass at 3us ends before the call is reached.
    CHECK(run_request(Row::third, in_capture({1}, {1, _, _, 9})) ==
          Ran{{"0: requests {1}", "4: got 1 -> 2", "4: requests {}"}, 3});
    // So does the child's first.
    CHECK(run_request(Row::third, in_capture({_, 1}, {9})) ==
          Ran{{"0: requests {}", "1: requests {1}", "4: got 1 -> 2", "5: requests {}"}, 4});
    // A time-out is delivered as a reply is.
    delays = {{1, -1}};
    timeout = 3us;
    CHECK(run_request(Row::third, in_capture({1}, {1, _, _, 9})) ==
          Ran{{"0: requests {1}", "3: requests {}", "4: got 1 -> request.timeout"}, 3});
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

// ---- A `subscribe` -------------------------------------------------------------------


/// Writes what `keys` changes by.
struct ReadChange {
    static constexpr auto name = "test::read_change";

    static void eval(hgraph::In<"keys", hgraph::TSS<i64>> keys, hgraph::DateTime now) {
        const auto delta = hglrt::fn_delta_value(keys);
        std::string text = "keys";
        for (const i64 key : std::set<i64>(delta.added.begin(), delta.added.end())) {
            text += " +" + std::to_string(key);
        }
        for (const i64 key : std::set<i64>(delta.removed.begin(), delta.removed.end())) {
            text += " -" + std::to_string(key);
        }
        said(now, text);
    }
};

/// Assigns ten times each key in use.
struct Scale {
    static constexpr auto name = "test::scale";

    static void eval(hgraph::In<"keys", hgraph::TSS<i64>> keys, hgraph::Out<Entries> out) {
        const auto change = hglrt::fn_delta_value(keys);
        EntriesDelta delta;
        for (const i64 key : change.added) {
            delta.updated.insert_or_assign(key, key * 10);
        }
        for (const i64 key : change.removed) {
            delta.removed.insert(key);
        }
        hglrt::keyed_publish(out, delta);
    }
};

/// `value`, and not valid while it is 0.
struct ValidUnless0 {
    static constexpr auto name = "test::valid_unless_0";

    static void eval(hgraph::In<"value", TS<i64>> value, hgraph::Out<TS<i64>> out) {
        if (value.value() == 0) {
            hglrt::fn_invalidate(out);
        } else {
            out.set(value.value());
        }
    }
};

/// `dictionary[key]`, as the compiler writes it.
struct Selected {
    static constexpr auto name = "test::selected_stream";

    static void start(hgraph::State<hglrt::EntryWatch> state) { state.set(hglrt::EntryWatch{}); }
    static void eval(hgraph::In<"dictionary", Entries, hgraph::InputActivity::Structural,
                                hgraph::InputValidity::Unchecked>
                         dictionary,
                     hgraph::In<"key", TS<i64>, hgraph::InputValidity::Unchecked> key,
                     hgraph::State<hglrt::EntryWatch> state, hgraph::Out<hgraph::REF<TS<i64>>> out) {
        hglrt::select_entry(dictionary, key, state.modify(), out);
    }
};

/// Writes what a client reads.
struct Read {
    static constexpr auto name = "test::read";
    static void eval(hgraph::In<"value", TS<i64>> value, hgraph::DateTime now) {
        said(now, "read " + std::to_string(value.value()));
    }
};

/// A call of `scaled`, whose stream is written.
void subscribes(Wiring& wiring, const Port<TS<i64>>& key) {
    const auto streams = services::subscribe<i64, TS<i64>>(wiring, scaled, key);
    hgraph::wire<Read>(wiring, hgraph::wire<Selected>(wiring, streams, key).as<TS<i64>>());
}

struct Subscribes {
    static Port<TS<i64>> compose(Wiring& wiring, Port<TS<i64>> key) {
        subscribes(wiring, key);
        return hglrt::never<TS<i64>>(wiring);
    }
};

/// Runs `scaled`, whose keys cross a feedback, with the clients of `clients`.
Ran run_subscribe(const Clients& clients) {
    return ran([&](Wiring& wiring) {
        const auto keys = services::open_subscribe<i64, TS<i64>>(wiring, scaled, true);
        hgraph::wire<ReadChange>(wiring, keys);
        services::serve_subscribe<i64, TS<i64>>(wiring, scaled, hgraph::wire<Scale>(wiring, keys));
        for (const WiringInstance* child : clients(wiring)) {
            services::holds(wiring, child, {scaled});
        }
        services::close(wiring, scaled);
    });
}

TEST_CASE("a key crosses the feedback and its stream does not (CSVC-5, CSVC-24, SVC-23)") {
    // Core's `looked_up(key: [3])`.
    CHECK(run_subscribe([](Wiring& wiring) {
              subscribes(wiring, replayed(wiring, Dense<i64>{3}));
              return Children{};
          }) == Ran{{"0: keys", "1: keys +3", "1: read 30"}, 2});
}

TEST_CASE("a client holds a key while its argument is valid (CSVC-29)") {
    CHECK(run_subscribe([](Wiring& wiring) {
              subscribes(wiring,
                         hgraph::wire<ValidUnless0>(wiring, replayed(wiring, Dense<i64>{0, 3, _, 0, _, 3})));
              return Children{};
          }) == Ran{{"0: keys", "2: keys +3", "2: read 30", "4: keys -3", "6: keys +3", "6: read 30"}, 7});
}

TEST_CASE("a key that one client leaves as another joins stays (CSVC-6)") {
    const Ran fed = run_subscribe([](Wiring& wiring) {
        subscribes(wiring, replayed(wiring, Dense<i64>{1, 2}));
        subscribes(wiring, replayed(wiring, Dense<i64>{_, 1}));
        return Children{};
    });
    CHECK(fed.cycles == 3);
    std::vector<std::string> keys;
    std::ranges::copy_if(fed.lines, std::back_inserter(keys),
                         [](const std::string& line) { return line.contains("keys"); });
    CHECK(keys == std::vector<std::string>{"0: keys", "1: keys +1", "2: keys +2"});
    // The same where no output depends on `keys`, which is then direct.
    CHECK(ran([](Wiring& wiring) {
              hgraph::wire<ReadChange>(wiring, services::open_subscribe<i64, TS<i64>>(wiring, scaled, false));
              services::serve_subscribe<i64, TS<i64>>(wiring, scaled, hglrt::never<Entries>(wiring));
              services::subscribe<i64, TS<i64>>(wiring, scaled, replayed(wiring, Dense<i64>{1, 2}));
              services::subscribe<i64, TS<i64>>(wiring, scaled, replayed(wiring, Dense<i64>{_, 1}));
              services::close(wiring, scaled);
          }) == Ran{{"0: keys +1", "1: keys +2"}, 2});
}

TEST_CASE("a client in a child joins as it is built and leaves as it is removed (SVC-9, CSVC-6)") {
    const Ran expected{{"0: keys", "2: keys +3", "2: read 30", "4: keys -3", "5: keys +3", "5: read 30",
                        "7: keys -3"},
                       8};
    CHECK(run_subscribe(in_switch<Subscribes>({3}, {0, 1, _, 0, 1, _, 0})) == expected);
    CHECK(run_subscribe(in_switch<Subscribes>({3}, {0, 1, _, 0, 1, _, 0}, true)) == expected);
}

// ---- As the compiler writes them ------------------------------------------------------

/// A child that gives no result, with a client of `scaled`.
struct Silent {
    static constexpr auto name = "test::silent";
    static void compose(Wiring& wiring, Port<TS<i64>> key) {
        hgraph::wire<Read>(wiring, services::Subscribe<i64, TS<i64>, Selected>{scaled}(wiring, key));
    }
};

/// A branch with no client, of the same result.
struct Nowhere {
    static Port<services::Nothing> compose(Wiring& wiring, Port<TS<i64>>) {
        return hglrt::never<services::Nothing>(wiring);
    }
};

/// A branch that holds a child with a client.
struct Outer {
    static constexpr auto name = "test::outer";
    static Port<services::Nothing> compose(Wiring& wiring, Port<TS<i64>> key) {
        // The child of a child is not a node of the root graph: it names none.
        services::holding_sink<services::Nothing>(
            wiring, Port<services::Nothing>{wiring, switched<services::Sink<Silent>, Nowhere>(wiring, hglrt::constant<i64>(wiring, 1), key)},
            {scaled});
        return hglrt::never<services::Nothing>(wiring);
    }
};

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

TEST_CASE("a child with no result holds a client, and one in a child names the outermost (SVC-13)") {
    const auto run = []<class Child>() {
        return ran([](Wiring& wiring) {
            const auto keys = services::open_subscribe<i64, TS<i64>>(wiring, scaled, true);
            hgraph::wire<ReadChange>(wiring, keys);
            services::serve_subscribe<i64, TS<i64>>(wiring, scaled, hgraph::wire<Scale>(wiring, keys));
            std::vector<hgraph::SwitchBranchGraph> branches;
            branches.push_back({hgraph::Value{i64{1}}, hgraph::compile_subgraph<Child>(wiring)});
            branches.push_back({hgraph::Value{i64{0}}, hgraph::compile_subgraph<Nowhere>(wiring)});
            const auto on = replayed(wiring, Dense<i64>{1, _, _, 0});
            const std::array<hgraph::WiringPortRef, 1> inputs{replayed(wiring, Dense<i64>{3}).erased()};
            services::holding_sink<services::Nothing>(
                wiring,
                Port<services::Nothing>{
                    wiring, hgraph::compiled::switch_(wiring, on.erased(), inputs, std::move(branches))},
                {scaled});
            services::close(wiring, scaled);
        });
    };
    const Ran expected{{"0: keys", "1: keys +3", "1: read 30", "4: keys -3"}, 4};
    CHECK(run.operator()<services::Sink<Silent>>() == expected);
    CHECK(run.operator()<Outer>() == expected);
}

// ---- Streams that cross into a child ------------------------------------------------

using Window = hgraph::TSW<i64, 3, 1>;

struct Windowed {
    static constexpr auto name = "test::windowed";
    static void eval(hgraph::In<"value", TS<i64>> value, hgraph::Out<Window> out) { out.push(value.value()); }
};

/// Writes what the client `client` observes of a window.
struct ReadWindow {
    static constexpr auto name = "test::read_window";

    static void eval(hgraph::Scalar<"client", hglrt::str> client, hgraph::In<"window", Window> window,
                     hgraph::DateTime now) {
        std::string text = client.value();
        for (const i64 value : hglrt::window_value(window)) {
            text += " " + std::to_string(value);
        }
        const auto delta = hglrt::fn_delta_value_checked(window);
        said(now, text + (delta.has_value() ? ", delta " + std::to_string(*delta) : ", no delta"));
    }
};

/// A client of the feed `recent`, in a child.
struct Feeds {
    static Port<TS<i64>> compose(Wiring& wiring, Port<TS<i64>>) {
        hgraph::wire<ReadWindow>(wiring, hglrt::str{"child"}, services::feed<Window>(wiring, recent));
        return hglrt::never<TS<i64>>(wiring);
    }
};

/// The same in a capture, whose failing node is evaluated before it.
struct GuardedFeed {
    static Port<TS<i64>> compose(Wiring& wiring, Port<TS<i64>> by) {
        const auto checked = hgraph::wire<Unless9>(wiring, by);
        const auto window = services::feed<Window>(wiring, recent);
        wiring.add_rank_dependency(window.node(), checked.node());
        hgraph::wire<ReadWindow>(wiring, hglrt::str{"child"}, window);
        return checked;
    }
};

/// Runs `recent`, the window of `values`, with a client in the child `child`.
Ran run_feed(const Dense<i64>& values, const std::function<const WiringInstance*(Wiring&)>& child,
             bool root = false) {
    return ran([&](Wiring& wiring) {
        services::open_feed<Window>(recent);
        services::serve_feed(wiring, recent, hgraph::wire<Windowed>(wiring, replayed(wiring, values)));
        if (root) {
            hgraph::wire<ReadWindow>(wiring, hglrt::str{"root"}, services::feed<Window>(wiring, recent));
        }
        services::holds(wiring, child(wiring), {recent});
        services::close(wiring, recent);
    });
}

/// A client in a branch that is selected while `on` is 1.
auto feeds(const Dense<i64>& on) {
    return [=](Wiring& wiring) {
        const auto selector = replayed(wiring, on);
        return child_node<TS<i64>>(wiring, switched<Feeds>(wiring, selector, selector));
    };
}

TEST_CASE("a child built as a value arrives samples the feed's window (SVC-4, SVC-22, SVC-37)") {
    CHECK(run_feed({1, 2, 3, 4, 5}, feeds({0, _, _, 1}), true) ==
          Ran{{"0: root 1, delta 1", "1: root 1 2, delta 2", "2: root 1 2 3, delta 3", "3: child 2 3 4, no delta",
               "3: root 2 3 4, delta 4", "4: child 3 4 5, delta 5", "4: root 3 4 5, delta 5"},
              5});
}

/// Holds each value it was given.
struct Collected {
    static constexpr auto name = "test::collected";
    static void eval(hgraph::In<"value", TS<i64>> value, hgraph::Out<hgraph::TSS<i64>> out) {
        hglrt::keyed_publish(out, hglrt::set_delta<i64>{{value.value()}, {}});
    }
};

/// A client of a feed of a set, in a child.
struct FeedsSet {
    static Port<TS<i64>> compose(Wiring& wiring, Port<TS<i64>>) {
        hgraph::wire<ReadChange>(wiring, services::feed<hgraph::TSS<i64>>(wiring, recent));
        return hglrt::never<TS<i64>>(wiring);
    }
};

TEST_CASE("a child built later reads all of a feed's set as added (SVC-22, SVC-37)") {
    const auto run = [](bool deferred) {
        return ran([=](Wiring& wiring) {
            services::open_feed<hgraph::TSS<i64>>(recent);
            services::serve_feed(wiring, recent,
                                 hgraph::wire<Collected>(wiring, replayed(wiring, Dense<i64>{1, 2, _, 4})));
            const auto on = replayed(wiring, Dense<i64>{0, _, 1, _, 0, 1});
            services::holds(wiring, child_node<TS<i64>>(wiring, switched<FeedsSet>(wiring, on, on, deferred)), {recent});
            services::close(wiring, recent);
        });
    };
    const Ran expected{{"2: keys +1 +2", "3: keys +4", "5: keys +1 +2 +4"}, 6};
    CHECK(run(false) == expected);
    CHECK(run(true) == expected);
}

TEST_CASE("a client from the start reads the feed's first value as its delta (SVC-22, TYPE-11)") {
    CHECK(run_feed({_, 4, 5}, feeds({1})) == Ran{{"1: child 4, delta 4", "2: child 4 5, delta 5"}, 3});
}

TEST_CASE("a child whose first pass a capture ends still follows the feed (ERR-7, SVC-22)") {
    CHECK(run_feed({_, 4, 5}, [](Wiring& wiring) {
              const auto boundary = hglrt::capture<GuardedFeed>(wiring, replayed(wiring, Dense<i64>{9}));
              hgraph::wire<Reads<TS<i64>>>(wiring, hglrt::captured_value(boundary));
              return boundary.node();
          }) == Ran{{"1: child 4, delta 4", "2: child 4 5, delta 5"}, 3});
}

/// Designates `one` while `pick` is 1, and `other` while it is 0.
struct Either {
    static constexpr auto name = "test::either";

    static void eval(hgraph::In<"pick", TS<i64>> pick, hgraph::In<"one", hgraph::REF<TS<i64>>> one,
                     hgraph::In<"other", hgraph::REF<TS<i64>>> other, hgraph::Out<hgraph::REF<TS<i64>>> out) {
        out.set(pick.value() == 1 ? one.value() : other.value());
    }
};

/// A client of a feed of `i64`, in a capture that fails before it is reached.
struct GuardedValue {
    static Port<TS<i64>> compose(Wiring& wiring, Port<TS<i64>> by) {
        const auto checked = hgraph::wire<Unless9>(wiring, by);
        const auto value = services::feed<TS<i64>>(wiring, recent);
        hgraph::wire<Read>(wiring, value);
        wiring.add_rank_dependency(value.node(), checked.node());
        return checked;
    }
};

TEST_CASE("a client in a child follows the output an adaptor designates (SVC-4, SVC-22, ERR-7)") {
    const auto run = [](const Dense<i64>& by) {
        return ran([&](Wiring& wiring) {
            services::open_feed<TS<i64>>(recent);
            const auto either =
                hgraph::wire<Either>(wiring, replayed(wiring, Dense<i64>{1, _, 0}),
                                     replayed(wiring, Dense<i64>{1, _, _, _, 5}),
                                     replayed(wiring, Dense<i64>{10, 20, _, 30, _, 40}));
            services::serve_feed(wiring, recent, either.as<TS<i64>>());
            const auto boundary = hglrt::capture<GuardedValue>(wiring, replayed(wiring, by));
            hgraph::wire<Reads<TS<i64>>>(wiring, hglrt::captured_value(boundary));
            services::holds(wiring, boundary.node(), {recent});
            services::close(wiring, recent);
        });
    };
    CHECK(run({1}) == Ran{{"0: read 1", "2: read 20", "3: read 30", "5: read 40"}, 6});
    // The pass that the change comes in ends before the client is reached.
    CHECK(run({1, _, 9}) == Ran{{"0: read 1", "3: read 30", "5: read 40"}, 6});
}

// ---- A child that an ordinary value leaves a client out of -----------------------------

/// `if near { a() } else { b() }`, of two feeds: one is composed.
template <bool near>
struct OneFeed {
    static Port<TS<i64>> compose(Wiring& wiring, Port<TS<i64>>) {
        return services::feed<TS<i64>>(wiring, near ? "test::a" : "test::b");
    }
};

TEST_CASE("a child is ranked by the clients it composes, not by one left out (CTRL-15, SVC-39, #2729)") {
    // The adaptor of `test::b` reads what the child gives: a cycle, where the
    // child holds a client of it.
    const auto run = [](const auto& child, bool deferred) {
        using Child = std::remove_cvref_t<decltype(child)>;
        return ran([=](Wiring& wiring) {
            services::open_feed<TS<i64>>("test::a");
            services::open_feed<TS<i64>>("test::b");
            services::serve_feed(wiring, "test::a", replayed(wiring, Dense<i64>{1, 2}));
            const auto on = replayed(wiring, Dense<i64>{1});
            std::vector<hgraph::SwitchBranchGraph> branches;
            if (deferred) {
                hgraph::SwitchBranchGraph branch;
                branch.key = hgraph::Value{i64{1}};
                branch.boundary = hgraph::boundary_of<Child>();
                branch.compose = services::deferred_composer(
                    [](Wiring& live) { return hglrt::compile_deferred_subgraph<Child>("test::child", live); },
                    {"test::a", "test::b"});
                branch.checkpoint_signature = "test.services.one_feed";
                branches.push_back(std::move(branch));
            } else {
                branches.push_back({hgraph::Value{i64{1}}, hgraph::compile_subgraph<Child>(wiring)});
            }
            branches.push_back({hgraph::Value{i64{0}}, hgraph::compile_subgraph<Idle>(wiring)});
            const std::array<hgraph::WiringPortRef, 1> inputs{on.erased()};
            const Port<TS<i64>> child{
                wiring, hgraph::compiled::switch_(wiring, on.erased(), inputs, std::move(branches))};
            const auto given = services::holding(wiring, child, {"test::a", "test::b"});
            services::serve_feed(wiring, "test::b", given);
            hgraph::wire<Read>(wiring, services::feed<TS<i64>>(wiring, "test::b"));
            services::close(wiring, "test::a");
            services::close(wiring, "test::b");
        });
    };
    CHECK(run(OneFeed<true>{}, false) == Ran{{"0: read 1", "1: read 2"}, 2});
    CHECK_THROWS_WITH(run(OneFeed<false>{}, false), doctest::Contains("cycle"));
    // Which one a child composed later has is not known before: it is ranked by
    // both.
    CHECK_THROWS_WITH(run(OneFeed<true>{}, true), doctest::Contains("cycle"));
}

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

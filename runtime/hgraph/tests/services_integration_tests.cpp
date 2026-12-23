// Integration tests of the services and the channels an HGL adaptor serves
// (services.h, service_channels.h): runs in real time. Each ends as what it waits
// for is delivered, so it waits on that and on no clock of its own; its length only ends a run that hangs.
#include "service_nodes.h"

#include <hglrt/service_channels.h>

#include <doctest/doctest.h>

#include <algorithm>
#include <string_view>

namespace {

namespace services = hglrt::services;
using namespace std::chrono_literals;
using hglrt::i64;
using hglrt_test::Outcomes;
using hglrt_test::Requests;
using hglrt_test::ResponseTS;

constexpr std::string_view doubled = "test::doubled";
constexpr std::string_view wire = "test::wire";
constexpr std::string_view audit = "test::audit";

/// Replies to a request of 1, a millisecond later, and to no other.
struct Desk {
    static constexpr auto name = "test::slow_desk";

    static void start(hgraph::State<hglrt::request_key> owed) { owed.set(hglrt::request_key{}); }
    static void eval(hgraph::In<"requests", Requests> requests, hgraph::State<hglrt::request_key> owed,
                     hgraph::NodeScheduler scheduler, hgraph::Out<Outcomes> out) {
        if (scheduler.is_scheduled_now()) {
            hglrt::keyed_publish(
                out, hglrt::dict_delta<hglrt::request_key, hglrt::result<i64>, hglrt::result<i64>>{
                         {{owed.get(), hglrt::result<i64>{2}}}, {}});
        }
        if (!requests.modified()) {
            return;
        }
        for (const auto& [key, request] : hglrt::fn_delta_value(requests).updated) {
            if (request == 1) {
                owed.set(key);
                scheduler.schedule(1ms, "reply");
            }
        }
    }
};

/// Ends the run once both calls have a response.
struct StopAfterBoth {
    static constexpr auto name = "test::stop_after_both";

    static void eval(hgraph::In<"one", ResponseTS>, hgraph::In<"other", ResponseTS>, hgraph::NodeView node) {
        node.graph().executor().request_stop();
    }
};

TEST_CASE("a reply and a time-out arrive in real time (CSVC-7, CSVC-16, CSVC-25)") {
    const hglrt_test::Ran seen = hglrt_test::ran(
        [](hgraph::Wiring& wiring) {
            const auto requests =
                services::open_request<i64, i64>(wiring, doubled, {.request = true, .response = true});
            services::serve_request<i64, i64>(wiring, doubled, hgraph::wire<Desk>(wiring, requests));
            const auto call = [&](i64 argument, hglrt::duration timeout) {
                const auto response = services::request<ResponseTS, i64, i64>(
                    wiring, doubled, hglrt::constant<i64>(wiring, argument), timeout);
                hgraph::wire<hglrt_test::Got>(wiring, response);
                return response;
            };
            const auto answered = call(1, 1h);
            const auto timed_out = call(2, 1ms);
            hgraph::wire<StopAfterBoth>(wiring, answered, timed_out);
            services::close(wiring, doubled);
        },
        1min, hgraph::GraphExecutorMode::RealTime);
    // The times are the host's, and no order of the two is stated.
    std::vector<std::string> lines;
    for (const std::string& line : seen.lines) {
        lines.push_back(line.substr(line.find(' ') + 1));
    }
    std::ranges::sort(lines);
    CHECK(lines == std::vector<std::string>{"got 1 -> 2", "got 2 -> request.timeout"});
}

/// Counts to 3, a millisecond apart, from the start of the run.
struct ToThree {
    static constexpr auto name = "test::to_three";
    static constexpr bool schedule_on_start = true;

    static void start(hgraph::State<i64> count) { count.set(i64{0}); }
    static void eval(hgraph::State<i64> count, hgraph::NodeScheduler scheduler, hgraph::Out<hgraph::TS<i64>> out) {
        const i64 next = count.get() + 1;
        count.set(next);
        out.set(next);
        if (next < 3) {
            scheduler.schedule(1ms, "next");
        }
    }
};

/// Ends the run once 3 has arrived.
struct StopAtThree {
    static constexpr auto name = "test::stop_at_three";

    static void eval(hgraph::In<"heard", hgraph::TS<i64>> heard, hgraph::NodeView node, hgraph::DateTime now) {
        hglrt_test::said(now, "heard " + std::to_string(heard.value()));
        if (heard.value() == 3) {
            node.graph().executor().request_stop();
        }
    }
};

TEST_CASE("what an HGL adaptor assigns to a channel arrives in order in real time (SVC-19, SVC-27, CSVC-8)") {
    using Integer = hgraph::TS<i64>;
    const hglrt_test::Ran seen = hglrt_test::ran(
        [](hgraph::Wiring& wiring) {
            const auto ports = services::open_channel<Integer, Integer>(wiring, wire, true);
            services::serve_channel<Integer, Integer>(wiring, wire, ports.sent);
            hgraph::wire<StopAtThree>(wiring, services::Channel<services::Form::plain, Integer, Integer>{wire}(
                                                  wiring, hgraph::wire<ToThree>(wiring)));
            services::close(wiring, wire);
        },
        1min, hgraph::GraphExecutorMode::RealTime);
    std::vector<std::string> lines;
    for (const std::string& line : seen.lines) {
        lines.push_back(line.substr(line.find(' ') + 1));
    }
    CHECK(lines == std::vector<std::string>{"heard 1", "heard 2", "heard 3"});
}

/// The value of the one entry of a `publish`'s dictionary.
struct Heard {
    static constexpr auto name = "test::heard";

    static void eval(hgraph::In<"events", services::detail::DictionarySchema<hgraph::TS<i64>>> events,
                     hgraph::Out<hgraph::TS<i64>> out) {
        for (const auto& [client, value] : hglrt::fn_delta_value(events).updated) {
            out.set(value);
        }
    }
};

TEST_CASE("what is published crosses a feedback in order in real time (SVC-27, SVC-53, CSVC-46)") {
    using Integer = hgraph::TS<i64>;
    const hglrt_test::Ran seen = hglrt_test::ran(
        [](hgraph::Wiring& wiring) {
            const auto events = services::open_publish<Integer>(wiring, audit, true);
            hgraph::wire<StopAtThree>(wiring, hgraph::wire<Heard>(wiring, events));
            services::Publish<Integer>{audit}(wiring, hgraph::wire<ToThree>(wiring));
            services::close(wiring, audit);
        },
        1min, hgraph::GraphExecutorMode::RealTime);
    std::vector<std::string> lines;
    for (const std::string& line : seen.lines) {
        lines.push_back(line.substr(line.find(' ') + 1));
    }
    CHECK(lines == std::vector<std::string>{"heard 1", "heard 2", "heard 3"});
}

} // namespace

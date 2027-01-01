// What the tests of services (services.h) share: the `response<i64, i64>` that
// stands for core's, which is no HGL type yet (hgl_core#565), the nodes that
// write what a client and an adaptor read, and the runs of a graph written by
// hand as the compiler is to write it.
#pragma once

#include "core_nodes.h"

#include <hglrt/services.h>

#include <hgraph/runtime/lifecycle_observer.h>

#include <algorithm>
#include <chrono>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <map>
#include <ostream>
#include <string>
#include <utility>
#include <vector>

namespace hglrt_test {

/// `response<i64, i64>` (CSVC-7).
struct Response {
    i64 request;
    hglrt::result<i64> outcome;

    friend bool operator==(const Response&, const Response&) = default;
};

} // namespace hglrt_test

template <>
struct hglrt::fields<hglrt_test::Response> {
    static constexpr auto members = std::tuple{&hglrt_test::Response::request, &hglrt_test::Response::outcome};
};
template <>
struct std::hash<hglrt_test::Response> {
    std::size_t operator()(const hglrt_test::Response& value) const { return ::hglrt::hash_of(value); }
};
template <>
struct hgraph::native_bundle<hglrt_test::Response> {
    using schema = NominalBundle<"test.services", "Response", false, BundleParents<>, BundleArguments<>,
                                 Field<"request", Int>, Field<"outcome", hglrt::result<Int>>>;
    static constexpr auto members = ::hglrt::fields<hglrt_test::Response>::members;
};

namespace hglrt_test {

using hglrt::datetime;
using hglrt::duration;
using ResponseTS = hgraph::NativeTSB<Response>;
using Requests = hglrt::services::detail::RequestsSchema<i64>;
using Outcomes = hglrt::services::detail::OutcomesSchema<i64>;

/// What the nodes of a run said, each line with its time after the start.
struct Said {
    datetime from{};
    std::vector<std::string> lines{};

    void operator()(datetime now, const std::string& what) {
        lines.push_back(std::to_string((now - from).count()) + ": " + what);
    }
};
inline Said said;

/// Writes each response of a call as it is delivered: `1 -> 2`, or the code of
/// its error.
struct Got {
    static constexpr auto name = "test::got";

    static void eval(hgraph::In<"response", ResponseTS> response, hgraph::DateTime now) {
        const auto outcome = hglrt::child<1>(response).value();
        said(now, "got " + std::to_string(hglrt::child<0>(response).value()) + " -> " +
                      (outcome.has_value() ? std::to_string(*outcome) : outcome.error().code.value_or("(no code)")));
    }
};

/// Writes `requests` as it ticks: the values of its entries, in the order sent.
struct ReadRequests {
    static constexpr auto name = "test::read_requests";

    static void eval(hgraph::In<"requests", Requests> requests, hgraph::DateTime now) {
        std::map<std::uint64_t, i64> entries;
        for (const auto& [key, request] : hglrt::checked_whole(requests)) {
            entries.emplace(std::get<1>(key).number, request);
        }
        std::string text;
        for (const auto& [number, request] : entries) {
            text += (text.empty() ? "" : ", ") + std::to_string(request);
        }
        said(now, "requests {" + text + "}");
    }
};

/// Counts the cycles of a run.
class Cycles final : public hgraph::LifecycleObserver {
  public:
    void on_before_graph_evaluation(const hgraph::GraphView& graph) override {
        if (graph.is_root()) {
            ++count;
        }
    }
    std::size_t count = 0;
};

/// What a run said, and how many cycles it had.
struct Ran {
    std::vector<std::string> lines;
    std::size_t cycles;

    friend bool operator==(const Ran&, const Ran&) = default;
};
inline std::ostream& operator<<(std::ostream& out, const Ran& ran) {
    for (const std::string& line : ran.lines) {
        out << "\n  " << line;
    }
    return out << "\n  cycles: " << ran.cycles;
}

/// Runs, in simulation or in `mode`, for less than `length`, the graph that
/// `compose` wires.
/// The lines of one cycle are sorted, as nothing ranks the nodes that write them.
inline Ran ran(const std::function<void(hgraph::Wiring&)>& compose, duration length = std::chrono::seconds{1},
               hgraph::GraphExecutorMode mode = hgraph::GraphExecutorMode::Simulation) {
    const datetime from = mode == hgraph::GraphExecutorMode::Simulation
                              ? start
                              : hglrt::testing::resolved({}, hglrt::testing::Mode::real_time).first;
    said = Said{from, {}};
    Cycles cycles;
    hgraph::Wiring wiring;
    {
        const hglrt::services::Composing composing;
        compose(wiring);
    }
    hgraph::GraphExecutorBuilder builder;
    builder.graph_builder(std::move(wiring).finish())
        .mode(mode)
        .start_time(from)
        .end_time(from + length)
        .add_lifecycle_observer(&cycles);
    hgraph::GraphExecutorValue executor = builder.make_executor();
    executor.view().run();
    const auto time = [](const std::string& line) { return line.substr(0, line.find(':')); };
    for (auto from = said.lines.begin(); from != said.lines.end();) {
        const auto to = std::find_if(from, said.lines.end(),
                                     [&](const std::string& line) { return time(line) != time(*from); });
        std::sort(from, to);
        from = to;
    }
    return Ran{said.lines, cycles.count};
}

} // namespace hglrt_test

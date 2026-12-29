// What the service_channels tests share: the nodes that write what a call takes, an
// adaptor's, the child that holds a call, and the run of one channel. The tests are
// several files, as one compile of them all takes 2.1 GB under the sanitizers.
#pragma once

#include "service_nodes.h"

#include <hglrt/channel_calls.h>
#include <hglrt/service_channels.h>
#include <hglrt/sources.h>

#include <doctest/doctest.h>

#include <array>
#include <functional>
#include <map>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace hglrt_service_channels_test {

namespace services = hglrt::services;
using namespace std::chrono_literals;
using hglrt::i64;
using hglrt::testing::Dense;
using hglrt_test::Ran;
using hglrt_test::ran;
using hglrt_test::replayed;
using hglrt_test::said;
using hgraph::Port;
using hgraph::TS;
using hgraph::Wiring;
using services::Form;

/// A trace's cell with no tick, as HGL writes it.
inline constexpr auto _ = std::nullopt;
inline constexpr std::string_view wire = "test::wire";

using Integer = TS<i64>;
using Book = hgraph::TSD<i64, Integer>;
using BookDelta = hglrt::dict_delta<i64, i64, i64>;

inline std::string text(i64 value) { return std::to_string(value); }
inline std::string text(const BookDelta& delta) {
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
inline auto stub(const Dense<i64>& assigned) {
    return [=](Wiring& wiring, const services::ChannelPorts<void>&) {
        services::serve_channel<void, Integer>(wiring, wire, replayed(wiring, assigned));
    };
}

/// What a call in the form `F` hears of the dictionary that `Books` makes of
/// `assigned`, while `on` is 1. Where `says`, the call says its form before the
/// run, as the compiler has it.
template <Form F>
Ran books(const Dense<i64>& assigned, const Dense<i64>& on, bool says = false) {
    using Result = typename services::detail::Received<F, Book>::schema;
    return run<void, Book>(
        [&](Wiring& wiring, const auto&) {
            services::serve_channel<void, Book>(wiring, wire,
                                                hgraph::wire<Books>(wiring, replayed(wiring, assigned)));
        },
        [&](Wiring& wiring, const auto&) {
            if (says) {
                hglrt::channels::receives(wire, F);
            }
            const auto selector = replayed(wiring, on);
            say(wiring, "heard", selected<CallsWith<F, void, Book>, Result>(wiring, selector, selector));
        });
}

} // namespace hglrt_service_channels_test

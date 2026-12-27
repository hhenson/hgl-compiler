// What the services tests share: a call of a `request`, the children that hold a client,
// and the nodes of a `subscribe`. The tests are two files, as one compile of them all
// takes 1.7 GB under the sanitizers.
#pragma once

#include "service_nodes.h"

#include <hglrt/references.h>
#include <hglrt/sources.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <array>
#include <optional>
#include <stdexcept>
#include <string>
#include <string_view>
#include <vector>

namespace hglrt_services_test {

namespace services = hglrt::services;
using namespace std::chrono_literals;
using hglrt::duration;
using hglrt::i64;
using hglrt::testing::Dense;
using hglrt_test::replayed;
using hglrt_test::ResponseTS;
using hglrt_test::said;
using hgraph::Port;
using hgraph::TS;
using hgraph::Wiring;
using hgraph::WiringInstance;

/// A trace's cell with no tick, as HGL writes it.
inline constexpr auto _ = std::nullopt;

inline constexpr std::string_view doubled = "test::doubled";
inline constexpr std::string_view recent = "test::recent";
inline constexpr std::string_view scaled = "test::scaled";
inline duration timeout = 1000us;

/// A call of `doubled`, whose responses are written.
inline Port<ResponseTS> call(Wiring& wiring, const Port<TS<i64>>& argument) {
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

/// Fails where `by` is 9.
struct Unless9 {
    static constexpr auto name = "test::unless_9";

    static void eval(hgraph::In<"by", TS<i64>> by, hgraph::Out<TS<i64>> out) {
        if (by.value() == 9) {
            hglrt::fail(hglrt::codes::out_of_range, "nine");
        }
        out.set(by.value());
    }
};

/// The outermost children that hold a client.
using Children = std::vector<const WiringInstance*>;
using Clients = std::function<Children(Wiring&)>;

/// One client in a branch that is selected while `on` is 1.
template <class Child = Calls>
Clients in_switch(const Dense<i64>& argument, const Dense<i64>& on, bool deferred = false) {
    return [=](Wiring& wiring) {
        return Children{child_node<TS<i64>>(
            wiring, switched<Child>(wiring, replayed(wiring, on), replayed(wiring, argument), deferred))};
    };
}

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

} // namespace hglrt_services_test

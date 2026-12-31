// What the keyed tests share: what a reader of a set or of a dictionary saw. The tests
// are several files, as one compile of them all takes 2.4 GB under the sanitizers.
#pragma once

#include "core_nodes.h"

#include <hglrt/keyed.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <chrono>
#include <optional>
#include <utility>
#include <vector>

namespace hglrt_keyed_test {

using hglrt::datetime;
using namespace std::chrono_literals;

/// What a reader saw in one evaluation: its time, `valid`, `modified`, the
/// value read whole where it is valid, and the delta where it has one.
template <class Value, class Delta>
struct Seen {
    datetime at;
    bool valid;
    bool modified;
    std::optional<Value> value;
    std::optional<Delta> delta;

    friend bool operator==(const Seen&, const Seen&) = default;
};

template <class E>
auto seen_of(datetime at, const E& endpoint) {
    using Form = hglrt::keyed_form<hglrt::schema_of<E>>;
    using Delta = hglrt::endpoint_delta_t<E>;
    std::optional<typename Form::type> value;
    if (hglrt::fn_valid(endpoint)) {
        value = hglrt::checked_whole(endpoint);
    }
    std::optional<Delta> delta;
    if (const hglrt::result<Delta> checked = hglrt::fn_delta_value_checked(endpoint); checked.has_value()) {
        delta = *checked;
    }
    return Seen<typename Form::type, Delta>{at, hglrt::fn_valid(endpoint), hglrt::fn_modified(endpoint),
                                            std::move(value), std::move(delta)};
}

/// A reader of a `set<T>` that requires nothing valid and keeps what it saw at
/// each of its wakes.
template <class T>
struct ReadSet {
    static constexpr auto name = "test::read_set";
    using Trace = std::vector<Seen<hglrt::set<T>, hglrt::set_delta<T>>>;
    static inline Trace seen;

    static void eval(hgraph::In<"members", hgraph::TSS<T>, hgraph::InputValidity::Unchecked> members,
                     hgraph::DateTime now) {
        seen.push_back(seen_of(now, members));
    }
};

/// What a reader of the `set<T>` that `made` wires sees in a simulation.
template <class T, class Made>
typename ReadSet<T>::Trace watch_set(Made made) {
    ReadSet<T>::seen.clear();
    (void)hglrt::testing::run(
        [&](hgraph::Wiring& wiring, datetime) { hgraph::wire<ReadSet<T>>(wiring, made(wiring)); });
    return ReadSet<T>::seen;
}

} // namespace hglrt_keyed_test

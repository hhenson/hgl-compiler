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
        // COLL-1, SET-1, TIME-1: what asks the input agrees with the value read.
        const auto asked = hglrt::readable_input(endpoint);
        CHECK(hglrt::len_input(asked) == static_cast<hglrt::i64>(value->size()));
        if constexpr (hglrt::keyed_detail::is_dictionary_form<hglrt::schema_of<E>>::value) {
            const bool same_keys = hglrt::keys_input(asked) == hglrt::keys_dict_K__V_(*value);
            CHECK(same_keys);
        }
    }
    std::optional<Delta> delta;
    if (const hglrt::result<Delta> checked = hglrt::fn_delta_value_checked(endpoint); checked.has_value()) {
        delta = *checked;
    }
    return Seen<typename Form::type, Delta>{at, hglrt::fn_valid(endpoint), hglrt::fn_modified(endpoint),
                                            std::move(value), std::move(delta)};
}

using hglrt::detail::ReadVisits;

/// The work of `read` (#5348).
template <class F>
ReadVisits work_of(F&& read) {
    hglrt::detail::read_visits() = {};
    read();
    return hglrt::detail::read_visits();
}

} // namespace hglrt_keyed_test

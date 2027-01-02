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

/// Records each wake that a keyed result of the schema `S` gives its reader.
template <class S>
struct KeyedWatcher {
    static constexpr auto name = "test::keyed_watcher";
    using Record = Seen<typename hglrt::keyed_form<S>::type, typename hglrt::endpoint_read<S>::delta_type>;
    static inline std::vector<Record> seen;

    static void eval(hgraph::In<"book", S, hgraph::InputValidity::Unchecked> book, hgraph::DateTime now) {
        seen.push_back(seen_of(now, book));
    }
};

/// What a reader of `Writer`'s result, of the schema `S`, sees over `steps`. A writer that
/// counts its `evaluations`, which need not wake the reader, counts those of this run.
template <class S, class Writer>
auto watched(const hglrt::testing::Dense<hglrt::i64>& steps) {
    if constexpr (requires { Writer::evaluations; }) {
        Writer::evaluations = 0;
    }
    KeyedWatcher<S>::seen.clear();
    (void)hglrt::testing::run([&steps](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<KeyedWatcher<S>>(wiring, hgraph::wire<Writer>(wiring, hglrt_test::replayed(wiring, steps)));
    });
    return KeyedWatcher<S>::seen;
}

using hglrt::detail::ReadVisits;

/// The work of `read` (#5348).
template <class F>
ReadVisits work_of(F&& read) {
    hglrt::detail::read_visits() = {};
    read();
    return hglrt::detail::read_visits();
}

inline constexpr hglrt::i64 wide = 2000;

/// A dictionary of `wide` entries of the form that `Entry` gives: its `schema`, the
/// `name` of its writer, the value `whole(key)` of an entry and its later `change()`.
template <class Entry>
using Wide = hgraph::TSD<hglrt::i64, typename Entry::schema>;

/// Step 0 publishes every entry. Each later step changes the one of its number, and
/// a step below zero removes one.
template <class Entry>
struct WriteWide {
    static constexpr auto name = Entry::name;

    static void eval(hgraph::In<"step", hgraph::TS<hglrt::i64>> step, hgraph::Out<Wide<Entry>> out) {
        if (step.value() == 0) {
            hglrt::schema_value_t<Wide<Entry>> all;
            for (hglrt::i64 key = 0; key < wide; ++key) {
                all.insert_or_assign(key, Entry::whole(key));
            }
            hglrt::publish(out, all);
            return;
        }
        typename hglrt::endpoint_read<Wide<Entry>>::delta_type change;
        if (step.value() > 0) {
            change.updated.insert_or_assign(step.value(), Entry::change());
        } else {
            change.removed.insert(-step.value());
        }
        hglrt::publish(out, change);
    }
};

/// What a step of `WriteWide` changed and removed.
struct WideStep {
    std::size_t changed;
    std::size_t removed;

    explicit WideStep(hglrt::i64 step)
        : changed(step == 0 ? static_cast<std::size_t>(wide) : (step > 0 ? 1U : 0U)),
          removed(step < 0 ? 1U : 0U) {}
};

/// Runs `Reader` on the steps of such a dictionary: all of it, two changes and a
/// removal.
template <class Reader, class Entry>
void run_wide() {
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const hglrt::testing::Dense<hglrt::i64> trace{0, 1, wide - 1, -3};
        const auto steps = hglrt_test::replayed(wiring, trace);
        hgraph::wire<Reader>(wiring, steps, hgraph::wire<WriteWide<Entry>>(wiring, steps));
    });
}

} // namespace hglrt_keyed_test

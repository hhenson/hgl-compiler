// Unit tests of the direct replay of deltas to a dictionary of atomics, of scalars and
// of dictionaries (keyed.h): what a reader sees of several writes in one evaluation,
// in simulation.
#include "keyed_seen.h"

#include <optional>
#include <tuple>
#include <type_traits>
#include <utility>
#include <variant>
#include <vector>

using namespace hglrt_keyed_test;

namespace {

using hglrt::i64;
using hglrt::testing::Dense;

using Members = hglrt::set<i64>;
using MembersSchema = hgraph::TSS<i64>;

using hglrt_test::start;

using hglrt_test::replayed;

using IntBookDelta = hglrt::dict_delta<i64, i64>;
using IntBookSchema = hgraph::TSD<i64, hgraph::TS<i64>>;

// ---- Nested and atomic dictionaries on hgraph 0.9.41 (#1812) --------------

/// As in generated code, the atomic endpoint carries the native bundle whole.
/// Its entry delta is Fill, not the field-by-field delta of a struct (TYPE-16).
struct Fill {
    i64 instrument;
    i64 quantity;

    friend bool operator==(const Fill&, const Fill&) = default;
};

} // namespace

template <>
struct hglrt::delta_of<Fill> {
    struct type {
        std::optional<i64> instrument;
        std::optional<i64> quantity;
    };
};

template <>
struct hgraph::native_bundle<Fill> {
    using schema = NominalBundle<"test.keyed", "Fill", false, BundleParents<>, BundleArguments<>,
                                 Field<"instrument", Int>, Field<"quantity", Int>>;
    static constexpr auto members = std::tuple{&Fill::instrument, &Fill::quantity};
};

namespace {

/// Replay the same writes through both producer paths. A passive sample driven
/// by the command sees the held value and checked delta even on silent cycles.
/// Count actual subscriber wakes separately from core record's valid, modified
/// entries, using the endpoint delta for atomic dictionaries (#1429).
template <class Schema>
struct DictionaryReplay {
    using Value = typename hglrt::keyed_form<Schema>::type;
    using Delta = typename hglrt::endpoint_read<Schema>::delta_type;
    struct Invalidate {};
    struct Step {
        std::vector<std::variant<Delta, Value, Invalidate>> writes;
        std::optional<Value> held;
        std::optional<Delta> delta;
    };

    static inline std::vector<Step> script;
    static inline std::vector<Seen<Value, Delta>> samples;
    static inline std::vector<datetime> wakes;
    static inline std::vector<datetime> key_wakes;
    static inline std::vector<std::pair<datetime, Delta>> trace;

    template <class Out>
    static void publish(Out& out, const Step& step) {
        for (const auto& write : step.writes) {
            if (const auto* delta = std::get_if<Delta>(&write)) {
                hglrt::keyed_publish(out, *delta);
            } else if (const auto* whole = std::get_if<Value>(&write)) {
                hglrt::keyed_publish(out, *whole);
            } else {
                hglrt::fn_invalidate(out);
                CHECK_FALSE(hglrt::fn_valid(out));
            }
        }
        CHECK(hglrt::fn_valid(out) == step.held.has_value());
        CHECK(hglrt::fn_all_valid(out) == step.held.has_value());
    }

    /// What the evaluation of `step` published to `out`, once it has ended;
    /// `before` is the time of the change before it (END-6).
    static void published(const hgraph::Out<Schema>& out, const Step& step,
                          const std::optional<datetime>& before) {
        CHECK(hglrt::fn_modified(out) == step.delta.has_value());
        const auto change = hglrt::fn_delta_value_checked(out);
        CHECK(change.has_value() == step.delta.has_value());
        if (change) {
            CHECK(*change == step.delta);
        } else if (step.held) {
            // END-6: cancellation retains the previous publication time.
            CHECK(hglrt::fn_last_modified(out) == before);
        }
    }

    template <bool Staged>
    struct Writer {
        static constexpr auto name = "test::dictionary_writer";

        static void eval(hgraph::In<"index", hgraph::TS<i64>> index, hgraph::Out<Schema> out) {
            const auto i = index.value();
            CAPTURE(i);
            const auto before = hglrt::fn_last_modified(out);
            if constexpr (Staged) {
                hglrt::KeyedEvaluation<decltype(out)> staged{out};
                staged.run([&](auto& pending) { publish(pending, script.at(i)); });
            } else {
                publish(out, script.at(i));
            }
            published(out, script.at(i), before);
        }
    };

    struct Sample {
        static constexpr auto name = "test::dictionary_sample";

        static void eval(hgraph::In<"index", hgraph::TS<i64>>,
                         hgraph::In<"book", Schema, hgraph::InputActivity::Passive,
                                    hgraph::InputValidity::Unchecked> book, hgraph::DateTime now) {
            samples.push_back(seen_of(now, book));
        }
    };

    struct Record {
        static constexpr auto name = "test::dictionary_record";

        static void eval(hgraph::In<"book", Schema, hgraph::InputValidity::Unchecked> book,
                         hgraph::DateTime now) {
            wakes.push_back(now);
            if (hglrt::fn_valid(book) && hglrt::fn_modified(book)) {
                trace.emplace_back(now, hglrt::fn_delta_value(book));
            }
        }
    };

    struct WatchKeys {
        static constexpr auto name = "test::dictionary_keys";

        static void eval(hgraph::In<"keys", MembersSchema, hgraph::InputValidity::Unchecked>,
                         hgraph::DateTime now) {
            key_wakes.push_back(now);
        }
    };

    struct Wakes {
        std::vector<datetime> dictionary;
        std::vector<datetime> keys;
    };

    template <bool Staged>
    static void check(const std::vector<Step>& steps) {
        CAPTURE(Staged);
        script = steps;
        samples.clear();
        wakes.clear();
        key_wakes.clear();
        trace.clear();
        Dense<i64> indices;
        Wakes expected;
        std::optional<Members> prior_keys;
        std::vector<std::pair<datetime, Delta>> expected_trace;
        for (const auto& step : steps) {
            const auto now = start + 1us * static_cast<i64>(indices.size());
            indices.emplace_back(static_cast<i64>(indices.size()));
            // END-4, END-5: only a previously valid output can become invalid.
            if (step.delta || (prior_keys && !step.held)) {
                expected.dictionary.push_back(now);
            }
            // SET-1: keys observes published membership, including validity.
            const auto keys = step.held.transform([](const auto& value) {
                return hglrt::keys_dict_K__V_(value);
            });
            if (keys != prior_keys) {
                expected.keys.push_back(now);
            }
            prior_keys = keys;
            if (step.delta) {
                expected_trace.emplace_back(now, *step.delta);
            }
        }
        (void)hglrt::testing::run([&](hgraph::Wiring& wiring, datetime) {
            const auto index = replayed(wiring, indices);
            const auto output = hgraph::wire<Writer<Staged>>(wiring, index);
            hgraph::wire<Sample>(wiring, index, output);
            hgraph::wire<Record>(wiring, output);
            hgraph::wire<WatchKeys>(wiring, hglrt::wire_keys_dict_K__V_(wiring, output));
        });
        REQUIRE(samples.size() == steps.size());
        for (std::size_t i = 0; i < steps.size(); ++i) {
            CAPTURE(i);
            CHECK(samples[i].value == steps[i].held);
            CHECK(samples[i].modified == steps[i].delta.has_value());
            CHECK(samples[i].delta == steps[i].delta);
        }
        CHECK(wakes == expected.dictionary);
        CHECK(key_wakes == expected.keys);
        CHECK(trace == expected_trace);
    }

    static void both(const std::vector<Step>& steps) {
        check<true>(steps);
        check<false>(steps);
    }
};

TEST_CASE("atomic dictionary replay on the SDK (TIME-7, TYPE-16, END-3, END-4, TST-5)") {
    using Replay = DictionaryReplay<hgraph::TSD<i64, hgraph::TS<Fill>>>;
    using D = Replay::Delta;
    using V = Replay::Value;
    static_assert(std::is_same_v<D, hglrt::dict_delta<i64, Fill, Fill>>);
    static_assert(!std::is_same_v<D, hglrt::delta_t<V>>);
    const D add{{{8, {8, 80}}}, {}};
    const D remove{{}, {8}};
    const V seed{{1, {1, 10}}, {2, {2, 20}}};
    const V changed{{1, {1, 11}}, {2, {2, 20}}};
    const D update{{{1, {1, 11}}}, {}};
    // TIME-7, END-3, END-5, SET-1: a whole assignment followed by
    // removal cancels on a valid empty dictionary. Clearing a held book
    // before restoring its key changes only the entry.
    const V one{{1, {1, 10}}};
    const V restored{{1, {1, 11}}};
    const Replay::Step empty{{V{}}, V{}, D{}};
    const Replay::Step cancel{{one, D{{}, {1}}}, V{}, std::nullopt};
    const Replay::Step publish{{one}, one, D{one, {}}};
    const Replay::Step restore{{V{}, update}, restored, update};
    // Direct replay agrees since hgraph 0.9.39 (hgraph#2199).
    Replay::both({empty, cancel, publish, restore});

    // Reverse order: remove by delta, then restore by whole assignment.
    Replay::both({publish, {{D{{}, {1}}, restored}, restored, update}});

    // END-4, END-5, SET-1: publish then invalidate while unset is silent.
    // A later cycle starts afresh. Direct replay agrees since hgraph
    // 0.9.39, which settles an evaluation's writes before it wakes a
    // subscriber (hgraph#2198).
    Replay::both({
        {{add, Replay::Invalidate{}}, std::nullopt, std::nullopt},
        {{seed}, seed, D{seed, {}}},
        {{Replay::Invalidate{}}, std::nullopt, std::nullopt},
        {{changed}, changed, D{changed, {}}},
        {{Replay::Invalidate{}}, std::nullopt, std::nullopt},
        {{add, remove}, V{}, D{}},
        {{Replay::Invalidate{}}, std::nullopt, std::nullopt},
        {{add, remove}, V{}, D{}},
    });

    Replay::both({
        {{add, remove}, V{}, D{}},
        {{add, V{}}, V{}, std::nullopt},
        {{seed}, seed, D{seed, {}}},
        {{add, remove}, seed, std::nullopt},
        {{add, seed}, seed, D{seed, {}}},
        {{D{{}, {1}}, update}, changed, update},
        {{D{{}, {1}}, update}, changed, update},
        {{add, update, remove}, changed, update},
        {{add, remove, update}, changed, update},
        {{update, D{{}, {1}}, D{{{1, {1, 10}}}, {}}}, seed, D{{{1, {1, 10}}}, {}}},
        {{Replay::Invalidate{}}, std::nullopt, std::nullopt},
        {{add, remove}, V{}, D{}},
        {{add, remove, add}, V{{8, {8, 80}}}, add},
        {{Replay::Invalidate{}}, std::nullopt, std::nullopt},
        {{seed}, seed, D{seed, {}}},
        {{Replay::Invalidate{}}, std::nullopt, std::nullopt},
        {{update}, V{{1, {1, 11}}}, update},
        {{add, Replay::Invalidate{}}, std::nullopt, std::nullopt},
        {{add, remove}, V{}, D{}},
    });
}

TEST_CASE("direct scalar dictionary writes settle before subscribers wake (SET-1, END-4, END-5)") {
    using Replay = DictionaryReplay<IntBookSchema>;
    using D = Replay::Delta;
    using V = Replay::Value;
    const V seed{{1, 10}};
    const V changed{{1, 11}};
    // A publication invalidated in the same evaluation wakes no one
    // (hgraph#2198).
    Replay::both({
        {{seed, Replay::Invalidate{}}, std::nullopt, std::nullopt},
        {{seed}, seed, D{seed, {}}},
        {{Replay::Invalidate{}}, std::nullopt, std::nullopt},
        {{changed}, changed, D{changed, {}}},
        {{Replay::Invalidate{}}, std::nullopt, std::nullopt},
    });
}

TEST_CASE("nested dictionary replay on the SDK (TIME-7, TYPE-16, END-3, END-4, TST-5)") {
    using Replay = DictionaryReplay<hgraph::TSD<i64, IntBookSchema>>;
    using D = Replay::Delta;
    using V = Replay::Value;
    const D add{{{8, IntBookDelta{{{80, 8}}, {}}}}, {}};
    const D remove{{}, {8}};
    const V seed{{1, {{10, 100}}}, {2, {}}};
    const D initial{{{1, IntBookDelta{{{10, 100}}, {}}}, {2, {}}}, {}};
    const D update{{{1, IntBookDelta{{{12, 200}}, {}}}}, {}};
    const D drop{{{1, IntBookDelta{{}, {12}}}}, {}};
    const V changed{{1, {{12, 200}}}, {2, {}}};
    const D replace{{{1, IntBookDelta{{{12, 200}}, {10}}}}, {}};
    const Replay::Step seeded{{seed}, seed, initial};
    Replay::both({
        {{add, remove}, V{}, D{}},
        seeded,
        {{add, remove}, seed, std::nullopt},
        {{update, drop}, seed, std::nullopt},
        {{add, update, remove}, V{{1, {{10, 100}, {12, 200}}}, {2, {}}}, update},
        {{Replay::Invalidate{}}, std::nullopt, std::nullopt},
        {{add, remove}, V{}, D{}},
    });

    // #1070: run identical commands with the required staged result and
    // pin each difference in the direct SDK result.
    const auto compare = [&](const Replay::Step& staged, const V& direct_value, const D& direct_delta) {
        Replay::check<true>({seeded, staged});
        Replay::check<false>({seeded, {staged.writes, direct_value, direct_delta}});
    };
    // Restoring a held empty child directly publishes a new empty entry: the
    // removal cleared the one that a saved reference reads (END-10, #2342).
    const D emptied{{{2, {}}}, {}};
    compare({{D{{}, {2}}, emptied}, seed, std::nullopt}, seed, emptied);
    // Direct restore drops the old key 10 and names its removal (#2227).
    Replay::both({seeded, {{D{{}, {1}}, update}, changed, replace}});
    // A cycle after an invalidation publishes every entry afresh.
    Replay::both({seeded, {{Replay::Invalidate{}}, std::nullopt, std::nullopt}, {{changed}, changed, D{{{1, IntBookDelta{{{12, 200}}, {}}}, {2, {}}}, {}}}});
}

} // namespace

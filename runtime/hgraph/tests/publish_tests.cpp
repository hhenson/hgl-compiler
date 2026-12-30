// Unit tests of a `publish` (services.h; the language's SVC-50, SVC-52, SVC-53,
// SVC-55; core's CSVC-43 to CSVC-47), on graphs written by hand as the compiler
// is to write them, in simulation. Each line of a run has its time, in smallest
// steps after the start.
#include "service_nodes.h"

#include <hglrt/channel_calls.h>
#include <hglrt/references.h>
#include <hglrt/sources.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <array>
#include <functional>
#include <map>
#include <optional>
#include <stdexcept>
#include <string>
#include <string_view>
#include <vector>

namespace {

namespace services = hglrt::services;
using hglrt::i64;
using hglrt::testing::Dense;
using hglrt_test::Ran;
using hglrt_test::ran;
using hglrt_test::replayed;
using hglrt_test::said;
using hgraph::Port;
using hgraph::TS;
using hgraph::Wiring;

/// A trace's cell with no tick, as HGL writes it.
constexpr auto _ = std::nullopt;

constexpr std::string_view audit = "test::audit";

/// Writes the dictionary as it ticks: what it holds, then its delta.
struct Journal {
    static constexpr auto name = "test::journal";

    static void eval(hgraph::In<"events", services::detail::DictionarySchema<TS<i64>>> events,
                     hgraph::DateTime now) {
        const auto text = [](const auto& entries) {
            std::map<std::uint64_t, i64> sorted;
            for (const auto& [id, value] : entries) {
                sorted.emplace(id.number, value);
            }
            std::string written;
            for (const auto& [id, value] : sorted) {
                written += " " + std::to_string(id) + ":" + std::to_string(value);
            }
            return written;
        };
        const auto delta = hglrt::fn_delta_value(events);
        std::string removed;
        for (const auto& id : delta.removed) {
            removed += " -" + std::to_string(id.number);
        }
        said(now, "holds" + text(hglrt::checked_whole(events)) + ", delta" + text(delta.updated) + removed);
    }
};

/// A client of `audit`, in a child that gives nothing.
struct Audits {
    static constexpr auto name = "test::audits";
    static void compose(Wiring& wiring, Port<TS<i64>> event) {
        services::Publish<TS<i64>>{audit}(wiring, event);
    }
};
struct Idle {
    static constexpr auto name = "test::idle";
    static void compose(Wiring&, Port<TS<i64>>) {}
};

/// `Audits` with `event` while `on` is 1.
void audits_while(Wiring& wiring, const Dense<i64>& on, const Dense<i64>& event) {
    using Client = services::Sink<Audits>;
    using Other = services::Sink<Idle>;
    std::vector<hgraph::SwitchBranchGraph> branches;
    branches.push_back({hgraph::Value{i64{1}}, hgraph::compile_subgraph<Client>(wiring)});
    branches.push_back({hgraph::Value{i64{0}}, hgraph::compile_subgraph<Other>(wiring)});
    const std::array<hgraph::WiringPortRef, 1> inputs{replayed(wiring, event).erased()};
    services::holding_sink(
        wiring,
        Port<services::Nothing>{wiring, hgraph::compiled::switch_(wiring, replayed(wiring, on).erased(), inputs,
                                                                  std::move(branches))},
        {audit});
}

/// A run of `Journal` over an instance of `audit` with the clients `clients`.
Ran journal(bool fed_back, const std::function<void(Wiring&)>& clients) {
    return ran([&](Wiring& wiring) {
        hgraph::wire<Journal>(wiring, services::open_publish<TS<i64>>(wiring, audit, fed_back));
        clients(wiring);
        services::close(wiring, audit);
    });
}

TEST_CASE("a chosen feed output decides the feedback on a publish (SVC-53)") {
    using Events = services::detail::DictionarySchema<TS<i64>>;
    const auto selected = [](bool depends) {
        return ran([=](Wiring& wiring) {
            const auto events = services::open_wired_publish<TS<i64>>(wiring, audit, false);
            services::open_feed<Events>("test::posted");
            services::begin_adaptor({audit, "test::posted"});
            hgraph::wire<Journal>(wiring, events);
            services::serve_feed(wiring, "test::posted", depends ? events : hglrt::never<Events>(wiring));
            services::end_adaptor(wiring);
            services::Publish<TS<i64>>{audit}(wiring, replayed(wiring, Dense<i64>{10}));
            services::check_cycles();
            services::close(wiring, audit);
            services::close(wiring, "test::posted");
        });
    };
    CHECK(selected(false) == Ran{{"0: holds 1:10, delta 1:10"}, 1});
    CHECK(selected(true) == Ran{{"0: holds, delta", "1: holds 1:10, delta 1:10"}, 2});
}

TEST_CASE("a join, a tick and a removal reach the adaptor at once, or a step later (SVC-53, CSVC-46, CSVC-44)") {
    // SVC-53's `journal`: A is in the run's graph, and B in a child built in
    // the second cycle and removed in the fourth.
    const auto clients = [](Wiring& wiring) {
        services::Publish<TS<i64>>{audit}(wiring, replayed(wiring, Dense<i64>{10}));
        audits_while(wiring, {_, 1, _, 0}, {_, 20});
    };
    CHECK(journal(false, clients) ==
          Ran{{"0: holds 1:10, delta 1:10", "1: holds 1:10 2:20, delta 2:20", "3: holds 1:10, delta -2"}, 3});
    CHECK(journal(true, clients) == Ran{{"0: holds, delta", "1: holds 1:10, delta 1:10",
                                         "2: holds 1:10 2:20, delta 2:20", "4: holds 1:10, delta -2"},
                                        5});
}

TEST_CASE("a client built with its argument valid joins in that cycle, though nothing ticks (SVC-55, CSVC-45)") {
    const auto client = [](Wiring& wiring) { audits_while(wiring, {_, _, 1}, {7}); };
    CHECK(journal(false, client) == Ran{{"0: holds, delta", "2: holds 1:7, delta 1:7"}, 2});
    CHECK(journal(true, client) == Ran{{"0: holds, delta", "3: holds 1:7, delta 1:7"}, 3});
}

TEST_CASE("a client removed as its argument ticks is a removal alone (SVC-55, CSVC-47)") {
    const auto client = [](Wiring& wiring) { audits_while(wiring, {1, _, 0}, {7, _, 8}); };
    CHECK(journal(false, client) == Ran{{"0: holds 1:7, delta 1:7", "2: holds, delta -1"}, 2});
    CHECK(journal(true, client) ==
          Ran{{"0: holds, delta", "1: holds 1:7, delta 1:7", "3: holds, delta -1"}, 4});
}

TEST_CASE("a client with no entry changes nothing as it is removed (SVC-55, CSVC-45)") {
    const auto client = [](Wiring& wiring) { audits_while(wiring, {1, _, 0}, {_, _, _, 8}); };
    CHECK(journal(false, client) == Ran{{"0: holds, delta"}, 3});
}

TEST_CASE("two equal calls are two clients, and consecutive ticks stay apart (SVC-50, CSVC-14, CSVC-43)") {
    const auto clients = [](Wiring& wiring) {
        const auto event = replayed(wiring, Dense<i64>{1, 2, 3});
        services::Publish<TS<i64>>{audit}(wiring, event);
        services::Publish<TS<i64>>{audit}(wiring, event);
    };
    CHECK(journal(true, clients) ==
          Ran{{"0: holds, delta", "1: holds 1:1 2:1, delta 1:1 2:1", "2: holds 1:2 2:2, delta 1:2 2:2",
               "3: holds 1:3 2:3, delta 1:3 2:3"},
              4});
}

TEST_CASE("a run that ends drops what a feedback has not delivered (CSVC-43, CSVC-46)") {
    const auto run = ran(
        [](Wiring& wiring) {
            hgraph::wire<Journal>(wiring, services::open_publish<TS<i64>>(wiring, audit, true));
            services::Publish<TS<i64>>{audit}(wiring, replayed(wiring, Dense<i64>{1, 2, 3}));
            services::close(wiring, audit);
        },
        std::chrono::microseconds{3});
    CHECK(run == Ran{{"0: holds, delta", "1: holds 1:1, delta 1:1", "2: holds 1:2, delta 1:2"}, 3});
}

TEST_CASE("a child said to hold a channel's call before its graph says how it receives is named as misuse") {
    namespace channels = hglrt::channels;
    CHECK_THROWS_WITH(ran([](Wiring& wiring) {
                          const auto set = services::detail::composing();
                          set->channels.try_emplace("test::wire",
                                                    services::detail::ChannelSite{typeid(i64), nullptr, nullptr});
                          const auto child = replayed(wiring, Dense<i64>{1});
                          services::detail::composed_later({"test::wire"});
                          services::holding(wiring, child, {"test::wire"});
                      }),
                      doctest::Contains("before its graph says how it receives"));
}

/// Structural bundle with two fields wired from separate sources (SVC-51, EXPR-9).
using PairBundle = hgraph::UnNamedTSB<hgraph::Field<"n", TS<i64>>, hgraph::Field<"m", TS<i64>>>;

/// Reads a `publish` dictionary of `PairBundle` entries as each client ticks.
struct PairJournal {
    static constexpr auto name = "test::pair_journal";

    static void eval(hgraph::In<"entries", services::detail::DictionarySchema<PairBundle>> entries,
                     hgraph::DateTime now) {
        std::map<std::uint64_t, std::string> written;
        for (const auto& [key, entry] : entries.modified_items()) {
            const auto n = hglrt::child<0>(entry);
            const auto m = hglrt::child<1>(entry);
            if (hglrt::fn_valid(n) && hglrt::fn_valid(m)) {
                written.emplace(hglrt::keyed_detail::key_of<hglrt::requestor_id>(key).number,
                                std::to_string(n.value()) + "/" + std::to_string(m.value()));
            }
        }
        std::string line;
        for (const auto& [id, text] : written) {
            if (!line.empty()) {
                line += ' ';
            }
            line += std::to_string(id) + ":" + text;
        }
        said(now, line);
    }
};

Port<PairBundle> pair_literal(Wiring& wiring, const Port<TS<i64>>& n, const Port<TS<i64>>& m) {
    return Port<PairBundle>{
        wiring, hgraph::WiringPortRef::structural_source(hgraph::schema_descriptor<PairBundle>::ts_meta(),
                                                         {n.erased(), m.erased()})};
}

Ran pair_journal(bool fed_back, const std::function<void(Wiring&)>& clients) {
    return ran([&](Wiring& wiring) {
        hgraph::wire<PairJournal>(wiring, services::open_publish<PairBundle>(wiring, audit, fed_back));
        clients(wiring);
        services::close(wiring, audit);
    });
}

TEST_CASE("a publish of a structural bundle constructed at the call site wires its field endpoints (SVC-51, EXPR-9)") {
    const auto direct = [](Wiring& wiring) {
        services::Publish<PairBundle>{audit}(
            wiring, pair_literal(wiring, replayed(wiring, Dense<i64>{1}),
                                 replayed(wiring, Dense<i64>{10, _, _, _, _, 20})));
    };
    CHECK(pair_journal(false, direct) == Ran{{"0: 1:1/10", "5: 1:1/20"}, 2});
    CHECK(pair_journal(true, direct) == Ran{{"0: ", "1: 1:1/10", "6: 1:1/20"}, 4});

    const auto with_constant = [](Wiring& wiring) {
        services::Publish<PairBundle>{audit}(
            wiring, pair_literal(wiring, replayed(wiring, Dense<i64>{1, _, 2}),
                                 hglrt::constant<i64>(wiring, 99)));
    };
    CHECK(pair_journal(false, with_constant) == Ran{{"0: 1:1/99", "2: 1:2/99"}, 2});
    CHECK(pair_journal(true, with_constant) == Ran{{"0: ", "1: 1:1/99", "3: 1:2/99"}, 4});

    const auto n_later = [](Wiring& wiring) {
        services::Publish<PairBundle>{audit}(
            wiring, pair_literal(wiring, replayed(wiring, Dense<i64>{1, _, 2}),
                                 replayed(wiring, Dense<i64>{10})));
    };
    CHECK(pair_journal(true, n_later) == Ran{{"0: ", "1: 1:1/10", "3: 1:2/10"}, 4});

    const auto m_arrives_later = [](Wiring& wiring) {
        services::Publish<PairBundle>{audit}(
            wiring, pair_literal(wiring, replayed(wiring, Dense<i64>{1}),
                                 replayed(wiring, Dense<i64>{_, _, 10})));
    };
    CHECK(pair_journal(false, m_arrives_later) == Ran{{"0: ", "2: 1:1/10"}, 2});
    CHECK(pair_journal(true, m_arrives_later) == Ran{{"0: ", "1: ", "3: 1:1/10"}, 4});
}

} // namespace

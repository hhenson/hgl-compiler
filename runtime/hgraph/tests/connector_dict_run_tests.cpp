// Integration tests of a native adaptor in a run whose channel carries a
// dictionary's deltas (arrivals.h): what the plain call and `conflate` publish
// of offers that join or merge. connector_run_tests.cpp has the other results;
// one compile of both would take 2.3 GB under the sanitizers.
#include <hglrt/channel_calls.h>
#include <hglrt/channels.h>
#include <hglrt/hglrt.h>

#include <doctest/doctest.h>

#include <chrono>
#include <memory>
#include <optional>
#include <string>
#include <utility>
#include <vector>

namespace {

using hglrt::i64;
using hglrt::channels::Adaptors;
using hglrt::channels::Form;
using hgraph::TS;
using namespace std::chrono_literals;

namespace channels = hglrt::channels;

using Texts = std::vector<std::string>;

/// The form of `dict<i64, dict<i64, i64>>`, and the provider of a channel of it
/// that is sent nothing: it offers what the test says as it starts.
using Shelf = hgraph::TSD<i64, hgraph::TSD<i64, TS<i64>>>;
using Books = hglrt::dict_delta<i64, i64>;
using ShelfDelta = hglrt::dict_delta<i64, hglrt::dict<i64, i64>>;
struct shelf_hgl {
    struct options {
        std::vector<ShelfDelta> offers;
    };
    using connector = hglrt::connector<ShelfDelta>;
    static std::unique_ptr<shelf_hgl> make(const options& given, connector& out) {
        return std::make_unique<shelf_hgl>(given, out);
    }
    shelf_hgl(const options& given, connector& out) : given_(given), out_(out) {}

    void start() {
        for (const ShelfDelta& offer : given_.offers) {
            CHECK(out_.try_send(offer));
        }
    }
    void stop() {}

  private:
    const options& given_;
    connector& out_;
};

/// What the test under way saw, in order, and the text that stops the run.
struct Seen {
    Texts texts;
    std::string last;
};
Seen* seen = nullptr;

/// What a channel is offered in turn, a batch for each cycle that takes one, and
/// what the taking cycles did to the result.
struct Batches {
    std::vector<std::vector<ShelfDelta>> left;
    hglrt::connector<ShelfDelta>* out = nullptr;
    std::vector<bool> ticked{};
    std::vector<std::optional<hglrt::datetime>> modified{};

    void offer() {
        for (const ShelfDelta& change : left.front()) {
            CHECK(out->try_send(change));
        }
        left.erase(left.begin());
    }
};
Batches* batches = nullptr;

/// Offers the first batch as it starts. `NextBatch` offers the others.
struct batches_hgl {
    struct options {};
    using connector = hglrt::connector<ShelfDelta>;
    static std::unique_ptr<batches_hgl> make(const options&, connector& out) {
        batches->out = &out;
        return std::make_unique<batches_hgl>();
    }
    void start() { batches->offer(); }
    void stop() {}
};

/// Runs after the call in each cycle that the channel woke, which has taken the
/// batch before, and offers the next for a cycle of its own, or stops the run.
struct NextBatch {
    static constexpr auto name = "test::next_batch";

    static void eval(hgraph::In<"wake", TS<i64>, hgraph::InputValidity::Unchecked>,
                     hgraph::In<"value", Shelf, hgraph::InputValidity::Unchecked> value,
                     hgraph::EngineControlView engine) {
        batches->ticked.push_back(hglrt::fn_modified(value));
        batches->modified.push_back(hglrt::fn_last_modified(value));
        if (batches->left.empty()) {
            engine.request_stop();
        } else {
            batches->offer();
        }
    }
};

/// Writes each tick of a `Shelf` to `seen`: its delta, and what it then holds.
struct SeeShelf {
    static constexpr auto name = "test::see_shelf";

    static void eval(hgraph::In<"value", Shelf> value, hgraph::EngineControlView engine) {
        seen->texts.push_back(hglrt::text_of(hglrt::fn_delta_value(value)));
        seen->texts.push_back("holds " + hglrt::text_of(*hglrt::whole<Shelf>::read(value)));
        if (seen->texts.back() == seen->last) {
            engine.request_stop();
        }
    }
};

/// Reads the status, as a call's client does.
struct ReadStatus {
    static constexpr auto name = "test::read_status";
    static void eval(hgraph::In<"status", TS<hglrt::channel_status>>) {}
};

/// What a call that receives in the form F publishes of `offers`, until it holds
/// `last`.
template <Form F>
Texts shelved(std::vector<ShelfDelta> offers, std::string last) {
    Seen saw;
    seen = &saw;
    saw.last = "holds " + std::move(last);
    Adaptors adaptors;
    auto& channel = adaptors.bind<shelf_hgl, void, Shelf>({std::move(offers)}, {.form = F});
    const auto entry = [&](hgraph::Wiring& wiring, hglrt::datetime) {
        const auto wake = adaptors.wake(wiring, channel);
        hgraph::wire<ReadStatus>(wiring, channels::status(wiring, wake, channel));
        hgraph::wire<SeeShelf>(wiring, channels::take<F, Shelf>(wiring, wake, channel));
    };
    (void)hglrt::testing::run(entry, {.length = 60s}, hglrt::testing::Mode::real_time);
    return saw.texts;
}

} // namespace

TEST_SUITE("connector_run") {

TEST_CASE("CSVC-3, CSVC-20: the plain call publishes each arrival as its change, offers that join as one") {
    CHECK(shelved<Form::plain>({{{{1, Books{{{1, 1}}, {}}}}, {}},
                                {{{2, Books{{{1, 2}}, {}}}}, {}},
                                {{{1, Books{{{2, 3}}, {}}}}, {2}}},
                               "[1: [1: 1, 2: 3]]") ==
          Texts{"delta<dict<i64, dict<i64, i64>>>(updated: [1: delta<dict<i64, i64>>(updated: [1: 1], removed: []), "
                "2: delta<dict<i64, i64>>(updated: [1: 2], removed: [])], removed: [])",
                "holds [1: [1: 1], 2: [1: 2]]",
                "delta<dict<i64, dict<i64, i64>>>(updated: [1: delta<dict<i64, i64>>(updated: [2: 3], removed: [])], "
                "removed: [2])",
                "holds [1: [1: 1, 2: 3]]"});
}

TEST_CASE("CSVC-11, END-5: conflate publishes what its offers come to in one tick") {
    // Key 1 is set, removed and set again with other keys: it holds the last alone.
    CHECK(shelved<Form::conflate>({{{{1, Books{{{1, 1}, {2, 2}}, {}}}}, {}},
                                   {{}, {1}},
                                   {{{1, Books{{{3, 3}}, {}}}}, {}}},
                                  "[1: [3: 3]]") ==
          Texts{"delta<dict<i64, dict<i64, i64>>>(updated: [1: delta<dict<i64, i64>>(updated: [3: 3], removed: [])], "
                "removed: [])",
                "holds [1: [3: 3]]"});
}

TEST_CASE("CSVC-3, CSVC-11, END-5: conflate is silent where its offers leave what the result holds") {
    // Key 2 holds nothing. It is removed and set again with nothing in it, which
    // hgraph would wake a reader for, were it given the one and then the other.
    Batches offered{{{{{{1, Books{{{10, 100}}, {}}}, {2, Books{}}}, {}}},
                     {{{}, {2}}, {{{2, Books{}}}, {}}},
                     {{{{1, Books{{{10, 101}}, {}}}}, {}}}}};
    batches = &offered;
    Seen saw;
    seen = &saw;
    Adaptors adaptors;
    auto& channel = adaptors.bind<batches_hgl, void, Shelf>({}, {.form = Form::conflate});
    const auto entry = [&](hgraph::Wiring& wiring, hglrt::datetime) {
        const auto wake = adaptors.wake(wiring, channel);
        const auto shelf = channels::take<Form::conflate, Shelf>(wiring, wake, channel);
        hgraph::wire<ReadStatus>(wiring, channels::status(wiring, wake, channel));
        hgraph::wire<SeeShelf>(wiring, shelf);
        hgraph::wire<NextBatch>(wiring, wake, shelf);
    };
    (void)hglrt::testing::run(entry, {.length = 60s}, hglrt::testing::Mode::real_time);
    CHECK(offered.ticked == std::vector{true, false, true});
    REQUIRE(offered.modified.size() == 3);
    REQUIRE(offered.modified[0].has_value());
    CHECK(offered.modified[1] == offered.modified[0]);
    CHECK(offered.modified[2] > offered.modified[1]);
    CHECK(saw.texts == Texts{"delta<dict<i64, dict<i64, i64>>>(updated: [1: delta<dict<i64, i64>>(updated: [10: 100], "
                             "removed: []), 2: delta<dict<i64, i64>>(updated: [], removed: [])], removed: [])",
                             "holds [1: [10: 100], 2: []]",
                             "delta<dict<i64, dict<i64, i64>>>(updated: [1: delta<dict<i64, i64>>(updated: [10: 101], "
                             "removed: [])], removed: [])",
                             "holds [1: [10: 101], 2: []]"});
}

} // TEST_SUITE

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

} // TEST_SUITE

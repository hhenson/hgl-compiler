// Integration tests of a native adaptor in a run (channels.h): the wake, the
// marks of its cycles and the nodes of a call, on hgraph's executor in real
// time, with providers written by hand as an author writes them. They are a
// program of their own, `hglrt_integration_tests`, and wait on events: a node
// stops the run once it has seen what the test is about, and the `length` of a
// run only ends one that hangs. connector_tests.cpp has the connector alone.
// connector_calls_run_tests.cpp has the calls in a child and by name.
#include "connector_running.h"

#include <algorithm>
#include <chrono>
#include <memory>
#include <optional>
#include <stdexcept>
#include <string>
#include <thread>
#include <vector>

using namespace hglrt_connector_run_test;

namespace {

using hglrt::list;
using hglrt::channels::Form;

using Texts = std::vector<std::string>;

/// `See` for a connection of a form with a delta of its own, which it writes.
template <class Schema>
struct SeeDelta {
    static constexpr auto name = "test::see_delta";

    static void eval(hgraph::In<"value", Schema> value, hgraph::Scalar<"name", str> name, hgraph::DateTime now,
                     hgraph::EngineControlView engine) {
        seen->entries.push_back({now, name.value() + " " + hglrt::text_of(hglrt::fn_delta_value(value))});
        if (seen->entries.back().text == seen->last) {
            engine.request_stop();
        }
    }
};

// ---- A provider in the shape `hgl prepare` writes ----------------------------

using Line = hglrt::result<std::optional<str>>;

// ---- A provider that the test scripts ------------------------------------------

/// The provider of a channel of `bool` that is sent nothing: it offers two.
struct gate_hgl {
    struct options {};
    using connector = hglrt::connector<bool>;
    static std::unique_ptr<gate_hgl> make(const options&, connector& out) {
        return std::make_unique<gate_hgl>(out);
    }
    explicit gate_hgl(connector& given) : out(given) {}

    void start() {
        CHECK(out.try_send(true));
        CHECK(out.try_send(false));
    }
    void stop() {}

    connector& out;
};

} // namespace

TEST_SUITE("connector_run") {

TEST_CASE("CSVC-9: a provider with a thread of its own, in a run") {
    Seen saw;
    seen = &saw;
    saw.last = "line ok(null)";
    {
        Adaptors adaptors;
        auto& file = adaptors.bind<file_reader_hgl>({.file_name_hgl = "a.txt", .follow_hgl = false},
                                                    {.names = {"file_reader", "file_input"}, .max_pending = 1});
        run([&](hgraph::Wiring& wiring, datetime) {
            const auto wake = adaptors.wake(wiring, file);
            see(wiring, "status", channels::status(wiring, wake, file));
            see(wiring, "line", channels::take<Form::plain, TS<Line>>(wiring, wake, file));
        });
    }
    CHECK(saw.texts("status") == Texts{"status channel_status.not_connected",
                                       "status channel_status.connecting", "status channel_status.connected"});
    CHECK(saw.texts("line") == Texts{"line ok(\"a.txt:1\")", "line ok(\"a.txt:2\")", "line ok(\"a.txt:3\")",
                                     "line err(error(message: \"the file is short\", code: \"file.short\"))",
                                     "line ok(null)"});
    // One in a cycle (CSVC-3, CSVC-13).
    for (const char* of : {"status", "line"}) {
        std::optional<datetime> before;
        for (const std::string& text : saw.texts(of)) {
            const datetime at = saw.at(text);
            CHECK((!before.has_value() || *before < at));
            before = at;
        }
    }
}

/// The argument of a call that sends what it receives: the first value, then
/// each arrival, one more.
struct Next {
    static constexpr auto name = "test::next";
    static void eval(hgraph::In<"first", TS<i64>> first,
                     hgraph::In<"received", TS<i64>, hgraph::InputValidity::Unchecked> received,
                     hgraph::Out<TS<i64>> out) {
        if (received.valid() && received.modified()) {
            out.set(received.value() + 1);
        } else if (first.modified()) {
            out.set(first.value());
        }
    }
};

TEST_CASE("SVC-25: what is sent may depend on what is received in the cycle") {
    Wire wire;
    wire.saw.last = "received 14";
    wire_hgl::on_value = [](auto& out, i64 value) { CHECK(out.try_send(value * 2)); };
    run([&](hgraph::Wiring& wiring, datetime start) {
        const auto received = channels::take<Form::plain, TS<i64>>(wiring, wire.wake(wiring), wire.channel);
        see(wiring, "received", received);
        channels::give(wiring, hgraph::wire<Next>(wiring, plan(wiring, start, {{0us, 1}}), received),
                       wire.channel);
    });
    // Each send is of the cycle that received what it depends on, so nothing
    // is sent twice and each reply is of a later cycle.
    CHECK(wire.saw.texts("received") == Texts{"received 2", "received 6", "received 14"});
    CHECK(wire.saw.texts("adaptor given") ==
          Texts{"adaptor given 1", "adaptor given 3", "adaptor given 7", "adaptor given 15"});
    CHECK(wire.saw.at("received 2") < wire.saw.at("received 6"));
}

/// Takes a while over its first value, and notes the clock as it ends.
struct Slow {
    static constexpr auto name = "test::slow";
    static inline std::optional<datetime> ended;
    static void eval(hgraph::In<"value", TS<i64>>, hgraph::DateTime now) {
        if (!ended.has_value()) {
            // The event is the clock's: two milliseconds past the cycle's time.
            while (hgraph::engine_clock::now() < now + 2ms) {
                std::this_thread::yield();
            }
            ended = std::chrono::floor<std::chrono::microseconds>(hgraph::engine_clock::now());
        }
    }
};

TEST_CASE("CSVC-1: a cycle that an arrival left pending makes due has the host clock's time") {
    Wire wire;
    wire.saw.last = "received 2";
    Slow::ended.reset();
    wire_hgl::on_start = [](auto& out) {
        CHECK(out.try_send(1));
        CHECK(out.try_send(2));
    };
    run([&](hgraph::Wiring& wiring, datetime) {
        const auto received = channels::take<Form::plain, TS<i64>>(wiring, wire.wake(wiring), wire.channel);
        see(wiring, "received", received);
        hgraph::wire<Slow>(wiring, received);
    });
    REQUIRE(Slow::ended.has_value());
    CHECK(wire.saw.at("received 2") >= *Slow::ended);
}

TEST_CASE("CSVC-1, CSVC-22: an offer in `start` runs no cycle before the run's start") {
    Wire wire;
    wire.saw.last = "received 1";
    wire_hgl::on_start = [](auto& out) {
        CHECK(out.try_send(1));
        out.set_status(channel_status::connected);
    };
    const datetime start = std::chrono::floor<hglrt::duration>(hgraph::engine_clock::now()) + 50ms;
    run(
        [&](hgraph::Wiring& wiring, datetime) {
            see(wiring, "received",
                channels::take<Form::plain, TS<i64>>(wiring, wire.wake(wiring), wire.channel));
        },
        {.start = start, .length = 60s});
    CHECK(wire.saw.at("status channel_status.not_connected") == start);
    CHECK(wire.saw.at("received 1") == start);
}

TEST_CASE("CSVC-3: burst publishes one list, and conflate the latest") {
    Wire wire{{.form = Form::burst}};
    const auto offers = [](auto& out) {
        for (const i64 value : {1, 2, 3}) {
            CHECK(out.try_send(value));
        }
    };
    wire_hgl::on_start = offers;
    wire.saw.last = "received [1, 2, 3]";
    run([&](hgraph::Wiring& wiring, datetime) {
        see(wiring, "received", channels::take<Form::burst, TS<i64>>(wiring, wire.wake(wiring), wire.channel));
    });
    CHECK(wire.saw.texts("received").size() == 1);

    Wire latest{{.form = Form::conflate, .max_pending = 1}};
    wire_hgl::on_start = offers;
    latest.saw.last = "received 3";
    run([&](hgraph::Wiring& wiring, datetime) {
        see(wiring, "received",
            channels::take<Form::conflate, TS<i64>>(wiring, latest.wake(wiring), latest.channel));
    });
    CHECK(latest.saw.texts("received") == Texts{"received 3"});
}

TEST_CASE("CSVC-3, CSVC-20: an arrival of a delta publishes that change alone") {
    using Prices = hgraph::TSD<str, TS<i64>>;
    using Change = hglrt::dict_delta<str, i64>;
    Seen saw;
    seen = &saw;
    saw.last = "price delta<dict<str, i64>>(updated: [], removed: [\"b\"])";
    static std::vector<Change> offers;
    // Each names `b`, so none joins the one before it (CSVC-20, item 5).
    offers = {{{{"a", 1}, {"b", 2}}, {}}, {{{"b", 3}}, {}}, {{}, {"b"}}};
    struct Quotes {
        struct options {};
        using connector = hglrt::connector<Change>;
        static std::unique_ptr<Quotes> make(const options&, connector& out) {
            return std::make_unique<Quotes>(out);
        }
        explicit Quotes(connector& given) : out(given) {}
        void start() {
            for (const Change& offer : offers) {
                CHECK(out.try_send(offer));
            }
        }
        void stop() {}
        connector& out;
    };
    Adaptors adaptors;
    auto& quotes = adaptors.bind<Quotes, void, Prices>({}, {.names = {"quotes", "prices"}});
    run([&](hgraph::Wiring& wiring, datetime) {
        const auto taken = channels::take<Form::plain, Prices>(wiring, adaptors.wake(wiring, quotes), quotes);
        hgraph::wire<SeeDelta<Prices>>(wiring, taken, str{"price"});
    });
    CHECK(saw.texts("price") == Texts{"price delta<dict<str, i64>>(updated: [\"a\": 1, \"b\": 2], removed: [])",
                                      "price delta<dict<str, i64>>(updated: [\"b\": 3], removed: [])",
                                      "price delta<dict<str, i64>>(updated: [], removed: [\"b\"])"});
}

TEST_CASE("CSVC-18: adaptors start after every node and stop before any, in a run with no cycle too") {
    Wire wire;
    const auto entry = [&](hgraph::Wiring& wiring, datetime) { (void)wire.wake(wiring); };
    Texts first{"node status start", "node error start", "adaptor start"};
    SUBCASE("a run with a cycle") {
        wire.saw.last = "status channel_status.not_connected";
        run(entry);
        REQUIRE(wire.saw.entries.size() == 7);
        CHECK(wire.saw.texts()[3] == wire.saw.last);
    }
    SUBCASE("CSVC-22: a `length` of nothing") {
        run(entry, {.length = 0us});
        REQUIRE(wire.saw.entries.size() == 6);
    }
    Texts texts = wire.saw.texts();
    std::ranges::sort(texts.begin(), texts.begin() + 2, std::greater{});
    CHECK(Texts(texts.begin(), texts.begin() + 3) == first);
    CHECK(texts[texts.size() - 3] == "adaptor stop");
}

TEST_CASE("CSVC-30: a failure names the adaptor and its phase, and every node still stops") {
    Wire wire;
    const auto fails = [](const char* what) { return [what](auto&&...) { throw std::runtime_error(what); }; };
    const char* phase = "";
    Texts calls{"adaptor start", "adaptor given 1", "adaptor stop"};
    SUBCASE("start") {
        phase = "start";
        wire_hgl::on_start = fails("start");
        calls = {"adaptor start"};
    }
    SUBCASE("the input entry") {
        phase = "evaluate";
        wire_hgl::on_value = fails("evaluate");
    }
    SUBCASE("the `stop` that a terminal `failed` brings about, in evaluation") {
        phase = "evaluate";
        wire_hgl::on_value = [](auto& out, i64) { out.end_failed(hglrt::make_error("ended")); };
        wire_hgl::on_stop = fails("evaluate");
    }
    SUBCASE("the run's own `stop`") {
        phase = "stop";
        wire_hgl::on_stop = fails("stop");
        wire.saw.last = "status channel_status.not_connected";
    }
    const error failure = failure_of([&](hgraph::Wiring& wiring, datetime start) {
        channels::live(wiring, wire.channel);
        channels::give(wiring, plan(wiring, start, {{0us, 1}}), wire.channel);
        (void)wire.wake(wiring);
    });
    CHECK(failure.message == phase);
    CHECK(failure.context->phase == phase);
    CHECK(failure.context->node == "wire_client serving wire at \"venue\"");
    CHECK(wire.saw.texts("adaptor") == calls);
    CHECK(wire.saw.texts("node status stop").size() == 1);
    CHECK(wire.saw.texts("node error stop").size() == 1);
}

TEST_CASE("CSVC-9, item 9: a run lets every token go, as its cycles end and where one fails") {
    Wire wire;
    std::vector<i64> ended;
    // The first is let go in the run, and the others by its failure.
    std::vector<std::size_t> ended_at_take;
    const auto with = [&](i64 number) {
        return hglrt::token(&ended, [&ended, number](void*) { ended.push_back(number); });
    };
    wire_hgl::on_start = [&](auto& out) {
        for (const i64 number : {1, 2, 3}) {
            CHECK(out.try_send(number, with(number)));
        }
    };
    wire_hgl::on_value = [&](auto&, i64 value) {
        ended_at_take.push_back(ended.size());
        if (value == 2) {
            throw std::runtime_error("the second");
        }
    };
    const error failure = failure_of([&](hgraph::Wiring& wiring, datetime) {
        const auto woken = wire.wake(wiring);
        channels::live(wiring, wire.channel);
        channels::give(wiring, channels::take<Form::plain, TS<i64>>(wiring, woken, wire.channel), wire.channel);
    });
    CHECK(failure.message == "the second");
    CHECK(ended_at_take == std::vector<std::size_t>{0, 1});
    CHECK(ended == std::vector<i64>{1, 2, 3});
}

// A list of deltas that are `bool` holds bits.
TEST_CASE("SVC-16: a burst of `bool` crosses at the provider") {
    Wire wire;
    wire.saw.last = "received [true, false]";
    Adaptors adaptors;
    run([&](hgraph::Wiring& wiring, datetime) {
        const hglrt::services::Composing composing;
        const auto opened = channels::serve<gate_hgl, TS<bool>, void>(wiring, adaptors, "m::gate", {},
                                                                      {.names = {"gate_client", "gate", ""}});
        channels::receives("m::gate", Form::burst);
        see(wiring, "received",
            channels::Call<Form::burst, TS<bool>, void, false, false>{}(wiring, str{"m::gate"}, opened.wake));
    });
    CHECK(wire.saw.texts("received") == Texts{"received [true, false]"});
}

TEST_CASE("NATIVE-7: what a value holds crosses, an enum by its members") {
    enum class Theirs { red, green };
    enum class Ours { green = 7, red = 9 };
    const auto crossed = [](const Theirs& value) {
        return channels::member<Theirs, Ours>(value,
                                              {{Theirs::red, Ours::red}, {Theirs::green, Ours::green}});
    };
    CHECK(crossed(Theirs::red) == Ours::red);
    CHECK(channels::within(std::optional{Theirs::green}, crossed) == Ours::green);
    CHECK(!channels::within(std::optional<Theirs>{}, crossed).has_value());
    CHECK(channels::within(list<Theirs>{Theirs::red, Theirs::green}, crossed) ==
          list<Ours>{Ours::red, Ours::green});
    const hglrt::result<Theirs> failed = std::unexpected(hglrt::make_error("no", "c"));
    CHECK(channels::within(failed, crossed).error().code == "c");
    CHECK(channels::within(hglrt::result<Theirs>{Theirs::red}, crossed) == Ours::red);
    CHECK_THROWS(crossed(static_cast<Theirs>(5)));
}

} // TEST_SUITE

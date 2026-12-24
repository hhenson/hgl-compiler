// Integration tests of a native adaptor in a run (channels.h): the wake, the
// marks of its cycles and the nodes of a call, on hgraph's executor in real
// time, with providers written by hand as an author writes them. They are a
// program of their own, `hglrt_integration_tests`, and wait on events: a node
// stops the run once it has seen what the test is about, and the `length` of a
// run only ends one that hangs. connector_tests.cpp has the connector alone.
#include <hglrt/channel_calls.h>
#include <hglrt/channels.h>
#include <hglrt/hglrt.h>

#include <doctest/doctest.h>
#include <hgraph/runtime/executor.h>

#include <algorithm>
#include <array>
#include <atomic>
#include <chrono>
#include <functional>
#include <memory>
#include <optional>
#include <stdexcept>
#include <string>
#include <thread>
#include <utility>
#include <vector>

namespace {

using hglrt::channel_status;
using hglrt::datetime;
using hglrt::error;
using hglrt::i64;
using hglrt::list;
using hglrt::str;
using hglrt::channels::Adaptors;
using hglrt::channels::Channel;
using hglrt::channels::Form;
using hglrt::testing::Bounds;
using hglrt::testing::Mode;
using hgraph::Port;
using hgraph::TS;
using namespace std::chrono_literals;

namespace channels = hglrt::channels;

/// What the test under way saw, in order: the instant and the text of each
/// publication of a named connection, and the calls of its adaptors.
struct Seen {
    struct Entry {
        datetime at;
        std::string text;
    };
    std::vector<Entry> entries;
    /// The entry whose publication stops the run.
    std::string last;

    [[nodiscard]] std::vector<std::string> texts(const std::string& of = "") const {
        std::vector<std::string> out;
        for (const Entry& entry : entries) {
            if (entry.text.starts_with(of)) {
                out.push_back(entry.text);
            }
        }
        return out;
    }
    [[nodiscard]] datetime at(const std::string& text) const {
        for (const Entry& entry : entries) {
            if (entry.text == text) {
                return entry.at;
            }
        }
        FAIL("never seen: " << text);
        return {};
    }
};

Seen* seen = nullptr;

using Texts = std::vector<std::string>;

/// Writes each publication of `value` to `seen`, as `name value`, with its
/// node's `start` and `stop`.
template <class T>
struct See {
    static constexpr auto name = "test::see";

    static void start(hgraph::Scalar<"name", str> name, hgraph::DateTime now) {
        seen->entries.push_back({now, "node " + name.value() + " start"});
    }
    static void eval(hgraph::In<"value", TS<T>> value, hgraph::Scalar<"name", str> name,
                     hgraph::DateTime now, hgraph::EngineControlView engine) {
        seen->entries.push_back({now, name.value() + " " + hglrt::text_of(value.value())});
        if (seen->entries.back().text == seen->last) {
            engine.request_stop();
        }
    }
    static void stop(hgraph::Scalar<"name", str> name, hgraph::DateTime now) {
        seen->entries.push_back({now, "node " + name.value() + " stop"});
    }
};

template <class T>
void see(hgraph::Wiring& wiring, const char* name, const Port<TS<T>>& value) {
    hgraph::wire<See<T>>(wiring, value, str{name});
}

/// Publishes `values`, each at its time after the run's start: the inputs of a
/// test, whose cycles are so scheduled one smallest step after another.
struct Plan {
    static constexpr auto name = "test::plan";
    static constexpr bool schedule_on_start = true;
    using Items = hglrt::testing::Recorded<i64>;

    static void eval(hgraph::Scalar<"items", Items> items, hgraph::DateTime now,
                     hgraph::NodeScheduler scheduler, hgraph::Out<TS<i64>> out) {
        for (const auto& [at, value] : items.value()) {
            if (at == now) {
                out.set(value);
            } else if (at > now) {
                scheduler.schedule(at);
                return;
            }
        }
    }
};

Port<TS<i64>> plan(hgraph::Wiring& wiring, datetime start,
                   const std::vector<std::pair<std::chrono::microseconds, i64>>& values) {
    Plan::Items items;
    for (const auto& [after, value] : values) {
        items.emplace_back(start + after, value);
    }
    return hgraph::wire<Plan>(wiring, items);
}

/// Runs `entry` in real time, for at most the time a run that hangs is given.
void run(const hglrt::testing::Entry& entry, Bounds bounds = {.length = 60s}) {
    (void)hglrt::testing::run(entry, bounds, Mode::real_time);
}

/// The error with which `entry`'s run fails.
error failure_of(const hglrt::testing::Entry& entry) {
    try {
        run(entry);
    } catch (const std::exception& failure) {
        const auto carried = hglrt::carried_error(failure);
        REQUIRE(carried.has_value());
        return *carried;
    }
    FAIL("the run did not fail");
    return {};
}

// ---- A provider in the shape `hgl prepare` writes ----------------------------

/// `export channel file_input() -> result<str?, error>` and
/// `export native adaptor file_reader{file_name: str, follow: bool = false}
/// serves file_input`, as in the module's header.
struct file_reader_hgl {
    struct options {
        hgraph::Str file_name_hgl;
        hgraph::Bool follow_hgl;
    };
    using connector = hglrt::connector<hglrt::result<std::optional<hgraph::Str>>>;

    static std::unique_ptr<file_reader_hgl> make(const options& given, connector& out);

    virtual ~file_reader_hgl() = default;
    virtual void start() = 0;
    virtual void stop() = 0;
};

/// As the author writes it: a thread that reads, which the object's end joins.
class Reader final : public file_reader_hgl {
  public:
    Reader(options given, connector& out) : given_(std::move(given)), out_(out) {}

    void start() override {
        out_.set_status(channel_status::connecting);
        reading_ = std::jthread([this] {
            out_.set_status(channel_status::connected);
            for (int line = 1; line <= 3; ++line) {
                out_.send_blocking(given_.file_name_hgl + ":" + std::to_string(line));
            }
            out_.send_blocking(std::unexpected(hglrt::make_error("the file is short", "file.short")));
            out_.send_blocking(std::nullopt);
            // It never ends, and waits for room until `stop` closes the channel.
            while (!stopped_) {
                out_.send_blocking("more");
            }
        });
    }
    void stop() override { stopped_ = true; }

  private:
    const options given_;
    connector& out_;
    std::atomic<bool> stopped_{false};
    std::jthread reading_;
};

std::unique_ptr<file_reader_hgl> file_reader_hgl::make(const options& given, connector& out) {
    return std::make_unique<Reader>(given, out);
}

using Line = hglrt::result<std::optional<str>>;

// ---- A provider that the test scripts ------------------------------------------

/// A provider of `channel wire(send: i64) -> i64` whose calls do what the test
/// says, on the run's thread.
struct wire_hgl {
    struct options {};
    using connector = hglrt::connector<i64>;
    static std::unique_ptr<wire_hgl> make(const options&, connector& out) {
        return std::make_unique<wire_hgl>(out);
    }
    explicit wire_hgl(connector& given) : out(given) {}

    void start() { said("start"), on_start(out); }
    void stop() { said("stop"), on_stop(out); }
    void on_input(const i64& value) { said("given " + std::to_string(value)), on_value(out, value); }

    static void said(const std::string& what) { seen->entries.push_back({{}, "adaptor " + what}); }

    connector& out;
    static inline std::function<void(connector&)> on_start;
    static inline std::function<void(connector&)> on_stop;
    static inline std::function<void(connector&, i64)> on_value;
};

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

/// Writes each tick of a `Shelf` to `seen`: its delta, and what it then holds.
struct SeeShelf {
    static constexpr auto name = "test::see_shelf";

    static void eval(hgraph::In<"value", Shelf> value, hgraph::DateTime now, hgraph::EngineControlView engine) {
        seen->entries.push_back({now, hglrt::text_of(hglrt::fn_delta_value(value))});
        seen->entries.push_back({now, "holds " + hglrt::text_of(*hglrt::whole<Shelf>::read(value))});
        if (seen->entries.back().text == seen->last) {
            engine.request_stop();
        }
    }
};

/// What a call that receives in the form F publishes of `offers`, until it holds
/// `last`.
template <Form F>
std::vector<std::string> shelved(std::vector<ShelfDelta> offers, std::string last) {
    Seen saw;
    seen = &saw;
    saw.last = "holds " + std::move(last);
    Adaptors adaptors;
    auto& channel = adaptors.bind<shelf_hgl, void, Shelf>({std::move(offers)}, {.form = F});
    run([&](hgraph::Wiring& wiring, datetime) {
        const auto wake = adaptors.wake(wiring, channel);
        see(wiring, "status", channels::status(wiring, wake, channel));
        hgraph::wire<SeeShelf>(wiring, channels::take<F, Shelf>(wiring, wake, channel));
    });
    std::vector<std::string> texts;
    for (const Seen::Entry& entry : saw.entries) {
        if (!entry.text.contains("status")) {
            texts.push_back(entry.text);
        }
    }
    return texts;
}

/// One run of `wire`, and what it saw.
struct Wire {
    Seen saw;
    Adaptors adaptors;
    Channel<wire_hgl>& channel;

    explicit Wire(channels::Settings settings = {})
        : channel(adaptors.bind<wire_hgl>({}, named(std::move(settings)))) {
        seen = &saw;
        current = &channel;
        wire_hgl::on_start = [](auto&) {};
        wire_hgl::on_stop = [](auto&) {};
        wire_hgl::on_value = [](auto&, i64) {};
    }

    /// Wires the wake, the status and its error, both seen.
    Port<TS<i64>> wake(hgraph::Wiring& wiring) {
        const auto woken = adaptors.wake(wiring, channel);
        see(wiring, "status", channels::status(wiring, woken, channel));
        see(wiring, "error", channels::status_error(wiring, woken, channel));
        return woken;
    }

    /// The channel of the run, which a child's `compose` reads.
    static inline Channel<wire_hgl>* current = nullptr;

  private:
    static channels::Settings named(channels::Settings settings) {
        settings.names = {"wire_client", "wire", "venue"};
        return settings;
    }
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

/// Designates `first`, and `second` from the cycle after the tick of `turn` on.
struct Designate {
    static constexpr auto name = "test::designate";
    using Ref = hgraph::REF<TS<i64>>;
    static void eval(hgraph::In<"first", Ref> first, hgraph::In<"second", Ref> second,
                     hgraph::In<"turn", TS<i64>, hgraph::InputValidity::Unchecked> turn,
                     hgraph::NodeScheduler scheduler, hgraph::DateTime now, hgraph::Out<Ref> out) {
        if (scheduler.is_scheduled_now()) {
            out.set(hglrt::designation(second));
        } else if (turn.modified()) {
            scheduler.schedule(now + 1us);
        } else if (!turn.valid()) {
            out.set(hglrt::designation(first));
        }
    }
};

// ---- A call in a child ------------------------------------------------------------

/// `if open { wire{reset: again}(x) }`, its argument made outside the child.
struct Calling {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>> wake, Port<TS<i64>> again) {
        channels::reset(wiring, again, *Wire::current);
        return channels::take<Form::plain, TS<i64>>(wiring, wake, *Wire::current);
    }
};

/// `if open { wire{reset: again}(7) }`, its argument made in the child.
struct CallingWithin {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>> wake, Port<TS<i64>> again) {
        channels::give(wiring, hglrt::constant<i64>(wiring, 7), *Wire::current);
        return Calling::compose(wiring, wake, again);
    }
};

/// The branch of no `else`.
struct Silent {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>>, Port<TS<i64>>) {
        return hglrt::never<TS<i64>>(wiring);
    }
};

/// Wires `if open { Call }`, its result seen as `received`.
template <class Call>
hgraph::WiringPortRef branch(hgraph::Wiring& wiring, const Port<TS<i64>>& open, const Port<TS<i64>>& wake,
                             const Port<TS<i64>>& again) {
    std::vector<hgraph::SwitchBranchGraph> branches;
    branches.push_back({hgraph::Value{i64{1}}, hgraph::compile_subgraph<Call>(wiring)});
    branches.push_back({hgraph::Value{i64{0}}, hgraph::compile_subgraph<Silent>(wiring)});
    const std::array inputs{wake.erased(), again.erased()};
    const hgraph::WiringPortRef result =
        hgraph::compiled::switch_(wiring, open.erased(), inputs, std::move(branches), std::nullopt);
    see(wiring, "received", Port<TS<i64>>{wiring, result});
    return result;
}

TEST_CASE("SVC-40, CSVC-19: a call in a child sends as the child starts, and takes what waited") {
    Wire wire;
    wire.saw.last = "received 72";
    int given = 0;
    wire_hgl::on_value = [&](auto& out, i64 value) { CHECK(out.try_send(value * 10 + ++given)); };
    datetime from;
    bool within = false;
    SUBCASE("its argument made outside") {}
    SUBCASE("its argument made within") {
        within = true;
    }
    run([&](hgraph::Wiring& wiring, datetime start) {
        from = start;
        const auto wake = wire.wake(wiring);
        const auto open = plan(wiring, start, {{0us, 1}, {1us, 0}, {4us, 1}});
        const auto again = plan(wiring, start, {{0us, 1}});
        if (within) {
            branch<CallingWithin>(wiring, open, wake, again);
        } else {
            // It ticks once more while the call is not live, which sends nothing.
            const auto value = plan(wiring, start, {{0us, 7}, {2us, 7}});
            const auto* beside = channels::give_beside(wiring, value, wire.channel);
            wiring.add_rank_dependency(beside, branch<Calling>(wiring, open, wake, again).peered_node());
        }
    });
    // What the first send brought waits for the child's second start.
    CHECK(wire.saw.texts("adaptor given") == Texts{"adaptor given 7", "adaptor given 7"});
    CHECK(wire.saw.texts("received") == Texts{"received 71", "received 72"});
    CHECK(wire.saw.at("received 71") == from + 4us);
}

TEST_CASE("CSVC-13, item 6: a tick of `reset` starts a stopped adaptor, and the start of a child does not") {
    Wire wire;
    wire.saw.last = "status channel_status.connecting";
    int starts = 0;
    wire_hgl::on_start = [&](auto& out) {
        if (++starts == 1) {
            out.end_failed(hglrt::make_error("ended", "wire.ended"));
        } else {
            out.set_status(channel_status::connecting);
        }
    };
    datetime from;
    // `again` ticks before the `failed` is delivered, and then in the cycle of
    // the child's third start; at the second it is held.
    std::function<Port<TS<i64>>(hgraph::Wiring&)> again = [&](hgraph::Wiring& wiring) {
        return plan(wiring, from, {{0us, 1}, {6us, 1}});
    };
    SUBCASE("by a publication") {}
    SUBCASE("TIME-10: by a `ref` result that turns to a connection which holds a value") {
        again = [&](hgraph::Wiring& wiring) {
            return hgraph::wire<Designate>(wiring, hglrt::constant<i64>(wiring, 1),
                                           hglrt::constant<i64>(wiring, 2), plan(wiring, from, {{5us, 1}}))
                .as<TS<i64>>();
        };
    }
    run([&](hgraph::Wiring& wiring, datetime start) {
        from = start;
        const auto open = plan(wiring, start, {{0us, 1}, {2us, 0}, {3us, 1}, {5us, 0}, {6us, 1}});
        branch<Calling>(wiring, open, wire.wake(wiring), again(wiring));
    });
    // The cycle after the first, and so before the child's second start.
    const datetime failed = wire.saw.at("status channel_status.failed");
    CHECK(failed > from);
    CHECK(failed < from + 3us);
    CHECK(wire.saw.at("error error(message: \"ended\", code: \"wire.ended\")") == failed);
    CHECK(starts == 2);
    CHECK(wire.saw.at("status channel_status.connecting") > from + 6us);
}

/// Ticks in the cycle after the one that delivers the error `ended NTH`.
struct After {
    static constexpr auto name = "test::after";
    static void eval(hgraph::In<"error", TS<error>> failure, hgraph::Scalar<"nth", i64> nth,
                     hgraph::NodeScheduler scheduler, hgraph::DateTime now, hgraph::Out<TS<i64>> out) {
        if (scheduler.is_scheduled_now()) {
            out.set(nth.value());
        } else if (failure.modified() && failure.value().message == "ended " + std::to_string(nth.value())) {
            scheduler.schedule(now + 1us);
        }
    }
};

TEST_CASE("SVC-47: `reset` ticks as the connection it is given does, whatever its form") {
    Wire wire;
    int starts = 0;
    // The adaptor ends as it starts, so that each tick of `reset` that follows
    // starts it once more.
    wire_hgl::on_start = [&](auto& out) {
        out.end_failed(hglrt::make_error("ended " + std::to_string(++starts)));
    };
    std::function<void(hgraph::Wiring&, const std::function<Port<TS<i64>>(i64)>&)> resets;
    SUBCASE("a list assembled from two connections") {
        wire.saw.last = "error error(message: \"ended 3\")";
        resets = [&](hgraph::Wiring& wiring, const auto& after) {
            using Pair = hgraph::TSL<TS<i64>, 2>;
            const Port<Pair> pair{
                wiring, hgraph::WiringPortRef::structural_source(hgraph::schema_descriptor<Pair>::ts_meta(),
                                                                 {after(1).erased(), after(2).erased()})};
            channels::reset(wiring, pair, wire.channel);
        };
    }
    SUBCASE("a `ref` result: a tick of what it designates") {
        wire.saw.last = "error error(message: \"ended 3\")";
        resets = [&](hgraph::Wiring& wiring, const auto& after) {
            // It turns to the second connection once the first has ticked.
            const auto designated = hgraph::wire<Designate>(wiring, after(1), after(2), after(1));
            channels::reset(wiring, designated, wire.channel);
        };
    }
    SUBCASE("TIME-10: a `ref` result that turns to a connection which holds a value") {
        wire.saw.last = "error error(message: \"ended 3\")";
        resets = [&](hgraph::Wiring& wiring, const auto& after) {
            const auto held = hglrt::constant<i64>(wiring, 7);
            channels::reset(wiring, hgraph::wire<Designate>(wiring, after(1), held, after(2)), wire.channel);
        };
    }
    run([&](hgraph::Wiring& wiring, datetime) {
        channels::live(wiring, wire.channel);
        const auto failures = channels::status_error(wiring, wire.wake(wiring), wire.channel);
        resets(wiring, [&](i64 nth) { return hgraph::wire<After>(wiring, failures, nth); });
    });
    CHECK(wire.saw.texts("error") == Texts{"error error(message: \"ended 1\")",
                                           "error error(message: \"ended 2\")",
                                           "error error(message: \"ended 3\")"});
    CHECK(starts == 3);
}

// ---- A call by the name of its instance (channel_calls.h) ----------------------

/// Composes `entry` with the instance `m::wire`, which `wire_hgl` serves: it is
/// given ten times what is sent, and offers a tenth of what is received.
void named_run(channels::Settings settings,
               const std::function<void(hgraph::Wiring&, datetime, const channels::Opened&)>& entry) {
    Adaptors adaptors;
    settings.names = {"wire_client", "wire", ""};
    run([&](hgraph::Wiring& wiring, datetime start) {
        const hglrt::services::Composing composing;
        const auto opened = channels::serve<wire_hgl, TS<i64>, TS<i64>>(
            wiring, adaptors, "m::wire", {}, settings, [](const i64& value) { return value / 10; },
            [](const i64& value) { return value * 10; });
        entry(wiring, start, opened);
    });
}

template <Form F, bool Sends>
using Named = channels::Call<F, TS<i64>, TS<i64>, Sends, false>;

TEST_CASE("SVC-12, SVC-30: a graph calls an instance by its name, and values cross at the provider") {
    Wire wire;
    wire.saw.last = "received 8";
    wire_hgl::on_start = [](auto& out) { CHECK(out.try_send(70)); };
    wire_hgl::on_value = [](auto& out, i64 value) { CHECK(out.try_send(value)); };
    named_run({}, [](hgraph::Wiring& wiring, datetime start, const channels::Opened& opened) {
        channels::receives("m::wire", Form::plain);
        const auto sent = plan(wiring, start, {{0us, 8}});
        see(wiring, "received", Named<Form::plain, true>{}(wiring, sent, str{"m::wire"}, opened.wake));
    });
    CHECK(wire.saw.texts("received") == Texts{"received 7", "received 8"});
    CHECK(wire.saw.texts("adaptor given") == Texts{"adaptor given 80"});
}

TEST_CASE("CSVC-19, CSVC-20: a call whose result nothing reads is live, and sends (#2795)") {
    const auto given = [](auto call) {
        Wire wire;
        wire.saw.last = "end 1";
        named_run({}, [&](hgraph::Wiring& wiring, datetime start, const channels::Opened& opened) {
            call(wiring, plan(wiring, start, {{0us, 8}}), opened.wake);
            see(wiring, "end", plan(wiring, start, {{5us, 1}}));
        });
        return wire.saw.texts("adaptor given");
    };
    const auto named = [&]<Form F>(std::integral_constant<Form, F>) {
        return given([](hgraph::Wiring& wiring, const Port<TS<i64>>& sent, const Port<TS<i64>>& wake) {
            channels::receives("m::wire", F);
            (void)Named<F, true>{}(wiring, sent, str{"m::wire"}, wake);
        });
    };
    CHECK(named(std::integral_constant<Form, Form::plain>{}) == Texts{"adaptor given 80"});
    CHECK(named(std::integral_constant<Form, Form::burst>{}) == Texts{"adaptor given 80"});
    CHECK(named(std::integral_constant<Form, Form::conflate>{}) == Texts{"adaptor given 80"});
}

/// `if open { if composes { wire() } }`: whether an ordinary value leaves the call
/// in the child.
template <bool composes>
struct Maybe {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>> wake, Port<TS<i64>>) {
        if constexpr (composes) {
            return Named<Form::plain, false>{}(wiring, str{"m::wire"}, wake);
        } else {
            return hglrt::never<TS<i64>>(wiring);
        }
    }
};

TEST_CASE("CSVC-39, CTRL-15: an instance whose one call is left out of a child holds no arrival (#2729)") {
    const auto taken = [](auto child) {
        Wire wire;
        wire.saw.last = "end 1";
        std::vector<bool> accepted;
        wire_hgl::on_start = [&](auto& out) {
            for (int offer = 0; offer < 2; ++offer) {
                accepted.push_back(out.try_send(70));
            }
        };
        const auto entry = [&](hgraph::Wiring& wiring, datetime start, const channels::Opened& opened) {
            channels::receives("m::wire", Form::plain);
            const auto closed = plan(wiring, start, {{0us, 0}});
            const auto given = branch<decltype(child)>(wiring, closed, opened.wake, closed);
            hglrt::services::holding(wiring, Port<TS<i64>>{wiring, given}, {"m::wire"});
            see(wiring, "end", plan(wiring, start, {{5us, 1}}));
        };
        named_run({.max_pending = 1}, entry);
        return accepted;
    };
    CHECK(taken(Maybe<true>{}) == std::vector{true, false});
    CHECK(taken(Maybe<false>{}) == std::vector{true, true});
}

TEST_CASE("SVC-13, item 2: a child that leaves the call out is no second call (CTRL-15, #2729)") {
    Wire wire;
    wire.saw.last = "end 1";
    named_run({}, [](hgraph::Wiring& wiring, datetime start, const channels::Opened& opened) {
        channels::receives("m::wire", Form::plain);
        const auto open = plan(wiring, start, {{0us, 1}});
        const auto hold = [&](const hgraph::WiringPortRef& given) {
            hglrt::services::holding(wiring, Port<TS<i64>>{wiring, given}, {"m::wire"});
        };
        hold(branch<Maybe<true>>(wiring, open, opened.wake, open));
        hold(branch<Maybe<false>>(wiring, open, opened.wake, open));
        see(wiring, "end", plan(wiring, start, {{5us, 1}}));
    });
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

TEST_CASE("SVC-13, item 2: a second call in one graph fails its construction") {
    Wire wire;
    const error failure = failure_of([&](hgraph::Wiring& wiring, datetime) {
        const hglrt::services::Composing composing;
        const auto opened =
            channels::serve<wire_hgl, TS<i64>, TS<i64>>(wiring, wire.adaptors, "m::wire", {}, {});
        channels::receives("m::wire", Form::plain);
        for (int call = 0; call < 2; ++call) {
            (void)Named<Form::plain, false>{}(wiring, str{"m::wire"}, opened.wake);
        }
    });
    CHECK(failure.message == "a graph has a second call of the channel m::wire");
}

TEST_CASE("SVC-16, items 2 and 4: `max_burst` is judged where no call is composed") {
    const auto told = [](std::optional<i64> pending, i64 most) {
        Wire wire;
        return failure_of([&](hgraph::Wiring& wiring, datetime) {
                   const hglrt::services::Composing composing;
                   (void)channels::serve<wire_hgl, TS<i64>, TS<i64>>(
                       wiring, wire.adaptors, "m::wire", {},
                       {.names = {"wire_client", "wire", ""}, .max_pending = pending});
                   channels::receives("m::wire", Form::burst, most);
               })
            .message;
    };
    CHECK(told(5, 6) == "`max_burst` is 6, above the `max_pending` of 5 that wire is bound with");
    CHECK(told({}, 0) == "`max_burst` is more than zero, and this is 0");
    // Item 4: a binding that writes no `max_pending` "gives this item nothing to
    // compare", and the default bound of CSVC-10 is no such writing.
    Wire wire;
    hgraph::Wiring wiring;
    const hglrt::services::Composing composing;
    (void)channels::serve<wire_hgl, TS<i64>, TS<i64>>(wiring, wire.adaptors, "m::wire", {},
                                                     {.names = {"wire_client", "wire", ""}});
    CHECK_NOTHROW(channels::receives("m::wire", Form::burst, channels::default_max_pending + 1));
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

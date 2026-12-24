// Unit tests of the connector of a native adaptor (connector.h, channels.h)
// alone: offers, settings, sends and resets between the marks of scripted
// cycles, with no graph, no clock and no sleep. The rows are those of core's
// services contract ("The bound and the forms", "A status", "The end of a
// run"). arrivals_tests.cpp has which deltas join and what they merge into, and
// connector_run_tests.cpp the nodes, in a run.
#include <hglrt/channels.h>
#include <hglrt/hglrt.h>

#include <doctest/doctest.h>

#include <chrono>
#include <functional>
#include <latch>
#include <memory>
#include <optional>
#include <stdexcept>
#include <string>
#include <thread>
#include <tuple>
#include <utility>
#include <vector>

namespace {

using hglrt::channel_status;
using hglrt::datetime;
using hglrt::error;
using hglrt::i64;
using hglrt::list;
using hglrt::make_error;
using hglrt::set;
using hglrt::str;
using hglrt::channels::Adaptors;
using hglrt::channels::Channel;
using hglrt::channels::Form;
using hglrt::channels::Settings;
using namespace std::chrono_literals;

using Log = std::vector<std::string>;

/// A provider as an author writes one, over D offered and S sent, whose calls
/// do what the test's script says and are logged.
template <class D, class S>
struct Scripted {
    using connector = hglrt::connector<D>;
    struct Script {
        str name = "adaptor";
        Log* log = nullptr;
        std::function<void(connector&)> start = [](connector&) {};
        std::function<void(connector&)> stop = [](connector&) {};
        std::function<void(connector&, const S&)> input = [](connector&, const S&) {};
        connector* out = nullptr;
        std::vector<S> given{};
    };
    struct options {
        Script* script;
    };

    static std::unique_ptr<Scripted> make(const options& given, connector& out) {
        given.script->out = &out;
        return std::make_unique<Scripted>(*given.script);
    }

    explicit Scripted(Script& script) : script_(script) {}

    void start() { said("start"), script_.start(*script_.out); }
    void stop() { said("stop"), script_.stop(*script_.out); }
    void on_input(const S& value) {
        script_.given.push_back(value);
        script_.input(*script_.out, value);
    }

  private:
    void said(const char* what) {
        if (script_.log != nullptr) {
            script_.log->push_back(script_.name + " " + what);
        }
    }
    Script& script_;
};

/// A run of one instance, whose cycles the test makes. Its call is live from
/// the start unless the test says otherwise. `Result` is the form of a result type
/// whose delta D is a type of its own.
template <class D = str, class S = i64, class Result = void>
struct Script {
    using Provider = Scripted<D, S>;

    Log log;
    typename Provider::Script script{};
    Adaptors adaptors;
    Channel<Provider, S, Result>* channel = nullptr;
    const Form form;
    datetime now{1h};
    int woken = 0;

    explicit Script(Settings settings = {}) : form(settings.form) {
        script.log = &log;
        settings.names = {"socket", "wire<i64>", "venue"};
        channel = &adaptors.bind<Provider, S, Result>({&script}, std::move(settings));
        channel->wakes([this] { ++woken; });
        channel->live(true, now);
    }

    /// The start phase and the first cycle, whose status it takes.
    void started() {
        adaptors.start(now);
        cycle([] {});
        woken = 0;
    }

    /// A cycle, in which `body` runs.
    template <class Body>
    void cycle(Body body) {
        now += 1us;
        adaptors.begin_cycle(now);
        body();
        adaptors.end_cycle();
    }

    hglrt::connector<D>& out() { return *script.out; }
    /// What the call takes, under `conflate` an arrival that one delta says.
    std::optional<D> take() {
        if (form != Form::conflate) {
            return channel->take();
        }
        std::vector<D> taken = channel->take_merged();
        CHECK(taken.size() <= 1);
        return taken.empty() ? std::nullopt : std::optional<D>{std::move(taken.front())};
    }
    void send(const S& value) { channel->template give<hgraph::TS<S>>(value, now); }

    /// What the cycle under way delivers of the status, as text.
    std::string status() const {
        const auto& delivered = channel->delivered();
        if (!delivered.has_value()) {
            return "none";
        }
        std::string text = hglrt::text_of(delivered->status);
        if (delivered->failure.has_value()) {
            text += " " + delivered->failure->code.value_or("-") + " " + delivered->failure->message;
        }
        return text;
    }

    /// The status of a cycle of its own.
    std::string next_status() {
        std::string text;
        cycle([&] { text = status(); });
        return text;
    }

    int starts() const { return count("adaptor start"); }
    int stops() const { return count("adaptor stop"); }

  private:
    int count(const std::string& line) const { return static_cast<int>(std::ranges::count(log, line)); }
};

/// The HGL error of the failure `call` lets out.
template <class Call>
error failure_of(Call call) {
    try {
        call();
    } catch (const std::exception& failure) {
        const auto carried = hglrt::carried_error(failure);
        REQUIRE(carried.has_value());
        return *carried;
    }
    FAIL("the call failed with nothing");
    return {};
}

const std::string flapping =
    "channel_status.failed channel.flapping the link's status changed more than 3 times before one change "
    "was delivered";

/// A value whose move is an event: an offer that waits moves its value once,
/// with the connector's lock held, as it begins to wait. What takes the lock
/// after that event so finds the offer waiting.
struct Noted {
    i64 value = 0;
    std::latch* moved = nullptr;

    Noted(i64 number, std::latch* event = nullptr) : value(number), moved(event) {}
    Noted(Noted&& other) noexcept : value(other.value), moved(std::exchange(other.moved, nullptr)) {
        if (moved != nullptr) {
            std::exchange(moved, nullptr)->count_down();
        }
    }
    Noted& operator=(Noted&&) = default;
};

/// An offer of `value` on a thread of its own, which waits for room as this
/// returns.
std::jthread waiting_offer(hglrt::connector<Noted>& out, i64 value) {
    auto moved = std::make_shared<std::latch>(1);
    std::jthread offer([&out, value, moved] { out.send_blocking(Noted{value, moved.get()}); });
    moved->wait();
    return offer;
}

/// `struct Both { a: Noted, b: Noted }`, whose delta is moved as an offer of it
/// begins to wait.
struct Both {
    Noted a;
    Noted b;
};
struct BothDelta {
    std::optional<Noted> a{};
    std::optional<Noted> b{};
};
using BothTS = hgraph::NominalTSB<Both, hgraph::Field<"a", hgraph::TS<Noted>>, hgraph::Field<"b", hgraph::TS<Noted>>>;

std::optional<i64> number(const std::optional<Noted>& taken) {
    return taken.has_value() ? std::optional{taken->value} : std::nullopt;
}

/// `a` and `b` of a delta, none for one it leaves.
using Numbers = std::pair<std::optional<i64>, std::optional<i64>>;
Numbers numbers(const std::optional<BothDelta>& taken) {
    REQUIRE(taken.has_value());
    return {number(taken->a), number(taken->b)};
}

using Book = hgraph::TSD<str, hgraph::TS<i64>>;
using BookDelta = hglrt::dict_delta<str, i64>;
using Books = Script<BookDelta, i64, Book>;

} // namespace

template <>
struct hglrt::delta_of<Both> {
    using type = BothDelta;
};
template <>
struct hglrt::fields<BothDelta> {
    static constexpr auto members = std::tuple{&BothDelta::a, &BothDelta::b};
};

TEST_SUITE("connector") {

// ---- The bound and the forms -------------------------------------------------

TEST_CASE("CSVC-2, CSVC-3: at the bound an offer is refused, and the call takes one arrival in a cycle") {
    Script<> run{{.max_pending = 2}};
    run.started();
    CHECK(run.out().try_send("a"));
    CHECK(run.out().try_send("b"));
    CHECK_FALSE(run.out().try_send("c"));
    run.cycle([&] {
        CHECK(run.take() == "a");
        CHECK(run.out().try_send("d"));
    });
    run.cycle([&] { CHECK(run.take() == "b"); });
    run.cycle([&] { CHECK(run.take() == "d"); });
    run.cycle([&] { CHECK_FALSE(run.take().has_value()); });
}

TEST_CASE("CSVC-2, item 4: room goes to the offer that has waited longest") {
    Script<Noted> run{{.max_pending = 2}};
    run.started();
    CHECK(run.out().try_send(Noted{1}));
    CHECK(run.out().try_send(Noted{2}));
    const auto third = waiting_offer(run.out(), 3);
    const auto fourth = waiting_offer(run.out(), 4);
    for (const i64 expected : {1, 2, 3, 4}) {
        run.cycle([&] { CHECK(number(run.take()) == expected); });
    }
    run.cycle([&] { CHECK_FALSE(run.take().has_value()); });
}

TEST_CASE("CSVC-2: an offer does not overtake one that waits") {
    Script<Noted> run{{.max_pending = 1}};
    run.started();
    CHECK(run.out().try_send(Noted{1}));
    const auto second = waiting_offer(run.out(), 2);
    run.cycle([&] {
        CHECK(number(run.take()) == 1);
        // The room that was freed is the second offer's already.
        CHECK_FALSE(run.out().try_send(Noted{3}));
    });
    run.cycle([&] { CHECK(number(run.take()) == 2); });
}

TEST_CASE("CSVC-10: the default bound is 10_000") {
    Script<> run;
    run.started();
    int accepted = 0;
    while (accepted < 20'000 && run.out().try_send("a")) {
        ++accepted;
    }
    CHECK(accepted == 10'000);
}

TEST_CASE("CSVC-3: burst takes all that was pending, or the earliest max_burst") {
    Script<> run{{.form = Form::burst}};
    run.started();
    for (const char* value : {"a", "b", "c"}) {
        CHECK(run.out().try_send(value));
    }
    run.cycle([&] {
        CHECK(run.out().try_send("d"));
        CHECK(run.channel->take_burst() == list<str>{"a", "b", "c"});
    });
    run.cycle([&] { CHECK(run.channel->take_burst() == list<str>{"d"}); });
    run.cycle([&] { CHECK(run.channel->take_burst().empty()); });

    Script<> two{{.form = Form::burst, .max_burst = 2}};
    two.started();
    for (const char* value : {"a", "b", "c"}) {
        CHECK(two.out().try_send(value));
    }
    two.cycle([&] { CHECK(two.channel->take_burst() == list<str>{"a", "b"}); });
    two.cycle([&] { CHECK(two.channel->take_burst() == list<str>{"c"}); });
}

TEST_CASE("CSVC-20, items 4 to 6: an accepted delta collapses into the last arrival that no cycle fixes") {
    const BookDelta a{{{"a", 1}}, {}};
    const BookDelta b{{{"b", 2}}, {}};
    const BookDelta again{{{"a", 3}}, {}};
    const BookDelta c{{{"c", 4}}, {}};
    SUBCASE("before a cycle begins") {
        Books run;
        run.started();
        for (const BookDelta& offer : {a, b, again}) {
            CHECK(run.out().try_send(offer));
        }
        run.cycle([&] { CHECK(run.take() == BookDelta{{{"a", 1}, {"b", 2}}, {}}); });
        run.cycle([&] { CHECK(run.take() == again); });
        run.cycle([&] { CHECK_FALSE(run.take().has_value()); });
    }
    SUBCASE("while a cycle is under way, and into what the cycle left once it has ended") {
        Books run;
        run.started();
        CHECK(run.out().try_send(a));
        run.cycle([&] {
            CHECK(run.out().try_send(b));
            CHECK(run.take() == a);
            CHECK(run.out().try_send(again));
        });
        CHECK(run.out().try_send(c));
        run.cycle([&] { CHECK(run.take() == BookDelta{{{"a", 3}, {"b", 2}, {"c", 4}}, {}}); });
        run.cycle([&] { CHECK_FALSE(run.take().has_value()); });
    }
    SUBCASE("CSVC-2, item 3: at the bound one that would collapse is refused") {
        Books run{{.max_pending = 2}};
        run.started();
        for (const BookDelta& offer : {a, b, again}) {
            CHECK(run.out().try_send(offer));
        }
        CHECK_FALSE(run.out().try_send(c));
        run.cycle([&] { CHECK(run.take() == BookDelta{{{"a", 1}, {"b", 2}}, {}}); });
        CHECK(run.out().try_send(c));
        run.cycle([&] { CHECK(run.take() == BookDelta{{{"a", 3}, {"c", 4}}, {}}); });
    }
    SUBCASE("a bound of one collapses nothing") {
        Books run{{.max_pending = 1}};
        run.started();
        for (const BookDelta& offer : {a, b, again}) {
            CHECK(run.out().try_send(offer));
            CHECK_FALSE(run.out().try_send(c));
            run.cycle([&] { CHECK(run.take() == offer); });
        }
    }
    SUBCASE("CSVC-3, item 7: burst has a member for each arrival, as it is held") {
        Books run{{.form = Form::burst, .max_burst = 2}};
        run.started();
        for (const BookDelta& offer : {a, b, again, a, c}) {
            CHECK(run.out().try_send(offer));
        }
        run.cycle([&] {
            CHECK(run.channel->take_burst() == list<BookDelta>{{{{"a", 1}, {"b", 2}}, {}}, again});
        });
        run.cycle([&] { CHECK(run.channel->take_burst() == list<BookDelta>{{{{"a", 1}, {"c", 4}}, {}}}); });
    }
}

TEST_CASE("CSVC-2, CSVC-20: an offer that waited collapses as it is let in") {
    using Run = Script<BothDelta, i64, BothTS>;
    // Each is made in place: its first move is the offer's, as it begins to wait.
    const auto a = [](i64 value, std::latch* moved = nullptr) {
        return BothDelta{.a{std::in_place, value, moved}, .b{}};
    };
    const auto b = [](i64 value, std::latch* moved = nullptr) {
        return BothDelta{.a{}, .b{std::in_place, value, moved}};
    };
    const auto waits = [](Run& run, auto make, i64 value) {
        auto moved = std::make_shared<std::latch>(1);
        std::jthread offer([&run, moved, make, value] { run.out().send_blocking(make(value, moved.get())); });
        moved->wait();
        return offer;
    };
    SUBCASE("into the last arrival, and takes no room") {
        Run run{{.max_pending = 2}};
        run.started();
        CHECK(run.out().try_send(a(1)));
        std::optional<std::jthread> offer;
        run.cycle([&] {
            CHECK(run.out().try_send(a(2)));
            offer.emplace(waits(run, b, 3));
            CHECK(numbers(run.take()) == Numbers{1, std::nullopt});
            CHECK(run.out().try_send(a(4)));
            CHECK_FALSE(run.out().try_send(a(5)));
        });
        run.cycle([&] { CHECK(numbers(run.take()) == Numbers{2, 3}); });
        run.cycle([&] { CHECK(numbers(run.take()) == Numbers{4, std::nullopt}); });
    }
    SUBCASE("not into one that the cycle under way may take") {
        Run run{{.max_pending = 2}};
        run.started();
        CHECK(run.out().try_send(a(1)));
        CHECK(run.out().try_send(a(2)));
        const auto offer = waits(run, b, 3);
        run.cycle([&] { CHECK(numbers(run.take()) == Numbers{1, std::nullopt}); });
        run.cycle([&] { CHECK(numbers(run.take()) == Numbers{2, std::nullopt}); });
        run.cycle([&] { CHECK(numbers(run.take()) == Numbers{std::nullopt, 3}); });
    }
    SUBCASE("into another that waited") {
        Run run{{.form = Form::burst, .max_pending = 2}};
        run.started();
        CHECK(run.out().try_send(a(1)));
        CHECK(run.out().try_send(a(2)));
        const auto first = waits(run, a, 3);
        const auto second = waits(run, b, 4);
        run.cycle([&] { CHECK(run.channel->take_burst().size() == 2); });
        run.cycle([&] {
            auto taken = run.channel->take_burst();
            REQUIRE(taken.size() == 1);
            CHECK(numbers(std::move(taken.front())) == Numbers{3, 4});
        });
    }
}

TEST_CASE("CSVC-11: under conflate deltas merge until the call takes them, conflict or none") {
    Books run{{.form = Form::conflate, .max_pending = 1}};
    run.started();
    CHECK(run.out().try_send({{{"a", 1}}, {}}));
    run.out().send_blocking({{{"b", 2}}, {}});
    CHECK(run.out().try_send({{{"a", 3}}, {}}));
    SUBCASE("the call takes them") {
        run.cycle([&] {
            CHECK(run.out().try_send({{{"c", 4}}, {}}));
            CHECK(run.out().try_send({{}, {"a"}}));
            CHECK(run.take() == BookDelta{{{"a", 3}, {"b", 2}}, {}});
            CHECK(run.out().try_send({{{"d", 5}}, {}}));
        });
        run.cycle([&] { CHECK(run.take() == BookDelta{{{"c", 4}, {"d", 5}}, {"a"}}); });
        run.cycle([&] { CHECK_FALSE(run.take().has_value()); });
    }
    SUBCASE("item 4: not live, it takes none, and what was held beside the candidate merges with it") {
        run.channel->live(false, run.now);
        run.woken = 0;
        run.cycle([&] { CHECK(run.out().try_send({{{"c", 4}}, {"b"}})); });
        CHECK(run.woken == 0);
        run.cycle([&] {
            run.channel->live(true, run.now);
            CHECK(run.take() == BookDelta{{{"a", 3}, {"c", 4}}, {"b"}});
        });
        CHECK(run.woken == 0);
    }
}

TEST_CASE("CSVC-11: under conflate the later replaces the one pending, and the bound refuses nothing") {
    Script<> run{{.form = Form::conflate, .max_pending = 1}};
    run.started();
    CHECK(run.out().try_send("a"));
    run.out().send_blocking("b");
    CHECK(run.out().try_send("c"));
    run.cycle([&] { CHECK(run.take() == "c"); });
    run.cycle([&] { CHECK_FALSE(run.take().has_value()); });
}

TEST_CASE("CSVC-11, items 1 to 4: an offer in a cycle is held beside the cycle's candidate") {
    Script<> run{{.form = Form::conflate, .max_pending = 1}};
    run.started();
    SUBCASE("the call takes the candidate, and the other makes the next cycle due") {
        CHECK(run.out().try_send("a"));
        run.woken = 0;
        run.cycle([&] {
            CHECK(run.out().try_send("b"));
            CHECK(run.out().try_send("c"));
            CHECK(run.take() == "a");
        });
        CHECK(run.woken == 1);
        run.cycle([&] { CHECK(run.take() == "c"); });
    }
    SUBCASE("the call is not live: they are one as the cycle ends, and no cycle is due") {
        run.channel->live(false, run.now);
        CHECK(run.out().try_send("a"));
        run.cycle([&] { CHECK(run.out().try_send("b")); });
        CHECK(run.woken == 0);
        run.cycle([&] {
            run.channel->live(true, run.now);
            CHECK(run.take() == "b");
        });
        run.cycle([&] { CHECK_FALSE(run.take().has_value()); });
    }
}

TEST_CASE("CSVC-1, CSVC-11, CSVC-42: what a `stop` offers other channels as a cycle begins joins the next one") {
    using Provider = Scripted<i64, i64>;
    std::vector<Provider::Script> scripts(3);
    std::vector<Channel<Provider>*> bound;
    Adaptors adaptors;
    datetime now{1h};
    for (Provider::Script& script : scripts) {
        bound.push_back(&adaptors.bind<Provider>({&script}, {.form = Form::conflate}));
        bound.back()->live(true, now);
    }
    // The middle one ends itself, and its `stop` calls the one bound before it
    // and the one after.
    scripts[1].stop = [&](auto&) {
        for (const std::size_t other : {0, 2}) {
            CHECK(scripts[other].out->try_send(2));
            scripts[other].out->set_status(channel_status::connected);
        }
    };
    adaptors.start(now);
    adaptors.begin_cycle(now);
    adaptors.end_cycle();
    for (const std::size_t other : {0, 2}) {
        CHECK(scripts[other].out->try_send(1));
    }
    scripts[1].out->end_failed(make_error("ended"));

    now += 1us;
    adaptors.begin_cycle(now);
    // Its `stop` has returned as the cycle that delivers its `failed` goes on.
    CHECK(bound[1]->delivered()->status == channel_status::failed);
    for (const std::size_t other : {0, 2}) {
        CAPTURE(other);
        CHECK(bound[other]->take_merged() == std::vector<i64>{1});
        CHECK_FALSE(bound[other]->delivered().has_value());
    }
    adaptors.end_cycle();

    now += 1us;
    adaptors.begin_cycle(now);
    for (const std::size_t other : {0, 2}) {
        CAPTURE(other);
        CHECK(bound[other]->take_merged() == std::vector<i64>{2});
        REQUIRE(bound[other]->delivered().has_value());
        CHECK(bound[other]->delivered()->status == channel_status::connected);
    }
    adaptors.end_cycle();
}

TEST_CASE("CSVC-3, item 3: equal arrivals are each taken") {
    Script<i64> run;
    run.started();
    CHECK(run.out().try_send(7));
    CHECK(run.out().try_send(7));
    run.cycle([&] { CHECK(run.take() == 7); });
    run.cycle([&] { CHECK(run.take() == 7); });
}

// ---- The wake, and a call that is not live -------------------------------------

TEST_CASE("SVC-19, CSVC-1: what comes after a cycle's mark joins the next one, which it makes due") {
    Script<> run;
    run.started();
    run.cycle([&] {
        CHECK(run.out().try_send("m"));
        run.out().set_status(channel_status::connected);
        CHECK_FALSE(run.take().has_value());
        CHECK(run.status() == "none");
        // A send now would be spent on this cycle.
        CHECK(run.woken == 0);
    });
    CHECK(run.woken == 1);
    run.cycle([&] {
        CHECK(run.take() == "m");
        CHECK(run.status() == "channel_status.connected");
    });
    CHECK(run.woken == 1);
}

TEST_CASE("CSVC-1: what a cycle leaves pending makes the next one due") {
    Script<> run;
    run.started();
    CHECK(run.out().try_send("a"));
    CHECK(run.out().try_send("b"));
    CHECK(run.woken == 2);
    run.cycle([&] { CHECK(run.take() == "a"); });
    CHECK(run.woken == 3);
    run.cycle([&] { CHECK(run.take() == "b"); });
    CHECK(run.woken == 3);
}

TEST_CASE("CSVC-22: nothing wakes the run before its first cycle, which takes what start offered") {
    Script<> run;
    run.script.start = [](auto& out) {
        CHECK(out.try_send("m"));
        out.set_status(channel_status::connecting);
        out.set_status(channel_status::connected);
        CHECK(out.try_send("n"));
    };
    run.adaptors.start(run.now);
    CHECK(run.out().try_send("o"));
    CHECK(run.woken == 0);
    run.cycle([&] {
        CHECK(run.status() == "channel_status.not_connected");
        CHECK(run.take() == "m");
    });
    CHECK(run.woken == 1);
    CHECK(run.next_status() == "channel_status.connecting");
    CHECK(run.next_status() == "channel_status.connected");
    CHECK(run.next_status() == "none");
}

TEST_CASE("CSVC-19: a call that is not live gathers arrivals up to the bound and makes no cycle due") {
    Script<> run{{.max_pending = 2}};
    run.channel->live(false, run.now);
    run.started();
    CHECK(run.out().try_send("a"));
    CHECK(run.out().try_send("b"));
    CHECK_FALSE(run.out().try_send("c"));
    CHECK(run.woken == 0);
    run.cycle([] {});
    CHECK(run.woken == 0);
    // The cycle its branch is selected in, with a wake that never ticked.
    run.cycle([&] {
        run.channel->live(true, run.now);
        CHECK(run.take() == "a");
    });
    CHECK(run.woken == 1);
    run.cycle([&] { CHECK(run.take() == "b"); });
    CHECK(run.woken == 1);
}

TEST_CASE("CSVC-19, CSVC-20: a call sends in the cycle its child starts, and nothing while it is not live") {
    Script<> run;
    run.started();
    CHECK(run.channel->sends(true, run.now));
    CHECK_FALSE(run.channel->sends(false, run.now));
    run.channel->live(false, run.now);
    CHECK_FALSE(run.channel->sends(true, run.now));
    run.cycle([&] {
        run.channel->live(true, run.now);
        CHECK(run.channel->sends(false, run.now));
    });
    run.cycle([&] { CHECK_FALSE(run.channel->sends(false, run.now)); });
}

TEST_CASE("CSVC-39: an instance that no call names accepts and drops its offers") {
    Script<> run{{.form = Form::uncalled, .max_pending = 1, .max_status_pending = 1}};
    run.channel->live(false, run.now);
    run.script.start = [](auto& out) {
        CHECK(out.try_send("a"));
        CHECK(out.try_send("b"));
        out.set_status(channel_status::connecting);
        CHECK(out.try_send("c"));
        out.set_status(channel_status::connected);
        CHECK_FALSE(out.try_send("d"));
    };
    run.started();
    CHECK(run.next_status().starts_with("channel_status.failed channel.flapping"));
    CHECK(run.next_status() == "none");
}

// ---- The status ------------------------------------------------------------------

TEST_CASE("CSVC-13: settings are delivered in order, one in a cycle, equal ones included") {
    Script<> run;
    run.started();
    run.out().set_status(channel_status::connecting);
    run.out().set_status(channel_status::connecting);
    run.out().set_failed(make_error("refused", "net.refused"));
    run.out().set_status(channel_status::connected);
    CHECK(run.next_status() == "channel_status.connecting");
    CHECK(run.next_status() == "channel_status.connecting");
    CHECK(run.next_status() == "channel_status.failed net.refused refused");
    CHECK(run.next_status() == "channel_status.connected");
    CHECK(run.next_status() == "none");
    CHECK(run.starts() == 1);
    CHECK(run.stops() == 0);
}

TEST_CASE("CSVC-4: a `failed` with no error is no setting") {
    Script<> run;
    run.started();
    CHECK_THROWS_AS(run.out().set_status(channel_status::failed), std::invalid_argument);
    CHECK(run.next_status() == "none");
}

/// The table of CSVC-34, CSVC-40 and CSVC-42: `max_status_pending: 3`, and in one
/// cycle the link sets `failed`, `connecting`, `failed`, and then `last` ends it.
struct Flapping : Script<> {
    std::function<void()> last = [this] { out().set_status(channel_status::connecting); };

    Flapping() : Script<>{{.max_status_pending = 3}} { started(); }

    void three() {
        out().set_failed(make_error("e1"));
        out().set_status(channel_status::connecting);
        out().set_failed(make_error("e2"));
    }
    void flap() {
        cycle([&] { three(), last(); });
    }
};

TEST_CASE_FIXTURE(Flapping, "CSVC-34: a setting that finds the queue full ends the adaptor") {
    CHECK(out().try_send("before"));
    flap();
    CHECK(woken == 2);
    CHECK_FALSE(out().try_send("after"));
    out().set_status(channel_status::connected);
    out().end_failed(make_error("late"));
    send(1);
    CHECK(script.given.empty());
    // The `stop` is the next mark's, and the arrival accepted before stays.
    CHECK(stops() == 0);
    cycle([&] {
        CHECK(stops() == 1);
        CHECK(status() == flapping);
        CHECK(take() == "before");
    });
    CHECK(next_status() == "none");
    adaptors.stop(now);
    adaptors.stopped();
    CHECK(stops() == 1);
    CHECK(starts() == 1);
}

TEST_CASE_FIXTURE(Flapping, "CSVC-34: a setting whose cycle has begun waits no longer") {
    out().set_status(channel_status::connected);
    cycle([&] {
        three();
        CHECK(status() == "channel_status.connected");
    });
    CHECK(next_status() == "channel_status.failed - e1");
}

TEST_CASE_FIXTURE(Flapping, "CSVC-40, item 7: a terminal `failed` of the adaptor's own waits behind none") {
    SUBCASE("three wait") {
        last = [this] { out().end_failed(make_error("ended", "e9")); };
        flap();
    }
    SUBCASE("one waits") {
        cycle([&] {
            out().set_status(channel_status::connecting);
            out().end_failed(make_error("ended", "e9"));
        });
    }
    SUBCASE("between two cycles") {
        out().end_failed(make_error("ended", "e9"));
        CHECK(woken == 1);
    }
    CHECK(next_status() == "channel_status.failed e9 ended");
    CHECK(next_status() == "none");
    CHECK(stops() == 1);
}

TEST_CASE_FIXTURE(Flapping, "CSVC-42, item 2: `stop` follows the input entry that a terminal `failed` is made in") {
    const auto ends = [&](auto& connector) {
        connector.end_failed(make_error("ended"));
        CHECK(stops() == 0);
    };
    SUBCASE("made in it") {
        script.input = [&](auto& connector, i64) { ends(connector); };
    }
    SUBCASE("made by another thread while it runs") {
        script.input = [&](auto& connector, i64) { std::jthread([&] { ends(connector); }).join(); };
    }
    cycle([&] {
        send(1);
        CHECK(stops() == 1);
    });
    CHECK(next_status() == "channel_status.failed - ended");
    CHECK(stops() == 1);
}

TEST_CASE("CSVC-42, item 2: a terminal `failed` made in `start`") {
    Script<> run;
    run.script.start = [](auto& out) { out.end_failed(make_error("ended")); };
    SUBCASE("its `stop` is called in the start phase, once `start` has returned") {
        run.adaptors.start(run.now);
        CHECK(run.log == Log{"adaptor start", "adaptor stop"});
        CHECK(run.next_status() == "channel_status.not_connected");
        CHECK(run.next_status() == "channel_status.failed - ended");
    }
    SUBCASE("a failure of that `stop` is the start phase's") {
        run.script.stop = [](auto&) { throw std::runtime_error("no stop"); };
        const error failure = failure_of([&] { run.adaptors.start(run.now); });
        CHECK(failure.message == "no stop");
        CHECK(failure.context->phase == "start");
    }
    SUBCASE("a `start` that fails has no `stop`") {
        run.script.start = [](auto& out) {
            out.end_failed(make_error("ended"));
            throw std::runtime_error("no start");
        };
        CHECK(failure_of([&] { run.adaptors.start(run.now); }).message == "no start");
        run.adaptors.stop(run.now);
        CHECK(run.log == Log{"adaptor start"});
    }
}

// ---- The reset -------------------------------------------------------------------

TEST_CASE_FIXTURE(Flapping, "CSVC-42, item 3: a reset starts the adaptor once its terminal `failed` is delivered") {
    SUBCASE("in the cycle the `failed` is made: nothing, and it is not kept") {
        cycle([&] {
            three(), last();
            channel->reset(now);
        });
        CHECK(starts() == 1);
        CHECK(next_status() == flapping);
        CHECK(starts() == 1);
    }
    SUBCASE("in the cycle that delivers it") {
        flap();
        cycle([&] {
            CHECK(status() == flapping);
            channel->reset(now);
            CHECK(log == Log{"adaptor start", "adaptor stop", "adaptor start"});
            // The limit counts the settings of the new start alone.
            three();
        });
        CHECK(next_status() == "channel_status.failed - e1");
    }
    SUBCASE("in a later one, where a fourth setting ends it again") {
        flap();
        cycle([] {});
        script.start = [&](auto&) { three(), last(); };
        cycle([&] {
            channel->reset(now);
            CHECK(starts() == 2);
            CHECK(stops() == 2);
        });
        CHECK(next_status() == flapping);
    }
    SUBCASE("of an adaptor that is not stopped: nothing, and a send in its cycle is given") {
        cycle([&] {
            channel->reset(now);
            send(5);
        });
        CHECK(starts() == 1);
        CHECK(script.given == std::vector<i64>{5});
    }
}

TEST_CASE("CSVC-42, item 3: a reset in the first cycle finds the terminal `failed` of `start` waiting") {
    Script<> run;
    run.script.start = [](auto& out) { out.end_failed(make_error("ended")); };
    run.adaptors.start(run.now);
    run.cycle([&] { run.channel->reset(run.now); });
    CHECK(run.starts() == 1);
    CHECK(run.next_status() == "channel_status.failed - ended");
}

TEST_CASE_FIXTURE(Flapping, "CSVC-42, item 3: a `start` that fails after a reset fails the evaluation") {
    flap();
    script.start = [](auto&) { throw std::runtime_error("no socket"); };
    cycle([&] {
        const error failure = failure_of([&] { channel->reset(now); });
        CHECK(failure.message == "no socket");
        CHECK(failure.context->phase == "evaluate");
        CHECK(failure.context->node == "socket serving wire<i64> at \"venue\"");
    });
    CHECK_FALSE(out().try_send("a"));
    adaptors.stop(now);
    CHECK(stops() == 1);
}

TEST_CASE("CSVC-33, CSVC-42: what is sent about a stop and a reset") {
    using Members = set<str>;
    Script<str, Members> run;
    const auto send = [&](const Members& value) {
        run.channel->give<hgraph::TSS<str>>(value, run.now);
    };
    const Members one{"AAPL"};
    const Members two{"AAPL", "MSFT"};
    run.started();
    run.cycle([&] { send(one); });
    // Publishing the members it holds is no tick.
    run.cycle([&] { send(one); });
    CHECK(run.script.given == std::vector<Members>{one});
    run.out().end_failed(make_error("ended"));
    run.cycle([&] { send(two); });
    // The cycle of the reset, whichever of the two nodes comes first.
    run.cycle([&] {
        send(two);
        run.channel->reset(run.now);
        send(two);
    });
    CHECK(run.script.given == std::vector<Members>{one});
    CHECK(run.starts() == 2);
    // The connection held no value after the `failed`: equal to the last given, it is a tick.
    run.cycle([&] { send(one); });
    CHECK(run.script.given == std::vector<Members>{one, one});
}

TEST_CASE("CSVC-33: a scalar and an atomic are given each time, a list where a position of it is") {
    using Lists = Script<str, list<i64>>;
    Lists lists;
    lists.started();
    Lists atomics;
    atomics.started();
    const std::vector<list<i64>> sent{{}, {}, {5}, {5}, {}, {}};
    for (const list<i64>& value : sent) {
        lists.cycle([&] {
            lists.channel->give<hgraph::TSL<hgraph::TS<i64>, hgraph::unbounded_tsl_size>>(value, lists.now);
        });
        atomics.cycle([&] { atomics.send(value); });
    }
    CHECK(lists.script.given == std::vector<list<i64>>{{}, {5}, {5}, {}});
    CHECK(atomics.script.given == sent);
}

TEST_CASE("CSVC-33: a struct or a tuple is given where a part of it ticks") {
    using Lists = hgraph::TSL<hgraph::TS<i64>, hgraph::unbounded_tsl_size>;
    using Schema = hgraph::UnNamedTSB<hgraph::Field<"_0", Lists>, hgraph::Field<"_1", hgraph::TSS<str>>>;
    using Pair = std::tuple<list<i64>, set<str>>;
    using hglrt::channels::detail::unchanged;
    const Pair empty{{}, {"a"}};
    CHECK(unchanged<Schema>::by(empty, empty));
    CHECK_FALSE(unchanged<Schema>::by(empty, Pair{{}, {"b"}}));
    CHECK_FALSE(unchanged<Schema>::by(Pair{{1}, {"a"}}, Pair{{1}, {"a"}}));
}

// ---- The life of an adaptor --------------------------------------------------------

TEST_CASE("CSVC-18: adaptors start in the order bound and stop in its reverse, whatever fails") {
    using Provider = Scripted<str, i64>;
    Log log;
    std::vector<Provider::Script> scripts(3);
    Adaptors adaptors;
    for (std::size_t index = 0; index < scripts.size(); ++index) {
        scripts[index].name = std::string(1, static_cast<char>('a' + index));
        scripts[index].log = &log;
        adaptors.bind<Provider>({&scripts[index]}, {.names = {scripts[index].name, "wire"}});
    }
    const datetime now{1h};
    const auto fails = [](const char* what) {
        return [what](auto&) { throw std::runtime_error(what); };
    };
    SUBCASE("a run with no cycle") {
        adaptors.start(now);
        adaptors.stop(now);
        adaptors.stopped();
        CHECK(log == Log{"a start", "b start", "c start", "c stop", "b stop", "a stop"});
        // At most one `stop` for a `start` (CSVC-9).
        adaptors.stop(now);
        CHECK(log.size() == 6);
    }
    SUBCASE("CSVC-9, item 4: a `start` that fails reaches no later one") {
        scripts[1].start = fails("no b");
        scripts[0].stop = fails("no stop of a");
        const error failure = failure_of([&] { adaptors.start(now); });
        CHECK(failure.message == "no b");
        CHECK(failure.context->node == "b serving wire");
        CHECK(failure.context->phase == "start");
        CHECK(failure.context->evaluation_time == now);
        CHECK(log == Log{"a start", "b start", "a stop"});
    }
    SUBCASE("CSVC-30: every adaptor is stopped, and the first failure is let out") {
        scripts[2].stop = fails("no stop of c");
        scripts[0].stop = fails("no stop of a");
        adaptors.start(now);
        adaptors.stop(now);
        CHECK(log.size() == 6);
        const error failure = failure_of([&] { adaptors.stopped(); });
        CHECK(failure.message == "no stop of c");
        CHECK(failure.context->phase == "stop");
    }
}

TEST_CASE("CSVC-30: a failure of the input entry keeps its code and names the adaptor") {
    Script<> run;
    run.started();
    run.script.input = [](auto&, i64) { hglrt::fail("wire.refused", "the value is refused"); };
    const error failure = failure_of([&] { run.cycle([&] { run.send(1); }); });
    CHECK(failure.code == "wire.refused");
    CHECK(failure.context->node == "socket serving wire<i64> at \"venue\"");
    CHECK(failure.context->phase == "evaluate");
}

TEST_CASE("CSVC-31: a closed instance takes nothing") {
    Script<> run;
    run.script.stop = [](auto& out) {
        CHECK_FALSE(out.try_send("a"));
        // It waits for nothing, and so may be called here.
        out.send_blocking("a");
        out.set_status(channel_status::connected);
    };
    run.started();
    run.adaptors.stop(run.now);
    run.adaptors.stopped();
    CHECK(run.stops() == 1);
    run.cycle([&] {
        CHECK_FALSE(run.take().has_value());
        CHECK(run.status() == "none");
    });
}

TEST_CASE("CSVC-31, item 2: an offer that waits returns as the instance closes, and is no arrival") {
    Script<Noted> run{{.max_pending = 1}};
    std::optional<std::jthread> offer;
    const auto fill = [&](auto& out) {
        CHECK(out.try_send(Noted{1}));
        offer.emplace(waiting_offer(out, 2));
    };
    // Each join returns: the offer was let go.
    SUBCASE("by the run's stop") {
        run.started();
        fill(run.out());
        run.adaptors.stop(run.now);
        offer->join();
    }
    SUBCASE("by a terminal `failed`, which leaves the arrivals before it") {
        run.started();
        fill(run.out());
        run.out().end_failed(make_error("ended"));
        offer->join();
        run.cycle([&] { CHECK(number(run.take()) == 1); });
        run.cycle([&] { CHECK_FALSE(run.take().has_value()); });
    }
    SUBCASE("by a `start` that fails") {
        run.script.start = [&](auto& out) {
            fill(out);
            throw std::runtime_error("no start");
        };
        CHECK(failure_of([&] { run.adaptors.start(run.now); }).message == "no start");
        offer->join();
        CHECK_FALSE(run.out().try_send(Noted{3}));
        CHECK(run.stops() == 0);
    }
}

TEST_CASE("CSVC-9, item 3: an offer that waits is not made where the run calls the adaptor") {
    Script<> run;
    run.script.start = [](auto& out) { CHECK_THROWS_AS(out.send_blocking("a"), std::logic_error); };
    run.script.input = [](auto& out, i64) {
        CHECK_THROWS_AS(out.send_blocking("a"), std::logic_error);
        // Any other thread may, while it is called.
        std::jthread([&] { out.send_blocking("b"); }).join();
    };
    run.started();
    run.cycle([&] { run.send(1); });
    run.cycle([&] { CHECK(run.take() == "b"); });
}

TEST_CASE("CSVC-2: offers of several threads each arrive once, in each thread's order") {
    constexpr i64 each = 500;
    Script<i64> run{{.max_pending = 3}};
    run.started();
    std::vector<std::jthread> threads;
    for (i64 thread = 0; thread < 4; ++thread) {
        threads.emplace_back([&, thread] {
            for (i64 index = 0; index < each; ++index) {
                run.out().send_blocking(thread * each + index);
            }
        });
    }
    std::vector<i64> next{0, 0, 0, 0};
    for (i64 taken = 0; taken < 4 * each;) {
        run.cycle([&] {
            if (const auto value = run.take(); value.has_value()) {
                CHECK(*value % each == next[static_cast<std::size_t>(*value / each)]++);
                ++taken;
            }
        });
    }
}

} // TEST_SUITE

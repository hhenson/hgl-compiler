// Unit tests of the tokens that come with offers (connector.h, `token`; core's
// CSVC-9, item 9): when the connector lets each go, on the connector alone,
// between the marks of scripted cycles, with no graph, no clock and no sleep.
// connector_tests.cpp has the offers themselves, and connector_run_tests.cpp a
// run that fails.
//
// Those with threads are for the thread sanitizer too. No test waits for time:
// an event says that an offer waits, as its delta is moved with the lock held.
#include <hglrt/channels.h>
#include <hglrt/hglrt.h>

#include <doctest/doctest.h>

#include <algorithm>
#include <atomic>
#include <chrono>
#include <functional>
#include <latch>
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
using hglrt::i64;
using hglrt::make_error;
using hglrt::str;
using hglrt::token;
using hglrt::channels::Adaptors;
using hglrt::channels::Channel;
using hglrt::channels::Form;
using hglrt::channels::Settings;
using namespace std::chrono_literals;

/// A number whose first move counts `moved` down. An offer that waits moves its
/// delta with the connector's lock held, as it begins to wait.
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

/// A number that may be moved `moves` times: the move after those throws. The
/// first counts `moved` down, as that of `Noted` does.
struct Failing {
    i64 value = 0;
    int* moves = nullptr;
    std::latch* moved = nullptr;

    Failing(i64 number, int* left, std::latch* event = nullptr) : value(number), moves(left), moved(event) {}
    Failing(Failing&& other)
        : value(other.value), moves(other.moves), moved(std::exchange(other.moved, nullptr)) {
        if ((*moves)-- == 0) {
            throw std::runtime_error("no move");
        }
        if (moved != nullptr) {
            std::exchange(moved, nullptr)->count_down();
        }
    }
};

/// A provider over D offered, whose calls do what the test says.
template <class D>
struct Offering {
    using connector = hglrt::connector<D>;
    struct Script {
        std::function<void(connector&)> start = [](connector&) {};
        std::function<void(connector&)> stop = [](connector&) {};
        /// As the provider's object is destroyed.
        std::function<void()> end = [] {};
        connector* out = nullptr;
        int woken = 0;
    };
    struct options {
        Script* script;
    };

    static std::unique_ptr<Offering> make(const options& given, connector& out) {
        given.script->out = &out;
        return std::make_unique<Offering>(*given.script);
    }

    explicit Offering(Script& given) : script(given) {}
    ~Offering() { script.end(); }
    void start() { script.start(*script.out); }
    void stop() { script.stop(*script.out); }

    Script& script;
};

/// A run of `count` channels of D, each called and live, whose cycles the test
/// makes. `Schema` is the form of a result type whose delta is D.
template <class D = i64, class Schema = void>
struct Run {
    using Provider = Offering<D>;

    std::vector<typename Provider::Script> scripts;
    std::vector<Channel<Provider, void, Schema>*> channels;
    datetime now{1h};
    std::optional<Adaptors> adaptors{std::in_place};

    explicit Run(const Settings& settings = {}, std::size_t count = 1) : scripts(count) {
        for (auto& script : scripts) {
            channels.push_back(&adaptors->bind<Provider, void, Schema>({&script}, settings));
            channels.back()->wakes([&script] { ++script.woken; });
            channels.back()->live(true, now);
        }
    }

    void started() {
        adaptors->start(now);
        cycle([] {});
    }
    void begin() { adaptors->begin_cycle(now += 1us); }
    template <class Body>
    void cycle(Body body) {
        begin();
        body();
        adaptors->end_cycle();
    }
    void stop() { adaptors->stop(now); }

    hglrt::connector<D>& out(std::size_t index = 0) { return *scripts[index].out; }
    std::optional<D> take(std::size_t index = 0) { return channels[index]->take(); }
};

/// The tokens of a test: how many have ended, and in which order.
struct Tokens {
    std::vector<int> ended;

    /// A token whose end is noted as `number`, and then runs `then`.
    token make(int number, std::function<void()> then = [] {}) {
        struct Noting {
            Tokens& all;
            int number;
            std::function<void()> then;
            Noting(Tokens& tokens, int of, std::function<void()> next)
                : all(tokens), number(of), then(std::move(next)) {}
            Noting(const Noting&) = delete;
            Noting& operator=(const Noting&) = delete;
            ~Noting() { all.ended.push_back(number), then(); }
        };
        return std::make_shared<Noting>(*this, number, std::move(then));
    }
};

using Ended = std::vector<int>;
using Book = hgraph::TSD<str, hgraph::TS<i64>>;
using BookDelta = hglrt::dict_delta<str, i64>;

/// An offer of 2 with `with` that waits as this returns, on a thread of its own.
/// `returned` runs there as the call has returned.
std::jthread waiting_offer(hglrt::connector<Noted>& out, token with, std::function<void()> returned = [] {}) {
    auto moved = std::make_shared<std::latch>(1);
    std::jthread offer([&out, moved, with = std::move(with), returned = std::move(returned)]() mutable {
        out.send_blocking(Noted{2, moved.get()}, std::move(with));
        returned();
    });
    moved->wait();
    return offer;
}

} // namespace

TEST_SUITE("connector_token") {

// ---- An arrival that a cycle takes -----------------------------------------------

TEST_CASE("CSVC-9, item 9: a token is held until the cycle that took its arrival has ended") {
    Tokens tokens;
    Run<> run;
    run.started();
    CHECK(run.out().try_send(1, tokens.make(1)));
    CHECK(run.out().try_send(2));
    CHECK(run.out().try_send(3, tokens.make(3)));
    run.cycle([&] {
        CHECK(run.take() == 1);
        CHECK(tokens.ended.empty());
    });
    CHECK(tokens.ended == Ended{1});
    // That of the offer with none leaves the next one's.
    run.cycle([&] { CHECK(run.take() == 2); });
    CHECK(tokens.ended == Ended{1});
    // A cycle that takes nothing lets nothing go.
    run.cycle([] {});
    CHECK(tokens.ended == Ended{1});
    run.cycle([&] { CHECK(run.take() == 3); });
    CHECK(tokens.ended == Ended{1, 3});
}

TEST_CASE("CSVC-9, item 9: under burst the tokens of what was taken go, and no other") {
    Tokens tokens;
    Run<> run{{.form = Form::burst, .max_burst = 2}};
    run.started();
    for (const int number : {1, 2, 3}) {
        CHECK(run.out().try_send(number, tokens.make(number)));
    }
    run.cycle([&] {
        CHECK(run.channels[0]->take_burst() == hglrt::list<i64>{1, 2});
        CHECK(tokens.ended.empty());
    });
    CHECK(tokens.ended == Ended{1, 2});
    run.cycle([&] { CHECK(run.channels[0]->take_burst() == hglrt::list<i64>{3}); });
    CHECK(tokens.ended == Ended{1, 2, 3});
}

TEST_CASE("CSVC-9, item 9; CSVC-20, item 5: an arrival of several offers holds the token of each") {
    Tokens tokens;
    Run<BookDelta, Book> run;
    run.started();
    CHECK(run.out().try_send({{{"a", 1}}, {}}, tokens.make(1)));
    CHECK(run.out().try_send({{{"b", 2}}, {}}));
    CHECK(run.out().try_send({{{"c", 3}}, {}}, tokens.make(2)));
    // It names a key again, and so is an arrival of its own.
    CHECK(run.out().try_send({{{"a", 4}}, {}}, tokens.make(3)));
    run.cycle([&] {
        CHECK(run.take() == BookDelta{{{"a", 1}, {"b", 2}, {"c", 3}}, {}});
        CHECK(tokens.ended.empty());
    });
    CHECK(tokens.ended == Ended{1, 2});
    run.cycle([&] { CHECK(run.take() == BookDelta{{{"a", 4}}, {}}); });
    CHECK(tokens.ended == Ended{1, 2, 3});
}

TEST_CASE("CSVC-9, item 9: a token that points at nothing, and one of which the provider keeps a copy") {
    Tokens tokens;
    Run<> run;
    run.started();
    // `token(nullptr, end)` compares equal to none, and yet its end runs code.
    CHECK(run.out().try_send(1, token(nullptr, [&](std::nullptr_t) { tokens.ended.push_back(1); })));
    token kept = tokens.make(2);
    CHECK(run.out().try_send(2, kept));
    run.cycle([&] {
        CHECK(run.take() == 1);
        CHECK(tokens.ended.empty());
    });
    CHECK(tokens.ended == Ended{1});
    run.cycle([&] { CHECK(run.take() == 2); });
    CHECK(kept.use_count() == 1);
    kept.reset();
    CHECK(tokens.ended == Ended{1, 2});
}

// ---- An offer that is no arrival -------------------------------------------------

TEST_CASE("CSVC-9, item 9: the token of an offer that is no arrival has gone as the call returns") {
    Tokens tokens;
    // The token's end offers, which would hang if the lock were held.
    hglrt::connector<i64>* out = nullptr;
    const auto with = [&](int number) { return tokens.make(number, [&] { (void)out->try_send(9); }); };
    SUBCASE("refused at the bound") {
        Run<> run{{.max_pending = 1}};
        run.started();
        out = &run.out();
        CHECK(out->try_send(1));
        // In one statement, as a parameter may live to its end.
        CHECK((!out->try_send(2, with(1)) && tokens.ended == Ended{1}));
        run.cycle([&] { CHECK(run.take() == 1); });
        run.cycle([&] { CHECK_FALSE(run.take().has_value()); });
    }
    SUBCASE("made to a closed instance") {
        Run<> run;
        run.started();
        out = &run.out();
        run.stop();
        CHECK((!out->try_send(1, with(1)) && tokens.ended == Ended{1}));
        out->send_blocking(1, with(2));
        CHECK(tokens.ended == Ended{1, 2});
    }
    SUBCASE("made to an instance that no call names (CSVC-39)") {
        Run<> run{{.form = Form::uncalled}};
        run.started();
        out = &run.out();
        CHECK((out->try_send(1, with(1)) && tokens.ended == Ended{1}));
        out->send_blocking(1, with(2));
        CHECK(tokens.ended == Ended{1, 2});
    }
    SUBCASE("one that may not wait, or that has no value of the program's type") {
        // Before the adaptors, as the provider's object uses it to its end.
        Offering<i64>::Script script;
        Adaptors adaptors;
        const auto crossing = [](const i64& value) {
            return value < 0 ? throw std::invalid_argument("no such value") : std::to_string(value);
        };
        auto& channel = adaptors.bind<Offering<i64>, void, void, str>({&script}, {}, crossing);
        script.start = [&](auto& given) {
            out = &given;
            CHECK_THROWS_AS(given.send_blocking(1, with(1)), std::logic_error);
            CHECK(tokens.ended == Ended{1});
            CHECK_THROWS_AS((void)given.try_send(-1, with(2)), std::invalid_argument);
            CHECK(tokens.ended == Ended{1, 2});
        };
        adaptors.start(datetime{1h});
        adaptors.begin_cycle(datetime{1h});
        CHECK(channel.take() == "9");
        adaptors.end_cycle();
        adaptors.stop(datetime{1h});
        CHECK((!out->try_send(1, with(3)) && tokens.ended == Ended{1, 2, 3}));
        out->send_blocking(1, with(4));
        CHECK(tokens.ended == Ended{1, 2, 3, 4});
    }
}

TEST_CASE("CSVC-9, item 9: an offer that throws lets its token go with no lock held") {
    Tokens tokens;
    int moves = 0;
    // `try_send` moves its delta before it has the lock, and once more with it.
    for (const Form form : {Form::plain, Form::burst, Form::conflate}) {
        CAPTURE(static_cast<int>(form));
        tokens.ended.clear();
        Run<Failing> run{{.form = form, .max_pending = 1}};
        run.started();
        auto& out = run.out();
        // It would hang if the lock were held.
        const auto sets = [&] { out.set_status(channel_status::connected); };
        moves = 0;
        CHECK_THROWS_AS(out.send_blocking(Failing{1, &moves}, tokens.make(1, sets)), std::runtime_error);
        CHECK(tokens.ended == Ended{1});
        moves = 1;
        CHECK_THROWS_AS((void)out.try_send(Failing{2, &moves}, tokens.make(2, sets)), std::runtime_error);
        CHECK(tokens.ended == Ended{1, 2});
        // Neither is an arrival, and the token of the next is its own.
        moves = 1'000;
        CHECK(out.try_send(Failing{3, &moves}, tokens.make(3, sets)));
        CHECK(tokens.ended == Ended{1, 2});
        if (form != Form::conflate) {
            // There is no room, so it throws as it begins to wait.
            moves = 0;
            CHECK_THROWS_AS(out.send_blocking(Failing{4, &moves}, tokens.make(4, sets)), std::runtime_error);
            CHECK(tokens.ended == Ended{1, 2, 4});
            tokens.ended.pop_back();
            moves = 1'000;
        }
        run.cycle([&] {
            if (form == Form::plain) {
                CHECK(run.take()->value == 3);
            } else if (form == Form::burst) {
                CHECK(run.channels[0]->take_burst().size() == 1);
            } else {
                CHECK(run.channels[0]->take_merged().size() == 1);
            }
        });
        CHECK(tokens.ended == Ended{1, 2, 3});
    }
}

// ---- An offer that waits ---------------------------------------------------------

TEST_CASE("CSVC-2; CSVC-9, item 9: an offer that waits keeps its token, and gives it to the arrival it becomes") {
    Tokens tokens;
    Run<Noted> run{{.max_pending = 1}};
    run.started();
    CHECK(run.out().try_send(Noted{1}, tokens.make(1)));
    auto offer = waiting_offer(run.out(), tokens.make(2));
    run.cycle([&] {
        CHECK(run.take()->value == 1);
        offer.join();
        CHECK(tokens.ended.empty());
    });
    CHECK(tokens.ended == Ended{1});
    run.cycle([&] {
        CHECK(run.take()->value == 2);
        CHECK(tokens.ended == Ended{1});
    });
    CHECK(tokens.ended == Ended{1, 2});
}

TEST_CASE("CSVC-31, item 2; CSVC-9, item 9: the token of an offer that waits as the instance closes") {
    Tokens tokens;
    std::atomic<bool> gone = false;
    bool gone_at_return = false;
    Run<Noted> run{{.max_pending = 1}};
    run.started();
    CHECK(run.out().try_send(Noted{1}));
    // Its end calls the connector, which would hang if the lock were held.
    token with = std::shared_ptr<void>(&gone, [&](void*) {
        CHECK_FALSE(run.out().try_send(Noted{3}));
        gone = true;
    });
    auto offer = waiting_offer(run.out(), std::move(with), [&] { gone_at_return = gone; });
    SUBCASE("by the run's stop") { run.stop(); }
    SUBCASE("by a terminal `failed`") { run.out().end_failed(make_error("ended")); }
    offer.join();
    CHECK(gone_at_return);
}

TEST_CASE("CSVC-9, item 9: an offer that waits and throws as it is let in keeps its token until it returns") {
    Tokens tokens;
    int moves = 1'000;
    Run<Failing> run{{.max_pending = 1}};
    run.started();
    CHECK(run.out().try_send(Failing{1, &moves}, tokens.make(1)));
    // Its delta moves as it begins to wait, and may not again as it is let in.
    int once = 1;
    std::latch waits(1);
    std::atomic<bool> gone = false;
    bool gone_at_return = false;
    std::jthread offer([&] {
        // The end of its token calls the connector, which would hang if the lock were held.
        const auto end = [&](void*) {
            run.out().set_status(channel_status::connected);
            gone = true;
        };
        run.out().send_blocking(Failing{2, &once, &waits}, std::shared_ptr<void>(&gone, end));
        gone_at_return = gone;
    });
    waits.wait();
    run.begin();
    CHECK_THROWS_AS((void)run.take(), std::runtime_error);
    CHECK_FALSE(gone);
    CHECK(tokens.ended.empty());
    run.stop();
    offer.join();
    CHECK(gone_at_return);
    CHECK(tokens.ended == Ended{1});
}

// ---- `conflate` ------------------------------------------------------------------

TEST_CASE("CSVC-9, item 9; CSVC-11: under conflate one token is held, the last that was given") {
    int held = 0;
    int most = 0;
    int last = 0;
    const auto counted = [&](int number) {
        most = std::max(most, ++held);
        return std::shared_ptr<void>(&held, [&, number](void*) { --held, last = number; });
    };
    Run<> run{{.form = Form::conflate}};
    run.started();
    run.channels[0]->live(false, run.now);
    constexpr int offers = 1'000'000;
    bool accepted = true;
    for (int number = 1; number <= offers; ++number) {
        accepted = run.out().try_send(number, counted(number)) && accepted;
    }
    CHECK(accepted);
    CHECK(held == 1);
    CHECK(last == offers - 1);
    // The one offered and the one it replaces.
    CHECK(most == 2);
    // An offer with none leaves it.
    CHECK(run.out().try_send(0));
    run.out().send_blocking(-1);
    CHECK(held == 1);
    run.cycle([&] {
        run.channels[0]->live(true, run.now);
        CHECK(run.channels[0]->take_merged() == std::vector<i64>{-1});
        CHECK(held == 1);
    });
    CHECK(held == 0);
    CHECK(last == offers);
}

TEST_CASE("CSVC-9, item 9; CSVC-11: under conflate what is held beside a cycle's candidate has its own token") {
    Tokens tokens;
    Run<BookDelta, Book> run{{.form = Form::conflate}};
    run.started();
    CHECK(run.out().try_send({{{"a", 1}}, {}}, tokens.make(1)));
    SUBCASE("the cycle takes the candidate") {
        run.cycle([&] {
            CHECK(run.out().try_send({{{"b", 2}}, {}}, tokens.make(2)));
            CHECK(run.channels[0]->take_merged().size() == 1);
            CHECK(tokens.ended.empty());
        });
        CHECK(tokens.ended == Ended{1});
        run.cycle([&] { CHECK(run.channels[0]->take_merged().size() == 1); });
        CHECK(tokens.ended == Ended{1, 2});
    }
    SUBCASE("the cycle leaves it, and the two merge as it ends") {
        run.cycle([&] {
            CHECK(run.out().try_send({{{"b", 2}}, {}}, tokens.make(2)));
            CHECK(tokens.ended.empty());
        });
        CHECK(tokens.ended == Ended{1});
        run.cycle([&] { CHECK(run.out().try_send({{{"c", 3}}, {}})); });
        CHECK(tokens.ended == Ended{1});
        run.cycle([&] { CHECK(run.channels[0]->take_merged().size() == 1); });
        CHECK(tokens.ended == Ended{1, 2});
    }
}

// ---- What a token's end may do ---------------------------------------------------

TEST_CASE("CSVC-9, item 9: a token's end offers and sets, once the cycle has ended for every instance") {
    Tokens tokens;
    Run<> run{{}, 2};
    run.started();
    std::vector<int> woken;
    const auto offers = [&] {
        // An instance whose cycle is under way wakes only as that ends.
        for (const std::size_t to : {0, 1}) {
            const int before = run.scripts[to].woken;
            CHECK(run.out(to).try_send(7, tokens.make(7)));
            woken.push_back(run.scripts[to].woken - before);
        }
        run.out(1).set_status(channel_status::connected);
    };
    CHECK(run.out(0).try_send(1, tokens.make(1, offers)));
    CHECK(run.out(1).try_send(2, tokens.make(2, offers)));
    run.cycle([&] {
        CHECK(run.take(0) == 1);
        CHECK(run.take(1) == 2);
    });
    CHECK(tokens.ended == Ended{1, 2});
    CHECK(woken == std::vector<int>{1, 1, 1, 1});
    for (int cycle = 0; cycle < 2; ++cycle) {
        run.cycle([&] {
            CHECK(run.take(0) == 7);
            CHECK(run.take(1) == 7);
            CHECK(run.channels[1]->delivered()->status == channel_status::connected);
        });
    }
    CHECK(tokens.ended == Ended{1, 2, 7, 7, 7, 7});
}

TEST_CASE("CSVC-9, item 9: under conflate the end of the token that is replaced offers in its turn") {
    Tokens tokens;
    Run<> run{{.form = Form::conflate}};
    run.started();
    CHECK(run.out().try_send(1, tokens.make(1, [&] { CHECK(run.out().try_send(3)); })));
    CHECK(run.out().try_send(2, tokens.make(2)));
    CHECK(tokens.ended == Ended{1});
    run.cycle([&] { CHECK(run.channels[0]->take_merged() == std::vector<i64>{3}); });
    CHECK(tokens.ended == Ended{1, 2});
}

TEST_CASE("CSVC-9, item 9: tokens that end on several threads, as cycles are under way") {
    constexpr int threads = 3;
    constexpr int each = 400;
    for (const Form form : {Form::plain, Form::burst, Form::conflate}) {
        CAPTURE(static_cast<int>(form));
        std::atomic<int> made = 0;
        std::atomic<int> ended = 0;
        std::atomic<int> done = 0;
        // Each wake of an instance and each thread that is done is one, for which
        // the run waits before its next cycle.
        std::atomic<int> events = 0;
        const auto event = [&] {
            ++events;
            events.notify_one();
        };
        {
            Run<> run{{.form = form, .max_pending = 4, .max_status_pending = 1'000'000}, 2};
            for (auto* channel : run.channels) {
                channel->wakes(event);
            }
            run.started();
            // Its end offers to both instances and makes a setting.
            const auto with = [&] {
                ++made;
                return std::shared_ptr<void>(&ended, [&](void*) {
                    (void)run.out(0).try_send(-1);
                    (void)run.out(1).try_send(-1);
                    run.out(1).set_status(channel_status::connected);
                    ++ended;
                });
            };
            std::vector<std::jthread> offering;
            for (int thread = 0; thread < threads; ++thread) {
                offering.emplace_back([&, thread] {
                    auto& out = run.out(static_cast<std::size_t>(thread % 2));
                    for (int index = 0; index < each; ++index) {
                        // A copy: whoever lets go last, this thread or the run's, ends it.
                        const token copy = with();
                        if (index % 2 == 0) {
                            out.send_blocking(index, copy);
                        } else {
                            (void)out.try_send(index, copy);
                        }
                    }
                    ++done;
                    event();
                });
            }
            for (int seen = 0; done < threads;) {
                events.wait(seen);
                seen = events;
                run.cycle([&] {
                    for (auto* channel : run.channels) {
                        if (form == Form::plain) {
                            (void)channel->take();
                        } else if (form == Form::burst) {
                            (void)channel->take_burst();
                        } else {
                            (void)channel->take_merged();
                        }
                    }
                });
            }
            offering.clear();
            run.stop();
            CHECK(ended == made);
        }
        CHECK(made == threads * each);
        CHECK(ended == made);
    }
}

// ---- The end of a run ------------------------------------------------------------

/// Runs `scenario` for each form of a call, over two instances. It is given the
/// tokens, what the end of each of them does, the run, and how the first instance
/// takes in that form, which says whether it took. Every instance is closed as a
/// token ends, so what its end offers is refused.
template <class Scenario>
void ends_in_each_form(Scenario scenario) {
    for (const Form form : {Form::plain, Form::burst, Form::conflate}) {
        CAPTURE(static_cast<int>(form));
        Tokens tokens;
        std::optional<Run<>> run{std::in_place, Settings{.form = form}, 2};
        const auto refused = [&] {
            CHECK_FALSE(run->out(0).try_send(9));
            CHECK_FALSE(run->out(1).try_send(9));
        };
        const auto takes = [&] {
            switch (form) {
            case Form::burst:
                return !run->channels[0]->take_burst().empty();
            case Form::conflate:
                return !run->channels[0]->take_merged().empty();
            default:
                return run->take().has_value();
            }
        };
        run->started();
        scenario(tokens, refused, *run, takes);
        const Ended ended = tokens.ended;
        run->adaptors.reset();
        CHECK(tokens.ended == ended);
    }
}

TEST_CASE("CSVC-9, item 9; CSVC-31, item 3: a run that ends lets go the tokens of arrivals pending") {
    ends_in_each_form([](Tokens& tokens, const auto& refused, Run<>& run, const auto&) {
        CHECK(run.out(0).try_send(1, tokens.make(1, refused)));
        CHECK(run.out(1).try_send(2, tokens.make(2, refused)));
        run.stop();
        CHECK(tokens.ended == Ended{1, 2});
    });
}

TEST_CASE("CSVC-9, item 9; CSVC-31, item 3: a run ends in a cycle that has taken, whose end nothing marks") {
    ends_in_each_form([](Tokens& tokens, const auto& refused, Run<>& run, const auto& takes) {
        CHECK(run.out().try_send(1, tokens.make(1, refused)));
        run.begin();
        CHECK(takes());
        CHECK(run.out().try_send(2, tokens.make(2, refused)));
        CHECK(tokens.ended.empty());
        run.stop();
        CHECK(tokens.ended == Ended{1, 2});
    });
}

TEST_CASE("CSVC-9, item 9; CSVC-31, item 3: a run ends in a cycle that has not taken") {
    // Under `conflate` the candidate has a token, and what is held beside it another.
    ends_in_each_form([](Tokens& tokens, const auto& refused, Run<>& run, const auto&) {
        CHECK(run.out().try_send(1, tokens.make(1, refused)));
        run.begin();
        CHECK(run.out().try_send(2, tokens.make(2, refused)));
        CHECK(tokens.ended.empty());
        run.stop();
        CHECK(tokens.ended == Ended{1, 2});
    });
}

TEST_CASE("CSVC-9, item 9; CSVC-31, item 3: a run with no `stop`, whose adaptors are destroyed") {
    ends_in_each_form([](Tokens& tokens, const auto& refused, Run<>& run, const auto&) {
        CHECK(run.out(0).try_send(1, tokens.make(1, refused)));
        CHECK(run.out(1).try_send(2, tokens.make(2, refused)));
        run.adaptors.reset();
        CHECK(tokens.ended == Ended{1, 2});
    });
}

// The text gives no order. The offers' is the one that no platform, container or
// order of the `bind`s changes.
TEST_CASE("CSVC-9, item 9: tokens let go together go in the order of their offers, across instances") {
    Tokens tokens;
    Run<> run{{.form = Form::burst}, 2};
    run.started();
    const auto offer = [&] {
        for (const int number : {1, 2, 3, 4, 5}) {
            CHECK(run.out(static_cast<std::size_t>(number % 2)).try_send(number, tokens.make(number)));
        }
    };
    offer();
    SUBCASE("as a cycle ends") {
        run.cycle([&] {
            CHECK(run.channels[0]->take_burst().size() == 2);
            CHECK(run.channels[1]->take_burst().size() == 3);
        });
    }
    SUBCASE("as the run ends, one instance having taken") {
        run.begin();
        CHECK(run.channels[0]->take_burst().size() == 2);
        run.stop();
    }
    CHECK(tokens.ended == Ended{1, 2, 3, 4, 5});
}

TEST_CASE("CSVC-9, items 4 and 9: a `start` that fails lets go what the adaptors before it offered") {
    Tokens tokens;
    Run<> run{{}, 2};
    run.scripts[0].start = [&](auto& out) { CHECK(out.try_send(1, tokens.make(1))); };
    run.scripts[1].start = [&](auto& out) {
        CHECK(out.try_send(2, tokens.make(2)));
        throw std::runtime_error("no start");
    };
    CHECK_THROWS(run.adaptors->start(run.now));
    CHECK(tokens.ended == Ended{1, 2});
}

TEST_CASE("CSVC-9, item 9: every connector outlives every provider's object") {
    Tokens tokens;
    Run<> run{{}, 2};
    run.started();
    // The first is destroyed last, and a token that it held offers to the other.
    run.scripts[0].end = [&] {
        (void)tokens.make(1, [&] { CHECK_FALSE(run.out(1).try_send(1, tokens.make(2))); });
    };
    run.stop();
    run.adaptors.reset();
    CHECK(tokens.ended == Ended{1, 2});
}

TEST_CASE("CSVC-9, item 9; CSVC-42: a token may go after the `start` of a reset") {
    Tokens tokens;
    int starts = 0;
    Run<> run;
    run.scripts[0].start = [&](auto&) {
        ++starts;
        CHECK(tokens.ended.empty());
    };
    run.started();
    CHECK(run.out().try_send(1, tokens.make(1)));
    CHECK(run.out().try_send(2, tokens.make(2)));
    run.out().end_failed(make_error("ended"));
    run.cycle([&] {
        CHECK(run.take() == 1);
        run.channels[0]->reset(run.now);
        CHECK(starts == 2);
        CHECK(run.out().try_send(3, tokens.make(3)));
        CHECK(tokens.ended.empty());
    });
    CHECK(tokens.ended == Ended{1});
    run.cycle([&] { CHECK(run.take() == 2); });
    CHECK(tokens.ended == Ended{1, 2});
    run.stop();
    CHECK(tokens.ended == Ended{1, 2, 3});
}

} // TEST_SUITE

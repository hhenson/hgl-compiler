// Unit tests of a window's reads (windows.h; the language's TYPE-11, core's
// END-9), on nodes written by hand as the compiler writes them, with hgraph's
// front end for generated code alone, each run in an hgraph graph in
// simulation: a node publishes arrivals to a window, and a reader that the
// window alone wakes keeps what it saw in a list of the test's.
#include "core_nodes.h"

#include <hglrt/windows.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>

#include <chrono>
#include <optional>
#include <string>
#include <vector>

namespace hglrt_test {
/// A registered window member that counts copies made by the SDK and the reader.
struct WindowSample {
    static inline thread_local int copies = 0;
    hglrt::i64 value{};

    WindowSample() = default;
    explicit WindowSample(hglrt::i64 number) : value(number) {}
    WindowSample(const WindowSample& other) : value(other.value) { ++copies; }
    WindowSample& operator=(const WindowSample& other) {
        value = other.value;
        ++copies;
        return *this;
    }
    friend bool operator==(const WindowSample&, const WindowSample&) = default;
};
} // namespace hglrt_test

template <>
struct hgraph::scalar_descriptor<hglrt_test::WindowSample> {
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta() {
        return TypeRegistry::instance().register_scalar<hglrt_test::WindowSample>("hglrt_test:window_sample");
    }
};

namespace {

using hglrt::datetime;
using hglrt::i64;
using hglrt::list;
using hglrt::testing::Dense;
using namespace std::chrono_literals;

using hglrt_test::start;

using Sample = hglrt_test::WindowSample;
using SampleWindow = hgraph::TSW<Sample, 3, 3>;

struct CollectSamples {
    static constexpr auto name = "test::collect_samples";

    static void eval(hgraph::In<"reading", hgraph::TS<i64>> reading, hgraph::Out<SampleWindow> out) {
        hglrt::publish(out, Sample{hglrt::checked_whole(reading)});
    }
};

struct ScanSamples {
    static constexpr auto name = "test::scan_samples";
    static inline int scans = 0;

    static void eval(hgraph::In<"window", SampleWindow> window) {
        if (!hglrt::fn_all_valid(window)) {
            return;
        }
        // Exclude arrivals and graph setup. Include the borrow and both passes.
        Sample::copies = 0;
        const auto values = hglrt::borrow_window(window);
        i64 total = 0;
        for (const Sample& sample : values) {
            total += sample.value;
        }
        const auto mean = total / hglrt::len_list_T_(values);
        i64 squared = 0;
        for (const Sample& sample : values) {
            squared += (sample.value - mean) * (sample.value - mean);
        }
        const auto last = hglrt::item(values, -1).value;
        const int borrowed_copies = Sample::copies;
        Sample::copies = 0;
        // TYPE-11, EXPR-7: a direct read owns just the selected sample.
        const auto& first = hglrt::item(hglrt::borrow_window(window), 0);
        const int indexed_copies = Sample::copies;
        Sample::copies = 0;
        const auto owned = hglrt::checked_whole(window);
        const int owned_copies = Sample::copies;
        CHECK(borrowed_copies == 0);
        CHECK(indexed_copies == 1);
        CHECK(owned_copies >= 3);
        REQUIRE(owned.size() == 3);
        CHECK(first.value == owned.front().value);
        CHECK(last == owned.back().value);
        CHECK(squared == 2);
        ++scans;
    }
};

TEST_CASE("a two-pass reader copies no live window members (FN-12, TYPE-11)") {
    ScanSamples::scans = 0;
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const Dense<i64> readings{1, 2, 3, 4};
        auto replayed =
            hgraph::wire<hglrt_test::Replay>(wiring, hglrt::testing::replay_items(readings, start));
        hgraph::wire<ScanSamples>(wiring, hgraph::wire<CollectSamples>(wiring, replayed));
    });
    CHECK(ScanSamples::scans == 2);
}

/// `fn collect(reading: i64) -> rolling_window<i64, ...> { when { return
/// reading } }`: each reading arrives at the window `W`.
template <class W>
struct Collect {
    static constexpr auto name = "test::collect";

    static void eval(hgraph::In<"reading", hgraph::TS<i64>> reading, hgraph::Out<W> out) {
        hglrt::publish(out, hglrt::checked_whole(reading));
    }
};

/// What a reader saw of a window in one evaluation: the evaluation's time;
/// `valid`, `modified` and `all_valid`; its delta, where it had one; what
/// `removed_value` gave, where a value left; its value read whole, where it
/// was all valid; and `last_modified`.
struct Seen {
    datetime at;
    bool valid;
    bool modified;
    bool all_valid;
    std::optional<i64> delta;
    std::optional<i64> removed;
    std::optional<list<i64>> held;
    std::optional<datetime> last_modified;

    friend bool operator==(const Seen&, const Seen&) = default;
};

/// The code of the HGL failure `call` raises, or none.
template <class Call>
std::optional<std::string> code_raised(Call&& call) {
    try {
        call();
    } catch (const hglrt::Failure& failure) {
        return failure.error().code.value_or("(no code)");
    }
    return std::nullopt;
}

std::vector<Seen> window_seen;
std::vector<Seen> staged_seen;
std::optional<list<i64>> stopped_window;

/// What `window` shows at `at`. Each read that takes its form from its place
/// is read in both forms (ERR-14), which agree: `ok` of the value or an
/// `err` coded `value.unset_read`, and the value or a failure of that code.
template <class E>
Seen seen_of(datetime at, const E& window) {
    std::optional<i64> delta;
    if (const hglrt::result<i64> checked = hglrt::fn_delta_value_checked(window); checked.has_value()) {
        delta = *checked;
        CHECK(hglrt::fn_delta_value(window) == *checked);
    } else {
        CHECK(checked.error().code == "value.unset_read");
        CHECK(code_raised([&] { (void)hglrt::fn_delta_value(window); }) == "value.unset_read");
    }
    std::optional<i64> removed;
    if (const hglrt::result<i64> left = hglrt::fn_removed_value_checked(window); left.has_value()) {
        removed = *left;
    } else {
        CHECK(left.error().code == "value.unset_read");
    }
    std::optional<list<i64>> held;
    if (const hglrt::result<list<i64>> whole = hglrt::checked_whole<hglrt::read_as::result>(window); whole.has_value()) {
        held = *whole;
        CHECK(hglrt::checked_whole(window) == *whole);
        const auto samples = hglrt::borrow_window(window);
        REQUIRE(samples.size() == whole->size());
        std::size_t index = 0;
        for (const auto& sample : samples) {
            CHECK(sample == whole->at(index++));
        }
        CHECK(index == whole->size());
        CHECK(hglrt::item(samples, -1) == whole->back());
    } else {
        CHECK(whole.error().code == "value.unset_read");
        CHECK(code_raised([&] { (void)hglrt::borrow_window(window); }) == "value.unset_read");
        CHECK(code_raised([&] { (void)hglrt::checked_whole(window); }) == "value.unset_read");
    }
    return Seen{at,
                hglrt::fn_valid(window),
                hglrt::fn_modified(window),
                hglrt::fn_all_valid(window),
                delta,
                removed,
                held,
                hglrt::fn_last_modified(window)};
}

/// `fn watch(readings: rolling_window<i64, ...>) { when modified(readings) {
/// ... } }`: woken by the window alone.
template <class W>
struct Watch {
    static constexpr auto name = "test::watch_window";

    static void eval(hgraph::In<"readings", W, hgraph::InputValidity::Unchecked> readings,
                     hgraph::DateTime now) {
        window_seen.push_back(seen_of(now, readings));
    }
};

/// `fn twice(reading: i64) -> rolling_window<i64, ...> { inject out  when {
/// out = reading  out = reading + 10 } }`: two writes of its window in one
/// evaluation, held and made once, as the compiler writes them.
template <class W>
struct Twice {
    static constexpr auto name = "test::twice";

    static void eval(hgraph::In<"reading", hgraph::TS<i64>> reading, hgraph::Out<W> out) {
        hglrt::WindowArrival<hgraph::Out<W>> arrival{out};
        const auto now = out.evaluation_time();
        const auto before = seen_of(now, out);
        const i64 first = hglrt::checked_whole(reading);
        const i64 last = hglrt::add__i64_i64(first, 10);
        arrival.run([&] {
            CHECK(seen_of(now, arrival.observe()) == before);
            arrival.hold(first);
            auto expected = seen_of(now, arrival.observe());
            CHECK(expected.delta == first);
            CHECK(seen_of(now, out) == before);

            arrival.hold(last);
            const auto staged = seen_of(now, arrival.observe());
            expected.delta = last;
            if (expected.held) {
                expected.held->back() = last;
            }
            CHECK(staged == expected);
            CHECK(seen_of(now, arrival.observe()) == staged);
            CHECK(seen_of(now, out) == before);
            staged_seen.push_back(staged);
        });
    }

    static void stop(hgraph::Out<W> out) {
        if (const auto read = hglrt::checked_whole<hglrt::read_as::result>(out); read.has_value()) {
            stopped_window = *read;
        }
    }
};

/// END-4: a reading of zero withdraws the window, after an arrival that is
/// dropped. A write that follows in the same evaluation fails (TIME-7).
template <class W>
struct Restart {
    static constexpr auto name = "test::restart_window";

    static void eval(hgraph::In<"reading", hgraph::TS<i64>> reading, hgraph::Out<W> out) {
        hglrt::WindowArrival<hgraph::Out<W>> arrival{out};
        arrival.run([&] {
            arrival.hold(reading.value());
            if (reading.value() == 0) {
                arrival.invalidate();
                try {
                    arrival.hold(5);
                    FAIL("a write after an invalidate was held");
                } catch (const hglrt::Failure& failure) {
                    CHECK(failure.error().code == hglrt::codes::write_after_invalidate);
                }
            }
        });
    }
};

/// A node that writes its window and then fails, and takes the failure
/// itself, as a `capture` around it takes it (ERR-8).
template <class W>
struct WrittenThenFailed {
    static constexpr auto name = "test::written_then_failed";

    static void eval(hgraph::In<"reading", hgraph::TS<i64>> reading, hgraph::Out<W> out) {
        hglrt::WindowArrival<hgraph::Out<W>> arrival{out};
        try {
            arrival.run([&] {
                arrival.hold(hglrt::checked_whole(reading));
                hglrt::fail_uncoded("a failure after the write");
            });
        } catch (const hglrt::Failure&) {
        }
    }
};

/// Runs `reading` into a window `W` that the node `Writer` writes and
/// `Watch` reads.
template <class W, template <class> class Writer = Collect>
void watched(const Dense<i64>& reading) {
    window_seen.clear();
    staged_seen.clear();
    stopped_window.reset();
    (void)hglrt::testing::run([reading](hgraph::Wiring& wiring, datetime) {
        auto replayed =
            hgraph::wire<hglrt_test::Replay>(wiring, hglrt::testing::replay_items(reading, start));
        hgraph::wire<Watch<W>>(wiring, hgraph::wire<Writer<W>>(wiring, replayed));
    });
}

TEST_CASE("a window of a tick count (TYPE-11, END-9)") {
    watched<hgraph::TSW<i64, 2, 2>>(Dense<i64>{1, 2, 3});
    // END-9: "`valid(x)` of one returns true once it holds a value, and
    // `all_valid(x)` where it holds at least its minimum ... A window of a
    // tick count drops its oldest value only at an arrival"; its delta is
    // the value that arrived, read before it is all valid as after;
    // `removed_value` the oldest an arrival pushes out; and its value is
    // read only where it is all valid (TYPE-11).
    CHECK(window_seen == std::vector<Seen>{
                             {start, true, true, false, 1, std::nullopt, std::nullopt, start},
                             {start + 1us, true, true, true, 2, std::nullopt, list<i64>{1, 2}, start + 1us},
                             {start + 2us, true, true, true, 3, 1, list<i64>{2, 3}, start + 2us},
                         });
}

TEST_CASE("a window of a duration, whose values leave it by age (TYPE-11, END-9)") {
    watched<hgraph::TSWDuration<i64, 3, 1>>(Dense<i64>{1, 2, std::nullopt, std::nullopt, std::nullopt, 3});
    // END-9: "a value is still held when its age is the maximum, and leaves
    // one smallest step later ... whether or not a value arrives then. The
    // window ticks for that exit ... and an exit and an arrival in one cycle
    // are one tick": in a cycle in which a value only leaves it has no
    // delta, and `removed_value` is the value that left. Proposed in END-9,
    // and built: "where a value leaves and none arrives, `last_modified(x)`
    // is the exit's time". "A window emptied by exits stays valid".
    CHECK(window_seen == std::vector<Seen>{
                             {start, true, true, false, 1, std::nullopt, std::nullopt, start},
                             {start + 1us, true, true, true, 2, std::nullopt, list<i64>{1, 2}, start + 1us},
                             {start + 4us, true, true, false, std::nullopt, 1, std::nullopt, start + 4us},
                             {start + 5us, true, true, false, 3, 2, std::nullopt, start + 5us},
                             {start + 9us, true, true, false, std::nullopt, 3, std::nullopt, start + 9us},
                         });
}

TEST_CASE("a window of a duration with a minimum of zero (END-9)") {
    watched<hgraph::TSWDuration<i64, 3, 0>>(Dense<i64>{1, 2});
    // END-9: "A minimum of zero is held by the first value, and an empty
    // window is not all valid".
    CHECK(window_seen == std::vector<Seen>{
                             {start, true, true, true, 1, std::nullopt, list<i64>{1}, start},
                             {start + 1us, true, true, true, 2, std::nullopt, list<i64>{1, 2}, start + 1us},
                             {start + 4us, true, true, true, std::nullopt, 1, list<i64>{2}, start + 4us},
                             {start + 5us, true, true, false, std::nullopt, 2, std::nullopt, start + 5us},
                         });
}

TEST_CASE("cancelling the first staged window arrival wakes no reader (TIME-7, END-4)") {
    watched<hgraph::TSW<i64, 3, 1>, Restart>(Dense<i64>{0, 7});
    CHECK(window_seen == std::vector<Seen>{
                             {start + 1us, true, true, true, 7, std::nullopt, list<i64>{7}, start + 1us},
                         });
}

TEST_CASE("an arrival after a withdrawal starts a fresh window (TIME-7, END-3, END-4, END-9)") {
    const Dense<i64> readings{1, 2, 0, 3, 4};
    SUBCASE("a full count window") {
        watched<hgraph::TSW<i64, 2, 1>, Restart>(readings);
    }
    SUBCASE("a duration window due to expire its oldest sample") {
        watched<hgraph::TSWDuration<i64, 1, 0>, Restart>(readings);
    }
    REQUIRE(window_seen.size() >= 5);
    CHECK(window_seen[2].at == start + 2us);
    CHECK_FALSE(window_seen[2].valid);
    CHECK(window_seen[3] == Seen{start + 3us, true, true, true, 3, std::nullopt, list<i64>{3}, start + 3us});
    CHECK(window_seen[4] == Seen{start + 4us, true, true, true, 4, std::nullopt, list<i64>{3, 4}, start + 4us});
}

TEST_CASE("two writes of a window in one evaluation are its one arrival (END-5, TYPE-11)") {
    watched<hgraph::TSW<i64, 2, 2>, Twice>(Dense<i64>{1, 2, 3});
    // END-5: "Further writes to the already modified endpoint in the same
    // evaluation update its publication without notifying again"; TYPE-11:
    // "A window takes at most one value a cycle": each cycle's arrival is the
    // last value written, and the third pushes out one value, the oldest.
    CHECK(window_seen ==
          std::vector<Seen>{
              {start, true, true, false, 11, std::nullopt, std::nullopt, start},
              {start + 1us, true, true, true, 12, std::nullopt, list<i64>{11, 12}, start + 1us},
              {start + 2us, true, true, true, 13, 11, list<i64>{12, 13}, start + 2us},
          });
    // TIME-7: each observation sees the staged arrival. Other nodes
    // and stop see only the arrival finally published.
    CHECK(staged_seen == window_seen);
    CHECK(stopped_window == list<i64>{12, 13});
}

TEST_CASE("staged duration window reads preserve the cycle's expiry (TIME-7, END-9)") {
    watched<hgraph::TSWDuration<i64, 3, 1>, Twice>(
        Dense<i64>{1, 2, std::nullopt, std::nullopt, std::nullopt, 3});
    std::vector<Seen> published;
    for (const auto& seen : window_seen) {
        if (seen.delta.has_value()) {
            published.push_back(seen);
        }
    }
    REQUIRE(published.size() == 3);
    CHECK(staged_seen == published);
    CHECK(staged_seen.back().at == start + 5us);
    CHECK(staged_seen.back().removed == 12);
}

TEST_CASE("a window written before a failure holds the arrival (ERR-8)") {
    watched<hgraph::TSW<i64, 2, 1>, WrittenThenFailed>(Dense<i64>{1, 2});
    // ERR-8: "Earlier writes remain visible".
    CHECK(window_seen == std::vector<Seen>{
                             {start, true, true, true, 1, std::nullopt, list<i64>{1}, start},
                             {start + 1us, true, true, true, 2, std::nullopt, list<i64>{1, 2}, start + 1us},
                         });
}

using Maybe = std::optional<i64>;

/// `fn keep(reading: i64) -> rolling_window<i64?, ...>`: a reading of zero
/// arrives as a null, one of two as the nullable's delta, and any other as
/// itself (TIME-7).
template <class W>
struct CollectNullable {
    static constexpr auto name = "test::collect_nullable";

    static void eval(hgraph::In<"reading", hgraph::TS<i64>> reading, hgraph::Out<W> out) {
        hglrt::WindowArrival<hgraph::Out<W>> arrival{out};
        const i64 value = hglrt::checked_whole(reading);
        arrival.run([&] {
            if (value == 0) {
                arrival.hold(std::nullopt);
            } else if (value == 2) {
                arrival.hold(hglrt::nullable_delta<i64, i64>{value});
            } else {
                arrival.hold(value);
            }
        });
    }
};

struct SeenNullable {
    Maybe delta;
    std::optional<Maybe> removed;
    list<Maybe> held;

    friend bool operator==(const SeenNullable&, const SeenNullable&) = default;
};

std::vector<SeenNullable> nullable_seen;

template <class W>
struct WatchNullable {
    static constexpr auto name = "test::watch_nullable_window";

    static void eval(hgraph::In<"readings", W, hgraph::InputValidity::Unchecked> readings) {
        const hglrt::nullable_delta<i64, i64> delta = hglrt::fn_delta_value(readings);
        std::optional<Maybe> removed;
        if (const hglrt::result<Maybe> left = hglrt::fn_removed_value_checked(readings); left.has_value()) {
            removed.emplace(*left);
        }
        nullable_seen.push_back({delta.value, removed, hglrt::checked_whole(readings)});
    }
};

TEST_CASE("a null arrives at a window of a nullable, is held and leaves (TYPE-11, END-9)") {
    using W = hgraph::TSW<Maybe, 2, 1>;
    nullable_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        auto replayed = hgraph::wire<hglrt_test::Replay>(
            wiring, hglrt::testing::replay_items(Dense<i64>{1, 0, 2, 3}, start));
        hgraph::wire<WatchNullable<W>>(wiring, hgraph::wire<CollectNullable<W>>(wiring, replayed));
    });
    CHECK(nullable_seen == std::vector<SeenNullable>{
                               {1, std::nullopt, list<Maybe>{1}},
                               {std::nullopt, std::nullopt, list<Maybe>{1, std::nullopt}},
                               {2, std::optional<Maybe>{std::in_place, 1}, list<Maybe>{std::nullopt, 2}},
                               {3, std::optional<Maybe>{std::in_place, std::nullopt}, list<Maybe>{2, 3}},
                           });
}

} // namespace

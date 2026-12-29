// The host of an executable of tests (host.h).
#include "host_state.h"

#include <hglrt/host.h>
#include <hglrt/value_text.h>

#include <charconv>
#include <chrono>
#include <condition_variable>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <exception>
#include <format>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <optional>
#include <pthread.h>
#include <string>
#include <string_view>
#include <sys/resource.h>
#include <system_error>
#include <vector>

namespace hglrt::testing {

namespace {

/// The registered tests, by name.
std::map<std::string, Body, std::less<>>& registered() {
    static std::map<std::string, Body, std::less<>> tests;
    return tests;
}

} // namespace

std::string detail::escaped(std::string_view text) {
    std::string out;
    out.reserve(text.size());
    for (const char character : text) {
        switch (character) {
        case '\\':
            out += "\\\\";
            break;
        case '\n':
            out += "\\n";
            break;
        case '\r':
            out += "\\r";
            break;
        default:
            out += character;
        }
    }
    return out;
}

namespace {

/// A test named on the command line: its name, and its time limit where it
/// is held to one.
struct Named {
    std::string_view name;
    std::optional<std::chrono::microseconds> limit;
};

/// The test `argument` names, `NAME` or `NAME@MICROSECONDS`; none where its
/// limit is no count of microseconds.
std::optional<Named> named(std::string_view argument) {
    const std::size_t mark = argument.rfind('@');
    if (mark == std::string_view::npos) {
        return Named{argument, std::nullopt};
    }
    const std::string_view written = argument.substr(mark + 1);
    std::int64_t microseconds = 0;
    const auto [end, failure] =
        std::from_chars(written.data(), written.data() + written.size(), microseconds);
    if (written.empty() || failure != std::errc{} || end != written.data() + written.size() ||
        microseconds < 0) {
        return std::nullopt;
    }
    return Named{argument.substr(0, mark), std::chrono::microseconds{microseconds}};
}

/// What became of a test: none where it passed, and otherwise the line of
/// its statement that was running and what it failed with. `given_up` where
/// it was still running after its limit and its grace, and could not be
/// stopped.
struct Outcome {
    std::optional<std::pair<std::uint_least32_t, std::string>> failed;
    bool given_up = false;
    bool difference = false;
};

Outcome raised(const std::exception_ptr& failure) {
    Outcome outcome;
    outcome.failed.emplace(detail::running_line.load(), detail::described(failure, &outcome.difference));
    return outcome;
}

/// Runs `body` on the thread of the host, as a test with no limit is.
Outcome unbounded(Body body) {
    detail::running_line = 0;
    try {
        body();
    } catch (...) {
        return raised(std::current_exception());
    }
    return Outcome{};
}

/// The thread of a test that is held to a time limit. Its stack is as large
/// as the main thread's, so that what a test wires nests as deep with a limit
/// as with none (composing.h): a second thread's own is far smaller on some
/// platforms.
class TestThread {
  public:
    explicit TestThread(std::function<void()> body) {
        auto held = std::make_unique<std::function<void()>>(std::move(body));
        pthread_attr_t attributes;
        int failed = pthread_attr_init(&attributes);
        if (failed == 0) {
            rlimit limit{};
            if (getrlimit(RLIMIT_STACK, &limit) == 0 && limit.rlim_cur != RLIM_INFINITY) {
                // A size the platform refuses leaves its own.
                pthread_attr_setstacksize(&attributes, limit.rlim_cur);
            }
            failed = pthread_create(&thread_, &attributes, run, held.get());
            pthread_attr_destroy(&attributes);
        }
        if (failed != 0) {
            throw std::system_error(failed, std::generic_category(), "a test's thread");
        }
        // The thread owns it now.
        static_cast<void>(held.release());
    }
    TestThread(const TestThread&) = delete;
    TestThread& operator=(const TestThread&) = delete;

    void join() { pthread_join(thread_, nullptr); }
    void detach() { pthread_detach(thread_); }

  private:
    static void* run(void* held) {
        const std::unique_ptr<std::function<void()>> body(
            static_cast<std::function<void()>*>(held));
        (*body)();
        return nullptr;
    }

    pthread_t thread_{};
};

/// Runs `body` on a thread of its own, and waits for it no longer than
/// `limit` (TST-17): then the runs of the test are asked to stop, and the
/// test is given `grace` more to end. It has failed whatever it then does.
Outcome bounded(Body body, std::chrono::microseconds limit, std::chrono::milliseconds grace) {
    using Clock = std::chrono::steady_clock;
    // What the test's thread and the host share; the thread keeps it alive
    // where it is left running.
    struct Shared {
        std::mutex mutex;
        std::condition_variable changed;
        std::optional<Clock::time_point> deadline;
        detail::DeadlineStatement statement;
        std::optional<Clock::time_point> finished;
        std::exception_ptr failure;
    };
    const auto shared = std::make_shared<Shared>();
    detail::running_line = 0;
    detail::runs_watched(true);
    TestThread test([shared, body, limit] {
        std::exception_ptr failure;
        {
            const std::lock_guard lock(shared->mutex);
            const auto started = Clock::now();
            // A limit too long for the steady clock to count cannot pass.
            const auto room =
                std::chrono::floor<std::chrono::microseconds>(Clock::time_point::max() - started);
            shared->deadline = limit >= room
                                   ? Clock::time_point::max()
                                   : started + std::chrono::duration_cast<Clock::duration>(limit);
            shared->statement.deadline = *shared->deadline;
        }
        detail::deadline_statement = &shared->statement;
        shared->changed.notify_one();
        try {
            body();
        } catch (...) {
            failure = std::current_exception();
        }
        const auto finished = Clock::now();
        detail::deadline_statement = nullptr;
        {
            const std::lock_guard lock(shared->mutex);
            shared->failure = failure;
            shared->finished = finished;
        }
        shared->changed.notify_one();
    });
    std::unique_lock lock(shared->mutex);
    shared->changed.wait(lock, [&] { return shared->deadline.has_value(); });
    const auto deadline = *shared->deadline;
    const auto done = [&] { return shared->finished.has_value(); };
    if (deadline == Clock::time_point::max()) {
        shared->changed.wait(lock, done);
    } else {
        shared->changed.wait_until(lock, deadline, done);
    }
    const auto timed_out = [&](bool given_up) {
        const std::lock_guard marker_lock(shared->statement.mutex);
        // Write the duration as the language does (LEX-11).
        const std::string said =
            "timed out: it was still running after its limit of " + hglrt::detail::scalar_text(limit);
        return Outcome{std::pair{shared->statement.line, said}, given_up};
    };
    if (!done()) {
        lock.unlock();
        detail::stop_runs();
        lock.lock();
        if (!shared->changed.wait_for(lock, grace, done)) {
            // The thread may still hold state that the next test needs.
            test.detach();
            return timed_out(true);
        }
    }
    // A waiter may observe completion after the deadline, even when the
    // body finished before it. Use the body's own completion time.
    const bool in_time = *shared->finished < deadline;
    lock.unlock();
    test.join();
    detail::runs_watched(false);
    detail::stops_withdrawn();
    if (in_time) {
        return shared->failure == nullptr ? Outcome{} : raised(shared->failure);
    }
    return timed_out(false);
}

} // namespace

Registration::Registration(std::string_view name, Body body) {
    registered().emplace(std::string{name}, body);
}

int main(int argc, char** argv) {
    return detail::main_with_grace(argc, argv, 5'000);
}

int detail::main_with_grace(int argc, char** argv, long grace_milliseconds) {
    // The driver gives the results file by its whole path, which is no option.
    const bool recording = argc > 1 && std::string_view{argv[1]} == "--record";
    const int file = recording ? 2 : 1;
    if (argc <= file) {
        std::fprintf(stderr, "usage: %s [--record] RESULTS TEST...\n", argc > 0 ? argv[0] : "tests");
        return 2;
    }
    std::vector<Named> tests;
    for (int position = file + 1; position < argc; ++position) {
        const std::optional<Named> test = named(argv[position]);
        if (!test.has_value()) {
            std::fprintf(stderr, "%s: the time limit of %s is no count of microseconds\n", argv[0],
                         argv[position]);
            return 2;
        }
        tests.push_back(*test);
    }
    std::FILE* results = std::fopen(argv[file], "w");
    if (results == nullptr) {
        std::fprintf(stderr, "%s: the results file %s cannot be written\n", argv[0], argv[file]);
        return 2;
    }
    bool written = true;
    // Each line is written whole, a NUL in it among the rest, and flushed as
    // it is written, so that what was recorded is there however the process
    // ends.
    const auto say = [&](const std::string& line) {
        written = detail::write_results_line(results, line) && written;
    };
    for (std::size_t number = 0; number < tests.size(); ++number) {
        const Named& test = tests[number];
        say(std::format("start {}", number));
        const auto found = registered().find(test.name);
        if (found == registered().end()) {
            say(std::format("unloaded {} {}", number,
                            detail::escaped(std::format("the program has no test `{}`", test.name))));
            continue;
        }
        if (recording) {
            detail::record_runs(results, number);
        }
        const Outcome outcome =
            test.limit.has_value()
                ? bounded(found->second, *test.limit, std::chrono::milliseconds{grace_milliseconds})
                : unbounded(found->second);
        // Before the outcome: a test that could not be stopped may still run.
        written = detail::runs_recorded() && written;
        if (!outcome.failed.has_value()) {
            say(std::format("passed {}", number));
            continue;
        }
        say(std::format("{} {} {} {}", outcome.difference ? "difference" : "failed", number,
                        outcome.failed->first, detail::escaped(outcome.failed->second)));
        if (outcome.given_up) {
            std::fclose(results);
            std::_Exit(3);
        }
    }
    return std::fclose(results) == 0 && written ? 0 : 2;
}

} // namespace hglrt::testing

// Integration tests of the executable test host (host.h): a test held to a time
// limit that its run in real time reaches. The limit is one of the real clock,
// so this waits for it, apart from the unit tests in host_tests.cpp.
#include "core_nodes.h"
#include "host_running.h"

#include <doctest/doctest.h>

#include <chrono>
#include <source_location>
#include <string>
#include <tuple>

namespace {

using hglrt_host_test::hosted;
using hglrt::i64;
using hglrt::testing::Dense;
using hglrt::testing::Mode;
using namespace std::chrono_literals;

/// Where the statement of `run_past_the_limit` that is running at its
/// limit is: the test runs in a process of its own, and this one is told.
const std::source_location limited_at = std::source_location::current();

/// Whether the run that the host stopped gave the trace it had recorded.
bool stopped_run_gave_its_trace = false;

/// A run in real time that has no end, which its host stops at the test's
/// limit: it then ends as it does at its end, with what it recorded. The
/// trace, or none where `lost`, is checked here as the test did before #5733,
/// and kept for `the_stopped_run_gave_its_trace`: the host drops what a test
/// fails with after its limit.
void run_past_the_limit(bool lost) {
    hglrt::testing::statement(limited_at);
    auto ran = hglrt::testing::evaluate<i64>(hglrt_test::entry_of<hglrt_test::Counted>(Dense<i64>{7}), {},
                                             Mode::real_time);
    hglrt::testing::statement();
    if (lost) {
        ran.entries.clear();
    }
    stopped_run_gave_its_trace = ran.entries.size() == 1 && std::get<1>(ran.entries[0]) == 1;
    hglrt::testing::check(stopped_run_gave_its_trace);
}

void runs_past_its_limit() { run_past_the_limit(false); }

/// The fault that the check after the limit cannot show: no trace is given.
void loses_its_trace() { run_past_the_limit(true); }

/// Checks what the test before it in the same process kept, with no limit of
/// its own.
void the_stopped_run_gave_its_trace() {
    hglrt::testing::statement();
    hglrt::testing::check(stopped_run_gave_its_trace);
}

/// A run in real time that ends of itself within the test's limit. Its ticks
/// are a microsecond apart, each at its own time however late (CRUN-5).
void runs_within_its_limit() {
    hglrt::testing::statement();
    const auto ran = hglrt::testing::evaluate<i64>(
        hglrt_test::entry_of<hglrt_test::Counted>(Dense<i64>{7, 7}), {.length = 2us}, Mode::real_time);
    hglrt::testing::check(ran.entries.size() == 2 && std::get<1>(ran.entries[1]) == 2);
}

const hglrt::testing::Registration registered_past{"host.cases::runs_past_its_limit", &runs_past_its_limit};
const hglrt::testing::Registration registered_loss{"host.cases::loses_its_trace", &loses_its_trace};
const hglrt::testing::Registration registered_trace{"host.cases::the_stopped_run_gave_its_trace",
                                                    &the_stopped_run_gave_its_trace};
const hglrt::testing::Registration registered_within{"host.cases::runs_within_its_limit",
                                                     &runs_within_its_limit};

} // namespace

TEST_CASE("a test past its time limit has its runs stopped, and has failed (TST-17)") {
    // The run in real time is stopped at the limit of 1s and ends as at
    // its end, with its trace; the test goes on to its end, and has failed;
    // the next tests are not stopped.
    const auto [status, lines] =
        hosted({"host.cases::runs_past_its_limit@1000000", "host.cases::the_stopped_run_gave_its_trace",
                "host.cases::runs_within_its_limit", "host.cases::runs_within_its_limit@5000000"},
               2'000);
    CHECK(status == 0);
    REQUIRE(lines.size() == 8);
    CHECK(lines[0] == "start 0");
    CHECK(lines[1] == "failed 0 " + std::to_string(limited_at.line()) +
                          " timed out: it was still running after its limit of 1s");
    CHECK(lines[2] == "start 1");
    CHECK(lines[3] == "passed 1");
    CHECK(lines[4] == "start 2");
    CHECK(lines[5] == "passed 2");
    CHECK(lines[6] == "start 3");
    CHECK(lines[7] == "passed 3");
}

TEST_CASE("a stopped run that gives no trace fails the check made after its test (TST-17)") {
    // The check within the test fails too, and is not reported: its result is
    // that of a run with its trace.
    const auto [status, lines] =
        hosted({"host.cases::loses_its_trace@1000000", "host.cases::the_stopped_run_gave_its_trace"}, 2'000);
    CHECK(status == 0);
    REQUIRE(lines.size() == 4);
    CHECK(lines[0] == "start 0");
    CHECK(lines[1] == "failed 0 " + std::to_string(limited_at.line()) +
                          " timed out: it was still running after its limit of 1s");
    CHECK(lines[2] == "start 1");
    CHECK(lines[3].starts_with("failed 1 "));
    CHECK(lines[3].ends_with(" the assertion does not hold"));
}

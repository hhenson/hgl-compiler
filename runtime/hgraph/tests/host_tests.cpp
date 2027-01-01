// Unit tests of the executable test host (host.h), its results and limits. The
// limit that a run in real time reaches is in host_run_tests.cpp.
#include "core_nodes.h"
#include "host_running.h"

#include <doctest/doctest.h>

#include <chrono>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <filesystem>
#include <limits>
#include <source_location>
#include <string>
#include <thread>
#include <vector>

namespace {

using hglrt_host_test::hosted;
using hglrt_host_test::lines_of;
using hglrt::i64;
using hglrt::testing::Dense;
using hglrt::testing::Mode;
using namespace std::chrono_literals;

// Tests registered with the host, as the compiler registers a module's.

void passes() {
    hglrt::testing::statement();
    hglrt::testing::check(true);
}

std::uint_least32_t failing_line = 0;

void fails_an_assertion() {
    hglrt::testing::statement();
    hglrt::testing::check(true);
    failing_line = std::source_location::current().line() + 1;
    hglrt::testing::statement();
    hglrt::testing::check(false);
}

void raises_out_of_range() {
    hglrt::testing::statement();
    (void)hglrt::add__i64_i64(std::numeric_limits<i64>::max(), 1);
}

/// The text of a failure whose message holds a NUL and the other control
/// characters (LEX-24 admits `\u{0}` in a string).
const std::string controls("before \0\x01\x0b\x0c\x1b\x1f\x7f\n\r after", 22);

void raises_with_controls() {
    hglrt::testing::statement();
    hglrt::raise(hglrt::make_error("said " + controls, "user.code"));
}

// Tests held to a time limit (TST-17).

/// A run started after the test's limit has passed, which is stopped as it
/// starts. The run before it has no end of its own: that it ended says that the
/// host has stopped the test's runs.
void starts_a_run_after_its_limit() {
    hglrt::testing::statement();
    (void)hglrt::testing::evaluate<i64>(hglrt_test::entry_of<hglrt_test::Counted>(Dense<i64>{7}), {},
                                        Mode::real_time);
    hglrt::testing::statement();
    (void)hglrt::testing::evaluate<i64>(hglrt_test::entry_of<hglrt_test::Counted>(Dense<i64>{7}), {},
                                        Mode::real_time);
}

/// A test that cannot be stopped.
void never_ends() {
    hglrt::testing::statement();
    while (true) {
        std::this_thread::sleep_for(10ms);
    }
}

const hglrt::testing::Registration registered_passes{"host.cases::passes", &passes};
const hglrt::testing::Registration registered_fails{"host.cases::fails_an_assertion", &fails_an_assertion};
const hglrt::testing::Registration registered_raises{"host.cases::raises_out_of_range", &raises_out_of_range};
const hglrt::testing::Registration registered_controls{"host.cases::raises_with_controls",
                                                       &raises_with_controls};
const hglrt::testing::Registration registered_after{"host.cases::starts_a_run_after_its_limit",
                                                    &starts_a_run_after_its_limit};
const hglrt::testing::Registration registered_never{"host.cases::never_ends", &never_ends};

} // namespace

TEST_CASE("TST-15: the host finds the test registered in a separate entry unit") {
    const auto [status, lines] = hosted({"host.entry::passes"}, 2'000);
    CHECK(status == 0);
    const std::vector<std::string> expected{"start 0", "passed 0"};
    CHECK(lines == expected);
}

TEST_CASE("the host runs the tests named and writes what became of each") {
    // In the directory the tests run in: their build's.
    const std::filesystem::path results = "hglrt-host-results.txt";
    std::string program = "tests";
    std::string file = results.string();
    std::vector<std::string> names{"host.cases::passes", "host.cases::fails_an_assertion",
                                   "host.cases::raises_out_of_range", "host.cases::absent"};
    std::vector<char*> argv{program.data(), file.data()};
    for (std::string& name : names) {
        argv.push_back(name.data());
    }
    REQUIRE(hglrt::testing::main(static_cast<int>(argv.size()), argv.data()) == 0);

    const std::vector<std::string> lines = lines_of(results);
    REQUIRE(lines.size() == 8);
    CHECK(lines[0] == "start 0");
    CHECK(lines[1] == "passed 0");
    CHECK(lines[2] == "start 1");
    CHECK(lines[3] == "failed 1 " + std::to_string(failing_line) + " the assertion does not hold");
    CHECK(lines[4] == "start 2");
    CHECK(lines[5].starts_with("failed 2 "));
    CHECK(lines[5].ends_with(" numeric.out_of_range: an i64 result is outside the signed 64-bit range"));
    CHECK(lines[6] == "start 3");
    CHECK(lines[7] == "unloaded 3 the program has no test `host.cases::absent`");

    // A command line with no results file is refused, and so is a time
    // limit that is no count of microseconds.
    std::vector<char*> bare{program.data()};
    CHECK(hglrt::testing::main(1, bare.data()) == 2);
    std::string unlimited = "host.cases::passes@soon";
    std::vector<char*> malformed{program.data(), file.data(), unlimited.data()};
    CHECK(hglrt::testing::main(3, malformed.data()) == 2);
    CHECK_FALSE(std::filesystem::exists(results));
}

TEST_CASE("a failure's text is one results line, whatever characters it holds") {
    const std::filesystem::path results = "hglrt-host-controls.txt";
    std::string program = "tests";
    std::string file = results.string();
    std::string name = "host.cases::raises_with_controls";
    std::vector<char*> argv{program.data(), file.data(), name.data()};
    REQUIRE(hglrt::testing::main(static_cast<int>(argv.size()), argv.data()) == 0);
    const std::vector<std::string> lines = lines_of(results);
    REQUIRE(lines.size() == 2);
    // A line feed and a carriage return are escaped, and every other
    // character is written as it is: a NUL ends no line.
    const std::string written("before \0\x01\x0b\x0c\x1b\x1f\x7f\\n\\r after", 24);
    CHECK(lines[1].starts_with("failed 0 "));
    CHECK(lines[1].ends_with(" user.code: said " + written));
}

TEST_CASE("a time limit too long for the host's clock is one that cannot pass (TST-17)") {
    const std::filesystem::path results = "hglrt-host-limits.txt";
    std::string program = "tests";
    std::string file = results.string();
    // 2^63 - 1 microseconds, about 317 years, and about 32 years.
    std::vector<std::string> names{"host.cases::passes@9223372036854775807",
                                   "host.cases::passes@10000000000000000",
                                   "host.cases::passes@1000000000000000"};
    std::vector<char*> argv{program.data(), file.data()};
    for (std::string& name : names) {
        argv.push_back(name.data());
    }
    REQUIRE(hglrt::testing::detail::main_with_grace(static_cast<int>(argv.size()), argv.data(), 200) == 0);
    const std::vector<std::string> lines = lines_of(results);
    REQUIRE(lines.size() == 6);
    for (std::size_t test = 0; test < 3; ++test) {
        CHECK(lines[2 * test + 1] == "passed " + std::to_string(test));
    }
}

TEST_CASE("completion at or after the deadline fails a test (TST-17)") {
    // A zero limit puts the deadline at the start of the body, regardless
    // of which thread runs first or when the host observes completion.
    const auto [status, lines] = hosted({"host.cases::passes@0", "host.cases::passes"}, 2'000);
    CHECK(status == 0);
    REQUIRE(lines.size() == 4);
    CHECK(lines[1].starts_with("failed 0 0 "));
    CHECK(lines[1].find("timed out") != std::string::npos);
    CHECK(lines[3] == "passed 1");
}

TEST_CASE("a run a test starts after its limit is stopped as it starts (TST-17)") {
    const auto [status, lines] =
        hosted({"host.cases::starts_a_run_after_its_limit@1000", "host.cases::passes"}, 2'000);
    CHECK(status == 0);
    REQUIRE(lines.size() == 4);
    CHECK(lines[1].starts_with("failed 0 "));
    CHECK(lines[1].ends_with(" timed out: it was still running after its limit of 1ms"));
    CHECK(lines[3] == "passed 1");
}

TEST_CASE("a test that cannot be stopped ends the process at its limit and grace (TST-17)") {
    const auto [status, lines] = hosted({"host.cases::never_ends@1000", "host.cases::passes"}, 1);
    CHECK(status == 3);
    REQUIRE(lines.size() == 2);
    CHECK(lines[0] == "start 0");
    CHECK(lines[1].starts_with("failed 0 "));
    CHECK(lines[1].ends_with(" timed out: it was still running after its limit of 1ms"));
}

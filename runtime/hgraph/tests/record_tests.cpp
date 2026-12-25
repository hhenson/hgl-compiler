// Unit tests of the record of a test's runs (record.h), as the host writes it
// into its results file.
#include "structs_quote.h"

#include <hglrt/collections.h>
#include <hglrt/record.h>

#include <doctest/doctest.h>

#include <chrono>
#include <filesystem>
#include <fstream>
#include <limits>
#include <optional>
#include <source_location>
#include <stdexcept>
#include <string>
#include <tuple>
#include <vector>

namespace {

using hglrt::f64;
using hglrt::i64;
using hglrt::str;
using hglrt::testing::Dense;
using hglrt::testing::Mode;
using hglrt::testing::Recording;
using hglrt_test::Counted;
using hglrt_test::Doubled;
using hglrt_test::entry_of;
using hglrt_test::start;
using namespace std::chrono_literals;

/// Where the statement of each test below that makes its runs is.
const std::source_location here = std::source_location::current();
const std::string line = std::to_string(here.line());

/// Two runs of a scalar, the second with a cycle that publishes nothing.
void two_evals() {
    hglrt::testing::statement(here);
    (void)hglrt::testing::evaluate<i64>(entry_of<Counted>(Dense<i64>{7}));
    (void)hglrt::testing::evaluate<i64>(entry_of<Counted>(Dense<i64>{7, std::nullopt, 7}));
}

/// A run that publishes twice and fails in its third cycle, where the test
/// expects it to.
void breaks() {
    hglrt::testing::statement(here);
    hglrt::testing::raises("numeric.out_of_range", [] {
        (void)hglrt::testing::evaluate<i64>(
            entry_of<Doubled>(Dense<i64>{1, 2, std::numeric_limits<i64>::max()}));
    });
}

/// A run that fails as it is wired, with a failure of no code.
void breaks_in_wiring() {
    hglrt::testing::statement(here);
    (void)hglrt::testing::run(
        [](hgraph::Wiring&, hglrt::datetime) { throw std::runtime_error("not wired"); });
}

/// A run whose bounds are refused, before its graph is built.
void breaks_in_its_bounds() {
    hglrt::testing::statement(here);
    (void)hglrt::testing::evaluate<i64>(entry_of<Counted>(Dense<i64>{7}), {.end = start, .length = 1us});
}

/// A run with no result, and one of a result that never publishes.
void nothing_published() {
    hglrt::testing::statement(here);
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        (void)hglrt_test::replayed(wiring, Dense<i64>{7});
    });
    (void)hglrt::testing::evaluate<i64>(entry_of<Counted>(Dense<i64>{}));
}

/// A run in real time.
void in_real_time() {
    hglrt::testing::statement(here);
    (void)hglrt::testing::evaluate<i64>(entry_of<Counted>(Dense<i64>{7}), {.length = 1us}, Mode::real_time);
}

/// A run that another's entry makes as it is wired.
void one_in_another() {
    hglrt::testing::statement(here);
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, hglrt::datetime) {
        (void)hglrt::testing::evaluate<i64>(entry_of<Counted>(Dense<i64>{7}));
        (void)hglrt_test::replayed(wiring, Dense<i64>{7});
    });
}

/// Records `published`, a smallest step apart, as the publications of a run.
template <class T, class D = hglrt::delta_t<T>>
void records(const std::vector<D>& published) {
    Recording<T, D> trace{.start = start};
    for (const D& delta : published) {
        trace.entries.emplace_back(start + 1us * static_cast<i64>(trace.entries.size()), delta);
    }
    hglrt::testing::detail::RunRecord record(true);
    hglrt::testing::detail::record_cells(record, trace);
    record.ended();
}

/// The text of each kind of value that has more than one to choose from.
void exact_texts() {
    hglrt::testing::statement(here);
    records<f64>({0.0, -0.0, 0.1, 1.0 / 3.0, 5e-324, 1e16, std::numeric_limits<f64>::quiet_NaN()});
    records<str>({"two\nlines \\ \"quoted\""});
    using Names = hglrt::set<str>;
    using Held = std::tuple<hglrt::list<Names>, hglrt::dict<i64, Names>>;
    const Names names{"d", "b", "a", "c"};
    Recording<Held> trace{.start = start};
    trace.entries.emplace_back(start, hglrt::delta_t<Held>{});
    trace.held.emplace();
    trace.held->emplace_back(start, Held{{names, names}, {{10, names}, {9, names}, {-1, {}}}});
    hglrt::testing::detail::RunRecord record(true);
    hglrt::testing::detail::record_cells(record, trace);
    record.ended();
    records<t::Quote>({t::d_::Quote{.bid = 1, .ask = std::nullopt, .removed_ = {"d", "b", "a", "c"}}});
}

/// A value type that says no text.
struct Silent {
    int value = 0;
    friend bool operator==(const Silent&, const Silent&) = default;
};
static_assert(!hglrt::testing::detail::has_text<Silent, Silent>);
static_assert(!hglrt::testing::detail::has_text<hglrt::list<Silent>, hglrt::delta_t<hglrt::list<Silent>>>);
static_assert(!hglrt::testing::detail::has_text<hglrt::atomic_trace<Silent>, Silent>);
static_assert(hglrt::testing::detail::has_text<hglrt::atomic_trace<t::Quote>, t::Quote>);

/// A run whose result has no text.
void no_text() {
    hglrt::testing::statement(here);
    records<Silent>({Silent{1}, Silent{2}});
}

const hglrt::testing::Registration registered[] = {
    {"record.cases::two_evals", &two_evals},
    {"record.cases::breaks", &breaks},
    {"record.cases::breaks_in_wiring", &breaks_in_wiring},
    {"record.cases::breaks_in_its_bounds", &breaks_in_its_bounds},
    {"record.cases::nothing_published", &nothing_published},
    {"record.cases::in_real_time", &in_real_time},
    {"record.cases::one_in_another", &one_in_another},
    {"record.cases::exact_texts", &exact_texts},
    {"record.cases::no_text", &no_text},
};

/// The lines the host writes of the test `name`, with its runs recorded or
/// not.
std::vector<std::string> lines_of(std::string name, bool recorded = true) {
    const std::filesystem::path results = "hglrt-record-results.txt";
    std::string program = "tests";
    std::string option = "--record";
    std::string file = results.string();
    std::vector<char*> argv{program.data()};
    if (recorded) {
        argv.push_back(option.data());
    }
    argv.push_back(file.data());
    argv.push_back(name.data());
    REQUIRE(hglrt::testing::main(static_cast<int>(argv.size()), argv.data()) == 0);
    std::ifstream written(results);
    std::vector<std::string> lines;
    for (std::string text; std::getline(written, text);) {
        lines.push_back(text);
    }
    written.close();
    std::filesystem::remove(results);
    return lines;
}

using Lines = std::vector<std::string>;

} // namespace

TEST_CASE("each run of a test is recorded between its start and its outcome") {
    CHECK(lines_of("record.cases::two_evals") ==
          Lines{"start 0", "eval 0 " + line, "cell 0 0 1", "ended 0", "eval 0 " + line, "cell 0 0 1",
                "cell 0 2 2", "ended 0", "passed 0"});
    CHECK(lines_of("record.cases::nothing_published") ==
          Lines{"start 0", "eval 0 " + line, "ended 0", "eval 0 " + line, "ended 0", "passed 0"});
    // Without the option, and of a run in real time, nothing is.
    CHECK(lines_of("record.cases::two_evals", false) == Lines{"start 0", "passed 0"});
    CHECK(lines_of("record.cases::in_real_time") == Lines{"start 0", "passed 0"});
}

TEST_CASE("a run that failed is recorded with what it had published and its code") {
    CHECK(lines_of("record.cases::breaks") ==
          Lines{"start 0", "eval 0 " + line, "cell 0 0 2", "cell 0 1 4", "broke 0 numeric.out_of_range",
                "passed 0"});
    const Lines unwired = lines_of("record.cases::breaks_in_wiring");
    REQUIRE(unwired.size() == 4);
    CHECK(unwired[1] == "eval 0 " + line);
    CHECK(unwired[2] == "broke 0 -");
    const Lines refused = lines_of("record.cases::breaks_in_its_bounds");
    REQUIRE(refused.size() == 4);
    CHECK(refused[1] == "eval 0 " + line);
    CHECK(refused[2] == "broke 0 run.end_and_length");
}

TEST_CASE("a run made as another is wired is recorded whole before it") {
    CHECK(lines_of("record.cases::one_in_another") ==
          Lines{"start 0", "eval 0 " + line, "cell 0 0 1", "ended 0", "eval 0 " + line, "ended 0",
                "passed 0"});
}

TEST_CASE("a recorded text is exact and in a fixed order") {
    CHECK(lines_of("record.cases::exact_texts") == Lines{"start 0",
                         "eval 0 " + line,
                         "cell 0 0 0.0",
                         "cell 0 1 -0.0",
                         "cell 0 2 0.1",
                         "cell 0 3 0.3333333333333333",
                         "cell 0 4 5e-324",
                         "cell 0 5 1e16",
                         "cell 0 6 nan",
                         "ended 0",
                         "eval 0 " + line,
                         R"(cell 0 0 "two\\nlines \\\\ \\"quoted\\"")",
                         "ended 0",
                         "eval 0 " + line,
                         "cell 0 0 delta<tuple<list<set<str>>, dict<i64, set<str>>>>(), holding "
                         R"(([["a", "b", "c", "d"], ["a", "b", "c", "d"]], )"
                         R"([-1: [], 10: ["a", "b", "c", "d"], 9: ["a", "b", "c", "d"]]))",
                         "ended 0",
                         "eval 0 " + line,
                         R"(cell 0 0 delta<test.structs::Quote>(bid: 1, removed: ["a", "b", "c", "d"]))",
                         "ended 0",
                         "passed 0"});
}

TEST_CASE("a result type with no text gives one cell") {
    CHECK(lines_of("record.cases::no_text") ==
          Lines{"start 0", "eval 0 " + line, "cell 0 0 ?", "ended 0", "passed 0"});
}

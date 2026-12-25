// Unit tests of the record of a test's runs (record.h), as the host writes it
// into its results file.
#include "structs_quote.h"

#include <hglrt/any.h>
#include <hglrt/collections.h>
#include <hglrt/parent_order.h>
#include <hglrt/record.h>

#include <doctest/doctest.h>

#include <array>
#include <chrono>
#include <filesystem>
#include <fstream>
#include <limits>
#include <memory>
#include <optional>
#include <source_location>
#include <stdexcept>
#include <string>
#include <string_view>
#include <tuple>
#include <utility>
#include <vector>

/// An abstract struct with no field, and two structs that inherit from it, as
/// the compiler writes them, but that the second has no name, and so no text.
namespace hglrt_record_test {
class Shape {
  public:
    struct of_ : hglrt::held_value {};
    template <class S>
    struct as_ final : hglrt::held_as<of_, S> {
        using hglrt::held_as<of_, S>::held_as;
        [[nodiscard]] std::shared_ptr<hglrt::held_value> copy_() const override {
            return std::make_shared<as_>(this->held_);
        }
    };

    Shape() = default;
    template <class S>
        requires hglrt::inherits<S, Shape>
    Shape(S value) : held_{std::make_shared<as_<S>>(std::move(value))} {}

    friend bool operator==(const Shape& lhs, const Shape& rhs) { return lhs.held_->equal_(*rhs.held_); }

    hglrt::shared_held<of_> held_;
};
struct Round {
    hglrt::i64 radius;
    friend bool operator==(const Round&, const Round&) = default;
};
struct Mute {
    hglrt::i64 radius;
    friend bool operator==(const Mute&, const Mute&) = default;
};
} // namespace hglrt_record_test

namespace r = hglrt_record_test;

template <>
struct hglrt::type_named<r::Shape> {
    static constexpr std::string_view name = "test.record::Shape";
};
template <>
struct hglrt::fields<r::Round> {
    static constexpr auto members = std::tuple{&r::Round::radius};
};
template <>
struct hglrt::type_named<r::Round> {
    static constexpr std::string_view name = "test.record::Round";
    static constexpr std::array<std::string_view, 1> fields{"radius"};
    static constexpr bool delta = false;
};
template <>
struct hglrt::parents<r::Round> {
    using type = std::tuple<r::Shape>;
};
template <>
struct hglrt::fields<r::Mute> {
    static constexpr auto members = std::tuple{&r::Mute::radius};
};
template <>
struct hglrt::parents<r::Mute> {
    using type = std::tuple<r::Shape>;
};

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
    (void)hglrt::testing::evaluate<i64>(entry_of<Counted>(Dense<i64>{7}), {.length = 0us}, Mode::real_time);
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
    [[maybe_unused]] friend bool operator==(const Silent&, const Silent&) = default;
};
static_assert(!hglrt::testing::detail::has_text<Silent, Silent>);
static_assert(!hglrt::testing::detail::has_text<hglrt::list<Silent>, hglrt::delta_t<hglrt::list<Silent>>>);
static_assert(!hglrt::testing::detail::has_text<hglrt::atomic_trace<Silent>, Silent>);
static_assert(hglrt::testing::detail::has_text<hglrt::atomic_trace<r::Round>, r::Round>);

/// A run whose result has no text.
void no_text() {
    hglrt::testing::statement(here);
    records<Silent>({Silent{1}, Silent{2}});
}

/// Values with no text in an `any`, alone and within other values, among some
/// that have one: only the program's run tells which is which.
void no_text_in_an_any() {
    hglrt::testing::statement(here);
    using hglrt::any;
    const any context{hgraph::ErrorContext{"m::f@1", "evaluate", start}};
    records<any>({any{i64{7}}, context, any{}, any{hglrt::list<any>{any{i64{7}}, context}}, any{str{"a"}}});
    using Boxes = hglrt::dict<str, any>;
    records<Boxes>({hglrt::delta_t<Boxes>{.updated = {{"a", context}, {"b", any{i64{7}}}}},
                    hglrt::delta_t<Boxes>{.updated = {{"b", any{i64{8}}}}}});
}
static_assert(hglrt::testing::detail::has_text<hglrt::any, hglrt::any>);

/// Values of an abstract struct, one of them a struct with no text.
void no_text_in_an_abstract_struct() {
    hglrt::testing::statement(here);
    records<r::Shape>({r::Round{1}, r::Mute{2}, r::Round{3}});
    records<hglrt::any>({hglrt::any{r::Shape{r::Mute{2}}}, hglrt::any{r::Shape{r::Round{3}}}});
}
static_assert(hglrt::testing::detail::has_text<r::Shape, r::Shape>);

/// Two publications of a T, `published`, with the value held at each, as an
/// eval keeps them.
template <class T>
void records_held(const std::vector<std::pair<hglrt::delta_t<T>, T>>& published) {
    Recording<T> trace{.start = start};
    trace.held.emplace();
    for (const auto& [delta, held] : published) {
        const hglrt::datetime at = start + 1us * static_cast<i64>(trace.entries.size());
        trace.entries.emplace_back(at, delta);
        trace.held->emplace_back(at, held);
    }
    hglrt::testing::detail::RunRecord record(true);
    hglrt::testing::detail::record_cells(record, trace);
    record.ended();
}

/// An atomic, whose delta is its value, and a nullable one, whose delta is not.
void atomics() {
    hglrt::testing::statement(here);
    records_held<hglrt::atomic_trace<r::Round>>({{r::Round{1}, {r::Round{1}}}});
    using Numbers = hglrt::list<i64>;
    records_held<hglrt::atomic_trace<Numbers>>({{{1, 2}, {{1, 2}}}, {{}, {{}}}});
    using Maybe = std::optional<Numbers>;
    using Change = hglrt::delta_t<hglrt::atomic_trace<Maybe>>;
    const Maybe one = Numbers{1};
    records_held<hglrt::atomic_trace<Maybe>>({{Change::of(one), {one}}, {Change::of(std::nullopt), {std::nullopt}}});
    using Scalar = std::optional<i64>;
    records<Scalar>({hglrt::delta_t<Scalar>::of(7), hglrt::delta_t<Scalar>::of(std::nullopt)});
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
    {"record.cases::no_text_in_an_any", &no_text_in_an_any},
    {"record.cases::no_text_in_an_abstract_struct", &no_text_in_an_abstract_struct},
    {"record.cases::atomics", &atomics},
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

TEST_CASE("a publication that holds a value with no text is a cell of its own") {
    CHECK(lines_of("record.cases::no_text_in_an_any") ==
          Lines{"start 0", "eval 0 " + line, "cell 0 0 7", "cell 0 1 ?", "cell 0 2 any()", "cell 0 3 ?",
                R"(cell 0 4 "a")", "ended 0", "eval 0 " + line, "cell 0 0 ?",
                R"(cell 0 1 delta<dict<str, any>>(updated: ["b": 8], removed: []))", "ended 0", "passed 0"});
    CHECK(lines_of("record.cases::no_text_in_an_abstract_struct") ==
          Lines{"start 0", "eval 0 " + line, "cell 0 0 test.record::Round(radius: 1)", "cell 0 1 ?",
                "cell 0 2 test.record::Round(radius: 3)", "ended 0", "eval 0 " + line, "cell 0 0 ?",
                "cell 0 1 test.record::Round(radius: 3)", "ended 0", "passed 0"});
    // A failure's words for one are what they were.
    CHECK(hglrt::text_of(r::Shape{r::Mute{2}}) == "a value");
}

TEST_CASE("an atomic's cell is its value once (TYPE-16)") {
    CHECK(lines_of("record.cases::atomics") ==
          Lines{"start 0", "eval 0 " + line, "cell 0 0 test.record::Round(radius: 1)", "ended 0",
                "eval 0 " + line, "cell 0 0 [1, 2]", "cell 0 1 []", "ended 0", "eval 0 " + line,
                "cell 0 0 delta<atomic<list<i64>?>>(value: [1]), holding [1]",
                "cell 0 1 delta<atomic<list<i64>?>>(), holding null", "ended 0", "eval 0 " + line, "cell 0 0 7",
                "cell 0 1 null", "ended 0", "passed 0"});
}

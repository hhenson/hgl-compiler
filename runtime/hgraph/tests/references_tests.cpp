// Unit tests of what a `ref` parameter designates (references.h), on nodes
// written by hand as the compiler writes them from their HGL, with hgraph's
// front end for generated code alone, each run in an hgraph graph in
// simulation. As core's END-10 has it, they check what an ordinary reader
// observes and what a node sees of its `ref` parameter. A separate input
// probe counts notifications from a pending dictionary entry.
#include "core_nodes.h"

#include <hgraph/types/subgraph_wiring.h>

#include <hglrt/capture.h>
#include <hglrt/control.h>
#include <hglrt/keyed.h>
#include <hglrt/list_endpoints.h>
#include <hglrt/references.h>
#include <hglrt/timing.h>

#include <doctest/doctest.h>
#include <hgraph/types/generated.h>
#include <hgraph/types/time_series/ts_input.h>
#include <hgraph/types/time_series/ts_input/target_link.h>

#include <chrono>
#include <optional>
#include <stdexcept>
#include <string>
#include <utility>
#include <vector>

namespace {

using hglrt::datetime;
using hglrt::i64;
using hglrt::testing::Dense;
using namespace std::chrono_literals;

using hglrt_test::start;

using hglrt_test::replayed;

/// What a node saw of its `ref` parameter in one evaluation.
struct Seen {
    datetime at;
    bool valid;
    bool designates;

    friend bool operator==(const Seen&, const Seen&) = default;
};

std::vector<Seen> present_seen;

/// `fn present(probe: i64, ref target: i64) { when modified(probe) { ... } }`:
/// what its `ref` parameter is, in each cycle the probe ticks.
struct Present {
    static constexpr auto name = "test::present";

    static void eval(hgraph::In<"probe", hgraph::TS<i64>> probe,
                     hgraph::In<"target", hgraph::REF<hgraph::TS<i64>>, hgraph::InputActivity::Passive,
                                hgraph::InputValidity::Unchecked>
                         target,
                     hgraph::DateTime now) {
        static_cast<void>(probe);
        present_seen.push_back(Seen{now, hglrt::fn_valid(target), !hglrt::designation(target).is_empty()});
    }
};

TEST_CASE("a `ref` parameter designates the connection it is given, whatever that holds (TIME-10)") {
    present_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        hgraph::wire<Present>(wiring, replayed(wiring, Dense<i64>{1, 1, 1}),
                              replayed(wiring, Dense<i64>{std::nullopt, std::nullopt, 7}));
    });
    // TIME-10: "a connection given to a `ref` parameter becomes the
    // designation of that connection's endpoint", and "`valid` of a `ref`
    // parameter is whether a reference is present, whatever the endpoint
    // it designates holds".
    CHECK(present_seen == std::vector<Seen>{
                              {start, true, true},
                              {start + 1us, true, true},
                              {start + 2us, true, true},
                          });
}

using Two = hgraph::TSL<hgraph::TS<i64>, 2>;

/// `Present` of a `ref whole: list<i64, 2>`.
struct PresentList {
    static constexpr auto name = "test::present_list";

    static void eval(hgraph::In<"probe", hgraph::TS<i64>> probe,
                     hgraph::In<"whole", hgraph::REF<Two>, hgraph::InputActivity::Passive,
                                hgraph::InputValidity::Unchecked>
                         whole,
                     hgraph::DateTime now) {
        static_cast<void>(probe);
        present_seen.push_back(Seen{now, hglrt::fn_valid(whole), !hglrt::designation(whole).is_empty()});
    }
};

/// The cycles in which a `ref whole: list<i64, 2>` was given a designation.
std::vector<datetime> designated_at;

struct Designations {
    static constexpr auto name = "test::designations";

    static void eval(hgraph::In<"whole", hgraph::REF<Two>, hgraph::InputValidity::Unchecked> whole,
                     hgraph::DateTime now) {
        if (hglrt::fn_modified(whole)) {
            designated_at.push_back(now);
        }
    }
};

TEST_CASE("a `ref` parameter designates a connection made of separate ones from the start "
          "(TIME-10, EXPR-9)") {
    present_seen.clear();
    designated_at.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        std::vector<hgraph::WiringPortRef> parts{
            replayed(wiring, Dense<i64>{std::nullopt, 7, std::nullopt}).erased(),
            replayed(wiring, Dense<i64>{std::nullopt, std::nullopt, 8}).erased()};
        const hgraph::Port<Two> whole{
            &wiring,
            hgraph::WiringPortRef::structural_source(hgraph::schema_descriptor<Two>::ts_meta(), std::move(parts))};
        const auto given = hglrt::designated(wiring, whole);
        CHECK(whole.erased().is_structural_source());
        CHECK_FALSE(given.erased().is_structural_source());
        // One with a single output is given as it is.
        CHECK(hglrt::designated(wiring, given).node() == given.node());
        hgraph::wire<PresentList>(wiring, replayed(wiring, Dense<i64>{1, 1, 1}), given);
        hgraph::wire<Designations>(wiring, given);
    });
    CHECK(present_seen == std::vector<Seen>{
                              {start, true, true},
                              {start + 1us, true, true},
                              {start + 2us, true, true},
                          });
    // A tick of a part is no new designation.
    CHECK(designated_at == std::vector<datetime>{start});
}

TEST_CASE("an element of a crossed list has one designation for all its readers (EXPR-7, FN-16)") {
    present_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        std::vector<hgraph::WiringPortRef> parts{replayed(wiring, Dense<i64>{7}).erased(),
                                                 replayed(wiring, Dense<i64>{8}).erased()};
        const hgraph::Port<Two> made{
            &wiring,
            hgraph::WiringPortRef::structural_source(hgraph::schema_descriptor<Two>::ts_meta(), std::move(parts))};
        const auto whole = hglrt::designated(wiring, made);
        const hglrt::CrossedPort crossed{wiring, whole, whole};
        const auto index = replayed(wiring, Dense<i64>{1});
        const auto element = hglrt::element_port(crossed.port(), index);
        const auto first = hglrt::designated(wiring, element);
        CHECK(first.node() != element.node());
        CHECK(hglrt::designated(wiring, element).node() == first.node());
        hgraph::wire<Present>(wiring, replayed(wiring, Dense<i64>{1, 1}), first);
    });
    CHECK(present_seen == std::vector<Seen>{{start, true, true}, {start + 1us, true, true}});
}

/// `fn sample(take: i64, ref target: i64) -> ref i64 { when modified(take) {
/// return target } }`.
struct Sample {
    static constexpr auto name = "test::sample";

    static void eval(hgraph::In<"take", hgraph::TS<i64>> take,
                     hgraph::In<"target", hgraph::REF<hgraph::TS<i64>>, hgraph::InputActivity::Passive,
                                hgraph::InputValidity::Unchecked>
                         target,
                     hgraph::Out<hgraph::REF<hgraph::TS<i64>>> out) {
        static_cast<void>(take);
        out.set(hglrt::designation(target));
    }
};

/// ERR-7, FN-16: probe the caller's designation through the two child
/// boundaries used for a restartable capture.
struct CapturedPresent {
    static void compose(hgraph::Wiring& wiring, hgraph::Port<hgraph::TS<i64>> probe,
                        hgraph::Port<hgraph::REF<hgraph::TS<i64>>> target) {
        hgraph::wire<Present>(wiring, probe, target.as<hgraph::TS<i64>>());
    }
};

struct SetOrClear {
    static constexpr auto name = "test::set_or_clear";

    static void eval(hgraph::In<"select", hgraph::TS<i64>> select,
                     hgraph::In<"target", hgraph::REF<hgraph::TS<i64>>, hgraph::InputActivity::Passive,
                                hgraph::InputValidity::Unchecked> target,
                     hgraph::Out<hgraph::REF<hgraph::TS<i64>>> out) {
        if (select.value() == 1) {
            out.set(hglrt::designation(target));
        } else {
            hglrt::fn_invalidate(out);
        }
    }
};

TEST_CASE("a capture sees absence, designation without payload and withdrawal (ERR-7, TIME-10)") {
    present_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto command = replayed(wiring, Dense<i64>{std::nullopt, 1, std::nullopt, 0});
        const auto payload = replayed(wiring, Dense<i64>{std::nullopt, std::nullopt, 7});
        const auto target = hgraph::wire<SetOrClear>(wiring, command, payload);
        const auto probe = replayed(wiring, Dense<i64>{1, 2, 3, 4});
        const auto boundary = hglrt::capture<CapturedPresent>(wiring, probe, target.as<hgraph::TS<i64>>());
        hglrt::keep(wiring, boundary);
    });
    CHECK(present_seen == std::vector<Seen>{{start, false, false},
                                           {start + 1us, true, true},
                                           {start + 2us, true, true},
                                           {start + 3us, false, false}});
}

/// `fn none(take: i64) -> ref i64`, whose result designates nothing in each
/// cycle `take` ticks.
struct None {
    static constexpr auto name = "test::none";

    static void eval(hgraph::In<"take", hgraph::TS<i64>> take,
                     hgraph::Out<hgraph::REF<hgraph::TS<i64>>> out) {
        static_cast<void>(take);
        out.set(hgraph::TimeSeriesReference::empty());
    }
};

TEST_CASE("a valid empty designation survives capture (TIME-10, ERR-8)") {
    present_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto probe = replayed(wiring, Dense<i64>{1, 2});
        const auto none = hgraph::wire<None>(wiring, replayed(wiring, Dense<i64>{std::nullopt, 1}));
        hglrt::keep(wiring, hglrt::capture<CapturedPresent>(wiring, probe, none.as<hgraph::TS<i64>>()));
    });
    CHECK(present_seen == std::vector<Seen>{{start, false, false}, {start + 1us, true, false}});
}

using Number = hgraph::TS<i64>;
using NumberRef = hgraph::REF<Number>;

struct ReplaceAndFail {
    static constexpr auto name = "test::replace_and_fail";

    static void eval(hgraph::In<"first", NumberRef> first, hgraph::In<"second", NumberRef> second,
                     hgraph::Out<NumberRef> out) {
        // TIME-7, ERR-8: the evaluation gives the last one as the failure leaves.
        hglrt::ReferenceEvaluation<decltype(out)> evaluation{out};
        evaluation.run([&](auto& held) {
            held.set(first.value());
            held.set(second.value());
            hglrt::fail(hglrt::codes::out_of_range, "after replacement");
        });
    }
};

struct CapturedReplacement {
    static constexpr bool returns_designation = true;

    static hgraph::Port<Number> compose(hgraph::Wiring& wiring, hgraph::Port<NumberRef> first,
                                        hgraph::Port<NumberRef> second) {
        const auto result = hgraph::wire<ReplaceAndFail>(wiring, first.as<Number>(), second.as<Number>());
        return hglrt::designating(wiring, result.as<Number>());
    }
};

struct CheckReplacement {
    static constexpr auto name = "test::check_replacement";
    inline static bool observed = false;

    static void eval(hgraph::In<"failure", hgraph::TS<hglrt::error>> failure,
                     hgraph::In<"held", NumberRef> held, hgraph::In<"expected", NumberRef> expected,
                     hgraph::DateTime now) {
        CHECK(now == start);
        CHECK(hglrt::checked_whole(failure).code == "numeric.out_of_range");
        CHECK(held.value() == expected.value());
        observed = true;
    }
};

TEST_CASE("a capture keeps the last of two designations written before failure (ERR-8, TIME-7)") {
    CheckReplacement::observed = false;
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto first = replayed(wiring, Dense<i64>{10});
        const auto second = replayed(wiring, Dense<i64>{20});
        const auto boundary = hglrt::capture<CapturedReplacement>(wiring, first, second);
        hgraph::wire<CheckReplacement>(wiring, hglrt::captured_error(boundary),
                                       hglrt::designated(wiring, hglrt::captured_value(boundary)), second);
    });
    CHECK(CheckReplacement::observed);
}

/// The writes of one evaluation of a `ref` result: 1 the first input, 2 the first
/// and then the second, 3 the second and then the first, 4 the first and then a
/// clear, 5 a clear and then the first, which fails.
struct HeldDesignations {
    static constexpr auto name = "test::held_designations";

    static void eval(hgraph::In<"command", hgraph::TS<i64>> command,
                     hgraph::In<"first", NumberRef, hgraph::InputActivity::Passive> first,
                     hgraph::In<"second", NumberRef, hgraph::InputActivity::Passive> second,
                     hgraph::Out<NumberRef> out) {
        const i64 step = command.value();
        const bool held_before = out.valid();
        const auto written_before = hglrt::fn_last_modified(out);
        hglrt::ReferenceEvaluation<decltype(out)> evaluation{out};
        const auto handlers = [&](auto& held) {
            CHECK(hglrt::fn_valid(held) == held_before);
            if (step == 5) {
                hglrt::fn_invalidate(held);
                CHECK_FALSE(hglrt::fn_valid(held));
                held.set(first.value());
            }
            held.set(step == 3 ? second.value() : first.value());
            CHECK(hglrt::fn_valid(held));
            // TIME-7: nothing reaches hgraph before the handlers have ended.
            CHECK_FALSE(out.modified());
            if (step == 2 || step == 3) {
                held.set(step == 2 ? second.value() : first.value());
            }
            if (step == 4) {
                hglrt::fn_invalidate(held);
                CHECK_FALSE(hglrt::fn_valid(held));
            }
            CHECK(held.last_modified() == written_before);
        };
        if (step == 5) {
            CHECK_THROWS_AS(evaluation.run(handlers), hglrt::Failure);
        } else {
            evaluation.run(handlers);
        }
        CHECK(out.valid() == (step < 4));
    }
};

/// Each wake of a `ref` follower: whether a designation or its loss made it.
std::vector<std::pair<datetime, bool>> followed;

struct FollowDesignation {
    static constexpr auto name = "test::follow_designation";

    static void eval(hgraph::In<"target", NumberRef, hgraph::InputValidity::Unchecked> target, hgraph::DateTime now) {
        followed.emplace_back(now, hglrt::fn_modified(target));
    }
};

TEST_CASE("an evaluation publishes the last of its designations once, and a repeat not at all "
          "(TIME-7, TIME-10, END-4, END-5)") {
    followed.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto first = replayed(wiring, Dense<i64>{10});
        const auto second = replayed(wiring, Dense<i64>{20});
        const auto command = replayed(wiring, Dense<i64>{1, 3, 2, 2, 4, 4, 1, 5});
        const auto result = hgraph::wire<HeldDesignations>(wiring, command, first, second);
        hgraph::wire<FollowDesignation>(wiring, result);
    });
    CHECK(followed == std::vector<std::pair<datetime, bool>>{{start, true},
                                                            {start + 2us, true},
                                                            {start + 4us, false},
                                                            {start + 6us, true},
                                                            {start + 7us, false}});
}

/// A result that counts what reaches hgraph, and holds the last designation.
struct CountedReference {
    using schema = NumberRef;

    struct Held {
        const hgraph::TimeSeriesReference& reference;

        template <class T>
        const T& checked_as() const {
            return reference;
        }
    };

    mutable int writes{};
    mutable int clears{};
    mutable std::optional<hgraph::TimeSeriesReference> held{};

    bool valid() const { return held.has_value(); }
    Held value() const { return {*held}; }
    void set(const hgraph::TimeSeriesReference& reference) const {
        ++writes;
        held = reference;
    }
    int evaluation_time() const { return 0; }
    const CountedReference& begin_mutation(int) const { return *this; }
    void invalidate() const {
        ++clears;
        held.reset();
    }
};

struct CountDesignations {
    static constexpr auto name = "test::count_designations";
    inline static bool observed = false;

    static void eval(hgraph::In<"first", NumberRef> first, hgraph::In<"second", NumberRef> second) {
        using Reference = hgraph::TimeSeriesReference;
        struct Failed {};
        const Reference a = first.value();
        const Reference b = second.value();
        const Reference none = Reference::empty();
        const CountedReference output;
        const auto write = [&output](const std::vector<Reference>& references, bool fails = false) {
            hglrt::ReferenceEvaluation<CountedReference>{output}.run([&](auto& held) {
                const int before = output.writes;
                for (const auto& reference : references) {
                    held.set(reference);
                }
                CHECK(output.writes == before);
                if (fails) {
                    throw Failed{};
                }
            });
        };
        const auto clear = [&output, &b] {
            hglrt::ReferenceEvaluation<CountedReference>{output}.run([&](auto& held) {
                held.set(b);
                hglrt::fn_invalidate(held);
            });
        };
        clear();
        CHECK(output.writes == 0);
        CHECK(output.clears == 0);
        write({b, a});
        CHECK(output.writes == 1);
        write({b, a});
        write({a, a});
        CHECK_THROWS_AS(write({b, a}, true), Failed);
        CHECK(output.writes == 1);
        CHECK_THROWS_AS(write({a, b}, true), Failed);
        CHECK(output.writes == 2);
        CHECK(*output.held == b);
        // TIME-10: the empty designation is present, and its repeat is no write.
        write({a, none});
        CHECK(output.writes == 3);
        CHECK(output.valid());
        write({a, none});
        CHECK(output.writes == 3);
        clear();
        clear();
        CHECK(output.writes == 3);
        CHECK(output.clears == 1);
        observed = true;
    }
};

TEST_CASE("an evaluation gives hgraph one write where the designation changed, and none where it "
          "did not (TIME-7, TIME-10, END-5, ERR-8)") {
    CountDesignations::observed = false;
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        // Two endpoints of one value: the endpoint is what counts. Equal
        // traces would be one node (FN-3), so the second ticks again.
        const auto first = replayed(wiring, Dense<i64>{10});
        const auto second = replayed(wiring, Dense<i64>{10, std::nullopt, 30});
        hgraph::wire<CountDesignations>(wiring, first, second);
    });
    CHECK(CountDesignations::observed);
}

TEST_CASE("a refresh runs where a failure leaves, which stays the one reported (ERR-8, ERR-17)") {
    int refreshed = 0;
    const auto failing = [&refreshed](bool refresh_fails) {
        const auto refresh = hglrt::after_eval([&refreshed, refresh_fails] {
            ++refreshed;
            if (refresh_fails) {
                throw std::logic_error{"the refresh"};
            }
        });
        throw std::runtime_error{"the handler"};
    };
    CHECK_THROWS_AS(failing(false), std::runtime_error);
    CHECK_THROWS_AS(failing(true), std::runtime_error);
    CHECK(refreshed == 2);
}

TEST_CASE("an ordinary reader of a `ref` result observes the endpoint it designates (FN-16, TIME-10)") {
    const hglrt::testing::Recording<i64> recorded =
        hglrt::testing::evaluate<i64>([](hgraph::Wiring& wiring, datetime) {
            auto designated = replayed(wiring, Dense<i64>{std::nullopt, 5, std::nullopt, 6});
            auto sampled = hgraph::wire<Sample>(wiring, replayed(wiring, Dense<i64>{1}), designated);
            hgraph::wire<hglrt_test::Record>(wiring, sampled.as<hgraph::TS<i64>>(),
                                             hglrt::str{hglrt::testing::run_output});
        });
    // TIME-10: the reader "observes the endpoint designated as if wired to
    // it: it is valid where that endpoint is, and ticks where that endpoint
    // publishes".
    CHECK(hglrt::testing::same(recorded, Dense<i64>{std::nullopt, 5, std::nullopt, 6}));
}

TEST_CASE("a `ref` parameter given a result that designates nothing designates nothing (FN-16)") {
    present_seen.clear();
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        auto nothing = hgraph::wire<None>(wiring, replayed(wiring, Dense<i64>{1}));
        hgraph::wire<Present>(wiring, replayed(wiring, Dense<i64>{1, 1}), nothing.as<hgraph::TS<i64>>());
    });
    CHECK(present_seen.size() == 2);
    for (const Seen& seen : present_seen) {
        CHECK_FALSE(seen.designates);
    }
}

/// `fn route(idx: i64, items: list<i64, 2>) -> ref i64 { when modified(idx)
/// { return items[idx] } }`, each position followed through a `REF` input
/// of its own.
struct Route {
    static constexpr auto name = "test::route";

    static void eval(hgraph::In<"idx", hgraph::TS<i64>> idx,
                     hgraph::In<"first", hgraph::REF<hgraph::TS<i64>>, hgraph::InputActivity::Passive,
                                hgraph::InputValidity::Unchecked>
                         first,
                     hgraph::In<"second", hgraph::REF<hgraph::TS<i64>>, hgraph::InputActivity::Passive,
                                hgraph::InputValidity::Unchecked>
                         second,
                     hgraph::Out<hgraph::REF<hgraph::TS<i64>>> out) {
        const i64 position = hglrt::designated_position(idx.value(), 2);
        out.set(hglrt::designation_of(position, first, second));
    }
};

TEST_CASE("a position designated names its own input, and one outside fails (FN-16, EXPR-3, EXPR-7)") {
    const hglrt::testing::Recording<i64> recorded =
        hglrt::testing::evaluate<i64>([](hgraph::Wiring& wiring, datetime) {
            auto routed = hgraph::wire<Route>(wiring, replayed(wiring, Dense<i64>{-1, std::nullopt, -2}),
                                              replayed(wiring, Dense<i64>{10, 11, std::nullopt}),
                                              replayed(wiring, Dense<i64>{20, 21, std::nullopt}));
            hgraph::wire<hglrt_test::Record>(wiring, routed.as<hgraph::TS<i64>>(),
                                             hglrt::str{hglrt::testing::run_output});
        });
    // The reader observes the second position, then the first, which it
    // ticks with the value it holds (TIME-10).
    CHECK(hglrt::testing::same(recorded, Dense<i64>{20, 21, 11}));
    CHECK(hglrt::designated_position(1, 2) == 1);
    for (const i64 outside : {i64{2}, i64{-3}}) {
        std::optional<std::string> code;
        try {
            (void)hglrt::designated_position(outside, 2);
        } catch (const hglrt::Failure& failure) {
            code = failure.error().code;
        }
        CHECK(code == "value.index_out_of_range");
    }
}

using BookSchema = hgraph::TSD<hglrt::str, hgraph::TS<i64>>;
using BookDelta = hglrt::dict_delta<hglrt::str, i64>;

/// `fn write_book(command: i64) -> dict<str, i64>`: 1 `A: 7`, 2 `B: 20`, 3
/// `A: 8`, 4 the removal of B, 5 `B: 22`, 6 `C: 30`.
struct WriteBook {
    static constexpr auto name = "test::write_book";

    static void eval(hgraph::In<"command", hgraph::TS<i64>> command, hgraph::Out<BookSchema> out) {
        switch (command.value()) {
        case 1:
            hglrt::publish(out, BookDelta{{{"A", 7}}, {}});
            break;
        case 2:
            hglrt::publish(out, BookDelta{{{"B", 20}}, {}});
            break;
        case 3:
            hglrt::publish(out, BookDelta{{{"A", 8}}, {}});
            break;
        case 4:
            hglrt::publish(out, BookDelta{{}, {"B"}});
            break;
        case 5:
            hglrt::publish(out, BookDelta{{{"B", 22}}, {}});
            break;
        case 6:
            hglrt::publish(out, BookDelta{{{"C", 30}}, {}});
            break;
        default:
            break;
        }
    }
};

/// `if on_second { return second } return first`, which samples.
struct PickReference {
    static constexpr auto name = "test::pick_reference";

    static void eval(hgraph::In<"on_second", hgraph::TS<i64>> on_second,
                     hgraph::In<"first", NumberRef, hgraph::InputActivity::Passive> first,
                     hgraph::In<"second", NumberRef, hgraph::InputActivity::Passive> second,
                     hgraph::Out<NumberRef> out) {
        out.set(on_second.value() == 1 ? second.value() : first.value());
    }
};

/// The input followed after each evaluation that a command woke.
std::vector<i64> kept_bindings;

/// 1 follows `live` and 2 samples it. 3 and 4 write `other` first, then do as
/// 1 and 2 do, and fail. The node itself catches the failure and lives on, so
/// that no fresh part writes the binding again.
struct KeptBinding {
    static constexpr auto name = "test::kept_binding";

    static void start(hgraph::State<i64> state) { state.set(i64{-1}); }

    static void eval(hgraph::In<"command", hgraph::TS<i64>> command, hgraph::In<"live", NumberRef> live,
                     hgraph::In<"other", NumberRef, hgraph::InputActivity::Passive> other,
                     hgraph::State<i64> state, hgraph::Out<NumberRef> out) {
        const bool woken = hglrt::ticked(command);
        const i64 step = woken ? command.value() : 0;
        bool failed = false;
        try {
            hglrt::FollowedInput designates{state.modify()};
            const auto refresh = hglrt::after_eval([&] {
                if (!designates.written() && designates == 0 && hglrt::ticked(live)) {
                    hglrt::publish_designation(out, hglrt::designation(live));
                }
            });
            hglrt::ReferenceEvaluation<decltype(out)> evaluation{out};
            evaluation.run([&](auto& held) {
                if (step == 0) {
                    return;
                }
                if (step > 2) {
                    designates = -1;
                    held.set(other.value());
                }
                designates = step % 2 == 1 ? 0 : -1;
                held.set(live.value());
                if (step > 2) {
                    hglrt::fail(hglrt::codes::out_of_range, "after the repeat");
                }
            });
        } catch (const hglrt::Failure&) {
            failed = true;
        }
        CHECK(failed == (step > 2));
        if (woken) {
            kept_bindings.push_back(state.modify());
        }
    }
};

TEST_CASE("a failure after a repeat keeps the binding written last (ERR-8, FN-16, TIME-7)") {
    // Both name the first input until the selector moves to the second at 2.
    const auto run = [](i64 before, i64 failing) {
        kept_bindings.clear();
        return hglrt::testing::evaluate<i64>([&](hgraph::Wiring& wiring, datetime) {
            const auto first = replayed(wiring, Dense<i64>{7, std::nullopt, std::nullopt, 8, std::nullopt, 9});
            const auto second = replayed(wiring, Dense<i64>{4, std::nullopt, std::nullopt, std::nullopt, 5});
            const auto live = hgraph::wire<PickReference>(
                wiring, replayed(wiring, Dense<i64>{0, std::nullopt, 1}), first, second);
            const auto kept = hgraph::wire<KeptBinding>(wiring, replayed(wiring, Dense<i64>{before, failing}),
                                                        live.as<Number>(), second);
            hgraph::wire<hglrt_test::Record>(wiring, kept.as<Number>(), hglrt::str{hglrt::testing::run_output});
        });
    };
    const auto sampled = run(1, 4);
    CHECK(kept_bindings == std::vector<i64>{0, -1});
    CHECK(hglrt::testing::same(sampled, Dense<i64>{7, std::nullopt, std::nullopt, 8, std::nullopt, 9}));
    const auto followed_last = run(2, 3);
    CHECK(kept_bindings == std::vector<i64>{-1, 0});
    CHECK(hglrt::testing::same(followed_last, Dense<i64>{7, std::nullopt, 4, std::nullopt, 5}));
}

/// `fn key_of(command: i64) -> str`: 1 `"A"`, 2 `"B"`, 3 `"C"`.
struct KeyOf {
    static constexpr auto name = "test::key_of";

    static void eval(hgraph::In<"command", hgraph::TS<i64>> command,
                     hgraph::Out<hgraph::TS<hglrt::str>> out) {
        out.set(hglrt::str(1, static_cast<char>('A' + command.value() - 1)));
    }
};

/// `book[key]` of a graph, as the compiler writes it.
struct Selected {
    static constexpr auto name = "test::selected";

    static void start(hgraph::State<hglrt::EntryWatch> state) { state.set(hglrt::EntryWatch{}); }

    static void eval(hgraph::In<"dictionary", BookSchema, hgraph::InputActivity::Structural,
                                hgraph::InputValidity::Unchecked>
                         dictionary,
                     hgraph::In<"key", hgraph::TS<hglrt::str>, hgraph::InputValidity::Unchecked> key,
                     hgraph::State<hglrt::EntryWatch> state,
                     hgraph::Out<hgraph::REF<hgraph::TS<i64>>> out) {
        hglrt::select_entry(dictionary, key, state.modify(), out);
    }
};

TEST_CASE("an entry selected by key is what its reader observes (EXPR-7, TIME-10, TIME-1)") {
    const hglrt::testing::Recording<i64> recorded =
        hglrt::testing::evaluate<i64>([](hgraph::Wiring& wiring, datetime) {
            auto book = hgraph::wire<WriteBook>(
                wiring, replayed(wiring, Dense<i64>{1, 2, std::nullopt, 3, 4, 5, std::nullopt, 6}));
            auto key = hgraph::wire<KeyOf>(
                wiring, replayed(wiring, Dense<i64>{1, std::nullopt, 2, std::nullopt, std::nullopt,
                                                    std::nullopt, 3, std::nullopt}));
            auto selected = hgraph::wire<Selected>(wiring, book, key);
            hgraph::wire<hglrt_test::Record>(wiring, selected.as<hgraph::TS<i64>>(),
                                             hglrt::str{hglrt::testing::run_output});
        });
    // A: 7 read; B: 20 silent; the key names B, which holds 20; A: 8
    // silent; B removed, and the reader not valid; B: 22 added, read; the
    // key names C, which the book lacks; C: 30 added, read.
    CHECK(hglrt::testing::same(
        recorded, Dense<i64>{7, std::nullopt, 20, std::nullopt, std::nullopt, 22, std::nullopt, 30}));
}

// TIME-10, IDX-6: a forwarding slot can exist before its target binds.
// Output ticks alone cannot tell whether either subscription leaked.
TEST_CASE("losing a dictionary key retires both watches until recovery") {
    using Price = hgraph::TS<i64>;
    const auto* price = hgraph::schema_descriptor<Price>::ts_meta();
    const auto* book = hgraph::schema_descriptor<hgraph::TSD<i64, Price>>::ts_meta();
    struct Notifications : hgraph::Notifiable {
        int count{};
        void notify(datetime) override { ++count; }
    } wakes;
    hgraph::TSOutput seller{price};
    hgraph::TSOutput entries{hgraph::TSEndpointSchema::non_peered_dict(
        book, hgraph::TSEndpointSchema::peered(price))};
    hgraph::TSOutput result{hgraph::schema_descriptor<hgraph::REF<Price>>::ts_meta()};
    hgraph::TSInput input{hgraph::TSInputBuilderFactory::checked_builder_for(
        *book, hgraph::TSEndpointSchema::peered(book))};
    const hgraph::Value first{i64{1}}, other{i64{2}};
    {
        auto writer = seller.view(start).begin_mutation(start);
        REQUIRE(writer.copy_value_from(hgraph::Value{i64{7}}.view()));
    }
    const auto add = [&](datetime now, const hgraph::Value& key) {
        auto view = entries.view(now);
        auto mutation = view.as_dict().begin_mutation(now);
        return mutation.at(key.view()).child_id();
    };
    const auto remove = [&](datetime now, const hgraph::Value& key) {
        auto view = entries.view(now);
        auto mutation = view.as_dict().begin_mutation(now);
        REQUIRE(mutation.erase(key.view()));
    };
    const auto bind = [&](datetime now, const hgraph::Value& key) {
        auto view = entries.view(now);
        view.as_dict().at(key.view()).bind_forwarding_target(seller.view(now));
    };
    hglrt::EntryWatch pending;
    const auto select = [&](datetime now, const hgraph::ValueView& key) {
        hgraph::TSDInputView dictionary{input.view(&wakes, now)};
        hgraph::Out<hgraph::REF<Price>> out{result.view(now), now};
        hglrt::detail::select_entry<i64>(dictionary, key, pending, out);
        REQUIRE(out.valid());
        return out.value().checked_as<hgraph::TimeSeriesReference>().is_empty();
    };

    const auto slot = add(start, first);
    input.view(&wakes, start).bind_output(entries.view(start));
    REQUIRE(select(start, first.view()));
    REQUIRE(pending.key.has_value());
    CHECK(pending.key->view().checked_as<i64>() == 1);
    const auto disconnect = [&] {
        REQUIRE(select(start + 1us, {}));
        CHECK_FALSE(pending.key.has_value());
        wakes.count = 0;
    };
    SUBCASE("the former child binds while disconnected") {
        disconnect();
        bind(start + 2us, first);
        CHECK(wakes.count == 0);
        CHECK_FALSE(select(start + 3us, first.view()));
    }
    SUBCASE("rebinding hides the pending slot when the key is lost") {
        hgraph::TSOutput empty{book};
        input.view(&wakes, start + 1us).bind_output(empty.view(start + 1us));
        disconnect();
        input.view(&wakes, start + 2us).bind_output(entries.view(start + 2us));
        bind(start + 3us, first);
        CHECK(wakes.count == 0);
        CHECK_FALSE(select(start + 4us, first.view()));
    }
    SUBCASE("a different key reuses the watched slot before the next selection") {
        remove(start + 1us, first);
        REQUIRE(add(start + 2us, other) == slot);
        REQUIRE(select(start + 2us, other.view()));
        REQUIRE(pending.key.has_value());
        CHECK(pending.key->view().checked_as<i64>() == 2);

        const hgraph::Value absent{i64{3}};
        REQUIRE(select(start + 3us, absent.view()));
        CHECK_FALSE(pending.key.has_value());
        wakes.count = 0;
        bind(start + 4us, other);
        CHECK(wakes.count == 0);
        CHECK_FALSE(select(start + 5us, other.view()));
    }
    SUBCASE("a different key reuses the slot while disconnected") {
        disconnect();
        remove(start + 2us, first);
        REQUIRE(add(start + 3us, other) == slot);
        bind(start + 4us, other);
        CHECK(wakes.count == 0);
        CHECK_FALSE(select(start + 5us, other.view()));
        wakes.count = 0;
        remove(start + 6us, other);
        CHECK(wakes.count == 1);
    }
    SUBCASE("recovering before the child binds restores the watch") {
        disconnect();
        CHECK(select(start + 2us, first.view()));
        REQUIRE(pending.key.has_value());
        CHECK(pending.key->view().checked_as<i64>() == 1);
        wakes.count = 0;
        bind(start + 3us, first);
        CHECK(wakes.count == 1);
        CHECK_FALSE(select(start + 4us, first.view()));
        CHECK_FALSE(pending.key.has_value());
    }
}

/// A source, an output that forwards to it as a selection's result does, and a reader
/// of that output, with no graph and no node of the library's.
template <class S>
struct Relayed {
    struct Quiet : hgraph::Notifiable {
        void notify(datetime) override {}
    };

    const hgraph::TSValueTypeMetaData* schema = hgraph::schema_descriptor<S>::ts_meta();
    Quiet quiet;
    hgraph::TSOutput source{schema};
    hgraph::TSOutput relay{hgraph::TSEndpointSchema::peered(schema)};
    hgraph::TSInput input{
        hgraph::TSInputBuilderFactory::checked_builder_for(*schema, hgraph::TSEndpointSchema::peered(schema))};

    Relayed() { input.view(&quiet, start).bind_output(relay.view(start)); }
    /// With a source of the form `made`, as one whose entries follow outputs of their own.
    explicit Relayed(const hgraph::TSEndpointSchema& made) : source{made} {
        input.view(&quiet, start).bind_output(relay.view(start));
    }

    void select(datetime now) { relay.view(now).bind_forwarding_target_sampled(source.view(now)); }
    [[nodiscard]] hgraph::TSInputView reader(datetime now) { return input.view(&quiet, now); }
    [[nodiscard]] auto delta(datetime now) {
        return hglrt::endpoint_read<S>::delta(hgraph::In<"value", S>{reader(now)});
    }
};

using Ids = hglrt::set<i64>;
using IdsSchema = hgraph::TSS<i64>;

void publish_ids(Relayed<IdsSchema>& sets, datetime now, const Ids& ids) {
    const auto view = sets.source.view(now);
    const auto written = hglrt::keyed_form<IdsSchema>::whole(ids);
    REQUIRE(view.as_set().begin_mutation(now).copy_value_from(written.view()));
}

/// What hgraph itself calls added for the reader.
Ids added_by_hgraph(Relayed<IdsSchema>& sets, datetime now) {
    const auto view = sets.reader(now);
    const auto members = view.as_set();
    Ids added;
    for (const auto& member : members.added()) {
        added.insert(hglrt::keyed_detail::key_of<i64>(member));
    }
    return added;
}

// hgl-compiler#4911: which side reports the members again. The first two cases are
// hgraph's alone, and show why the library needs a mark of its own.
TEST_CASE("hgraph's second sample of a set reads as its first (CTRL-13.3)") {
    const auto next = start + 1us;
    Relayed<IdsSchema> held;
    publish_ids(held, start, {1, 2});
    held.select(start);
    REQUIRE(added_by_hgraph(held, start) == Ids{1, 2});

    SUBCASE("hgraph gives each member as added") {
        REQUIRE(held.relay.view(next).resample_forwarding_target());
        CHECK(added_by_hgraph(held, next) == Ids{1, 2});
        CHECK(held.delta(next) == hglrt::set_delta<i64>{{1, 2}, {}});
    }
    SUBCASE("hgraph's record is the one of a first source") {
        Relayed<IdsSchema> fresh;
        publish_ids(fresh, start, {1, 2});
        fresh.select(next);
        REQUIRE(held.relay.view(next).resample_forwarding_target());
        for (auto* sets : {&held, &fresh}) {
            const auto shown = sets->reader(next).input_data_view();
            const auto* link = hgraph::detail::target_link_storage(shown);
            REQUIRE(link != nullptr);
            CHECK(link->structural_transition_time() == next);
            CHECK(link->last_sample_time == next);
            CHECK_FALSE(link->previous_target_output().bound());
            CHECK_FALSE(link->state()->producer_notified);
        }
    }
    SUBCASE("the library's mark tells them apart") {
        hglrt::detail::note_held(held.relay.view(next));
        REQUIRE(held.relay.view(next).resample_forwarding_target());
        CHECK(added_by_hgraph(held, next) == Ids{1, 2});
        CHECK(held.delta(next) == hglrt::set_delta<i64>{});
    }
    SUBCASE("a source given in the cycle is not marked") {
        Relayed<IdsSchema> fresh;
        publish_ids(fresh, start, {1, 2});
        fresh.select(next);
        hglrt::detail::note_held(fresh.relay.view(next));
        REQUIRE(fresh.relay.view(next).resample_forwarding_target());
        CHECK(fresh.delta(next) == hglrt::set_delta<i64>{{1, 2}, {}});
    }
}

// CTRL-13.1, TYPE-16c: hgraph can publish a set with no change, which the library's
// own writers leave out. Its time is then no sign that the entry is new.
TEST_CASE("an entry published again with the set it held has no update in a second sample") {
    using Rows = hgraph::TSD<i64, IdsSchema>;
    const auto next = start + 1us;
    Relayed<Rows> rows;
    const auto put = [&](datetime now, i64 key, const Ids& ids) {
        const auto view = rows.source.view(now);
        const hgraph::Value name{key};
        const auto written = hglrt::keyed_form<IdsSchema>::whole(ids);
        view.as_dict().begin_mutation(now).set(name.view(), written.view());
    };
    const auto publish_again = [&](i64 key) {
        const auto view = rows.source.view(next);
        const hgraph::Value name{key};
        const auto entry = view.as_dict().at(name.view());
        entry.as_set().begin_mutation(next).touch();
        REQUIRE(entry.last_modified_time() == next);
    };
    put(start, 1, {1, 2});
    put(start, 2, {});
    {
        // A key with no value yet.
        const auto view = rows.source.view(start);
        const hgraph::Value name{i64{4}};
        auto writing = view.as_dict().begin_mutation(start);
        REQUIRE_FALSE(writing.at(name.view()).has_current_value());
    }
    rows.select(start);
    publish_again(1);
    publish_again(2);
    put(next, 3, {});
    put(next, 4, {});
    {
        // hgraph marks the first value of a key that was there, and not the key.
        const auto view = rows.source.view(next);
        const auto entries = view.data_view().as_dict();
        const hgraph::Value name{i64{4}};
        const auto slot = entries.find_slot(name.view());
        CHECK(entries.slot_added(slot));
        CHECK_FALSE(entries.membership_slot_added(slot));
    }
    hglrt::detail::note_held(rows.relay.view(next));
    REQUIRE(rows.relay.view(next).resample_forwarding_target());

    // 1 and 2 were held. 3 is a new key and 4 has its first value. Each is an
    // update though it is empty.
    const auto change = rows.delta(next);
    CHECK(change.updated.size() == 2);
    CHECK(change.updated.contains(3));
    CHECK(change.updated.contains(4));
    CHECK(change.removed.empty());
}

// CTRL-13.1: a map's result is a dictionary whose entries each follow an output.
TEST_CASE("an entry with a source of its own is measured by what it held in a second sample") {
    using Rows = hgraph::TSD<i64, IdsSchema>;
    const auto next = start + 1us;
    const auto* ids = hgraph::schema_descriptor<IdsSchema>::ts_meta();
    hgraph::TSOutput held{ids};
    hgraph::TSOutput late{ids};
    hgraph::TSOutput left{ids};
    hgraph::TSOutput taken{ids};
    Relayed<Rows> rows{hgraph::TSEndpointSchema::non_peered_dict(hgraph::schema_descriptor<Rows>::ts_meta(),
                                                                 hgraph::TSEndpointSchema::peered(ids))};
    const auto publish = [](hgraph::TSOutput& output, datetime now, const Ids& members) {
        const auto view = output.view(now);
        const auto written = hglrt::keyed_form<IdsSchema>::whole(members);
        static_cast<void>(view.as_set().begin_mutation(now).copy_value_from(written.view()));
    };
    const auto follow = [&](datetime now, i64 key, hgraph::TSOutput& output) {
        const hgraph::Value name{key};
        const auto view = rows.source.view(now);
        {
            auto writing = view.as_dict().begin_mutation(now);
            static_cast<void>(writing.at(name.view()));
        }
        view.as_dict().at(name.view()).bind_forwarding_target_sampled(output.view(now));
    };
    publish(held, start, {1, 2});
    publish(left, start, {1, 2});
    publish(taken, start, {1, 3});
    follow(start, 1, held);
    follow(start, 2, late);
    follow(start, 3, left);
    rows.select(start);

    // The source of 1 publishes again with no change. The one of 2 publishes for the
    // first time. 3 moves to another source, and 4 is new and follows the one of 1.
    auto held_next = held.view(next);
    held_next.as_set().begin_mutation(next).touch();
    publish(late, next, {});
    follow(next, 3, taken);
    follow(next, 4, held);
    hglrt::detail::note_held(rows.relay.view(next));
    REQUIRE(rows.relay.view(next).resample_forwarding_target());

    const auto change = rows.delta(next);
    CHECK_FALSE(change.updated.contains(1));
    REQUIRE(change.updated.contains(2));
    CHECK(change.updated.at(2) == hglrt::set_delta<i64>{});
    REQUIRE(change.updated.contains(3));
    CHECK(change.updated.at(3) == hglrt::set_delta<i64>{{3}, {2}});
    REQUIRE(change.updated.contains(4));
    CHECK(change.updated.at(4) == hglrt::set_delta<i64>{{1, 2}, {}});
    CHECK(change.removed.empty());
}

// CTRL-13.1, TYPE-16c: the position was in range before it held a value.
TEST_CASE("a second sample loses the first empty set at an existing list position (#4991)") {
    using Rows = hgraph::TSL<IdsSchema>;
    const auto next = start + 1us;
    Relayed<Rows> rows;
    const auto publish_empty = [&](datetime now, std::size_t index) {
        const auto part = rows.source.view(now).indexed_child_at(index);
        const auto empty = hglrt::keyed_form<IdsSchema>::whole(Ids{});
        REQUIRE(part.as_set().begin_mutation(now).copy_value_from(empty.view()));
    };
    auto source = rows.source.view(start);
    source.as_list().resize(2);
    publish_empty(start, 0);
    rows.select(start);
    REQUIRE(rows.delta(start).updated.contains(0));
    REQUIRE_FALSE(rows.reader(start).indexed_child_at(1).valid());

    publish_empty(next, 1);
    REQUIRE(rows.reader(next).indexed_child_at(1).valid());
    hglrt::detail::note_held(rows.relay.view(next));
    REQUIRE(rows.relay.view(next).resample_forwarding_target());

    // The first value should give an update with an empty delta.
    const auto change = rows.delta(next);
    CHECK(change.updated.empty());
    CHECK(change.removed.empty());
    CHECK_FALSE(change.size_modified.has_value());
}

// CTRL-13.1, TYPE-16c: a list position can follow the output of a map child.
TEST_CASE("a second sample repeats an unchanged set that a list position follows (#4991)") {
    using Rows = hgraph::TSL<IdsSchema>;
    const auto next = start + 1us;
    const auto* ids = hgraph::schema_descriptor<IdsSchema>::ts_meta();
    hgraph::TSOutput held{ids};
    Relayed<Rows> rows{hgraph::TSEndpointSchema::non_peered_list(
        hgraph::schema_descriptor<Rows>::ts_meta(), hgraph::TSEndpointSchema::peered(ids))};
    const auto value = hglrt::keyed_form<IdsSchema>::whole(Ids{1, 2});
    auto held_start = held.view(start);
    REQUIRE(held_start.as_set().begin_mutation(start).copy_value_from(value.view()));
    auto source = rows.source.view(start);
    source.as_list().resize(1);
    rows.source.view(start).indexed_child_at(0).bind_forwarding_target_sampled(held.view(start));
    rows.select(start);
    REQUIRE(rows.delta(start).updated.contains(0));

    auto held_next = held.view(next);
    held_next.as_set().begin_mutation(next).touch();
    REQUIRE(rows.reader(next).indexed_child_at(0).last_modified_time() == next);
    hglrt::detail::note_held(rows.relay.view(next));
    REQUIRE(rows.relay.view(next).resample_forwarding_target());

    // This position held the same set before the cycle and should be omitted.
    const auto change = rows.delta(next);
    REQUIRE(change.updated.size() == 1);
    REQUIRE(change.updated.contains(0));
    CHECK(change.updated.at(0) == hglrt::set_delta<i64>{});
    CHECK(change.removed.empty());
    CHECK_FALSE(change.size_modified.has_value());
}

/// A growing list driven by `step`: 1 publishes [1, 2] whole, 2 shrinks it
/// to [1], 3 publishes a delta that names no change, 4 grows it to [1, 5],
/// 5 publishes [] whole, 7 publishes [3, 8], and any other step publishes [7] whole.
struct WriteLast {
    static constexpr auto name = "test::write_last";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step,
                     hgraph::Out<hgraph::TSL<hgraph::TS<i64>>> out) {
        switch (step.value()) {
        case 1:
            hglrt::publish(out, hglrt::list<i64>{1, 2});
            break;
        case 2:
            hglrt::publish(out, hglrt::list<i64>{1});
            break;
        case 3:
            hglrt::publish(out, hglrt::list_delta<hglrt::list<i64>>{});
            break;
        case 4:
            hglrt::publish(out, hglrt::list_delta<hglrt::list<i64>>{.updated = {{1, 5}}});
            break;
        case 5:
            hglrt::publish(out, hglrt::list<i64>{});
            break;
        case 7:
            hglrt::publish(out, hglrt::list<i64>{3, 8});
            break;
        default:
            hglrt::publish(out, hglrt::list<i64>{7});
            break;
        }
    }
};

/// `values[index]` of a growing list in a graph, as the compiler writes
/// it (GEN-21): the node whose result designates the child the index
/// names, counted from the list's current end where it is below zero.
struct LastOf {
    static constexpr auto name = "test::last_of";

    static void eval(hgraph::In<"list", hgraph::TSL<hgraph::TS<i64>>, hgraph::InputValidity::Unchecked>
                         list,
                     hgraph::In<"index", hgraph::TS<i64>, hgraph::InputValidity::Unchecked> index,
                     hgraph::Out<hgraph::REF<hgraph::TS<i64>>> out) {
        hglrt::select_element(list, index, out);
    }
};

TEST_CASE("a child of a growing list selected by an index from the current end is what its reader "
          "observes (EXPR-7, GEN-21, TIME-10, TIME-1)") {
    const hglrt::testing::Recording<i64> recorded =
        hglrt::testing::evaluate<i64>([](hgraph::Wiring& wiring, datetime) {
            auto list = hgraph::wire<WriteLast>(wiring, replayed(wiring, Dense<i64>{1, 2, 3, 4, 5, 6}));
            auto last = hgraph::wire<LastOf>(wiring, list, replayed(wiring, Dense<i64>{-1}));
            hgraph::wire<hglrt_test::Record>(wiring, last.as<hgraph::TS<i64>>(),
                                             hglrt::str{hglrt::testing::run_output});
        });
    // [1, 2]: 2; [1]: 1; the delta that names no change is silent; [1, 5]:
    // 5; []: the reader is not valid; [7]: 7.
    CHECK(hglrt::testing::same(
        recorded, Dense<i64>{2, 1, std::nullopt, 5, std::nullopt, 7}));
}

/// One evaluation after another of a node that follows a whole input, a key or a
/// position, as the compiler writes them: the refresh, then the handlers.
struct CountRefreshes {
    static constexpr auto name = "test::count_refreshes";
    inline static bool observed = false;

    static void eval(hgraph::In<"probe", hgraph::TS<i64>> probe, hgraph::In<"first", NumberRef> first,
                     hgraph::In<"second", NumberRef> second,
                     hgraph::In<"book", BookSchema, hgraph::InputActivity::Structural> book,
                     hgraph::In<"list", hgraph::TSL<hgraph::TS<i64>>> list) {
        static_cast<void>(probe);
        i64 state = -1;
        hglrt::KeyDesignation key;
        i64 index = 0;
        hgraph::TimeSeriesReference whole = first.value();
        const CountedReference output;
        const auto evaluate = [&](const auto& handlers) {
            hglrt::FollowedInput designates{state};
            const auto refresh = hglrt::after_eval([&] {
                if (designates.written()) {
                    return;
                }
                if (designates == 0) {
                    hglrt::publish_designation(output, whole);
                }
                if (designates == 1) {
                    hglrt::refresh_key_designation(book, key, output);
                }
                if (designates == 2) {
                    hglrt::refresh_element_designation(list, index, output);
                }
            });
            hglrt::ReferenceEvaluation<CountedReference>{output}.run(
                [&](auto& held) { handlers(held, designates); });
        };
        const auto follow = [&](auto& held, auto& designates) {
            designates = 0;
            held.set(whole);
        };
        const auto at = [&](const char* wanted) {
            return [&, wanted](auto& held, auto& designates) {
                hglrt::designate_key(book, hglrt::str{wanted}, key, held);
                designates = 1;
            };
        };
        const auto position = [&](i64 wanted) {
            return [&, wanted](auto& held, auto& designates) {
                hglrt::designate_element(list, wanted, index, held);
                designates = 2;
            };
        };
        const auto none = [](auto&, auto&) {};
        const auto clear = [](auto& held, auto& designates) {
            designates = -1;
            hglrt::fn_invalidate(held);
        };

        // B and then A while the result holds A is no write, refresh included.
        evaluate(at("A"));
        CHECK(output.writes == 1);
        evaluate([&](auto& held, auto& designates) {
            at("B")(held, designates);
            at("A")(held, designates);
        });
        evaluate(none);
        CHECK(output.writes == 1);

        evaluate(position(0));
        CHECK(output.writes == 2);
        evaluate([&](auto& held, auto& designates) {
            position(-1)(held, designates);
            position(0)(held, designates);
        });
        evaluate(none);
        CHECK(output.writes == 2);

        evaluate(follow);
        CHECK(output.writes == 3);
        evaluate([&](auto& held, auto& designates) {
            at("B")(held, designates);
            follow(held, designates);
        });
        evaluate(none);
        CHECK(output.writes == 3);

        // FN-16: the input moves. The refresh alone writes, once.
        whole = second.value();
        evaluate(none);
        evaluate(none);
        CHECK(output.writes == 4);
        CHECK(*output.held == second.value());

        // A clear decides over an input that moves with it.
        whole = first.value();
        evaluate(clear);
        evaluate(none);
        CHECK(output.writes == 4);
        CHECK(output.clears == 1);
        CHECK_FALSE(output.valid());
        observed = true;
    }
};

TEST_CASE("a refresh gives hgraph no write after a handler's own, nor for a repeat "
          "(FN-16, TIME-7, TIME-10)") {
    CountRefreshes::observed = false;
    (void)hglrt::testing::run([](hgraph::Wiring& wiring, datetime) {
        const auto probe = replayed(wiring, Dense<i64>{std::nullopt, std::nullopt, 1});
        const auto first = replayed(wiring, Dense<i64>{10});
        const auto second = replayed(wiring, Dense<i64>{20});
        const auto book = hgraph::wire<WriteBook>(wiring, replayed(wiring, Dense<i64>{1, 2}));
        const auto list = hgraph::wire<WriteLast>(wiring, replayed(wiring, Dense<i64>{1}));
        hgraph::wire<CountRefreshes>(wiring, probe, first, second, book, list);
    });
    CHECK(CountRefreshes::observed);
}

struct WriteLiveIndex {
    static constexpr auto name = "test::write_live_index";

    static void eval(hgraph::In<"step", hgraph::TS<i64>> step, hgraph::Out<hgraph::TS<i64>> out) {
        if (step.value() < 0) {
            hglrt::fn_invalidate(out);
        } else {
            out.set(step.value());
        }
    }
};

TEST_CASE("an invalid live index clears its growing-list selection until recovery (EXPR-7, TIME-1, TIME-10)") {
    present_seen.clear();
    const auto recorded = hglrt::testing::evaluate<i64>([](hgraph::Wiring& wiring, datetime) {
        const auto list = hgraph::wire<WriteLast>(
            wiring, replayed(wiring, Dense<i64>{1, std::nullopt, 7}));
        const auto index = hgraph::wire<WriteLiveIndex>(
            wiring, replayed(wiring, Dense<i64>{1, -1, std::nullopt, 0}));
        const auto selected = hgraph::wire<LastOf>(wiring, list, index);
        hgraph::wire<Present>(wiring, replayed(wiring, Dense<i64>{1, 1, 1, 1}),
                              selected.as<hgraph::TS<i64>>());
        hgraph::wire<hglrt_test::Record>(wiring, selected.as<hgraph::TS<i64>>(),
                                        hglrt::str{hglrt::testing::run_output});
    });
    REQUIRE(present_seen.size() == 4);
    CHECK(present_seen[0].designates);
    CHECK_FALSE(present_seen[1].designates);
    CHECK_FALSE(present_seen[2].designates);
    CHECK(present_seen[3].designates);
    CHECK(hglrt::testing::same(recorded, Dense<i64>{2, std::nullopt, std::nullopt, 3}));
}

} // namespace

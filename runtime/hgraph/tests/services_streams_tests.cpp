// Unit tests of the `subscribe` and the `feed` that an HGL adaptor serves (services.h),
// on graphs written by hand as the compiler is to write them, in simulation: the keys
// in use, and the streams that cross into a child, whichever clients it composes.
#include "service_children.h"

#include <hgraph/types/subgraph_wiring.h>

#include <algorithm>
#include <array>
#include <set>
#include <string>
#include <vector>

using namespace hglrt_services_test;

namespace {

using hglrt_test::Ran;
using hglrt_test::ran;

// ---- A `subscribe` -------------------------------------------------------------------

/// Writes what `keys` changes by.
struct ReadChange {
    static constexpr auto name = "test::read_change";

    static void eval(hgraph::In<"keys", hgraph::TSS<i64>> keys, hgraph::DateTime now) {
        const auto delta = hglrt::fn_delta_value(keys);
        std::string text = "keys";
        for (const i64 key : std::set<i64>(delta.added.begin(), delta.added.end())) {
            text += " +" + std::to_string(key);
        }
        for (const i64 key : std::set<i64>(delta.removed.begin(), delta.removed.end())) {
            text += " -" + std::to_string(key);
        }
        said(now, text);
    }
};

/// `value`, and not valid while it is 0.
struct ValidUnless0 {
    static constexpr auto name = "test::valid_unless_0";

    static void eval(hgraph::In<"value", TS<i64>> value, hgraph::Out<TS<i64>> out) {
        if (value.value() == 0) {
            hglrt::fn_invalidate(out);
        } else {
            out.set(value.value());
        }
    }
};

/// A call of `scaled`, whose stream is written.
void subscribes(Wiring& wiring, const Port<TS<i64>>& key) {
    const auto streams = services::subscribe<i64, TS<i64>>(wiring, scaled, key);
    hgraph::wire<Read>(wiring, hgraph::wire<Selected>(wiring, streams, key).as<TS<i64>>());
}

struct Subscribes {
    static Port<TS<i64>> compose(Wiring& wiring, Port<TS<i64>> key) {
        subscribes(wiring, key);
        return hglrt::never<TS<i64>>(wiring);
    }
};

/// Runs `scaled`, whose keys cross a feedback, with the clients of `clients`.
Ran run_subscribe(const Clients& clients) {
    return ran([&](Wiring& wiring) {
        const auto keys = services::open_subscribe<i64, TS<i64>>(wiring, scaled, true);
        hgraph::wire<ReadChange>(wiring, keys);
        services::serve_subscribe<i64, TS<i64>>(wiring, scaled, hgraph::wire<Scale>(wiring, keys));
        for (const WiringInstance* child : clients(wiring)) {
            services::holds(wiring, child, {scaled});
        }
        services::close(wiring, scaled);
    });
}

TEST_CASE("a key crosses the feedback and its stream does not (CSVC-5, CSVC-24, SVC-23)") {
    // Core's `looked_up(key: [3])`.
    CHECK(run_subscribe([](Wiring& wiring) {
              subscribes(wiring, replayed(wiring, Dense<i64>{3}));
              return Children{};
          }) == Ran{{"0: keys", "1: keys +3", "1: read 30"}, 2});
}

TEST_CASE("only the selected output decides whether the keys cross a feedback (SVC-23)") {
    const auto selected = [](bool depends) {
        return ran([=](Wiring& wiring) {
            const auto keys = services::open_wired_subscribe<i64, TS<i64>>(wiring, scaled, false);
            services::begin_adaptor({scaled});
            hgraph::wire<ReadChange>(wiring, keys);
            const auto streams = depends ? hgraph::wire<Scale>(wiring, keys) : hglrt::never<Entries>(wiring);
            services::serve_subscribe<i64, TS<i64>>(wiring, scaled, streams);
            services::end_adaptor(wiring);
            services::subscribe<i64, TS<i64>>(wiring, scaled, replayed(wiring, Dense<i64>{3}));
            services::check_cycles();
            services::close(wiring, scaled);
        });
    };
    CHECK(selected(false) == Ran{{"0: keys +3"}, 1});
    CHECK(selected(true) == Ran{{"0: keys", "1: keys +3"}, 2});
}

TEST_CASE("a rebound variable in the entry leaves out its incoming port (CTRL-14, SVC-39)") {
    const auto selected = [](bool rebind) {
        return ran([=](Wiring& wiring) {
            services::open_feed<TS<i64>>(recent);
            services::begin_adaptor({recent});
            const auto original = replayed(wiring, Dense<i64>{7});
            services::serve_feed(wiring, recent, original);
            services::end_adaptor(wiring);

            // A split sibling makes even the scalar inputs boundary
            // sources. Neither ordinal has a producer node (CTRL-7).
            const auto* schema = hgraph::schema_descriptor<TS<i64>>::ts_meta();
            auto child = wiring.child_wiring();
            const auto boundary = [&](std::size_t ordinal) {
                return hgraph::Port<TS<i64>>{child, hgraph::WiringPortRef::boundary_source(ordinal, {}, schema)};
            };
            services::SelectionReads outer;
            auto variable = boundary(0);
            services::SelectionReads::incoming();
            if (rebind) {
                variable = boundary(1);
                services::SelectionReads::replace(0);
            }
            {
                services::SelectionReads nested;
                services::SelectionReads::read(0, variable);
                const bool used = nested.input(0, true);
                CHECK(used);
            }
            const auto input = outer.input(0) ? original : hglrt::never<TS<i64>>(wiring);
            CHECK((input.node() == original.node()) == !rebind);
            services::SelectionReads::incoming();
            services::SelectionReads::read(0, boundary(0));
            CHECK(outer.input(0));
            hgraph::wire<Read>(wiring, input);
            services::check_cycles();
            services::close(wiring, recent);
        });
    };
    CHECK(selected(false) == Ran{{"0: read 7"}, 1});
    CHECK(selected(true).lines.empty());
}

TEST_CASE("a chosen call can read an adaptor composed later in the same cycle (SVC-22, SVC-39)") {
    const auto selected = [](bool back) {
        return ran([=](Wiring& wiring) {
            services::open_feed<TS<i64>>("test::first");
            services::open_feed<TS<i64>>("test::second");
            services::begin_adaptor({"test::first"});
            const auto forward = services::feed<TS<i64>>(wiring, "test::second");
            services::serve_feed(wiring, "test::first", forward);
            services::end_adaptor(wiring);
            services::begin_adaptor({"test::second"});
            if (back) {
                services::feed<TS<i64>>(wiring, "test::first");
            }
            services::serve_feed(wiring, "test::second", replayed(wiring, Dense<i64>{7, 8}));
            services::end_adaptor(wiring);
            hgraph::wire<Read>(wiring, services::feed<TS<i64>>(wiring, "test::first"));
            services::check_cycles();
            services::close(wiring, "test::first");
            services::close(wiring, "test::second");
        });
    };
    CHECK(selected(false) == Ran{{"0: read 7", "1: read 8"}, 2});
    CHECK_THROWS_WITH(selected(true), doctest::Contains("adaptors"));
}

TEST_CASE("even an unused feed call can close a cycle of adaptors (SVC-39 item 4, RUN-4)") {
    const auto selected = [](bool calls) {
        return ran([=](Wiring& wiring) {
            services::open_feed<TS<i64>>("test::a");
            services::begin_adaptor({"test::a"});
            if (calls) {
                services::feed<TS<i64>>(wiring, "test::a");
            }
            services::serve_feed(wiring, "test::a", replayed(wiring, Dense<i64>{1}));
            services::end_adaptor(wiring);
            hgraph::wire<Read>(wiring, services::feed<TS<i64>>(wiring, "test::a"));
            services::check_cycles();
            services::close(wiring, "test::a");
        });
    };
    CHECK(selected(false) == Ran{{"0: read 1"}, 1});
    CHECK_THROWS_WITH(selected(true), doctest::Contains("adaptors"));
}

TEST_CASE("a client holds a key while its argument is valid (CSVC-29)") {
    CHECK(run_subscribe([](Wiring& wiring) {
              subscribes(wiring,
                         hgraph::wire<ValidUnless0>(wiring, replayed(wiring, Dense<i64>{0, 3, _, 0, _, 3})));
              return Children{};
          }) == Ran{{"0: keys", "2: keys +3", "2: read 30", "4: keys -3", "6: keys +3", "6: read 30"}, 7});
}

TEST_CASE("a key that one client leaves as another joins stays (CSVC-6)") {
    const Ran fed = run_subscribe([](Wiring& wiring) {
        subscribes(wiring, replayed(wiring, Dense<i64>{1, 2}));
        subscribes(wiring, replayed(wiring, Dense<i64>{_, 1}));
        return Children{};
    });
    CHECK(fed.cycles == 3);
    std::vector<std::string> keys;
    std::ranges::copy_if(fed.lines, std::back_inserter(keys),
                         [](const std::string& line) { return line.contains("keys"); });
    CHECK(keys == std::vector<std::string>{"0: keys", "1: keys +1", "2: keys +2"});
    // The same where no output depends on `keys`, which is then direct.
    CHECK(ran([](Wiring& wiring) {
              hgraph::wire<ReadChange>(wiring, services::open_subscribe<i64, TS<i64>>(wiring, scaled, false));
              services::serve_subscribe<i64, TS<i64>>(wiring, scaled, hglrt::never<Entries>(wiring));
              services::subscribe<i64, TS<i64>>(wiring, scaled, replayed(wiring, Dense<i64>{1, 2}));
              services::subscribe<i64, TS<i64>>(wiring, scaled, replayed(wiring, Dense<i64>{_, 1}));
              services::close(wiring, scaled);
          }) == Ran{{"0: keys +1", "1: keys +2"}, 2});
}

TEST_CASE("a client in a child joins as it is built and leaves as it is removed (SVC-9, CSVC-6)") {
    const Ran expected{{"0: keys", "2: keys +3", "2: read 30", "4: keys -3", "5: keys +3", "5: read 30",
                        "7: keys -3"},
                       8};
    CHECK(run_subscribe(in_switch<Subscribes>({3}, {0, 1, _, 0, 1, _, 0})) == expected);
    CHECK(run_subscribe(in_switch<Subscribes>({3}, {0, 1, _, 0, 1, _, 0}, true)) == expected);
}

// ---- As the compiler writes them ------------------------------------------------------

/// A child that gives no result, with a client of `scaled`.
struct Silent {
    static constexpr auto name = "test::silent";
    static void compose(Wiring& wiring, Port<TS<i64>> key) {
        hgraph::wire<Read>(wiring, services::Subscribe<i64, TS<i64>, Selected>{scaled}(wiring, key));
    }
};

/// A branch with no client, of the same result.
struct Nowhere {
    static Port<services::Nothing> compose(Wiring& wiring, Port<TS<i64>>) {
        return hglrt::never<services::Nothing>(wiring);
    }
};

/// A branch that holds a child with a client.
struct Outer {
    static constexpr auto name = "test::outer";
    static Port<services::Nothing> compose(Wiring& wiring, Port<TS<i64>> key) {
        // The child of a child is not a node of the root graph: it names none.
        services::holding_sink<services::Nothing>(
            wiring, Port<services::Nothing>{wiring, switched<services::Sink<Silent>, Nowhere>(wiring, hglrt::constant<i64>(wiring, 1), key)},
            {scaled});
        return hglrt::never<services::Nothing>(wiring);
    }
};

TEST_CASE("a child with no result holds a client, and one in a child names the outermost (SVC-13)") {
    const auto run = []<class Child>() {
        return ran([](Wiring& wiring) {
            const auto keys = services::open_subscribe<i64, TS<i64>>(wiring, scaled, true);
            hgraph::wire<ReadChange>(wiring, keys);
            services::serve_subscribe<i64, TS<i64>>(wiring, scaled, hgraph::wire<Scale>(wiring, keys));
            std::vector<hgraph::SwitchBranchGraph> branches;
            branches.push_back({hgraph::Value{i64{1}}, hgraph::compile_subgraph<Child>(wiring)});
            branches.push_back({hgraph::Value{i64{0}}, hgraph::compile_subgraph<Nowhere>(wiring)});
            const auto on = replayed(wiring, Dense<i64>{1, _, _, 0});
            const std::array<hgraph::WiringPortRef, 1> inputs{replayed(wiring, Dense<i64>{3}).erased()};
            services::holding_sink<services::Nothing>(
                wiring,
                Port<services::Nothing>{
                    wiring, hgraph::compiled::switch_(wiring, on.erased(), inputs, std::move(branches))},
                {scaled});
            services::close(wiring, scaled);
        });
    };
    const Ran expected{{"0: keys", "1: keys +3", "1: read 30", "4: keys -3"}, 4};
    CHECK(run.operator()<services::Sink<Silent>>() == expected);
    CHECK(run.operator()<Outer>() == expected);
}

// ---- Streams that cross into a child ------------------------------------------------

using Window = hgraph::TSW<i64, 3, 1>;

struct Windowed {
    static constexpr auto name = "test::windowed";
    static void eval(hgraph::In<"value", TS<i64>> value, hgraph::Out<Window> out) { out.push(value.value()); }
};

/// Writes what the client `client` observes of a window.
struct ReadWindow {
    static constexpr auto name = "test::read_window";

    static void eval(hgraph::Scalar<"client", hglrt::str> client, hgraph::In<"window", Window> window,
                     hgraph::DateTime now) {
        std::string text = client.value();
        for (const i64 value : hglrt::window_value(window)) {
            text += " " + std::to_string(value);
        }
        const auto delta = hglrt::fn_delta_value_checked(window);
        said(now, text + (delta.has_value() ? ", delta " + std::to_string(*delta) : ", no delta"));
    }
};

/// A client of the feed `recent`, in a child.
struct Feeds {
    static Port<TS<i64>> compose(Wiring& wiring, Port<TS<i64>>) {
        hgraph::wire<ReadWindow>(wiring, hglrt::str{"child"}, services::feed<Window>(wiring, recent));
        return hglrt::never<TS<i64>>(wiring);
    }
};

/// The same in a capture, whose failing node is evaluated before it.
struct GuardedFeed {
    static Port<TS<i64>> compose(Wiring& wiring, Port<TS<i64>> by) {
        const auto checked = hgraph::wire<Unless9>(wiring, by);
        const auto window = services::feed<Window>(wiring, recent);
        wiring.add_rank_dependency(window.node(), checked.node());
        hgraph::wire<ReadWindow>(wiring, hglrt::str{"child"}, window);
        return checked;
    }
};

/// Runs `recent`, the window of `values`, with a client in the child `child`.
Ran run_feed(const Dense<i64>& values, const std::function<const WiringInstance*(Wiring&)>& child,
             bool root = false) {
    return ran([&](Wiring& wiring) {
        services::open_feed<Window>(recent);
        services::serve_feed(wiring, recent, hgraph::wire<Windowed>(wiring, replayed(wiring, values)));
        if (root) {
            hgraph::wire<ReadWindow>(wiring, hglrt::str{"root"}, services::feed<Window>(wiring, recent));
        }
        services::holds(wiring, child(wiring), {recent});
        services::close(wiring, recent);
    });
}

/// A client in a branch that is selected while `on` is 1.
auto feeds(const Dense<i64>& on) {
    return [=](Wiring& wiring) {
        const auto selector = replayed(wiring, on);
        return child_node<TS<i64>>(wiring, switched<Feeds>(wiring, selector, selector));
    };
}

TEST_CASE("a child built as a value arrives samples the feed's window (SVC-4, SVC-22, SVC-37)") {
    CHECK(run_feed({1, 2, 3, 4, 5}, feeds({0, _, _, 1}), true) ==
          Ran{{"0: root 1, delta 1", "1: root 1 2, delta 2", "2: root 1 2 3, delta 3", "3: child 2 3 4, no delta",
               "3: root 2 3 4, delta 4", "4: child 3 4 5, delta 5", "4: root 3 4 5, delta 5"},
              5});
}

/// Holds each value it was given.
struct Collected {
    static constexpr auto name = "test::collected";
    static void eval(hgraph::In<"value", TS<i64>> value, hgraph::Out<hgraph::TSS<i64>> out) {
        hglrt::keyed_publish(out, hglrt::set_delta<i64>{{value.value()}, {}});
    }
};

/// A client of a feed of a set, in a child.
struct FeedsSet {
    static Port<TS<i64>> compose(Wiring& wiring, Port<TS<i64>>) {
        hgraph::wire<ReadChange>(wiring, services::feed<hgraph::TSS<i64>>(wiring, recent));
        return hglrt::never<TS<i64>>(wiring);
    }
};

TEST_CASE("a child built later reads all of a feed's set as added (SVC-22, SVC-37)") {
    const auto run = [](bool deferred) {
        return ran([=](Wiring& wiring) {
            services::open_feed<hgraph::TSS<i64>>(recent);
            services::serve_feed(wiring, recent,
                                 hgraph::wire<Collected>(wiring, replayed(wiring, Dense<i64>{1, 2, _, 4})));
            const auto on = replayed(wiring, Dense<i64>{0, _, 1, _, 0, 1});
            services::holds(wiring, child_node<TS<i64>>(wiring, switched<FeedsSet>(wiring, on, on, deferred)), {recent});
            services::close(wiring, recent);
        });
    };
    const Ran expected{{"2: keys +1 +2", "3: keys +4", "5: keys +1 +2 +4"}, 6};
    CHECK(run(false) == expected);
    CHECK(run(true) == expected);
}

TEST_CASE("a client from the start reads the feed's first value as its delta (SVC-22, TYPE-11)") {
    CHECK(run_feed({_, 4, 5}, feeds({1})) == Ran{{"1: child 4, delta 4", "2: child 4 5, delta 5"}, 3});
}

struct ReadFailure {
    static constexpr auto name = "test::read_failure";
    static void eval(hgraph::In<"failure", TS<hglrt::error>>, hgraph::DateTime now) { said(now, "failed"); }
};

TEST_CASE("each feed tick restarts the part and samples the failing argument (ERR-8, SVC-4)") {
    CHECK(run_feed({_, 4, 5}, [](Wiring& wiring) {
              const auto boundary = hglrt::capture<GuardedFeed>(wiring, replayed(wiring, Dense<i64>{9}));
              hgraph::wire<ReadFailure>(wiring, hglrt::captured_error(boundary));
              return boundary.node();
          }) == Ran{{"0: failed", "1: failed", "2: failed"}, 3});
}

/// Designates `one` while `pick` is 1, and `other` while it is 0.
struct Either {
    static constexpr auto name = "test::either";

    static void eval(hgraph::In<"pick", TS<i64>> pick, hgraph::In<"one", hgraph::REF<TS<i64>>> one,
                     hgraph::In<"other", hgraph::REF<TS<i64>>> other, hgraph::Out<hgraph::REF<TS<i64>>> out) {
        out.set(pick.value() == 1 ? one.value() : other.value());
    }
};

/// A client of a feed of `i64`, in a capture that fails before it is reached.
struct GuardedValue {
    static Port<TS<i64>> compose(Wiring& wiring, Port<TS<i64>> by) {
        const auto checked = hgraph::wire<Unless9>(wiring, by);
        const auto value = services::feed<TS<i64>>(wiring, recent);
        hgraph::wire<Read>(wiring, value);
        wiring.add_rank_dependency(value.node(), checked.node());
        return checked;
    }
};

TEST_CASE("a client in a child follows the output an adaptor designates (SVC-4, SVC-22, ERR-7)") {
    const auto run = [](const Dense<i64>& by) {
        return ran([&](Wiring& wiring) {
            services::open_feed<TS<i64>>(recent);
            const auto either =
                hgraph::wire<Either>(wiring, replayed(wiring, Dense<i64>{1, _, 0}),
                                     replayed(wiring, Dense<i64>{1, _, _, _, 5}),
                                     replayed(wiring, Dense<i64>{10, 20, _, 30, _, 40}));
            services::serve_feed(wiring, recent, either.as<TS<i64>>());
            const auto boundary = hglrt::capture<GuardedValue>(wiring, replayed(wiring, by));
            hgraph::wire<Reads<TS<i64>>>(wiring, hglrt::captured_value(boundary));
            services::holds(wiring, boundary.node(), {recent});
            services::close(wiring, recent);
        });
    };
    CHECK(run({1}) == Ran{{"0: read 1", "2: read 20", "3: read 30", "5: read 40"}, 6});
    // ERR-8: the feed alone restarts with the held 9, then a new
    // argument restarts with the feed's held value.
    CHECK(run({1, _, 9, _, 1}) == Ran{{"0: read 1", "4: read 30", "5: read 40"}, 6});
}

// ---- A child that an ordinary value leaves a client out of -----------------------------

/// The selected call is unused, so only the SVC-39 item 4 check can
/// detect a cycle. Neither feed output depends on the child.
template <bool own>
struct DeferredCall {
    static Port<TS<i64>> compose(Wiring& wiring, Port<TS<i64>> input) {
        services::feed<TS<i64>>(wiring, own ? recent : scaled);
        return hgraph::wire<ValidUnless0>(wiring, input);
    }
};

TEST_CASE("a deferred choice counts only the calls its adaptor makes (CTRL-1, SVC-39, RUN-4)") {
    const auto run = [](const auto& branch, bool calls_back) {
        using Child = std::remove_cvref_t<decltype(branch)>;
        return ran([=](Wiring& wiring) {
            services::open_feed<TS<i64>>(recent);
            services::open_feed<TS<i64>>(scaled);
            const auto on = replayed(wiring, Dense<i64>{1});
            services::begin_adaptor({recent});
            services::serve_feed(wiring, recent, on);
            const auto child = child_node<TS<i64>>(wiring, switched<Child>(wiring, on, on, true));
            services::holds(wiring, child, {recent, scaled});
            services::end_adaptor(wiring);
            services::begin_adaptor({scaled});
            if (calls_back) {
                services::feed<TS<i64>>(wiring, recent);
            }
            services::serve_feed(wiring, scaled, on);
            services::end_adaptor(wiring);
            services::check_cycles();
            services::close(wiring, recent);
            services::close(wiring, scaled);
        });
    };
    CHECK(run(DeferredCall<false>{}, false).cycles == 1);
    CHECK_THROWS_WITH(run(DeferredCall<true>{}, false), doctest::Contains("adaptors"));
    CHECK_THROWS_WITH(run(DeferredCall<false>{}, true), doctest::Contains("adaptors"));
}

/// `if near { a() } else { b() }`, of two feeds: one is composed.
template <bool near>
struct OneFeed {
    static Port<TS<i64>> compose(Wiring& wiring, Port<TS<i64>>) {
        return services::feed<TS<i64>>(wiring, near ? "test::a" : "test::b");
    }
};

TEST_CASE("a child is ranked by the clients it composes, not by one left out (CTRL-15, SVC-39, #2729)") {
    // The adaptor of `test::b` reads what the child gives: a cycle, where the
    // child holds a client of it.
    const auto run = [](const auto& child, bool deferred) {
        using Child = std::remove_cvref_t<decltype(child)>;
        return ran([=](Wiring& wiring) {
            services::open_feed<TS<i64>>("test::a");
            services::open_feed<TS<i64>>("test::b");
            services::serve_feed(wiring, "test::a", replayed(wiring, Dense<i64>{1, 2}));
            const auto on = replayed(wiring, Dense<i64>{1});
            std::vector<hgraph::SwitchBranchGraph> branches;
            if (deferred) {
                hgraph::SwitchBranchGraph branch;
                branch.key = hgraph::Value{i64{1}};
                branch.boundary = hgraph::boundary_of<Child>();
                branch.compose = services::deferred_composer(
                    [](Wiring& live) { return hglrt::compile_deferred_subgraph<Child>("test::child", live); },
                    {"test::a", "test::b"});
                branch.checkpoint_signature = "test.services.one_feed";
                branches.push_back(std::move(branch));
            } else {
                branches.push_back({hgraph::Value{i64{1}}, hgraph::compile_subgraph<Child>(wiring)});
            }
            branches.push_back({hgraph::Value{i64{0}}, hgraph::compile_subgraph<Idle>(wiring)});
            const std::array<hgraph::WiringPortRef, 1> inputs{on.erased()};
            const Port<TS<i64>> child{
                wiring, hgraph::compiled::switch_(wiring, on.erased(), inputs, std::move(branches))};
            const auto given = services::holding(wiring, child, {"test::a", "test::b"});
            services::serve_feed(wiring, "test::b", given);
            hgraph::wire<Read>(wiring, services::feed<TS<i64>>(wiring, "test::b"));
            services::close(wiring, "test::a");
            services::close(wiring, "test::b");
        });
    };
    CHECK(run(OneFeed<true>{}, false) == Ran{{"0: read 1", "1: read 2"}, 2});
    CHECK_THROWS_WITH(run(OneFeed<false>{}, false), doctest::Contains("cycle"));
    // Which one a child composed later has is not known before: it is ranked by
    // both.
    CHECK_THROWS_WITH(run(OneFeed<true>{}, true), doctest::Contains("cycle"));
}

} // namespace

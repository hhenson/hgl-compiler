// Unit tests of a channel that an HGL adaptor serves and several calls name
// (service_channels.h): one of them is composed, or none, or two, which fails, in
// simulation.
#include "service_channel_nodes.h"

#include <array>
#include <functional>
#include <memory>
#include <string_view>
#include <vector>

using namespace hglrt_service_channels_test;

namespace {

namespace channels = hglrt::channels;

// ---- Several sites, of which one is composed (SVC-13, item 2) --------------------------------

/// A child that composes the site `place` of `wire`, a burst.
template <std::size_t place>
struct SiteOf {
    static auto compose(Wiring& wiring, Port<Integer>) {
        return channels::Call<Form::burst, Integer, void, false, false>{place}(wiring, wire,
                                                                               hglrt::never<Integer>(wiring));
    }
};

/// `Child`, composed before the run or as it is selected, which may hold each of
/// `held`.
template <class Child, class Schema = typename services::detail::Received<Form::burst, Integer>::schema>
auto holding_sites(Wiring& wiring, const Dense<i64>& on, bool later,
                   std::initializer_list<services::Held> held) {
    const auto key = replayed(wiring, on);
    std::vector<hgraph::SwitchBranchGraph> branches;
    hgraph::SwitchBranchGraph branch;
    if (later) {
        branch.key = hgraph::Value{i64{1}};
        branch.boundary = hgraph::boundary_of<Child>();
        branch.compose = services::deferred_composer(
            [](Wiring& live) { return hglrt::compile_deferred_subgraph<Child>("test::child", live); }, held);
        branch.checkpoint_signature = "test.services.site";
    } else {
        branch = {hgraph::Value{i64{1}}, hgraph::compile_subgraph<Child>(wiring)};
    }
    branches.push_back(std::move(branch));
    branches.push_back({hgraph::Value{i64{0}}, hgraph::compile_subgraph<Nowhere<Schema>>(wiring)});
    const std::array<hgraph::WiringPortRef, 1> inputs{key.erased()};
    const Port<Schema> child{wiring,
                             hgraph::compiled::switch_(wiring, key.erased(), inputs, std::move(branches))};
    return services::holding(wiring, child, held);
}

template <std::size_t place>
Ran bounded(bool later, std::initializer_list<services::Held> held) {
    return run<void, Integer>(stub({1, 2, 3}), [&](Wiring& wiring, const auto&) {
        const channels::CallSites sites{{wire, Form::burst, 2}, {wire, Form::burst, 1}};
        say(wiring, "heard", holding_sites<SiteOf<place>>(wiring, {0, _, _, _, 1}, later, held));
    });
}

TEST_CASE("the bound is that of the site composed, whichever is written first (SVC-16, #2729)") {
    CHECK(bounded<0>(false, {{wire, 0}, {wire, 1}}) == Ran{{"4: heard [1, 2]", "5: heard [3]"}, 5});
    CHECK(bounded<1>(false, {{wire, 0}, {wire, 1}}) ==
          Ran{{"4: heard [1]", "5: heard [2]", "6: heard [3]"}, 6});
}

TEST_CASE("a child composed later may hold one site of an instance, and not two (SVC-40)") {
    CHECK(bounded<1>(true, {{wire, 1}}) == Ran{{"4: heard [1]", "5: heard [2]", "6: heard [3]"}, 6});
    CHECK_THROWS_WITH(bounded<1>(true, {{wire, 0}, {wire, 1}}),
                      doctest::Contains("which of them it composes is not known before"));
}

/// How many arrivals each of `test::a` and `test::b` holds after a run.
using Left = std::array<std::size_t, 2>;

/// What they hold where each is assigned `arrivals` values, one a cycle, and
/// the graph is what `calls` composes. `named` is whether a call written in an
/// adaptor of the run names them.
Left left_of_two(i64 arrivals, const std::function<void(Wiring&)>& calls, bool named = true) {
    constexpr std::array<std::string_view, 2> names{"test::a", "test::b"};
    std::array<std::shared_ptr<services::detail::ChannelBook<void, Integer>>, 2> books;
    Dense<i64> assigned;
    for (i64 value = 1; value <= arrivals; ++value) {
        assigned.push_back(value);
    }
    ran([&](Wiring& wiring) {
        for (std::size_t at = 0; at < names.size(); ++at) {
            services::open_channel<void, Integer>(wiring, names.at(at), named);
            services::serve_channel<void, Integer>(wiring, names.at(at), replayed(wiring, assigned));
            books.at(at) = services::detail::channel_of<void, Integer>(
                               services::detail::found_channel<void, Integer>(names.at(at)))
                               .book;
        }
        calls(wiring);
        for (const std::string_view name : names) {
            services::close(wiring, name);
        }
    });
    return {books[0]->held(), books[1]->held()};
}

/// A child that composes the site `place`, which is of `test::a` or of `test::b`.
template <Form F, std::size_t place, bool of_b>
struct SiteOfTwo {
    static Port<Integer> compose(Wiring& wiring, Port<Integer>) {
        channels::Call<F, Integer, void, false, false>{place}(wiring, of_b ? "test::b" : "test::a",
                                                              hglrt::never<Integer>(wiring));
        return hglrt::never<Integer>(wiring);
    }
};

/// Such a child, which is never selected, so that its call takes nothing and
/// its instance holds what its form keeps.
template <Form F, std::size_t place, bool of_b>
void in_child(Wiring& wiring, bool later = false) {
    holding_sites<SiteOfTwo<F, place, of_b>, Integer>(wiring, {0}, later,
                                                      {{of_b ? "test::b" : "test::a", place}});
}

/// Each way that an ordinary value, or the program, leaves a call out.
template <Form F>
void leaves_out(i64 arrivals) {
    CAPTURE(arrivals);
    // What an instance holds whose call is there and takes nothing.
    const std::size_t all = F == Form::conflate ? 2 : static_cast<std::size_t>(arrivals);
    const auto of_if = [] { return channels::CallSites{{"test::a", F}, {"test::b", F}}; };
    const auto of_switch = [] {
        return channels::CallSites{{"test::a", F}, {"test::b", F}, {"test::a", F}};
    };
    const auto left = [&](const std::function<void(Wiring&)>& calls) { return left_of_two(arrivals, calls); };
    // `if left { a } else { b }`
    CHECK(left([&](Wiring& wiring) { of_if(), in_child<F, 0, false>(wiring); }) == Left{all, 0});
    CHECK(left([&](Wiring& wiring) { of_if(), in_child<F, 1, true>(wiring); }) == Left{0, all});
    // The same call in the root graph, which takes each arrival.
    CHECK(left([&](Wiring& wiring) {
              of_if();
              SiteOfTwo<F, 0, false>::compose(wiring, hglrt::never<Integer>(wiring));
          }) == Left{0, 0});
    // `if on { a }`, with `on` false
    CHECK(left([](Wiring&) {
              channels::receives("test::a", F);
              channels::receives("test::b", F);
          }) == Left{0, 0});
    // A `switch` of three calls: each one, and a `default` with none
    CHECK(left([&](Wiring& wiring) { of_switch(), in_child<F, 1, true>(wiring); }) == Left{0, all});
    CHECK(left([&](Wiring& wiring) { of_switch(), in_child<F, 2, false>(wiring); }) == Left{all, 0});
    CHECK(left([&](Wiring&) { of_switch(); }) == Left{0, 0});
    // No adaptor of the run has a call.
    CHECK(left_of_two(arrivals, [](Wiring&) {}, false) == Left{0, 0});
    // A child composed later may hold it, until another site is the call.
    CHECK(left([&](Wiring& wiring) { of_if(), in_child<F, 1, true>(wiring, true); }) == Left{0, all});
    CHECK(left([&](Wiring& wiring) {
              of_if();
              in_child<F, 1, true>(wiring, true);
              in_child<F, 0, false>(wiring);
          }) == Left{all, 0});
}

TEST_CASE("an instance that no composed call uses holds nothing (CSVC-39, SVC-13, SVC-16, CTRL-15, #2749)") {
    // Twice as many arrivals: what is held of a call left out does not grow.
    const auto grows_none = [](auto leaves) {
        leaves(5);
        leaves(10);
    };
    SUBCASE("a plain call") { grows_none(leaves_out<Form::plain>); }
    SUBCASE("a `burst`") { grows_none(leaves_out<Form::burst>); }
    SUBCASE("a `conflate`") { grows_none(leaves_out<Form::conflate>); }
}

TEST_CASE("an instance receives as its composed site alone says (SVC-16, CSVC-11, #2749)") {
    CHECK(left_of_two(5, [](Wiring& wiring) {
              const channels::CallSites both{{"test::a", Form::plain}, {"test::a", Form::conflate}};
              in_child<Form::plain, 0, false>(wiring, true);
              in_child<Form::conflate, 1, false>(wiring);
          }) == Left{2, 0});
}

TEST_CASE("each `max_burst` is judged, whichever site is composed (SVC-16, item 2)") {
    CHECK_THROWS_WITH((run<void, Integer>(stub({1}),
                                          [](Wiring&, const auto&) {
                                              const channels::CallSites sites{{wire, Form::plain},
                                                                              {wire, Form::burst, 0}};
                                          })),
                      doctest::Contains("`max_burst` is more than zero, and this is 0"));
}

// ---- What fails the construction ------------------------------------------------------------

TEST_CASE("a second call of a channel fails the construction of the graph (SVC-13, RUN-4)") {
    const auto calls = [](int count, bool in_child) {
        return run<void, Integer>(stub({1}), [=](Wiring& wiring, const auto&) {
            for (int call = 0; call < count; ++call) {
                const auto on = replayed(wiring, Dense<i64>{1});
                using Child = CallsWith<Form::plain, void, Integer>;
                say(wiring, "heard",
                    in_child ? selected<Child, Integer>(wiring, on, on) : Child::compose(wiring, on));
            }
        });
    };
    for (const bool in_child : {false, true}) {
        CHECK(calls(1, in_child) == Ran{{"1: heard 1"}, 2});
        CHECK_THROWS_WITH(calls(2, in_child), doctest::Contains("a second call of the channel test::wire"));
    }
}

} // namespace

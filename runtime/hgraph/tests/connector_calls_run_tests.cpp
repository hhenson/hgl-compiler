// Integration tests of the calls of a native adaptor in a run (channels.h,
// channel_calls.h): a call in a child, a `reset`, a call by the name of its instance,
// and the calls that fail the construction of the graph. connector_run_tests.cpp says
// how the tests wait.
#include "connector_running.h"

#include <array>
#include <functional>
#include <optional>
#include <source_location>
#include <string>
#include <utility>
#include <vector>

using namespace hglrt_connector_run_test;

namespace {

using hglrt::channels::Form;

using Texts = std::vector<std::string>;

} // namespace

TEST_SUITE("connector_run") {

/// Designates `first`, and `second` from the cycle after the tick of `turn` on.
struct Designate {
    static constexpr auto name = "test::designate";
    using Ref = hgraph::REF<TS<i64>>;
    static void eval(hgraph::In<"first", Ref> first, hgraph::In<"second", Ref> second,
                     hgraph::In<"turn", TS<i64>, hgraph::InputValidity::Unchecked> turn,
                     hgraph::NodeScheduler scheduler, hgraph::DateTime now, hgraph::Out<Ref> out) {
        if (scheduler.is_scheduled_now()) {
            out.set(hglrt::designation(second));
        } else if (turn.modified()) {
            scheduler.schedule(now + 1us);
        } else if (!turn.valid()) {
            out.set(hglrt::designation(first));
        }
    }
};

// ---- A call in a child ------------------------------------------------------------

/// `if open { wire{reset: again}() }`, which sends nothing.
struct Calling {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>> wake, Port<TS<i64>> again) {
        channels::reset(wiring, again, *Wire::current);
        return channels::take<Form::plain, TS<i64>>(wiring, wake, *Wire::current);
    }
};

/// `if open { wire{reset: again}(7) }`, its argument made in the child.
struct CallingWithin {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>> wake, Port<TS<i64>> again) {
        channels::give(wiring, hglrt::constant<i64>(wiring, 7), *Wire::current);
        return Calling::compose(wiring, wake, again);
    }
};

/// `if open { wire(value) }`, its argument made outside the child.
struct CallingGiven {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>> wake, Port<TS<i64>> value) {
        channels::give(wiring, value, *Wire::current);
        return channels::take<Form::plain, TS<i64>>(wiring, wake, *Wire::current);
    }
};

/// The branch of no `else`.
struct Silent {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>>, Port<TS<i64>>) {
        return hglrt::never<TS<i64>>(wiring);
    }
};

/// Wires `if open { Call }`, its result seen as `received`. `Call` is given the
/// wake and `again`.
template <class Call>
hgraph::WiringPortRef branch(hgraph::Wiring& wiring, const Port<TS<i64>>& open, const Port<TS<i64>>& wake,
                             const Port<TS<i64>>& again) {
    std::vector<hgraph::SwitchBranchGraph> branches;
    branches.push_back({hgraph::Value{i64{1}}, hgraph::compile_subgraph<Call>(wiring)});
    branches.push_back({hgraph::Value{i64{0}}, hgraph::compile_subgraph<Silent>(wiring)});
    const std::array inputs{wake.erased(), again.erased()};
    const hgraph::WiringPortRef result =
        hgraph::compiled::switch_(wiring, open.erased(), inputs, std::move(branches), std::nullopt);
    see(wiring, "received", Port<TS<i64>>{wiring, result});
    return result;
}

TEST_CASE("SVC-40, CSVC-19: a call in a child sends as the child starts, and takes what waited") {
    Wire wire;
    wire.saw.last = "received 72";
    int given = 0;
    wire_hgl::on_value = [&](auto& out, i64 value) { CHECK(out.try_send(value * 10 + ++given)); };
    datetime from;
    bool within = false;
    SUBCASE("its argument made outside") {}
    SUBCASE("its argument made within") {
        within = true;
    }
    run([&](hgraph::Wiring& wiring, datetime start) {
        from = start;
        const auto wake = wire.wake(wiring);
        const auto open = plan(wiring, start, {{0us, 1}, {1us, 0}, {4us, 1}});
        if (within) {
            branch<CallingWithin>(wiring, open, wake, plan(wiring, start, {{0us, 1}}));
        } else {
            // It ticks once more while the call is not live, which sends nothing.
            const auto value = plan(wiring, start, {{0us, 7}, {2us, 7}});
            branch<CallingGiven>(wiring, open, wake, value);
        }
    });
    // What the first send brought waits for the child's second start.
    CHECK(wire.saw.texts("adaptor given") == Texts{"adaptor given 7", "adaptor given 7"});
    CHECK(wire.saw.texts("received") == Texts{"received 71", "received 72"});
    CHECK(wire.saw.at("received 71") == from + 4us);
}

TEST_CASE("CSVC-13, item 6: a tick of `reset` starts a stopped adaptor, and the start of a child does not") {
    Wire wire;
    wire.saw.last = "status channel_status.connecting";
    int starts = 0;
    wire_hgl::on_start = [&](auto& out) {
        if (++starts == 1) {
            out.end_failed(hglrt::make_error("ended", "wire.ended"));
        } else {
            out.set_status(channel_status::connecting);
        }
    };
    datetime from;
    // `again` ticks before the `failed` is delivered, and then in the cycle of
    // the child's third start; at the second it is held.
    std::function<Port<TS<i64>>(hgraph::Wiring&)> again = [&](hgraph::Wiring& wiring) {
        return plan(wiring, from, {{0us, 1}, {6us, 1}});
    };
    SUBCASE("by a publication") {}
    SUBCASE("TIME-10: by a `ref` result that turns to a connection which holds a value") {
        again = [&](hgraph::Wiring& wiring) {
            return hgraph::wire<Designate>(wiring, hglrt::constant<i64>(wiring, 1),
                                           hglrt::constant<i64>(wiring, 2), plan(wiring, from, {{5us, 1}}))
                .as<TS<i64>>();
        };
    }
    run([&](hgraph::Wiring& wiring, datetime start) {
        from = start;
        const auto open = plan(wiring, start, {{0us, 1}, {2us, 0}, {3us, 1}, {5us, 0}, {6us, 1}});
        branch<Calling>(wiring, open, wire.wake(wiring), again(wiring));
    });
    // The cycle after the first, and so before the child's second start.
    const datetime failed = wire.saw.at("status channel_status.failed");
    CHECK(failed > from);
    CHECK(failed < from + 3us);
    CHECK(wire.saw.at("error error(message: \"ended\", code: \"wire.ended\")") == failed);
    CHECK(starts == 2);
    CHECK(wire.saw.at("status channel_status.connecting") > from + 6us);
}

/// Ticks in the cycle after the one that delivers the error `ended NTH`.
struct After {
    static constexpr auto name = "test::after";
    static void eval(hgraph::In<"error", TS<error>> failure, hgraph::Scalar<"nth", i64> nth,
                     hgraph::NodeScheduler scheduler, hgraph::DateTime now, hgraph::Out<TS<i64>> out) {
        if (scheduler.is_scheduled_now()) {
            out.set(nth.value());
        } else if (failure.modified() && failure.value().message == "ended " + std::to_string(nth.value())) {
            scheduler.schedule(now + 1us);
        }
    }
};

TEST_CASE("SVC-47: `reset` ticks as the connection it is given does, whatever its form") {
    Wire wire;
    int starts = 0;
    // The adaptor ends as it starts, so that each tick of `reset` that follows
    // starts it once more.
    wire_hgl::on_start = [&](auto& out) {
        out.end_failed(hglrt::make_error("ended " + std::to_string(++starts)));
    };
    std::function<void(hgraph::Wiring&, const std::function<Port<TS<i64>>(i64)>&)> resets;
    SUBCASE("a list assembled from two connections") {
        wire.saw.last = "error error(message: \"ended 3\")";
        resets = [&](hgraph::Wiring& wiring, const auto& after) {
            using Pair = hgraph::TSL<TS<i64>, 2>;
            const Port<Pair> pair{
                wiring, hgraph::WiringPortRef::structural_source(hgraph::schema_descriptor<Pair>::ts_meta(),
                                                                 {after(1).erased(), after(2).erased()})};
            channels::reset(wiring, pair, wire.channel);
        };
    }
    SUBCASE("a `ref` result: a tick of what it designates") {
        wire.saw.last = "error error(message: \"ended 3\")";
        resets = [&](hgraph::Wiring& wiring, const auto& after) {
            // It turns to the second connection once the first has ticked.
            const auto designated = hgraph::wire<Designate>(wiring, after(1), after(2), after(1));
            channels::reset(wiring, designated, wire.channel);
        };
    }
    SUBCASE("TIME-10: a `ref` result that turns to a connection which holds a value") {
        wire.saw.last = "error error(message: \"ended 3\")";
        resets = [&](hgraph::Wiring& wiring, const auto& after) {
            const auto held = hglrt::constant<i64>(wiring, 7);
            channels::reset(wiring, hgraph::wire<Designate>(wiring, after(1), held, after(2)), wire.channel);
        };
    }
    run([&](hgraph::Wiring& wiring, datetime) {
        channels::live(wiring, wire.channel);
        const auto failures = channels::status_error(wiring, wire.wake(wiring), wire.channel);
        resets(wiring, [&](i64 nth) { return hgraph::wire<After>(wiring, failures, nth); });
    });
    CHECK(wire.saw.texts("error") == Texts{"error error(message: \"ended 1\")",
                                           "error error(message: \"ended 2\")",
                                           "error error(message: \"ended 3\")"});
    CHECK(starts == 3);
}

// ---- A call by the name of its instance (channel_calls.h) ----------------------

/// Composes `entry` with the instance `m::wire`, which `wire_hgl` serves: it is
/// given ten times what is sent, and offers a tenth of what is received.
void named_run(channels::Settings settings,
               const std::function<void(hgraph::Wiring&, datetime, const channels::Opened&)>& entry) {
    Adaptors adaptors;
    settings.names = {"wire_client", "wire", ""};
    run([&](hgraph::Wiring& wiring, datetime start) {
        const hglrt::services::Composing composing;
        const auto opened = channels::serve<wire_hgl, TS<i64>, TS<i64>>(
            wiring, adaptors, "m::wire", {}, settings, [](const i64& value) { return value / 10; },
            [](const i64& value) { return value * 10; });
        entry(wiring, start, opened);
    });
}

template <Form F, bool Sends>
using Named = channels::Call<F, TS<i64>, TS<i64>, Sends, false>;

TEST_CASE("SVC-12, SVC-30: a graph calls an instance by its name, and values cross at the provider") {
    Wire wire;
    wire.saw.last = "received 8";
    wire_hgl::on_start = [](auto& out) { CHECK(out.try_send(70)); };
    wire_hgl::on_value = [](auto& out, i64 value) { CHECK(out.try_send(value)); };
    named_run({}, [](hgraph::Wiring& wiring, datetime start, const channels::Opened& opened) {
        channels::receives("m::wire", Form::plain);
        const auto sent = plan(wiring, start, {{0us, 8}});
        see(wiring, "received", Named<Form::plain, true>{}(wiring, sent, str{"m::wire"}, opened.wake));
    });
    CHECK(wire.saw.texts("received") == Texts{"received 7", "received 8"});
    CHECK(wire.saw.texts("adaptor given") == Texts{"adaptor given 80"});
}

TEST_CASE("CSVC-19, CSVC-20: a call whose result nothing reads is live, and sends (#2795)") {
    const auto given = [](auto call) {
        Wire wire;
        wire.saw.last = "end 1";
        named_run({}, [&](hgraph::Wiring& wiring, datetime start, const channels::Opened& opened) {
            call(wiring, plan(wiring, start, {{0us, 8}}), opened.wake);
            see(wiring, "end", plan(wiring, start, {{5us, 1}}));
        });
        return wire.saw.texts("adaptor given");
    };
    const auto named = [&]<Form F>(std::integral_constant<Form, F>) {
        return given([](hgraph::Wiring& wiring, const Port<TS<i64>>& sent, const Port<TS<i64>>& wake) {
            channels::receives("m::wire", F);
            (void)Named<F, true>{}(wiring, sent, str{"m::wire"}, wake);
        });
    };
    CHECK(named(std::integral_constant<Form, Form::plain>{}) == Texts{"adaptor given 80"});
    CHECK(named(std::integral_constant<Form, Form::burst>{}) == Texts{"adaptor given 80"});
    CHECK(named(std::integral_constant<Form, Form::conflate>{}) == Texts{"adaptor given 80"});
}

/// `if open { if composes { wire() } }`: whether an ordinary value leaves the call
/// in the child.
template <bool composes>
struct Maybe {
    static Port<TS<i64>> compose(hgraph::Wiring& wiring, Port<TS<i64>> wake, Port<TS<i64>>) {
        if constexpr (composes) {
            return Named<Form::plain, false>{}(wiring, str{"m::wire"}, wake);
        } else {
            return hglrt::never<TS<i64>>(wiring);
        }
    }
};

TEST_CASE("CSVC-39, CTRL-15: an instance whose one call is left out of a child holds no arrival (#2729)") {
    const auto taken = [](auto child) {
        Wire wire;
        wire.saw.last = "end 1";
        std::vector<bool> accepted;
        wire_hgl::on_start = [&](auto& out) {
            for (int offer = 0; offer < 2; ++offer) {
                accepted.push_back(out.try_send(70));
            }
        };
        const auto entry = [&](hgraph::Wiring& wiring, datetime start, const channels::Opened& opened) {
            channels::receives("m::wire", Form::plain);
            const auto closed = plan(wiring, start, {{0us, 0}});
            const auto given = branch<decltype(child)>(wiring, closed, opened.wake, closed);
            hglrt::services::holding(wiring, Port<TS<i64>>{wiring, given}, {"m::wire"});
            see(wiring, "end", plan(wiring, start, {{5us, 1}}));
        };
        named_run({.max_pending = 1}, entry);
        return accepted;
    };
    CHECK(taken(Maybe<true>{}) == std::vector{true, false});
    CHECK(taken(Maybe<false>{}) == std::vector{true, true});
}

TEST_CASE("SVC-13, item 2: a child that leaves the call out is no second call (CTRL-15, #2729)") {
    Wire wire;
    wire.saw.last = "end 1";
    named_run({}, [](hgraph::Wiring& wiring, datetime start, const channels::Opened& opened) {
        channels::receives("m::wire", Form::plain);
        const auto open = plan(wiring, start, {{0us, 1}});
        const auto hold = [&](const hgraph::WiringPortRef& given) {
            hglrt::services::holding(wiring, Port<TS<i64>>{wiring, given}, {"m::wire"});
        };
        hold(branch<Maybe<true>>(wiring, open, opened.wake, open));
        hold(branch<Maybe<false>>(wiring, open, opened.wake, open));
        see(wiring, "end", plan(wiring, start, {{5us, 1}}));
    });
}

TEST_CASE("ERR-17.5: a named channel keeps the bind site for later publication") {
    Wire wire;
    hgraph::Wiring wiring;
    const hglrt::services::Composing composing;
    const auto bind = std::source_location::current();
    (void)channels::serve<wire_hgl, TS<i64>, TS<i64>>(wiring, wire.adaptors, "m::wire", {},
                                                     {.names = {"wire_client", "wire", "", bind}});
    using End = channels::End<TS<i64>, TS<i64>>;
    const auto& site = channels::detail::found("m::wire", typeid(End));
    const auto& end = channels::detail::end_of<TS<i64>, TS<i64>>(site);
    CHECK(end.bind_site().line() == bind.line());
    CHECK(std::string{end.bind_site().file_name()} == bind.file_name());
}

TEST_CASE("SVC-13, item 2: a second call in one graph fails its construction") {
    Wire wire;
    const error failure = failure_of([&](hgraph::Wiring& wiring, datetime) {
        const hglrt::services::Composing composing;
        const auto opened =
            channels::serve<wire_hgl, TS<i64>, TS<i64>>(wiring, wire.adaptors, "m::wire", {}, {});
        channels::receives("m::wire", Form::plain);
        for (int call = 0; call < 2; ++call) {
            (void)Named<Form::plain, false>{}(wiring, str{"m::wire"}, opened.wake);
        }
    });
    CHECK(failure.message == "a graph has a second call of the channel m::wire");
}

TEST_CASE("SVC-16, items 2 and 4: `max_burst` is judged where no call is composed") {
    const auto told = [](std::optional<i64> pending, i64 most) {
        Wire wire;
        return failure_of([&](hgraph::Wiring& wiring, datetime) {
                   const hglrt::services::Composing composing;
                   (void)channels::serve<wire_hgl, TS<i64>, TS<i64>>(
                       wiring, wire.adaptors, "m::wire", {},
                       {.names = {"wire_client", "wire", ""}, .max_pending = pending});
                   channels::receives("m::wire", Form::burst, most);
               })
            .message;
    };
    CHECK(told(5, 6) == "`max_burst` is 6, above the `max_pending` of 5 that wire is bound with");
    CHECK(told({}, 0) == "`max_burst` is more than zero, and this is 0");
    // Item 4: a binding that writes no `max_pending` "gives this item nothing to
    // compare", and the default bound of CSVC-10 is no such writing.
    Wire wire;
    hgraph::Wiring wiring;
    const hglrt::services::Composing composing;
    (void)channels::serve<wire_hgl, TS<i64>, TS<i64>>(wiring, wire.adaptors, "m::wire", {},
                                                     {.names = {"wire_client", "wire", ""}});
    CHECK_NOTHROW(channels::receives("m::wire", Form::burst, channels::default_max_pending + 1));
}

} // TEST_SUITE

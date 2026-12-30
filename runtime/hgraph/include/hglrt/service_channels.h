// The channels an adaptor of HGL serves, on ordinary hgraph nodes (the
// language's SVC-12 to SVC-17, SVC-25, SVC-33, SVC-34, SVC-36, SVC-40, SVC-49;
// core's CSVC-3, CSVC-11 to CSVC-13, CSVC-19, CSVC-20, CSVC-33, CSVC-38,
// CSVC-39). A channel a native adaptor serves is channels.h's.
//
// An instance is an object that the run owns, as one of a service is
// (services.h), and its nodes and its call meet there: a call stands in the root
// graph or in a child at any depth, and no child is given an input or a result
// for it.
//
// A call is two nodes, `Take` for its result and `Give` for its argument, with
// no connection and no rank between them: what is sent may depend on what is
// received in the same cycle (SVC-25). As one node it would be a cycle to
// hgraph.
//
// The nodes:
//
//   - `Take` publishes the arrivals a cycle takes, and `Live` stands for it
//     where the channel has no result. Either says that the call is live
//     (CSVC-19).
//   - `Give` sends the argument (CSVC-20). In a child it is ranked as the child
//     is, so an argument made outside the child is sent by `GiveBeside`, in the
//     root graph and ranked after the child: the argument may depend on what the
//     child gives.
//   - `Sent` is the connection that the adaptor reads as what is sent
//     (CSVC-33).
//   - `Arrive` holds each tick of what the adaptor assigns, as its delta
//     (CSVC-12, CSVC-20).
//   - `Close` runs after all of these. Where the call is live and an arrival is
//     pending, it has the call take one smallest step later (CSVC-12).
//   - `SetStatus` makes a setting of each tick of what is assigned to the
//     status, which `Status` and `StatusError` deliver one smallest step later
//     (CSVC-38).
//
// The compiler composes a run in this order:
//
//   const services::Composing composing;
//   const auto wire = services::open_channel<S, R>(w, "m::wire", called);
//   adaptor(w, "m::wire", wire.sent);                  // serve_channel, set_status
//   caller(w, "m::wire", wire.wake, wire.status, wire.error);
//   services::close(w, "m::wire");
//
// The graph that calls does not say what serves the instance: its
// `channels::Call` (channel_calls.h) is a `Channel` here where an adaptor of HGL
// does. Such a call needs no wake: its instance schedules it.
//
// S is the hgraph schema of the channel's parameter and R that of its result,
// each `void` where the channel has none.
#pragma once

#include <hglrt/arrivals.h>
#include <hglrt/channels.h>
#include <hglrt/connector.h>
#include <hglrt/endpoints.h>
#include <hglrt/list_endpoints.h>
#include <hglrt/services.h>

#include <deque>
#include <limits>
#include <source_location>
#include <type_traits>

namespace hglrt::services {

/// How a call receives its channel's arrivals (SVC-16).
using channels::Form;

namespace detail {

/// What a run holds of a channel instance, whatever its types: its call, and
/// the status its adaptor sets.
class LinkBook {
  public:
    /// A status as a cycle delivers it, with the error of a `failed`.
    struct Setting {
        channel_status status;
        std::optional<error> failure{};
    };

    /// `named` is whether a call written in the graph that calls names the
    /// instance (CSVC-39).
    explicit LinkBook(bool named) : named_(named) {}
    LinkBook(const LinkBook&) = delete;
    LinkBook& operator=(const LinkBook&) = delete;
    virtual ~LinkBook() = default;

    void close_started(Wake close) { close_ = close; }
    void beside_started(Wake beside) { beside_ = beside; }
    void status_started(Wake status) { status_ = status; }
    void error_started(Wake error) { error_ = error; }

    // ---- The call ----

    /// A call of the instance receives as `form` (SVC-16), which is said as the
    /// run is composed, wherever the call stands.
    void receives(Form form);
    /// The run composes a call of the instance, or may compose one in a child
    /// under way. Until this is said, no arrival is held (CSVC-39): an ordinary
    /// value may leave out a call that is written (CTRL-15).
    void called() noexcept { called_ = true; }
    /// None is after all, and what was said of its form is of no call.
    void uncalled() noexcept;

    /// The call is live from `now` (CSVC-19), and `take` takes for it, where the
    /// channel has a result. Gives what `stopped` takes.
    [[nodiscard]] std::uint64_t live(Wake take, datetime now);
    /// The call that `live` gave `call` is live no longer. One started again
    /// since, as hgraph may start a child before it stops the one before, stays.
    void stopped(std::uint64_t call);
    /// Whether the call sends its argument at `now`: it is live, and the
    /// argument ticked or the call's child starts in this cycle (CSVC-20).
    [[nodiscard]] bool sends(bool ticked, datetime now) const;

    /// Ends the cycle: has the call take one smallest step later where it is
    /// live and an arrival is pending (CSVC-12).
    void close(datetime now);

    // ---- The status ----

    /// Makes a setting (CSVC-13), delivered one smallest step later (CSVC-38).
    void set(Setting setting, datetime now);
    /// The setting that the cycle at `now` delivers, or none.
    [[nodiscard]] const Setting* delivered(datetime now) const;

  protected:
    /// Whether what the adaptor assigns is an arrival (CSVC-39).
    [[nodiscard]] bool holds() const noexcept { return named_ && called_; }
    /// Whether every call said how it receives, and each as `conflate`.
    [[nodiscard]] bool conflated() const noexcept { return form_ == Form::conflate; }
    /// Has `close` run in this cycle.
    void ends(datetime now) const { close_.at(now); }
    [[nodiscard]] virtual bool pending() const { return false; }

  private:
    struct Live {
        std::uint64_t call;
        Wake take;
        datetime since;
    };

    const bool named_;
    bool called_ = false;
    /// `conflate` where that is the form of every call, `uncalled` until one
    /// says its form.
    Form form_ = Form::uncalled;
    std::uint64_t calls_ = 0;
    std::optional<Live> live_{};
    Wake close_{};
    Wake beside_{};
    Wake status_{};
    Wake error_{};
    /// The settings made, each with its cycle: at most the last two.
    std::deque<std::pair<datetime, Setting>> settings_{};
};

/// The C++ types of what a schema carries; none for `void`.
template <class Schema>
struct Carried {
    using value = schema_value_t<Schema>;
    using delta = typename endpoint_read<Schema>::delta_type;
};
template <>
struct Carried<void> {
    struct value {};
    struct delta {};
};

/// Whether the delta of the form `Schema` is all that a connection of it then
/// holds, so that of two arrivals the later alone counts (CSVC-11): a scalar's
/// and an atomic's, a nullable one included.
template <class Schema>
struct replaces : std::false_type {};
template <class T>
struct replaces<hgraph::TS<T>> : std::true_type {};

/// The instance of a channel from `S` to `R`: what waits to be published as sent,
/// and the arrivals. An arrival made in the cycle at a time is pending from that
/// cycle's end, so a cycle takes only those made before it (CSVC-1, CSVC-12).
template <class S, class R>
class ChannelBook final : public LinkBook {
  public:
    using value = typename Carried<S>::value;
    using delta = typename Carried<R>::delta;

    using LinkBook::LinkBook;

    void sent_started(Wake sent) { sent_ = sent; }

    /// Sends `sending`, a whole value.
    void send(value sending, datetime now) {
        sending_ = std::move(sending);
        sent_.at(now);
    }
    /// What this cycle sends, once.
    [[nodiscard]] std::optional<value> sending() { return std::exchange(sending_, std::nullopt); }

    /// What the adaptor assigns ticks with `change`. An instance that no composed
    /// call names holds nothing (CSVC-39). Where `conflate` alone reads it, it
    /// holds those of the earlier cycles as one, which this cycle may take yet,
    /// and this one beside it (CSVC-11, item 1).
    void arrive(delta change, datetime now) {
        if (holds()) {
            if (conflated()) {
                merge_earlier(now);
            }
            arrivals_.emplace_back(now, std::move(change));
            ends(now);
        }
    }

    /// The arrivals that the cycle at `now` takes, at most `most` of them.
    [[nodiscard]] std::vector<delta> take(std::size_t most, datetime now) {
        std::vector<delta> taken;
        while (taken.size() < most && !arrivals_.empty() && arrivals_.front().first < now) {
            taken.push_back(std::move(arrivals_.front().second));
            arrivals_.pop_front();
        }
        if (!arrivals_.empty()) {
            ends(now);
        }
        return taken;
    }

    /// Those that it takes as one (CSVC-11): the deltas that say it, in order, for
    /// `publish_net` (arrivals.h).
    [[nodiscard]] std::vector<delta> merged(datetime now) {
        merge_earlier(now);
        if (!arrivals_.empty()) {
            ends(now);
        }
        return earlier_.take();
    }

    /// How many arrivals it holds, those that have merged counted as one.
    [[nodiscard]] std::size_t held() const noexcept { return arrivals_.size() + earlier_.size(); }

  protected:
    [[nodiscard]] bool pending() const override { return !arrivals_.empty() || !earlier_.empty(); }

  private:
    /// Given `void`, `Merging` has the later of two deltas replace the earlier.
    using Merged =
        channels::detail::Merging<delta, std::conditional_t<replaces<R>::value || std::is_void_v<R>, void, R>>;

    /// Merges the arrivals made before `now` into `earlier_`.
    void merge_earlier(datetime now) {
        while (!arrivals_.empty() && arrivals_.front().first < now) {
            earlier_.merge(std::move(arrivals_.front().second));
            arrivals_.pop_front();
        }
    }

    Wake sent_{};
    std::optional<value> sending_{};
    std::deque<std::pair<datetime, delta>> arrivals_{};
    /// Under `conflate`, what the arrivals before those of `arrivals_` come to.
    Merged earlier_{};
};

/// The `most` of a call with no `max_burst`.
inline constexpr i64 all_pending = std::numeric_limits<i64>::max();

/// Fails the construction of a graph whose `max_burst` is not more than zero
/// (SVC-16, item 2; RUN-4).
void check_max_burst(i64 max_burst);

// ---- The nodes of a call ---------------------------------------------------------

/// The forms a call's result has: that of the channel's, or under `burst` one
/// list of deltas (SVC-16).
template <Form F, class R>
struct Received {
    using schema = R;
};
template <class R>
struct Received<Form::burst, R> {
    using schema = hgraph::TS<list<typename Carried<R>::delta>>;
};

/// What the call takes, and that it is live. `most` is its `max_burst`, or the
/// greatest `i64` where it has none.
template <Form F, class S, class R>
struct Take {
    static constexpr auto name = "hgl.service.take";
    /// The cycle its child starts takes what is pending (CSVC-19, item 3).
    static constexpr bool schedule_on_start = true;

    static void start(InstanceOf<ChannelBook<S, R>> instance, hgraph::State<i64> call, hgraph::NodeView node,
                      hgraph::DateTime now) {
        call.set(static_cast<i64>(instance.value().book->live(Wake{node}, now)));
    }
    static void eval(InstanceOf<ChannelBook<S, R>> instance, hgraph::Scalar<"most", i64> most,
                     hgraph::State<i64>, hgraph::DateTime now,
                     hgraph::Out<typename Received<F, R>::schema> out) {
        ChannelBook<S, R>& book = *instance.value().book;
        const auto here = std::source_location::current();
        if constexpr (F == Form::burst) {
            auto taken = book.take(static_cast<std::size_t>(most.value()), now);
            if (!taken.empty()) {
                list<typename Carried<R>::delta> burst;
                // Of a `list<bool>` each is a reference to a bit, made as it is read.
                for (auto&& change : taken) {
                    burst.push_back(std::move(change));
                }
                out.set(std::move(burst));
            }
        } else if constexpr (F == Form::conflate) {
            channels::publish_net(out, book.merged(now), here);
        } else {
            for (const auto& change : book.take(1, now)) {
                hglrt::publish(out, change, here);
            }
        }
    }
    static void stop(InstanceOf<ChannelBook<S, R>> instance, hgraph::State<i64> call) {
        instance.value().book->stopped(static_cast<std::uint64_t>(call.get()));
    }
};

/// That a call of a channel with no result is live.
struct Live {
    static constexpr auto name = "hgl.service.live";

    static void start(InstanceOf<LinkBook> instance, hgraph::State<i64> call, hgraph::DateTime now) {
        call.set(static_cast<i64>(instance.value().book->live(Wake{}, now)));
    }
    /// Its hook is never called: it has no input and asks for no evaluation.
    static void eval(InstanceOf<LinkBook>, hgraph::State<i64>) {}
    static void stop(InstanceOf<LinkBook> instance, hgraph::State<i64> call) {
        instance.value().book->stopped(static_cast<std::uint64_t>(call.get()));
    }
};

/// Sends the argument, where it can be read whole (CSVC-20, SVC-36). It gives no
/// receipt: that a value is sent says nothing of its delivery (SVC-18).
template <class S, class R>
struct Give {
    static constexpr auto name = "hgl.service.give";
    /// An argument valid already is sent as the call's child starts.
    static constexpr bool schedule_on_start = true;

    static void eval(InstanceOf<ChannelBook<S, R>> instance,
                     hgraph::In<"argument", S, hgraph::InputValidity::Unchecked> argument, hgraph::DateTime now) {
        send(*instance.value().book, argument, now);
    }

    template <class E>
    static void send(ChannelBook<S, R>& book, const E& argument, datetime now) {
        if (book.sends(argument.modified(), now)) {
            if (auto read = whole<S>::read(argument); read.has_value()) {
                book.send(std::move(*read), now);
            }
        }
    }
};

/// `Give` of a call in a child whose argument is made outside it. The call has
/// it run in the cycle its child starts.
template <class S, class R>
struct GiveBeside {
    static constexpr auto name = "hgl.service.give_beside";

    using Site = hgraph::Scalar<"site", Shared<Chosen>>;

    static void start(InstanceOf<ChannelBook<S, R>> instance, Site site, hgraph::NodeView node) {
        if (site.value().book->call) {
            instance.value().book->beside_started(Wake{node});
        }
    }
    static void eval(InstanceOf<ChannelBook<S, R>> instance, Site site,
                     hgraph::In<"argument", S, hgraph::InputValidity::Unchecked> argument, hgraph::DateTime now) {
        if (site.value().book->call) {
            Give<S, R>::send(*instance.value().book, argument, now);
        }
    }
};

// ---- The nodes of an instance --------------------------------------------------

/// What was last sent, published as a `return` of it is (CSVC-33): a value that
/// leaves nothing to publish is no tick.
template <class S, class R>
struct Sent {
    static constexpr auto name = "hgl.service.sent";

    static void start(InstanceOf<ChannelBook<S, R>> instance, hgraph::NodeView node) {
        instance.value().book->sent_started(Wake{node});
    }
    static void eval(InstanceOf<ChannelBook<S, R>> instance, hgraph::Out<S> out) {
        if (const auto value = instance.value().book->sending(); value.has_value()) {
            publisher<S>::whole(out, *value, std::source_location::current());
        }
    }
};

/// Each tick of what the adaptor assigns is an arrival, the delta of that tick
/// (CSVC-20, item 2).
template <class S, class R>
struct Arrive {
    static constexpr auto name = "hgl.service.arrive";

    static void eval(InstanceOf<ChannelBook<S, R>> instance,
                     hgraph::In<"assigned", R, hgraph::InputValidity::Unchecked> assigned, hgraph::DateTime now) {
        if (has_delta(assigned)) {
            instance.value().book->arrive(fn_delta_value(assigned), now);
        }
    }
};

/// The same of a list, which a reader follows by its designation too: one given
/// another list observes it from nothing, a quiet one included (TIME-10, END-3).
/// Whether it held a list before matters to a window alone, which no channel
/// carries (SVC-41).
template <class S, class R>
struct ArriveList {
    static constexpr auto name = "hgl.service.arrive_list";
    using Designation = hgraph::In<"designation", hgraph::REF<R>, hgraph::InputActivity::Passive,
                                   hgraph::InputValidity::Unchecked>;

    /// hgraph schedules no node at the start for an active `REF` input, so it is
    /// made active here.
    static void start(Designation designation) { fn_activate(designation); }
    static void eval(InstanceOf<ChannelBook<S, R>> instance,
                     hgraph::In<"assigned", R, hgraph::InputValidity::Unchecked> assigned, Designation designation,
                     hgraph::DateTime now) {
        constexpr bool held = true;
        if (fn_modified(assigned, designation, held)) {
            instance.value().book->arrive(fn_delta_value(assigned, designation, held), now);
        }
    }
};

/// The wake of the instance, which its call does not wait for: never a tick.
struct NoWake {
    static constexpr auto name = "hgl.service.no_wake";

    static void eval(hgraph::Out<hgraph::TS<i64>>) {}
};

struct ChannelClose {
    static constexpr auto name = "hgl.service.close_channel";

    static void start(InstanceOf<LinkBook> instance, hgraph::NodeView node) {
        instance.value().book->close_started(Wake{node});
    }
    static void eval(InstanceOf<LinkBook> instance, hgraph::DateTime now) { instance.value().book->close(now); }
};

/// The status that the calling adaptor reads (SVC-17): `connected` from the start
/// (SVC-34), then each setting, one equal to the status before it included.
struct Status {
    static constexpr auto name = "hgl.service.status";
    static constexpr bool schedule_on_start = true;

    static void start(InstanceOf<LinkBook> instance, hgraph::NodeView node) {
        instance.value().book->status_started(Wake{node});
    }
    static void eval(InstanceOf<LinkBook> instance, hgraph::DateTime now, hgraph::Out<hgraph::TS<channel_status>> out);
};

/// The error of each `failed` (SVC-33).
struct StatusError {
    static constexpr auto name = "hgl.service.status_error";

    static void start(InstanceOf<LinkBook> instance, hgraph::NodeView node) {
        instance.value().book->error_started(Wake{node});
    }
    static void eval(InstanceOf<LinkBook> instance, hgraph::DateTime now, hgraph::Out<hgraph::TS<error>> out);
};

/// Each tick of what the adaptor assigns to the status is a setting (SVC-49).
struct SetStatus {
    static constexpr auto name = "hgl.service.set_status";

    static void eval(InstanceOf<LinkBook> instance,
                     hgraph::In<"assigned", hgraph::TS<result<channel_status>>> assigned, hgraph::DateTime now);
};

/// Whether `R` is a list's form.
template <class R>
struct is_list : std::false_type {};
template <class C, auto N>
struct is_list<hgraph::TSL<C, N>> : std::true_type {};

/// The instance `name` of the thread's set, a channel from `S` to `R`.
template <class S, class R>
Instance& found_channel(std::string_view name) {
    return found(name, Kind::channel, typeid(Types<S, R>));
}
template <class S, class R>
Shared<ChannelBook<S, R>> channel_of(const Instance& instance) {
    return {std::static_pointer_cast<ChannelBook<S, R>>(instance.channel)};
}
template <class S, class R>
Shared<LinkBook> link_of(const Instance& instance) {
    return {channel_of<S, R>(instance).book};
}

/// What stands for a port that a channel does not have.
struct NoPort {};
template <class Schema>
struct PortOf {
    using type = hgraph::Port<Schema>;
};
template <>
struct PortOf<void> {
    using type = NoPort;
};

} // namespace detail

/// What the adaptors at the two ends of a channel instance are given: what is
/// sent, for the one that serves it, and as `channels::Opened` has them, the wake,
/// the status and its error, for the one that calls it.
template <class S>
struct ChannelPorts {
    [[no_unique_address]] typename detail::PortOf<S>::type sent;
    hgraph::Port<hgraph::TS<i64>> wake;
    hgraph::Port<hgraph::TS<channel_status>> status;
    hgraph::Port<hgraph::TS<hglrt::error>> error;
};

/// Opens the instance `name` of a channel from `S` to `R` (SVC-14), which a call
/// names where `called`.
template <class S, class R>
ChannelPorts<S> open_channel(hgraph::Wiring& wiring, std::string_view name, bool called) {
    detail::Instance& instance =
        detail::opened(name, detail::Kind::channel, typeid(detail::Types<S, R>));
    const auto book = std::make_shared<detail::ChannelBook<S, R>>(called);
    instance.channel = book;
    instance.link = book;
    const detail::Shared<detail::LinkBook> link{book};
    const auto sent = [&] {
        if constexpr (std::is_void_v<S>) {
            return detail::NoPort{};
        } else {
            const hgraph::WiringPortRef node =
                detail::add<detail::Sent<S, R>>(wiring, detail::Shared<detail::ChannelBook<S, R>>{book});
            instance.entries = node.peered_node();
            return hgraph::Port<S>{wiring, node};
        }
    }();
    instance.close = detail::add<detail::ChannelClose>(wiring, link).peered_node();
    return {sent,
            hgraph::Port<hgraph::TS<i64>>{wiring, detail::add<detail::NoWake>(wiring)},
            hgraph::Port<hgraph::TS<channel_status>>{wiring, detail::add<detail::Status>(wiring, link)},
            hgraph::Port<hgraph::TS<hglrt::error>>{wiring, detail::add<detail::StatusError>(wiring, link)}};
}

/// Has `assigned`, what an adaptor assigns, serve the channel `name` (SVC-9).
template <class S, class R>
void serve_channel(hgraph::Wiring& wiring, std::string_view name, const hgraph::Port<R>& assigned) {
    detail::Instance& instance = detail::found_channel<S, R>(name);
    const auto book = detail::channel_of<S, R>(instance);
    const hgraph::WiringPortRef node = [&] {
        if constexpr (detail::is_list<R>::value) {
            return detail::add<detail::ArriveList<S, R>>(wiring, book, assigned, assigned);
        } else {
            return detail::add<detail::Arrive<S, R>>(wiring, book, assigned);
        }
    }();
    detail::served(name, instance, assigned.erased(), node.peered_node());
}

/// Has `assigned` set the status of the channel `name`, which the adaptor being
/// composed serves (SVC-49).
template <class S, class R>
void set_status(hgraph::Wiring& wiring, std::string_view name,
                const hgraph::Port<hgraph::TS<result<channel_status>>>& assigned) {
    detail::add<detail::SetStatus>(wiring, detail::link_of<S, R>(detail::found_channel<S, R>(name)), assigned);
}

/// Sends `argument` for the call of the channel `name`, which stands in a child
/// that `wiring` is to compose, and does not read it. The call is that of the
/// site `site` where the graph has several.
template <class S, class R>
void send_beside(hgraph::Wiring& wiring, std::string_view name, const hgraph::Port<S>& argument,
                 std::size_t site = 0) {
    detail::Instance& instance = detail::found_channel<S, R>(name);
    const hgraph::WiringPortRef node = detail::add<detail::GiveBeside<S, R>>(
        wiring, detail::channel_of<S, R>(instance), detail::chosen_at(name, site), argument);
    instance.beside.push_back(node.peered_node());
    detail::note_beside(name, site, instance.beside.back());
}

/// The call of the channel `name` in the form `F`, as what the compiler calls a
/// graph with: given the argument where it `sends` one, as not where the channel
/// has no parameter or `send_beside` sends it. `max_burst` is that of a `burst`,
/// or none, and `site` the call's place among those of its graph.
///
/// An adaptor of HGL is started again by nothing (SVC-47), so a `reset` that the
/// call is given last does nothing.
template <Form F, class S, class R, bool sends = !std::is_void_v<S>>
struct Channel {
    static_assert(!(sends && std::is_void_v<S>), "a channel with no parameter sends nothing (SVC-14)");

    std::string_view name;
    std::optional<i64> max_burst{};
    std::size_t site = 0;

    auto operator()(hgraph::Wiring& wiring, const hgraph::Port<S>& argument, const auto&...) const
        requires sends
    {
        detail::Instance& instance = detail::found_channel<S, R>(name);
        const auto node =
            detail::add<detail::Give<S, R>>(wiring, detail::channel_of<S, R>(instance), argument).peered_node();
        if (!detail::in_child(wiring, name, instance)) {
            instance.senders.push_back(node);
        }
        return received(wiring, instance);
    }
    auto operator()(hgraph::Wiring& wiring, const auto&...) const
        requires(!sends)
    {
        return received(wiring, detail::found_channel<S, R>(name));
    }

  private:
    auto received(hgraph::Wiring& wiring, detail::Instance& instance) const {
        detail::composed_site(name, site);
        instance.link->called();
        detail::count_call(wiring, name, site);
        const bool in_child = detail::in_child(wiring, name, instance);
        const auto note = [&](const hgraph::WiringPortRef& node) {
            if (!in_child) {
                instance.receivers.push_back(node.peered_node());
            }
        };
        if constexpr (std::is_void_v<R>) {
            note(detail::add<detail::Live>(wiring, detail::link_of<S, R>(instance)));
        } else {
            if (max_burst.has_value()) {
                detail::check_max_burst(*max_burst);
            }
            using Result = typename detail::Received<F, R>::schema;
            const hgraph::Port<Result> result{
                wiring, detail::add<detail::Take<F, S, R>>(wiring, detail::channel_of<S, R>(instance),
                                                           max_burst.value_or(detail::all_pending))};
            detail::add<detail::Kept<Result>>(wiring, result);
            note(result.erased());
            return result;
        }
    }
};

} // namespace hglrt::services

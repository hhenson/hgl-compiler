// The services an adaptor of HGL serves, on ordinary hgraph nodes (the
// language's SVC-4 to SVC-9, SVC-21 to SVC-24; core's CSVC-5 to CSVC-7,
// CSVC-14 to CSVC-17, CSVC-23 to CSVC-29, CSVC-32, CSVC-35, CSVC-36): a `feed`,
// a `subscribe` and a `request`; and a `publish` (SVC-50, SVC-52, SVC-53,
// SVC-55; CSVC-43 to CSVC-47). hgraph's own service runtime is not used.
//
// An instance of a service (SVC-3) is an object that the run owns. The nodes
// of a client write to it and read from it wherever they stand, in the root
// graph or in a child at any depth, and no child is given an input or a
// result for its clients. Two things tie a client to the nodes of its instance
// in the root graph:
//
//   - a wake: a node schedules another, for this cycle or a later one, as
//     hgraph's feedback does (`detail::Wake`);
//   - a rank with no connection, between a node of the instance and the
//     client, or the outermost child that holds it (`close`).
//
// The nodes:
//
//   - `Clock` runs when a `request` has work that no other node brings: one
//     smallest step after a feedback was written, or as a time-out is due.
//   - `Entries` publishes `keys` or `requests`.
//   - `Post` notes the replies that tick in what the adaptor assigns.
//   - `Close` runs after everything else of the instance. It decides what
//     crosses a feedback, takes the responses that no call took, and sets the
//     clock.
//   - `Designate` keeps a reference to the adaptor's output, which `Follow`
//     gives as a connection in a child.
//   - `Client`, `Send` and `Receive` are a call of a `request`, and `SendKey`
//     one of a `subscribe`. An argument is no step to its own response
//     (SVC-39), so sending and receiving are two nodes.
//   - `Publish` is a call of a `publish`. It gives a reference to its argument
//     while that is valid, and `Published` holds each client's under its id. So
//     an entry ticks as the argument does, and `Published` runs only as a
//     client joins or leaves.
//     `Copied` holds the dictionary itself, for a type with a set, a
//     list or a dictionary in it.
//   - `Cross` and `Crossed` are the two sides of the feedback of a `publish`:
//     what the second dictionary changes by to hold, one smallest step later,
//     what the first one holds (src/crossing.h).
//
// Where the plan of the run has a feedback (SVC-23, SVC-24), its far side reads
// only what `Close` wrote one step before, and never what the clients do in its
// own cycle: it has no rank against them.
//
// The compiler composes a run in this order:
//
//   const services::Composing composing;            // the set of the run
//   auto requests = services::open_request<Req, Resp>(w, name, feedbacks);
//   services::serve_request<Req, Resp>(w, name, adaptor(w, requests));
//   auto got = services::Request<R, Req, Resp>{name}(w, argument, timeout);
//   services::holding(w, child, {name});            // a child with a client
//   services::close(w, name);
//
// A `name` tells the instances of a run apart: the interface, its generic
// arguments and the path (SVC-3). A graph so composed is run once.
//
// Only units that use a service include this header: hglrt.h does not. The
// channels an adaptor of HGL serves stand on it too (service_channels.h).
#pragma once

#include <hglrt/capture.h>
#include <hglrt/collections.h>
#include <hglrt/control.h>
#include <hglrt/failure.h>
#include <hglrt/key_sets.h>
#include <hglrt/key_ticks.h>
#include <hglrt/keyed.h>
#include <hglrt/list_endpoints.h>
#include <hglrt/service_ids.h>
#include <hglrt/structs.h>
#include <hglrt/value_text.h>
#include <hglrt/values.h>

#include <hgraph/runtime/graph.h>
#include <hgraph/runtime/node.h>
#include <hgraph/types/generated.h>
#include <hgraph/types/time_series/output_mutation.h>
#include <hgraph/types/time_series_reference.h>

#include <array>
#include <concepts>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <initializer_list>
#include <map>
#include <memory>
#include <optional>
#include <set>
#include <span>
#include <string>
#include <string_view>
#include <tuple>
#include <typeindex>
#include <unordered_map>
#include <utility>
#include <vector>

namespace hglrt::channels {
class Instance;
enum class Form;
}

namespace hglrt::services {

/// The code of a time-out's `err` (CSVC-16).
inline constexpr std::string_view request_timeout = "request.timeout";

/// Which connections of a `request` the plan of the run delivers through a
/// feedback: the three rows of SVC-24's table. A response crosses one only
/// where its request does.
struct Feedbacks {
    bool request = false;
    bool response = false;
};

namespace detail {

/// A node to schedule from another, and the graph it is in.
class Wake {
  public:
    Wake() = default;
    explicit Wake(const hgraph::NodeView& node);

    /// Has the node evaluated at `when`, this cycle's time or a later one. It
    /// does nothing where the graph is not running: once a run begins to stop
    /// no cycle follows (CRUN-2).
    void at(datetime when) const;

    /// Has the node, which has a scheduler, evaluated next at `when` and at no
    /// other time, or never where it is none. `now` is this cycle's time.
    void only_at(std::optional<datetime> when, datetime now) const;

    /// The node, where its graph is running.
    [[nodiscard]] std::optional<hgraph::NodeView> node() const;

    [[nodiscard]] bool set() const noexcept { return graph_ != nullptr; }

  private:
    [[nodiscard]] bool running() const;

    hgraph::GraphValue* graph_ = nullptr;
    std::size_t node_ = 0;
};

/// What gives the ids of a run (CSVC-14): each number once, whatever the
/// interface and the instance.
struct Ids {
    std::uint64_t clients = 0;
    std::uint64_t requests = 0;
};

/// A value of a type that the node reading it knows.
using Erased = std::shared_ptr<const void>;

/// What a run holds of one instance of a `request`: its clients, their
/// outstanding requests and the responses that wait. Outstanding requests are
/// kept by the time they are due and by client, so that a cycle reads only
/// those it has work for.
class RequestBook {
  public:
    /// A response to deliver. One with no outcome is a time-out's (CSVC-16).
    struct Response {
        Erased request;
        Erased outcome;
    };
    /// An entry that joins `requests`.
    struct Added {
        request_key key;
        Erased request;
        datetime due;
    };
    /// What `requests` changes by in a cycle.
    struct Change {
        std::vector<Added> added;
        std::vector<request_key> removed;
    };

    RequestBook(std::shared_ptr<Ids> ids, Feedbacks feedbacks);

    /// Set once at the end of adaptor composition (SVC-24).
    void timing(Feedbacks feedbacks) { feedbacks_ = feedbacks; }

    /// The instance's nodes in the root graph, as they start.
    void clock_started(Wake clock);
    void entries_started(Wake entries) { entries_ = entries; }
    void close_started(Wake close) { close_ = close; }

    /// A client is built (CSVC-14): its id.
    [[nodiscard]] requestor_id join();
    /// The node that delivers the responses of `client`.
    void receives(requestor_id client, Wake receive);
    /// The client is removed (CSVC-36): its requests are cancelled, and what
    /// waits for it is dropped.
    void leave(requestor_id client, datetime now);

    /// `client` sends `request`, which times out after `timeout` (CSVC-25).
    void send(requestor_id client, Erased request, duration timeout, datetime now);
    /// The entry under `key` ticks with `outcome` in what the adaptor assigns.
    void reply(const request_key& key, Erased outcome, datetime now);
    /// The response that `client` is delivered in this cycle (CSVC-17,
    /// CSVC-27), or none.
    [[nodiscard]] std::optional<Response> receive(requestor_id client, datetime now);

    /// Wakes what has work as the cycle begins.
    void tick(datetime now);
    /// What `requests` changes by in this cycle.
    [[nodiscard]] Change entries(datetime now);
    /// Ends the cycle: see the head of this file.
    void close(datetime now);

  private:
    /// A request with no response yet.
    struct Outstanding {
        request_key key;
        Erased request;
        datetime due;
        /// Whether its entry is in `requests`, or on its way there.
        bool entered = false;
        /// The reply that ticked in this cycle.
        Erased reply{};
    };
    /// Requests by the time their time-outs are due, each by its number.
    using ByDue = std::set<std::pair<datetime, std::uint64_t>>;
    /// A client, with its requests that have been answered by their numbers,
    /// which are in the order they were sent (CSVC-17).
    struct Client {
        Wake receive{};
        ByDue outstanding{};
        std::vector<std::uint64_t> replied{};
        std::map<std::uint64_t, Response> ready{};
        /// Those that may be delivered from `arriving_from` on.
        std::map<std::uint64_t, Response> arriving{};
        datetime arriving_from{};
    };

    /// Takes the response of the request `number` (CSVC-26, CSVC-35), to be
    /// delivered from `from` on: its reply, or its time-out's.
    void take(std::uint64_t number, datetime now, datetime from);
    /// The entry of `request` leaves, unless it left as its time-out fell due.
    void withdraw(const Outstanding& request, datetime now, Change& into);

    std::shared_ptr<Ids> ids_;
    Feedbacks feedbacks_;
    Wake clock_{};
    Wake entries_{};
    Wake close_{};
    std::unordered_map<std::uint64_t, Client> clients_{};
    std::unordered_map<std::uint64_t, Outstanding> requests_{};
    ByDue due_{};
    /// The requests replied to in this cycle.
    std::vector<std::uint64_t> replied_{};
    /// The clients with a response to deliver.
    std::set<std::uint64_t> waiting_{};
    /// What `Entries` publishes when it next runs, and what `Close` has yet to
    /// give it for the next cycle.
    Change arrived_{};
    Change noted_{};
    /// What `requests` holds, and the entries of it by when they are due.
    std::unordered_map<std::uint64_t, Added> shown_{};
    ByDue shown_due_{};
    std::optional<datetime> next_{};
};

/// What a run holds of the `keys` of one instance of a `subscribe`.
template <class K>
class KeyBook {
  public:
    /// Set before any client joins (SVC-23).
    void timing(bool fed_back) { fed_back_ = fed_back; }

    KeyBook(std::shared_ptr<Ids> ids, bool fed_back) : ids_(std::move(ids)), fed_back_(fed_back) {}

    void entries_started(Wake entries) { entries_ = entries; }
    void close_started(Wake close) { close_ = close; }

    /// A client is built: what tells it from the others.
    [[nodiscard]] requestor_id join() { return requestor_id{++ids_->clients}; }

    /// `client` holds `key` from this cycle on, or none (CSVC-29).
    void hold(requestor_id client, const std::optional<K>& key, datetime now) {
        // SVC-42: validate before comparing keys or changing membership.
        if (key.has_value()) {
            ::hglrt::detail::check_stable_key(*key, std::source_location::current());
        }
        const auto held = held_.find(client.number);
        if (held != held_.end()) {
            if (key.has_value() && held->second == *key) {
                return;
            }
            const auto holders = holders_.find(held->second);
            if (--holders->second == 0) {
                holders_.erase(holders);
            }
            touched_.insert(held->second);
            held_.erase(held);
        } else if (!key.has_value()) {
            return;
        }
        if (key.has_value()) {
            held_.emplace(client.number, *key);
            ++holders_[*key];
            touched_.insert(*key);
        }
        (fed_back_ ? close_ : entries_).at(now);
    }

    /// What `keys` changes by in this cycle.
    [[nodiscard]] set_delta<K> entries() {
        return fed_back_ ? std::exchange(crossing_, {}) : changed();
    }

    /// Writes what crosses the feedback, one smallest step later (CSVC-5).
    void close(datetime now) {
        crossing_ = changed();
        if (!crossing_.added.empty() || !crossing_.removed.empty()) {
            entries_.at(now + hgraph::MIN_TD);
        }
    }

  private:
    /// What the keys held differ by from those given before: a key that one
    /// client leaves and another joins stays (CSVC-6, item 2).
    set_delta<K> changed() {
        set_delta<K> delta;
        for (const K& key : touched_) {
            const bool holds = holders_.contains(key);
            if (holds && given_.insert(key).second) {
                delta.added.insert(key);
            } else if (!holds && given_.erase(key) != 0) {
                delta.removed.insert(key);
            }
        }
        touched_.clear();
        return delta;
    }

    std::shared_ptr<Ids> ids_;
    bool fed_back_;
    Wake entries_{};
    Wake close_{};
    std::unordered_map<std::uint64_t, K> held_{};
    dict<K, std::size_t> holders_{};
    set<K> touched_{};
    set<K> given_{};
    set_delta<K> crossing_{};
};

/// What crosses the feedback of a `publish` (src/crossing.h).
struct Crossing;

/// What a run holds of one instance of a `publish`: a reference to the
/// argument of each client that has an entry, and what crosses its feedback.
class PublishBook {
  public:
    /// What the dictionary changes by in a cycle: the entries that join, or
    /// follow another connection from now on, and those that leave.
    struct Change {
        std::vector<std::pair<requestor_id, hgraph::TimeSeriesReference>> held;
        std::vector<requestor_id> left;
    };

    explicit PublishBook(std::shared_ptr<Ids> ids) : ids_(std::move(ids)) {}

    void entries_started(Wake entries) { entries_ = entries; }
    void copied_started(Wake copied) { copied_ = copied; }
    void cross_started(Wake cross) { cross_ = cross; }
    void crossed_started(Wake crossed) { crossed_ = crossed; }

    /// A client is built (CSVC-14, CSVC-43): its id, which it keeps as it
    /// leaves and joins again (CSVC-45, item 3).
    [[nodiscard]] requestor_id join() { return requestor_id{++ids_->clients}; }

    /// The argument of `client` is `argument` from this cycle on, or none while
    /// it is not valid and once the client is removed (CSVC-45).
    void hold(requestor_id client, const std::optional<hgraph::TimeSeriesReference>& argument, datetime now);

    /// What the dictionary changes by in this cycle. A client that leaves in
    /// it is a removal alone (CSVC-47), or nothing where it had no entry.
    [[nodiscard]] Change entries();

    /// A dictionary in the argument of `client` has other keys from this cycle
    /// on. A key with no value comes and goes with no tick of the argument
    /// (SET-1), so this wakes what copies the entries.
    void rekey(requestor_id client, datetime now);
    /// The clients of [`rekey`] in this cycle, which it forgets.
    [[nodiscard]] std::vector<requestor_id> rekeyed();

    /// What `far` changes by to hold what `near` does is delivered one
    /// smallest step later (CSVC-5, CSVC-46). Nothing where it changes by
    /// nothing.
    void cross(const hgraph::TSInputView& near, const hgraph::TSInputView& far);
    /// Gives `far`, valid and empty from the start, what is due in this cycle.
    void deliver(const hgraph::TSOutputView& far);

  private:
    std::shared_ptr<Ids> ids_;
    Wake entries_{};
    Wake copied_{};
    Wake cross_{};
    Wake crossed_{};
    std::set<std::uint64_t> rekeyed_{};
    std::map<std::uint64_t, hgraph::TimeSeriesReference> held_{};
    std::set<std::uint64_t> touched_{};
    std::set<std::uint64_t> given_{};
    std::shared_ptr<const Crossing> crossing_{};
};

/// What a run holds of the output of a `feed` or a `subscribe`: a reference to
/// it, and the nodes that give it in the children.
class OutputBook {
  public:
    explicit OutputBook(std::shared_ptr<Ids> ids) : ids_(std::move(ids)) {}

    /// The output is `output` from this cycle on.
    void designate(hgraph::TimeSeriesReference output, datetime now);
    [[nodiscard]] const hgraph::TimeSeriesReference& output() const noexcept { return output_; }

    /// Writes a reference to the output of a node, in this cycle.
    using Give = void (*)(const hgraph::NodeView&, const hgraph::TimeSeriesReference&, datetime);

    /// `follower` gives the output in a child, where `give` writes it: what
    /// `unfollow` takes.
    [[nodiscard]] requestor_id follow(Wake follower, Give give);
    void unfollow(requestor_id follower) { followers_.erase(follower.number); }

  private:
    std::shared_ptr<Ids> ids_;
    hgraph::TimeSeriesReference output_{};
    std::map<std::uint64_t, std::pair<Wake, Give>> followers_{};
};

/// An object of an instance as the configuration of a node of it.
template <class Book>
struct Shared {
    std::shared_ptr<Book> book{};

    friend bool operator==(const Shared&, const Shared&) = default;
};

/// The kinds of service (SVC-4 to SVC-6, SVC-50), and a channel that an adaptor
/// of HGL serves (SVC-12).
enum class Kind { feed, subscribe, request, publish, channel };

/// What a run holds of a channel instance, whatever its types
/// (service_channels.h).
class LinkBook;

/// An instance as a run is composed: the objects its nodes hold, and the nodes
/// that `close` ranks.
struct Instance {
    Kind kind;
    /// The C++ types it was opened with.
    std::type_index types;
    Feedbacks feedbacks{};
    /// SVC-23: the input port to trace and how to finish opening it.
    const hgraph::WiringInstance* trace = nullptr;
    std::function<void(hgraph::Wiring&, Instance&, Feedbacks)> choose{};
    std::size_t adaptor = 0;
    hglrt::detail::CaptureWiring::Watch watch_feed{};
    std::shared_ptr<RequestBook> requests{};
    /// The `KeyBook` of its key type.
    std::shared_ptr<void> keys{};
    std::shared_ptr<PublishBook> published{};
    /// The `ChannelBook` of a channel's types (service_channels.h), and the
    /// `max_burst` its call says (SVC-16).
    std::shared_ptr<void> channel{};
    std::optional<i64> max_burst{};
    /// The same book, without its types.
    std::shared_ptr<LinkBook> link{};
    std::shared_ptr<OutputBook> output{};
    /// The adaptor's output, from `serve` to `close`.
    std::optional<hgraph::WiringPortRef> served{};

    const hgraph::WiringInstance* clock = nullptr;
    const hgraph::WiringInstance* entries = nullptr;
    const hgraph::WiringInstance* close = nullptr;
    /// `Post` or `Designate`: what reads the adaptor's output.
    const hgraph::WiringInstance* reads = nullptr;
    std::vector<const hgraph::WiringInstance*> senders{};
    std::vector<const hgraph::WiringInstance*> receivers{};
    std::vector<const hgraph::WiringInstance*> children{};
    /// Of a channel, what sends beside the child its call stands in.
    std::vector<const hgraph::WiringInstance*> beside{};
    /// Whether a child composed so far holds a client, and one was named.
    bool client_in_child = false;
    bool child_named = false;
    bool closed = false;
};

/// A channel instance that a native adaptor serves, as the graph that calls it
/// finds it (channel_calls.h).
struct ChannelSite {
    /// The type of `end`, a `channels::End`, which outlives the run.
    std::type_index types;
    void* end = nullptr;
    channels::Instance* instance = nullptr;
    /// Says to the instance that the run has a call of it, and how that
    /// receives (SVC-16). A run whose graphs compose none never says it.
    std::function<void()> called{};
    /// The outermost child that holds the call, and the nodes that send
    /// beside it, one for each site it holds (SVC-25).
    const hgraph::WiringInstance* child = nullptr;
    std::vector<const hgraph::WiringInstance*> beside{};
    /// The composition (`Set::compositions`) that last composed the call.
    std::size_t composed_in = 0;
};

/// Whether a site is the call that its graph has. It is settled before the run
/// starts, and the nodes that depend on it read it then.
struct Chosen {
    bool call = false;
};

/// One of several places where an adaptor's graph calls one channel. An ordinary
/// value chooses the one that is composed (CTRL-15), and that one alone is the
/// call (SVC-13, item 2).
struct CallSite {
    /// The instance it names.
    std::string name;
    /// How it receives (SVC-16).
    channels::Form form;
    std::optional<i64> max_burst{};
    std::shared_ptr<Chosen> chosen = std::make_shared<Chosen>();
    bool composed = false;
    /// It stands in a child that is composed while the run is under way, so
    /// that whether it is composed is not known before.
    bool later = false;
};

/// The places where one adaptor's graph calls one channel, in the order written.
struct CallSites {
    std::vector<CallSite> all{};
    /// Whether the graph reads the channel's members, which are the call's.
    bool members = false;
};

/// The instances of a run, by name, and its ids.
struct Set {
    std::shared_ptr<Ids> ids = std::make_shared<Ids>();
    std::map<std::string, Instance, std::less<>> instances{};
    std::map<std::string, ChannelSite, std::less<>> channels{};
    /// The sites of each channel that a graph calls at several, by the instance
    /// that each names and its place among them. An instance has one graph that
    /// calls it (SVC-13, item 4).
    std::map<std::pair<std::string, std::size_t>, std::shared_ptr<CallSites>> sites{};
    /// The instances whose client, or whose channel call, stands in a child
    /// composed since the root graph last named one, or since the innermost
    /// `Children` began, or may stand in one composed later. An ordinary value may
    /// leave the others that a child is written with out of it (CTRL-15).
    std::set<std::string, std::less<>> in_children{};
    /// How often graphs of the run began to be composed: once before it, and
    /// once for each child composed while it is under way.
    std::size_t compositions = 0;
    /// SVC-39: one group per adaptor. The entry belongs to none.
    std::size_t adaptor_count = 0;
    std::vector<Instance*> group{};
    std::optional<std::size_t> building{};
    std::map<std::size_t, std::set<Instance*>> calls{};
    /// SVC-40 item 6: sends placed beside children, by potential call
    /// site until the enclosing adaptor has composed its choices.
    std::map<std::pair<std::string, std::size_t>, const hgraph::WiringInstance*> sent_beside{};
    /// Timing alone follows request arguments and the sends of a child.
    std::map<const hgraph::WiringInstance*, std::vector<const hgraph::WiringInstance*>> arguments{};
};

/// The set of the run being composed on this thread; none outside one.
[[nodiscard]] std::shared_ptr<Set> composing() noexcept;

/// How often each channel instance is called, at each site, in each graph that
/// one composition builds, by the graph's wiring (SVC-13, item 2).
using Counts = std::map<std::tuple<const hgraph::Wiring*, std::string, std::size_t>, std::size_t>;

/// Has `set` be the thread's while it lives: one composition, of the run or of
/// a child of it that is composed later.
class Within {
  public:
    explicit Within(std::shared_ptr<Set> set, std::optional<std::size_t> adaptor = {}) noexcept;
    ~Within();
    Within(const Within&) = delete;
    Within& operator=(const Within&) = delete;

  private:
    std::shared_ptr<Set> before_;
    std::optional<std::size_t> adaptor_before_;
    std::set<std::string, std::less<>> noted_before_{};
    Counts counts_{};
    Counts* counts_before_;
};

/// Notes that `wiring` composes a call of the channel instance `name`, or a
/// child that holds one. A second fails the construction of the graph (SVC-13,
/// item 2; RUN-4). A child counts once, however often it starts (SVC-40).
void count_call(const hgraph::Wiring& wiring, std::string_view name, std::size_t site = 0);

/// The site `site` of the graph that calls the instance `name`; null where that
/// graph calls the channel at one place.
[[nodiscard]] CallSite* site_of(std::string_view name, std::size_t site);
/// Record the argument for timing when the child holding this site is named.
void note_beside(std::string_view name, std::size_t site, const hgraph::WiringInstance* send);
/// The same, whose call is composed: it is the graph's call. Fails the
/// construction where another site's is composed too (SVC-13, item 2; RUN-4).
CallSite* composed_site(std::string_view name, std::size_t site);

/// The C++ types of an instance as one type, for `typeid`. It is complete: the
/// `type_info` of a pointer to an incomplete type is another in each object file.
template <class... T>
struct Types {};

/// Adds the instance `name` to the thread's set. The compiler opens each once.
Instance& opened(std::string_view name, Kind kind, std::type_index types);
/// The instance `name` of the thread's set, which was opened so.
Instance& found(std::string_view name, Kind kind, std::type_index types);
/// Notes that `wiring` composes a client of `instance`: whether in a child.
bool in_child(const hgraph::Wiring& wiring, std::string_view name, Instance& instance, bool client = true);

/// Notes that a child composes a client of `name`, or its call.
void note_in_child(std::string_view name);
/// Fails the construction of a graph whose `timeout` is not more than zero
/// (SVC-7, item 4; RUN-4).
void check_timeout(duration timeout);
/// The `err` of a time-out (CSVC-16).
[[nodiscard]] error timed_out();
/// Notes what `serve_...` was given and the node that reads it.
void served(std::string_view name, Instance& instance, hgraph::WiringPortRef output,
            const hgraph::WiringInstance* reads);

/// Adds `builder` with its input endpoint built from `inputs`, without
/// interning it against another node (CSVC-14, SVC-51, EXPR-9). Defined in
/// `services.cpp` so this header does not bring in hgraph's full wiring front
/// end (`graph_wiring.h`).
hgraph::WiringPortRef add_unique(hgraph::Wiring& wiring, std::type_index type, hgraph::NodeBuilder builder,
                                 std::span<const hgraph::WiringPortRef> inputs, hgraph::Value scalars);

/// Adds the node `N`, one that hgraph interns with no other: two equal calls
/// are two clients (CSVC-14). `arguments` are its hook's, in order.
template <class N, class... Arguments>
hgraph::WiringPortRef add(hgraph::Wiring& wiring, const Arguments&... arguments) {
    using signature = hgraph::StaticNodeSignature<N>;
    using parameters = typename signature::wire_param_types;
    std::array<hgraph::WiringPortRef, signature::input_count()> inputs;
    // A node with no scalar has no schema of them.
    const auto* schema = signature::scalar_schema();
    hgraph::Value scalars =
        schema == nullptr ? hgraph::Value{} : hgraph::graph_wiring_detail::make_concrete_scalars(wiring, schema);
    [[maybe_unused]] std::size_t next = 0;
    const auto assign = [&]<class Parameter>(const auto& argument) {
        if constexpr (hgraph::static_node_detail::is_input_selector<Parameter>::value) {
            inputs[next++] = hgraph::graph_wiring_detail::adapt_source_for_input(
                wiring, hgraph::static_node_detail::input_selector_traits<Parameter>::ts_meta(),
                argument.erased());
        } else {
            scalars.as_bundle().begin_mutation()[Parameter::field_name.sv()].set(argument);
        }
    };
    [&]<std::size_t... I>(std::index_sequence<I...>) {
        (assign.template operator()<std::tuple_element_t<I, parameters>>(arguments), ...);
    }(std::index_sequence_for<Arguments...>{});
    return add_unique(wiring, typeid(N), hgraph::graph_wiring_detail::build_node_builder<N>(),
                      std::span<const hgraph::WiringPortRef>{inputs}, std::move(scalars));
}

} // namespace detail
} // namespace hglrt::services

template <class Book>
struct std::hash<hglrt::services::detail::Shared<Book>> {
    std::size_t operator()(const hglrt::services::detail::Shared<Book>& held) const {
        return std::hash<std::shared_ptr<Book>>{}(held.book);
    }
};
template <class Book>
struct hgraph::scalar_descriptor<hglrt::services::detail::Shared<Book>> {
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta() {
        return hglrt::detail::named_scalar_meta<hglrt::services::detail::Shared<Book>>(
            [] { return std::string{"hgl.service."} + typeid(Book).name(); });
    }
};

namespace hglrt::services {
namespace detail {

template <class Book>
using InstanceOf = hgraph::Scalar<"instance", Shared<Book>>;

/// What says that a call which is the only one of its graph is the call.
[[nodiscard]] Shared<Chosen> the_one_site();
/// What says whether the site `site` of the graph that calls the instance `name`
/// is the call.
[[nodiscard]] Shared<Chosen> chosen_at(std::string_view name, std::size_t site);

/// `requests` of a `Req` (CSVC-6), and what the adaptor assigns.
template <class Req>
using RequestsSchema = hgraph::TSD<request_key, hgraph::TS<Req>>;
template <class Resp>
using OutcomesSchema = hgraph::TSD<request_key, hgraph::TS<result<Resp>>>;

// ---- The nodes of an instance ----------------------------------------------

struct Clock {
    static constexpr auto name = "hgl.service.clock";

    static void start(InstanceOf<RequestBook> instance, hgraph::NodeView node, hgraph::NodeScheduler) {
        instance.value().book->clock_started(Wake{node});
    }
    static void eval(InstanceOf<RequestBook> instance, hgraph::NodeScheduler, hgraph::DateTime now) {
        instance.value().book->tick(now);
    }
};

template <class Req>
struct RequestEntries {
    static constexpr auto name = "hgl.service.requests";
    /// `requests` is valid and empty from the start (CSVC-24).
    static constexpr bool schedule_on_start = true;

    static void start(InstanceOf<RequestBook> instance, hgraph::NodeView node) {
        instance.value().book->entries_started(Wake{node});
    }
    static void eval(InstanceOf<RequestBook> instance, hgraph::DateTime now,
                     hgraph::Out<RequestsSchema<Req>> out) {
        const RequestBook::Change change = instance.value().book->entries(now);
        dict_delta<request_key, Req, Req> delta;
        for (const RequestBook::Added& entry : change.added) {
            delta.updated.insert_or_assign(entry.key, *static_cast<const Req*>(entry.request.get()));
        }
        for (const request_key& key : change.removed) {
            delta.removed.insert(key);
        }
        if (!out.valid() || !delta.updated.empty() || !delta.removed.empty()) {
            hglrt::publish(out, delta);
        }
    }
};

template <class Resp>
struct Post {
    static constexpr auto name = "hgl.service.post";

    static void eval(InstanceOf<RequestBook> instance,
                     hgraph::In<"outcomes", OutcomesSchema<Resp>> outcomes, hgraph::DateTime now) {
        for (const auto& [key, outcome] : outcomes.modified_items()) {
            if (fn_valid(outcome)) {
                instance.value().book->reply(keyed_detail::key_of<request_key>(key),
                                             std::make_shared<const result<Resp>>(outcome.value()), now);
            }
        }
    }
};

struct RequestClose {
    static constexpr auto name = "hgl.service.close";

    static void start(InstanceOf<RequestBook> instance, hgraph::NodeView node) {
        instance.value().book->close_started(Wake{node});
    }
    static void eval(InstanceOf<RequestBook> instance, hgraph::DateTime now) {
        instance.value().book->close(now);
    }
};

template <class K>
struct KeyEntries {
    static constexpr auto name = "hgl.service.keys";
    /// `keys` is valid and empty from the start (CSVC-24).
    static constexpr bool schedule_on_start = true;

    static void start(InstanceOf<KeyBook<K>> instance, hgraph::NodeView node) {
        instance.value().book->entries_started(Wake{node});
    }
    static void eval(InstanceOf<KeyBook<K>> instance, hgraph::Out<hgraph::TSS<K>> out) {
        const set_delta<K> delta = instance.value().book->entries();
        if (!out.valid() || !delta.added.empty() || !delta.removed.empty()) {
            hglrt::publish(out, delta);
        }
    }
};

template <class K>
struct KeyClose {
    static constexpr auto name = "hgl.service.close_keys";

    static void start(InstanceOf<KeyBook<K>> instance, hgraph::NodeView node) {
        instance.value().book->close_started(Wake{node});
    }
    static void eval(InstanceOf<KeyBook<K>> instance, hgraph::DateTime now) {
        instance.value().book->close(now);
    }
};

template <class S>
struct Designate {
    static constexpr auto name = "hgl.service.designate";

    static void eval(InstanceOf<OutputBook> instance,
                     hgraph::In<"output", hgraph::REF<S>, hgraph::InputValidity::Unchecked> output,
                     hgraph::DateTime now) {
        instance.value().book->designate(
            output.valid() ? output.value() : hgraph::TimeSeriesReference::empty(), now);
    }
};

// ---- The nodes of a call -----------------------------------------------------

/// A client of a `request`. Each new part joins with its own id (ERR-8).
struct Client {
    static constexpr auto name = "hgl.service.client";

    static void start(InstanceOf<RequestBook> instance, hgraph::State<requestor_id> id,
                      hgraph::Out<hgraph::TS<requestor_id>> out) {
        id.set(instance.value().book->join());
        out.set(id.get());
    }
    /// Its hook is never called: it has no input and asks for no evaluation.
    static void eval(InstanceOf<RequestBook>, hgraph::State<requestor_id>, hgraph::Out<hgraph::TS<requestor_id>>) {}
    static void stop(InstanceOf<RequestBook> instance, hgraph::State<requestor_id> id, hgraph::DateTime now) {
        instance.value().book->leave(id.get(), now);
    }
};

using ClientInput =
    hgraph::In<"client", hgraph::TS<requestor_id>, hgraph::InputActivity::Passive>;

/// Each tick of the argument is a request (SVC-6).
template <class Req>
struct Send {
    static constexpr auto name = "hgl.service.send";

    // CTRL-2, ERR-8: a new client samples a held request once, even
    // through a second child boundary where the argument itself is quiet.
    static void eval(InstanceOf<RequestBook> instance, hgraph::In<"client", hgraph::TS<requestor_id>> client,
                     hgraph::In<"argument", hgraph::TS<Req>> argument, hgraph::Scalar<"timeout", duration> timeout,
                     hgraph::DateTime now) {
        if (client.modified() || argument.modified()) {
            instance.value().book->send(client.value(), std::make_shared<const Req>(argument.value()),
                                        timeout.value(), now);
        }
    }
};

/// Delivers one response in a cycle, field by field (CSVC-7): `R` is the
/// schema of `response<Req, Resp>`, whose fields are the request and the
/// outcome.
template <class R, class Req, class Resp>
struct Receive {
    static constexpr auto name = "hgl.service.receive";

    static void start(InstanceOf<RequestBook> instance, ClientInput client, hgraph::NodeView node) {
        instance.value().book->receives(client.value(), Wake{node});
    }
    static void eval(InstanceOf<RequestBook> instance, ClientInput client, hgraph::DateTime now,
                     hgraph::Out<R> out) {
        const auto response = instance.value().book->receive(client.value(), now);
        if (!response.has_value()) {
            return;
        }
        const auto here = std::source_location::current();
        hglrt::publish(child<0>(out), *static_cast<const Req*>(response->request.get()), here);
        hglrt::publish(child<1>(out),
                       response->outcome ? *static_cast<const result<Resp>*>(response->outcome.get())
                                         : result<Resp>{std::unexpected(timed_out())},
                       here);
    }
};

/// Reads the responses of a call, so that hgraph keeps the node that delivers
/// them where the program reads none.
template <class R>
struct Kept {
    static constexpr auto name = "hgl.service.kept";

    static void eval(hgraph::In<"response", R, hgraph::InputActivity::Passive, hgraph::InputValidity::Unchecked>) {}
};

/// A client of a `subscribe`: it holds its argument as its key while that is
/// valid (CSVC-29).
template <class K>
struct SendKey {
    static constexpr auto name = "hgl.service.send_key";
    static constexpr bool schedule_on_start = true;

    static void start(InstanceOf<KeyBook<K>> instance, hgraph::State<requestor_id> id) {
        id.set(instance.value().book->join());
    }
    static void eval(InstanceOf<KeyBook<K>> instance, hgraph::State<requestor_id> id,
                     hgraph::In<"key", hgraph::TS<K>, hgraph::InputValidity::Unchecked> key, hgraph::DateTime now) {
        instance.value().book->hold(id.get(), key.valid() ? std::optional<K>{key.value()} : std::nullopt, now);
    }
    static void stop(InstanceOf<KeyBook<K>> instance, hgraph::State<requestor_id> id, hgraph::DateTime now) {
        instance.value().book->hold(id.get(), std::nullopt, now);
    }
};

/// A `publish`'s dictionary (CSVC-44), and what its clients' arguments are held
/// in: a reference to each, which hgraph gives an adaptor as the connection.
template <class S>
using DictionarySchema = hgraph::TSD<requestor_id, S>;

/// A client of a `publish`. It is evaluated at each tick of its argument, and
/// tells the instance only of what changes the entry: that the argument is
/// valid from now on, or not any more, or is another connection.
template <class S>
struct Publish {
    static constexpr auto name = "hgl.service.publish";
    /// A client built with its argument already valid joins at once (CSVC-45,
    /// item 1).
    static constexpr bool schedule_on_start = true;

    static void start(InstanceOf<PublishBook> instance, hgraph::State<requestor_id> id) {
        id.set(instance.value().book->join());
    }
    static void eval(InstanceOf<PublishBook> instance, hgraph::State<requestor_id> id,
                     hgraph::In<"argument", S, hgraph::InputValidity::Unchecked> argument,
                     hgraph::In<"reference", hgraph::REF<S>, hgraph::InputValidity::Unchecked> reference,
                     hgraph::DateTime now) {
        instance.value().book->hold(
            id.get(),
            fn_valid(argument) && reference.valid() ? std::optional{reference.value()} : std::nullopt, now);
    }
    static void stop(InstanceOf<PublishBook> instance, hgraph::State<requestor_id> id, hgraph::DateTime now) {
        instance.value().book->hold(id.get(), std::nullopt, now);
    }
};

using key_ticks::KeyTicks;

/// [`Publish`] of an argument with a dictionary in it. `keys` ticks as the keys
/// of one change, which the argument need not (SET-1).
template <class S>
struct PublishKeyed {
    static constexpr auto name = "hgl.service.publish_keyed";
    static constexpr bool schedule_on_start = true;

    static void start(InstanceOf<PublishBook> instance, hgraph::State<requestor_id> id) {
        Publish<S>::start(instance, std::move(id));
    }
    static void eval(InstanceOf<PublishBook> instance, hgraph::State<requestor_id> id,
                     hgraph::In<"argument", S, hgraph::InputValidity::Unchecked> argument,
                     hgraph::In<"reference", hgraph::REF<S>, hgraph::InputValidity::Unchecked> reference,
                     hgraph::In<"keys", hgraph::SIGNAL, hgraph::InputValidity::Unchecked> keys,
                     hgraph::DateTime now) {
        const requestor_id client = id.get();
        Publish<S>::eval(instance, std::move(id), std::move(argument), std::move(reference), now);
        if (keys.modified()) {
            instance.value().book->rekey(client, now);
        }
    }
    static void stop(InstanceOf<PublishBook> instance, hgraph::State<requestor_id> id, hgraph::DateTime now) {
        Publish<S>::stop(instance, std::move(id), now);
    }
};

/// The dictionary, valid and empty from the start (CSVC-44, item 3).
template <class S>
struct Published {
    static constexpr auto name = "hgl.service.published";
    static constexpr bool schedule_on_start = true;

    static void start(InstanceOf<PublishBook> instance, hgraph::NodeView node) {
        instance.value().book->entries_started(Wake{node});
    }
    static void eval(InstanceOf<PublishBook> instance, hgraph::DateTime now,
                     hgraph::Out<DictionarySchema<hgraph::REF<S>>> out) {
        const PublishBook::Change change = instance.value().book->entries();
        for (const requestor_id& client : change.left) {
            hgraph::remove(out, client);
        }
        for (const auto& [client, argument] : change.held) {
            hgraph::upsert(out, client, argument);
        }
        if (!out.valid()) {
            out.base().as_dict().begin_mutation(now).touch();
        }
    }
};

/// Whether `schema` has a set, a list or a dictionary in it, at any depth.
bool holds_collection(const hgraph::TSValueTypeMetaData& schema);

/// Changes `own` as `entries` changed in this cycle. The entries of `rekeyed`
/// have a dictionary whose keys did, with or without a tick (SET-1).
void copy_entries(const hgraph::TSOutputView& own, const hgraph::TSInputView& entries,
                  const std::vector<requestor_id>& rekeyed);

/// The dictionary of a type with a set, a list or a dictionary in it, as storage
/// of its own. Where an entry is a reference that is new, or another one,
/// hgraph does not tell in full what is inside such a part: a window in a
/// dictionary does not tick, a value there is not modified, and a set gives a
/// member it held as added (SVC-52, items 4 and 5).
template <class S>
struct Copied {
    static constexpr auto name = "hgl.service.copied";

    static void start(InstanceOf<PublishBook> instance, hgraph::NodeView node) {
        instance.value().book->copied_started(Wake{node});
    }
    static void eval(InstanceOf<PublishBook> instance, hgraph::In<"entries", DictionarySchema<S>> entries,
                     hgraph::Out<DictionarySchema<S>> out) {
        copy_entries(out.base(), entries.base(), instance.value().book->rekeyed());
    }
};

/// The near side of the feedback of a `publish` (SVC-53, CSVC-46). It reads the
/// far one as well, which holds what the near one held one step before.
template <class S>
struct Cross {
    static constexpr auto name = "hgl.service.cross";

    static void start(InstanceOf<PublishBook> instance, hgraph::NodeView node) {
        instance.value().book->cross_started(Wake{node});
    }
    static void eval(InstanceOf<PublishBook> instance, hgraph::In<"near", DictionarySchema<S>> near,
                     hgraph::In<"far", DictionarySchema<S>, hgraph::InputActivity::Passive,
                                hgraph::InputValidity::Unchecked> far) {
        instance.value().book->cross(near.base(), far.base());
    }
};

/// Its far side, which reads only what `Cross` wrote one step before.
template <class S>
struct Crossed {
    static constexpr auto name = "hgl.service.crossed";
    static constexpr bool schedule_on_start = true;

    static void start(InstanceOf<PublishBook> instance, hgraph::NodeView node) {
        instance.value().book->crossed_started(Wake{node});
    }
    static void eval(InstanceOf<PublishBook> instance, hgraph::Out<DictionarySchema<S>> out) {
        instance.value().book->deliver(out.base());
    }
};

/// The adaptor's output as a connection in a child. `Designate` writes a new
/// reference here itself, as hgraph writes what crosses into a child.
/// A fresh part samples the current designation as it starts (ERR-8).
template <class S>
struct Follow {
    static constexpr auto name = "hgl.service.follow";
    static constexpr bool schedule_on_start = true;

    static void start(InstanceOf<OutputBook> instance, hgraph::State<requestor_id> id, hgraph::NodeView node,
                      hgraph::Out<hgraph::REF<S>> out) {
        id.set(instance.value().book->follow(Wake{node}, &give));
        if (!instance.value().book->output().is_empty()) {
            out.set(instance.value().book->output());
        }
    }
    /// Its readers start after it, so what it gave as it started told none of
    /// them. It gives it again.
    static void eval(InstanceOf<OutputBook> instance, hgraph::State<requestor_id>,
                     hgraph::Out<hgraph::REF<S>> out) {
        if (out.valid()) {
            out.set(hgraph::TimeSeriesReference::empty());
            out.set(instance.value().book->output());
        }
    }
    static void stop(InstanceOf<OutputBook> instance, hgraph::State<requestor_id> id) {
        instance.value().book->unfollow(id.get());
    }

  private:
    static void give(const hgraph::NodeView& node, const hgraph::TimeSeriesReference& output, datetime now) {
        hgraph::Out<hgraph::REF<S>>{node.output(now), now}.set(output);
    }
};

/// The object of the `keys` of `instance`.
template <class K>
Shared<KeyBook<K>> keys_of(const Instance& instance) {
    return {std::static_pointer_cast<KeyBook<K>>(instance.keys)};
}

/// Adds the node that reads the output of the adaptor of `name`.
template <class S>
void designate(hgraph::Wiring& wiring, std::string_view name, Instance& instance, const hgraph::Port<S>& output) {
    served(name, instance, output.erased(),
           add<Designate<S>>(wiring, Shared<OutputBook>{instance.output}, output).peered_node());
}

/// The output of `instance`: the adaptor's own connection in the root graph,
/// and a node that follows it in a child, or before the adaptor is composed.
template <class S>
hgraph::Port<S> follow(hgraph::Wiring& wiring, Instance& instance, bool in_child) {
    if (!in_child && instance.served.has_value()) {
        return hgraph::Port<S>{wiring, *instance.served};
    }
    const hgraph::WiringPortRef out = add<Follow<S>>(wiring, Shared<OutputBook>{instance.output});
    if (!in_child) {
        instance.receivers.push_back(out.peered_node());
    }
    return hgraph::Port<hgraph::REF<S>>{wiring, out}.template as<S>();
}

} // namespace detail

/// The set of instances of a run, from its construction to its end the one
/// that the graphs composed on this thread find.
class Composing {
  public:
    Composing() : within_(std::make_shared<detail::Set>()) {}

  private:
    detail::Within within_;
};

/// CTRL-1, SVC-23, SVC-39: eager branches share a boundary large enough for
/// every ordinary choice. Only ports read in the composed branches
/// connect the host to the surrounding graph (TIME-2).
class SelectionReads {
  public:
    SelectionReads() : previous_(std::exchange(current_, this)) {
        if (const auto set = detail::composing()) {
            // Only inspected plans call begin_adaptor. The entry composes
            // after the last end_adaptor, when the current group is empty.
            tracing_ = set->adaptor_count != 0;
        }
    }
    ~SelectionReads() { current_ = previous_; }
    SelectionReads(const SelectionReads&) = delete;
    SelectionReads& operator=(const SelectionReads&) = delete;

    /// CTRL-14: each branch starts with fresh bindings but contributes
    /// to the same set of reads. Boundary ports need not have a producer
    /// node, so track assignment to the binding itself.
    static void incoming() {
        if (current_) {
            current_->replaced_.clear();
        }
    }

    static void replace(std::size_t local) {
        if (current_ && current_->tracing_) {
            current_->replaced_.insert(local);
        }
    }

    template <class S>
    static const hgraph::Port<S>& read(std::size_t local, const hgraph::Port<S>& port) {
        if (current_) {
            current_->observe(local);
            // CTRL-7, TIME-2: a composed read takes the whole input,
            // even if a helper uses only the declared fields or none.
            if constexpr (requires { port.own(); }) {
                static_cast<void>(port.own());
            }
        }
        return port;
    }

    /// Keep the shaped source when used. Otherwise the caller substitutes
    /// a silent port of the same type after composing the branches.
    bool input(std::size_t local, bool inherited = false) const {
        if (tracing_ && !used_.contains(local)) {
            return false;
        }
        // Only a capture of the enclosing selection in the same body
        // shares a local number with its source.
        if (inherited && previous_) {
            previous_->observe(local);
        }
        return true;
    }

  private:
    void observe(std::size_t local) {
        if (tracing_ && !replaced_.contains(local)) {
            used_.insert(local);
        }
    }

    inline static thread_local SelectionReads* current_ = nullptr;
    SelectionReads* previous_;
    bool tracing_ = false;
    std::set<std::size_t> replaced_{};
    std::set<std::size_t> used_{};
};

/// The children of one `if` or `switch`, from before they are composed until
/// `holding` has named their node: it finds what they hold, and nothing that the
/// graphs around them composed before.
class Children {
  public:
    Children();
    ~Children();
    Children(const Children&) = delete;
    Children& operator=(const Children&) = delete;

  private:
    std::shared_ptr<detail::Set> set_;
    std::set<std::string, std::less<>> before_{};
};

/// A client, or the call of a channel, that a child holds: the instance it
/// names, and for a channel that the graph calls at several places, which one.
struct Held {
    template <class Name>
        requires std::convertible_to<const Name&, std::string_view>
    Held(const Name& name, std::size_t site = 0) : name(name), site(site) {}

    std::string_view name;
    std::size_t site;
};

namespace detail {
/// Notes that a child composed while the run is under way may hold each of
/// `held`: which of them it composes is not known before.
void composed_later(std::initializer_list<Held> held);

/// ERR-8, SVC-4: a feed in a deferred child is an input even before
/// the child composer runs. Keep its reader outside every enclosing part.
inline void watch_feed(const Instance& instance) {
    if (instance.watch_feed) {
        for (auto* scope = hglrt::detail::CaptureWiring::current; scope; scope = scope->outer) {
            scope->watches.push_back(instance.watch_feed);
        }
    }
}
} // namespace detail

/// [`hglrt::deferred_composer`] of a child that holds a client: the child,
/// composed while the run is under way, finds the run's set. `held` are the
/// clients and the channel calls written in it.
template <class Compose>
std::function<hgraph::CompiledSubGraph(hgraph::Wiring&)>
deferred_composer(Compose&& compose, std::initializer_list<Held> held) {
    detail::composed_later(held);
    // The owning adaptor outlives its initial composition. An ordinary
    // choice in the child decides which calls it makes (CTRL-1, SVC-39).
    const auto set = detail::composing();
    const auto owner = set ? set->building : std::nullopt;
    return hglrt::deferred_composer(
        [set, owner, compose = std::forward<Compose>(compose)](hgraph::Wiring& live) mutable {
            const detail::Within resumed(set, owner);
            return compose(live);
        });
}

// ---- Opening an instance -----------------------------------------------------

/// Opens the instance `name` of a `feed` of `S` (SVC-4).
template <class S>
void open_feed(std::string_view name) {
    auto& instance = detail::opened(name, detail::Kind::feed, typeid(S));
    instance.watch_feed = [&instance, id = std::string{name}](
                              hgraph::Wiring& parent, hglrt::detail::CaptureWiring::Pulse ticks) {
        auto source = detail::follow<S>(parent, instance, detail::in_child(parent, id, instance, false));
        return hgraph::wire<hglrt::detail::CaptureTick<S>>(parent, ticks, source);
    };
}

/// Opens the instance `name` of a `subscribe` from `K` to `S` (SVC-5), and gives
/// its `keys`, through a feedback where `fed_back` (SVC-23).
template <class K, class S>
hgraph::Port<hgraph::TSS<K>> open_subscribe(hgraph::Wiring& wiring, std::string_view name, bool fed_back) {
    detail::Instance& instance = detail::opened(name, detail::Kind::subscribe, typeid(detail::Types<K, S>));
    instance.feedbacks.request = fed_back;
    instance.keys = std::make_shared<detail::KeyBook<K>>(detail::composing()->ids, fed_back);
    const hgraph::WiringPortRef keys =
        detail::add<detail::KeyEntries<K>>(wiring, detail::keys_of<K>(instance));
    instance.entries = keys.peered_node();
    if (fed_back) {
        instance.close = detail::add<detail::KeyClose<K>>(wiring, detail::keys_of<K>(instance)).peered_node();
    }
    return hgraph::Port<hgraph::TSS<K>>{wiring, keys};
}

/// Opens the instance `name` of a `request` from `Req` to `Resp` (SVC-6), and
/// gives its `requests`.
template <class Req, class Resp>
hgraph::Port<detail::RequestsSchema<Req>> open_request(hgraph::Wiring& wiring, std::string_view name,
                                                       Feedbacks feedbacks) {
    detail::Instance& instance = detail::opened(name, detail::Kind::request, typeid(detail::Types<Req, Resp>));
    instance.feedbacks = feedbacks;
    instance.requests = std::make_shared<detail::RequestBook>(detail::composing()->ids, feedbacks);
    const detail::Shared<detail::RequestBook> shared{instance.requests};
    instance.clock = detail::add<detail::Clock>(wiring, shared).peered_node();
    const hgraph::WiringPortRef requests = detail::add<detail::RequestEntries<Req>>(wiring, shared);
    instance.entries = requests.peered_node();
    instance.close = detail::add<detail::RequestClose>(wiring, shared).peered_node();
    return hgraph::Port<detail::RequestsSchema<Req>>{wiring, requests};
}

/// Add the feedback of a publish only when selected (SVC-53).
template <class S>
auto cross_publish(hgraph::Wiring& wiring, detail::Instance& instance,
                   detail::Shared<detail::PublishBook> shared,
                   const hgraph::Port<detail::DictionarySchema<S>>& near) {
    const hgraph::Port<detail::DictionarySchema<S>> crossed{wiring, detail::add<detail::Crossed<S>>(wiring, shared)};
    // As the clock of the instance it is before its clients, and `Cross` is
    // after them: it has taken what is due before the next is written.
    instance.clock = crossed.erased().peered_node();
    instance.close = detail::add<detail::Cross<S>>(wiring, shared, near, crossed).peered_node();
    return crossed;
}

/// Opens the instance `name` of a `publish` of `S` (SVC-50), and gives its
/// dictionary (SVC-52), through a feedback where `fed_back` (SVC-53).
template <class S>
hgraph::Port<detail::DictionarySchema<S>> open_publish(hgraph::Wiring& wiring, std::string_view name,
                                                       bool fed_back) {
    detail::Instance& instance = detail::opened(name, detail::Kind::publish, typeid(S));
    instance.published = std::make_shared<detail::PublishBook>(detail::composing()->ids);
    const detail::Shared<detail::PublishBook> shared{instance.published};
    const hgraph::WiringPortRef entries = detail::add<detail::Published<S>>(wiring, shared);
    instance.entries = entries.peered_node();
    auto near = hgraph::Port<detail::DictionarySchema<hgraph::REF<S>>>{wiring, entries}
                    .template as<detail::DictionarySchema<S>>();
    if (detail::holds_collection(*hgraph::schema_descriptor<S>::ts_meta())) {
        near = hgraph::Port<detail::DictionarySchema<S>>{wiring, detail::add<detail::Copied<S>>(wiring, shared, near)};
    }
    if (!fed_back) {
        return near;
    }
    return cross_publish<S>(wiring, instance, shared, near);
}

/// SVC-23, SVC-39: delimit the calls and assignments of one adaptor.
void begin_adaptor(std::initializer_list<std::string_view> names);
/// Choose feedbacks after the adaptor has assigned every output.
void end_adaptor(hgraph::Wiring& wiring);
/// Reject cycles in the chosen graph before closing its instances.
void check_cycles();

/// SVC-23: choose before scheduling the first change of keys.
template <class K, class S>
auto open_wired_subscribe(hgraph::Wiring& wiring, std::string_view name, bool) {
    auto keys = open_subscribe<K, S>(wiring, name, false);
    auto& opened = detail::found(name, detail::Kind::subscribe, typeid(detail::Types<K, S>));
    opened.trace = opened.entries;
    opened.choose = [](hgraph::Wiring& root, detail::Instance& instance, Feedbacks timing) {
        instance.feedbacks = timing;
        const auto shared = detail::keys_of<K>(instance);
        shared.book->timing(timing.request);
        if (timing.request) {
            instance.close = detail::add<detail::KeyClose<K>>(root, shared).peered_node();
        }
    };
    return keys;
}

/// SVC-24: a different service output may already require the first feedback.
template <class Req, class Resp>
auto open_wired_request(hgraph::Wiring& wiring, std::string_view name, Feedbacks known) {
    auto requests = open_request<Req, Resp>(wiring, name, known);
    auto& opened = detail::found(name, detail::Kind::request, typeid(detail::Types<Req, Resp>));
    opened.trace = opened.entries;
    opened.choose = [](hgraph::Wiring&, detail::Instance& instance, Feedbacks timing) {
        instance.feedbacks = timing;
        instance.requests->timing(timing);
    };
    return requests;
}

/// SVC-53: give the adaptor a reference, then designate either the
/// published dictionary or its far side. Clients always precede the near side.
template <class S>
auto open_wired_publish(hgraph::Wiring& wiring, std::string_view name, bool) {
    using Dictionary = detail::DictionarySchema<S>;
    auto near = open_publish<S>(wiring, name, false);
    auto& opened = detail::found(name, detail::Kind::publish, typeid(S));
    // This reference is internal. It must not consume a client id.
    opened.output = std::make_shared<detail::OutputBook>(std::make_shared<detail::Ids>());
    const auto port = detail::add<detail::Follow<Dictionary>>(
        wiring, detail::Shared<detail::OutputBook>{opened.output});
    opened.trace = port.peered_node();
    opened.choose = [near](hgraph::Wiring& root, detail::Instance& instance, Feedbacks timing) {
        const detail::Shared<detail::PublishBook> shared{instance.published};
        const auto selected = timing.request ? cross_publish<S>(root, instance, shared, near) : near;
        const auto* reads = detail::add<detail::Designate<Dictionary>>(
            root, detail::Shared<detail::OutputBook>{instance.output}, selected).peered_node();
        instance.reads = reads;
    };
    return hgraph::Port<hgraph::REF<Dictionary>>{wiring, port}.template as<Dictionary>();
}

// ---- Serving it --------------------------------------------------------------

/// Has `output`, what the adaptor assigns, serve the `feed` `name`.
template <class S>
void serve_feed(hgraph::Wiring& wiring, std::string_view name, const hgraph::Port<S>& output) {
    detail::designate(wiring, name, detail::found(name, detail::Kind::feed, typeid(S)), output);
}

/// Has the dictionary `streams` serve the `subscribe` `name` (SVC-9).
template <class K, class S>
void serve_subscribe(hgraph::Wiring& wiring, std::string_view name,
                     const hgraph::Port<hgraph::TSD<K, S>>& streams) {
    detail::designate(wiring, name,
                      detail::found(name, detail::Kind::subscribe, typeid(detail::Types<K, S>)), streams);
}

/// Has the dictionary `outcomes` serve the `request` `name` (SVC-9, CSVC-6).
template <class Req, class Resp>
void serve_request(hgraph::Wiring& wiring, std::string_view name,
                   const hgraph::Port<detail::OutcomesSchema<Resp>>& outcomes) {
    detail::Instance& instance =
        detail::found(name, detail::Kind::request, typeid(detail::Types<Req, Resp>));
    detail::served(name, instance, outcomes.erased(),
                   detail::add<detail::Post<Resp>>(
                       wiring, detail::Shared<detail::RequestBook>{instance.requests}, outcomes)
                       .peered_node());
}

// ---- A call --------------------------------------------------------------------

/// A call of the `feed` `name`: its one output (SVC-4, SVC-22).
template <class S>
hgraph::Port<S> feed(hgraph::Wiring& wiring, std::string_view name) {
    detail::Instance& instance = detail::found(name, detail::Kind::feed, typeid(S));
    detail::watch_feed(instance);
    return detail::follow<S>(wiring, instance, detail::in_child(wiring, name, instance));
}

/// A call of the `subscribe` `name` with `key`: a client that holds the key,
/// and the dictionary that the adaptor assigns. The caller reads its entry as
/// `dictionary[key]` (SVC-37).
template <class K, class S>
hgraph::Port<hgraph::TSD<K, S>> subscribe(hgraph::Wiring& wiring, std::string_view name,
                                          const hgraph::Port<hgraph::TS<K>>& key) {
    detail::Instance& instance =
        detail::found(name, detail::Kind::subscribe, typeid(detail::Types<K, S>));
    const bool in_child = detail::in_child(wiring, name, instance);
    const auto send = detail::add<detail::SendKey<K>>(wiring, detail::keys_of<K>(instance), key);
    if (!in_child) {
        instance.senders.push_back(send.peered_node());
    }
    return detail::follow<hgraph::TSD<K, S>>(wiring, instance, in_child);
}

/// A call of the `request` `name` with `argument` (SVC-6, SVC-7): a client of
/// its own, however equal to another call, and its responses, of the schema `R`
/// of `response<Req, Resp>`.
template <class R, class Req, class Resp>
hgraph::Port<R> request(hgraph::Wiring& wiring, std::string_view name,
                        const hgraph::Port<hgraph::TS<Req>>& argument, duration timeout) {
    static_assert(hglrt::detail::field_count<R> == 2, "a response has a request and an outcome (CSVC-7)");
    detail::check_timeout(timeout);
    detail::Instance& instance =
        detail::found(name, detail::Kind::request, typeid(detail::Types<Req, Resp>));
    const detail::Shared<detail::RequestBook> shared{instance.requests};
    const hgraph::Port<hgraph::TS<requestor_id>> client{wiring, detail::add<detail::Client>(wiring, shared)};
    const auto send = detail::add<detail::Send<Req>>(wiring, shared, client, argument, timeout);
    const hgraph::Port<R> received{wiring, detail::add<detail::Receive<R, Req, Resp>>(wiring, shared, client)};
    detail::add<detail::Kept<R>>(wiring, received);
    if (!detail::in_child(wiring, name, instance)) {
        instance.senders.push_back(client.node());
        instance.senders.push_back(send.peered_node());
        instance.receivers.push_back(received.node());
        if (detail::composing()->building) {
            detail::composing()->arguments[received.node()].push_back(send.peered_node());
        }
    }
    return received;
}

/// A call of the `publish` `name` with `argument` (SVC-51): a client of its own,
/// however equal to another call. It gives nothing.
template <class S>
void publish(hgraph::Wiring& wiring, std::string_view name, const hgraph::Port<S>& argument) {
    detail::Instance& instance = detail::found(name, detail::Kind::publish, typeid(S));
    const detail::Shared<detail::PublishBook> shared{instance.published};
    const auto client = [&] {
        if constexpr (detail::KeyTicks<S>::any) {
            return detail::add<detail::PublishKeyed<S>>(wiring, shared, argument, argument,
                                                        detail::KeyTicks<S>::of(wiring, argument));
        } else {
            return detail::add<detail::Publish<S>>(wiring, shared, argument, argument);
        }
    }();
    if (!detail::in_child(wiring, name, instance)) {
        instance.senders.push_back(client.peered_node());
    }
}

/// The call of the `feed` `name` as what the compiler calls a graph with.
template <class S>
struct Feed {
    std::string_view name;

    hgraph::Port<S> operator()(hgraph::Wiring& wiring) const { return feed<S>(wiring, name); }
};

/// The call of the `subscribe` `name`: `Entry` is the node that the compiler
/// writes for `dictionary[key]` (SVC-37), which gives a reference to the stream.
template <class K, class S, class Entry>
struct Subscribe {
    std::string_view name;

    hgraph::Port<S> operator()(hgraph::Wiring& wiring, const hgraph::Port<hgraph::TS<K>>& key) const {
        const auto streams = subscribe<K, S>(wiring, name, key);
        return hgraph::wire<Entry>(wiring, streams, key).template as<S>();
    }
};

/// The call of the `request` `name`. Its time-out is an option, which the
/// compiler writes before the inputs.
template <class R, class Req, class Resp>
struct Request {
    std::string_view name;

    hgraph::Port<R> operator()(hgraph::Wiring& wiring, duration timeout,
                               const hgraph::Port<hgraph::TS<Req>>& argument) const {
        return request<R, Req, Resp>(wiring, name, argument, timeout);
    }
};

/// The call of the `publish` `name`, as what the compiler calls a graph with.
template <class S>
struct Publish {
    std::string_view name;

    void operator()(hgraph::Wiring& wiring, const hgraph::Port<S>& argument) const {
        publish<S>(wiring, name, argument);
    }
};

/// Names `child`, a node of the root graph, as the outermost child that is
/// written with a client of each of `names`, at any depth, or the call of a
/// channel. It holds those that it composed, or that it may compose later: one
/// that an ordinary value left out ranks nothing and is no call (CTRL-15). So it
/// is named once it is composed, and before another is.
void holds(hgraph::Wiring& wiring, const hgraph::WiringInstance* child, std::initializer_list<Held> names);

/// Counts the child that `wiring` composes as a call of each channel among
/// `names` that an adaptor of HGL serves (`detail::count_call`).
void counts(const hgraph::Wiring& wiring, std::initializer_list<Held> names);

/// [`holds`] of the child that gives `result`, where `wiring` composes the root
/// graph: a child of a child is within one that is named. In a child, hgraph
/// drops a node that nothing reads, and the clients in it, so there the node is
/// kept (SVC-3, SVC-51). Gives `result`.
template <class S>
hgraph::Port<S> holding(hgraph::Wiring& wiring, const hgraph::Port<S>& result,
                        std::initializer_list<Held> names) {
    counts(wiring, names);
    if (wiring.kind() == hgraph::WiringKind::TopLevel) {
        holds(wiring, result.node(), names);
    } else {
        detail::add<detail::Kept<S>>(wiring, result);
    }
    return result;
}

/// What a child that gives nothing has as its result where it holds a client:
/// `holding` needs a node to name, which hgraph's children with no result do
/// not give. It never ticks.
using Nothing = hgraph::TS<bool>;

/// The graph `G` of a child with no result, as one that gives `Nothing`.
template <class G, class Compose = decltype(&G::compose)>
struct Sink;
template <class G, class... Inputs>
struct Sink<G, void (*)(hgraph::Wiring&, Inputs...)> {
    static constexpr auto name = G::name;

    static hgraph::Port<Nothing> compose(hgraph::Wiring& wiring, Inputs... inputs) {
        G::compose(wiring, std::move(inputs)...);
        return never<Nothing>(wiring);
    }
};

/// [`holding`] of a child whose result is `S`, of `Nothing`, which nothing reads.
template <class S>
void holding_sink(hgraph::Wiring& wiring, const hgraph::Port<S>& result, std::initializer_list<Held> names) {
    holding(wiring, result, names);
    if (wiring.kind() == hgraph::WiringKind::TopLevel) {
        detail::add<detail::Kept<S>>(wiring, result);
    }
}

// ---- Closing it ----------------------------------------------------------------

/// Closes the instance `name`, once every client in the root graph and every
/// child that holds one is composed: ranks its nodes against its clients. The
/// plan of the run has no cycle of connections (SVC-39).
void close(hgraph::Wiring& wiring, std::string_view name);

} // namespace hglrt::services

// The channels that native adaptors serve (the language's SVC-14 to SVC-20,
// SVC-30, SVC-31, SVC-47; core's services contract, CSVC-1 to CSVC-42): the
// connector's logic, and the nodes of a call. connector.h is what a provider
// sees of it.
//
// A program makes one `Adaptors` before its run, and binds each channel
// instance on it, in the order of the `bind` statements:
//
//     ::hglrt::channels::Adaptors adaptors_;
//     auto& file_ = adaptors_.bind<file_reader_hgl>({.file_name_hgl = "a.txt"}, {.names = {...}});
//     // in the entry, on the root's wiring
//     auto wake_ = adaptors_.wake(wiring_, file_);
//     auto status_ = ::hglrt::channels::status(wiring_, wake_, file_);
//     auto lines_ = ::hglrt::channels::take<Form::plain, Schema>(wiring_, wake_, file_);
//
// An instance is an object of the run and no node: it holds the pending
// arrivals, the settings that wait, and the provider's object. No arrival
// crosses hgraph. What crosses is a wake, one root push source for each
// instance whose value means nothing: a call in a child reads it as an outer
// connection, as no push source may stand in a nested graph.
//
// Two marks bound each cycle, which hgraph gives through a lifecycle observer.
// `begin_cycle` fixes what the cycle may take and pops the setting it delivers,
// so that nothing made while it runs joins it (CSVC-1, CSVC-13). `end_cycle`
// makes the next cycle due for what is left. Between the two nothing sends on
// the wake, so no send is spent on the cycle under way.
#pragma once

#include <hglrt/arrivals.h>
#include <hglrt/collections.h>
#include <hglrt/connector.h>
#include <hglrt/endpoints.h>
#include <hglrt/failure.h>
#include <hglrt/keyed.h>
#include <hglrt/list_endpoints.h>
#include <hglrt/run_pools.h>
#include <hglrt/services.h>
#include <hglrt/structs.h>
#include <hglrt/values.h>

#include <hgraph/runtime/lifecycle_observer.h>
#include <hgraph/types/generated.h>
#include <hgraph/types/metadata/type_realization.h>

#include <algorithm>
#include <array>
#include <condition_variable>
#include <cstddef>
#include <cstdint>
#include <deque>
#include <exception>
#include <functional>
#include <memory>
#include <mutex>
#include <optional>
#include <source_location>
#include <stdexcept>
#include <string>
#include <string_view>
#include <thread>
#include <tuple>
#include <type_traits>
#include <typeinfo>
#include <utility>
#include <vector>

namespace hglrt {

namespace codes {
/// The final `failed` of a link that sets its status faster than its settings
/// are delivered (CSVC-34).
inline constexpr std::string_view channel_flapping = "channel.flapping";
} // namespace codes

namespace channels {

/// How a call receives its channel's arrivals (SVC-16), or that no call names
/// the instance, which then holds none (CSVC-39).
enum class Form { plain, burst, conflate, uncalled };

/// What a failure of an adaptor's call names (CSVC-30).
struct Names {
    /// The adaptor, `file_reader`.
    str adaptor{};
    /// The channel with its generic arguments, `ticks<i64>`.
    str channel{};
    /// SVC-3: only the default instance has no path.
    std::optional<str> path{};
    std::source_location bind{}; // ERR-17.5
};

/// What a channel instance is made with: the connector's options of its `bind`
/// (SVC-20, SVC-44), each with core's default, and the form of its call.
struct Settings {
    Names names{};
    Form form = Form::plain;
    /// How many arrivals may be pending (CSVC-2), where the `bind` writes it.
    std::optional<i64> max_pending{};
    /// How many settings may wait (CSVC-34).
    i64 max_status_pending = 100;
    /// The most arrivals one cycle takes under `burst`, or all (SVC-16).
    std::optional<i64> max_burst{};
};

/// The bound on the pending arrivals of a `bind` that writes none (CSVC-10).
inline constexpr i64 default_max_pending = 10'000;

/// A status as a cycle delivers it, with the error of a `failed` (CSVC-13).
struct Setting {
    channel_status status;
    std::optional<error> failure{};
};

/// A channel instance that a native adaptor serves, whatever its types: its
/// life, its status and its reset. The run's calls are made on the run's
/// thread, and the setters from any. `mutex_` guards every member but
/// `delivered_` and `beside_`, which only the run's thread reads. That thread
/// alone changes `resets_`, and so reads it without the lock. No call of the
/// adaptor's is made with it held.
class Instance {
  public:
    explicit Instance(Settings settings);
    Instance(const Instance&) = delete;
    Instance& operator=(const Instance&) = delete;
    virtual ~Instance() = default;

    [[nodiscard]] std::source_location bind_site() const { return settings_.names.bind; }

    // ---- The run ----

    /// Fails where `max_burst` is not what SVC-16, items 2 and 4, ask of it.
    void judge(std::optional<i64> max_burst) const;
    /// Says that a call receives the arrivals in `form`, before the run: an
    /// instance made as `Form::uncalled` has none until then (CSVC-39).
    void receives(Form form, std::optional<i64> max_burst);

    /// Gives what makes a cycle due. It is called with the instance's lock held.
    void wakes(std::function<void()> wake);

    /// Makes the adaptor and starts it, in the run's start phase (CSVC-9,
    /// CSVC-18). A failure closes the instance and is thrown again, naming it.
    void start(datetime now);

    /// Stops the adaptor where a terminal `failed` asks for it (CSVC-42). It is
    /// called once the cycle has begun for every instance of the run, so that
    /// what the `stop` offers another joins a later cycle, and before any node
    /// runs.
    void stop_ended(datetime now);

    /// The cycle under way has ended: what is left makes the next one due,
    /// arrivals only where the call is live (CSVC-19). The tokens of what the
    /// cycle took are moved to `done`, to be let go with no lock held once the
    /// cycle has ended for every instance of the run (CSVC-9, item 9).
    void end_cycle(std::vector<HeldToken>& done);

    /// The run stops: closes the instance, and stops the adaptor where it is
    /// started (CSVC-18).
    void stop(datetime now);

    /// Closes the instance, stopping nothing.
    void close();

    /// The run is over, and the instance closed: drops the arrivals that no
    /// cycle took (CSVC-31, item 3), and moves every token still held to `left`,
    /// those of a cycle that never ended among them.
    void drop_arrivals(std::vector<HeldToken>& left);

    /// Destroys the provider's object, whose destructor joins its threads: they
    /// may still call a connector of the run.
    virtual void drop_adaptor() = 0;

    // ---- The call ----

    /// The call is live from `now`, or no longer (CSVC-19).
    void live(bool is_live, datetime now);

    /// Gives the node that sends beside the call's child, which is evaluated
    /// in each cycle in which the call becomes live.
    void sends_beside(services::detail::Wake node) { beside_ = node; }

    /// Whether the call sends its argument at `now`: it is live, and the
    /// argument ticked or the call's child starts in this cycle (CSVC-20).
    [[nodiscard]] bool sends(bool ticked, datetime now);

    /// A tick of `reset` (SVC-47): starts the adaptor again where a terminal
    /// `failed` ended it and has been delivered, and else does nothing.
    void reset(datetime now);

    /// Which opening of the instance this is, or none where it is closed: a
    /// reset opens another (CSVC-31, CSVC-42). It may be asked on any thread.
    [[nodiscard]] std::optional<std::size_t> opening() const {
        const Lock held = locked();
        return open_ ? std::optional{resets_} : std::nullopt;
    }

    /// The setting the cycle under way delivers, or none.
    [[nodiscard]] const std::optional<Setting>& delivered() const noexcept { return delivered_; }

  protected:
    using Lock = std::unique_lock<std::mutex>;

    /// The provider's object is made, started and stopped.
    virtual void make_adaptor() = 0;
    virtual void start_adaptor() = 0;
    virtual void stop_adaptor() = 0;

    // The arrivals, which a channel with a result type has. Each is called with
    // the lock held.
    virtual void fix_arrivals() {}
    /// The cycle has ended, or the run where `over`: moves the tokens that are
    /// due to `done`.
    virtual void settle_arrivals(bool /*over*/, std::vector<HeldToken>& /*done*/) {}
    virtual void release_waiting() {}
    [[nodiscard]] virtual bool arrivals_pending() const { return false; }

    /// The connector's setters.
    void make_setting(Setting setting);
    void make_terminal(error failure);

    /// Calls the adaptor's input entry with `entry`, where the instance is
    /// still open, then stops the adaptor where a terminal `failed` was made
    /// meanwhile.
    void call_input(datetime now, const std::function<void()>& entry);

    /// Whether what is sent now reaches the adaptor: not while it is stopped,
    /// nor in the cycle of the reset that starts it (CSVC-40, CSVC-42).
    [[nodiscard]] bool receives();

    /// Makes a cycle due for an arrival, where the call is live (CSVC-19). It is
    /// a later one than any under way (SVC-19).
    void arrived(const Lock& held);

    /// The number of an offer accepted now that comes with a token, above that of
    /// every one before, whichever instance took it.
    [[nodiscard]] static std::uint64_t next_offer() noexcept;

    /// Whether the run is calling the adaptor on this thread.
    [[nodiscard]] bool called_here(const Lock& held) const;

    [[nodiscard]] Lock locked() const { return Lock{mutex_}; }

    /// Whether the instance is open, and in `opening` where one is given.
    [[nodiscard]] bool open_in(std::optional<std::size_t> opening, const Lock&) const {
        return open_ && (!opening.has_value() || *opening == resets_);
    }

    /// How many times a reset has started the adaptor: what was sent before
    /// one is forgotten after it (CSVC-42, item 5).
    [[nodiscard]] std::size_t resets() const noexcept { return resets_; }

    Settings settings_;
    bool open_ = false;

  private:
    friend class Adaptors;
    /// With every instance locked, fix arrivals and deliver one setting
    /// (initially not_connected, CSVC-22).
    void begin_cycle(const Lock&);

    /// Where a terminal `failed` stands: none, waiting for its cycle, or
    /// delivered, after which a reset starts the adaptor.
    enum class Terminal { none, waiting, delivered };

    void open_and_start(Lock& held, const char* phase, datetime now);
    void stop_where_due(Lock& held, const char* phase, datetime now);
    void call(Lock& held, const char* phase, datetime now, const std::function<void()>& made);
    void terminate(error failure, const Lock& held);
    void close(const Lock& held);
    void wake(const Lock& held);

    mutable std::mutex mutex_;
    std::function<void()> wake_;
    std::deque<Setting> waiting_;
    std::optional<Setting> delivered_;
    std::optional<std::thread::id> caller_;
    std::optional<datetime> live_since_;
    /// Read by the run's thread alone.
    services::detail::Wake beside_{};
    std::size_t resets_ = 0;
    Terminal terminal_ = Terminal::none;
    bool started_ = false;
    bool stop_due_ = false;
    /// Whether the first cycle has begun: nothing wakes the run before it, as
    /// the status has that cycle run at the run's start (CSVC-22).
    bool begun_ = false;
    bool in_cycle_ = false;
    bool reset_now_ = false;
};

namespace detail {

/// An instance as the connector `C`, `link` or a `connector<D>`: its setters.
template <class C>
class Linked : public Instance, public C {
  public:
    using Instance::Instance;

    void set_status(channel_status status) final {
        if (status == channel_status::failed) {
            throw std::invalid_argument("hglrt: a `failed` carries an error: `set_failed` sets it");
        }
        make_setting(Setting{status});
    }
    void set_failed(error failure) final {
        make_setting(Setting{channel_status::failed, std::move(failure)});
    }
    void end_failed(error failure) final { make_terminal(std::move(failure)); }
    [[nodiscard]] BufferPool buffer_pool() const final { return pool_; }

  private:
    /// The instance is made as its run is, on the run's thread. An adaptor may ask on any.
    const BufferPool pool_ = run_pools::own();
};

/// The arrivals of a channel whose result's delta is D, and its offers: the
/// bound and the lock over what arrivals.h holds. `Schema` is the form of the
/// result type, whose parts say which offers collapse and how they merge
/// (CSVC-11, CSVC-20), or void where D is its value: no two collapse then, and
/// under `conflate` the later replaces the earlier.
template <class D, class Schema = void>
class Receiving : public Linked<connector<D>> {
  public:
    using Linked<connector<D>>::Linked;

    // Of either offer, `with` ends as what is to be let go: itself where the
    // offer is no arrival, and under `conflate` the one it replaced. That is done
    // with the lock free, as the end of a token may call the connector.

    [[nodiscard]] bool try_send(D delta, token with = {}) final {
        return try_send(std::move(delta), std::move(with), std::nullopt);
    }
    void send_blocking(D delta, token with = {}) final {
        send_blocking(std::move(delta), std::move(with), std::nullopt);
    }

    /// Offers `delta` to the opening `opening` of the channel alone, where one
    /// is given (`Instance::opening`).
    [[nodiscard]] bool try_send(D delta, token with, std::optional<std::size_t> opening) {
        auto held = this->locked();
        const bool taken = this->open_in(opening, held) && accepted(delta, with, held);
        held.unlock();
        with.reset();
        return taken;
    }
    /// `delta` is a reference, so that an offer is moved only with the lock held,
    /// as it is accepted or begins to wait.
    void send_blocking(D&& delta, token with, std::optional<std::size_t> opening) {
        auto held = this->locked();
        if (this->open_in(opening, held)) {
            accept_or_wait(delta, with, held);
        }
        held.unlock();
        with.reset();
    }

    /// The arrival a cycle takes under the call alone (CSVC-3): the earliest
    /// that was pending as it began, or none.
    [[nodiscard]] std::optional<D> take() {
        const auto held = this->locked();
        if (arrivals_.fixed() == 0) {
            return std::nullopt;
        }
        std::optional<D> taken = arrivals_.pop();
        admit_waiting();
        return taken;
    }

    /// The arrival a cycle takes under `conflate`, the one that was pending as it
    /// began, or none: the deltas that say it, for `publish_net` (CSVC-11,
    /// arrivals.h).
    [[nodiscard]] std::vector<D> take_merged() {
        const auto held = this->locked();
        return conflated_.take();
    }

    /// The arrivals a cycle takes under `burst`: those that were pending as it
    /// began, the earliest `max_burst` of them.
    [[nodiscard]] list<D> take_burst() {
        const auto held = this->locked();
        const std::size_t most = this->settings_.max_burst.has_value()
                                     ? static_cast<std::size_t>(*this->settings_.max_burst)
                                     : arrivals_.fixed();
        list<D> taken;
        for (std::size_t left = std::min(most, arrivals_.fixed()); left > 0; --left) {
            taken.push_back(arrivals_.pop());
        }
        admit_waiting();
        return taken;
    }

  protected:
    void fix_arrivals() final {
        arrivals_.begin_cycle();
        conflated_.begin_cycle();
    }

    void settle_arrivals(bool over, std::vector<HeldToken>& done) final {
        if (over) {
            arrivals_.drop();
            conflated_.drop();
        } else {
            arrivals_.end_cycle();
            conflated_.end_cycle();
        }
        arrivals_.give_up(done);
        conflated_.give_up(done);
    }

    void release_waiting() final {
        while (!waiters_.empty()) {
            serve_first();
        }
    }

    [[nodiscard]] bool arrivals_pending() const final {
        return !arrivals_.empty() || !conflated_.empty();
    }

  private:
    /// An offer that waits for room, on its own thread's stack. Its token stays
    /// the call's, which lets it go where the offer is not let in.
    struct Waiter {
        D delta;
        token& with;
        bool done = false;
        std::condition_variable served{};
    };

    /// The number of the offer that `with` comes with, where one is given.
    [[nodiscard]] std::uint64_t number(const token& with) const noexcept {
        return detail::given(with) ? this->next_offer() : 0;
    }

    [[nodiscard]] bool room() const {
        return arrivals_.size() < static_cast<std::size_t>(this->settings_.max_pending.value_or(default_max_pending));
    }

    /// Has an open instance take `delta`, once there is room for it or the
    /// instance closes.
    template <class Lock>
    void accept_or_wait(D& delta, token& with, Lock& held) {
        if (this->called_here(held)) {
            throw std::logic_error("hglrt: `send_blocking` on the thread on which the run is calling the "
                                   "adaptor, which may not wait");
        }
        if (accepted(delta, with, held)) {
            return;
        }
        Waiter waiter{std::move(delta), with};
        waiters_.push_back(&waiter);
        waiter.served.wait(held, [&] { return waiter.done; });
    }

    /// Whether an open instance takes `delta`, which it then moves from, and
    /// `with`, which is then what to let go. No offer waits while there is room,
    /// so none is overtaken.
    template <class Lock>
    bool accepted(D& delta, token& with, const Lock& held) {
        switch (this->settings_.form) {
        case Form::uncalled:
            return true;
        case Form::conflate:
            conflated_.push(std::move(delta), with, number(with));
            break;
        case Form::plain:
        case Form::burst:
            // One that would collapse needs room too (CSVC-2, item 3).
            if (!room()) {
                return false;
            }
            arrivals_.push(std::move(delta), with, number(with));
            break;
        }
        this->arrived(held);
        return true;
    }

    /// An offer let in is accepted then, and collapses as any other.
    void admit_waiting() {
        while (!waiters_.empty() && room()) {
            Waiter& first = *waiters_.front();
            arrivals_.push(std::move(first.delta), first.with, number(first.with));
            serve_first();
        }
    }

    /// Lets the first waiter go. It is notified with the lock held: it leaves,
    /// and its stack with it, only once the lock is free.
    void serve_first() {
        Waiter& first = *waiters_.front();
        waiters_.pop_front();
        first.done = true;
        first.served.notify_one();
    }

    /// What waits for the plain call and `burst`, and what for `conflate`: the
    /// form of the instance's call has one of them used.
    Arrivals<D, Schema> arrivals_;
    Conflated<D, Schema> conflated_;
    std::deque<Waiter*> waiters_;
};

/// The D of a provider's `connector`: none for a `link`, a channel's with no
/// result type. `Schema` is as `Receiving` has it. `base` is the part of the
/// channel that holds arrivals, each a Held, which is what the program has for a
/// D.
template <class C, class Schema>
struct offered;
template <>
struct offered<link, void> {
    using type = void;
    template <class>
    using base = Linked<link>;
};
template <class D, class Schema>
struct offered<connector<D>, Schema> {
    using type = D;
    template <class Held>
    using base = Receiving<Held, Schema>;
};

/// The connector a provider is given where its header has types of its own: it
/// makes each offer the program's with `Received`, and passes it on to `To`. That is
/// done on the thread that offers and with no lock held, so what cannot be
/// offered throws there. A closed channel makes nothing of an offer, and one
/// that closes meanwhile takes nothing, though a reset opens it again
/// (CSVC-9, item 3; CSVC-31).
template <class C, class To, class Received>
class Crossing;
template <class D, class To, class Received>
class Crossing<connector<D>, To, Received> final : public connector<D> {
  public:
    Crossing(To& to, Received received) : to_(to), received_(std::move(received)) {}

    void set_status(channel_status status) override { to_.set_status(status); }
    void set_failed(error failure) override { to_.set_failed(std::move(failure)); }
    void end_failed(error failure) override { to_.end_failed(std::move(failure)); }
    [[nodiscard]] BufferPool buffer_pool() const override { return to_.buffer_pool(); }
    // `reset`, as a parameter may outlive the call until the caller's statement ends.
    [[nodiscard]] bool try_send(D delta, token with = {}) override {
        if (const auto opening = to_.opening(); opening.has_value()) {
            return to_.try_send(received_(std::move(delta)), std::move(with), opening);
        }
        with.reset();
        return false;
    }
    void send_blocking(D delta, token with = {}) override {
        if (const auto opening = to_.opening(); opening.has_value()) {
            to_.send_blocking(received_(std::move(delta)), std::move(with), opening);
        }
        with.reset();
    }

  private:
    To& to_;
    Received received_;
};

/// The S of a provider's `on_input(const S&)`: none where it has none, its
/// channel's having no parameter (SVC-14).
template <class P>
struct sent {
    using type = void;
};
template <class P, class S>
S input_type(void (P::*)(const S&));
template <class P>
    requires requires { &P::on_input; }
struct sent<P> {
    using type = decltype(input_type(&P::on_input));
};

/// Whether each value published whole in the form `Schema` ticks, whatever the
/// connection held (TIME-7): a scalar's and an atomic's, and so a struct's, a
/// tuple's or a list's that has one in every value. A growing list may be empty.
template <class Schema>
struct always_ticks : std::false_type {};
template <class T>
struct always_ticks<hgraph::TS<T>> : std::true_type {};
template <class C, auto N>
struct always_ticks<hgraph::TSL<C, N>>
    : std::bool_constant<(N > 0) && N != hgraph::unbounded_tsl_size && always_ticks<C>::value> {};
template <class S>
    requires hglrt::detail::bundle<S>
struct always_ticks<S>
    : std::bool_constant<[]<std::size_t... I>(std::index_sequence<I...>) {
          return (always_ticks<typename hglrt::detail::field_of<I, S>::schema>::value || ...);
      }(std::make_index_sequence<hglrt::detail::field_count<S>>{})> {};

template <class S>
struct always_ticks<null_or<S>> : always_ticks<S> {};

/// Whether a T published whole over `held`, a T too, leaves nothing to publish
/// in the form `Schema` (TIME-7, CSVC-33): a scalar and an atomic always
/// tick, a set with the same members does not, and a list, a dictionary or a
/// struct does where a part of it does.
template <class Schema>
struct unchanged;
template <class T>
struct unchanged<hgraph::TS<T>> {
    template <class V>
    static bool by(const V&, const V&) {
        return false;
    }
};
template <class K>
struct unchanged<hgraph::TSS<K>> {
    template <class V>
    static bool by(const V& held, const V& value) {
        return held == value;
    }
};
template <class K, class C>
struct unchanged<hgraph::TSD<K, C>> {
    template <class V>
    static bool by(const V& held, const V& value) {
        return held.size() == value.size() && std::ranges::all_of(value, [&](const auto& entry) {
                   const auto found = held.find(entry.first);
                   return found != held.end() && unchanged<C>::by(found->second, entry.second);
               });
    }
};
template <class C, auto N>
struct unchanged<hgraph::TSL<C, N>> {
    template <class V>
    static bool by(const V& held, const V& value) {
        return std::equal(held.begin(), held.end(), value.begin(), value.end(),
                          [](const auto& left, const auto& right) { return unchanged<C>::by(left, right); });
    }
};
template <class S>
    requires hglrt::detail::bundle<S>
struct unchanged<S> {
    template <class V>
    static bool by(const V& held, const V& value) {
        return [&]<std::size_t... I>(std::index_sequence<I...>) {
            if constexpr (hglrt::detail::is_tuple<V>::value) {
                return (part<I>(std::get<I>(held), std::get<I>(value)) && ...);
            } else {
                constexpr auto& members = hglrt::detail::members_of<V>;
                return (part<I>(held.*std::get<I>(members), value.*std::get<I>(members)) && ...);
            }
        }(std::make_index_sequence<hglrt::detail::field_count<S>>{});
    }

  private:
    template <std::size_t I, class V>
    static bool part(const V& held, const V& value) {
        return unchanged<typename hglrt::detail::field_of<I, S>::schema>::by(held, value);
    }
};
/// A null always ticks, and so does what follows one (TYPE-15).
template <class S>
struct unchanged<null_or<S>> {
    template <class V>
    static bool by(const V& held, const V& value) {
        return held.has_value() && value.has_value() && unchanged<S>::by(*held, *value);
    }
};

} // namespace detail

/// A channel instance served by the provider `P`, the class that `hgl prepare`
/// writes for the native adaptor: `P::options`, `P::connector`, `P::make`,
/// `start`, `stop` and, where the channel has a parameter, `on_input`. `Sent` is
/// what the call sends, which the caller of `give` converts where the
/// provider's header has a type of its own for it. `Result` is the form of the
/// result type where its delta is a type of its own, and void where that is its
/// value. `Held` is `delta<R>` as the program has it, which `Received` makes of
/// what the provider offers.
template <class P, class Sent = typename detail::sent<P>::type, class Result = void,
          class Held = typename detail::offered<typename P::connector, Result>::type, class Received = std::identity>
class Channel final : public detail::offered<typename P::connector, Result>::template base<Held> {
    using Base = typename detail::offered<typename P::connector, Result>::template base<Held>;
    /// Whether the provider offers what the program has, and so to this.
    static constexpr bool direct = std::is_same_v<Received, std::identity>;

  public:
    /// `delta<R>` of the result type R, or void.
    using result_delta = Held;
    /// The parameter's type, or void.
    using parameter = Sent;

    Channel(typename P::options options, Settings settings, Received received = {})
        : Base(std::move(settings)), options_(std::move(options)), out_(*this, std::move(received)) {}

    /// The provider's object goes first, where `Adaptors` has not dropped it.
    ~Channel() override { adaptor_.reset(); }

    void drop_adaptor() override { adaptor_.reset(); }

    /// Sends `value`, a whole value of the parameter's type, whose form is
    /// `Schema`: gives it to the adaptor where publishing it over the last
    /// one given is a tick (CSVC-33), as `crossing` makes it the provider's.
    /// Where each is a tick, none is kept: it may be large.
    template <class Schema, class S, class Crossing = std::identity>
        requires std::is_same_v<S, parameter>
    void give(const S& value, datetime now, const Crossing& crossing = {}) {
        if (!this->receives()) {
            return;
        }
        if constexpr (!detail::always_ticks<Schema>::value) {
            if (last_resets_ != this->resets()) {
                last_.reset();
                last_resets_ = this->resets();
            }
            if (last_.has_value() && detail::unchanged<Schema>::by(*last_, value)) {
                return;
            }
            last_ = value;
        }
        this->call_input(now, [&] { adaptor_->on_input(crossing(value)); });
    }

    /// Whether a value sent is held, to be compared with the next.
    [[nodiscard]] bool keeps_last() const noexcept { return last_.has_value(); }

  private:
    void make_adaptor() override {
        if constexpr (direct) {
            adaptor_ = P::make(options_, *this);
        } else {
            adaptor_ = P::make(options_, out_);
        }
        if (adaptor_ == nullptr) {
            fail_uncoded("its `make` gives no adaptor");
        }
    }
    void start_adaptor() override { adaptor_->start(); }
    void stop_adaptor() override { adaptor_->stop(); }

    /// What stands for `last_` where the channel has no parameter.
    struct nothing {};
    /// What stands for `out_` where the provider offers to this.
    struct uncrossed {
        uncrossed(Channel&, Received) {}
    };

    const typename P::options options_;
    /// What the provider offers to. It outlives the provider's object.
    std::conditional_t<direct, uncrossed, detail::Crossing<typename P::connector, Base, Received>> out_;
    std::unique_ptr<P> adaptor_;
    /// The last value sent, which outlives the nodes of the call's child.
    std::optional<std::conditional_t<std::is_void_v<parameter>, nothing, parameter>> last_;
    std::size_t last_resets_ = 0;
};

/// The native adaptors of one run, which the program makes before the run and
/// which outlives it. It starts them after every node has started and stops
/// them before any node stops, in the order bound and its reverse (CSVC-18),
/// and gives each instance the marks of a cycle. It joins the run's lifecycle
/// observers as its first wake starts, so the run needs nothing else.
class Adaptors final : private hgraph::LifecycleObserver {
  public:
    Adaptors() = default;
    Adaptors(const Adaptors&) = delete;
    Adaptors& operator=(const Adaptors&) = delete;
    /// Destroys the providers' objects, the last bound first.
    ~Adaptors() override;

    /// Binds an instance that the provider `P` serves.
    template <class P, class Sent = typename detail::sent<P>::type, class Result = void,
              class Held = typename detail::offered<typename P::connector, Result>::type,
              class Received = std::identity>
    Channel<P, Sent, Result, Held, Received>& bind(typename P::options options, Settings settings,
                                                   Received received = {}) {
        using Made = Channel<P, Sent, Result, Held, Received>;
        auto made = std::make_unique<Made>(std::move(options), std::move(settings), std::move(received));
        Made& channel = *made;
        instances_.push_back(std::move(made));
        return channel;
    }

    /// Has `object`, which the nodes of the run read, live as long as this.
    void keep(std::shared_ptr<void> object) { kept_.push_back(std::move(object)); }

    /// Wires the wake of `instance`, which every instance bound has, on the
    /// run's root graph: the push source its nodes read.
    hgraph::Port<hgraph::TS<i64>> wake(hgraph::Wiring& wiring, Instance& instance);

    // What the run's observer calls, in this order. Public so that a test
    // scripts a run.

    /// Every node has started. Where an adaptor fails, those started before it
    /// are stopped, and the failure is thrown again (CSVC-9, item 4).
    void start(datetime now);
    /// A cycle begins: for every instance, before any `stop` that one asks for.
    void begin_cycle(datetime now);
    /// The cycle under way has ended: for every instance, before any token of
    /// what it took is let go, whose end may offer to another (CSVC-9, item 9).
    void end_cycle();
    /// No node has stopped yet. Every adaptor is stopped, whatever fails. The
    /// first failure is kept for `stopped`, as one thrown here would leave
    /// hgraph's nodes started. Then every token still held is let go: nothing
    /// says that a cycle that fails has an `end_cycle`.
    void stop(datetime now) noexcept;
    /// Every node has stopped: throws what `stop` kept.
    void stopped();

  private:
    void on_after_start_graph(const hgraph::GraphView& graph) override;
    void on_before_graph_evaluation(const hgraph::GraphView& graph) override;
    void on_after_graph_evaluation(const hgraph::GraphView& graph) override;
    void on_before_stop_graph(const hgraph::GraphView& graph) override;
    void on_after_stop_graph(const hgraph::GraphView& graph) override;

    /// Drops what is pending on every instance, each closed, and lets the
    /// tokens go.
    void drop_arrivals() noexcept;
    /// Lets the tokens of `done_` go one by one, in the order in which their
    /// offers were accepted, which no container's `clear` promises.
    void let_go() noexcept;

    std::vector<std::shared_ptr<void>> kept_;
    std::vector<std::unique_ptr<Instance>> instances_;
    /// The tokens to let go, empty but while they are gathered and let go.
    std::vector<HeldToken> done_;
    std::exception_ptr stop_failure_;
    bool observing_ = false;
};

// ---- The nodes of a call ---------------------------------------------------

/// A channel instance as a node's configuration: which it is.
template <class C>
struct Handle {
    C* channel = nullptr;
    friend bool operator==(const Handle&, const Handle&) = default;
};

/// What a call receives (CSVC-3), and that it is live (CSVC-19): its node
/// takes in the cycle its child starts, whether or not the wake ever ticked.
/// `Schema` is the form of the channel's result type R.
template <Form F, class Schema, class C>
struct Take {
    static_assert(std::is_same_v<typename C::result_delta, typename endpoint_read<Schema>::delta_type>,
                  "hglrt: a channel's arrivals are the deltas of its result type");
    static_assert(F != Form::uncalled, "hglrt: a call takes in some form");
    using Output = std::conditional_t<F == Form::burst, hgraph::TS<list<typename C::result_delta>>, Schema>;

    static constexpr auto name = "hgl.channel.take";
    static constexpr bool schedule_on_start = true;

    static void start(hgraph::Scalar<"channel", Handle<C>> channel, hgraph::DateTime now) {
        channel.value().channel->live(true, now);
    }
    static void eval(hgraph::In<"wake", hgraph::TS<i64>, hgraph::InputValidity::Unchecked>,
                     hgraph::Scalar<"channel", Handle<C>> channel, hgraph::Out<Output> out) {
        const auto bind = channel.value().channel->bind_site();
        const hglrt::CallSite site{bind};
        if constexpr (F == Form::burst) {
            if (list<typename C::result_delta> taken = channel.value().channel->take_burst(); !taken.empty()) {
                out.set(std::move(taken));
            }
        } else if constexpr (F == Form::conflate) {
            publish_net(out, channel.value().channel->take_merged(), bind);
        } else if (const auto taken = channel.value().channel->take(); taken.has_value()) {
            hglrt::publish(out, *taken, bind);
        }
    }
    static void stop(hgraph::Scalar<"channel", Handle<C>> channel, hgraph::DateTime now) {
        channel.value().channel->live(false, now);
    }
};

/// That a call of a channel with no result type is live: what `Take` says
/// where there is something to take.
template <class C>
struct Live {
    static constexpr auto name = "hgl.channel.live";

    static void start(hgraph::Scalar<"channel", Handle<C>> channel, hgraph::DateTime now) {
        channel.value().channel->live(true, now);
    }
    static void eval(hgraph::Scalar<"channel", Handle<C>>) {}
    static void stop(hgraph::Scalar<"channel", Handle<C>> channel, hgraph::DateTime now) {
        channel.value().channel->live(false, now);
    }
};

/// What a call sends (CSVC-20): its argument, where it can be read whole. It
/// has no output, so nothing says that a value was delivered (SVC-18). It
/// is a node of its own, with no connection to `Take`, so that what is sent
/// may depend on what is received in the cycle (SVC-25).
template <class Schema, class C>
struct Give {
    static constexpr auto name = "hgl.channel.give";
    static constexpr bool schedule_on_start = true;

    static void eval(hgraph::In<"value", Schema, hgraph::InputValidity::Unchecked> value,
                     hgraph::Scalar<"channel", Handle<C>> channel, hgraph::DateTime now) {
        send(*channel.value().channel, value, now);
    }

    template <class E>
    static void send(C& channel, const E& value, datetime now) {
        if (!channel.sends(value.modified(), now)) {
            return;
        }
        if (const auto read = whole<Schema>::read(value); read.has_value()) {
            channel.template give<Schema>(*read, now);
        }
    }
};

/// `Give` for a call in a child whose argument is made outside it: it stands
/// beside the child, so that the child's rank does not bind the argument's
/// (SVC-25). It is ranked after the child, whose call wakes it as it becomes
/// live, at whatever depth it stands.
template <class Schema, class C>
struct GiveBeside {
    static constexpr auto name = "hgl.channel.give";

    using Site = hgraph::Scalar<"site", services::detail::Shared<services::detail::Chosen>>;

    static void start(hgraph::Scalar<"channel", Handle<C>> channel, Site site, hgraph::NodeView node) {
        if (site.value().book->call) {
            channel.value().channel->sends_beside(services::detail::Wake{node});
        }
    }
    static void eval(hgraph::In<"value", Schema, hgraph::InputValidity::Unchecked> value,
                     hgraph::Scalar<"channel", Handle<C>> channel, Site site, hgraph::DateTime now) {
        if (site.value().book->call) {
            Give<Schema, C>::send(*channel.value().channel, value, now);
        }
    }
};

/// A channel's status (SVC-17): each setting is a tick, one equal to the
/// status before it included (CSVC-13). It has the run's first cycle run
/// (CSVC-22).
struct Status {
    static constexpr auto name = "hgl.channel.status";
    static constexpr bool schedule_on_start = true;

    static void eval(hgraph::In<"wake", hgraph::TS<i64>, hgraph::InputValidity::Unchecked>,
                     hgraph::Scalar<"channel", Handle<Instance>> channel,
                     hgraph::Out<hgraph::TS<channel_status>> out);
};

/// The error of each `failed` that is delivered (SVC-33).
struct StatusError {
    static constexpr auto name = "hgl.channel.error";

    static void eval(hgraph::In<"wake", hgraph::TS<i64>, hgraph::InputValidity::Unchecked>,
                     hgraph::Scalar<"channel", Handle<Instance>> channel, hgraph::Out<hgraph::TS<error>> out);
};

/// A call's `reset` (SVC-47). A child that starts reads a connection it holds
/// as modified, so the node asks when the connection's own output ticked
/// (CSVC-13, item 6: the start of a child starts no adaptor). A `ref` result
/// that turns to another endpoint ticks so too (TIME-10).
struct Reset {
    static constexpr auto name = "hgl.channel.reset";
    static constexpr bool schedule_on_start = true;

    static void eval(hgraph::In<"reset", hgraph::SIGNAL, hgraph::InputValidity::Unchecked> reset,
                     hgraph::Scalar<"channel", Handle<Instance>> channel, hgraph::DateTime now);
};

} // namespace channels
} // namespace hglrt

template <class C>
struct std::hash<hglrt::channels::Handle<C>> {
    std::size_t operator()(const hglrt::channels::Handle<C>& value) const noexcept {
        return std::hash<C*>{}(value.channel);
    }
};

/// A handle is registered with hgraph as an atomic, by the C++ name of what it
/// is a handle of, which tells every one apart.
template <class C>
struct hgraph::scalar_descriptor<hglrt::channels::Handle<C>> {
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta() {
        return hglrt::detail::named_scalar_meta<hglrt::channels::Handle<C>>(
            [] { return std::string{"hgl.channel."} + typeid(C).name(); });
    }
};

namespace hglrt::channels {

namespace detail {
/// Whether `delta<R>` of the result's form is a value of R, or there is none.
template <class R>
inline constexpr bool delta_is_value = std::is_same_v<typename endpoint_read<R>::delta_type, schema_value_t<R>>;
template <>
inline constexpr bool delta_is_value<void> = true;

/// Whether a channel bound with the form `Result` may be taken in the form
/// `Schema`: the two are one, or none was given and the delta is its value. The
/// queue of a channel bound with none does not know the parts of a delta, and
/// under `conflate` keeps the last offer alone (CSVC-11, CSVC-20).
template <class Result, class Schema>
concept taken_as = std::is_same_v<Result, Schema> || (std::is_void_v<Result> && delta_is_value<Schema>);

/// Wires the `Take` of a call. It is kept where the program reads no result, as
/// it is what makes the call live: without it nothing is sent (CSVC-19, CSVC-20).
template <Form F, class Schema, class C>
auto taken(hgraph::Wiring& wiring, const hgraph::Port<hgraph::TS<i64>>& wake, const Handle<C>& handle) {
    using Node = Take<F, Schema, C>;
    const hgraph::Port<typename Node::Output> result = hgraph::wire<Node>(wiring, wake, handle);
    services::detail::add<services::detail::Kept<typename Node::Output>>(wiring, result);
    return result;
}
} // namespace detail

/// Wires what the call of `channel` receives in the form F, on the graph the
/// call stands in: `wire(x)`, `burst(wire(x))` or `conflate(wire(x))`. Where the
/// delta of `Schema` is a type of its own, `channel` is bound with that form:
/// `bind<P, Sent, Schema>`.
template <Form F, class Schema, class P, class Sent, class Result>
    requires detail::taken_as<Result, Schema>
auto take(hgraph::Wiring& wiring, const hgraph::Port<hgraph::TS<i64>>& wake, Channel<P, Sent, Result>& channel) {
    return detail::taken<F, Schema>(wiring, wake, Handle<Channel<P, Sent, Result>>{&channel});
}

/// Wires the call of `channel`, which has no result type, on the graph it
/// stands in.
template <class P>
void live(hgraph::Wiring& wiring, Channel<P>& channel) {
    hgraph::wire<Live<Channel<P>>>(wiring, Handle<Channel<P>>{&channel});
}

/// Wires what the call sends on `channel`, on the graph the call stands in.
template <class Schema, class P, class Sent, class Result>
void give(hgraph::Wiring& wiring, const hgraph::Port<Schema>& value, Channel<P, Sent, Result>& channel) {
    using Bound = Channel<P, Sent, Result>;
    hgraph::wire<Give<Schema, Bound>>(wiring, value, Handle<Bound>{&channel});
}

/// Wires what the call of `channel` in a child sends, beside that child.
/// Gives the node, which the caller ranks after the child. It sends where `site`
/// is the call.
template <class Schema, class C>
const hgraph::WiringInstance*
give_beside(hgraph::Wiring& wiring, const hgraph::Port<Schema>& value, C& channel,
            services::detail::Shared<services::detail::Chosen> site = services::detail::the_one_site()) {
    return services::detail::add<GiveBeside<Schema, C>>(wiring, value, Handle<C>{&channel}, site)
        .peered_node();
}

/// Wires the status of `instance`, on the run's root graph: every instance has
/// one, read or not (CSVC-22).
hgraph::Port<hgraph::TS<channel_status>> status(hgraph::Wiring& wiring,
                                                const hgraph::Port<hgraph::TS<i64>>& wake,
                                                Instance& instance);

/// Wires the error beside the status, on the run's root graph.
hgraph::Port<hgraph::TS<error>> status_error(hgraph::Wiring& wiring,
                                             const hgraph::Port<hgraph::TS<i64>>& wake, Instance& instance);

/// Wires the `reset` of the call of `instance`, on the graph the call stands in.
template <class S>
void reset(hgraph::Wiring& wiring, const hgraph::Port<S>& again, Instance& instance) {
    hgraph::wire<Reset>(wiring, again, Handle<Instance>{&instance});
}

} // namespace hglrt::channels

// The life, the status and the reset of a channel that a native adaptor
// serves, and what gives it the run's marks (channels.h).
#include <hglrt/channel_calls.h>
#include <hglrt/channels.h>

#include <hgraph/runtime/graph.h>
#include <hgraph/runtime/push_source_node.h>
#include <hgraph/util/date_time.h>

#include <algorithm>
#include <atomic>
#include <cstdint>
#include <format>
#include <ranges>
#include <stdexcept>

namespace hglrt::channels {

namespace {

// The phases a failure names, as hgraph names those of a node.
constexpr const char* start_phase = "start";
constexpr const char* evaluation_phase = "evaluate";
constexpr const char* stop_phase = "stop";

/// `failure`, let out of a call of the adaptor `names`, as a failure that
/// names it where CRUN-6 names a node (CSVC-30). An error that already has a
/// context keeps it (ERR-8).
[[noreturn]] void rethrow_naming(const Names& names, const char* phase, datetime now) {
    error carried;
    std::source_location where = std::source_location::current();
    try {
        throw;
    } catch (const std::exception& failure) {
        carried = carried_error(failure).value_or(make_error(failure.what()));
        where = raised_at(failure).value_or(where);
    } catch (...) {
        carried = make_error("an exception that is no std::exception");
    }
    if (!carried.context.has_value()) {
        std::string who = std::format("{} serving {}", names.adaptor, names.channel);
        if (names.path.has_value()) {
            who += std::format(" at \"{}\"", *names.path);
        }
        carried.context = hgraph::ErrorContext{std::move(who), phase, now};
    }
    std::throw_with_nested(Failure(std::move(carried), where));
}

} // namespace

// ---- An instance -------------------------------------------------------------

Instance::Instance(Settings settings) : settings_(std::move(settings)) {
    const hglrt::CallSite site{bind_site()};
    // SVC-20, SVC-44: admission judges a bound whose value it knows.
    if (settings_.max_pending.has_value() && *settings_.max_pending <= 0) {
        fail_uncoded(std::format("`max_pending` is more than zero, and this is {}", *settings_.max_pending));
    }
    if (settings_.max_status_pending <= 0) {
        fail_uncoded(
            std::format("`max_status_pending` is more than zero, and this is {}", settings_.max_status_pending));
    }
}

void Instance::judge(std::optional<i64> max_burst) const {
    if (max_burst.has_value() && *max_burst <= 0) {
        fail_uncoded(std::format("`max_burst` is more than zero, and this is {}", *max_burst));
    }
    if (max_burst.has_value() && settings_.max_pending.has_value() && *max_burst > *settings_.max_pending) {
        fail_uncoded(std::format("`max_burst` is {}, above the `max_pending` of {} that {} is bound with",
                                 *max_burst, *settings_.max_pending, settings_.names.channel));
    }
}

void Instance::receives(Form form, std::optional<i64> max_burst) {
    judge(max_burst);
    settings_.form = form;
    settings_.max_burst = max_burst;
}

void Instance::wakes(std::function<void()> wake) {
    const Lock held = locked();
    wake_ = std::move(wake);
}

void Instance::start(datetime now) {
    Lock held = locked();
    call(held, start_phase, now, [this] { make_adaptor(); });
    open_and_start(held, start_phase, now);
}

void Instance::open_and_start(Lock& held, const char* phase, datetime now) {
    // CSVC-31: open "from when its `start` is called".
    open_ = true;
    started_ = true;
    try {
        call(held, phase, now, [this] { start_adaptor(); });
    } catch (...) {
        // CSVC-42, item 2: a `start` that fails has no `stop`, one that a
        // terminal `failed` made in it asked for included.
        started_ = false;
        stop_due_ = false;
        close(held);
        throw;
    }
    stop_where_due(held, phase, now);
}

void Instance::call(Lock& held, const char* phase, datetime now, const std::function<void()>& made) {
    caller_ = std::this_thread::get_id();
    held.unlock();
    // ERR-17.5: a native adaptor operation is at its bind, including
    // errors the provider raises before the SDK attaches a context.
    const hglrt::CallSite site{settings_.names.bind};
    try {
        made();
    } catch (...) {
        held.lock();
        caller_.reset();
        rethrow_naming(settings_.names, phase, now);
    }
    held.lock();
    caller_.reset();
}

void Instance::stop_where_due(Lock& held, const char* phase, datetime now) {
    // `stop` closes nothing and starts nothing, so it asks for no other.
    if (std::exchange(stop_due_, false)) {
        started_ = false;
        call(held, phase, now, [this] { stop_adaptor(); });
    }
}

void Instance::begin_cycle(const Lock&) {
    in_cycle_ = true;
    reset_now_ = false;
    delivered_.reset();
    if (!std::exchange(begun_, true)) {
        delivered_ = Setting{channel_status::not_connected};
    } else if (!waiting_.empty()) {
        delivered_ = std::move(waiting_.front());
        waiting_.pop_front();
        if (terminal_ == Terminal::waiting) {
            // It discarded what waited, and nothing follows it (CSVC-40).
            terminal_ = Terminal::delivered;
        }
    }
    fix_arrivals();
}

void Instance::stop_ended(datetime now) {
    Lock held = locked();
    stop_where_due(held, evaluation_phase, now);
}

void Instance::end_cycle(std::vector<HeldToken>& done) {
    const Lock held = locked();
    if (!std::exchange(in_cycle_, false)) {
        return;
    }
    settle_arrivals(false, done);
    if (!waiting_.empty() || (live_since_.has_value() && arrivals_pending())) {
        wake(held);
    }
}

void Instance::stop(datetime now) {
    Lock held = locked();
    close(held);
    stop_due_ = std::exchange(started_, false);
    stop_where_due(held, stop_phase, now);
}

void Instance::close() {
    close(locked());
}

void Instance::drop_arrivals(std::vector<HeldToken>& left) {
    const Lock held = locked();
    settle_arrivals(true, left);
}

void Instance::close(const Lock&) {
    open_ = false;
    release_waiting();
}

void Instance::live(bool is_live, datetime now) {
    {
        const Lock held = locked();
        live_since_ = is_live ? std::optional{now} : std::nullopt;
    }
    if (is_live) {
        beside_.at(now);
    }
}

bool Instance::sends(bool ticked, datetime now) {
    const Lock held = locked();
    return live_since_.has_value() && (ticked || *live_since_ == now);
}

bool Instance::receives() {
    const Lock held = locked();
    return open_ && !reset_now_;
}

void Instance::call_input(datetime now, const std::function<void()>& entry) {
    Lock held = locked();
    // Another thread may have ended the adaptor since `receives`.
    if (open_) {
        call(held, evaluation_phase, now, entry);
        stop_where_due(held, evaluation_phase, now);
    }
}

void Instance::reset(datetime now) {
    Lock held = locked();
    if (terminal_ != Terminal::delivered) {
        return;
    }
    terminal_ = Terminal::none;
    reset_now_ = true;
    ++resets_;
    open_and_start(held, evaluation_phase, now);
}

void Instance::make_setting(Setting setting) {
    const Lock held = locked();
    if (!open_) {
        return;
    }
    if (waiting_.size() >= static_cast<std::size_t>(settings_.max_status_pending)) {
        terminate(make_error(std::format("the link's status changed more than {} times before one change was "
                                         "delivered",
                                         settings_.max_status_pending),
                             std::string{codes::channel_flapping}),
                  held);
        return;
    }
    waiting_.push_back(std::move(setting));
    wake(held);
}

void Instance::make_terminal(error failure) {
    const Lock held = locked();
    if (open_) {
        terminate(std::move(failure), held);
    }
}

void Instance::terminate(error failure, const Lock& held) {
    waiting_.clear();
    waiting_.push_back(Setting{channel_status::failed, std::move(failure)});
    terminal_ = Terminal::waiting;
    stop_due_ = true;
    close(held);
    wake(held);
}

void Instance::arrived(const Lock& held) {
    if (live_since_.has_value()) {
        wake(held);
    }
}

std::uint64_t Instance::next_offer() noexcept {
    static std::atomic<std::uint64_t> offers = 0;
    return offers.fetch_add(1, std::memory_order_relaxed);
}

bool Instance::called_here(const Lock&) const {
    return caller_ == std::this_thread::get_id();
}

void Instance::wake(const Lock&) {
    // A cycle under way wakes for what is left as it ends.
    if (begun_ && !in_cycle_ && wake_) {
        wake_();
    }
}

// ---- The adaptors of a run -----------------------------------------------------

Adaptors::~Adaptors() {
    for (const auto& instance : instances_) {
        instance->close();
    }
    drop_arrivals();
    // Every provider's object goes before any connector: a thread of one may let
    // a token go whose end offers to another channel.
    for (const auto& instance : instances_ | std::views::reverse) {
        instance->drop_adaptor();
    }
    while (!instances_.empty()) {
        instances_.pop_back();
    }
}

hgraph::Port<hgraph::TS<i64>> Adaptors::wake(hgraph::Wiring& wiring, Instance& instance) {
    const hgraph::TSValueTypeMetaData& schema = *hgraph::schema_descriptor<hgraph::TS<i64>>::ts_meta();
    hgraph::PushSourceNodeExtension extension;
    extension.on_start = [this, &instance](hgraph::PushSourceSender sender, const hgraph::NodeView& node,
                                           datetime) {
        instance.wakes([sender = std::move(sender)] { (void)sender.try_send(i64{0}); });
        if (!std::exchange(observing_, true)) {
            node.graph().lifecycle_observers().add(this);
        }
    };
    struct Wake {};
    return hgraph::Port<hgraph::TS<i64>>{
        wiring, wiring.add_unique_node(typeid(Wake),
                                       hgraph::make_push_source_node_with_view(
                                           schema, hgraph::make_push_source_conflating_policy(schema),
                                           std::move(extension)),
                                       std::span<const hgraph::WiringPortRef>{}, hgraph::Value{})};
}

void Adaptors::start(datetime now) {
    for (auto next = instances_.begin(); next != instances_.end(); ++next) {
        try {
            (*next)->start(now);
        } catch (...) {
            // No stop hook follows a failure here. The failure is `start`'s:
            // one of a `stop` after it is dropped, as hgraph drops a node's.
            for (const auto& before : std::ranges::subrange(instances_.begin(), next) | std::views::reverse) {
                try {
                    before->stop(now);
                } catch (...) {
                }
            }
            drop_arrivals();
            throw;
        }
    }
}

void Adaptors::begin_cycle(datetime now) {
    // SVC-19, CSVC-1, CSVC-3: taking the last lock in bind order gives
    // all queues one cutoff, even for offers from another thread. Release
    // every lock before a stop callback can offer to another instance.
    {
        std::vector<Instance::Lock> locks;
        locks.reserve(instances_.size());
        for (const auto& instance : instances_) {
            locks.push_back(instance->locked());
        }
        for (std::size_t i = 0; i < instances_.size(); ++i) {
            instances_[i]->begin_cycle(locks[i]);
        }
    }
    for (const auto& instance : instances_) {
        instance->stop_ended(now);
    }
}

void Adaptors::end_cycle() {
    for (const auto& instance : instances_) {
        instance->end_cycle(done_);
    }
    let_go();
}

void Adaptors::drop_arrivals() noexcept {
    for (const auto& instance : instances_) {
        instance->drop_arrivals(done_);
    }
    let_go();
}

void Adaptors::let_go() noexcept {
    std::ranges::sort(done_, {}, &HeldToken::offer);
    for (HeldToken& held : done_) {
        held.with.reset();
    }
    done_.clear();
}

void Adaptors::stop(datetime now) noexcept {
    for (const auto& instance : instances_ | std::views::reverse) {
        try {
            instance->stop(now);
        } catch (...) {
            if (stop_failure_ == nullptr) {
                stop_failure_ = std::current_exception();
            }
        }
    }
    drop_arrivals();
}

void Adaptors::stopped() {
    if (stop_failure_ != nullptr) {
        std::rethrow_exception(std::exchange(stop_failure_, nullptr));
    }
}

void Adaptors::on_after_start_graph(const hgraph::GraphView& graph) {
    if (graph.is_root()) {
        start(graph.evaluation_time());
    }
}

void Adaptors::on_before_graph_evaluation(const hgraph::GraphView& graph) {
    if (!graph.is_root()) {
        return;
    }
    const datetime now = graph.evaluation_time();
    // CSVC-1, item 1: a cycle runs once the host clock has reached its time.
    // hgraph begins one that a wake makes due right after another up to one
    // smallest step early. A clock that was set back is not waited for.
    for (auto clock = hgraph::engine_clock::now(); clock < now && now - clock <= hgraph::MIN_TD;
         clock = hgraph::engine_clock::now()) {
        std::this_thread::yield();
    }
    begin_cycle(now);
}

void Adaptors::on_after_graph_evaluation(const hgraph::GraphView& graph) {
    if (graph.is_root()) {
        end_cycle();
    }
}

void Adaptors::on_before_stop_graph(const hgraph::GraphView& graph) {
    if (graph.is_root()) {
        stop(graph.evaluation_time());
    }
}

void Adaptors::on_after_stop_graph(const hgraph::GraphView& graph) {
    if (graph.is_root()) {
        graph.lifecycle_observers().remove(this);
        observing_ = false;
        stopped();
    }
}

// ---- The nodes -----------------------------------------------------------------

void Status::eval(hgraph::In<"wake", hgraph::TS<i64>, hgraph::InputValidity::Unchecked>,
                  hgraph::Scalar<"channel", Handle<Instance>> channel,
                  hgraph::Out<hgraph::TS<channel_status>> out) {
    if (const auto& delivered = channel.value().channel->delivered(); delivered.has_value()) {
        out.set(delivered->status);
    }
}

void StatusError::eval(hgraph::In<"wake", hgraph::TS<i64>, hgraph::InputValidity::Unchecked>,
                       hgraph::Scalar<"channel", Handle<Instance>> channel,
                       hgraph::Out<hgraph::TS<error>> out) {
    if (const auto& delivered = channel.value().channel->delivered();
        delivered.has_value() && delivered->failure.has_value()) {
        out.set(*delivered->failure);
    }
}

namespace {
/// Whether a connection that `input` reads ticked at `now`. One assembled from
/// others (`[bid, ask]`) has no output of its own: it ticks as a position does.
bool ticked_at(const hgraph::TSInputView& input, datetime now) {
    if (const hgraph::TSOutputView source = input.bound_output(); source.bound()) {
        return source.last_modified_time() == now;
    }
    const auto any = [&](const auto& positions) {
        for (std::size_t index = 0; index < positions.size(); ++index) {
            if (ticked_at(input.indexed_child_at(index), now)) {
                return true;
            }
        }
        return false;
    };
    if (const auto* schema = input.schema(); schema == nullptr) {
        return false;
    } else if (schema->kind == hgraph::TSTypeKind::TSB) {
        return any(input.as_bundle());
    } else if (schema->kind == hgraph::TSTypeKind::TSL) {
        return any(input.as_list());
    }
    return false;
}
} // namespace

void Reset::eval(hgraph::In<"reset", hgraph::SIGNAL, hgraph::InputValidity::Unchecked> reset,
                 hgraph::Scalar<"channel", Handle<Instance>> channel, hgraph::DateTime now) {
    if (ticked_at(reset, now)) {
        channel.value().channel->reset(now);
    }
}

hgraph::Port<hgraph::TS<channel_status>> status(hgraph::Wiring& wiring,
                                                const hgraph::Port<hgraph::TS<i64>>& wake,
                                                Instance& instance) {
    return hgraph::wire<Status>(wiring, wake, Handle<Instance>{&instance});
}

hgraph::Port<hgraph::TS<error>> status_error(hgraph::Wiring& wiring,
                                             const hgraph::Port<hgraph::TS<i64>>& wake, Instance& instance) {
    return hgraph::wire<StatusError>(wiring, wake, Handle<Instance>{&instance});
}

// ---- The instances of a run, by name ---------------------------------------------

namespace detail {

namespace {
/// Fails for a use of channel_calls.h that the compiler never emits.
[[noreturn]] void misused(std::string_view name, std::string_view what) {
    throw std::logic_error(std::format("hglrt::channels: the instance `{}` {}", name, what));
}

services::detail::ChannelSite& site_of(std::string_view name) {
    const auto set = services::detail::composing();
    if (set) {
        if (const auto at = set->channels.find(name); at != set->channels.end()) {
            return at->second;
        }
    }
    misused(name, "is not open in the run being composed");
}
} // namespace

bool served_in_hgl(std::string_view name) {
    const auto set = services::detail::composing();
    return set && !set->channels.contains(name) && set->instances.contains(name);
}

void opened(std::string_view name, std::type_index types, void* end, Instance& instance) {
    const auto set = services::detail::composing();
    if (!set) {
        misused(name, "is opened outside the composition of a run");
    }
    if (!set->channels.try_emplace(std::string{name}, services::detail::ChannelSite{types, end, &instance}).second) {
        misused(name, "is opened twice");
    }
}

services::detail::ChannelSite& found(std::string_view name, std::type_index types) {
    services::detail::ChannelSite& site = site_of(name);
    if (site.types != types) {
        misused(name, "is of other types");
    }
    return site;
}

services::detail::ChannelSite& composed(const hgraph::Wiring& wiring, std::string_view name,
                                        std::type_index types, std::size_t place) {
    services::detail::ChannelSite& site = found(name, types);
    const bool several = services::detail::composed_site(name, place) != nullptr;
    const bool root = wiring.kind() == hgraph::WiringKind::TopLevel;
    if (std::exchange(site.composed, true) || (root && site.child != nullptr)) {
        fail_uncoded(std::format("a graph has a second call of the channel {}", name));
    }
    if (!root) {
        services::detail::note_in_child(name);
    }
    if (several) {
        return site;
    }
    if (!site.called) {
        misused(name, "is called before its graph says how it receives");
    }
    if (root) {
        site.called();
    }
    return site;
}

} // namespace detail

void check_burst(std::string_view name, i64 max_burst) {
    if (name.empty() || detail::served_in_hgl(name)) {
        services::detail::check_max_burst(max_burst);
    } else {
        detail::site_of(name).instance->judge(max_burst);
    }
}

void receives(std::string_view name, Form form, std::optional<i64> max_burst) {
    if (detail::served_in_hgl(name)) {
        if (max_burst.has_value()) {
            services::detail::check_max_burst(*max_burst);
        }
        services::detail::Instance& instance = services::detail::composing()->instances.find(name)->second;
        instance.max_burst = max_burst;
        instance.link->receives(form);
        return;
    }
    services::detail::ChannelSite& site = detail::site_of(name);
    site.instance->judge(max_burst);
    site.called = [instance = site.instance, form, max_burst] { instance->receives(form, max_burst); };
}

CallSites::CallSites(std::initializer_list<CallSite> sites)
    : sites_(std::make_shared<services::detail::CallSites>()) {
    const auto set = services::detail::composing();
    for (const CallSite& site : sites) {
        // SVC-13, SVC-17: keep a silent member slot without
        // taking a site belonging to another adaptor's actual call.
        if (site.member_only) {
            sites_->all.push_back({.name = std::string{site.name}, .form = site.form});
            continue;
        }
        if (!detail::served_in_hgl(site.name)) {
            detail::site_of(site.name).instance->judge(site.max_burst);
        } else if (site.max_burst.has_value()) {
            services::detail::check_max_burst(*site.max_burst);
        }
        const auto place = sites_->all.size();
        sites_->all.push_back(
            {.name = std::string{site.name}, .form = site.form, .max_burst = site.max_burst});
        set->sites[{std::string{site.name}, place}] = sites_;
    }
}

void CallSites::check_members() const {
    if (sites_->members && std::ranges::none_of(sites_->all, [](const auto& site) { return site.composed; })) {
        fail_uncoded("a channel member is read without a composed call");
    }
}

bool CallSites::of_one_instance() const {
    const auto& all = sites_->all;
    return std::ranges::all_of(all, [&](const auto& site) { return site.name == all.front().name; });
}

} // namespace hglrt::channels

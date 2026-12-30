// The objects of a run's service instances, and the ranks that tie their
// nodes to their clients (services.h).
#include <hglrt/channels.h>
#include <hglrt/service_channels.h>
#include <hglrt/services.h>

#include "crossing.h"
#include "map_entries.h"

#include <hglrt/key_sets.h>

#include <hgraph/runtime/node_scheduler.h>
#include <hgraph/types/graph_wiring.h>

#include <algorithm>
#include <format>
#include <stdexcept>

namespace hglrt::services {
namespace {
void check_calls(const detail::Set& set);
}

namespace detail {

namespace {

/// The set of the run being composed on this thread.
thread_local std::shared_ptr<Set> current;

/// How often the composition under way on it called each channel instance.
thread_local Counts* current_counts = nullptr;

/// The tag of the clock's one wake.
const std::string next_tag = "next";

/// The time `timeout` after `now`, or the end of time where there is none.
datetime due_after(datetime now, duration timeout) {
    return timeout < hgraph::MAX_DT - now ? now + timeout : hgraph::MAX_DT;
}

/// Fails for a use of this header that the compiler never emits.
[[noreturn]] void misused(std::string_view name, std::string_view what) {
    throw std::logic_error(std::format("hglrt::services: the instance `{}` {}", name, what));
}

} // namespace

// ---- Wakes ---------------------------------------------------------------------

Wake::Wake(const hgraph::NodeView& node) : graph_(node.graph_value()), node_(node.node_index()) {}

bool Wake::running() const {
    if (graph_ == nullptr) {
        return false;
    }
    const hgraph::GraphView graph = graph_->view();
    return graph.started() && !graph.is_stopping();
}

void Wake::at(datetime when) const {
    if (running()) {
        graph_->view().schedule_node(node_, when);
    }
}

std::optional<hgraph::NodeView> Wake::node() const {
    return running() ? std::optional{graph_->view().node_at(node_)} : std::nullopt;
}

void Wake::only_at(std::optional<datetime> when, datetime now) const {
    if (!running()) {
        return;
    }
    const hgraph::NodeView node = graph_->view().node_at(node_);
    const hgraph::NodeScheduler scheduler{node.scheduler_state(), graph_, node_, now};
    if (when.has_value()) {
        scheduler.schedule(*when, next_tag);
    } else {
        scheduler.un_schedule(next_tag);
    }
}

// ---- A `request` -----------------------------------------------------------------

RequestBook::RequestBook(std::shared_ptr<Ids> ids, Feedbacks feedbacks)
    : ids_(std::move(ids)), feedbacks_(feedbacks) {
    if (feedbacks_.response && !feedbacks_.request) {
        throw std::logic_error("hglrt::services: a response crosses a feedback only where its request does");
    }
}

void RequestBook::clock_started(Wake clock) {
    if (clock_.set()) {
        throw std::logic_error("hglrt::services: a graph that holds services is run once");
    }
    clock_ = clock;
}

requestor_id RequestBook::join() {
    const requestor_id client{++ids_->clients};
    clients_.try_emplace(client.number);
    return client;
}

void RequestBook::receives(requestor_id client, Wake receive) {
    clients_.at(client.number).receive = receive;
}

void RequestBook::withdraw(const Outstanding& request, datetime now, Change& into) {
    if (!request.entered || request.due <= now) {
        return;
    }
    // One sent in this very cycle, whose client then goes, never joins.
    if (std::erase_if(into.added, [&](const Added& added) { return added.key == request.key; }) == 0) {
        into.removed.push_back(request.key);
    }
}

void RequestBook::leave(requestor_id client, datetime now) {
    const auto left = clients_.find(client.number);
    if (left == clients_.end()) {
        return;
    }
    // CSVC-36: the entry leaves in this cycle, or one step later through a
    // feedback.
    Change& change = feedbacks_.request ? noted_ : arrived_;
    for (const auto& [due, number] : left->second.outstanding) {
        const auto request = requests_.find(number);
        withdraw(request->second, now, change);
        due_.erase({due, number});
        requests_.erase(request);
    }
    waiting_.erase(client.number);
    clients_.erase(left);
    if (!feedbacks_.request) {
        entries_.at(now);
    }
    close_.at(now);
}

void RequestBook::send(requestor_id client, Erased request, duration timeout, datetime now) {
    const std::uint64_t number = ++ids_->requests;
    const request_key key{client, request_id{number}};
    const datetime due = due_after(now, timeout);
    (feedbacks_.request ? noted_ : arrived_).added.push_back(Added{key, request, due});
    requests_.emplace(number, Outstanding{key, std::move(request), due, !feedbacks_.request});
    clients_.at(client.number).outstanding.emplace(due, number);
    due_.emplace(due, number);
    if (!feedbacks_.request) {
        entries_.at(now);
    }
    close_.at(now);
}

void RequestBook::reply(const request_key& key, Erased outcome, datetime now) {
    const std::uint64_t number = std::get<1>(key).number;
    const auto request = requests_.find(number);
    // CSVC-6, item 6: "A tick for a key that is no longer outstanding is
    // dropped without failure".
    if (request == requests_.end() || request->second.key != key) {
        return;
    }
    request->second.reply = std::move(outcome);
    replied_.push_back(number);
    if (!feedbacks_.response) {
        Client& client = clients_.at(std::get<0>(key).number);
        client.replied.push_back(number);
        client.receive.at(now);
    }
    close_.at(now);
}

void RequestBook::take(std::uint64_t number, datetime now, datetime from) {
    const auto taken = requests_.find(number);
    Outstanding request = std::move(taken->second);
    requests_.erase(taken);
    due_.erase({request.due, number});
    const std::uint64_t owner = std::get<0>(request.key).number;
    Client& client = clients_.at(owner);
    client.outstanding.erase({request.due, number});
    // CSVC-15: the entry leaves one step after the take.
    withdraw(request, now, noted_);
    if (client.arriving_from < from) {
        client.ready.merge(client.arriving);
        client.arriving_from = from;
    }
    client.arriving.emplace(number, Response{std::move(request.request), std::move(request.reply)});
    waiting_.insert(owner);
}

std::optional<RequestBook::Response> RequestBook::receive(requestor_id id, datetime now) {
    const auto found = clients_.find(id.number);
    if (found == clients_.end()) {
        return std::nullopt;
    }
    Client& client = found->second;
    if (!feedbacks_.response) {
        // CSVC-26: a reply, and then a time-out. A removed client has no call
        // to come here.
        for (const std::uint64_t number : std::exchange(client.replied, {})) {
            if (requests_.contains(number)) {
                take(number, now, now);
            }
        }
        while (!client.outstanding.empty() && client.outstanding.begin()->first <= now) {
            take(client.outstanding.begin()->second, now, now);
        }
    }
    if (client.arriving_from <= now) {
        client.ready.merge(client.arriving);
    }
    if (client.ready.empty()) {
        return std::nullopt;
    }
    Response first = std::move(client.ready.begin()->second);
    client.ready.erase(client.ready.begin());
    if (client.ready.empty() && client.arriving.empty()) {
        waiting_.erase(id.number);
    }
    close_.at(now);
    return first;
}

void RequestBook::tick(datetime now) {
    next_.reset();
    if (!arrived_.added.empty() || !arrived_.removed.empty() ||
        (!shown_due_.empty() && shown_due_.begin()->first <= now)) {
        entries_.at(now);
    }
    for (const std::uint64_t client : waiting_) {
        clients_.at(client).receive.at(now);
    }
    if (!feedbacks_.response) {
        for (auto due = due_.begin(); due != due_.end() && due->first <= now; ++due) {
            const request_key& key = requests_.at(due->second).key;
            clients_.at(std::get<0>(key).number).receive.at(now);
        }
    }
    close_.at(now);
}

RequestBook::Change RequestBook::entries(datetime now) {
    Change change;
    const auto leave = [&](std::uint64_t number) {
        const auto left = shown_.find(number);
        if (left != shown_.end()) {
            shown_due_.erase({left->second.due, number});
            change.removed.push_back(left->second.key);
            shown_.erase(left);
        }
    };
    // CSVC-25: "As the due cycle begins, the entry leaves `requests`".
    while (!shown_due_.empty() && shown_due_.begin()->first <= now) {
        leave(shown_due_.begin()->second);
    }
    const Change arrived = std::exchange(arrived_, {});
    for (const request_key& key : arrived.removed) {
        leave(std::get<1>(key).number);
    }
    for (const Added& added : arrived.added) {
        const std::uint64_t number = std::get<1>(added.key).number;
        shown_.emplace(number, Added{added.key, nullptr, added.due});
        shown_due_.emplace(added.due, number);
        change.added.push_back(added);
    }
    return change;
}

void RequestBook::close(datetime now) {
    const datetime step = now + hgraph::MIN_TD;
    // What reaches its call through a feedback, and what a call did not take
    // as a `capture` ended its child's pass: a reply, and then a time-out
    // (CSVC-26).
    for (const std::uint64_t number : std::exchange(replied_, {})) {
        if (requests_.contains(number)) {
            take(number, now, step);
        }
    }
    while (!due_.empty() && due_.begin()->first <= now) {
        take(due_.begin()->second, now, step);
    }
    // What crosses to `Entries`. A request that is due by then never joins
    // (CSVC-25, item 2).
    for (Added& added : noted_.added) {
        const auto request = requests_.find(std::get<1>(added.key).number);
        if (request != requests_.end() && added.due > step) {
            request->second.entered = true;
            arrived_.added.push_back(std::move(added));
        }
    }
    std::ranges::move(noted_.removed, std::back_inserter(arrived_.removed));
    noted_ = {};

    std::optional<datetime> next;
    if (!arrived_.added.empty() || !arrived_.removed.empty() || !waiting_.empty()) {
        next = step;
    } else if (!due_.empty() && due_.begin()->first < hgraph::MAX_DT) {
        next = due_.begin()->first;
    }
    if (next != next_) {
        next_ = next;
        clock_.only_at(next, now);
    }
}

// ---- A `publish` -------------------------------------------------------------------

void PublishBook::hold(requestor_id client, const std::optional<hgraph::TimeSeriesReference>& argument,
                       datetime now) {
    const auto held = held_.find(client.number);
    if (argument.has_value()) {
        if (held != held_.end() && held->second == *argument) {
            return;
        }
        held_.insert_or_assign(client.number, *argument);
    } else if (held != held_.end()) {
        held_.erase(held);
    } else {
        return;
    }
    touched_.insert(client.number);
    entries_.at(now);
}

PublishBook::Change PublishBook::entries() {
    Change change;
    for (const std::uint64_t number : std::exchange(touched_, {})) {
        const auto held = held_.find(number);
        if (held != held_.end()) {
            given_.insert(number);
            change.held.emplace_back(requestor_id{number}, held->second);
        } else if (given_.erase(number) != 0) {
            change.left.push_back(requestor_id{number});
        }
    }
    return change;
}

void PublishBook::rekey(requestor_id client, datetime now) {
    if (held_.contains(client.number)) {
        rekeyed_.insert(client.number);
        copied_.at(now);
        cross_.at(now);
    }
}

std::vector<requestor_id> PublishBook::rekeyed() {
    std::vector<requestor_id> clients;
    for (const std::uint64_t number : std::exchange(rekeyed_, {})) {
        clients.push_back(requestor_id{number});
    }
    return clients;
}

void PublishBook::cross(const hgraph::TSInputView& near, const hgraph::TSInputView& far) {
    if (std::optional<Crossing> crossing = captured(near, far)) {
        crossing_ = std::make_shared<const Crossing>(std::move(*crossing));
        crossed_.at(near.evaluation_time() + hgraph::MIN_TD);
    }
}

void PublishBook::deliver(const hgraph::TSOutputView& far) {
    if (const auto crossing = std::exchange(crossing_, nullptr)) {
        detail::deliver(far, *crossing);
    } else if (!far.valid()) {
        far.as_dict().begin_mutation(far.evaluation_time()).touch();
    }
}

bool holds_collection(const hgraph::TSValueTypeMetaData& schema) {
    switch (schema.kind) {
    case hgraph::TSTypeKind::TSS:
    case hgraph::TSTypeKind::TSL:
    case hgraph::TSTypeKind::TSD: return true;
    case hgraph::TSTypeKind::TSB:
        return std::any_of(schema.fields(), schema.fields() + schema.field_count(),
                           [](const auto& field) { return holds_collection(*field.type); });
    default: return false;
    }
}

void copy_entries(const hgraph::TSOutputView& own, const hgraph::TSInputView& entries,
                  const std::vector<requestor_id>& rekeyed) {
    const auto now = own.evaluation_time();
    const auto from = entries.as_dict();
    auto mutation = own.as_dict().begin_mutation(now);
    for (const auto& key : from.removed_keys()) {
        if (!from.contains(key)) {
            hglrt::detail::withdraw_leaving_key(own, key);
            static_cast<void>(mutation.erase(key));
        }
    }
    for (const auto& [key, argument] : from.modified_items()) {
        const bool joins = !own.as_dict().contains(key);
        const hgraph::TSOutputView entry{own.output(), mutation.at(key), now};
        if (joins) {
            // Each window in it is a sample (SVC-52, item 5), and each part is
            // there though it does not tick (CSVC-45, item 1).
            keyed_detail::sample_map_entry(entry, argument);
        } else {
            keyed_detail::forward_map_entry(entry, argument);
        }
    }
    for (const requestor_id& client : rekeyed) {
        const hgraph::Value key{client};
        if (from.contains(key.view()) && own.as_dict().contains(key.view())) {
            keyed_detail::forward_silent_keys(own.as_dict().at(key.view()), from.at(key.view()));
        }
    }
    if (!own.valid()) {
        mutation.touch();
    }
}

// ---- A `feed` and a `subscribe` ----------------------------------------------------

void OutputBook::designate(hgraph::TimeSeriesReference output, datetime now) {
    output_ = std::move(output);
    for (const auto& [number, follower] : followers_) {
        if (const auto node = follower.first.node()) {
            follower.second(*node, output_, now);
        }
    }
}

requestor_id OutputBook::follow(Wake follower, Give give) {
    const requestor_id id{++ids_->clients};
    followers_.emplace(id.number, std::pair{follower, give});
    return id;
}

// ---- Composing a run ---------------------------------------------------------------

std::shared_ptr<Set> composing() noexcept {
    return current;
}

Within::Within(std::shared_ptr<Set> set, std::optional<std::size_t> adaptor) noexcept
    : before_(std::exchange(current, std::move(set))), counts_before_(std::exchange(current_counts, &counts_)) {
    if (current) {
        ++current->compositions;
        adaptor_before_ = std::exchange(current->building, adaptor);
        noted_before_ = std::exchange(current->in_children, {});
    }
}

Within::~Within() {
    if (current) {
        current->building = adaptor_before_;
        current->in_children = std::move(noted_before_);
    }
    current = std::move(before_);
    current_counts = counts_before_;
}

namespace {

/// Fails the construction of a graph that calls the instance `name`, or its
/// channel, a second time (SVC-13, item 2; RUN-4).
[[noreturn]] void second_call(std::string_view name) {
    fail_uncoded(std::format("a graph has a second call of the channel {}", name));
}

/// Has the instance that `site` names receive as `form`, before the run.
void receives_at(const CallSite& site, channels::Form form, std::optional<i64> max_burst) {
    if (const auto native = current->channels.find(site.name); native != current->channels.end()) {
        native->second.instance->receives(form, max_burst);
        return;
    }
    LinkBook& link = *current->instances.find(site.name)->second.link;
    if (form == channels::Form::uncalled) {
        link.uncalled();
    } else {
        link.receives(form);
    }
}

/// Makes `site` the call of its graph: how it receives is the instance's.
void choose(CallSite& site) {
    if (!std::exchange(site.chosen->call, true)) {
        receives_at(site, site.form, site.max_burst);
    }
}

/// Makes `site`, which a child composed later holds, the call of its graph,
/// where no other is. What the instance does until then depends on which site it
/// is, so two of one instance are not told apart, nor two whose members are read.
void expect(CallSites& sites, CallSite& site) {
    for (const CallSite& other : sites.all) {
        if (&other != &site && other.chosen->call && (sites.members || other.name == site.name)) {
            fail_uncoded(std::format("a part of the graph that is composed while the run is under way has "
                                     "two calls of the channel {}, and which of them it composes is not "
                                     "known before, which is not written yet (hgl-compiler#2733)",
                                     site.name));
        }
    }
    choose(site);
}

/// The sites that `name` and `site` are of; null where the graph has one.
CallSites* sites_of(std::string_view name, std::size_t site) {
    if (!current) {
        return nullptr;
    }
    const auto at = current->sites.find({std::string{name}, site});
    return at == current->sites.end() ? nullptr : at->second.get();
}

/// Whether some site of `sites` is composed.
bool one_composed(const CallSites& sites) {
    return std::ranges::any_of(sites.all, &CallSite::composed);
}

} // namespace

void count_call(const hgraph::Wiring& wiring, std::string_view name, std::size_t site) {
    if (current_counts != nullptr && ++(*current_counts)[{&wiring, std::string{name}, site}] > 1) {
        second_call(name);
    }
}

CallSite* site_of(std::string_view name, std::size_t site) {
    CallSites* sites = sites_of(name, site);
    return sites == nullptr ? nullptr : &sites->all.at(site);
}

void note_beside(std::string_view name, std::size_t site, const hgraph::WiringInstance* send) {
    if (current && current->building) {
        current->sent_beside[{std::string{name}, site}] = send;
    }
}

CallSite* composed_site(std::string_view name, std::size_t site) {
    CallSites* sites = sites_of(name, site);
    if (sites == nullptr) {
        return nullptr;
    }
    CallSite& here = sites->all.at(site);
    // The first composition is the run's, and each other is of a child under way.
    const bool before = current->compositions == 1;
    for (CallSite& other : sites->all) {
        if (&other == &here) {
            continue;
        }
        if (other.composed) {
            second_call(name);
        }
        // One expected of a child composed later is not the call after all.
        if (before && std::exchange(other.chosen->call, false)) {
            receives_at(other, channels::Form::uncalled, {});
            if (const auto native = current->channels.find(other.name); native != current->channels.end()) {
                native->second.child = nullptr;
            }
        }
    }
    here.composed = true;
    choose(here);
    return &here;
}

Shared<Chosen> the_one_site() {
    return {std::make_shared<Chosen>(Chosen{.call = true})};
}

Shared<Chosen> chosen_at(std::string_view name, std::size_t site) {
    const CallSite* const at = site_of(name, site);
    return at == nullptr ? the_one_site() : Shared<Chosen>{at->chosen};
}

/// SVC-39 item 4 judges even a call whose result is unused.
void called_by_adaptor(Instance& instance) {
    if (current->building && instance.kind != Kind::channel) {
        const bool added = current->calls[*current->building].insert(&instance).second;
        // At activation the root calls have been checked. A new edge
        // can close a cycle through them, even for an unused result.
        if (added && instance.closed) {
            check_calls(*current);
        }
    }
}

void composed_later(std::initializer_list<Held> held) {
    for (const Held& call : held) {
        if (current) {
            note_in_child(call.name);
            const auto at = current->instances.find(call.name);
            if (at != current->instances.end()) {
                // A potential client needs a rank and a capture watch only.
                watch_feed(at->second);
            }
        }
        if (CallSite* site = site_of(call.name, call.site); site != nullptr) {
            site->later = true;
        }
    }
}

Instance& opened(std::string_view name, Kind kind, std::type_index types) {
    if (!current) {
        misused(name, "is opened outside the composition of a run");
    }
    const auto [at, added] = current->instances.try_emplace(std::string{name}, Instance{kind, types});
    if (!added) {
        misused(name, "is opened twice");
    }
    if (kind == Kind::feed || kind == Kind::subscribe) {
        at->second.output = std::make_shared<OutputBook>(current->ids);
    }
    return at->second;
}

Instance& found(std::string_view name, Kind kind, std::type_index types) {
    if (current) {
        const auto at = current->instances.find(name);
        if (at != current->instances.end()) {
            if (at->second.kind != kind || at->second.types != types) {
                misused(name, "is of another kind or other types");
            }
            return at->second;
        }
    }
    misused(name, "is not open in the run being composed");
}

void note_in_child(std::string_view name) {
    current->in_children.emplace(name);
}

bool in_child(const hgraph::Wiring& wiring, std::string_view name, Instance& instance, bool client) {
    if (client) {
        called_by_adaptor(instance);
    }
    const bool child = wiring.kind() != hgraph::WiringKind::TopLevel;
    if (child) {
        instance.client_in_child = true;
        note_in_child(name);
    }
    if (instance.closed && (!child || !instance.child_named)) {
        misused(name, "is closed, and names no child that holds this client");
    }
    return child;
}

void check_timeout(duration timeout) {
    if (timeout <= duration::zero()) {
        fail_uncoded("the `timeout` of a request is not more than zero");
    }
}

error timed_out() {
    return make_error("the request had no reply within its `timeout`", std::string{request_timeout});
}

void served(std::string_view name, Instance& instance, hgraph::WiringPortRef output,
            const hgraph::WiringInstance* reads) {
    if (instance.served.has_value()) {
        misused(name, "is served twice");
    }
    instance.served = std::move(output);
    instance.reads = reads;
}

hgraph::WiringPortRef add_unique(hgraph::Wiring& wiring, std::type_index type, hgraph::NodeBuilder builder,
                                 std::span<const hgraph::WiringPortRef> inputs, hgraph::Value scalars) {
    // SVC-51, EXPR-9: build the input endpoint from the sources as `wire` does,
    // so a structural port (e.g. a struct literal at a `publish` call) wires
    // each field's source rather than assuming one peered output.
    const auto* node = builder.type().schema();
    builder.input_endpoint(hgraph::graph_wiring_detail::input_endpoint_for_sources(
        node != nullptr ? node->input_schema : nullptr, inputs));
    return wiring.add_unique_node(type, std::move(builder), inputs, std::move(scalars));
}

} // namespace detail

Children::Children() : set_(detail::composing()) {
    if (set_) {
        before_ = std::exchange(set_->in_children, {});
    }
}

Children::~Children() {
    if (set_) {
        set_->in_children.merge(before_);
    }
}

void counts(const hgraph::Wiring& wiring, std::initializer_list<Held> names) {
    const auto set = detail::composing();
    for (const auto& [name, place] : names) {
        if (set && !set->in_children.contains(name)) {
            continue;
        }
        const detail::CallSite* site = detail::site_of(name, place);
        if (site != nullptr && !site->composed && !site->later) {
            continue;
        }
        const auto at = set ? set->instances.find(name) : decltype(set->instances.find(name)){};
        if (set && at != set->instances.end() && at->second.kind == detail::Kind::channel) {
            detail::count_call(wiring, name, place);
        }
    }
}

void holds(hgraph::Wiring& wiring, const hgraph::WiringInstance* child, std::initializer_list<Held> names) {
    // ERR-8: both hosts can contain clients. The result follows both
    // hosts, so service books can close after it regardless of activation.
    const auto* result = child;
    const auto* successor = hglrt::detail::capture_host(child, true);
    child = hglrt::detail::capture_host(child);
    const auto set = detail::composing();
    const auto held = set ? std::exchange(set->in_children, {}) : decltype(set->in_children){};
    for (const auto& [name, place] : names) {
        const bool open = set && (set->instances.contains(name) || set->channels.contains(name));
        if (open && !held.contains(name)) {
            continue;
        }
        detail::CallSites* sites = detail::sites_of(name, place);
        if (sites != nullptr && !sites->all.at(place).composed) {
            // The branch that has it is not selected, or another is the call.
            if (!sites->all.at(place).later || detail::one_composed(*sites)) {
                continue;
            }
            detail::expect(*sites, sites->all.at(place));
        }
        // SVC-40 item 6: only the composed site contributes its send.
        // Follow it for SVC-23 without ranking the child after the send.
        if (set && child && !set->sent_beside.empty()) {
            const auto send = set->sent_beside.find({std::string{name}, place});
            if (send != set->sent_beside.end()) {
                set->arguments[child].push_back(send->second);
            }
        }
        if (const auto channel = set ? set->channels.find(name) : decltype(set->channels.find(name)){};
            set && channel != set->channels.end() && child != nullptr) {
            detail::ChannelSite& site = channel->second;
            if (std::exchange(site.child, child) != nullptr) {
                detail::second_call(name);
            }
            if (sites == nullptr) {
                if (!site.called) {
                    detail::misused(name, "is called before its graph says how it receives");
                }
                site.called();
            }
            // The child does not read what is sent beside it, and says
            // whether the call is live.
            for (const auto* beside : site.beside) {
                wiring.add_rank_dependency(beside, result);
            }
            continue;
        }
        const auto at = set ? set->instances.find(name) : decltype(set->instances.find(name)){};
        if (!set || at == set->instances.end() || child == nullptr) {
            detail::misused(name, "is not open where a child is said to hold a client of it");
        }
        if (at->second.link) {
            at->second.link->called();
        }
        at->second.children.push_back(child);
        if (successor && successor != child) {
            at->second.children.push_back(successor);
            at->second.senders.push_back(result);
        }
        at->second.child_named = true;
    }
}

namespace {

using Node = const hgraph::WiringInstance*;
using Links = std::map<Node, std::vector<Node>>;

/// Return to a node after visiting its inputs to take it off the active path.
struct Visit {
    Node node;
    bool leaving = false;
};

/// A bundle may have a different producer for each field.
void producers(const hgraph::WiringPortRef& port, std::vector<Visit>& pending) {
    if (port.is_structural_source()) {
        for (const auto& child : port.structural_children()) {
            producers(child, pending);
        }
    } else if (const auto* node = port.peered_node_or_null()) {
        pending.push_back({node});
    }
}

/// Walk backwards through ordinary wiring and the extra steps of the
/// particular rule. Each node is expanded once, even for many clients
/// sharing a producer. An explicit stack also handles long wiring loops.
std::set<Node> upstream(std::vector<Visit> pending, const Links& links, bool check_cycles) {
    std::set<Node> seen;
    std::set<Node> active;
    while (!pending.empty()) {
        const auto [node, leaving] = pending.back();
        pending.pop_back();
        if (leaving) {
            active.erase(node);
            continue;
        }
        if (!seen.insert(node).second) {
            if (active.contains(node)) {
                fail_uncoded("the connections of this run form a cycle, and no feedback stands on it");
            }
            continue;
        }
        if (check_cycles) {
            active.insert(node);
            pending.push_back({node, true});
        }
        for (const auto& input : node->inputs) {
            producers(input.source, pending);
        }
        if (const auto at = links.find(node); at != links.end()) {
            for (Node source : at->second) {
                pending.push_back({source});
            }
        }
    }
    return seen;
}

/// Every forbidden call cycle has a non-request edge. Follow all calls
/// back from its destination, including requests (SVC-39 item 4).
void check_calls(const detail::Set& set) {
    for (const auto& [caller, calls] : set.calls) {
        std::vector<std::size_t> pending;
        for (const auto* call : calls) {
            if (call->kind != detail::Kind::request) {
                pending.push_back(call->adaptor);
            }
        }
        std::set<std::size_t> seen;
        while (!pending.empty()) {
            const auto graph = pending.back();
            pending.pop_back();
            if (graph == caller) {
                fail_uncoded("the adaptors of this run call each other in a cycle through a non-request service");
            }
            const auto next = set.calls.find(graph);
            if (next != set.calls.end() && seen.insert(graph).second) {
                for (const auto* call : next->second) {
                    pending.push_back(call->adaptor);
                }
            }
        }
    }
}

} // namespace

void begin_adaptor(std::initializer_list<std::string_view> names) {
    auto& set = *detail::composing();
    set.building = set.adaptor_count++;
    for (const auto name : names) {
        auto& instance = set.instances.find(name)->second;
        instance.adaptor = *set.building;
        set.group.push_back(&instance);
    }
}

void end_adaptor(hgraph::Wiring& wiring) {
    auto& set = *detail::composing();
    const auto group = std::exchange(set.group, {});
    set.building.reset();
    set.sent_beside.clear();
    // SVC-23: an argument leads to the result of its own request
    // and a send beside a child leads to the results of that child.
    // Channel arrivals have no such edge. Do not cross into another
    // adaptor's graph by following the ranks installed at close.
    const auto arguments = std::exchange(set.arguments, {});
    std::vector<std::pair<detail::Instance*, Feedbacks>> choices;
    for (auto* input : group) {
        if (input->choose) {
            choices.emplace_back(input, input->feedbacks);
        }
    }
    if (choices.empty()) {
        return;
    }
    for (const auto* output : group) {
        if (output->kind == detail::Kind::channel || output->kind == detail::Kind::publish) {
            continue;
        }
        const auto sources = upstream({{output->reads}}, arguments, false);
        for (auto& [input, timing] : choices) {
            if (sources.contains(input->trace)) {
                timing.request = true;
                if (output == input && input->kind == detail::Kind::request) {
                    timing.response = true;
                }
            }
        }
    }
    for (auto& [input, timing] : choices) {
        input->choose(wiring, *input, timing);
        if (input->kind == detail::Kind::publish) {
            wiring.add_rank_dependency(input->trace, input->reads);
        }
        input->choose = {};
    }
}

void check_cycles() {
    auto& set = *detail::composing();
    check_calls(set);
    // SVC-39 items 1 to 3: ordinary wiring is acyclic. Every remaining
    // cycle must cross at least one of these joins between separate nodes.
    Links joins;
    for (const auto& [name, instance] : set.instances) {
        const auto send = [&](Node sender) {
            if (instance.entries && !instance.feedbacks.request) {
                joins[instance.entries].push_back(sender);
            }
        };
        const auto receive = [&](Node receiver) {
            if (instance.reads && !instance.feedbacks.response && instance.kind != detail::Kind::channel &&
                instance.kind != detail::Kind::publish) {
                joins[receiver].push_back(instance.reads);
            }
        };
        for (Node sender : instance.senders) {
            send(sender);
        }
        for (Node receiver : instance.receivers) {
            receive(receiver);
        }
        for (Node child : instance.children) {
            send(child);
            receive(child);
        }
        for (Node beside : instance.beside) {
            send(beside);
        }
        if (instance.kind == detail::Kind::publish && instance.trace) {
            joins[instance.trace].push_back(instance.reads);
        }
    }
    std::vector<Visit> roots;
    for (const auto& [after, before] : joins) {
        roots.push_back({after});
    }
    upstream(std::move(roots), joins, true);
    // Retain actual calls for children composed later (SVC-39 item 4).
}

void close(hgraph::Wiring& wiring, std::string_view name) {
    const auto set = detail::composing();
    const auto at = set ? set->instances.find(name) : decltype(set->instances.find(name)){};
    if (!set || at == set->instances.end() || at->second.closed) {
        detail::misused(name, "is closed where it is not open");
    }
    detail::Instance& instance = at->second;
    // A channel with no result type is assigned nothing (SVC-9, item 6), and
    // nor is a `publish` (SVC-50, item 3).
    if (!instance.served.has_value() && instance.kind != detail::Kind::channel &&
        instance.kind != detail::Kind::publish) {
        detail::misused(name, "is closed and not served");
    }
    if (instance.client_in_child && !instance.child_named) {
        detail::misused(name, "has a client in a child that is not named");
    }
    // `after` is ranked after `before`, where the instance has both.
    const auto rank = [&](const hgraph::WiringInstance* before, const hgraph::WiringInstance* after) {
        if (before != nullptr && after != nullptr) {
            wiring.add_rank_dependency(after, before);
        }
    };
    const bool request = instance.kind == detail::Kind::request;
    const bool channel = instance.kind == detail::Kind::channel;
    // A child is one node: it sends and receives.
    std::vector<const hgraph::WiringInstance*> senders = std::move(instance.senders);
    std::vector<const hgraph::WiringInstance*> receivers = std::move(instance.receivers);
    senders.insert(senders.end(), instance.children.begin(), instance.children.end());
    receivers.insert(receivers.end(), instance.children.begin(), instance.children.end());
    for (const auto* sender : senders) {
        rank(instance.clock, sender);
        rank(sender, instance.close);
        if (!instance.feedbacks.request) {
            rank(sender, instance.entries);
        }
    }
    for (const auto* receiver : receivers) {
        rank(instance.clock, receiver);
        rank(receiver, instance.close);
        // Through a feedback, a response reaches its call a cycle later, and
        // an arrival always does (CSVC-12).
        if (!channel && instance.kind != detail::Kind::publish && (!request || !instance.feedbacks.response)) {
            rank(instance.reads, receiver);
        }
    }
    // It asks whether the call is live once the child has run (SVC-25).
    for (const auto* beside : instance.beside) {
        for (const auto* child : instance.children) {
            rank(child, beside);
        }
        rank(beside, instance.entries);
    }
    rank(instance.clock, instance.entries);
    rank(instance.entries, instance.close);
    if (request || channel) {
        rank(instance.reads, instance.close);
    }
    // What is left finds the instance in a child composed later; the wiring's
    // own nodes are gone by then.
    instance.closed = true;
    instance.served.reset();
    instance.senders.clear();
    instance.receivers.clear();
    instance.children.clear();
    instance.beside.clear();
}

} // namespace hglrt::services

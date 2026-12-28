// Core's capabilities and the native operations on them (capabilities.h).
#include "instant_text.h"

#include <hgraph/runtime/diagnostic_path.h>
#include <hgraph/types/graph_wiring.h>
#include <hglrt/capabilities.h>
#include <hglrt/temporal.h>

#include <algorithm>
#include <format>
#include <optional>
#include <string>
#include <utility>

namespace hglrt {

namespace {

/// The wiring of the root graph being wired on this thread; none outside one.
thread_local hgraph::Wiring* root_wiring = nullptr;

/// The innermost continuation that several branches being wired on this thread
/// reach, and the innermost copy of one that is being wired.
thread_local SharedContinuation* shared_continuation = nullptr;
thread_local Continuation* wired_continuation = nullptr;

/// hgraph's levels, on spdlog's scale, of core's `LogLevel` members, in
/// core's order.
constexpr int spdlog_levels[] = {1, 2, 3, 4};

/// The tag hgraph keeps a wake asked for under `tag` with: none for none,
/// and otherwise the tag itself. hgraph keeps a wake under the empty text
/// as under any other tag (hgraph#2001, in 0.9.36), as CAP-4 has it.
std::optional<std::string> engine_tag(const std::optional<str>& tag) {
    if (!tag.has_value()) {
        return std::nullopt;
    }
    return std::string{*tag};
}

/// Fails unless `at` is a duration a wake may be asked for with in `hook`
/// (TIME-8, CAP-4, CAP-5).
void check_delay(duration at, Hook hook, std::source_location where) {
    if (at < duration::zero()) {
        fail(codes::non_positive_duration, "a wake is asked for with a duration below zero", where);
    }
    if (at == duration::zero() && hook != Hook::start) {
        fail(codes::non_positive_duration,
             "a wake is asked for with a duration of zero, which only `start` takes", where);
    }
}

/// The tag an alarm's one wake is kept under in its node's scheduler. A
/// scheduler's tags go to hgraph as they are (`engine_tag`), so one may be
/// spelled the same, but a node injects `alarm` or `scheduler`, not both
/// (TIME-8), and no scheduler's tag shares a node with this one.
const std::string alarm_tag = "alarm";

/// Whether a wake at `at`, asked for in `hook` at the evaluation time
/// `now`, is dropped: one before `now`, and in an evaluation one at it,
/// which no cycle can still run at (CRUN-3).
bool dropped(datetime at, datetime now, Hook hook) {
    return hook == Hook::start ? at < now : at <= now;
}

/// Borrow the run's logger with this node's provenance, as a LoggerView
/// injection does. A timer only needs it to issue a drop diagnostic.
hgraph::LoggerView logger_of(const hgraph::NodeView& node) {
    const auto graph = node.graph();
    return hgraph::LoggerView{graph.logger(), node.pointer(), graph.logger_ops()};
}

} // namespace

GlobalState run_store(hgraph::Wiring& wiring) {
    return GlobalState{(root_wiring != nullptr ? *root_wiring : wiring).global_state()};
}

detail::RootWiring::RootWiring(hgraph::Wiring& root) noexcept
    : before_(std::exchange(root_wiring, &root)) {}

detail::RootWiring::~RootWiring() {
    root_wiring = before_;
}

SharedContinuation::SharedContinuation(std::size_t id) noexcept
    : id_(id), outer_(std::exchange(shared_continuation, this)) {}

SharedContinuation::~SharedContinuation() {
    shared_continuation = outer_;
}

Continuation::Continuation(std::size_t id) : outer_(wired_continuation), of_(shared_continuation) {
    while (of_ != nullptr && of_->id_ != id) {
        of_ = of_->outer_;
    }
    if (of_ == nullptr) {
        fail_uncoded("a continuation is wired outside the selection that it follows");
    }
    repeats_ = of_->wired_;
    wired_continuation = this;
}

Continuation::~Continuation() {
    of_->wired_ = true;
    wired_continuation = outer_;
}

bool ContinuedCalls::any() noexcept {
    return shared_continuation != nullptr;
}

const std::any* ContinuedCalls::repeated(detail::StoreAccess access, std::string_view key) {
    // A copy wired first inside one that repeats takes that one's calls.
    for (const Continuation* copy = wired_continuation; copy != nullptr; copy = copy->outer_) {
        if (!copy->repeats_) {
            continue;
        }
        const auto& calls = copy->of_->calls_;
        if (copy->next_ == calls.size() || calls[copy->next_].access != access || calls[copy->next_].key != key) {
            fail_uncoded(std::format("two copies of what follows a selection use the store's key '{}' apart", key));
        }
        const std::any& given = calls[copy->next_++].given;
        for (const Continuation* inner = wired_continuation; inner != copy; inner = inner->outer_) {
            inner->of_->calls_.push_back({access, std::string{key}, given});
        }
        return &given;
    }
    using detail::StoreAccess;
    for (const SharedContinuation* shared = shared_continuation; shared != nullptr; shared = shared->outer_) {
        const auto orders = [&](const detail::StoreCall& call) {
            return call.key == key && (access == StoreAccess::put || call.access == StoreAccess::put);
        };
        if (shared->wired_ && std::ranges::any_of(shared->calls_, orders)) {
            fail_uncoded(std::format("a branch uses the store's key '{}' before what follows its `if` or `switch`, "
                                     "which an earlier branch reaches too and which uses that key: this order is "
                                     "not written yet (hgl-compiler#4096)",
                                     key));
        }
    }
    return nullptr;
}

void ContinuedCalls::keep(detail::StoreAccess access, std::string_view key, const std::any& given) {
    for (const Continuation* copy = wired_continuation; copy != nullptr; copy = copy->outer_) {
        copy->of_->calls_.push_back({access, std::string{key}, given});
    }
}

// ---- The logger ----------------------------------------------------------------

LogLevel Logger::level() const noexcept {
    const int level = view_.effective_level();
    if (level <= spdlog_levels[0]) {
        return LogLevel::debug;
    }
    if (level == spdlog_levels[1]) {
        return LogLevel::info;
    }
    if (level == spdlog_levels[2]) {
        return LogLevel::warning;
    }
    return LogLevel::error;
}

void fn_log_message(const Logger& logger, LogLevel level, std::string_view message) {
    logger.view().log(spdlog_levels[static_cast<int>(level)], message);
}

// ---- The scheduler -------------------------------------------------------------

void DroppedWakes::record(const hgraph::NodeView& node, datetime at) {
    if (count_++ == 0) {
        logger_of(node).warn("Dropped wake requested by {} for {}Z at or before the evaluation time",
                             hgraph::diagnostic::node_label(node),
                             detail::instant_text(at, detail::InstantFormat::publication));
    }
}

void DroppedWakes::finish(const hgraph::NodeView& node) const {
    if (count_ > 1) {
        logger_of(node).info("Additional dropped wakes totaled {}", count_ - 1);
    }
}

void DroppedWakeLog::record(datetime at) const noexcept {
    if (apply != nullptr) {
        try {
            apply(*node, Operation::record, at);
        } catch (...) {
            // A dropped wake is never a failure (TIME-8).
        }
    }
}

void DroppedWakeLog::finish() const noexcept {
    if (apply != nullptr) {
        try {
            apply(*node, Operation::finish, {});
        } catch (...) {
            // Preserve any failure already raised by the stop hook.
        }
    }
}

Scheduler::Scheduler(hgraph::NodeScheduler view, Hook hook, DroppedWakeLog drop_log)
    : view_(view), hook_(hook), drop_log_(drop_log) {}

bool Scheduler::record_drop(datetime at, bool on_wall_clock) const {
    if (on_wall_clock && (drop_log_.node == nullptr || drop_log_.node->evaluation_clock().supports_wall_clock())) {
        return false; // Let hgraph handle real-time requests or an unbound view.
    }
    drop_log_.record(at);
    return true;
}

std::optional<datetime> Scheduler::next_scheduled_time() const noexcept {
    if (!view_.is_scheduled()) {
        return std::nullopt;
    }
    return view_.next_scheduled_time();
}

void schedule_Scheduler_duration_str__bool(const Scheduler& capability, duration at,
                                           const std::optional<str>& tag, bool on_wall_clock,
                                           std::source_location where) {
    check_delay(at, capability.hook(), where);
    const datetime when = add__datetime_duration(capability.view().scheduling_time(on_wall_clock), at, where);
    capability.view().schedule(when, engine_tag(tag), on_wall_clock);
}

void schedule_Scheduler_datetime_str__bool(const Scheduler& capability, datetime at,
                                           const std::optional<str>& tag, bool on_wall_clock) {
    if (dropped(at, capability.view().now(), capability.hook()) && capability.record_drop(at, on_wall_clock)) {
        return;
    }
    capability.view().schedule(at, engine_tag(tag), on_wall_clock);
}

void fn_un_schedule(const Scheduler& scheduler, const std::optional<str>& tag) {
    if (tag.has_value()) {
        scheduler.view().un_schedule(*engine_tag(tag));
    } else {
        scheduler.view().un_schedule();
    }
}

void fn_reset(const Scheduler& scheduler) {
    scheduler.view().reset();
}

// ---- The alarm -----------------------------------------------------------------

void schedule_Alarm_duration(const Alarm& capability, duration at, std::source_location where) {
    check_delay(at, capability.hook(), where);
    schedule_Alarm_datetime(capability, add__datetime_duration(capability.view().now(), at, where));
}

Alarm::Alarm(hgraph::NodeScheduler view, Hook hook, DroppedWakeLog drop_log)
    : view_(view), hook_(hook), drop_log_(drop_log) {
    if (hook_ != Hook::evaluation) {
        return;
    }
    // hgraph keeps the wake it delivers until the node has run.
    was_due_ = view_.tag_is_scheduled_now(alarm_tag);
    if (was_due_) {
        view_.un_schedule(alarm_tag);
    }
}

void Alarm::record_drop(datetime at) const {
    drop_log_.record(at);
}

void schedule_Alarm_datetime(const Alarm& capability, datetime at) {
    // hgraph's scheduler drops a time before its evaluation time, and keeps
    // one at it in `start` alone.
    if (dropped(at, capability.view().now(), capability.hook())) {
        capability.record_drop(at);
        return;
    }
    // CAP-5: "asking again keeps the earliest".
    const hgraph::NodeScheduler& scheduler = capability.view();
    if (scheduler.has_tag(alarm_tag) && scheduler.tag_time(alarm_tag) <= at) {
        return;
    }
    scheduler.schedule(at, alarm_tag);
}

// ---- The global store ----------------------------------------------------------

void require_store_key(std::string_view key, std::source_location where) {
    if (key == run_output) {
        fail(codes::store_reserved_key, "the key 'run.output' is the run's own", where);
    }
}

bool has_GlobalState_str(const GlobalState& store, std::string_view key) {
    return detail::store_call(detail::StoreAccess::has, key, [&] { return store.view().contains(key); });
}

error detail::store_missing(std::string_view key) {
    return make_error(std::format("the global store holds nothing under '{}'", key), std::string{codes::missing_key});
}

error detail::store_type(std::string_view key) {
    return make_error(std::format("the global store holds a value of another type under '{}'", key),
                      std::string{codes::store_key_type});
}

} // namespace hglrt
